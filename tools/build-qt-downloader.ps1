# Local, unsigned, x64 MinGW builds. No signing or deployment.
[CmdletBinding(DefaultParameterSetName='Demo')]
param(
    [Parameter(Mandatory, ParameterSetName='Demo')][switch]$Demo,
    [Parameter(Mandatory, ParameterSetName='Full')][switch]$FullKit,
    [Parameter(Mandatory, ParameterSetName='Full')][string]$LocalManifest,
    [Parameter(ParameterSetName='Candidate')][switch]$Portable,
    [Parameter(Mandatory, ParameterSetName='Actions')][ValidatePattern('^[0-9a-f]{64}$')][string]$ActionsManifestSha256,
    [Parameter(Mandatory, ParameterSetName='Actions')]
    [Parameter(Mandatory, ParameterSetName='Full')]
    [Parameter(Mandatory, ParameterSetName='Candidate')][string]$LiveTemplate,
    [Parameter(Mandatory, ParameterSetName='Full')]
    [Parameter(Mandatory, ParameterSetName='Candidate')][string]$Images,
    [Parameter(Mandatory, ParameterSetName='Offline')][string]$OfflineIso,
    [Parameter(Mandatory, ParameterSetName='Lite')][string]$LiteIso,
    [Parameter(Mandatory, ParameterSetName='Lite')]
    [Parameter(Mandatory, ParameterSetName='Offline')][ValidatePattern('^[0-9a-fA-F]{64}$')][string]$IsoSha256,
    [Parameter(Mandatory)][string]$Destination,
    [Parameter(Mandatory)][string]$RuntimeDir,
    [string]$QtDir = $env:QT_ROOT
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (-not [Environment]::Is64BitProcess -or $env:OS -ne 'Windows_NT') { throw 'Requires Windows x64' }
if (Test-Path -LiteralPath $Destination) { throw 'Use an unused output folder' }
$demoBuild = $PSCmdlet.ParameterSetName -eq 'Demo'
$liteBuild = $PSCmdlet.ParameterSetName -eq 'Lite'
$fullBuild = $PSCmdlet.ParameterSetName -eq 'Full'
if ($fullBuild -and -not $FullKit) { throw 'Select -FullKit with the verified pair of local images' }
$singleBuild = $PSCmdlet.ParameterSetName -in @('Offline','Lite')
$actionsBuild = $PSCmdlet.ParameterSetName -eq 'Actions'
if ($actionsBuild) { $Portable = $true }
$packageBuild = $singleBuild -or $fullBuild -or $Portable
if ($demoBuild -and -not $Demo) { throw 'Select -Demo or provide the candidate inputs' }
$root = Split-Path -Parent $PSScriptRoot
$os = (Get-Content -Raw -LiteralPath "$root\VERSION").Trim()
if ($os -cne '1.0-beta5') { throw 'Expected the Beta 5 source tree' }
$qt = (Resolve-Path -LiteralPath $QtDir).Path
$runtime = (Resolve-Path -LiteralPath $RuntimeDir).Path
$manifest = Join-Path $root 'src\downloader\rust\Cargo.toml'
$version = (Get-Content -Raw -LiteralPath "$root\src\downloader\VERSION.combined").Trim()
$expected = if ($demoBuild) { 'FurrOS-Downloader-beta5-Demo.exe' } else { "FurrOS-Downloader-beta5-$version.exe" }
$out = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination)
$kit = $out
if ($packageBuild) {
    $out = Join-Path $kit 'runtime'
}
if ($singleBuild) {
    $imagePath = if ($liteBuild) { $LiteIso } else { $OfflineIso }
    $imageName = if ($liteBuild) { "furros-$os-x86_64.iso" } else { "furros-offline-$os-x86_64.iso" }
    $iso = Get-Item -LiteralPath $imagePath -Force
    if ($iso.PSIsContainer -or $iso.Name -cne $imageName -or
        $iso.Length -lt 1048576 -or $iso.Length % 512 -ne 0) { throw "Expected an aligned $imageName" }
    $digest = (Get-FileHash -LiteralPath $iso.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($digest -ne $IsoSha256) { throw 'The verified ISO SHA-256 does not match' }
}
$saved = @{}
foreach ($key in @('QT_ROOT','PATH','FURROS_LOCAL_ISO_EDITION','FURROS_LOCAL_ISO_SIZE','FURROS_LOCAL_ISO_SHA256','FURROS_QT_BUNDLE','FURROS_DL_MANIFEST','FURROS_DL_EFI','QT_QPA_PLATFORM','QT_PLUGIN_PATH','QT_QPA_PLATFORM_PLUGIN_PATH')) {
    $saved[$key] = [Environment]::GetEnvironmentVariable($key,'Process')
}
function Get-QtExecutable([string]$Binary,[string]$Features) {
    $lines = @(& cargo build --locked --offline --manifest-path $manifest --release --features $Features --bin $Binary --message-format json-render-diagnostics)
    if ($LASTEXITCODE) { throw "Cannot build $Binary" }
    $programs = @($lines | ForEach-Object {
        $event = $_ | ConvertFrom-Json
        if ($event.reason -eq 'compiler-artifact' -and $event.target.name -ceq $Binary -and $event.executable) {
            $event.executable
        }
    })
    if ($programs.Count -ne 1 -or -not (Test-Path -LiteralPath $programs[0] -PathType Leaf)) {
        throw "Cannot identify a unique build of $Binary"
    }
    return $programs[0]
}
try {
    $env:QT_ROOT = $qt
    $env:PATH = "$qt\bin;$env:PATH"
    $features = 'demo-only'
    if ($singleBuild) {
        $env:FURROS_LOCAL_ISO_EDITION = if ($liteBuild) { 'lite' } else { 'offline' }
        $env:FURROS_LOCAL_ISO_SIZE = [string]$iso.Length
        $env:FURROS_LOCAL_ISO_SHA256 = $digest
        $features = 'local-offline'
    } elseif (-not $demoBuild) {
        $reviewed = if ($fullBuild) {
            (Resolve-Path -LiteralPath $LocalManifest).Path
        } else {
            (Resolve-Path -LiteralPath "$root\tools\images-$os.json").Path
        }
        $efi = (Resolve-Path -LiteralPath $LiveTemplate).Path
        if ($actionsBuild) {
            # No public ISO upload. Only consume the pre-measured manifest
            # from the manual job's exact checkout. Local builds require both ISOs.
            if ($env:GITHUB_ACTIONS -cne 'true' -or $env:GITHUB_EVENT_NAME -cne 'workflow_dispatch' -or
                $env:GITHUB_REPOSITORY -cne 'FurrOS-linux/FurrOS' -or $env:GITHUB_REF -cne 'refs/heads/1.0-beta5' -or
                $env:GITHUB_SHA -cnotmatch '^[a-f0-9]{40}$' -or (git -C $root rev-parse HEAD) -cne $env:GITHUB_SHA) {
                throw 'Expected a manual test build on the Beta 5 branch'
            }
            & git -C $root ls-files --error-unmatch -- "tools/images-$os.json" | Out-Null
            if ($LASTEXITCODE) { throw 'Untracked release manifest' }
            $dirty = & git -C $root status --porcelain --untracked-files=no
            if ($LASTEXITCODE -or $dirty -or (Get-FileHash -LiteralPath $reviewed).Hash -ne $ActionsManifestSha256) {
                throw 'The reviewed checkout or manifest has changed'
            }
        } else {
            $dir = (Resolve-Path -LiteralPath $Images).Path
        }
        $hash = (Get-Content -Raw -LiteralPath "$root\src\downloader\rust\src\live\template.sha256").Trim()
        if ((Get-FileHash -LiteralPath $efi -Algorithm SHA256).Hash -ne $hash) { throw 'Unexpected EFI template' }
        $measure = Get-QtExecutable 'furros-image-manifest' 'qt'
        if ($actionsBuild) {
            & $measure --check $reviewed | Out-Null
        } else {
            & $measure --check $reviewed --images $dir | Out-Null
        }
        if ($LASTEXITCODE) { throw 'The verified release inputs do not match' }
        $env:FURROS_DL_MANIFEST = $reviewed
        $env:FURROS_DL_EFI = $efi
        $features = if ($fullBuild) { 'full-kit' } else { 'beta-pair' }
    }
    $source = Get-QtExecutable 'furros-downloader-qt' $features
    $info = (Get-Item -LiteralPath $source).VersionInfo
    if ($info.ProductName -cne 'FurrOS' -or $info.OriginalFilename -cne $expected -or
        $info.ProductVersion -cne $version -or $info.FileVersion -cne $version -or -not $info.IsPreRelease) {
        throw 'Unexpected client version metadata'
    }

    if ($packageBuild) {
        New-Item -ItemType Directory -Path $kit | Out-Null
        $expected = 'FurrOS-Downloader.exe'
    }
    New-Item -ItemType Directory -Path $out | Out-Null
    $app = Join-Path $out $expected
    Copy-Item -LiteralPath $source -Destination $app
    & "$qt\bin\windeployqt.exe" --release --no-translations --no-compiler-runtime --no-plugins --no-opengl-sw --no-system-d3d-compiler --dir $out $app
    if ($LASTEXITCODE) { throw 'Qt deployment failed' }
    foreach ($dll in @('libstdc++-6.dll','libwinpthread-1.dll','libgcc_s_seh-1.dll')) {
        Copy-Item -LiteralPath (Join-Path $runtime $dll) -Destination $out
    }
    $plugins = Join-Path $out 'platforms'
    New-Item -ItemType Directory -Path $plugins | Out-Null
    Copy-Item -LiteralPath "$qt\plugins\platforms\qwindows.dll" -Destination $plugins
    Copy-Item -LiteralPath "$root\LICENSE","$root\LICENSE-ART.md" -Destination $out
    @('[Paths]','Prefix=.','Plugins=.') | Set-Content -LiteralPath "$out\qt.conf" -Encoding ASCII
    if ($demoBuild -or $packageBuild) {
        Copy-Item -LiteralPath "$qt\plugins\platforms\qoffscreen.dll" -Destination $plugins
    }
    if ($demoBuild) {
        $env:QT_PLUGIN_PATH = $null
        $env:QT_QPA_PLATFORM_PLUGIN_PATH = $null
        $env:QT_QPA_PLATFORM = 'offscreen'
        $env:PATH = "$env:SystemRoot\System32;$env:SystemRoot"
        $checks = Join-Path $out 'screens'
        New-Item -ItemType Directory -Path $checks | Out-Null
        Push-Location -LiteralPath $out
        try {
            foreach ($lang in @('ru','en','de','pl','es')) {
                $shot = Join-Path $checks "$lang.png"
                & $app --lang $lang --no-intro --snapshot $shot | Out-Null
                if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $shot -PathType Leaf) -or
                    (Get-Item -LiteralPath $shot).Length -lt 4096) { throw "Missing $lang output" }
            }
        } finally { Pop-Location }
    }
    $sums = Get-ChildItem -LiteralPath $out -Recurse -File | Sort-Object FullName | ForEach-Object {
        $rel = $_.FullName.Substring($out.Length).TrimStart('\').Replace('\','/')
        $digest = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        "$digest  $rel"
    }
    $sums | Set-Content -LiteralPath "$out\SHA256SUMS" -Encoding ASCII
    if ($packageBuild) {
        $env:FURROS_QT_BUNDLE = $out
        $launcherFeatures = "portable-kit,$features"
        $launcher = Get-QtExecutable 'furros-offline-kit' $launcherFeatures
        $name = if ($Portable) { "FurrOS-Downloader-beta5-$version.exe" } elseif ($fullBuild) { 'FurrOS-Downloader-beta5-Full.exe' } elseif ($liteBuild) { 'FurrOS-Downloader-beta5-Lite.exe' } else { 'FurrOS-Downloader-beta5.exe' }
        $app = Join-Path $kit $name
        Copy-Item -LiteralPath $launcher -Destination $app
        $env:QT_PLUGIN_PATH = $null
        $env:QT_QPA_PLATFORM_PLUGIN_PATH = $null
        $env:PATH = "$env:SystemRoot\System32;$env:SystemRoot"
        $isoSums = @()
        if ($fullBuild -or $Portable) {
            $pins = Get-Content -LiteralPath $reviewed -Raw | ConvertFrom-Json
            foreach ($imageName in @("furros-$os-x86_64.iso", "furros-offline-$os-x86_64.iso")) {
                if (!$actionsBuild) {
                    & $app --check-iso (Join-Path $dir $imageName) | Out-Null
                    if ($LASTEXITCODE -ne 0) { throw "Portable EXE rejected $imageName" }
                }
                $isoSums += "$($pins.PSObject.Properties[$imageName].Value.sha256)  $imageName"
            }
        } else {
            & $app --check-iso $iso.FullName | Out-Null
            if ($LASTEXITCODE -ne 0) { throw 'Portable EXE rejected the matching ISO' }
            $isoSums += "$IsoSha256  $($iso.Name)"
        }
        & $app --check-iso $app | Out-Null
        if ($LASTEXITCODE -ne 1) { throw 'Portable EXE did not reject a different file' }
        $appHash = (Get-FileHash -LiteralPath $app -Algorithm SHA256).Hash.ToLowerInvariant()
        $pair = @("$appHash  $name") + $isoSums
        $pair | Set-Content -LiteralPath "$kit\SHA256SUMS" -Encoding ASCII
    }
    Write-Output $app
} finally {
    foreach ($key in $saved.Keys) { [Environment]::SetEnvironmentVariable($key,$saved[$key],'Process') }
}
# The final negative ISO test intentionally returns 1. Only a completed
# build reaches this point, so propagate success to pwsh and its callers.
exit 0
