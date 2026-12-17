<#
.SYNOPSIS
    Chạy bộ kiểm thử toàn hệ thống Secure Vault Manager (SVM) trên Windows PowerShell.

.EXAMPLE
    .\scripts\test.ps1
    .\scripts\test.ps1 -- --nocapture
#>

[CmdletBinding()]
param(
    [Alias("h")]
    [switch]$Help,

    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$ExtraArgs
)

$ErrorActionPreference = "Stop"

if ($Help) {
    Write-Host @"
Sử dụng: .\scripts\test.ps1 [TÙY CHỌN CARGO TEST]

Ví dụ:
  .\scripts\test.ps1
  .\scripts\test.ps1 -p svm-crypto
  .\scripts\test.ps1 -- --nocapture
"@
    exit 0
}

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RootDir = (Resolve-Path (Join-Path $ScriptDir "..")).Path

Write-Host "==> [SVM Test] Bắt đầu chạy bộ kiểm thử toàn dự án..." -ForegroundColor Cyan

Push-Location $RootDir
try {
    Write-Host "==> [Cargo Test] Chạy Unit Tests và Doc Tests trong Rust Workspace..." -ForegroundColor Yellow
    $UnitArgs = @("test", "--workspace", "--all-targets")
    if ($ExtraArgs) { $UnitArgs += $ExtraArgs }
    & cargo @UnitArgs
    if ($LASTEXITCODE -ne 0) {
        throw "cargo test --all-targets thất bại với mã lỗi $LASTEXITCODE"
    }

    Write-Host "==> [Doc Test] Kiểm tra tính hợp lệ của tài liệu Rustdoc..." -ForegroundColor Yellow
    $DocArgs = @("test", "--workspace", "--doc")
    if ($ExtraArgs) { $DocArgs += $ExtraArgs }
    & cargo @DocArgs
    if ($LASTEXITCODE -ne 0) {
        throw "cargo test --doc thất bại với mã lỗi $LASTEXITCODE"
    }
}
finally {
    Pop-Location
}

Write-Host "==> [SVM Test] Toàn bộ bài kiểm thử đã hoàn thành thành công!" -ForegroundColor Green
