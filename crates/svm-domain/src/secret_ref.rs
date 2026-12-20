//! Tham chiếu tới một trường trong kho: `svm://<kho>/<mục>/<trường>`.
//!
//! Mỗi phần là tên hoặc ID, viết bằng percent-encoding khi có ký tự đặc biệt.
//! `svm://<kho>/<mục>/<trường>?attribute=totp` trả mã 2FA hiện tại thay cho khóa bí mật.

use crate::VaultItem;

/// Tiền tố của mọi tham chiếu.
pub const SECRET_REF_SCHEME: &str = "svm://";

/// Một tham chiếu đã phân tích, các phần đã giải mã.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretRef {
    /// Tên hoặc ID của kho.
    pub vault: String,
    /// Tên hoặc ID của mục.
    pub item: String,
    /// Tên trường chuẩn (xem [`item_field`]) hoặc nhãn trường tùy biến.
    pub field: String,
    /// Trả mã TOTP hiện tại của trường.
    pub totp: bool,
}

impl SecretRef {
    /// Phân tích `text`; lỗi là câu tiếng Anh nói rõ phần sai.
    pub fn parse(text: &str) -> Result<Self, String> {
        let error = |why: &str| format!("Invalid secret reference \"{text}\": {why}");
        let rest = text
            .trim()
            .strip_prefix(SECRET_REF_SCHEME)
            .ok_or_else(|| error("it must start with svm://"))?;
        let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
        let totp = match query {
            "" => false,
            "attribute=totp" => true,
            _ => return Err(error("the only option is ?attribute=totp")),
        };
        let parts: Vec<String> = path
            .split('/')
            .map(percent_decode)
            .collect::<Option<_>>()
            .ok_or_else(|| error("bad percent-encoding"))?;
        match <[String; 3]>::try_from(parts) {
            Ok([vault, item, field])
                if ![&vault, &item, &field].iter().any(|p| p.trim().is_empty()) =>
            {
                Ok(Self {
                    vault,
                    item,
                    field,
                    totp,
                })
            }
            _ => Err(error("expected svm://VAULT/ITEM/FIELD")),
        }
    }
}

impl std::fmt::Display for SecretRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{SECRET_REF_SCHEME}{}/{}/{}{}",
            percent_encode(&self.vault),
            percent_encode(&self.item),
            percent_encode(&self.field),
            if self.totp { "?attribute=totp" } else { "" }
        )
    }
}

/// Giữ nguyên chữ, số, dấu cách (dễ đọc, phải đặt trong ngoặc kép ở shell) và ký tự
/// ngoài ASCII; mã hóa những ký tự có nghĩa trong tham chiếu, mẫu `{{ }}` và shell.
fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_alphanumeric() || " -_.@+:,()".contains(c) {
            out.push(c);
        } else {
            for byte in c.to_string().bytes() {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    out
}

fn percent_decode(text: &str) -> Option<String> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let digits = [bytes.next()?, bytes.next()?];
            let digit = |b: u8| char::from(b).to_digit(16);
            out.push((digit(digits[0])? * 16 + digit(digits[1])?) as u8);
        } else {
            out.push(byte);
        }
    }
    String::from_utf8(out).ok()
}

type Getter = fn(&VaultItem) -> String;

/// Tên trường chuẩn trong tham chiếu. Tên đã phát hành không được đổi nghĩa.
const FIELDS: &[(&str, Getter)] = &[
    ("title", |i| i.title.clone()),
    ("username", |i| i.username.clone()),
    ("password", |i| i.password.clone()),
    ("url", |i| i.website_url.clone()),
    ("notes", |i| i.notes.clone()),
    ("totp", |i| i.totp_secret.clone()),
    ("private-key", |i| i.ssh_private_key.clone()),
    ("public-key", |i| i.ssh_public_key.clone()),
    ("fingerprint", |i| i.ssh_fingerprint.clone()),
    ("type", |i| i.db_type.clone()),
    ("host", |i| i.db_host.clone()),
    ("port", |i| match i.db_port {
        0 => String::new(),
        port => port.to_string(),
    }),
    ("database", |i| i.db_name.clone()),
    ("card-number", |i| i.card_number.clone()),
    ("card-expiry", |i| i.card_expiry.clone()),
    ("card-cvv", |i| i.card_cvv.clone()),
    ("card-pin", |i| i.card_details.pin.clone()),
    ("console-url", |i| i.server_details.console_url.clone()),
    ("console-username", |i| {
        i.server_details.console_username.clone()
    }),
    ("console-password", |i| {
        i.server_details.console_password.clone()
    }),
    ("ssid", |i| i.wifi_ssid.clone()),
    ("base-station-password", |i| {
        i.wifi_details.base_station_password.clone()
    }),
    ("storage-password", |i| {
        i.wifi_details.attached_storage_password.clone()
    }),
    ("account-number", |i| {
        i.bank_account_details.account_number.clone()
    }),
    ("iban", |i| i.bank_account_details.iban.clone()),
    ("swift", |i| i.bank_account_details.swift.clone()),
    ("account-pin", |i| i.bank_account_details.pin.clone()),
    ("recovery-phrase", |i| {
        i.crypto_wallet_details.recovery_phrase.clone()
    }),
    ("wallet-passphrase", |i| {
        i.crypto_wallet_details.passphrase.clone()
    }),
    ("wallet-pin", |i| i.crypto_wallet_details.pin.clone()),
    ("wallet-address", |i| {
        i.crypto_wallet_details.address.clone()
    }),
    ("wallet-private-key", |i| {
        i.crypto_wallet_details.private_key.clone()
    }),
];

/// Giá trị của trường `name`: tên chuẩn trước, rồi nhãn hoặc ID trường tùy biến, không
/// phân biệt hoa thường. Lỗi khi không có, để trống, hoặc nhiều trường cùng nhãn.
pub fn item_field(item: &VaultItem, name: &str) -> Result<String, String> {
    let title = &item.title;
    let wanted = name.trim().to_lowercase();
    let standard = FIELDS
        .iter()
        .find(|(field, _)| *field == wanted)
        .map(|(_, get)| get(item))
        .filter(|value| !value.is_empty());
    if let Some(value) = standard {
        return Ok(value);
    }
    let mut custom = item
        .custom_fields
        .iter()
        .filter(|f| f.id == name || f.label.trim().to_lowercase() == wanted);
    match (custom.next(), custom.next()) {
        (Some(_), Some(_)) => Err(format!(
            "\"{title}\" has more than one field named \"{name}\""
        )),
        (Some(field), None) if !field.value.is_empty() => Ok(field.value.clone()),
        _ => Err(format!("\"{title}\" has no value in \"{name}\"")),
    }
}

/// Tên các trường có giá trị của một mục, dùng được trong tham chiếu.
pub fn item_field_names(item: &VaultItem) -> Vec<String> {
    FIELDS
        .iter()
        .filter(|(_, get)| !get(item).is_empty())
        .map(|(name, _)| (*name).to_string())
        .chain(
            item.custom_fields
                .iter()
                .filter(|f| !f.value.is_empty())
                .map(|f| f.label.clone()),
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CustomField;

    #[test]
    fn references_round_trip() {
        for text in [
            "svm://Work/Postgres Prod/password",
            "svm://personal/a%2Fb%3F%25/Mã số",
            "svm://Work/GitHub/totp?attribute=totp",
        ] {
            let parsed = SecretRef::parse(text).unwrap();
            assert_eq!(parsed.to_string(), text);
        }
        let odd = SecretRef {
            vault: "a/b".into(),
            item: "{{x}} $HOME `\"'%".into(),
            field: "é?&".into(),
            totp: false,
        };
        assert_eq!(SecretRef::parse(&odd.to_string()), Ok(odd));
    }

    #[test]
    fn bad_references_are_refused() {
        for text in [
            "Work/Item/password",
            "svm://Work/Item",
            "svm://Work//password",
            "svm://Work/Item/a/b",
            "svm://Work/Item/%zz",
            "svm://Work/Item/%f",
            "svm://Work/Item/x?attribute=other",
        ] {
            assert!(SecretRef::parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn fields_are_found_by_name_then_label() {
        let field = |label: &str, value: &str| CustomField {
            id: format!("cf-{label}-{value}"),
            label: label.into(),
            value: value.into(),
            kind: crate::FieldKind::Concealed,
            is_list: false,
            group: String::new(),
        };
        let mut item = VaultItem {
            password: "pw".into(),
            custom_fields: vec![field("API Key", "k1"), field("Password", "other")],
            ..Default::default()
        };
        assert_eq!(item_field(&item, "PASSWORD").unwrap(), "pw");
        assert_eq!(item_field(&item, "api key").unwrap(), "k1");
        assert!(item_field(&item, "username").is_err());
        assert!(item_field(&item, "port").is_err());
        item.custom_fields.push(field("api key", "k2"));
        assert!(item_field(&item, "API Key").is_err());
        assert_eq!(item_field(&item, "cf-api key-k2").unwrap(), "k2");
        // A custom field can stand in for an empty standard one.
        item.password.clear();
        assert_eq!(item_field(&item, "password").unwrap(), "other");
    }
}
