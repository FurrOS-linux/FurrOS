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
