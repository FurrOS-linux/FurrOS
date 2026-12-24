#!/usr/bin/env python3
"""One-time transition from a pinned official source to the signed 4.6 channel.

This code never runs a package transaction itself. The installed updater keeps
control of boot mounts, package signatures, downloads, prompts and snapshots.
On Arch with automounted boot partitions, use the signed channel updater.
"""
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

TARGET = "1.0-beta.4.6"
BOOT_BRANDING = "1.0.r202612190000-11"
ARCH_SOURCES = ("1.0-beta.4.3.2.1", "1.0-beta.4.5", TARGET)
EARLY_ARCH = ("1.0-beta.4.2", "1.0-beta.4.3", "1.0-beta.4.3.2")
BASE_PACKAGES = {"furros-" + n for n in "academy branding drivers keyring mirrorlist staya wallpapers".split()}
SIGNER = "5F0751FABFB70AB57362FFB4B72F620D0762C85A"
HOSTS = ("furros.xyz", "furros.ru", "furros.online")
RELEASES = "https://github.com/FurrOS-linux/FurrOS/releases/download"
OLD_42_SOURCE = "https://github.com/alexmoondev/FurrOS/releases/download/x86_64-beta.4.2-test"
UPDATER = "/usr/local/bin/furros-update"
BRAND = Path("/usr/share/furros/build-version")
OS_RELEASE = Path("/etc/os-release")
ARCH_KEY = Path("/usr/share/pacman/keyrings/furros.gpg")
ARCH_TRUST = ARCH_KEY.with_name("furros-trusted")
ARCH_LIST = Path("/etc/pacman.d/furros-mirrorlist")
PACMAN_CONFIG = Path("/etc/pacman.conf")
ARCH_MIRRORS = Path("/etc/pacman.d/mirrorlist")
ARCH_GEO = b"https://geo.mirror.pkgbuild.com/$repo/os/$arch"
SYNC = Path("/var/lib/pacman/sync")
APT_KEY = Path("/usr/share/keyrings/furros-archive-keyring.gpg")
APT_LIST = Path("/etc/apt/sources.list.d/furros-46.list")
APT_MIRRORS = Path("/etc/apt/furros-46.mirrors")
APT_LOCAL = Path("/etc/apt/sources.list.d/furros-local.list")
APT_ORIGINAL = f"deb [signed-by={APT_KEY}] file:/var/lib/furros/apt-repo ./"
APT_SOURCE = f"deb [signed-by={APT_KEY}] mirror+file:{APT_MIRRORS} ./\n".encode()
POLICY = {"PackageRequired", "PackageTrustedOnly", "DatabaseRequired", "DatabaseTrustedOnly"}
PACCONF = ("/usr/bin/pacman-conf", "--repo", "furros")
CENTER = Path("/usr/local/bin/furros-control-center")
# The initial signed build is pinned. Later packages prove their own release
# via the build marker inside the authenticated archive, not a date pattern.
INITIAL_BRANDING_SHA256 = "5039df69f1eda3428954bf01f55ab7e09e739c51fba93d27275d2cef6fdc4fda"


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def lines(*cmd):
    return subprocess.check_output(cmd, text=True, timeout=60, stdin=subprocess.DEVNULL).splitlines()


def release(text):
    return {k: v.strip("\"'") for k, sep, v in
            (row.partition("=") for row in text.splitlines()) if sep}


def preview_tag():
    tag = Path(__file__).with_name("preview-tag").read_text(encoding="ascii").strip()
    require(re.fullmatch(r"v1\.0-beta\.4\.6-rc[1-9][0-9]{0,3}", tag), "Неверный тег канала 4.6.")
    return tag


def urls(base, version=TARGET):
    suffix = "apt/amd64" if base == "ubuntu" else "x86_64"
    result = [f"https://{host}/repo/{version}/{suffix}" for host in HOSTS]
    if version in ("1.0-beta.4.5", TARGET):
        tag = preview_tag() if version == TARGET else f"v{version}"
        result.append(f"{RELEASES}/{tag}")
    return result


def source_bytes(base, servers):
    if base == "ubuntu":
        return "".join(f"{url}/\n" for url in servers).encode()
    return "".join(f"Server = {url}\n" for url in servers).encode()


def ordinary(path):
    return not path.is_symlink() and path.is_file()


def existing(path):
    require(not path.is_symlink(), f"Вместо файла обнаружена ссылка {path}.")
    if not path.exists():
        return None
    require(ordinary(path) and path.stat().st_size < 65536, f"Нестандартный файл {path}.")
    return path.read_bytes()


def stock_early_lists():
    # Unlike a version number alone these identify the shipped mirror files.
    # 4.3 packages could retain their predecessor's GitHub-first list.
    for version in EARLY_ARCH:
        yield [f"https://furros.{host}/repo/{version}/x86_64" for host in ("xyz", "online", "ru")]
        if version != "1.0-beta.4.3.2":
            yield [f"{RELEASES}/v{version}", *[f"https://furros.{host}/repo/{version}/x86_64"
                                               for host in ("ru", "xyz", "online")]]


def early_native(fields):
    """Distinguish package-managed releases from older copies with the same label."""
    version = fields.get("VERSION_ID")
    if (version not in EARLY_ARCH or fields.get("ID") != "furros"
            or "arch" not in fields.get("ID_LIKE", "").split()):
        return False
    try:
        if (not ordinary(BRAND) or BRAND.read_text().strip() != version or not ordinary(ARCH_KEY)
                or not ordinary(ARCH_TRUST) or ARCH_TRUST.read_text().strip().upper() != f"{SIGNER}:4:"
                or not ordinary(Path(UPDATER)) or not os.access(UPDATER, os.X_OK)):
            return False
        if set(lines("/usr/bin/pacman", "-Qq", *sorted(BASE_PACKAGES))) != BASE_PACKAGES:
            return False
        return lines("/usr/bin/pacman", "-Qqo", UPDATER) == ["furros-branding"]
    except (OSError, UnicodeError, subprocess.SubprocessError):
        return False


def validate_arch(raw, servers, policy):
    require(POLICY.issubset(policy), "Нужны обязательные доверенные подписи пакетов и базы FurrOS.")
    # R4 upgrades performed with the previous launcher can retain the exact
    # stock 4.3/4.3.2 mirrorlist. Allow only the original order and contents.
    for shipped in stock_early_lists():
        if servers == shipped and raw == source_bytes("arch", shipped):
            return
    allowed = {f"https://{host}/repo/x86_64" for host in HOSTS}
    for v in ARCH_SOURCES:
        allowed.update(urls("arch", v))
    actual = [line.strip() for line in raw.decode().splitlines()
              if line.strip() and not line.lstrip().startswith("#")]
    known = servers == [OLD_42_SOURCE] or bool(servers and set(servers) <= allowed)
    require(known and actual == ["Server = " + s for s in servers],
            "Нестандартные источники FurrOS. Список зеркал оставлен без изменений.")
    require(not set(servers).intersection(urls("arch")) or set(servers) <= set(urls("arch")),
            "В одном списке смешаны разные версии FurrOS. Проверьте конфигурацию pacman.")


def installed(base):
    fields = release(OS_RELEASE.read_text())
    require(fields.get("ID") == "furros" and base in fields.get("ID_LIKE", "").split(),
            "Для этого перехода нужна установленная FurrOS правильной основы.")
    marker = BRAND.read_text().strip() if ordinary(BRAND) else None
    if base == "arch":
        require(marker == fields.get("VERSION_ID") and (marker in ARCH_SOURCES or early_native(fields)),
                "Не совпадают версии FurrOS Arch. Проверьте os-release и build-version.")
        return marker
    require(fields.get("VERSION_ID") == "26.04" and fields.get("VERSION_CODENAME") == "resolute",
            "Для этого перехода требуется Ubuntu 26.04 LTS в составе FurrOS.")
    if marker:
        require(marker in ("1.0-beta.4.5", TARGET) and fields.get("FURROS_VERSION", marker) == marker,
                "Неизвестная версия FurrOS Ubuntu. Откат не выполняется.")
        return marker
    # The first 4.5 Ubuntu image did not include build-version.
    versions = lines("/usr/bin/dpkg-query", "-W", "-f=${db:Status-Status} ${Version}", "furros-branding")
    require(fields.get("VERSION") == "Ubuntu" and len(versions) == 1
            and re.fullmatch(r"installed 1\.0\.2026121[6-8]\d{4}", versions[0]),
            "Не удалось подтвердить установленную FurrOS Ubuntu 4.5.")
    return "1.0-beta.4.5"


def validate_signer(status, signer=SIGNER):
    records = [row.split() for row in status.splitlines() if row.startswith("[GNUPG:] ")]
    bad = {"BADSIG", "ERRSIG", "EXPSIG", "EXPKEYSIG", "REVKEYSIG", "KEYEXPIRED", "KEYREVOKED"}
    valid = [row for row in records if len(row) >= 11 and row[1] == "VALIDSIG"]
    require(not any(len(row) > 1 and row[1] in bad for row in records)
            and len(valid) == 1 and (valid[0][2] == signer or valid[0][-1] == signer),
            "Подпись репозитория не соответствует ключу FurrOS.")


def fetch(url, path, *, limit=4194304):
    seconds = 120 if limit > 4194304 else 25
    subprocess.run(["/usr/bin/curl", "-q", "--proto", "=https", "--proto-redir", "=https",
                    "-fsSL", "--max-redirs", "4", "--connect-timeout", "6", "--max-time", str(seconds),
                    "--max-filesize", str(limit), "-o", str(path), "--", url],
                   check=True, timeout=seconds + 5, stdin=subprocess.DEVNULL)


def verify(key, args):
    require(ordinary(key), f"Нет доверенного ключа {key}.")
    status = subprocess.check_output(["/usr/bin/gpgv", "--status-fd", "1", "--keyring", str(key),
                                      *map(str, args)], text=True, timeout=20)
    validate_signer(status)


def apt_at_least(version, floor):
    return bool(re.fullmatch(r"[0-9][A-Za-z0-9.+:~-]*", version)) and subprocess.run(
        ["/usr/bin/dpkg", "--compare-versions", version, "ge", floor], timeout=10, stdin=subprocess.DEVNULL
    ).returncode == 0


def verify_apt_index(metadata, packages):
    fields = dict(line.split(": ", 1) for line in metadata.splitlines() if ": " in line and not line.startswith(" "))
    require(fields.get("Codename") == "resolute" and fields.get("Origin") == "FurrOS"
            and fields.get("Version") == TARGET, "На зеркале отсутствует выпуск FurrOS Ubuntu 4.6.")
    sha256 = metadata.partition("\nSHA256:\n")[2]
    entries = []
    for line in sha256.splitlines():
        if not line.startswith(" "):
            break
        entries.append(line.split())
    require([hashlib.sha256(packages).hexdigest(), str(len(packages)), "Packages"] in entries,
            "Список пакетов Ubuntu не совпадает с подписанным индексом.")
    stanzas = [dict(line.split(": ", 1) for line in section.splitlines()
                    if ": " in line and not line.startswith(" "))
               for section in packages.decode().split("\n\n")]
    branding = [s for s in stanzas if s.get("Package") == "furros-branding"]
    require(len(branding) == 1 and branding[0].get("Architecture") == "amd64"
            and apt_at_least(branding[0].get("Version", ""), "1.0.202612190000"),
            "Нет пакета оформления и центра управления 4.6.")
    return branding[0]["Version"]


def verify_arch_index(desc, url, work):
    message = "На зеркале нет подписанного пакета furros-branding для 4.6."
    fields = {}
    for section in desc.strip().split("\n\n"):
        key, _, value = section.partition("\n")
        require(key not in fields, message)
        fields[key] = value
    version = fields.get("%VERSION%", "")
    filename = fields.get("%FILENAME%", "")
    digest = fields.get("%SHA256SUM%", "")
    require(fields.get("%NAME%") == "furros-branding" and fields.get("%ARCH%") == "x86_64"
            and re.fullmatch(r"(?:[0-9]+:)?[0-9][A-Za-z0-9+_.]*-[0-9]+(?:\.[0-9]+)?", version)
            and filename in {f"furros-branding-{v}-x86_64.pkg.tar.zst"
                             for v in (version, version.split(":")[-1])}
            and re.fullmatch(r"[a-f0-9]{64}", digest), message)
    if digest != INITIAL_BRANDING_SHA256:
        # Reject older mirrors before requesting a full package.
        require(lines("/usr/bin/vercmp", version, "1.0.r202612190000-1") in (["0"], ["1"]), message)
        package, signature = work / filename, work / (filename + ".sig")
        fetch(url + "/" + filename, package, limit=64 * 1024 * 1024)
        require(hashlib.sha256(package.read_bytes()).hexdigest() == digest, message)
        fetch(url + "/" + filename + ".sig", signature)
        verify(ARCH_KEY, [signature, package])
        require(lines("/usr/bin/bsdtar", "-xOf", str(package), "usr/share/furros/build-version") == [TARGET],
                message)
    return version


def verify_repository(base, url, work):
    if base == "arch":
        db, sig = work / "furros.db", work / "furros.db.sig"
        fetch(url + "/furros.db", db)
        fetch(url + "/furros.db.sig", sig)
        verify(ARCH_KEY, [sig, db])
        desc = subprocess.check_output(["/usr/bin/bsdtar", "-xOf", str(db), "furros-branding-*/desc"],
                                       text=True, timeout=15)
        version = verify_arch_index(desc, url, work)
        rows = lines("/usr/bin/pacman", "-Q", "furros-branding")
        require(len(rows) == 1 and rows[0].startswith("furros-branding "), "Проверьте пакет furros-branding.")
        current = rows[0].split(" ", 1)[1]
        compatible = lines("/usr/bin/vercmp", version, current) in (["0"], ["1"])
    else:
        signed, plain, packages = work / "InRelease", work / "Release", work / "Packages"
        fetch(url + "/InRelease", signed)
        verify(APT_KEY, ["--output", plain, signed])
        fetch(url + "/Packages", packages)
        version = verify_apt_index(plain.read_text(), packages.read_bytes())
        current, = lines("/usr/bin/dpkg-query", "-W", "-f=${Version}", "furros-branding")
        compatible = apt_at_least(version, current)
    require(compatible, f"Установленная версия furros-branding {current} новее {version}. Откат не выполняется.")
    return version


def configured_servers(base, original):
    """Keep the native channel when its first effective source already serves 4.6."""
    data = dict(original)
    if base == "arch":
        rows = (data.get(ARCH_LIST) or b"").decode().splitlines()
        return [r.strip().removeprefix("Server = ") for r in rows if r.strip().startswith("Server = ")]
    if data.get(APT_LIST) != APT_SOURCE:
        return []
    return [s.rstrip("/") for s in (data.get(APT_MIRRORS) or b"").decode().splitlines()]


def reachable(base, servers=(), *, boot_fix=False):
    # An unversioned stock Arch mirror can move to 4.6 with no client changes.
    # Never point the system at an unversioned fallback that we have not checked.
    candidates = urls(base)
    stock = {f"https://{host}/repo/x86_64" for host in HOSTS}
    # A previous release may have received a server-side rollout. A matching
    # authenticated 4.6 database means furros-update already has what it needs.
    pinned = base == "arch" and (any(set(servers) <= set(urls("arch", v)) for v in ARCH_SOURCES[:-1])
                                 or servers in stock_early_lists())
    if servers and (set(servers) <= set(candidates) or (base == "arch" and set(servers) <= stock) or pinned):
        candidates = [servers[0]] + [url for url in candidates if url != servers[0]]
    for url in candidates:
        try:
            with tempfile.TemporaryDirectory(prefix="furros-46-", dir="/var/tmp") as tmp:
                version = verify_repository(base, url, Path(tmp))
                if boot_fix:
                    require(lines("/usr/bin/vercmp", version, BOOT_BRANDING) in (["0"], ["1"]),
                            "Пакет с исправлением загрузочного автомонтирования ещё не опубликован на этом зеркале.")
            return url
        except (RuntimeError, OSError, subprocess.SubprocessError, UnicodeError) as error:
            print(f"{url} · {error}", file=sys.stderr)
    raise RuntimeError("Ни один официальный источник не подтвердил 4.6. Настройки не изменены.")


def atomic(path, before, after):
    require(existing(path) == before, f"Файл {path} изменился во время проверки.")
    if before == after:
        return
    if after is None:
        path.unlink()
        return
    with tempfile.TemporaryDirectory(dir=path.parent) as tmp:
        staged = Path(tmp) / "new"
        with staged.open("xb") as file:
            file.write(after)
            staged.chmod(0o644)
            file.flush()
            os.fsync(file.fileno())
        require(existing(path) == before, f"Файл {path} изменился во время проверки.")
        os.replace(staged, path)


def stock_geo_fallbacks(raw):
    active = [line.partition(b"#")[0].strip() for line in raw.splitlines()]
    directives = [line for line in active if re.match(rb"(?:Include|Server|CacheServer)\s*=", line)]
    if len(directives) != 1 or not re.fullmatch(rb"Server\s*=\s*" + re.escape(ARCH_GEO), directives[0]):
        return raw
    records = raw.splitlines(keepends=True)
    for i, line in enumerate(records):
        if line.partition(b"#")[0].strip() != directives[0]:
            continue
        indent = line[:len(line) - len(line.lstrip(b" \t"))]
        newline = b"\r\n" if line.endswith(b"\r\n") else b"\n"
        fastly = indent + b"Server = https://fastly.mirror.pkgbuild.com/$repo/os/$arch" + newline
        edge = indent + b"Server = https://mirrors.edge.kernel.org/archlinux/$repo/os/$arch" + newline
        original = line if line.endswith(b"\n") else line + newline
        records[i] = fastly + original + edge
        return b"".join(records)
    return raw


def inline_arch_fallbacks(raw):
    sections = re.split(rb"(?m)(^[ \t]*\[[^\]\r\n]+\][ \t]*(?:#[^\r\n]*)?\r?\n)", raw)
    names = [entry.partition(b"#")[0].strip() for entry in sections[1::2]]
    for i, name in enumerate(names):
        if name in (b"[core]", b"[extra]", b"[multilib]") and names.count(name) == 1:
            sections[2 * i + 2] = stock_geo_fallbacks(sections[2 * i + 2])
    return b"".join(sections)


APT_SYSTEM = Path("/etc/apt/sources.list")
UBUNTU_MIRRORS = Path("/etc/apt/furros-ubuntu.mirrors")
SECURITY_MIRRORS = Path("/etc/apt/furros-security.mirrors")
UBUNTU_HOSTS = ("archive.ubuntu.com", "mirror.selectel.ru", "mirrors.edge.kernel.org")


def ubuntu_sources():
    # Keep security.ubuntu.com first for security updates. All archives are
    # authenticated by APT's Ubuntu keyring, independently of FurrOS signing.
    def mirrors(hosts):
        return "".join(f"https://{host}/ubuntu/\n" for host in hosts).encode()
    records = []
    for suite in ("resolute", "resolute-updates", "resolute-backports", "resolute-security"):
        target = SECURITY_MIRRORS if suite.endswith("-security") else UBUNTU_MIRRORS
        records.append(f"deb mirror+file:{target} {suite} main restricted universe multiverse\n")
    return [(UBUNTU_MIRRORS, mirrors(UBUNTU_HOSTS)),
            (SECURITY_MIRRORS, mirrors(("security.ubuntu.com", "archive.ubuntu.com", "mirror.selectel.ru"))),
            (APT_SYSTEM, "".join(records).encode())]


def ubuntu_mirror_repair():
    if not ordinary(APT_SYSTEM):
        return []
    raw = existing(APT_SYSTEM)
    if not raw:
        return []
    rows = raw.decode().splitlines()
    suites = ("resolute", "resolute-updates", "resolute-backports", "resolute-security")
    if len(rows) != len(suites):
        return []
    for row, suite in zip(rows, suites):
        allowed = ("security.ubuntu.com", "mirror.selectel.ru") if suite.endswith("security") else UBUNTU_HOSTS
        if row not in {f"deb {scheme}://{host}/ubuntu {suite} main restricted universe multiverse"
                       for host in allowed for scheme in ("http", "https")}:
            return []
    changes = []
    for path, data in ubuntu_sources():
        before = existing(path)
        if path != APT_SYSTEM and before not in (None, data):
            return []
        if before != data:
            changes.append((path, before, data))
    return changes


def incomplete_channel(base):
    path = ARCH_LIST if base == "arch" else APT_MIRRORS
    if not ordinary(path):
        return False
    files = [(path, existing(path))]
    if base == "ubuntu":
        files.append((APT_LIST, existing(APT_LIST)))
    servers = configured_servers(base, files)
    return bool(servers and set(servers) < set(urls(base)))


def arch_mirror_repair():
    changes = []
    for path, transform in ((PACMAN_CONFIG, inline_arch_fallbacks), (ARCH_MIRRORS, stock_geo_fallbacks)):
        if ordinary(path):
            before = existing(path)
            if before is None:
                continue
            after = transform(before)
            if before != after:
                changes.append((path, before, after))
    return changes


def apply_arch_mirror_repair(plan):
    for path, before, after in plan:
        backup = path.with_name(path.name + ".before-46")
        saved = existing(backup)
        require(saved is None or saved == before, f"Сохранённая копия отличается. Проверьте {backup}.")
        if saved is None and before is not None:
            atomic(backup, None, before)
        atomic(path, before, after)
        print(f"Обновлены зеркала · {path}", flush=True)


def sources(base):
    if base == "arch":
        require(not (SYNC.parent / "db.lck").exists(), "Дождитесь завершения pacman.")
        original = existing(ARCH_LIST)
        require(original, "Нет штатного списка зеркал FurrOS.")
        policy = lines(*PACCONF, "SigLevel") or lines("/usr/bin/pacman-conf", "SigLevel")
        validate_arch(original, lines(*PACCONF, "Server"), policy)
        subprocess.run(["/usr/bin/pacman", "-Dk"], check=True)
        return [(ARCH_LIST, original)]
    require(ordinary(APT_LOCAL) and APT_LOCAL.read_text().strip() == APT_ORIGINAL,
            "Не найден штатный локальный репозиторий Ubuntu 4.5.")
    require(not lines("/usr/bin/dpkg", "--audit"), "Сначала завершите предыдущую операцию dpkg.")
    mirrors, source = existing(APT_MIRRORS), existing(APT_LIST)
    require(source in (None, APT_SOURCE), f"Нестандартный источник {APT_LIST}.")
    if mirrors is not None:
        endpoints = mirrors.decode().splitlines()
        require(endpoints and len(endpoints) == len(set(endpoints)) and set(endpoints) <= {s + "/" for s in urls(base)},
                f"Нестандартные зеркала {APT_MIRRORS}.")
    return [(APT_MIRRORS, mirrors), (APT_LIST, source)]


def expire():
    for name in ("furros.db", "furros.db.sig", "furros.files", "furros.files.sig"):
        index = SYNC / name
        if ordinary(index):
            os.utime(index, (1, 1))


def configure(base, original, first):
    endpoints = [first] + [url for url in urls(base) if url != first]
    data = source_bytes(base, endpoints)
    changes = []
    try:
        for path, before in original:
            after = APT_SOURCE if path == APT_LIST else data
            if before == after:
                continue
            if before is not None:
                backup = path.with_name(path.name + ".before-46")
                saved = existing(backup)
                if saved is None:
                    atomic(backup, None, before)
                elif base == "arch":
                    # Retrying after a partial change may select a new first mirror.
                    require(saved == before or set(before.decode().splitlines())
                            == set(source_bytes(base, urls(base)).decode().splitlines()),
                            f"Сохранённая копия отличается. Проверьте {backup}.")
            atomic(path, before, after)
            changes.append((path, before, after))
        if base == "arch":
            require(lines(*PACCONF, "Server") == endpoints, "pacman не подхватил настройки зеркал.")
            expire()
        return changes
    except BaseException:
        restore(changes, base)
        raise


def restore(changes, base):
    for path, before, after in reversed(changes):
        atomic(path, after, before)
    if base == "arch":
        expire()


def package_state(base):
    """Avoid restoring old sources over even a partially upgraded system."""
    if base == "arch":
        return sorted(lines("/usr/bin/pacman", "-Q"))
    return sorted(lines("/usr/bin/dpkg-query", "-W", "-f=${Package} ${Version} ${Status}\\n"))


def arch_boot_automount():
    mounts = json.loads(subprocess.check_output(
        ["/usr/bin/findmnt", "--fstab", "--json", "--list", "--output", "TARGET,OPTIONS"],
        timeout=15))["filesystems"]
    return any(row["target"] in ("/boot", "/boot/efi", "/efi")
               and "x-systemd.automount" in (row["options"] or "").split(",")
               for row in mounts)


def needs_arch_boot_update(fields):
    if fields.get("VERSION_ID") != TARGET or "arch" not in fields.get("ID_LIKE", "").split():
        return False
    versions = lines("/usr/bin/pacman", "-Q", "furros-branding")
    if len(versions) != 1 or not versions[0].startswith("furros-branding "):
        return False
    version = versions[0].split(" ", 1)[1]
    return lines("/usr/bin/vercmp", version, BOOT_BRANDING) == ["-1"] and arch_boot_automount()


@contextmanager
def migration_updater(base, url, early=False):
    if base != "arch" or early or not arch_boot_automount():
        yield UPDATER
        return
    # The installed updater may reject both layers of a systemd automount.
    # Run the updater from the authenticated package before the full upgrade.
    with tempfile.TemporaryDirectory(prefix="furros-updater-", dir="/var/tmp") as tmp:
        work = Path(tmp)
        db, sig = work / "furros.db", work / "furros.db.sig"
        fetch(url + "/furros.db", db)
        fetch(url + "/furros.db.sig", sig)
        verify(ARCH_KEY, [sig, db])
        desc = subprocess.check_output(
            ["/usr/bin/bsdtar", "-xOf", str(db), "furros-branding-*/desc"], text=True, timeout=15)
        version = verify_arch_index(desc, url, work)
        require(lines("/usr/bin/vercmp", version, BOOT_BRANDING) in (["0"], ["1"]),
                "Для загрузочного автомонтирования нужен обновлённый подписанный пакет furros-branding.")
        package, = work.glob("furros-branding-*.pkg.tar.zst")
        script = work / "furros-update"
        script.write_bytes(subprocess.check_output(
            ["/usr/bin/bsdtar", "-xOf", str(package), UPDATER.lstrip("/")], timeout=15))
        script.chmod(0o700)
        yield str(script)


def native_update(early=False, updater=UPDATER):
    # The 4.5 Ubuntu updater reads LANG with nounset enabled, including when
    # an updater launched from a minimal root shell has only LC_ALL set.
    env = os.environ.copy()
    env["LANG"] = env.get("LANG") or "C.UTF-8"
    env["FURROS_KEEP_UPDATE_CHANNEL"] = "1"
    if early:
        # Older updaters can invoke yay without checking UID. Run the stock
        # user command with the original identity, never an AUR build as root.
        uid = env.get("SUDO_UID", "")
        if uid.isdecimal() and int(uid) > 0:
            subprocess.run(["/usr/bin/sudo", "-H", "-u", f"#{int(uid)}", "--",
                            "/usr/bin/env", "FURROS_KEEP_UPDATE_CHANNEL=1", updater],
                           cwd="/", env=env, check=True)
            return
        require(not Path("/usr/bin/yay").exists(),
                "Выйдите из root и запустите переход от своего пользователя через sudo.")
    subprocess.run([updater], env=env, check=True)


def run(base, check):
    require(base in ("arch", "ubuntu") and os.geteuid() == 0 and os.uname().machine == "x86_64",
            "Запустите через sudo в установленной FurrOS x86_64.")
    require(not Path("/run/archiso").exists() and not Path("/usr/share/furros/ubuntu-live").exists(),
            "В Live-системе обновление недоступно.")
    require(ordinary(Path(UPDATER)) and os.access(UPDATER, os.X_OK), "Не найден штатный furros-update.")
    before = installed(base)
    original = sources(base)
    servers = configured_servers(base, original)
    early = before in EARLY_ARCH
    boot_fix = base == "arch" and not early and arch_boot_automount()
    first = reachable(base, servers, boot_fix=True) if boot_fix else reachable(base, servers)
    native = bool(servers and servers[0] == first and not set(servers) < set(urls(base)))
    mirror_repair = arch_mirror_repair() if base == "arch" else ubuntu_mirror_repair()
    print("Подтверждена подпись 4.6 ·", first, flush=True)
    if native and not mirror_repair:
        print("Канал 4.6 уже подключён. Достаточно команды furros-update.")
    if mirror_repair:
        print("Будут добавлены резервные зеркала для системных пакетов.")
    if check:
        return
    print("Сохраните важные файлы и подключите питание. Обновление выполнит furros-update.")
    prompt = "Для обновления введите 4.6: " if native else "Для подключения 4.6 введите 4.6: "
    require(input(prompt).strip() == "4.6", "Отменено.")
    require(original == sources(base) and installed(base) == before, "Настройки или версия изменились.")
    baseline = package_state(base)
    require(baseline, "Не удалось получить установленные версии пакетов.")
    if mirror_repair:
        apply_arch_mirror_repair(mirror_repair)
    changes = [] if native else configure(base, original, first)
    try:
        with migration_updater(base, first, early) as updater:
            native_update(early=early, updater=updater)
        require(installed(base) == TARGET, "Новая версия пока не установлена.")
        require(ordinary(CENTER) and os.access(CENTER, os.X_OK), "Проверьте установку furros-branding.")
        sources(base)
    except BaseException:
        # Never roll a partially upgraded system back to an old package source.
        if changes and before != TARGET and package_state(base) == baseline and installed(base) == before:
            restore(changes, base)
            print("Прежние настройки источников восстановлены.", file=sys.stderr)
        else:
            print("Состав пакетов мог измениться. Проверьте журнал и повторите ту же команду.", file=sys.stderr)
        raise
    print("Установлена FurrOS 4.6. Перезагрузите компьютер. Следующие обновления — furros-update.")


def stage_apt(root):
    """Install official APT source files in the ISO root, never the build host."""
    root = root.resolve(strict=True)
    require(root != Path("/") and (root / "usr/share/furros/ubuntu-live").read_text().strip() == TARGET,
            "Нужен подготовленный корень Live Ubuntu 4.6.")
    key = root / APT_KEY.relative_to("/")
    require(ordinary(key) and key.resolve().is_relative_to(root), "Проверьте ключ APT.")
    with tempfile.TemporaryDirectory() as tmp:
        signed = root / "var/lib/furros/apt-repo/InRelease"
        plain = Path(tmp) / "Release"
        verify(key, ["--output", plain, signed])
        verify_apt_index(plain.read_text(), signed.with_name("Packages").read_bytes())
    for path, data in [(APT_MIRRORS, source_bytes("ubuntu", urls("ubuntu"))), (APT_LIST, APT_SOURCE)]:
        target = root / path.relative_to("/")
        require(target.parent.resolve().is_relative_to(root), "Недопустимый путь настройки APT.")
        atomic(target, None, data)


if __name__ == "__main__":
    os.environ["PATH"] = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"
    if len(sys.argv) == 3 and sys.argv[1] == "--write-apt":
        stage_apt(Path(sys.argv[2]))
        sys.exit(0)
    if sys.argv[1:] not in (["arch"], ["ubuntu"], ["arch", "--check"], ["ubuntu", "--check"]):
        sys.exit("Запустите общий мигратор.")
    try:
        run(sys.argv[1], "--check" in sys.argv)
    except (OSError, EOFError, RuntimeError, subprocess.SubprocessError, ValueError) as exc:
        sys.exit(f"Переход не подтверждён. {exc}")
