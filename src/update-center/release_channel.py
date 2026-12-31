#!/usr/bin/env python3
"""Select the newest authenticated FurrOS repository for the installed base."""

import argparse
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from functools import cmp_to_key
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile


PROJECT = "FurrOS-linux/FurrOS"
API = f"https://api.github.com/repos/{PROJECT}/releases"
GITHUB = f"https://github.com/{PROJECT}/releases/download/"
OLD_SOURCE = "https://github.com/alexmoondev/FurrOS/releases/download/x86_64-beta.4.2-test"
HOSTS = ("furros.xyz", "furros.ru", "furros.online")
SIGNER = "5F0751FABFB70AB57362FFB4B72F620D0762C85A"
KEYS = {"arch": Path("/usr/share/pacman/keyrings/furros.gpg"),
        "ubuntu": Path("/usr/share/keyrings/furros-archive-keyring.gpg")}
PACMAN_CONF = Path("/etc/pacman.conf")
ARCH_LIST = Path("/etc/pacman.d/furros-mirrorlist")
APT_MIRRORS = Path("/etc/apt/furros-46.mirrors")
APT_LIST = Path("/etc/apt/sources.list.d/furros-46.list")
APT_LOCAL = Path("/etc/apt/sources.list.d/furros-local.list")
CHANNEL_LOCK = Path("/run/furros-release-channel.lock")
APT_SOURCE = f"deb [signed-by={KEYS['ubuntu']}] mirror+file:{APT_MIRRORS} ./\n".encode()
APT_LOCAL_SOURCE = f"deb [signed-by={KEYS['ubuntu']}] copy:/var/lib/furros/apt-repo ./".encode()
APT_LOCAL_DIRECT = APT_LOCAL_SOURCE.replace(b" copy:", b" file:")
TAG = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]{0,80}")
VERSION = re.compile(r"[0-9][A-Za-z0-9.+_:~-]{0,95}")
INCLUDE = re.compile(rb"(?m)^[ \t]*Include[ \t]*=[ \t]*" + re.escape(os.fsencode(ARCH_LIST))
                     + rb"[ \t]*(?:#.*)?$")
ARCH_POLICY = {"PackageRequired", "PackageTrustedOnly", "DatabaseRequired", "DatabaseTrustedOnly"}
ERRORS = (OSError, ValueError, RuntimeError, subprocess.SubprocessError)


@dataclass(frozen=True)
class Repository:
    url: str
    version: str
    digest: str
    order: int


def fetch(url, limit=4 * 1024 * 1024):
    return subprocess.check_output(
        ["/usr/bin/curl", "-q", "--proto", "=https", "--proto-redir", "=https", "-fsSL",
         "--max-redirs", "4", "--connect-timeout", "4", "--max-time", "8",
         "--max-filesize", str(limit), "--", url],
        stdin=subprocess.DEVNULL, stderr=subprocess.PIPE, timeout=10,
    )


def command(*args):
    return subprocess.check_output(args, text=True, stdin=subprocess.DEVNULL,
                                   stderr=subprocess.PIPE, timeout=20).strip()


def read(path):
    if path.is_symlink() or path.exists() and not path.is_file():
        raise ValueError(f"Expected a regular file: {path}")
    return path.read_bytes() if path.is_file() else None


def fields(data, separator):
    return dict(line.split(separator, 1) for line in data.splitlines()
                if separator in line and not line.startswith((" ", "\t")))


def distro_codename():
    release = fields(Path("/etc/os-release").read_text(encoding="utf-8"), "=")
    if "ubuntu" not in release.get("ID_LIKE", "").strip("\"'").split():
        raise ValueError("Expected an Ubuntu-based FurrOS installation.")
    return release.get("VERSION_CODENAME", "").strip("\"'")


def managed_arch():
    try:
        raw = read(ARCH_LIST)
    except ValueError:
        return [], {}
    if raw is None:
        return [], {}
    rows = [line.partition("#")[0].strip() for line in raw.decode().splitlines()]
    values = [re.fullmatch(r"Server\s*=\s*(\S+)", row) for row in rows if row]
    if not values or not all(values):
        return [], {}
    urls = [match[1].rstrip("/") for match in values]
    policy = command("/usr/bin/pacman-conf", "--repo", "furros", "SigLevel")
    if not policy:
        policy = command("/usr/bin/pacman-conf", "SigLevel")
    effective = command("/usr/bin/pacman-conf", "--repo", "furros", "Server").splitlines()
    if [url.rstrip("/") for url in effective] != urls or not ARCH_POLICY <= set(policy.split()):
        return [], {}
    if not all(official(url, "arch") or url == OLD_SOURCE for url in urls):
        return [], {}
    return urls, {ARCH_LIST: raw}


def managed_ubuntu():
    try:
        source, mirrors, local = read(APT_LIST), read(APT_MIRRORS), read(APT_LOCAL)
    except ValueError:
        return [], {}
    known = (local or b"").strip() in (APT_LOCAL_SOURCE, APT_LOCAL_DIRECT)
    if source not in (None, APT_SOURCE) or source is None and not known:
        return [], {}
    urls = [line.rstrip("/") for line in (mirrors or b"").decode().splitlines()]
    if not all(official(url, "ubuntu") for url in urls):
        return [], {}
    return urls, {APT_MIRRORS: mirrors, APT_LIST: source}


def prepare_local_apt():
    # APT 3 reads file: packages directly, leaving --no-download without
    # an archive. Only switch the stock local entry, preserving its key and URI.
    try:
        local = read(APT_LOCAL)
    except ValueError:
        return
    if local and local.strip() == APT_LOCAL_DIRECT:
        activate({APT_LOCAL: local}, {APT_LOCAL: local.replace(APT_LOCAL_DIRECT, APT_LOCAL_SOURCE)})


def official(url, base):
    if url.startswith(GITHUB):
        return bool(TAG.fullmatch(url.removeprefix(GITHUB)))
    suffix = "x86_64" if base == "arch" else "apt/amd64"
    return any(re.fullmatch(rf"https://{re.escape(host)}/repo/(?:{TAG.pattern}/)?{suffix}", url)
               for host in HOSTS)


def published_repositories(base):
    required = ({"furros.db", "furros.db.sig"} if base == "arch" else {"InRelease", "Packages"})
    releases = {}
    for page in range(1, 21):
        items = json.loads(fetch(f"{API}?per_page=30&page={page}"))
        if not isinstance(items, list):
            raise ValueError("Invalid response from the GitHub release registry.")
        for item in items:
            if not isinstance(item, dict):
                raise ValueError("Invalid release in the GitHub release registry.")
            tag = item.get("tag_name", "")
            if item.get("draft") or not isinstance(tag, str) or not TAG.fullmatch(tag):
                continue
            names = {asset["name"] for asset in item.get("assets", []) if asset.get("state") == "uploaded"}
            if required <= names:
                releases[GITHUB + tag] = names
        if len(items) < 30:
            break
    return releases


def verify(base, *args):
    key = KEYS[base]
    if not key.is_file() or key.is_symlink():
        raise ValueError(f"Missing package signing key: {key}")
    status = command("/usr/bin/gpgv", "--status-fd", "1", "--keyring", str(key),
                     *map(str, args))
    bad = {"BADSIG", "ERRSIG", "EXPSIG", "EXPKEYSIG", "REVKEYSIG", "KEYEXPIRED", "KEYREVOKED"}
    records = [line.split() for line in status.splitlines() if line.startswith("[GNUPG:] ")]
    if any(len(row) > 1 and row[1] in bad for row in records):
        raise ValueError("Invalid or expired FurrOS repository signature.")
    signatures = [row for row in records if len(row) >= 11 and row[1] == "VALIDSIG"]
    if len(signatures) != 1 or signatures[0][2] != SIGNER and signatures[0][-1] != SIGNER:
        raise ValueError("Unexpected FurrOS repository signature.")


SPLIT_PACKAGES = frozenset("furros-" + name for name in (
    "academy", "branding", "control-center", "core", "desktop", "drivers", "keyring",
    "mirrorlist", "report", "staya", "update", "wallpapers",
))
SPLIT_FLOOR = "1.0.r202612260000-1"


def index_descriptions(listing):
    result = {}
    for entry in re.split(r"(?m)(?=^%FILENAME%$)", listing):
        if not entry.strip():
            continue
        fields = {}
        for section in entry.strip().split("\n\n"):
            key, sep, value = section.partition("\n")
            if not sep or key in fields:
                raise ValueError("Invalid Arch index field.")
            fields[key] = value
        name = fields.get("%NAME%")
        if not name or name in result:
            raise ValueError("Missing or repeated Arch package name.")
        result[name] = fields
    return result


def require_split(index, assets=None):
    """The first split transaction needs every new owner, even on a partial mirror."""
    missing = SPLIT_PACKAGES.difference(index)
    if missing:
        raise ValueError("Incomplete Arch repository. Missing " + ", ".join(sorted(missing)))
    for name in sorted(SPLIT_PACKAGES):
        fields = index[name]
        version = fields.get("%VERSION%", "")
        arch = fields.get("%ARCH%", "")
        filename = fields.get("%FILENAME%", "")
        if (arch not in {"any", "x86_64"} or not VERSION.fullmatch(version)
                or filename != f"{name}-{version.rsplit(':', 1)[-1]}-{arch}.pkg.tar.zst"
                or not re.fullmatch(r"[a-f0-9]{64}", fields.get("%SHA256SUM%", ""))
                or compare_version("arch", version, SPLIT_FLOOR) < 0
                or assets is not None and not {filename, filename + ".sig"} <= assets):
            raise ValueError("Invalid split package or signature metadata for " + name)
    return index["furros-core"]


def arch_version(work, url, assets):
    db, sig = work / "furros.db", work / "furros.db.sig"
    raw = fetch(url + "/furros.db")
    db.write_bytes(raw)
    sig.write_bytes(fetch(url + "/furros.db.sig"))
    verify("arch", sig, db)
    listing = command("/usr/bin/bsdtar", "-xOf", str(db), "*/desc")
    index = index_descriptions(listing)
    if assets is not None and not {entry["%FILENAME%"] for entry in index.values()} <= assets:
        raise ValueError("An Arch package listed in the signed index is missing from the release.")
    if "furros-branding" not in index:
        raise ValueError("No unique furros-branding package in the Arch index.")
    if "furros-core" in index or "furros-update" in index or Path("/usr/lib/furros/update-center/update_safety.sh").is_file():
        require_split(index, assets)
    sections = index["furros-branding"]
    version = sections.get("%VERSION%", "")
    filename = sections.get("%FILENAME%", "")
    if (sections.get("%NAME%") != "furros-branding" or sections.get("%ARCH%") != "x86_64"
            or not VERSION.fullmatch(version)
            or filename not in {f"furros-branding-{v}-x86_64.pkg.tar.zst"
                                for v in (version, version.rsplit(":", 1)[-1])}
            or not re.fullmatch(r"[a-f0-9]{64}", sections.get("%SHA256SUM%", ""))
            or assets is not None and not {filename, filename + ".sig"} <= assets):
        raise ValueError("No compatible signed furros-branding package in the Arch repository.")
    return version, hashlib.sha256(raw).hexdigest()


def ubuntu_version(work, url, assets, codename):
    signed, plain = work / "InRelease", work / "Release"
    signed.write_bytes(fetch(url + "/InRelease"))
    verify("ubuntu", "--output", plain, signed)
    metadata = plain.read_text(encoding="utf-8")
    header = fields(metadata, ": ")
    if not codename or header.get("Codename") != codename or header.get("Origin") != "FurrOS":
        raise ValueError("Ubuntu repository targets a different base.")
    packages = fetch(url + "/Packages")
    digest = hashlib.sha256(packages).hexdigest()
    checksums = re.search(r"(?m)^SHA256:\n((?:[ \t][^\n]*\n)+)", metadata)
    if not checksums or [digest, str(len(packages)), "Packages"] not in [
        row.split() for row in checksums[1].splitlines()
    ]:
        raise ValueError("Packages does not match the signed Ubuntu index.")
    stanzas = [fields(stanza, ": ") for stanza in packages.decode().strip().split("\n\n")]
    if assets is not None and not {item.get("Filename", "").removeprefix("./") for item in stanzas} <= assets:
        raise ValueError("An Ubuntu package listed in the signed index is missing from the release.")
    matches = [item for item in stanzas if item.get("Package") == "furros-branding"]
    if len(matches) != 1:
        raise ValueError("No unique furros-branding package in the Ubuntu index.")
    item = matches[0]
    version, filename = item.get("Version", ""), item.get("Filename", "").removeprefix("./")
    if (item.get("Architecture") != "amd64" or not VERSION.fullmatch(version)
            or not re.fullmatch(r"furros-branding_[A-Za-z0-9.+:~-]+_amd64\.deb", filename)
            or assets is not None and filename not in assets):
        raise ValueError("No compatible signed furros-branding package in the Ubuntu repository.")
    return version, digest


def probe(base, url, assets, order, codename):
    try:
        with tempfile.TemporaryDirectory(prefix="furros-channel-") as directory:
            work = Path(directory)
            if base == "arch":
                version, digest = arch_version(work, url, assets)
            else:
                version, digest = ubuntu_version(work, url, assets, codename)
        return Repository(url, version, digest, order)
    except ERRORS:
        return None


def compare_version(base, a, b):
    if a == b:
        return 0
    if base == "arch":
        return int(command("/usr/bin/vercmp", a, b))
    for operation, result in (("gt", 1), ("lt", -1)):
        if subprocess.run(["/usr/bin/dpkg", "--compare-versions", a, operation, b],
                          stdin=subprocess.DEVNULL, timeout=10).returncode == 0:
            return result
    return 0


def repository_tag(url):
    return url.removeprefix(GITHUB) if url.startswith(GITHUB) else url.partition("/repo/")[2].split("/")[0]


def open_beta(url):
    return repository_tag(url) in {"v1.0-beta5", "1.0-beta5"}


def release_order(url):
    tag = "1.0-beta.5" if open_beta(url) else repository_tag(url)
    match = re.fullmatch(r"v?(\d+(?:\.\d+)*)(?:-beta(?:\.(\d+(?:\.\d+)*))?)?(?:-(rc|r)(\d+))?", tag)
    if match is None:
        return (), False, (), 0, 0
    version, beta, suffix, revision = match.groups()
    numbers = lambda value: tuple(map(int, value.split("."))) if value else ()
    state = {"rc": 0, None: 1, "r": 2}[suffix]
    return numbers(version), "-beta" not in tag, numbers(beta), state, int(revision or 0)


def newest(base, configured, codename=""):
    try:
        releases = published_repositories(base)
        advertised = [url for url in configured if not url.startswith(GITHUB) or url in releases]
    except (*ERRORS, KeyError, TypeError):
        releases, advertised = {}, configured
    candidates = dict.fromkeys(url for url in advertised if url != OLD_SOURCE)
    candidates.update(releases)
    if base == "arch":
        for host in HOSTS:
            candidates.setdefault(f"https://{host}/repo/x86_64", None)
    # A Beta 5 install must never fall back to an older unversioned mirror.
    # Older installs must not opt in simply because a prerelease was published.
    beta = any(map(open_beta, configured))
    candidates = {url: data for url, data in candidates.items() if open_beta(url) == beta}
    with ThreadPoolExecutor(max_workers=8) as pool:
        results = list(pool.map(lambda item: probe(base, *item[1], item[0], codename),
                                enumerate(candidates.items())))
    available = [item for item in results if item is not None]
    if not available:
        return [], None
    def compare(a, b):
        packages = compare_version(base, a.version, b.version)
        if packages:
            return packages
        left, right = release_order(a.url), release_order(b.url)
        return (left > right) - (left < right) or b.order - a.order

    selected = max(available, key=cmp_to_key(compare))
    same = [item.url for item in available if item.digest == selected.digest]
    return [selected.url, *(url for url in same if url != selected.url)], selected.version


def replace(path, before, after):
    if read(path) != before:
        raise ValueError(f"Configuration changed during update: {path}")
    if before == after:
        return
    if after is None:
        path.unlink()
        return
    with tempfile.TemporaryDirectory(dir=path.parent) as directory:
        staged = Path(directory) / "source"
        with staged.open("xb") as file:
            file.write(after)
            staged.chmod(0o644)
            file.flush()
            os.fsync(file.fileno())
        if read(path) != before:
            raise ValueError(f"Configuration changed during update: {path}")
        staged.replace(path)


def source_data(base, urls):
    if base == "arch":
        return {ARCH_LIST: "".join(f"Server = {url}\n" for url in urls).encode()}
    return {APT_MIRRORS: "".join(f"{url}/\n" for url in urls).encode(), APT_LIST: APT_SOURCE}


def hold_channel(lock):
    import fcntl

    # sudo closes extra file descriptors. The updater passes its regular lock
    # file as stdin only for this call and keeps its own copy until exit.
    fd = lock.fileno()
    try:
        if os.path.samestat(os.fstat(0), os.fstat(fd)):
            fd = 0
    except OSError:
        pass
    try:
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        raise RuntimeError("Another update or channel change is in progress.") from None


def sync_source(path, expected):
    if read(path) != expected:
        raise ValueError(f"Could not verify source configuration: {path}")
    fd = os.open(path.parent, os.O_DIRECTORY | os.O_RDONLY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def activate(before, after):
    with CHANNEL_LOCK.open("a") as lock:
        hold_channel(lock)
        done = []
        try:
            if any(read(path) != value for path, value in before.items()):
                raise ValueError("Source configuration changed during verification.")
            if APT_LIST in after:
                # The mirror file is published before its first sources.list reference.
                # On later switches the existing reference stays byte-for-byte unchanged.
                _, current = managed_ubuntu()
                if current != before:
                    raise ValueError("APT source configuration changed during verification.")
            for path, data in after.items():
                if before[path] != data:
                    replace(path, before[path], data)
                    done.append((path, data))
                    sync_source(path, data)
            if ARCH_LIST in after:
                database = Path(command("/usr/bin/pacman-conf", "DBPath") or "/var/lib/pacman") / "sync"
                for name in ("furros.db", "furros.db.sig", "furros.files", "furros.files.sig"):
                    index = database / name
                    if index.is_file() and not index.is_symlink():
                        os.utime(index, (1, 1))
        except ERRORS as error:
            unrecovered = []
            for path, data in reversed(done):
                try:
                    replace(path, data, before[path])
                    sync_source(path, before[path])
                except ERRORS:
                    unrecovered.append(str(path))
                    if path == APT_LIST and before[path] is None:
                        # Keep its mirror file if the new reference could not be retired.
                        break
            if unrecovered:
                raise RuntimeError("Could not restore source configuration: " + ", ".join(unrecovered)) from error
            raise


def arch_count(urls, *, plan=False):
    with tempfile.TemporaryDirectory(prefix="furros-checkupdates-") as directory:
        scratch = Path(directory)
        config, mirrors, db = (scratch / name for name in ("pacman.conf", "mirrorlist", "db"))
        text, changes = INCLUDE.subn(lambda _: b"Include = " + os.fsencode(mirrors), PACMAN_CONF.read_bytes())
        if changes != 1:
            return 3
        mirrors.write_bytes(source_data("arch", urls)[ARCH_LIST])
        config.write_bytes(text)
        system_db = command("/usr/bin/pacman-conf", "DBPath") or "/var/lib/pacman"
        db.mkdir()
        (db / "local").symlink_to(Path(system_db) / "local", target_is_directory=True)
        args = ["--config", str(config), "--dbpath", str(db)]
        subprocess.run(["/usr/bin/fakeroot", "--", "/usr/bin/pacman", "-Sy", *args,
                        "--disable-sandbox-filesystem", "--logfile", "/dev/null"],
                       check=True, stdout=subprocess.DEVNULL, stdin=subprocess.DEVNULL, timeout=120)
        query = subprocess.run(["/usr/bin/pacman", "-Qu", *args], capture_output=True, text=True, timeout=30)
        if query.returncode and (query.returncode != 1 or query.stderr or query.stdout):
            raise RuntimeError(query.stderr.strip() or "Could not read pending pacman updates.")
        if plan:
            print(query.stdout.strip() or "No pending pacman updates.")
        else:
            print(sum(not re.search(r"\[.*\]", line) for line in query.stdout.splitlines() if line))
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base", choices=("arch", "ubuntu"))
    parser.add_argument("action", choices=("apply", "check", "plan"))
    args = parser.parse_args()
    if args.action == "plan" and args.base != "arch":
        parser.error("The repository plan is available on Arch only.")
    if args.action == "apply" and os.geteuid() != 0:
        parser.exit(1, "Run channel activation as root.\n")
    try:
        configured, before = managed_arch() if args.base == "arch" else managed_ubuntu()
        if not before:
            if args.action in ("check", "plan"):
                return 3
            print("FurrOS: source configuration is managed by the user.", file=sys.stderr)
            return 4
        codename = distro_codename() if args.base == "ubuntu" else ""
        if args.base == "ubuntu" and args.action == "apply":
            prepare_local_apt()
        urls, version = newest(args.base, configured, codename)
        if not urls:
            print("FurrOS: no verified signed source is reachable.", file=sys.stderr)
            return 5
        if args.base == "arch" and Path("/usr/local/bin/furros-control-center").is_file():
            local = command("/usr/bin/pacman", "-Q", "furros-branding").split()
            if len(local) == 2 and compare_version("arch", version, local[1]) < 0:
                raise ValueError("The signed repository is older than the installed system.")
        if args.action == "plan":
            print(f"FurrOS · {version} · {urls[0]}")
            return arch_count(urls, plan=True)
        if args.action == "check":
            if args.base == "arch":
                return 3 if urls == configured else arch_count(urls)
            current = command("/usr/bin/dpkg-query", "-W", "-f=${Version}", "furros-branding")
            print(int(compare_version("ubuntu", version, current) > 0))
        elif urls != configured or args.base == "ubuntu" and before[APT_LIST] is None:
            activate(before, source_data(args.base, urls))
            print(f"FurrOS: {version} · {urls[0]}", file=sys.stderr)
    except ERRORS as error:
        print(f"FurrOS: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
