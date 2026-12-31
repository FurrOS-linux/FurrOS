"""Prepare immutable channel data for the Windows downloader."""
import argparse
import hashlib
import json
from pathlib import Path
import re

from target_47 import STABLE, SUPPORTED, VERSION

TOOLS = Path(__file__).resolve().parent
PART = 700 * 1024**2
MIN_LENGTH = 1024**3
MAX_LENGTH = 64 * 1024**3
DIGEST = re.compile("[0-9a-f]{64}")


def names(version):
    prefixes = ["furros", "furros-offline"]
    if version not in SUPPORTED:
        raise ValueError(f"Unknown Arch release: {version}")
    return [f"{prefix}-{version}-x86_64.iso" for prefix in prefixes]


def validate(data, version):
    tag = "v" + version
    if not isinstance(data, dict) or set(data) != {"tag", *names(version)} or data["tag"] != tag:
        raise ValueError(f"Incorrect tag or image set for {version}")
    for name in names(version):
        item = data[name]
        if not isinstance(item, dict) or set(item) != {"length", "parts", "sha256", "samples"}:
            raise ValueError(f"Incorrect image fields for {name}")
        length = item["length"]
        if (type(length) is not int or not MIN_LENGTH <= length < MAX_LENGTH or length % 2048
                or not isinstance(item["parts"], list)
                or len(item["parts"]) != (length + PART - 1) // PART
                or any(not isinstance(h, str) or not DIGEST.fullmatch(h)
                       for h in [item["sha256"], *item["parts"]])):
            raise ValueError(f"Invalid digest, length or part count for {name}")
        samples = item["samples"]
        if (not isinstance(samples, list) or len(samples) != 3
                or any(not isinstance(s, list) or len(s) != 2 or type(s[0]) is not int
                       or not 0 <= s[0] <= length - 4096 or not isinstance(s[1], str)
                       or not DIGEST.fullmatch(s[1]) for s in samples)
                or len({s[0] for s in samples}) != 3):
            raise ValueError(f"Invalid mirror samples for {name}")
    return data


def measure(directory, version=STABLE):
    data = {"tag": "v" + version}
    for name in names(version):
        image = directory / name
        sha = hashlib.sha256()
        length = 0
        parts = []
        with image.open("rb") as stream:
            while length < image.stat().st_size:
                part = hashlib.sha256()
                remaining = PART
                while remaining:
                    chunk = stream.read(min(remaining, 4 * 1024**2))
                    if not chunk:
                        break
                    part.update(chunk)
                    sha.update(chunk)
                    length += len(chunk)
                    remaining -= len(chunk)
                if remaining == PART:
                    raise ValueError(f"Unexpected end of {name}")
                parts.append(part.hexdigest())
        if (directory / (name + ".sha256")).read_text(encoding="ascii").split() != [sha.hexdigest(), name]:
            raise ValueError(f"Checksum mismatch for {name}")
        samples = []
        with image.open("rb") as stream:
            for offset in (32768, length // 3, 2 * length // 3):
                end = min(length, (offset // PART + 1) * PART)
                offset = min(offset, end - 4096)
                stream.seek(offset)
                samples.append([offset, hashlib.sha256(stream.read(4096)).hexdigest()])
        data[name] = dict(length=length, sha256=sha.hexdigest(), parts=parts, samples=samples)
    return validate(data, version)


def entry(images, combined, publisher, version=STABLE):
    if publisher and not (combined and DIGEST.fullmatch(publisher)):
        raise ValueError("Invalid publisher")
    validate(images, version)
    pins, hashes, catalog = {}, {}, {}
    for name in names(version):
        item = images[name]
        size = item["length"]
        if size in pins:
            raise ValueError("Image lengths must be unique for EFI boot")
        pins[size] = (item["sha256"], "arch")
        hashes[name] = item["sha256"]
        catalog[name] = (size, item["parts"])
    result = f"""import furros_dl_core
import furros_dl_live
import furros_dl_preview
import furros_dl_update
furros_dl_preview.ARCH_PREVIEW_VERSION = {version!r}
furros_dl_preview.ARCH_PREVIEW_PARTS = {catalog!r}
furros_dl_core.BUNDLED_HASHES = {hashes!r}
furros_dl_live.DIRECT = True
furros_dl_live.PINS = {pins!r}
furros_dl_update.COMBINED_PUBLISHER_SHA256 = {publisher!r}
"""
    if combined:
        return result + """from furros_downloader_gui import public_entry
if __name__ == "__main__":
    public_entry(combined=True)
"""
    return result + f"furros_dl_preview.PINNED_VERSION = {version!r}\n" + (
        TOOLS.parent / "src/downloader/preview_entry.py").read_text(encoding="utf-8")


def _unique_pairs(pairs):
    values = dict(pairs)
    if len(values) != len(pairs):
        raise ValueError("Duplicate field in downloader manifest")
    return values


def manifest(version):
    path = TOOLS / f"images-{version}.json"
    if version in SUPPORTED and not path.is_file():
        raise ValueError(
            f"Missing {path.name}. Verify the final signed media with tools/stage_arch_47.py "
            "and review the generated manifest before building the release."
        )
    return validate(json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=_unique_pairs), version)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bundle", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--combined", action="store_true")
    parser.add_argument("--publisher", default="")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--release-manifest", action="store_true")
    mode.add_argument("--write-manifest", action="store_true")
    args = parser.parse_args()
    if args.publisher and not args.release_manifest:
        parser.error("Production builds must use approved release hashes")
    protected = {path.resolve() for path in TOOLS.glob("images-*.json")}
    if args.output.resolve() in protected:
        parser.error("Do not overwrite approved hashes. Use tools/stage_arch_47.py for signed media.")
    try:
        images = manifest(VERSION) if args.release_manifest else measure(args.bundle, VERSION)
        code = entry(images, args.combined, args.publisher, VERSION)
    except (OSError, ValueError) as exc:
        parser.error(str(exc))
    args.output.write_text(json.dumps(images, indent=2) + "\n" if args.write_manifest else code,
                           encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
