"""Windows USB discovery and verified raw writing, with an elevated worker only for disk access."""

import base64
from contextlib import ExitStack, contextmanager
import ctypes
from ctypes import wintypes
import errno
import hashlib
import json
import msvcrt
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

from furros_dl_core import CHUNK, DLError, SHA256, require_usb_sector


USB_QUERY = r"""
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$disks = @(Get-Disk | Where-Object { [string]$_.BusType -eq 'USB' })
$items = @(foreach ($disk in $disks) {
    $partitions = @()
    if ($disk.NumberOfPartitions -gt 0) {
        try {
            $partitions = @(Get-Partition -DiskNumber $disk.Number | ForEach-Object {
                [ordered]@{ number = $_.PartitionNumber; paths = @($_.AccessPaths | Where-Object { $_ }) }
            })
        } catch { continue }
    }
    [ordered]@{
        number = $disk.Number; model = $disk.FriendlyName; size = $disk.Size
        sector = $disk.LogicalSectorSize; identity = $disk.Path; serial = $disk.SerialNumber
        unique_id = $disk.UniqueId; bus = [string]$disk.BusType
        boot = $disk.IsBoot; system = $disk.IsSystem; offline = $disk.IsOffline; readonly = $disk.IsReadOnly
        partitions = $partitions
    }
})
ConvertTo-Json -InputObject $items -Depth 4 -Compress
"""

ELEVATE = r"""
try {
    $p = Start-Process -FilePath $env:FURROS_USB_EXECUTABLE -ArgumentList $env:FURROS_USB_ARGUMENTS -Verb RunAs -Wait -PassThru -ErrorAction Stop
    exit $p.ExitCode
} catch {
    if ($_.Exception.NativeErrorCode -eq 1223 -or $_.Exception.InnerException.NativeErrorCode -eq 1223) { exit 1223 }
    exit 1
}
"""

GENERIC_READ = 0x80000000
GENERIC_WRITE = 0x40000000
FILE_SHARE_READ = 1
FILE_SHARE_WRITE = 2
FSCTL_LOCK_VOLUME = 0x00090018
FSCTL_DISMOUNT_VOLUME = 0x00090020
IOCTL_STORAGE_GET_DEVICE_NUMBER = 0x002D1080
IOCTL_DISK_DELETE_DRIVE_LAYOUT = 0x0007C100
IOCTL_DISK_UPDATE_PROPERTIES = 0x00070140
FILE_FLAG_WRITE_THROUGH = 0x80000000
LAYOUT_RETRY_ERRORS = {1, 5, 87}  # ERROR_INVALID_FUNCTION, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER
ERROR_NO_SUCH_DEVICE = 433
USB_VERIFY_BLOCK = 64 * CHUNK

_kernel = ctypes.WinDLL("kernel32", use_last_error=True)
_kernel.CreateFileW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, wintypes.LPVOID,
                                 wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE]
_kernel.CreateFileW.restype = wintypes.HANDLE
_kernel.CloseHandle.argtypes = [wintypes.HANDLE]
_kernel.CloseHandle.restype = wintypes.BOOL
_kernel.WriteFile.argtypes = [wintypes.HANDLE, wintypes.LPCVOID, wintypes.DWORD, ctypes.POINTER(wintypes.DWORD),
                             wintypes.LPVOID]
_kernel.WriteFile.restype = wintypes.BOOL
_kernel.DeviceIoControl.argtypes = [wintypes.HANDLE, wintypes.DWORD, wintypes.LPVOID, wintypes.DWORD,
                                    wintypes.LPVOID, wintypes.DWORD, ctypes.POINTER(wintypes.DWORD), wintypes.LPVOID]
_kernel.DeviceIoControl.restype = wintypes.BOOL


def powershell(script):
    exe = Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32/WindowsPowerShell/v1.0/powershell.exe"
    return [str(exe), "-NoProfile", "-NonInteractive", "-Command", script]


def eligible(disk):
    return (disk.get("bus") == "USB" and all(disk.get(flag) is False for flag in ("boot", "system", "offline", "readonly"))
            and bool(disk.get("identity")) and bool(disk.get("unique_id") or disk.get("serial"))
            and isinstance(disk.get("number"), int) and disk["number"] >= 0
            and disk.get("sector") in (512, 4096) and isinstance(disk.get("size"), int) and disk["size"] > 0)


def list_usb_disks():
    try:
        result = subprocess.run(powershell(USB_QUERY), capture_output=True, encoding="utf-8", errors="replace",
                                check=True, timeout=15, creationflags=subprocess.CREATE_NO_WINDOW)
        disks = json.loads(result.stdout)
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        raise DLError("Windows не удалось получить список USB-дисков", "Windows could not list USB disks") from error
    for disk in disks:
        disk["path"] = f"Disk {disk['number']}"
        letters = sorted({path[:2] for partition in disk["partitions"] for path in partition["paths"]
                          if re.fullmatch(r"[A-Za-z]:\\", path)})
        if letters:
            disk["path"] += " · " + ", ".join(letters)
    return [disk for disk in disks if eligible(disk)]


class USBNotPresent(DLError):
    pass


def confirm_identity(selected):
    fields = ("number", "size", "sector", "identity", "unique_id", "serial")
    live = next((disk for disk in list_usb_disks() if disk["number"] == selected["number"]), None)
    if not live:
        raise USBNotPresent("Выбранная флешка пропала из доступных дисков Windows. Переподключи её и обнови список. Если она снова пропадает, попробуй другую флешку.",
                            "Windows no longer lists the selected USB drive. Reconnect it and refresh the list. If it disappears again, try another stick.")
    if any(live.get(field) != selected.get(field) for field in fields):
        raise DLError("Windows вернула другое устройство. Обнови список и заново выбери нужную флешку.",
                      "Windows returned a different device. Refresh the list and select the intended USB stick again.")
    return live


def volumes_for(disk):
    volumes = set()
    for partition in disk["partitions"]:
        paths = partition["paths"]
        guids = {path.rstrip("\\") for path in paths
                 if re.fullmatch(r"\\\\\?\\Volume\{[0-9A-Fa-f-]{36}\}\\", path, re.IGNORECASE)}
        letters = {r"\\.\%s" % path[:2] for path in paths if re.fullmatch(r"[A-Za-z]:\\", path)}
        if paths and not (guids or letters):
            raise DLError("Не удалось определить путь к разделу флешки", "Could not identify a USB volume path")
        if not paths:
            volumes.add(fr"\\?\GLOBALROOT\Device\Harddisk{disk['number']}\Partition{partition['number']}")
        volumes.update(guids or letters)
    return sorted(volumes)


def open_device(path, access, share, flags=0):
    handle = _kernel.CreateFileW(str(path), access, share, None, 3, flags, None)
    if handle == wintypes.HANDLE(-1).value:
        raise ctypes.WinError(ctypes.get_last_error())
    return handle


@contextmanager
def device_file(handle, write=False):
    try:
        fd = msvcrt.open_osfhandle(handle, os.O_BINARY | (os.O_RDWR if write else os.O_RDONLY))
    except OSError:
        _kernel.CloseHandle(handle)
        raise
    with os.fdopen(fd, "r+b" if write else "rb", buffering=0) as stream:
        yield stream


def control(handle, code, output=None):
    returned = wintypes.DWORD()
    if not _kernel.DeviceIoControl(handle, code, None, 0, ctypes.byref(output) if output is not None else None,
                                   ctypes.sizeof(output) if output is not None else 0, ctypes.byref(returned), None):
        raise ctypes.WinError(ctypes.get_last_error())


def check_device_number(handle, number):
    device = (wintypes.DWORD * 3)()
    control(handle, IOCTL_STORAGE_GET_DEVICE_NUMBER, device)
    if device[0] != 7 or device[1] != number:  # FILE_DEVICE_DISK
        raise DLError("Выбранный носитель изменился", "The selected USB device changed")


def stream_hash(source, size, stage, progress, blocks):
    digest, done = hashlib.sha256(), 0
    for offset in range(0, size, USB_VERIFY_BLOCK):
        block_digest = hashlib.sha256()
        end = min(offset + USB_VERIFY_BLOCK, size)
        while done < end:
            data = source.read(min(4 * CHUNK, end - done))
            if not data:
                raise OSError(f"Unexpected end of stream at byte {done}")
            digest.update(data)
            block_digest.update(data)
            done += len(data)
            progress(stage, done, size, 0)
        blocks.append(block_digest.digest())
    return digest.hexdigest()


class USBWriteError(OSError):
    """A failure while writing to the selected device."""


def write_device(target, block):
    count = wintypes.DWORD()
    view = memoryview(block)
    array = ctypes.c_char * len(view)
    buffer = array.from_buffer_copy(view) if view.readonly else array.from_buffer(view)
    if not _kernel.WriteFile(msvcrt.get_osfhandle(target.fileno()), buffer, len(block), ctypes.byref(count), None):
        raise ctypes.WinError(ctypes.get_last_error())
    return count.value


def write_all(target, block, offset, sector):
    pending = memoryview(block)
    while pending:
        try:
            written = write_device(target, pending)
            if not written or written > len(pending) or written % sector:
                raise OSError(f"USB returned {written} of {len(pending)} bytes")
        except OSError as error:
            raise USBWriteError(f"USB write at byte {offset}: {error}") from error
        pending = pending[written:]
        offset += written


def write_image(source, target, size, progress, sector):
    done = 0
    progress("write", 0, size, 0)

    # Publish the partition table only after its payload is in place.
    prefix_size = min(sector * 34, size)
    prefix = source.read(prefix_size)
    if len(prefix) != prefix_size:
        raise OSError("Unexpected end of ISO")
    target.seek(prefix_size)
    buffer = memoryview(bytearray(min(4 * CHUNK, size - prefix_size)))
    while done < size - prefix_size:
        written = source.readinto(buffer[:size - prefix_size - done])
        if not written:
            raise OSError("Unexpected end of ISO")
        write_all(target, buffer[:written], prefix_size + done, sector)
        done += written
        progress("write", done, size, 0)
    target.seek(0)
    write_all(target, prefix, 0, sector)
    os.fsync(target.fileno())
    progress("write", size, size, 0)


@contextmanager
def locked_usb(selected):
    disk = confirm_identity(selected)
    number = disk["number"]
    share = FILE_SHARE_READ | FILE_SHARE_WRITE
    with device_file(open_device(fr"\\.\PhysicalDrive{number}", GENERIC_READ | GENERIC_WRITE, share,
                                 FILE_FLAG_WRITE_THROUGH), write=True) as target, ExitStack() as locks:
        raw_handle = msvcrt.get_osfhandle(target.fileno())
        check_device_number(raw_handle, number)
        for volume in volumes_for(confirm_identity(selected)):
            handle = open_device(volume, GENERIC_READ | GENERIC_WRITE, share)
            locks.callback(_kernel.CloseHandle, handle)
            check_device_number(handle, number)
            for attempt in range(4):
                try:
                    control(handle, FSCTL_LOCK_VOLUME)
                    break
                except OSError as error:
                    if attempt == 3 or error.winerror not in (5, 32, 33):
                        raise DLError(f"Windows не смогла заблокировать раздел флешки. Закрой Проводник и программы, использующие её. Код Windows {error.winerror}.",
                                      f"Windows could not lock the USB volume. Close File Explorer and any apps using the drive. Windows error {error.winerror}.") from error
                    time.sleep(0.5)
            control(handle, FSCTL_DISMOUNT_VOLUME)

        def refresh():
            locks.close()
            control(raw_handle, IOCTL_DISK_UPDATE_PROPERTIES)

        def reset():
            confirm_identity(selected)
            check_device_number(raw_handle, number)
            control(raw_handle, IOCTL_DISK_DELETE_DRIVE_LAYOUT)
            try:
                refresh()
            except OSError as error:
                if error.winerror not in (ERROR_NO_SUCH_DEVICE, 1167):
                    raise

        yield target, reset, refresh


@contextmanager
def reopen_usb(selected):
    with ExitStack() as stack:
        for attempt in range(4):
            try:
                device = stack.enter_context(locked_usb(selected))
                break
            except (USBNotPresent, OSError) as error:
                if attempt == 3 or (isinstance(error, OSError)
                                    and getattr(error, "winerror", None) not in (2, 21, ERROR_NO_SUCH_DEVICE, 1167)):
                    raise
                time.sleep(0.5)
        yield device


def verify_usb(target, size, expected, blocks, progress):
    read_blocks = []
    target.seek(0)
    if stream_hash(target, size, "verify-usb", progress, read_blocks) == expected:
        return []
    offsets = [index * USB_VERIFY_BLOCK for index, (original, written) in enumerate(zip(blocks, read_blocks, strict=True))
               if original != written]
    if not offsets:
        raise DLError("Итоговый SHA-256 флешки не совпал с ISO.", "The final USB SHA-256 did not match the ISO.")
    return offsets


def repair_usb(source, target, size, offsets, progress, sector):
    done = 0
    total = sum(min(USB_VERIFY_BLOCK, size - offset) for offset in offsets)
    progress("repair-usb", done, total, 0)
    prefix = min(sector * 34, size) if 0 in offsets else 0
    buffer = memoryview(bytearray(min(4 * CHUNK, size)))
    for offset in offsets:
        end = min(offset + USB_VERIFY_BLOCK, size)
        pos = prefix if offset == 0 else offset
        source.seek(pos)
        target.seek(pos)
        while pos < end:
            read = source.readinto(buffer[:end - pos])
            if not read:
                raise OSError(f"Unexpected end of ISO at byte {pos}")
            write_all(target, buffer[:read], pos, sector)
            pos += read
            done += read
            progress("repair-usb", done, total, 0)
    if prefix:
        # Keep the partition table out of the way until every damaged payload block is repaired.
        source.seek(0)
        target.seek(0)
        data = source.read(prefix)
        if len(data) != prefix:
            raise OSError("Unexpected end of ISO")
        write_all(target, data, 0, sector)
        done += prefix
    os.fsync(target.fileno())
    progress("repair-usb", done, total, 0)


def refresh_verified_usb(refresh):
    try:
        refresh()
    except OSError:
        pass  # Windows rescans the already verified disk when it is reinserted.


def write_and_verify(source, selected, size, expected, progress, sector, blocks):
    for attempt, open_target in enumerate((locked_usb, reopen_usb)):
        with open_target(selected) as (target, reset_layout, refresh):
            try:
                write_image(source, target, size, progress, sector)
            except USBWriteError as error:
                if attempt:
                    raise
                cause = error.__cause__
                code = getattr(cause, "winerror", None)
                if code in (ERROR_NO_SUCH_DEVICE, 1167):
                    progress("reopen-usb", 0, size, 0)
                elif code in LAYOUT_RETRY_ERRORS or (code is None and cause.errno in (errno.EACCES, errno.EINVAL)):
                    progress("recover-usb", 0, size, 0)
                    reset_layout()
                else:
                    raise
            else:
                offsets = verify_usb(target, size, expected, blocks, progress)
                if not offsets:
                    refresh_verified_usb(refresh)
                    return
                break
        source.seek(0)

    progress("reopen-usb", 0, size, 0)
    with reopen_usb(selected) as (target, _, refresh):
        repair_usb(source, target, size, offsets, progress, sector)
        remaining = verify_usb(target, size, expected, blocks, progress)
        if remaining:
            raise DLError(f"Флешка вернула повреждённые данные даже после повторной записи. Блоков с ошибкой: {len(remaining)}. "
                          f"Первый блок начинается с байта {remaining[0]}. Попробуй другую флешку или другой USB-порт.",
                          f"The USB drive returned corrupted data after rewriting. Bad blocks: {len(remaining)}. "
                          f"The first starts at byte {remaining[0]}. Try another USB stick or another USB port.")
        refresh_verified_usb(refresh)


def elevated_write(iso, selected, expected, progress):
    if not ctypes.windll.shell32.IsUserAnAdmin():
        raise DLError("Для записи нужны права администратора", "Writing requires administrator rights")
    if not SHA256.fullmatch(expected):
        raise DLError("ISO не прошёл проверку", "The ISO has not been verified")
    disk = confirm_identity(selected)
    require_usb_sector(disk)
    image = Path(iso).resolve(strict=True)
    if not image.is_file():
        raise OSError("ISO path is not a regular file")
    # Keep the verified image open without write or delete sharing throughout the operation.
    with device_file(open_device(image, GENERIC_READ, FILE_SHARE_READ)) as source:
        size = os.fstat(source.fileno()).st_size
        if size > disk["size"]:
            raise DLError("ISO больше флешки. Выбери носитель большей ёмкости.", "The ISO is larger than this USB drive. Choose a larger drive.")
        if not size or size % disk["sector"]:
            raise DLError("Размер ISO не кратен размеру сектора флешки. Проверь образ или попробуй другой носитель.",
                          "The ISO size is not aligned to the USB sector size. Check the image or try a different drive.")
        blocks = []
        if stream_hash(source, size, "check", progress, blocks) != expected:
            raise DLError("Образ изменился после проверки", "The image changed after verification")
        source.seek(0)
        write_and_verify(source, selected, size, expected, progress, disk["sector"], blocks)


def usb_error(error, stage):
    cause = error.__cause__ if isinstance(error, USBWriteError) else error
    code = getattr(cause, "winerror", None)
    if code in (2, 21, ERROR_NO_SUCH_DEVICE, 1167):
        ru = "Windows потеряла доступ к флешке. Подключи её напрямую к другому USB-порту. Если повторится, попробуй другую флешку."
        en = "Windows lost access to the USB drive. Plug it directly into another USB port. If this repeats, try another stick."
    elif code == 19:
        ru, en = "Флешка защищена от записи. Проверь переключатель защиты или замени флешку.", "The USB drive is write-protected. Check its lock switch or replace the drive."
    elif code in (23, 27, 29, 30, 31, 1117):
        ru, en = "Флешка сообщила об ошибке чтения или записи. Переподключи её к другому порту. Если ошибка повторится, замени флешку.", "The USB drive reported a read or write error. Try another port. If it repeats, replace the drive."
    elif code in (121, 1460):
        ru, en = "Флешка слишком долго не отвечала Windows. Попробуй другой USB-порт. Если это повторится, замени флешку.", "The USB drive took too long to respond. Try another port. If it repeats, replace the drive."
    elif code in (5, 32, 33):
        ru, en = "Windows заблокировала доступ к устройству. Закрой программы, которые используют флешку, и повтори.", "Windows blocked access to the device. Close apps using the drive and retry."
    elif code in (1, 87):
        ru, en = "Windows отклонила команду записи. Переподключи флешку и повтори. При повторе попробуй другой носитель.", "Windows rejected a write request. Reconnect and retry. If it repeats, try another drive."
    elif stage == "check":
        ru, en = "Не удалось дочитать файл ISO. Проверь, что образ доступен на диске.", "Could not finish reading the ISO file. Check that the image is accessible."
    elif stage == "verify-usb":
        ru, en = "Не удалось дочитать данные с флешки. Попробуй другую флешку или другой USB-порт.", "Could not finish reading back the USB drive. Try another stick or another USB port."
    else:
        ru, en = "Не удалось закончить работу с флешкой. Переподключи её и повтори запись.", "Could not finish working with the USB drive. Reconnect it and try again."
    if code is not None:
        detail = f" [WinError {code}]"
        ru += detail
        en += detail
    if isinstance(error, USBWriteError):
        offset = str(error).partition(":")[0].removeprefix("USB write at byte ")
        ru += f" Смещение записи: {offset}."
        en += f" Write offset: {offset}."
    return ru, en


def worker_main(iso, encoded_disk, expected, response):
    status = Path(response)
    if status.name != "result.jsonl" or not status.parent.name.startswith("furros-usb-"):
        return 2
    with status.open("x", encoding="utf-8") as messages:
        stage = "prepare-usb"

        def send(record):
            messages.write(json.dumps(record, ensure_ascii=False) + "\n")
            messages.flush()

        def report(*args):
            nonlocal stage
            stage = args[0]
            send(["progress", *args])

        try:
            disk = json.loads(base64.urlsafe_b64decode(encoded_disk))
            elevated_write(iso, disk, expected, report)
            send(["done"])
            return 0
        except DLError as error:
            send(["error", error.ru, error.en])
        except OSError as error:
            send(["error", *usb_error(error, stage)])
        except (ValueError, KeyError):
            send(["error", "Не удалось прочитать параметры записи на USB.", "Could not read the USB write parameters."])
        return 1


def run_elevated_writer(iso, selected, progress, expected):
    require_usb_sector(selected)
    if not eligible(selected) or not SHA256.fullmatch(expected or ""):
        raise DLError("Выбери USB и проверь ISO перед записью", "Select a USB device and verify the ISO before writing")
    exe = sys.executable
    args = [] if getattr(sys, "frozen", False) else [str(Path(sys.argv[0]).resolve())]
    disk = base64.urlsafe_b64encode(json.dumps(selected).encode()).decode()
    with tempfile.TemporaryDirectory(prefix="furros-usb-") as temporary:
        response = Path(temporary) / "result.jsonl"
        args += ["--usb-worker", str(Path(iso).resolve()), disk, expected, str(response)]
        env = dict(os.environ, FURROS_USB_EXECUTABLE=exe, FURROS_USB_ARGUMENTS=subprocess.list2cmdline(args))
        # On PyInstaller one-file builds the new worker must unpack independently when elevation changes its context.
        env["PYINSTALLER_RESET_ENVIRONMENT"] = "1"
        with subprocess.Popen(powershell(ELEVATE), env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                              creationflags=subprocess.CREATE_NO_WINDOW) as child:
            position, result = 0, None
            last_progress, last_update, wait_seconds = None, 0.0, 0
            while True:
                code = child.poll()
                if response.is_file():
                    with response.open("rb") as records:
                        records.seek(position)
                        while (line := records.readline()).endswith(b"\n"):
                            position = records.tell()
                            kind, *data = json.loads(line)
                            if kind == "progress":
                                progress(*data)
                                last_progress, last_update, wait_seconds = data, time.monotonic(), 0
                            else:
                                result = (kind, data)
                if code is not None:
                    break
                elapsed = int(time.monotonic() - last_update)
                if (last_progress and last_progress[0] in ("write", "repair-usb", "verify-usb")
                        and elapsed >= 15 and elapsed != wait_seconds):
                    progress("wait-usb", last_progress[1], last_progress[2], elapsed)
                    wait_seconds = elapsed
                time.sleep(0.25)
        if result and result[0] == "error":
            raise DLError(*result[1])
        if code == 1223:
            raise DLError("Запрос прав администратора отменён. Нажми «Записать» снова и подтверди запрос Windows.",
                          "Administrator approval was cancelled. Click Write again and approve the Windows prompt.")
        if code or result != ("done", []):
            raise DLError("Запись на флешку не удалась", "Writing to the USB device failed")
