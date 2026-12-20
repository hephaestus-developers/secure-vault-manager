//! Tìm mục theo tên, phân giải tham chiếu `svm://` và mục `Environment`.

use svm_domain::{
    item_field, Category, EnvVar, FieldKind, SecretRef, VaultItem, SECRET_REF_SCHEME,
};

use crate::service::VaultService;

/// Một biến môi trường đã có giá trị thật.
#[derive(Clone, PartialEq, Eq)]
pub struct ResolvedVar {
    pub name: String,
    pub value: String,
    /// Giá trị là bí mật: phải che khi in ra.
    pub secret: bool,
}

/// Lời gọi ý kèm theo khi nhiều mục trùng tên.
fn pick_one<'a, T>(
    kind: &str,
    name: &str,
    matches: &[&'a T],
    id: impl Fn(&T) -> &str,
) -> Result<&'a T, String> {
    match matches {
        [one] => Ok(one),
        [] => Err(format!("{kind} not found: {name}")),
        many => {
            let ids: Vec<&str> = many.iter().map(|m| id(m)).collect();
            Err(format!(
                "More than one {} is named \"{name}\"; use its ID: {}",
                kind.to_lowercase(),
                ids.join(", ")
            ))
        }
    }
}

impl VaultService {
    /// ID của kho có ID hoặc tên `key`, không phân biệt hoa thường.
    pub fn find_vault_id(&self, key: &str) -> Result<String, String> {
        if let Some(vault) = self.vaults.iter().find(|v| v.id == key) {
            return Ok(vault.id.clone());
        }
        let wanted = key.trim().to_lowercase();
        let matches: Vec<_> = self
            .vaults
            .iter()
            .filter(|v| v.name.trim().to_lowercase() == wanted)
            .collect();
        pick_one("Vault", key, &matches, |v| &v.id).map(|v| v.id.clone())
    }

    /// Mục chưa xóa có ID hoặc tên `key`, trong kho `vault_id` và loại `category` nếu có.
    pub fn find_item(
        &self,
        key: &str,
        vault_id: Option<&str>,
        category: Option<Category>,
    ) -> Result<&VaultItem, String> {
        if !self.unlocked {
            return Err("Vault is currently locked".to_string());
        }
        let candidates = || {
            self.items.iter().filter(|it| {
                !it.trashed
                    && vault_id.is_none_or(|v| it.vault_id == v)
                    && category.is_none_or(|c| it.category == c)
            })
        };
        if let Some(item) = candidates().find(|it| it.id == key) {
            return Ok(item);
        }
        let wanted = key.trim().to_lowercase();
        let matches: Vec<_> = candidates()
            .filter(|it| it.title.trim().to_lowercase() == wanted)
            .collect();
        let kind = match category {
            Some(Category::Environment) => "Environment",
            _ => "Item",
        };
        pick_one(kind, key, &matches, |it| &it.id)
    }

    /// Giá trị mà `reference` trỏ tới.
    pub fn resolve_ref(&self, reference: &SecretRef) -> Result<String, String> {
        self.resolve(reference, false)
    }

    fn resolve(&self, reference: &SecretRef, from_env: bool) -> Result<String, String> {
        let vault_id = self.find_vault_id(&reference.vault)?;
        let item = self.find_item(&reference.item, Some(&vault_id), None)?;
        if from_env && item.category == Category::Environment {
            return Err(format!(
                "{reference}: an environment cannot refer to another environment"
            ));
        }
        let value = item_field(item, &reference.field)?;
        if reference.totp {
            let secret = svm_totp_secret(&value);
            return match svm_totp::generate_totp(&secret, 0) {
                (code, _) if !code.is_empty() => Ok(code),
                _ => Err(format!("{reference}: not a valid 2FA secret")),
            };
        }
        if item.category == Category::Environment && value.starts_with(SECRET_REF_SCHEME) {
            return self.resolve(&SecretRef::parse(&value)?, true);
        }
        Ok(value)
    }

    /// Mục `Environment` có ID hoặc tên `key`; `KHO/TÊN` chọn kho khi trùng tên.
    pub fn find_environment(&self, key: &str) -> Result<&VaultItem, String> {
        let environment = Some(Category::Environment);
        let direct = self.find_item(key, None, environment);
        if direct.is_ok() {
            return direct;
        }
        if let Some((vault, name)) = key.split_once('/') {
            if let Ok(vault_id) = self.find_vault_id(vault) {
                return self.find_item(name, Some(&vault_id), environment);
            }
        }
        direct
    }

    /// Các biến của `environment` với giá trị thật. Một tham chiếu hỏng thì cả lượt
    /// thất bại: không chạy lệnh với bộ biến thiếu.
    pub fn resolve_environment(&self, environment: &VaultItem) -> Result<Vec<ResolvedVar>, String> {
        if let Some(error) = environment.env_error() {
            return Err(error);
        }
        environment
            .env_vars()
            .into_iter()
            .zip(&environment.custom_fields)
            .map(|(EnvVar { name, value }, field)| {
                if value.starts_with(SECRET_REF_SCHEME) {
                    let value = SecretRef::parse(&value)
                        .and_then(|reference| self.resolve(&reference, true))
                        .map_err(|e| format!("{name}: {e}"))?;
                    return Ok(ResolvedVar {
                        name,
                        value,
                        secret: true,
                    });
                }
                Ok(ResolvedVar {
                    name,
                    value,
                    secret: field.kind == FieldKind::Concealed,
                })
            })
            .collect()
    }
}

/// Trường TOTP có thể chứa cả địa chỉ `otpauth://`.
fn svm_totp_secret(value: &str) -> String {
    svm_totp::parse_otpauth_uri(value).map_or_else(|_| value.to_string(), |uri| uri.secret)
}

/// Replaces secret values with a placeholder for output that must not show
/// them.
pub fn mask_item_secrets(item: &mut VaultItem) {
    const MASK: &str = "********";
    let mask = |value: &mut String| {
        if !value.is_empty() {
            svm_crypto::zeroize_string(value);
            value.push_str(MASK);
        }
    };
    mask(&mut item.password);
    mask(&mut item.totp_secret);
    mask(&mut item.ssh_private_key);
    mask(&mut item.card_number);
    mask(&mut item.card_cvv);
    mask(&mut item.card_details.pin);
    mask(&mut item.bank_account_details.account_number);
    mask(&mut item.bank_account_details.iban);
    mask(&mut item.bank_account_details.pin);
    mask(&mut item.crypto_wallet_details.recovery_phrase);
    mask(&mut item.crypto_wallet_details.passphrase);
    mask(&mut item.crypto_wallet_details.pin);
    mask(&mut item.crypto_wallet_details.private_key);
    mask(&mut item.server_details.console_password);
    mask(&mut item.wifi_details.base_station_password);
    mask(&mut item.wifi_details.attached_storage_password);
    // Not a secret, but up to 87,000 characters of no use in a terminal.
    mask(&mut item.custom_icon);
    for field in &mut item.custom_fields {
        if field.kind == FieldKind::Concealed {
            mask(&mut field.value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use svm_storage::VaultStorage;

    fn item(title: &str, category: Category, password: &str) -> VaultItem {
        VaultItem {
            title: title.into(),
            category,
            password: password.into(),
            ..Default::default()
        }
    }

    #[test]
    fn references_and_environments_resolve() {
        let dir = std::env::temp_dir().join(format!("svm_ref_{}", svm_crypto::generate_uuid_v4()));
        let mut svc = VaultService::with_storage(VaultStorage::new(dir.to_str().unwrap()));
        svc.create_vault("Personal", "pw").unwrap();
        let vault = svc.vaults()[0].name.clone();
        let mut login = item("Postgres", Category::Login, "s3cret");
        login.totp_secret = "JBSWY3DPEHPK3PXP".into();
        login.vault_id = svc.default_vault_id();
        let id = svc.upsert_item(login.clone()).unwrap();
        let get = |svc: &VaultService, text: &str| {
            SecretRef::parse(text).and_then(|r| svc.resolve_ref(&r))
        };
        let by_name = format!("svm://{}/POSTGRES/password", vault.to_lowercase());
        assert_eq!(get(&svc, &by_name).unwrap(), "s3cret");
        assert_eq!(
            get(&svc, &format!("svm://{vault}/{id}/password")).unwrap(),
            "s3cret"
        );
        let code = get(&svc, &format!("svm://{vault}/{id}/totp?attribute=totp")).unwrap();
        assert!(code.len() == 6 && code.chars().all(|c| c.is_ascii_digit()));

        let mut env = item("Staging", Category::Environment, "");
        env.vault_id = svc.default_vault_id();
        env.set_env_var("1".into(), "DB_PASSWORD", &by_name, None);
        env.set_env_var("2".into(), "PORT", "80", None);
        env.set_env_var("3".into(), "TOKEN", "t0ken", None);
        env.ai_access = true;
        let env_id = svc.upsert_item(env.clone()).unwrap();
        let saved = svc.find_environment("staging").unwrap();
        assert!(saved.ai_access);
        let vars = svc.resolve_environment(saved).unwrap();
        let shown: Vec<_> = vars
            .iter()
            .map(|v| (v.name.as_str(), v.value.as_str(), v.secret))
            .collect();
        assert_eq!(
            shown,
            [
                ("DB_PASSWORD", "s3cret", true),
                ("PORT", "80", false),
                ("TOKEN", "t0ken", true)
            ]
        );
        // Through the environment, one level deep; not from one environment to another.
        let via = format!("svm://{vault}/Staging/DB_PASSWORD");
        assert_eq!(get(&svc, &via).unwrap(), "s3cret");
        let mut other = item("Other", Category::Environment, "");
        other.set_env_var("1".into(), "X", &via, None);
        assert!(svc.resolve_environment(&other).is_err());

        // Names that match twice are refused, with the IDs to choose from.
        let twin = svc.upsert_item(login).unwrap();
        let error = get(&svc, &by_name).unwrap_err();
        assert!(error.contains(&id) && error.contains(&twin), "{error}");
        assert!(svc
            .resolve_environment(svc.find_environment(&env_id).unwrap())
            .is_err());
        svc.trash_item(&twin).unwrap();
        assert_eq!(get(&svc, &by_name).unwrap(), "s3cret");
        // Only valid, unique variable names are saved.
        env.custom_fields[0].label = "NOT VALID".into();
        assert!(svc.upsert_item(env).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn approval_of_ssh_signing_cannot_be_turned_off_from_outside() {
        let dir = std::env::temp_dir().join(format!("svm_ask_{}", svm_crypto::generate_uuid_v4()));
        let open = || VaultService::with_storage(VaultStorage::new(dir.to_str().unwrap()));
        let mut svc = open();
        svc.create_vault("Personal", "pw").unwrap();
        svc.upsert_item(VaultItem::default()).unwrap();
        svc.lock();
        // Another program edits the plain settings file.
        svc.storage()
            .save_settings(r#"{"ssh_prompt_approval":false}"#)
            .unwrap();
        let mut svc = open();
        svc.unlock_with_credentials("", "pw").unwrap();
        assert!(svc.ssh_prompt_approval());
        // The user's own choice is kept in the vault.
        svc.set_ssh_prompt_approval(false).unwrap();
        drop(svc);
        let mut svc = open();
        svc.unlock_with_credentials("", "pw").unwrap();
        assert!(!svc.ssh_prompt_approval());
        drop(svc);
        let _ = std::fs::remove_dir_all(dir);
    }
}
