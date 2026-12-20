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
    ubuntu = image.startswith("furros-ubuntu-")
    prefix = image + (".ubuntu" if ubuntu else ".preview" if preview else "")
    count = None
    if preview and ((directory / image).exists() or any(directory.glob(image + ".part*"))):
        raise ValueError(f"Public ISO files in preview directory: {image}")
    for path in directory.glob(prefix + ".part*"):
        if ubuntu:
            match = re.fullmatch(r"\.part([1-9][0-9]{0,2})-of-([1-9][0-9]{0,2})", path.suffix)
            if not match or count not in (None, int(match[2])):
                raise ValueError(f"Invalid Ubuntu part count: {path.name}")
            count = int(match[2])
        else:
            match = re.fullmatch(r"\.part([1-9]\d*)", path.suffix)
        if not match or path.name != prefix + path.suffix or not path.is_file() or not path.stat().st_size:
            raise ValueError(f"Invalid ISO part: {path.name}")
        numbered[int(match[1])] = path
    if not numbered or count not in (None, len(numbered)) or sorted(numbered) != list(range(1, len(numbered) + 1)):
        raise ValueError(f"Missing parts for {image}")
    return [numbered[i] for i in sorted(numbered)]


def gpg_path(path):
    if os.name == "nt" and Path(path).is_absolute():
        # MSYS gpgv interprets the colon in a drive letter as a URL scheme.
        return "./" + Path(os.path.relpath(path)).as_posix()
    return str(path)


def verify(directory, image, keyring, preview=False):
    paths = parts(directory, image, preview)
    checksum = directory / (image + (".ubuntu.sha256" if image.startswith("furros-ubuntu-") else ".sha256"))
    signature = directory / (image + ".sig")
    expected, name = checksum.read_text(encoding="ascii").split()
    if name.removeprefix("*") != image or not re.fullmatch("[0-9a-f]{64}", expected):
        raise ValueError(f"Invalid manifest for {image}")
    digest = hashlib.sha256()
    # Check the concatenated stream itself, even when a full ISO is also present.
    with subprocess.Popen(["gpgv", "--keyring", gpg_path(keyring), gpg_path(signature), "-"],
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


def table(directory, version, keyring, preview=False, *, candidate=None):
    r4 = preview and version == "1.0-beta.4.3.2.1"
    tag = f"v{version}-r4" if r4 else f"v{version}"
    if candidate is not None:
        if not preview or r4 or not re.fullmatch(re.escape(tag) + r"-rc[1-9][0-9]{0,3}", candidate):
            raise ValueError("Invalid candidate tag for these images")
        tag = candidate
    url = f"https://github.com/FurrOS-linux/FurrOS/releases/download/{tag}/"
    rows = ["| ISO | Файлы |", "|---|---|"]
    editions = [("Lite", "furros"), ("Offline", "furros-offline")]
    if version in ("1.0-beta.4.5", "1.0-beta.4.6"):
        editions = [("Ubuntu LTS", "furros-ubuntu"), ("Arch Lite", "furros"), ("Arch Offline", "furros-offline")]
    for edition, prefix in editions:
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
    parser.add_argument("--tag", help="Release candidate tag for the download links")
    args = parser.parse_args()
    keyring = args.keyring.resolve(strict=True)
    print(table(args.directory, (ROOT / "VERSION").read_text().strip(), keyring,
                preview=args.preview, candidate=args.tag))
