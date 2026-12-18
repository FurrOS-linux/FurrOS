"""Windows Local QA launches with one ISO identity supplied by its frozen entry point."""

import argparse
import ctypes
from dataclasses import dataclass
from pathlib import Path
import re
import stat
import sys
from types import SimpleNamespace

import furros_dl_core as core


ISO_NAME = re.compile(r"furros-offline-1\.0-beta\.4\.3\.2\.[1-9][0-9]{0,5}-x86_64\.iso")


def on_local_drive(path):
    if sys.platform != "win32":
        return True
    if not re.fullmatch(r"[a-zA-Z]:\\", path.anchor):
        return False
    get_type = ctypes.WinDLL("kernel32", use_last_error=True).GetDriveTypeW
    get_type.argtypes = [ctypes.c_wchar_p]
    get_type.restype = ctypes.c_uint
    return get_type(path.anchor) in (2, 3, 5, 6)  # removable, fixed, optical, RAM disk


@dataclass(frozen=True)
class LocalImage:
    name: str
    sha256: str
    size: int

    def __post_init__(self):
        if not ISO_NAME.fullmatch(self.name) or not core.SHA256.fullmatch(self.sha256) or self.size <= 0:
            raise ValueError("Invalid Local QA ISO identity")

    def check_path(self, selected):
        path = Path(selected).absolute()
        if path.name.casefold() != self.name.casefold():
            raise core.DLError("Имя файла не совпадает с указанным в мастере.", "The file name does not match the guide.")
        if not on_local_drive(path):
            raise core.DLError("Выбери ISO на локальном диске.", "Choose an ISO on a local drive.")
        path = path.resolve(strict=True)
        if not on_local_drive(path) or path.name.casefold() != self.name.casefold():
            raise core.DLError("Ссылка ведёт на другой файл. Выбери сам файл ISO.",
                               "The path points to a different file. Choose the ISO itself.")
        info = path.stat()
        if not stat.S_ISREG(info.st_mode) or info.st_size != self.size:
            raise core.DLError("Размер файла не совпадает с размером тестового ISO.",
                               "The file size does not match the test ISO.")
        return path


class LocalCheck:
    def __init__(self, identity, selected, report):
        self.identity = identity
        self.selected = selected
        self.report = report
        self.verified_sha256 = None
        self.stopped = False

    def stop(self):
        self.stopped = True

    def report_progress(self, done, total):
        if self.stopped:
            raise core.DLError("Проверка отменена.", "Verification was cancelled.")
        self.report("check", done, total, 0)
        if self.stopped:
            raise core.DLError("Проверка отменена.", "Verification was cancelled.")

    def run(self):
        path = self.identity.check_path(self.selected)
        self.report_progress(0, self.identity.size)
        if core.sha256_file(path, self.report_progress) != self.identity.sha256:
            raise core.DLError("SHA-256 не совпадает. Запись недоступна.",
                               "The SHA-256 does not match. USB writing is unavailable.")
        self.verified_sha256 = self.identity.sha256
        return str(path)


def usb_worker(identity, args):
    if sys.platform != "win32" or len(args) != 4:
        return 2
    iso, disk, claimed_hash, response = args
    if claimed_hash != identity.sha256:
        return 2
    try:
        # The existing USB worker rehashes the open image before making any changes to the drive.
        path = identity.check_path(iso)
    except (OSError, core.DLError):
        return 2
    from furros_dl_winusb import worker_main

    return worker_main(str(path), disk, identity.sha256, response)


def parse_cli(args):
    parser = argparse.ArgumentParser(description="FurrOS Downloader · Local QA", allow_abbrev=False)
    parser.add_argument("--lang", choices=["ru", "en", "pl", "es", "de"])
    return parser.parse_args(args)


def main(name, sha256, size):
    identity = LocalImage(name, sha256, size)
    import furros_dl_live as live
    live.DIRECT = sha256 == live.SHA and size == live.SIZE
    if sha256 == "18d579f3e7db4ed48059a69bad06b76c85a21483d8ec4fdfd6693248e514c824" and size == 4962385920:
        live.DIRECT = True
        live.SIZE, live.SHA, live.RAM_RESIZE = size, sha256, True
    if len(sys.argv) == 4 and sys.argv[1] in ("--prepare-live", *live.INLINE):
        if identity.sha256 != live.SHA or identity.size != live.SIZE:
            return 2
        return live.worker(sys.argv[2], sys.argv[3], action=sys.argv[1] if sys.argv[1] in live.INLINE else None)
    if sys.argv[1:2] == ["--usb-worker"]:
        return usb_worker(identity, sys.argv[2:])
    args = parse_cli(sys.argv[1:])
    from furros_dl_localqa_ui import run

    return run(identity, SimpleNamespace(lang=args.lang, preview=True, demo=False, repo="local-qa", tag=None))
