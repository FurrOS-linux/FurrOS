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
        count = $disk.NumberOfPartitions; partitions = $partitions
    }
})
ConvertTo-Json -InputObject $items -Depth 4 -Compress
