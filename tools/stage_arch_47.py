"""Verify signed Arch 4.7 media and prepare the Windows image manifest offline."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

import candidate_47 as candidate
import downloader_bundle as bundle
import release_downloads as downloads
import stage_preview


def inventory(root, split):
    if root.is_symlink() or not root.is_dir():
        raise ValueError("Expected a directory of signed Arch media")
    files = set()
    for name in candidate.IMAGES:
        checksum, signature = root / (name + ".sha256"), root / (name + ".sig")
        pieces = downloads.parts(root, name, preview=False) if split else [root / name]
        for path in [*pieces, checksum, signature]:
            if path.is_symlink() or not path.is_file() or not path.stat().st_size:
                raise ValueError(f"Missing or invalid input: {path.name}")
            files.add(path.name)
        if checksum.stat().st_size > 512 or signature.stat().st_size > 1024**2:
            raise ValueError(f"Oversized metadata for {name}")
        length = sum(p.stat().st_size for p in pieces)
        if not bundle.MIN_LENGTH <= length < bundle.MAX_LENGTH or length % 2048:
            raise ValueError(f"Invalid media size for {name}")
        if split and (any(p.stat().st_size != bundle.PART for p in pieces[:-1])
                      or pieces[-1].stat().st_size > bundle.PART):
            raise ValueError(f"Invalid part size for {name}")
    if {p.name for p in root.iterdir()} != files:
        raise ValueError("Expected only two Arch images or their parts, checksums and signatures")
    return files


def manifest(assets):
    pins = {"tag": "v" + candidate.VERSION}
    for name in candidate.IMAGES:
        paths = downloads.parts(assets, name, preview=False)
        length = sum(p.stat().st_size for p in paths)
        pins[name] = {
            "length": length,
            "sha256": (assets / (name + ".sha256")).read_text(encoding="ascii").split()[0],
            "parts": stage_preview.piece_hashes(paths, bundle.PART),
            "samples": stage_preview.range_samples(paths, length, bundle.PART),
        }
    # EFI boot selects the matching pinned image by length.
    bundle.entry(pins, True, "", candidate.VERSION)
    return pins


def prepare(root, output, *, split=False):
    if (output.exists() or output.is_symlink() or not output.parent.is_dir()
            or output.resolve().is_relative_to(downloads.ROOT.resolve())
            or output.resolve().is_relative_to(root.resolve())):
        raise ValueError("Choose a new directory outside the checkout and input, with an existing parent")
    files = inventory(root, split)
    keys = candidate.check_keys()
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        result = Path(tmp) / "result"
        assets = result / "assets"
        assets.mkdir(parents=True)
        if split:
            for name in sorted(files):
                shutil.copyfile(root / name, assets / name)
        else:
            for name in candidate.IMAGES:
                stage_preview.split(root / name, assets, bundle.PART, preview=False)
        keyring = Path(tmp) / "iso.gpg"
        keyring.write_bytes(keys["iso"])
        # Verify the bytes users will actually concatenate, not just the input list.
        links = downloads.table(assets, candidate.VERSION, keyring.resolve(), preview=False)
        pins = manifest(assets)
        pinfile = result / f"images-{candidate.VERSION}.json"
        pinfile.write_text(json.dumps(pins, indent=2) + "\n", encoding="utf-8", newline="\n")
        (result / "downloads.md").write_text(links + "\n", encoding="utf-8", newline="\n")
        checks = []
        for path in sorted(result.rglob("*")):
            if path.is_file():
                with path.open("rb") as stream:
                    digest = hashlib.file_digest(stream, "sha256").hexdigest()
                checks.append(f"{digest}  {path.relative_to(result).as_posix()}\n")
        (result / "SHA256SUMS").write_text("".join(checks), encoding="ascii", newline="\n")
        result.rename(output)
    return pins


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--signed-images", type=Path, help="two ISOs with .sha256 and .sig files")
    source.add_argument("--signed-parts", type=Path, help="two sets of .iso.partN with .sha256 and .sig")
    parser.add_argument("output", type=Path, help="new directory outside the checkout")
    args = parser.parse_args()
    try:
        prepare(args.signed_images or args.signed_parts, args.output, split=args.signed_parts is not None)
    except (OSError, ValueError, subprocess.SubprocessError) as exc:
        parser.exit(1, f"Arch media verification failed: {exc}\n")
    print(f"Verified {candidate.VERSION}. Review {args.output} before approving the downloader manifest.")


if __name__ == "__main__":
    main()
