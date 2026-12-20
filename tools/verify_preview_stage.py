"""Verify the assembled offline RC directory before creating a GitHub draft."""
import argparse
import hashlib
import json
from pathlib import Path
import tempfile

import publish_preview as pub
import release_downloads
import stage_preview


def stamp(path):
    if path.is_symlink() or not path.is_file() or path.stat().st_size <= 0:
        raise ValueError(f"Expected a regular nonempty asset: {path.name}")
    info = path.stat()
    return info.st_size, info.st_mtime_ns, info.st_ino


def inventory(directory):
    return {path.name: stamp(path) for path in directory.iterdir()}


def check_program(directory, name, limit):
    def fetch(suffix, maximum):
        path = directory / (name + suffix)
        if stamp(path)[0] > maximum:
            raise ValueError(f"Oversize program or sidecar: {path.name}")
        return path.read_bytes()

    pub.verify_program_files(name, fetch, limit)


def verify_stage(directory):
    tag = stage_preview.preview_tag()
    pins = json.loads(Path(__file__).with_name(f"images-{pub.VERSION}.json").read_bytes())
    if pins.get("tag") != tag:
        raise ValueError("Update channel and downloader refer to different candidates")
    initial = inventory(directory)
    digests = {}
    for name in sorted(initial):
        with (directory / name).open("rb") as stream:
            digests[name] = "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()
    pub.validate_inventory(tag, digests)
    for name, limit in pub.PROGRAM_LIMITS.items():
        check_program(directory, name, limit)
    if stage_preview.image_pins(directory, tag) != pins:
        raise ValueError("ISO sizes, checksums, parts or mirror samples differ from downloader pins")
    with tempfile.TemporaryDirectory() as tmp:
        keyring = Path(tmp) / "release.gpg"
        keyring.write_bytes(pub.PUBLIC_KEY)
        for image in sorted(set(pins) - {"tag"}):
            release_downloads.verify(directory, image, keyring, preview=True)
    if inventory(directory) != initial:
        raise ValueError("The release directory changed during verification")
    return {"tag": tag, "signer": pub.SIGNER, "files": digests,
            "migration": pub.migration_command(tag, digests[pub.MIGRATION][7:])}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("assets", type=Path)
    parser.add_argument("--report", type=Path, help="New file outside the asset directory")
    args = parser.parse_args()
    root = args.assets.resolve(strict=True)
    if args.report and args.report.resolve().is_relative_to(root):
        parser.error("Keep the QA report outside release assets")
    report = verify_stage(root)
    if args.report:
        with args.report.open("x", encoding="utf-8", newline="\n") as out:
            json.dump(report, out, sort_keys=True, indent=2)
            out.write("\n")
    print(f"{report['tag']}: {len(report['files'])} assets verified locally")
    print("For the release notes after upload:")
    print(report["migration"])


if __name__ == "__main__":
    main()
