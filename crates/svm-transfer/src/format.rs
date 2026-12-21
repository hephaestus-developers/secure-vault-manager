//! Định nghĩa các định dạng tệp nhập/xuất (`TransferFormat`) và hằng số container sao lưu.

/// Magic bytes nhận diện tệp sao lưu mã hóa `.svm` / `.svmb`.
pub const BACKUP_MAGIC: &[u8; 4] = b"SVMB";
/// Magic bytes của tệp sao lưu v2 (kèm số vòng KDF u32 little-endian ngay sau magic).
pub const BACKUP_MAGIC_V2: &[u8; 4] = b"SVB2";
/// Dữ liệu xác thực bổ sung (AAD) cho tệp sao lưu mã hóa.
pub const AAD_BACKUP: &[u8] = b"svm-encrypted-backup-v1";
/// Magic bytes tệp sao lưu v3: `SVB3 ‖ aead_id ‖ tham số KDF (13B) ‖ salt ‖ nonce ‖ ciphertext`.
pub const BACKUP_MAGIC_V3: &[u8; 4] = b"SVB3";
/// Tiền tố AAD của sao lưu v3; theo sau là toàn bộ header (magic → tham số KDF).
pub const AAD_BACKUP_V3: &[u8] = b"svm-encrypted-backup-v3";
/// Kích thước header sao lưu v3 (magic, aead_id, tham số KDF, salt, nonce).
pub const BACKUP_V3_HEADER_LEN: usize = 4 + 1 + svm_crypto::KDF_PARAMS_LEN + 16 + 12;
/// Magic bytes tệp sao lưu niêm phong cho người nhận bằng KEM lai X25519 + ML-KEM-768:
/// `SVH1 ‖ kem_id ‖ aead_id ‖ dấu vân tay khóa người nhận (16B) ‖ ct_kem ‖ nonce ‖ ciphertext`.
pub const SEALED_MAGIC: &[u8; 4] = b"SVH1";
/// Tiền tố AAD của sao lưu niêm phong; theo sau là toàn bộ header trước bản mã KEM.
pub const AAD_SEALED: &[u8] = b"svm-sealed-backup-v1";
/// Kích thước header sao lưu niêm phong trước bản mã KEM.
pub const SEALED_HEADER_LEN: usize = 4 + 1 + 1 + svm_crypto::HYBRID_FINGERPRINT_LEN;

/// Tệp có phải bản sao lưu mã hóa của SVM (mọi phiên bản, kể cả niêm phong) hay không.
pub fn is_svm_backup(bytes: &[u8]) -> bool {
    bytes.len() >= 4
        && [BACKUP_MAGIC, BACKUP_MAGIC_V2, BACKUP_MAGIC_V3, SEALED_MAGIC]
            .iter()
            .any(|m| &bytes[0..4] == *m)
}

/// Tệp có phải bản sao lưu niêm phong cho khóa công khai hậu lượng tử hay không.
pub fn is_sealed_backup(bytes: &[u8]) -> bool {
    bytes.len() >= 4 && &bytes[0..4] == SEALED_MAGIC
}

/// Định dạng nhập/xuất: chỉ các tệp của chính Secure Vault Manager.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferFormat {
    /// Bản sao lưu mã hóa `.svm` (bằng mật khẩu, hoặc niêm phong cho người nhận).
    Svm = 1,
    /// JSON không mã hóa: cùng nội dung với bản sao lưu `.svm`, kèm `"encrypted": false`.
    Json = 2,
}

impl TransferFormat {
    /// Ánh xạ mã định dạng số (tham số `format` của API lõi); mã khác không được hỗ trợ.
    pub fn from_code(code: i32) -> Option<Self> {
        match code {
            1 => Some(Self::Svm),
            2 => Some(Self::Json),
            _ => None,
        }
    }
}

/// Phiên bản lược đồ dữ liệu của bản sao lưu JSON (`schemaVersion`). `2`: passkey nằm
/// trong mục `Login` (`passkeys`). `3`: thêm loại `bank_account`, `crypto_wallet`,
/// `environment`. `4`: phiên bản sửa của từng mục, `trash` và `tombstones`, để gộp hai kho
/// (xem `docs/16`). Bản nhập từ chối gói mới hơn nó hiểu, để không âm
/// thầm bỏ dữ liệu khi khôi phục bằng app cũ.
pub const BACKUP_SCHEMA_VERSION: i64 = 4;
