<#
.SYNOPSIS
    Cài đặt Native Messaging Host manifest và Windows Registry cho trình duyệt khi phát triển.

.EXAMPLE
    .\scripts\install-native-host.ps1
    .\scripts\install-native-host.ps1 -CustomChromeId "abcdefghijklmnopqrstuvwxyzabcdef"
#>

[CmdletBinding()]
param(
    [Parameter(Position = 0)]
    [string]$CustomChromeId = "",

    [Alias("h")]
    [switch]$Help
)

$ErrorActionPreference = "Stop"

if ($Help) {
    Write-Host @"
Sử dụng: .\scripts\install-native-host.ps1 [CUSTOM_CHROME_ID]

Tùy chọn:
  -CustomChromeId    Bổ sung Extension ID cục bộ (khi Load unpacked trong Chrome/Edge/Brave)
  -Help, -h          Hiển thị hướng dẫn này

Ví dụ:
  .\scripts\install-native-host.ps1
  .\scripts\install-native-host.ps1 -CustomChromeId "abcdefghijklmnopqrstuvwxyzabcdef"
"@
    exit 0
}

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RootDir = (Resolve-Path (Join-Path $ScriptDir "..")).Path

$HostName = "io.hephaestus.secure_vault_manager"
$HostBin = $null

$Candidates = @(
    (Join-Path $RootDir "target\release\svm-native-host.exe"),
    (Join-Path $RootDir "target\debug\svm-native-host.exe")
)

foreach ($Candidate in $Candidates) {
    if (Test-Path $Candidate) {
        $HostBin = (Resolve-Path $Candidate).Path
        break
    }
}

if (-not $HostBin) {
    Write-Error "Lỗi: Binary svm-native-host.exe chưa được biên dịch. Vui lòng chạy .\scripts\build.ps1 trước."
    exit 1
}

Write-Host "==> [SVM Native Host] Cài đặt Native Messaging Host manifest cho [$HostName]..." -ForegroundColor Cyan
Write-Host "    Đường dẫn binary: $HostBin"
if ($CustomChromeId) {
    Write-Host "    Bổ sung Custom Chrome Extension ID: $CustomChromeId"
}

$ManifestDir = Join-Path $env:LOCALAPPDATA "SecureVaultManager\NativeMessagingHosts"
if (-not (Test-Path $ManifestDir)) {
    New-Item -Path $ManifestDir -ItemType Directory -Force | Out-Null
}

$Origins = @("chrome-extension://jfgmpgpijiloaglplchmjomeboglioec/")
if ($CustomChromeId) {
    $Origins += "chrome-extension://$CustomChromeId/"
}

$ChromeManifestObj = [ordered]@{
    name            = $HostName
    description     = "Secure Vault Manager Native Messaging Host"
    path            = $HostBin
    type            = "stdio"
    allowed_origins = $Origins
}

$FirefoxManifestObj = [ordered]@{
    name               = $HostName
    description        = "Secure Vault Manager Native Messaging Host"
    path               = $HostBin
    type               = "stdio"
    allowed_extensions = @("secure-vault-manager-extension@hephaestus.dev")
}

$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)

$ChromeManifestPath = Join-Path $ManifestDir "$HostName.json"
$FirefoxManifestPath = Join-Path $ManifestDir "$HostName.firefox.json"

[System.IO.File]::WriteAllText($ChromeManifestPath, ($ChromeManifestObj | ConvertTo-Json -Depth 4), $Utf8NoBom)
[System.IO.File]::WriteAllText($FirefoxManifestPath, ($FirefoxManifestObj | ConvertTo-Json -Depth 4), $Utf8NoBom)

Write-Host "  + Đã ghi Chrome/Chromium manifest: $ChromeManifestPath"
Write-Host "  + Đã ghi Firefox manifest:         $FirefoxManifestPath"

$RegistryTargets = @(
    @{ Name = "Google Chrome";   Key = "HKCU:\Software\Google\Chrome\NativeMessagingHosts\$HostName";                  Manifest = $ChromeManifestPath },
    @{ Name = "Chromium";        Key = "HKCU:\Software\Chromium\NativeMessagingHosts\$HostName";                       Manifest = $ChromeManifestPath },
    @{ Name = "Brave Browser";   Key = "HKCU:\Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\$HostName";    Manifest = $ChromeManifestPath },
    @{ Name = "Microsoft Edge";  Key = "HKCU:\Software\Microsoft\Edge\NativeMessagingHosts\$HostName";                 Manifest = $ChromeManifestPath },
    @{ Name = "Mozilla Firefox"; Key = "HKCU:\Software\Mozilla\NativeMessagingHosts\$HostName";                        Manifest = $FirefoxManifestPath }
)

foreach ($Target in $RegistryTargets) {
    $RegKey = $Target.Key
    if (-not (Test-Path $RegKey)) {
        New-Item -Path $RegKey -Force | Out-Null
    }
    Set-ItemProperty -Path $RegKey -Name "(default)" -Value $Target.Manifest
    Write-Host "  + Đã đăng ký Registry ($($Target.Name)): $RegKey" -ForegroundColor Green
}

Write-Host "==> [SVM Native Host] Hoàn tất cài đặt Native Host trên Windows!" -ForegroundColor Green
