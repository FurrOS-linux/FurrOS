#!/usr/bin/env python3
"""Check the Live build, the packaged updater and the optional FurrBoot payload."""

import argparse
import base64
from gettext import GNUTranslations
import hashlib
from io import BytesIO
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
from urllib.parse import urlsplit
from urllib.request import HTTPRedirectHandler, build_opener

from verify_repository_index import describe_index

CHECKOUT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(CHECKOUT / "tools/furros_data"))
from repo_urls import read_mirrorlist  # noqa: E402

SHARE = "usr/share/furros"
VERSION = f"{SHARE}/build-version"
REPOSITORY_VERSION = f"{SHARE}/repository-version"
REPO = f"{SHARE}/repo"
BACKEND = "usr/lib/furros/installer/furros-installer-backend"
CENTER_EXE = "usr/local/bin/furros-control-center"
CENTER_SOURCES = {
    **{f"usr/share/applications/{p.name}": f"src/update-center/{p.name}"
       for p in (Path(__file__).resolve().parents[1] / "src/update-center").glob("furros-section-*.desktop")},
    "usr/share/applications/furros-control-center.desktop": "src/update-center/furros-control-center.desktop",
    "usr/share/applications/furros-update-center.desktop": "src/update-center/furros-update-center.desktop",
    "usr/lib/furros/update-center/center.py": "src/update-center/center.py",
    "etc/pacman.d/hooks/05-furros-snapshot.hook": "profile/airootfs/etc/pacman.d/hooks/05-furros-snapshot.hook",
    "usr/lib/furros/snapshot-before-upgrade": "profile/airootfs/usr/lib/furros/snapshot-before-upgrade",
}
CENTER_FILES = (CENTER_EXE, *CENTER_SOURCES)
RELEASE_CHANNEL = "usr/lib/furros/update-center/release_channel.py"
LIVE_PROGRAMS = (
    CENTER_EXE, "usr/lib/furros/update-center/center.py", "usr/lib/furros/snapshot-before-upgrade",
    "usr/local/bin/furros-brand", "usr/local/bin/furros-update", "usr/local/bin/furros-installer",
    BACKEND, "usr/local/bin/furros-liveuser",
    "usr/local/bin/furros-academy", "usr/local/bin/furros-drivers",
)


def verify_live_modes(root):
    for name in LIVE_PROGRAMS:
        path = root / name
        if path.is_symlink() or not path.is_file() or path.stat().st_mode & 0o111 != 0o111:
            raise ValueError(f"Missing executable mode on {name}")


def managed_center(version):
    """Release 4.6 is the first with the native center in the signed package."""
    numbers = version.removeprefix("1.0-beta.").split(".")
    return len(numbers) >= 2 and all(n.isdigit() for n in numbers[:2]) and tuple(map(int, numbers[:2])) >= (4, 6)


BRANDING_FILES = (
    "usr/local/bin/furros-brand",
    "usr/local/bin/furros-update",
    "etc/furros/bashrc",
    "etc/pacman.d/hooks/60-furros-branding.hook",
    "etc/systemd/user/furros-update-check.service",
    "etc/systemd/user/furros-update-check.timer",
)
LOCALES = tuple(
    f"usr/share/locale/{lang}/LC_MESSAGES/furros-update.mo" for lang in ("es", "pl", "ru")
)
GERMAN = "usr/share/locale/de/LC_MESSAGES/furros-update.mo"
FURRBOOT_FILES = {
    "usr/bin/furrboot-install": "furrboot-install",
    "usr/bin/furrboot-update": "furrboot-update",
    "usr/bin/furrboot-theme": "furrboot-theme",
    "usr/lib/furrboot/drivers/btrfs_x64.efi": "btrfs_x64.efi",
    "usr/lib/furrboot/limine/furros.png": "limine-furros.png",
    "usr/share/libalpm/hooks/95-furrboot.hook": "95-furrboot.hook",
    "usr/share/libalpm/hooks/96-furrboot-limine.hook": "96-furrboot-limine.hook",
    "usr/lib/snapper/plugins/50-furrboot": "50-furrboot.snapper-plugin",
    "usr/lib/systemd/system/furrboot-update.service": "furrboot-update.service",
    ".INSTALL": "furrboot.install",
}
FURRBOOT_EFI = "usr/lib/furrboot/furrboot.efi"
PROJECT_HOSTS = {"furros.xyz", "furros.online", "furros.ru"}
UPDATE_INDEX = ("furros.db", "furros.db.sig")
PACKAGE_INPUTS = ("furros-branding", "furros-mirrorlist", "furrboot")
REPO_METADATA = ("furros.fingerprint", "furros.gpg", *UPDATE_INDEX, "furros.files", "furros.files.sig")
INSTALL_ARCHIVES = ("furros-*.pkg.tar.zst*", "furrboot-*.pkg.tar.zst*")


def digest(path, algorithm="sha256"):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, algorithm).hexdigest()


def read_nonempty(path):
    data = path.read_bytes()
    if not data:
        raise ValueError(f"{path} is empty")
    return data


def package_file(archive, member, optional=False):
    process = subprocess.run(
        ["bsdtar", "-xOf", str(archive), member], capture_output=True, check=False,
    )
    if process.returncode or not process.stdout:
        if optional:
            return None
        raise ValueError(f"{archive.name} has no readable {member}")
    return process.stdout


def package(repo, name, optional=False):
    archives = sorted(repo.glob(f"{name}-[0-9r]*.pkg.tar.zst"))
    signatures = sorted(repo.glob(f"{name}-[0-9r]*.pkg.tar.zst.sig"))
    if optional and not archives and not signatures:
        return None
    if (len(archives) != 1
            or signatures != [archives[0].with_name(archives[0].name + ".sig")]
            or not all(p.is_file() and not p.is_symlink() for p in [*archives, *signatures])):
        raise ValueError(f"Expected one {name} archive and its corresponding signature")
    return archives[0]


def check_index_package(index, archive, name, checksum):
    metadata = index.get(archive.name)
    if metadata is None or metadata.get("%NAME%") != name or metadata.get("%SHA256SUM%") != checksum:
        raise ValueError(f"Embedded repository index does not match {archive.name}")
    try:
        index_signature = base64.b64decode(metadata.get("%PGPSIG%", ""), validate=True)
    except ValueError as error:
        raise ValueError(f"Invalid index signature data for {archive.name}") from error
    signature = read_nonempty(archive.with_name(archive.name + ".sig"))
    if signature != index_signature:
        raise ValueError(f"Embedded index has a different signature for {archive.name}")


def pkginfo(archive, key):
    rows = package_file(archive, ".PKGINFO").decode("utf-8").splitlines()
    prefix = f"{key} = "
    values = [row.removeprefix(prefix) for row in rows if row.startswith(prefix)]
    if len(values) != 1 or not values[0]:
        raise ValueError(f"{archive.name}: expected one {key} in .PKGINFO")
    return values[0]


def expected_furrboot_version(sources):
    contents = (sources / "PKGBUILD").read_text(encoding="utf-8")
    keys = [re.findall(rf"^{key}=([0-9][0-9.]*)$", contents, re.MULTILINE) for key in ("pkgver", "pkgrel")]
    if not all(len(matches) == 1 for matches in keys):
        raise ValueError("Could not read the intended FurrBoot version from PKGBUILD")
    return "-".join(matches[0] for matches in keys)


def inspect_furrboot(archive, checkout, expected_efi):
    sources = checkout / "bootloader/furros"
    version = pkginfo(archive, "pkgver")
    expected = expected_furrboot_version(sources)
    if version != expected or pkginfo(archive, "arch") != "x86_64":
        raise ValueError(f"FurrBoot package version/architecture is stale. Expected {expected} for x86_64")
    for member, source in FURRBOOT_FILES.items():
        wanted = read_nonempty(sources / source)
        if source != "btrfs_x64.efi" and source != "limine-furros.png":
            wanted = wanted.replace(b"\r\n", b"\n")
        if package_file(archive, member) != wanted:
            raise ValueError(f"FurrBoot package has stale {member}")
    efi = package_file(archive, FURRBOOT_EFI)
    if not efi.startswith(b"MZ"):
        raise ValueError("FurrBoot package does not contain a PE/COFF EFI image")
    if expected_efi is not None and efi != read_nonempty(expected_efi):
        raise ValueError("FurrBoot package contains a different EFI file from the tested build")
    return {"package_version": version, "efi_sha256": hashlib.sha256(efi).hexdigest()}


class HTTPSOnly(HTTPRedirectHandler):
    def redirect_request(self, request, fp, code, message, headers, newurl):
        if urlsplit(newurl).scheme != "https":
            raise ValueError("The package mirror redirected to a non-HTTPS URL")
        return super().redirect_request(request, fp, code, message, headers, newurl)


def check_published(repo, mirrors):
    if not mirrors:
        raise ValueError("The embedded mirrorlist has no published HTTPS repositories")
    opener = build_opener(HTTPSOnly())
    for mirror in mirrors:
        for index in UPDATE_INDEX:
            url = f"{mirror}/{index}"
            reference = read_nonempty(repo / index)
            try:
                with opener.open(url, timeout=15) as response:
                    actual = response.read(len(reference) + 1)
            except OSError as error:
                raise ValueError(f"Published repository unavailable at {url}: {error}") from error
            if actual != reference:
                raise ValueError(f"Published {url} differs from the signed index inside the ISO")


def arch_mirror_counts(conf, mirrorlist):
    """Check effective sources, including legacy inline Server overrides."""
    sections = {}
    section = None
    for raw in conf.splitlines():
        line = raw.partition("#")[0].strip()
        if line.startswith("[") and line.endswith("]"):
            section = line[1:-1]
            sections.setdefault(section, [])
        elif section and line:
            if re.fullmatch(r"Include\s*=\s*/etc/pacman.d/mirrorlist", line):
                sections[section].extend(mirrorlist.splitlines())
            else:
                sections[section].append(line)
    counts = {}
    for repo in ("core", "extra", "multilib"):
        if repo == "multilib" and repo not in sections:
            continue
        hosts = set()
        for row in sections.get(repo, []):
            key, _, value = row.partition("#")[0].partition("=")
            url = urlsplit(value.strip())
            if key.strip() == "Server" and url.scheme == "https" and url.hostname and "$repo" in url.path:
                hosts.add(url.hostname)
        if len(hosts) < 3:
            raise ValueError(f"Too few distinct HTTPS mirrors for [{repo}]: {len(hosts)}")
        counts[repo] = len(hosts)
    return counts


def verify_checkout(live, checkout):
    if CENTER_EXE in live:
        for name, source in CENTER_SOURCES.items():
            if live[name] != read_nonempty(checkout / source).replace(b"\r\n", b"\n"):
                raise ValueError(f"Control Center payload {name} differs from the release checkout")
    for name in BRANDING_FILES:
        expected = read_nonempty(checkout / "profile/airootfs" / name).replace(b"\r\n", b"\n")
        if live[name] != expected:
            raise ValueError(f"Live payload {name} differs from the release checkout")
    for name in (*LOCALES, GERMAN):
        if name == GERMAN and name not in live:
            continue
        lang = name.split("/")[3]
        source = checkout / "src/update/locale" / f"{lang}.po"
        expected = subprocess.check_output(["msgfmt", "--check-format", "-o", "-", str(source)])
        if GNUTranslations(BytesIO(live[name]))._catalog != GNUTranslations(BytesIO(expected))._catalog:
            raise ValueError(f"Live translation {name} differs from the release checkout")


def inspect(root, version, repository_version=None, *, checkout=CHECKOUT, repository="any",
            require_furrboot=False, expected_efi=None, published=False, against_checkout=False):
    image_version = read_nonempty(root / VERSION).decode("utf-8").strip()
    if image_version != version:
        raise ValueError(f"Live version {image_version} differs from expected {version}")
    os_release = read_nonempty(root / "etc/os-release").decode("utf-8")
    if f'VERSION_ID="{version}"' not in os_release.splitlines():
        raise ValueError("Live os-release and build-version disagree")
    repository_field = root / REPOSITORY_VERSION
    declared_version = (read_nonempty(repository_field).decode("utf-8").strip()
                        if repository_field.is_file() else image_version)
    expected_repository = repository_version or version
    if declared_version != expected_repository:
        raise ValueError(f"Repository pin {declared_version} differs from expected {expected_repository}")
    added = (*CENTER_FILES, GERMAN) if managed_center(version) else ()
    channel = (RELEASE_CHANNEL,) if (
        (root / RELEASE_CHANNEL).exists()
        or against_checkout and (checkout / "src/update-center/release_channel.py").is_file()
    ) else ()
    live_paths = (*BRANDING_FILES, *LOCALES, *added, *channel)
    live = {name: read_nonempty(root / name) for name in live_paths}
    if CENTER_EXE in live:
        if not live[CENTER_EXE].startswith(b"\x7fELF\x02\x01") or live[CENTER_EXE][18:20] != b"\x3e\x00":
            raise ValueError("Control Center must be an x86_64 Linux executable")
        for name in (CENTER_EXE, "usr/lib/furros/update-center/center.py", "usr/lib/furros/snapshot-before-upgrade"):
            if not (root / name).stat().st_mode & 0o111:
                raise ValueError(f"Missing executable mode on {name}")
    if against_checkout:
        verify_checkout(live, checkout)
        if channel and live[RELEASE_CHANNEL] != read_nonempty(
            checkout / "src/update-center/release_channel.py"
        ).replace(b"\r\n", b"\n"):
            raise ValueError("The Live updater channel selector differs from the release checkout")
        mirror_path = Path("etc/pacman.d/mirrorlist")
        source_mirrors = checkout / "profile/airootfs" / mirror_path
        if source_mirrors.is_file() and not set(source_mirrors.read_bytes().splitlines()) <= set(
            read_nonempty(root / mirror_path).splitlines()
        ):
            raise ValueError("The Live Arch mirrorlist is missing the configured fallback mirrors")
    if channel and not (root / RELEASE_CHANNEL).stat().st_mode & 0o111:
        raise ValueError("The Live updater channel selector is not executable")
    report = {
        "live_version": image_version,
        "repository_version": declared_version,
        "live_sha256": {name: hashlib.sha256(data).hexdigest() for name, data in live.items()},
    }

    if against_checkout and managed_center(version):
        report["arch_mirror_hosts"] = arch_mirror_counts(
            read_nonempty(root / "etc/pacman.conf").decode(),
            read_nonempty(root / "etc/pacman.d/mirrorlist").decode())
        if b"noautofs" not in live["usr/local/bin/furros-update"]:
            raise ValueError("The Live updater lacks boot automount handling")
    repo = root / REPO
    has_repo = bool(list(repo.glob("*.pkg.tar.zst"))) or (repo / "furros.fingerprint").is_file()
    if not has_repo:
        if repository == "signed" or require_furrboot or expected_efi or published:
            raise ValueError("The ISO does not embed a signed FurrOS package repository")
        return {**report, "repository": "source"}
    if repository == "source":
        raise ValueError("The ISO unexpectedly embeds a FurrOS package repository")
    pin = read_nonempty(repo / "furros.fingerprint").strip()
    if not re.fullmatch(rb"[A-Fa-f0-9]{40}", pin):
        raise ValueError("Invalid FurrOS repository fingerprint")
    report["repository_signer"] = pin.decode("ascii").upper()
    read_nonempty(repo / "furros.gpg")
    indexes = [describe_index(repo / name) for name in ("furros.db", "furros.files")]
    for name in ("furros.db.sig", "furros.files.sig"):
        read_nonempty(repo / name)
    if indexes[0] != indexes[1]:
        raise ValueError("Embedded repository indexes disagree")

    selected = {name: package(repo, name, optional=name == "furrboot") for name in PACKAGE_INPUTS}
    packages = {}
    for name, archive in selected.items():
        if archive is None:
            if name in indexes[0][1]:
                raise ValueError(f"Embedded repository lists {name} without its archive")
            continue
        checksum = digest(archive)
        check_index_package(indexes[0][0], archive, name, checksum)
        packages[name] = {"artifact": archive.name, "sha256": checksum}

    branding = selected["furros-branding"]
    if managed_center(expected_repository) and not branding.name.endswith("-x86_64.pkg.tar.zst"):
        raise ValueError("The package containing Control Center must target x86_64")
    packaged_version = package_file(branding, VERSION).decode("utf-8").strip()
    if packaged_version != expected_repository:
        raise ValueError(f"Stale branding package installs {packaged_version}. Expected {expected_repository}")
    compatibility = expected_repository != image_version
    changes = [name for name, data in live.items()
               if package_file(branding, name, optional=compatibility) != data]
    if changes and expected_repository == image_version:
        raise ValueError("Live payload and furros-branding differ in " + ", ".join(changes))
    if changes and published:
        raise ValueError("Publishing requires the installed branding and updater to match the Live files")
    report.update(repository="signed", installed_version=packaged_version, packages=packages,
                  compatibility_differences=changes)

    furrboot = selected["furrboot"]
    if furrboot is not None:
        packages["furrboot"].update(inspect_furrboot(furrboot, checkout, expected_efi))
    elif require_furrboot or expected_efi:
        raise ValueError("The signed repository does not contain FurrBoot")

    mirrorlist = package_file(selected["furros-mirrorlist"], "etc/pacman.d/furros-mirrorlist")
    if any(line.strip() and not line.lstrip().startswith(b"#") for line in mirrorlist.splitlines()):
        with tempfile.TemporaryDirectory(prefix="furros-mirrorlist-") as directory:
            path = Path(directory) / "mirrorlist"
            path.write_bytes(mirrorlist)
            mirrors = read_mirrorlist(path, project_version=declared_version)
        expected_path = f"/repo/{declared_version}/x86_64"
        for mirror in mirrors:
            url = urlsplit(mirror)
            if url.hostname in PROJECT_HOSTS and url.path != expected_path:
                raise ValueError(f"Project package URL {mirror} does not match repository version {declared_version}")
    else:
        mirrors = []
    if against_checkout and managed_center(version) and mirrors and len({urlsplit(m).hostname for m in mirrors}) < 3:
        raise ValueError("Expected three independent FurrOS mirror hosts")
    report["update_mirrors"] = mirrors
    if published:
        if expected_repository != image_version:
            raise ValueError("The ISO explicitly uses an older repository version for compatibility testing")
        check_published(repo, mirrors)
        report["published_indexes_match"] = True
    return report


def compare_staged_repository(root, staging):
    """Keep the installer's preflight valid after packing without executing anything from the ISO."""
    files = [BACKEND, f"{SHARE}/revoked-signers", *(f"{REPO}/{name}" for name in REPO_METADATA)]
    for name in files:
        if digest(staging / name) != digest(root / name):
            raise ValueError(f"Staged file changed in ISO: {name}")
    for pattern in INSTALL_ARCHIVES:
        expected = {p.name: digest(p) for p in (staging / REPO).glob(pattern)}
        actual = {p.name: digest(p) for p in (root / REPO).glob(pattern)}
        if expected != actual:
            raise ValueError(f"Embedded packages or signatures differ from staging: {pattern}")


def extract_iso(iso, temporary):
    sfs = temporary / "airootfs.sfs"
    checksum = temporary / "airootfs.sha512"
    root = temporary / "root"
    subprocess.run(
        ["xorriso", "-osirrox", "on", "-indev", iso.resolve().as_posix(),
         "-extract", "/arch/x86_64/airootfs.sfs", sfs.name,
         "-extract", "/arch/x86_64/airootfs.sha512", checksum.name, "-end"],
        check=True, stdout=sys.stderr, cwd=temporary,
    )
    value, name = read_nonempty(checksum).decode("ascii").split()
    if name.lstrip("*") != sfs.name or digest(sfs, "sha512") != value.lower():
        raise ValueError("The ISO's SquashFS does not match its SHA-512 record")
    paths = ["etc/os-release", "etc/pacman.conf", "etc/pacman.d/mirrorlist", VERSION, REPOSITORY_VERSION,
             *BRANDING_FILES, *LOCALES, GERMAN, *CENTER_FILES, RELEASE_CHANNEL]
    paths.extend(name for name in LIVE_PROGRAMS if name not in paths)
    paths.append(f"{SHARE}/revoked-signers")
    paths.extend(f"{REPO}/{name}" for name in (*REPO_METADATA, *INSTALL_ARCHIVES))
    subprocess.run(
        ["unsquashfs", "-no-progress", "-no-xattrs", "-d", root.name, sfs.name, *paths],
        check=True, stdout=sys.stderr, cwd=temporary,
    )
    if managed_center(read_nonempty(root / VERSION).decode("ascii").strip()):
        verify_live_modes(root)
    return root


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--root", type=Path, help="already staged Live filesystem")
    source.add_argument("--iso", type=Path, help="finished Lite or Offline ISO")
    parser.add_argument("--version", required=True, help="expected Live release version")
    parser.add_argument("--repository-version", help="explicit alternative repository version for a QA image")
    parser.add_argument("--checkout", type=Path, default=CHECKOUT, help="release checkout for the FurrBoot sources")
    parser.add_argument("--against-checkout", action="store_true", help="compare the baked-in updater and translations with the checkout")
    parser.add_argument("--against-staging", type=Path, help="compare the ISO with the preverified Live staging directory")
    parser.add_argument("--repository", choices=("any", "signed", "source"),
                        help="Default: signed for a finished ISO, any for a staging directory")
    parser.add_argument("--require-furrboot", action="store_true")
    parser.add_argument("--furrboot-efi", type=Path, help="EFI file from the tested FurrBoot build")
    parser.add_argument("--check-published", action="store_true", help="compare embedded and published signed indexes")
    args = parser.parse_args()
    if args.against_staging and not args.iso:
        parser.error("--against-staging requires --iso")
    try:
        def report(root):
            result = inspect(root, args.version, args.repository_version, checkout=args.checkout,
                             repository=args.repository or ("signed" if args.iso else "any"),
                             require_furrboot=args.require_furrboot,
                             expected_efi=args.furrboot_efi, published=args.check_published,
                             against_checkout=args.against_checkout)
            print(json.dumps(result, indent=2, ensure_ascii=False))
        if args.iso:
            with tempfile.TemporaryDirectory(prefix="furros-iso-payload-") as temporary:
                root = extract_iso(args.iso, Path(temporary))
                if args.against_staging:
                    compare_staged_repository(root, args.against_staging)
                report(root)
        else:
            report(args.root)
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(f"Invalid release payload: {error}")


if __name__ == "__main__":
    main()
