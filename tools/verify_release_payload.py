#!/usr/bin/env python3
"""Check the Live build, the packaged updater and the optional FurrBoot payload."""

import argparse
import base64
from gettext import GNUTranslations
import hashlib
from io import BytesIO
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import ssl
import subprocess
import sys
import tempfile
from urllib.error import HTTPError
from urllib.parse import urlsplit
from urllib.request import HTTPRedirectHandler, build_opener

import cachyos_packages as cachy
from verify_repository_index import describe_index

CHECKOUT = Path(__file__).resolve().parents[1]
# The 512 MiB default exceeds the cache limit on small verification guests.
# Queue sizes in MiB work with both the Arch and Ubuntu versions of squashfs-tools.
UNSQUASHFS = ("unsquashfs", "-no-progress", "-processors", "2", "-data-queue", "64", "-frag-queue", "64")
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


def verify_live_modes(root, *, split=False, native=False):
    programs = LIVE_PROGRAMS + SPLIT_PROGRAMS if split else LIVE_PROGRAMS
    if native:
        programs = (*[name for name in programs if name not in NATIVE_REPLACEMENTS], *NATIVE_TOOLS)
    for name in programs:
        path = root / name
        if path.is_symlink() or not path.is_file() or path.stat().st_mode & 0o111 != 0o111:
            raise ValueError(f"Missing executable mode on {name}")


def release_series(version):
    if version == "1.0-beta5":
        return (5, 0)
    # The RC and metadata suffixes do not change the required set of files.
    series = re.split(r"[-+]", version.removeprefix("1.0-beta."), maxsplit=1)[0].split(".")
    if len(series) < 2 or not all(n.isdigit() for n in series[:2]):
        return ()
    return tuple(map(int, series[:2]))


def managed_center(version):
    """Release 4.6 is the first with the native center in the signed package."""
    return release_series(version) >= (4, 6)


def split_packages(version):
    return release_series(version) >= (4, 7)


CORE_DEFAULTS = (
    "usr/lib/systemd/journald.conf.d/20-furros.conf",
    "usr/lib/systemd/system/-.slice.d/20-furros-oomd.conf",
    "usr/lib/systemd/system/user@.service.d/20-furros-oomd.conf",
    "usr/lib/systemd/user/-.slice.d/20-furros-oomd.conf",
    "usr/lib/systemd/user/app.slice.d/20-furros-oomd.conf",
    "usr/lib/systemd/user/session.slice.d/20-furros-oomd.conf",
)
SPLIT_SOURCES = {
    **{f"usr/lib/furros/{name}": f"src/{name}" for name in (
        "academy/furros_achievements.py", "academy/furros_ssh_setup.py", "academy/refresh_tray.py",
        "academy/furros_academy.py", "academy/furros_lapa.py", "furros_language.py",
        "wallpapers/furros_wallpaper_guard.py",
    )},
    **{f"usr/lib/furros/update-center/{name}": f"src/update-center/{name}"
       for name in ("update_safety.sh", "update_journal.py", "update_keys.py", "xorg_guard.py",
                    "03-furros-xorg.hook", "update_sources.py")},
    **{name: f"profile/airootfs/{name}" for name in (
        "usr/local/bin/furros-clipboard", "usr/local/bin/furros-drivers", "usr/local/bin/furros-lapa",
        "usr/local/bin/furros-session-report", "usr/share/libalpm/hooks/98-furros-lapa.hook",
        "usr/lib/furros/deepin_lock.py", "usr/share/libalpm/hooks/62-furros-deepin-lock.hook",
        "usr/local/bin/furros-report-gui", "usr/local/bin/furros-pacman-hint",
    )},
    "usr/lib/furros/update-center/furros-update-v1": "profile/airootfs/usr/local/bin/furros-update",
    "usr/lib/furros/drivers/display_report.py": "tools/display_report.py",
    "usr/lib/furros/drivers/furros_hw.py": "src/drivers/furros_hw.py",
    "usr/lib/furros/drivers/repair_x11.py": "src/drivers/repair_x11.py",
}
SPLIT_FILES = (*CORE_DEFAULTS, *SPLIT_SOURCES)
SPLIT_PROGRAMS = (
    "usr/local/bin/furros-clipboard", "usr/local/bin/furros-lapa", "usr/local/bin/furros-session-report",
    "usr/local/bin/furros-report-gui", "usr/local/bin/furros-pacman-hint",
    "usr/lib/furros/academy/furros_academy.py", "usr/lib/furros/academy/furros_lapa.py",
    "usr/lib/furros/academy/furros_achievements.py",
    "usr/lib/furros/academy/furros_ssh_setup.py",
    "usr/lib/furros/academy/refresh_tray.py",
    "usr/lib/furros/drivers/display_report.py",
    "usr/lib/furros/drivers/repair_x11.py",
    "usr/lib/furros/update-center/furros-update-v1",
    "usr/lib/furros/update-center/update_journal.py",
    "usr/lib/furros/update-center/update_keys.py",
    "usr/lib/furros/update-center/update_sources.py",
    "usr/lib/furros/wallpapers/furros_wallpaper_guard.py",
)
CENTER_ALIASES = {
    f"usr/local/bin/furros-{name}": Path(CENTER_EXE).name
    for name in ("about", "customization", "de", "wallpapers-app")
}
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
INSTALL_ARCHIVES = ("furros-*.pkg.tar.zst*", "furrboot-*.pkg.tar.zst*", "linux-cachyos-*.pkg.tar.zst*")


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


def payload_owner(path, definitions):
    from staged_packages import owners_for
    # files.list can assign a directory such as usr/lib/furros/drivers as one entry.
    member = PurePosixPath(path)
    matches = {rule for item in (member, *member.parents) if item.parts
               for rule in owners_for(item.as_posix(), definitions)}
    if not matches and path in NATIVE_REPLACEMENTS:
        return payload_owner(NATIVE_REPLACEMENTS[path], definitions)
    if len(matches) != 1:
        raise ValueError(f"Expected one staged owner for {path}")
    return next(iter(matches))[0]


def package_link_matches(archive, member, target):
    # Streaming the file contents with -xO cannot distinguish a symlink from an empty file.
    result = subprocess.run(["bsdtar", "-tvf", str(archive), member], capture_output=True, check=False)
    rows = result.stdout.splitlines()
    return (result.returncode == 0 and len(rows) == 1 and rows[0].startswith(b"l")
            and rows[0].endswith(f" {member} -> {target}".encode("ascii")))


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
    digest = hashlib.sha256(efi).hexdigest()
    pins = (checkout / "src/downloader/assets/furrboot.sha256").read_text(encoding="ascii").splitlines()
    if (not pins or len(pins) != len(set(pins)) or not all(re.fullmatch(r"[a-f0-9]{64}", pin) for pin in pins)
            or digest not in pins):
        raise ValueError("Check the signed FurrBoot file against the Windows repair list before release")
    return {"package_version": version, "efi_sha256": digest}


class HTTPSOnly(HTTPRedirectHandler):
    def redirect_request(self, request, fp, code, message, headers, newurl):
        if urlsplit(newurl).scheme != "https":
            raise ValueError("The package mirror redirected to a non-HTTPS URL")
        return super().redirect_request(request, fp, code, message, headers, newurl)


def published_index_pins(repo, manifest):
    # Installed systems share the full repository. The Lite ISO omits the
    # offline drivers, so its signed database has a different hash.
    import arch_release

    import target_47 as target

    if target.PRERELEASE and manifest.name == f"arch-inputs-{target.STABLE}.json":
        release = target.archived_inputs()
        if json.loads(manifest.read_bytes()) != release:
            raise ValueError("Wrong archive for the stable 4.7 release")
    else:
        release = arch_release.validate(json.loads(manifest.read_bytes()))
    embedded = {name: digest(repo / name) for name in REPO_METADATA}
    if not any(all(release[edition]["files"][name] == value for name, value in embedded.items())
               for edition in arch_release.EDITIONS):
        raise ValueError("Embedded repository metadata differs from both signed release inputs")
    return {name: release["offline"]["files"][name] for name in UPDATE_INDEX}


def published_bytes(opener, url):
    # A reset during a TLS handshake can affect a single request. Keep the
    # same URL and certificate policy on each connection. Check the bytes once.
    for attempt in range(3):
        try:
            with opener.open(url, timeout=15) as response:
                return response.read(16 * 1024**2 + 1)
        except OSError as error:
            if isinstance(error, HTTPError):
                error.close()
            reason = getattr(error, "reason", error)
            if attempt == 2 or not isinstance(reason, (TimeoutError, ConnectionError, ssl.SSLEOFError)):
                raise ValueError(f"Published repository unavailable at {url}: {error}") from error


def check_published(repo, mirrors, *, pins=None):
    if not mirrors:
        raise ValueError("The embedded mirrorlist has no published HTTPS repositories")
    opener = build_opener(HTTPSOnly())
    opener.addheaders = [("User-Agent", "FurrOS/4.7 mirror check"), ("Accept-Encoding", "identity")]
    for mirror in mirrors:
        for index in UPDATE_INDEX:
            url = f"{mirror}/{index}"
            expected = pins[index] if pins is not None else digest(repo / index)
            actual = published_bytes(opener, url)
            if not actual or len(actual) > 16 * 1024**2 or hashlib.sha256(actual).hexdigest() != expected:
                raise ValueError(f"Published {url} differs from the signed index for this release")


def check_stable_mirrors():
    """The RC can go public only while the stable feed still matches its signed pins."""
    import target_47 as target

    files = target.archived_inputs()["offline"]["files"]
    mirrors = [f"https://{host}/repo/{path}x86_64" for host in sorted(PROJECT_HOSTS)
               for path in ("", target.STABLE + "/")]
    check_published(None, mirrors, pins={name: files[name] for name in UPDATE_INDEX})
    return mirrors


def package_mirrors(path, version):
    if version in {"1.0-beta.4.7-rc2", "1.0-beta5"}:
        # Read the actual URLs without expanding aliases. An RC must not replace
        # the generic repository used by existing installations.
        mirrors = read_mirrorlist(path)
        if set(mirrors) != {f"https://{host}/repo/{version}/x86_64" for host in PROJECT_HOSTS}:
            raise ValueError("Prerelease packages require three versioned project mirrors")
        return mirrors
    return read_mirrorlist(path, project_version=version)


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


SESSION_TOOLS = (
    "usr/local/bin/furros-session-report", "usr/local/bin/furros-report-gui",
    "usr/local/bin/furros-labwc-fix", "usr/local/bin/furros-dde-wm-guard",
    "usr/lib/furros/furros-dde-dialog",
)


def native_session(version):
    rc = re.fullmatch(r"1\.0-beta\.4\.7-rc(\d+)(?:[.+-].*)?", version)
    return (release_series(version) >= (4, 8)
            or bool(rc and int(rc[1]) >= 2)
            or bool(re.match(r"1\.0-beta\.4\.7\.[1-9]", version)))


# Published 4.7 media retains the previous file layout. Native paths and
# executable names are checked against the exact crate for the new channel.
NATIVE_REPLACEMENTS = {
    "usr/share/furros/artists.py": "usr/lib/furros/furros-artists",
    **{f"usr/lib/furros/academy/{name}.py":
       f"usr/lib/furros/academy/{name.replace('_', '-')}" for name in
       ("furros_achievements", "furros_academy", "furros_lapa", "furros_ssh_setup", "furros_welcome")},
    "usr/lib/furros/academy/refresh_tray.py": "usr/lib/furros/academy/furros-tray-refresh",
    "usr/lib/furros/academy/academy_native.py": "usr/lib/furros/academy/furros-academy",
    "usr/lib/furros/furros_language.py": "usr/lib/furros/academy/furros-achievements",
    "usr/lib/furros/deepin_lock.py": "usr/lib/furros/furros-deepin-lock",
    **{f"usr/lib/furros/wallpapers/{name}.py":
       f"usr/lib/furros/wallpapers/{name.replace('_', '-')}" for name in
       ("furros_wallpaper_guard", "furros_wallpaper_assets", "furros_profiles")},
    "usr/lib/furros/drivers/furros_hw.py": "usr/lib/furros/drivers/furros-hardware",
    "usr/lib/furros/drivers/display_report.py": "usr/lib/furros/drivers/furros-display-report",
    "usr/lib/furros/drivers/repair_x11.py": "usr/lib/furros/drivers/furros-repair-x11",
    **{f"usr/lib/furros/update-center/{name}.py": f"usr/lib/furros/update-center/{name}"
       for name in ("center", "release_channel", "update_keys", "xorg_guard", "update_sources")},
}
NATIVE_GROUPS = {
    "academy/rust": ("usr/lib/furros/furros-artists", "usr/lib/furros/ssh-setup") + tuple(
        f"usr/lib/furros/academy/furros-{name}" for name in (
            "academy", "web-reader", "welcome", "lapa", "ssh-setup", "tray-refresh", "achievements",
        )
    ),
    "session-tools": SESSION_TOOLS,
    "system-tools": (
        "usr/lib/furros/furros-deepin-lock",
        "usr/lib/furros/drivers/furros-hardware",
        "usr/lib/furros/drivers/furros-repair-x11",
        "usr/lib/furros/drivers/furros-display-report",
        "usr/lib/furros/wallpapers/furros-profiles",
        "usr/lib/furros/wallpapers/furros-wallpaper-guard",
        "usr/lib/furros/wallpapers/furros-wallpaper-assets",
    ),
    "update-center/rust": tuple(
        f"usr/lib/furros/update-center/{name}" for name in (
            "center", "furros-update-dialog", "release_channel", "update_sources",
            "update_journal", "update_keys", "xorg_guard", "repair_mirrors",
        )
    ),
}
NATIVE_TOOLS = tuple(path for group in NATIVE_GROUPS.values() for path in group)


def source_stamp(checkout, crate):
    """Match the source identity from the native build, independent of the build directory."""
    root = checkout / "src" / crate
    sources = []
    extra = (root / "native-inputs").read_text(encoding="utf-8").splitlines()
    for rel in ("build.rs", "Cargo.toml", "Cargo.lock", "src", "native-inputs", *extra):
        path = root / rel
        if not path.resolve().is_relative_to((checkout / "src").resolve()) or not path.exists():
            raise ValueError(f"Missing {crate} input {rel}")
        sources.extend((item for item in path.rglob("*") if item.is_file())
                       if path.is_dir() else (path,))
    h = hashlib.sha256()
    for path in sorted(sources, key=lambda p: p.relative_to(root).as_posix()):
        h.update(path.relative_to(root).as_posix().encode() + b"\0")
        h.update(path.read_bytes().replace(b"\r\n", b"\n") + b"\0")
    version = re.search(rb'^version\s*=\s*"([^"]+)"', (root / "Cargo.toml").read_bytes(), re.M)
    if not version:
        raise ValueError(f"Missing version in {crate}")
    return version[1] + b" source " + h.hexdigest().encode()


def session_build_id(checkout):
    return source_stamp(checkout, "session-tools")


def verify_session_tools(live, checkout=None):
    verify_native_group(live, "session-tools", checkout)


def verify_native_tools(live, checkout=None):
    for crate in NATIVE_GROUPS:
        verify_native_group(live, crate, checkout)


def verify_native_group(live, crate, checkout=None):
    # This additional consistency check does not replace signed repository
    # verification or the byte comparison against the installed package.
    label = "session" if crate == "session-tools" else crate
    stamp = source_stamp(checkout, crate) if checkout else None
    ids = set()
    for name in NATIVE_GROUPS[crate]:
        data = live.get(name, b"")
        if not data.startswith(b"\x7fELF\x02\x01") or data[18:20] != b"\x3e\x00":
            raise ValueError(f"Expected an x86_64 {label} executable for {name}")
        binary = Path(name).name.encode()
        identity = re.search(re.escape(binary) + rb" ([a-zA-Z0-9._+-]+ source [a-f0-9]{64})", data)
        if not identity or stamp and identity[1] != stamp:
            raise ValueError(f"Unexpected {label} build for {name}")
        ids.add(identity[1])
    if len(ids) != 1:
        raise ValueError(f"Inconsistent {label} builds in the Live image")


def verify_checkout(live, checkout, *, native=False):
    if native:
        verify_native_tools(live, checkout)
    for name, source in SPLIT_SOURCES.items():
        if native and name in NATIVE_TOOLS:
            continue
        if native and name == "usr/lib/furros/update-center/update_journal.py":
            source = "src/update-center/legacy_journal.py"
        if name in live and live[name] != read_nonempty(checkout / source).replace(b"\r\n", b"\n"):
            raise ValueError(f"Live helper {name} differs from the release checkout")
    for name in CORE_DEFAULTS:
        if name in live and live[name] != read_nonempty(checkout / "packages/core" / name).replace(b"\r\n", b"\n"):
            raise ValueError(f"System default {name} differs from the release checkout")
    if CENTER_EXE in live:
        for name, source in CENTER_SOURCES.items():
            if native and name in NATIVE_REPLACEMENTS:
                continue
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


def verify_live_identity(root, version):
    """Check labels written by the branding hook after pacstrap installs filesystem."""
    if not native_session(version):
        return
    banner = read_nonempty(root / "etc/issue").decode("utf-8").splitlines()[0]
    # Strip agetty's colour escapes before comparing the full version token.
    fields = re.sub(r"\\e\[[0-9;]*m", "", banner).split()
    if fields[:2] != ["FurrOS", version]:
        raise ValueError("Live console banner and build-version disagree")
    vendor = read_nonempty(root / "usr/lib/os-release").decode("utf-8")
    if f'VERSION_ID="{version}"' not in vendor.splitlines():
        raise ValueError("Vendor os-release and build-version disagree")
    lsb = root / "etc/lsb-release"
    if lsb.is_file():
        descriptions = [line for line in read_nonempty(lsb).decode("utf-8").splitlines()
                        if line.startswith("DISTRIB_DESCRIPTION=")]
        if descriptions and descriptions != [f'DISTRIB_DESCRIPTION="FurrOS {version}"']:
            raise ValueError("LSB description and build-version disagree")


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
    extra = SPLIT_FILES if split_packages(version) else ()
    aliases = CENTER_ALIASES if split_packages(version) else {}
    for name, target in aliases.items():
        path = root / name
        if not path.is_symlink() or str(path.readlink()) != target:
            raise ValueError(f"Expected {name} to point to {target}")
    sessions = NATIVE_TOOLS if native_session(version) else ()
    if sessions:
        added = tuple(path for path in added if path not in NATIVE_REPLACEMENTS)
        channel = ()
        extra = tuple(path for path in extra if path not in NATIVE_REPLACEMENTS)
    live_paths = dict.fromkeys((*BRANDING_FILES, *LOCALES, *added, *channel, *extra, *sessions))
    live = {name: read_nonempty(root / name) for name in live_paths}
    if sessions:
        if not against_checkout:
            verify_native_tools(live)
        for name in sessions:
            path = root / name
            if path.is_symlink() or path.stat().st_mode & 0o111 != 0o111:
                raise ValueError(f"Missing executable mode on {name}")
    if CENTER_EXE in live:
        if not live[CENTER_EXE].startswith(b"\x7fELF\x02\x01") or live[CENTER_EXE][18:20] != b"\x3e\x00":
            raise ValueError("Control Center must be an x86_64 Linux executable")
        center = "usr/lib/furros/update-center/center" + ("" if sessions else ".py")
        for name in (CENTER_EXE, center, "usr/lib/furros/snapshot-before-upgrade"):
            if not (root / name).stat().st_mode & 0o111:
                raise ValueError(f"Missing executable mode on {name}")
    if against_checkout:
        verify_checkout(live, checkout, native=bool(sessions))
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
        "live_symlinks": dict(aliases),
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

    split = split_packages(expected_repository)
    inputs = PACKAGE_INPUTS
    if split:
        from staged_packages import manifests
        definitions = manifests()
        inputs = (*definitions, "furrboot", *cachy.PACKAGES)
    selected = {name: package(repo, name, optional=name == "furrboot") for name in inputs}
    packages = {}
    for name, archive in selected.items():
        if archive is None:
            if name in indexes[0][1]:
                raise ValueError(f"Embedded repository lists {name} without its archive")
            continue
        checksum = digest(archive)
        check_index_package(indexes[0][0], archive, name, checksum)
        packages[name] = {"artifact": archive.name, "sha256": checksum}

    def owner(path):
        if not split:
            return selected["furros-branding"]
        return selected[payload_owner(path, definitions)]

    branding = owner(CENTER_EXE)
    if managed_center(expected_repository) and not branding.name.endswith("-x86_64.pkg.tar.zst"):
        raise ValueError("The package containing Control Center must target x86_64")
    if native_session(expected_repository):
        for name in NATIVE_TOOLS:
            if not owner(name).name.endswith("-x86_64.pkg.tar.zst"):
                raise ValueError(f"Expected x86_64 package for {name}")
    packaged_version = package_file(owner(VERSION), VERSION).decode("utf-8").strip()
    if packaged_version != expected_repository:
        raise ValueError(f"Stale branding package installs {packaged_version}. Expected {expected_repository}")
    compatibility = expected_repository != image_version
    changes = [name for name, data in live.items()
               if package_file(owner(name), name, optional=compatibility) != data]
    changes.extend(name for name, target in aliases.items()
                   if not package_link_matches(owner(name), name, target))
    if changes and expected_repository == image_version:
        label = "installed packages" if split else "furros-branding"
        raise ValueError(f"Live payload and {label} differ in " + ", ".join(changes))
    if changes and published:
        raise ValueError("Publishing requires the installed branding and updater to match the Live files")
    report.update(repository="signed", installed_version=packaged_version, packages=packages,
                  compatibility_differences=changes)

    if split:
        cachy.validate(repo, checkout)
        for name in cachy.PACKAGES:
            packages[name]["version"] = cachy.version(checkout)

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
            mirrors = package_mirrors(path, declared_version)
        expected_path = f"/repo/{declared_version}/x86_64"
        for mirror in mirrors:
            url = urlsplit(mirror)
            if url.hostname in PROJECT_HOSTS and url.path != expected_path:
                raise ValueError(f"Project package URL {mirror} does not match repository version {declared_version}")
    else:
        mirrors = []
    if declared_version in {"1.0-beta.4.7-rc2", "1.0-beta5"} and not mirrors and published:
        raise ValueError("Prerelease packages require three versioned project mirrors")
    if against_checkout and managed_center(version) and mirrors and len({urlsplit(m).hostname for m in mirrors}) < 3:
        raise ValueError("Expected three independent FurrOS mirror hosts")
    report["update_mirrors"] = mirrors
    if published:
        if expected_repository != image_version:
            raise ValueError("The ISO explicitly uses an older repository version for compatibility testing")
        pins = None
        if expected_repository in {"1.0-beta.4.7", "1.0-beta.4.7-rc2", "1.0-beta5"}:
            pins = published_index_pins(repo, checkout / f"tools/arch-inputs-{expected_repository}.json")
        check_published(repo, mirrors, pins=pins)
        if expected_repository in {"1.0-beta.4.7-rc2", "1.0-beta5"}:
            report["unchanged_stable_mirrors"] = check_stable_mirrors()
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


def verify_squashfs_data(sfs):
    # Stream all file contents without materializing another copy of the root filesystem.
    # A SHA-512 recorded after packing also matches an image with unreadable compressed blocks.
    result = subprocess.run(
        [*UNSQUASHFS, "-strict-errors", "-pf", "-", str(sfs)],
        stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, check=False,
    )
    if result.returncode:
        reason = result.stderr.decode(errors="replace").strip()
        raise ValueError(f"Cannot read complete SquashFS (status {result.returncode}): {reason}")


def iso_workspace(iso):
    # Arch commonly mounts /tmp on a small tmpfs. The image plus the selected files
    # must fit simultaneously. Keep an explicit build workspace authoritative.
    default = Path(tempfile.gettempdir())
    if (default == Path("/tmp") and not any(os.environ.get(k) for k in ("TMPDIR", "TMP", "TEMP"))
            and iso.is_file() and shutil.disk_usage(default).free < iso.stat().st_size + (512 << 20)):
        disk = Path("/var/tmp")
        if (disk.is_dir() and os.access(disk, os.W_OK | os.X_OK)
                and shutil.disk_usage(disk).free > shutil.disk_usage(default).free):
            return disk
    return default


def extract_reference(iso, temporary, paths):
    sfs = temporary / "airootfs.sfs"
    checksum = temporary / "airootfs.sha512"
    subprocess.run(
        ["xorriso", "-osirrox", "on", "-indev", iso.resolve().as_posix(),
         "-extract", "/arch/x86_64/airootfs.sfs", sfs.name,
         "-extract", "/arch/x86_64/airootfs.sha512", checksum.name, "-end"],
        check=True, stdout=sys.stderr, cwd=temporary,
    )
    value, name = read_nonempty(checksum).decode("ascii").split()
    if name.lstrip("*") != sfs.name or digest(sfs, "sha512") != value.lower():
        raise ValueError("The ISO's SquashFS does not match its SHA-512 record")
    verify_squashfs_data(sfs)
    subprocess.run(
        [*UNSQUASHFS, "-no-xattrs", "-d", "root", sfs.name, *paths],
        check=True, stdout=sys.stderr, cwd=temporary,
    )


def extract_iso(iso, temporary, native_extractor=None):
    root = temporary / "root"
    paths = ["etc/os-release", "usr/lib/os-release", "etc/issue", "etc/lsb-release",
             "etc/pacman.conf", "etc/pacman.d/mirrorlist", VERSION, REPOSITORY_VERSION,
             *BRANDING_FILES, *LOCALES, GERMAN, *CENTER_FILES, RELEASE_CHANNEL, *SPLIT_FILES, *CENTER_ALIASES]
    paths.extend(name for name in (*LIVE_PROGRAMS, *NATIVE_TOOLS) if name not in paths)
    paths.append(f"{SHARE}/revoked-signers")
    paths.extend(f"{REPO}/{name}" for name in (*REPO_METADATA, *INSTALL_ARCHIVES))
    if native_extractor is None:
        extract_reference(iso, temporary, paths)
    else:
        subprocess.run(
            [str(native_extractor.resolve(strict=True)), iso.resolve().as_posix(), str(temporary), *paths],
            check=True, stdout=sys.stderr,
        )
    version = read_nonempty(root / VERSION).decode("ascii").strip()
    verify_live_identity(root, version)
    if managed_center(version):
        verify_live_modes(root, split=split_packages(version), native=native_session(version))
    return root


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--root", type=Path, help="already staged Live filesystem")
    source.add_argument("--iso", type=Path, help="finished Lite or Offline ISO")
    parser.add_argument("--native-extractor", type=Path, help="use extract_live_root to verify and read the ISO in place")
    parser.add_argument("--version", required=True, help="expected Live release version")
    parser.add_argument("--repository-version", help="explicit alternative repository version for a QA image")
    parser.add_argument("--checkout", type=Path, default=CHECKOUT, help="release checkout for the FurrBoot sources")
    parser.add_argument("--against-checkout", action="store_true", help="compare the baked-in updater and translations with the checkout")
    parser.add_argument("--against-staging", type=Path, help="compare the ISO with the preverified Live staging directory")
    parser.add_argument("--repository", choices=("any", "signed", "source"),
                        help="Default: signed for a finished ISO, any for a staging directory")
    parser.add_argument("--require-furrboot", action="store_true")
    parser.add_argument("--furrboot-efi", type=Path, help="EFI file from the tested FurrBoot build")
    parser.add_argument("--check-published", action="store_true", help="verify the embedded and published signed indexes for this release")
    args = parser.parse_args()
    if args.native_extractor and not args.iso:
        parser.error("--native-extractor requires --iso")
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
            with tempfile.TemporaryDirectory(prefix="furros-iso-payload-", dir=iso_workspace(args.iso)) as temporary:
                root = extract_iso(args.iso, Path(temporary), args.native_extractor)
                if args.against_staging:
                    compare_staged_repository(root, args.against_staging)
                report(root)
        else:
            report(args.root)
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(f"Invalid release payload: {error}")


if __name__ == "__main__":
    main()
