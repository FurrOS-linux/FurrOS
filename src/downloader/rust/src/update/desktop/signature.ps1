$ErrorActionPreference = 'Stop'
$env:PSModulePath = Join-Path $PSHOME 'Modules'
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$path = $env:FURROS_UPDATE_IMAGE
$sig = Microsoft.PowerShell.Security\Get-AuthenticodeSignature -LiteralPath $path
if ($sig.Status -ne 'Valid' -or $sig.SignatureType -ne 'Authenticode' -or !$sig.SignerCertificate) {
    throw 'Windows rejected the embedded Authenticode signature'
}
$info = [Diagnostics.FileVersionInfo]::GetVersionInfo($path)
$sha = [System.Security.Cryptography.SHA256]::Create()
try {
    $cert = $sha.ComputeHash($sig.SignerCertificate.RawData)
} finally {
    $sha.Dispose()
}
@{
    publisher = [BitConverter]::ToString($cert).Replace('-', '').ToLowerInvariant()
    subject = $sig.SignerCertificate.Subject
    name = $info.OriginalFilename
    product = $info.ProductName
    version = $info.ProductVersion
    fileVersion = $info.FileVersion
    fileParts = @($info.FileMajorPart, $info.FileMinorPart, $info.FileBuildPart, $info.FilePrivatePart)
    productParts = @($info.ProductMajorPart, $info.ProductMinorPart, $info.ProductBuildPart, $info.ProductPrivatePart)
} | Microsoft.PowerShell.Utility\ConvertTo-Json -Compress
