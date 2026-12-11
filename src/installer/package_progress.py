"""Translate pacstrap output and package cache writes into installer progress."""

import re
import threading
import time


MIB = 1024**2
DOWNLOAD_IDLE_SECONDS = 90
SIZE_UNITS = {unit: 1024**power for power, unit in enumerate(("B", "KiB", "MiB", "GiB", "TiB"))}


def package_cache_size(cache):
    sizes = {}
    for folder in (cache, *cache.glob("download-*")):
        for path in folder.glob("*.pkg.tar.*"):
            name = path.name.removesuffix(".part")
            if name.endswith(".sig"):
                continue
            try:
                size = path.stat(follow_symlinks=False).st_size
            except OSError:
                continue  # pacman can rename or remove the file while we sample
            sizes[name] = max(sizes.get(name, 0), size)
    return sum(sizes.values())


class PackageProgress:
    def __init__(self, cache, report, *, download=(10, 40), install=(44, 68)):
        self.cache = cache
        self.report = report
        self.download_start, self.download_end = download
        self.install_start, self.install_end = install
        self.lock = threading.Lock()
        self.phase = "prepare"
        self.initial_bytes = package_cache_size(cache)
        self.download_total = 0
        self.downloaded_bytes = 0
        self.last_activity = 0
        self.idle_reported = False
        self.package_total = 0
        self.installed = 0

    def on_line(self, line):
        line = re.sub(r"^\(\s*\d+/\s*\d+\)\s+", "", line.strip())
        with self.lock:
            if match := re.match(r"Packages \((\d+)\)", line):
                self.package_total = int(match[1])
                self.download_total = 0
            elif match := re.fullmatch(r"Total Download Size:\s+(\d+(?:\.\d+)?)\s+([KMGT]?i?B)", line):
                self.download_total = int(float(match[1]) * SIZE_UNITS.get(match[2], 0))
            elif line == ":: Retrieving packages...":
                if self.phase == "download":
                    self.initial_bytes = package_cache_size(self.cache)
                self.phase = "download"
                self.downloaded_bytes = 0
                self.last_activity = time.monotonic()
                self.idle_reported = False
                self.report(self.download_start, "Скачиваю пакеты с зеркал Arch Linux")
            elif line.startswith(("checking keys in keyring", "checking package integrity", "loading package files",
                                  "checking for file conflicts", "checking available disk space")):
                if self.phase not in ("verify", "install"):
                    self.phase = "verify"
                    self.report(self.install_start, "Проверяю подписи и целостность пакетов")
            elif match := re.fullmatch(r"(?:installing|reinstalling|upgrading|downgrading) (\S+?)(?:\.\.\.)?", line):
                self.phase = "install"
                self.installed += 1
                if self.package_total:
                    done = min(self.installed, self.package_total)
                    percent = self.install_start + (self.install_end - self.install_start) * done / self.package_total
                    self.report(percent, "Ставлю {0} ({1}/{2})",
                                match[1], done, self.package_total)
            elif line == ":: Running post-transaction hooks...":
                self.phase = "hooks"
                self.report(self.install_end, "Выполняю завершающие скрипты пакетов")
            elif self.phase == "hooks" and line.endswith("..."):
                self.report(self.install_end, "Завершающий скрипт: {0}", line.removesuffix("..."))

    def download_percent(self):
        if not self.download_total:
            return self.download_start
        fraction = min(self.downloaded_bytes / self.download_total, 1)
        return self.download_start + (self.download_end - self.download_start) * fraction

    def sample(self):
        with self.lock:
            if self.phase != "download":
                return
            now = time.monotonic()
            downloaded = max(package_cache_size(self.cache) - self.initial_bytes, 0)
            if downloaded != self.downloaded_bytes:
                self.downloaded_bytes = downloaded
                self.last_activity = now
                self.idle_reported = False
                if self.download_total:
                    self.report(self.download_percent(), "Скачано {0:.1f} из {1:.1f} МиБ",
                                min(downloaded, self.download_total) / MIB, self.download_total / MIB)
                else:
                    self.report(self.download_start, "Скачано {0:.1f} МиБ", downloaded / MIB)
            elif not self.idle_reported and now - self.last_activity >= DOWNLOAD_IDLE_SECONDS:
                self.idle_reported = True
                self.report(self.download_percent(), "Загрузка пакетов: {0} с без новых данных",
                            int(now - self.last_activity))
