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
import furros_dl_space as layout
import furros_dl_nousb as checks

SIZE = 4_872_273_920
SHA = "1e3bd77fd345457c8b7f79c2e9749955d729c17520a91221602dc15eca7c6f06"
LITE_SIZE = 2_338_062_336
LITE_SHA = "cde9e6b6b46e1d10cde4114e6cd2432981940ffa8183ffa82269df5920a1d42e"
HEADER = Path(__file__).with_name("r4-live.efi")
HEADER_SHA = "d9ff7b709a21629022195f8d79ad01dcfc1317bf7f524d4c2c499d65b9b38662"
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
        return (size in (SIZE, LITE_SIZE) and getattr(sys, "frozen", False) and HEADER.stat().st_size == 724992
                and digest(HEADER) == HEADER_SHA and not os.path.lexists(DEST))
    except OSError:
        return False


def supported(size):
    try:
        if not available(size) or not layout.allowed(checks.probe(size), preview=True):
            return False
        if not checks.administrator_token():
            return True
        _, efi = target()
        return not os.path.lexists(efi)
    except (OSError, KeyError, TypeError, ValueError, subprocess.SubprocessError):
        return False


def live_efi(image, partuuid):
    guid = str(uuid.UUID(partuuid)).encode("ascii")
    header = HEADER.read_bytes()
    if hashlib.sha256(header).hexdigest() != HEADER_SHA or header.count(MARKER) != 1:
        raise ValueError("Unexpected EFI template")
    return header.replace(MARKER, guid)


def target():
    reply = subprocess.run(boot.powershell(boot.system_directory(), TARGET), capture_output=True,
                           check=True, timeout=20, creationflags=subprocess.CREATE_NO_WINDOW)
    result = json.loads(reply.stdout)
    volume = result["volume"]
    if not re.fullmatch(r"\\\\\?\\Volume\{[0-9a-fA-F-]{36}\}\\", volume):
        raise ValueError("Invalid system volume")
    return str(uuid.UUID(result["guid"])), Path(volume) / "EFI" / "FurrOS-Live"


def stage(source, destination, efi, guid, finalize=None, expected_size=None):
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
            if remaining not in (SIZE, LITE_SIZE) or expected_size not in (None, remaining):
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
        if digest(image) != (SHA if image.stat().st_size == SIZE else LITE_SHA):
            raise ValueError("Staged ISO verification failed")
        data = live_efi(image, guid)
        with loader.open("xb") as dst:
            created.append(loader)
            dst.write(data)
            dst.flush()
            os.fsync(dst.fileno())
        if digest(loader) != hashlib.sha256(data).hexdigest():
            raise ValueError("EFI readback mismatch")
        if finalize is not None:
            finalize()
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
                or ctypes.windll.kernel32.GetDriveTypeW(ctypes.c_wchar_p(source.anchor)) != 3):
            return 1
        size = source.stat().st_size
        if not available(size) or not layout.allowed(checks.probe(size)):
            return 2
        guid, efi = target()
        plan = layout.inspect()
        if os.path.lexists(efi) or str(uuid.UUID(plan.guid)) != guid:
            return 2
        amount = layout.choose(plan, size, lang)
        if amount is None:
            return 1223
        plan.validate(amount, size)
        if digest(source) != (SHA if size == SIZE else LITE_SHA):
            return 2
        if not available(size) or not layout.allowed(checks.probe(size)) or target() != (guid, efi):
            return 2

        def finish():
            if target() != (guid, efi) or not layout.allowed(checks.probe(size)):
                raise ValueError("Windows state changed")
            layout.apply(plan, amount)

        stage(source, DEST, efi, guid, finish, size)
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
