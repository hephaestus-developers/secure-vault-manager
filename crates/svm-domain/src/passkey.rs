//! # passkey
//!
//! Một passkey (WebAuthn credential) gắn với một mục `Login`. Passkey là một phương
//! thức đăng nhập ngang hàng với mật khẩu và mã 2FA của cùng tài khoản.

use crate::json::JsonValue;

/// Một credential WebAuthn do kho này giữ khóa riêng tư.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PasskeyCredential {
    /// Credential ID (Base64URL).
    pub credential_id: String,
    /// Relying Party ID. Passkey luôn khớp theo RP ID, không theo trang web của mục.
    pub rp_id: String,
    /// User Handle (Base64URL) do trang cấp.
    pub user_handle: String,
    /// `user.name` trang đã đăng ký; có thể khác tên người dùng của mục.
    pub user_name: String,
    /// `user.displayName`, ví dụ "Ada Lovelace"; rỗng nếu trang không gửi.
    pub user_display_name: String,
    /// Thuật toán COSE (`-7` = ES256).
    pub algorithm: i32,
    /// Khóa riêng tư PKCS#8 (Base64). Bí mật: không bao giờ hiển thị hay sao chép.
    pub private_key: String,
    /// Bộ đếm chữ ký. Passkey có thể sao lưu giữ `0`; passkey cũ đã đếm thì tăng tiếp.
    pub sign_count: u32,
    /// Cờ WebAuthn BE/BS; cố định suốt đời credential.
    pub backup_eligible: bool,
    /// Thời điểm tạo (Unix ms).
    pub created_at: i64,
    /// Lần đăng nhập gần nhất (Unix ms, `0` = chưa dùng).
    pub last_used_at: i64,
}

impl PasskeyCredential {
    /// JSON của credential. `with_secret = false` bỏ khóa riêng tư (danh sách, extension).
    pub fn to_json(&self, with_secret: bool) -> JsonValue {
        let mut obj = JsonValue::new_object();
        obj.insert(
            "credentialId",
            JsonValue::String(self.credential_id.clone()),
        );
        obj.insert("rpId", JsonValue::String(self.rp_id.clone()));
        obj.insert("userHandle", JsonValue::String(self.user_handle.clone()));
        obj.insert("userName", JsonValue::String(self.user_name.clone()));
        if !self.user_display_name.is_empty() {
            obj.insert(
                "userDisplayName",
                JsonValue::String(self.user_display_name.clone()),
            );
        }
        obj.insert("algorithm", JsonValue::Number(self.algorithm as f64));
        if with_secret {
            obj.insert("privateKey", JsonValue::String(self.private_key.clone()));
        }
        obj.insert("signCount", JsonValue::Number(self.sign_count as f64));
        obj.insert("backupEligible", JsonValue::Bool(self.backup_eligible));
        obj.insert("createdAt", JsonValue::Number(self.created_at as f64));
        if self.last_used_at > 0 {
            obj.insert("lastUsedAt", JsonValue::Number(self.last_used_at as f64));
        }
        obj
    }

    /// Đọc credential từ JSON; bỏ qua mục không có Credential ID.
    pub fn from_json(val: &JsonValue) -> Option<Self> {
        let credential_id = val.get_string("credentialId")?;
        if credential_id.trim().is_empty() {
            return None;
        }
        Some(Self {
            credential_id,
            rp_id: val.get_string("rpId").unwrap_or_default(),
            user_handle: val.get_string("userHandle").unwrap_or_default(),
            user_name: val.get_string("userName").unwrap_or_default(),
            user_display_name: val.get_string("userDisplayName").unwrap_or_default(),
            algorithm: val.get_i64_or("algorithm", -7) as i32,
            private_key: val.get_string("privateKey").unwrap_or_default(),
            sign_count: val.get_i64_or("signCount", 0).max(0) as u32,
            backup_eligible: val.get_bool_or("backupEligible", false),
            created_at: val.get_i64_or("createdAt", 0),
            last_used_at: val.get_i64_or("lastUsedAt", 0).max(0),
        })
    }

    /// Credential từ các trường phẳng của bản ghi cũ (loại mục `passkey`, trước v4),
    /// với khóa riêng tư lấy từ `password`. `None` nếu bản ghi không có passkey.
    pub fn from_legacy_json(val: &JsonValue, private_key: &str, created_at: i64) -> Option<Self> {
        let credential_id = val.get_string("passkeyCredentialId").unwrap_or_default();
        if credential_id.trim().is_empty() {
            return None;
        }
        Some(Self {
            credential_id,
            rp_id: val.get_string("passkeyRpId").unwrap_or_default(),
            user_handle: val.get_string("passkeyUserHandle").unwrap_or_default(),
            user_name: val.get_string("username").unwrap_or_default(),
            user_display_name: val.get_string("passkeyUserDisplayName").unwrap_or_default(),
            algorithm: match val.get_i64_or("passkeyAlgorithm", 0) {
                0 => -7,
                other => other as i32,
            },
            private_key: private_key.to_string(),
            sign_count: val.get_i64_or("passkeySignCount", 0).max(0) as u32,
            backup_eligible: val.get_bool_or("passkeyBackupEligible", false),
            created_at,
            last_used_at: val.get_i64_or("passkeyLastUsedAt", 0).max(0),
        })
    }
}

/// Tên hiển thị trong ghi chú bản cũ tự sinh khi tạo passkey
/// (`"Passkey for <tên> on <origin>"`); `None` nếu ghi chú không đúng mẫu đó.
pub fn generated_passkey_note(notes: &str) -> Option<String> {
    let rest = notes.trim().strip_prefix("Passkey for ")?;
    let (name, origin) = rest.rsplit_once(" on ")?;
    if origin.contains(char::is_whitespace) || !origin.contains("://") {
        return None;
    }
    Some(name.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credentials_round_trip_and_hide_the_key_on_request() {
        let cred = PasskeyCredential {
            credential_id: "cid".into(),
            rp_id: "github.com".into(),
            user_handle: "uh".into(),
            user_name: "octocat".into(),
            user_display_name: "The Octocat".into(),
            algorithm: -7,
            private_key: "secret".into(),
            sign_count: 3,
            backup_eligible: true,
            created_at: 10,
            last_used_at: 20,
        };
        assert_eq!(
            PasskeyCredential::from_json(&cred.to_json(true)).as_ref(),
            Some(&cred)
        );
        let public = cred.to_json(false);
        assert!(public.get("privateKey").is_none());
        assert!(PasskeyCredential::from_json(&JsonValue::new_object()).is_none());
    }

    #[test]
    fn recognises_only_the_generated_note() {
        assert_eq!(
            generated_passkey_note("Passkey for Ada Lovelace on https://github.com").as_deref(),
            Some("Ada Lovelace")
        );
        assert_eq!(generated_passkey_note("My recovery codes"), None);
        assert_eq!(
            generated_passkey_note("Passkey for Ada on https://github.com\nmore"),
            None
        );
    }
}
