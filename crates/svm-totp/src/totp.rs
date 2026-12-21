//! Thuật toán tính toán mã xác thực hai lớp TOTP theo chuẩn RFC 6238 và HOTP theo chuẩn RFC 4226.

#[cfg(not(target_arch = "wasm32"))]
use std::time::{SystemTime, UNIX_EPOCH};

use svm_crypto::{base32_decode, hmac_sha1, hmac_sha256, hmac_sha512};

use crate::otpauth::parse_otpauth_uri;

/// Chu kỳ (giây) của mã sinh từ `secret_or_uri`.
pub fn totp_period(secret_or_uri: &str) -> u32 {
    parse_otpauth_uri(secret_or_uri).map_or(30, |cfg| cfg.period)
}

/// Tính toán mã số xác thực hai lớp TOTP theo chuẩn RFC 6238 dựa trên secret key và dấu thời gian Unix.
///
/// # Arguments
/// * `secret_or_uri` - Chuỗi khóa bí mật đã được mã hóa Base32 hoặc URI `otpauth://`.
/// * `timestamp` - Dấu thời gian Unix Epoch tính bằng giây (truyền `0` để lấy thời gian thực hiện tại).
///
/// # Returns
/// Bộ đôi giá trị `(mã số OTP 6-8 chữ số dạng chuỗi, số giây hiệu lực còn lại)`.
pub fn generate_totp(secret_or_uri: &str, timestamp: u64) -> (String, u32) {
    #[cfg(not(target_arch = "wasm32"))]
    let ts = if timestamp == 0 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    } else {
        timestamp
    };
    #[cfg(target_arch = "wasm32")]
    let ts = timestamp;

    let (secret_b32, digits, period, algo) = match parse_otpauth_uri(secret_or_uri) {
        Ok(cfg) => (cfg.secret, cfg.digits, cfg.period as u64, cfg.algorithm),
        Err(_) => (secret_or_uri.to_string(), 6, 30, "SHA1".to_string()),
    };

    let remaining = (period - (ts % period)) as u32;
    let counter = ts / period;

    let key_bytes = match base32_decode(&secret_b32) {
        Ok(b) if !b.is_empty() => b,
        _ => {
            if secret_b32.trim().is_empty() {
                return ("000000".to_string(), remaining);
            }
            secret_b32.as_bytes().to_vec()
        }
    };

    let counter_bytes = counter.to_be_bytes();
    let mac: Vec<u8> = match algo.as_str() {
        "SHA512" => hmac_sha512(&key_bytes, &counter_bytes).to_vec(),
        "SHA256" => hmac_sha256(&key_bytes, &counter_bytes).to_vec(),
        _ => hmac_sha1(&key_bytes, &counter_bytes).to_vec(),
    };

    // Dynamic truncation theo RFC 4226 Section 5.3
    let offset = (mac[mac.len() - 1] & 0x0f) as usize;
    let binary = (((mac[offset] & 0x7f) as u32) << 24)
        | ((mac[offset + 1] as u32) << 16)
        | ((mac[offset + 2] as u32) << 8)
        | (mac[offset + 3] as u32);

    let modulo = 10u32.pow(digits);
    let otp = binary % modulo;
    let code = format!("{:0width$}", otp, width = digits as usize);
    (code, remaining)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 6238, appendix B: 8 digits, each algorithm with its own key.
    #[test]
    fn every_algorithm_matches_the_rfc() {
        let key20 = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
        let key32 = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZA";
        let key64 = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNA";
        for (algorithm, key, at_59, at_2000000000) in [
            ("SHA1", key20, "94287082", "69279037"),
            ("SHA256", key32, "46119246", "90698825"),
            ("SHA-512", key64, "90693936", "38618901"),
        ] {
            let uri = format!("OTPAUTH://totp/A:b?secret={key}&algorithm={algorithm}&digits=8");
            // What is stored after scanning gives the same codes.
            let stored = parse_otpauth_uri(&uri).unwrap().stored_secret();
            for source in [&uri, &stored] {
                assert_eq!(generate_totp(source, 59), (at_59.into(), 1));
                assert_eq!(generate_totp(source, 2_000_000_000).0, at_2000000000);
            }
        }
    }

    #[test]
    fn stored_secrets_keep_only_unusual_settings() {
        let stored = |uri: &str| parse_otpauth_uri(uri).unwrap().stored_secret();
        assert_eq!(
            stored("otpauth://totp/A?secret=jbsw y3dp&digits=6&period=30"),
            "JBSWY3DP"
        );
        let slow = stored("otpauth://totp/A?secret=JBSWY3DP&period=60");
        assert!(slow.contains("period=60") && slow.contains("digits=6"));
        assert_eq!((totp_period(&slow), totp_period("JBSWY3DP")), (60, 30));
        assert_eq!(generate_totp(&slow, 60).1, 60);
        assert!(parse_otpauth_uri("otpauth://totp/A?secret=JBSWY3DP&algorithm=MD5").is_err());
    }
}
