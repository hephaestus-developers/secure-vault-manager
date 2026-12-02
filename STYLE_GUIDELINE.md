# SECURE VAULT MANAGER — DESIGN & UI/UX STYLE GUIDELINE

**Phiên bản:** 1.1 (Cập nhật đồng bộ với mã nguồn thực tế Qt6 C++17 & QSS)  
**Tác giả:** Đội ngũ Thiết kế & Phát triển Secure Vault Manager  
**Nền tảng:** Qt 6 Desktop (C++17 / QSS) — Tương thích Linux (Wayland/X11), Windows, macOS  

---

## 1. Nguyên tắc thiết kế

1. **Phân lớp bằng nền:** `chrome` (thanh tiêu đề, sidebar) → `background` → `surface` (thẻ) → `surfaceOverlay` (menu).
2. **Một màu nhấn:** xanh petrol (`info`) chỉ dùng cho hành động chính, focus và mục đang chọn.
3. **Ít viền:** danh sách phẳng; nút biểu tượng chỉ hiện nền khi rê chuột.
4. **Đỏ chỉ dành cho hành động nguy hiểm.** Khóa kho không dùng màu đỏ.
5. **Độ tương phản chữ tối thiểu 4.5:1** (trừ chữ bị vô hiệu hóa).
6. **Không emoji.** Dùng biểu tượng SVG qua `ThemeManager`.

## 2. Cách dùng màu

- Cả hai theme dùng chung `src/resources/styles/theme.qss`. Viết `@tênToken`, không viết mã màu.
- Giá trị màu nằm ở `ThemeManager::paletteFor()` trong `src/ui/app/ThemeManager.cpp`.
- Trong C++, dùng `ThemeManager::instance().palette()`.
- Token mới phải được thêm vào `ThemePalette` và bảng tra trong `renderStylesheet()`.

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

### 5.1. Frameless Window & Dialog Shell

- **Thuộc tính cửa sổ:** Mọi hộp thoại đều là `Qt::FramelessWindowHint | Qt::Dialog` với `setAttribute(Qt::WA_TranslucentBackground, false)` và tương tác di chuyển qua `DialogDragHelper` (`MainWindow::eventFilter` tạo hiệu ứng rung khi bấm ra ngoài modal đang hoạt động).
- **Đường viền & Bo góc ngoài:**
  - Khung ngoài Window & Dialog Card (`QMainWindow, QDialog`, `#UnifiedHeaderBar`, `#AboutDialogCard`, `#KeyboardShortcutsDialogCard`, `#NotificationDialogCard`, `#SettingsDialogCard`, `#NewVaultCard`, `#RecoveryDialogCard`): **`border-radius: 0px`**, viền khép kín **`1px solid`** (`#45475a` Dark / `#bcc0cc` Light).
  - Các thẻ nội dung bên trong (`#DetailSectionCard`, `#SettingSectionCard`, `#ShortcutSectionCard`, `#RevisionPreviewCard`, `#RevisionHistoryList`): **`border-radius: 8px` đến `10px`**, hoặc `12px` (`#EmptyStateCard`, `#LockScreenCard`), `16px` (`#OnboardingCard`).
- **Thanh tiêu đề (`Header Bar`):**
  - Chiều cao cố định **`38px`** (`UnifiedHeaderBar`, `AboutDialogHeader`, `KeyboardShortcutsDialogHeader`, `SettingsDialogHeader`, `RevisionHistoryDialog`, `RecoveryDialogHeader`, `NewVaultHeader`, `ConfirmDeleteDialog`) hoặc **`36px`** (`NotificationDialogHeader`).
  - Các nút cửa sổ (`#WinMinBtn`, `#WinMaxBtn`, `#WinCloseBtn`) kích thước `46×38`.
  - `#WinCloseBtn:hover` sử dụng nền `#e81123` kèm biểu tượng trắng `:/icons/controls/win_close_white.svg` (nhấn `:pressed` dùng `#c40e1d`).

### 5.2. Compact Inline Menubar trên `UnifiedHeaderBar`

- Đặt ngay bên phải `HeaderLogo` trong `#HeaderMenuBar`, gồm 4 nút phẳng (`#HeaderMenuBtn`, cao `28px`, `padding: 4px 10px`, `border-radius: 5px`): **Vault**, **Item**, **View**, **Help**.
- Tắt mũi tên dropdown thừa bằng `#HeaderMenuBtn::menu-indicator { image: none; width: 0px; }`.
- Hỗ trợ rê chuột chuyển mượt giữa các menu đang mở qua `UnifiedHeaderBar::eventFilter`.
- Khi ở trạng thái Locked hoặc Onboarding (`setUnlockedMenuVisible(false)`), ẩn `Vault`, `Item` và nút Settings ở góc phải; chỉ giữ `View` (Language/Theme) và `Help`.
- Tiêu đề căn giữa (`#HeaderTitleLabel`) tự động tính khoảng trống theo cạnh phải của menubar trong `repositionTitleOverlay()` để co/ẩn khi cửa sổ hẹp.

### 5.3. Context Menu & Dropdown (`QMenu`)

- Dùng cho menubar (`#HeaderDropDownMenu`, `min-width: 215px`), khay hệ thống (`TrayManager`) và chuột phải trên danh sách thẻ (`#ItemListContextMenu`, `min-width: 196px`, kèm submenu `#ItemListMoveToVaultMenu`).
- **Styling:** `border-radius: 6px; padding: 4px 2px;`; `QMenu::item` dùng `padding: 6px 24px 6px 30px; border-radius: 4px;`; `QMenu::icon { left: 8px; }`; `QMenu::indicator:checked` dùng `menu_check_{dark,light}.svg`; `QMenu::right-arrow` dùng `chevron_right_{dark,light}.svg` (`12×12`).
- **Hành vi chuột phải trên `ItemListView`:** `ItemListView::eventFilter` chặn `MouseButtonPress` chuột phải trước khi `QListView` đổi `currentIndex`, bảo đảm bấm chuột phải vào item không đang focus chỉ mở context menu cho item đó mà **không** đổi selection cột 2 hay cột 3 (ngoại trừ khi chọn `Edit`).

### 5.4. Các Nút Bấm (Buttons & Inline Form Actions)

1. **Primary Button (CTA):**
   - Dark Theme: Nền `#ffffff`, chữ `#11111b`, viền `1px solid #ffffff`. Hover `#eff1f5`, Pressed `#e6e9ef`.
   - Light Theme: Nền `#1e1e2e`, chữ `#ffffff`, viền `1px solid #1e1e2e`. Hover `#313244`, Pressed `#11111b`.
2. **Secondary / Standard Button:**
   - Dark Theme: Nền `#313244`, viền `1px solid #45475a`, chữ `#cdd6f4`. Hover `#45475a`.
   - Light Theme: Nền `#e6e9ef`, viền `1px solid #ccd0da`, chữ `#4c4f69`. Hover `#dce0e8`.
3. **Inline Full-Width Form Action Buttons (`#CustomFieldAddBtn`, `#AddTotpBtn`):**
   - Dùng cho `+ Add Custom Field`, `+ Setup 2FA (One-Time Code)`, `+ Generate SSH Key`, `+ Attach File...` trong `DetailInspectorView` và `CustomFieldsWidget`.
   - Căn thẳng chiều rộng với các ô nhập liệu/row phía trên, `height: 36px`, `border-radius: 8px`, viền liền **`1px solid`** (`#45475a` Dark / `#ccd0da` Light) trên nền đồng nhất thay cho viền đứt nét.
4. **Danger Button:**
   - Dark Theme: Nền mặc định `#24273a` (hover `rgba(243, 139, 168, 0.18)`), viền/chữ `#f38ba8`.
   - Light Theme: Nền `#fff0f2`, viền `#ccd0da` (hover `#ffdce0`, viền `#d20f39`), chữ `#d20f39`.

### 5.5. Ô Nhập Liệu (Input Controls)

- Chiều cao chuẩn: `34px - 36px`, `padding: 6px 12px`.
- **Default State:** Dark nền `#181825`, viền `1px solid #313244`, chữ `#cdd6f4`; Light nền `#ffffff`, viền `1px solid #ccd0da`, chữ `#4c4f69`.
- **Focus State:** Viền **`1px solid`** (`#cdd6f4` Dark / `#2f3540` Light).

---

## 6. Hướng Dẫn Triển Khai Kỹ Thuật (Implementation Guidelines for Qt6/C++17)

### 6.1. Thuộc tính `WA_StyledBackground`

Mọi custom widget kế thừa từ `QWidget` cần nhận `background-color` và `border` từ QSS bắt buộc phải gọi:

```cpp
setAttribute(Qt::WA_StyledBackground, true);
```

### 6.2. Đồng bộ Màu Sắc trong C++ Custom Item Delegates

Khi vẽ item trong `QStyledItemDelegate::paint()` (`ItemCardDelegate`, `SidebarItemDelegate`, `RevisionItemDelegate`), kiểm tra theme bằng `ThemeManager::instance().currentMode()`:

```cpp
const bool isDark =
    (app::ThemeManager::instance().currentMode() == app::ThemeMode::Dark);
const QColor titleColor = isDark ? QColor(0xff, 0xff, 0xff) : QColor(0x1e, 0x1e, 0x2e);
const QColor descColor  = isDark ? QColor(0xa6, 0xad, 0xc8) : QColor(0x6c, 0x6f, 0x85);
const QColor borderColor = isDark ? QColor(0x31, 0x32, 0x44) : QColor(0xcc, 0xd0, 0xda);
```

### 6.3. Bảo vệ Dữ liệu Bí mật khi Chỉnh sửa Từng Phần

`svm_items_list` trả về bản ghi tóm tắt (`to_summary_json()`, không kèm `password`, `totpSecret`, `notes`, `cardNumber`, `cardCvv`, `customFields`). Vì vậy, khi thực hiện thao tác nhanh từ Context Menu hoặc Menubar (như Toggle Favorite, Move to Vault), luôn phải nạp đầy đủ bản ghi qua `CoreBridge::instance().getItem(itemId)` trước khi gọi `upsertItem()`.

---

## 7. Tiêu Chuẩn Nghiệm Thu Thiết Kế (Design Acceptance Criteria)

- [x] **Hệ màu Catppuccin Mocha / Latte & CTA Nghịch Đảo Nhất quán:** Nút CTA giữ tương phản cao ở cả hai theme; đồng bộ SVG icon qua `ThemeManager`.
- [x] **Đường Viền Hairline 1px & Bo góc Chuẩn hoá:** Cửa sổ/Dialog không viền dùng góc vuông `0px` sắc nét (`WA_TranslucentBackground = false`) với Header `38px`; thẻ nội dung bên trong bo `8px - 12px`.
- [x] **Menubar & Context Menu Tích hợp:** 4 menu phẳng (`Vault`, `Item`, `View`, `Help`) trên `UnifiedHeaderBar`, Context Menu hỗ trợ `Move to Vault` không làm nhảy focus ngoài ý muốn.
- [x] **An toàn hiển thị & Bản địa hóa:** 100% nhãn có mặt trong `en.json` và `vi.json`, cắt chuỗi dài bằng `ElidedLabel`, không hiển thị emoji hay mã số kỹ thuật thô (như COSE `-7`) chưa giải thích.
