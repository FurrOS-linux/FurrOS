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

from furros_dl_core import CHUNK, DLError, SHA256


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
        raise USBNotPresent("Выбранная флешка недоступна", "The selected USB device is unavailable")
    if any(live.get(field) != selected.get(field) for field in fields):
        raise DLError("Выбранный носитель изменился", "The selected USB device changed")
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


def stream_hash(source, size, stage, progress):
    digest, done = hashlib.sha256(), 0
    while done < size:
        block = source.read(min(4 * CHUNK, size - done))
        if not block:
            raise OSError("Unexpected end of image or USB device")
        digest.update(block)
        done += len(block)
        progress(stage, done, size, 0)
    return digest.hexdigest()


class USBWriteError(OSError):
    """A failure while writing to the selected device."""


def write_device(target, block):
    count = wintypes.DWORD()
    buffer = (ctypes.c_char * len(block)).from_buffer_copy(block)
    if not _kernel.WriteFile(msvcrt.get_osfhandle(target.fileno()), buffer, len(block), ctypes.byref(count), None):
        raise ctypes.WinError(ctypes.get_last_error())
    return count.value


def write_image(source, target, size, progress, sector):
    done = 0
    progress("write", 0, size, 0)

    def write_block(block):
        nonlocal done
        pending = memoryview(block)
        while pending:
            try:
                written = write_device(target, pending)
                if not written or written > len(pending) or written % sector:
                    raise OSError(f"USB returned {written} of {len(pending)} bytes")
            except OSError as error:
                raise USBWriteError(f"USB write after {done} bytes: {error}") from error
            pending = pending[written:]
            done += written
        progress("write", done, size, 0)

    # Publish the partition table only after its payload is in place.
    prefix_size = min(sector * 34, size)
    prefix = source.read(prefix_size)
    if len(prefix) != prefix_size:
        raise OSError("Unexpected end of ISO")
    target.seek(prefix_size)
    while done < size - prefix_size:
        block = source.read(min(4 * CHUNK, size - prefix_size - done))
        if not block:
            raise OSError("Unexpected end of ISO")
        write_block(block)
    target.seek(0)
    write_block(prefix)
    os.fsync(target.fileno())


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
                        raise DLError(f"Не удалось заблокировать раздел флешки: {error}",
                                      f"Could not lock a USB volume: {error}") from error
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


def write_and_verify(source, selected, size, expected, progress, sector):
    for attempt, open_target in enumerate((locked_usb, reopen_usb)):
        with open_target(selected) as (target, reset_layout, refresh):
            try:
                write_image(source, target, size, progress, sector)
            except USBWriteError as error:
                if attempt:
                    raise
                cause = error.__cause__
                code = getattr(cause, "winerror", None)
                if code == ERROR_NO_SUCH_DEVICE:
                    progress("reopen-usb", 0, size, 0)
                elif code in LAYOUT_RETRY_ERRORS or (code is None and cause.errno in (errno.EACCES, errno.EINVAL)):
                    progress("recover-usb", 0, size, 0)
                    reset_layout()
                else:
                    raise
            else:
                target.seek(0)
                if stream_hash(target, size, "verify-usb", progress) != expected:
                    raise DLError("Проверка флешки не прошла: SHA-256 отличается от ISO",
                                  "USB verification failed: its SHA-256 differed from the ISO")
                try:
                    refresh()
                except OSError:
                    pass  # Windows rescans the already verified disk when it is reinserted.
                return
        source.seek(0)


def elevated_write(iso, selected, expected, progress):
    if not ctypes.windll.shell32.IsUserAnAdmin():
        raise DLError("Для записи нужны права администратора", "Writing requires administrator rights")
    if not SHA256.fullmatch(expected):
        raise DLError("ISO не прошёл проверку", "The ISO has not been verified")
    disk = confirm_identity(selected)
    image = Path(iso).resolve(strict=True)
    if not image.is_file():
        raise OSError("ISO path is not a regular file")
    # Keep the verified image open without write or delete sharing throughout the operation.
    with device_file(open_device(image, GENERIC_READ, FILE_SHARE_READ)) as source:
        size = os.fstat(source.fileno()).st_size
        if not size or size > disk["size"] or size % disk["sector"]:
            raise DLError("Размер образа не подходит для носителя", "The image does not fit the USB device")
        if stream_hash(source, size, "check", progress) != expected:
            raise DLError("Образ изменился после проверки", "The image changed after verification")
        source.seek(0)
        write_and_verify(source, selected, size, expected, progress, disk["sector"])


def worker_main(iso, encoded_disk, expected, response):
    status = Path(response)
    if status.name != "result.jsonl" or not status.parent.name.startswith("furros-usb-"):
        return 2
    with status.open("x", encoding="utf-8") as messages:
        def send(record):
            messages.write(json.dumps(record, ensure_ascii=False) + "\n")
            messages.flush()

        try:
            disk = json.loads(base64.urlsafe_b64decode(encoded_disk))
            elevated_write(iso, disk, expected, lambda *args: send(["progress", *args]))
            send(["done"])
            return 0
        except DLError as error:
            send(["error", error.ru, error.en])
        except (OSError, ValueError, KeyError) as error:
            send(["error", f"Запись на USB остановлена: {error}", f"USB write stopped: {error}"])
        return 1


def run_elevated_writer(iso, selected, progress, expected):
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
            seen, result = 0, None
            last_progress, last_update, waiting = None, 0.0, False
            while True:
                code = child.poll()
                if response.is_file():
                    records = response.read_bytes().split(b"\n")[:-1]
                    for line in records[seen:]:
                        kind, *data = json.loads(line)
                        if kind == "progress":
                            progress(*data)
                            last_progress, last_update, waiting = data, time.monotonic(), False
                        else:
                            result = (kind, data)
                    seen = len(records)
                if code is not None:
                    break
                if (last_progress and last_progress[0] in ("write", "verify-usb")
                        and not waiting and time.monotonic() - last_update >= 15):
                    progress("wait-usb", *last_progress[1:])
                    waiting = True
                time.sleep(0.25)
        if result and result[0] == "error":
            raise DLError(*result[1])
        if code == 1223:
            raise DLError("Запрос прав администратора отменён", "The administrator prompt was cancelled")
        if code or result != ("done", []):
            raise DLError("Запись на флешку не удалась", "Writing to the USB device failed")
