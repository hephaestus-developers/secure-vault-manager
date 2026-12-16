# SECURE VAULT MANAGER — DESIGN & UI/UX STYLE GUIDELINE

**Phiên bản:** 2.0 (Đồng bộ với ứng dụng GPUI Kit `crates/svm-desktop`)  
**Tác giả:** Đội ngũ Thiết kế & Phát triển Secure Vault Manager  
**Nền tảng:** Rust + GPUI Kit 1.0 — Linux (Wayland/X11), Windows, macOS  

---

## 1. Nguyên tắc thiết kế

1. **Phân lớp bằng nền:** `chrome` (thanh tiêu đề, sidebar) → `background` → `surface` (thẻ) → `surfaceOverlay` (menu).
2. **Một màu nhấn:** xanh petrol (`info`) chỉ dùng cho hành động chính, focus và mục đang chọn.
3. **Ít viền:** danh sách phẳng; nút biểu tượng chỉ hiện nền khi rê chuột.
4. **Đỏ chỉ dành cho hành động nguy hiểm.** Khóa kho không dùng màu đỏ.
5. **Độ tương phản chữ tối thiểu 4.5:1** (trừ chữ bị vô hiệu hóa).
6. **Không emoji.** Dùng biểu tượng SVG qua `widgets::icon` / `widgets::button_icon`.

## 2. Cách dùng màu

- Giá trị màu nằm ở `LIGHT` / `DARK` (`Tokens`) trong `crates/svm-desktop/src/theme.rs`. Không viết mã màu trực tiếp trong view.
- Trong view, đọc token bằng `Palette::get(cx)` (ví dụ `p.surface`, `p.info`).
- `theme::apply` ánh xạ token sang theme của GPUI Component (nút, ô nhập, menu, dialog), nên thành phần dựng sẵn tự theo đúng bảng màu.
- Token mới phải được thêm vào `Tokens` và `Palette`, vào cả `LIGHT` và `DARK`, và vào `theme::apply` nếu thành phần GPUI Component cần dùng.

## 3. Bảng màu

| Token | Light | Dark |
| :--- | :--- | :--- |
| `background` | `#f3f5f7` | `#141a21` |
| `chrome` | `#e8ecf0` | `#0f1419` |
| `surface` | `#ffffff` | `#1b232c` |
| `field` | `#f6f8fa` | `#141b23` |
| `surfaceOverlay` | `#ffffff` | `#232d38` |
| `foreground` | `#17212b` | `#e4eaf0` |
| `mutedForeground` | `#526070` | `#97a5b3` |
| `border` | `#dce2e8` | `#2a3540` |
| `borderStrong` | `#c6cfd8` | `#374553` |
| `borderInput` | `#7a8896` | `#6b7b8b` |
| `borderFocus` | `#0b6b75` | `#5ec4cc` |
| `tabRail` | `#17212b (10%)` | `#e4eaf0 (10%)` |
| `primary` | `#17212b` | `#e4eaf0` |
| `primaryHover` | `#2b3845` | `#cbd4dd` |
| `primaryForeground` | `#ffffff` | `#0f1419` |
| `selection` | `#0b6b75 (20%)` | `#5ec4cc (25%)` |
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
| `info` | `#0b6b75` | `#5ec4cc` |
| `infoHover` | `#095861` | `#82d6dc` |
| `infoPressed` | `#07474e` | `#3fa7b0` |
| `infoBg` | `#e1f0f1` | `#5ec4cc (12%)` |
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

> Các mã màu ở mục 4-7 bên dưới là của giao diện cũ. Khi khác nhau, bảng này là chuẩn.

---

## 4. Quy tắc Typography & Phông chữ Chuẩn

| Phân cấp (Level) | Font Family | Kích thước | Độ đậm | Màu Dark | Màu Light |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Display / H1** | Sans-serif hệ thống (`Inter / Segoe UI`) | `20px - 22px` | `700` (Bold) | `#ffffff` | `#1e1e2e` |
| **Section Title** | Sans-serif hệ thống | `15px - 16px` | `600` (Semi-bold) | `#ffffff` / `#cdd6f4` | `#1e1e2e` |
| **Dialog / Header Title** | Sans-serif hệ thống | `13px - 14px` | `600` (Semi-bold) | `#cdd6f4` | `#1e1e2e` |
| **Body Text / Menu Item** | Sans-serif hệ thống | `12px - 13px` | `400 - 500` | `#cdd6f4` / `#bac2de` | `#4c4f69` |
| **Overline / Section Label** | Sans-serif hệ thống | `10px - 11px` | `700` (Bold, Uppercase) | `#a6adc8` / `#89b4fa` | `#6c6f85` / `#1e66f5` |
| **Secret / Monospace / Kbd** | Monospace | `11px - 15px` | `600 - 700` | `#a6e3a1` / `#f5e0dc` (`#ShortcutKeyBadge`) | `#40a02b` / `#1e1e2e` (`#ShortcutKeyBadge`) |

---

## 5. Quy Chuẩn Thành Phần Giao Diện (Component Specifications)

### 5.1. Cửa sổ & Hộp thoại

- Cửa sổ chính dùng thanh tiêu đề riêng (client-side decoration) gồm logo, menu **Vault / Item / View / Help** và các nút cửa sổ.
- Khi kho đang khóa hoặc ở màn hình Onboarding, chỉ giữ menu **View** (ngôn ngữ, theme) và **Help**.
- Hộp thoại dùng `Dialog` / `AlertDialog` của GPUI Component qua `views::dialogs` (`ask`, `Question`). Hộp thoại có biểu mẫu phải chặn Enter tự đóng (`.on_ok(|_, _, _| false)`).
- Thẻ nội dung bên trong (`widgets::section_card`) bo góc `8px` đến `10px`; thẻ màn hình khóa và Onboarding bo `12px` đến `16px`.

### 5.2. Context Menu & Dropdown

- Dùng `ContextMenuExt::context_menu` và `PopupMenu` cho menu thanh tiêu đề, chuột phải trên danh sách mục (kèm submenu **Move to Vault**) và khay hệ thống.
- Chuột phải vào một mục chỉ mở menu cho mục đó, **không** đổi mục đang chọn ở cột 2 hay cột 3 (trừ khi chọn `Edit`).

### 5.3. Các Nút Bấm

1. **Primary (CTA):** `Button::primary()`, nền tương phản cao ở cả hai theme. Chỉ một CTA trong mỗi vùng.
2. **Secondary:** `Button::outline()` hoặc `ghost()` cho hành động phụ, nút biểu tượng chỉ hiện nền khi rê chuột.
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

`list_items` trả về bản ghi tóm tắt (`to_summary_json()`, không kèm `password`, `totpSecret`, `notes`, `cardNumber`, `cardCvv`, `customFields`). Vì vậy, khi thực hiện thao tác nhanh từ Context Menu hoặc menu (sao chép bí mật, Toggle Favorite, Move to Vault), luôn phải nạp đầy đủ bản ghi qua `Core::get_item(id)` trước khi sao chép hoặc gọi `upsert_item`.

---

## 7. Tiêu Chuẩn Nghiệm Thu Thiết Kế (Design Acceptance Criteria)

- [x] **Bảng màu sáng/tối & CTA nhất quán:** Nút CTA giữ tương phản cao ở cả hai theme; icon SVG đổi màu theo token.
- [x] **Đường Viền Hairline 1px & Bo góc Chuẩn hoá:** Thẻ nội dung bên trong bo `8px - 12px`.
- [x] **Menubar & Context Menu Tích hợp:** 4 menu phẳng (`Vault`, `Item`, `View`, `Help`) trên thanh tiêu đề, Context Menu hỗ trợ `Move to Vault` không làm nhảy focus ngoài ý muốn.
- [x] **An toàn hiển thị & Bản địa hóa:** 100% nhãn có mặt trong `en.json` và `vi.json`, cắt chuỗi dài bằng `text_ellipsis`, không hiển thị emoji hay mã số kỹ thuật thô (như COSE `-7`) chưa giải thích.
