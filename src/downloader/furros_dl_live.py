"""Prepare a verified FurrOS Live image for UEFI's Boot from File option."""
import ctypes
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import uuid

import furros_dl_boot as boot
import furros_dl_space as layout
import furros_dl_nousb as checks
import furros_dl_once as once

SIZE = 4_865_916_928
SHA = "e317c3ecc1117bbcdd4782b70897b13bded7d6b46936ce5e3659ed2c877751bc"
LITE_SIZE = 2_445_475_840
LITE_SHA = "7ed94e02d4dedc3606e3ae39fe07ef763f790ec19bd9d2f835081ff107455fac"
# Previous R4 files may be replaced after verification, never booted as R4b.
PREVIOUS_R4 = {
    4_872_273_920: "1e3bd77fd345457c8b7f79c2e9749955d729c17520a91221602dc15eca7c6f06",
    2_338_062_336: "cde9e6b6b46e1d10cde4114e6cd2432981940ffa8183ffa82269df5920a1d42e",
}
HEADER = Path(__file__).with_name("r4-live.efi")
HEADER_SHA = "d9ff7b709a21629022195f8d79ad01dcfc1317bf7f524d4c2c499d65b9b38662"
MARKER = b"11111111-2222-3333-4444-555555555555"
DEST = Path("C:/FurrOS")
DIRECT = False
RAM_RESIZE = False  # Enabled only by the matching, hash-pinned local build.
TARGET = r"""
$ErrorActionPreference = 'Stop'
$c = Get-Partition -DriveLetter C
$esp = @(Get-Partition -DiskNumber $c.DiskNumber | Where-Object { $_.IsSystem })
if ($esp.Count -ne 1 -or ([string]$esp[0].GptType).Trim('{}') -ne 'c12a7328-f81f-11d2-ba4b-00a0c93ec93b') {throw 'ESP'}
$v = @(Get-Volume -Partition $esp[0])
if ($v.Count -ne 1 -or $v[0].FileSystem -ne 'FAT32') {throw 'Volume'}
@{ guid=[string]$c.Guid; volume=[string]$v[0].Path; esp=[string]$esp[0].Guid
   number=$esp[0].PartitionNumber; offset=$esp[0].Offset; size=$esp[0].Size
   unit=(Get-Disk -Number $c.DiskNumber).LogicalSectorSize } | ConvertTo-Json -Compress
"""


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


# Only compiled entries populate this map, never downloaded metadata.
PINS = {}
COMBINED = False
TEMPLATES = {
    "arch": "583a39fbeb8f787ec4f693b7f34740770e98e307fb3c37b432b356742c5d692e",
    "ubuntu": "9486c819957ad7439410589731bfcd53e2abbbebe7179bcc7fc7aa256a1a0ee2",
}


def pinned(size):
    if size in PINS:
        return PINS[size][0]
    return {SIZE: SHA, LITE_SIZE: LITE_SHA}.get(size) if COMBINED or not PINS else None


def recognized(sha):
    return ((COMBINED or not PINS) and sha in (SHA, LITE_SHA)) or any(sha == item[0] for item in PINS.values())


def desktop_loader(size, guid):
    if size not in PINS and pinned(size):
        return live_efi(None, guid, desktop=True)
    base = PINS[size][1]
    header = Path(__file__).with_name(base + ".efi").read_bytes()
    if hashlib.sha256(header).hexdigest() != TEMPLATES[base] or header.count(MARKER) != 1:
        raise ValueError("Invalid Live template")
    if base == "arch":
        key = b"furros_keep_windows=$fid"
        if header.count(b"copytoram=y " + key) != 1:
            raise ValueError("Invalid Arch desktop template")
        header = header.replace(key, b" " * len(key))
    return header.replace(MARKER, str(uuid.UUID(guid)).encode("ascii"))


def available(size):
    try:
        if size in PINS:
            return (getattr(sys, "frozen", False)
                    and bool(desktop_loader(size, MARKER.decode()))
                    and (not os.path.lexists(DEST) or (DIRECT and candidate(DEST))))
        return (bool(pinned(size)) and getattr(sys, "frozen", False) and HEADER.stat().st_size == 724992
                and digest(HEADER) == HEADER_SHA and (not os.path.lexists(DEST) or (DIRECT and candidate(DEST))))
    except OSError:
        return False


def supported(size):
    try:
        if not available(size) or not layout.allowed(checks.probe(size), preview=True):
            return False
        if not checks.administrator_token():
            return True
        _, efi = target()
        return not os.path.lexists(efi) or (DIRECT and candidate(DEST))
    except (OSError, KeyError, TypeError, ValueError, subprocess.SubprocessError):
        return False


def live_efi(image, partuuid, resize=0, *, legacy=False, desktop=False):
    guid = str(uuid.UUID(partuuid)).encode("ascii")
    header = HEADER.read_bytes()
    if hashlib.sha256(header).hexdigest() != HEADER_SHA or header.count(MARKER) != 1:
        raise ValueError("Unexpected EFI template")
    if desktop:
        key = b"furros_keep_windows=$fid"
        if resize or legacy or header.count(key) != 1 or header.count(b"copytoram=y " + key) != 1:
            raise ValueError("Invalid desktop boot configuration")
        header = header.replace(key, b" " * len(key))
    elif resize or ((DIRECT or RAM_RESIZE) and not legacy):
        if (resize and not RAM_RESIZE and not legacy) or type(resize) is not int or (resize != 0 and not 24 <= resize <= 9999999):
            raise ValueError("Invalid Live resize request")
        key = b"furros_keep_windows=$fid"
        tail = b"exit\n" + b" " * 54
        if header.count(key) != 1 or header.count(tail) != 1:
            raise ValueError("Unknown boot configuration")
        arg = f" furros_resize_gib={resize}".encode("ascii") if resize else b""
        if not legacy:
            arg += b" furros.live=safe"
        header = header.replace(tail, tail[:-len(arg)]).replace(key, key + arg)
    return header.replace(MARKER, guid)


def target(details=False):
    reply = subprocess.run(boot.powershell(boot.system_directory(), TARGET), capture_output=True,
                           check=True, timeout=20, creationflags=subprocess.CREATE_NO_WINDOW)
    result = json.loads(reply.stdout)
    volume = result["volume"]
    if not re.fullmatch(r"\\\\\?\\Volume\{[0-9a-fA-F-]{36}\}\\", volume):
        raise ValueError("Invalid system volume")
    if details:
        return result
    return str(uuid.UUID(result["guid"])), Path(volume) / "EFI" / "FurrOS-Live"


class RecoveryIncomplete(RuntimeError):
    """Files from the previous or interrupted preparation still need attention."""


RECOVERY_INCOMPLETE = 413


def stage(source, destination, efi, guid, finalize=None, expected_size=None, resize=0, *, desktop=False):
    """Exclusive creation only. Roll back our own files on failure."""
    image = destination / "live.iso"
    loader = efi / "live.efi"
    created = []
    try:
        for directory in (destination, efi):
            directory.mkdir()
            created.append(directory)
        with source.open("rb") as src, image.open("xb") as dst:
            created.append(image)
            remaining = source.stat().st_size
            if not pinned(remaining) or expected_size not in (None, remaining):
                raise ValueError("Unexpected image size")
            while remaining:
                chunk = src.read(min(4 * 1024**2, remaining))
                if not chunk:
                    raise ValueError("Incomplete ISO")
                dst.write(chunk)
                remaining -= len(chunk)
            if src.read(1):
                raise ValueError("Invalid ISO length")
            dst.flush()
            os.fsync(dst.fileno())
        if digest(image) != pinned(image.stat().st_size):
            raise ValueError("Staged ISO verification failed")
        if desktop:
            data = desktop_loader(image.stat().st_size, guid)
        else:
            data = live_efi(image, guid, resize) if resize else live_efi(image, guid)
        with loader.open("xb") as dst:
            created.append(loader)
            dst.write(data)
            dst.flush()
            os.fsync(dst.fileno())
        if digest(loader) != hashlib.sha256(data).hexdigest():
            raise ValueError("EFI readback mismatch")
        if finalize is not None:
            finalize()
    except Exception as error:
        incomplete = False
        for path in reversed(created):
            try:
                if path in (destination, efi):
                    path.rmdir()
                else:
                    path.unlink()
            except FileNotFoundError:
                continue
            except OSError:
                incomplete = True
        if incomplete:
            raise RecoveryIncomplete("Could not remove all staging files") from error
        raise


def single(folder, name):
    file = folder / name
    if (folder.lstat().st_file_attributes & 1024 or not folder.is_dir()
            or list(folder.iterdir()) != [file] or file.lstat().st_file_attributes & 1024
            or not file.is_file() or file.stat().st_nlink != 1):
        raise ValueError("Unexpected staging files")
    return file


def candidate(folder):
    try:
        size = single(folder, "live.iso").stat().st_size
        return bool(pinned(size)) or ((COMBINED or not PINS) and (size == 4962385920 or size in PREVIOUS_R4))
    except (OSError, ValueError):
        return False


def verify_pair(folder, efi, guid, *, current=False):
    image = single(folder, "live.iso")
    loader = single(efi, "live.efi")
    size = image.stat().st_size
    if size in PINS:
        if current:
            raise ValueError("Unknown desktop image")
        expected = desktop_loader(size, guid)
        if loader.stat().st_size != len(expected) or loader.read_bytes() != expected or digest(image) != pinned(size):
            raise ValueError("Unknown Live files")
        return pinned(size)
    if PINS and not COMBINED:
        raise ValueError("Unknown desktop image")
    if loader.stat().st_size != HEADER.stat().st_size:
        raise ValueError("Unknown EFI")
    data = loader.read_bytes()
    arg = re.search(rb" furros_resize_gib=([0-9]{2,7})", data)
    amount = int(arg[1]) if arg else 0
    sha = digest(image)
    if size in PREVIOUS_R4:
        if current or sha != PREVIOUS_R4[size] or data not in (
                live_efi(None, guid, desktop=True), live_efi(None, guid, legacy=True)):
            raise ValueError("Unverified previous R4 files")
        return sha
    legacy = sha == "eedd8dee9a66aa452de1f0fce8129d80dd1a540f8cdf2910e9c05753cdf9894e"
    if current and (sha != SHA or amount):
        raise ValueError("Stale staged image")
    if sha in (SHA, LITE_SHA) and not current and data == live_efi(None, guid, desktop=True):
        return sha
    if (not legacy and sha != SHA) or data != live_efi(None, guid, amount, legacy=legacy):
        raise ValueError("Unknown Live files")
    return sha


@contextmanager
def previous(efi, guid, lang, *, confirmed=False):
    if not DIRECT or not os.path.lexists(DEST):
        yield
        return
    verify_pair(DEST, efi, guid)
    if not confirmed and not ask(lang, "Заменить проверенную копию C:\\FurrOS\\live.iso и её загрузчик FurrOS-Live?",
               "Replace the verified C:\\FurrOS\\live.iso and its FurrOS-Live loader?"):
        raise InterruptedError()
    moved = []
    try:
        for folder in (DEST, efi):
            backup = folder.with_name(folder.name + ".previous-" + uuid.uuid4().hex)
            folder.rename(backup)
            moved.append((folder, backup))
        yield
    except Exception as error:
        incomplete = False
        for folder, backup in reversed(moved):
            try:
                if os.path.lexists(folder):
                    incomplete = True
                else:
                    backup.rename(folder)
            except OSError:
                incomplete = True
        if incomplete:
            raise RecoveryIncomplete("Previous boot files could not be fully restored") from error
        raise
    for (_, backup), name in zip(moved, ("live.iso", "live.efi")):
        try:
            single(backup, name).unlink()
            backup.rmdir()
        except (OSError, ValueError):
            pass


def ask(lang, ru, en):
    return ctypes.windll.user32.MessageBoxW(None, ru if lang == "ru" else en, "FurrOS", 0x10124) == 6


def direct(guid, efi, size=None):
    info = target(details=True)
    if (str(uuid.UUID(info["guid"])) != guid or Path(info["volume"]) / "EFI" / "FurrOS-Live" != efi
            or boot.secure_boot_enabled() is not False or not layout.allowed(checks.probe(size if size is not None else SIZE))):
        raise ValueError("Boot preconditions changed")
    once.restart(once.Firmware(), once.option(info), lambda: subprocess.run(
        [str(boot.system_directory() / "shutdown.exe"), "/r", "/t", "0"],
        creationflags=subprocess.CREATE_NO_WINDOW, check=True))


INLINE = ("--stage-live", "--restart-live")


def desktop_boot(source, size, guid, efi, lang, action):
    """Boot the normal desktop from RAM. Never request a Windows resize."""
    if not pinned(size) or action not in INLINE:
        return 2
    if action == "--restart-live":
        if not DIRECT or single(efi, "live.efi").read_bytes() != desktop_loader(size, guid):
            return 2
        if digest(single(DEST, "live.iso")) != pinned(size) or target() != (guid, efi):
            return 2
        try:
            direct(guid, efi, size)
            return 411
        except once.RecoveryIncomplete:
            return RECOVERY_INCOMPLETE
        except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError):
            return 412

    def finish():
        if target() != (guid, efi) or not layout.allowed(checks.probe(size)):
            raise ValueError("Windows state changed")

    if os.path.lexists(DEST):
        staged_sha = verify_pair(DEST, efi, guid)
        if single(DEST, "live.iso").stat().st_size == size and not RAM_RESIZE:
            # Reuse only the selected edition. Check its pinned digest independently of legacy QA.
            if staged_sha != pinned(size):
                raise ValueError("Unexpected staged ISO")
            loader = single(efi, "live.efi")
            data = desktop_loader(size, guid)
            finish()
            if loader.read_bytes() != data:
                tmp = loader.with_name(uuid.uuid4().hex + ".tmp")
                with tmp.open("xb") as stream:
                    try:
                        stream.write(data)
                        stream.flush()
                        os.fsync(stream.fileno())
                    except OSError:
                        stream.close()
                        tmp.unlink()
                        raise
                try:
                    if tmp.read_bytes() != data:
                        raise ValueError("EFI verification failed")
                    os.replace(tmp, loader)
                finally:
                    tmp.unlink(missing_ok=True)
            if loader.read_bytes() != data:
                raise ValueError("EFI readback mismatch")
            return 410
    if digest(source) != pinned(size):
        return 2
    with previous(efi, guid, lang, confirmed=True):
        stage(source, DEST, efi, guid, finish, size, desktop=True)
    return 410


def read_space():
    try:
        return layout.inspect()
    except (OSError, KeyError, TypeError, ValueError, subprocess.SubprocessError):
        return None


def worker(path, lang, *, resume=False, cancel=False, action=None):
    if sys.platform != "win32" or not getattr(sys, "frozen", False) or not checks.administrator_token():
        return 1
    try:
        if action and (action not in INLINE or resume or cancel):
            return 2
        import furros_dl_paging as paging
        saved = paging.pending()
        if resume:
            if cancel and saved:
                return paging.cancel_request(saved)
            if not saved or paging.settings() != saved["original"] or saved["boot"] == paging.probe()["boot"]:
                return 2
            paging.forget()
            path, lang = saved["source"], saved["lang"]
        elif saved:
            return 2
        source = Path(path)
        if not re.fullmatch(r"[a-zA-Z]:\\", source.anchor) or source.suffix.lower() != ".iso":
            return 1
        source = source.resolve(strict=True)
        if (not re.fullmatch(r"[a-zA-Z]:\\", source.anchor)
                or ctypes.windll.kernel32.GetDriveTypeW(ctypes.c_wchar_p(source.anchor)) != 3):
            return 1
        size = source.stat().st_size
        if not available(size) or not layout.allowed(checks.probe(size)):
            return 2
        guid, efi = target()
        if action:
            return desktop_boot(source, size, guid, efi, lang, action)
        if PINS:
            return 2
        plan = layout.inspect()
        if (os.path.lexists(efi) and not DIRECT) or str(uuid.UUID(plan.guid)) != guid:
            return 2
        requested, reserve = None, 0
        if resume:
            requested, reserve = paging.resume_check(saved, plan, size, paging.probe(), paging.settings())
        offline = RAM_RESIZE and size == SIZE and not resume and plan.gap < 20 * layout.GIB
        launch_only = False
        if DIRECT and not RAM_RESIZE and not resume:
            limit = plan.limit(size)
            message = (f"Сейчас Windows разрешает освободить до {limit} ГиБ.\n\nДа — просто запустить установщик без сжатия. Для установки понадобится заранее выделенное место.\nНет — выбрать место или сжать C: в Windows.\nОтмена — выйти."
                       if lang == "ru" else
                       f"Windows shrink limit is {limit} GiB.\n\nYes — boot only. Installation requires unallocated space.\nNo — select space or shrink C: in Windows.\nCancel — exit.")
            decision = ctypes.windll.user32.MessageBoxW(None, message, "FurrOS", 0x10223)
            if decision not in (6, 7):
                return 1223
            launch_only = decision == 6
        amount = 0 if launch_only else layout.choose(
            plan, size + reserve, lang, requested, can_retry=not resume and not DIRECT, offline=offline)
        if amount is None:
            return 1223
        retry = not resume and not offline and amount > plan.limit(size)
        if offline:
            if not 24 <= amount <= plan.request_limit(size):
                return 2
        elif not retry and not launch_only:
            plan.validate(amount, size + reserve)
        if digest(source) != pinned(size):
            return 2
        if not available(size) or not layout.allowed(checks.probe(size)) or target() != (guid, efi):
            return 2

        if retry:
            return paging.start(plan, source, size, amount, lang)

        def finish():
            if target() != (guid, efi) or not layout.allowed(checks.probe(size)):
                raise ValueError("Windows state changed")
            if resume and paging.settings() != saved["original"]:
                raise ValueError("Paging settings changed")
            if offline:
                current = layout.inspect()
                if current.identity() != plan.identity() or amount > current.request_limit(0):
                    raise ValueError("Check Windows space again")
            elif not launch_only:
                layout.apply(plan, amount, reserve)

        try:
            with previous(efi, guid, lang):
                stage(source, DEST, efi, guid, finish, size, amount if offline else 0)
        except InterruptedError:
            return 1223
        if DIRECT:
            if not ask(lang, "Файлы готовы. Сохрани работу. Добавить запись FurrOS в UEFI и перезагрузиться в установщик один раз сейчас? Постоянный порядок загрузки останется прежним.",
                       "Files ready. Save your work. Add the FurrOS firmware entry and restart into the installer once now? Boot order will stay unchanged."):
                return 410
            try:
                verify_pair(DEST, efi, guid)
                direct(guid, efi)
                return 411
            except once.RecoveryIncomplete:
                return RECOVERY_INCOMPLETE
            except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError):
                return 412
        if resume and paging.settings() != saved["original"]:
            return 2
        return 0
    except RecoveryIncomplete:
        return RECOVERY_INCOMPLETE
    except (OSError, KeyError, TypeError, ValueError, subprocess.SubprocessError):
        return 1


def launch(path, lang, *, resume=False, cancel=False, action=None):
    if sys.platform != "win32" or not getattr(sys, "frozen", False):
        return 1
    from furros_dl_winusb import ELEVATE
    args = subprocess.list2cmdline([action or "--prepare-live", str(path), lang])
    if resume:
        args = "--cancel-paging" if cancel else "--finish-paging"
    env = dict(os.environ, FURROS_USB_EXECUTABLE=sys.executable, FURROS_USB_ARGUMENTS=args,
               PYINSTALLER_RESET_ENVIRONMENT="1")
    try:
        return subprocess.run(boot.powershell(boot.system_directory(), ELEVATE), env=env,
                              creationflags=subprocess.CREATE_NO_WINDOW).returncode
    except OSError:
        return 1
