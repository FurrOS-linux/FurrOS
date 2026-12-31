#!/usr/bin/env python3
"""Verify and stage native pacman and APT feeds for the same preview as the ISOs."""
import argparse
import gzip
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

from migration import channel_46 as channel
from verify_repository_index import describe_index

HERE = Path(__file__).resolve().parent
MANIFEST = HERE / f"update-assets-{channel.TARGET}.json"
ARCH_INPUTS = HERE / f"arch-inputs-{channel.TARGET}.json"
BASE = {"furros-" + module for module in
        ("branding", "academy", "wallpapers", "keyring", "staya", "drivers")} | {"furrboot"}
ARCH = BASE | {"furros-mirrorlist", "nvidia-580xx-utils", "lib32-nvidia-580xx-utils", "nvidia-580xx-dkms"}
WALLPAPER_PLAYERS = {"plasma6-wallpapers-smart-video-wallpaper-reborn", "mpvpaper", "xwinwrap-git"}
PACMAN = {"furros.db", "furros.db.sig", "furros.files", "furros.files.sig", "furros.gpg", "furros.fingerprint"}
APT = {"InRelease", "Release", "Release.gpg", "Packages", "Packages.gz", "furros-archive-keyring.gpg"}


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def check_names(base, names, *, require_wallpaper_players=False):
    names = set(names)
    if base == "arch":
        packages = {n for n in names if n.endswith(".pkg.tar.zst")}
        require(names == PACMAN | packages | {n + ".sig" for n in packages},
                "Unexpected pacman file or missing detached signature")
        # Inspect the package metadata separately. These checks also run in
        # the publishing job before it accepts names from the checkout.
        matches = [re.fullmatch(r"([a-z0-9-]+)-r?[0-9][0-9a-z.]*-[0-9]+-(?:any|x86_64)\.pkg\.tar\.zst", n)
                   for n in packages]
        # Existing pinned inputs can predate the wallpaper packages.
        player_present = any(match and match[1] in WALLPAPER_PLAYERS for match in matches)
        required = ARCH | WALLPAPER_PLAYERS if require_wallpaper_players or player_present else ARCH
    elif base == "ubuntu":
        packages = {n for n in names if n.endswith(".deb")}
        require(names == APT | packages, "Unexpected APT file or incomplete index")
        matches = [re.fullmatch(r"([a-z0-9-]+)_1\.0\.[0-9]{12}_(?:all|amd64)\.deb", n)
                   for n in packages]
        required = BASE
    else:
        raise ValueError("Unknown distribution")
    require(len(packages) == len(required) and all(matches)
            and {m[1] for m in matches} == required, f"Unexpected {base} package set")


def verify_key(path):
    listing = subprocess.check_output(["gpg", "--batch", "--with-colons", "--show-keys", str(path)],
                                      text=True, timeout=30)
    keys = [r.split(":") for r in listing.splitlines() if r.startswith("pub:")]
    fingerprints = [r.split(":")[9] for r in listing.splitlines() if r.startswith("fpr:")]
    require(len(keys) == 1 and fingerprints and fingerprints[0] == channel.SIGNER,
            "The repository signing certificate does not match the release key")


def verify_arch(root, *, target=channel.TARGET):
    key = root / "furros.gpg"
    verify_key(key)
    require((root / "furros.fingerprint").read_text().strip() == channel.SIGNER, "Wrong pacman key")
    packages = sorted(p.name for p in root.glob("*.pkg.tar.zst"))
    for name in ["furros.db", "furros.files", *packages]:
        channel.verify(key, [root / (name + ".sig"), root / name])
    subprocess.run([sys.executable, "-I", str(HERE / "verify_repository_index.py"), *packages],
                   check=True, cwd=root)
    index, _ = describe_index(root / "furros.db")
    owner = "furros-core" if target in {"1.0-beta.4.7", "1.0-beta.4.7-rc2", "1.0-beta5"} else "furros-branding"
    archive, = [name for name, metadata in index.items() if metadata["%NAME%"] == owner]
    marker = subprocess.check_output(
        ["bsdtar", "-xOf", str(root / archive), "usr/share/furros/build-version"],
        text=True, timeout=30,
    )
    require(marker.strip() == target, f"The {owner} package is for a different release")


def check_release_text(detached, inline):
    # gpgv may include a final cleartext separator after the signed bytes.
    require(detached.endswith(b"\n") and inline in (detached, detached + b"\n"),
            "APT detached and inline metadata disagree")


def verify_ubuntu(root):
    key = root / "furros-archive-keyring.gpg"
    verify_key(key)
    release = root / "Release"
    channel.verify(key, [root / "Release.gpg", release])
    with tempfile.TemporaryDirectory() as tmp:
        plain = Path(tmp) / "Release"
        channel.verify(key, ["--output", plain, root / "InRelease"])
        check_release_text(release.read_bytes(), plain.read_bytes())
    index = (root / "Packages").read_bytes()
    channel.verify_apt_index(release.read_text(), index)
    compressed = root / "Packages.gz"
    require(gzip.decompress(compressed.read_bytes()) == index, "Inconsistent compressed APT index")
    sha256 = release.read_text().partition("\nSHA256:\n")[2].split("\n", 12)
    require([digest(compressed), str(compressed.stat().st_size), compressed.name]
            in [line.split() for line in sha256 if line.startswith(" ")], "Wrong compressed APT digest")
    entries = set()
    for paragraph in index.decode().strip().split("\n\n"):
        row = dict(line.split(": ", 1) for line in paragraph.splitlines()
                   if not line.startswith(" ") and ": " in line)
        name = row["Filename"].removeprefix("./")
        require(name == f"{row['Package']}_{row['Version']}_{row['Architecture']}.deb" and
                name not in entries and name == Path(name).name and row["Package"] in BASE,
                "Duplicate or invalid Debian package path")
        package = root / name
        require(str(package.stat().st_size) == row["Size"] and digest(package) == row["SHA256"],
                f"Debian package does not match signed index: {name}")
        entries.add(name)
    require(entries == {p.name for p in root.glob("*.deb")}, "Incomplete APT feed")


def pins(data, tag):
    require(tag == channel.preview_tag() == data.get("tag"), "Unexpected native update release tag")
    require(set(data) == {"tag", "arch", "ubuntu"}, "Incomplete release feeds")
    expected = {}
    for base in ("arch", "ubuntu"):
        require(isinstance(data[base], dict), "Invalid feed metadata")
        check_names(base, data[base])
        for name, value in data[base].items():
            require(name not in expected and re.fullmatch(r"[a-f0-9]{64}", value),
                    f"Ambiguous update asset or invalid digest: {name}")
            expected[name] = "sha256:" + value
    return expected


def arch_archives(tag):
    data = json.loads(ARCH_INPUTS.read_bytes())
    require(data.get("tag") == tag == channel.preview_tag(), "Wrong Arch snapshot tag")
    suffix = tag.removeprefix("v1.0-beta.")
    names = {f"arch-{edition}-{suffix}.tar" for edition in ("lite", "offline")}
    archives = data.get("archives")
    lite = data.get("lite_indexes")
    require(isinstance(lite, dict) and set(lite) == {"furros.db", "furros.db.sig", "furros.files",
                                                   "furros.files.sig"} and
            all(isinstance(value, str) and re.fullmatch(r"[a-f0-9]{64}", value)
                for value in lite.values()), "Missing or invalid Lite index pins")
    require(isinstance(archives, dict) and set(archives) == names and
            all(isinstance(value, str) and re.fullmatch(r"[a-f0-9]{64}", value)
                for value in archives.values()), "Missing or invalid Arch build snapshots")
    return archives


def expected_assets(tag):
    expected = pins(json.loads(MANIFEST.read_bytes()), tag)
    expected.update({name: "sha256:" + digest for name, digest in arch_archives(tag).items()})
    return expected


def stage(arch, ubuntu, destination):
    require(not destination.exists() and not destination.is_symlink()
            and not destination.resolve().is_relative_to(HERE.parent), "Choose a new directory outside Git")
    data = {"tag": channel.preview_tag()}
    with tempfile.TemporaryDirectory(dir=destination.parent) as tmp:
        output = Path(tmp) / "stage"
        for base, source, check in (("arch", arch, verify_arch), ("ubuntu", ubuntu, verify_ubuntu)):
            files = sorted(source.iterdir())
            check_names(base, [p.name for p in files], require_wallpaper_players=True)
            require(all(p.is_file() and not p.is_symlink() and p.stat().st_size for p in files),
                    "Only regular, nonempty files can be staged")
            directory = (output / "repo" / channel.TARGET / ("x86_64" if base == "arch" else "apt/amd64"))
            directory.mkdir(parents=True)
            for path in files:
                shutil.copyfile(path, directory / path.name)
            check(directory)
            data[base] = {p.name: digest(directory / p.name) for p in files}
        pins(data, data["tag"])
        (output / MANIFEST.name).write_text(json.dumps(data, indent=2, sort_keys=True) + "\n", encoding="ascii")
        output.rename(destination)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("arch", "ubuntu", "destination"):
        parser.add_argument(arg, type=Path)
    args = parser.parse_args()
    stage(args.arch.resolve(), args.ubuntu.resolve(), args.destination.absolute())
