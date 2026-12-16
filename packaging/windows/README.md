# Windows Packaging Guide

Tài liệu hướng dẫn biên dịch và đóng gói Secure Vault Manager trên Windows 10/11 (hỗ trợ cả installer `.exe` qua Inno Setup và Enterprise MSI installer qua WiX Toolset).

---

## 1. Yêu cầu Tiền đề (Prerequisites)

- Visual Studio 2022 C++ Build Tools (MSVC linker cho Rust).
- Rust toolchain (`stable-x86_64-pc-windows-msvc`).
- Inno Setup 6 (để build file `Setup.exe` qua lệnh `iscc`).
- WiX Toolset v5 (để build file Enterprise `.msi` qua lệnh `wix build`): `dotnet tool install --global wix --version 5.0.2`.

---

## 2. Kịch bản Đóng gói Tự Động

Tất cả kịch bản đều hỗ trợ cấu hình `Release` (mặc định) và `Debug`.

### 2.1. Sử dụng PowerShell

Mở PowerShell với quyền Administrator hoặc Developer PowerShell for VS:

```powershell
# Đóng gói bản Release chuẩn (nhỏ gọn nhất, khuyến nghị):
.\packaging\windows\package_windows.ps1

# Đóng gói bản Debug:
.\packaging\windows\package_windows.ps1 -Configuration Debug

# Chỉ tạo bộ cài Inno Setup EXE:
.\packaging\windows\package_windows.ps1 -Target Inno
```

---

### 2.2. Sử dụng Command Prompt (CMD)

```cmd
:: Đóng gói toàn bộ các định dạng (Setup.exe, .msi, .zip):
packaging\windows\package_windows.bat

:: Chỉ tạo bộ cài Inno Setup EXE:
packaging\windows\package_windows.bat /INNO

:: Chỉ tạo bộ cài WiX MSI:
packaging\windows\package_windows.bat /MSI

:: Đóng gói bản Debug:
packaging\windows\package_windows.bat /DEBUG
```

---

## 3. Tệp cài đặt đầu ra

Toàn bộ sản phẩm phân phối xuất xưởng sẽ được tập trung tại thư mục `dist\`:

- `dist\SecureVaultManager-2026.12.0-Setup.exe` (Inno Setup Installer cho End User)
- `dist\SecureVaultManager-2026.12.0-windows-x64.msi` (WiX Toolset Installer cho Enterprise IT / GPO)
- `dist\SecureVaultManager-2026.12.0-windows-x64-portable.zip` (Portable Archive)
- `dist\SHA256SUMS` (Bảng mã băm tính toàn vẹn)
- `dist\release-manifest.json` (Metadata phiên bản phát hành)

- **Bản Release**:
  - `SecureVaultManager-2026.12.0-Setup.exe` (Inno Setup)
  - `SecureVaultManager-2026.12.0-x64.msi` (Enterprise MSI)
- **Bản Debug**:
  - `SecureVaultManager-2026.12.0-debug-Setup.exe` (Inno Setup)
  - `SecureVaultManager-2026.12.0-debug-x64.msi` (Enterprise MSI)

---

## 4. Phát hành tự động (GitHub Actions)

Workflow `.github/workflows/release.yml` tự build `.deb` (Ubuntu 22.04) và `Setup.exe` / `.msi` / portable `.zip` (Windows), rồi tạo GitHub Release kèm `SHA256SUMS` khi đẩy tag:

```bash
git tag v2026.12.0 && git push origin v2026.12.0
```

Tag phải khớp `version` trong `Cargo.toml` (cho phép hậu tố pre-release như `v2026.12.0-rc1`, được đánh dấu là pre-release). Chạy tay workflow (Run workflow) chỉ build và tải artifact lên, không tạo Release.
