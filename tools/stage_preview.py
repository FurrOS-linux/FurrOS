"""Prepare immutable FurrOS 4.5 preview assets in a new directory outside Git."""
import argparse
import hashlib
from pathlib import Path
import shutil
import tempfile

import release_downloads as downloads

VERSION = "1.0-beta.4.5"


def split(image, output, limit=700 * 1024**2):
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
            suffix = f".ubuntu.part{index}-of-{count}" if ubuntu else f".preview.part{index}"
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
    signature = image.with_suffix(".iso.sig")
    shutil.copyfile(signature, output / signature.name)


def prepare(bundle, destination, keyring):
    if destination.exists() or destination.resolve().is_relative_to(downloads.ROOT.resolve()):
        raise ValueError("Choose a new staging directory outside the source tree")
    with tempfile.TemporaryDirectory(dir=destination.parent) as tmp:
        stage = Path(tmp) / "assets"
        stage.mkdir()
        for prefix in ("furros", "furros-offline", "furros-ubuntu"):
            split(bundle / f"{prefix}-{VERSION}-x86_64.iso", stage)
        result = downloads.table(stage, VERSION, keyring, preview=True)
        stage.rename(destination)
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bundle", type=Path)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--keyring", type=Path, required=True)
    args = parser.parse_args()
    print(prepare(args.bundle, args.destination, args.keyring))
