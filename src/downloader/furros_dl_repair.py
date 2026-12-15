"""Restore priority of a known, existing FurrBoot entry. Never write EFI files."""
import ctypes
import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path

import furros_dl_boot as boot

# usr/lib/furrboot/furrboot.efi from the signed 0.2.0-10 package.
KNOWN = {"97ec64b1a12b576b11b34fac36b7fc1c3356aa1f9b84ac02baeafb4864f3514c"}
WINDOWS = "{9dea862c-5cdd-4e70-acc1-f32b344d4795}"
GUID = re.compile(r"\{[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}\}")
LOADER = r"\EFI\FurrOS\furrboot.efi"

# Read typed BCD elements so the user's Windows language does not affect discovery.
QUERY = r"""
$ErrorActionPreference = 'Stop'
$store = ([wmiclass]'root\WMI:BcdStore').OpenStore('').Store
$fw = $store.OpenObject('{a5a30fa2-3d06-4e9f-b5f4-a01df9d1fcba}').Object
$ids = @($fw.GetElement(0x24000001).Element.Ids)
$found = @(
    foreach ($id in $ids) {
        $entry = $store.OpenObject($id).Object
        if (!$entry) { throw 'Unreadable firmware entry' }
        $path = $entry.GetElement(0x12000002).Element.String
        if ($path -eq '\EFI\FurrOS\furrboot.efi') {
            $device = $entry.GetElement(0x11000001).Element.Device
            [pscustomobject]@{ id=$id; volume=$device.Path }
        }
    }
)
$volume = Get-CimInstance -Namespace root/CIMV2/Security/MicrosoftVolumeEncryption -ClassName Win32_EncryptableVolume |
    Where-Object { $_.DriveLetter -eq $env:SystemDrive }
$plain = $false
if ($volume) {
    $status = Invoke-CimMethod -InputObject $volume -MethodName GetConversionStatus
    $plain = ($status.ReturnValue -eq 0 -and $status.ConversionStatus -eq 0)
}
@{ order=$ids; found=$found; plain=$plain } | ConvertTo-Json -Compress -Depth 4
"""


def snapshot():
    if boot.firmware_mode() != "uefi" or boot.secure_boot_enabled() is not False:
        raise ValueError("firmware")
    data = subprocess.run(boot.powershell(boot.system_directory(), QUERY), check=True,
                          capture_output=True, timeout=30, creationflags=subprocess.CREATE_NO_WINDOW)
    return json.loads(data.stdout)


def trusted(volume):
    path = Path(r"\\?\GLOBALROOT" + volume + LOADER)
    with path.open("rb") as f:
        data = f.read(16 * 1024 * 1024 + 1)
    return hashlib.sha256(data).hexdigest() in KNOWN


def plan(state):
    order = tuple(x.lower() for x in state["order"])
    if not all(GUID.fullmatch(x) for x in order) or len(set(order)) != len(order) or WINDOWS not in order:
        raise ValueError("order")
    if len(state["found"]) != 1:
        raise ValueError("missing")
    entry = state["found"][0]
    target = entry["id"].lower()
    volume = entry["volume"] or ""
    if target not in order or target == WINDOWS or not re.fullmatch(r"\\Device\\HarddiskVolume[1-9]\d*", volume, re.I):
        raise ValueError("device")
    if state["plain"] is not True:
        raise ValueError("encrypted")
    if not trusted(volume):
        raise ValueError("unknown")
    if order[0] == target:
        raise ValueError("first")
    if order[0] != WINDOWS:
        raise ValueError("order")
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
            "verify": 14, "missing": 15, "unknown": 16, "changed": 17}.get(status, 1)


def launch(language):
    if sys.platform != "win32" or not getattr(sys, "frozen", False):
        return 1
    from furros_dl_winusb import ELEVATE
    args = "--repair-furrboot " + ("ru" if language == "ru" else "en")
    env = dict(os.environ, FURROS_USB_EXECUTABLE=sys.executable, FURROS_USB_ARGUMENTS=args,
               PYINSTALLER_RESET_ENVIRONMENT="1")
    return subprocess.run(boot.powershell(boot.system_directory(), ELEVATE), env=env,
                          creationflags=subprocess.CREATE_NO_WINDOW).returncode
