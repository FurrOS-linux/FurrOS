$ErrorActionPreference='Stop'
$c=Get-Partition -DriveLetter C
$d=Get-Disk -Number $c.DiskNumber
if ($d.PartitionStyle -ne 'GPT' -or !$c.IsBoot -or !$d.IsBoot -or !$d.IsSystem -or $c.IsReadOnly -or !$c.Guid -or !$d.Guid -or $d.HealthStatus -ne 'Healthy') {throw 'Unexpected Windows disk'}
if (Test-Path 'HKLM:\SYSTEM\CurrentControlSet\Services\fvevol') {throw 'BitLocker driver'}
if (Test-Path "$env:SystemRoot\System32\drivers\fvevol.sys") {throw 'BitLocker driver'}
if (@(Get-CimInstance Win32_SystemDriver -Filter "Name='fvevol'").Count) {throw 'BitLocker active'}
$dev = [IO.File]::Open("\\.\PhysicalDrive$($d.Number)",'Open','Read','ReadWrite')
try {
  $sector=New-Object byte[] 4096
  [void]$dev.Seek($c.Offset,'Begin')
  if ($dev.Read($sector,0,4096) -ne 4096 -or [Text.Encoding]::ASCII.GetString($sector,3,8) -cne 'NTFS    ' -or [BitConverter]::ToUInt16($sector,510) -ne 0xaa55) {throw 'NTFS check failed'}
  if ([BitConverter]::ToUInt16($sector,11) -ne $d.LogicalSectorSize) {throw 'Geometry'}
  'PlainNTFS'
} finally {$dev.Dispose()}
