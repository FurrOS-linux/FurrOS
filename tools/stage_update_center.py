#!/usr/bin/env python3
"""Stage Control Center launchers and update UI for both Live and installed systems."""

import argparse
from pathlib import Path
import tempfile


def stage(root):
    root = root.resolve(strict=True)
    if not root.is_dir() or root == root.parent:
        raise ValueError("Specify a staged ISO root directory.")

    assets = Path(__file__).resolve().parents[1] / "src/update-center"
    for source, relative, mode in (
        ("furros-control-center.desktop", "usr/share/applications/furros-control-center.desktop", 0o644),
        ("center.py", "usr/lib/furros/update-center/center.py", 0o755),
        ("release_channel.py", "usr/lib/furros/update-center/release_channel.py", 0o755),
        ("furros-update-center.desktop", "usr/share/applications/furros-update-center.desktop", 0o644),
    ):
        destination = root / relative
        if destination.resolve() != destination:
            raise ValueError(f"Unsafe staged path {relative}")
        destination.parent.mkdir(parents=True, exist_ok=True)
        contents = (assets / source).read_text(encoding="utf-8")
        with tempfile.TemporaryDirectory(dir=destination.parent) as temp:
            path = Path(temp) / source
            path.write_text(contents, encoding="utf-8", newline="\n")
            path.chmod(mode)
            path.replace(destination)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    args = parser.parse_args()
    try:
        stage(args.root)
    except (OSError, ValueError) as error:
        parser.exit(1, f"{error}\n")
