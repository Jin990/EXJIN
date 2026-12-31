<#
.SYNOPSIS
    Validates optional EXJIN lighting shader variants on Windows using DXC and dxil.dll.
.DESCRIPTION
    Checks DXC and dxil.dll availability/versions (never mutates pinned v0.7.2 shaders/replace/**),
    optionally compiles candidate HLSL variants in -ShaderDir into -OutDir, validates each DXIL
    output with dxil.dll via dxc -Qstrip_debug / validation, and writes a SHA-256 manifest
    matching crates/larp-gpu/src/exjin/lighting_variant.rs.
.EXAMPLE
    pwsh -File scripts/validate-exjin-lighting-shaders.ps1 -DryRun
.EXAMPLE
    pwsh -File scripts/validate-exjin-lighting-shaders.ps1 -ShaderDir .\variants -OutDir .\out\lighting-dxil -ExpectedDxcVersion "1.8"
#>
[CmdletBinding()]
param(
    [string]$ShaderDir = "",
    [string]$OutDir = "",
    [string]$ExpectedDxcVersion = "",
    [switch]$DryRun
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

function Find-DxcTool {
    if ($env:DXC -and (Test-Path -LiteralPath $env:DXC)) {
        return (Resolve-Path -LiteralPath $env:DXC).Path
    }
    $cmd = Get-Command -Name "dxc.exe" -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($cmd) { return $cmd.Source }

    $candidates = @()
    if ($env:ProgramFiles) {
        $kits = Join-Path ${env:ProgramFiles(x86)} "Windows Kits\10\bin"
        if (Test-Path -LiteralPath $kits) {
            $candidates += Get-ChildItem -LiteralPath $kits -Directory |
                Sort-Object Name -Descending |
                ForEach-Object { Join-Path $_.FullName "x64\dxc.exe" }
        }
    }
    if ($env:VULKAN_SDK) {
        $candidates += Join-Path $env:VULKAN_SDK "Bin\dxc.exe"
    }
    foreach ($p in $candidates) {
        if (Test-Path -LiteralPath $p) { return $p }
    }
    throw "dxc.exe not found. Set DXC, install the Windows 10/11 SDK, or install the Vulkan SDK."
}

$dxc = Find-DxcTool
$dxcDir = Split-Path -Parent $dxc
$dxilDll = Join-Path $dxcDir "dxil.dll"
if (-not (Test-Path -LiteralPath $dxilDll)) {
    throw "dxil.dll not found alongside dxc.exe at '$dxilDll'. Unsigned DXIL cannot be validated."
}

$dxcVersionLine = (& $dxc --version 2>&1 | Select-Object -First 1)
$dxilFileVer = (Get-Item -LiteralPath $dxilDll).VersionInfo.FileVersion
Write-Host "DXC:      $dxc"
Write-Host "Version:  $dxcVersionLine"
Write-Host "dxil.dll: $dxilDll ($dxilFileVer)"

if ($ExpectedDxcVersion -and ($dxcVersionLine -notmatch [regex]::Escape($ExpectedDxcVersion))) {
    throw "DXC version '$dxcVersionLine' does not match required '$ExpectedDxcVersion'."
}

if ($DryRun -or -not $ShaderDir) {
    Write-Host "DryRun/preflight complete. No pinned shader files or caches were modified."
    exit 0
}

if (-not (Test-Path -LiteralPath $ShaderDir -PathType Container)) {
    throw "ShaderDir does not exist: $ShaderDir"
}
if (-not $OutDir) {
    throw "-OutDir is required when compiling variants from -ShaderDir."
}
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

$allowedControls = @(
    "bloom_intensity",
    "glare_intensity",
    "lens_flare_intensity",
    "light_scattering_intensity",
    "volumetric_fog_intensity"
)

$entries = @()
$hlslFiles = Get-ChildItem -LiteralPath $ShaderDir -Filter "*.hlsl" -File | Sort-Object Name
if ($hlslFiles.Count -eq 0) {
    throw "No *.hlsl variant files found in $ShaderDir"
}

foreach ($file in $hlslFiles) {
    $stem = [System.IO.Path]::GetFileNameWithoutExtension($file.Name)
    $control = $allowedControls | Where-Object { $stem.StartsWith($_) } | Select-Object -First 1
    if (-not $control) {
        throw "Skipping unrecognized variant '$($file.Name)'. Prefix must match one of: $($allowedControls -join ', ')"
    }
    $profile = if ($stem -match "_cs$" -or $file.Name -match "^CS_") { "cs_6_0" } else { "ps_6_0" }
    $outFile = Join-Path $OutDir "$stem.dxil"
    & $dxc -T $profile -E main -O3 -enable-16bit-types -Fo $outFile $file.FullName
    if ($LASTEXITCODE -ne 0) {
        throw "DXC compilation/validation failed for $($file.Name) (exit $LASTEXITCODE)."
    }
    $sha = (Get-FileHash -LiteralPath $outFile -Algorithm SHA256).Hash.ToLowerInvariant()
    $entries += [ordered]@{
        control = $control
        file = $file.Name
        profile = $profile
        dxcVersion = "$dxcVersionLine"
        dxilVersion = "$dxilFileVer"
        dxilValidated = $true
        variantSha256 = $sha
    }
    Write-Host "OK: $stem ($profile) sha256=$sha"
}

$manifestPath = Join-Path $OutDir "lighting-variants.manifest.json"
[ordered]@{
    schema = "exjin.lighting.variants.v1"
    generatedUtc = (Get-Date).ToUniversalTime().ToString("o")
    dxcVersion = "$dxcVersionLine"
    dxilVersion = "$dxilFileVer"
    variants = $entries
} | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $manifestPath -Encoding UTF8

Write-Host "Wrote manifest: $manifestPath ($($entries.Count) validated variant(s))."
