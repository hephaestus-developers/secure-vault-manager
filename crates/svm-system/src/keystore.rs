//! Tích hợp kho bí mật của hệ điều hành (OS Keystore / Secret Service / Keychain / Credential Manager).

use svm_domain::DomainError;

/// Nơi giữ khóa mở kho bằng sinh trắc học. Desktop dùng [`OsKeystore`]; trên Android ứng
/// dụng Kotlin tự cung cấp, vì Android Keystore chỉ gọi được từ phía đó.
pub trait SecretStore: std::fmt::Debug + Send + Sync {
    fn set(&self, account: &str, secret: &str) -> Result<(), DomainError>;
    /// `DomainError::NotFound` khi chưa có bí mật nào cho `account`.
    fn get(&self, account: &str) -> Result<String, DomainError>;
    /// Xóa bí mật; không có sẵn cũng là thành công.
    fn delete(&self, account: &str) -> Result<(), DomainError>;
}

/// Kho bí mật của hệ điều hành desktop.
#[derive(Debug, Clone, Copy, Default)]
pub struct OsKeystore;

#[cfg(not(target_os = "android"))]
mod os {
    use keyring::{Entry, Error as KeyringError};
    use svm_domain::DomainError;

    use super::{OsKeystore, SecretStore};

    const KEYSTORE_SERVICE: &str = "io.hephaestus.secure-vault-manager";

    fn entry(account: &str) -> Result<Entry, DomainError> {
        Entry::new(KEYSTORE_SERVICE, account)
            .map_err(|e| DomainError::Crypto(format!("OS Keystore init failed: {e}")))
    }

    impl SecretStore for OsKeystore {
        fn set(&self, account: &str, secret: &str) -> Result<(), DomainError> {
            entry(account)?.set_password(secret).map_err(|e| {
                DomainError::Crypto(format!("OS Keystore unavailable or write failed: {e}"))
            })
        }

        fn get(&self, account: &str) -> Result<String, DomainError> {
            entry(account)?.get_password().map_err(|e| match e {
                KeyringError::NoEntry => {
                    DomainError::NotFound("Biometric key not found in OS Keystore".to_string())
                }
                other => DomainError::Crypto(format!("OS Keystore read failed: {other}")),
            })
        }

        fn delete(&self, account: &str) -> Result<(), DomainError> {
            match entry(account)?.delete_credential() {
                Ok(()) | Err(KeyringError::NoEntry) => Ok(()),
                Err(other) => Err(DomainError::Io(format!(
                    "OS Keystore delete failed: {other}"
                ))),
            }
        }
    }

    /// Kiểm tra xem OS Keystore (Secret Service trên Linux, Keychain trên macOS,
    /// Credential Manager trên Windows) có sẵn sàng lưu trữ bí mật hay không.
    pub fn is_os_keystore_available() -> bool {
        let Ok(entry) = Entry::new(KEYSTORE_SERVICE, "__svm_probe__") else {
            return false;
        };
        matches!(entry.get_password(), Ok(_) | Err(KeyringError::NoEntry))
    }
}

#[cfg(target_os = "android")]
mod os {
    use svm_domain::DomainError;

    use super::{OsKeystore, SecretStore};

    fn unavailable<T>() -> Result<T, DomainError> {
        Err(DomainError::Crypto(
            "The app must provide its own secret store on Android".to_string(),
        ))
    }

    impl SecretStore for OsKeystore {
        fn set(&self, _: &str, _: &str) -> Result<(), DomainError> {
            unavailable()
        }

        fn get(&self, _: &str) -> Result<String, DomainError> {
            unavailable()
        }

        fn delete(&self, _: &str) -> Result<(), DomainError> {
            Ok(())
        }
    }

    pub fn is_os_keystore_available() -> bool {
        false
    }
}

pub use os::is_os_keystore_available;
