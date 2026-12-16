//! Trình sinh mật khẩu ngẫu nhiên mật mã học và bộ đánh giá độ mạnh mật khẩu (Entropy / zxcvbn).

use svm_domain::JsonValue;

use crate::mem::{random_bytes, zeroize_slice};

/// Sinh mật khẩu ngẫu nhiên mật mã học theo tùy chọn JSON.
pub fn generate_password(options_json: &str) -> String {
    let opts = JsonValue::parse(options_json).unwrap_or_else(|_| JsonValue::new_object());
    let length = (opts.get_i64_or("length", 20) as usize).clamp(6, 128);
    let use_upper = opts.get_bool_or("uppercase", true);
    let use_lower = opts.get_bool_or("lowercase", true);
    let use_digits = opts.get_bool_or("digits", true);
    let use_symbols = opts.get_bool_or("symbols", true);

    let mut charset = Vec::new();
    if use_lower {
        charset.extend_from_slice(b"abcdefghijkmnopqrstuvwxyz");
    }
    if use_upper {
        charset.extend_from_slice(b"ABCDEFGHJKLMNPQRSTUVWXYZ");
    }
    if use_digits {
        charset.extend_from_slice(b"23456789");
    }
    if use_symbols {
        charset.extend_from_slice(b"!@#$%^&*()-_=+[]{}?");
    }
    if charset.is_empty() {
        charset.extend_from_slice(b"abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789");
    }

    let mut out = String::with_capacity(length);
    let mut buf = [0u8; 64];
    while out.len() < length {
        random_bytes(&mut buf);
        push_uniform_chars(&buf, &charset, length, &mut out);
    }
    zeroize_slice(&mut buf);
    out
}

/// Maps random bytes to characters of `charset` with equal probability, until
/// `out` holds `length` characters.
///
/// A plain `byte % charset.len()` favours the first `256 % len` characters
/// (with 76 characters, 28 of them would come up a third more often). Bytes at
/// or above the largest multiple of `len` that fits in a byte are skipped
/// instead, so every character is equally likely.
fn push_uniform_chars(bytes: &[u8], charset: &[u8], length: usize, out: &mut String) {
    let n = charset.len();
    let limit = 256 - (256 % n);
    for &b in bytes {
        if out.len() >= length {
            break;
        }
        if (b as usize) < limit {
            out.push(charset[b as usize % n] as char);
        }
    }
}

/// Kết quả đánh giá độ mạnh mật khẩu.
#[derive(Debug, Clone)]
pub struct PasswordStrength {
    /// Điểm chuẩn zxcvbn (0..=4).
    pub score: u8,
    /// Điểm phần trăm (0..=100) dùng cho Watchtower.
    pub percent: i32,
    /// Ước lượng số lần thử vét cạn.
    pub guesses: u64,
    /// Gợi ý cải thiện độ mạnh mật khẩu.
    pub feedback: String,
}

impl PasswordStrength {
    /// Chuyển đổi sang chuỗi JSON.
    pub fn to_json_string(&self) -> String {
        let mut obj = JsonValue::new_object();
        obj.insert("score", JsonValue::Number(self.score as f64));
        obj.insert("percent", JsonValue::Number(self.percent as f64));
        obj.insert("guesses", JsonValue::Number(self.guesses as f64));
        obj.insert("feedback", JsonValue::String(self.feedback.clone()));
        obj.to_json_string()
    }
}

/// Đánh giá độ mạnh của mật khẩu dựa trên độ dài, độ đa dạng ký tự và mẫu lặp.
pub fn evaluate_password_strength(password: &str) -> PasswordStrength {
    if password.is_empty() {
        return PasswordStrength {
            score: 0,
            percent: 0,
            guesses: 1,
            feedback: "Enter a master password".to_string(),
        };
    }

    let chars: Vec<char> = password.chars().collect();
    let len = chars.len();

    let mut has_lower = false;
    let mut has_upper = false;
    let mut has_digit = false;
    let mut has_symbol = false;

    for &c in &chars {
        if c.is_ascii_lowercase() {
            has_lower = true;
        } else if c.is_ascii_uppercase() {
            has_upper = true;
        } else if c.is_ascii_digit() {
            has_digit = true;
        } else {
            has_symbol = true;
        }
    }

    let variety =
        (has_lower as i32) + (has_upper as i32) + (has_digit as i32) + (has_symbol as i32);

    // Đếm số ký tự duy nhất để phạt các chuỗi lặp (như "aaaaaaaa")
    let mut unique = chars.clone();
    unique.sort_unstable();
    unique.dedup();
    let unique_len = unique.len();

    let (score, percent, guesses, feedback) = if len < 8 || unique_len <= 3 {
        (
            1,
            25,
            1_000,
            "Weak - Use at least 8 characters with numbers & symbols".to_string(),
        )
    } else if len >= 16 && variety >= 3 && unique_len >= 8 {
        (
            4,
            96,
            100_000_000_000,
            "Excellent - Highly secure and resilient".to_string(),
        )
    } else if len >= 12 && variety >= 3 && unique_len >= 6 {
        (
            3,
            82,
            100_000_000,
            "Strong - Safe and reliable master password".to_string(),
        )
    } else if len >= 8 && variety >= 2 {
        (
            2,
            55,
            1_000_000,
            "Fair - Good, but can be stronger with more length".to_string(),
        )
    } else {
        (
            1,
            35,
            10_000,
            "Weak - Add uppercase letters, numbers, or symbols".to_string(),
        )
    };

    PasswordStrength {
        score,
        percent,
        guesses,
        feedback,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uniform_mapping_skips_biased_bytes() {
        // 76 characters: 256 % 76 == 28, so bytes 228..=255 must be rejected.
        let charset: Vec<u8> = (0..76u8).map(|i| b'!' + i).collect();
        let mut out = String::new();
        push_uniform_chars(&[227, 228, 255, 0, 75, 76], &charset, 10, &mut out);
        let expected: String = [227 % 76, 0, 75, 0]
            .iter()
            .map(|&i| charset[i] as char)
            .collect();
        assert_eq!(out, expected);
    }

    #[test]
    fn uniform_mapping_stops_at_length() {
        let mut out = String::new();
        push_uniform_chars(&[0, 1, 2, 3], b"ab", 3, &mut out);
        assert_eq!(out, "aba");
    }

    #[test]
    fn generated_password_has_requested_length_and_charset() {
        let pwd = generate_password(r#"{"length":40,"symbols":false,"uppercase":false}"#);
        assert_eq!(pwd.len(), 40);
        assert!(pwd
            .bytes()
            .all(|c| c.is_ascii_lowercase() || (b'2'..=b'9').contains(&c)));
    }

    #[test]
    fn every_character_is_equally_likely() {
        // 76 characters; with modulo bias 28 of them would appear ~4/3 as often.
        let mut counts = [0u32; 256];
        for _ in 0..3000 {
            for c in generate_password(r#"{"length":128}"#).bytes() {
                counts[c as usize] += 1;
            }
        }
        let seen: Vec<u32> = counts.iter().copied().filter(|&c| c > 0).collect();
        assert_eq!(seen.len(), 76);
        let mean = seen.iter().sum::<u32>() as f64 / seen.len() as f64;
        // ~5050 per character (σ ≈ 71). With modulo bias, 28 characters sit
        // ~19% above the mean and the rest ~11% below, far outside 7% (≈5σ).
        for &c in &seen {
            assert!(
                (c as f64 - mean).abs() < mean * 0.07,
                "count {c} vs mean {mean}"
            );
        }
    }
}
