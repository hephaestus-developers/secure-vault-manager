<#
.SYNOPSIS
    Generates SHA256SUMS and release-manifest.json for all dist/ artifacts on Windows PowerShell.

.EXAMPLE
    .\scripts\generate-manifest.ps1
#>

[CmdletBinding()]
param(
    [Alias("h")]
    [switch]$Help
)

$ErrorActionPreference = "Stop"

if ($Help) {
    Write-Host @"
Sử dụng: .\scripts\generate-manifest.ps1

Sinh tệp dist\SHA256SUMS và dist\release-manifest.json cho toàn bộ artifact trong dist\.
"@
    exit 0
}

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$ProjectRoot = (Resolve-Path (Join-Path $ScriptDir "..")).Path
$DistDir = Join-Path $ProjectRoot "dist"

if (-not (Test-Path $DistDir)) {
    exit 0
}

$AppName = "secure-vault-manager"
$Version = "2026.12.0"

$CargoToml = Join-Path $ProjectRoot "Cargo.toml"
if (Test-Path $CargoToml) {
    $VersionLine = Select-String -Path $CargoToml -Pattern '^version = "(.+)"' | Select-Object -First 1
    if ($VersionLine) {
        $Version = $VersionLine.Matches[0].Groups[1].Value
    }
}

$GitCommit = "unknown"
if (Get-Command git -ErrorAction SilentlyContinue) {
    try {
        $GitOut = & git -C $ProjectRoot rev-parse --short HEAD 2>$null
        if ($LASTEXITCODE -eq 0 -and $GitOut) {
            $GitCommit = ($GitOut | Select-Object -First 1).Trim()
        }
    }
    catch { }
}

$BuildTime = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")

Write-Host "==> [Checksums] Generating dist\SHA256SUMS..." -ForegroundColor Cyan

$SumsPath = Join-Path $DistDir "SHA256SUMS"
$ManifestPath = Join-Path $DistDir "release-manifest.json"
Remove-Item -Path $SumsPath, $ManifestPath -Force -ErrorAction SilentlyContinue

$Artifacts = Get-ChildItem -Path $DistDir -File |
    Where-Object {
        -not $_.Name.StartsWith(".") -and
        $_.Name -ne "SHA256SUMS" -and
        $_.Name -ne "release-manifest.json"
    } |
    Sort-Object Name

if (-not $Artifacts -or $Artifacts.Count -eq 0) {
    Write-Host "    [i] No artifacts found in dist\ to hash."
    exit 0
}

$SumLines = @()
$ManifestArtifacts = @()

foreach ($Artifact in $Artifacts) {
    $Sha = (Get-FileHash -Path $Artifact.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    $SumLines += "$Sha  $($Artifact.Name)"
    $ManifestArtifacts += [ordered]@{
        filename  = $Artifact.Name
        sizeBytes = [int64]$Artifact.Length
        sha256    = $Sha
    }
}

$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)
[System.IO.File]::WriteAllText($SumsPath, (($SumLines -join "`n") + "`n"), $Utf8NoBom)
Write-Host "    + Generated SHA256SUMS for $($Artifacts.Count) files." -ForegroundColor Green

Write-Host "==> [Manifest] Generating dist\release-manifest.json..." -ForegroundColor Cyan

$ManifestObj = [ordered]@{
    appName        = $AppName
    version        = $Version
    gitCommit      = $GitCommit
    buildTimestamp = $BuildTime
    artifacts      = $ManifestArtifacts
}

$ManifestJson = ($ManifestObj | ConvertTo-Json -Depth 4) + "`n"
[System.IO.File]::WriteAllText($ManifestPath, $ManifestJson, $Utf8NoBom)
Write-Host "    + Generated release-manifest.json successfully." -ForegroundColor Green
