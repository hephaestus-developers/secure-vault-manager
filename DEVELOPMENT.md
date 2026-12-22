# Hướng Dẫn Dành Cho Lập Trình Viên (Developer Guide)

Chào mừng bạn đến với tài liệu kỹ thuật phát triển dự án **Secure Vault Manager (SVM)**. Tài liệu này cung cấp toàn bộ hướng dẫn cần thiết để bạn thiết lập môi trường, hiểu rõ kiến trúc phân lớp, biên dịch, chạy thử nghiệm, viết mã, kiểm thử và đóng góp vào dự án.

---

## Mục Lục

1. [Tổng Quan Kiến Trúc Hệ Thống](#1-tổng-quan-kiến-trúc-hệ-thống)
2. [Cấu Trúc Thư Mục Dự Án](#2-cấu-trúc-thư-mục-dự-án)
3. [Yêu Cầu Môi Trường & Công Cụ (Prerequisites)](#3-yêu-cầu-môi-trường--công-cụ-prerequisites)
4. [Quy Trình Biên Dịch & Khởi Chạy (Build & Run)](#4-quy-trình-biên-dịch--khởi-chạy-build--run)
5. [Quy Trình Kiểm Thử & Đảm Bảo Chất Lượng (Testing & QA)](#5-quy-trình-kiểm-thử--đảm-bảo-chất-lượng-testing--qa)
6. [Phát Triển & Gỡ Lỗi Browser Extension](#6-phát-triển--gỡ-lỗi-browser-extension)
7. [Giao Tiếp Giữa Ứng Dụng Desktop Và Lõi Rust](#7-giao-tiếp-giữa-ứng-dụng-desktop-và-lõi-rust)
8. [Quy Chuẩn Viết Mã & Git Commit](#8-quy-chuẩn-viết-mã--git-commit)
9. [Bản Đồ Tài Liệu Kỹ Thuật Chuyên Sâu (`docs/`)](#9-bản-đồ-tài-liệu-kỹ-thuật-chuyên-sâu-docs)

---

## 1. Tổng Quan Kiến Trúc Hệ Thống

Secure Vault Manager được thiết kế theo mô hình **3 tầng phân lập bản địa (Native Multi-Tier Architecture)** nhằm đảm bảo an toàn bộ nhớ, hiệu năng tối đa và tính cô lập rủi ro:

```mermaid
flowchart TD
    subgraph UI_Layer ["Tầng Giao Diện Desktop (crates/svm-desktop)"]
        DesktopApp["Ứng dụng Desktop GPUI Kit (binary: svm)"]
        Views["Views: lock, workspace, settings, dialogs"]
        AppState["AppState + Theme tokens + i18n"]
        DesktopApp --> Views
        Views --> AppState
    end

    subgraph Core_Layer ["Lõi Dịch Vụ & Mật Mã Rust (crates/)"]
        SvmCore["svm-core (FfiContext: API Rust của lõi)"]
        SvmVault["svm-vault (VaultService, Lifecycle, Snapshots)"]
        SvmCrypto["svm-crypto (ChaCha20-Poly1305, PBKDF2, mlock)"]
        SvmStorage["svm-storage (SVM1 169B Header, SVMA Chunks)"]
        SvmWebAuthn["svm-webauthn (FIDO2/WebAuthn ES256 Authenticator)"]
        SvmTotp["svm-totp (RFC 6238 TOTP Engine & QR Decoder)"]
        SvmSshAgent["svm-ssh-agent (OpenSSH Agent Unix Socket Server)"]
        SvmBridge["svm-bridge (IPC Bridge & External Extensions)"]
        
        SvmCore --> SvmVault
        SvmVault --> SvmCrypto
        SvmVault --> SvmStorage
        SvmVault --> SvmTotp
        SvmVault --> SvmWebAuthn
        SvmVault --> SvmSshAgent
        SvmVault --> SvmBridge
    end

    subgraph Extension_Layer ["Tiện Ích Trình Duyệt & Native Host (extension/)"]
        BrowserExt["WebExtension Manifest V3 (Chrome, Brave, Edge, Firefox)"]
        NativeHostBin["svm-native-host (Rust binary)"]
        SvmCli["svm-cli (Command Line Interface)"]
        
        BrowserExt -- "Native Messaging (stdio 4B LE)" --> NativeHostBin
        NativeHostBin -- "Unix Domain Socket / Named Pipe" --> SvmBridge
    end

    AppState -- "Gọi trực tiếp FfiContext (crate Rust)" --> SvmCore
```

### Danh Mục 15 Crates Trong Rust Workspace (`crates/`)

| Crate | Vai Trò & Trách Nhiệm Kỹ Thuật |
| :--- | :--- |
| **`svm-crypto`** | Mật mã học nguyên thủy: ChaCha20-Poly1305 AEAD, PBKDF2-HMAC-SHA256, khóa trang bộ nhớ `mlock` / `VirtualLock`, zeroize vùng nhớ nhạy cảm, chống memory dump (`PR_SET_DUMPABLE`). |
| **`svm-domain`** | Data models & Schema JSON: Định nghĩa `VaultProfile`, `VaultItem` phẳng 32 trường, `ItemCategory` (9 loại), `CustomField`, `ItemRevision`. |
| **`svm-storage`** | Tầng lưu trữ tệp: Đọc/ghi cấu trúc nhị phân `vault.svm` (Header `SVM1` 169-byte dual-envelope), mã hóa streaming tệp đính kèm `SVMA` chunk 64 KiB, tệp đồng hành `SVMB` cho sinh trắc học. |
| **`svm-vault`** | Nghiệp vụ trung tâm: `VaultService`, vòng đời khóa/mở khóa kho, quản lý danh sách bản ghi, tìm kiếm, lưu trữ 20 bản snapshot lịch sử sửa đổi. |
| **`svm-totp`** | Bộ sinh mã xác thực 2 bước: Triển khai thuật toán TOTP chuẩn RFC 6238 (SHA-1/SHA-256/SHA-512) và giải mã hình ảnh mã QR qua `rqrr`. |
| **`svm-webauthn`** | Trình xác thực Passkey ảo: Triển khai Virtual Software Authenticator FIDO2/WebAuthn chuẩn thuật toán ES256 (COSE `-7`), sinh cặp khóa ECDSA P-256 và ký assertion object. |
| **`svm-ssh-agent`** | OpenSSH Agent Server: Lắng nghe qua Unix Domain Socket (`$XDG_RUNTIME_DIR/svm/ssh-agent.sock`), hỗ trợ sinh và ký khóa Ed25519 với hộp thoại phê duyệt. |
| **`svm-ipc`** | Khung truyền thông liên tiến trình (IPC): Đóng gói thông điệp theo chuẩn 4-byte Little-Endian Length Prefix + UTF-8 JSON payload. |
| **`svm-bridge`** | Bộ định tuyến cầu nối trình duyệt: Xử lý các action Native Messaging từ extension, ghép nối client và cài đặt External Extensions vào Chromium/Windows Registry. |
| **`svm-lan`** | Đồng bộ với điện thoại qua mạng nội bộ: mã QR, kênh mã hóa Noise. Xem `docs/17`. |
| **`svm-transfer`** | Chuyển đổi dữ liệu: Trình nhập dữ liệu từ Bitwarden JSON, 1Password `.1pux`, KeePass XML, trình duyệt CSV; trình xuất file `.svm` mã hóa. |
| **`svm-system`** | Tích hợp hệ điều hành: Tương tác với Keyring hệ thống (Secret Service / Keychain / Credential Manager), phát hiện sleep/wake để auto-lock. |
| **`svm-core`** | Lõi ứng dụng: `FfiContext` gom vault, SSH agent, browser bridge, cài đặt và sự kiện thành một API Rust (trả về JSON theo `docs/04. FFI Contract.md`). |
| **`svm-desktop`** | Ứng dụng máy tính (binary `svm`) viết bằng GPUI Kit: màn hình khóa, onboarding, danh sách/chi tiết mục, cài đặt, khay hệ thống, chạy một instance. Tài nguyên (icon SVG, bản dịch) nằm trong `crates/svm-desktop/resources/`. |
| **`svm-native-host`** | Binary trung gian (Relay Host): Đọc/ghi luồng `stdio` chuẩn Native Messaging của trình duyệt và chuyển tiếp đến IPC server của ứng dụng Desktop. |
| **`svm-cli`** | Công cụ dòng lệnh: Cung cấp giao diện CLI quản lý kho, nhập/xuất, sinh mật khẩu và kiểm tra hệ thống. |

---

## 2. Cấu Trúc Thư Mục Dự Án

```text
secure-vault-manager/
├── Cargo.toml               # Rust workspace (15 crates)
├── README.md                # Tài liệu dành cho người dùng cuối (End-User)
├── DEVELOPMENT.md           # Tài liệu kỹ thuật dành cho nhà phát triển (file này)
├── STYLE_GUIDELINE.md       # Quy chuẩn thiết kế giao diện (design tokens, màu, CTA)
├── crates/                  # svm-crypto, svm-domain, svm-storage, svm-vault, svm-core...
│   └── svm-desktop/         # Ứng dụng Desktop GPUI Kit (binary: svm)
│       ├── src/             # main, state, theme, i18n, tray, views/
│       └── resources/       # SVG icons, i18n (en.json, vi.json)
├── extension/               # Browser Extension Manifest V3 (TypeScript)
│   ├── package.json
│   ├── pnpm-lock.yaml
│   ├── public/              # manifest.chrome.json, manifest.firefox.json, icons
│   ├── src/                 # background/, content/, popup/, passkey/
│   ├── scripts/             # build.mjs, post-build.js
│   └── dist/                # Thư mục đích sau khi build (chrome/, firefox/, .zip)
├── packaging/               # Cấu hình đóng gói hệ thống (.deb, .rpm, AppImage, .iss, .wxs)
├── scripts/                 # Bộ script chuẩn hóa quy trình phát triển (.sh cho Linux/macOS, .ps1 cho Windows)
│   ├── build.{sh,ps1}       # Biên dịch workspace bằng Cargo (Debug/Release)
│   ├── run.{sh,ps1}         # Chạy ứng dụng Desktop, CLI hoặc Native Host
│   ├── build-extension.{sh,ps1} # Biên dịch & đóng gói Browser Extension
│   ├── install-native-host.{sh,ps1} # Cài đặt manifest Native Host cục bộ cho dev
│   ├── test.{sh,ps1}        # Chạy toàn bộ bộ kiểm thử Cargo (unit + doc)
│   ├── lint.{sh,ps1}        # Kiểm tra chất lượng mã (Clippy, Rustdoc, oxlint)
│   ├── format.{sh,ps1}      # Định dạng mã nguồn (rustfmt, prettier)
│   ├── clean.{sh,ps1}       # Dọn dẹp build artifacts
│   ├── package.{sh,ps1}     # Đóng gói phân phối theo hệ điều hành
│   └── generate-manifest.{sh,ps1} # Sinh SHA256SUMS và release-manifest.json
└── docs/                    # 12 tài liệu đặc tả kiến trúc & kỹ thuật chi tiết
```

---

## 3. Yêu Cầu Môi Trường & Công Cụ (Prerequisites)

Dự án yêu cầu các công cụ phát triển sau:

| Công Cụ | Phiên Bản Khuyến Nghị | Mục Đích Sử Dụng |
| :--- | :--- | :--- |
| **Rust Toolchain** | stable mới nhất (Edition 2021) | Biên dịch toàn bộ workspace (`cargo`, `rustc`, `clippy`, `rustfmt`) |
| **Thư viện hệ thống (Linux)** | `pkg-config`, `libxkbcommon(-x11)`, `libxcb`, `libwayland`, `libfontconfig`, `libfreetype` | GPUI dựng cửa sổ X11/Wayland và vẽ chữ |
| **Vulkan hoặc EGL (Linux, lúc chạy)** | Driver Mesa/GPU | GPUI vẽ giao diện bằng GPU |
| **Node.js & pnpm** | Node `>= 20.0`, pnpm `>= 9.0` | Đóng gói Browser Extension trong `extension/` |

### Hướng Dẫn Cài Đặt Môi Trường Trên Các Hệ Điều Hành

<details>
<summary><b>Ubuntu / Debian (Linux)</b></summary>

```bash
# 1. Cài đặt các thư viện hệ thống mà GPUI cần
sudo apt update
sudo apt install -y build-essential pkg-config libxkbcommon-dev libxkbcommon-x11-dev \
    libxcb1-dev libx11-xcb-dev libwayland-dev libfontconfig-dev libfreetype-dev

# 2. Cài đặt Rust qua rustup
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source $HOME/.cargo/env
rustup component add rustfmt clippy

# 3. Cài đặt Node.js và pnpm
curl -fsSL https://deb.nodesource.com/setup_20.x | sudo -E bash -
sudo apt install -y nodejs
corepack enable && corepack prepare pnpm@latest --activate
```

</details>

<details>
<summary><b>Fedora / RHEL (Linux)</b></summary>

```bash
sudo dnf groupinstall -y "Development Tools"
sudo dnf install -y pkgconf libxkbcommon-devel libxkbcommon-x11-devel \
    libxcb-devel wayland-devel fontconfig-devel freetype-devel nodejs
sudo npm install -g pnpm
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

</details>

<details>
<summary><b>macOS (Homebrew)</b></summary>

```bash
xcode-select --install
brew install node pnpm
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

</details>

<details>
<summary><b>Windows (PowerShell)</b></summary>

1. Cài đặt **Visual Studio Build Tools** (hoặc Visual Studio) với workload **Desktop development with C++** (MSVC toolchain + Windows SDK).
2. Cài đặt Rust và Node.js/pnpm:

```powershell
# Cài đặt Rust qua winget (hoặc tải rustup-init.exe từ https://rustup.rs)
winget install Rustlang.Rustup
rustup component add rustfmt clippy

# Cài đặt Node.js LTS và kích hoạt pnpm
winget install OpenJS.NodeJS.LTS
corepack enable
corepack prepare pnpm@latest --activate
```

> **Lưu ý PowerShell Execution Policy:** Nếu lần đầu chạy script `.ps1` bị chặn, hãy mở khóa cho user hiện tại bằng lệnh:
> `Set-ExecutionPolicy -ExecutionPolicy RemoteSigned -Scope CurrentUser`

</details>

---

## 4. Quy Trình Biên Dịch & Khởi Chạy (Build & Run)

Tất cả các thao tác chính đều được tự động hóa thông qua các script trong thư mục `scripts/` (hỗ trợ cả `.sh` trên Linux/macOS và `.ps1` trên Windows PowerShell):

### 4.1. Biên Dịch Dự Án (`scripts/build.sh` / `scripts/build.ps1`)

```bash
# Linux/macOS (Bash)
./scripts/build.sh              # Debug (mặc định, kết quả ở target/debug)
./scripts/build.sh --release    # Release (kết quả ở target/release)
./scripts/build.sh --app-only   # Chỉ biên dịch ứng dụng Desktop (svm)
./scripts/build.sh --core-only  # Chỉ biên dịch lõi svm-core
./scripts/build.sh --cli-only   # Chỉ biên dịch svm-cli
```

```powershell
# Windows (PowerShell)
.\scripts\build.ps1             # Debug
.\scripts\build.ps1 -Release    # Release
.\scripts\build.ps1 -AppOnly    # Chỉ biên dịch ứng dụng Desktop (svm.exe)
.\scripts\build.ps1 -CoreOnly   # Chỉ biên dịch lõi svm-core
.\scripts\build.ps1 -CliOnly    # Chỉ biên dịch svm-cli.exe
```

### 4.2. Khởi Chạy Ứng Dụng (`scripts/run.sh` / `scripts/run.ps1`)

```bash
# Linux/macOS (Bash)
./scripts/run.sh --app
SVM_DATA_DIR=/tmp/svm-test ./scripts/run.sh --app
./scripts/run.sh --app -r
./scripts/run.sh --cli -- --help
./scripts/run.sh --cli -- vault list
./scripts/run.sh --host
```

```powershell
# Windows (PowerShell)
.\scripts\run.ps1 -App
$env:SVM_DATA_DIR = "$env:TEMP\svm-test"; .\scripts\run.ps1 -App
.\scripts\run.ps1 -App -Release
.\scripts\run.ps1 -Cli -- --help
.\scripts\run.ps1 -Cli -- vault list
.\scripts\run.ps1 -NativeHost
```

### 4.3. Đóng Gói Browser Extension (`scripts/build-extension.sh` / `scripts/build-extension.ps1`)

Script này sẽ build TypeScript, đồng bộ assets, tạo bản phân phối cho cả Chrome và Firefox, đồng thời nén thành các tệp `.zip`:

```bash
./scripts/build-extension.sh
```

```powershell
.\scripts\build-extension.ps1
```

Kết quả xuất ra tại `extension/dist/`:

- `extension/dist/chrome/`: Bản dựng unpacked cho Chrome, Brave, Edge.
- `extension/dist/firefox/`: Bản dựng unpacked cho Mozilla Firefox.
- `extension/dist/secure-vault-manager-chrome.zip`: Gói nén nộp Chrome Web Store.
- `extension/dist/secure-vault-manager-firefox.zip`: Gói nén nộp Mozilla AMO.
- `extension/dist/extension-source-code.zip`: Gói mã nguồn phục vụ Mozilla Code Review.

### 4.4. Cài Đặt Native Host Manifest Cục Bộ (`scripts/install-native-host.sh` / `scripts/install-native-host.ps1`)

Để Extension trên trình duyệt có thể kết nối với binary `svm-native-host` trong quá trình phát triển trên máy của bạn:

```bash
# Linux/macOS
./scripts/install-native-host.sh
```

```powershell
# Windows (tạo manifest JSON và đăng ký HKCU Registry cho Chrome/Edge/Brave/Firefox)
.\scripts\install-native-host.ps1
```

### 4.5. Biên Dịch Ứng Dụng Android (`scripts/build-android.sh` / `scripts/build-android.ps1`)

```bash
# Linux/macOS (Bash)
./scripts/build-android.sh                       # Debug, mọi bộ xử lý
./scripts/build-android.sh --abi arm64-v8a -i    # Debug cho điện thoại 64-bit, cài luôn vào máy đang cắm
./scripts/build-android.sh --release             # Release đã ký
```

```powershell
# Windows (PowerShell)
.\scripts\build-android.ps1
.\scripts\build-android.ps1 -Abi arm64-v8a -Install
.\scripts\build-android.ps1 -Release
```

APK nằm trong `dist/android/`. Bản release cần khóa ký, đặt qua `SVM_KEYSTORE` và `SVM_KEY_ALIAS`. Công cụ cần cài và chi tiết về khóa nằm trong [android/README.md](android/README.md).

---

## 5. Quy Trình Kiểm Thử & Đảm Bảo Chất Lượng (Testing & QA)

Dự án áp dụng bộ quy chuẩn kiểm thử nghiêm ngặt đa tầng.

### 5.1. Chạy Toàn Bộ Kiểm Thử (`scripts/test.sh` / `scripts/test.ps1`)

Script này chạy:

1. **Cargo Unit Tests:** Unit tests trên toàn bộ các crate trong workspace (kể cả `svm-desktop`).
2. **Rustdoc Tests:** Kiểm tra tính hợp lệ của các đoạn code mẫu trong tài liệu doc-comments.

```bash
./scripts/test.sh
```

```powershell
.\scripts\test.ps1
```

### 5.2. Kiểm Tra Chất Lượng Mã Nguồn (`scripts/lint.sh` / `scripts/lint.ps1`)

```bash
./scripts/lint.sh
```

```powershell
.\scripts\lint.ps1
```

Script sẽ kiểm tra:

- `cargo clippy`: Phát hiện code smells, tối ưu hiệu năng và an toàn bộ nhớ Rust.
- `cargo doc`: Đảm bảo không có broken links hoặc cảnh báo tài liệu.
- `cargo deny`: Kiểm tra giấy phép mã nguồn và lỗ hổng bảo mật của dependencies bên thứ ba.
- `oxlint`: Kiểm tra lỗi tĩnh cho toàn bộ mã nguồn TypeScript của Browser Extension.

### 5.3. Định Dạng Mã Nguồn Chuẩn Hóa (`scripts/format.sh` / `scripts/format.ps1`)

```bash
# Linux/macOS: Tự động format toàn bộ mã nguồn hoặc kiểm tra trong CI/CD
./scripts/format.sh
./scripts/format.sh --check
```

```powershell
# Windows (PowerShell)
.\scripts\format.ps1
.\scripts\format.ps1 -Check
```

Công cụ format tương ứng từng loại tệp:

- Rust: `rustfmt`
- TypeScript, HTML, CSS, JSON, Markdown: `prettier`

---

## 6. Phát Triển & Gỡ Lỗi Browser Extension

Mã nguồn Extension nằm tại thư mục `extension/`:

### Cài Đặt Dependencies & Watch Mode

```bash
cd extension
pnpm install

# Build extension
pnpm build

# Chạy linter cho extension
pnpm lint
```

### Nạp Extension Dạng Unpacked Vào Trình Duyệt

1. **Google Chrome / Brave / Edge:**
   - Truy cập: `chrome://extensions` (hoặc `edge://extensions`, `brave://extensions`).
   - Bật nút gạt **Developer mode** ở góc trên cùng bên phải.
   - Bấm **Load unpacked** và chọn thư mục: `extension/dist/chrome`.
2. **Mozilla Firefox:**
   - Truy cập: `about:debugging#/runtime/this-firefox`.
   - Bấm nút **Load Temporary Add-on...**.
   - Chọn tệp: `extension/dist/firefox/manifest.json`.

### Gỡ Lỗi Giao Tiếp Native Messaging

- Mở Inspect tab background của Extension (`service_worker` trên Chrome hoặc Inspect background page trên Firefox).
- Xem luồng gửi/nhận JSON giữa Extension và `svm-native-host`.
- Đảm bảo bạn đã chạy `./scripts/install-native-host.sh` trước khi thử kết nối.

---

## 7. Giao Tiếp Giữa Ứng Dụng Desktop Và Lõi Rust

Ứng dụng `svm-desktop` liên kết trực tiếp crate `svm-core`:

- **Lõi:** `svm_core::FfiContext` ([`crates/svm-core/src/bridge.rs`](crates/svm-core/src/bridge.rs)) trả về các struct kết quả (`FfiStringResult`, `FfiBoolResult`...) với payload JSON theo [04. FFI Contract](docs/04.%20FFI%20Contract.md).
- **Desktop:** [`crates/svm-desktop/src/core.rs`](crates/svm-desktop/src/core.rs) bọc `FfiContext` thành API có kiểu (`Core`), và chuyển sự kiện của lõi (khóa/mở khóa, mục thay đổi, yêu cầu ký SSH...) thành `CoreEvent` cho `AppState`.

### Quy Tắc Khi Thêm Chức Năng Lõi

1. Thêm method vào `FfiContext` trong `svm-core`, giữ đúng định dạng JSON đã đặc tả (cập nhật docs/04 nếu đổi hợp đồng).
2. Bọc method đó trong `Core` (`svm-desktop/src/core.rs`) và parse JSON thành kiểu Rust tại đây, để các view không xử lý JSON thô.
3. Các lệnh có thể chạy KDF lâu (mở khóa, đổi mật khẩu, nhập/xuất) phải chạy trên background executor, không chặn luồng giao diện.

---

## 8. Quy Chuẩn Viết Mã & Git Commit

### Quy Chuẩn Conventional Commits

Thông điệp commit phải tuân thủ chuẩn Conventional Commits với cấu trúc:

```text
<type>(<scope>): <mô tả ngắn gọn bằng thể mệnh lệnh>

[Thân commit chi tiết (tùy chọn)]
```

Các `<type>` được chấp nhận:

- `feat`: Tính năng mới cho người dùng hoặc API mới.
- `fix`: Sửa lỗi (bug fix).
- `refactor`: Tái cấu trúc mã nguồn mà không thay đổi chức năng.
- `perf`: Tối ưu hóa hiệu năng, giảm dung lượng bộ nhớ.
- `test`: Thêm mới hoặc cải thiện unit tests / integration tests.
- `docs`: Cập nhật tài liệu kỹ thuật hoặc tài liệu người dùng.
- `style`: Chỉnh sửa định dạng, khoảng trắng, format (không đổi logic code).
- `chore`: Cập nhật build script, cấu hình phụ trợ, dependencies.

Các `<scope>` thường dùng:

- `core`, `crypto`, `vault`, `storage`, `webauthn`, `totp`, `ssh-agent`, `bridge`
- `ui`, `desktop`, `theme`, `dialogs`
- `extension`, `autofill`, `popup`, `content`
- `scripts`, `packaging`, `ci`

*Ví dụ:*

```text
feat(bridge): implement external extensions installer and standardize store IDs
fix(webauthn): resolve sign counter validation on subsequent assertion requests
docs(dev): add comprehensive developer guide and architecture diagrams
```

### Checklist Bắt Buộc Trước Khi Commit / Tạo Pull Request

- [ ] Chạy `./scripts/format.sh` (hoặc `.\scripts\format.ps1`) để format chuẩn toàn bộ file.
- [ ] Chạy `./scripts/lint.sh` (hoặc `.\scripts\lint.ps1`) đạt 0 lỗi cảnh báo (Clippy, Oxlint).
- [ ] Chạy `./scripts/test.sh` (hoặc `.\scripts\test.ps1`) 100% bài test vượt qua thành công.

---

## 9. Bản Đồ Tài Liệu Kỹ Thuật Chuyên Sâu (`docs/`)

Để tìm hiểu sâu hơn về từng thành phần kiến trúc, hãy tham khảo bộ 12 tài liệu kỹ thuật trong thư mục `docs/`:

| Tài Liệu | Nội Dung Trọng Tâm |
| :--- | :--- |
| [STYLE_GUIDELINE.md](STYLE_GUIDELINE.md) | Quy chuẩn giao diện: design tokens sáng/tối, bảng màu và phân cấp CTA. |
| [01. BRD](docs/01.%20BRD%20-%20Business%20Requirements%20Document.md) | Yêu cầu nghiệp vụ, mục tiêu chiến lược và phạm vi của hệ thống. |
| [02. SRS](docs/02.%20SRS%20-%20System%20Requirements%20Specification.md) | Đặc tả chi tiết các yêu cầu chức năng (FR) và phi chức năng (NFR). |
| [03. SAD](docs/03.%20SAD%20-%20Software%20Architecture%20Document.md) | Kiến trúc phân tầng, phân rã 14 crates, mô hình luồng và xử lý đồng thời. |
| [04. FFI Contract](docs/04.%20FFI%20Contract.md) | API lõi `FfiContext`: kiểu kết quả, sự kiện và danh mục method. |
| [05. Vault File Format](docs/05.%20Vault%20File%20Format.md) | Cấu trúc nhị phân tệp `vault.svm` (Header `SVM1`), tệp `biometric.env` (`SVMB`), và chunk `SVMA`. |
| [06. Extension Bridge Protocol](docs/06.%20Extension%20Bridge%20Protocol.md) | Giao thức Native Messaging và danh mục 15+ action JSON giữa Extension và Desktop. |
| [07. Passkey Implementation](docs/07.%20Passkey%20Implementation.md) | Kiến trúc Virtual Authenticator FIDO2/WebAuthn, can thiệp MAIN world và Shadow DOM modal. |
| [08. SSH Agent Protocol](docs/08.%20SSH%20Agent%20Protocol.md) | Giao thức OpenSSH Agent qua Unix Socket, thuật toán Ed25519 và phê duyệt ký số. |
| [09. Threat Model](docs/09.%20Threat%20Model.md) | Mô hình phân tích đe dọa STRIDE, ranh giới tin cậy và các biện pháp giảm thiểu. |
| [10. Domain Data Schemas](docs/10.%20Domain%20Data%20Schemas.md) | Định nghĩa Schema JSON cho 9 danh mục bản ghi, custom fields và cấu hình. |
| [11. External Extensions Installation](docs/11.%20External%20Extensions%20Installation%20Specification.md) | Đặc tả cơ chế phân phối cài đặt tự động External Extensions cho Chromium và Registry Windows. |
| [12. Extension Testing Guide](docs/12.%20Browser%20Extension%20Setup%20%26%20Testing%20Guide.md) | Hướng dẫn chi tiết từng bước kiểm thử Extension trên 4 trình duyệt và kịch bản test Autofill/Passkey. |
| [PUBLISH_CHROME_WEB_STORE.md](docs/PUBLISH_CHROME_WEB_STORE.md) | Hướng dẫn phát hành tiện ích lên Google Chrome Web Store. |
| [SUBMIT_FIREFOX_ADDON.md](docs/SUBMIT_FIREFOX_ADDON.md) | Hướng dẫn phát hành tiện ích lên Mozilla Add-ons (AMO). |
