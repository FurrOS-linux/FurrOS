"""Generate the download table from the staged, split ISO files."""
import argparse
import hashlib
import os
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]


def parts(directory, image, preview=False):
    numbered = {}
    prefix = image + (".preview" if preview else "")
    if preview and ((directory / image).exists() or any(directory.glob(image + ".part*"))):
        raise ValueError(f"Public ISO files in preview directory: {image}")
    for path in directory.glob(prefix + ".part*"):
        match = re.fullmatch(r"\.part([1-9]\d*)", path.suffix)
        if not match or path.name != prefix + path.suffix or not path.is_file() or not path.stat().st_size:
            raise ValueError(f"Invalid ISO part: {path.name}")
        numbered[int(match[1])] = path
    if not numbered or sorted(numbered) != list(range(1, len(numbered) + 1)):
        raise ValueError(f"Missing parts for {image}")
    return [numbered[i] for i in sorted(numbered)]


def verify(directory, image, keyring, preview=False):
    paths = parts(directory, image, preview)
    checksum = directory / (image + ".sha256")
    signature = directory / (image + ".sig")
    expected, name = checksum.read_text(encoding="ascii").split()
    if name.removeprefix("*") != image or not re.fullmatch("[0-9a-f]{64}", expected):
        raise ValueError(f"Invalid manifest for {image}")
    digest = hashlib.sha256()
    # Check the concatenated stream itself, even when a full ISO is also present.
    with subprocess.Popen(["gpgv", "--keyring", str(keyring), str(signature), "-"],
                          stdin=subprocess.PIPE) as verifier:
        with verifier.stdin:
            for path in paths:
                with path.open("rb") as stream:
                    while chunk := stream.read(1024 * 1024):
                        digest.update(chunk)
                        verifier.stdin.write(chunk)
    if verifier.returncode or digest.hexdigest() != expected:
        raise ValueError(f"Verification failed for {image}")
    return paths + [checksum, signature]


def table(directory, version, keyring, preview=False):
    r4 = preview and version == "1.0-beta.4.3.2.1"
    tag = f"v{version}-r4" if r4 else f"v{version}"
    url = f"https://github.com/FurrOS-linux/FurrOS/releases/download/{tag}/"
    rows = ["| ISO | Файлы |", "|---|---|"]
    for edition, prefix in [("Lite", "furros"), ("Offline", "furros-offline")]:
        if r4 and edition == "Lite":
            continue
        image = f"{prefix}-{version}-x86_64.iso"
        files = verify(directory, image, keyring, preview)
        links = [f"[{path.suffix[1:]}]({url}{path.name})" for path in files]
        rows.append(f"| {edition} | {' · '.join(links)} |")
    return "\n".join(rows)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--keyring", type=Path, required=True, help="Independently verified ISO keyring")
    parser.add_argument("--preview", action="store_true", help="Verify .iso.preview.partN downloads")
    args = parser.parse_args()
    keyring = args.keyring.resolve(strict=True)
    if os.name == "nt":
        # MSYS gpgv interprets the colon in a drive letter as a URL scheme.
        keyring = "./" + Path(os.path.relpath(keyring)).as_posix()
    print(table(args.directory, (ROOT / "VERSION").read_text().strip(), keyring, preview=args.preview))
