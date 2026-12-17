<#
.SYNOPSIS
    Kiểm tra tĩnh (linter & static analysis) cho toàn bộ dự án trên Windows PowerShell.

.EXAMPLE
    .\scripts\lint.ps1
#>

[CmdletBinding()]
param(
    [Alias("h")]
    [switch]$Help
)

$ErrorActionPreference = "Stop"

if ($Help) {
    Write-Host @"
Sử dụng: .\scripts\lint.ps1

Kiểm tra:
  1. format.ps1 -Check
  2. cargo clippy --workspace --all-targets -- -D warnings
  3. cargo doc --workspace --no-deps
  4. cargo-deny (nếu có)
  5. oxlint cho Browser Extension (nếu có)
"@
    exit 0
}

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RootDir = (Resolve-Path (Join-Path $ScriptDir "..")).Path

Push-Location $RootDir
try {
    Write-Host "==> [SVM Lint] Kiểm tra định dạng mã nguồn (format check)..." -ForegroundColor Cyan
    & (Join-Path $ScriptDir "format.ps1") -Check

    Write-Host "==> [SVM Lint] Kiểm tra mã nguồn Rust bằng Clippy..." -ForegroundColor Cyan
    & cargo clippy --workspace --all-targets -- -D warnings
    if ($LASTEXITCODE -ne 0) {
        throw "cargo clippy thất bại với mã lỗi $LASTEXITCODE"
    }

    Write-Host "==> [SVM Lint] Kiểm tra tài liệu Rustdoc..." -ForegroundColor Cyan
    & cargo doc --workspace --no-deps
    if ($LASTEXITCODE -ne 0) {
        throw "cargo doc thất bại với mã lỗi $LASTEXITCODE"
    }

    Write-Host "==> [SVM Lint] Kiểm tra phụ thuộc và bản quyền (cargo-deny nếu có)..." -ForegroundColor Cyan
    if (Get-Command cargo-deny -ErrorAction SilentlyContinue) {
        try {
            & cargo-deny check 2>$null
            if ($LASTEXITCODE -ne 0) {
                & cargo-deny --offline check 2>$null
            }
        }
        catch {
            # Bỏ qua lỗi mạng/offline tương tự lint.sh
        }
    }
    else {
        Write-Host "  [Bỏ qua] cargo-deny chưa được cài đặt." -ForegroundColor Yellow
    }

    Write-Host "==> [SVM Lint] Kiểm tra mã nguồn Extension Web/TS bằng oxlint..." -ForegroundColor Cyan
    $ExtDir = Join-Path $RootDir "extension"
    $LocalOxlintCmd = Join-Path $ExtDir "node_modules\.bin\oxlint.cmd"
    $LocalOxlint = Join-Path $ExtDir "node_modules\.bin\oxlint"
    $HasLocalOxlint = (Test-Path $LocalOxlintCmd) -or (Test-Path $LocalOxlint)
    $PnpmCmd = Get-Command pnpm -ErrorAction SilentlyContinue
    $GlobalOxlint = Get-Command oxlint -ErrorAction SilentlyContinue

    if ($HasLocalOxlint -and $PnpmCmd) {
        try {
            & pnpm --dir $ExtDir lint
        }
        catch {
            # Giữ hành vi non-blocking tương tự lint.sh
        }
    }
    elseif ($HasLocalOxlint) {
        $OxlintBin = if (Test-Path $LocalOxlintCmd) { $LocalOxlintCmd } else { $LocalOxlint }
        Push-Location $ExtDir
        try {
            & $OxlintBin --deny-warnings src scripts
        }
        catch { }
        finally {
            Pop-Location
        }
    }
    elseif ($GlobalOxlint) {
        Push-Location $ExtDir
        try {
            & oxlint --deny-warnings src scripts
        }
        catch { }
        finally {
            Pop-Location
        }
    }
    else {
        Write-Host "  [Bỏ qua] Chưa cài đặt oxlint cho extension." -ForegroundColor Yellow
    }
}
finally {
    Pop-Location
}

Write-Host "==> [SVM Lint] Kiểm tra tĩnh hoàn tất!" -ForegroundColor Green
