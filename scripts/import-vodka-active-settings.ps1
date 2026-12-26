# Import the working Vodka active settings into EXJIN without sharing data/cache.
# Requires Windows PowerShell 5.1 or newer. Close both launchers and the game first.
# Default: inspect only. -Apply replaces EXJIN's active settings (no backup).
[CmdletBinding()]
param([switch]$Apply)

$ErrorActionPreference = 'Stop'
$srcBase = Join-Path $env:APPDATA 'app.skuza.vodka'
$dstBase = Join-Path $env:APPDATA 'app.jin990.exvodka'
$srcConfig = Join-Path $srcBase 'launcher-config.json'
$dstConfig = Join-Path $dstBase 'exvodka-config.json'
foreach ($file in @($srcConfig, $dstConfig)) {
    if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { throw "Missing config: $file" }
}
$src = Get-Content -LiteralPath $srcConfig -Raw | ConvertFrom-Json
$dst = Get-Content -LiteralPath $dstConfig -Raw | ConvertFrom-Json
if (-not $src.launch -or -not $dst.launch -or -not $src.paths.dataDir -or -not $dst.paths.dataDir) {
    throw 'Invalid launcher configuration.'
}
$expectedData = [IO.Path]::GetFullPath((Join-Path $dstBase 'data')).TrimEnd('\')
$actualData = [IO.Path]::GetFullPath($dst.paths.dataDir).TrimEnd('\')
if ($actualData -ne $expectedData) { throw 'EXJIN data folder is not the isolated default. Aborting.' }
$srcIni = Join-Path $src.paths.dataDir '7952987A\settings.ini'
$dstIni = Join-Path $actualData '7952987A\settings.ini'
if (-not (Test-Path -LiteralPath $srcIni -PathType Leaf)) { throw "Missing active Vodka settings: $srcIni" }
if ([IO.Path]::GetFullPath($srcIni) -eq [IO.Path]::GetFullPath($dstIni)) {
    throw 'Source and destination are identical. Aborting.'
}
# Do not follow a junction/symlink inside the target application directory.
foreach ($p in @($dstBase, $dstConfig, $actualData, (Split-Path $dstIni -Parent), $dstIni)) {
    if (Test-Path -LiteralPath $p) {
        if ((Get-Item -LiteralPath $p -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw "Target is a reparse point: $p"
        }
    }
}
if ([IO.Path]::GetFileName($dst.paths.larpExe) -ne 'exjin.exe') {
    throw 'Target does not select the EXJIN runtime.'
}
$running = @(Get-Process -Name 'vodka','vodka-launcher','exjin','exjin-launcher','exvodka','exvodka-launcher','larp' -ErrorAction SilentlyContinue)
if ($running.Count -gt 0) {
    throw 'Close both launchers and the game before importing.'
}
$srcConfigHash = (Get-FileHash -LiteralPath $srcConfig -Algorithm SHA256).Hash
$srcIniHash = (Get-FileHash -LiteralPath $srcIni -Algorithm SHA256).Hash
$sourceBytes = [IO.File]::ReadAllBytes($srcIni)
$sourceCount = @(Get-Content -LiteralPath $srcIni | Where-Object { $_ -match '^\s*[^#;=\[\s][^=]*=' }).Count
Write-Host "Source active profile: $($src.activeProfile)"
Write-Host "Target active profile: $($dst.activeProfile)"
Write-Host "Explicit source INI entries: $sourceCount"
Write-Host "Source INI SHA256: $srcIniHash"
if (-not $Apply) {
    Write-Host 'Inspection only. Run again with -Apply to replace the active EXJIN settings.'
    return
}

# The upstream active profile lives in launch + settings.ini, not in profiles.
# Keep destination executable, paths, theme, name and other inactive profiles.
$pathsBefore = $dst.paths | ConvertTo-Json -Depth 100 -Compress
# Keep the target's installation-local DLL path and edition selections.
foreach ($key in @('mfgUnlocker','ultimateEdition','viceCityPack')) {
    if ($dst.launch.PSObject.Properties[$key]) {
        $src.launch | Add-Member -MemberType NoteProperty -Name $key -Value $dst.launch.$key -Force
    }
}
$dst.launch = $src.launch
if (-not $dst.activeProfile) { throw 'EXJIN has no active profile.' }
if ($dst.profiles -and $dst.profiles.PSObject.Properties[$dst.activeProfile]) {
    $dst.profiles.PSObject.Properties.Remove($dst.activeProfile)
}
$utf8 = New-Object System.Text.UTF8Encoding($false)
$json = $dst | ConvertTo-Json -Depth 100
$expectedLaunch = $dst.launch | ConvertTo-Json -Depth 100 -Compress
# Validate serialization before changing any files.
$null = $json | ConvertFrom-Json
if ((Get-FileHash -LiteralPath $srcConfig -Algorithm SHA256).Hash -ne $srcConfigHash -or
    (Get-FileHash -LiteralPath $srcIni -Algorithm SHA256).Hash -ne $srcIniHash) {
    throw 'Vodka settings changed during inspection. Close the applications and retry.'
}
$null = New-Item -ItemType Directory -Path (Split-Path $dstIni -Parent) -Force
[IO.File]::WriteAllBytes($dstIni, $sourceBytes)
[IO.File]::WriteAllText($dstConfig, $json, $utf8)
$check = Get-Content -LiteralPath $dstConfig -Raw | ConvertFrom-Json
if ((Get-FileHash -LiteralPath $dstIni -Algorithm SHA256).Hash -ne $srcIniHash) {
    throw 'INI verification failed.'
}
if (($check.launch | ConvertTo-Json -Depth 100 -Compress) -cne $expectedLaunch) {
    throw 'Launch settings verification failed.'
}
if (($check.paths | ConvertTo-Json -Depth 100 -Compress) -cne $pathsBefore) {
    throw 'Path verification failed.'
}
if ((Get-FileHash -LiteralPath $srcConfig -Algorithm SHA256).Hash -ne $srcConfigHash -or
    (Get-FileHash -LiteralPath $srcIni -Algorithm SHA256).Hash -ne $srcIniHash) {
    throw 'Source verification failed.'
}
Write-Host "SUCCESS: $sourceCount active INI entries copied; exact SHA256 match." -ForegroundColor Green
Write-Host 'Launch settings verified; installation-local edition selections and DLL path preserved.'
Write-Host 'EXJIN paths unchanged; original Vodka files unchanged.'
Write-Host 'No backups created; no cache or game files touched.'
Write-Host "Active profile: $($check.activeProfile)"
