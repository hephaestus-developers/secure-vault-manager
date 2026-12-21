//! # item
//!
//! Thực thể cốt lõi `VaultItem` và `VaultProfile` đại diện cho hồ sơ kho và mục dữ liệu bí mật.

use crate::bank_account::BankAccountDetails;
use crate::card::{detect_card_type, CardDetails};
use crate::category::Category;
use crate::crypto_wallet::CryptoWalletDetails;
use crate::custom_field::CustomField;
use crate::identity::IdentityDetails;
use crate::json::JsonValue;
use crate::passkey::PasskeyCredential;
use crate::private_key::PrivateKeyPem;
use crate::server::ServerDetails;
use crate::suggestion::adopt_former_fields;
use crate::sync::EditVersion;
use crate::website::{AutofillMode, Website};
use crate::wifi::WifiDetails;

/// Hồ sơ một kho lưu trữ độc lập (Vault Profile).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultProfile {
    /// Định danh duy nhất của Vault (ví dụ: "personal", "work", hoặc UUID).
    pub id: String,
    /// Tên hiển thị của Vault.
    pub name: String,
    /// Tên biểu tượng của Vault.
    pub icon_name: String,
    /// Mô tả ngắn về mục đích sử dụng của Vault.
    pub description: String,
    /// Số lượng mục lưu trữ hiện có trong Vault.
    pub item_count: i32,
    /// Cờ đánh dấu Vault mặc định.
    pub is_default: bool,
    /// Dấu thời gian tạo (Unix timestamp ms).
    pub created_at: i64,
    /// Các lần sửa mà hồ sơ này chứa, để gộp với bản trên thiết bị khác.
    pub version: EditVersion,
}

impl VaultProfile {
    /// Tuần tự hóa `VaultProfile` sang `JsonValue`.
    pub fn to_json(&self) -> JsonValue {
        let mut obj = JsonValue::new_object();
        obj.insert("id", JsonValue::String(self.id.clone()));
        obj.insert("name", JsonValue::String(self.name.clone()));
        obj.insert("iconName", JsonValue::String(self.icon_name.clone()));
        obj.insert("description", JsonValue::String(self.description.clone()));
        obj.insert("itemCount", JsonValue::Number(self.item_count as f64));
        obj.insert("isDefault", JsonValue::Bool(self.is_default));
        obj.insert("createdAt", JsonValue::Number(self.created_at as f64));
        if !self.version.is_empty() {
            obj.insert("version", self.version.to_json());
        }
        obj
    }

    /// Khôi phục `VaultProfile` từ `JsonValue`.
    pub fn from_json(val: &JsonValue) -> Option<Self> {
        let id = val.get_string("id")?;
        let name = val
            .get_string("name")
            .unwrap_or_else(|| "Untitled Vault".to_string());
        Some(Self {
            id,
            name,
            icon_name: val
                .get_string("iconName")
                .or_else(|| val.get_string("icon_name"))
                .unwrap_or_else(|| "vault_personal".to_string()),
            description: val.get_string("description").unwrap_or_default(),
            item_count: val.get_i64_or("itemCount", val.get_i64_or("item_count", 0)) as i32,
            is_default: val.get_bool_or("isDefault", val.get_bool_or("is_default", false)),
            created_at: val.get_i64_or("createdAt", val.get_i64_or("created_at", 1700000000000)),
            version: EditVersion::from_json(val.get("version")),
        })
    }
}

/// Cách SSH Agent dùng một khóa trong kho.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SshAgentMode {
    /// Theo cài đặt chung về phê duyệt.
    #[default]
    Standard,
    /// Hỏi trước mọi lần ký, không nhớ phê duyệt.
    AlwaysAsk,
    /// Không đưa khóa vào Agent.
    Off,
}

impl SshAgentMode {
    pub const ALL: [Self; 3] = [Self::Standard, Self::AlwaysAsk, Self::Off];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::AlwaysAsk => "always_ask",
            Self::Off => "off",
        }
    }

    /// Giá trị lạ (từ bản mới hơn) được hiểu là luôn hỏi, không phải cho phép.
    pub fn parse_str(s: &str) -> Self {
        match s {
            "" | "standard" => Self::Standard,
            "off" => Self::Off,
            _ => Self::AlwaysAsk,
        }
    }
}

/// Kích thước tối đa của ảnh PNG trong [`VaultItem::custom_icon`].
pub const MAX_CUSTOM_ICON_BYTES: usize = 64 * 1024;

/// `icon` có thể là logo hợp lệ không: Base64 của một tệp PNG trong giới hạn. Dữ liệu
/// nhập từ ngoài vào có thể chứa bất cứ gì; nơi hiển thị còn phải kiểm tra cỡ ảnh.
pub fn is_custom_icon(icon: &str) -> bool {
    icon.starts_with("iVBORw0KGgo") && icon.len() <= MAX_CUSTOM_ICON_BYTES.div_ceil(3) * 4
}

/// Thực thể mục kho dữ liệu cơ bản chung cho toàn bộ 11 danh mục nghiệp vụ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultItem {
    /// Định danh UUID phiên bản 4 duy nhất của mục.
    pub id: String,
    /// Định danh Vault chứa mục này (ví dụ: "personal", "work").
    pub vault_id: String,
    /// Tiêu đề hoặc tên gợi nhớ của mục dữ liệu.
    pub title: String,
    /// Danh mục chuyên biệt thuộc @ref Category.
    pub category: Category,
    /// Tên đăng nhập / Email / Chủ thẻ / Tài khoản.
    pub username: String,
    /// Mật khẩu / Passphrase / Secret chính.
    pub password: String,
    /// Địa chỉ Website URL / Host / Domain chính.
    pub website_url: String,
    /// Quy tắc tự điền của `website_url`.
    pub website_autofill: AutofillMode,
    /// Các trang web khác của cùng tài khoản, mỗi trang có quy tắc tự điền riêng.
    pub additional_websites: Vec<Website>,
    /// Ghi chú an toàn đính kèm.
    pub notes: String,
    /// Khóa bí mật TOTP Base32 (nếu có).
    pub totp_secret: String,
    /// Cờ đánh dấu mục yêu thích (Favorite/Pinned).
    pub favorite: bool,
    /// Cờ đánh dấu mục đã lưu trữ (Archived).
    pub archived: bool,
    /// Cờ đánh dấu mục đã bị chuyển vào Thùng rác (xóa mềm).
    pub trashed: bool,
    /// Cờ đánh dấu có kích hoạt TOTP.
    pub has_totp: bool,
    /// Passkey của tài khoản, ngang hàng với mật khẩu và mã 2FA. Chỉ mục `Login`
    /// có passkey; khóa riêng tư nằm trong từng credential, không bao giờ trong `password`.
    pub passkeys: Vec<PasskeyCredential>,
    /// Cờ đánh dấu khóa SSH đang nạp vào Agent.
    pub is_ssh_loaded: bool,
    /// Cách SSH Agent dùng khóa này.
    pub ssh_agent_mode: SshAgentMode,
    /// Trợ lý AI (qua MCP) được chạy lệnh với mục `Environment` này.
    pub ai_access: bool,
    /// Khóa riêng SSH dạng PEM (bí mật); passphrase của nó nằm trong `password`.
    pub ssh_private_key: String,
    /// Khóa công khai OpenSSH.
    pub ssh_public_key: String,
    /// Dấu vân tay SHA256 của khóa SSH.
    pub ssh_fingerprint: String,
    /// Số thẻ thanh toán hoặc số định danh.
    pub card_number: String,
    /// Ngày hết hạn thẻ (MM/YY).
    pub card_expiry: String,
    /// Mã bảo mật CVV/CVC.
    pub card_cvv: String,
    /// Thông tin mở rộng của thẻ (loại thẻ, ngân hàng, PIN, hạn mức, ...).
    pub card_details: CardDetails,
    /// Thông tin mở rộng của danh tính (tên, công việc, địa chỉ, liên hệ, ...).
    pub identity_details: IdentityDetails,
    /// Thông tin mở rộng của máy chủ (trang quản trị, nhà cung cấp hosting).
    pub server_details: ServerDetails,
    /// Loại hệ quản trị cơ sở dữ liệu (postgresql, mysql, redis, mongodb, minio, elasticsearch, ...).
    pub db_type: String,
    /// Máy chủ cơ sở dữ liệu (Host:Port).
    pub db_host: String,
    /// Cổng kết nối cơ sở dữ liệu; `0` khi chưa đặt.
    pub db_port: i32,
    /// Tên cơ sở dữ liệu.
    pub db_name: String,
    /// Tên mạng Wi-Fi (SSID).
    pub wifi_ssid: String,
    /// Kiểu bảo mật Wi-Fi, nhập tự do hoặc chọn từ `WIFI_SECURITY_TYPES`.
    pub wifi_security: String,
    /// Mạng Wi-Fi ẩn, không phát tên mạng.
    pub wifi_hidden: bool,
    /// Thông tin mở rộng của trạm phát Wi-Fi.
    pub wifi_details: WifiDetails,
    /// Thông tin tài khoản ngân hàng.
    pub bank_account_details: BankAccountDetails,
    /// Thông tin ví tiền mã hóa.
    pub crypto_wallet_details: CryptoWalletDetails,
    /// Danh sách các trường tùy biến do người dùng mở rộng.
    pub custom_fields: Vec<CustomField>,
    /// Logo do người dùng chọn: ảnh PNG nhỏ mã hóa Base64 (xem [`is_custom_icon`]),
    /// rỗng khi dùng logo mặc định. Lịch sử sửa đổi không giữ logo.
    pub custom_icon: String,
    /// Dấu thời gian tạo mục (Unix timestamp tính bằng mili-giây).
    pub created_at: i64,
    /// Dấu thời gian cập nhật gần nhất (Unix timestamp tính bằng mili-giây).
    pub updated_at: i64,
    /// Điểm đánh giá độ mạnh mật khẩu (0..100).
    pub password_strength_score: i32,
    /// Các lần sửa mà mục này chứa, để gộp với bản trên thiết bị khác. Chỉ kho ghi;
    /// giao diện không nhận và không đặt được.
    pub version: EditVersion,
}

impl Default for VaultItem {
    fn default() -> Self {
        Self {
            id: String::new(),
            vault_id: "personal".to_string(),
            title: String::new(),
            category: Category::Login,
            username: String::new(),
            password: String::new(),
            website_url: String::new(),
            website_autofill: AutofillMode::Anywhere,
            additional_websites: Vec::new(),
            notes: String::new(),
            totp_secret: String::new(),
            favorite: false,
            archived: false,
            trashed: false,
            has_totp: false,
            passkeys: Vec::new(),
            is_ssh_loaded: false,
            ssh_agent_mode: SshAgentMode::default(),
            ai_access: false,
            ssh_private_key: String::new(),
            ssh_public_key: String::new(),
            ssh_fingerprint: String::new(),
            card_number: String::new(),
            card_expiry: String::new(),
            card_cvv: String::new(),
            card_details: CardDetails::default(),
            identity_details: IdentityDetails::default(),
            server_details: ServerDetails::default(),
            db_type: String::new(),
            db_host: String::new(),
            db_port: 0,
            db_name: String::new(),
            wifi_ssid: String::new(),
            wifi_security: "WPA2/WPA3".to_string(),
            wifi_hidden: false,
            wifi_details: WifiDetails::default(),
            bank_account_details: BankAccountDetails::default(),
            crypto_wallet_details: CryptoWalletDetails::default(),
            custom_fields: Vec::new(),
            custom_icon: String::new(),
            created_at: 0,
            updated_at: 0,
            password_strength_score: 85,
            version: EditVersion::default(),
        }
    }
}

impl VaultItem {
    /// Mọi trang web của mục theo thứ tự: trang chính rồi các trang bổ sung,
    /// bỏ qua địa chỉ trống.
    pub fn websites(&self) -> Vec<Website> {
        std::iter::once(Website::new(
            self.website_url.clone(),
            self.website_autofill,
        ))
        .chain(self.additional_websites.iter().cloned())
        .filter(|w| !w.url.trim().is_empty())
        .collect()
    }

    /// Chuẩn hóa thông tin mở rộng trước khi lưu: mục không giữ thông tin của loại
    /// khác mà giao diện không hiển thị; thẻ chưa chọn loại nhận loại đoán từ số thẻ;
    /// email hoặc điện thoại nằm trong trang web của `Identity` về đúng trường.
    pub fn normalize_details(&mut self) {
        if self.category != Category::Card {
            self.card_details = CardDetails::default();
        } else if self.card_details.card_type.trim().is_empty() {
            self.card_details.card_type = detect_card_type(&self.card_number)
                .unwrap_or_default()
                .to_string();
        }
        if self.category != Category::Identity {
            self.identity_details = IdentityDetails::default();
        }
        if self.category != Category::Server {
            self.server_details = ServerDetails::default();
        }
        if self.category != Category::Wifi {
            self.wifi_hidden = false;
            self.wifi_details = WifiDetails::default();
        }
        if self.category != Category::BankAccount {
            self.bank_account_details = BankAccountDetails::default();
        }
        if self.category != Category::CryptoWallet {
            self.crypto_wallet_details = CryptoWalletDetails::default();
        } else {
            self.tidy_recovery_phrase();
        }
        if self.category != Category::SshKey {
            self.ssh_private_key.clear();
            self.ssh_agent_mode = SshAgentMode::default();
        }
        if self.category != Category::Environment {
            self.ai_access = false;
        }
        self.move_legacy_contact();
        self.tidy_ssh_private_key();
    }

    /// Cụm từ khôi phục dán từ nhiều dòng hoặc nhiều cột: giữ một dấu cách giữa các từ.
    fn tidy_recovery_phrase(&mut self) {
        let phrase = &mut self.crypto_wallet_details.recovery_phrase;
        *phrase = phrase.split_whitespace().collect::<Vec<_>>().join(" ");
    }

    /// Đưa khóa riêng SSH về dạng PEM chuẩn. Trước đây khóa nằm trong `notes` (hoặc
    /// `password`), nên khi chưa có khóa thì chuyển từ đó sang, giữ phần còn lại.
    fn tidy_ssh_private_key(&mut self) {
        if self.category != Category::SshKey {
            return;
        }
        if !self.ssh_private_key.trim().is_empty() {
            if let Some((key, _)) = PrivateKeyPem::find(&self.ssh_private_key) {
                self.ssh_private_key = key.to_string();
            }
            return;
        }
        for field in [&mut self.notes, &mut self.password] {
            if let Some((key, rest)) = PrivateKeyPem::find(field) {
                self.ssh_private_key = key.to_string();
                *field = rest;
                return;
            }
        }
    }

    /// Trước đây `Identity` lưu email hoặc điện thoại liên hệ trong `website_url`.
    fn move_legacy_contact(&mut self) {
        if self.category == Category::Identity {
            self.identity_details
                .take_legacy_contact(&mut self.website_url);
        }
    }

    /// Mục có ít nhất một passkey.
    pub fn has_passkey(&self) -> bool {
        !self.passkeys.is_empty()
    }

    /// Passkey có Credential ID `credential_id`.
    pub fn passkey(&self, credential_id: &str) -> Option<&PasskeyCredential> {
        self.passkeys
            .iter()
            .find(|p| p.credential_id == credential_id)
    }

    /// Ghi `hasPasskey` và `passkeys`; `with_secret = false` bỏ khóa riêng tư.
    fn insert_passkeys(&self, obj: &mut JsonValue, with_secret: bool) {
        obj.insert("hasPasskey", JsonValue::Bool(self.has_passkey()));
        if !self.passkeys.is_empty() {
            let mut arr = JsonValue::new_array();
            for passkey in &self.passkeys {
                arr.push(passkey.to_json(with_secret));
            }
            obj.insert("passkeys", arr);
        }
    }

    /// Ghi các trường trang web vào `obj`; chỉ ghi khi khác mặc định để bản ghi
    /// của mục một trang giữ nguyên như trước.
    fn insert_websites(&self, obj: &mut JsonValue) {
        if self.website_autofill != AutofillMode::Anywhere {
            obj.insert(
                "websiteAutofill",
                JsonValue::String(self.website_autofill.as_str().into()),
            );
        }
        if !self.additional_websites.is_empty() {
            let mut arr = JsonValue::new_array();
            for website in &self.additional_websites {
                arr.push(website.to_json());
            }
            obj.insert("additionalWebsites", arr);
        }
    }

    /// Chuyển đổi `VaultItem` sang đối tượng `JsonValue`, đầy đủ bí mật (lưu trữ, sao lưu).
    pub fn to_json(&self) -> JsonValue {
        self.json(true)
    }

    /// Như [`VaultItem::to_json`] nhưng không có khóa riêng tư của passkey: bản dành cho
    /// giao diện và các tiến trình khác. Khi lưu lại, kho tự lấy lại khóa theo Credential ID.
    pub fn to_client_json(&self) -> JsonValue {
        self.json(false)
    }

    /// Ghi các tùy chọn cho công cụ developer, chỉ khi khác mặc định.
    fn insert_access_options(&self, obj: &mut JsonValue) {
        if self.ssh_agent_mode != SshAgentMode::default() {
            let mode = self.ssh_agent_mode.as_str().to_string();
            obj.insert("sshAgentMode", JsonValue::String(mode));
        }
        if self.ai_access {
            obj.insert("aiAccess", JsonValue::Bool(true));
        }
    }

    fn json(&self, passkey_keys: bool) -> JsonValue {
        let mut obj = JsonValue::new_object();
        self.insert_access_options(&mut obj);
        if !self.ssh_private_key.is_empty() {
            obj.insert(
                "sshPrivateKey",
                JsonValue::String(self.ssh_private_key.clone()),
            );
        }
        obj.insert("id", JsonValue::String(self.id.clone()));
        obj.insert("vaultId", JsonValue::String(self.vault_id.clone()));
        obj.insert("title", JsonValue::String(self.title.clone()));
        obj.insert(
            "category",
            JsonValue::String(self.category.as_str().to_string()),
        );
        obj.insert("username", JsonValue::String(self.username.clone()));
        obj.insert("password", JsonValue::String(self.password.clone()));
        obj.insert("websiteUrl", JsonValue::String(self.website_url.clone()));
        self.insert_websites(&mut obj);
        obj.insert("notes", JsonValue::String(self.notes.clone()));
        obj.insert("totpSecret", JsonValue::String(self.totp_secret.clone()));
        obj.insert("isFavorite", JsonValue::Bool(self.favorite));
        obj.insert("isArchived", JsonValue::Bool(self.archived));
        obj.insert("isDeleted", JsonValue::Bool(self.trashed));
        obj.insert(
            "hasTotp",
            JsonValue::Bool(self.has_totp || !self.totp_secret.is_empty()),
        );
        self.insert_passkeys(&mut obj, passkey_keys);
        obj.insert("isSshLoaded", JsonValue::Bool(self.is_ssh_loaded));
        obj.insert(
            "sshPublicKey",
            JsonValue::String(self.ssh_public_key.clone()),
        );
        obj.insert(
            "sshFingerprint",
            JsonValue::String(self.ssh_fingerprint.clone()),
        );
        obj.insert("cardNumber", JsonValue::String(self.card_number.clone()));
        obj.insert("cardExpiry", JsonValue::String(self.card_expiry.clone()));
        obj.insert("cardCvv", JsonValue::String(self.card_cvv.clone()));
        insert_details(&mut obj, "cardDetails", self.card_details.to_json());
        insert_details(&mut obj, "identityDetails", self.identity_details.to_json());
        insert_details(&mut obj, "serverDetails", self.server_details.to_json());
        obj.insert("dbType", JsonValue::String(self.db_type.clone()));
        obj.insert("dbHost", JsonValue::String(self.db_host.clone()));
        obj.insert("dbPort", JsonValue::Number(self.db_port as f64));
        obj.insert("dbName", JsonValue::String(self.db_name.clone()));
        obj.insert("wifiSsid", JsonValue::String(self.wifi_ssid.clone()));
        obj.insert(
            "wifiSecurity",
            JsonValue::String(self.wifi_security.clone()),
        );
        if self.wifi_hidden {
            obj.insert("wifiHidden", JsonValue::Bool(true));
        }
        insert_details(&mut obj, "wifiDetails", self.wifi_details.to_json());
        insert_details(
            &mut obj,
            "bankAccountDetails",
            self.bank_account_details.to_json(),
        );
        insert_details(
            &mut obj,
            "cryptoWalletDetails",
            self.crypto_wallet_details.to_json(),
        );

        let mut cf_arr = JsonValue::new_array();
        for cf in &self.custom_fields {
            cf_arr.push(cf.to_json());
        }
        obj.insert("customFields", cf_arr);
        if !self.custom_icon.is_empty() {
            obj.insert("customIcon", JsonValue::String(self.custom_icon.clone()));
        }

        obj.insert("createdAt", JsonValue::Number(self.created_at as f64));
        obj.insert("updatedAt", JsonValue::Number(self.updated_at as f64));
        obj.insert(
            "passwordStrengthScore",
            JsonValue::Number(self.password_strength_score as f64),
        );
        if passkey_keys && !self.version.is_empty() {
            obj.insert("version", self.version.to_json());
        }
        obj
    }

    /// Chuyển đổi `VaultItem` sang JSON tóm tắt dùng cho danh sách (`list_items`),
    /// ẩn toàn bộ trường nhạy cảm (`password`, `totpSecret`, `cardNumber`, `cardCvv`, `notes`, `customFields`)
    /// (mục `Environment` giữ tên biến, không có giá trị), và chỉ giữ phần `summary()` của `cardDetails`, `identityDetails`, `serverDetails`, `wifiDetails`,
    /// `bankAccountDetails` và `cryptoWalletDetails`.
    pub fn to_summary_json(&self) -> JsonValue {
        let mut obj = JsonValue::new_object();
        self.insert_access_options(&mut obj);
        obj.insert("id", JsonValue::String(self.id.clone()));
        obj.insert("vaultId", JsonValue::String(self.vault_id.clone()));
        obj.insert("title", JsonValue::String(self.title.clone()));
        obj.insert(
            "category",
            JsonValue::String(self.category.as_str().to_string()),
        );
        obj.insert("username", JsonValue::String(self.username.clone()));
        obj.insert("websiteUrl", JsonValue::String(self.website_url.clone()));
        self.insert_websites(&mut obj);
        obj.insert("isFavorite", JsonValue::Bool(self.favorite));
        obj.insert("isArchived", JsonValue::Bool(self.archived));
        obj.insert("isDeleted", JsonValue::Bool(self.trashed));
        obj.insert(
            "hasTotp",
            JsonValue::Bool(self.has_totp || !self.totp_secret.is_empty()),
        );
        self.insert_passkeys(&mut obj, false);
        obj.insert("isSshLoaded", JsonValue::Bool(self.is_ssh_loaded));
        obj.insert(
            "sshPublicKey",
            JsonValue::String(self.ssh_public_key.clone()),
        );
        obj.insert(
            "sshFingerprint",
            JsonValue::String(self.ssh_fingerprint.clone()),
        );
        obj.insert("cardExpiry", JsonValue::String(self.card_expiry.clone()));
        insert_details(
            &mut obj,
            "cardDetails",
            self.card_details.summary().to_json(),
        );
        insert_details(
            &mut obj,
            "identityDetails",
            self.identity_details.summary().to_json(),
        );
        insert_details(
            &mut obj,
            "serverDetails",
            self.server_details.summary().to_json(),
        );
        obj.insert("dbType", JsonValue::String(self.db_type.clone()));
        obj.insert("dbHost", JsonValue::String(self.db_host.clone()));
        obj.insert("dbPort", JsonValue::Number(self.db_port as f64));
        obj.insert("dbName", JsonValue::String(self.db_name.clone()));
        obj.insert("wifiSsid", JsonValue::String(self.wifi_ssid.clone()));
        obj.insert(
            "wifiSecurity",
            JsonValue::String(self.wifi_security.clone()),
        );
        insert_details(
            &mut obj,
            "wifiDetails",
            self.wifi_details.summary().to_json(),
        );
        insert_details(
            &mut obj,
            "bankAccountDetails",
            self.bank_account_details.summary().to_json(),
        );
        insert_details(
            &mut obj,
            "cryptoWalletDetails",
            self.crypto_wallet_details.summary().to_json(),
        );
        // Tên biến không phải bí mật, và là thứ người dùng tìm theo.
        if self.category == Category::Environment {
            let mut names = JsonValue::new_array();
            for field in &self.custom_fields {
                let name = CustomField {
                    value: String::new(),
                    ..field.clone()
                };
                names.push(name.to_json());
            }
            obj.insert("customFields", names);
        }
        obj.insert("createdAt", JsonValue::Number(self.created_at as f64));
        obj.insert("updatedAt", JsonValue::Number(self.updated_at as f64));
        obj.insert(
            "passwordStrengthScore",
            JsonValue::Number(self.password_strength_score as f64),
        );
        obj
    }

    /// Khôi phục `VaultItem` từ đối tượng `JsonValue`.
    pub fn from_json(val: &JsonValue) -> Option<Self> {
        let id = val.get_string("id").unwrap_or_default();
        let vault_id = val
            .get_string("vaultId")
            .or_else(|| val.get_string("vault_id"))
            .unwrap_or_else(|| "personal".to_string());
        let title = val.get_string("title").unwrap_or_default();

        let category = if let Some(cat_str) = val.get("category").and_then(|v| v.as_str()) {
            Category::parse_str(cat_str)
        } else if let Some(cat_idx) = val
            // Numeric index written by older versions.
            .get("categoryIndex")
            .or_else(|| val.get("category"))
            .and_then(|v| v.as_i64())
        {
            Category::parse_str(&cat_idx.to_string())
        } else {
            Category::Login
        };

        let mut custom_fields = Vec::new();
        if let Some(arr) = val
            .get("customFields")
            .or_else(|| val.get("custom_fields"))
            .and_then(|v| v.as_array())
        {
            for cf_val in arr {
                if let Some(cf) = CustomField::from_json(cf_val) {
                    custom_fields.push(cf);
                }
            }
        }
        adopt_former_fields(category, val, &mut custom_fields);

        let totp_secret = val
            .get_string("totpSecret")
            .or_else(|| val.get_string("totp_secret"))
            .unwrap_or_default();
        let has_totp = val.get_bool_or("hasTotp", !totp_secret.is_empty());
        let mut password = val.get_string("password").unwrap_or_default();
        let created_at = val.get_i64_or("createdAt", 0);
        let passkeys = match val.get("passkeys").and_then(|v| v.as_array()) {
            Some(arr) => arr
                .iter()
                .filter_map(PasskeyCredential::from_json)
                .collect(),
            // Before v4 a passkey was its own item type with the private key in
            // `password`; the vault turns such items into logins on unlock.
            None if category == Category::Passkey => {
                let legacy = PasskeyCredential::from_legacy_json(val, &password, created_at);
                if legacy.is_some() {
                    password.clear();
                }
                legacy.into_iter().collect()
            }
            None => Vec::new(),
        };
        let additional_websites = val
            .get("additionalWebsites")
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().filter_map(Website::from_json).collect())
            .unwrap_or_default();

        let mut item = Self {
            id,
            vault_id,
            title,
            category,
            username: val.get_string("username").unwrap_or_default(),
            password,
            website_url: val
                .get_string("websiteUrl")
                .or_else(|| val.get_string("website_url"))
                .unwrap_or_default(),
            website_autofill: AutofillMode::parse_str(
                val.get_str_or("websiteAutofill", "anywhere"),
            ),
            additional_websites,
            notes: val.get_string("notes").unwrap_or_default(),
            totp_secret,
            ssh_agent_mode: SshAgentMode::parse_str(val.get_str_or("sshAgentMode", "")),
            ai_access: val.get_bool_or("aiAccess", false),
            favorite: val.get_bool_or("isFavorite", val.get_bool_or("favorite", false)),
            archived: val.get_bool_or("isArchived", val.get_bool_or("archived", false)),
            trashed: val.get_bool_or("isDeleted", val.get_bool_or("trashed", false)),
            has_totp,
            passkeys,
            is_ssh_loaded: val.get_bool_or("isSshLoaded", false),
            ssh_private_key: val.get_string("sshPrivateKey").unwrap_or_default(),
            ssh_public_key: val.get_string("sshPublicKey").unwrap_or_default(),
            ssh_fingerprint: val.get_string("sshFingerprint").unwrap_or_default(),
            card_number: val.get_string("cardNumber").unwrap_or_default(),
            card_expiry: val.get_string("cardExpiry").unwrap_or_default(),
            card_cvv: val.get_string("cardCvv").unwrap_or_default(),
            card_details: val
                .get("cardDetails")
                .map(CardDetails::from_json)
                .unwrap_or_default(),
            identity_details: val
                .get("identityDetails")
                .map(IdentityDetails::from_json)
                .unwrap_or_default(),
            server_details: val
                .get("serverDetails")
                .map(ServerDetails::from_json)
                .unwrap_or_default(),
            db_type: val
                .get_string("dbType")
                .or_else(|| val.get_string("db_type"))
                .unwrap_or_default(),
            db_host: val.get_string("dbHost").unwrap_or_default(),
            db_port: val.get_i64_or("dbPort", 0) as i32,
            db_name: val.get_string("dbName").unwrap_or_default(),
            wifi_ssid: val.get_string("wifiSsid").unwrap_or_default(),
            wifi_security: val
                .get_string("wifiSecurity")
                .unwrap_or_else(|| "WPA2/WPA3".to_string()),
            wifi_hidden: val.get_bool_or("wifiHidden", false),
            wifi_details: val
                .get("wifiDetails")
                .map(WifiDetails::from_json)
                .unwrap_or_default(),
            bank_account_details: val
                .get("bankAccountDetails")
                .map(BankAccountDetails::from_json)
                .unwrap_or_default(),
            crypto_wallet_details: val
                .get("cryptoWalletDetails")
                .map(CryptoWalletDetails::from_json)
                .unwrap_or_default(),
            custom_fields,
            custom_icon: val
                .get_string("customIcon")
                .filter(|icon| is_custom_icon(icon))
                .unwrap_or_default(),
            created_at,
            updated_at: val.get_i64_or("updatedAt", 0),
            password_strength_score: val.get_i64_or("passwordStrengthScore", 85) as i32,
            version: EditVersion::from_json(val.get("version")),
        };
        item.move_legacy_contact();
        item.tidy_ssh_private_key();
        Some(item)
    }
}

/// Ghi nhóm thông tin mở rộng `details` khi có dữ liệu, để bản ghi của các mục khác
/// giữ nguyên như trước.
fn insert_details(obj: &mut JsonValue, key: &str, details: JsonValue) {
    if details.as_object().is_some_and(|pairs| !pairs.is_empty()) {
        obj.insert(key, details);
    }
}

/// Bản ghi lịch sử sửa đổi của một `VaultItem`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemRevision {
    /// Số thứ tự bản sửa đổi (bắt đầu từ 1).
    pub revision: u32,
    /// Dấu thời gian tạo bản sửa đổi (Unix ms).
    pub timestamp: i64,
    /// Bản chụp trạng thái `VaultItem` tại thời điểm trước khi ghi đè.
    pub snapshot: VaultItem,
}

impl ItemRevision {
    /// Chuyển đổi `ItemRevision` sang `JsonValue`.
    pub fn to_json(&self) -> JsonValue {
        let mut obj = JsonValue::new_object();
        obj.insert("revision", JsonValue::Number(self.revision as f64));
        obj.insert("timestamp", JsonValue::Number(self.timestamp as f64));
        obj.insert("snapshot", self.snapshot.to_json());
        obj
    }

    /// Khôi phục `ItemRevision` từ `JsonValue`.
    pub fn from_json(val: &JsonValue) -> Option<Self> {
        let revision = val.get_i64_or("revision", 1) as u32;
        let timestamp = val.get_i64_or("timestamp", 0);
        let snapshot = VaultItem::from_json(val.get("snapshot")?)?;
        Some(Self {
            revision,
            timestamp,
            snapshot,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_database_item_db_type_roundtrip_and_legacy_compat() {
        let db_item = VaultItem {
            id: "db-1".to_string(),
            title: "MinIO Prod".to_string(),
            category: Category::Database,
            db_type: "minio".to_string(),
            db_host: "s3.internal".to_string(),
            db_port: 9000,
            db_name: "assets".to_string(),
            website_url: "https://minio-console.internal:9001".to_string(),
            ..Default::default()
        };

        let json = db_item.to_json();
        assert_eq!(json.get_string("dbType").as_deref(), Some("minio"));
        let summary = db_item.to_summary_json();
        assert_eq!(summary.get_string("dbType").as_deref(), Some("minio"));

        let restored = VaultItem::from_json(&json).unwrap();
        assert_eq!(restored.db_type, "minio");
        assert_eq!(restored.db_port, 9000);
        assert_eq!(restored.website_url, "https://minio-console.internal:9001");

        let legacy_json = JsonValue::parse(
            r#"{"id":"db-legacy","title":"Old MySQL","category":"database","dbHost":"10.0.0.5","dbPort":3306,"dbName":"app"}"#,
        )
        .unwrap();
        let legacy = VaultItem::from_json(&legacy_json).unwrap();
        assert_eq!(legacy.category, Category::Database);
        assert_eq!(legacy.db_type, "");
        assert_eq!(legacy.db_port, 3306);
    }

    #[test]
    fn custom_icons_round_trip_outside_summaries_and_are_checked() {
        let icon = "iVBORw0KGgoAAAANSUhEUg==";
        let mut item = VaultItem {
            custom_icon: icon.into(),
            ..VaultItem::default()
        };
        assert_eq!(VaultItem::from_json(&item.to_json()).as_ref(), Some(&item));
        assert!(!item.to_summary_json().to_json_string().contains(icon));
        for bad in ["<svg/>".to_string(), icon.repeat(5000)] {
            item.custom_icon = bad;
            let read = VaultItem::from_json(&item.to_json()).unwrap();
            assert_eq!(read.custom_icon, "");
        }
        item.custom_icon.clear();
        assert!(item.to_json().get("customIcon").is_none());
    }

    #[test]
    fn card_details_round_trip_and_keep_secrets_out_of_summaries() {
        let item = VaultItem {
            category: Category::Card,
            card_details: CardDetails {
                card_type: "JCB".into(),
                issuing_bank: "ACB".into(),
                phone_intl: "+84 28 3824 7247".into(),
                pin: "pin-4821".into(),
                credit_limit: "50000000".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(VaultItem::from_json(&item.to_json()).unwrap(), item);
        let summary = item.to_summary_json();
        assert_eq!(
            VaultItem::from_json(&summary).unwrap().card_details,
            item.card_details.summary()
        );
        let text = summary.to_json_string();
        assert!(!text.contains("pin-4821") && !text.contains("50000000"));

        // Cards saved before these fields existed, and every other item.
        assert!(VaultItem::default().to_json().get("cardDetails").is_none());
        let old = JsonValue::parse(r#"{"id":"c","category":"card","cardCvv":"123"}"#).unwrap();
        let old = VaultItem::from_json(&old).unwrap();
        assert!(old.card_details.is_empty());
        assert_eq!(old.card_cvv, "123");
    }

    #[test]
    fn identity_details_round_trip_and_keep_private_data_out_of_summaries() {
        let item = VaultItem {
            category: Category::Identity,
            website_url: "https://example.com".into(),
            identity_details: IdentityDetails {
                first_name: "An".into(),
                email: "an@example.com".into(),
                birth_date: "birth-1990".into(),
                street: "street-12".into(),
                phone_cell: "0901234567".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(VaultItem::from_json(&item.to_json()).unwrap(), item);
        let summary = item.to_summary_json().to_json_string();
        assert!(summary.contains("an@example.com"));
        for private in ["birth-1990", "street-12", "0901234567"] {
            assert!(!summary.contains(private), "{private}");
        }
        assert!(VaultItem::default()
            .to_json()
            .get("identityDetails")
            .is_none());
    }

    #[test]
    fn server_details_round_trip_and_keep_secrets_out_of_summaries() {
        let mut item = VaultItem {
            category: Category::Server,
            website_url: "10.0.0.5".into(),
            server_details: ServerDetails {
                console_url: "https://panel.example.com".into(),
                console_username: "panel-admin".into(),
                console_password: "panel-secret".into(),
                provider_name: "Hetzner".into(),
                support_phone: "1900 1234".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(VaultItem::from_json(&item.to_json()).unwrap(), item);
        let summary = item.to_summary_json();
        assert_eq!(
            VaultItem::from_json(&summary).unwrap().server_details,
            item.server_details.summary()
        );
        let text = summary.to_json_string();
        for private in ["panel-admin", "panel-secret", "1900 1234"] {
            assert!(!text.contains(private), "{private}");
        }

        // Servers saved before these fields existed, and every other item.
        assert!(VaultItem::default()
            .to_json()
            .get("serverDetails")
            .is_none());
        let old =
            JsonValue::parse(r#"{"id":"s","category":"server","websiteUrl":"10.0.0.5"}"#).unwrap();
        let old = VaultItem::from_json(&old).unwrap();
        assert!(old.server_details.is_empty());
        assert_eq!(old.website_url, "10.0.0.5");

        item.normalize_details();
        assert_eq!(item.server_details.console_password, "panel-secret");
        item.category = Category::Login;
        item.normalize_details();
        assert!(item.server_details.is_empty());
    }

    #[test]
    fn wifi_details_round_trip_and_keep_secrets_out_of_summaries() {
        let mut item = VaultItem {
            category: Category::Wifi,
            wifi_ssid: "Home".into(),
            wifi_hidden: true,
            wifi_details: WifiDetails {
                base_station_name: "Living room".into(),
                base_station_password: "station-secret".into(),
                attached_storage_password: "disk-secret".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(VaultItem::from_json(&item.to_json()).unwrap(), item);
        let summary = item.to_summary_json().to_json_string();
        assert!(summary.contains("Living room"));
        assert!(!summary.contains("station-secret") && !summary.contains("disk-secret"));

        // Networks saved before these fields existed, and every other item.
        let plain = VaultItem::default().to_json();
        assert!(plain.get("wifiDetails").is_none() && plain.get("wifiHidden").is_none());

        item.normalize_details();
        assert!(item.wifi_hidden && !item.wifi_details.is_empty());
        item.category = Category::Login;
        item.normalize_details();
        assert!(!item.wifi_hidden && item.wifi_details.is_empty());
    }

    #[test]
    fn bank_accounts_round_trip_and_keep_secrets_out_of_summaries() {
        let mut item = VaultItem {
            category: Category::BankAccount,
            username: "NGUYEN VAN AN".into(),
            bank_account_details: BankAccountDetails {
                bank_name: "Vietcombank".into(),
                account_type: "Checking".into(),
                account_number: "number-0071".into(),
                iban: "iban-GB82".into(),
                pin: "pin-4821".into(),
                branch_phone: "phone-1900".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let json = item.to_json();
        assert_eq!(json.get_string("category").as_deref(), Some("bank_account"));
        assert_eq!(VaultItem::from_json(&json).unwrap(), item);
        let summary = item.to_summary_json();
        assert_eq!(
            VaultItem::from_json(&summary).unwrap().bank_account_details,
            item.bank_account_details.summary()
        );
        let text = summary.to_json_string();
        for private in ["number-0071", "iban-GB82", "pin-4821", "phone-1900"] {
            assert!(!text.contains(private), "{private}");
        }
        assert!(VaultItem::default()
            .to_json()
            .get("bankAccountDetails")
            .is_none());

        item.normalize_details();
        assert_eq!(item.bank_account_details.pin, "pin-4821");
        item.category = Category::Login;
        item.normalize_details();
        assert!(item.bank_account_details.is_empty());
    }

    #[test]
    fn crypto_wallets_round_trip_and_keep_secrets_out_of_summaries() {
        let mut item = VaultItem {
            category: Category::CryptoWallet,
            password: "password-app".into(),
            crypto_wallet_details: CryptoWalletDetails {
                wallet_app: "Ledger".into(),
                wallet_type: "Hardware Wallet".into(),
                recovery_phrase: "  abandon\nability  able\r\nabout ".into(),
                passphrase: "passphrase-25".into(),
                pin: "pin-4821".into(),
                network: "Ethereum".into(),
                address: "address-0x52".into(),
                private_key: "key-e9873d".into(),
                derivation_path: "m/44'/60'/0'/0/0".into(),
            },
            ..Default::default()
        };
        item.normalize_details();
        assert_eq!(
            item.crypto_wallet_details.recovery_phrase,
            "abandon ability able about"
        );
        let json = item.to_json();
        assert_eq!(
            json.get_string("category").as_deref(),
            Some("crypto_wallet")
        );
        assert_eq!(VaultItem::from_json(&json).unwrap(), item);
        let summary = item.to_summary_json();
        assert_eq!(
            VaultItem::from_json(&summary)
                .unwrap()
                .crypto_wallet_details,
            item.crypto_wallet_details.summary()
        );
        let text = summary.to_json_string();
        for private in [
            "password-app",
            "abandon",
            "passphrase-25",
            "pin-4821",
            "address-0x52",
            "key-e9873d",
            "m/44'",
        ] {
            assert!(!text.contains(private), "{private}");
        }
        assert!(VaultItem::default()
            .to_json()
            .get("cryptoWalletDetails")
            .is_none());

        item.category = Category::Login;
        item.normalize_details();
        assert!(item.crypto_wallet_details.is_empty());
    }

    #[test]
    fn former_fixed_fields_become_custom_fields_once() {
        let json = JsonValue::parse(
            r#"{"id":"i","category":"identity","identityDetails":
                {"email":"an@example.com","zalo":"0901","reminderAnswer":"Rex"}}"#,
        )
        .unwrap();
        let item = VaultItem::from_json(&json).unwrap();
        let fields: Vec<_> = item
            .custom_fields
            .iter()
            .map(|f| (f.label.as_str(), f.value.as_str(), f.kind, f.group.as_str()))
            .collect();
        use crate::custom_field::FieldKind::{Concealed, Text};
        assert_eq!(
            fields,
            [
                ("Zalo", "0901", Text, "internet"),
                ("Reminder Answer", "Rex", Concealed, "internet"),
            ]
        );
        assert_eq!(VaultItem::from_json(&item.to_json()).unwrap(), item);
        // The fields left their old place.
        let saved = item.to_json();
        assert!(saved.get("identityDetails").unwrap().get("zalo").is_none());
    }

    #[test]
    fn ssh_private_keys_leave_the_notes_and_the_summaries() {
        let pem = "-----BEGIN PRIVATE KEY-----\nQUJD\n-----END PRIVATE KEY-----\n";
        let load = |category: &str, field: &str| {
            let mut json = JsonValue::new_object();
            json.insert("category", JsonValue::String(category.into()));
            json.insert(field, JsonValue::String(format!("prod\n{pem}port 22")));
            VaultItem::from_json(&json).unwrap()
        };
        let item = load("ssh_key", "notes");
        assert_eq!(item.ssh_private_key, pem);
        assert_eq!(item.notes, "prod\nport 22");
        assert_eq!(load("ssh_key", "password").ssh_private_key, pem);
        assert_eq!(VaultItem::from_json(&item.to_json()).unwrap(), item);
        assert!(!item.to_summary_json().to_json_string().contains("QUJD"));

        // Keys in the notes of other items stay where they are.
        let note = load("secure_note", "notes");
        assert!(note.ssh_private_key.is_empty() && note.notes.contains("QUJD"));
        let mut item = item;
        item.category = Category::Login;
        item.normalize_details();
        assert!(item.ssh_private_key.is_empty());
    }

    #[test]
    fn only_identities_move_the_old_contact_out_of_the_website() {
        let load = |category: &str| {
            let json = format!(
                r#"{{"id":"i","category":"{category}","username":"An","websiteUrl":"an@example.com"}}"#
            );
            VaultItem::from_json(&JsonValue::parse(&json).unwrap()).unwrap()
        };
        let identity = load("identity");
        assert_eq!(identity.identity_details.email, "an@example.com");
        assert_eq!(identity.website_url, "");
        assert_eq!(identity.username, "An");
        let login = load("login");
        assert_eq!(login.website_url, "an@example.com");
        assert!(login.identity_details.is_empty());
    }

    #[test]
    fn card_type_is_filled_in_only_when_missing_and_only_for_cards() {
        let mut item = VaultItem {
            category: Category::Card,
            card_number: "4111 1111 1111 1111".into(),
            ..Default::default()
        };
        item.normalize_details();
        assert_eq!(item.card_details.card_type, "Visa");
        item.card_details.card_type = "Visa Electron".into();
        item.normalize_details();
        assert_eq!(item.card_details.card_type, "Visa Electron");
        item.category = Category::Login;
        item.normalize_details();
        assert!(item.card_details.is_empty());
    }

    #[test]
    fn passkeys_round_trip_and_stay_out_of_summaries() {
        let item = VaultItem {
            password: "hunter2".into(),
            passkeys: vec![PasskeyCredential {
                credential_id: "cid".into(),
                rp_id: "github.com".into(),
                private_key: "secret-key".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let restored = VaultItem::from_json(&item.to_json()).unwrap();
        assert_eq!(restored, item);
        let summary = item.to_summary_json();
        assert!(summary.get_bool_or("hasPasskey", false));
        assert!(!summary.to_json_string().contains("secret-key"));
        assert!(!summary.to_json_string().contains("hunter2"));
        assert!(VaultItem::default().to_json().get("passkeys").is_none());
    }

    #[test]
    fn legacy_passkey_items_move_the_key_out_of_the_password() {
        let legacy = JsonValue::parse(
            r#"{"id":"pk","title":"GitHub Passkey","category":"passkey","username":"octocat",
                "password":"PKCS8","hasPasskey":true,"passkeyCredentialId":"cid",
                "passkeyRpId":"github.com","passkeyAlgorithm":-7,"passkeyUserHandle":"uh",
                "passkeySignCount":4,"createdAt":5}"#,
        )
        .unwrap();
        let item = VaultItem::from_json(&legacy).unwrap();
        assert_eq!(item.category, Category::Passkey);
        assert!(item.password.is_empty());
        let cred = &item.passkeys[0];
        assert_eq!(cred.private_key, "PKCS8");
        assert_eq!(cred.rp_id, "github.com");
        assert_eq!(cred.user_name, "octocat");
        assert_eq!(cred.sign_count, 4);
        assert_eq!(cred.created_at, 5);
    }
}
