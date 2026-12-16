<#
.SYNOPSIS
    Automated packaging script for Secure Vault Manager on Windows (x64).
    Produces Portable Folder, Inno Setup Installer (.exe), WiX Installer (.msi), and Portable ZIP.

.DESCRIPTION
    1. Builds svm.exe, svm-cli.exe and svm-native-host.exe with Cargo (Release or Debug).
    2. Gathers binaries, assets, and native messaging manifests into dist/secure-vault-manager-2026.12.0-windows-x64.
    3. Compiles Setup Executable (.exe) using Inno Setup.
    4. Compiles Windows Installer (.msi) using WiX Toolset.
    5. Compiles Portable ZIP archive.

.EXAMPLE
    .\package_windows.ps1
    .\package_windows.ps1 -Configuration Debug -Target Inno
#>

[CmdletBinding()]
param(
    [ValidateSet("Release", "Debug", "release", "debug")]
    [string]$Configuration = "Release",

    [ValidateSet("All", "Inno", "Msi", "Portable")]
    [string]$Target = "All",

    [switch]$SkipBuild = $false,

    # Phiên bản đóng gói. Mặc định đọc từ [workspace.package] trong Cargo.toml.
    [string]$Version = "",

    # Báo lỗi (thay vì bỏ qua) khi thiếu Inno Setup / WiX. Dùng trong CI.
    [switch]$Strict = $false
)

$ErrorActionPreference = "Stop"

$AppName = "secure-vault-manager"
$PkgBaseName = "SecureVaultManager"
$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$ProjectRoot = (Resolve-Path "$ScriptDir\..\..").Path
if (-not $Version) {
    $VersionLine = Select-String -Path (Join-Path $ProjectRoot "Cargo.toml") -Pattern '^version = "(.+)"' | Select-Object -First 1
    if (-not $VersionLine) { throw "Cannot read version from Cargo.toml" }
    $Version = $VersionLine.Matches[0].Groups[1].Value
}
# MSI ProductVersion: major <= 255, nên 2026.12.0 -> 26.12.0.
$VersionParts = $Version.Split("-")[0].Split(".")
$MsiVersion = "{0}.{1}.{2}" -f ([int]$VersionParts[0] % 100), [int]$VersionParts[1], [int]$VersionParts[2]
$DistDir = Join-Path $ProjectRoot "dist"
$BundleDir = Join-Path $DistDir "$AppName-$Version-windows-x64"

$ConfigName = if ($Configuration.ToLower() -eq "debug") { "debug" } else { "release" }

Write-Host "====================================================" -ForegroundColor Cyan
Write-Host "  Packaging $AppName v$Version for Windows (x64)" -ForegroundColor Cyan
Write-Host "  Mode: [$($ConfigName.ToUpper())] | Target: [$Target]" -ForegroundColor Cyan
Write-Host "====================================================" -ForegroundColor Cyan

# -----------------------------------------------------------------------------
# 1. Build binaries via Cargo
# -----------------------------------------------------------------------------
if (-not $SkipBuild) {
    Write-Host "`n-> [1/5] Building application ($ConfigName mode)..." -ForegroundColor Yellow
    Set-Location $ProjectRoot
    $CargoArgs = @("build", "--locked", "-p", "svm-desktop", "-p", "svm-cli", "-p", "svm-native-host")
    if ($ConfigName -eq "release") { $CargoArgs += "--release" }
    & cargo @CargoArgs
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
}

$BinDir = Join-Path $ProjectRoot "target\$ConfigName"
$ReleaseBin = Join-Path $BinDir "svm.exe"
$CliBin = Join-Path $BinDir "svm-cli.exe"
$HostBin = Join-Path $BinDir "svm-native-host.exe"

if (-not (Test-Path $ReleaseBin)) {
    throw "Application binary not found: $ReleaseBin"
}

# -----------------------------------------------------------------------------
# 2. Prepare staging bundle directory
# -----------------------------------------------------------------------------
Write-Host "`n-> [2/5] Preparing staging directory: $BundleDir" -ForegroundColor Yellow
if (Test-Path $BundleDir) {
    Remove-Item -Path $BundleDir -Recurse -Force
}
New-Item -ItemType Directory -Path $BundleDir -Force | Out-Null
New-Item -ItemType Directory -Path (Join-Path $BundleDir "native-messaging") -Force | Out-Null
New-Item -ItemType Directory -Path $DistDir -Force | Out-Null

# -----------------------------------------------------------------------------
# 3. Copy application binaries, configs, and assets
# -----------------------------------------------------------------------------
Write-Host "`n-> [3/5] Copying executables and assets..." -ForegroundColor Yellow
Copy-Item $ReleaseBin -Destination $BundleDir
if (Test-Path $CliBin) { Copy-Item $CliBin -Destination $BundleDir }
if (Test-Path $HostBin) { Copy-Item $HostBin -Destination $BundleDir }

Copy-Item (Join-Path $ScriptDir "svm.ico") -Destination $BundleDir -ErrorAction SilentlyContinue
Copy-Item (Join-Path $ProjectRoot "README.md") -Destination $BundleDir -ErrorAction SilentlyContinue

# Generate Native Messaging manifests from the shared templates.
# Trên Windows, "path" tương đối được tính từ thư mục chứa manifest (native-messaging\),
# nên host nằm ở thư mục cha.
$NmDir = Join-Path $ProjectRoot "packaging\native-messaging"
$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)
foreach ($Browser in @("chrome", "firefox")) {
    $Template = [System.IO.File]::ReadAllText((Join-Path $NmDir "$Browser.json.in"))
    $Manifest = $Template.Replace("@SVM_NATIVE_HOST_PATH@", "..\\svm-native-host.exe")
    [System.IO.File]::WriteAllText((Join-Path $BundleDir "native-messaging\$Browser.json"), $Manifest, $Utf8NoBom)
}
Copy-Item (Join-Path $ProjectRoot "LICENSE") -Destination (Join-Path $BundleDir "LICENSE.txt") -ErrorAction SilentlyContinue
Copy-Item (Join-Path $ProjectRoot "packaging\THIRD-PARTY-NOTICES.txt") -Destination $BundleDir -ErrorAction SilentlyContinue

# -----------------------------------------------------------------------------
# 4. Build Inno Setup Installer (.exe)
# -----------------------------------------------------------------------------
if ($Target -eq "All" -or $Target -eq "Inno") {
    Write-Host "`n-> [4/5] Building Inno Setup Installer (.exe)..." -ForegroundColor Yellow
    $IsccCmd = $null
    if (Get-Command iscc -ErrorAction SilentlyContinue) { $IsccCmd = "iscc" }
    elseif (Test-Path "C:\Program Files (x86)\Inno Setup 6\ISCC.exe") { $IsccCmd = "C:\Program Files (x86)\Inno Setup 6\ISCC.exe" }
    elseif (Test-Path "C:\Program Files\Inno Setup 6\ISCC.exe") { $IsccCmd = "C:\Program Files\Inno Setup 6\ISCC.exe" }

    if ($IsccCmd) {
        $IssFile = Join-Path $ScriptDir "svm.iss"
        & $IsccCmd "/Q" "/DSourceBundleDir=$BundleDir" "/DMyAppVersion=$Version" "/DOutputDir=$DistDir" $IssFile
        if ($LASTEXITCODE -ne 0) { throw "Inno Setup compilation failed" }
        Write-Host "       ✓ Generated: $DistDir\$PkgBaseName-$Version-Setup.exe" -ForegroundColor Green
    } elseif ($Strict) {
        throw "Inno Setup (ISCC.exe) not found"
    } else {
        Write-Host "   [!] Inno Setup (ISCC.exe) not found. Skipping .exe installer." -ForegroundColor DarkYellow
    }
}

# -----------------------------------------------------------------------------
# 5. Build WiX Toolset Installer (.msi)
# -----------------------------------------------------------------------------
if ($Target -eq "All" -or $Target -eq "Msi") {
    Write-Host "`n-> [5/5] Building WiX Toolset Installer (.msi)..." -ForegroundColor Yellow
    $MsiOutput = Join-Path $DistDir "$PkgBaseName-$Version-windows-x64.msi"
    $WxsFile = Join-Path $ScriptDir "svm.wxs"

    if (Get-Command wix -ErrorAction SilentlyContinue) {
        # svm.wxs dùng schema WiX v4+ (wix build); WiX v3 (candle/light) không còn được hỗ trợ.
        & wix build -arch x64 $WxsFile -d "SourceDir=$BundleDir" -d "ProductVersion=$MsiVersion" -o $MsiOutput
        if ($LASTEXITCODE -ne 0) { throw "WiX build failed" }
        Remove-Item ($MsiOutput -replace '\.msi$', '.wixpdb') -Force -ErrorAction SilentlyContinue
        Write-Host "       ✓ Generated: $MsiOutput" -ForegroundColor Green
    } elseif ($Strict) {
        throw "WiX Toolset v4+ (wix) not found"
    } else {
        Write-Host "   [!] WiX Toolset v4+ (wix) not found. Skipping .msi installer." -ForegroundColor DarkYellow
    }
}

# -----------------------------------------------------------------------------
# 6. Build Portable ZIP Archive (.zip)
# -----------------------------------------------------------------------------
if ($Target -eq "All" -or $Target -eq "Portable") {
    Write-Host "`n-> Creating Portable ZIP Archive (.zip)..." -ForegroundColor Yellow
    $ZipOutput = Join-Path $DistDir "$PkgBaseName-$Version-windows-x64-portable.zip"
    Compress-Archive -Path "$BundleDir\*" -DestinationPath $ZipOutput -Force
    if (Test-Path $ZipOutput) {
        Write-Host "       ✓ Generated: $ZipOutput" -ForegroundColor Green
    }
}

Write-Host "`n====================================================" -ForegroundColor Cyan
Write-Host "✓ Windows Packaging Complete!" -ForegroundColor Cyan
Write-Host "  Artifacts located in: $DistDir" -ForegroundColor Cyan
Write-Host "====================================================" -ForegroundColor Cyan
Get-ChildItem -Path $DistDir -Filter "*windows*" | Select-Object Name, Length
Get-ChildItem -Path $DistDir -Filter "*Setup.exe" | Select-Object Name, Length
Get-ChildItem -Path $DistDir -Filter "*.msi" | Select-Object Name, Length
