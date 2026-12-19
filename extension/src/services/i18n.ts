/**
 * @file extension/src/services/i18n.ts
 * @brief Bản dịch giao diện tiện ích (Tiếng Việt / English), theo ngôn ngữ của ứng dụng desktop.
 *
 * The English text is the key, as in the desktop app's i18n: `t("Unlock")`.
 * `{name}` placeholders are filled from `vars`. A string without a Vietnamese
 * entry falls back to English, so a missing translation never breaks the UI.
 *
 * Call `t()` while rendering, never in a module-level constant: the language
 * is loaded asynchronously and can change while the UI is open.
 */

import { currentPrefs } from "./prefs";

const VI: Record<string, string> = {
  // Status and common actions
  Unlock: "Mở khóa",
  "Unlocking...": "Đang mở khóa...",
  Unlocked: "Đã mở khóa",
  Locked: "Đã khóa",
  Offline: "Ngoại tuyến",
  Close: "Đóng",
  Cancel: "Hủy",
  Dismiss: "Bỏ qua",
  Copy: "Sao chép",
  Copied: "Đã sao chép",
  Update: "Cập nhật",
  "Updating...": "Đang cập nhật...",
  "Saving...": "Đang lưu...",
  "Opening...": "Đang mở...",
  "Checking...": "Đang kiểm tra...",
  "Authenticating...": "Đang xác thực...",
  "Launching...": "Đang khởi chạy...",
  Biometrics: "Sinh trắc học",
  "Unlock with Biometrics": "Mở khóa bằng sinh trắc học",
  "Biometric authentication failed.": "Xác thực sinh trắc học thất bại.",
  "Biometric authentication failed or was cancelled":
    "Xác thực sinh trắc học thất bại hoặc đã bị hủy",
  "Check Again": "Kiểm tra lại",
  "Other Method": "Cách khác",
  "Vault is Locked": "Kho đang khóa",
  "Desktop App is not running": "Ứng dụng desktop chưa chạy",
  "Secure Vault App is not running": "Ứng dụng Secure Vault chưa chạy",
  "Lock Vault": "Khóa kho",
  "Vault has been locked": "Đã khóa kho",
  "Vault unlocked successfully": "Đã mở khóa kho",
  "Unlocked with biometrics": "Đã mở khóa bằng sinh trắc học",
  "Enter Master Password...": "Nhập mật khẩu chính...",
  "Please enter your Master Password": "Vui lòng nhập mật khẩu chính",
  "Incorrect Master Password": "Mật khẩu chính không đúng",

  // Popup: lock and setup states
  "Please launch the Secure Vault Manager desktop application to connect and unlock your vault.":
    "Hãy mở ứng dụng Secure Vault Manager trên máy tính để kết nối và mở khóa kho.",
  "Open Secure Vault Manager": "Mở Secure Vault Manager",
  "Check Connection": "Kiểm tra kết nối",
  "The extension will automatically sync when the app starts":
    "Tiện ích sẽ tự đồng bộ khi ứng dụng khởi động",
  "Vault Not Set Up": "Kho chưa được thiết lập",
  "Please complete vault setup and create your Master Password in the Desktop App to use the extension.":
    "Hãy hoàn tất thiết lập kho và tạo mật khẩu chính trong ứng dụng desktop để dùng tiện ích.",
  "Check Status": "Kiểm tra trạng thái",
  "The extension will automatically update once setup is complete":
    "Tiện ích sẽ tự cập nhật khi thiết lập xong",
  "Enter your Master Password to unlock your credentials.":
    "Nhập mật khẩu chính để mở khóa thông tin đăng nhập.",
  "Forgot password or lost recovery key?": "Quên mật khẩu hoặc mất khóa khôi phục?",
  "Please open Secure Vault Manager on your desktop to recover or reset your vault.":
    "Hãy mở Secure Vault Manager trên máy tính để khôi phục hoặc đặt lại kho.",

  // Popup: header
  "Password Generator": "Tạo mật khẩu",
  "Scan / Crop 2FA QR Code": "Quét / cắt mã QR 2FA",

  // Popup: credential list
  "No logins found": "Không tìm thấy đăng nhập",
  "No website open": "Chưa mở trang web nào",
  "No logins found for {domain}.": "Không có đăng nhập nào cho {domain}.",
  "Open a website in your browser to view matching credentials.":
    "Mở một trang web để xem các đăng nhập phù hợp.",
  "Scan 2FA QR Code": "Quét mã QR 2FA",
  "Saved login": "Đăng nhập đã lưu",
  "{count} login": "{count} đăng nhập",
  "{count} logins": "{count} đăng nhập",
  "{count} passkey": "{count} passkey",
  "{count} passkeys": "{count} passkey",
  "Attach scanned 2FA QR code to this login": "Gắn mã QR 2FA vừa quét vào đăng nhập này",
  "Attach 2FA": "Gắn 2FA",
  "Rescan QR code to replace current 2FA": "Quét lại mã QR để thay 2FA hiện tại",
  "Crop QR code on page to add 2FA (TOTP)": "Cắt mã QR trên trang để thêm 2FA (TOTP)",
  Autofill: "Tự điền",
  "Autofill credentials on this page": "Tự điền thông tin đăng nhập vào trang này",
  "Copy username": "Sao chép tên đăng nhập",
  "Copy password": "Sao chép mật khẩu",
  User: "Tên",
  Pass: "Mật khẩu",
  "Copy 2FA code ({code})": "Sao chép mã 2FA ({code})",
  Passkey: "Passkey",
  "Fill User": "Điền tên",
  "Fill passkey username on this page": "Điền tên đăng nhập passkey vào trang này",
  "Copy passkey username": "Sao chép tên đăng nhập passkey",

  // Popup: toasts and credential view
  "Copied {label}": "Đã sao chép {label}",
  "Failed to copy {label}": "Không sao chép được {label}",
  "Clear clipboard": "Xóa bộ nhớ tạm",
  "Not filled: this page is not encrypted (http)": "Chưa điền: trang này không mã hóa (http)",
  "Filled {name}": "Đã điền {name}",
  "QR scanning is only supported on http:// or https:// pages":
    "Chỉ quét được mã QR trên trang http:// hoặc https://",
  "Failed to start QR code scanner": "Không khởi động được trình quét mã QR",
  "2FA Account": "Tài khoản 2FA",
  "Failed to save TOTP code": "Không lưu được mã TOTP",
  "Saved 2FA code ({code})": "Đã lưu mã 2FA ({code})",
  "Confirm Overwrite 2FA": "Xác nhận thay 2FA",
  'Account "{title}" already has 2FA configured. Do you want to replace it with the newly scanned QR code?':
    'Tài khoản "{title}" đã có 2FA. Bạn có muốn thay bằng mã QR vừa quét không?',
  'Account "{title}" already has 2FA configured. Scan a new QR code to replace it?':
    'Tài khoản "{title}" đã có 2FA. Quét mã QR mới để thay?',
  "Replace 2FA": "Thay 2FA",
  "Scan New QR": "Quét mã QR mới",
  "Pending 2FA QR Code": "Mã QR 2FA đang chờ",
  'Scanned {label}. Click "Attach 2FA" on an account below or create a new login.':
    'Đã quét {label}. Bấm "Gắn 2FA" ở một tài khoản bên dưới hoặc tạo đăng nhập mới.',
  "Scanned {label}. Create a new login to save this 2FA code.":
    "Đã quét {label}. Tạo đăng nhập mới để lưu mã 2FA này.",
  "Create New Login with 2FA": "Tạo đăng nhập mới có 2FA",
  'Search: "{query}"': 'Tìm: "{query}"',
  "Passkey username": "Tên đăng nhập passkey",
  Username: "Tên đăng nhập",
  Password: "Mật khẩu",
  "2FA Code": "Mã 2FA",
  "Search logins in vault...": "Tìm đăng nhập trong kho...",
  "Clear search": "Xóa tìm kiếm",

  // Popup: generator and settings
  "Failed to generate password": "Không tạo được mật khẩu",
  "Generating password...": "Đang tạo mật khẩu...",
  "{count} characters": "{count} ký tự",
  "Length: {count}": "Độ dài: {count}",
  Regenerate: "Tạo lại",
  "Generated password": "Mật khẩu vừa tạo",
  "Fill into Page": "Điền vào trang",
  "Filled new password into page": "Đã điền mật khẩu mới vào trang",

  // Popup: version
  "Extension: {version}": "Tiện ích: {version}",
  "Desktop app: {version}": "Ứng dụng desktop: {version}",
  "Versions do not match": "Phiên bản không khớp",
  "The extension ({ext}) is older than the desktop app ({app}). Update the extension so autofill and passkeys keep working.":
    "Tiện ích ({ext}) cũ hơn ứng dụng desktop ({app}). Hãy cập nhật tiện ích để tự điền và passkey hoạt động ổn định.",
  "The desktop app ({app}) is older than the extension ({ext}). Update the app so autofill and passkeys keep working.":
    "Ứng dụng desktop ({app}) cũ hơn tiện ích ({ext}). Hãy cập nhật ứng dụng để tự điền và passkey hoạt động ổn định.",

  // Page: autofill menu
  "Secure Vault Autofill": "Secure Vault: tự điền",
  "Secure Vault 2FA": "Secure Vault: mã 2FA",
  Server: "Máy chủ",
  "Fill: {code}": "Điền: {code}",

  // Page: QR crop overlay
  "Drag selection box around 2FA QR code": "Kéo khung chọn bao quanh mã QR 2FA",
  "Cancel (Esc)": "Hủy (Esc)",
  "Selection too small, please drag a larger area": "Vùng chọn quá nhỏ, hãy kéo rộng hơn",
  "Fill Code": "Điền mã",
  "Filled 2FA code into verification field on page.": "Đã điền mã 2FA vào ô xác thực trên trang.",
  "No 2FA input field detected on page; code is ready to copy.":
    "Không thấy ô nhập mã 2FA trên trang; mã đã sẵn sàng để sao chép.",

  // Page: passkey dialog
  "Secure Vault": "Secure Vault",
  "Open the desktop application to use Passkeys": "Mở ứng dụng desktop để dùng passkey",
  "Secure Vault Manager requires the desktop app to be running to securely sign and manage Passkeys.":
    "Secure Vault Manager cần ứng dụng desktop đang chạy để ký và quản lý passkey an toàn.",
  "Unlock securely to continue with Passkey": "Mở khóa an toàn để tiếp tục với passkey",
  "For security reasons, do not enter your Master Password directly on web pages. Please unlock using Biometrics or via the extension icon / Desktop App.":
    "Vì lý do bảo mật, đừng nhập mật khẩu chính trực tiếp trên trang web. Hãy mở khóa bằng sinh trắc học, biểu tượng tiện ích hoặc ứng dụng desktop.",
  "Save New Passkey": "Lưu passkey mới",
  "Sign in with Passkey": "Đăng nhập bằng passkey",
  "Save passkey securely into your vault": "Lưu passkey an toàn vào kho",
  "Fast authentication using passkey in Secure Vault":
    "Xác thực nhanh bằng passkey trong Secure Vault",
  "Website:": "Trang web:",
  "Account:": "Tài khoản:",
  "Save to vault:": "Lưu vào kho:",
  "Save to:": "Lưu vào:",
  "This login also signs in with a passkey": "Tài khoản này cũng đăng nhập được bằng passkey",
  "New login": "Tài khoản mới",
  "Keep this passkey as its own account": "Lưu passkey này thành một tài khoản riêng",
  "{title} (already has a passkey)": "{title} (đã có passkey)",
  "Vault:": "Kho:",
  "Choose an account to sign in:": "Chọn tài khoản để đăng nhập:",
  "Passkey Account": "Tài khoản passkey",
  "Save Passkey": "Lưu passkey",
  "Sign In": "Đăng nhập",

  // Page: save-login prompt
  "Unlock to check & save login for {name}": "Mở khóa để kiểm tra và lưu đăng nhập của {name}",
  "Open app to check & save login for {name}":
    "Mở ứng dụng để kiểm tra và lưu đăng nhập cho {name}",
  "Never for this site": "Không bao giờ với trang này",
  "Open App": "Mở ứng dụng",
  "Opening App...": "Đang mở ứng dụng...",
  "Update Password": "Cập nhật mật khẩu",
  "Save to Secure Vault?": "Lưu vào Secure Vault?",
  Title: "Tiêu đề",
  "Username / Email": "Tên đăng nhập / Email",
  "Show password": "Hiện mật khẩu",
  "Hide password": "Ẩn mật khẩu",
  "Save to vault": "Lưu vào kho",
  "(Default)": "(Mặc định)",
  "Launch Secure Vault Manager to connect and save this login.":
    "Mở Secure Vault Manager để kết nối và lưu đăng nhập này.",
  "Authenticate with biometrics below or enter Master Password to unlock and save:":
    "Xác thực sinh trắc học bên dưới hoặc nhập mật khẩu chính để mở khóa và lưu:",
  "Enter Master Password to unlock vault and save credentials:":
    "Nhập mật khẩu chính để mở khóa kho và lưu thông tin đăng nhập:",
  "Use Master Password": "Dùng mật khẩu chính",
  "Hide Master Password": "Ẩn mật khẩu chính",
  "Not Now": "Để sau",
  "Biometrics & Save": "Sinh trắc học và lưu",
  "Save Password": "Lưu mật khẩu",
  "Unlock & Save": "Mở khóa và lưu",
  "Open App & Save": "Mở ứng dụng và lưu",
  "Password updated securely!": "Đã cập nhật mật khẩu an toàn!",
  "Saved to vault securely!": "Đã lưu vào kho an toàn!",
  "Vault is locked. Please authenticate to save.": "Kho đang khóa. Hãy xác thực để lưu.",
  "Failed to save password. Please try again.": "Không lưu được mật khẩu. Hãy thử lại.",
  "Biometric authentication failed. Please try Master Password.":
    "Xác thực sinh trắc học thất bại. Hãy dùng mật khẩu chính.",
  "Please enter Master Password to unlock vault.": "Hãy nhập mật khẩu chính để mở khóa kho.",
  "Incorrect Master Password. Please try again.": "Mật khẩu chính không đúng. Hãy thử lại.",

  // Page: QR scan results (sent by the background)
  "Cannot activate scanner on this page. Please refresh the page and try again.":
    "Không bật được trình quét trên trang này. Hãy tải lại trang rồi thử lại.",
  "Invalid Selection": "Vùng chọn không hợp lệ",
  "Please drag a selection box around the entire QR code.": "Hãy kéo khung chọn bao trọn mã QR.",
  "Could not detect a QR code. Try selecting a slightly larger area around the QR border.":
    "Không nhận ra mã QR. Hãy chọn rộng hơn một chút quanh viền mã.",
  "Not a 2FA TOTP QR Code": "Không phải mã QR 2FA (TOTP)",
  "This is a browser Passkey (FIDO) QR code, not an otpauth:// 2FA setup QR code.":
    "Đây là mã QR passkey (FIDO) của trình duyệt, không phải mã QR thiết lập 2FA otpauth://.",
  "Unsupported QR Code Format": "Định dạng mã QR không được hỗ trợ",
  "Only standard otpauth:// 2FA setup QR codes are supported.":
    "Chỉ hỗ trợ mã QR thiết lập 2FA chuẩn otpauth://.",
  "Failed to Save 2FA Secret": "Không lưu được khóa 2FA",
  "Could not save TOTP secret into Desktop Vault.":
    "Không lưu được khóa TOTP vào kho trên máy tính.",
  "Added 2FA for {name}": "Đã thêm 2FA cho {name}",
  account: "tài khoản",
  "2FA QR Code Scanned": "Đã quét mã QR 2FA",
  "Current 6-digit code is ready to fill.": "Mã 6 số hiện tại đã sẵn sàng để điền.",
  "Detected {label}. Open Secure Vault extension to attach it to an account.":
    "Đã nhận ra {label}. Mở tiện ích Secure Vault để gắn vào một tài khoản.",
};

const DICTIONARIES: Record<string, Record<string, string>> = { vi: VI };

/** Translates `text` (English) into the app's language, filling `{name}` placeholders. */
export function t(text: string, vars?: Record<string, string | number>): string {
  const out = DICTIONARIES[currentPrefs().language]?.[text] ?? text;
  if (!vars) return out;
  return out.replace(/\{(\w+)\}/g, (whole, name: string) =>
    name in vars ? String(vars[name]) : whole,
  );
}

/** For tests: every key that has a Vietnamese translation. */
export const TRANSLATED_KEYS: readonly string[] = Object.keys(VI);
