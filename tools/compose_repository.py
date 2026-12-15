#!/usr/bin/env python3
"""Replace selected signed packages in a verified snapshot. The new indexes still need signing."""

import argparse
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

from staged_packages import archives, verify_revisions

TOOLS = Path(__file__).resolve().parent
REVOKED = TOOLS.parent / "profile/airootfs/usr/share/furros/revoked-signers"


def copy_pair(package, folder):
    if not re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9.+_:-]*\.pkg\.tar\.zst", package.name):
        raise ValueError(f"Unexpected package name: {package.name}")
    pair = (package, package.with_name(package.name + ".sig"))
    for path in pair:
        if path.is_symlink() or not path.is_file():
            raise ValueError(f"Expected regular file {path}")
    for path in pair:
        with path.open("rb") as source, (folder / path.name).open("xb") as target:
            shutil.copyfileobj(source, target)


def replacements(previous, changes):
    if not changes or changes.keys() - previous.keys():
        raise ValueError("A component update must replace existing packages")
    if all(previous[k][0] == update[0] for k, update in changes.items()):
        raise ValueError("No version changes")
    return {**previous, **changes}


def compose(base, updates, output, fingerprint):
    if output.exists() or output.is_symlink():
        raise ValueError("Choose a new destination")
    if not re.fullmatch("[0-9A-F]{40}", fingerprint):
        raise ValueError("Expected the pinned repository signing fingerprint")
    script = ["bash", str(TOOLS / "repository.sh")]
    pin = [fingerprint, str(REVOKED)]
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        work = Path(tmp)
        old, delta, new = work / "base", work / "delta", work / "candidate"
        subprocess.run([*script, "stage", str(base), *pin, str(old)], check=True)
        for directory in (delta, new):
            directory.mkdir()
            for item in ("furros.fingerprint", "furros.gpg"):
                shutil.copyfile(old / item, directory / item)
        for package in sorted(updates.glob("*.pkg.tar.zst")):
            copy_pair(package, delta)
        # Verify signatures with the known certificate before reading package metadata.
        subprocess.run([*script, "index", str(delta), *pin], check=True)
        verify_revisions(old, delta)
        combined = replacements(archives(old), archives(delta))
        for _, package in combined.values():
            copy_pair(package, new)
        subprocess.run([*script, "index", str(new), *pin], check=True)
        subprocess.run([sys.executable, str(TOOLS / "verify_repository_index.py"),
                        *sorted(p.name for p in new.glob("*.pkg.tar.zst"))], cwd=new, check=True)
        if output.exists() or output.is_symlink():
            raise ValueError("Destination appeared during assembly")
        new.rename(output)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base", type=Path)
    parser.add_argument("updates", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--fingerprint", required=True)
    args = parser.parse_args()
    try:
        compose(args.base.resolve(strict=True), args.updates.resolve(strict=True),
                args.output.absolute(), args.fingerprint.upper())
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(f"Cannot prepare updated repository: {error}")
    print("Candidate ready. Sign furros.db and furros.files, then run repository.sh stage before publication.")


if __name__ == "__main__":
    main()
