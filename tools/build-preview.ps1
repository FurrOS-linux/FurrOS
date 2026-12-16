param(
    [Parameter(Mandatory)][string]$Output,
    [string]$LocalIso,
    [string]$ExpectedIsoSha256,
    [string]$LiveEfiTemplate,
    [switch]$FolderBuild,
    [switch]$PublicChannel
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$src = Join-Path $root 'src/downloader'
$local = $PSBoundParameters.ContainsKey('LocalIso')
if ($PublicChannel) {
    if ($local) { throw 'Public builds cannot pin a Local QA ISO' }
    $version = (Get-Content (Join-Path $src 'VERSION') -Raw).Trim()
    if ($version -cnotmatch '^(0|[1-9][0-9]{0,4})\.(0|[1-9][0-9]{0,4})\.(0|[1-9][0-9]{0,4})$') {
        throw 'Expected a three-part downloader version'
    }
    $numbers = @($version.Split('.') | ForEach-Object { [int]$_ }) + 0
    $flags = 0
    $name = "FurrOS-Downloader-$version"
} else {
    $version = (Get-Content (Join-Path $root 'VERSION') -Raw).Trim()
    if ($version -cnotmatch '^1\.0-beta\.4\.3\.2\.[1-9][0-9]{0,5}$') { throw 'Expected a Rust preview version' }
    $numbers = @(4, 3, 2, [int]($version.Split('.')[-1]))
    $flags = 2
    $name = if ($version -eq "1.0-beta.4.3.2.1") { "FurrOS-Downloader-4.3.2.1-R4b" } else { "FurrOS-Downloader-Rust-$version" }
}
if ($numbers -gt 65535) { throw 'Version exceeds the Windows version field' }
$fileVersion = $numbers -join ', '
if ($local -ne $PSBoundParameters.ContainsKey('ExpectedIsoSha256')) {
    throw 'Set LocalIso and ExpectedIsoSha256 together for Local QA'
}
if ($local) {
    if ($ExpectedIsoSha256 -notmatch '^[0-9a-fA-F]{64}$') { throw 'Expected a full SHA-256 for the Local QA ISO' }
    $image = Get-Item -LiteralPath $LocalIso
    if ($image.PSIsContainer -or $image.Extension -ine '.iso' -or $image.Length -le 0) { throw 'Expected a local ISO file' }
    $imageHash = (Get-FileHash -LiteralPath $image.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($imageHash -ne $ExpectedIsoSha256.ToLowerInvariant()) { throw 'Local QA ISO SHA-256 mismatch' }
    $name = "FurrOS-Downloader-Rust-Local-QA-$version"
}
$dist = (New-Item -ItemType Directory -Force -Path $Output).FullName
$work = Join-Path $dist 'build'
New-Item -ItemType Directory -Force -Path $work | Out-Null
if ($FolderBuild -and (Test-Path -LiteralPath (Join-Path $dist $name))) { throw 'Choose a new folder build directory' }
if (Test-Path (Join-Path $dist "$name.exe")) { throw 'Choose a new output directory' }
$entry = Join-Path $src 'preview_entry.py'
if ($PublicChannel) { $entry = Join-Path $src 'furros_downloader_gui.py' }
if ($local) {
    $entry = Join-Path $work 'local_qa_entry.py'
    @"
import sys
from furros_dl_localqa import main

if __name__ == "__main__":
    sys.exit(main("furros-offline-$version-x86_64.iso", "$imageHash", $($image.Length)))
"@ | Set-Content -Encoding ascii -LiteralPath $entry
}
$metadata = Join-Path $work 'version.txt'
@"
VSVersionInfo(
    ffi=FixedFileInfo(filevers=($fileVersion), prodvers=($fileVersion),
                      mask=0x3f, flags=$flags, OS=0x40004, fileType=1, subtype=0, date=(0, 0)),
    kids=[
        StringFileInfo([StringTable('040904b0', [
            StringStruct('CompanyName', 'FurrOS'),
            StringStruct('FileDescription', 'FurrOS Downloader'),
            StringStruct('FileVersion', '$version'),
            StringStruct('InternalName', '$name'),
            StringStruct('OriginalFilename', '$name.exe'),
            StringStruct('ProductName', 'FurrOS'),
            StringStruct('ProductVersion', '$version')
        ])]),
        VarFileInfo([VarStruct('Translation', [1033, 1200])])
    ])
"@ | Set-Content -Encoding ascii -LiteralPath $metadata
$bundle = if ($FolderBuild) { '--onedir' } else { '--onefile' }
$arguments = @($bundle, '--windowed', '--noupx', '--name', $name, '--distpath', $dist,
    '--version-file', $metadata,
    '--specpath', $work, '--workpath', $work, '--paths', $src, '--hidden-import', 'certifi',
    '--add-data', "$(Join-Path $src 'assets');assets")
if (-not $PublicChannel -and -not $local -and -not $LiveEfiTemplate) {
    throw 'Provide -LiveEfiTemplate for the combined R4 downloader'
}
if ($LiveEfiTemplate) {
    if ($PublicChannel -or $version -ne '1.0-beta.4.3.2.1') { throw 'Live template requires R4 Preview' }
    if ((Get-FileHash -LiteralPath $LiveEfiTemplate).Hash -ne 'd9ff7b709a21629022195f8d79ad01dcfc1317bf7f524d4c2c499d65b9b38662') {
        throw 'Unexpected compact R4 Live template'
    }
    $header = Join-Path $work 'r4-live.efi'
    Copy-Item -LiteralPath $LiveEfiTemplate -Destination $header -Force
    $arguments += @('--add-data', "$header;.")
}
if ($local) { $arguments += @('--exclude-module', 'furros_dl_preview') }
if ($PublicChannel) {
    $icon = Join-Path $work 'paw.ico'
    python -c "import sys; from PIL import Image; Image.open(sys.argv[1]).convert('RGBA').save(sys.argv[2], sizes=[(i,i) for i in (16,32,48,64,128,256)])" (Join-Path $src 'assets/paw.png') $icon
    if ($LASTEXITCODE) { throw 'Could not build application icon' }
    $arguments += @('--icon', $icon)
}
$arguments += $entry
python -m PyInstaller @arguments
if ($LASTEXITCODE) { throw 'Downloader build failed' }
if ($FolderBuild) { $dist = Join-Path $dist $name }
$info = (Get-Item -LiteralPath (Join-Path $dist "$name.exe")).VersionInfo
if ($info.ProductName -cne 'FurrOS' -or $info.ProductVersion -cne $version -or $info.OriginalFilename -cne "$name.exe") {
    throw 'Windows executable metadata mismatch'
}
$hash = (Get-FileHash (Join-Path $dist "$name.exe") -Algorithm SHA256).Hash.ToLowerInvariant()
"$hash  $name.exe" | Set-Content -Encoding ascii (Join-Path $dist "$name.exe.sha256")
