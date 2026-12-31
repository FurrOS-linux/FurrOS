"""Verify the paired Arch repositories and freeze the exact inputs for FurrOS 4.7."""
import argparse
import json
from pathlib import Path
import re
import tarfile
import tempfile

import cachyos_packages as cachy
import update_feeds as feeds

import target_47 as target

TARGET = target.VERSION
TAG = "v" + TARGET
MANIFEST = Path(__file__).with_name("arch-inputs-" + TARGET + ".json")
DRIVERS = {"lib32-nvidia-580xx-utils", "nvidia-580xx-utils", "nvidia-580xx-dkms"}
PLAYERS = {"mpvpaper", "xwinwrap-git", "plasma6-wallpapers-smart-video-wallpaper-reborn"}
COMPONENTS = {"furros-core", "furros-control-center", "furros-update", "furros-report", "furros-desktop"}
SHARED = (feeds.ARCH - DRIVERS) | PLAYERS | COMPONENTS | set(cachy.PACKAGES)
INDEXES = {"furros.db", "furros.files", "furros.db.sig", "furros.files.sig"}
EDITIONS = ("lite", "offline")
PACKAGE = re.compile(r"([a-z0-9-]+)-([0-9r][a-zA-Z0-9.+_]*-[0-9]+)-(?:any|x86_64)\.pkg\.tar\.zst")


def check_names(edition, files):
    if edition not in EDITIONS:
        raise ValueError("Unknown Arch edition")
    expected = SHARED | (DRIVERS if edition == "offline" else set())
    packages = {name for name in files if name.endswith(".pkg.tar.zst")}
    if set(files) != feeds.PACMAN | packages | {name + ".sig" for name in packages}:
        raise ValueError("Unexpected repository entry or missing signature")
    versions = {}
    for name in packages:
        match = PACKAGE.fullmatch(name)
        if not match or match[1] not in expected or match[1] in versions:
            raise ValueError(f"Unknown or duplicate Arch package: {name}")
        versions[match[1]] = match[2]
    if versions.keys() != expected:
        raise ValueError(f"Missing packages in {edition}: {sorted(expected - versions.keys())}")
    if not cachy.expected_names().issubset(packages):
        raise ValueError("Expected matching x86_64 CachyOS kernel and headers built for this release")
    if edition == "offline" and len({versions[n].rsplit("-", 1)[0] for n in DRIVERS}) != 1:
        raise ValueError("NVIDIA packages must be from the same upstream release")
    for package in sorted(p for p in expected if p.startswith("furros-")):
        meta = json.loads((feeds.HERE.parent / "packages/staged" / (package + ".json")).read_bytes())
        if versions[package] != f"{meta['pkgver']}-{meta['pkgrel']}":
            raise ValueError(f"Wrong revision of {package}")


def archive_name(edition):
    return f"arch-{edition}-{target.LABEL}.tar"


def validate(data):
    if set(data) != {"tag", *EDITIONS} or data["tag"] != TAG:
        raise ValueError("Wrong Arch release or missing edition")
    for edition in EDITIONS:
        row = data[edition]
        if (set(row) != {"sha256", "size", "files"} or type(row["size"]) is not int
                or not 0 < row["size"] <= 2 * 1024**3 or not isinstance(row["files"], dict)):
            raise ValueError("Invalid archive description")
        check_names(edition, row["files"])
        for digest in [row["sha256"], *row["files"].values()]:
            if not isinstance(digest, str) or not re.fullmatch("[0-9a-f]{64}", digest):
                raise ValueError("Invalid Arch release digest")
    offline = data["offline"]["files"]
    for name, digest in data["lite"]["files"].items():
        if name not in INDEXES and offline.get(name) != digest:
            raise ValueError(f"Inconsistent Lite and Offline release file: {name}")
    return data


def write_archive(root, edition, out):
    files = sorted(p.name for p in root.iterdir() if p.name not in {"furros.db.tar.zst", "furros.files.tar.zst"})
    check_names(edition, files)
    if any((root / name).is_symlink() or not (root / name).is_file() for name in files):
        raise ValueError("Expected a flat copy of the signed repository")
    feeds.verify_arch(root, target=TARGET)
    cachy.validate(root)
    hashes = {name: feeds.digest(root / name) for name in files}
    archive = out / archive_name(edition)
    with tarfile.open(archive, "x:", format=tarfile.GNU_FORMAT) as tar:
        for name in files:
            header = tarfile.TarInfo(name)
            with (root / name).open("rb") as file:
                header.size = (root / name).stat().st_size
                tar.addfile(header, file)
    return dict(sha256=feeds.digest(archive), size=archive.stat().st_size, files=hashes)


def stage(lite, offline, destination):
    if destination.exists() or destination.is_symlink():
        raise FileExistsError(destination)
    with tempfile.TemporaryDirectory(dir=destination.parent) as tmp:
        out = Path(tmp) / "ready"
        out.mkdir()
        data = {"tag": TAG}
        for edition, root in zip(EDITIONS, (lite, offline)):
            data[edition] = write_archive(root, edition, out)
        validate(data)
        (out / MANIFEST.name).write_text(json.dumps(data, sort_keys=True, indent=2) + "\n", encoding="ascii")
        out.rename(destination)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("lite", type=Path)
    parser.add_argument("offline", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    stage(args.lite.resolve(), args.offline.resolve(), args.destination)
