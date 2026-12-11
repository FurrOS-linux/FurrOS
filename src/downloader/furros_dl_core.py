"""FurrOS Downloader core: find the build on GitHub Releases, download its parts (resumable), check them, join them
into the ISO, check the ISO, delete the parts, write it to a USB stick. Used by the window (furros_downloader_gui.py)
and the terminal version (furros-downloader). Only the Python standard library.

GitHub keeps every release file under 2 GiB, so the ISO is published as FurrOS-1.0-x86_64.iso.part1, .part2, ...
next to FurrOS-1.0-x86_64.iso.sha256."""
import hashlib
import json
import os
import re
import shutil
import socket
import ssl
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request

REPO = "FurrOS-linux/FurrOS"
CHUNK = 1024 * 1024
UA = "furros-downloader/1.0"
PUBLIC_ISOS = {
    "v1.0-beta.4.2": {
        "name": "furros-1.0-beta.4.2-x86_64.iso",
        "size": 2750447616,
        "browser_download_url": "https://furros.ru/downloads/furros-1.0-beta.4.2-x86_64.iso",
        "digest": "sha256:5f82160adad43f5190fe1b2420c0c45d46ca76af77f3a021633adac2ebd5fcfb",
    },
}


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


def _request(url, token=None, accept=None, start=0, timeout=60):
    authority = urllib.parse.urlsplit(url)
    if authority.scheme != "https":
        raise urllib.error.URLError("refusing a non-HTTPS URL")
    req = urllib.request.Request(url, headers={"User-Agent": UA})
    if token and authority.netloc.lower() == "api.github.com":
        req.add_unredirected_header("Authorization", f"Bearer {token}")
    if accept:
        req.add_header("Accept", accept)
    if start:
        req.add_header("Range", f"bytes={start}-")
    return OPENER.open(req, timeout=timeout)


class Build:
    """One release: which files to download and what the ISO must hash to."""

    def __init__(self, rel, token, external_iso=None, *, offline=False):
        self._release = rel
        self._external_iso = external_iso
        self.offline = offline
        self.token = token
        self.tag = rel.get("tag_name", "")
        self.title = rel.get("name") or self.tag
        self.assets = {a["name"]: a for a in rel.get("assets", [])}
        media = sorted(n for n in self.assets if ISO_NAME.fullmatch(n))
        self.has_offline = any(n.startswith(OFFLINE_PREFIX) for n in media)
        media = [n for n in media if n.startswith(OFFLINE_PREFIX) == offline]
        if not media and external_iso and not offline:
            name = external_iso["name"]
            self.assets[name] = external_iso
            self._sha = external_iso["digest"].removeprefix("sha256:")
            self.iso_name, self.pieces, self.size = name, [name], external_iso["size"]
            return
        if not media:
            if offline:
                raise DLError("Для этой сборки нет офлайн-образа", "This release has no offline ISO")
            raise DLError(f"В сборке {self.tag} нет ISO", f"Build {self.tag} has no ISO")
        isos = [n for n in media if n.endswith(".iso")]
        self.iso_name = isos[0] if isos else media[0].rsplit(".part", 1)[0]
        parts = [n for n in media if n.startswith(self.iso_name + ".part")]
        self.pieces = [self.iso_name] if isos else sorted(parts, key=lambda n: int(n.rsplit(".part", 1)[1]))
        if not isos and self.pieces != [f"{self.iso_name}.part{i}" for i in range(1, len(parts) + 1)]:
            raise DLError("В релизе отсутствуют части ISO", "The release is missing ISO parts")
        self.size = sum(self.assets[p]["size"] for p in self.pieces)
        self._sha = None

    def select_variant(self, offline):
        if offline == self.offline:
            return self
        return Build(self._release, self.token, self._external_iso, offline=offline)

    def url(self, name):
        a = self.assets[name]
        # a private repository serves files only through the API with a token; a public one through the plain link
        return (a["url"], "application/octet-stream") if self.token and "url" in a else (a["browser_download_url"], None)

    def iso_sha256(self):
        if self._sha is None:
            checksum = ""
            name = self.iso_name + ".sha256"
            if name in self.assets:
                url, acc = self.url(name)
                with _request(url, self.token, acc) as r:
                    checksum = (r.read(4096).decode("ascii", "replace").split() or [""])[0].lower()
            if not SHA256.fullmatch(checksum) and self.pieces == [self.iso_name]:
                checksum = (self.assets[self.iso_name].get("digest") or "").removeprefix("sha256:").lower()
            if not SHA256.fullmatch(checksum):
                raise DLError("Для ISO нет корректной контрольной суммы SHA-256", "The ISO has no valid SHA-256 checksum")
            self._sha = checksum
        return self._sha


def find_build(repo=REPO, tag=None, token=None):
    public_isos = PUBLIC_ISOS if repo.casefold() == REPO.casefold() else {}
    # not releases/latest: it skips pre-releases, and test builds are pre-releases. The list shows drafts to people
    # with push access (testers are collaborators), and a draft may still be uploading, so drafts are skipped
    path = f"releases/tags/{urllib.parse.quote(tag, safe='')}" if tag else "releases?per_page=20"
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
        return Build(data, token, public_isos.get(tag))
    # the list is sorted by the tag's date, not by publication: releases whose tags point at the same commit come
    # in any order, so take the most recently published one
    ready = [rel for rel in data if not rel.get("draft") and rel.get("published_at")
             and (rel.get("tag_name") in public_isos
                  or any(ISO_NAME.fullmatch(a["name"]) for a in rel.get("assets", [])))]
    if ready:
        latest = max(ready, key=lambda rel: rel["published_at"])
        return Build(latest, token, public_isos.get(latest.get("tag_name")))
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

    def run(self):
        b = self.b
        want = self.expected_sha256.strip().lower() if self.expected_sha256 else b.iso_sha256()
        if not SHA256.fullmatch(want):
            raise DLError("Некорректный SHA-256 ISO", "Invalid expected ISO SHA-256")
        if self.local_iso is not None:
            def checking(done, total):
                self._check_stop()
                self.progress("check", done, total, 0)

            if (os.path.getsize(self.local_iso) != b.size or
                    sha256_file(self.local_iso, checking) != want):
                raise DLError("Выбранный ISO не совпадает с текущим выпуском FurrOS.",
                              "The selected ISO does not match the current FurrOS release.")
            self.verified_sha256 = want
            return self.local_iso
        os.makedirs(self.dir, exist_ok=True)
        if os.path.exists(self.iso) and want and os.path.getsize(self.iso) == b.size:
            self.note("ISO уже скачан, проверяю…", "The ISO is already here, checking…")
            if sha256_file(self.iso, lambda d, t: self.progress("check", d, t, 0)) == want:
                self.verified_sha256 = want
                return self.iso
        split = b.pieces != [b.iso_name]
        transfers = {name: os.path.join(self.dir, name if split else name + ".download") for name in b.pieces}
        need = b.size * (2 if split else 1) - sum(
            os.path.getsize(p) for p in transfers.values() if os.path.isfile(p))
        if shutil.disk_usage(self.dir).free < need:
            raise DLError(f"Мало места: нужно ещё {human(need)}", f"Not enough space: {human(need, False)} more needed")
        done_before = 0
        for name in b.pieces:
            dest = transfers[name]
            self._download(name, dest, done_before)
            digest = (b.assets[name].get("digest") or "").removeprefix("sha256:")
            if digest:
                self.note(f"Проверяю {name}…", f"Checking {name}…")
                if sha256_file(dest, lambda d, t: self.progress("check", d, t, 0)) != digest:
                    os.remove(dest)
                    raise DLError(f"{name} скачан с ошибкой и удалён. Запусти ещё раз",
                                  f"{name} was damaged and is deleted. Start again")
            done_before += b.assets[name]["size"]
        candidate = transfers[b.pieces[0]]
        if split:
            fd, candidate = tempfile.mkstemp(prefix=b.iso_name + ".", suffix=".download", dir=self.dir)
            os.close(fd)
        try:
            if split:
                self._join(candidate)
            self.note("Проверяю готовый ISO…", "Checking the finished ISO…")
            if sha256_file(candidate, lambda d, t: self.progress("check", d, t, 0)) != want:
                raise DLError("Хэш ISO не совпал. Удали файлы и скачай заново",
                              "The ISO hash doesn't match. Delete the files and download again")
            os.replace(candidate, self.iso)
        finally:
            if os.path.exists(candidate):
                os.remove(candidate)
        self.verified_sha256 = want
        if split and not self.keep:
            for name in b.pieces:
                os.remove(os.path.join(self.dir, name))
        return self.iso

    def _download(self, name, dest, done_before):
        b = self.b
        total = b.assets[name]["size"]
        url, accept = b.url(name)
        for attempt in range(1, 21):
            self._check_stop()
            have = os.path.getsize(dest) if os.path.exists(dest) else 0
            if have == total:
                self.progress("download", done_before + total, b.size, 0)
                return
            if have > total:
                os.remove(dest)
                have = 0
            try:
                with _request(url, b.token, accept, start=have) as r, open(dest, "ab" if have else "wb") as f:
                    if have and r.status != 206:  # the server ignored the range: start this part over
                        f.truncate(0)
                        have = 0
                    t0, got, last = time.monotonic(), 0, 0.0
                    while block := r.read(CHUNK):
                        f.write(block)
                        got += len(block)
                        now = time.monotonic()
                        if now - last > 0.2:
                            last = now
                            self.progress("download", done_before + have + got, b.size, got / max(now - t0, 0.001))
                        self._check_stop()
            except DLError:
                raise
            except (urllib.error.URLError, OSError, TimeoutError):
                self.note(f"Связь оборвалась, продолжаю с того же места ({attempt}/20)…",
                          f"Connection dropped, resuming from the same point ({attempt}/20)…")
                for _ in range(min(5 * attempt, 30) * 10):
                    self._check_stop()
                    time.sleep(0.1)
        if os.path.getsize(dest) != total:
            raise DLError(f"Не удалось скачать {name}. Запусти ещё раз — продолжу с того же места",
                          f"Could not download {name}. Start again — it resumes from the same point")

    def _join(self, output):
        self.note("Склеиваю части в один ISO…", "Joining the parts into one ISO…")
        done = 0
        with open(output, "wb") as out:
            for name in self.b.pieces:
                with open(os.path.join(self.dir, name), "rb") as f:
                    while block := f.read(CHUNK * 8):
                        out.write(block)
                        done += len(block)
                        self.progress("join", done, self.b.size, 0)


def usb_disks():
    """USB disks only. Internal disks are never offered."""
    if sys.platform == "win32":
        from furros_dl_winusb import list_usb_disks
        return list_usb_disks()
    if not sys.platform.startswith("linux"):
        return []
    out = subprocess.run(["lsblk", "-J", "-b", "-d", "-o", "PATH,SIZE,MODEL,TRAN,MAJ:MIN,TYPE"],
                         capture_output=True, text=True).stdout
    disks = json.loads(out or '{"blockdevices": []}')["blockdevices"]
    return [d for d in disks if d.get("type") == "disk" and d.get("tran") == "usb"]


USB_WRITE = r"""
set -euo pipefail
disk=$1
bytes=$2
identity=$3
[[ -b $disk && $(lsblk -brdno TYPE,TRAN,MAJ:MIN,SIZE -- "$disk") == "disk usb $identity" ]] || exit 1
parts=$(lsblk -lrnpo PATH -- "$disk")
swaps=$(swapon --noheadings --raw --output NAME)
while IFS= read -r part; do
    if grep -Fqx -- "$part" <<< "$swaps"; then
        exit 1
    fi
    if findmnt -rn --source "$part" >/dev/null; then
        umount --all-targets -- "$part"
    fi
done <<< "$parts"
exec 3<> "$disk"
dd bs=4M count="$bytes" iflag=fullblock,count_bytes conv=fsync status=progress >&3
sum=$(head -c "$bytes" /proc/self/fd/3 | sha256sum)
printf "SUM %s\n" "$sum"
"""


def write_usb(iso, disk, progress=lambda *a: None, root_cmd=("sudo",), *, expected_sha256):
    """Stream the ISO with user permissions. The privileged process only opens the selected device."""
    if sys.platform == "win32":
        from furros_dl_winusb import run_elevated_writer
        run_elevated_writer(iso, disk, progress, expected_sha256)
        return
    latest = next((drive for drive in usb_disks() if drive["path"] == disk["path"]), None)
    if not latest or any(latest[key] != disk[key] for key in ("maj:min", "size", "model")):
        raise DLError("Выбранный носитель изменился", "The selected USB device changed")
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
        cmd = [*root_cmd, "/usr/bin/bash", "-c", USB_WRITE, "furros-usb", latest["path"], str(size), identity]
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
