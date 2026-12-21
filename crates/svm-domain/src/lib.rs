//! # svm-domain
//!
//! Crate định nghĩa các thực thể miền (Domain Entities), Value Objects,
//! Enums, bộ xử lý JSON và mã lỗi chuẩn cho toàn bộ hệ sinh thái **Secure Vault Manager (SVM)**.
//!
//! Crate này hoàn toàn độc lập với các tác vụ I/O đĩa hoặc mạng, bảo đảm
//! tính thuần khiết của mô hình miền nghiệp vụ.

#[macro_use]
mod text_record;

pub mod bank_account;
pub mod card;
pub mod category;
pub mod crypto_wallet;
pub mod custom_field;
pub mod database;
pub mod environment;
pub mod error;
pub mod field_list;
pub mod identity;
pub mod item;
pub mod json;
pub mod passkey;
pub mod private_key;
pub mod secret_ref;
pub mod server;
pub mod suggestion;
pub mod sync;
pub mod trash;
pub mod website;
pub mod wifi;

pub use bank_account::{
    bank_account_type_name, is_valid_iban, is_valid_routing_number, is_valid_swift,
    BankAccountDetails, BANK_ACCOUNT_TYPES,
};
pub use card::{detect_card_type, CardDetails, CARD_TYPES};
pub use category::Category;
pub use crypto_wallet::{
    is_plausible_wallet_address, is_recovery_phrase_length, wallet_network_name, wallet_type_name,
    CryptoWalletDetails, WALLET_NETWORKS, WALLET_TYPES,
};
pub use custom_field::{CustomField, FieldKind};
pub use database::{database_type_id, database_type_name, DatabaseEngine, DATABASE_ENGINES};
pub use environment::{env_field_kind, format_dotenv, is_env_name, parse_dotenv, EnvVar};
pub use error::{DomainError, VAULT_TOO_NEW};
pub use field_list::{parse_field_list, ListEntry};
pub use identity::IdentityDetails;
pub use item::{
    is_custom_icon, ItemRevision, SshAgentMode, VaultItem, VaultProfile, MAX_CUSTOM_ICON_BYTES,
};
pub use json::JsonValue;
pub use passkey::{generated_passkey_note, PasskeyCredential};
pub use private_key::PrivateKeyPem;
pub use secret_ref::{item_field, item_field_names, SecretRef, SECRET_REF_SCHEME};
pub use server::ServerDetails;
pub use suggestion::{
    field_suggestions, FieldSuggestion, FIELD_SUGGESTIONS, GROUP_ADDITIONAL, GROUP_INTERNET,
};
pub use sync::{EditVersion, RecordKind, Tombstone, VersionOrder};
pub use trash::TrashItem;
pub use website::{AutofillMode, Website};
pub use wifi::{
    wifi_security_name, WifiDetails, WifiQrError, WIFI_NO_SECURITY, WIFI_SECURITY_TYPES,
};
