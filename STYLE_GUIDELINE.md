# SECURE VAULT MANAGER — DESIGN & UI/UX STYLE GUIDELINE

**Phiên bản:** 2.1 (Đồng bộ với ứng dụng GPUI Kit `crates/svm-desktop`)  
**Tác giả:** Đội ngũ Thiết kế & Phát triển Secure Vault Manager  
**Nền tảng:** Rust + GPUI Kit 1.0 — Linux (Wayland/X11), Windows, macOS  

---

## 1. Nguyên tắc thiết kế

1. **Hai tông nền:** `chrome` cho thanh tiêu đề, sidebar và nền màn hình khóa/Onboarding; `background` cho danh sách mục và khung chi tiết. `surface` chỉ dùng cho bề mặt nổi (thẻ màn hình khóa, hộp thoại), `surfaceOverlay` cho menu.
2. **Nhóm bằng viền, không bằng nền:** nhóm nội dung trong một khung (`widgets::section_card`) là đường viền `1px` trên chính nền của khung, không tô nền khác.
3. **Một màu nhấn:** xanh petrol (`info`) chỉ dùng cho hành động chính, focus, liên kết và mục đang chọn trong **nội dung** (danh sách mục, danh sách phiên bản).
4. **Điều hướng dùng nền trung tính:** mục đang chọn ở sidebar, thanh điều hướng Settings và các bước Onboarding dùng `hover2`, không dùng màu nhấn, để không tranh với mục chọn trong danh sách.
5. **Ít viền:** mục chọn trong danh sách chỉ tô nền, không viền; nút biểu tượng phụ là `ghost`, chỉ hiện nền khi rê chuột.
6. **Đỏ chỉ dành cho hành động nguy hiểm.** Khóa kho không dùng màu đỏ. Mục menu nguy hiểm đang bị vô hiệu hóa hiển thị màu xám.
7. **Độ tương phản chữ tối thiểu 4.5:1** (trừ chữ bị vô hiệu hóa).
8. **Không emoji.** Dùng biểu tượng SVG qua `widgets::icon` / `widgets::button_icon`.

## 2. Cách dùng màu

- Giá trị màu nằm ở `LIGHT` / `DARK` (`Tokens`) trong `crates/svm-desktop/src/theme.rs`. Không viết mã màu trực tiếp trong view.
- Trong view, đọc token bằng `Palette::get(cx)` (ví dụ `p.surface`, `p.info`).
- `theme::apply` ánh xạ token sang theme của GPUI Component (nút, ô nhập, menu, dialog), nên thành phần dựng sẵn tự theo đúng bảng màu.
- Token mới phải được thêm vào `Tokens` và `Palette`, vào cả `LIGHT` và `DARK`, và vào `theme::apply` nếu thành phần GPUI Component cần dùng.

## 3. Bảng màu

| Token | Light | Dark |
| :--- | :--- | :--- |
| `background` | `#ffffff` | `#171e26` |
| `chrome` | `#eef1f4` | `#10151b` |
| `surface` | `#ffffff` | `#1b232c` |
| `field` | `#f5f7f9` | `#131a21` |
| `surfaceOverlay` | `#ffffff` | `#232d38` |
| `foreground` | `#17212b` | `#e4eaf0` |
| `mutedForeground` | `#526070` | `#97a5b3` |
| `border` | `#e1e6eb` | `#29333e` |
| `borderStrong` | `#c9d1d9` | `#374553` |
| `borderInput` | `#7a8896` | `#6b7b8b` |
| `borderFocus` | `#0d7480` | `#5ec4cc` |
| `tabRail` | `#17212b (10%)` | `#e4eaf0 (10%)` |
| `primary` | `#17212b` | `#e4eaf0` |
| `primaryHover` | `#2b3845` | `#cbd4dd` |
| `primaryForeground` | `#ffffff` | `#0f1419` |
| `selection` | `#0d7480 (12%)` | `#5ec4cc (16%)` |
| `hover1` | `#17212b (5%)` | `#ffffff (5%)` |
| `hover2` | `#17212b (9%)` | `#ffffff (9%)` |
| `hover3` | `#17212b (14%)` | `#ffffff (14%)` |
| `disabledBg` | `#17212b (6%)` | `#ffffff (6%)` |
| `disabledForeground` | `#17212b (45%)` | `#e4eaf0 (42%)` |
| `danger` | `#b42335` | `#ff8a8f` |
| `dangerBg` | `#fdeeee` | `#ff8a8f (12%)` |
| `dangerBorder` | `#f2c4c8` | `#ff8a8f (32%)` |
| `dangerForeground` | `#ffffff` | `#2a0608` |
| `success` | `#1b7a3d` | `#6fcf8e` |
| `successBg` | `#eaf6ee` | `#6fcf8e (12%)` |
| `successBorder` | `#b5dcc2` | `#6fcf8e (30%)` |
| `warning` | `#8f5400` | `#f0b35a` |
| `warningBg` | `#fdf4e3` | `#f0b35a (12%)` |
| `warningBorder` | `#ecd3a0` | `#f0b35a (30%)` |
| `info` | `#0d7480` | `#5ec4cc` |
| `infoHover` | `#0b646e` | `#82d6dc` |
| `infoPressed` | `#08525a` | `#3fa7b0` |
| `infoBg` | `#e3f1f2` | `#5ec4cc (12%)` |
| `infoBorder` | `#a9d2d6` | `#5ec4cc (32%)` |
| `infoForeground` | `#ffffff` | `#06181a` |
| `neutral` | `#526070` | `#97a5b3` |
| `neutralBg` | `#eef1f4` | `#97a5b3 (12%)` |
| `neutralBorder` | `#d5dce3` | `#97a5b3 (28%)` |
| `cat1` | `#1f5fa8` | `#7fb4ee` |
| `cat2` | `#0b6b75` | `#5ec4cc` |
| `cat3` | `#6a4bb5` | `#b3a0f0` |
| `cat4` | `#9a3b8f` | `#e09ad6` |
| `cat5` | `#8f5400` | `#f0b35a` |
| `cat6` | `#b2453a` | `#f29a8c` |

---

## 4. Typography, khoảng cách & bo góc

Phông: `Inter` (cỡ gốc 16px), monospace `JetBrains Mono` (`widgets::mono_font`). Thứ bậc dựa vào cỡ chữ và độ đậm, **không dựa vào chữ in hoa**.

| Cấp | Helper / lớp | Cỡ | Độ đậm | Màu |
| :--- | :--- | :--- | :--- | :--- |
| Tiêu đề mục (tên mục, tên hộp thoại) | `text_xl` | 20px | Semibold | `foreground` |
| Tiêu đề nhóm ("Login Credentials", "Appearance") | `widgets::section_title` | 14px | Semibold | `foreground` |
| Nội dung, giá trị, mục menu | `text_sm` | 14px | Regular / Medium | `foreground` |
| Nhãn trường, nhãn ô nhập ("Username / Email") | `widgets::field_label` | 12px | Medium | `mutedForeground` |
| Mô tả, thời gian, số đếm | `text_xs` | 12px | Regular | `mutedForeground` |
| Nhãn nhóm, bộ đếm bước ("BƯỚC 1/4") | `widgets::overline` | 12px | Semibold, **in hoa** | `mutedForeground` |
| Nhãn nhỏ ("2FA", "Weak", tên danh mục) | `widgets::tag` | 12px | Semibold | màu ngữ nghĩa trên nền `…Bg` |
| Mã 2FA, khóa, fingerprint | `mono_font` | 14–24px | Bold cho mã 2FA | `foreground` |

- Chữ in hoa chỉ dùng qua `widgets::overline`. Nhãn trường và tiêu đề nhóm viết thường như khóa dịch (sentence case). Không gọi `to_uppercase()` trên chuỗi hiển thị.
- Khoảng cách, bo góc và kích thước bố cục lấy từ `theme::metrics` (lưới 4px), không viết số pixel tùy ý:

| Token | Giá trị | Dùng cho |
| :--- | :--- | :--- |
| `SPACE_XS` | 4px | Biểu tượng ↔ nhãn, padding mục menu |
| `SPACE_SM` | 8px | Khoảng cách giữa các nút trong một hàng |
| `SPACE_MD` | 12px | Giữa các hàng trong một nhóm |
| `SPACE_LG` | 16px | Padding nhóm, khoảng cách giữa các nhóm |
| `SPACE_XL` | 24px | Padding khung |
| `RADIUS_SM` / `MD` / `LG` / `XL` | 4 / 6 / 8 / 12px | Tag · ô nhập, hàng danh sách, banner · nhóm · bề mặt nổi (thẻ khóa, Onboarding) |
| `MENU_MIN_W` | 240px | Chiều rộng tối thiểu menu |
| `SETTING_CONTROL_W` | 215px | Cột điều khiển trong hàng Settings |
| `INSPECTOR_MAX_W` | 880px | Độ rộng tối đa cột nội dung khung chi tiết |

- Bản Android dùng cùng cách bo góc và viền, nhưng lớn hơn một bậc cho hợp ngón tay (`ui/Theme.kt`, lấy qua `MaterialTheme.shapes`, không viết số tùy ý):

| Shape | Giá trị | Dùng cho |
| :--- | :--- | :--- |
| `extraSmall` | 6dp | Menu, thông báo |
| `small` | 8dp | Nhãn lọc |
| `medium` | 12dp | Ô nhập, ô tìm kiếm, nút |
| `large` (`GROUP_RADIUS`) | 14dp | Nhóm hàng, thẻ, nút thêm |
| `extraLarge` | 20dp | Bề mặt nổi: bảng trượt, hộp thoại, thẻ khóa |

- Nhóm hàng (`Section`, `Modifier.groupRow`) có viền và vạch ngăn `1dp`, không đổ bóng. Hình tròn chỉ dành cho núm cửa kho, công tắc và vòng đếm giờ.

---

## 5. Quy Chuẩn Thành Phần Giao Diện (Component Specifications)

### 5.1. Cửa sổ & Hộp thoại

- Cửa sổ chính dùng thanh tiêu đề riêng (client-side decoration) gồm logo, menu **Vault / Item / View / Help** và các nút cửa sổ.
- Khi kho đang khóa hoặc ở màn hình Onboarding, chỉ giữ menu **View** (ngôn ngữ, theme) và **Help**.
- Hộp thoại dùng `Dialog` / `AlertDialog` của GPUI Component qua `views::dialogs` (`ask`, `Question`). Hộp thoại có biểu mẫu phải chặn Enter tự đóng (`.on_ok(|_, _, _| false)`).
- Nhóm nội dung (`widgets::section_card`) bo `RADIUS_LG`, chỉ có viền; thẻ màn hình khóa và Onboarding bo `RADIUS_XL`, nền `surface`, đặt trên nền `chrome`.
- Thanh tiêu đề hiện tên kho đang mở (đậm) kèm tên ứng dụng (xám) khi đã mở khóa.
- Vùng cuộn có nội dung bị cắt (trang Settings) hiện dải mờ cao `32px` ở đáy, chuyển dần sang màu nền hộp thoại, cho tới khi cuộn tới cuối. Đổi tab thì trang mới bắt đầu từ đầu.
- Khung chi tiết ẩn nhóm trống (Notes không có nội dung, trừ Secure Note); nhóm Attachments thu gọn còn một hàng khi chưa có tệp.

### 5.2. Context Menu & Dropdown

- Dùng `ContextMenuExt::context_menu` và `PopupMenu` cho menu thanh tiêu đề, chuột phải trên danh sách mục (kèm submenu **Move to Vault**) và khay hệ thống.
- Chuột phải vào một mục chỉ mở menu cho mục đó, **không** đổi mục đang chọn ở cột 2 hay cột 3 (trừ khi chọn `Edit`).

### 5.3. Các Nút Bấm

1. **Primary (CTA):** `Button::primary()`, nền tương phản cao ở cả hai theme. Chỉ một CTA trong mỗi vùng.
2. **Secondary:** `Button::outline()` cho hành động phụ có chữ (Cancel, Generate). Nút chỉ có biểu tượng đứng cạnh nút chính dùng `widgets::action_icon_button` (ghost, cùng chiều cao).
3. **Nút thao tác trong biểu mẫu** (`+ Add Custom Field`, `+ Setup 2FA`, `Generate SSH Key`, `Attach File...`): rộng bằng ô nhập phía trên, viền liền `1px`.
4. **Danger:** `Button::danger()`, chỉ dùng cho xóa vĩnh viễn, xóa kho, đặt lại dữ liệu. Khóa kho không dùng màu đỏ.

### 5.4. Ô Nhập Liệu

- Dùng `Input` / `InputState` của GPUI Component; trường bí mật dùng `masked(true)` và nút hiện/ẩn.
- Bí mật được hiện tạm thời tự ẩn lại sau 10 giây.

---

## 6. Hướng Dẫn Triển Khai Kỹ Thuật (GPUI Kit)

### 6.1. Màu sắc theo theme

Không kiểm tra theme bằng `if dark { ... }` trong view. Lấy màu từ palette hiện hành:

```rust
let p = *Palette::get(cx);
div().bg(p.surface).border_1().border_color(p.border).text_color(p.foreground)
```

### 6.2. Chuỗi hiển thị

Mọi chuỗi hiển thị đi qua `tr("...")` (`crates/svm-desktop/src/i18n.rs`). Khóa tiếng Anh là chuỗi gốc; bản dịch nằm trong `crates/svm-desktop/resources/i18n/vi.json`.

### 6.3. Bảo vệ Dữ liệu Bí mật khi Chỉnh sửa Từng Phần

`list_items` trả về bản ghi tóm tắt (`to_summary_json()`, không kèm `password`, `totpSecret`, `notes`, `cardNumber`, `cardCvv`, `customFields`; `cardDetails` chỉ còn loại thẻ và ngân hàng, `identityDetails` chỉ còn tên, công ty và email). Vì vậy, khi thực hiện thao tác nhanh từ Context Menu hoặc menu (sao chép bí mật, Toggle Favorite, Move to Vault), luôn phải nạp đầy đủ bản ghi qua `Core::get_item(id)` trước khi sao chép hoặc gọi `upsert_item`.

---

## 7. Tiêu Chuẩn Nghiệm Thu Thiết Kế (Design Acceptance Criteria)

- [x] **Bảng màu sáng/tối & CTA nhất quán:** Nút CTA giữ tương phản cao ở cả hai theme; icon SVG đổi màu theo token.
- [x] **Đường Viền Hairline 1px & Bo góc Chuẩn hoá:** Nhóm nội dung chỉ có viền `1px`, bo góc theo `theme::metrics`.
- [x] **Hai tông nền & trạng thái chọn nhất quán:** điều hướng dùng nền trung tính, nội dung dùng màu nhấn, không viền chọn.
- [x] **Không chữ in hoa ngoài `overline`:** nhãn trường và tiêu đề nhóm viết thường.
- [x] **Menubar & Context Menu Tích hợp:** 4 menu phẳng (`Vault`, `Item`, `View`, `Help`) trên thanh tiêu đề, Context Menu hỗ trợ `Move to Vault` không làm nhảy focus ngoài ý muốn.
- [x] **An toàn hiển thị & Bản địa hóa:** 100% nhãn có mặt trong `en.json` và `vi.json`, cắt chuỗi dài bằng `text_ellipsis`, không hiển thị emoji hay mã số kỹ thuật thô (như COSE `-7`) chưa giải thích.
