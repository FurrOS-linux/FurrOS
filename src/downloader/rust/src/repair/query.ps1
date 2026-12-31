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
