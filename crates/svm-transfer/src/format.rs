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

/// Các định dạng tệp được hỗ trợ trong tính năng Nhập và Xuất dữ liệu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferFormat {
    /// Định dạng native nhị phân mã hóa của SVM (.svm).
    Svm = 1,
    /// Tệp xuất định dạng JSON của Bitwarden.
    BitwardenJson = 2,
    /// Container sao lưu 1PUX của 1Password.
    OnePux = 3,
    /// Tệp xuất XML của KeePass 2.x.
    KeePassXml = 4,
    /// Tệp bảng tính CSV chuẩn của các trình duyệt web.
    Csv = 5,
}

impl TransferFormat {
    /// Ánh xạ mã định dạng số (tham số `format` của API lõi) sang `TransferFormat`.
    pub fn from_code(code: i32) -> Self {
        match code {
            1 => Self::Svm,
            2 => Self::BitwardenJson,
            3 => Self::OnePux,
            4 => Self::KeePassXml,
            _ => Self::Csv,
        }
    }
}
