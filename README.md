<div align="center">

<img src="crates/svm-desktop/resources/icons/brand/app_logo.svg" alt="Logo Secure Vault Manager" width="112" height="112" />

# Secure Vault Manager

**Trình quản lý mật khẩu, passkey và mã 2FA lưu ngay trên máy của bạn.**

Không cần tài khoản. Không đồng bộ đám mây. Không theo dõi.

[Tính năng](#tính-năng) · [Cài đặt](#cài-đặt) · [Bắt đầu](#bắt-đầu) · [Trình duyệt](#dùng-với-trình-duyệt) · [Sao lưu](#sao-lưu-và-chuyển-dữ-liệu) · [Bảo mật](#bảo-mật-và-quyền-riêng-tư) · [Hỏi đáp](#câu-hỏi-thường-gặp)

</div>

> [!WARNING]
> **Đang dùng bản cũ? Hãy sao lưu kho trước khi nâng cấp.**
> Lần mở khóa đầu tiên sau khi nâng cấp sẽ chuyển kho sang định dạng mới. Sau đó bản cũ không mở được kho này nữa. Xem [CHANGELOG](CHANGELOG.md).

## Tính năng

| Tính năng | Bạn làm được gì |
| :--- | :--- |
| **Kho mã hóa** | Tạo nhiều kho, đính kèm tệp, xem lại tối đa 20 phiên bản cũ của mỗi mục |
| **Tự động điền** | Điền và lưu mật khẩu trên Chrome, Edge, Brave và Firefox |
| **Passkey** | Đăng nhập trang web mà không cần mật khẩu |
| **Mã 2FA** | Tạo mã dùng một lần, quét mã QR ngay trên trang web |
| **SSH Agent** | Dùng khóa Ed25519, ECDSA và RSA để đăng nhập SSH và ký Git, duyệt từng lần ký |
| **Environments** | Giữ biến môi trường trong kho, đưa vào lệnh khi chạy thay cho tệp `.env` |
| **Dòng lệnh** | `svm-cli` dùng kho đang mở trong ứng dụng, bạn duyệt thay vì nhập mật khẩu |
| **Trợ lý AI (MCP)** | Trợ lý xin chạy lệnh với bí mật bạn chia sẻ mà không nhìn thấy giá trị trong kho |
| **Mở khóa nhanh** | Dùng vân tay, Touch ID, Windows Hello hoặc mật khẩu hệ điều hành |
| **Nhập dữ liệu** | Từ bản sao lưu `.svm` hoặc tệp `.json` do chính ứng dụng xuất |
| **Chia sẻ bản sao lưu** | Gửi bản sao lưu cho kho của người khác mà không cần chia sẻ mật khẩu |
| **Android** | Xem và sửa mục, điền mật khẩu, mở khóa bằng vân tay, đồng bộ với máy tính qua mạng nội bộ hoặc tệp |
| **Giao diện** | Tiếng Việt và tiếng Anh, nền sáng và tối. Tiện ích trình duyệt dùng theo ứng dụng |

**Mười một loại mục:** đăng nhập, thẻ, giấy tờ cá nhân, ghi chú, khóa SSH, cơ sở dữ liệu, máy chủ, Wi-Fi, tài khoản ngân hàng, ví tiền mã hóa và môi trường. Bạn có thể thêm trường riêng cho từng mục: văn bản, văn bản ẩn, Có/Không hoặc ngày.

## Cài đặt

Bản hiện tại: **2026.12.2**. Tải bộ cài trên trang [Releases](https://github.com/hephaestus-developers/secure-vault-manager/releases) của dự án, rồi kiểm tra tệp bằng `SHA256SUMS` đi kèm:

```bash
sha256sum -c SHA256SUMS --ignore-missing
```

### Linux (x86_64)

| Bản phân phối | Tệp | Cách cài |
| :--- | :--- | :--- |
| Debian, Ubuntu, Linux Mint | `.deb` | `sudo apt install ./secure-vault-manager_2026.12.2_amd64.deb` |
| Fedora, RHEL | `.rpm` | `sudo dnf install ./secure-vault-manager-2026.12.2-1.x86_64.rpm` |
| Mọi bản phân phối | `.AppImage` | `chmod +x secure-vault-manager-2026.12.2-x86_64.AppImage` rồi mở tệp đó |

Bản `.deb` và `.rpm` thêm ứng dụng vào menu, kèm hai lệnh `svm` (ứng dụng) và `svm-cli` (dòng lệnh).

### Windows và macOS

Bộ cài cho Windows (`.msi`, `.exe`) và macOS (`.dmg`, `.pkg`) hiện phải tự tạo. Xem hướng dẫn cho [Windows](packaging/windows/README.md) và [macOS](packaging/macos/README.md).

### Android

Ứng dụng cho Android 8.0 trở lên hiện phải tự tạo. Xem [hướng dẫn](android/README.md). Để đồng bộ với máy tính, chọn **Cài đặt → Dữ liệu & Sao lưu → Đồng bộ với điện thoại** rồi quét mã QR bằng ứng dụng. Hai thiết bị kết nối thẳng qua mạng nội bộ; ứng dụng không dùng mạng cho việc gì khác. Bạn cũng có thể đồng bộ qua một tệp `.svm` đã mã hóa.

### Từ mã nguồn

Cài các công cụ trong [DEVELOPMENT.md](DEVELOPMENT.md), rồi chạy:

```bash
git clone https://github.com/hephaestus-developers/secure-vault-manager.git
cd secure-vault-manager
./scripts/build.sh --release
./scripts/run.sh --app -r
```

## Bắt đầu

Lần đầu mở ứng dụng, bạn sẽ được hướng dẫn qua ba bước:

1. **Đặt Master Password.** Chọn mật khẩu dài, dễ nhớ với bạn và không dùng ở nơi khác. Đây là mật khẩu duy nhất bạn cần nhớ.
2. **Cất Khóa khôi phục.** Đây là mã 24 ký tự dạng `XXXX-XXXX-XXXX-XXXX-XXXX-XXXX`, và **chỉ hiện một lần**. Hãy ghi ra giấy hoặc lưu ở nơi an toàn ngoài máy tính này.
3. **Thêm mục đầu tiên.** Nhấn `Ctrl+N`, nhập thông tin rồi nhấn `Ctrl+S`.

> [!IMPORTANT]
> Không ai, kể cả nhóm phát triển, lấy lại được dữ liệu nếu bạn mất **cả** Master Password lẫn Khóa khôi phục. Có một ngoại lệ: bạn đã bật mở khóa nhanh và vẫn dùng được nó.

### Phím tắt

| Phím tắt | Việc cần làm |
| :--- | :--- |
| `Ctrl+N` | Tạo mục mới |
| `Ctrl+F` | Tìm kiếm |
| `Ctrl+E` | Sửa mục đang chọn |
| `Ctrl+S` | Lưu |
| `Esc` | Hủy sửa |
| `↑` `↓` | Chọn mục trước hoặc sau |
| `Ctrl+L` | Khóa kho |
| `Ctrl+,` | Mở Cài đặt |
| `Ctrl+B` | Thu gọn hoặc mở rộng thanh bên |
| `Ctrl+T` | Đổi giao diện sáng hoặc tối |
| `Ctrl+Q` | Thoát |
| `F1` | Xem tất cả phím tắt |

Trên macOS, dùng `Cmd` thay cho `Ctrl`.

### Khóa và mở khóa

- **Tự khóa.** Kho tự khóa sau 15 phút không thao tác. Bạn có thể đổi thành 1, 5, 30 phút, 1 giờ hoặc không bao giờ trong **Cài đặt › Bảo mật & Quyền riêng tư**. Trên Linux, kho cũng có thể khóa khi máy ngủ hoặc khóa màn hình.
- **Mở khóa nhanh.** Bật trong **Cài đặt › Bảo mật & Quyền riêng tư**. Ứng dụng dùng vân tay hoặc hộp thoại xác thực của hệ thống trên Linux, Touch ID trên macOS và Windows Hello trên Windows. Nút này chỉ hiện ở màn khóa khi bạn đã bật và máy có hỗ trợ.
- **Quên Master Password?** Ở màn khóa, chọn **Quên mật khẩu? Sử dụng Khóa khôi phục**, nhập khóa rồi đặt Master Password mới.

## Dùng với trình duyệt

### Cài đặt

1. Cài tiện ích: [Chrome, Edge, Brave](https://chromewebstore.google.com/detail/secure-vault-manager/jfgmpgpijiloaglplchmjomeboglioec) hoặc [Firefox](https://addons.mozilla.org/en-US/firefox/addon/secure-vault-manager-extension/).
2. Trong ứng dụng, mở **Cài đặt › Tích hợp Trình duyệt** và bật **Bật tích hợp trình duyệt**.
3. Mở lại trình duyệt nếu tiện ích vẫn báo chưa kết nối được.

Tiện ích không lưu mật khẩu. Nó lấy dữ liệu từ ứng dụng trên máy bạn, nên ứng dụng cần được cài đặt.

### Sử dụng

- **Điền mật khẩu.** Nhấn vào ô tên đăng nhập trên trang, rồi chọn tài khoản trong danh sách gợi ý.
- **Mở cửa sổ tiện ích.** Nhấn vào biểu tượng tiện ích, hoặc nhấn `Ctrl+Shift+L` (macOS: `Cmd+Shift+L`). Tại đây bạn có thể điền, sao chép tên đăng nhập, mật khẩu, mã 2FA, hoặc tạo mật khẩu mới.
- **Lưu đăng nhập mới.** Sau khi bạn đăng nhập, tiện ích hỏi có lưu tài khoản không. Chọn **Không bao giờ với trang này** để tiện ích không hỏi lại ở trang đó.
- **Passkey.** Khi trang web tạo hoặc dùng passkey, tiện ích hỏi bạn xác nhận. Passkey được lưu trong kho.
- **Thêm mã 2FA.** Trong cửa sổ tiện ích, nhấn nút quét QR, rồi kéo khung quanh mã QR trên trang.

Mật khẩu và mã 2FA được chép bằng ứng dụng, nên không hiện trong lịch sử bộ nhớ tạm và được tự xóa sau một lúc. Khi kho đang khóa, bạn mở khóa bằng sinh trắc học, trong cửa sổ tiện ích hoặc trong ứng dụng. Đừng nhập Master Password vào ô trên trang web.

> [!NOTE]
> Để bảo vệ bạn, tiện ích **không điền mật khẩu của trang HTTPS vào trang HTTP**, vì người khác trong mạng có thể đọc được. Trang trên chính máy bạn (`localhost`) vẫn dùng bình thường.

## Sao lưu và chuyển dữ liệu

Mở **Cài đặt › Dữ liệu & Sao lưu**, hoặc vào menu **Kho dữ liệu › Nhập dữ liệu…** hay **Xuất dữ liệu / Sao lưu…**.

| Việc cần làm | Cách làm | Lưu ý |
| :--- | :--- | :--- |
| Sao lưu kho | **Xuất bản sao lưu…** tạo tệp `.svm` đã mã hóa | Có thể cất tệp trên ổ ngoài hoặc dịch vụ đám mây |
| Gửi dữ liệu cho người khác | Người nhận gửi bạn khóa công khai (**Sao chép khóa công khai**), bạn chọn **Xuất cho người nhận…** | Chỉ kho của người nhận mở được tệp, và không cần mật khẩu chung |
| Xuất không mã hóa | **Xuất văn bản thô…** tạo tệp JSON giữ đủ mọi trường, kể cả passkey | Tệp này **không được mã hóa**. Ai có tệp cũng đọc được mật khẩu, nên hãy xóa ngay khi dùng xong |

### Dữ liệu nằm ở đâu

Cách sao lưu đơn giản nhất là sao chép toàn bộ thư mục này khi ứng dụng đã đóng:

| Hệ điều hành | Thư mục |
| :--- | :--- |
| Linux | `~/.local/share/hephaestus/secure-vault-manager` |
| macOS | `~/Library/Application Support/Hephaestus/SecureVaultManager` |
| Windows | `%APPDATA%\Hephaestus\SecureVaultManager` |

### Dòng lệnh

`svm-cli` làm được hầu hết các việc trên mà không cần giao diện, ví dụ:

```bash
svm-cli status                                   # Kho đã thiết lập và đang mở hay khóa
svm-cli item list --search github                # Tìm mục
svm-cli password generate --length 24            # Tạo mật khẩu
svm-cli export --format svm --output backup.svm  # Sao lưu có mã hóa
```

Bật **Cài đặt › Nhà phát triển › Cho phép truy cập từ dòng lệnh** để dùng kho đang mở trong ứng dụng: ứng dụng hỏi bạn duyệt, không cần Master Password. Khi không có ứng dụng, lệnh hỏi Master Password; trong script, dùng `--password-stdin` hoặc biến môi trường `SVM_MASTER_PASSWORD`. `export`, `import` và `identity` luôn cần Master Password. Chạy `svm-cli help` để xem tất cả lệnh.

### Dành cho developer

```bash
# Đọc một giá trị. Trong ứng dụng, bấm nút liên kết cạnh một trường để lấy tham chiếu
svm-cli read "svm://Work/Postgres/password"

# Nhập tệp .env vào kho, rồi chạy lệnh với các biến đó
svm-cli env create Staging --from .env
svm-cli run --env Staging -- npm start

# Điền bí mật vào tệp mẫu có {{ svm://Work/Postgres/password }}
svm-cli inject --in config.tpl.yml --out config.yml

# Ký commit của repository này bằng khóa SSH trong kho, rồi kiểm tra thiết lập
svm-cli ssh git-setup --key "GitHub"
svm-cli ssh doctor

# Kết nối trợ lý AI: in lệnh hoặc cấu hình cần thêm
svm-cli mcp config --client claude-code
```

Trợ lý AI chỉ dùng được những môi trường bạn bật **Cho phép trợ lý AI**, và bạn duyệt từng lệnh. Hãy đọc kỹ trước khi duyệt: lệnh đã chạy có thể làm bất cứ điều gì với bí mật nhận được.

## Bảo mật và quyền riêng tư

**Dữ liệu được bảo vệ thế nào**

- Kho và tệp đính kèm được mã hóa bằng ChaCha20-Poly1305.
- Khóa mở kho được tạo từ Master Password bằng Argon2id. Mỗi lần thử tốn 64 MiB bộ nhớ, nên kẻ trộm tệp kho rất khó dò mật khẩu.
- Bản sao lưu gửi cho người khác dùng mã hóa hậu lượng tử (X25519 + ML-KEM-768).
- Khóa giải mã được xóa khỏi bộ nhớ khi kho khóa.
- Dữ liệu kho không bao giờ được tải lên máy chủ. Tính năng tải biểu tượng trang web mặc định tắt. Nếu bạn bật trong **Cài đặt › Bảo mật & Quyền riêng tư**, ứng dụng sẽ kết nối tới trang web đó.

**Giới hạn cần biết**

- Ứng dụng không bảo vệ được máy đã nhiễm mã độc hoặc bị người khác chiếm quyền quản trị.
- Khi kho đang mở, chương trình độc hại chạy bằng tài khoản của bạn vẫn có thể lấy được mật khẩu.
- Dự án chưa được kiểm tra bảo mật độc lập.

Đọc thêm: [Chính sách quyền riêng tư](PRIVACY_POLICY.md) · [Mô hình đe dọa](docs/09.%20Threat%20Model.md) · [Định dạng kho](docs/05.%20Vault%20File%20Format.md)

## Câu hỏi thường gặp

**Tiện ích báo "Ứng dụng desktop chưa chạy".**
Mở ứng dụng Secure Vault Manager, hoặc nhấn **Mở Secure Vault Manager** trong cửa sổ tiện ích. Nếu vẫn không kết nối được, hãy kiểm tra rằng bạn đã bật **Bật tích hợp trình duyệt** trong Cài đặt, rồi mở lại trình duyệt.

**Tiện ích báo "Phiên bản không khớp".**
Tiện ích và ứng dụng đang khác phiên bản. Hãy cập nhật bên mà cảnh báo ghi là cũ hơn. Để xem cả hai phiên bản, rê chuột vào chữ "Secure Vault" trong cửa sổ tiện ích.

**Trang web không được điền mật khẩu.**
Hãy kiểm tra hai điều:

- Trang có dùng HTTP trong khi mật khẩu được lưu cho HTTPS không. Xem [ghi chú ở trên](#sử-dụng).
- Địa chỉ trang có khớp với trang web đã lưu trong mục đó không.

**Không thấy nút mở khóa bằng sinh trắc học.**
Hãy bật tính năng này trong **Cài đặt › Bảo mật & Quyền riêng tư**. Máy cũng phải có cảm biến vân tay hoặc dịch vụ xác thực của hệ điều hành.

**Đổi ngôn ngữ hoặc giao diện.**
Vào menu **Hiển thị › Ngôn ngữ** hoặc **Hiển thị › Giao diện**. Tiện ích trình duyệt cũng đổi theo.

## Dành cho nhà phát triển

Cách dựng, kiểm thử và đóng góp được mô tả trong [DEVELOPMENT.md](DEVELOPMENT.md). Quy tắc viết mã và giao diện nằm trong [STYLE_GUIDELINE.md](STYLE_GUIDELINE.md), tài liệu thiết kế nằm trong thư mục [docs](docs/).

## Giấy phép

[MIT](LICENSE). © 2026 Hephaestus Developers.
