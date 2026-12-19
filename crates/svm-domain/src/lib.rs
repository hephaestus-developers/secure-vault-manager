//! # svm-domain
//!
//! Crate định nghĩa các thực thể miền (Domain Entities), Value Objects,
//! Enums, bộ xử lý JSON và mã lỗi chuẩn cho toàn bộ hệ sinh thái **Secure Vault Manager (SVM)**.
//!
//! Crate này hoàn toàn độc lập với các tác vụ I/O đĩa hoặc mạng, bảo đảm
//! tính thuần khiết của mô hình miền nghiệp vụ.

#[macro_use]
mod text_record;

pub mod card;
pub mod category;
pub mod custom_field;
pub mod error;
pub mod field_list;
pub mod identity;
pub mod item;
pub mod json;
pub mod passkey;
pub mod suggestion;
pub mod trash;
pub mod website;

pub use card::{detect_card_type, CardDetails, CARD_TYPES};
pub use category::Category;
pub use custom_field::{CustomField, FieldKind};
pub use error::DomainError;
pub use field_list::{parse_field_list, ListEntry};
pub use identity::IdentityDetails;
pub use item::{ItemRevision, VaultItem, VaultProfile};
pub use json::JsonValue;
pub use passkey::{generated_passkey_note, PasskeyCredential};
pub use suggestion::{
    field_suggestions, FieldSuggestion, FIELD_SUGGESTIONS, GROUP_ADDITIONAL, GROUP_INTERNET,
};
pub use trash::TrashItem;
pub use website::{AutofillMode, Website};
