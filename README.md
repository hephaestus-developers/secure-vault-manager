<div align="center">

<img src="crates/svm-desktop/resources/icons/brand/app_logo.svg" alt="Logo Secure Vault Manager" width="112" height="112" />

# Secure Vault Manager

**Trình quản lý mật khẩu, passkey và mã 2FA lưu ngay trên máy của bạn.**

Không cần tài khoản. Không đồng bộ đám mây. Không theo dõi.

[Tính năng](#tính-năng) · [Cài đặt](#cài-đặt) · [Bắt đầu](#bắt-đầu) · [Trình duyệt](#kết-nối-trình-duyệt) · [Bảo mật](#bảo-mật) · [Phát triển](#phát-triển)

</div>

> [!WARNING]
> **Đang dùng bản cũ? Hãy sao lưu kho trước khi nâng cấp.**
> Lần đầu mở khóa bằng Master Password, kho cũ được chuyển sang định dạng mới. Sau đó bản cũ không mở được kho nữa. Xem [CHANGELOG](CHANGELOG.md).

## Tính năng

| Tính năng | Bạn làm được gì |
| :--- | :--- |
| **Kho mã hóa** | Tạo nhiều kho, đính kèm tệp, xem lại tối đa 20 phiên bản cũ của mỗi mục |
| **Tự động điền** | Điền và lưu mật khẩu trên Chrome, Edge, Brave và Firefox |
| **Passkey** | Đăng nhập trang web mà không cần mật khẩu |
| **Mã 2FA** | Tạo mã dùng một lần, quét mã QR ngay trên màn hình |
| **SSH Agent** | Dùng khóa Ed25519 và duyệt từng lần ký (Linux, macOS) |
| **Mở khóa nhanh** | Dùng vân tay hoặc xác thực của hệ điều hành |
| **Nhập dữ liệu** | Từ Bitwarden (JSON không mã hóa), 1Password (`.1pux`), KeePass (XML) và CSV |
| **Giao diện** | Tiếng Việt và tiếng Anh, nền sáng và tối |

**Chín loại mục:** đăng nhập, passkey, thẻ, giấy tờ cá nhân, ghi chú, khóa SSH, cơ sở dữ liệu, máy chủ và Wi-Fi. Bạn có thể thêm trường riêng cho từng mục.

## Cài đặt

Dự án **chưa phát hành bộ cài trên GitHub**. Hiện tại bạn cần tự dựng ứng dụng từ mã nguồn.

1. Cài các công cụ trong [DEVELOPMENT.md](DEVELOPMENT.md): Rust stable và (trên Linux) các thư viện X11/Wayland mà giao diện GPUI cần.
2. Chạy các lệnh sau trên Linux hoặc macOS:

```bash
git clone https://github.com/hephaestus-developers/secure-vault-manager.git
cd secure-vault-manager
./scripts/build.sh --release
./scripts/run.sh --app -r
```

Để tạo bộ cài, xem hướng dẫn cho [Linux](packaging/linux/README.md), [Windows](packaging/windows/README.md) hoặc [macOS](packaging/macos/README.md).

## Bắt đầu

1. **Đặt Master Password.** Chọn mật khẩu dài và không dùng ở nơi khác.
2. **Cất Khóa khôi phục.** Ghi lại mã 24 ký tự và giữ ở nơi an toàn, ngoài máy tính này.
3. **Thêm mục đầu tiên.** Nhấn `Ctrl+N`, nhập thông tin rồi nhấn `Ctrl+S`.

> [!IMPORTANT]
> Nếu mất cả Master Password lẫn Khóa khôi phục, **không ai lấy lại được dữ liệu cho bạn**, trừ khi bạn đã bật mở khóa nhanh và vẫn dùng được nó.

| Phím tắt | Việc cần làm |
| :--- | :--- |
| `Ctrl+N` | Tạo mục mới |
| `Ctrl+F` | Tìm kiếm |
| `Ctrl+E` | Sửa mục |
| `Ctrl+S` | Lưu |
| `Ctrl+L` | Khóa kho |
| `F1` | Xem tất cả phím tắt |

Trên macOS, dùng `Cmd` thay cho `Ctrl`.

## Kết nối trình duyệt

1. Cài tiện ích: [Chrome, Edge, Brave](https://chromewebstore.google.com/detail/secure-vault-manager/jfgmpgpijiloaglplchmjomeboglioec) hoặc [Firefox](https://addons.mozilla.org/en-US/firefox/addon/secure-vault-manager-extension/).
2. Mở ứng dụng trên máy tính và bật **Tích hợp trình duyệt** trong phần Cài đặt.
3. Mở trang đăng nhập và chọn tài khoản trong gợi ý ở ô nhập.

Nhấn `Ctrl+Shift+L` (macOS: `Cmd+Shift+L`) để mở cửa sổ tiện ích.

Mật khẩu của trang HTTPS **không được điền vào trang HTTP**, vì người khác trong mạng có thể đọc được. Trang trên chính máy bạn (`localhost`) vẫn dùng bình thường.

## Bảo mật

**Dữ liệu được bảo vệ thế nào**

- Kho và tệp đính kèm được mã hóa bằng ChaCha20-Poly1305.
- Khóa mở kho được tạo từ Master Password qua 600.000 vòng PBKDF2-HMAC-SHA256, giúp việc đoán mật khẩu chậm hơn nhiều.
- Khóa giải mã được xóa khỏi bộ nhớ khi kho khóa.
- Kho tự khóa khi bạn không thao tác. Trên Linux, kho cũng có thể khóa khi máy ngủ.
- Dữ liệu kho không được tải lên máy chủ. Tính năng tải biểu tượng trang web mặc định tắt. Nếu bật, ứng dụng sẽ kết nối tới trang đó.

**Giới hạn cần biết**

- Ứng dụng không bảo vệ được máy đã nhiễm mã độc hoặc bị người khác chiếm quyền quản trị.
- Khi kho đang mở, chương trình khác chạy bằng tài khoản của bạn có thể kết nối tới ứng dụng và lấy mật khẩu.
- Tệp xuất ra CSV hoặc JSON **không được mã hóa**. Hãy xóa ngay khi dùng xong.
- Dự án chưa có tài liệu nào về kiểm tra bảo mật độc lập.

Đọc thêm: [Mô hình đe dọa](docs/09.%20Threat%20Model.md) · [Định dạng kho](docs/05.%20Vault%20File%20Format.md) · [Quyền riêng tư](PRIVACY_POLICY.md)

## Phát triển

| Thư mục | Nội dung |
| :--- | :--- |
| `crates/` | Toàn bộ mã Rust: lõi mã hóa, kho, passkey, SSH và ứng dụng máy tính (`svm-desktop`, giao diện GPUI) |
| `extension/` | Tiện ích trình duyệt viết bằng TypeScript |
| `docs/` | Tài liệu thiết kế |
| `packaging/` | Công cụ tạo bộ cài |

```bash
./scripts/test.sh             # Kiểm thử toàn bộ workspace Rust
./scripts/lint.sh             # Kiểm tra mã nguồn
./scripts/build-extension.sh  # Dựng tiện ích

# Kiểm thử tiện ích
cd extension
pnpm install
pnpm run test
```

Xem [hướng dẫn phát triển](DEVELOPMENT.md), [quy tắc viết mã](STYLE_GUIDELINE.md) và [lịch sử thay đổi](CHANGELOG.md).

## Giấy phép

Xem tệp [LICENSE](LICENSE) (MIT). © 2026 Hephaestus Developers.
