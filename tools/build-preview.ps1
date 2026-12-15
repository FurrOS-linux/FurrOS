param(
    [Parameter(Mandatory)][string]$Output,
    [string]$LocalIso,
    [string]$ExpectedIsoSha256
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$version = (Get-Content (Join-Path $root 'VERSION') -Raw).Trim()
if ($version -notmatch '^1\.0-beta\.4\.3\.2\.[1-9][0-9]{0,5}$') { throw 'Expected a Rust preview version' }
$src = Join-Path $root 'src/downloader'
$name = "FurrOS-Downloader-Rust-$version"
$local = $PSBoundParameters.ContainsKey('LocalIso')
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
if (Test-Path (Join-Path $dist "$name.exe")) { throw 'Choose a new output directory' }
$entry = Join-Path $src 'preview_entry.py'
if ($local) {
    $entry = Join-Path $work 'local_qa_entry.py'
    @"
import sys
from furros_dl_localqa import main

if __name__ == "__main__":
    sys.exit(main("furros-offline-$version-x86_64.iso", "$imageHash", $($image.Length)))
"@ | Set-Content -Encoding ascii -LiteralPath $entry
}
$arguments = @('--onefile', '--windowed', '--noupx', '--name', $name, '--distpath', $dist,
    '--specpath', $work, '--workpath', $work, '--paths', $src, '--hidden-import', 'certifi',
    '--add-data', "$(Join-Path $src 'assets');assets")
if ($local) { $arguments += @('--exclude-module', 'furros_dl_preview') }
$arguments += $entry
python -m PyInstaller @arguments
if ($LASTEXITCODE) { throw 'Preview build failed' }
$hash = (Get-FileHash (Join-Path $dist "$name.exe") -Algorithm SHA256).Hash.ToLowerInvariant()
"$hash  $name.exe" | Set-Content -Encoding ascii (Join-Path $dist "$name.exe.sha256")
