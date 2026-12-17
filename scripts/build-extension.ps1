<#
.SYNOPSIS
    Đóng gói WebExtension (MV3) cho Chrome/Firefox và nén file ZIP trên Windows PowerShell.

.EXAMPLE
    .\scripts\build-extension.ps1
#>

[CmdletBinding()]
param(
    [Alias("h")]
    [switch]$Help
)

$ErrorActionPreference = "Stop"

if ($Help) {
    Write-Host @"
Sử dụng: .\scripts\build-extension.ps1

Biên dịch TypeScript, đồng bộ assets cho Chrome/Firefox và nén các file .zip vào extension\dist\.
"@
    exit 0
}

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RootDir = (Resolve-Path (Join-Path $ScriptDir "..")).Path
$ExtDir = Join-Path $RootDir "extension"
$DistDir = Join-Path $ExtDir "dist"

Write-Host "==> [SVM Extension] Bắt đầu đóng gói Browser Extension (MV3)..." -ForegroundColor Cyan

if (-not (Test-Path $ExtDir)) {
    Write-Host "Thông báo: Thư mục extension/ chưa được khởi tạo." -ForegroundColor Yellow
    exit 0
}

if (-not (Get-Command node -ErrorAction SilentlyContinue)) {
    Write-Error "Lỗi: Node.js chưa được cài đặt. Vui lòng cài Node.js để build extension."
    exit 1
}

Push-Location $ExtDir
try {
    & node --no-warnings scripts/build.mjs
    if ($LASTEXITCODE -ne 0) { throw "scripts/build.mjs thất bại với mã lỗi $LASTEXITCODE" }

    & node --no-warnings scripts/post-build.js
    if ($LASTEXITCODE -ne 0) { throw "scripts/post-build.js thất bại với mã lỗi $LASTEXITCODE" }

    Write-Host "==> [SVM Extension] Biên dịch extension thành công (dist\chrome & dist\firefox)!" -ForegroundColor Green
}
finally {
    Pop-Location
}

Write-Host "==> [SVM Extension] Bắt đầu nén các gói phân phối (.zip) vào extension\dist\..." -ForegroundColor Cyan

Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem

function New-ZipFromDirectory {
    param(
        [string]$SourceDir,
        [string]$ZipPath,
        [string[]]$ExcludeDirs = @(),
        [string[]]$ExcludeExtensions = @()
    )

    if (Test-Path $ZipPath) {
        Remove-Item -Path $ZipPath -Force
    }

    $SourceDirResolved = (Resolve-Path $SourceDir).Path.TrimEnd("\", "/")
    $ZipArchive = [System.IO.Compression.ZipFile]::Open($ZipPath, [System.IO.Compression.ZipArchiveMode]::Create)
    try {
        $Files = Get-ChildItem -Path $SourceDirResolved -Recurse -File -Force
        foreach ($File in $Files) {
            $RelPath = $File.FullName.Substring($SourceDirResolved.Length + 1)
            $RelPosix = $RelPath -replace "\\", "/"

            $Segments = $RelPosix.Split("/")
            $Skip = $false
            foreach ($ExDir in $ExcludeDirs) {
                if ($Segments -contains $ExDir) {
                    $Skip = $true
                    break
                }
            }
            if ($Skip) { continue }

            foreach ($ExExt in $ExcludeExtensions) {
                if ($File.Name.EndsWith($ExExt, [System.StringComparison]::OrdinalIgnoreCase)) {
                    $Skip = $true
                    break
                }
            }
            if ($Skip) { continue }

            [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                $ZipArchive,
                $File.FullName,
                $RelPosix,
                [System.IO.Compression.CompressionLevel]::Optimal
            ) | Out-Null
        }
    }
    finally {
        $ZipArchive.Dispose()
    }
}

$ChromeDir = Join-Path $DistDir "chrome"
$FirefoxDir = Join-Path $DistDir "firefox"

if (Test-Path $ChromeDir) {
    $ChromeZip = Join-Path $DistDir "secure-vault-manager-chrome.zip"
    New-ZipFromDirectory -SourceDir $ChromeDir -ZipPath $ChromeZip
    $SizeKb = [math]::Floor((Get-Item $ChromeZip).Length / 1024)
    Write-Host "    + Đã tạo: dist\secure-vault-manager-chrome.zip ($SizeKb KB)"
}

if (Test-Path $FirefoxDir) {
    $FirefoxZip = Join-Path $DistDir "secure-vault-manager-firefox.zip"
    New-ZipFromDirectory -SourceDir $FirefoxDir -ZipPath $FirefoxZip
    $SizeKb = [math]::Floor((Get-Item $FirefoxZip).Length / 1024)
    Write-Host "    + Đã tạo: dist\secure-vault-manager-firefox.zip ($SizeKb KB)"
}

$SourceZip = Join-Path $DistDir "extension-source-code.zip"
New-ZipFromDirectory -SourceDir $ExtDir -ZipPath $SourceZip `
    -ExcludeDirs @("dist", "node_modules", ".git", "__pycache__") `
    -ExcludeExtensions @(".zip", ".tar.gz")
$SourceSizeKb = [math]::Floor((Get-Item $SourceZip).Length / 1024)
Write-Host "    + Đã tạo: dist\extension-source-code.zip ($SourceSizeKb KB)"

Write-Host "==> [SVM Extension] Hoàn tất toàn bộ quy trình đóng gói Extension!" -ForegroundColor Green
