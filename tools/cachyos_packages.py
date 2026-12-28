"""Check the CachyOS package pair against the FurrOS build recipe."""
import argparse
import hashlib
from pathlib import Path
import re
import shutil
import subprocess

CHECKOUT = Path(__file__).resolve().parents[1]
KERNEL = "linux-cachyos"
HEADERS = "linux-cachyos-headers"
PACKAGES = (KERNEL, HEADERS)


def recipe(checkout=CHECKOUT):
    return checkout / "kernel/linux-cachyos/PKGBUILD"


def version(checkout=CHECKOUT):
    text = recipe(checkout).read_text(encoding="utf-8")
    fields = [re.findall(rf"^{key}=({pattern})$", text, re.MULTILINE)
              for key, pattern in (("_major", r"[0-9]+\.[0-9]+"), ("_minor", "[0-9]+"), ("pkgrel", "[0-9]+"))]
    if any(len(values) != 1 for values in fields):
        raise ValueError("Ambiguous CachyOS build version")
    return f"{fields[0][0]}.{fields[1][0]}-{fields[2][0]}"


def expected_names(checkout=CHECKOUT):
    release = version(checkout)
    return {f"{name}-{release}-x86_64.pkg.tar.zst" for name in PACKAGES}


def metadata(path, member):
    output = subprocess.check_output(["bsdtar", "-xOqf", str(path), member], timeout=120)
    return output.decode("utf-8").splitlines()


def validate(directory, checkout=CHECKOUT):
    release = version(checkout)
    digest = hashlib.sha256(recipe(checkout).read_bytes()).hexdigest()
    files = []
    for name in PACKAGES:
        filename = f"{name}-{release}-x86_64.pkg.tar.zst"
        path = directory / filename
        if (list(directory.glob(name + "-[0-9]*.pkg.tar.zst")) != [path]
                or path.is_symlink() or not path.is_file()):
            raise ValueError(f"Expected just one {filename} in {directory}")
        info = metadata(path, ".PKGINFO")
        build = metadata(path, ".BUILDINFO")
        for key, value in [("pkgname", name), ("pkgbase", KERNEL), ("arch", "x86_64"), ("pkgver", release)]:
            if [r for r in info if r.startswith(key + " = ")] != [f"{key} = {value}"]:
                raise ValueError(f"Wrong {key} for {filename}")
        if [r for r in build if r.startswith("pkgbuild_sha256sum = ")] != [f"pkgbuild_sha256sum = {digest}"]:
            raise ValueError(f"{filename} was built from a different CachyOS recipe")
        if name == HEADERS and f"depend = {KERNEL}" not in info:
            raise ValueError("Missing CachyOS kernel dependency in headers")
        files.append(path)
    return files


def stage(directory, target):
    pair = validate(directory)
    for name in PACKAGES:
        if any(target.glob(name + "-[0-9]*.pkg.tar.zst*")):
            raise FileExistsError(f"Destination already contains {name} files")
    created = []
    try:
        for path in pair:
            output = target / path.name
            with path.open("rb") as source, output.open("xb") as dest:
                created.append(output)
                shutil.copyfileobj(source, dest)
        validate(target)
    except (OSError, ValueError, subprocess.SubprocessError):
        for path in created:
            path.unlink(missing_ok=True)
        raise


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--stage", type=Path)
    args = parser.parse_args()
    try:
        if args.stage:
            stage(args.directory, args.stage)
        else:
            validate(args.directory)
    except (ValueError, OSError, subprocess.SubprocessError) as error:
        raise SystemExit(f"{error}. Build the kernel and headers with kernel/linux-cachyos/PKGBUILD first.")
