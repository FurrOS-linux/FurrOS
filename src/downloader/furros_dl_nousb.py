"""Read-only Windows compatibility checks for the experimental USB-free installation."""

import ctypes
from dataclasses import dataclass
import json
import re
import subprocess
import sys

import furros_dl_boot as boot


MIB = 1024**2
GIB = 1024**3
MIN_RAM = 8 * GIB
RAM_RESERVE = 256 * MIB
MIN_ESP_FREE = 16 * MIB  # 708 KiB loader plus space for GRUB and filesystem overhead
MIN_UNALLOCATED = 24 * GIB
STAGING_MARGIN = GIB
EFI_GUID = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b"
PHYSICAL_BUSES = {"ata", "sata", "nvme", "sas"}
REMOVABLE_BUSES = {"usb", "sd"}
QUERY_TIMEOUT = 15

# Capture only the fields needed for compatibility. Keep recovery keys, device IDs,
# and disk serial numbers out of the result.
INVENTORY = r"""
$ErrorActionPreference = 'Stop'
$WarningPreference = 'SilentlyContinue'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$report = @{
    physical_disks = $null; disks = $null; partitions = $null; os_drive = $null
    windows_volume = $null; encryption = $null; esp_volume = $null
    memory_modules = $null; visible_memory = $null; denied = @()
    hibernation = $null; fast_startup = $null
}
function NoteDenied($field, $failure) {
    if ($failure.CategoryInfo.Category -in @('PermissionDenied', 'SecurityError') -or
        $failure.Exception.HResult -eq -2147024891 -or
        [string]$failure.Exception.NativeErrorCode -in @('5', 'AccessDenied')) {
        $report.denied += $field
    }
}
try {
    $physical = @(Get-CimInstance -ClassName Win32_DiskDrive -Property Index -OperationTimeoutSec 3)
    $report.physical_disks = @($physical | ForEach-Object { $_.Index })
} catch { NoteDenied 'disk' $_ }
try {
    $report.disks = @(Get-Disk | ForEach-Object {
        @{
            number = $_.Number; bus = [string]$_.BusType; style = [string]$_.PartitionStyle
            partitions = $_.NumberOfPartitions; is_offline = $_.IsOffline; is_readonly = $_.IsReadOnly
            largest_free = $_.LargestFreeExtent; size = $_.Size
        }
    })
} catch { NoteDenied 'disk' $_ }
try {
    $partitions = @(Get-Partition)
    $report.partitions = @($partitions | ForEach-Object {
        @{
            number = $_.PartitionNumber; disk = $_.DiskNumber; drive = [string]$_.DriveLetter
            type = [string]$_.GptType; system = $_.IsSystem; size = $_.Size; offset = $_.Offset
        }
    })
} catch { NoteDenied 'partitions' $_ }
try {
    $windows = @($partitions | Where-Object { $_.DriveLetter -eq 'C' })
    if ($windows.Count -eq 1) {
        $esps = @($partitions | Where-Object {
            $_.DiskNumber -eq $windows[0].DiskNumber -and
            ([string]$_.GptType).Trim('{}') -eq 'c12a7328-f81f-11d2-ba4b-00a0c93ec93b'
        })
        if ($esps.Count -eq 1) {
            $volumes = @(Get-Volume -Partition $esps[0])
            if ($volumes.Count -eq 1) {
                $report.esp_volume = @{
                    disk = $esps[0].DiskNumber; number = $esps[0].PartitionNumber
                    fs = [string]$volumes[0].FileSystem; free = $volumes[0].SizeRemaining
                }
            }
        }
    }
} catch { NoteDenied 'esp_free' $_ }
try {
    $os = Get-CimInstance -ClassName Win32_OperatingSystem -Property SystemDrive -OperationTimeoutSec 3
    $report.os_drive = $os.SystemDrive
} catch { NoteDenied 'windows_volume' $_ }
try {
    $volume = @(Get-CimInstance -ClassName Win32_Volume -Filter "DriveLetter = 'C:'" -Property DriveLetter, FileSystem, DirtyBitSet, Capacity, FreeSpace -OperationTimeoutSec 3)
    if ($volume.Count -eq 1) {
        $report.windows_volume = @{
            fs = $volume[0].FileSystem; dirty = $volume[0].DirtyBitSet
            size = $volume[0].Capacity; free = $volume[0].FreeSpace
        }
    }
} catch { NoteDenied 'windows_volume' $_ }
try {
    $encrypted = @(Get-BitLockerVolume -MountPoint 'C:')
    if ($encrypted.Count -eq 1) {
        $report.encryption = @{
            conversion = [string]$encrypted[0].VolumeStatus; protection = [string]$encrypted[0].ProtectionStatus
            method = [string]$encrypted[0].EncryptionMethod; percent = $encrypted[0].EncryptionPercentage
        }
    }
} catch { NoteDenied 'encryption' $_ }
if ($null -eq $report.encryption) {
    try {
        $encrypted = @(Get-CimInstance -Namespace 'root/CIMV2/Security/MicrosoftVolumeEncryption' -ClassName Win32_EncryptableVolume -Filter "DriveLetter = 'C:'" -OperationTimeoutSec 3)
        if ($encrypted.Count -eq 1) {
            $conversion = Invoke-CimMethod -InputObject $encrypted[0] -MethodName GetConversionStatus -Arguments @{ PrecisionFactor = [uint32]0 } -OperationTimeoutSec 3
            $protection = Invoke-CimMethod -InputObject $encrypted[0] -MethodName GetProtectionStatus -OperationTimeoutSec 3
            $method = Invoke-CimMethod -InputObject $encrypted[0] -MethodName GetEncryptionMethod -OperationTimeoutSec 3
            if ($conversion.ReturnValue -eq 0 -and $protection.ReturnValue -eq 0 -and $method.ReturnValue -eq 0) {
                $report.encryption = @{
                    conversion = [string]$conversion.ConversionStatus; protection = [string]$protection.ProtectionStatus
                    method = [string]$method.EncryptionMethod; percent = $conversion.EncryptionPercentage
                }
            }
        }
    } catch { NoteDenied 'encryption' $_ }
}
try {
    $modules = @(Get-CimInstance -ClassName Win32_PhysicalMemory -Property Capacity -OperationTimeoutSec 3)
    $report.memory_modules = @($modules | ForEach-Object { $_.Capacity })
} catch {}
try {
    $pc = Get-CimInstance -ClassName Win32_ComputerSystem -Property TotalPhysicalMemory -OperationTimeoutSec 3
    $report.visible_memory = $pc.TotalPhysicalMemory
} catch {}
try {
    $power = Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Power'
    if ($power.HibernateEnabled -in @(0, 1)) {
        $report.hibernation = [bool]$power.HibernateEnabled
    }
} catch {}
try {
    $power = Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Power'
    if ($power.HiberbootEnabled -in @(0, 1)) {
        $report.fast_startup = [bool]$power.HiberbootEnabled
    }
} catch {}
$report | ConvertTo-Json -Depth 5 -Compress
"""


@dataclass(frozen=True)
class Check:
    key: str
    state: str
    reason: str = ""
    actual: int | None = None
    required: int | None = None


GPT_ROLES = {
    EFI_GUID: "efi",
    "e3c9e316-0b5c-4db8-817d-f92df00215ae": "reserved",
    "de94bba4-06d1-4d40-a16a-bfd50179d6ac": "recovery",
}


@dataclass(frozen=True)
class Partition:
    number: int
    drive: str
    role: str
    offset: int
    size: int


@dataclass(frozen=True)
class Report:
    checks: tuple[Check, ...]
    elevated: bool | None = None
    denied: tuple[str, ...] = ()
    windows_disk: int | None = None
    windows_partitions: tuple[Partition, ...] = ()
    hibernation: bool | None = None
    fast_startup: bool | None = None

    @property
    def compatible(self):
        return bool(self.checks) and all(check.state == "pass" for check in self.checks)


def number(value, *, minimum=0):
    return value if type(value) is int and value >= minimum else None


def folded(value):
    return value.strip().casefold() if isinstance(value, str) else ""


def minimum_check(key, actual, required, reason=""):
    if actual is None or required is None:
        return Check(key, "unknown", reason, actual, required)
    return Check(key, "pass" if actual >= required else "fail", reason, actual, required)


def known_flag(key, value, *, match=True, reason=""):
    if type(value) is not bool:
        return Check(key, "unknown", reason)
    return Check(key, "pass" if value is match else "fail", reason)


def present_disk(snapshot):
    disks = snapshot.get("disks")
    physical = snapshot.get("physical_disks")
    if (not isinstance(disks, list) or not isinstance(physical, list) or not disks
            or any(not isinstance(d, dict) or number(d.get("number")) is None for d in disks)
            or any(number(n) is None for n in physical)):
        return None, Check("disk", "unknown", "disk_inventory")
    numbers = {d["number"] for d in disks}
    if len(numbers) != len(disks) or len(physical) != len(set(physical)) or numbers != set(physical):
        return None, Check("disk", "unknown", "disk_inventory")
    fixed = [d for d in disks if folded(d.get("bus")) in PHYSICAL_BUSES]
    if len(fixed) > 1:
        return None, Check("disk", "fail", "disk_count", len(fixed), 1)
    if any(folded(d.get("bus")) not in PHYSICAL_BUSES | REMOVABLE_BUSES for d in disks):
        return None, Check("disk", "unknown", "disk_bus")
    if not fixed:
        return None, Check("disk", "fail", "disk_count", 0, 1)
    return fixed[0], Check("disk", "pass", "disk_count", 1, 1)


def partition_inventory(snapshot, disk):
    rows = snapshot.get("partitions")
    if not disk or not isinstance(rows, list) or any(not isinstance(row, dict) for row in rows):
        return None
    partitions = [p for p in rows if number(p.get("disk")) == disk["number"]]
    if (not partitions or len(partitions) != number(disk.get("partitions"), minimum=1)
            or any(number(p.get("number"), minimum=1) is None for p in partitions)
            or len({p["number"] for p in partitions}) != len(partitions)):
        return None
    return partitions


def esp_checks(partitions, volume):
    if partitions is None:
        return Check("esp", "unknown"), Check("esp_free", "unknown", required=MIN_ESP_FREE)
    if any(not re.fullmatch(r"[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}", folded(p.get("type")).strip("{}"))
           for p in partitions):
        return Check("esp", "unknown"), Check("esp_free", "unknown", required=MIN_ESP_FREE)
    esps = [p for p in partitions if folded(p.get("type")).strip("{}") == EFI_GUID]
    if len(esps) != 1:
        return Check("esp", "fail", "esp_count", len(esps), 1), Check("esp_free", "unknown", required=MIN_ESP_FREE)
    esp = esps[0]
    system = known_flag("esp", esp.get("system"), reason="esp_system")
    if system.state != "pass":
        return system, Check("esp_free", "unknown", required=MIN_ESP_FREE)
    same_partition = isinstance(volume, dict) and (number(volume.get("disk")), number(volume.get("number"))) == (
        esp["disk"], esp["number"])
    if same_partition:
        fs = folded(volume.get("fs"))
        if fs and fs != "fat32":
            return Check("esp", "fail", "esp_format"), Check("esp_free", "unknown", required=MIN_ESP_FREE)
        free = number(volume.get("free"))
        size = number(esp.get("size"), minimum=1)
        if fs == "fat32" and free is not None and size is not None and free <= size:
            return system, minimum_check("esp_free", free, MIN_ESP_FREE)
    return system, Check("esp_free", "unknown", "esp_unreadable", required=MIN_ESP_FREE)


def encryption_check(data):
    if not isinstance(data, dict):
        return Check("encryption", "unknown")
    conversion = folded(data.get("conversion"))
    protection = folded(data.get("protection"))
    method = folded(data.get("method"))
    percent = number(data.get("percent"))
    if (conversion in {"fullyencrypted", "encryptioninprogress", "decryptioninprogress", "encryptionpaused",
                       "decryptionpaused", "1", "2", "3", "4", "5"} or protection in {"on", "1"}
            or percent is not None and 0 < percent <= 100):
        return Check("encryption", "fail")
    if conversion in {"fullydecrypted", "0"} and protection in {"off", "0"} and method in {"none", "0"} and percent == 0:
        return Check("encryption", "pass")
    return Check("encryption", "unknown")


def contiguous_space(partitions, disk):
    if partitions is None:
        return None
    largest = number(disk.get("largest_free"))
    disk_size = number(disk.get("size"), minimum=1)
    bounds = [(number(p.get("offset")), number(p.get("size"), minimum=1)) for p in partitions]
    if largest is None or disk_size is None or any(start is None or size is None for start, size in bounds):
        return None
    # MSFT_Disk reports the real largest free extent, including GPT overhead.
    # Reject stale or inconsistent snapshots instead of estimating free space.
    end = largest_possible = 0
    for start, size in sorted(bounds):
        if start < end or start + size > disk_size:
            return None
        largest_possible = max(largest_possible, start - end)
        end = start + size
    return largest if largest <= max(largest_possible, disk_size - end) else None


def memory_check(snapshot):
    memory = number(snapshot.get("installed_memory"), minimum=1)
    modules = snapshot.get("memory_modules")
    if memory is None and isinstance(modules, list) and modules and all(number(n, minimum=1) is not None for n in modules):
        memory = sum(modules)
    if memory is not None:
        return minimum_check("memory", memory, MIN_RAM)
    visible = number(snapshot.get("visible_memory"), minimum=1)
    if visible is not None:
        state = "pass" if visible >= MIN_RAM - RAM_RESERVE else "unknown"
        return Check("memory", state, "memory_reserved", visible, MIN_RAM - RAM_RESERVE)
    return Check("memory", "unknown", required=MIN_RAM)


def windows_partition_details(snapshot):
    """Describe the disk containing the running Windows volume, even with other disks attached."""
    drives = snapshot.get("disks")
    rows = snapshot.get("partitions")
    drive = folded(snapshot.get("os_drive"))
    if (not re.fullmatch(r"[a-z]:", drive) or not isinstance(drives, list)
            or not isinstance(rows, list) or any(not isinstance(row, dict) for row in rows)):
        return None, ()
    windows = [row for row in rows if folded(row.get("drive")) == drive[0]]
    if len(windows) != 1 or number(windows[0].get("disk")) is None:
        return None, ()
    disk_number = windows[0]["disk"]
    disks = [disk for disk in drives if isinstance(disk, dict) and number(disk.get("number")) == disk_number]
    if len(disks) != 1:
        return None, ()
    disk = disks[0]
    partitions = partition_inventory(snapshot, disk)
    if contiguous_space(partitions, disk) is None:
        return disk_number, ()
    details = []
    for row in sorted(partitions, key=lambda row: row["offset"]):
        letter = folded(row.get("drive"))
        letter = f"{letter.upper()}:" if re.fullmatch(r"[a-z]", letter) else ""
        role = "windows" if row is windows[0] else GPT_ROLES.get(folded(row.get("type")).strip("{}"), "other")
        details.append(Partition(row["number"], letter, role, row["offset"], row["size"]))
    return disk_number, tuple(details)


def assess(snapshot, iso_size):
    """Evaluate one inventory snapshot without any system or I/O operations."""
    mode = folded(snapshot.get("firmware"))
    firmware = known_flag("firmware", mode == "uefi" if mode in {"legacy", "uefi"} else None)
    secure_boot = known_flag("secure_boot", snapshot.get("secure_boot") if mode == "uefi" else None, match=False)
    ram = memory_check(snapshot)

    disk, one_disk = present_disk(snapshot)
    style = folded(disk.get("style")) if disk is not None else ""
    if disk is not None and (disk.get("is_offline") is True or disk.get("is_readonly") is True):
        gpt = Check("gpt", "fail", "disk_unavailable")
    elif disk is not None and disk.get("is_offline") is False and disk.get("is_readonly") is False:
        gpt = known_flag("gpt", style == "gpt" if style in {"gpt", "mbr", "raw"} else None)
    else:
        gpt = Check("gpt", "unknown")
    partitions = partition_inventory(snapshot, disk) if gpt.state == "pass" else None
    esp, esp_space = esp_checks(partitions, snapshot.get("esp_volume"))
    volume = snapshot.get("windows_volume")
    c_drive = folded(snapshot.get("os_drive"))
    filesystem = folded(volume.get("fs")) if isinstance(volume, dict) else ""
    windows_parts = [p for p in partitions or () if folded(p.get("drive")) == "c"]
    if (c_drive and c_drive != "c:") or (filesystem and filesystem != "ntfs"):
        c_ntfs = Check("windows_ntfs", "fail", "wrong_windows_volume")
    elif partitions is None or not c_drive or not filesystem:
        c_ntfs = Check("windows_ntfs", "unknown")
    else:
        c_ntfs = known_flag("windows_ntfs", len(windows_parts) == 1, reason="windows_partition")
    if c_ntfs.state == "pass":
        clean = known_flag("dirty_bit", volume.get("dirty"), match=False)
        encryption = encryption_check(snapshot.get("encryption"))
        free = number(volume.get("free"))
        volume_size = number(volume.get("size"), minimum=1)
        partition_size = number(windows_parts[0].get("size"), minimum=1)
        if free is None or volume_size is None or partition_size is None or free > volume_size or volume_size > partition_size:
            free = None
    else:
        clean = Check("dirty_bit", "unknown")
        encryption = Check("encryption", "unknown")
        free = None
    image_size = number(iso_size, minimum=1)
    c_free = minimum_check("windows_free", free, image_size + STAGING_MARGIN if image_size is not None else None,
                           "" if image_size is not None else "image_size")
    gap = minimum_check("unallocated", contiguous_space(partitions, disk), MIN_UNALLOCATED)
    elevated = snapshot.get("elevated")
    denied = snapshot.get("denied")
    fields = {"disk", "partitions", "esp_free", "windows_volume", "encryption"}
    denied = tuple(sorted({name for name in denied if isinstance(name, str) and name in fields})) if isinstance(denied, list) else ()
    windows_disk, windows_partitions = windows_partition_details(snapshot)
    hibernation = snapshot.get("hibernation")
    fast_startup = snapshot.get("fast_startup")
    return Report((firmware, secure_boot, ram, one_disk, gpt, esp, esp_space, c_ntfs, clean, encryption, c_free, gap),
                  elevated if type(elevated) is bool else None, denied, windows_disk, windows_partitions,
                  hibernation if type(hibernation) is bool else None,
                  fast_startup if type(fast_startup) is bool else None)


def installed_memory():
    try:
        read_memory = ctypes.WinDLL("kernel32", use_last_error=True).GetPhysicallyInstalledSystemMemory
        read_memory.argtypes = [ctypes.POINTER(ctypes.c_ulonglong)]
        read_memory.restype = ctypes.c_int  # BOOL
        kilobytes = ctypes.c_ulonglong()
        if read_memory(ctypes.byref(kilobytes)) and kilobytes.value:
            return kilobytes.value * 1024
    except (AttributeError, OSError):
        pass
    return None


def administrator_token():
    try:
        check = ctypes.WinDLL("shell32", use_last_error=True).IsUserAnAdmin
        check.argtypes = []
        check.restype = ctypes.c_int  # BOOL
        return bool(check())
    except (AttributeError, OSError):
        return None


def probe(iso_size):
    """Read the current state from Windows. Failed or unavailable probes remain unknown."""
    if sys.platform != "win32":
        return assess({}, iso_size)
    mode = boot.firmware_mode()
    secure = boot.secure_boot_enabled() if mode == "uefi" else None
    memory = installed_memory()
    elevated = administrator_token()
    snapshot = {}
    try:
        result = subprocess.run(boot.powershell(boot.system_directory(), INVENTORY), capture_output=True,
                                encoding="utf-8", errors="replace", timeout=QUERY_TIMEOUT, check=True,
                                creationflags=subprocess.CREATE_NO_WINDOW)
        response = json.loads(result.stdout)
        if isinstance(response, dict):
            snapshot = response
    except (OSError, ValueError, subprocess.SubprocessError):
        pass
    return assess(dict(snapshot, firmware=mode, secure_boot=secure, installed_memory=memory, elevated=elevated), iso_size)
