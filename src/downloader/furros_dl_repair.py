"""Restore priority of a known, existing FurrBoot entry. Never write EFI files."""
import base64
import ctypes
import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path

import furros_dl_boot as boot

# usr/lib/furrboot/furrboot.efi from the signed FurrOS packages.
KNOWN = {
    "97ec64b1a12b576b11b34fac36b7fc1c3356aa1f9b84ac02baeafb4864f3514c",  # 0.2.0-10
    "2509be04a6ceaed7af59b59b3878ac29f5abc68975854a81cb3315a5b36fb1ea",  # 0.2.0-11
}
WINDOWS = "{9dea862c-5cdd-4e70-acc1-f32b344d4795}"
GUID = re.compile(r"\{[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}\}")
LOADER = r"\EFI\FurrOS\furrboot.efi"

# Read typed BCD elements so the user's Windows language does not affect discovery.
QUERY = r"""
$ErrorActionPreference = 'Stop'
# OpenStore and OpenObject return embedded objects without instance methods.
function Open-BcdObject($id) {
    if ($id -notmatch '^\{[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}\}$') {
        throw 'Invalid firmware entry identifier'
    }
    $entry = [wmi]('root\WMI:BcdObject.Id="{0}",StoreFilePath=""' -f $id)
    $entry.Scope.Options.Impersonation = 'Impersonate'
    $entry.Scope.Options.EnablePrivileges = $true
    return $entry
}
$fw = Open-BcdObject '{a5a30fa2-3d06-4e9f-b5f4-a01df9d1fcba}'
$order = $fw.GetElement(0x24000001).Element
if (!$order) { throw 'Unreadable firmware boot order' }
$ids = @($order.Ids)
$found = @(
    foreach ($id in $ids) {
        $entry = Open-BcdObject $id
        # Network and removable-device entries can have no application path.
        $elements = $entry.EnumerateElements()
        if (!$elements.ReturnValue) { throw 'Unreadable firmware entry elements' }
        $path = ($elements.Elements | Where-Object Type -eq 0x12000002).String
        if ($path -eq '\EFI\FurrOS\furrboot.efi') {
            $device = $entry.GetElement(0x11000001).Element.Device
            [pscustomobject]@{ id=$id; volume=$device.Path }
        }
    }
)
$plain = $null
try {
    $volume = Get-CimInstance -Namespace root/CIMV2/Security/MicrosoftVolumeEncryption -ClassName Win32_EncryptableVolume |
        Where-Object { $_.DriveLetter -eq $env:SystemDrive }
    if ($volume) {
        $status = Invoke-CimMethod -InputObject $volume -MethodName GetConversionStatus
        if ($status.ReturnValue -eq 0) { $plain = ($status.ConversionStatus -eq 0) }
    }
} catch {
    # Keep successful BCD discovery available when the BitLocker provider fails.
}
@{ order=$ids; found=$found; plain=$plain } | ConvertTo-Json -Compress -Depth 4
"""


def snapshot():
    if boot.firmware_mode() != "uefi" or boot.secure_boot_enabled() is not False:
        raise ValueError("firmware")
    try:
        command = boot.powershell(boot.system_directory(), QUERY)
        command[-2:] = ["-EncodedCommand", base64.b64encode(QUERY.encode("utf-16-le")).decode("ascii")]
        data = subprocess.run(command, check=True,
                              capture_output=True, timeout=30, creationflags=subprocess.CREATE_NO_WINDOW)
        return json.loads(data.stdout)
    except (OSError, ValueError, subprocess.SubprocessError) as exc:
        raise ValueError("query") from exc


def trusted(volume):
    path = Path(r"\\?\GLOBALROOT" + volume + LOADER)
    with path.open("rb") as f:
        data = f.read(16 * 1024 * 1024 + 1)
    return hashlib.sha256(data).hexdigest() in KNOWN


def plan(state):
    order = tuple(x.lower() for x in state["order"])
    if not all(GUID.fullmatch(x) for x in order) or len(set(order)) != len(order) or WINDOWS not in order:
        raise ValueError("order")
    if not state["found"]:
        raise ValueError("missing")
    if len(state["found"]) != 1:
        raise ValueError("ambiguous")
    entry = state["found"][0]
    target = entry["id"].lower()
    volume = entry["volume"] or ""
    if target not in order or target == WINDOWS or not re.fullmatch(r"\\Device\\HarddiskVolume[1-9]\d*", volume, re.I):
        raise ValueError("device")
    try:
        verified = trusted(volume)
    except FileNotFoundError as exc:
        raise ValueError("file_missing") from exc
    except OSError as exc:
        raise ValueError("file_unreadable") from exc
    if not verified:
        raise ValueError("unknown")
    if order[0] == target:
        raise ValueError("first")
    if order[0] != WINDOWS:
        raise ValueError("order")
    if state["plain"] is not True:
        raise ValueError("encrypted" if state["plain"] is False else "encryption_unknown")
    return order, target, volume


def repair(confirm):
    before, target, volume = plan(snapshot())
    if not confirm():
        return "cancelled"
    if plan(snapshot()) != (before, target, volume):
        return "changed"
    expected = (target,) + tuple(x for x in before if x != target)
    try:
        subprocess.run([str(boot.system_directory() / "bcdedit.exe"), "/set", "{fwbootmgr}",
                        "displayorder", target, "/addfirst"], check=True, capture_output=True,
                       timeout=20, creationflags=subprocess.CREATE_NO_WINDOW)
        after = tuple(x.lower() for x in snapshot()["order"])
    except (OSError, ValueError, KeyError, TypeError, AttributeError, subprocess.SubprocessError):
        return "verify"
    return "done" if after == expected else "verify"


def worker(language):
    if sys.platform != "win32" or not getattr(sys, "frozen", False) or not ctypes.windll.shell32.IsUserAnAdmin():
        return 1
    ru = language == "ru"

    def ask():
        msg = ("Проверены запись UEFI и файл FurrBoot. Поставить FurrBoot первым вместо Windows Boot Manager?\n\n"
               "Windows останется в меню UEFI. Чтобы вернуть прежний порядок, выбери Windows Boot Manager первым в настройках UEFI."
               if ru else "FurrBoot entry and file verified. Move FurrBoot ahead of Windows Boot Manager?\n\n"
               "Windows will remain available. To undo, move Windows Boot Manager to the top in UEFI settings.")
        return ctypes.windll.user32.MessageBoxW(None, msg, "FurrBoot", 0x104 | 0x20 | 0x10000) == 6

    try:
        status = repair(ask)
    except ValueError as exc:
        status = str(exc)
    except (OSError, KeyError, TypeError, AttributeError, subprocess.SubprocessError):
        status = "error"
    return {"done": 0, "cancelled": 10, "first": 11, "encrypted": 12, "firmware": 13,
            "verify": 14, "missing": 15, "unknown": 16, "changed": 17, "query": 18,
            "order": 19, "device": 20, "ambiguous": 21, "file_missing": 22,
            "file_unreadable": 23, "encryption_unknown": 24}.get(status, 1)


def launch(language):
    if sys.platform != "win32" or not getattr(sys, "frozen", False):
        return 1
    from furros_dl_winusb import ELEVATE
    args = "--repair-furrboot " + ("ru" if language == "ru" else "en")
    env = dict(os.environ, FURROS_USB_EXECUTABLE=sys.executable, FURROS_USB_ARGUMENTS=args,
               PYINSTALLER_RESET_ENVIRONMENT="1")
    return subprocess.run(boot.powershell(boot.system_directory(), ELEVATE), env=env,
                          creationflags=subprocess.CREATE_NO_WINDOW).returncode
