<#
.SYNOPSIS
    Biên dịch toàn bộ dự án Secure Vault Manager (SVM) trên Windows PowerShell.

.DESCRIPTION
    Script biên dịch Rust workspace hoặc từng crate riêng lẻ ở chế độ Debug hoặc Release.

.EXAMPLE
    .\scripts\build.ps1
    .\scripts\build.ps1 -Release
    .\scripts\build.ps1 -AppOnly
    .\scripts\build.ps1 -CliOnly -Release
#>

[CmdletBinding()]
param(
    [Alias("r")]
    [switch]$Release,

    [Alias("d")]
    [switch]$DebugBuild,

    [switch]$AppOnly,
    [switch]$CoreOnly,
    [switch]$CliOnly,
    [switch]$HostOnly,

    [Alias("h")]
    [switch]$Help
)

$ErrorActionPreference = "Stop"

if ($Help) {
    Write-Host @"
Sử dụng: .\scripts\build.ps1 [TÙY CHỌN]

Tùy chọn:
  -Release, -r       Biên dịch ở chế độ tối ưu (Release mode)
  -DebugBuild, -d    Biên dịch ở chế độ kiểm thử (Debug mode - Mặc định)
  -AppOnly           Chỉ biên dịch ứng dụng Desktop (svm, crate svm-desktop)
  -CoreOnly          Chỉ biên dịch Rust Core (svm-core)
  -CliOnly           Chỉ biên dịch công cụ dòng lệnh (svm-cli)
  -HostOnly          Chỉ biên dịch Native Messaging Host (svm-native-host)
  -Help, -h          Hiển thị hướng dẫn này

Ví dụ:
  .\scripts\build.ps1 -Release
  .\scripts\build.ps1 -AppOnly
"@
    exit 0
}

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RootDir = (Resolve-Path (Join-Path $ScriptDir "..")).Path

$BuildType = "Debug"
if ($Release -and -not $DebugBuild) {
    $BuildType = "Release"
}

$Packages = @("--workspace")
if ($AppOnly) {
    $Packages = @("-p", "svm-desktop")
}
elseif ($CoreOnly) {
    $Packages = @("-p", "svm-core")
}
elseif ($CliOnly) {
    $Packages = @("-p", "svm-cli")
}
elseif ($HostOnly) {
    $Packages = @("-p", "svm-native-host")
}

$CargoArgs = @("build") + $Packages
$ProfileDir = "debug"
if ($BuildType -eq "Release") {
    $CargoArgs += "--release"
    $ProfileDir = "release"
}

Write-Host "==> [SVM Build] Bắt đầu biên dịch dự án ở chế độ [$BuildType]..." -ForegroundColor Cyan

Push-Location $RootDir
try {
    & cargo @CargoArgs
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build thất bại với mã lỗi $LASTEXITCODE"
    }
}
finally {
    Pop-Location
}

Write-Host "==> [SVM Build] Hoàn tất thành công! Binaries nằm tại: target\$ProfileDir\" -ForegroundColor Green
