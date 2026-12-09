#!/usr/bin/env python3
"""Verify and migrate a supported FurrOS installation from a signed release bundle."""

import argparse
import codecs
import fcntl
import json
import logging
import os
from pathlib import Path, PurePosixPath
import re
import shlex
import shutil
import stat
import subprocess
import sys
import tempfile
from repo_urls import mirrorlist_text, repository_urls


CONF = Path("/etc/pacman.conf")
KEYRINGS = Path("/usr/share/pacman/keyrings")
MIRRORLIST = Path("/etc/pacman.d/furros-mirrorlist")
STATE = Path("/var/lib/furros-migration/4.2")
LOG_DIR = Path("/var/log/furros-migration")
LOG = logging.getLogger("furros.migration")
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
    LOG.info("Run: %s", shlex.join(args))
    if not capture and LOG.handlers:
        # Keep prompts visible even when the child has not printed a newline.
        with subprocess.Popen(args, stdout=subprocess.PIPE, stderr=subprocess.STDOUT) as process:
            decoder = codecs.getincrementaldecoder("utf-8")(errors="replace")
            handler = LOG.handlers[0]
            while chunk := process.stdout.read1(65536):
                output = decoder.decode(chunk)
                sys.stdout.write(output)
                sys.stdout.flush()
                handler.stream.write(output)
                handler.flush()
            tail = decoder.decode(b"", final=True)
            if tail:
                sys.stdout.write(tail)
                handler.stream.write(tail)
            code = process.wait()
        LOG.info("Exit %d: %s", code, args[0])
        if code:
            raise MigrationError(f"{args[0]} failed ({code}). See the migration log.")
        return ""
    result = subprocess.run(args, text=True, stdout=subprocess.PIPE if capture else None,
                            stderr=subprocess.PIPE if capture else None, check=False)
    if result.stdout:
        LOG.debug("stdout:\n%s", result.stdout.rstrip())
    if result.stderr:
        LOG.debug("stderr:\n%s", result.stderr.rstrip())
    LOG.info("Exit %d: %s", result.returncode, args[0])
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
    release = Path("/etc/os-release").read_text(encoding="utf-8")
    for line in release.splitlines():
        if line.partition("=")[0] in {"ID", "VERSION", "VERSION_ID", "BUILD_ID", "IMAGE_VERSION"}:
            LOG.info("Installed release: %s", line)
    if os.uname().machine != "x86_64" or not re.search(r'(?m)^ID=(?:"furros"|furros)$', release):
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
    mirrors = manifest.get("mirrors", [manifest.get("url")])
    try:
        if not isinstance(mirrors, list):
            raise ValueError("Expected a list of repository mirrors.")
        urls = repository_urls(mirrors)
    except ValueError as error:
        raise MigrationError(str(error)) from error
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
    return urls, fingerprint, key, gnupg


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


def download_repository(urls, stage, gnupg, fingerprint):
    failures = []
    for index, url in enumerate(urls):
        LOG.info("Checking repository %s and signer %s", url, fingerprint)
        repo = stage / f"repo-{index}"
        repo.mkdir()
        try:
            for suffix in ("", ".sig"):
                fetch(f"{url}/furros.db{suffix}", repo / f"furros.db{suffix}")
            verify(gnupg, fingerprint, repo / "furros.db")
            targets = read_database(repo / "furros.db")
            for version, filename in targets.values():
                for suffix in ("", ".sig"):
                    fetch(f"{url}/{filename}{suffix}", repo / f"{filename}{suffix}")
                verify(gnupg, fingerprint, repo / filename)
            return url, repo, targets
        except MigrationError as error:
            LOG.warning("Repository %s failed: %s", url, error)
            failures.append(f"{url}: {error}")
    raise MigrationError("No repository mirror passed verification. " + " | ".join(failures))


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
    LOG.info("Checking the installed system")
    installed = machine()
    if CONF.is_symlink() or MIRRORLIST.is_symlink():
        raise MigrationError("Pacman config and the FurrOS mirrorlist must not be symbolic links.")
    original = CONF.read_text(encoding="utf-8")
    base = clean_config(original)
    LOG.info("Previous [furros]: %s", "configured" if base != original else "absent")
    with tempfile.TemporaryDirectory(prefix="furros-migration-") as directory:
        stage = Path(directory)
        urls, fingerprint, key, gnupg = release_bundle(bundle, stage)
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
        url, repo, targets = download_repository(urls, stage, gnupg, fingerprint)
        ownership, overwrites, configs = owners(), set(), set()
        for package in PACKAGES:
            version, filename = targets[package]
            old = installed.get(package)
            if old and int(run("vercmp", version, old)) < 0:
                raise MigrationError(f"{package}: installed {old} is newer than {version}.")
            package_paths(repo / filename, package, ownership, overwrites, configs)
            LOG.info("Verified %s: %s -> %s", package, old or "unpackaged/absent", version)
            print(f"{package}: {old or 'unpackaged/absent'} -> {version}", flush=True)
        print("Previous [furros]:", "configured" if base != original else "absent")
        print(f"Verified {url} ({fingerprint}). Explicit unowned conflicts: {len(overwrites)}.")
        print("Pacman will perform one full upgrade. Existing configuration will be backed up.")
        if check:
            LOG.info("Preflight passed. No package or configuration changes were made.")
            return

        LOG.info("Backing up %d configuration files and %d unowned conflicts", len(configs), len(overwrites))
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
        atomic_text(MIRRORLIST, mirrorlist_text(urls))
        atomic_text(CONF, base + "\n[furros]\nSigLevel = PackageRequired DatabaseRequired TrustedOnly\n"
                    "Include = /etc/pacman.d/furros-mirrorlist\n")
        print(f"Migration complete. Backups: {STATE}. Reboot before using furros-update.")


def create_log():
    LOG_DIR.mkdir(mode=0o700, exist_ok=True)
    directory = LOG_DIR.lstat()
    if not stat.S_ISDIR(directory.st_mode) or directory.st_uid != 0 or directory.st_mode & 0o077:
        raise MigrationError(f"Expected a private root-owned log directory: {LOG_DIR}.")
    stream = tempfile.NamedTemporaryFile(
        mode="w", encoding="utf-8", prefix="migration-", suffix=".log", dir=LOG_DIR, delete=False,
    )
    handler = logging.StreamHandler(stream)
    handler.setFormatter(logging.Formatter("%(asctime)s %(levelname)s %(message)s"))
    LOG.setLevel(logging.DEBUG)
    LOG.addHandler(handler)
    return stream, handler


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true", help="verify the release packages and print the plan")
    mode.add_argument("--inspect", action="store_true", help="identify the installed system and check basic compatibility without a repository")
    args = parser.parse_args()
    if os.geteuid() != 0:
        parser.exit(1, "Run this utility through sudo.\n")
    try:
        stream, handler = create_log()
    except (MigrationError, OSError) as error:
        parser.exit(1, f"Could not open a migration log: {error}\n")
    print(f"Migration log: {stream.name}", flush=True)
    operation = "inspection" if args.inspect else "preflight" if args.check else "migration"
    LOG.info("Started %s on %s (%s)", operation, os.uname().release, os.uname().machine)
    try:
        if args.inspect:
            machine()
            print("Basic compatibility check passed. Run --check with a verified release bundle next.")
        elif args.check:
            migrate(Path(__file__).resolve().parent, True)
        else:
            with open("/run/lock/furros-migration.lock", "w", encoding="utf-8") as lock:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
                migrate(Path(__file__).resolve().parent, False)
        LOG.info("Finished successfully")
        return 0
    except (MigrationError, OSError, ValueError, KeyError) as error:
        LOG.exception("Migration stopped")
        print(f"FurrOS migration stopped: {error}", file=sys.stderr)
        return 1
    except KeyboardInterrupt:
        LOG.warning("Interrupted by the operator")
        print("FurrOS migration interrupted.", file=sys.stderr)
        return 130
    finally:
        LOG.removeHandler(handler)
        handler.close()
        stream.close()


if __name__ == "__main__":
    raise SystemExit(main())
