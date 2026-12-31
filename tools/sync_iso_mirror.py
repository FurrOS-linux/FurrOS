"""Synchronize a mirror's downloads directory from signed FurrOS releases."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
from urllib.request import Request, urlopen

from candidate_47 import MANIFEST
from downloader_bundle import names
from target_47 import STABLE as VERSION
from publish_preview import PUBLIC_KEY, REPO, verify, verify_program_files
from release_downloads import gpg_path, parts

API = f"https://api.github.com/repos/{REPO}/releases/latest"
DOWNLOAD = f"https://github.com/{REPO}/releases/download"
PIN = re.compile(r"sha256:[0-9a-f]{64}")
TAG = "v" + VERSION
# A prerelease checkout must not move the public mirror to its own channel.
IMAGES = tuple(names(VERSION))


def fetch(url, limit):
    with urlopen(Request(url, headers={"User-Agent": "FurrOS-ISO-mirror"}), timeout=60) as response:
        body = response.read(limit + 1)
    if len(body) > limit:
        raise ValueError(f"Oversized response: {url}")
    return body


def stable_release():
    release = json.loads(fetch(API, 4 * 1024**2))
    if (release.get("draft") is not False or release.get("prerelease") is not False
            or release.get("tag_name") != TAG):
        raise ValueError(f"Expected public stable release {TAG}")
    return release


def transfer(url, target, asset, pin):
    if not PIN.fullmatch(pin) or asset.get("digest") != pin or not 0 < asset["size"] < 2**31:
        raise ValueError(f"Unverified release asset {target.name}")
    digest = hashlib.sha256()
    remaining = asset["size"]
    with urlopen(Request(url, headers={"User-Agent": "FurrOS-ISO-mirror"}), timeout=90) as response:
        with target.open("xb") as out:
            while remaining and (block := response.read(min(remaining, 1024**2))):
                out.write(block)
                digest.update(block)
                remaining -= len(block)
            if remaining or response.read(1) or "sha256:" + digest.hexdigest() != pin:
                raise ValueError(f"Corrupt release asset {target.name}")


def replace_index(path, data):
    if path.exists() and path.read_bytes() == data:
        return
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as pointer:
        temporary = Path(pointer.name)
        pointer.write(data)
    try:
        temporary.chmod(0o644)
        os.replace(temporary, path)
    finally:
        temporary.unlink(missing_ok=True)


def media_index(directory, revision, assets, *, cached=True):
    """Check existing and freshly generated indexes before switching a mirror."""
    index = json.loads((directory / "index.json").read_bytes())
    if (index.get("tag") != TAG or index.get("revision") != revision
            or [e["iso"] for e in index["images"]] != list(IMAGES)):
        raise ValueError("Unexpected local image set")
    for item in index["images"]:
        image = item["iso"]
        sequence = [path.name for path in parts(directory, image)]
        if (item["parts"] != sequence or item["checksum"] != image + ".sha256"
                or item["signature"] != image + ".sig"
                or {key for key in assets if key.startswith(image + ".part")} != set(sequence)):
            raise ValueError(f"Incorrect image links: {image}")
        for name in [*sequence, item["checksum"], item["signature"]]:
            path = directory / name
            if path.is_symlink() or not path.is_file() or path.stat().st_size != assets[name]["size"]:
                raise ValueError(f"Incorrect mirror file: {name}")
        for name in (item["checksum"], item["signature"]):
            path = directory / name
            if path.stat().st_size > 8192 or "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest() != assets[name]["digest"]:
                raise ValueError(f"Incorrect mirror sidecar: {name}")
        checksum, filename = (directory / item["checksum"]).read_text(encoding="ascii").split()
        full = directory / image
        if (filename.removeprefix("*") != image or checksum != item["sha256"]
                or not re.fullmatch("[0-9a-f]{64}", checksum) or full.is_symlink() or not full.is_file()
                or full.stat().st_size != sum(assets[n]["size"] for n in sequence)):
            raise ValueError(f"Incomplete local image: {image}")
        if cached:
            # Previously verified files may have changed without changing their size.
            for name in sequence:
                with (directory / name).open("rb") as stream:
                    if "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest() != assets[name]["digest"]:
                        raise ValueError(f"Incorrect mirror part: {name}")
            with full.open("rb") as stream:
                if hashlib.file_digest(stream, "sha256").hexdigest() != checksum:
                    raise ValueError(f"Incorrect local image: {image}")
    return index


def publish_downloads(root, directory, index, assets, base):
    """Offer the same verified files to direct links and to Windows clients."""
    target = root / "releases" / TAG
    target.mkdir(parents=True, exist_ok=True)
    executables = [name for name in assets if re.fullmatch(r"FurrOS-Downloader-4[.]7-[0-9]+[.][0-9]+[.][0-9]+[.]exe", name)]
    if len(executables) != 1:
        raise ValueError("Expected one Windows downloader")
    exe = executables[0]
    with tempfile.TemporaryDirectory(dir=target.parent) as temp:
        stage = Path(temp)
        for program, limit in ((exe, 128 * 1024**2), ("FurrOS-Migrate-to-4.7.sh", 16 * 1024**2)):
            def read_program(suffix, maximum):
                name = program + suffix
                path = target / name
                asset = assets[name]
                if not 0 < asset["size"] <= maximum or path.is_symlink():
                    raise ValueError(f"Invalid program asset: {name}")
                if not path.exists():
                    path = stage / name
                    transfer(f"{base}/{name}", path, asset, asset["digest"])
                if not path.is_file() or path.stat().st_size != asset["size"]:
                    raise ValueError(f"Unexpected program size: {name}")
                data = path.read_bytes()
                if "sha256:" + hashlib.sha256(data).hexdigest() != asset["digest"]:
                    raise ValueError(f"Incorrect program digest: {name}")
                return data

            verify_program_files(program, read_program, limit)

        for item in index["images"]:
            for name in [item["iso"], item["checksum"], item["signature"], *item["parts"]]:
                src = directory / name
                dst = target / name
                if dst.is_symlink() or (dst.exists() and not dst.samefile(src)):
                    raise ValueError(f"Conflicting direct download: {name}")
                if not dst.exists():
                    os.link(src, stage / name)
        for path in stage.iterdir():
            os.link(path, target / path.name)
    latest = dict(tag=TAG, version=VERSION, iso=IMAGES[0], offline_iso=IMAGES[1], exe=exe, revision=index["revision"])
    replace_index(target.parent / "current.json", (json.dumps(latest) + "\n").encode())


def sync(root, release, *, direct=False):
    tag = release["tag_name"]
    if tag != TAG or release.get("draft") is not False or release.get("prerelease") is not False:
        raise ValueError("Not the supported stable release")
    base = f"{DOWNLOAD}/{tag}"
    payload = fetch(f"{base}/{MANIFEST}", 1024**2)
    signature = fetch(f"{base}/{MANIFEST}.sig", 8192)
    verify(payload, signature)
    seal = json.loads(payload)
    if seal["repository"] != REPO or seal["tag"] != tag or seal["release_id"] != release["id"]:
        raise ValueError("Release seal does not match the GitHub release")
    revision = hashlib.sha256(payload).hexdigest()
    assets = {asset["name"]: asset for asset in release["assets"] if asset["state"] == "uploaded"}
    digests = {name: asset.get("digest") for name, asset in assets.items()}
    for name, data in [(MANIFEST, payload), (MANIFEST + ".sig", signature)]:
        if digests.pop(name, None) != "sha256:" + hashlib.sha256(data).hexdigest():
            raise ValueError(f"Incorrect GitHub digest for {name}")
    if (len(assets) != len(release["assets"]) or digests != seal["files"]
            or not all(isinstance(value, str) and PIN.fullmatch(value) for value in digests.values())):
        raise ValueError("GitHub assets differ from the signed release")
    destination = root / "iso" / tag / revision
    destination.parent.mkdir(parents=True, exist_ok=True)
    if destination.is_symlink():
        raise ValueError("Invalid mirror directory")
    cached = destination.exists()
    if not cached:
        with tempfile.TemporaryDirectory(dir=root / "iso") as workspace:
            stage = Path(workspace) / "media"
            stage.mkdir(mode=0o755)
            entries = []
            keyring = Path(workspace) / "iso.gpg"
            keyring.write_bytes(PUBLIC_KEY)
            for image in IMAGES:
                checksum = image + ".sha256"
                prefix = image + ".part"
                names = [name for name in seal["files"] if name.startswith(prefix)
                         and re.fullmatch(r"[1-9][0-9]{0,2}", name[len(prefix):])]
                for name in [*names, checksum, image + ".sig"]:
                    transfer(f"{base}/{name}", stage / name, assets[name], seal["files"][name])
                ordered = parts(stage, image)
                with (stage / image).open("xb") as out:
                    for part in ordered:
                        with part.open("rb") as source:
                            shutil.copyfileobj(source, out, length=1024**2)
                full = stage / image
                expected, filename = (stage / checksum).read_text(encoding="ascii").split()
                with full.open("rb") as source:
                    actual = hashlib.file_digest(source, "sha256").hexdigest()
                if filename.removeprefix("*") != image or actual != expected:
                    raise ValueError(f"Incorrect reconstructed ISO checksum: {image}")
                subprocess.run(["gpgv", "--keyring", gpg_path(keyring), gpg_path(stage / (image + ".sig")),
                                gpg_path(full)], check=True)
                entries.append(dict(iso=image, parts=[part.name for part in ordered],
                                    checksum=checksum, signature=image + ".sig", sha256=actual))
            (stage / "index.json").write_text(json.dumps(dict(tag=tag, revision=revision, images=entries)) + "\n",
                                             encoding="utf-8")
            stage.rename(destination)
    index = media_index(destination, revision, assets, cached=cached)
    if direct:
        publish_downloads(root, destination, index, assets, base)
    replace_index(root / "iso-current.json", (json.dumps(index) + "\n").encode())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("downloads", type=Path, help="Local web directory for /downloads/")
    parser.add_argument("--direct", action="store_true", help="Update the direct ISO, Windows and migration links")
    args = parser.parse_args()
    root = args.downloads.resolve(strict=True)
    try:
        sync(root, stable_release(), direct=args.direct)
    except (OSError, ValueError, KeyError, TypeError, subprocess.CalledProcessError) as error:
        raise SystemExit(f"{TAG}: {error}") from error


if __name__ == "__main__":
    main()
