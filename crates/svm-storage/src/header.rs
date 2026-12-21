//! Cấu trúc Header nhị phân của tệp kho dữ liệu `vault.svm` và cơ chế bọc khóa kép (Master + Recovery DEK).

use svm_crypto::{
    chacha20_poly1305_encrypt, derive_key, normalize_recovery_key, random_bytes, zeroize_slice,
    KdfParams, AEAD_ID_CHACHA20_POLY1305, KDF_PARAMS_LEN,
};
use svm_domain::DomainError;

/// Magic bytes nhận diện tệp `vault.svm` (giữ nguyên qua mọi phiên bản).
pub const VAULT_MAGIC: &[u8; 4] = b"SVM1";
/// Phiên bản định dạng cũ (không lưu số vòng KDF, ngầm định PBKDF2 100.000 vòng).
pub const VAULT_VERSION_V1: u8 = 1;
/// Phiên bản định dạng cũ (PBKDF2, lưu số vòng KDF trong header).
pub const VAULT_VERSION_V2: u8 = 2;
/// Định dạng v3: ID thuật toán AEAD/KDF cho từng khe khóa, header được xác thực.
pub const VAULT_VERSION_V3: u8 = 3;
/// Định dạng v4: bố cục giống hệt v3, passkey nằm trong mục Login (xem `docs/13`).
pub const VAULT_VERSION_V4: u8 = 4;
/// Định dạng v5: bố cục giống hệt v3; con số tăng vì Payload có các loại mục mới (`bank_account`, `crypto_wallet`, `environment`), để bản app cũ từ chối mở thay vì
/// đọc chúng thành `Login` và làm mất dữ liệu nó không hiểu khi lưu.
pub const VAULT_VERSION_V5: u8 = 5;
/// Phiên bản định dạng hiện tại, bố cục giống hệt v3. Payload có thêm phiên bản sửa của
/// từng mục và dấu vết mục đã xóa (xem `docs/16`); bản app cũ sẽ bỏ mất chúng khi lưu.
pub const VAULT_VERSION: u8 = 6;
/// Kích thước Header v1 gồm cả Payload Nonce (169 bytes).
pub const HEADER_LEN_V1: usize = 4 + 1 + 16 + 12 + 48 + 16 + 12 + 48 + 12;
/// Kích thước Header v2: v1 cộng hai số vòng KDF u32 little-endian (177 bytes).
pub const HEADER_LEN_V2: usize = HEADER_LEN_V1 + 8;
/// Kích thước một khe khóa v3: tham số KDF + Salt + Nonce + DEK đã bọc.
pub const KEY_SLOT_LEN: usize = KDF_PARAMS_LEN + 16 + 12 + 48;
/// Kích thước phần header v3 được xác thực (trước Payload Nonce).
pub const HEADER_PREFIX_LEN: usize = 4 + 1 + 1 + 2 * KEY_SLOT_LEN;
/// Kích thước Header v3 gồm cả Payload Nonce (196 bytes).
pub const HEADER_LEN: usize = HEADER_PREFIX_LEN + 12;

/// Dữ liệu xác thực bổ sung (AAD) khi bọc DEK bằng Master KEK.
pub const AAD_MASTER_DEK: &[u8] = b"svm-master-dek-v1";
/// Dữ liệu xác thực bổ sung (AAD) khi bọc DEK bằng Recovery KEK.
pub const AAD_RECOVERY_DEK: &[u8] = b"svm-recovery-dek-v1";
/// Dữ liệu xác thực bổ sung (AAD) khi mã hóa Payload chính của kho.
pub const AAD_PAYLOAD: &[u8] = b"svm-vault-payload-v1";
/// Dữ liệu xác thực bổ sung (AAD) cho tệp sinh trắc học `biometric.env`.
pub const AAD_BIOMETRIC: &[u8] = b"svm-biometric-dek-v1";
/// Dữ liệu xác thực bổ sung (AAD) cho tệp đính kèm mã hóa.
pub const AAD_ATTACHMENT: &[u8] = b"svm-attachment-v1";
/// AAD tệp đính kèm v2 (kèm id, số thứ tự và cờ chunk cuối).
pub const AAD_ATTACHMENT_V2: &[u8] = b"svm-attachment-chunk-v2";
/// Tiền tố AAD của Payload v3; theo sau là toàn bộ header (magic → khe Recovery).
pub const AAD_PAYLOAD_V3: &[u8] = b"svm-vault-payload-v3";

/// Cấu trúc Header của tệp nhị phân `vault.svm` chứa khóa DEK được bọc kép (Master + Recovery).
#[derive(Debug, Clone)]
pub struct VaultHeader {
    /// Thuật toán AEAD mã hóa DEK và Payload.
    pub aead_id: u8,
    /// Thuật toán và tham số KDF của Master KEK.
    pub master_kdf: KdfParams,
    /// Thuật toán và tham số KDF của Recovery KEK.
    pub recovery_kdf: KdfParams,
    /// Salt 16-byte dùng cho dẫn xuất khóa từ Master Password.
    pub master_salt: [u8; 16],
    /// Nonce 12-byte bọc DEK bằng Master KEK.
    pub master_nonce: [u8; 12],
    /// Khóa DEK đã bọc bằng Master KEK (32B ciphertext + 16B Poly1305 tag).
    pub master_wrapped_dek: [u8; 48],
    /// Salt 16-byte dùng cho dẫn xuất khóa từ Recovery Key.
    pub recovery_salt: [u8; 16],
    /// Nonce 12-byte bọc DEK bằng Recovery KEK.
    pub recovery_nonce: [u8; 12],
    /// Khóa DEK đã bọc bằng Recovery KEK (32B ciphertext + 16B Poly1305 tag).
    pub recovery_wrapped_dek: [u8; 48],
}

/// Một khe khóa đã giải mã từ đĩa: (tham số KDF, salt, nonce, DEK đã bọc).
type KeySlot = (KdfParams, [u8; 16], [u8; 12], [u8; 48]);

/// Bọc DEK bằng KEK dẫn xuất từ `secret` với Salt/Nonce mới; trả về (salt, nonce, wrapped).
fn wrap_dek(
    dek: &[u8; 32],
    secret: &str,
    params: &KdfParams,
    aad: &[u8],
) -> ([u8; 16], [u8; 12], [u8; 48]) {
    let mut salt = [0u8; 16];
    let mut nonce = [0u8; 12];
    random_bytes(&mut salt);
    random_bytes(&mut nonce);
    // Tham số khuyến nghị là hằng số hợp lệ nên dẫn xuất không thể thất bại.
    let mut kek = derive_key(secret, &salt, params).expect("recommended KDF parameters are valid");
    let wrapped_vec = chacha20_poly1305_encrypt(&kek, &nonce, aad, dek);
    zeroize_slice(&mut kek);
    let mut wrapped = [0u8; 48];
    wrapped.copy_from_slice(&wrapped_vec[..48]);
    (salt, nonce, wrapped)
}

impl VaultHeader {
    /// Tạo mới hoàn toàn cấu trúc bọc khóa `VaultHeader` cho DEK từ Master Password và Recovery Key.
    pub fn create(dek: &[u8; 32], master_password: &str, recovery_key: &str) -> Self {
        let kdf = KdfParams::recommended();
        let (master_salt, master_nonce, master_wrapped_dek) =
            wrap_dek(dek, master_password, &kdf, AAD_MASTER_DEK);
        let norm_rec = normalize_recovery_key(recovery_key);
        let (recovery_salt, recovery_nonce, recovery_wrapped_dek) =
            wrap_dek(dek, &norm_rec, &kdf, AAD_RECOVERY_DEK);
        Self {
            aead_id: AEAD_ID_CHACHA20_POLY1305,
            master_kdf: kdf,
            recovery_kdf: kdf,
            master_salt,
            master_nonce,
            master_wrapped_dek,
            recovery_salt,
            recovery_nonce,
            recovery_wrapped_dek,
        }
    }

    /// Cập nhật lại khóa bọc Master Password trên `VaultHeader` hiện có (giữ nguyên DEK và Recovery Key).
    pub fn rewrap_master_password(&mut self, dek: &[u8; 32], new_password: &str) {
        let kdf = KdfParams::recommended();
        let (salt, nonce, wrapped) = wrap_dek(dek, new_password, &kdf, AAD_MASTER_DEK);
        self.master_kdf = kdf;
        self.master_salt = salt;
        self.master_nonce = nonce;
        self.master_wrapped_dek = wrapped;
    }

    /// Cập nhật lại khóa bọc Recovery Key trên `VaultHeader` hiện có (giữ nguyên DEK và Master Password).
    pub fn rewrap_recovery_key(&mut self, dek: &[u8; 32], new_recovery_key: &str) {
        let kdf = KdfParams::recommended();
        let norm_rec = normalize_recovery_key(new_recovery_key);
        let (salt, nonce, wrapped) = wrap_dek(dek, &norm_rec, &kdf, AAD_RECOVERY_DEK);
        self.recovery_kdf = kdf;
        self.recovery_salt = salt;
        self.recovery_nonce = nonce;
        self.recovery_wrapped_dek = wrapped;
    }

    /// Có khe khóa nào đang dùng KDF cũ/yếu cần nâng cấp hay không.
    pub fn needs_kdf_upgrade(&self) -> bool {
        self.master_kdf.is_outdated() || self.recovery_kdf.is_outdated()
    }

    /// Mã hóa header theo định dạng hiện tại (magic → khe Recovery, chưa gồm Payload Nonce).
    pub fn to_bytes_v3(&self) -> Vec<u8> {
        self.to_bytes_as(VAULT_VERSION)
    }

    /// Mã hóa header với byte phiên bản `version` (v3 đến v6 cùng bố cục).
    pub fn to_bytes_as(&self, version: u8) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEADER_PREFIX_LEN);
        out.extend_from_slice(VAULT_MAGIC);
        out.push(version);
        out.push(self.aead_id);
        for (kdf, salt, nonce, wrapped) in [
            (
                &self.master_kdf,
                &self.master_salt,
                &self.master_nonce,
                &self.master_wrapped_dek,
            ),
            (
                &self.recovery_kdf,
                &self.recovery_salt,
                &self.recovery_nonce,
                &self.recovery_wrapped_dek,
            ),
        ] {
            out.extend_from_slice(&kdf.to_bytes());
            out.extend_from_slice(salt);
            out.extend_from_slice(nonce);
            out.extend_from_slice(wrapped);
        }
        out
    }

    /// Đọc header v3 từ `bytes` (đã kiểm tra magic/phiên bản). Từ chối thuật toán không hỗ trợ.
    pub fn from_bytes_v3(bytes: &[u8]) -> Result<Self, DomainError> {
        if bytes.len() < HEADER_PREFIX_LEN {
            return Err(DomainError::Parse(
                "Corrupted vault.svm file (too short)".to_string(),
            ));
        }
        let aead_id = bytes[5];
        if aead_id != AEAD_ID_CHACHA20_POLY1305 {
            return Err(DomainError::Parse(format!(
                "Unsupported vault cipher id {aead_id}"
            )));
        }
        let slot = |at: usize| -> Result<KeySlot, DomainError> {
            let kdf = KdfParams::from_bytes(&bytes[at..at + KDF_PARAMS_LEN])?;
            let mut pos = at + KDF_PARAMS_LEN;
            let mut salt = [0u8; 16];
            salt.copy_from_slice(&bytes[pos..pos + 16]);
            pos += 16;
            let mut nonce = [0u8; 12];
            nonce.copy_from_slice(&bytes[pos..pos + 12]);
            pos += 12;
            let mut wrapped = [0u8; 48];
            wrapped.copy_from_slice(&bytes[pos..pos + 48]);
            Ok((kdf, salt, nonce, wrapped))
        };
        let (master_kdf, master_salt, master_nonce, master_wrapped_dek) = slot(6)?;
        let (recovery_kdf, recovery_salt, recovery_nonce, recovery_wrapped_dek) =
            slot(6 + KEY_SLOT_LEN)?;
        Ok(Self {
            aead_id,
            master_kdf,
            recovery_kdf,
            master_salt,
            master_nonce,
            master_wrapped_dek,
            recovery_salt,
            recovery_nonce,
            recovery_wrapped_dek,
        })
    }

    /// AAD của Payload v3: tiền tố cố định + toàn bộ header, nên sửa bất kỳ byte header nào
    /// (kể cả ID thuật toán) đều làm giải mã Payload thất bại.
    pub fn payload_aad_v3(&self) -> Vec<u8> {
        self.payload_aad_as(VAULT_VERSION)
    }

    /// AAD của Payload cho tệp mang byte phiên bản `version` (đọc tệp v3/v4 cũ).
    pub fn payload_aad_as(&self, version: u8) -> Vec<u8> {
        let mut aad = AAD_PAYLOAD_V3.to_vec();
        aad.extend_from_slice(&self.to_bytes_as(version));
        aad
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v3_header_layout_roundtrip() {
        let h = VaultHeader::create(&[5u8; 32], "pw", "ABCD-EFGH");
        let bytes = h.to_bytes_v3();
        assert_eq!(bytes.len(), HEADER_PREFIX_LEN);
        assert_eq!(HEADER_LEN, 196);
        let back = VaultHeader::from_bytes_v3(&bytes).unwrap();
        assert_eq!(back.to_bytes_v3(), bytes);
        assert_eq!(back.master_kdf, KdfParams::recommended());
        assert!(!back.needs_kdf_upgrade());

        let mut bad = bytes.clone();
        bad[5] = 9;
        assert!(VaultHeader::from_bytes_v3(&bad).is_err());
        let mut bad = bytes.clone();
        bad[6] = 77;
        assert!(VaultHeader::from_bytes_v3(&bad).is_err());
    }
}
