<#
.SYNOPSIS
    Khởi chạy ứng dụng Desktop, CLI hoặc Native Host của SVM trên Windows PowerShell.

.EXAMPLE
    .\scripts\run.ps1
    .\scripts\run.ps1 -App -Release
    .\scripts\run.ps1 -Cli -- --help
    .\scripts\run.ps1 -Cli -- vault list
    .\scripts\run.ps1 -NativeHost
#>

[CmdletBinding()]
param(
    [switch]$App,
    [switch]$Cli,

    [Alias("Host")]
    [switch]$NativeHost,

    [Alias("r")]
    [switch]$Release,

    [Alias("d")]
    [switch]$DebugBuild,

    [Alias("h")]
    [switch]$Help,

    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$ExtraArgs
)

$ErrorActionPreference = "Stop"

if ($Help) {
    Write-Host @"
Sử dụng: .\scripts\run.ps1 [TÙY CHỌN] [-- CÁC THAM SỐ TRUYỀN VÀO APP]

Tùy chọn:
  -App               Khởi chạy ứng dụng Desktop (Mặc định)
  -Cli               Khởi chạy công cụ dòng lệnh svm-cli
  -NativeHost        Khởi chạy tiến trình svm-native-host
  -Release, -r       Chạy phiên bản Release
  -DebugBuild, -d    Chạy phiên bản Debug (Mặc định)
  -Help, -h          Hiển thị hướng dẫn này

Ví dụ:
  .\scripts\run.ps1
  .\scripts\run.ps1 -Cli -- --help
  .\scripts\run.ps1 -Release
"@
    exit 0
}

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RootDir = (Resolve-Path (Join-Path $ScriptDir "..")).Path

$Package = "svm-desktop"
$Bin = "svm"
if ($Cli) {
    $Package = "svm-cli"
    $Bin = "svm-cli"
}
elseif ($NativeHost) {
    $Package = "svm-native-host"
    $Bin = "svm-native-host"
}

$CargoArgs = @("run", "-p", $Package, "--bin", $Bin)
if ($Release -and -not $DebugBuild) {
    $CargoArgs += "--release"
}

if ($ExtraArgs -and $ExtraArgs.Count -gt 0) {
    $CargoArgs += "--"
    $CargoArgs += $ExtraArgs
}

$ExtraDisplay = if ($ExtraArgs) { $ExtraArgs -join " " } else { "" }
Write-Host "==> [SVM Run] Thực thi: $Bin $ExtraDisplay" -ForegroundColor Cyan

Push-Location $RootDir
try {
    & cargo @CargoArgs
    if ($LASTEXITCODE -ne 0) {
        exit $LASTEXITCODE
    }
}
finally {
    Pop-Location
}
