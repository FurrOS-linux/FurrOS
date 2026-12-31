"""FurrOS Downloader core: find the build on GitHub Releases, download its parts (resumable), check them, join them
into the ISO, check the ISO, delete the parts, write it to a USB stick. Used by the window (furros_downloader_gui.py)
and the terminal version (furros-downloader). Only the Python standard library.

GitHub keeps every release file under 2 GiB, so the ISO is published as FurrOS-1.0-x86_64.iso.part1, .part2, ...
next to FurrOS-1.0-x86_64.iso.sha256."""
import errno
import hashlib
import http.client
import json
import os
import re
import shutil
import socket
import ssl
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from concurrent.futures import ThreadPoolExecutor, as_completed
from contextlib import contextmanager
from dataclasses import dataclass
from pathlib import Path

REPO = "FurrOS-linux/FurrOS"
CHUNK = 1024 * 1024
RANGE_BLOCK = 192 * CHUNK
RANGE_PROBE = 256 * 1024
RANGE_WORKERS = 4
PROJECT_MIRRORS = ("furros.xyz", "furros.ru", "furros.online")
UA = "furros-downloader/1.0"
BUNDLED_HASHES = {}
# Promotion changes GitHub metadata without renaming signed files or the tag.
PROMOTED_TAG = "v1.0-beta.4.7"
R4_TAG = "v1.0-beta.4.3.2.1-r4"
PUBLIC_ISOS = {
    "v1.0-beta.4.2": {
        "name": "furros-1.0-beta.4.2-x86_64.iso",
        "size": 2750447616,
        "browser_download_url": "https://furros.ru/downloads/furros-1.0-beta.4.2-x86_64.iso",
        "digest": "sha256:5f82160adad43f5190fe1b2420c0c45d46ca76af77f3a021633adac2ebd5fcfb",
    },
}


def matches_channel(tag, prerelease):
    # Historical R4b media was shipped with both release states.
    if type(prerelease) is not bool:
        return False
    if tag == R4_TAG:
        return True
    expected_prerelease = tag != PROMOTED_TAG
    return prerelease is expected_prerelease


class DLError(Exception):
    """A problem to show to the person: (ru, en) texts."""

    def __init__(self, ru, en, need_token=False):
        super().__init__(en)
        self.ru, self.en = ru, en
        self.need_token = need_token  # a private repository: the window then asks for a GitHub token


def human(n, ru=True):
    units = ("Б", "КБ", "МБ", "ГБ") if ru else ("B", "KB", "MB", "GB")
    for unit in units:
        if n < 1024 or unit == units[-1]:
            return f"{n} {unit}" if unit == units[0] else f"{n:.1f} {unit}"
        n /= 1024


def _ssl_context():
    """The system's trusted roots plus Mozilla's list (certifi, bundled into the exe and the AppImage). Python on
    Windows sees only the roots Windows has already cached, and an AppImage built on Ubuntu looks for them where Ubuntu
    keeps them: either way GitHub's certificate can fail to verify ("Нет связи с GitHub", tester reports 25.11)."""
    ctx = ssl.create_default_context()
    try:
        import certifi
        ctx.load_verify_locations(certifi.where())
    except (ImportError, OSError, ssl.SSLError):
        pass
    return ctx


SSL_CTX = _ssl_context()


class HTTPSRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        if urllib.parse.urlsplit(newurl).scheme != "https":
            raise urllib.error.URLError("refusing a non-HTTPS redirect")
        return super().redirect_request(req, fp, code, msg, headers, newurl)


OPENER = urllib.request.build_opener(HTTPSRedirect(), urllib.request.HTTPSHandler(context=SSL_CTX))
ISO_NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]*\.iso(?:\.part[1-9][0-9]*)?")
OFFLINE_PREFIX = "furros-offline-"
SHA256 = re.compile(r"[0-9a-f]{64}")


def _why(e):
    """A short reason for a network error, shown in the window so a report tells us what really happened."""
    r = getattr(e, "reason", e)
    if isinstance(r, ssl.SSLCertVerificationError) or "CERTIFICATE_VERIFY_FAILED" in str(r):
        return "сертификат / certificate"
    if isinstance(r, (TimeoutError, socket.timeout)) or "timed out" in str(r):
        return "таймаут / timeout"
    if isinstance(r, socket.gaierror):
        return "DNS"
    return (type(r).__name__ + (f": {r}" if str(r) else ""))[:80]


def transfer_reason(error):
    reason = getattr(error, "reason", error)
    if isinstance(error, urllib.error.HTTPError):
        if error.code in (404, 410):
            return (f"Файл выпуска больше недоступен на сервере (HTTP {error.code}). Открой установщик заново, чтобы обновить список выпусков.",
                    f"The release file is no longer available (HTTP {error.code}). Reopen the downloader to refresh the list of releases.")
        if error.code == 429:
            return ("Сервер ограничил число запросов (HTTP 429). Подожди и повтори загрузку.",
                    "The server is limiting requests (HTTP 429). Wait and retry the download.")
        return (f"Сервер ответил HTTP {error.code}. Попробуй позже.",
                f"The server returned HTTP {error.code}. Try again later.")
    if isinstance(reason, ssl.SSLError):
        return ("Не удалось установить защищённое соединение. Проверь дату и время Windows и настройки прокси.",
                "Could not establish a secure connection. Check the system clock and proxy settings.")
    if isinstance(reason, socket.gaierror):
        return ("Не удалось найти сервер через DNS. Проверь подключение к интернету.",
                "DNS could not find the server. Check your internet connection.")
    if isinstance(reason, TimeoutError):
        return ("Сервер слишком долго не отвечал. Проверь подключение и повтори загрузку.",
                "The server took too long to respond. Check your connection and retry.")
    return ("Соединение оборвалось или сервер прислал неполные данные.",
            "The connection dropped or the server returned incomplete data.")


@contextmanager
def download_lock(folder):
    # Keep the lock file in place: deleting it can let two processes lock different files.
    with (folder / ".lock").open("a+b") as lock:
        try:
            if os.name == "nt":
                import msvcrt
                msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
            else:
                import fcntl
                fcntl.flock(lock.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError as error:
            if error.errno not in (errno.EACCES, errno.EAGAIN):
                raise
            raise DLError("Эта папка загрузки уже используется. Дождись другой загрузки или выбери другую папку.",
                          "This download folder is already in use. Wait for the other download or choose another folder.") from error
        yield


def _request(url, token=None, accept=None, start=0, timeout=60, end=None):
    authority = urllib.parse.urlsplit(url)
    if authority.scheme != "https":
        raise urllib.error.URLError("refusing a non-HTTPS URL")
    req = urllib.request.Request(url, headers={"User-Agent": UA})
    if token and authority.netloc.lower() == "api.github.com":
        req.add_unredirected_header("Authorization", f"Bearer {token}")
    if accept:
        req.add_header("Accept", accept)
    if start or end is not None:
        req.add_header("Range", f"bytes={start}-" + (str(end) if end is not None else ""))
    return OPENER.open(req, timeout=timeout)


def mirror_checksum_matches(url, digest, *, ubuntu, timeout):
    # Some mirrors retain the GitHub Ubuntu suffix. Never retry a mismatch.
    try:
        stream = _request(url + ".sha256", timeout=timeout)
    except urllib.error.HTTPError as error:
        if not ubuntu or error.code != 404:
            raise
        error.close()
        stream = _request(url + ".ubuntu.sha256", timeout=timeout)
    with stream:
        return stream.read(4096).split()[:1] == [digest.encode("ascii")]


def ubuntu_image(release, token=None, *, image_version=None):
    """Keep sidecar assets invisible to downloaders that only support Arch."""
    version = re.fullmatch(r"v?([0-9][0-9A-Za-z.-]*)", release.get("tag_name", ""))
    if not version:
        return None
    image = f"furros-ubuntu-{image_version or version[1]}-x86_64.iso"
    prefix = image + ".ubuntu."
    parts = {}
    count = None
    for asset in release.get("assets", []):
        name = asset["name"]
        if not name.startswith(prefix):
            continue
        if asset.get("state") != "uploaded" or not asset.get("browser_download_url"):
            return None
        suffix = name[len(prefix):]
        if suffix != "sha256":
            match = re.fullmatch(r"part([1-9][0-9]{0,2})-of-([1-9][0-9]{0,2})", suffix)
            if not match or count not in (None, int(match[2])):
                return None
            count = int(match[2])
            suffix = "part" + match[1]
        if suffix in parts:
            return None
        parts[suffix] = dict(asset, name=image + "." + suffix)
    if not count or set(parts) != {"sha256", *(f"part{i+1}" for i in range(count))}:
        return None
    try:
        result = Build(dict(release, assets=list(parts.values())), token)
    except DLError:
        return None
    result.base = "ubuntu"
    result.offline = result.offline_only = result.has_offline = True
    return result


class Build:
    base = "arch"
    ubuntu = None

    """One release: which files to download and what the ISO must hash to."""

    def __init__(self, rel, token, external_iso=None, *, offline=False, project_mirrors=False, iso_hashes=None):
        self._iso_hashes = iso_hashes or {}
        self._release = rel
        self.whole_mirrors = False
        self.ubuntu = ubuntu_image(rel, token)
        self._external_iso = external_iso
        self.offline = offline
        self.project_mirrors = project_mirrors and not token and not rel.get("draft")
        self.token = token
        self.tag = rel.get("tag_name", "")
        self.title = rel.get("name") or self.tag
        self.assets = {a["name"]: a for a in rel.get("assets", [])}
        images = {}
        for name in self.assets:
            if ISO_NAME.fullmatch(name):
                image = name if name.endswith(".iso") else name.rsplit(".part", 1)[0]
                images.setdefault(image, []).append(name)
        self.has_offline = any(image.startswith(OFFLINE_PREFIX) for image in images)
        selected = [image for image in images if image.startswith(OFFLINE_PREFIX) == offline]
        if not selected and external_iso and not offline:
            name = external_iso["name"]
            self.assets[name] = external_iso
            self._sha = external_iso["digest"].removeprefix("sha256:")
            self.iso_name, self.pieces, self.size = name, [name], external_iso["size"]
            return
        if not selected:
            if offline:
                raise DLError("Для этой сборки нет офлайн-образа", "This release has no offline ISO")
            raise DLError(f"В сборке {self.tag} нет ISO", f"Build {self.tag} has no ISO")
        if len(selected) != 1:
            raise DLError("В релизе несколько ISO для выбранной редакции",
                          "The release contains multiple ISOs for the selected edition")
        self.iso_name = selected[0]
        files = images[self.iso_name]
        if self.iso_name in files:
            self.pieces = [self.iso_name]
        else:
            self.pieces = [f"{self.iso_name}.part{i}" for i in range(1, len(files) + 1)]
            if set(self.pieces) != set(files):
                raise DLError("В релизе отсутствуют части ISO", "The release is missing ISO parts")
        sizes = [self.assets[name].get("size") for name in self.pieces]
        if any(type(size) is not int or size <= 0 for size in sizes):
            raise DLError("В релизе указан неверный размер ISO", "The release reports an invalid ISO size")
        self.size = sum(sizes)
        self._sha = BUNDLED_HASHES.get(self.iso_name, self._iso_hashes.get(self.iso_name))

    def select_variant(self, offline):
        if offline == self.offline:
            return self
        variant = Build(self._release, self.token, self._external_iso, offline=offline, project_mirrors=self.project_mirrors,
                     iso_hashes=self._iso_hashes)
        variant.whole_mirrors = self.whole_mirrors
        return variant

    def url(self, name):
        a = self.assets[name]
        # a private repository serves files only through the API with a token; a public one through the plain link
        return (a["url"], "application/octet-stream") if self.token and "url" in a else (a["browser_download_url"], None)

    def iso_sha256(self, timeout=60):
        if self._sha is None:
            checksum = ""
            name = self.iso_name + ".sha256"
            if name in self.assets:
                url, acc = self.url(name)
                with _request(url, self.token, acc, timeout=timeout) as r:
                    checksum = (r.read(4096).decode("ascii", "replace").split() or [""])[0].lower()
            if not SHA256.fullmatch(checksum) and self.pieces == [self.iso_name]:
                checksum = (self.assets[self.iso_name].get("digest") or "").removeprefix("sha256:").lower()
            if not SHA256.fullmatch(checksum):
                raise DLError("Для ISO нет корректной контрольной суммы SHA-256", "The ISO has no valid SHA-256 checksum")
            self._sha = checksum
        return self._sha


def find_build(repo=REPO, tag=None, token=None):
    public_isos = PUBLIC_ISOS if repo.casefold() == REPO.casefold() else {}
    # Component releases share this feed. Only the dedicated preview client or an
    # explicit tag should opt a public downloader into a release candidate.
    path = f"releases/tags/{urllib.parse.quote(tag, safe='')}" if tag else "releases?per_page=100"
    try:
        for attempt in range(3):  # a flaky connection (or a VPN still connecting) gets two more tries
            try:
                with _request(f"https://api.github.com/repos/{repo}/{path}", token, "application/vnd.github+json",
                              timeout=30) as r:
                    data = json.load(r)
                break
            except urllib.error.HTTPError:
                raise
            except (urllib.error.URLError, OSError):
                if attempt == 2:
                    raise
                time.sleep(3)
    except urllib.error.HTTPError as e:
        if e.code in (401, 403) and token:
            raise DLError("GitHub не принял токен: проверь, что он скопирован целиком и не истёк",
                          "GitHub didn't accept the token: check it was copied whole and hasn't expired",
                          need_token=True) from e
        if e.code == 404:
            if tag and token:
                # GitHub exposes drafts to maintainers through the release list, not the tag endpoint.
                try:
                    with _request(f"https://api.github.com/repos/{repo}/releases?per_page=100",
                                  token, "application/vnd.github+json", timeout=30) as response:
                        draft = next((release for release in json.load(response)
                                      if release.get("draft") and release.get("tag_name") == tag), None)
                except (urllib.error.URLError, OSError):
                    draft = None
                if draft:
                    return Build(draft, token)
            if not token:
                # GitHub answers 404 (not 401) for a private repository without a token
                raise DLError("Сборка не найдена. Если это закрытая сборка для тестеров, нужен токен GitHub",
                              "Build not found. If it's a private test build, a GitHub token is needed",
                              need_token=True) from e
            raise DLError("Сборка не найдена. Возможно, она ещё не опубликована",
                          "Build not found. It may not be published yet") from e
        if e.code in (403, 429) and not token:
            # 60 requests an hour per IP without a token; VPN and mobile IPs are shared, so the limit runs out fast
            raise DLError("GitHub временно ограничил запросы с этого адреса (так бывает с VPN). Подожди минут 10–15 "
                          "или выключи VPN и попробуй снова",
                          "GitHub is limiting requests from this address for now (common with VPNs). Wait 10–15 "
                          "minutes or turn the VPN off and try again") from e
        raise DLError(f"GitHub ответил ошибкой {e.code}", f"GitHub answered with error {e.code}") from e
    except (urllib.error.URLError, OSError) as e:
        why = _why(e)
        raise DLError(f"Нет связи с GitHub ({why}). Проверь интернет или попробуй с VPN",
                      f"Can't reach GitHub ({why}). Check the internet or try a VPN") from e
    if tag:
        return Build(data, token, public_isos.get(tag), project_mirrors=repo.casefold() == REPO.casefold())
    # the list is sorted by the tag's date, not by publication: releases whose tags point at the same commit come
    # in any order, so take the most recently published one
    ready = [rel for rel in data if not rel.get("draft") and rel.get("published_at")
             and (repo.casefold() != REPO.casefold() or not rel.get("prerelease"))
             and (rel.get("tag_name") in public_isos
                  or any(ISO_NAME.fullmatch(a["name"]) and not a["name"].startswith(OFFLINE_PREFIX)
                         for a in rel.get("assets", [])))]
    if ready:
        latest = max(ready, key=lambda rel: rel["published_at"])
        return Build(latest, token, public_isos.get(latest.get("tag_name")), project_mirrors=repo.casefold() == REPO.casefold())
    raise DLError("Сборка не найдена. Возможно, она ещё не опубликована", "Build not found. It may not be published yet")


def sha256_file(path, progress=None):
    h, done, size = hashlib.sha256(), 0, os.path.getsize(path)
    with open(path, "rb") as f:
        while block := f.read(CHUNK * 8):
            h.update(block)
            done += len(block)
            if progress:
                progress(done, size)
    return h.hexdigest()


def open_range(url, accept, start, end, size, timeout):
    response = _request(url, accept=accept, start=start, end=end, timeout=timeout)
    if response.status != 206 or response.headers.get("Content-Range") != f"bytes {start}-{end}/{size}":
        response.close()
        raise OSError("Server returned the wrong byte range")
    return response


TRANSFER_ERRORS = (OSError, http.client.HTTPException)


class ParallelDownload:
    """Fetch only ranges for the selected release and verify each complete release asset."""

    def __init__(self, job, checksum):
        self.job = job
        self.checksum = checksum
        self.cache = Path(job.dir) / f".{job.b.iso_name}.{checksum}.ranges"
        self.mirrors = None

    def matching_mirrors(self):
        if self.mirrors is not None:
            return self.mirrors
        tag = urllib.parse.quote(self.job.b.tag, safe="")
        bases = [f"https://{host}/downloads/releases/{tag}/" for host in PROJECT_MIRRORS]

        def matches(base):
            try:
                url = base + self.job.b.iso_name + ".sha256?rev=" + self.checksum
                with _request(url, timeout=4) as response:
                    digest = response.read(4096).decode("ascii", "replace").split()
                return base if digest and digest[0].lower() == self.checksum else None
            except TRANSFER_ERRORS:
                return None

        with ThreadPoolExecutor(RANGE_WORKERS) as pool:
            self.mirrors = [base for base in pool.map(matches, bases) if base]
        return self.mirrors

    def sources(self, name, size):
        candidates = [self.job.b.url(name)]
        candidates.extend((base + name + "?rev=" + self.checksum, None) for base in self.matching_mirrors())
        probe_size = min(size, RANGE_PROBE)

        def probe(source):
            start = time.monotonic()
            try:
                with open_range(*source, 0, probe_size - 1, size, timeout=4) as response:
                    remaining = probe_size
                    while remaining and time.monotonic() - start < 4:
                        chunk = response.read1(remaining)
                        if not chunk:
                            break
                        remaining -= len(chunk)
                    if not remaining:
                        return time.monotonic() - start, source
            except TRANSFER_ERRORS:
                pass
            return None

        with ThreadPoolExecutor(RANGE_WORKERS) as pool:
            return sorted(result for result in pool.map(probe, candidates) if result)

    def fetch_block(self, path, start, end, size, sources, report):
        length = end - start + 1
        if is_sized_file(path, length):
            return
        partial = range_partial(path)
        got = range_partial_size(path, length)
        if got == length:
            os.replace(partial, path)
            return
        if not got:
            partial.unlink(missing_ok=True)
        for url, accept in sources:
            self.job._check_stop()
            try:
                with open_range(url, accept, start + got, end, size, timeout=10) as response, partial.open("ab") as stream:
                    window_start, window_bytes = time.monotonic(), got
                    while got < length:
                        self.job._check_stop()
                        data = response.read1(min(CHUNK, length - got))
                        if not data:
                            raise OSError("Incomplete byte range")
                        stream.write(data)
                        got += len(data)
                        report(path, got)
                        now = time.monotonic()
                        if (elapsed := now - window_start) >= 8:
                            if got - window_bytes < 64 * 1024 * elapsed and got < length:
                                raise OSError("Mirror is too slow")
                            window_start, window_bytes = now, got
                os.replace(partial, path)
                return
            except TRANSFER_ERRORS:
                got = range_partial_size(path, length)
                if got == length:
                    os.replace(partial, path)
                    return
                report(path, got)
        raise OSError("No source could download the requested byte range")

    def blocks(self, name, size):
        return [(start, min(start + RANGE_BLOCK, size) - 1, self.cache / f"{name}.{start}")
                for start in range(0, size, RANGE_BLOCK)]

    def saved_bytes(self, name, size):
        return sum(end - start + 1 if is_sized_file(path, end - start + 1)
                   else range_partial_size(path, end - start + 1)
                   for start, end, path in self.blocks(name, size))

    def discard(self, name, size):
        for _, _, path in self.blocks(name, size):
            path.unlink(missing_ok=True)
            range_partial(path).unlink(missing_ok=True)
        try:
            self.cache.rmdir()
        except OSError:
            pass

    def download(self, name, dest, done_before, digest):
        job = self.job
        size = job.b.assets[name]["size"]
        blocks = self.blocks(name, size)
        progress = {}
        for start, end, path in blocks:
            length = end - start + 1
            if is_sized_file(path, length):
                progress[path] = length
                continue
            got = range_partial_size(path, length)
            if got == length:
                os.replace(range_partial(path), path)
            progress[path] = got
        resumed = sum(progress.values())
        if shutil.disk_usage(job.dir).free < size * 2 - resumed:
            return False

        if resumed < size:
            job.note("Проверяю зеркала загрузки ISO…", "Checking ISO download mirrors…")
            ranked = self.sources(name, size)
            if not ranked:
                return False
            fast = [source for elapsed, source in ranked if elapsed <= 2 * ranked[0][0]]
            alternatives = [source for _, source in ranked]
            self.cache.mkdir(exist_ok=True)
            started = last_report = time.monotonic()
            lock = threading.Lock()

            def report(path, count):
                nonlocal last_report
                with lock:
                    progress[path] = count
                    now = time.monotonic()
                    if now - last_report >= 0.25:
                        done = sum(progress.values())
                        job.progress("download", done_before + done, job.b.size, max(done - resumed, 0) / (now - started))
                        last_report = now

            try:
                with ThreadPoolExecutor(RANGE_WORKERS) as pool:
                    futures = []
                    for index, (start, end, path) in enumerate(blocks):
                        if progress[path] == end - start + 1:
                            continue
                        primary = fast[index % len(fast)]
                        sources = [primary] + [source for source in alternatives if source != primary]
                        futures.append(pool.submit(self.fetch_block, path, start, end, size, sources, report))
                    for future in as_completed(futures):
                        future.result()
            except TRANSFER_ERRORS:
                return False
        job._check_stop()
        fd, candidate = tempfile.mkstemp(dir=self.cache)
        try:
            with os.fdopen(fd, "wb") as stream:
                for _, _, path in blocks:
                    with path.open("rb") as part:
                        shutil.copyfileobj(part, stream, CHUNK)
            valid = sha256_file(candidate, lambda *_: job._check_stop()) == digest
            if valid:
                # Keep the ranges if Windows prevents replacing the destination.
                os.replace(candidate, dest)
            self.discard(name, size)
            if not valid:
                return False
            job.progress("download", done_before + size, job.b.size, 0)
            return True
        finally:
            Path(candidate).unlink(missing_ok=True)
            try:
                self.cache.rmdir()
            except OSError:
                pass


def is_sized_file(path, size):
    try:
        return path.is_file() and path.stat().st_size == size
    except FileNotFoundError:
        return False


def range_partial(path):
    return path.with_name(path.name + ".partial")


def range_partial_size(path, length):
    partial = range_partial(path)
    try:
        if partial.is_file():
            size = partial.stat().st_size
            if 0 < size <= length:
                return size
    except FileNotFoundError:
        pass
    return 0


@dataclass(frozen=True)
class SavedDownload:
    iso: bool = False
    verified: int = 0
    pending: int = 0


class Job:
    """The whole download. progress(stage, done, total, speed) and note(ru, en) are called from the worker thread;
    stop() can be called from anywhere — the parts already downloaded are kept and continue next time."""

    def __init__(self, build, folder, progress=lambda *a: None, note=lambda ru, en: None, keep_parts=False,
                 expected_sha256=None, local_iso=None):
        self.b, self.dir, self.progress, self.note, self.keep = build, folder, progress, note, keep_parts
        self.iso = os.path.join(folder, build.iso_name)
        self._stop = False
        self.expected_sha256 = expected_sha256 or os.environ.get("FURROS_ISO_SHA256")
        self.verified_sha256 = None
        self.local_iso = local_iso

    def stop(self):
        self._stop = True

    def _check_stop(self):
        if self._stop:
            raise DLError("Остановлено. Запусти ещё раз — скачивание продолжится с того же места",
                          "Stopped. Start again — the download resumes from the same point")

    def _report_check(self, done, total):
        self._check_stop()
        self.progress("check", done, total, 0)
        self._check_stop()

    def expected_hash(self, timeout=60):
        want = self.expected_sha256.strip().lower() if self.expected_sha256 else self.b.iso_sha256(timeout=timeout)
        if not SHA256.fullmatch(want):
            raise DLError("Некорректный SHA-256 ISO", "Invalid expected ISO SHA-256")
        return want

    def part_hash(self, name, want):
        return (self.b.assets[name].get("digest") or "").removeprefix("sha256:") or (want if name == self.b.iso_name else "")

    def complete_part(self, paths, name, want):
        digest = self.part_hash(name, want)
        if not SHA256.fullmatch(digest):
            return None
        size = self.b.assets[name]["size"]
        for path in paths:
            self._check_stop()
            if is_sized_file(path, size) and sha256_file(path, lambda *_: self._check_stop()) == digest:
                return path
        return None

    def legacy_part(self, name):
        return Path(self.dir) / (name + ".download" if name == self.b.iso_name else name)

    def inspect_saved(self):
        folder = Path(self.dir)
        if not folder.is_dir():
            return SavedDownload()
        active = is_sized_file(Path(self.iso), self.b.size)
        if not (active or (folder / ".furros-downloads").is_dir()
                or any(self.legacy_part(name).is_file() for name in self.b.pieces)
                or any(folder.glob(f".{self.b.iso_name}.*.ranges"))):
            return SavedDownload()
        self._check_stop()
        want = self.expected_hash(timeout=8)
        if active and sha256_file(self.iso, lambda *_: self._check_stop()) == want:
            return SavedDownload(iso=True)

        cache = folder / ".furros-downloads" / want
        parallel = ParallelDownload(self, want)
        verified = pending = 0
        for name in self.b.pieces:
            size = self.b.assets[name]["size"]
            path = cache / name
            if self.complete_part((path, self.legacy_part(name)), name, want):
                verified += size
                continue
            partial = path.stat().st_size if path.is_file() else 0
            pending += max(partial if 0 < partial < size else 0, parallel.saved_bytes(name, size))
        return SavedDownload(verified=verified, pending=pending)

    def run(self):
        b = self.b
        self._check_stop()
        want = self.expected_hash()
        if self.local_iso is not None:
            if (os.path.getsize(self.local_iso) != b.size or
                    sha256_file(self.local_iso, self._report_check) != want):
                raise DLError("Выбранный ISO не совпадает с текущим выпуском FurrOS.",
                              "The selected ISO does not match the current FurrOS release.")
            self.verified_sha256 = want
            return self.local_iso
        os.makedirs(self.dir, exist_ok=True)
        if os.path.exists(self.iso) and want and os.path.getsize(self.iso) == b.size:
            self.note("ISO уже скачан, проверяю…", "The ISO is already here, checking…")
            if sha256_file(self.iso, self._report_check) == want:
                self.verified_sha256 = want
                return self.iso
        cache = Path(self.dir) / ".furros-downloads"
        cache.mkdir(exist_ok=True)
        with download_lock(cache):
            return self._run_download(want, cache / want)

    def _run_download(self, want, cache):
        b = self.b
        cache.mkdir(exist_ok=True)
        split = b.pieces != [b.iso_name]
        parallel = ParallelDownload(self, want) if b.project_mirrors else None
        verified, transfers = set(), {}
        self.note("Проверяю сохранённые части…", "Checking saved parts…")
        for name in b.pieces:
            part = cache / name
            complete = self.complete_part((part, self.legacy_part(name)), name, want)
            if complete:
                verified.add(name)
                transfers[name] = complete
            else:
                transfers[name] = part
                if part.is_file() and part.stat().st_size >= b.assets[name]["size"] and self.part_hash(name, want):
                    part.unlink()
        saved_ranges = {}
        additional = need = 0
        for name, path in transfers.items():
            if name in verified:
                continue
            size = b.assets[name]["size"]
            have = min(path.stat().st_size, size) if path.is_file() else 0
            saved = parallel.saved_bytes(name, size) if parallel else 0
            saved_ranges[name] = saved
            # The sequential transfer is the fallback with the smallest temporary footprint.
            need = max(need, additional + size - have)
            additional += size - have - saved
        if split:
            need = max(need, additional + b.size)
        missing = need - shutil.disk_usage(self.dir).free
        if missing > 0:
            raise DLError(f"В папке загрузки не хватает {human(missing)}. Освободи место или выбери другой диск.",
                          f"The download folder needs {human(missing, False)} more. Free space or choose another drive.")
        pending = [name for name in b.pieces if name not in verified]
        if not parallel and pending and ((split and len(pending) > 1) or getattr(b, "whole_mirrors", False)):
            self._download_parts(pending, transfers, want)
            verified.update(pending)
        done_before = 0
        for name in b.pieces:
            dest = transfers[name]
            size = b.assets[name]["size"]
            if name in verified:
                done_before += size
                continue
            digest = self.part_hash(name, want)
            have = dest.stat().st_size if dest.is_file() else 0
            use_ranges = (parallel and SHA256.fullmatch(digest)
                          and (not have or saved_ranges[name] > have))
            if not (use_ranges and parallel.download(name, dest, done_before, digest)):
                self._download(name, dest, done_before)
                if digest:
                    self.note(f"Проверяю {name}…", f"Checking {name}…")
                    if sha256_file(dest, self._report_check) != digest:
                        os.remove(dest)
                        raise DLError(f"SHA-256 файла {name} не совпал. Эта часть удалена и будет скачана заново при повторе.",
                                      f"The SHA-256 of {name} did not match. This part was removed and will download from scratch on retry.")
                if parallel:
                    parallel.discard(name, size)
            done_before += size
        candidate = transfers[b.pieces[0]]
        if split:
            fd, candidate = tempfile.mkstemp(prefix=b.iso_name + ".", suffix=".download", dir=self.dir)
            os.close(fd)
        try:
            if split:
                self._join(candidate, transfers)
            self.note("Проверяю готовый ISO…", "Checking the finished ISO…")
            if sha256_file(candidate, self._report_check) != want:
                for part in transfers.values():
                    if part.parent == cache:
                        part.unlink(missing_ok=True)
                raise DLError("Собранный ISO не прошёл SHA-256. Части этого образа удалены. Повтори загрузку или проверь выбранный выпуск.",
                              "The combined ISO failed SHA-256 verification. Its parts were removed. Retry or check the selected release.")
            os.replace(candidate, self.iso)
        finally:
            if split:
                Path(candidate).unlink(missing_ok=True)
        self.verified_sha256 = want
        if split:
            for name, part in transfers.items():
                if part.parent != cache:
                    continue
                if self.keep:
                    os.replace(part, os.path.join(self.dir, name))
                else:
                    os.remove(part)
        return self.iso

    def _iso_sources(self, want):
        b = self.b
        if not getattr(b, "whole_mirrors", False) or b.token or b._release.get("draft") is not False:
            return []
        r4 = b.tag == R4_TAG
        if not matches_channel(b.tag, b._release.get("prerelease")):
            return []
        name = b.iso_name
        if r4:
            name = name.replace("-x86_64.iso", "-r4b-x86_64.iso")
        if not ISO_NAME.fullmatch(name) or not re.fullmatch(r"[a-zA-Z0-9.-]+", b.tag):
            return []

        def probe(host):
            url = f"https://{host}/downloads/releases/{b.tag}/{name}"
            try:
                if not mirror_checksum_matches(url, want, ubuntu=b.base == "ubuntu", timeout=4):
                    return None
                # Large ISO objects can take much longer to open than their
                # individual parts. Keep the whole image as a second route.
                probes = [(url, b.size)] * 2
                part = name + ".part1"
                first = b.assets.get(part)
                canonical = f"https://github.com/{REPO}/releases/download/{b.tag}/{part}"
                if b.tag == PROMOTED_TAG and first and first.get("browser_download_url") == canonical:
                    probes[0] = (url + ".part1", first["size"])
                for candidate, length in probes:
                    self._check_stop()
                    try:
                        with open_range(candidate, None, 1, 32, length, timeout=4) as r:
                            if len(r.read(32)) == 32:
                                return candidate
                    except TRANSFER_ERRORS:
                        continue
            except TRANSFER_ERRORS:
                pass
            return None

        self.note("Проверяю зеркала загрузки ISO…", "Checking ISO download mirrors…")
        with ThreadPoolExecutor(max_workers=RANGE_WORKERS) as pool:
            probes = [pool.submit(probe, host) for host in PROJECT_MIRRORS]
            urls = [url for task in as_completed(probes) if (url := task.result())]
        if urls:
            hosts = ", ".join(urllib.parse.urlsplit(url).hostname for url in urls)
            self.note(f"Доступные зеркала: {hosts}", f"Available mirrors: {hosts}")
        else:
            self.note("Зеркала недоступны. Пробую GitHub. Проверь настройки прокси или VPN.",
                      "Mirrors unavailable. Trying GitHub. Check proxy or VPN settings.")
        return urls

    def _mirror_piece(self, urls, base, size, dest, report, check, failed=None, asset_url=None,
                      slow=None, source=None, allowed=None, piece=None):
        # Track failures per probed source. On retry translate the retained
        # part offset to the corresponding absolute offset in the ISO.
        attempts = [(asset_url, asset_url, 0, size)] if asset_url else []
        for retry in (False, True):
            for url in urls:
                if not retry and piece and url.endswith(".iso.part1"):
                    attempts.append((url, url.rsplit("/", 1)[0] + "/" + piece, 0, size))
                else:
                    attempts.append((url, url.removesuffix(".part1"), base, self.b.size))
        for url, target, offset, length in attempts:
            check()
            if allowed and not allowed(url):
                continue
            have = dest.stat().st_size if dest.is_file() else 0
            if have >= size:
                return have == size
            try:
                with open_range(target, None, offset + have, offset + size - 1, length, timeout=12) as response:
                    if source:
                        source(urllib.parse.urlsplit(url).hostname)
                    with dest.open("ab") as stream:
                        start = time.monotonic()
                        last = 0.0
                        got = 0
                        while have + got < size:
                            check()
                            block = response.read1(min(CHUNK, size - have - got))
                            if not block:
                                break
                            stream.write(block)
                            got += len(block)
                            now = time.monotonic()
                            if now - last >= 0.2:
                                report("download", have + got, self.b.size, got / (now - start))
                                last = now
                                elapsed = now - start
                                if elapsed > 8 and have + got < size and (
                                        got / elapsed < 65536 or (slow and slow(url, got / elapsed))):
                                    break
                        if have + got == size:
                            return True
            except TRANSFER_ERRORS as exc:
                if isinstance(exc, OSError) and exc.errno in (errno.ENOSPC, errno.EACCES, errno.EPERM, errno.EROFS):
                    raise
            finally:
                if source:
                    source(None)
            if failed:
                failed(url)
        return False

    def _download_parts(self, pending, transfers, want):
        """One resumable stream per GitHub asset, with one shared progress value."""
        lock = threading.Lock()
        abort = threading.Event()
        counts = {n: min(path.stat().st_size, self.b.assets[n]["size"]) if path.is_file() else 0
                  for n, path in transfers.items()}
        rates = {}
        sources = {}
        excluded = set()
        last_sources = 0.0
        urls = self._iso_sources(want) if any(SHA256.fullmatch(self.part_hash(n, want)) for n in pending) else []
        offsets = {}
        pos = 0
        for name in self.b.pieces:
            offsets[name] = pos
            pos += self.b.assets[name]["size"]

        def check():
            self._check_stop()
            if abort.is_set():
                raise DLError("Загрузка прервана", "Transfer interrupted")

        # Schedule by pending work, not the original ordinal. When resuming,
        # parts 1 and 4 must not both start on the first of three mirrors.
        active = dict.fromkeys([*urls, "github"], 0)
        failures = active.copy()
        assigned = active.copy()
        speeds = {}

        def slow(url, rate):
            # Keep partial bytes. Never rotate away from the only working mirror.
            with lock:
                if url in active:
                    speeds[url] = rate
                return any(other != url and not failures[other] and speed > rate * 4
                           for other, speed in speeds.items())

        def failed(url):
            with lock:
                failures[url] += 1

        def fetch(name):
            contributors = set()

            def source(host):
                with lock:
                    sources[name] = host
                    rates[name] = 0

            def allowed(url):
                with lock:
                    return urllib.parse.urlsplit(url).hostname not in excluded

            def report(stage, count, total, speed):
                nonlocal last_sources
                with lock:
                    host = sources.get(name)
                    if host and host != "github.com" and count > counts[name]:
                        contributors.add(host)
                    counts[name] = count
                    rates[name] = speed
                    self.progress("download", sum(counts.values()), total, sum(rates.values()))
                    now = time.monotonic()
                    if now - last_sources >= 1:
                        grouped = {}
                        for part, host in sources.items():
                            if host:
                                rate, streams = grouped.get(host, (0, 0))
                                grouped[host] = (rate + rates.get(part, 0), streams + 1)
                        if grouped:
                            def stats(ru):
                                unit = "с" if ru else "s"
                                return " · ".join(f"{host} {human(rate, ru)}/{unit} (×{streams})"
                                                  for host, (rate, streams) in sorted(grouped.items()))
                            self.note(f"Скорость по источникам · {stats(True)}", f"Source speeds · {stats(False)}")
                        last_sources = now

            def github():
                source("github.com")
                try:
                    self._download(name, dest, 0, report=report, check=check)
                finally:
                    source(None)

            dest = transfers[name]
            size = self.b.assets[name]["size"]
            base = offsets[name]
            digest = self.part_hash(name, want)
            asset = self.b.assets[name].get("browser_download_url")

            def rank(url):
                return failures[url], active[url], assigned[url], -speeds.get(url, 0)

            with lock:
                candidates = sorted((u for u in urls if urllib.parse.urlsplit(u).hostname not in excluded),
                                    key=rank) if SHA256.fullmatch(digest) else []
                primary = candidates[0] if candidates else None
                # Reserve the second assignment for GitHub even on a two-part
                # resume. Then balance all sources, keeping asset offsets local.
                if (primary and asset and asset.startswith("https://github.com/")
                        and not failures["github"] and (rank("github") < rank(primary)
                        or (not assigned["github"] and any(assigned.values())))):
                    primary = "github"
                if primary:
                    active[primary] += 1
                    assigned[primary] += 1
            try:
                mirrored = self._mirror_piece(
                    candidates, base, size, dest, report, check,
                    lambda url: failed("github" if url == asset else url),
                    asset if primary == "github" else None,
                    lambda url, rate: slow("github" if url == asset else url, rate), source, allowed, piece=name)
            finally:
                with lock:
                    if primary:
                        active[primary] -= 1
            if not mirrored:
                github()
            report("download", size, self.b.size, 0)
            if not digest or sha256_file(dest, lambda *_: check()) == digest:
                return
            with lock:
                # A mixed part cannot identify which contributor supplied the
                # bad bytes. Use GitHub for the retry and quarantine those
                # sources for the rest of this download.
                excluded.update(contributors)
            dest.unlink(missing_ok=True)
            if candidates:
                check()
                github()
                if sha256_file(dest, lambda *_: check()) == digest:
                    report("download", size, self.b.size, 0)
                    return
                dest.unlink(missing_ok=True)
            raise DLError(f"SHA-256 файла {name} не совпал. Повтори загрузку.",
                              f"SHA-256 mismatch for {name}. Retry the download.")

        with ThreadPoolExecutor(max_workers=min(len(pending), RANGE_WORKERS)) as pool:
            jobs = [pool.submit(fetch, name) for name in pending]
            try:
                for job in as_completed(jobs):
                    job.result()
            finally:
                abort.set()
                for job in jobs:
                    job.cancel()
        self._check_stop()

    def _download(self, name, dest, done_before, *, report=None, check=None):
        report = report or self.progress
        check = check or self._check_stop
        b = self.b
        total = b.assets[name]["size"]
        url, accept = b.url(name)
        last_error = EOFError()
        for attempt in range(1, 21):
            check()
            have = os.path.getsize(dest) if os.path.exists(dest) else 0
            if have == total:
                report("download", done_before + total, b.size, 0)
                return
            if have > total:
                os.remove(dest)
                have = 0
            try:
                with _request(url, b.token, accept, start=have) as r, open(dest, "ab" if have else "wb") as f:
                    if have and r.status == 200:  # Server ignored Range. Start this part over.
                        f.truncate(0)
                        have = 0
                    if r.status == 206 and r.headers.get("Content-Range") != f"bytes {have}-{total - 1}/{total}":
                        raise http.client.HTTPException("Incorrect Content-Range")
                    t0, got, last = time.monotonic(), 0, 0.0
                    while block := r.read(CHUNK):
                        if have + got + len(block) > total:
                            raise http.client.HTTPException("Response exceeds the release asset size")
                        f.write(block)
                        got += len(block)
                        now = time.monotonic()
                        if now - last > 0.2:
                            last = now
                            report("download", done_before + have + got, b.size, got / max(now - t0, 0.001))
                        check()
                    if have + got == total:
                        return
                    last_error = EOFError()
            except DLError:
                raise
            except TRANSFER_ERRORS as error:
                if isinstance(error, OSError) and error.errno in (errno.ENOSPC, errno.EACCES, errno.EPERM, errno.EROFS):
                    raise
                last_error = error
                if isinstance(error, urllib.error.HTTPError) and error.code in (401, 403, 404, 410):
                    break
                if isinstance(error, urllib.error.HTTPError) and error.code == 416 and have:
                    Path(dest).unlink(missing_ok=True)
            if attempt < 20:
                self.note(f"Связь оборвалась, продолжаю загрузку ({attempt}/20)…",
                          f"Connection dropped, retrying the download ({attempt}/20)…")
                for _ in range(min(5 * attempt, 30) * 10):
                    check()
                    time.sleep(0.1)
        ru, en = transfer_reason(last_error)
        raise DLError(f"Не удалось скачать {name}. {ru}", f"Could not download {name}. {en}")

    def _join(self, output, transfers):
        self.note("Склеиваю части в один ISO…", "Joining the parts into one ISO…")
        done = 0
        with open(output, "wb") as out:
            for name in self.b.pieces:
                with open(transfers[name], "rb") as f:
                    while block := f.read(CHUNK * 8):
                        self._check_stop()
                        out.write(block)
                        done += len(block)
                        self.progress("join", done, self.b.size, 0)
        self._check_stop()


USB_SECTOR_ERROR = (
    "Для этого ISO нужна флешка с логическим сектором 512 байт. Выбери другой носитель.",
    "This ISO needs 512-byte logical sectors. Choose a different USB drive.",
)


def usb_sector_supported(disk):
    # Both the hybrid partition table and the FAT partition use 512-byte LBAs.
    return disk.get("sector") in (512, "512")


def require_usb_sector(disk):
    if not usb_sector_supported(disk):
        raise DLError(*USB_SECTOR_ERROR)


def _disk_sequence(path):
    if not path:
        return ""
    try:
        return (Path("/sys/class/block") / Path(path).name / "diskseq").read_text(encoding="ascii").strip()
    except OSError:
        return ""


def usb_disks():
    """USB disks only. Internal disks are never offered."""
    if sys.platform == "win32":
        from furros_dl_winusb import list_usb_disks
        return list_usb_disks()
    if not sys.platform.startswith("linux"):
        return []
    out = subprocess.run(["lsblk", "-J", "-b", "-d", "-o", "PATH,SIZE,MODEL,TRAN,MAJ:MIN,TYPE,LOG-SEC,SERIAL,RO"],
                         capture_output=True, text=True).stdout
    disks = json.loads(out or '{"blockdevices": []}')["blockdevices"]
    return [dict(d, sector=d.get("log-sec"), sequence=_disk_sequence(d.get("path"))) for d in disks
            if d.get("type") == "disk" and d.get("tran") == "usb" and d.get("ro", False) in (False, "0")]


USB_WRITE = r"""#!/usr/bin/env bash
# The caller supplies a verified ISO through stdin and the chosen drive as $1.
set -euo pipefail
export LC_ALL=C
disk=$1
bytes=$2
identity=$3
sequence=$4
match_disk() {
    [[ -b $disk && $(lsblk -brdno TYPE,TRAN,MAJ:MIN,SIZE,LOG-SEC,RO -- "$disk") == "disk usb $identity 512 0" ]] || return 1
    [[ -z $sequence || $(cat "/sys/class/block/${disk##*/}/diskseq") == "$sequence" ]]
}
match_disk
parts=$(lsblk --noheadings --paths --raw --output PATH,TYPE -- "$disk")
swaps=$(swapon --show=NAME --noheadings --raw)
# Check all children before unmounting any volume. Never unmount the running
# system, swap, or a stack with other users (LVM, RAID, encrypted devices).
declare -a volumes=()
while read -r part kind; do
    [[ -b $part && ( $kind == disk || $kind == part ) ]] || exit 1
    if grep -Fqx -- "$part" <<< "$swaps"; then exit 1; fi
    if targets=$(findmnt -rn --source "$part" --output TARGET); then
        while IFS= read -r target; do
            case "$target" in
                /media/*|/run/media/*|/mnt/*) ;;
                *) exit 1 ;;
            esac
        done <<< "$targets"
        volumes+=("$part")
    fi
done <<< "$parts"
match_disk
for part in "${volumes[@]}"; do
    umount --all-targets -- "$part"
done
exec 3<> "$disk"
match_disk
[[ $disk -ef /proc/self/fd/3 ]]
mounted=$(lsblk --noheadings --raw --output MOUNTPOINTS -- "$disk")
[[ -z $mounted ]]
dd bs=4M count="$bytes" iflag=fullblock,count_bytes conv=fsync status=progress 2>&1 >&3
sum=$(head -c "$bytes" /proc/self/fd/3 | sha256sum)
printf "SUM %s\n" "$sum"
"""


def write_usb(iso, disk, progress=lambda *a: None, root_cmd=("sudo",), *, expected_sha256):
    """Stream the ISO with user permissions. The privileged process only opens the selected device."""
    require_usb_sector(disk)
    if sys.platform == "win32":
        from furros_dl_winusb import run_elevated_writer
        run_elevated_writer(iso, disk, progress, expected_sha256)
        return
    latest = next((drive for drive in usb_disks() if drive["path"] == disk["path"]), None)
    if not latest or any(latest.get(key) != disk.get(key) for key in ("maj:min", "size", "model", "serial", "sequence")):
        raise DLError("Выбранный носитель изменился", "The selected USB device changed")
    require_usb_sector(latest)
    size = os.path.getsize(iso)
    if not size or size > int(latest["size"]):
        raise DLError("Размер образа не подходит для носителя", "The image does not fit the USB device")
    identity = f"{latest['maj:min']} {latest['size']}"
    with open(iso, "rb") as source:
        digest, done = hashlib.sha256(), 0
        while chunk := source.read(CHUNK * 8):
            digest.update(chunk)
            done += len(chunk)
            progress("check", done, size, 0)
        want = digest.hexdigest()
        if done != size or want != expected_sha256:
            raise DLError("Образ изменился после проверки", "The image changed after verification")
        source.seek(0)
        cmd = [*root_cmd, "/usr/bin/bash", "-c", USB_WRITE, "furros-usb", latest["path"], str(size), identity,
               latest.get("sequence", "")]
        with subprocess.Popen(cmd, stdin=source, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              text=True, bufsize=1) as proc:
            got = ""
            for line in proc.stdout:
                match = re.match(r"\s*(\d+) bytes", line)
                if match:
                    progress("write", int(match.group(1)), size, 0)
                if line.startswith("SUM "):
                    got = line.split()[1]
            if proc.wait() or got != want:
                raise DLError("Запись на флешку не удалась", "Writing to the USB device failed")
