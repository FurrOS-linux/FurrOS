"""Read the current Windows boot mode and request explicit Windows power actions."""

import ctypes
from dataclasses import dataclass
import json
from pathlib import Path
import subprocess
import sys
import unicodedata


SYSTEM_QUERY = r"""
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$pc = Get-CimInstance -ClassName Win32_ComputerSystem -Property Manufacturer, Model, SystemFamily -OperationTimeoutSec 3
$board = $null
try {
    $board = Get-CimInstance -ClassName Win32_BaseBoard -Property Manufacturer, Product -OperationTimeoutSec 3 |
        Select-Object -First 1
} catch {}
[ordered]@{
    manufacturer = $pc.Manufacturer
    model = $pc.Model
    family = $pc.SystemFamily
    board_maker = $board.Manufacturer
    board_model = $board.Product
} | ConvertTo-Json -Compress
"""

# The only privileged request is to run the Windows shutdown executable with these fixed arguments.
ACTIONS = {"firmware": ("/r", "/fw"), "startup": ("/r", "/o"), "shutdown": ("/s",)}
ELEVATE = r"""
try {
    $p = Start-Process -FilePath $exe -ArgumentList $options -Verb RunAs -Wait -PassThru -ErrorAction Stop
    exit $p.ExitCode
} catch {
    $errorNumber = $_.Exception.NativeErrorCode
    if (!$errorNumber) { $errorNumber = $_.Exception.InnerException.NativeErrorCode }
    if ($errorNumber) { exit $errorNumber }
    exit 1
}
"""
PROBE_TIMEOUT = 8


@dataclass(frozen=True)
class Computer:
    manufacturer: str = ""
    model: str = ""
    family: str = "generic"
    mode: str = "unknown"
    secure_boot: bool | None = None


def clean_oem(value):
    if not isinstance(value, str):
        return ""
    # No control or bidirectional formatting characters in firmware-supplied descriptions.
    value = " ".join("".join(c for c in value if not unicodedata.category(c).startswith("C")).split())[:96]
    if value.casefold() in {"", "none", "n/a", "not applicable", "to be filled by o.e.m.", "default string",
                            "system manufacturer", "system product name", "system version", "oem", "standard"}:
        return ""
    return value


def computer_from_oem(data, mode, secure_boot):
    manufacturer, model, board_maker, board_model = (
        clean_oem(data.get(key)) for key in ("manufacturer", "model", "board_maker", "board_model")
    )
    if not manufacturer and board_maker:
        manufacturer, model = board_maker, board_model
    maker = manufacturer.casefold()
    family = "generic"
    if maker.startswith(("dell", "alienware")):
        family = "dell"
    elif maker in {"hp", "hp inc.", "hewlett-packard", "hewlett packard", "compaq"}:
        family = "hp"
    elif maker.startswith("lenovo"):
        family = "lenovo"
        reported = (model.casefold(), clean_oem(data.get("family")).casefold())
        if any(s.startswith(("thinkpad", "thinkcentre", "thinkstation")) for s in reported):
            family = "lenovo_think"
        elif any(s.startswith("ideapad") for s in reported):
            family = "lenovo_idea"
    elif maker.startswith("asus"):
        family = "asus"
    elif maker.startswith("acer"):
        family = "acer"
    elif maker == "msi" or maker.startswith(("micro-star", "micro star")):
        family = "msi"
    elif maker.startswith("gigabyte"):
        family = "gigabyte"
    return Computer(manufacturer, model, family, mode, secure_boot)


def system_directory():
    get_dir = ctypes.WinDLL("kernel32", use_last_error=True).GetSystemDirectoryW
    get_dir.argtypes = [ctypes.c_wchar_p, ctypes.c_uint]
    get_dir.restype = ctypes.c_uint
    buffer = ctypes.create_unicode_buffer(32768)
    length = get_dir(buffer, len(buffer))
    if not 0 < length < len(buffer):
        raise OSError("Windows system directory is unavailable")
    return Path(buffer.value)


def powershell(system, script):
    exe = system / "WindowsPowerShell" / "v1.0" / "powershell.exe"
    return [str(exe), "-NoProfile", "-NonInteractive", "-Command", script]


def firmware_mode():
    try:
        read_type = ctypes.WinDLL("kernel32", use_last_error=True).GetFirmwareType
        read_type.argtypes = [ctypes.POINTER(ctypes.c_int)]
        read_type.restype = ctypes.c_int  # BOOL
        boot_type = ctypes.c_int()
        if read_type(ctypes.byref(boot_type)):
            return {1: "legacy", 2: "uefi"}.get(boot_type.value, "unknown")
    except (AttributeError, OSError):
        pass
    return "unknown"


def secure_boot_enabled():
    import winreg

    try:
        with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\SecureBoot\State") as key:
            value, kind = winreg.QueryValueEx(key, "UEFISecureBootEnabled")
        if kind == winreg.REG_DWORD and value in (0, 1):
            return bool(value)
    except OSError:
        pass
    return None


def detect_computer():
    if sys.platform != "win32":
        return Computer()
    mode = firmware_mode()
    secure = secure_boot_enabled() if mode == "uefi" else None
    data = {}
    try:
        result = subprocess.run(powershell(system_directory(), SYSTEM_QUERY), capture_output=True,
                                encoding="utf-8", errors="replace", timeout=PROBE_TIMEOUT, check=True,
                                creationflags=subprocess.CREATE_NO_WINDOW)
        response = json.loads(result.stdout)
        if isinstance(response, dict):
            data = response
    except (OSError, ValueError, subprocess.SubprocessError):
        pass
    return computer_from_oem(data, mode, secure)


def run_power_action(action, *, elevated=False):
    """Report Windows' result without falling back to another power action."""
    if sys.platform != "win32":
        return "unavailable"
    options = (*ACTIONS[action], "/t", "0")  # A nonzero timeout implies /f on Windows.
    try:
        system = system_directory()
        path = str(system / "shutdown.exe")
        if elevated:
            escaped_path = path.replace("'", "''")
            script = f"$exe = '{escaped_path}'\n$options = '{' '.join(options)}'\n" + ELEVATE
            command = powershell(system, script)
        else:
            command = [path, *options]
        result = subprocess.run(command, timeout=None if elevated else 10,
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                creationflags=subprocess.CREATE_NO_WINDOW)
    except subprocess.TimeoutExpired:
        return "uncertain"
    except OSError as error:
        if getattr(error, "winerror", None) in {5, 1314} and not elevated:
            return "permission"
        return "unavailable"
    except subprocess.SubprocessError:
        return "unavailable"
    if result.returncode == 0:
        return "accepted"
    if result.returncode in {5, 1314} and not elevated:
        return "permission"
    if result.returncode == 1223:
        return "cancelled"
    return "unavailable"
