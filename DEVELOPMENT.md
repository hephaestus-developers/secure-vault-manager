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
| **`svm-transfer`** | Chuyển đổi dữ liệu: Trình nhập dữ liệu từ Bitwarden JSON, 1Password `.1pux`, KeePass XML, trình duyệt CSV; trình xuất file `.svm` mã hóa. |
| **`svm-system`** | Tích hợp hệ điều hành: Tương tác với Keyring hệ thống (Secret Service / Keychain / Credential Manager), phát hiện sleep/wake để auto-lock. |
| **`svm-core`** | Lõi ứng dụng: `FfiContext` gom vault, SSH agent, browser bridge, cài đặt và sự kiện thành một API Rust (trả về JSON theo `docs/04. FFI Contract.md`). Vẫn giữ lớp C-ABI cũ (`svm_*`). |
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
├── scripts/                 # Bộ script chuẩn hóa quy trình phát triển
│   ├── build.sh             # Biên dịch workspace bằng Cargo (Debug/Release)
│   ├── run.sh               # Chạy ứng dụng Desktop, CLI hoặc Native Host
│   ├── build-extension.sh   # Biên dịch & đóng gói Browser Extension
│   ├── install-native-host.sh # Cài đặt manifest Native Host cục bộ cho dev
│   ├── test.sh              # Chạy toàn bộ bộ kiểm thử Cargo (unit + doc)
│   ├── lint.sh              # Kiểm tra chất lượng mã (Clippy, Rustdoc, oxlint)
│   ├── format.sh            # Định dạng mã nguồn (rustfmt, prettier)
│   └── clean.sh             # Dọn dẹp build artifacts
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

---

## 4. Quy Trình Biên Dịch & Khởi Chạy (Build & Run)

Tất cả các thao tác chính đều được tự động hóa thông qua các script trong thư mục `scripts/`:

### 4.1. Biên Dịch Dự Án (`scripts/build.sh`)

```bash
# Biên dịch toàn bộ workspace ở chế độ Debug (mặc định, kết quả ở target/debug)
./scripts/build.sh

# Biên dịch toàn bộ ở chế độ tối ưu Release (kết quả ở target/release)
./scripts/build.sh --release

# Chỉ biên dịch ứng dụng Desktop (binary svm)
./scripts/build.sh --app-only

# Chỉ biên dịch lõi svm-core
./scripts/build.sh --core-only

# Chỉ biên dịch công cụ dòng lệnh svm-cli
./scripts/build.sh --cli-only
```

### 4.2. Khởi Chạy Ứng Dụng (`scripts/run.sh`)

```bash
# Khởi chạy ứng dụng Desktop (tương đương: cargo run -p svm-desktop)
./scripts/run.sh --app

# Chạy thử với thư mục dữ liệu riêng, không đụng tới kho thật
SVM_DATA_DIR=/tmp/svm-test ./scripts/run.sh --app

# Khởi chạy bản dựng Release của ứng dụng Desktop
./scripts/run.sh --app -r

# Khởi chạy công cụ dòng lệnh CLI
./scripts/run.sh --cli -- --help
./scripts/run.sh --cli -- vault list

# Chạy thử nghiệm tiến trình Native Messaging Host
./scripts/run.sh --host
```

### 4.3. Đóng Gói Browser Extension (`scripts/build-extension.sh`)

Script này sẽ build TypeScript, đồng bộ assets, tạo bản phân phối cho cả Chrome và Firefox, đồng thời nén thành các tệp `.zip`:

```bash
./scripts/build-extension.sh
```

Kết quả xuất ra tại `extension/dist/`:

- `extension/dist/chrome/`: Bản dựng unpacked cho Chrome, Brave, Edge.
- `extension/dist/firefox/`: Bản dựng unpacked cho Mozilla Firefox.
- `extension/dist/secure-vault-manager-chrome.zip`: Gói nén nộp Chrome Web Store.
- `extension/dist/secure-vault-manager-firefox.zip`: Gói nén nộp Mozilla AMO.
- `extension/dist/extension-source-code.zip`: Gói mã nguồn phục vụ Mozilla Code Review.

### 4.4. Cài Đặt Native Host Manifest Cục Bộ (`scripts/install-native-host.sh`)

Để Extension trên trình duyệt có thể kết nối với binary `svm-native-host` trong quá trình phát triển trên máy của bạn:

```bash
# Cấu hình Native Messaging Host cho tất cả trình duyệt đã cài đặt trên máy
./scripts/install-native-host.sh
```

---

## 5. Quy Trình Kiểm Thử & Đảm Bảo Chất Lượng (Testing & QA)

Dự án áp dụng bộ quy chuẩn kiểm thử nghiêm ngặt đa tầng.

### 5.1. Chạy Toàn Bộ Kiểm Thử (`scripts/test.sh`)

Script này chạy:

1. **Cargo Unit Tests:** Unit tests trên toàn bộ các crate trong workspace (kể cả `svm-desktop`).
2. **Rustdoc Tests:** Kiểm tra tính hợp lệ của các đoạn code mẫu trong tài liệu doc-comments.

```bash
./scripts/test.sh
```

### 5.2. Kiểm Tra Chất Lượng Mã Nguồn (`scripts/lint.sh`)

```bash
./scripts/lint.sh
```

Script sẽ kiểm tra:

- `cargo clippy`: Phát hiện code smells, tối ưu hiệu năng và an toàn bộ nhớ Rust.
- `cargo doc`: Đảm bảo không có broken links hoặc cảnh báo tài liệu.
- `cargo deny`: Kiểm tra giấy phép mã nguồn và lỗ hổng bảo mật của dependencies bên thứ ba.
- `oxlint`: Kiểm tra lỗi tĩnh cho toàn bộ mã nguồn TypeScript của Browser Extension.

### 5.3. Định Dạng Mã Nguồn Chuẩn Hóa (`scripts/format.sh`)

```bash
# Tự động format toàn bộ mã nguồn trong repo (Rust, TypeScript, JSON, Markdown)
./scripts/format.sh

# Kiểm tra định dạng trong CI/CD mà không chỉnh sửa file
./scripts/format.sh --check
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

Ứng dụng `svm-desktop` liên kết trực tiếp crate `svm-core`; không còn ranh giới C++ hay cxx bridge:

- **Lõi:** `svm_core::FfiContext` ([`crates/svm-core/src/bridge.rs`](crates/svm-core/src/bridge.rs)) trả về các struct kết quả (`FfiStringResult`, `FfiBoolResult`...) với payload JSON theo [04. FFI Contract](docs/04.%20FFI%20Contract.md).
- **Desktop:** [`crates/svm-desktop/src/core.rs`](crates/svm-desktop/src/core.rs) bọc `FfiContext` thành API có kiểu (`Core`), và chuyển sự kiện của lõi (khóa/mở khóa, mục thay đổi, yêu cầu ký SSH...) thành `CoreEvent` cho `AppState`.

### Quy Tắc Khi Thêm Chức Năng Lõi

1. Thêm method vào `FfiContext` trong `svm-core`, giữ đúng định dạng JSON đã đặc tả (cập nhật docs/04 nếu đổi hợp đồng).
2. Bọc method đó trong `Core` (`svm-desktop/src/core.rs`) và parse JSON thành kiểu Rust tại đây, để các view không xử lý JSON thô.
3. Các lệnh có thể chạy KDF lâu (mở khóa, đổi mật khẩu, nhập/xuất) phải chạy trên background executor, không chặn luồng giao diện.
4. Lớp C-ABI cũ (`svm_*`, `extern "C"`) vẫn còn trong `svm-core`: mọi hàm `extern "C"` phải bọc `catch_unwind` và giải phóng bộ nhớ qua `svm_free_*`.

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

- [ ] Chạy `./scripts/format.sh` để format chuẩn toàn bộ file.
- [ ] Chạy `./scripts/lint.sh` đạt 0 lỗi cảnh báo (Clippy, Oxlint).
- [ ] Chạy `./scripts/test.sh` 100% bài test vượt qua thành công.

---

## 9. Bản Đồ Tài Liệu Kỹ Thuật Chuyên Sâu (`docs/`)

Để tìm hiểu sâu hơn về từng thành phần kiến trúc, hãy tham khảo bộ 12 tài liệu kỹ thuật trong thư mục `docs/`:

| Tài Liệu | Nội Dung Trọng Tâm |
| :--- | :--- |
| [STYLE_GUIDELINE.md](STYLE_GUIDELINE.md) | Quy chuẩn giao diện: design tokens sáng/tối, bảng màu và phân cấp CTA. |
| [01. BRD](docs/01.%20BRD%20-%20Business%20Requirements%20Document.md) | Yêu cầu nghiệp vụ, mục tiêu chiến lược và phạm vi của hệ thống. |
| [02. SRS](docs/02.%20SRS%20-%20System%20Requirements%20Specification.md) | Đặc tả chi tiết các yêu cầu chức năng (FR) và phi chức năng (NFR). |
| [03. SAD](docs/03.%20SAD%20-%20Software%20Architecture%20Document.md) | Kiến trúc phân tầng, phân rã 14 crates, mô hình luồng và xử lý đồng thời. |
| [04. FFI Contract](docs/04.%20FFI%20Contract.md) | Hợp đồng JSON giữa lõi và ứng dụng, kèm đặc tả lớp C-ABI cũ (sở hữu bộ nhớ, xử lý lỗi). |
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
