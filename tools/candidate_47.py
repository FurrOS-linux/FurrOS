"""Offline inventory for Arch 4.7. Does not sign, publish or select a channel."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tempfile

from target_47 import LABEL, PRERELEASE, VERSION

MANIFEST = "FurrOS-release.json"
IMAGES = tuple(f"{prefix}-{VERSION}-x86_64.iso" for prefix in ("furros", "furros-offline"))
KEYS = {"package": "5F0751FABFB70AB57362FFB4B72F620D0762C85A",
        "iso": "37B416746728B351E93F41265FFA17E1067D5A38"}
HERE = Path(__file__).resolve().parent


def plan():
    component = (HERE.parent / "src/downloader/VERSION.combined").read_text().strip()
    return {
        "version": VERSION,
        "title": "FurrOS 1.0-beta5 · ОТКРЫТЫЙ БЕТА-ТЕСТ" if PRERELEASE else "FurrOS 1.0 Beta 4.7",
        "images": IMAGES,
        "repository": ([f"arch-{edition}-{LABEL}.tar" for edition in ("lite", "offline")]
                       if PRERELEASE else ["*.pkg.tar.zst", "furros.db", "furros.files"]),
        "migration": None if PRERELEASE else "FurrOS-Migrate-to-4.7.sh",
        "prerelease": PRERELEASE,
        "downloader_component": component,
        "downloader_name": f"FurrOS-Downloader-{LABEL}-{component}.exe",
        "manifest_last": MANIFEST,
        "signers": KEYS,
        "publish": False,
    }


def check_images(root):
    # This directory contains whole ISOs and their checksums, before splitting.
    expected = {name + suffix for name in IMAGES for suffix in ("", ".sha256")}
    if {p.name for p in root.iterdir()} != expected:
        raise ValueError("Expected exactly two Arch 4.7 images and their SHA-256 files")
    result = {}
    for name in IMAGES:
        image, checksum = root / name, root / (name + ".sha256")
        for path in (image, checksum):
            if path.is_symlink() or not path.is_file() or not path.stat().st_size:
                raise ValueError(f"Invalid candidate file: {path.name}")
        if checksum.stat().st_size > 512:
            raise ValueError("Oversized checksum")
        line = checksum.read_text(encoding="ascii")
        match = re.fullmatch(r"([0-9a-f]{64}) [ *]" + re.escape(name) + r"\n?", line)
        with image.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        if not match or match[1] != digest:
            raise ValueError(f"Checksum mismatch: {name}")
        result[name] = {"size": image.stat().st_size, "sha256": digest}
    return result


def check_keys():
    from release_downloads import gpg_path

    keyrings = {}
    with tempfile.TemporaryDirectory() as home:
        gpg = ["gpg", "--no-options", "--homedir", gpg_path(home), "--batch"]
        for role, expected in KEYS.items():
            key = (HERE / f"furros-{role}-signing-public.asc").read_bytes()
            listing = subprocess.check_output(
                [*gpg, "--with-colons", "--show-keys"], input=key, timeout=30
            ).decode("utf-8", errors="replace").splitlines()
            primary = [row.split(":")[1] for row in listing if row.startswith("pub:")]
            fingerprints = [row.split(":")[9] for row in listing if row.startswith("fpr:")]
            if len(primary) != 1 or primary[0] in {"r", "e", "d", "i"} or fingerprints[:1] != [expected]:
                raise ValueError(f"Unexpected or inactive {role} signing certificate")
            keyrings[role] = subprocess.check_output([*gpg, "--dearmor"], input=key, timeout=30)
    return keyrings


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--images", type=Path, help="directory of unsigned ISOs and checksums only")
    args = parser.parse_args()
    check_keys()
    report = plan()
    report["verified_image_checksums"] = check_images(args.images) if args.images else None
    print(json.dumps(report, indent=2))
