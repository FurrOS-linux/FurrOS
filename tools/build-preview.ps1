param(
    [Parameter(Mandatory)][string]$Output,
    [string]$LocalIso,
    [string]$ExpectedIsoSha256,
    [string]$LiveEfiTemplate,
    [string]$LiveBundle,
    [switch]$UseReleaseManifest,
    [switch]$FolderBuild,
    [switch]$PublicChannel,
    [switch]$CombinedChannels,
    [string]$CombinedPublisherSha256
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$src = Join-Path $root 'src/downloader'
$local = $PSBoundParameters.ContainsKey('LocalIso')
$osVersion = (Get-Content (Join-Path $root 'VERSION') -Raw).Trim()
$archPreview = $osVersion -cin @('1.0-beta.4.7', '1.0-beta.4.7-rc2', '1.0-beta5')
$series = if ($osVersion -ceq '1.0-beta5') { 'beta5' } elseif ($archPreview) { $osVersion.Substring('1.0-beta.'.Length) } else { '4.3.2.1-4.6' }
if ($CombinedChannels -and (-not $PublicChannel -or -not $LiveBundle -or (-not $archPreview -and -not $LiveEfiTemplate))) {
    throw 'CombinedChannels requires PublicChannel, LiveBundle, and the required EFI templates'
}
if ($PSBoundParameters.ContainsKey('CombinedPublisherSha256') -and
    (-not $CombinedChannels -or $FolderBuild -or $CombinedPublisherSha256 -cnotmatch '^[0-9a-f]{64}$')) {
    throw 'CombinedPublisherSha256 requires a combined portable build and a lowercase SHA-256 certificate fingerprint'
}
if ($PublicChannel) {
    if ($local) { throw 'Public builds cannot pin a Local QA ISO' }
    $versionFile = if ($CombinedChannels) { 'VERSION.combined' } else { 'VERSION' }
    $version = (Get-Content (Join-Path $src $versionFile) -Raw).Trim()
    if ($version -cnotmatch '^(0|[1-9][0-9]{0,4})\.(0|[1-9][0-9]{0,4})\.(0|[1-9][0-9]{0,4})$') {
        throw 'Expected a three-part downloader version'
    }
    $numbers = @($version.Split('.') | ForEach-Object { [int]$_ }) + 0
    $flags = if ($CombinedChannels -and $osVersion -ceq '1.0-beta5') { 2 } else { 0 }
    $name = if ($CombinedPublisherSha256 -or ($CombinedChannels -and $archPreview)) { "FurrOS-Downloader-$series-$version" }
    elseif ($CombinedChannels) { "FurrOS-Downloader-$series" }
    else { "FurrOS-Downloader-$version" }
} else {
    $version = (Get-Content (Join-Path $root 'VERSION') -Raw).Trim()
    if ($osVersion -ceq '1.0-beta5') {
        $numbers = @(5, 0, 0, 0)
    } elseif ($archPreview) {
        $numbers = @(4, 7, 0, 0)
    } elseif ($version -eq '1.0-beta.4.6') {
        $numbers = @(4, 6, 0, 0)
    } elseif ($version -cmatch '^1\.0-beta\.4\.3\.2\.[1-9][0-9]{0,5}$') {
        $numbers = @(4, 3, 2, [int]($version.Split('.')[-1]))
    } else { throw 'Expected a Rust preview version' }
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
if ($CombinedChannels -and -not $archPreview -and $osVersion -ne '1.0-beta.4.6') { throw 'Unsupported combined channels' }
if ($archPreview -and -not $local -and (-not $PublicChannel -or $LiveBundle)) {
    if (-not $LiveBundle) { throw '4.7 needs verified inputs in -LiveBundle' }
    if ($PublicChannel -and -not $CombinedChannels) { throw 'Use -CombinedChannels for a public Live bundle' }
    if ($LiveEfiTemplate) { throw 'The 4.7 build only accepts EFI templates from LiveBundle' }
    $entry = Join-Path $work 'channels47.py'
    $channelArgs = @()
    if ($UseReleaseManifest) { $channelArgs += '--release-manifest' }
    if ($CombinedChannels) { $channelArgs += '--combined' }
    if ($CombinedPublisherSha256) { $channelArgs += @('--publisher', $CombinedPublisherSha256) }
    python -B (Join-Path $PSScriptRoot 'downloader_bundle.py') $LiveBundle $entry @channelArgs
    if ($LASTEXITCODE) { throw 'Invalid downloader inputs' }
}
if ($osVersion -eq '1.0-beta.4.6' -and -not $local -and (-not $PublicChannel -or $LiveBundle)) {
    if (-not $LiveBundle) { throw '4.6 needs verified ISO and EFI inputs in -LiveBundle' }
    $previewTag = (Get-Content -Raw -LiteralPath (Join-Path $root 'tools/migration/preview-tag')).Trim()
    if ($previewTag -cnotmatch '^v1\.0-beta\.4\.6-rc[1-9][0-9]{0,3}\z') {
        throw 'Invalid preview tag'
    }
    if ($UseReleaseManifest) {
        $manifest = Get-Content -Raw -LiteralPath (Join-Path $root "tools/images-$osVersion.json") | ConvertFrom-Json
        if ($manifest.tag -isnot [string] -or $manifest.tag -cne $previewTag) {
            throw 'The preview images and update channel must have the same release tag'
        }
    }
    $pinLines = @()
    $hashLines = @()
    $partLines = @()
    $sizes = @()
    if ($CombinedChannels) { $sizes += 4865916928L, 2445475840L }
    foreach ($prefix in 'furros', 'furros-offline', 'furros-ubuntu') {
        $base = if ($prefix -eq 'furros-ubuntu') { 'ubuntu' } else { 'arch' }
        $imageName = "$prefix-$osVersion-x86_64.iso"
        if ($UseReleaseManifest) {
            $file = $manifest.$imageName
            $digest = $file.sha256
            if ($digest -isnot [string] -or $digest -cnotmatch '^[a-f0-9]{64}\z' -or
                ($file.Length -isnot [int] -and $file.Length -isnot [long]) -or
                "$($file.Length)" -cnotmatch '^[1-9][0-9]{9,10}$') { throw "Invalid manifest entry for $imageName" }
            if ($file.parts -isnot [array] -or $file.parts.Count -ne [Math]::Ceiling($file.Length / 700MB)) {
                throw "Incorrect part count for $imageName"
            }
            foreach ($part in $file.parts) {
                if ($part -isnot [string] -or $part -cnotmatch '^[a-f0-9]{64}\z') {
                    throw "Invalid part checksum for $imageName"
                }
            }
            $partHashes = $file.parts -join "', '"
            $partLines += "    '$imageName': ($($file.Length), ['$partHashes']),"
        } else {
            $file = Get-Item -LiteralPath (Join-Path $LiveBundle $imageName)
            $digest = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
            $declared = ((Get-Content -LiteralPath "$($file.FullName).sha256" -Raw).Trim() -split '\s+')[0]
            if ($digest -cne $declared) { throw "ISO checksum mismatch for $prefix" }
        }
        if ($file.Length -lt 1GB -or $sizes -contains $file.Length) { throw 'Invalid or ambiguous ISO size' }
        $sizes += $file.Length
        $hashLines += "    '$imageName': '$digest',"
        $pinLines += "    $($file.Length): ('$digest', '$base'),"
    }
    if ($PublicChannel) {
        $entry = Join-Path $work 'public46.py'
        $combined = if ($CombinedChannels) { 'True' } else { 'False' }
        @"
import furros_dl_core
import furros_dl_live
import furros_dl_update
import furros_dl_preview
furros_dl_preview.PREVIEW_TAG = "$previewTag"
furros_dl_preview.PREVIEW_PARTS = {
$($partLines -join [Environment]::NewLine)
}
from furros_downloader_gui import public_entry
furros_dl_update.COMBINED_PUBLISHER_SHA256 = "$CombinedPublisherSha256"
furros_dl_live.DIRECT = True
furros_dl_live.COMBINED = $combined
furros_dl_live.PINS = {
$($pinLines -join [Environment]::NewLine)
}
furros_dl_core.BUNDLED_HASHES = {
$($hashLines -join [Environment]::NewLine)
}
if __name__ == "__main__":
    public_entry(combined=$combined)
"@ | Set-Content -Encoding utf8 -LiteralPath $entry
    } else {
    $sourceEntry = Get-Content -Raw -LiteralPath $entry
    $entry = Join-Path $work 'preview46.py'
    "import furros_dl_live`nfurros_dl_live.PINS = {`n$($pinLines -join [Environment]::NewLine)`n}`nimport furros_dl_preview`nfurros_dl_preview.PREVIEW_TAG = '$previewTag'`nfurros_dl_preview.PINNED_VERSION = '$version'`n$sourceEntry" | Set-Content -Encoding utf8 -LiteralPath $entry
    }
}
if ($PublicChannel -and -not $LiveBundle) { $entry = Join-Path $src 'furros_downloader_gui.py' }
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
    '--add-data', "$(Join-Path $src 'assets');assets",
    '--add-data', "$(Join-Path $src 'VERSION');.",
    '--add-data', "$(Join-Path $src 'VERSION.combined');.")
if (-not $archPreview -and $version -ne '1.0-beta.4.6' -and -not $PublicChannel -and -not $local -and -not $LiveEfiTemplate) {
    throw 'Provide -LiveEfiTemplate for the combined R4 downloader'
}
if ($LiveBundle) {
    if ((-not $archPreview -and $osVersion -ne '1.0-beta.4.6') -or $local) { throw 'Unsupported live bundle' }
    $templates = if ($archPreview) { @('arch') } else { @('ubuntu', 'arch') }
    foreach ($base in $templates) {
        $template = Join-Path $LiveBundle "$base.efi"
        $expected = python -c "import sys; sys.path.insert(0,sys.argv[1]); import furros_dl_live as live; print(live.TEMPLATES[sys.argv[2]])" $src $base
        if ($LASTEXITCODE -or (Get-FileHash -LiteralPath $template).Hash -ne $expected) { throw "Invalid $base EFI template" }
        $arguments += @('--add-data', "$template;.")
    }
}
if ($LiveEfiTemplate) {
    if (-not $CombinedChannels -and ($PublicChannel -or $version -ne '1.0-beta.4.3.2.1')) {
        throw 'R4 Live template requires R4 Preview or CombinedChannels'
    }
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
