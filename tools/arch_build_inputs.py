#!/usr/bin/env python3
"""Supply exact published inputs for release builds, or just pinned drivers for source CI."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tarfile
import tempfile
import time

import update_feeds as feeds

DRIVERS = ("nvidia-580xx-utils", "lib32-nvidia-580xx-utils", "nvidia-580xx-dkms")
REFRESH = Path(__file__).with_name("iso-refresh-inputs.json")
INDEXES = {"furros.db", "furros.db.sig", "furros.files", "furros.files.sig"}


def drivers(index):
    result = {}
    for package in DRIVERS:
        names = [name for name in index if name.startswith(package + "-") and name.endswith(".pkg.tar.zst")]
        if len(names) != 1:
            raise ValueError(f"Expected one signed driver archive for {package}")
        name = names[0]
        result[name] = index[name]
    return result


def checked_copy(source, destination, expected):
    sha = hashlib.sha256()
    with destination.open("xb") as target:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            sha.update(chunk)
            target.write(chunk)
    if sha.hexdigest() != expected:
        raise ValueError(f"Unexpected digest for {destination.name}")


def unpack(archive, directory, expected):
    """The input hash is pinned separately. Never extract paths or links from a tar."""
    missing = set(expected)
    with tarfile.open(archive, "r:") as entries:
        for item in entries:
            if item.isdir() and item.name == ".":
                continue
            name = item.name.removeprefix("./")
            if (not item.isreg() or name not in missing or name != Path(name).name
                    or "\\" in name or name in (".", "..") or not 0 < item.size <= 1024**3):
                raise ValueError(f"Unexpected Arch snapshot member: {item.name}")
            with entries.extractfile(item) as source:
                checked_copy(source, directory / name, expected[name])
            missing.remove(name)
    if missing:
        raise ValueError(f"Incomplete Arch snapshot: {sorted(missing)}")


CURL = ("curl", "-q", "--proto", "=https", "--proto-redir", "=https",
        "--connect-timeout", "12", "--speed-limit", "32768", "--speed-time", "50", "-fsSL")
BLOCK_SIZE = 16 * 1024**2


def get_range(url, part, start, end, size, timeout):
    length = end - start + 1
    result = subprocess.run(
        [*CURL, "--max-time", str(timeout), "--max-filesize", str(length),
         "--range", f"{start}-{end}", "--write-out", "%{response_code} %header{content-range}",
         url, "-o", str(part)], stdout=subprocess.PIPE, stderr=subprocess.PIPE,
    )
    if (result.returncode == 0 and result.stdout.strip() == f"206 bytes {start}-{end}/{size}".encode()
            and part.is_file() and not part.is_symlink() and part.stat().st_size == length):
        return True
    part.unlink(missing_ok=True)
    return False


def range_sources(directory, urls, size):
    def probe(item):
        index, url = item
        start = time.monotonic()
        part = directory / f"probe-{index}"
        if get_range(url, part, 0, min(1024**2, size) - 1, size, 15):
            return time.monotonic() - start, url
        return None

    with ThreadPoolExecutor(max_workers=4) as pool:
        results = sorted(row for row in pool.map(probe, enumerate(urls)) if row)
    if not results:
        raise RuntimeError("No build mirror returned a complete test range")
    # Rotate fast mirrors and use slower mirrors to recover a missing block.
    # Caches returning only HTTP 200 remain eligible for a full download.
    cutoff = max(0.35, 2.5 * results[0][0])
    return ([url for elapsed, url in results if elapsed <= cutoff],
            [url for elapsed, url in results if elapsed > cutoff])


def download_block(directory, sources, size, number):
    start = number * BLOCK_SIZE
    end = min(start + BLOCK_SIZE, size) - 1
    part = directory / str(number)
    primary, backup = sources
    offset = number % len(primary)
    for url in primary[offset:] + primary[:offset] + backup:
        if get_range(url, part, start, end, size, 300):
            return part
    raise RuntimeError(f"No valid byte range {start}-{end} for the build archive")


def fetch_blocks(urls, size, output, expected):
    # The release is still private during candidate tests. A missing GitHub
    # asset or a mirror that ignores Range must not poison another transfer.
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        directory = Path(tmp)
        count = (size + BLOCK_SIZE - 1) // BLOCK_SIZE
        staged = directory / "archive"
        digest = hashlib.sha256()
        sources = range_sources(directory, urls, size)
        first = download_block(directory, sources, size, 0)
        with ThreadPoolExecutor(max_workers=4) as pool, staged.open("xb") as target:
            pending = [pool.submit(download_block, directory, sources, size, i) for i in range(1, count)]
            try:
                for i in range(count):
                    block = first if i == 0 else pending[i - 1].result()
                    with block.open("rb") as stream:
                        for chunk in iter(lambda: stream.read(1024**2), b""):
                            digest.update(chunk)
                            target.write(chunk)
                    block.unlink()
            finally:
                for task in pending:
                    task.cancel()
        if staged.stat().st_size != size or digest.hexdigest() != expected:
            raise RuntimeError("The reassembled Arch archive failed its checksum")
        staged.rename(output)


def fetch(name, expected, urls, output, cache, size=None):
    if cache is not None:
        with (cache / name).open("rb") as source:
            checked_copy(source, output, expected)
        if size and output.stat().st_size != size:
            raise ValueError(f"Unexpected size for {name}")
        return
    if size and size > 2 * BLOCK_SIZE:
        try:
            fetch_blocks(urls, size, output, expected)
            return
        except RuntimeError as error:
            print(f"{error}. Trying complete copies of {name}.", flush=True)
    for url in urls:
        result = subprocess.run([*CURL, "--max-time", "3600", "--max-filesize", str(size or 1024**3),
                                 url, "-o", str(output)])
        if (not result.returncode and output.is_file() and (not size or output.stat().st_size == size)
                and feeds.digest(output) == expected):
            return
        output.unlink(missing_ok=True)
    raise RuntimeError(f"No verified copy of {name} available")


def prepare(edition, destination, cache=None):
    if destination.exists() or destination.is_symlink():
        raise FileExistsError(destination)
    tag = feeds.channel.preview_tag()
    pins = json.loads(feeds.MANIFEST.read_bytes())
    feeds.pins(pins, tag)
    index = pins["arch"]
    gpu = drivers(index)
    with tempfile.TemporaryDirectory(dir=destination.parent) as tmp:
        temp = Path(tmp)
        stage = temp / "packages"
        stage.mkdir()
        if edition == "drivers":
            for name, digest in gpu.items():
                sources = feeds.channel.urls("arch")
                fetch(name, digest, [url + "/" + name for url in sources], stage / name, cache)
        else:
            name = f"arch-{edition}-{tag.removeprefix('v1.0-beta.')}.tar"
            digest = feeds.arch_archives(tag)[name]
            urls = [f"https://{host}/downloads/releases/{tag}/{name}" for host in feeds.channel.HOSTS]
            urls.append(f"{feeds.channel.RELEASES}/{tag}/{name}")
            inputs = json.loads(feeds.ARCH_INPUTS.read_bytes())
            size = inputs["archive_sizes"].get(name)
            if type(size) is not int or not 0 < size <= 1024**3:
                raise ValueError(f"Invalid size for {name}")
            fetch(name, digest, urls, temp / name, cache, size)
            if edition == "lite":
                # Lite has its own independently signed index and no proprietary drivers.
                excluded = {*gpu, *(key + ".sig" for key in gpu), "furros.db", "furros.files",
                            "furros.db.sig", "furros.files.sig"}
                index = {k: v for k, v in index.items() if k not in excluded}
                index.update(inputs["lite_indexes"])
            unpack(temp / name, stage, index)
        stage.rename(destination)


def prepare_47(edition, destination, cache=None, *, external_only=False):
    import arch_release as release
    import target_47 as target

    if destination.exists() or destination.is_symlink():
        raise FileExistsError(destination)
    if edition not in release.EDITIONS:
        raise ValueError("4.7 requires an Arch Lite or Offline repository")
    if external_only:
        pins = target.archived_inputs()[edition]
        tag = "v" + target.STABLE
        name = f"arch-{edition}-{target.label(target.STABLE)}.tar"
    else:
        pins = release.validate(json.loads(release.MANIFEST.read_bytes()))[edition]
        tag = release.TAG
        name = release.archive_name(edition)
    urls = [f"https://{host}/downloads/releases/{tag}/{name}" for host in feeds.channel.HOSTS]
    urls.append(f"{feeds.channel.RELEASES}/{tag}/{name}")
    with tempfile.TemporaryDirectory(dir=destination.parent) as tmp:
        temp = Path(tmp)
        stage = temp / "packages"
        stage.mkdir()
        fetch(name, pins["sha256"], urls, temp / name, cache, pins["size"])
        unpack(temp / name, stage, pins["files"])
        if external_only:
            # Leave every package owned by the distribution behind, even if a
            # development build later changes its package selection.
            selected = temp / "external"
            selected.mkdir()
            packages = release.PLAYERS | set(release.cachy.PACKAGES)
            if edition == "offline":
                packages |= release.DRIVERS
            for filename in pins["files"]:
                match = release.PACKAGE.fullmatch(filename)
                if match and match[1] in packages:
                    for part in (filename, filename + ".sig"):
                        (stage / part).rename(selected / part)
            stage = selected
        stage.rename(destination)


def prepare_refresh(edition, destination):
    if destination.exists() or destination.is_symlink():
        raise FileExistsError(destination)
    tag = feeds.channel.preview_tag()
    pins = json.loads(REFRESH.read_bytes())
    if (pins.get("tag") != tag or set(pins) != {"tag", "asset_prefix", "lite", "offline", "ubuntu"}
            or not re.fullmatch(r"[a-z0-9-]{1,30}", pins["asset_prefix"])):
        raise ValueError("Invalid refreshed ISO input manifest")
    expected = pins[edition]
    required = feeds.APT if edition == "ubuntu" else feeds.PACMAN
    if not required <= expected.keys():
        raise ValueError("Incomplete refreshed ISO package repository")
    if edition == "ubuntu":
        feeds.check_names("ubuntu", expected)
    if edition == "offline":
        feeds.check_names("arch", expected)
    with tempfile.TemporaryDirectory(dir=destination.parent) as tmp:
        stage = Path(tmp) / "packages"
        stage.mkdir()

        def acquire(item):
            name, digest = item
            if not re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9._+-]{0,159}", name):
                raise ValueError(f"Invalid ISO input filename: {name}")
            if not re.fullmatch(r"[a-f0-9]{64}", digest):
                raise ValueError(f"Invalid ISO input checksum: {name}")
            asset = f"{pins['asset_prefix']}-{edition}-{name}" if name in INDEXES else name
            fetch(asset, digest, [f"{feeds.channel.RELEASES}/{tag}/{asset}"], stage / name, None)

        with ThreadPoolExecutor(max_workers=4) as pool:
            list(pool.map(acquire, expected.items()))
        stage.rename(destination)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("edition", choices=["lite", "offline", "drivers", "ubuntu"])
    parser.add_argument("destination", type=Path)
    parser.add_argument("--cache", type=Path, help="Use only locally staged files")
    parser.add_argument("--refresh", action="store_true", help="Use the separately pinned, signed rebuilt ISO inputs")
    parser.add_argument("--release-47", action="store_true", help="Require pinned 4.7 Arch archives")
    parser.add_argument("--external-only", action="store_true",
                        help="Use only third-party 4.7 packages for development builds")
    args = parser.parse_args()
    if args.external_only and not args.release_47:
        parser.error("--external-only requires --release-47")
    if args.release_47:
        if args.refresh or args.edition not in {"lite", "offline"}:
            parser.error("--release-47 expects lite or offline without --refresh")
        prepare_47(args.edition, args.destination, args.cache, external_only=args.external_only)
    elif args.refresh:
        if args.edition == "drivers" or args.cache is not None:
            parser.error("--refresh expects lite, offline or ubuntu without --cache")
        prepare_refresh(args.edition, args.destination)
    elif args.edition == "ubuntu":
        parser.error("ubuntu requires --refresh")
    else:
        prepare(args.edition, args.destination, args.cache)
