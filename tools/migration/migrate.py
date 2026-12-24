#!/usr/bin/env python3
"""Verify and migrate a supported FurrOS installation from a signed release bundle."""

import argparse
import codecs
from contextlib import contextmanager
import fcntl
import filecmp
import json
import logging
import os
from pathlib import Path, PurePosixPath
import pwd
import re
import select
import shlex
import shutil
import stat
import subprocess
import sys
import tempfile
import time
from urllib.parse import urlsplit
import uuid
from mirrors import rank_mirrors
from repo_urls import mirrorlist_text, repository_urls


CONF = Path("/etc/pacman.conf")
KEYRINGS = Path("/usr/share/pacman/keyrings")
MIRRORLIST = Path("/etc/pacman.d/furros-mirrorlist")
STATE = Path("/var/lib/furros-migration/4.3")
LOCAL_DB = Path("/var/lib/pacman/local")
MODULES = Path("/usr/lib/modules")
BOOT_FILES = Path("/boot")
PACKAGE_CACHE = Path("/var/cache/pacman/pkg")
TARGET_VERSION = "1.0-beta.4.3"
BUILD_VERSION = "usr/share/furros/build-version"
PREVIOUS_BOOT_STATE = Path("/var/lib/furros-migration/4.2/legacy-boot")
LOG_DIR = Path("/var/log/furros-migration")
FURROS_SETTINGS = Path("/etc/furros/settings.conf")
EFI = Path("/sys/firmware/efi")
SECURE_BOOT_VARIABLE = "SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c"
LOG = logging.getLogger("furros.migration")
REVOKED = "6D7CF8FE1B59637ACAA90BF66FA5E284DD02E46E"
PACKAGES = (
    "furros-keyring", "furros-mirrorlist", "furros-branding", "furros-wallpapers",
    "furros-staya", "furros-academy", "furros-drivers",
)
ARCH_REPOS = {"core", "extra", "multilib"}
ARCH_MIRRORS = (
    "https://fastly.mirror.pkgbuild.com/$repo/os/$arch",
    "https://mirror.yandex.ru/archlinux/$repo/os/$arch",
    "https://berlin.mirror.pkgbuild.com/$repo/os/$arch",
    "https://warsaw.mirror.pkgbuild.com/$repo/os/$arch",
    "https://geo.mirror.pkgbuild.com/$repo/os/$arch",
)
LEGACY_BOOT_PACKAGES = re.compile(r"^(furrboot|linux-furros|linux-cachyos)")
UNTESTED_PACKAGES = re.compile(r"^(deepin|dde-)")
NVIDIA_PACKAGES = re.compile(r"^(?:lib32-)?nvidia(?:$|-)")
NVIDIA_BINARY_PACKAGE = re.compile(r"nvidia(?:-\d+xx)?(?:-open)?(?:-lts)?")
NVIDIA_DKMS_PACKAGE = re.compile(r"nvidia(?:-[a-z0-9]+)*-dkms")
NVIDIA_RUNTIME_PACKAGE = re.compile(r"(?:lib32-)?nvidia(?:-\d+xx)?-utils")
DESKTOP_PREFERENCES = {"etc/xdg/kcminputrc", "etc/xdg/konsolerc", "etc/xdg/ksplashrc"}
FIREFOX_POLICIES = "etc/firefox/policies/policies.json"
SECTION = re.compile(r"(?m)^[ \t]*\[([^\]\n]+)\][ \t]*(?:\#.*)?$")
PACKAGE_NAME = re.compile(r"[A-Za-z0-9@+_.-]+")
PACKAGE_VERSION = re.compile(r"[A-Za-z0-9+_.:-]+")
TRANSACTION_LINE = re.compile(r"([a-z0-9_-]+)/([A-Za-z0-9@+_.-]+) ([A-Za-z0-9+_.:-]+)")
EFI_PARTITION_PATH = re.compile(r"(?i)\bHD\(\d+,GPT,([0-9a-f-]{36}),[0-9a-fx]+,[0-9a-fx]+\)")
FURRBOOT_PATH = re.compile(
    r"(?i)^/(?:File\(\\EFI\\FurrOS\\furrboot\.efi\)|\\EFI\\FurrOS\\furrboot\.efi)"
    r"(?=$|\s|RC$|[0-9a-f]{8})"
)


class MigrationError(Exception):
    pass


class PackageDownloadError(MigrationError):
    """Pacman could not fetch an archive or its signature before installation."""

    def __init__(self, filename, hosts):
        self.filename = filename
        self.hosts = hosts
        super().__init__(
            f"Зеркала Arch не отдали {filename}. Пакеты не изменены. "
            "Повторите команду, чтобы заново получить список версий."
            if GUIDED else f"Could not fetch {filename} from Arch mirrors. "
            "No packages were installed. Run again to refresh the plan."
        )


def check_download_errors(lines):
    """Retry transport failures only. Never retry a failed signature check."""
    if GUIDED:
        for line in lines:
            reason = re.search(
                r"error: failed to commit transaction \(invalid or corrupted package \((PGP signature|checksum)\)\)",
                line,
            )
            if reason:
                check = "подпись" if reason[1] == "PGP signature" else "контрольную сумму"
                raise MigrationError(
                    f"Pacman не смог подтвердить {check} пакета. Установка не началась. "
                    "Не отключайте проверку. Сохраните журнал для поддержки."
                )
    hosts = set()
    filename = None
    for line in lines:
        # A non-interactive pacman prompt can precede the error on the same line.
        if "error: " not in line:
            continue
        line = line[line.index("error: "):]
        if line == "error: failed to commit transaction (failed to retrieve some files)":
            continue
        match = re.fullmatch(
            r"error: failed retrieving file '([A-Za-z0-9@+_.:-]+\.pkg\.tar(?:\.[a-z0-9]+)?(?:\.sig)?)' "
            r"from ([A-Za-z0-9.-]+)(?::[0-9]+)? : .*", line,
        )
        if not match:
            return
        filename = match[1]
        hosts.add(match[2].lower())
    if filename:
        raise PackageDownloadError(filename, hosts)


class Cancelled(Exception):
    """The operator declined before any transaction began."""


GUIDED = False
COLOR = sys.stdout.isatty() and os.environ.get("TERM") != "dumb" and "NO_COLOR" not in os.environ


def progress(stage, percent, message):
    if not GUIDED:
        return
    filled = percent // 5
    bar = "█" * filled + "░" * (20 - filled)
    bar = f"\033[38;5;213m{bar}\033[0m" if COLOR else bar
    print(f"🐾 {stage:<11} {bar} {percent:3}%  {message}", flush=True)


def report(message):
    if GUIDED:
        LOG.info("%s", message)
    else:
        print(message, flush=True)


def guided_backup():
    snapshot = STATE / "guided-snapshot"
    if snapshot.is_file():
        print(f"🐾 Ранее созданный снимок Snapper №{snapshot.read_text().strip()}.", flush=True)
        return
    root = run("findmnt", "-rn", "--target", "/", "--output", "SOURCE,FSTYPE").strip()
    database = run("findmnt", "-rn", "--target", "/var/lib/pacman", "--output", "SOURCE,FSTYPE").strip()
    config = Path("/etc/snapper/configs/root")
    if (root == database and root.endswith(" btrfs") and shutil.which("snapper")
            and config.is_file() and re.search(r'(?m)^SUBVOLUME="/"\s*$', config.read_text())):
        number = run("snapper", "-c", "root", "create", "--print-number",
                     "--description", "Before FurrOS 4.3 migration").strip()
        if not number.isdecimal():
            raise MigrationError("Snapper did not return a snapshot number.")
        atomic_text(snapshot, number + "\n")
        print(f"🐾 Создан снимок Snapper №{number}.", flush=True)
    else:
        answer = input("Автоснимок недоступен. Есть полная резервная копия системы? [д/Н] ")
        if answer.strip().lower() not in {"д", "да", "y", "yes"}:
            raise MigrationError("Создайте резервную копию и повторите запуск.")


def apply_packages(config, operation, *packages, total=0, keyring=None):
    command = ["pacman", "--config", str(config)]
    if keyring is not None:
        command.extend(("--gpgdir", str(keyring), "--cachedir", str(PACKAGE_CACHE)))
    if GUIDED:
        run("env", "LC_ALL=C", *command, "--noconfirm",
            operation, *packages, capture=False, package_total=total)
    else:
        run(*command, operation, *packages, capture=False)


def output_chunks(pipe, waiting, *, action=""):
    if waiting:
        start = time.monotonic()
        last = start
        interval = 30 if action else 15
    while True:
        if waiting:
            ready, _, _ = select.select([pipe], [], [], interval)
            now = time.monotonic()
            if now - last >= interval:
                minutes, seconds = divmod(int(now - start), 60)
                if action:
                    print(f"🐾 {action} · {minutes}:{seconds:02d}. Не выключайте компьютер.", flush=True)
                else:
                    print(f"🐾 Получение и проверка пакетов · {minutes}:{seconds:02d}. "
                          "Установка ещё не началась.", flush=True)
                last = now
            if not ready:
                continue
        chunk = pipe.read1(65536)
        if not chunk:
            break
        yield chunk


def run(*args, capture=True, package_total=0):
    LOG.info("Run: %s", shlex.join(args))
    if not capture and LOG.handlers:
        # Keep prompts visible even when the child has not printed a newline.
        with subprocess.Popen(args, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              stdin=subprocess.DEVNULL if GUIDED else None) as process:
            decoder = codecs.getincrementaldecoder("utf-8")(errors="replace")
            handler = LOG.handlers[0]
            buffered = ""
            downloading = args[:3] == ("env", "LC_ALL=C", "pacman") and "--downloadonly" in args
            diagnostics = []
            changed = previous = 0
            action = "Установка и настройка пакетов" if package_total else {
                "dkms": "Сборка модулей ядра",
                "mkinitcpio": "Подготовка initramfs",
                "furrboot-update": "Обновление FurrBoot",
            }.get(args[0], "")
            waiting = GUIDED and (downloading or bool(action))
            for chunk in output_chunks(process.stdout, waiting, action=action):
                output = decoder.decode(chunk)
                if not GUIDED:
                    sys.stdout.write(output)
                    sys.stdout.flush()
                handler.stream.write(output)
                handler.flush()
                if downloading:
                    *lines, buffered = (buffered + output).split("\n")
                    for line in lines:
                        if "error: " in line and len(diagnostics) < 128:
                            diagnostics.append(line.rstrip("\r")[:2048])
                elif package_total:
                    *lines, buffered = (buffered + output).split("\n")
                    changed += sum(bool(re.match(
                        r"^\s*(?:\(\s*\d+/\s*\d+\)\s*)?(?:installing|upgrading|reinstalling|downgrading) ",
                        line,
                    )) for line in lines)
                    percent = min(99, 100 * changed // package_total)
                    if percent > previous and (percent >= previous + 5 or percent == 99):
                        progress("Установка", percent, f"Обработано пакетов: {changed}/{package_total}")
                        previous = percent
                    if GUIDED:
                        for line in lines:
                            if line.startswith(":: Running post-transaction hooks"):
                                print("🐾 Пакеты установлены. Завершаю настройку системы. "
                                      "Не выключайте компьютер.", flush=True)
                            elif re.match(r"^\(\s*\d+/\s*\d+\) Install DKMS modules", line):
                                print("🐾 Сборка модулей DKMS может занять несколько минут.", flush=True)
            tail = decoder.decode(b"", final=True)
            if tail:
                if not GUIDED:
                    sys.stdout.write(tail)
                handler.stream.write(tail)
            code = process.wait()
        LOG.info("Exit %d: %s", code, args[0])
        if code:
            if downloading and code == 1 and len(diagnostics) < 128:
                check_download_errors([*diagnostics, (buffered + tail).rstrip("\r")])
            program = "pacman" if args[:3] == ("env", "LC_ALL=C", "pacman") else args[0]
            raise MigrationError(f"{program} failed ({code}). See the migration log.")
        return ""
    result = subprocess.run(args, encoding="utf-8", errors="replace", stdout=subprocess.PIPE if capture else None,
                            stderr=subprocess.PIPE if capture else None, check=False)
    if result.stdout and args != ("pacman", "-Qql", "linux"):
        LOG.debug("stdout:\n%s", result.stdout.rstrip())
    if result.stderr:
        LOG.debug("stderr:\n%s", result.stderr.rstrip())
    LOG.info("Exit %d: %s", result.returncode, args[0])
    if result.returncode:
        raise MigrationError(f"{args[0]} failed ({result.returncode}): {(result.stderr or '').strip()}")
    return result.stdout or ""


def has_system_key(fingerprint):
    listing = run("gpg", "--no-options", "--batch", "--homedir", "/etc/pacman.d/gnupg",
                  "--with-colons", "--fingerprint", "--list-keys")
    return any(len(fields) > 9 and fields[0] == "fpr" and fields[9].upper() == fingerprint
               for fields in (line.split(":") for line in listing.splitlines()))


def fetch(url, target):
    run("curl", "--fail", "--silent", "--show-error", "--location", "--proto", "=https",
        "--proto-redir", "=https", "--connect-timeout", "15", "--speed-limit", "1024",
        "--speed-time", "60", "--max-time", "1800", "--retry", "2", "--retry-max-time", "1800",
        "--output", str(target), url)


def verify(gnupg, fingerprint, target):
    status = run("gpg", "--no-options", "--batch", "--homedir", str(gnupg), "--no-auto-key-retrieve",
                 "--assert-signer", fingerprint, "--status-fd", "1", "--verify", str(target) + ".sig", str(target))
    records = [line.split()[1:] for line in status.splitlines() if line.startswith("[GNUPG:] ") and line.split()[1:]]
    failures = {"BADSIG", "ERRSIG", "NO_PUBKEY", "EXPSIG", "EXPKEYSIG", "REVKEYSIG",
                "KEYEXPIRED", "SIGEXPIRED", "KEYREVOKED"}
    matching = any(row[0] == "VALIDSIG" and len(row) >= 10 and
                   (row[1] == fingerprint or len(row) >= 11 and row[10] == fingerprint) for row in records)
    if not matching or any(row[0] in failures for row in records):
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


def persist_arch_fallbacks(config):
    """Do not restore the old single Geo endpoint after a successful transaction."""
    sections = list(SECTION.finditer(config))
    for i, match in reversed(list(enumerate(sections))):
        if match[1] not in ARCH_REPOS:
            continue
        end = sections[i + 1].start() if i + 1 < len(sections) else len(config)
        body = config[match.end():end]
        sources = re.findall(r"(?m)^[ \t]*(?:Server|Include|CacheServer)[ \t]*=[^\n#]*", body)
        if len(sources) == 1 and re.fullmatch(r"\s*Server\s*=\s*" + re.escape(ARCH_MIRRORS[-1]) + r"\s*", sources[0]):
            records = "\n".join(f"Server = {url}" for url in ARCH_MIRRORS)
            config = config[:match.end()] + body.replace(sources[0], records, 1) + config[end:]
    return config


def arch_transaction_config(config):
    sections = list(SECTION.finditer(config))
    for index in range(len(sections) - 1, -1, -1):
        section = sections[index]
        if section[1] in ARCH_REPOS or section[1] == "options":
            continue
        LOG.info("Skipping third-party repository [%s] for this migration transaction", section[1])
        end = sections[index + 1].start() if index + 1 < len(sections) else len(config)
        config = config[:section.start()] + config[end:]
    return config


def arch_mirror_config(config, ranked, fallback, *, replace=()):
    """Add candidates to the transaction while retaining the installed Arch sources."""
    preferred = "".join(f"Server = {server}\n" for server in ranked)
    remaining = "".join(f"Server = {server}\n" for server in fallback)
    removed = {f"Server = {server}" for server in replace}
    sections = list(SECTION.finditer(config))
    for index in reversed(range(len(sections))):
        section = sections[index]
        if section[1] not in ARCH_REPOS:
            continue
        end = sections[index + 1].start() if index + 1 < len(sections) else len(config)
        body = config[section.end():end].strip("\n")
        if removed:
            body = "\n".join(line for line in body.splitlines() if line.strip() not in removed)
        config = config[:section.end()] + "\n" + preferred + body + "\n" + remaining + config[end:]
    return config


def frozen_transaction_config(base, source_config, database, stage, repositories, package_repo=None):
    """Make the apply run use exactly the databases used for the printed plan."""
    snapshot = stage / "checked-sync"
    snapshot.mkdir(mode=0o755)
    # The standalone launcher uses umask 077. Pacman's DownloadUser must
    # traverse both levels to read the public databases via file://.
    snapshot.chmod(0o711)
    sections = list(SECTION.finditer(base))
    options = next((base[match.start():sections[index + 1].start() if index + 1 < len(sections) else len(base)]
                    for index, match in enumerate(sections) if match[1] == "options"), "")
    if not options:
        raise MigrationError("Missing [options] in the Pacman transaction configuration.")
    content = [options.rstrip()]
    for repository in repositories:
        directory = snapshot / repository
        directory.mkdir(mode=0o755)
        directory.chmod(0o711)
        name = f"{repository}.db"
        origin = database / "sync" / name
        if origin.is_symlink() or not origin.is_file() or not origin.stat().st_size:
            raise MigrationError(f"No checked database for [{repository}].")
        for suffix in ("", ".sig"):
            source = origin.with_name(name + suffix)
            if source.is_symlink():
                raise MigrationError(f"Unexpected symlink for the [{repository}] database.")
            if source.is_file():
                destination = directory / source.name
                shutil.copyfile(source, destination)
                destination.chmod(0o644)
        prefix = ("pacman-conf", "--config", str(source_config), "--repo", repository)
        siglevel = run(*prefix, "SigLevel").split()
        usage = run(*prefix, "Usage").split()
        entries = [f"[{repository}]", f"Server = {directory.as_uri()}"]
        if siglevel:
            entries.append("SigLevel = " + " ".join(siglevel))
        if usage:
            entries.append("Usage = " + " ".join(usage))
        content.append("\n".join(entries))
    if package_repo is not None:
        content.append(repo_block(package_repo.as_uri()).strip())
    config = stage / "checked.conf"
    config.write_text("\n\n".join(content) + "\n", encoding="utf-8")
    prefix = ("pacman-conf", "--config", str(config))
    names = [*repositories, *(["furros"] if package_repo is not None else [])]
    if run(*prefix, "--repo-list").splitlines() != names:
        raise MigrationError("Unexpected repository in the checked transaction.")
    for repository in names:
        repo_args = (*prefix, "--repo", repository)
        directory = package_repo if repository == "furros" else snapshot / repository
        if run(*repo_args, "Server").splitlines() != [directory.as_uri()]:
            raise MigrationError(f"Unexpected database source for [{repository}].")
        if run(*repo_args, "CacheServer").splitlines():
            raise MigrationError(f"Unexpected remote package cache for [{repository}].")
    return config


def cache_transaction(config, database, keyring, operation, packages, mirrors=ARCH_MIRRORS):
    """Download only the checked versions before touching the installed packages."""
    candidates = list(mirrors)
    active = config
    while True:
        try:
            run("env", "LC_ALL=C", "pacman", "--config", str(active), "--dbpath", str(database),
                "--gpgdir", str(keyring), "--cachedir", str(PACKAGE_CACHE),
                operation, "--downloadonly", "--noconfirm", *packages, capture=False)
            return
        except PackageDownloadError as error:
            # Keep the approved sync databases, cached files, keyring and local
            # FurrOS repository. Only the temporary Arch server order can change.
            candidates = [m for m in candidates if urlsplit(m).hostname not in error.hosts]
            if not candidates:
                raise MigrationError(str(error)) from error
            alternate = candidates.pop(0)
            LOG.warning("Retrying %s via %s with the approved package versions", error.filename, alternate)
            if GUIDED:
                print(f"🐾 Не удалось скачать {error.filename}. Пробую другое зеркало Arch.", flush=True)
            active = config.with_name("retry-arch.conf")
            active.write_text(arch_mirror_config(config.read_text(encoding="utf-8"),
                                                 [alternate, *candidates], [], replace=mirrors),
                              encoding="utf-8")


def migration_profile(installed, repositories, pending, force_legacy=False):
    legacy_boot = any(LEGACY_BOOT_PACKAGES.match(name) for name in installed)
    if force_legacy or pending or legacy_boot or any(name.startswith("cachyos") for name in repositories):
        return "legacy"
    return "arch"


def uses_nvidia_dkms(installed):
    return any(NVIDIA_DKMS_PACKAGE.fullmatch(name) for name in installed)


def nvidia_kernel_packages(installed):
    return {name for name in installed
            if NVIDIA_BINARY_PACKAGE.fullmatch(name) or NVIDIA_DKMS_PACKAGE.fullmatch(name)}


def stock_kernel():
    """Resolve the installed linux package, never the first leftover modules tree."""
    try:
        listing = run("pacman", "-Qql", "linux")
    except MigrationError as error:
        raise MigrationError(
            "Не удалось прочитать список файлов пакета linux. Не перезагружайтесь. Проверьте pacman -Qk linux."
            if GUIDED else "Cannot read the installed linux package. Do not reboot. Check pacman -Qk linux."
        ) from error
    files = {"pkgbase": set(), "vmlinuz": set()}
    for path in listing.splitlines():
        match = re.fullmatch(r"/usr/lib/modules/([0-9][A-Za-z0-9_.+-]*)/(pkgbase|vmlinuz)", path)
        if match:
            files[match[2]].add(match[1])
    failure = ("Не удалось подтвердить единственное штатное ядро Arch и его файлы. "
               "Не перезагружайтесь. Проверьте pacman -Qk linux и сохраните журнал."
               if GUIDED else "Cannot verify a unique installed Arch linux kernel and its files. "
               "Do not reboot. Check pacman -Qk linux and save the log.")
    if len(files["pkgbase"]) != 1 or files["pkgbase"] != files["vmlinuz"]:
        LOG.error("Inconsistent stock kernel package paths: %s", files)
        raise MigrationError(failure)
    kernel, = files["pkgbase"]
    directory = MODULES / kernel
    marker, image = directory / "pkgbase", directory / "vmlinuz"
    if (directory.is_symlink() or marker.is_symlink() or image.is_symlink()
            or not marker.is_file() or not image.is_file() or not image.stat().st_size
            or marker.read_bytes().strip() != b"linux"):
        LOG.error("Invalid stock kernel files in %s", directory)
        raise MigrationError(failure)
    LOG.info("Verified installed stock linux kernel %s from the pacman package list", kernel)
    return kernel


def verify_nvidia_kernel(installed, rebuild=False):
    drivers = nvidia_kernel_packages(installed)
    if not drivers:
        return False
    uses_dkms = uses_nvidia_dkms(installed)
    kernel = stock_kernel()
    runtime = {name: installed[name].split(":", 1)[-1].rsplit("-", 1)[0] for name in installed
               if NVIDIA_RUNTIME_PACKAGE.fullmatch(name)}
    if uses_dkms:
        headers = MODULES / kernel / "build"
        if not (headers / "Makefile").is_file():
            raise MigrationError(
                f"Для NVIDIA DKMS не найдены linux-headers для {kernel}. Не перезагружайтесь."
                if GUIDED else f"NVIDIA DKMS requires matching Arch linux-headers for {kernel}. Do not reboot."
            )

    def module_matches():
        try:
            vermagic = run("modinfo", "-k", kernel, "-F", "vermagic", "nvidia").split()
            if not vermagic or vermagic[0] != kernel:
                return False
            if runtime:
                version = run("modinfo", "-k", kernel, "-F", "version", "nvidia").strip()
                if not version or any(version != expected for expected in runtime.values()):
                    LOG.error("NVIDIA module %s for %s does not match the installed libraries: %s",
                              version, kernel, runtime)
                    return False
        except MigrationError:
            return False
        return True

    rebuilt = not module_matches()
    if rebuilt:
        if not rebuild or not uses_dkms:
            raise MigrationError(
                f"Модуль NVIDIA не подходит к ядру {kernel} или библиотекам NVIDIA. Не перезагружайтесь."
                if GUIDED else f"NVIDIA has no matching module for Arch linux {kernel}. Keep the current kernel."
            )
        try:
            run("dkms", "autoinstall", "-k", kernel, capture=False)
        except MigrationError as error:
            raise MigrationError(
                f"DKMS не смог собрать модуль для {kernel}. Не перезагружайтесь. {error}"
                if GUIDED else f"DKMS failed for Arch linux {kernel}. Keep the current kernel. {error}"
            ) from error
        if not module_matches():
            raise MigrationError(
                f"После сборки DKMS модуль NVIDIA не подходит к ядру {kernel} или библиотекам NVIDIA. "
                "Не перезагружайтесь." if GUIDED else
                f"DKMS did not produce a matching NVIDIA module for Arch linux {kernel}. Keep the current kernel."
            )
    LOG.info("Verified NVIDIA module for Arch linux %s: %s", kernel, ", ".join(sorted(drivers)))
    return rebuilt


def dkms_header_targets(installed, *, resume):
    """Avoid a second rebuild of the same DKMS modules after the stock kernel boot."""
    if not uses_nvidia_dkms(installed):
        return []
    if resume and installed.get("linux") and installed["linux"] == installed.get("linux-headers"):
        try:
            run("pacman", "-Qk", "linux-headers")
            verify_nvidia_kernel(installed)
        except MigrationError:
            LOG.warning("Scheduling a fresh copy of the stock kernel headers for DKMS")
        else:
            # A normal system upgrade can still select newer headers and kernel together.
            LOG.info("Keeping verified kernel headers and NVIDIA module from phase 1")
            return []
    return ["linux-headers"]


def verify_dkms_plan(installed, planned, *, require_headers=False):
    if require_headers and "linux-headers" not in planned:
        raise MigrationError("В плане пропущен обязательный пакет linux-headers для NVIDIA DKMS."
                             if GUIDED else "Required linux-headers for NVIDIA DKMS are missing from the plan.")
    if not uses_nvidia_dkms(installed) or not {"linux", "linux-headers"}.intersection(planned):
        return
    kernel = planned["linux"][1] if "linux" in planned else installed.get("linux")
    headers = planned["linux-headers"][1] if "linux-headers" in planned else installed.get("linux-headers")
    if not kernel or not headers or (kernel != headers and run("vercmp", kernel, headers).strip() != "0"):
        raise MigrationError(
            f"Для DKMS нужны совместимые версии linux и linux-headers. В плане {kernel} и {headers}. "
            "Проверьте зеркала и пакеты, исключённые из обновления." if GUIDED else
            f"DKMS requires matching linux and linux-headers. Planned versions: {kernel} and {headers}."
        )


def check_source_version(release, branded=None, *, allow_target=False):
    observed = [value.strip("\"'") for key, _, value in (line.partition("=") for line in release.splitlines())
                if key == "VERSION_ID" and value]
    if branded is not None:
        observed.append(branded)
    if not observed:
        raise MigrationError("Could not identify the installed FurrOS version.")
    for version in observed:
        # Accept both the short Beta label and its explicit .0 form.
        if re.fullmatch(r"1\.0-beta\.[1-4]", version):
            continue
        match = re.fullmatch(r"1\.0-beta\.(\d+)\.(\d+)((?:\.\d+)*)", version)
        if match:
            branch, extra = (int(match[1]), int(match[2])), match[3]
            if (1, 0) <= branch < (4, 3) or (branch == (4, 3) and not extra and allow_target):
                continue
        elif version == "1.0" and re.search(r'(?m)^BUILD_ID=(?:"rolling"|rolling)$', release):
            continue
        elif re.fullmatch(r"\d+(?:\.\d+)+(?:[A-Za-z0-9.+-]*)", version):
            raise MigrationError(f"FurrOS {version} is outside this migration's source versions. Use furros-update.")
        else:
            raise MigrationError(f"Unrecognized installed FurrOS version {version!r}.")
        raise MigrationError(f"FurrOS {version} does not need migration to 4.3. Use furros-update.")


def machine(from_legacy=False, recovering=False, allow_target=False):
    release = migration_identity(recovering)
    for line in release.splitlines():
        if line.partition("=")[0] in {"ID", "VERSION", "VERSION_ID", "BUILD_ID", "IMAGE_VERSION"}:
            LOG.info("Installed release: %s", line)
    if os.uname().machine != "x86_64" or not re.search(r'(?m)^ID=(?:"furros"|furros)$', release):
        raise MigrationError("Only installed FurrOS on x86_64 is supported.")
    build = Path("/") / BUILD_VERSION
    check_source_version(release, build.read_text(encoding="utf-8").strip() if build.is_file() else None,
                         allow_target=allow_target)
    if Path("/run/archiso").exists() or Path("/var/lib/pacman/db.lck").exists():
        raise MigrationError("Use the installed system and close other Pacman processes first.")
    if PREVIOUS_BOOT_STATE.is_file() and PREVIOUS_BOOT_STATE.read_text(encoding="utf-8").strip() != "complete":
        raise MigrationError("Finish the in-progress FurrOS 4.2 boot transition before migrating to 4.3.")
    installed = dict(line.split(maxsplit=1) for line in run("pacman", "-Q").splitlines())
    unsupported = [name for name in installed if UNTESTED_PACKAGES.match(name)]
    repositories = run("pacman-conf", "--repo-list").splitlines()
    pending = (STATE / "legacy-boot").exists()
    legacy_profile = migration_profile(installed, repositories, pending, from_legacy) == "legacy"
    nvidia = {name for name in installed if NVIDIA_PACKAGES.match(name)}
    legacy = [name for name in installed if LEGACY_BOOT_PACKAGES.match(name)]
    if Path("/usr/local/bin/furrboot-update").exists() or Path("/usr/bin/furrboot-update").exists():
        legacy.append("FurrBoot")
    if not legacy_profile:
        unsupported.extend(legacy)
    if unsupported:
        raise MigrationError("Untested bootloader, kernel, desktop or driver: " + ", ".join(sorted(set(unsupported))))
    if not legacy_profile and not {"linux", "grub"} <= set(installed):
        raise MigrationError("This migration requires the stock Arch linux kernel and GRUB.")
    if nvidia_kernel_packages(installed) and not recovering:
        if uses_nvidia_dkms(installed):
            for command in ("dkms", "modinfo"):
                if not shutil.which(command):
                    raise MigrationError(f"NVIDIA DKMS migration needs {command}.")
            LOG.info("NVIDIA DKMS detected. The plan includes Arch linux-headers and verifies the module before reboot.")
        else:
            verify_nvidia_kernel(installed)
    elif not nvidia_kernel_packages(installed) and Path("/sys/module/nvidia").is_dir():
        raise MigrationError("The NVIDIA kernel module is loaded without a supported driver package.")
    elif nvidia:
        LOG.info("Keeping NVIDIA userspace packages with no active NVIDIA kernel driver: %s", ", ".join(sorted(nvidia)))
    if legacy_profile:
        LOG.info("Legacy boot packages preserved for recovery: %s", ", ".join(sorted(set(legacy))) or "none")
    return installed, legacy_profile


def stock_entry(esp, *, main_only=False, installed_kernel=None):
    """Match the normal boot pair, never a snapshot or safe-graphics rescue entry."""
    entries = []
    for path in sorted((esp / "loader/entries").glob("*.conf")):
        if path.is_symlink() or not path.is_file() or re.search(r"\+0(?:-\d+)?\.conf$", path.name):
            continue
        fields = {}
        for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
            parts = line.split(maxsplit=1)
            if len(parts) == 2:
                fields.setdefault(parts[0], []).append(parts[1].strip())
        kind = fields.get("furrboot-kind")
        if kind != ["main"] and (main_only or kind != ["kernel"]):
            continue
        kernels = fields.get("linux", [])
        if len(kernels) != 1:
            continue
        kernel = kernels[0]
        if ".." in PurePosixPath(kernel).parts:
            continue
        if kernel == "/furrboot/kernels/linux/vmlinuz":
            initrd = "/furrboot/kernels/linux/initramfs.img"
        elif kernel.startswith("/") and kernel.endswith("/vmlinuz-linux"):
            initrd = kernel.removesuffix("vmlinuz-linux") + "initramfs-linux.img"
        else:
            continue
        if fields.get("initrd") != [initrd]:
            continue
        if installed_kernel is not None:
            # FurrBoot can read the original /boot or copies on the ESP.
            copied = kernel == "/furrboot/kernels/linux/vmlinuz"
            image = esp / kernel.lstrip("/") if copied else BOOT_FILES / "vmlinuz-linux"
            ramdisk = esp / initrd.lstrip("/") if copied else BOOT_FILES / "initramfs-linux.img"
            if (image.is_symlink() or ramdisk.is_symlink() or not image.is_file() or not ramdisk.is_file()
                    or not ramdisk.stat().st_size
                    or not filecmp.cmp(image, MODULES / installed_kernel / "vmlinuz", shallow=False)):
                LOG.error("Stale or missing boot files for linux %s in %s", installed_kernel, path.name)
                continue
        LOG.info("Stock linux entry %s (%s): %s, %s", path.name, kind[0], kernel, initrd)
        entries.append(kind[0])
    if "main" in entries:
        return "main"
    if "kernel" in entries:
        return "kernel"
    raise MigrationError(
        "В FurrBoot не найдена ожидаемая запись для linux с соответствующим initramfs. "
        "Сохраните отчёт. Не удаляйте рабочее ядро и не продолжайте переход."
        if GUIDED else "FurrBoot has no matching normal stock linux entry. Keep the working kernel and save the report."
    )


def reboot_hint(kind):
    if kind in {"grub", "limine"}:
        menu = "GRUB" if kind == "grub" else "Limine"
        if GUIDED:
            return f"Перезагрузитесь, выберите штатное ядро Arch (linux) в меню {menu} и повторите запуск мигратора."
        return f"Reboot into the stock Arch kernel (linux) from {menu}, then rerun the same migration command."
    if GUIDED:
        item = ("на главном экране FurrBoot выберите «FurrOS» с подписью «Стандартное ядро»"
                if kind == "main" else "в списке ядер FurrBoot выберите «Стандартное ядро» (linux)")
        return f"Перезагрузитесь, {item} и повторите запуск мигратора. Не выбирайте CachyOS (linux-cachyos, ранее linux-furros) или Zen."
    item = ("the FurrOS tile marked Standard kernel on the main screen"
            if kind == "main" else "Standard kernel (linux) in the FurrBoot kernel list")
    return f"Reboot, select {item} and rerun the same migration command. Do not select CachyOS (linux-cachyos, formerly linux-furros) or Zen."


def verify_stock_boot(bios_kind=None):
    kernel = os.uname().release
    expected = stock_kernel()
    if kernel != expected:
        LOG.warning("Wrong running kernel %s after phase 1, expected %s", kernel, expected)
        hint = reboot_hint(bios_kind or stock_entry(legacy_esp(), installed_kernel=expected))
        prefix = (f"Сейчас загружено ядро {kernel}, требуется {expected}."
                  if GUIDED else f"Running kernel {kernel}, expected {expected}.")
        raise MigrationError(f"{prefix} {hint}")
    LOG.info("Verified running stock linux kernel %s", kernel)


def firmware_boot_records():
    if not EFI.is_dir():
        raise MigrationError(
            "Linux does not expose UEFI firmware. Boot the installed system from its FurrBoot UEFI entry "
            "and check whether noefi or efi=noruntime is set in /proc/cmdline."
        )
    variables = EFI / "efivars"
    try:
        return run("efibootmgr", "-v")
    except MigrationError as error:
        if not variables.is_dir():
            raise MigrationError(
                "UEFI was detected, but the kernel did not expose efivarfs. "
                "Check whether noefi or efi=noruntime is set in /proc/cmdline."
            ) from error
        if variables.is_mount():
            raise MigrationError("UEFI was detected, but efibootmgr could not read its variables. "
                                 "See the migration log.") from error

    # A private, read-only mount also works in --check without changing the host's mount table.
    try:
        return run("unshare", "--mount", "--propagation", "private", "--", "/bin/sh", "-ec",
                   'mount -t efivarfs -o ro,nosuid,nodev,noexec efivarfs "$1" && exec efibootmgr -v',
                   "furros-efi", str(variables))
    except (MigrationError, OSError) as error:
        raise MigrationError("UEFI was detected, but efivarfs could not be read even with a temporary mount. "
                             "See the migration log.") from error


def check_secure_boot():
    if not EFI.is_dir():
        return
    variable = EFI / "efivars" / SECURE_BOOT_VARIABLE
    try:
        data = variable.read_bytes()
    except FileNotFoundError:
        LOG.info("The Secure Boot firmware variable is unavailable.")
        return
    if len(data) != 5 or data[4] not in {0, 1}:
        raise MigrationError("Unexpected Secure Boot firmware variable. Leave the existing boot path unchanged.")
    if data[4] == 1:
        raise MigrationError("This migration does not support a Secure Boot signing setup. Keep the existing boot path.")


class BootSelection(MigrationError):
    def __init__(self, number, records):
        self.number = number
        self.records = records
        super().__init__(f"Для продолжения выберите FurrBoot (Boot{number}) "
                         "в разовом меню UEFI и повторите ту же команду.")


def direct_furrboot(records, uuid):
    matches = []
    for number, entry in re.findall(r"(?im)^Boot([0-9a-f]{4})\*[ \t]+([^\n]+)", records):
        part = EFI_PARTITION_PATH.search(entry)
        if (part and part[1].lower() == uuid.lower()
                and re.fullmatch(r"(?i)/(?:File\(\\EFI\\FurrOS\\furrboot\.efi\)|"
                                 r"\\EFI\\FurrOS\\furrboot\.efi)(?:RC|0000424f)?[ \t]*",
                                 entry[part.end():])):
            matches.append(number.upper())
    if len(matches) == 1 and len(re.findall(rf"(?im)^Boot{matches[0]}[* \t]", records)) == 1:
        return matches[0]
    return None


def offer_boot_once(selection, writable):
    number, records = selection.number, selection.records
    print(selection)
    if re.search(r"(?im)^BootNext:", records):
        print("Разовая загрузка уже назначена. Проверьте её через sudo efibootmgr -v.")
        return
    if not writable or not sys.stdin.isatty():
        print(f"Разовая загрузка с этого ПК: sudo efibootmgr -n {number}")
        return
    answer = input(f"Назначить Boot{number} только на следующую загрузку? "
                   "ПК останется включён. [д/Н] ")
    if answer.strip().lower() not in {"да", "д", "yes", "y"}:
        return
    if firmware_boot_records() != records:
        raise MigrationError("Записи UEFI изменились. Проверьте их повторно.")
    run("efibootmgr", "-n", number)
    updated = firmware_boot_records()
    if not re.search(rf"(?im)^BootNext:[ \t]*{number}[ \t]*$", updated):
        raise MigrationError("UEFI не подтвердила BootNext. Проверьте sudo efibootmgr -v.")
    print("Разовая загрузка подтверждена. Сохраните работу и перезагрузитесь.")


def legacy_esp():
    records = firmware_boot_records()
    current = re.search(r"(?m)^BootCurrent:\s*([0-9A-Fa-f]{4})\s*$", records)
    if not current:
        raise MigrationError("UEFI variables are readable, but the firmware did not report BootCurrent. "
                             "Boot the installed system from its FurrBoot UEFI entry.")
    entries = re.findall(rf"(?im)^Boot{current[1]}\*?[ \t]+([^\n]+)", records)
    partition = EFI_PARTITION_PATH.search(entries[0]) if len(entries) == 1 else None
    alternate = None
    if partition and re.fullmatch(
            r"(?i)/(?:File\(\\EFI\\BOOT\\BOOTX64\.EFI\)|\\EFI\\BOOT\\BOOTX64\.EFI)(?:RC|0000424f)?[ \t]*",
            entries[0][partition.end():]):
        alternate = direct_furrboot(records, partition[1])
        if not alternate:
            raise MigrationError("Загрузка через BOOTX64.EFI. Нет однозначной активной записи "
                                 "FurrBoot на этом разделе. Сохраните вывод sudo efibootmgr -v.")
    elif not partition or not FURRBOOT_PATH.match(entries[0][partition.end():]):
        raise MigrationError("Boot from your existing FurrBoot entry before running legacy migration.")
    esp = run("bootctl", "--print-esp-path").strip()
    if esp not in {"/boot", "/boot/efi", "/efi"}:
        raise MigrationError("Mount the existing FurrBoot EFI partition before migrating.")
    mount = run("findmnt", "-rn", "--mountpoint", esp, "--output", "FSTYPE,PARTUUID,OPTIONS").splitlines()
    fat = [line.split() for line in mount if line.split() and line.split()[0] == "vfat"]
    if (len(fat) != 1 or len(fat[0]) != 3
            or fat[0][1].lower() != partition[1].lower() or "rw" not in fat[0][2].split(",")):
        raise MigrationError("The writable FurrBoot ESP must match BootCurrent by GPT PARTUUID.")
    if not (Path(esp) / "EFI/FurrOS/furrboot.efi").is_file() or not shutil.which("furrboot-update"):
        raise MigrationError("FurrBoot's EFI file or menu updater is missing.")
    if FURROS_SETTINGS.is_symlink() or not FURROS_SETTINGS.parent.is_dir():
        raise MigrationError("Expected the existing /etc/furros settings directory.")
    if alternate:
        verify_boot_scope(Path(esp))
        raise BootSelection(alternate, records)
    LOG.info("Verified current FurrBoot UEFI entry %s on %s", current[1], esp)
    return Path(esp)


def grub_esp():
    if not EFI.is_dir():
        return None
    esp = run("bootctl", "--print-esp-path").strip()
    if esp not in {"/boot", "/boot/efi", "/efi"}:
        raise MigrationError("Mount the existing EFI system partition before migrating.")
    records = firmware_boot_records()
    current = re.search(r"(?m)^BootCurrent:[ \t]*([0-9A-Fa-f]{4})[ \t]*$", records)
    paths = re.findall(rf"(?im)^Boot{current[1]}\*?[ \t]+([^\n]+)", records) if current else []
    partition = EFI_PARTITION_PATH.search(paths[0]) if len(paths) == 1 else None
    mount = run("findmnt", "-rn", "--mountpoint", esp, "--output", "FSTYPE,PARTUUID,OPTIONS").split()
    if (not partition or len(mount) != 3 or mount[0] != "vfat" or mount[1].lower() != partition[1].lower()
            or "rw" not in mount[2].split(",")):
        raise MigrationError("The writable EFI system partition must match BootCurrent by GPT PARTUUID.")
    return Path(esp)


def legacy_boot_partition(installed):
    if EFI.is_dir():
        return legacy_esp(), None
    limine = []
    for path in (Path("/efi"), BOOT_FILES / "efi", BOOT_FILES):
        if not (path / "limine/limine-bios.sys").is_file():
            continue
        mount = mounted_filesystem(str(path))
        if (mount.get("target") != str(path) or mount.get("fstype") != "vfat"
                or "rw" not in (mount.get("options") or "").split(",")
                or not (path / "limine/limine.conf").is_file()):
            raise MigrationError(f"Mount the existing writable Limine boot partition at {path}.")
        limine.append(path)
    grub = BOOT_FILES / "grub"
    has_grub = ("grub" in installed and (grub / "i386-pc/normal.mod").is_file()
                and (grub / "grub.cfg").is_file())
    if has_grub and not limine:
        run("grub-script-check", str(grub / "grub.cfg"))
        if not shutil.which("grub-mkconfig"):
            raise MigrationError("GRUB on BIOS requires grub-mkconfig.")
        return None, "grub"
    if len(limine) == 1 and not has_grub and shutil.which("furrboot-update"):
        return limine[0], "limine"
    raise MigrationError("BIOS migration requires one existing, identifiable GRUB or Limine installation.")


def update_bios_grub():
    image = BOOT_FILES / "vmlinuz-linux"
    ramdisk = BOOT_FILES / "initramfs-linux.img"
    expected = MODULES / stock_kernel() / "vmlinuz"
    if (image.is_symlink() or ramdisk.is_symlink() or not image.is_file() or not ramdisk.is_file()
            or not ramdisk.stat().st_size or not filecmp.cmp(image, expected, shallow=False)):
        raise MigrationError("Stale or missing stock GRUB kernel or initramfs. Keep the existing boot entry.")
    config = BOOT_FILES / "grub/grub.cfg"
    with tempfile.TemporaryDirectory() as directory:
        staged = Path(directory) / "grub.cfg"
        run("grub-mkconfig", "-o", str(staged), capture=False)
        run("grub-script-check", str(staged))
        text = staged.read_text(encoding="utf-8")
        for entry in re.split(r"(?m)^[ \t]*menuentry\b", text)[1:]:
            if (re.search(r"(?m)^[ \t]*linux[ \t]+\S*/vmlinuz-linux(?:[ \t]|$)", entry)
                    and re.search(r"(?m)^[ \t]*initrd[ \t]+[^\n]*?/initramfs-linux\.img(?:[ \t]|$)", entry)):
                atomic_text(config, text)
                return "grub"
    raise MigrationError("Generated GRUB menu has no entry for the stock Arch kernel and initramfs.")


def mounted_filesystem(target):
    mounts = json.loads(run("findmnt", "--json", "--list", "--target", target, "--output",
                            "TARGET,SOURCE,FSTYPE,UUID,PARTUUID,OPTIONS"))["filesystems"]
    if len(mounts or []) != 1:
        raise MigrationError(f"Could not identify the mounted filesystem for {target}.")
    return mounts[0]


def filesystem_identity(mount):
    if not mount.get("uuid") and not mount.get("partuuid"):
        raise MigrationError(f"No stable filesystem identifier at {mount.get('target')}.")
    source = mount.get("source") or ""
    subvolume = source.partition("[")[2]
    return [mount.get(key) for key in ("target", "fstype", "uuid", "partuuid")] + [subvolume]


def read_boot_scope(path):
    if path.is_symlink() or path.exists() and not path.is_file():
        raise MigrationError("Unexpected boot backup identity file.")
    if not path.is_file():
        return None
    result = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(result, dict):
        raise MigrationError("Invalid boot backup identity file.")
    return result


def migration_identity(recovering):
    release = Path("/etc/os-release").read_text(encoding="utf-8")
    if recovering and re.search(r'(?m)^ID=(?:"arch"|arch)$', release):
        identity = STATE / "os-release.before"
        scope = read_boot_scope(STATE / "boot-scope.json")
        if (identity.is_file() and not identity.is_symlink() and scope is not None
                and scope.get("root") == filesystem_identity(mounted_filesystem("/"))):
            LOG.warning("Recovered the FurrOS identity from the backup after an interrupted filesystem package update")
            return identity.read_text(encoding="utf-8")
    return release


def verify_boot_scope(esp, *, save=False):
    """Make sure updates reach the mounted /boot and the same ESP as the backup."""
    fstab = json.loads(run("findmnt", "--fstab", "--evaluate", "--json", "--list",
                           "--output", "TARGET,SOURCE,FSTYPE"))["filesystems"]
    expected = [entry for entry in fstab or [] if entry.get("target") == "/boot"]
    if len(expected) > 1:
        raise MigrationError("More than one /boot mount in /etc/fstab.")
    actual = mounted_filesystem("/boot")
    if "rw" not in (actual.get("options") or "").split(","):
        raise MigrationError("/boot is not on a writable mounted filesystem.")
    source = (actual.get("source") or "").split("[", 1)[0]
    if expected and (actual.get("target") != "/boot" or os.path.realpath(source) != os.path.realpath(expected[0]["source"])):
        raise MigrationError("Mount the /boot filesystem from /etc/fstab before applying the migration.")
    # Keep persistent identifiers, avoiding the unstable /dev/sdX spelling.
    scopes = {"boot": filesystem_identity(actual), "esp": None,
              "root": filesystem_identity(mounted_filesystem("/"))}
    if esp is not None:
        mounted = run("findmnt", "-rn", "--mountpoint", str(esp), "--output", "PARTUUID").strip()
        gpt = re.fullmatch(r"[a-fA-F0-9-]{36}", mounted)
        bios = not EFI.is_dir()
        if not (gpt or bios and re.fullmatch(r"[a-fA-F0-9]{8}-[a-fA-F0-9]{2}", mounted)):
            raise MigrationError("The mounted boot partition has no valid PARTUUID.")
        scopes["esp"] = [str(esp), mounted.lower()]
        if bios:
            scopes["bootloader"] = "limine"
    path = STATE / "boot-scope.json"
    previous = read_boot_scope(path)
    if previous is not None:
        if previous.get("root") is None:
            legacy_scope = {"boot": scopes["boot"][:-1], "esp": scopes["esp"]}
            if previous == legacy_scope:
                if save:
                    atomic_text(path, json.dumps(scopes, sort_keys=True) + "\n")
                return
        if previous != scopes:
            raise MigrationError("The /boot or EFI filesystem changed since the migration backup was made.")
    elif save:
        atomic_text(path, json.dumps(scopes, sort_keys=True) + "\n")


def backup_boot(esp):
    backup = STATE / "boot-recovery"
    backup.mkdir(mode=0o700, exist_ok=True)
    if (backup / "ready").exists() or (backup / "ready").is_symlink():
        verify_boot_backup(esp)
        return
    atomic_text(backup / "mounts.txt", run(
        "findmnt", "-rn", "--output", "TARGET,SOURCE,FSTYPE,UUID,PARTUUID"
    ))
    if esp is not None and EFI.is_dir():
        atomic_text(backup / "efibootmgr.txt", firmware_boot_records())
    locations = {"boot": Path("/boot")}
    if esp is not None and esp != Path("/boot"):
        locations["esp"] = esp
    for name, location in locations.items():
        temporary = backup / f"{name}.tar.partial"
        archive = backup / f"{name}.tar"
        run("tar", "--one-file-system", "-cf", str(temporary), "-C", str(location), ".")
        run("tar", "-tf", str(temporary))
        temporary.replace(archive)
        atomic_text(backup / f"{name}.sha256", run("sha256sum", str(archive)))
    atomic_text(backup / "ready", "complete\n")


def verify_boot_backup(esp):
    backup = STATE / "boot-recovery"
    ready = backup / "ready"
    if backup.is_symlink() or ready.is_symlink() or not ready.is_file() or ready.read_text(encoding="utf-8").strip() != "complete":
        raise MigrationError("The boot recovery backup is missing or incomplete.")
    names = ("boot", "esp") if esp is not None and esp != Path("/boot") else ("boot",)
    for name in names:
        archive, checksum = backup / f"{name}.tar", backup / f"{name}.sha256"
        if any(path.is_symlink() or not path.is_file() for path in (archive, checksum)):
            raise MigrationError(f"The {name} recovery archive or checksum is missing.")
        expected = checksum.read_text(encoding="utf-8").split(maxsplit=1)
        if (not expected or not re.fullmatch(r"[a-f0-9]{64}", expected[0])
                or run("sha256sum", str(archive)).split(maxsplit=1)[0] != expected[0]):
            raise MigrationError(f"The {name} recovery archive checksum does not match.")


def legacy_resume(release_journal=None, bios_kind=None):
    if STATE.is_symlink() or STATE.exists() and (STATE.stat().st_uid != 0 or STATE.stat().st_mode & 0o077):
        raise MigrationError(f"Expected a private root-owned backup directory: {STATE}.")
    marker = STATE / "legacy-boot"
    if marker.is_symlink():
        raise MigrationError("Unexpected symbolic link for the legacy migration state.")
    boot_id = Path("/proc/sys/kernel/random/boot_id").read_text(encoding="utf-8").strip()
    if not marker.exists():
        return marker, boot_id, False
    phase = marker.read_text(encoding="utf-8").strip()
    if phase == "complete":
        return marker, boot_id, "complete"
    if phase == "arch-installed":
        return marker, boot_id, "arch-installed"
    if phase == "arch-installing":
        return marker, boot_id, "arch-installing"
    try:
        if str(uuid.UUID(phase)) != phase:
            raise ValueError(phase)
    except ValueError as error:
        raise MigrationError("Invalid legacy migration state. Keep the backup and consult the migration log.") from error
    if phase == boot_id:
        raise MigrationError(reboot_hint(bios_kind or stock_entry(legacy_esp(), installed_kernel=stock_kernel())))
    if not (release_journal is not None and release_journal.get("legacy") is True
            and release_journal.get("boot_id") == boot_id and release_journal.get("kernel") == os.uname().release):
        verify_stock_boot(bios_kind)
    else:
        LOG.info("Retrying the release transaction in the verified stock-kernel boot session")
    return marker, boot_id, True


def update_furrboot(esp, make_default=False, bios_kind=None):
    previous = None
    if make_default:
        previous = FURROS_SETTINGS.read_text(encoding="utf-8") if FURROS_SETTINGS.exists() else None
        settings = [line for line in (previous or "").splitlines() if not re.match(r"\s*KERNEL\s*=", line)]
        atomic_text(FURROS_SETTINGS, "\n".join([*settings, "KERNEL=linux", ""]))
    try:
        run("furrboot-update", "--boot", str(esp), capture=False)
        kind = stock_entry(esp, main_only=make_default, installed_kernel=stock_kernel())
        if bios_kind == "limine":
            menu = (esp / "limine/limine.conf").read_text(encoding="utf-8")
            kernel = "/vmlinuz-linux" if esp == BOOT_FILES else "/furrboot/kernels/linux/vmlinuz"
            initrd = "/initramfs-linux.img" if esp == BOOT_FILES else "/furrboot/kernels/linux/initramfs.img"
            entries = [[line.strip() for line in entry.splitlines()]
                       for entry in re.split(r"(?m)^/+", menu)[1:]]
            if not any({f"path: boot():{kernel}", f"module_path: boot():{initrd}"} <= set(lines)
                       for lines in entries if lines and (not make_default or lines[0] == "FurrOS")):
                raise MigrationError("Generated Limine menu has no entry for the stock Arch kernel and initramfs.")
            return "limine"
        return kind
    except (MigrationError, OSError):
        if make_default:
            if previous is None:
                FURROS_SETTINGS.unlink(missing_ok=True)
                sync_directory(FURROS_SETTINGS.parent)
            else:
                atomic_text(FURROS_SETTINGS, previous)
        raise


def local_package_signature_options(config):
    sections = list(SECTION.finditer(config))
    for index, match in enumerate(sections):
        if match[1].casefold() == "options":
            end = sections[index + 1].start() if index + 1 < len(sections) else len(config)
            return [
                line.strip() for line in config[match.end():end].splitlines()
                if re.fullmatch(r"[ \t]*LocalFileSigLevel[ \t]*=[ \t]*[A-Za-z \t]+(?:#.*)?", line)
            ]
    return []


def legacy_arch_config(original, before=None, mirrors=ARCH_MIRRORS):
    matches = list(SECTION.finditer(original))
    sections = {match[1].casefold() for match in matches}
    names = ("core", "extra", "multilib") if "multilib" in sections else ("core", "extra")
    local_options = local_package_signature_options(original)
    if not local_options and before is not None and before.is_file() and not before.is_symlink():
        local_options = local_package_signature_options(before.read_text(encoding="utf-8"))
    options = ["[options]", "Architecture = auto", "SigLevel = Required DatabaseOptional", *local_options]
    servers = "".join(f"Server = {server}\n" for server in mirrors)
    official = "".join(f"\n[{name}]\n{servers}" for name in names)
    third_party = []
    for index, match in enumerate(matches):
        name = match[1].casefold()
        if name in ARCH_REPOS or name in {"options", "furros"} or name.startswith("cachyos"):
            continue
        end = matches[index + 1].start() if index + 1 < len(matches) else len(original)
        third_party.append("\n" + original[match.start():end].rstrip() + "\n")
    return "\n".join(options) + "\n" + official + "".join(third_party)


def legacy_arch_packages(pacman, repositories, installed):
    # Reuse the isolated keyring used to authenticate the synchronized databases.
    official = set(run("timeout", "60s", *pacman, "--noconfirm", "-Slq",
                       *sorted(repositories)).splitlines())
    if not {"linux", "grub", "archlinux-keyring", "pacman"} <= official:
        raise MigrationError("Unable to identify a complete Arch package base.")
    retained = set(installed) - official - set(PACKAGES)
    LOG.info("Packages outside the Arch/FurrOS repositories, retained: %s", ", ".join(sorted(retained)) or "none")
    overlays = sorted(name for name in retained if name.startswith("cachyos-")
                      and name not in {"cachyos-keyring", "cachyos-mirrorlist"})
    if overlays:
        raise MigrationError("CachyOS-specific packages need a replacement plan: " + ", ".join(overlays))
    return sorted((set(installed) & official) | {"linux", "archlinux-keyring"})


def release_bundle(bundle, stage):
    manifest = json.loads((bundle / "repository.json").read_text(encoding="utf-8"))
    if not isinstance(manifest, dict) or not isinstance(manifest.get("fingerprint"), str):
        raise MigrationError("Invalid repository manifest in the release bundle.")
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
    primary = [index for index, row in enumerate(rows) if row[0] == "pub"]
    if (len(primary) != 1 or primary[0] + 1 >= len(rows)
            or rows[primary[0] + 1][0] != "fpr" or len(rows[primary[0] + 1]) <= 9
            or rows[primary[0] + 1][9] != fingerprint):
        raise MigrationError("Repository key does not match the fingerprint in the release bundle.")
    if len(rows[primary[0]]) < 2 or rows[primary[0]][1] in {"r", "e", "d", "i"}:
        raise MigrationError("Repository certificate is revoked, expired or unusable.")
    run("gpg", "--no-options", "--batch", "--no-autostart", "--homedir", str(gnupg), "--import", str(key))
    return urls, fingerprint, key, gnupg


def read_database(db):
    entries = {}
    for member in run("bsdtar", "-tf", str(db)).splitlines():
        if not re.fullmatch(r"[A-Za-z0-9@.+_-]+/desc", member):
            continue
        fields = {}
        blocks = run("bsdtar", "-xOf", str(db), member).strip().split("\n\n")
        for block in blocks:
            parts = block.splitlines()
            if len(parts) == 2:
                fields[parts[0]] = parts[1]
        name, version, filename = (fields.get(k, "") for k in ("%NAME%", "%VERSION%", "%FILENAME%"))
        architecture = fields.get("%ARCH%", "")
        if (not re.fullmatch(r"[A-Za-z0-9@.+_-]+", name)
                or not re.fullmatch(r"[A-Za-z0-9.+_-]+", version)
                or architecture not in {"any", "x86_64"}
                or filename != f"{name}-{version}-{architecture}.pkg.tar.zst"
                or name in entries):
            raise MigrationError(f"Unexpected package entry for {name}.")
        entries[name] = (version, filename)
    if not set(PACKAGES) <= entries.keys():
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
            for index, (_, filename) in enumerate(targets.values(), start=1):
                for suffix in ("", ".sig"):
                    fetch(f"{url}/{filename}{suffix}", repo / f"{filename}{suffix}")
                verify(gnupg, fingerprint, repo / filename)
                progress("Пакеты", 100 * index // len(targets), f"Подписи: {index}/{len(targets)}")
            branding = repo / targets["furros-branding"][1]
            if run("bsdtar", "-xOf", str(branding), BUILD_VERSION).strip() != TARGET_VERSION:
                raise MigrationError(f"The signed repository does not contain FurrOS {TARGET_VERSION}.")
            return url, repo, targets
        except MigrationError as error:
            LOG.warning("Repository %s failed: %s", url, error)
            failures.append(f"{url}: {error}")
    raise MigrationError("No repository mirror passed verification. " + " | ".join(failures))


def owners():
    found = {}
    for manifest in LOCAL_DB.glob("*/files"):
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
            if local.is_symlink():
                # Unit enablement links can already exist on both ISO and packaged installations.
                # Compare the link itself so an unexpected target is never followed or overwritten.
                target = os.readlink(local)
                details = run("bsdtar", "-tvf", str(package), "--", member).splitlines()
                if len(details) != 1 or not details[0].startswith("l") or not details[0].endswith(
                    f" {member} -> {target}"
                ):
                    raise MigrationError(f"Existing configuration symlink differs from the package: {local}")
            elif not local.is_file():
                raise MigrationError(f"Unexpected configuration file type: {local}")
            configs.add(path)


def copy_once(path, relative):
    backup = STATE / relative
    if backup.exists() or backup.is_symlink() or not (path.is_file() or path.is_symlink()):
        return
    backup.parent.mkdir(parents=True, exist_ok=True)
    if path.is_symlink():
        backup.symlink_to(os.readlink(path))
        sync_directory(backup.parent)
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
        sync_directory(backup.parent)
    finally:
        temporary.unlink(missing_ok=True)


def sync_directory(path):
    if os.name == "posix":
        descriptor = os.open(path, os.O_RDONLY | os.O_DIRECTORY)
        try:
            os.fsync(descriptor)
        finally:
            os.close(descriptor)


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
        sync_directory(path.parent)
    finally:
        temporary.unlink(missing_ok=True)


def validate_state():
    if STATE.is_symlink() or STATE.exists() and (
        not STATE.is_dir() or STATE.stat().st_uid != 0 or STATE.stat().st_mode & 0o077
    ):
        raise MigrationError(f"Expected a private root-owned backup directory: {STATE}.")


def read_transaction(name):
    path = STATE / f"{name}-transaction.json"
    if path.is_symlink() or path.exists() and not path.is_file():
        raise MigrationError(f"Unexpected migration journal: {path}.")
    if not path.exists():
        return None
    journal = json.loads(path.read_text(encoding="utf-8"))
    if (not isinstance(journal, dict) or journal.get("format") != 1
            or journal.get("target") != TARGET_VERSION or journal.get("phase") != name
            or type(journal.get("finished")) is not bool
            or not isinstance(journal.get("packages"), dict) or not journal["packages"]
            or any(not PACKAGE_NAME.fullmatch(pkg) or not isinstance(entry, dict)
                   or not isinstance(entry.get("version"), str) or not PACKAGE_VERSION.fullmatch(entry["version"])
                   or ("before" not in entry) or (entry["before"] is not None and
                   (not isinstance(entry["before"], list) or len(entry["before"]) != 4
                    or any(type(value) is not int for value in entry["before"])))
                   for pkg, entry in journal["packages"].items())):
        raise MigrationError(f"Invalid migration journal: {path}. Keep the backup and migration log.")
    return journal


def package_stamp(name, version):
    if version is None:
        return None
    try:
        desc = (LOCAL_DB / f"{name}-{version}" / "desc").lstat()
    except FileNotFoundError:
        return None
    if not stat.S_ISREG(desc.st_mode):
        raise MigrationError(f"Unexpected Pacman database entry for {name}.")
    return [desc.st_ino, desc.st_ctime_ns, desc.st_mtime_ns, desc.st_size]


def transaction_applied(journal, installed):
    if journal is None:
        return False
    for name, entry in journal["packages"].items():
        version = installed.get(name)
        if version != entry["version"]:
            return False
        if not journal["finished"]:
            stamp = package_stamp(name, version)
            if stamp is None or stamp == entry["before"]:
                return False
    return True


def validate_completed_arch(journal, installed):
    """Recheck upgrades made after a confirmed phase 1 without replaying it."""
    if journal is None or transaction_applied(journal, installed):
        return
    if not journal["finished"]:
        raise MigrationError("Не подтверждено завершение установки Arch. Сохраните журнал и не перезагружайтесь."
                             if GUIDED else "Unconfirmed Arch transaction. Save the log. Do not reboot.")
    changed = []
    for name, entry in journal["packages"].items():
        old, current = entry["version"], installed.get(name)
        if current == old:
            continue
        if (not current or not PACKAGE_VERSION.fullmatch(current)
                or run("vercmp", current, old).strip() not in ("0", "1")):
            raise MigrationError(
                f"{name}: ожидалась версия от {old}, установлена {current or 'ни одна'}. "
                "Сохраните журнал и не перезагружайтесь." if GUIDED else
                f"{name}: expected at least {old}, found {current or 'missing'}. Save the log. Do not reboot."
            )
        changed.append(name)
    run("pacman", "-Dk")
    run("pacman", "-Qk", "--", *sorted(changed))
    LOG.info("Verified %d updated packages since phase 1", len(changed))


def record_transaction(phase, planned, installed, **context):
    journal = {
        "format": 1, "target": TARGET_VERSION, "phase": phase, "finished": False,
        "packages": {name: {"version": version, "before": package_stamp(name, installed.get(name))}
                     for name, (_, version) in planned.items()},
        **context,
    }
    write_transaction(journal)
    return journal


def write_transaction(journal):
    atomic_text(STATE / f'{journal["phase"]}-transaction.json',
                json.dumps(journal, ensure_ascii=False, sort_keys=True) + "\n")


def mark_applied(journal, installed):
    if any(installed.get(name) != entry["version"] for name, entry in journal["packages"].items()):
        raise MigrationError("Installed package versions differ from the approved transaction.")
    journal["finished"] = True
    write_transaction(journal)


def parse_transaction(text, allowed):
    plan = {}
    for line in text.splitlines():
        if not line.strip():
            continue
        match = TRANSACTION_LINE.fullmatch(line)
        if not match or match[1] not in allowed or match[2] in plan:
            raise MigrationError("Pacman returned an unexpected or duplicate planned package.")
        plan[match[2]] = (match[1], match[3])
    if not plan:
        raise MigrationError("Pacman did not return the expected package plan.")
    return plan


def installed_versions():
    return dict(line.split(maxsplit=1) for line in run("pacman", "-Q").splitlines())


def preserve_preferences(configs):
    # Keep release versions of hooks, services and scripts active. Their old versions
    # stay in the private backup for manual review.
    for relative in sorted(configs & DESKTOP_PREFERENCES):
        path, backup = Path("/") / relative, STATE / relative
        if not (backup.is_file() and path.is_file()) or path.is_symlink():
            continue
        if path.read_bytes() != backup.read_bytes():
            candidate = path.with_name(path.name + ".furros-4.3")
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


def next_kernel_boot(esp):
    print("При следующей загрузке снова выберите FurrBoot в меню UEFI.")
    records = firmware_boot_records()
    current = re.search(r"(?im)^BootCurrent:[ \t]*([0-9a-f]{4})[ \t]*$", records)
    order = re.search(r"(?im)^BootOrder:[ \t]*([0-9a-f]{4})(?:,|$)", records)
    if not current or not order or order[1].upper() == current[1].upper():
        return
    uuid = run("findmnt", "-rn", "--mountpoint", str(esp), "--output", "PARTUUID").strip()
    number = direct_furrboot(records, uuid)
    if number and number == current[1].upper():
        offer_boot_once(BootSelection(number, records), True)


def finish_arch_phase(esp, marker, boot_id, installed, config, bios_kind=None):
    verify_boot_scope(esp, save=True)
    verify_boot_backup(esp)
    verify_nvidia_kernel(installed, rebuild=True)
    run("mkinitcpio", "-p", "linux", capture=False)
    if bios_kind == "grub":
        kind = update_bios_grub()
    elif bios_kind == "limine":
        kind = update_furrboot(esp, bios_kind=bios_kind)
    else:
        kind = update_furrboot(esp)
    atomic_text(CONF, config)
    atomic_text(marker, boot_id + "\n")
    progress("Загрузка", 100, "Штатное ядро добавлено в меню")
    print("🐾 Этап 1 завершён." if GUIDED else "Phase 1 complete.", reboot_hint(kind))
    if GUIDED and bios_kind is None:
        try:
            next_kernel_boot(esp)
        except (MigrationError, OSError, EOFError) as error:
            print(f"Выберите FurrBoot вручную. {error}")


def finish_release(esp, from_legacy, installed, journal, bios_kind=None):
    config = journal.get("config")
    configs = journal.get("preferences")
    urls = journal.get("mirrors")
    if not isinstance(config, str) or not isinstance(configs, list) or not isinstance(urls, list):
        raise MigrationError("Invalid pending release configuration in the migration journal.")
    if journal.get("legacy") is not from_legacy:
        raise MigrationError("Pending package transaction is for a different boot profile.")
    if not set(PACKAGES) <= journal["packages"].keys() or any(
        installed.get(name) != journal["packages"][name]["version"] for name in PACKAGES
    ):
        raise MigrationError("Pacman did not install the verified package versions.")
    if (Path("/") / BUILD_VERSION).read_text(encoding="utf-8").strip() != TARGET_VERSION:
        raise MigrationError(f"The installed build version is not {TARGET_VERSION}.")
    verify_boot_scope(esp, save=True)
    verify_boot_backup(esp)
    run("pacman", "-Qk", *PACKAGES)
    installed_release = Path("/etc/os-release").read_text(encoding="utf-8")
    expected_release = rf'(?m)^VERSION_ID=(?:"{re.escape(TARGET_VERSION)}"|{re.escape(TARGET_VERSION)})$'
    if not re.search(expected_release, installed_release):
        run("/usr/local/bin/furros-brand")
        if not re.search(expected_release, Path("/etc/os-release").read_text(encoding="utf-8")):
            raise MigrationError("The installed FurrOS release identity was not restored.")
    verify_nvidia_kernel(installed, rebuild=True)
    run("mkinitcpio", "-p", "linux", capture=False)
    if bios_kind == "grub":
        update_bios_grub()
    elif from_legacy:
        update_furrboot(esp, make_default=True, bios_kind=bios_kind)
    else:
        for path in ("/boot/vmlinuz-linux", "/boot/initramfs-linux.img", "/boot/grub/grub.cfg"):
            artifact = Path(path)
            if not artifact.is_file() or not artifact.stat().st_size:
                raise MigrationError(f"Missing stock GRUB boot file: {path}. Keep the current boot entry.")
        run("grub-script-check", "/boot/grub/grub.cfg")
    progress("Загрузка", 0, "Проверяю версии и сохраняю настройки")
    preserve_preferences(set(configs) & (DESKTOP_PREFERENCES | {FIREFOX_POLICIES}))
    if has_system_key(REVOKED):
        run("pacman-key", "--delete", REVOKED)
    atomic_text(MIRRORLIST, mirrorlist_text(repository_urls(urls)))
    atomic_text(CONF, config + "\n[furros]\nSigLevel = PackageRequired DatabaseRequired TrustedOnly\n"
                "Include = /etc/pacman.d/furros-mirrorlist\n")
    if from_legacy:
        atomic_text(STATE / "legacy-boot", "complete\n")
    atomic_text(STATE / "guided-complete", "4.3\n")
    if GUIDED:
        progress("Загрузка", 100, "FurrOS 4.3 готова")
        print("🐾 Миграция завершена. Перезагрузитесь обычным способом.")
        print(f"   Резервные копии: {STATE}")
    else:
        print(f"Migration complete. Backups: {STATE}. Reboot before using furros-update.")


def migrate(bundle, check, from_legacy=False):
    LOG.info("Checking the installed system")
    progress("Проверка", 0, "Определяю систему")
    validate_state()
    complete = STATE / "guided-complete"
    if complete.is_symlink() or complete.exists() and not complete.is_file():
        raise MigrationError("Unexpected migration completion marker.")
    if complete.is_file():
        if complete.read_text(encoding="utf-8").strip() != "4.3":
            raise MigrationError("Invalid migration completion marker.")
        print("🐾 Миграция 4.3 уже завершена." if GUIDED else "FurrOS 4.3 migration already completed.")
        return
    release_journal = read_transaction("release")
    arch_journal = read_transaction("arch")
    installed, from_legacy = machine(from_legacy, recovering=bool(release_journal or arch_journal),
                                    allow_target=release_journal is not None)
    if CONF.is_symlink() or MIRRORLIST.is_symlink():
        raise MigrationError("Pacman config and the FurrOS mirrorlist must not be symbolic links.")
    check_secure_boot()
    esp, bios_kind = legacy_boot_partition(installed) if from_legacy else (grub_esp(), None)
    boot_args = {"bios_kind": bios_kind} if bios_kind is not None else {}
    verify_boot_scope(esp)
    if release_journal is not None and release_journal.get("legacy") is not from_legacy:
        raise MigrationError("Pending package transaction is for a different boot profile.")
    if transaction_applied(release_journal, installed):
        if check:
            print("Verified package transaction completed. Configuration and boot checks still need the apply run.")
            return
        mark_applied(release_journal, installed)
        finish_release(esp, from_legacy, installed, release_journal, **boot_args)
        return
    if from_legacy:
        marker, boot_id, resume = legacy_resume(release_journal, **boot_args)
        if resume == "complete":
            print("FurrOS 4.3 migration already completed.")
            return
        if resume == "arch-installing":
            if arch_journal is None:
                raise MigrationError("Missing recovery journal for the interrupted Arch transaction.")
            resume = "arch-installed" if transaction_applied(arch_journal, installed) else False
        if resume == "arch-installed":
            validate_completed_arch(arch_journal, installed)
            kernel = stock_kernel()
            print(f"Пакеты Arch уже установлены. Продолжаю с проверки ядра {kernel} и подготовки FurrBoot."
                  if GUIDED else f"Phase 1 packages installed. Boot checks pending for linux {kernel}.")
            if check and GUIDED:
                print("Установка не запускалась. Для завершения этапа повторите команду без --check.")
            if not check:
                config = arch_journal.get("config") if arch_journal else legacy_arch_config(
                    CONF.read_text(encoding="utf-8"), STATE / "pacman.conf.before"
                )
                if not isinstance(config, str):
                    raise MigrationError("Invalid saved Pacman configuration in the Arch migration journal.")
                atomic_text(marker, "arch-installed\n")
                finish_arch_phase(esp, marker, boot_id, installed, config, **boot_args)
            return
    original = CONF.read_text(encoding="utf-8")
    saved_config = (legacy_arch_config(original, STATE / "pacman.conf.before" if resume else None)
                    if from_legacy else clean_config(original))
    base = arch_transaction_config(saved_config)
    previous_repo = any(match[1] == "furros" for match in SECTION.finditer(original))
    LOG.info("Previous [furros]: %s", "configured" if previous_repo else "absent")
    with tempfile.TemporaryDirectory(prefix="furros-migration-") as directory:
        stage = Path(directory)
        urls, fingerprint, key, gnupg = release_bundle(bundle, stage)
        config = stage / "pacman.conf"
        config.write_text(base, encoding="utf-8")
        repositories = run("pacman-conf", "--config", str(config), "--repo-list").splitlines()
        repos = set(repositories)
        if not {"core", "extra"} <= repos <= ARCH_REPOS or len(repositories) != len(repos):
            raise MigrationError("Unsupported effective Pacman configuration: " + ", ".join(sorted(repos)))
        expected_paths = {"RootDir": "/", "DBPath": "/var/lib/pacman", "GPGDir": "/etc/pacman.d/gnupg"}
        for option, expected in expected_paths.items():
            path = run("pacman-conf", "--config", str(config), option).strip()
            if not path or Path(path) != Path(expected):
                raise MigrationError(f"Unexpected Pacman {option}: {path}")
        if run("pacman-conf", "--config", str(config), "XferCommand").strip():
            raise MigrationError("This migration does not support a custom Pacman download command.")
        default_siglevel = set(run("pacman-conf", "--config", str(config), "SigLevel").split())
        for repository in sorted(repos):
            siglevel = set(run("pacman-conf", "--config", str(config), "--repo", repository, "SigLevel").split())
            if not {"PackageRequired", "PackageTrustedOnly"} <= (siglevel or default_siglevel):
                raise MigrationError(f"Pacman must require trusted package signatures for [{repository}].")
        ranked = rank_mirrors(ARCH_MIRRORS, lambda done, total: progress(
            "Зеркала", 100 * done // total, f"Проверяю дату базы и скорость зеркал Arch ({done}/{total})"
        ))
        fallback = [server for server in ARCH_MIRRORS if server not in ranked]
        LOG.info("Arch mirrors ranked by database timestamp and speed: %s", ", ".join(ranked) or "none")
        if from_legacy:
            saved_config = legacy_arch_config(
                original, STATE / "pacman.conf.before" if resume else None, [*ranked, *fallback]
            )
            base = arch_transaction_config(saved_config)
        else:
            base = arch_mirror_config(base, ranked, fallback)
            saved_config = persist_arch_fallbacks(saved_config)
        progress("Пакеты", 0, "Загружаю и сверяю подписи")
        url, repo, targets = download_repository(urls, stage, gnupg, fingerprint)
        ownership, overwrites, configs = owners(), set(), set()
        for package in PACKAGES:
            version, filename = targets[package]
            old = installed.get(package)
            if old and int(run("vercmp", version, old)) < 0:
                raise MigrationError(f"{package}: installed {old} is newer than {version}.")
            package_paths(repo / filename, package, ownership, overwrites, configs)
            LOG.info("Verified %s: %s -> %s", package, old or "unpackaged/absent", version)
            report(f"{package}: {old or 'unpackaged/absent'} -> {version}")
        # Clone the local database so the dependency solver sees installed packages and reasons.
        database = stage / "plan-db"
        sync_database = database / "sync"
        sync_database.mkdir(parents=True)
        shutil.copytree(LOCAL_DB, database / "local", symlinks=True)
        (database / "local").chmod(0o700)
        # Pacman creates its own writable download directory beneath sync for DownloadUser.
        stage.chmod(0o711)
        database.chmod(0o711)
        sync_database.chmod(0o711)
        repo.chmod(0o755)
        for file in repo.iterdir():
            file.chmod(0o644)
        plan_conf = stage / "plan.conf"
        plan_conf.write_text(base + repo_block(repo.as_uri()), encoding="utf-8")
        plan_keyring = stage / "pacman-keyring"
        plan_keyring.mkdir(mode=0o700)
        key_command = ("pacman-key", "--gpgdir", str(plan_keyring))
        try:
            run(*key_command, "--init")
            run(*key_command, "--populate", "archlinux")
            run(*key_command, "--add", str(key))
            run(*key_command, "--lsign-key", fingerprint)
        finally:
            run("gpgconf", "--homedir", str(plan_keyring), "--kill", "gpg-agent")
        plan = ("pacman", "--config", str(plan_conf), "--dbpath", str(database),
                "--gpgdir", str(plan_keyring), "--logfile", str(stage / "pacman-plan.log"))
        progress("Проверка", 50, "Проверяю зависимости Pacman")
        run(*plan, "-Sy")
        arch_packages = legacy_arch_packages(plan, repos, installed) if from_legacy and not resume else []
        dkms_targets = dkms_header_targets(installed, resume=from_legacy and resume is True)
        updater_tools = [name for name in ("pacman-contrib", "fakeroot") if name not in installed]
        install_targets = [*(f"furros/{package}" for package in PACKAGES), *dkms_targets, *updater_tools]
        if arch_packages:
            arch_packages = sorted(set(arch_packages + dkms_targets))
            config.write_text(base, encoding="utf-8")
            transaction = run("pacman", "--config", str(config), "--dbpath", str(database),
                "--gpgdir", str(plan_keyring), "--logfile", str(stage / "pacman-plan.log"), "-Suu",
                "--print", "--print-format", "%r/%n %v", *arch_packages)
        else:
            transaction = run(*plan, "-Su", "--print", "--print-format", "%r/%n %v", *install_targets)
        planned = parse_transaction(transaction, ARCH_REPOS if arch_packages else ARCH_REPOS | {"furros"})
        if arch_packages and ("linux" not in planned or not set(arch_packages) <= planned.keys()):
            raise MigrationError("The Arch transaction would skip required replacement packages.")
        if not arch_packages and any(
            planned.get(package) != ("furros", targets[package][0]) for package in PACKAGES
        ):
            raise MigrationError("The Pacman plan does not contain the verified FurrOS package versions.")
        checked = frozen_transaction_config(base, config if arch_packages else plan_conf, database, stage,
                                            repositories, None if arch_packages else repo)
        verify_dkms_plan(installed, planned, require_headers=bool(dkms_targets))
        if "nvidia-open" in installed:
            if any(repository not in ARCH_REPOS for name, (repository, _) in planned.items()
                   if name == "linux" or NVIDIA_PACKAGES.match(name)):
                raise MigrationError("The kernel and NVIDIA packages must come from the official Arch repositories.")
            if "linux" in planned and "nvidia-open" not in planned:
                raise MigrationError("Pacman plans to update linux without nvidia-open. Check held packages and mirrors.")
        total = len(planned)
        if arch_packages:
            LOG.info("Official Arch replacements: %s", ", ".join(arch_packages))
            report(f"Phase 1 will install the Arch base and stock kernel ({len(arch_packages)} packages).")
        elif from_legacy:
            report("Verified the reboot into the stock kernel. Phase 2 will update the FurrOS packages.")
        report(f"Verified {url} ({fingerprint}). Explicit unowned conflicts: {len(overwrites)}.")
        description = (f"Этап 1 из 2. База Arch и штатное ядро ({len(arch_packages)} пакетов)"
                       if arch_packages else "Этап 2 из 2. Пакеты FurrOS 4.3"
                       if from_legacy else "Переход с Arch на FurrOS 4.3")
        progress("Проверка", 100, description)
        if check:
            LOG.info("Preflight passed. No package or configuration changes were made.")
            return
        if GUIDED:
            answer = input("Начать обновление и создать резервную копию? [д/Н] ")
            if answer.strip().lower() not in {"д", "да", "y", "yes"}:
                raise Cancelled
            print(f"🐾 Получаю и проверяю пакеты. В плане {total}. Дождитесь окончания загрузки.", flush=True)
        cache_transaction(config if arch_packages else plan_conf, database, plan_keyring,
                          "-Suu" if arch_packages else "-Su", arch_packages or install_targets, [*ranked, *fallback])
        progress("Пакеты", 100, "Загрузка завершена")
        if installed_versions() != installed or Path("/var/lib/pacman/db.lck").exists():
            raise MigrationError("The installed package database changed during preflight. Run the migration again.")

        LOG.info("Backing up %d configuration files and %d unowned conflicts", len(configs), len(overwrites))
        STATE.mkdir(parents=True, mode=0o700, exist_ok=True)
        validate_state()
        verify_boot_scope(esp, save=True)
        if not (STATE / "os-release.before").exists():
            atomic_text(STATE / "os-release.before", migration_identity(False))
        progress("Копия", 0, "Сохраняю файлы загрузки")
        if GUIDED:
            guided_backup()
        backup_boot(esp)
        progress("Копия", 100, "Файлы загрузки сохранены")
        copy_once(CONF, "pacman.conf.before")
        copy_once(MIRRORLIST, "furros-mirrorlist.before")
        if from_legacy and esp is not None:
            copy_once(FURROS_SETTINGS, "settings.conf.before")
            for entry in (esp / "loader/entries").glob("*.conf"):
                copy_once(entry, Path("furrboot/entries") / entry.name)
            copy_once(esp / "loader/furrboot.conf", "furrboot/furrboot.conf")
        if arch_packages:
            journal = record_transaction("arch", planned, installed, config=saved_config)
            atomic_text(marker, "arch-installing\n")
            progress("Установка", 0, "Pacman загружает и устанавливает пакеты")
            apply_packages(checked, "-Syyuu", *arch_packages, total=total, keyring=plan_keyring)
            refreshed = installed_versions()
            mark_applied(journal, refreshed)
            progress("Установка", 100, "Пакеты Arch установлены")
            progress("Загрузка", 0, "Готовлю штатное ядро и FurrBoot")
            atomic_text(marker, "arch-installed\n")
            finish_arch_phase(esp, marker, boot_id, refreshed, saved_config, **boot_args)
            return
        for path in configs:
            copy_once(Path("/") / path, path)
        for path in overwrites:
            copy_once(Path("/") / path, Path("unowned") / path)

        for name in ("furros.gpg", "furros-trusted", "furros-revoked"):
            path = KEYRINGS / name
            if path.exists() or path.is_symlink():
                if installed.get("furros-keyring") != targets["furros-keyring"][0]:
                    copy_once(path, "old-keyring" / Path(name))
        run("pacman-key", "--add", str(key))
        run("pacman-key", "--lsign-key", fingerprint)
        arguments = [item for path in sorted(overwrites) for item in ("--overwrite", path)]
        journal = record_transaction("release", planned, installed, legacy=from_legacy,
                                     config=saved_config, mirrors=urls, preferences=sorted(configs),
                                     boot_id=boot_id if from_legacy else None, kernel=os.uname().release)
        progress("Установка", 0, "Pacman загружает и устанавливает пакеты")
        apply_packages(checked, "-Syyu", *arguments, *install_targets, total=total, keyring=plan_keyring)
        refreshed = installed_versions()
        mark_applied(journal, refreshed)
        progress("Установка", 100, "Пакеты FurrOS установлены")
        finish_release(esp, from_legacy, refreshed, journal, **boot_args)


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


@contextmanager
def migration_lock(exclusive):
    path = "/run/lock/furros-migration.lock"
    descriptor = os.open(path, os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW | os.O_CLOEXEC, 0o600)
    try:
        info = os.fstat(descriptor)
        if not stat.S_ISREG(info.st_mode) or info.st_uid != 0 or info.st_mode & 0o022:
            raise MigrationError("Unexpected migration lock file.")
        try:
            fcntl.flock(descriptor, (fcntl.LOCK_EX if exclusive else fcntl.LOCK_SH) | fcntl.LOCK_NB)
        except BlockingIOError as error:
            raise MigrationError("Another FurrOS migration is already running.") from error
        yield
    finally:
        os.close(descriptor)


def inspect_migration(force_legacy):
    validate_state()
    release = read_transaction("release")
    installed, from_legacy = machine(force_legacy, recovering=bool(release or read_transaction("arch")),
                                    allow_target=release is not None)
    check_secure_boot()
    esp, bios_kind = legacy_boot_partition(installed) if from_legacy else (grub_esp(), None)
    if transaction_applied(release, installed):
        verify_boot_scope(esp)
        print("Current phase: finish the verified package transaction")
        return
    if from_legacy:
        _, _, resume = legacy_resume(release, bios_kind)
        if resume != "complete":
            verify_boot_scope(esp)
        phases = {"complete": "complete", "arch-installed": "regenerate the boot menu",
                  "arch-installing": "verify the interrupted Arch transaction", True: "finish FurrOS upgrade",
                  False: "prepare Arch base and stock kernel"}
        print("Current phase:", phases[resume])
    else:
        verify_boot_scope(esp)
        print("Current profile: Arch and GRUB")
    print("Basic compatibility check passed. Run --check with a verified release bundle next.")


def offer_report(log_path):
    if not GUIDED or not sys.stdin.isatty():
        return
    try:
        answer = input("🐾 Подготовить журнал ошибки для разработчиков? [д/Н] ")
    except (EOFError, KeyboardInterrupt):
        return
    if answer.strip().lower() not in {"д", "да", "y", "yes"}:
        return

    report_path = log_path
    try:
        uid = int(os.environ.get("SUDO_UID", "0"))
        if uid > 0:
            account = pwd.getpwuid(uid)
            # Open the private log as root, then let the invoking user create the copy.
            with log_path.open("rb") as source:
                result = subprocess.run(
                    [sys.executable, "-I", "-c", """
import shutil
import sys
import tempfile

with tempfile.NamedTemporaryFile(
    mode='wb', prefix='furros-migration-report-', suffix='.txt', dir='.', delete=False
) as report:
    shutil.copyfileobj(sys.stdin.buffer, report)
    print(report.name)
"""], stdin=source, cwd=account.pw_dir, user=uid, group=account.pw_gid,
                    extra_groups=[], capture_output=True, text=True, check=True,
                )
            report_path = Path(account.pw_dir) / Path(result.stdout.strip()).name
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        LOG.warning("Could not export a copy of the migration log: %s", error)
        print("Не удалось скопировать отчёт в домашнюю папку. Ниже путь к исходному журналу.")

    print(f"   Файл: {report_path}\n"
          "   Проверьте содержимое и уберите личные данные перед публикацией.\n"
          "   Создайте обращение и прикрепите файл к задаче на GitHub:\n"
          "   https://github.com/FurrOS-linux/FurrOS/issues/new?title=FurrOS%20migration%20error")


def main():
    global GUIDED
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true", help="verify the release packages and print the plan")
    mode.add_argument("--inspect", action="store_true", help="identify the installed system and check basic compatibility without a repository")
    parser.add_argument("--from-legacy", action="store_true",
                        help="replace a legacy FurrOS package base with official Arch packages")
    parser.add_argument("--guided", action="store_true", help=argparse.SUPPRESS)
    args = parser.parse_args()
    GUIDED = args.guided
    if os.geteuid() != 0:
        parser.exit(1, "Run this utility through sudo.\n")
    try:
        stream, handler = create_log()
    except (MigrationError, OSError) as error:
        parser.exit(1, f"Could not open a migration log: {error}\n")
    print(f"🐾 FurrOS · переход на 4.3\n   Журнал: {stream.name}" if GUIDED
          else f"Migration log: {stream.name}", flush=True)
    operation = "inspection" if args.inspect else "preflight" if args.check else "migration"
    LOG.info("Started %s on %s (%s)", operation, os.uname().release, os.uname().machine)
    try:
        with migration_lock(exclusive=not (args.inspect or args.check)):
            if args.inspect:
                inspect_migration(args.from_legacy)
            else:
                try:
                    migrate(Path(__file__).resolve().parent, args.check, args.from_legacy)
                except BootSelection as selection:
                    LOG.info("Waiting for direct FurrBoot boot: %s", selection)
                    offer_boot_once(selection, GUIDED and not args.check)
                    return 20
        LOG.info("Finished successfully")
        return 0
    except Cancelled:
        LOG.info("Migration cancelled before package download")
        print("🐾 Обновление отменено. Пакеты не изменены.")
        return 21
    except (MigrationError, OSError, ValueError, KeyError, EOFError) as error:
        LOG.exception("Migration stopped")
        print(f"FurrOS migration stopped: {error}", file=sys.stderr)
        offer_report(Path(stream.name))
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
