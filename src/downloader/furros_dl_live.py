"""Prepare the verified R4 Live image for UEFI's Boot from File option."""
import ctypes
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import uuid

import furros_dl_boot as boot
import furros_dl_nousb as checks

SIZE = 4_872_273_920
SHA = "f368d28c5e1f60fe0b70f5ef9cddc8400318be874c2905f7fa0e63fa4fbfda2f"
HEADER = Path(__file__).with_name("r4-live.header")
HEADER_SHA = "330b3d97d3778ca47df2daa719b5e5cac578fcde02f0726c65126a8d225a2222"
TEMPLATE_SHA = "25cf3a34971f7136c46e9a414e00c09d767350067d3c2d29bf5ea83c20171387"
MARKER = b"11111111-2222-3333-4444-555555555555"
DEST = Path("C:/FurrOS")
TARGET = r"""
$ErrorActionPreference = 'Stop'
$c = Get-Partition -DriveLetter C
$esp = @(Get-Partition -DiskNumber $c.DiskNumber | Where-Object { $_.IsSystem })
if ($esp.Count -ne 1 -or ([string]$esp[0].GptType).Trim('{}') -ne 'c12a7328-f81f-11d2-ba4b-00a0c93ec93b') {throw 'ESP'}
$v = @(Get-Volume -Partition $esp[0])
if ($v.Count -ne 1 -or $v[0].FileSystem -ne 'FAT32') {throw 'Volume'}
@{ guid=[string]$c.Guid; volume=[string]$v[0].Path } | ConvertTo-Json -Compress
"""


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def available(size):
    try:
        return (size == SIZE and getattr(sys, "frozen", False) and HEADER.stat().st_size == 135168
                and digest(HEADER) == HEADER_SHA and not os.path.lexists(DEST))
    except OSError:
        return False


def supported(size):
    try:
        if not available(size) or not checks.probe(size).compatible:
            return False
        _, efi = target()
        return not os.path.lexists(efi)
    except (OSError, KeyError, TypeError, ValueError, subprocess.SubprocessError):
        return False


def live_efi(image, partuuid):
    guid = str(uuid.UUID(partuuid)).encode("ascii")
    header = HEADER.read_bytes()
    if hashlib.sha256(header).hexdigest() != HEADER_SHA or header.count(MARKER) != 2:
        raise ValueError("Unexpected EFI header")
    data = bytearray(header)
    with image.open("rb") as src:
        # Contiguous kernel and initramfs extents of the exact R4 Offline ISO.
        for offset, length in ((87943168, 17469952), (296960, 87644320)):
            src.seek(offset)
            data.extend(src.read(length))
            data.extend(bytes(-length % 512))
    if hashlib.sha256(data).hexdigest() != TEMPLATE_SHA:
        raise ValueError("Unexpected Live EFI image")
    data[:len(header)] = header.replace(MARKER, guid)
    return data


def target():
    reply = subprocess.run(boot.powershell(boot.system_directory(), TARGET), capture_output=True,
                           check=True, timeout=20, creationflags=subprocess.CREATE_NO_WINDOW)
    result = json.loads(reply.stdout)
    volume = result["volume"]
    if not re.fullmatch(r"\\\\\?\\Volume\{[0-9a-fA-F-]{36}\}\\", volume):
        raise ValueError("Invalid system volume")
    return str(uuid.UUID(result["guid"])), Path(volume) / "EFI" / "FurrOS-Live"


def stage(source, destination, efi, guid):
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
            remaining = SIZE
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
        if digest(image) != SHA:
            raise ValueError("Staged ISO verification failed")
        data = live_efi(image, guid)
        with loader.open("xb") as dst:
            created.append(loader)
            dst.write(data)
            dst.flush()
            os.fsync(dst.fileno())
        if digest(loader) != hashlib.sha256(data).hexdigest():
            raise ValueError("EFI readback mismatch")
    except Exception:
        for path in reversed(created):
            try:
                if path in (destination, efi):
                    path.rmdir()
                else:
                    path.unlink()
            except OSError:
                pass
        raise


def worker(path, lang):
    if sys.platform != "win32" or not getattr(sys, "frozen", False) or not checks.administrator_token():
        return 1
    try:
        source = Path(path)
        if not re.fullmatch(r"[a-zA-Z]:\\", source.anchor) or source.suffix.lower() != ".iso":
            return 1
        source = source.resolve(strict=True)
        if (not re.fullmatch(r"[a-zA-Z]:\\", source.anchor)
                or ctypes.windll.kernel32.GetDriveTypeW(ctypes.c_wchar_p(source.anchor)) != 3 or source.stat().st_size != SIZE):
            return 1
        if not available(SIZE) or not checks.probe(SIZE).compatible:
            return 2
        guid, efi = target()
        if os.path.lexists(efi) or digest(source) != SHA:
            return 2
        message = ("Подготовить установку рядом с Windows? Будут созданы C:\\FurrOS\\live.iso и "
                   "\\EFI\\FurrOS-Live\\live.efi. Разметка и порядок загрузки останутся прежними."
                   if lang == "ru" else "Prepare installation alongside Windows? Create C:\\FurrOS\\live.iso "
                   "and \\EFI\\FurrOS-Live\\live.efi without changing partitions or boot order.")
        if ctypes.windll.user32.MessageBoxW(None, message, "FurrOS", 0x104 | 0x20 | 0x10000) != 6:
            return 1223
        if not available(SIZE) or not checks.probe(SIZE).compatible or target() != (guid, efi):
            return 2
        stage(source, DEST, efi, guid)
        return 0
    except (OSError, KeyError, TypeError, ValueError, subprocess.SubprocessError):
        return 1


def launch(path, lang):
    if sys.platform != "win32" or not getattr(sys, "frozen", False):
        return 1
    from furros_dl_winusb import ELEVATE
    args = subprocess.list2cmdline(["--prepare-live", str(path), lang])
    env = dict(os.environ, FURROS_USB_EXECUTABLE=sys.executable, FURROS_USB_ARGUMENTS=args,
               PYINSTALLER_RESET_ENVIRONMENT="1")
    try:
        return subprocess.run(boot.powershell(boot.system_directory(), ELEVATE), env=env,
                              creationflags=subprocess.CREATE_NO_WINDOW).returncode
    except OSError:
        return 1
