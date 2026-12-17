<#
.SYNOPSIS
    Tự động định dạng mã nguồn Rust và Web/TS trên Windows PowerShell.

.EXAMPLE
    .\scripts\format.ps1
    .\scripts\format.ps1 -Check
#>

[CmdletBinding()]
param(
    [switch]$Check,

    [Alias("h")]
    [switch]$Help
)

$ErrorActionPreference = "Stop"

if ($Help) {
    Write-Host @"
Sử dụng: .\scripts\format.ps1 [TÙY CHỌN]

Tùy chọn:
  -Check     Kiểm tra định dạng mà không chỉnh sửa file
  -Help, -h  Hiển thị hướng dẫn này
"@
    exit 0
}

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RootDir = (Resolve-Path (Join-Path $ScriptDir "..")).Path

Push-Location $RootDir
try {
    Write-Host "==> [SVM Format] Định dạng mã nguồn Rust (rustfmt)..." -ForegroundColor Cyan
    if ($Check) {
        & cargo fmt --all -- --check
    }
    else {
        & cargo fmt --all
    }
    if ($LASTEXITCODE -ne 0) {
        throw "cargo fmt thất bại với mã lỗi $LASTEXITCODE"
    }

    Write-Host "==> [SVM Format] Định dạng mã nguồn Web/TS (prettier)..." -ForegroundColor Cyan
    $PrettierBin = $null
    $LocalPrettierCmd = Join-Path $RootDir "extension\node_modules\.bin\prettier.cmd"
    $LocalPrettier = Join-Path $RootDir "extension\node_modules\.bin\prettier"

    if (Test-Path $LocalPrettierCmd) {
        $PrettierBin = $LocalPrettierCmd
    }
    elseif (Test-Path $LocalPrettier) {
        $PrettierBin = $LocalPrettier
    }
    else {
        $GlobalPrettier = Get-Command prettier -ErrorAction SilentlyContinue
        if ($GlobalPrettier) {
            $PrettierBin = $GlobalPrettier.Source
        }
    }

    if ($PrettierBin) {
        $PrettierTargets = @(
            "extension/src/**/*.{ts,tsx,js,mjs,css,html}",
            "extension/scripts/**/*.{js,mjs}",
            "extension/*.{json,md,html}"
        )
        $PrettierMode = if ($Check) { "--check" } else { "--write" }
        try {
            & $PrettierBin $PrettierMode @PrettierTargets 2>$null
        }
        catch {
            # Giữ hành vi tương tự format.sh (không làm hỏng luồng nếu pattern không khớp)
        }
    }
    else {
        Write-Host "  [Bỏ qua] prettier chưa được cài đặt trong extension." -ForegroundColor Yellow
    }
}
finally {
    Pop-Location
}

Write-Host "==> [SVM Format] Hoàn tất định dạng mã nguồn!" -ForegroundColor Green
