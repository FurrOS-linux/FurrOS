$ErrorActionPreference = 'Stop'
$key = Get-Item -LiteralPath 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management'
if ($key.GetValueNames() -contains 'FurrOSPendingResizeV1' -or $key.GetValueNames() -contains 'FurrOSPagingBackupV1') { throw 'Pending recovery' }
$c = Get-Partition -DriveLetter C
if (!$c.IsBoot -or $c.IsReadOnly -or !$c.Guid -or $env:SystemDrive -ne 'C:') { throw 'Windows volume' }
$esp = @(Get-Partition -DiskNumber $c.DiskNumber | Where-Object { $_.IsSystem })
if ($esp.Count -ne 1 -or ([string]$esp[0].GptType).Trim('{}') -ne 'c12a7328-f81f-11d2-ba4b-00a0c93ec93b') {throw 'ESP'}
if (!$esp[0].Guid -or $esp[0].IsReadOnly) {throw 'ESP'}
$v = @(Get-Volume -Partition $esp[0])
if ($v.Count -ne 1 -or $v[0].FileSystem -ne 'FAT32') {throw 'Volume'}
@{ guid=[string]$c.Guid; volume=[string]$v[0].Path; esp=[string]$esp[0].Guid
   number=$esp[0].PartitionNumber; offset=$esp[0].Offset; size=$esp[0].Size
   unit=(Get-Disk -Number $c.DiskNumber).LogicalSectorSize } | ConvertTo-Json -Compress
