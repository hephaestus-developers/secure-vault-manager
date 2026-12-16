//! KEM lai hậu lượng tử X25519 + ML-KEM-768 (FIPS 203) và mã hóa niêm phong cho người nhận.
//!
//! Bí mật chung được kết hợp theo kiểu X-Wing: `SHA3-256(label ‖ ss_mlkem ‖ ss_x25519 ‖ ct_x25519 ‖ pk_x25519)`.
//! Kẻ tấn công phải phá được **cả hai** thành phần mới khôi phục được khóa: X25519 bảo vệ trước
//! lỗi triển khai/thám mã ML-KEM còn non trẻ, ML-KEM bảo vệ trước máy tính lượng tử
//! ("thu thập bây giờ, giải mã sau"). Định dạng không tương thích byte-với-byte với X-Wing.
//!
//! Khóa bí mật chỉ là một hạt giống 32 byte; cả hai khóa thành phần được dẫn xuất tất định từ nó.

use ml_kem::kem::{Decapsulate, Encapsulate, KeyExport};
use ml_kem::{DecapsulationKey768, EncapsulationKey768};
use sha3::{Digest, Sha3_256, Sha3_512};
use svm_domain::DomainError;
use x25519_dalek::{x25519, X25519_BASEPOINT_BYTES};

use crate::aead::{chacha20_poly1305_decrypt, chacha20_poly1305_encrypt};
use crate::encoding::{base64_decode, base64_encode, hex_encode};
use crate::hash::sha256;
use crate::mem::{random_bytes, zeroize_slice};

/// ID bộ KEM lai trên đĩa: X25519 + ML-KEM-768, bộ kết hợp SHA3-256.
pub const HYBRID_KEM_ID_X25519_MLKEM768: u8 = 1;
/// Kích thước hạt giống khóa bí mật.
pub const HYBRID_SEED_LEN: usize = 32;
/// Kích thước khóa đóng gói ML-KEM-768.
pub const MLKEM768_PUBLIC_KEY_LEN: usize = 1184;
/// Kích thước bản mã ML-KEM-768.
pub const MLKEM768_CIPHERTEXT_LEN: usize = 1088;
/// Kích thước khóa công khai lai: ML-KEM-768 ‖ X25519.
pub const HYBRID_PUBLIC_KEY_LEN: usize = MLKEM768_PUBLIC_KEY_LEN + 32;
/// Kích thước bản mã KEM lai: ML-KEM-768 ‖ X25519 tạm thời.
pub const HYBRID_CIPHERTEXT_LEN: usize = MLKEM768_CIPHERTEXT_LEN + 32;
/// Kích thước dấu vân tay khóa công khai (byte đầu của SHA-256).
pub const HYBRID_FINGERPRINT_LEN: usize = 16;
/// Tiền tố dạng văn bản của khóa công khai.
pub const HYBRID_PUBLIC_KEY_PREFIX: &str = "svmpq1:";

const COMBINER_LABEL: &[u8] = b"svm-hybrid-kem-x25519-mlkem768-v1";
const SEED_LABEL_MLKEM: &[u8] = b"svm-hybrid-seed-mlkem768";
const SEED_LABEL_X25519: &[u8] = b"svm-hybrid-seed-x25519";

fn expand_seed(seed: &[u8; HYBRID_SEED_LEN]) -> (DecapsulationKey768, [u8; 32]) {
    let mut h = Sha3_512::new();
    h.update(SEED_LABEL_MLKEM);
    h.update(seed);
    let mut mlkem_seed = [0u8; 64];
    mlkem_seed.copy_from_slice(&h.finalize());
    let dk = DecapsulationKey768::from_seed(mlkem_seed.into());
    zeroize_slice(&mut mlkem_seed);

    let mut h = Sha3_256::new();
    h.update(SEED_LABEL_X25519);
    h.update(seed);
    let mut x_sk = [0u8; 32];
    x_sk.copy_from_slice(&h.finalize());
    (dk, x_sk)
}

fn combine(ss_m: &[u8], ss_x: &[u8; 32], ct_x: &[u8; 32], pk_x: &[u8; 32]) -> [u8; 32] {
    let mut h = Sha3_256::new();
    h.update(COMBINER_LABEL);
    h.update(ss_m);
    h.update(ss_x);
    h.update(ct_x);
    h.update(pk_x);
    let mut out = [0u8; 32];
    out.copy_from_slice(&h.finalize());
    out
}

fn x25519_shared(sk: [u8; 32], pk: [u8; 32]) -> Result<[u8; 32], DomainError> {
    let ss = x25519(sk, pk);
    // Điểm bậc thấp cho ra bí mật toàn 0: từ chối (RFC 7748 §6.1).
    if ss.iter().all(|b| *b == 0) {
        return Err(DomainError::Crypto("Invalid X25519 public key".to_string()));
    }
    Ok(ss)
}

/// Hiển thị dấu vân tay dạng hex chia nhóm 4 ký tự, ví dụ `ab12-cd34-...`.
pub fn format_fingerprint(bytes: &[u8]) -> String {
    let hex = hex_encode(bytes);
    hex.as_bytes()
        .chunks(4)
        .map(|c| std::str::from_utf8(c).unwrap_or_default())
        .collect::<Vec<_>>()
        .join("-")
}

/// Khóa công khai lai (ML-KEM-768 ‖ X25519) dùng để mã hóa cho người nhận.
#[derive(Clone, PartialEq, Eq)]
pub struct HybridPublicKey {
    bytes: Vec<u8>,
}

impl std::fmt::Debug for HybridPublicKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HybridPublicKey({})", self.fingerprint_hex())
    }
}

impl HybridPublicKey {
    /// Đọc và kiểm tra khóa công khai từ dạng nhị phân.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, DomainError> {
        let invalid = || DomainError::InvalidArg("Invalid post-quantum public key".to_string());
        if bytes.len() != HYBRID_PUBLIC_KEY_LEN {
            return Err(invalid());
        }
        let key = bytes[..MLKEM768_PUBLIC_KEY_LEN]
            .try_into()
            .map_err(|_| invalid())?;
        // Kiểm tra mô-đun theo FIPS 203 §7.2 (hệ số phải < q).
        EncapsulationKey768::new(&key).map_err(|_| invalid())?;
        Ok(Self {
            bytes: bytes.to_vec(),
        })
    }

    /// Đọc khóa công khai dạng văn bản `svmpq1:<base64>` (bỏ qua khoảng trắng/xuống dòng).
    pub fn from_text(text: &str) -> Result<Self, DomainError> {
        let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        let body = compact
            .strip_prefix(HYBRID_PUBLIC_KEY_PREFIX)
            .ok_or_else(|| {
                DomainError::InvalidArg(format!(
                    "Post-quantum public key must start with '{HYBRID_PUBLIC_KEY_PREFIX}'"
                ))
            })?;
        let bytes = base64_decode(body)
            .map_err(|_| DomainError::InvalidArg("Invalid post-quantum public key".to_string()))?;
        Self::from_bytes(&bytes)
    }

    /// Dạng nhị phân ML-KEM-768 ‖ X25519.
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Dạng văn bản `svmpq1:<base64>` để sao chép/chia sẻ.
    pub fn to_text(&self) -> String {
        format!("{HYBRID_PUBLIC_KEY_PREFIX}{}", base64_encode(&self.bytes))
    }

    /// Dấu vân tay 16 byte (SHA-256 cắt ngắn) để đối chiếu ngoài kênh.
    pub fn fingerprint(&self) -> [u8; HYBRID_FINGERPRINT_LEN] {
        let mut out = [0u8; HYBRID_FINGERPRINT_LEN];
        out.copy_from_slice(&sha256(&self.bytes)[..HYBRID_FINGERPRINT_LEN]);
        out
    }

    /// Dấu vân tay dạng hex chia nhóm 4 ký tự, ví dụ `ab12-cd34-...`.
    pub fn fingerprint_hex(&self) -> String {
        format_fingerprint(&self.fingerprint())
    }

    fn x25519_part(&self) -> [u8; 32] {
        let mut pk = [0u8; 32];
        pk.copy_from_slice(&self.bytes[MLKEM768_PUBLIC_KEY_LEN..]);
        pk
    }

    /// Đóng gói một bí mật chung 32 byte mới cho người giữ khóa bí mật tương ứng.
    pub fn encapsulate(&self) -> Result<(Vec<u8>, [u8; 32]), DomainError> {
        let key = self.bytes[..MLKEM768_PUBLIC_KEY_LEN]
            .try_into()
            .map_err(|_| DomainError::Crypto("Invalid ML-KEM key".to_string()))?;
        let ek = EncapsulationKey768::new(&key)
            .map_err(|_| DomainError::Crypto("Invalid ML-KEM key".to_string()))?;
        let (ct_m, mut ss_m) = ek.encapsulate();

        let pk_x = self.x25519_part();
        let mut eph = [0u8; 32];
        random_bytes(&mut eph);
        let ct_x = x25519(eph, X25519_BASEPOINT_BYTES);
        let ss_x = x25519_shared(eph, pk_x);
        zeroize_slice(&mut eph);
        let mut ss_x = ss_x?;

        let shared = combine(&ss_m, &ss_x, &ct_x, &pk_x);
        zeroize_slice(&mut ss_x);
        zeroize_slice(&mut ss_m);

        let mut ct = Vec::with_capacity(HYBRID_CIPHERTEXT_LEN);
        ct.extend_from_slice(&ct_m);
        ct.extend_from_slice(&ct_x);
        Ok((ct, shared))
    }
}

/// Khóa bí mật lai: một hạt giống 32 byte, tự xóa khỏi bộ nhớ khi bị hủy.
pub struct HybridSecretKey {
    seed: [u8; HYBRID_SEED_LEN],
}

impl Drop for HybridSecretKey {
    fn drop(&mut self) {
        zeroize_slice(&mut self.seed);
    }
}

impl std::fmt::Debug for HybridSecretKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HybridSecretKey(..)")
    }
}

impl HybridSecretKey {
    /// Sinh khóa bí mật mới từ CSPRNG của hệ điều hành.
    pub fn generate() -> Self {
        let mut seed = [0u8; HYBRID_SEED_LEN];
        random_bytes(&mut seed);
        Self { seed }
    }

    /// Dựng lại khóa từ hạt giống đã lưu.
    pub fn from_seed(seed: [u8; HYBRID_SEED_LEN]) -> Self {
        Self { seed }
    }

    /// Hạt giống bí mật (chỉ dùng để lưu vào payload đã mã hóa).
    pub fn seed(&self) -> &[u8; HYBRID_SEED_LEN] {
        &self.seed
    }

    /// Khóa công khai tương ứng.
    pub fn public_key(&self) -> HybridPublicKey {
        let (dk, mut x_sk) = expand_seed(&self.seed);
        let mut bytes = Vec::with_capacity(HYBRID_PUBLIC_KEY_LEN);
        bytes.extend_from_slice(&dk.encapsulation_key().to_bytes());
        bytes.extend_from_slice(&x25519(x_sk, X25519_BASEPOINT_BYTES));
        zeroize_slice(&mut x_sk);
        HybridPublicKey { bytes }
    }

    /// Mở gói bản mã KEM lai, trả về bí mật chung 32 byte.
    ///
    /// ML-KEM dùng "từ chối ngầm": bản mã sai vẫn cho ra một khóa (sai), nên lỗi chỉ lộ ra ở bước AEAD.
    pub fn decapsulate(&self, ct: &[u8]) -> Result<[u8; 32], DomainError> {
        if ct.len() != HYBRID_CIPHERTEXT_LEN {
            return Err(DomainError::Crypto("Invalid KEM ciphertext".to_string()));
        }
        let (dk, mut x_sk) = expand_seed(&self.seed);
        let pk_x = x25519(x_sk, X25519_BASEPOINT_BYTES);
        let mut ct_x = [0u8; 32];
        ct_x.copy_from_slice(&ct[MLKEM768_CIPHERTEXT_LEN..]);

        let ss_x = x25519_shared(x_sk, ct_x);
        zeroize_slice(&mut x_sk);
        let mut ss_x = ss_x?;
        let mut ss_m = dk
            .decapsulate_slice(&ct[..MLKEM768_CIPHERTEXT_LEN])
            .map_err(|_| DomainError::Crypto("Invalid KEM ciphertext".to_string()))?;

        let shared = combine(&ss_m, &ss_x, &ct_x, &pk_x);
        zeroize_slice(&mut ss_x);
        zeroize_slice(&mut ss_m);
        Ok(shared)
    }
}

/// Mã hóa niêm phong cho người nhận: `ct_kem ‖ nonce(12) ‖ ChaCha20-Poly1305(plaintext)`.
///
/// `aad` được xác thực (không mã hóa); bản mã KEM cũng nằm trong AAD của AEAD.
pub fn hybrid_seal(
    recipient: &HybridPublicKey,
    aad: &[u8],
    plaintext: &[u8],
) -> Result<Vec<u8>, DomainError> {
    let (ct_kem, mut key) = recipient.encapsulate()?;
    let mut nonce = [0u8; 12];
    random_bytes(&mut nonce);
    let mut full_aad = Vec::with_capacity(aad.len() + ct_kem.len());
    full_aad.extend_from_slice(aad);
    full_aad.extend_from_slice(&ct_kem);
    let ct = chacha20_poly1305_encrypt(&key, &nonce, &full_aad, plaintext);
    zeroize_slice(&mut key);

    let mut out = Vec::with_capacity(ct_kem.len() + 12 + ct.len());
    out.extend_from_slice(&ct_kem);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    Ok(out)
}

/// Giải mã dữ liệu tạo bởi [`hybrid_seal`].
pub fn hybrid_open(
    secret: &HybridSecretKey,
    aad: &[u8],
    sealed: &[u8],
) -> Result<Vec<u8>, DomainError> {
    if sealed.len() < HYBRID_CIPHERTEXT_LEN + 12 + 16 {
        return Err(DomainError::Crypto("Sealed data too short".to_string()));
    }
    let (ct_kem, rest) = sealed.split_at(HYBRID_CIPHERTEXT_LEN);
    let (nonce_bytes, ct) = rest.split_at(12);
    let mut nonce = [0u8; 12];
    nonce.copy_from_slice(nonce_bytes);
    let mut key = secret.decapsulate(ct_kem)?;
    let mut full_aad = Vec::with_capacity(aad.len() + ct_kem.len());
    full_aad.extend_from_slice(aad);
    full_aad.extend_from_slice(ct_kem);
    let res = chacha20_poly1305_decrypt(&key, &nonce, &full_aad, ct);
    zeroize_slice(&mut key);
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kem_roundtrip_and_deterministic_keys() {
        let sk = HybridSecretKey::generate();
        let pk = sk.public_key();
        assert_eq!(pk.as_bytes().len(), HYBRID_PUBLIC_KEY_LEN);
        assert_eq!(HybridSecretKey::from_seed(*sk.seed()).public_key(), pk);

        let (ct, ss) = pk.encapsulate().unwrap();
        assert_eq!(ct.len(), HYBRID_CIPHERTEXT_LEN);
        assert_eq!(sk.decapsulate(&ct).unwrap(), ss);

        // Khóa khác hoặc bản mã bị sửa phải cho bí mật khác.
        assert_ne!(HybridSecretKey::generate().decapsulate(&ct).unwrap(), ss);
        let mut bad = ct.clone();
        bad[10] ^= 1;
        assert_ne!(sk.decapsulate(&bad).unwrap(), ss);
        let mut bad_x = ct.clone();
        bad_x[HYBRID_CIPHERTEXT_LEN - 1] ^= 1;
        assert_ne!(sk.decapsulate(&bad_x).unwrap(), ss);
    }

    #[test]
    fn seal_open_and_text_encoding() {
        let sk = HybridSecretKey::generate();
        let pk = HybridPublicKey::from_text(&sk.public_key().to_text()).unwrap();
        let sealed = hybrid_seal(&pk, b"ctx", b"secret payload").unwrap();
        assert_eq!(
            hybrid_open(&sk, b"ctx", &sealed).unwrap(),
            b"secret payload"
        );
        assert!(hybrid_open(&sk, b"other", &sealed).is_err());
        assert!(hybrid_open(&HybridSecretKey::generate(), b"ctx", &sealed).is_err());
        let mut tampered = sealed.clone();
        tampered[5] ^= 1;
        assert!(hybrid_open(&sk, b"ctx", &tampered).is_err());

        assert_eq!(pk.fingerprint_hex().len(), 32 + 7);
        assert!(HybridPublicKey::from_text("svmpq1:AAAA").is_err());
        assert!(HybridPublicKey::from_text(&pk.to_text()[1..]).is_err());
        // ML-KEM key có hệ số ≥ q phải bị từ chối.
        let mut bad = pk.as_bytes().to_vec();
        bad[0] = 0xff;
        bad[1] = 0xff;
        assert!(HybridPublicKey::from_bytes(&bad).is_err());
    }

    #[test]
    fn low_order_x25519_point_rejected() {
        let sk = HybridSecretKey::generate();
        let mut bytes = sk.public_key().as_bytes().to_vec();
        bytes[MLKEM768_PUBLIC_KEY_LEN..].fill(0);
        let pk = HybridPublicKey::from_bytes(&bytes).unwrap();
        assert!(pk.encapsulate().is_err());
    }
}
