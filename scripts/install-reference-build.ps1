# Install the private v0.1.2 reference release into an existing isolated ExVodka installation.
# Run on Windows with both launchers and game closed. Does not modify config or save files.
[CmdletBinding()]
param([switch]$Apply, [switch]$WarmCache)
$ErrorActionPreference = 'Stop'
$repo = 'Jin990/ExVodka'
$tag = 'v0.1.2'
$coreHash = '286fd48de30c2ee1638cfd88cf37002e3e44a0b69317090cfb2f46845283426d'
$shaderHash = '2368ea39ed70fb2c6f4e12965f16099215d3f209ba8ff9193e3a84f54ccba535'
$cfgPath = Join-Path $env:APPDATA 'app.jin990.exvodka\exvodka-config.json'
$cfg = Get-Content -LiteralPath $cfgPath -Raw | ConvertFrom-Json
$base = Join-Path $env:APPDATA 'app.jin990.exvodka'
$originalCfgPath = Join-Path $env:APPDATA 'app.skuza.vodka\launcher-config.json'
$original = Get-Content -LiteralPath $originalCfgPath -Raw | ConvertFrom-Json
function Full([string]$p) { [IO.Path]::GetFullPath($p).TrimEnd('\') }
function Hash([string]$p) { (Get-FileHash -LiteralPath $p -Algorithm SHA256).Hash.ToLowerInvariant() }
function Plain([string]$p) {
    $current = Full $p
    while ($current) {
        if (Test-Path -LiteralPath $current) {
            if ((Get-Item -LiteralPath $current -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
                throw "Refusing reparse point: $current"
            }
        }
        $parent = Split-Path -Parent $current
        if (-not $parent -or $parent -eq $current) { break }
        $current = $parent
    }
}
function Idle {
    if (@(Get-Process -Name 'vodka','vodka-launcher','exvodka','exvodka-launcher','larp' -ErrorAction SilentlyContinue).Count) {
        throw 'Close both launchers and the game first.'
    }
}
function PackHash([string]$dir) {
    $names = [string[]]@(Get-ChildItem -LiteralPath $dir -Recurse -Force -File | ForEach-Object {
        $_.FullName.Substring($dir.Length + 1).Replace('\','/')
    })
    if ($names.Count -ne 184) { throw "Expected 184 shader files; found $($names.Count)." }
    [Array]::Sort($names, [StringComparer]::Ordinal)
    $pack = [Security.Cryptography.IncrementalHash]::CreateHash([Security.Cryptography.HashAlgorithmName]::SHA256)
    $file = [Security.Cryptography.SHA256]::Create()
    try {
        foreach ($name in $names) {
            $pack.AppendData([Text.Encoding]::UTF8.GetBytes($name))
            $pack.AppendData([byte[]]@(0))
            $stream = [IO.File]::OpenRead((Join-Path $dir $name))
            try { $pack.AppendData($file.ComputeHash($stream)) } finally { $stream.Dispose() }
        }
        ([BitConverter]::ToString($pack.GetHashAndReset()) -replace '-', '').ToLowerInvariant()
    } finally { $pack.Dispose(); $file.Dispose() }
}
if ([IO.Path]::GetFileName($cfg.paths.larpExe) -ne 'exvodka.exe') { throw 'Expected the independent ExVodka executable.' }
$dest = Full (Split-Path -Parent $cfg.paths.larpExe)
if ($dest -eq (Full (Split-Path -Parent $original.paths.larpExe))) { throw 'Original and ExVodka installation folders coincide.' }
if ((Full $cfg.paths.dataDir) -ne (Full (Join-Path $base 'data')) -or
    (Full $cfg.paths.cacheDir) -ne (Full (Join-Path $base 'cache'))) {
    throw 'Expected separately isolated ExVodka data and cache folders.'
}
if ($cfg.paths.shaderReplace) { throw 'A custom shader folder is selected. Clear this selection in ExVodka before installing the official pack.' }
$ini = Join-Path $cfg.paths.dataDir '7952987A\settings.ini'
$oldConfigHash = Hash $cfgPath
$oldIniHash = Hash $ini
$originalConfigHash = Hash $originalCfgPath
$originalIni = Join-Path $original.paths.dataDir '7952987A\settings.ini'
$originalIniHash = Hash $originalIni
Plain $dest
Idle
Write-Host "Target: $dest"
Write-Host "Release: $tag (VODKA v0.9.2 core)"
Write-Host 'Settings, saves, runtime DLL folders, and original Vodka will remain untouched.'
if (-not $Apply) { Write-Host 'Inspection only. Use -Apply to install.'; return }

# Stage beside the destination, so replacing program files uses same-volume renames.
$stage = Join-Path (Split-Path -Parent $dest) ('.exvodka-reference-' + [guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $stage
& gh release download $tag --repo $repo --pattern 'exvodka-win64.zip' --pattern 'SHA256SUMS.txt' --dir $stage
if ($LASTEXITCODE -ne 0) { throw 'Could not download the completed private release. Check its Actions run and gh auth status.' }
$zip = Join-Path $stage 'exvodka-win64.zip'
$sums = Join-Path $stage 'SHA256SUMS.txt'
$matches = @(Get-Content -LiteralPath $sums | Where-Object { $_ -match '^[a-fA-F0-9]{64}\s+\*?exvodka-win64\.zip$' })
if ($matches.Count -ne 1 -or (Hash $zip) -ne (($matches[0] -split '\s+')[0].ToLowerInvariant())) {
    throw 'Package checksum mismatch.'
}
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive = [IO.Compression.ZipFile]::OpenRead($zip)
$managed = [Collections.Generic.List[string]]::new()
$seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
try {
    foreach ($entry in $archive.Entries) {
        $name = $entry.FullName
        if ($name -notmatch '^(exvodka\.exe|exvodka-launcher\.exe|LICENSE|README\.md|CHANGELOG\.md|linux/(common|run|setup)\.sh|linux/README\.md|scripts/get-runtimes\.ps1|licenses/(Archivo-OFL|D3D12MA-LICENSE|D3D12MA-NOTICES|NIS-LICENSE|VI-Ultrawide-CREDITS)\.txt|shader-replace/([0-9a-f]{16}\.(compute|pixel|vertex|mesh)\.(dxil|views|interface|cbvs|srvs|tsrvs|tuavs)|nvidia-od/191ecaed66eea3b1\.compute\.dxil))$') {
            throw "Unapproved package entry: $name"
        }
        if (-not $seen.Add($name)) { throw "Duplicate package entry: $name" }
        if ($entry.Length -gt 128MB) { throw "Oversized package entry: $name" }
        if (-not $name.StartsWith('shader-replace/')) { $managed.Add($name) }
    }
} finally { $archive.Dispose() }
$new = Join-Path $stage 'new'
Expand-Archive -LiteralPath $zip -DestinationPath $new
if ((Hash (Join-Path $new 'exvodka.exe')) -ne $coreHash) { throw 'Core does not match the original VODKA executable.' }
if ((PackHash (Join-Path $new 'shader-replace')) -ne $shaderHash) { throw 'Shader pack does not match the original release.' }
$launcher = Get-Item -LiteralPath (Join-Path $new 'exvodka-launcher.exe')
$v = $launcher.VersionInfo
if ($v.FileMajorPart -ne 0 -or $v.FileMinorPart -ne 1 -or $v.FileBuildPart -ne 2) {
    throw "Unexpected launcher version: $($v.FileVersion)"
}
$managed.Add('shader-replace')
foreach ($name in $managed) { Plain (Join-Path $dest $name) }
Idle
if ((Hash $cfgPath) -ne $oldConfigHash -or (Hash $ini) -ne $oldIniHash) { throw 'Settings changed during download; close the launcher and retry.' }
$old = Join-Path $stage 'previous-program-files'
$null = New-Item -ItemType Directory -Path $old
$journal = [Collections.Generic.List[object]]::new()
try {
    foreach ($name in $managed) {
        $to = Join-Path $dest $name
        $from = Join-Path $new $name
        $saved = Join-Path $old $name
        $null = New-Item -ItemType Directory -Path (Split-Path -Parent $to) -Force
        $null = New-Item -ItemType Directory -Path (Split-Path -Parent $saved) -Force
        $item = [pscustomobject]@{ To=$to; From=$from; Saved=$saved; Moved=$false; Installed=$false }
        $journal.Add($item)
        if (Test-Path -LiteralPath $to) {
            Move-Item -LiteralPath $to -Destination $saved
            $item.Moved = $true
        }
        Move-Item -LiteralPath $from -Destination $to
        $item.Installed = $true
    }
    if ((Hash (Join-Path $dest 'exvodka.exe')) -ne $coreHash -or
        (PackHash (Join-Path $dest 'shader-replace')) -ne $shaderHash) {
        throw 'Installed reference verification failed.'
    }
    if ((Hash $cfgPath) -ne $oldConfigHash -or (Hash $ini) -ne $oldIniHash -or
        (Hash $originalCfgPath) -ne $originalConfigHash -or (Hash $originalIni) -ne $originalIniHash) {
        throw 'Settings verification failed.'
    }
} catch {
    $problem = $_
    for ($i=$journal.Count-1; $i -ge 0; $i--) {
        $item = $journal[$i]
        if ($item.Installed) { Move-Item -LiteralPath $item.To -Destination $item.From }
        if ($item.Moved) { Move-Item -LiteralPath $item.Saved -Destination $item.To }
    }
    throw $problem
}
Write-Host 'PASS: Original runtime bytes and all 184 shader files verified after installation.' -ForegroundColor Green
Write-Host 'PASS: Both launcher configurations and INI files unchanged.' -ForegroundColor Green
Write-Host "Previous program files retained for rollback (not a settings backup): $old"
if ($WarmCache) {
    # Reuse compatible original cache files only when the exact core and complete
    # active settings match. No shared writable paths, no overwrites/deletions.
    if ((Hash $original.paths.larpExe) -ne $coreHash -or $originalIniHash -ne $oldIniHash) {
        Write-Warning 'Skipping cache migration because the original core or active settings differ.'
    } else {
        $fromCache = Full $original.paths.cacheDir
        $toCache = Full $cfg.paths.cacheDir
        if ($fromCache -eq $toCache -or $toCache.StartsWith($fromCache + '\',[StringComparison]::OrdinalIgnoreCase) -or
            $fromCache.StartsWith($toCache + '\',[StringComparison]::OrdinalIgnoreCase)) { throw 'Cache paths overlap.' }
        Plain $toCache
        $cacheFolders = @('shaders','pipelines' | Where-Object { Test-Path -LiteralPath (Join-Path $fromCache $_) -PathType Container })
        $bytes = 0L
        foreach ($folder in $cacheFolders) {
            $sourceFolder = Join-Path $fromCache $folder
            $targetFolder = Join-Path $toCache $folder
            Plain $sourceFolder
            Plain $targetFolder
            # Reject junctions rather than traverse them.
            foreach ($root in @($sourceFolder, $targetFolder)) {
                if (-not (Test-Path -LiteralPath $root)) { continue }
                $dirs = New-Object 'System.Collections.Generic.Stack[string]'
                $dirs.Push($root)
                while ($dirs.Count) {
                    $d = $dirs.Pop()
                    foreach ($item in Get-ChildItem -LiteralPath $d -Force) {
                        if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Cache contains reparse point: $($item.FullName)" }
                        if ($item.PSIsContainer) { $dirs.Push($item.FullName) }
                        elseif ($root -eq $sourceFolder) { $bytes += $item.Length }
                    }
                }
            }
        }
        $drive = [IO.DriveInfo]::new([IO.Path]::GetPathRoot($toCache))
        if ($drive.AvailableFreeSpace -lt ($bytes + 2GB)) {
            Write-Warning 'Not enough free disk space for safe cache migration. Existing caches kept.'
        } else {
            foreach ($folder in $cacheFolders) {
                Idle
                & robocopy (Join-Path $fromCache $folder) (Join-Path $toCache $folder) /E /XC /XN /XO /XJ /R:1 /W:1 /NFL /NDL /NP
                if ($LASTEXITCODE -ge 8) { throw "Cache copy reported error $LASTEXITCODE. Existing files were not deleted." }
            }
            Write-Host 'Compatible original cache files copied without overwriting any existing cache file.'
        }
    }
}
Write-Host "Launch ExVodka from: $(Join-Path $dest 'exvodka-launcher.exe')"
