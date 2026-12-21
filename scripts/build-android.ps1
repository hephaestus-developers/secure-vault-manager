<#
.SYNOPSIS
    Biên dịch APK của ứng dụng Android (Debug/Release) trên Windows PowerShell.

.EXAMPLE
    .\scripts\build-android.ps1
    .\scripts\build-android.ps1 -Release
    .\scripts\build-android.ps1 -Abi arm64-v8a -Install
#>

[CmdletBinding()]
param(
    [Alias("r")]
    [switch]$Release,

    [Alias("a")]
    [string[]]$Abi = @("arm64-v8a", "armeabi-v7a", "x86_64"),

    [Alias("i")]
    [switch]$Install,

    [Alias("h")]
    [switch]$Help
)

$ErrorActionPreference = "Stop"

if ($Help) {
    Write-Host @"
Sử dụng: .\scripts\build-android.ps1 [-Release] [-Abi <ABI>] [-Install]

Biên dịch lõi Rust và ứng dụng Android, rồi chép APK vào dist\android\.

  -Release    Bản phát hành đã rút gọn và ký (mặc định: debug)
  -Abi        Chỉ biên dịch cho các bộ xử lý này, cách nhau bằng dấu phẩy:
              arm64-v8a, armeabi-v7a, x86_64 (mặc định: cả ba)
  -Install    Cài APK vào điện thoại hoặc máy ảo đang kết nối
  -Help       Hiển thị hướng dẫn này

Bản phát hành cần khóa ký:
  SVM_KEYSTORE            Đường dẫn tới keystore
  SVM_KEY_ALIAS           Tên khóa
  SVM_KEYSTORE_PASSWORD   Mật khẩu keystore (script sẽ hỏi nếu chưa đặt)
  SVM_KEY_PASSWORD        Mật khẩu khóa (mặc định: giống mật khẩu keystore)
"@
    exit 0
}

function Stop-Build([string[]]$Lines) {
    Write-Host "Lỗi: $($Lines[0])" -ForegroundColor Red
    $Lines | Select-Object -Skip 1 | ForEach-Object { Write-Host "    $_" }
    exit 1
}

# Chạy một công cụ chỉ để biết nó có thành công không.
function Test-Tool([string]$Tool, [string[]]$Arguments) {
    # Windows PowerShell coi dòng trên stderr là lỗi khi đang ở chế độ Stop.
    $ErrorActionPreference = "Continue"
    try { & $Tool @Arguments 2>&1 | Out-Null } catch { return $false }
    return $LASTEXITCODE -eq 0
}

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RootDir = (Resolve-Path (Join-Path $ScriptDir "..")).Path
$AndroidDir = Join-Path $RootDir "android"
$GradleFile = Join-Path $AndroidDir "app\build.gradle.kts"
$DistDir = Join-Path $RootDir "dist\android"
$Variant = if ($Release) { "release" } else { "debug" }

# --- Công cụ ------------------------------------------------------------------

$RustTargets = @{
    "arm64-v8a"   = "aarch64-linux-android"
    "armeabi-v7a" = "armv7-linux-androideabi"
    "x86_64"      = "x86_64-linux-android"
}
$Abis = @($Abi | ForEach-Object { $_.Split(",") } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
if ($Abis.Count -eq 0) { Stop-Build "Danh sách bộ xử lý đang trống." }
foreach ($Name in $Abis) {
    if (-not $RustTargets.ContainsKey($Name)) {
        Stop-Build "Bộ xử lý không hợp lệ: '$Name'. Hãy dùng arm64-v8a, armeabi-v7a hoặc x86_64."
    }
}

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { Stop-Build "Chưa cài Rust. Xem https://rustup.rs" }
$Java = if ($env:JAVA_HOME) { Join-Path $env:JAVA_HOME "bin\java" } else { "java" }
$Keytool = if ($env:JAVA_HOME) { Join-Path $env:JAVA_HOME "bin\keytool" } else { "keytool" }
if (-not (Test-Tool $Java @("-version"))) { Stop-Build "Chưa cài Java. Cần JDK 17 trở lên." }

if (Get-Command rustup -ErrorAction SilentlyContinue) {
    Push-Location $RootDir
    try { $Installed = @(& rustup target list --installed) } finally { Pop-Location }
    $Missing = @($Abis | ForEach-Object { $RustTargets[$_] } | Where-Object { $Installed -notcontains $_ })
    if ($Missing.Count -gt 0) {
        Stop-Build "Thiếu target Rust. Hãy chạy:", "rustup target add $($Missing -join ' ')"
    }
}

# Gradle cũng ưu tiên local.properties trước biến môi trường.
$Sdk = $null
$LocalProperties = Join-Path $AndroidDir "local.properties"
if (Test-Path $LocalProperties) {
    $Line = Get-Content $LocalProperties | Where-Object { $_ -like "sdk.dir=*" } | Select-Object -First 1
    # Tệp .properties viết C\:\\Users\\... cho C:\Users\...
    if ($Line) { $Sdk = $Line.Substring(8).Trim() -replace '\\(.)', '$1' }
}
if (-not $Sdk) {
    $Candidates = @($env:ANDROID_HOME, $env:ANDROID_SDK_ROOT)
    if ($env:LOCALAPPDATA) { $Candidates += Join-Path $env:LOCALAPPDATA "Android\Sdk" }
    $Sdk = $Candidates | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
}
if (-not $Sdk -or -not (Test-Path $Sdk)) { Stop-Build "Không tìm thấy Android SDK. Hãy đặt biến ANDROID_HOME." }
$env:ANDROID_HOME = $Sdk

# Phiên bản chỉ khai báo ở một nơi: android\app\build.gradle.kts.
$GradleText = Get-Content $GradleFile -Raw
$NdkMatch = [regex]::Match($GradleText, 'ndkVersion = "(.+?)"')
$ApiMatch = [regex]::Match($GradleText, 'release\((\d+)\).*minorApiLevel = (\d+)')
if (-not $NdkMatch.Success -or -not $ApiMatch.Success) { Stop-Build "Không đọc được phiên bản SDK và NDK trong $GradleFile." }
$Ndk = $NdkMatch.Groups[1].Value
$Api = "$($ApiMatch.Groups[1].Value).$($ApiMatch.Groups[2].Value)"
$Packages = @()
if (-not (Test-Path (Join-Path $Sdk "platforms\android-$Api"))) { $Packages += "`"platforms;android-$Api`"" }
if (-not (Test-Path (Join-Path $Sdk "ndk\$Ndk"))) { $Packages += "`"ndk;$Ndk`"" }
if ($Packages.Count -gt 0) {
    Stop-Build "Android SDK thiếu gói. Hãy chạy:", "& `"$Sdk\cmdline-tools\latest\bin\sdkmanager.bat`" $($Packages -join ' ')"
}

$Adb = Join-Path $Sdk "platform-tools\adb"
if ($Install -and -not (Test-Tool $Adb @("get-state"))) {
    Stop-Build "Cần đúng một thiết bị đang kết nối và đã cho phép gỡ lỗi USB.",
        "Xem danh sách: & `"$Adb`" devices",
        "Nếu có nhiều thiết bị, hãy chọn một: `$env:ANDROID_SERIAL = `"<mã thiết bị>`""
}

# --- Biên dịch ----------------------------------------------------------------

$Version = [regex]::Match((Get-Content (Join-Path $RootDir "Cargo.toml") -Raw), '(?m)^version = "(.+?)"').Groups[1].Value
$Task = if ($Release) { "assembleRelease" } else { "assembleDebug" }
$AbiText = $Abis -join ","

# Các biến này chỉ đổi trong lúc chạy script; mật khẩu vừa nhập không ở lại phiên PowerShell.
$SigningNames = @("SVM_KEYSTORE", "SVM_KEYSTORE_PASSWORD", "SVM_KEY_PASSWORD")
$Before = @{}
foreach ($Name in $SigningNames) { $Before[$Name] = [Environment]::GetEnvironmentVariable($Name) }

try {
    if ($Release) {
        if (-not $env:SVM_KEYSTORE -or -not $env:SVM_KEY_ALIAS) {
            Stop-Build "Bản phát hành cần khóa ký, nếu không APK sẽ không cài được.",
                "Tạo khóa (một lần, rồi giữ một bản sao ở nơi an toàn):",
                "  keytool -genkeypair -keystore `$HOME\svm-release.jks -alias svm -keyalg RSA -keysize 4096 -validity 10000",
                "Rồi đặt:",
                "  `$env:SVM_KEYSTORE = `"`$HOME\svm-release.jks`"; `$env:SVM_KEY_ALIAS = `"svm`""
        }
        if (-not (Test-Path $env:SVM_KEYSTORE)) { Stop-Build "Không tìm thấy keystore: $env:SVM_KEYSTORE" }
        $env:SVM_KEYSTORE = (Resolve-Path $env:SVM_KEYSTORE).Path
        if (-not $env:SVM_KEYSTORE_PASSWORD) {
            $Secret = Read-Host "Mật khẩu keystore" -AsSecureString
            $env:SVM_KEYSTORE_PASSWORD = (New-Object System.Net.NetworkCredential("", $Secret)).Password
        }
        if (-not $env:SVM_KEY_PASSWORD) { $env:SVM_KEY_PASSWORD = $env:SVM_KEYSTORE_PASSWORD }
        # Báo sai mật khẩu ngay, thay vì sau khi biên dịch xong.
        $Check = @("-list", "-keystore", $env:SVM_KEYSTORE, "-alias", $env:SVM_KEY_ALIAS, "-storepass:env", "SVM_KEYSTORE_PASSWORD")
        if (-not (Test-Tool $Keytool $Check)) {
            Stop-Build "Không mở được khóa '$env:SVM_KEY_ALIAS'. Hãy kiểm tra mật khẩu và tên khóa."
        }
    }

    Write-Host "==> [SVM Android] Biên dịch bản $Variant $Version ($AbiText)..." -ForegroundColor Cyan
    Push-Location $AndroidDir
    try {
        & .\gradlew.bat ":app:$Task" "-Psvm.abis=$AbiText"
        if ($LASTEXITCODE -ne 0) { Stop-Build "Gradle thất bại với mã lỗi $LASTEXITCODE." }
    }
    finally {
        Pop-Location
    }
}
finally {
    foreach ($Name in $SigningNames) { [Environment]::SetEnvironmentVariable($Name, $Before[$Name]) }
}

$Built = Join-Path $AndroidDir "app\build\outputs\apk\$Variant\app-$Variant.apk"
if (-not (Test-Path $Built)) { Stop-Build "Không thấy APK tại $Built." }

$FileName = "secure-vault-manager-$Version"
if ($Abis.Count -eq 1) { $FileName += "-$AbiText" }
if (-not $Release) { $FileName += "-debug" }
$Apk = Join-Path $DistDir "$FileName.apk"
New-Item -ItemType Directory -Path $DistDir -Force | Out-Null
Copy-Item $Built $Apk -Force
$SizeKb = [math]::Floor((Get-Item $Apk).Length / 1024)
Write-Host "==> [SVM Android] Đã tạo: $Apk ($SizeKb KB)" -ForegroundColor Green

if ($Install) {
    Write-Host "==> [SVM Android] Cài vào thiết bị..." -ForegroundColor Cyan
    # Không tự gỡ bản cũ: gỡ ứng dụng là xóa kho trên điện thoại.
    $ErrorActionPreference = "Continue"
    & $Adb install -r $Apk
    if ($LASTEXITCODE -ne 0) {
        Stop-Build "Không cài được APK.",
            "Nếu báo INSTALL_FAILED_UPDATE_INCOMPATIBLE: bản đang cài được ký bằng khóa khác (debug và release khác khóa).",
            "Phải gỡ bản đó trước. Gỡ ứng dụng sẽ XÓA KHO trên điện thoại, nên hãy đồng bộ ra tệp .svm trước."
    }
}
