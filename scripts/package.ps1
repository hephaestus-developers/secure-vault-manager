<#
.SYNOPSIS
    Universal packaging dispatcher for Windows PowerShell.

.EXAMPLE
    .\scripts\package.ps1
    .\scripts\package.ps1 -Configuration Debug -Target Portable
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
Sử dụng: .\scripts\package.ps1 [TÙY CHỌN ĐÓNG GÓI WINDOWS]

Gọi packaging\windows\package_windows.ps1 (hoặc build-windows.ps1) và tự động sinh SHA256SUMS + release-manifest.json.
"@
    exit 0
}

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$ProjectRoot = (Resolve-Path (Join-Path $ScriptDir "..")).Path

$PackagePs1 = Join-Path $ProjectRoot "packaging\windows\package_windows.ps1"
$BuildPs1 = Join-Path $ProjectRoot "packaging\windows\build-windows.ps1"

Push-Location $ProjectRoot
try {
    if (Test-Path $PackagePs1) {
        & $PackagePs1 @ExtraArgs
    }
    elseif (Test-Path $BuildPs1) {
        & $BuildPs1 @ExtraArgs
    }
    else {
        throw "Không tìm thấy script đóng gói Windows trong packaging\windows\"
    }

    $GenManifestPs1 = Join-Path $ScriptDir "generate-manifest.ps1"
    if (Test-Path $GenManifestPs1) {
        & $GenManifestPs1
    }
}
finally {
    Pop-Location
}
