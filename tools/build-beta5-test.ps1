# Windows CI only. No signing token, publishing rights, or access to private ISOs.
[CmdletBinding()]
param([string]$ManifestSha256 = '')
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -cne 'true' -or $env:GITHUB_REPOSITORY -cne 'FurrOS-linux/FurrOS' -or
    $env:GITHUB_EVENT_NAME -cne 'workflow_dispatch' -or $env:GITHUB_REF -cne 'refs/heads/main' -or
    $env:RUNNER_OS -cne 'Windows' -or $env:RUNNER_ARCH -cne 'X64') { throw 'Expected a manual Beta 5 run' }
$repo = Split-Path -Parent $PSScriptRoot
$pinFile = Join-Path $repo 'tools\images-1.0-beta5.json'
if ($ManifestSha256.Length -ne 0 -and ($ManifestSha256 -cnotmatch '^[a-f0-9]{64}$' -or
    (Get-FileHash -LiteralPath $pinFile).Hash -ne $ManifestSha256)) { throw 'Wrong reviewed ISO manifest' }
$tools = Join-Path $env:RUNNER_TEMP "beta5-$env:GITHUB_RUN_ID-$env:GITHUB_RUN_ATTEMPT"
New-Item -ItemType Directory -Path $tools | Out-Null
$extract = (Get-Command 7z.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source

function Get-VerifiedInput([string[]]$Urls, [string]$Target, [string]$Sha256) {
    if (Test-Path -LiteralPath $Target) { throw 'Input already exists' }
    foreach ($url in $Urls) {
        & curl.exe -fsSL --proto '=https' --proto-redir '=https' --retry 2 --connect-timeout 12 --max-time 180 -o $Target $url
        if (!$LASTEXITCODE -and (Get-FileHash -LiteralPath $Target).Hash -eq $Sha256) { return }
    }
    throw "Unable to verify $(Split-Path -Leaf $Target)"
}
function Expand-VerifiedInput([string]$Archive, [string]$Into) {
    & $extract x -y "-o$Into" $Archive | Out-Null
    if ($LASTEXITCODE) { throw "Cannot unpack $(Split-Path -Leaf $Archive)" }
}

$base = 'https://github.com/brechtsanders/winlibs_mingw/releases/download/16.2.0posix-23.1.3-14.0.0-msvcrt-r3'
Get-VerifiedInput "$base/winlibs-x86_64-posix-seh-gcc-16.2.0-mingw-w64msvcrt-14.0.0-r3.zip" "$tools\gcc.zip" '62af32ea58acdea1318ea5dd8eb7017eaee694dd40b269d52a59c769dcfefb82'
Expand-VerifiedInput "$tools\gcc.zip" $tools

$mirrors = 'https://ftp.fau.de/qtproject','https://mirrors.dotsrc.org/qtproject','https://download.qt.io'
$packages = [ordered]@{
    'qtbase-Windows-Windows_11_24H2-Mingw-Windows-Windows_11_24H2-X86_64' = '3331d18efd754166872246e04e32e25809f748a487f04cf2ca3d7d37945e21ae'
    'qtsvg-Windows-Windows_11_24H2-Mingw-Windows-Windows_11_24H2-X86_64' = 'e270a1f19a031429c2c717a63ddb2d2190f6ac78b25705eb9014c2e45915ea43'
    'x86_64-15.1.0-release-posix-seh-msvcrt-rt_v12-rev0-runtime' = '36aaa82c37cbabf7376b8966fda6bac99d214fdc02ccee47307b7117642e8516'
}
foreach ($item in $packages.GetEnumerator()) {
    $file = "6.12.1-0-202611180427$($item.Key).7z"
    $paths = $mirrors | ForEach-Object { "$_/online/qtsdkrepository/windows_x86/desktop/qt6_6121/qt6_6121_mingw/qt.qt6.6121.win64_mingw/$file" }
    Get-VerifiedInput $paths "$tools\$file" $item.Value
    $folder = if ($item.Key.EndsWith('-runtime')) { 'qt-runtime' } else { 'qt' }
    Expand-VerifiedInput "$tools\$file" "$tools\$folder"
}
$efiPaths = 'furros.xyz','furros.ru','furros.online' | ForEach-Object { "https://$_/downloads/releases/v1.0-beta.4.7/arch.efi" }
$efiPin = (Get-Content -Raw -LiteralPath "$repo\src\downloader\rust\src\live\template.sha256").Trim()
Get-VerifiedInput $efiPaths "$tools\arch.efi" $efiPin
$env:FURROS_DL_EFI = "$tools\arch.efi"
$env:QT_ROOT = "$tools\qt"
$env:PATH = "$tools\qt-runtime;$tools\qt\bin;$tools\mingw64\bin;$env:PATH"
$env:QT_QPA_PLATFORM = 'offscreen'
$env:CARGO_TARGET_DIR = "$tools\build"
$toolchain = '1.101.0-x86_64-pc-windows-gnu'
& rustup toolchain install $toolchain --profile minimal --no-self-update
if ($LASTEXITCODE) { throw 'Rust installation failed' }
$env:RUSTUP_TOOLCHAIN = $toolchain
if ((& rustc --version) -cnotlike 'rustc 1.101.0 *' -or (& gcc -dumpfullversion) -cne '16.2.0') { throw 'Unexpected compiler' }
& cargo fetch --locked --target x86_64-pc-windows-gnu --manifest-path "$repo\src\downloader\rust\Cargo.toml"
if ($LASTEXITCODE) { throw 'Cannot prepare locked Rust dependencies' }
$env:CARGO_NET_OFFLINE = 'true'
& cargo test --release --locked --offline --manifest-path "$repo\src\downloader\rust\Cargo.toml" --test channels
if ($LASTEXITCODE) { throw 'Release channel checks failed' }
$common = @{ QtDir = $env:QT_ROOT; RuntimeDir = "$tools\qt-runtime" }
if (!$ManifestSha256) {
    & "$PSScriptRoot\build-qt-downloader.ps1" -Demo -Destination "$tools\demo" @common
    Write-Output 'Qt smoke test passed in five languages. No signing was requested.'
    exit 0
}

# The SHA-256 comes from the operator who measured both images in private staging.
# Read only tracked values. Never fetch build inputs from a supplied URL or release.
& "$PSScriptRoot\build-qt-downloader.ps1" -ActionsManifestSha256 $ManifestSha256 -LiveTemplate $env:FURROS_DL_EFI -Destination "$repo\dist" @common
$exe = Get-Item -LiteralPath "$repo\dist\FurrOS-Downloader-beta5-1.2.2.exe"
if ($exe.Length -lt 1048576 -or (Get-AuthenticodeSignature $exe).Status -ne 'NotSigned') { throw 'Unexpected unsigned EXE' }
Get-FileHash -LiteralPath $exe.FullName | Format-List
