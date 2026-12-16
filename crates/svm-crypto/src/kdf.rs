//! Dẫn xuất khóa mật mã học KDF (Argon2id, PBKDF2-HMAC-SHA256 & Key Encryption Key Derivation).
//!
//! Mỗi khe khóa trên đĩa ghi kèm [`KdfParams`] (ID thuật toán + tham số) để có thể đổi thuật
//! toán về sau mà không phải đổi định dạng tệp (crypto-agility).

use argon2::{Algorithm, Argon2, Params, Version};
use svm_domain::DomainError;

use crate::hash::{hmac_sha256, sha256, sha256_compress_block, sha256_compress_words, SHA256_INIT};
use crate::mem::zeroize_slice;

#[inline]
fn precompute_hmac_states(password: &[u8]) -> ([u32; 8], [u32; 8]) {
    let mut k_block = [0u8; 64];
    if password.len() > 64 {
        let hashed = sha256(password);
        k_block[..32].copy_from_slice(&hashed);
    } else {
        k_block[..password.len()].copy_from_slice(password);
    }

    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= k_block[i];
        opad[i] ^= k_block[i];
    }

    let mut ipad_state = SHA256_INIT;
    sha256_compress_block(&mut ipad_state, &ipad);

    let mut opad_state = SHA256_INIT;
    sha256_compress_block(&mut opad_state, &opad);

    zeroize_slice(&mut k_block);
    zeroize_slice(&mut ipad);
    zeroize_slice(&mut opad);

    (ipad_state, opad_state)
}

#[inline]
fn hmac_sha256_words_precomputed(
    ipad_state: &[u32; 8],
    opad_state: &[u32; 8],
    words: &[u32; 8],
) -> [u32; 8] {
    let mut block = [0u32; 16];
    block[..8].copy_from_slice(words);
    block[8] = 0x8000_0000;
    // Tổng độ dài: 64 (ipad) + 32 = 96 bytes = 768 bits
    block[15] = 96 * 8;

    let mut h_in = *ipad_state;
    sha256_compress_words(&mut h_in, &block);

    block[..8].copy_from_slice(&h_in);
    let mut h_out = *opad_state;
    sha256_compress_words(&mut h_out, &block);

    h_out
}

/// Dẫn xuất khóa PBKDF2-HMAC-SHA256 chuẩn RFC 8018.
pub fn pbkdf2_hmac_sha256(password: &[u8], salt: &[u8], iterations: u32, out: &mut [u8]) {
    let iters = iterations.max(1);
    let (mut ipad_state, mut opad_state) = precompute_hmac_states(password);
    let mut block_idx = 1u32;
    let mut offset = 0;

    while offset < out.len() {
        let mut salt_and_idx = Vec::with_capacity(salt.len() + 4);
        salt_and_idx.extend_from_slice(salt);
        salt_and_idx.extend_from_slice(&block_idx.to_be_bytes());

        let mut u_bytes = hmac_sha256(password, &salt_and_idx);
        zeroize_slice(&mut salt_and_idx);

        let mut u_words = [0u32; 8];
        for i in 0..8 {
            u_words[i] = u32::from_be_bytes([
                u_bytes[i * 4],
                u_bytes[i * 4 + 1],
                u_bytes[i * 4 + 2],
                u_bytes[i * 4 + 3],
            ]);
        }
        zeroize_slice(&mut u_bytes);
        let mut t_words = u_words;

        for _ in 1..iters {
            u_words = hmac_sha256_words_precomputed(&ipad_state, &opad_state, &u_words);
            for i in 0..8 {
                t_words[i] ^= u_words[i];
            }
        }

        let mut t_bytes = [0u8; 32];
        for i in 0..8 {
            t_bytes[i * 4..i * 4 + 4].copy_from_slice(&t_words[i].to_be_bytes());
        }
        u_words.fill(0);
        t_words.fill(0);

        let take = (out.len() - offset).min(32);
        out[offset..offset + take].copy_from_slice(&t_bytes[..take]);
        zeroize_slice(&mut t_bytes);
        offset += take;
        block_idx += 1;
    }

    ipad_state.fill(0);
    opad_state.fill(0);
}

/// Số vòng PBKDF2 của định dạng tệp cũ (v1).
pub const LEGACY_KDF_ITERATIONS: u32 = 100_000;
/// Số vòng PBKDF2 dùng cho dữ liệu mới (khuyến nghị OWASP cho PBKDF2-HMAC-SHA256).
pub const KDF_ITERATIONS: u32 = 600_000;
/// Giới hạn trên chấp nhận khi đọc từ tệp, chống tệp giả mạo làm treo ứng dụng.
pub const MAX_KDF_ITERATIONS: u32 = 10_000_000;

/// Kiểm tra số vòng lặp đọc từ tệp có nằm trong khoảng an toàn hay không.
pub fn is_valid_kdf_iterations(iterations: u32) -> bool {
    (LEGACY_KDF_ITERATIONS..=MAX_KDF_ITERATIONS).contains(&iterations)
}

/// Dẫn xuất khóa bọc 256-bit (KEK) từ mật khẩu, Salt 16-byte và số vòng lặp.
pub fn derive_kek(password: &str, salt: &[u8; 16], iterations: u32) -> [u8; 32] {
    let mut kek = [0u8; 32];
    pbkdf2_hmac_sha256(password.as_bytes(), salt, iterations, &mut kek);
    kek
}

/// ID thuật toán KDF trên đĩa: PBKDF2-HMAC-SHA256 (tham số: số vòng lặp).
pub const KDF_ID_PBKDF2_SHA256: u8 = 1;
/// ID thuật toán KDF trên đĩa: Argon2id v1.3 (tham số: bộ nhớ KiB, số lượt, số làn).
pub const KDF_ID_ARGON2ID: u8 = 2;
/// Kích thước mã hóa nhị phân của [`KdfParams`]: 1 byte ID + 3 × u32 little-endian.
pub const KDF_PARAMS_LEN: usize = 13;

/// Bộ nhớ Argon2id mặc định cho dữ liệu mới (64 MiB).
pub const ARGON2_MEMORY_KIB: u32 = 64 * 1024;
/// Số lượt Argon2id mặc định cho dữ liệu mới.
pub const ARGON2_ITERATIONS: u32 = 3;
/// Số làn Argon2id mặc định cho dữ liệu mới.
pub const ARGON2_PARALLELISM: u32 = 4;
/// Bộ nhớ Argon2id tối thiểu chấp nhận khi đọc tệp (mức tối thiểu OWASP: 19 MiB).
pub const ARGON2_MIN_MEMORY_KIB: u32 = 19 * 1024;
/// Bộ nhớ Argon2id tối đa chấp nhận khi đọc tệp, chống tệp giả mạo làm cạn RAM (1 GiB).
pub const ARGON2_MAX_MEMORY_KIB: u32 = 1024 * 1024;
/// Số lượt Argon2id tối đa chấp nhận khi đọc tệp.
pub const ARGON2_MAX_ITERATIONS: u32 = 32;
/// Số làn Argon2id tối đa chấp nhận khi đọc tệp.
pub const ARGON2_MAX_PARALLELISM: u32 = 16;

/// Thuật toán và tham số dẫn xuất khóa của một khe khóa (Master, Recovery, Backup...).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KdfParams {
    /// PBKDF2-HMAC-SHA256 (định dạng cũ, chỉ còn dùng để đọc và nâng cấp).
    Pbkdf2Sha256 {
        /// Số vòng lặp HMAC.
        iterations: u32,
    },
    /// Argon2id v1.3 (RFC 9106): chống tấn công dò mật khẩu bằng GPU/ASIC nhờ tốn bộ nhớ.
    Argon2id {
        /// Bộ nhớ sử dụng, tính bằng KiB.
        memory_kib: u32,
        /// Số lượt duyệt bộ nhớ (t_cost).
        iterations: u32,
        /// Số làn song song (p_cost).
        parallelism: u32,
    },
}

impl KdfParams {
    /// Tham số khuyến nghị cho mọi dữ liệu mới: Argon2id 64 MiB, 3 lượt, 4 làn.
    pub const fn recommended() -> Self {
        Self::Argon2id {
            memory_kib: ARGON2_MEMORY_KIB,
            iterations: ARGON2_ITERATIONS,
            parallelism: ARGON2_PARALLELISM,
        }
    }

    /// Tham số PBKDF2 với số vòng lặp chỉ định (dùng cho định dạng cũ).
    pub const fn pbkdf2(iterations: u32) -> Self {
        Self::Pbkdf2Sha256 { iterations }
    }

    /// ID thuật toán ghi trên đĩa.
    pub const fn id(&self) -> u8 {
        match self {
            Self::Pbkdf2Sha256 { .. } => KDF_ID_PBKDF2_SHA256,
            Self::Argon2id { .. } => KDF_ID_ARGON2ID,
        }
    }

    /// Tên thuật toán dễ đọc (hiển thị trong trạng thái/nhật ký).
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Pbkdf2Sha256 { .. } => "PBKDF2-HMAC-SHA256",
            Self::Argon2id { .. } => "Argon2id",
        }
    }

    /// Tham số có nằm trong khoảng an toàn để chạy hay không (chống tệp giả mạo làm treo/cạn RAM).
    pub fn is_valid(&self) -> bool {
        match *self {
            Self::Pbkdf2Sha256 { iterations } => is_valid_kdf_iterations(iterations),
            Self::Argon2id {
                memory_kib,
                iterations,
                parallelism,
            } => {
                (ARGON2_MIN_MEMORY_KIB..=ARGON2_MAX_MEMORY_KIB).contains(&memory_kib)
                    && (1..=ARGON2_MAX_ITERATIONS).contains(&iterations)
                    && (1..=ARGON2_MAX_PARALLELISM).contains(&parallelism)
                    && memory_kib >= 8 * parallelism
            }
        }
    }

    /// Khe khóa có cần dẫn xuất lại bằng tham số mới hay không (thuật toán cũ hoặc tham số yếu hơn).
    pub fn is_outdated(&self) -> bool {
        match *self {
            Self::Pbkdf2Sha256 { .. } => true,
            Self::Argon2id {
                memory_kib,
                iterations,
                ..
            } => memory_kib < ARGON2_MEMORY_KIB || iterations < ARGON2_ITERATIONS,
        }
    }

    /// Mã hóa nhị phân cố định [`KDF_PARAMS_LEN`] byte: ID rồi 3 × u32 little-endian.
    pub fn to_bytes(&self) -> [u8; KDF_PARAMS_LEN] {
        let words = match *self {
            Self::Pbkdf2Sha256 { iterations } => [iterations, 0, 0],
            Self::Argon2id {
                memory_kib,
                iterations,
                parallelism,
            } => [memory_kib, iterations, parallelism],
        };
        let mut out = [0u8; KDF_PARAMS_LEN];
        out[0] = self.id();
        for (i, w) in words.iter().enumerate() {
            out[1 + i * 4..5 + i * 4].copy_from_slice(&w.to_le_bytes());
        }
        out
    }

    /// Giải mã và kiểm tra tham số đọc từ tệp. Từ chối ID lạ hoặc tham số ngoài khoảng an toàn.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, DomainError> {
        if bytes.len() < KDF_PARAMS_LEN {
            return Err(DomainError::Parse("Truncated KDF parameters".to_string()));
        }
        let word = |i: usize| {
            let at = 1 + i * 4;
            u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
        };
        let params = match bytes[0] {
            KDF_ID_PBKDF2_SHA256 if word(1) == 0 && word(2) == 0 => Self::Pbkdf2Sha256 {
                iterations: word(0),
            },
            KDF_ID_ARGON2ID => Self::Argon2id {
                memory_kib: word(0),
                iterations: word(1),
                parallelism: word(2),
            },
            id => {
                return Err(DomainError::Parse(format!(
                    "Unsupported KDF algorithm id {id}"
                )))
            }
        };
        if !params.is_valid() {
            return Err(DomainError::Parse("Invalid KDF parameters".to_string()));
        }
        Ok(params)
    }

    /// Dẫn xuất khóa 256-bit từ bí mật (mật khẩu/khóa khôi phục) và Salt theo tham số này.
    pub fn derive(&self, secret: &[u8], salt: &[u8]) -> Result<[u8; 32], DomainError> {
        if !self.is_valid() {
            return Err(DomainError::Crypto("Invalid KDF parameters".to_string()));
        }
        let mut out = [0u8; 32];
        match *self {
            Self::Pbkdf2Sha256 { iterations } => {
                pbkdf2_hmac_sha256(secret, salt, iterations, &mut out)
            }
            Self::Argon2id {
                memory_kib,
                iterations,
                parallelism,
            } => {
                let params = Params::new(memory_kib, iterations, parallelism, Some(out.len()))
                    .map_err(|e| DomainError::Crypto(format!("Argon2id parameters: {e}")))?;
                Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
                    .hash_password_into(secret, salt, &mut out)
                    .map_err(|e| DomainError::Crypto(format!("Argon2id: {e}")))?;
            }
        }
        Ok(out)
    }
}

/// Dẫn xuất khóa bọc 256-bit (KEK) từ mật khẩu và Salt 16-byte theo thuật toán chỉ định.
pub fn derive_key(
    password: &str,
    salt: &[u8; 16],
    params: &KdfParams,
) -> Result<[u8; 32], DomainError> {
    params.derive(password.as_bytes(), salt)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoding::hex_encode;

    #[test]
    fn argon2id_rfc9106_vector() {
        // RFC 9106 §5.3: Argon2id, m=32 KiB, t=3, p=4, password 32×01, salt 16×02,
        // secret 8×03, associated data 12×04.
        let params = argon2::ParamsBuilder::new()
            .m_cost(32)
            .t_cost(3)
            .p_cost(4)
            .data(argon2::AssociatedData::new(&[0x04; 12]).unwrap())
            .output_len(32)
            .build()
            .unwrap();
        let mut out = [0u8; 32];
        Argon2::new_with_secret(&[0x03; 8], Algorithm::Argon2id, Version::V0x13, params)
            .unwrap()
            .hash_password_into(&[0x01; 32], &[0x02; 16], &mut out)
            .unwrap();
        assert_eq!(
            hex_encode(&out),
            "0d640df58d78766c08c037a34a8b53c9d01ef0452d75b65eb52520e96b01e659"
        );
    }

    #[test]
    fn params_roundtrip_and_validation() {
        for p in [KdfParams::recommended(), KdfParams::pbkdf2(KDF_ITERATIONS)] {
            assert_eq!(KdfParams::from_bytes(&p.to_bytes()).unwrap(), p);
        }
        let mut bad = KdfParams::recommended().to_bytes();
        bad[0] = 99;
        assert!(KdfParams::from_bytes(&bad).is_err());
        let huge = KdfParams::Argon2id {
            memory_kib: ARGON2_MAX_MEMORY_KIB + 1,
            iterations: 3,
            parallelism: 4,
        };
        assert!(KdfParams::from_bytes(&huge.to_bytes()).is_err());
        let weak = KdfParams::pbkdf2(1);
        assert!(KdfParams::from_bytes(&weak.to_bytes()).is_err());
        assert!(KdfParams::pbkdf2(KDF_ITERATIONS).is_outdated());
        assert!(!KdfParams::recommended().is_outdated());
    }

    #[test]
    fn derive_matches_legacy_pbkdf2_and_argon2_is_salted() {
        let salt = [7u8; 16];
        let legacy = derive_kek("pw", &salt, LEGACY_KDF_ITERATIONS);
        let via_params =
            derive_key("pw", &salt, &KdfParams::pbkdf2(LEGACY_KDF_ITERATIONS)).unwrap();
        assert_eq!(legacy, via_params);

        let fast = KdfParams::Argon2id {
            memory_kib: ARGON2_MIN_MEMORY_KIB,
            iterations: 1,
            parallelism: 1,
        };
        let a = derive_key("pw", &salt, &fast).unwrap();
        let b = derive_key("pw", &[8u8; 16], &fast).unwrap();
        assert_ne!(a, b);
        assert_eq!(a, derive_key("pw", &salt, &fast).unwrap());
        assert_ne!(hex_encode(&a), hex_encode(&legacy));
    }
}
