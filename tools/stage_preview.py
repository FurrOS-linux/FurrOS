"""Prepare immutable FurrOS 4.6 preview assets in a new directory outside Git."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import sys
import tempfile

import release_downloads as downloads
from migration.channel_46 import preview_tag
from target_47 import SUPPORTED

VERSION = "1.0-beta.4.6"
PART_BYTES = 700 * 1024**2
# Retain the historical RC2 part names without re-enabling it as a build target.
ARCH_PART_VERSIONS = SUPPORTED | {"1.0-beta.4.7-rc2"}


def split(image, output, limit=PART_BYTES, *, copy_signature=True, preview=True):
    if not 0 < limit < 2**31:
        raise ValueError("Invalid part size")
    checksum = image.with_suffix(".iso.sha256")
    expected, name = checksum.read_text(encoding="ascii").split()
    if name.lstrip("*") != image.name:
        raise ValueError("Incorrect ISO name")
    size = image.stat().st_size
    count = (size + limit - 1) // limit
    if not 1 <= count <= 999:
        raise ValueError("Invalid part count")
    ubuntu = image.name.startswith("furros-ubuntu-")
    digest = hashlib.sha256()
    with image.open("rb") as stream:
        for index in range(1, count + 1):
            suffix = f".preview.part{index}" if preview else f".part{index}"
            if ubuntu:
                suffix = f".ubuntu.part{index}-of-{count}"
            remaining = min(limit, size - stream.tell())
            with (output / (image.name + suffix)).open("xb") as target:
                while remaining:
                    data = stream.read(min(remaining, 1024**2))
                    if not data:
                        raise ValueError("Truncated ISO")
                    target.write(data)
                    digest.update(data)
                    remaining -= len(data)
        if stream.read(1) or digest.hexdigest() != expected:
            raise ValueError(f"Image changed or checksum mismatch: {image.name}")
    manifest = image.name + (".ubuntu.sha256" if ubuntu else ".sha256")
    shutil.copyfile(checksum, output / manifest)
    if copy_signature:
        signature = image.with_suffix(".iso.sig")
        shutil.copyfile(signature, output / signature.name)


def build_parts(destination, images):
    """Stage build outputs for signing and release publication."""
    if destination.exists():
        raise ValueError("Choose a new directory for the ISO parts")
    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=destination.parent) as tmp:
        stage = Path(tmp) / "parts"
        stage.mkdir()
        for image in images:
            arch_release = any(image.name == f"{prefix}-{version}-x86_64.iso"
                               for version in ARCH_PART_VERSIONS for prefix in ("furros", "furros-offline"))
            split(image, stage, copy_signature=False, preview=not arch_release)
        stage.rename(destination)


def piece_hashes(paths, limit=PART_BYTES):
    """Keep enough trusted information to resume downloads without the GitHub API."""
    digests = []
    for i, path in enumerate(paths):
        size = path.stat().st_size
        if not 0 < size <= limit or (i + 1 < len(paths) and size != limit):
            raise ValueError(f"Unexpected size of ISO part {path.name}")
        with path.open("rb") as stream:
            digests.append(hashlib.file_digest(stream, "sha256").hexdigest())
    return digests


def range_samples(paths, size, limit=PART_BYTES):
    """Sample three non-overlapping 4 KiB ranges of the verified split image."""
    samples = []
    for offset in (32768, size // 3, 2 * size // 3):
        index, start = divmod(offset, limit)
        # A sample near a boundary must not be truncated at the end of a part.
        start = min(start, paths[index].stat().st_size - 4096)
        if start < 0:
            raise ValueError("ISO part is too small for a mirror sample")
        with paths[index].open("rb") as stream:
            stream.seek(start)
            sample = stream.read(4096)
        if len(sample) != 4096:
            raise ValueError("Incomplete ISO sample")
        samples.append([index * limit + start, hashlib.sha256(sample).hexdigest()])
    return samples


def image_pins(stage, tag):
    """Derive the downloader pins from the exact parts verified by table()."""
    pins = {"tag": tag}
    sizes = {4865916928, 2445475840}  # R4b images in the combined downloader
    for prefix in ("furros", "furros-offline", "furros-ubuntu"):
        image = f"{prefix}-{VERSION}-x86_64.iso"
        paths = downloads.parts(stage, image, preview=True)
        size = sum(p.stat().st_size for p in paths)
        if size in sizes or not 1024**3 <= size < 100_000_000_000:
            raise ValueError(f"Invalid or ambiguous install media size for {image}")
        sizes.add(size)
        name = image + (".ubuntu.sha256" if prefix == "furros-ubuntu" else ".sha256")
        digest = (stage / name).read_text(encoding="ascii").split()[0]
        pins[image] = {"length": size, "sha256": digest, "parts": piece_hashes(paths),
                       "samples": range_samples(paths, size)}
    return pins


def prepare(bundle, destination, keyring, *, candidate=None, manifest=None, built_parts=()):
    if candidate is not None and candidate != preview_tag():
        raise ValueError("Select the update feed tag in tools/migration/preview-tag before building the ISOs")
    if destination.exists() or destination.resolve().is_relative_to(downloads.ROOT.resolve()):
        raise ValueError("Choose a new staging directory outside the source tree")
    if manifest is not None and (not candidate or manifest.suffix != ".json"
                                 or manifest.exists() or manifest.is_symlink()
                                 or manifest.resolve().is_relative_to(destination.resolve())):
        raise ValueError("Choose a new, separate JSON manifest and specify --tag")
    with tempfile.TemporaryDirectory(dir=destination.parent) as tmp:
        stage = Path(tmp) / "assets"
        stage.mkdir()
        for prefix in ("furros", "furros-offline", "furros-ubuntu"):
            image = f"{prefix}-{VERSION}-x86_64.iso"
            if not built_parts:
                split(bundle / image, stage)
                continue
            pattern = image + (".ubuntu.part*" if prefix == "furros-ubuntu" else ".preview.part*")
            sources = [directory for directory in built_parts if any(directory.glob(pattern))]
            if len(sources) != 1:
                raise ValueError(f"Expected one build artifact for {image}")
            checksum = image + (".ubuntu.sha256" if prefix == "furros-ubuntu" else ".sha256")
            for path in [*downloads.parts(sources[0], image, preview=True), sources[0] / checksum,
                         bundle / (image + ".sig")]:
                shutil.copyfile(path, stage / path.name)
        result = downloads.table(stage, VERSION, keyring, preview=True, candidate=candidate)
        if manifest is not None:
            pins = image_pins(stage, candidate)
            with manifest.open("x", encoding="utf-8", newline="\n") as out:
                json.dump(pins, out, indent=2)
                out.write("\n")
        stage.rename(destination)
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    if sys.argv[1:2] == ["build-parts"]:
        parser.add_argument("destination", type=Path)
        parser.add_argument("images", metavar="ISO", type=Path, nargs="+")
        args = parser.parse_args(sys.argv[2:])
        build_parts(args.destination, args.images)
        sys.exit(0)

    parser.add_argument("bundle", type=Path)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--keyring", type=Path, required=True)
    parser.add_argument("--tag", help="Candidate tag, including the -rcN suffix")
    parser.add_argument("--manifest", type=Path, help="Write verified ISO pins for the Windows downloader")
    parser.add_argument("--built-parts", type=Path, action="append", default=[],
                        help="Directory with unpacked CI parts (repeat for additional build artifacts)")
    args = parser.parse_args()
    print(prepare(args.bundle, args.destination, args.keyring.resolve(strict=True),
                  candidate=args.tag, manifest=args.manifest, built_parts=args.built_parts))
