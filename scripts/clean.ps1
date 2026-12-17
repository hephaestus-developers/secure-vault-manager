<#
.SYNOPSIS
    Dọn dẹp các tệp build, cache và artifact sinh ra trong quá trình phát triển.

.EXAMPLE
    .\scripts\clean.ps1
#>

[CmdletBinding()]
param(
    [Alias("h")]
    [switch]$Help
)

$ErrorActionPreference = "Stop"

if ($Help) {
    Write-Host @"
Sử dụng: .\scripts\clean.ps1

Dọn dẹp cargo target, build/, dist/, target/ và các thư viện động tạm.
"@
    exit 0
}

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RootDir = (Resolve-Path (Join-Path $ScriptDir "..")).Path

Push-Location $RootDir
try {
    Write-Host "==> [SVM Clean] Dọn dẹp các artifact biên dịch..." -ForegroundColor Cyan

    if (Get-Command cargo -ErrorAction SilentlyContinue) {
        Write-Host "  - Cargo clean..."
        try {
            & cargo clean 2>$null
        }
        catch { }
    }

    foreach ($Dir in @("build", "dist", "target")) {
        $FullPath = Join-Path $RootDir $Dir
        if (Test-Path $FullPath) {
            Write-Host "  - Xóa $Dir/..."
            Remove-Item -Path $FullPath -Recurse -Force -ErrorAction SilentlyContinue
        }
    }

    $PackagingLinux = Join-Path $RootDir "packaging\linux"
    if (Test-Path $PackagingLinux) {
        Get-ChildItem -Path $PackagingLinux -Force -ErrorAction SilentlyContinue |
            Where-Object { $_.Name -like ".rpmbuild*" -or $_.Name -like "deb-staging*" -or $_.Name -like "AppDir*" } |
            Remove-Item -Recurse -Force -ErrorAction SilentlyContinue
    }

    # Xóa các tệp thư viện động rải rác (tối đa độ sâu 3, loại trừ .git)
    $MaxDepthDirs = @($RootDir)
    $Depth1 = Get-ChildItem -Path $RootDir -Directory -ErrorAction SilentlyContinue | Where-Object { $_.Name -ne ".git" }
    $MaxDepthDirs += $Depth1
    foreach ($D1 in $Depth1) {
        $Depth2 = Get-ChildItem -Path $D1.FullName -Directory -ErrorAction SilentlyContinue | Where-Object { $_.Name -ne ".git" }
        $MaxDepthDirs += $Depth2
    }

    foreach ($D in $MaxDepthDirs) {
        Get-ChildItem -Path $D.FullName -File -ErrorAction SilentlyContinue |
            Where-Object { $_.Extension -in @(".so", ".dylib", ".dll") } |
            Remove-Item -Force -ErrorAction SilentlyContinue
    }
}
finally {
    Pop-Location
}

Write-Host "==> [SVM Clean] Dọn dẹp hoàn tất!" -ForegroundColor Green
