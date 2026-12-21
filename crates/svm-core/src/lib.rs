//! # svm-core
//!
//! Lõi ứng dụng của **Secure Vault Manager (SVM)**: [`FfiContext`] gom vault, SSH agent,
//! browser bridge và cài đặt thành một API Rust mà giao diện desktop (`svm-desktop`) gọi trực tiếp.
//! `SvmContext` an toàn để chia sẻ giữa các luồng (`Send + Sync`).

mod approvals;
pub mod bridge;
mod browser_requests;
mod cli_requests;
pub mod context;
mod favicon;
mod sync;

pub use bridge::*;
pub use context::{SvmContext, SvmEventCallback};
pub use favicon::{CachedFavicon, FaviconRequest};
pub use svm_system::authenticate_os_user;
/// Nhận diện tệp sao lưu SVM (mật khẩu hoặc niêm phong hậu lượng tử) theo magic bytes.
pub use svm_transfer::{is_sealed_backup, is_svm_backup};
