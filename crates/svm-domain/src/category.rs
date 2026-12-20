//! # category
//!
//! Định nghĩa các danh mục nghiệp vụ của kho dữ liệu SVM.

/// Danh mục nghiệp vụ của một mục.
///
/// Mỗi danh mục đại diện cho một loại thông tin bí mật với cấu trúc payload đặc thù.
/// `Login` là một tài khoản: mật khẩu, mã TOTP 2FA và passkey là các phương thức
/// đăng nhập ngang hàng của nó. `Passkey` chỉ còn để đọc dữ liệu cũ (xem [`Category::CREATABLE`]).
///
/// Bản app không biết một loại sẽ đọc nó thành `Login`. Vì vậy, thêm loại mới sau khi đã
/// phát hành thì phải tăng `VAULT_VERSION` (`svm-storage`) và `BACKUP_SCHEMA_VERSION`
/// (`svm-transfer`), để bản cũ từ chối tệp.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    /// Thông tin đăng nhập tài khoản (Username, Password, URLs, mã TOTP 2FA).
    Login,
    /// Loại mục cũ (trước định dạng kho v4): passkey đứng riêng. Chỉ còn được đọc;
    /// kho chuyển mọi mục loại này thành `Login` khi mở khóa.
    Passkey,
    /// Thẻ thanh toán quốc tế / nội địa (Số thẻ, ngày hết hạn, CVV, PIN).
    Card,
    /// Hồ sơ định danh cá nhân (Họ tên, CCCD/Passport, địa chỉ, số điện thoại).
    Identity,
    /// Ghi chú an toàn chứa thông tin mật văn bản tự do.
    SecureNote,
    /// Khóa SSH bảo vệ bằng mật khẩu (Private Key, Public Key, Passphrase).
    SshKey,
    /// Thông tin kết nối cơ sở dữ liệu (Host, Port, Database, User, Password).
    Database,
    /// Máy chủ quản trị hạ tầng (IP, SSH port, Root credentials, API keys).
    Server,
    /// Mạng Wi-Fi cục bộ (SSID, Password, Security standard).
    Wifi,
    /// Tài khoản ngân hàng (số tài khoản, SWIFT, IBAN, PIN, chi nhánh).
    BankAccount,
    /// Ví tiền mã hóa (cụm từ khôi phục, mật khẩu, địa chỉ ví, khóa riêng).
    CryptoWallet,
    /// Bộ biến môi trường cho lệnh và ứng dụng; mỗi biến là một trường tùy biến.
    Environment,
}

impl Category {
    /// Các loại mục người dùng tạo được, theo thứ tự hiển thị. Không có `Passkey`:
    /// passkey là một phần của mục `Login`.
    pub const CREATABLE: [Category; 11] = [
        Category::Login,
        Category::Card,
        Category::BankAccount,
        Category::CryptoWallet,
        Category::Identity,
        Category::SecureNote,
        Category::SshKey,
        Category::Database,
        Category::Server,
        Category::Wifi,
        Category::Environment,
    ];

    /// Trả về chuỗi định danh chuẩn (snake_case) của danh mục dùng cho serialize JSON.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Login => "login",
            Self::Passkey => "passkey",
            Self::Card => "card",
            Self::Identity => "identity",
            Self::SecureNote => "secure_note",
            Self::SshKey => "ssh_key",
            Self::Database => "database",
            Self::Server => "server",
            Self::Wifi => "wifi",
            Self::BankAccount => "bank_account",
            Self::CryptoWallet => "crypto_wallet",
            Self::Environment => "environment",
        }
    }

    /// Chuyển đổi chuỗi hoặc số nguyên thành `Category`.
    pub fn parse_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "login" | "logins" | "0" => Self::Login,
            "passkey" | "passkeys" | "1" => Self::Passkey,
            "card" | "credit_card" | "cards" | "2" => Self::Card,
            "identity" | "identities" | "3" => Self::Identity,
            "secure_note" | "note" | "notes" | "4" => Self::SecureNote,
            "ssh_key" | "ssh" | "5" => Self::SshKey,
            "database" | "db" | "6" => Self::Database,
            "server" | "servers" | "7" => Self::Server,
            "wifi" | "wi-fi" | "8" => Self::Wifi,
            "bank_account" | "bank_accounts" | "bank" | "9" => Self::BankAccount,
            "crypto_wallet" | "crypto_wallets" | "crypto" | "wallet" | "10" => Self::CryptoWallet,
            "environment" | "environments" | "env" | "11" => Self::Environment,
            _ => Self::Login,
        }
    }
}
