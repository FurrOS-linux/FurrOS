#!/usr/bin/env python3
"""Verify and migrate a supported FurrOS installation from a signed release bundle."""

import argparse
import fcntl
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import stat
import subprocess
import tempfile
from urllib.parse import urlsplit


CONF = Path("/etc/pacman.conf")
KEYRINGS = Path("/usr/share/pacman/keyrings")
MIRRORLIST = Path("/etc/pacman.d/furros-mirrorlist")
STATE = Path("/var/lib/furros-migration/4.2")
REVOKED = "6D7CF8FE1B59637ACAA90BF66FA5E284DD02E46E"
PACKAGES = (
    "furros-keyring", "furros-mirrorlist", "furros-branding", "furros-wallpapers",
    "furros-staya", "furros-academy", "furros-drivers",
)
ARCH_REPOS = {"core", "extra", "multilib"}
DESKTOP_PREFERENCES = {"etc/xdg/kcminputrc", "etc/xdg/konsolerc", "etc/xdg/ksplashrc"}
FIREFOX_POLICIES = "etc/firefox/policies/policies.json"
SECTION = re.compile(r"(?m)^[ \t]*\[([^\]\n]+)\][ \t]*(?:\#.*)?$")


class MigrationError(Exception):
    pass


def run(*args, capture=True):
    result = subprocess.run(args, text=True, stdout=subprocess.PIPE if capture else None,
                            stderr=subprocess.PIPE if capture else None, check=False)
    if result.returncode:
        raise MigrationError(f"{args[0]} failed ({result.returncode}): {(result.stderr or '').strip()}")
    return result.stdout or ""


def fetch(url, target):
    run("curl", "--fail", "--silent", "--show-error", "--location", "--proto", "=https",
        "--proto-redir", "=https", "--connect-timeout", "15", "--retry", "2", "--output", str(target), url)


def verify(gnupg, fingerprint, target):
    status = run("gpg", "--no-options", "--batch", "--homedir", str(gnupg), "--no-auto-key-retrieve",
                 "--assert-signer", fingerprint, "--status-fd", "1", "--verify", str(target) + ".sig", str(target))
    records = {line.split()[1] for line in status.splitlines() if line.startswith("[GNUPG:] ")}
    if "VALIDSIG" not in records or {"EXPSIG", "EXPKEYSIG", "REVKEYSIG"} & records:
        raise MigrationError(f"Expired, revoked or invalid signature for {target.name}.")


def repo_block(server):
    return f"\n[furros]\nSigLevel = PackageRequired DatabaseRequired TrustedOnly\nServer = {server}\n"


def clean_config(original):
    sections = list(SECTION.finditer(original))
    own = [i for i, match in enumerate(sections) if match[1] == "furros"]
    if len(own) > 1:
        raise MigrationError("More than one [furros] section in /etc/pacman.conf.")
    if not own:
        return original
    i = own[0]
    stop = sections[i + 1].start() if i + 1 < len(sections) else len(original)
    return original[:sections[i].start()] + original[stop:]


def machine():
    if os.uname().machine != "x86_64" or not re.search(r'(?m)^ID=(?:"furros"|furros)$', Path("/etc/os-release").read_text()):
        raise MigrationError("Only installed FurrOS on x86_64 is supported.")
    if Path("/run/archiso").exists() or Path("/var/lib/pacman/db.lck").exists():
        raise MigrationError("Use the installed system and close other Pacman processes first.")
    installed = dict(line.split(maxsplit=1) for line in run("pacman", "-Q").splitlines())
    unsupported = sorted(name for name in installed
                         if re.match(r"^(furrboot|linux-furros|linux-cachyos|deepin|dde-|nvidia(?:$|-))", name))
    if Path("/usr/local/bin/furrboot-update").exists() or Path("/usr/bin/furrboot-update").exists():
        unsupported.append("FurrBoot")
    if unsupported:
        raise MigrationError("Untested bootloader, kernel, desktop or driver: " + ", ".join(sorted(set(unsupported))))
    if not {"linux", "grub"} <= set(installed):
        raise MigrationError("This migration requires the stock Arch linux kernel and GRUB.")
    return installed


def release_bundle(bundle, stage):
    manifest = json.loads((bundle / "repository.json").read_text(encoding="utf-8"))
    url = manifest["url"].rstrip("/")
    parsed = urlsplit(url)
    if (parsed.scheme != "https" or not parsed.hostname or parsed.username or parsed.query
            or parsed.fragment or not re.fullmatch(r"https://[A-Za-z0-9.:-]+(?:/[A-Za-z0-9._/-]+)?", url)):
        raise MigrationError("Invalid signed repository URL.")
    fingerprint = manifest["fingerprint"].upper()
    if not re.fullmatch(r"[A-F0-9]{40}", fingerprint) or fingerprint == REVOKED:
        raise MigrationError("Invalid or revoked repository fingerprint.")
    key = stage / "repository.gpg"
    shutil.copyfile(bundle / "furros-repo-signing.gpg", key)
    gnupg = stage / "gnupg"
    gnupg.mkdir(mode=0o700)
    records = run("gpg", "--no-options", "--homedir", str(gnupg), "--with-colons", "--show-keys", str(key))
    rows = [line.split(":") for line in records.splitlines()]
    fingerprints = [row[9] for row in rows if row[0] == "fpr"]
    primary = [row for row in rows if row[0] == "pub"]
    if len(primary) != 1 or not fingerprints or fingerprints[0] != fingerprint:
        raise MigrationError("Repository key does not match the fingerprint in the release bundle.")
    if primary[0][1] in {"r", "e", "d", "i"}:
        raise MigrationError("Repository certificate is revoked, expired or unusable.")
    run("gpg", "--no-options", "--batch", "--no-autostart", "--homedir", str(gnupg), "--import", str(key))
    return url, fingerprint, key, gnupg


def read_database(db):
    entries = {}
    for member in run("bsdtar", "-tf", str(db)).splitlines():
        if not re.fullmatch(r"furros-[A-Za-z0-9.+_-]+/desc", member):
            continue
        fields = {}
        blocks = run("bsdtar", "-xOf", str(db), member).strip().split("\n\n")
        for block in blocks:
            parts = block.splitlines()
            if len(parts) == 2:
                fields[parts[0]] = parts[1]
        name, version, filename = (fields.get(k, "") for k in ("%NAME%", "%VERSION%", "%FILENAME%"))
        if name in PACKAGES:
            if name in entries or not re.fullmatch(r"[A-Za-z0-9.+_-]+", version) or filename != f"{name}-{version}-any.pkg.tar.zst":
                raise MigrationError(f"Unexpected package entry for {name}.")
            entries[name] = (version, filename)
    if set(entries) != set(PACKAGES):
        raise MigrationError("The signed database does not contain every required FurrOS package.")
    return entries


def owners():
    found = {}
    for manifest in Path("/var/lib/pacman/local").glob("*/files"):
        owner = manifest.parent.name.rsplit("-", 2)[0]
        parts = manifest.read_text(encoding="utf-8").split("\n\n")
        for part in parts:
            lines = part.splitlines()
            if lines and lines[0] == "%FILES%":
                found.update((line, owner) for line in lines[1:] if line and not line.endswith("/"))
    return found


def package_paths(package, owner, ownership, overwrites, configs):
    for member in run("bsdtar", "-tf", str(package)).splitlines():
        path = PurePosixPath(member).as_posix()
        parts = PurePosixPath(path).parts
        if not parts or parts[0].startswith("."):
            continue
        if member.startswith("/") or ".." in parts or parts[0] not in {"etc", "usr"}:
            raise MigrationError(f"Unexpected path in {package.name}: {path}")
        local = Path("/") / path
        if not local.exists() and not local.is_symlink():
            continue
        if member.endswith("/"):
            if local.is_symlink() or not local.is_dir():
                raise MigrationError(f"Directory conflicts with existing file: {local}")
            continue
        if local.is_dir() or any(parent.is_symlink() for parent in local.parents):
            raise MigrationError(f"Unexpected directory geometry: {local}")
        old_owner = ownership.get(path)
        if old_owner and old_owner != owner:
            raise MigrationError(f"{local} belongs to {old_owner}, expected {owner}.")
        if not old_owner:
            if not re.fullmatch(r"[A-Za-z0-9._+@/ -]+", path):
                raise MigrationError(f"Unsafe overwrite pattern for {local}.")
            overwrites.add(path)
        if parts[0] == "etc" and local != MIRRORLIST:
            if local.is_symlink() or not local.is_file():
                raise MigrationError(f"Unexpected configuration file type: {local}")
            configs.add(path)


def copy_once(path, relative):
    backup = STATE / relative
    if backup.exists() or backup.is_symlink() or not (path.is_file() or path.is_symlink()):
        return
    backup.parent.mkdir(parents=True, exist_ok=True)
    if path.is_symlink():
        backup.symlink_to(os.readlink(path))
        return
    with tempfile.NamedTemporaryFile(dir=backup.parent, delete=False) as out:
        temporary = Path(out.name)
    try:
        with path.open("rb") as source, temporary.open("wb") as target:
            shutil.copyfileobj(source, target)
            target.flush()
            os.fsync(target.fileno())
        shutil.copystat(path, temporary)
        temporary.replace(backup)
    finally:
        temporary.unlink(missing_ok=True)


def atomic_text(path, text):
    permissions = stat.S_IMODE(path.stat().st_mode) if path.exists() else 0o644
    with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", dir=path.parent, delete=False) as out:
        temporary = Path(out.name)
        try:
            out.write(text)
            out.flush()
            os.fsync(out.fileno())
        except OSError:
            out.close()
            temporary.unlink(missing_ok=True)
            raise
    try:
        temporary.chmod(permissions)
        temporary.replace(path)
    finally:
        temporary.unlink(missing_ok=True)


def preserve_preferences(configs):
    # Keep release versions of hooks, services and scripts active. Their old versions
    # stay in the private backup for manual review.
    for relative in sorted(configs & DESKTOP_PREFERENCES):
        path, backup = Path("/") / relative, STATE / relative
        if not (backup.is_file() and path.is_file()) or path.is_symlink():
            continue
        if path.read_bytes() != backup.read_bytes():
            candidate = path.with_name(path.name + ".furros-4.2")
            if not candidate.exists() and not candidate.is_symlink():
                shutil.copy2(path, candidate)
            shutil.copy2(backup, path)
    if FIREFOX_POLICIES not in configs:
        return
    path, backup = Path("/") / FIREFOX_POLICIES, STATE / FIREFOX_POLICIES
    if not (backup.is_file() and path.is_file()) or path.is_symlink():
        return
    try:
        previous = json.loads(backup.read_text(encoding="utf-8"))
    except ValueError:
        print(f"Existing Firefox policies could not be merged. Backup: {backup}.")
        return
    if not isinstance(previous, dict) or not isinstance(previous.get("policies"), dict):
        print(f"Existing Firefox policies could not be merged. Backup: {backup}.")
        return
    shipped = json.loads(path.read_text(encoding="utf-8"))
    merged = previous | shipped
    merged["policies"] = previous["policies"] | shipped["policies"]
    if merged != shipped:
        atomic_text(path, json.dumps(merged, ensure_ascii=False, indent=2) + "\n")


def migrate(bundle, check):
    installed = machine()
    if CONF.is_symlink() or MIRRORLIST.is_symlink():
        raise MigrationError("Pacman config and the FurrOS mirrorlist must not be symbolic links.")
    original = CONF.read_text(encoding="utf-8")
    base = clean_config(original)
    with tempfile.TemporaryDirectory(prefix="furros-migration-") as directory:
        stage = Path(directory)
        url, fingerprint, key, gnupg = release_bundle(bundle, stage)
        config = stage / "pacman.conf"
        config.write_text(base, encoding="utf-8")
        repos = set(run("pacman-conf", "--config", str(config), "--repo-list").splitlines())
        if not {"core", "extra"} <= repos <= ARCH_REPOS:
            raise MigrationError("Unexpected Pacman repositories or an included [furros] section.")
        expected_paths = {"RootDir": "/", "DBPath": "/var/lib/pacman", "GPGDir": "/etc/pacman.d/gnupg"}
        for option, expected in expected_paths.items():
            path = run("pacman-conf", "--config", str(config), option).strip()
            if not path or Path(path) != Path(expected):
                raise MigrationError(f"Unexpected Pacman {option}: {path}")
        default_siglevel = set(run("pacman-conf", "--config", str(config), "SigLevel").split())
        for repository in sorted(repos):
            siglevel = set(run("pacman-conf", "--config", str(config), "--repo", repository, "SigLevel").split())
            if not {"PackageRequired", "PackageTrustedOnly"} <= (siglevel or default_siglevel):
                raise MigrationError(f"Pacman must require trusted package signatures for [{repository}].")
        repo = stage / "repo"
        repo.mkdir()
        db = repo / "furros.db"
        for suffix in ("", ".sig"):
            fetch(f"{url}/furros.db{suffix}", repo / f"furros.db{suffix}")
        verify(gnupg, fingerprint, db)
        targets = read_database(db)
        ownership, overwrites, configs = owners(), set(), set()
        for package in PACKAGES:
            version, filename = targets[package]
            old = installed.get(package)
            if old and int(run("vercmp", version, old)) < 0:
                raise MigrationError(f"{package}: installed {old} is newer than {version}.")
            for suffix in ("", ".sig"):
                fetch(f"{url}/{filename}{suffix}", repo / f"{filename}{suffix}")
            verify(gnupg, fingerprint, repo / filename)
            package_paths(repo / filename, package, ownership, overwrites, configs)
            print(f"{package}: {old or 'unpackaged/absent'} -> {version}", flush=True)
        print("Previous [furros]:", "configured" if base != original else "absent")
        print(f"Verified {url} ({fingerprint}). Explicit unowned conflicts: {len(overwrites)}.")
        print("Pacman will perform one full upgrade. Existing configuration will be backed up.")
        if check:
            return

        STATE.mkdir(parents=True, mode=0o700, exist_ok=True)
        if STATE.is_symlink() or STATE.stat().st_uid != 0 or STATE.stat().st_mode & 0o077:
            raise MigrationError(f"Expected a private root-owned backup directory: {STATE}.")
        copy_once(CONF, "pacman.conf.before")
        copy_once(MIRRORLIST, "furros-mirrorlist.before")
        for path in configs:
            copy_once(Path("/") / path, path)
        for path in overwrites:
            copy_once(Path("/") / path, Path("unowned") / path)

        key_list = run("pacman-key", "--finger")
        if REVOKED in re.sub(r"[ \t]", "", key_list).upper():
            run("pacman-key", "--delete", REVOKED)
        for name in ("furros.gpg", "furros-trusted", "furros-revoked"):
            path = KEYRINGS / name
            if path.exists() or path.is_symlink():
                # Keep the new keyring intact when retrying after a successful package transaction.
                if installed.get("furros-keyring") != targets["furros-keyring"][0]:
                    copy_once(path, "old-keyring" / Path(name))
                    path.unlink()
        run("pacman-key", "--add", str(key))
        run("pacman-key", "--lsign-key", fingerprint)
        # Pacman's download user needs to reach only the verified public repository.
        stage.chmod(0o711)
        repo.chmod(0o755)
        for file in repo.iterdir():
            file.chmod(0o644)
        config.write_text(base + repo_block(repo.as_uri()), encoding="utf-8")
        arguments = [item for path in sorted(overwrites) for item in ("--overwrite", path)]
        run("pacman", "--config", str(config), "-Syyu", *arguments, *PACKAGES, capture=False)
        refreshed = dict(line.split(maxsplit=1) for line in run("pacman", "-Q", *PACKAGES).splitlines())
        if any(refreshed.get(name) != targets[name][0] for name in PACKAGES):
            raise MigrationError("Pacman did not install the verified package versions.")
        preserve_preferences(configs)
        atomic_text(MIRRORLIST, f"Server = {url}\n")
        atomic_text(CONF, base + "\n[furros]\nSigLevel = PackageRequired DatabaseRequired TrustedOnly\n"
                    "Include = /etc/pacman.d/furros-mirrorlist\n")
        print(f"Migration complete. Backups: {STATE}. Reboot before using furros-update.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="verify the release packages and print the plan")
    args = parser.parse_args()
    if os.geteuid() != 0:
        parser.exit(1, "Run this utility through sudo.\n")
    try:
        if args.check:
            migrate(Path(__file__).resolve().parent, True)
        else:
            with open("/run/lock/furros-migration.lock", "w", encoding="utf-8") as lock:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
                migrate(Path(__file__).resolve().parent, False)
    except (MigrationError, OSError, ValueError, KeyError) as error:
        parser.exit(1, f"FurrOS migration stopped: {error}\n")


if __name__ == "__main__":
    main()
