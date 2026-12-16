//! Mã hóa đối xứng xác thực ChaCha20-Poly1305 AEAD theo chuẩn RFC 8439 (sử dụng thư viện `ring`).

use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305};
use svm_domain::DomainError;

/// ID thuật toán AEAD trên đĩa: ChaCha20-Poly1305 (RFC 8439), khóa 256-bit, nonce 96-bit.
pub const AEAD_ID_CHACHA20_POLY1305: u8 = 1;

fn aead_key(key: &[u8; 32]) -> LessSafeKey {
    // Khóa luôn dài đúng 32 byte nên `UnboundKey::new` không thể thất bại.
    LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, key).expect("32-byte ChaCha20 key"))
}

/// Mã hóa AEAD ChaCha20-Poly1305 theo chuẩn RFC 8439.
///
/// Trả về mảng byte chứa `ciphertext` nối tiếp bởi 16-byte `tag`.
pub fn chacha20_poly1305_encrypt(
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    plaintext: &[u8],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(plaintext.len() + 16);
    out.extend_from_slice(plaintext);
    aead_key(key)
        .seal_in_place_append_tag(
            Nonce::assume_unique_for_key(*nonce),
            Aad::from(aad),
            &mut out,
        )
        .expect("plaintext exceeds ChaCha20-Poly1305 limit");
    out
}

/// Giải mã và xác thực AEAD ChaCha20-Poly1305 theo chuẩn RFC 8439.
pub fn chacha20_poly1305_decrypt(
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    ciphertext_and_tag: &[u8],
) -> Result<Vec<u8>, DomainError> {
    if ciphertext_and_tag.len() < 16 {
        return Err(DomainError::Crypto(
            "Ciphertext too short for AEAD tag".to_string(),
        ));
    }
    let mut buf = ciphertext_and_tag.to_vec();
    let plain_len = aead_key(key)
        .open_in_place(
            Nonce::assume_unique_for_key(*nonce),
            Aad::from(aad),
            &mut buf,
        )
        .map_err(|_| {
            DomainError::Crypto("AEAD authentication tag verification failed".to_string())
        })?
        .len();
    buf.truncate(plain_len);
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoding::hex_decode;

    #[test]
    fn test_rfc8439_known_answer() {
        // RFC 8439 Section 2.8.2
        let mut key = [0u8; 32];
        for (i, b) in key.iter_mut().enumerate() {
            *b = 0x80 + i as u8;
        }
        let nonce: [u8; 12] = hex_decode("070000004041424344454647")
            .unwrap()
            .try_into()
            .unwrap();
        let aad = hex_decode("50515253c0c1c2c3c4c5c6c7").unwrap();
        let plain = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";
        let out = chacha20_poly1305_encrypt(&key, &nonce, &aad, plain);
        assert_eq!(
            out[..16].to_vec(),
            hex_decode("d31a8d34648e60db7b86afbc53ef7ec2").unwrap()
        );
        assert_eq!(
            out[out.len() - 16..].to_vec(),
            hex_decode("1ae10b594f09e26a7e902ecbd0600691").unwrap()
        );
        assert_eq!(
            chacha20_poly1305_decrypt(&key, &nonce, &aad, &out).unwrap(),
            plain
        );
    }
}
