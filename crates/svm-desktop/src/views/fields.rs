//! Declarative description of the fields each item category shows, shared by
//! the read-only inspector and the editor (labels match the Qt inspector).

use svm_domain::{Category, VaultItem};

pub const ALL_CATEGORIES: [Category; 9] = [
    Category::Login,
    Category::Passkey,
    Category::Card,
    Category::Identity,
    Category::SecureNote,
    Category::SshKey,
    Category::Database,
    Category::Server,
    Category::Wifi,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    Username,
    Password,
    Website,
    TotpSecret,
    CardNumber,
    CardExpiry,
    CardCvv,
    DbType,
    DbHost,
    DbPort,
    DbName,
    WifiSsid,
    WifiSecurity,
    SshPublicKey,
    SshFingerprint,
    PasskeyRpId,
    PasskeyCredentialId,
    PasskeyAlgorithm,
    PasskeyUserHandle,
    PasskeySignCount,
}

#[derive(Clone, Copy)]
pub struct FieldSpec {
    pub field: Field,
    pub label: &'static str,
    pub placeholder: &'static str,
    /// Masked until revealed, and cleared from the clipboard after copying.
    pub concealed: bool,
    /// Rendered in a monospace face (keys, fingerprints, numbers).
    pub mono: bool,
    /// Written by the core (passkey metadata), never edited by hand.
    pub read_only: bool,
}

const fn spec(field: Field, label: &'static str, placeholder: &'static str) -> FieldSpec {
    FieldSpec {
        field,
        label,
        placeholder,
        concealed: false,
        mono: false,
        read_only: false,
    }
}

const fn secret(field: Field, label: &'static str, placeholder: &'static str) -> FieldSpec {
    FieldSpec {
        field,
        label,
        placeholder,
        concealed: true,
        mono: true,
        read_only: false,
    }
}

const fn mono(field: Field, label: &'static str, placeholder: &'static str) -> FieldSpec {
    FieldSpec {
        field,
        label,
        placeholder,
        concealed: false,
        mono: true,
        read_only: false,
    }
}

const fn meta(field: Field, label: &'static str) -> FieldSpec {
    FieldSpec {
        field,
        label,
        placeholder: "",
        concealed: false,
        mono: true,
        read_only: true,
    }
}

pub fn category_label(category: Category) -> &'static str {
    match category {
        Category::Login => "Logins",
        Category::Passkey => "Passkeys",
        Category::Card => "Credit Cards",
        Category::Identity => "Identities",
        Category::SecureNote => "Secure Notes",
        Category::SshKey => "SSH Keys",
        Category::Database => "Databases",
        Category::Server => "Servers",
        Category::Wifi => "Wi-Fi Networks",
    }
}

pub fn category_icon(category: Category) -> &'static str {
    match category {
        Category::Login => "category_login",
        Category::Passkey => "category_passkey",
        Category::Card => "category_card",
        Category::Identity => "category_identity",
        Category::SecureNote => "category_note",
        Category::SshKey => "category_ssh",
        Category::Database => "category_database",
        Category::Server => "category_server",
        Category::Wifi => "category_wifi",
    }
}

/// Index into the palette's six category tones.
pub fn category_tone(category: Category) -> usize {
    match category {
        Category::Login | Category::Server => 0,
        Category::Passkey | Category::Wifi => 1,
        Category::Card => 2,
        Category::Identity => 3,
        Category::SecureNote | Category::Database => 4,
        Category::SshKey => 5,
    }
}

/// Title of the primary details card.
pub fn section_title(category: Category) -> &'static str {
    match category {
        Category::Login => "Login Credentials",
        Category::Passkey => "Passkey Metadata",
        Category::Card => "Credit Card Details",
        Category::Identity => "Identity Profile",
        Category::SecureNote => "SECURE NOTE CONTENT",
        Category::SshKey => "SSH Key Credentials",
        Category::Database => "Database Connection Details",
        Category::Server => "Server Credentials",
        Category::Wifi => "Wi-Fi Network Credentials",
    }
}

pub fn fields(category: Category) -> Vec<FieldSpec> {
    use Field::*;
    match category {
        Category::Login => vec![
            spec(Username, "Username / Email", "user@example.com"),
            secret(Password, "Password", "Account password"),
            spec(Website, "Website / URL", "https://example.com/login"),
            secret(
                TotpSecret,
                "One-Time Code (2FA)",
                "otpauth://… or BASE32 secret",
            ),
        ],
        Category::Passkey => vec![
            spec(Username, "Username / User Handle", "octocat@github"),
            spec(Website, "Relying Party / Domain", "https://github.com"),
            meta(PasskeyRpId, "Relying Party (RP ID)"),
            meta(PasskeyCredentialId, "Credential ID"),
            meta(PasskeyAlgorithm, "Algorithm"),
            meta(PasskeyUserHandle, "User Handle"),
            meta(PasskeySignCount, "Sign Count"),
        ],
        Category::Card => vec![
            spec(Username, "Cardholder Name", "NAME ON CARD"),
            secret(CardNumber, "Card Number", "4111 2222 3333 4444"),
            mono(CardExpiry, "Expires (MM/YY)", "12/28"),
            secret(CardCvv, "Security Code (CVV)", "123"),
        ],
        Category::Identity => vec![
            spec(Username, "Full Name", "Full legal name"),
            secret(
                CardNumber,
                "ID / Passport Number",
                "National ID or Passport",
            ),
            spec(Website, "Contact Email / Phone", "contact@domain.com"),
        ],
        Category::SecureNote => vec![],
        Category::SshKey => vec![
            mono(
                SshFingerprint,
                "Key Fingerprint (SHA256)",
                "SHA256:abc123...",
            ),
            secret(Password, "Key Passphrase", "Optional passphrase"),
            mono(SshPublicKey, "Public Key", "ssh-ed25519 AAAAC3..."),
        ],
        Category::Database => vec![
            spec(DbType, "DATABASE ENGINE", "postgresql"),
            mono(DbHost, "Database Host", "localhost"),
            mono(DbPort, "Database Port", "5432"),
            mono(DbName, "Database Name", "app"),
            spec(Username, "Username / Email", "user@example.com"),
            secret(Password, "Password", "Account password"),
        ],
        Category::Server => vec![
            mono(
                Website,
                "Server Host / IP Address",
                "192.168.1.100 or server.domain.com",
            ),
            spec(Username, "Admin Username", "root / admin"),
            secret(Password, "Password / Root Secret", "root_password"),
        ],
        Category::Wifi => vec![
            spec(WifiSsid, "Network Name (SSID)", "MyHome_5GHz"),
            spec(WifiSecurity, "Security Type", "WPA2/WPA3"),
            secret(
                Password,
                "Wi-Fi Password / Key",
                "WPA2/WPA3 network password",
            ),
        ],
    }
}

pub fn get(item: &VaultItem, field: Field) -> String {
    use Field::*;
    match field {
        Username => item.username.clone(),
        Password => item.password.clone(),
        Website => item.website_url.clone(),
        TotpSecret => item.totp_secret.clone(),
        CardNumber => item.card_number.clone(),
        CardExpiry => item.card_expiry.clone(),
        CardCvv => item.card_cvv.clone(),
        DbType => item.db_type.clone(),
        DbHost => item.db_host.clone(),
        DbPort => {
            if item.db_port > 0 {
                item.db_port.to_string()
            } else {
                String::new()
            }
        }
        DbName => item.db_name.clone(),
        WifiSsid => item.wifi_ssid.clone(),
        WifiSecurity => item.wifi_security.clone(),
        SshPublicKey => item.ssh_public_key.clone(),
        SshFingerprint => item.ssh_fingerprint.clone(),
        PasskeyRpId => item.passkey_rp_id.clone(),
        PasskeyCredentialId => item.passkey_credential_id.clone(),
        PasskeyAlgorithm => format_passkey_algorithm(item.passkey_algorithm),
        PasskeyUserHandle => item.passkey_user_handle.clone(),
        PasskeySignCount => item.passkey_sign_count.to_string(),
    }
}

/// Writes an edited value back. Read-only metadata is ignored.
pub fn set(item: &mut VaultItem, field: Field, value: String) {
    use Field::*;
    match field {
        Username => item.username = value,
        Password => item.password = value,
        Website => item.website_url = value,
        TotpSecret => {
            item.has_totp = !value.trim().is_empty();
            item.totp_secret = value;
        }
        CardNumber => item.card_number = value,
        CardExpiry => item.card_expiry = value,
        CardCvv => item.card_cvv = value,
        DbType => item.db_type = value,
        DbHost => item.db_host = value,
        DbPort => item.db_port = value.trim().parse().unwrap_or(0),
        DbName => item.db_name = value,
        WifiSsid => item.wifi_ssid = value,
        WifiSecurity => item.wifi_security = value,
        SshPublicKey => item.ssh_public_key = value,
        SshFingerprint => item.ssh_fingerprint = value,
        PasskeyRpId | PasskeyCredentialId | PasskeyAlgorithm | PasskeyUserHandle
        | PasskeySignCount => {}
    }
}

/// One line under the title in the item list.
pub fn subtitle(item: &VaultItem) -> String {
    match item.category {
        Category::Card => {
            if item.card_expiry.is_empty() {
                item.username.clone()
            } else {
                format!("{} · {}", item.username, item.card_expiry)
            }
        }
        Category::Wifi => item.wifi_ssid.clone(),
        Category::SshKey => item.ssh_fingerprint.clone(),
        Category::Database => {
            if item.db_host.is_empty() {
                item.db_type.clone()
            } else {
                format!("{}@{}", item.db_type, item.db_host)
            }
        }
        Category::Passkey => {
            if item.passkey_rp_id.is_empty() {
                item.username.clone()
            } else {
                format!("{} · {}", item.username, item.passkey_rp_id)
            }
        }
        _ => {
            if item.username.is_empty() {
                item.website_url.clone()
            } else {
                item.username.clone()
            }
        }
    }
}

/// Human-readable COSE algorithm (same wording as the Qt inspector).
pub fn format_passkey_algorithm(cose: i32) -> String {
    match cose {
        -7 => "ES256 (ECDSA P-256 / SHA-256) • COSE -7".into(),
        -8 => "EdDSA (Ed25519 / Ed448) • COSE -8".into(),
        -35 => "ES384 (ECDSA P-384 / SHA-384) • COSE -35".into(),
        -36 => "ES512 (ECDSA P-521 / SHA-512) • COSE -36".into(),
        -37 => "PS256 (RSASSA-PSS / SHA-256) • COSE -37".into(),
        -257 => "RS256 (RSASSA-PKCS1-v1_5 / SHA-256) • COSE -257".into(),
        0 => String::new(),
        other => format!("COSE {other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_editable_field_round_trips() {
        for category in ALL_CATEGORIES {
            for spec in fields(category) {
                if spec.read_only {
                    continue;
                }
                let mut item = VaultItem::default();
                let value = if spec.field == Field::DbPort {
                    "6543"
                } else {
                    "value-1"
                };
                set(&mut item, spec.field, value.to_string());
                assert_eq!(
                    get(&item, spec.field),
                    value,
                    "{category:?}/{:?}",
                    spec.field
                );
            }
        }
    }

    #[test]
    fn totp_flag_follows_secret() {
        let mut item = VaultItem::default();
        set(&mut item, Field::TotpSecret, "JBSWY3DPEHPK3PXP".into());
        assert!(item.has_totp);
        set(&mut item, Field::TotpSecret, " ".into());
        assert!(!item.has_totp);
    }
}
