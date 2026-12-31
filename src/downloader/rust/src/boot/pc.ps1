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
