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

/// Các từ hay gặp nhất trong mật khẩu bị lộ, đã đưa về chữ thường và bỏ thay ký tự.
const COMMON_WORDS: &[&str] = &[
    "password",
    "passwort",
    "matkhau",
    "admin",
    "administrator",
    "welcome",
    "letmein",
    "iloveyou",
    "anhyeuem",
    "monkey",
    "dragon",
    "football",
    "baseball",
    "sunshine",
    "princess",
    "master",
    "superman",
    "batman",
    "shadow",
    "michael",
    "jordan",
    "hunter",
    "login",
    "secret",
    "changeme",
    "default",
    "guest",
    "root",
    "user",
    "test",
    "hello",
    "trustno",
    "starwars",
    "whatever",
    "freedom",
    "vietnam",
    "saigon",
    "hanoi",
    "google",
    "facebook",
];

/// Các dãy phím liền nhau, thuận hay ngược đều dễ đoán.
const KEY_ROWS: &[&str] = &[
    "abcdefghijklmnopqrstuvwxyz",
    "01234567890",
    "qwertyuiop",
    "asdfghjkl",
    "zxcvbnm",
];

/// Đưa về chữ thường và bỏ kiểu thay ký tự quen thuộc (`P@ssw0rd` → `password`).
fn plain(c: char) -> char {
    match c {
        '@' | '4' => 'a',
        '3' => 'e',
        '1' | '!' => 'i',
        '0' => 'o',
        '$' | '5' => 's',
        c => c.to_ascii_lowercase(),
    }
}

/// Độ dài đoạn dễ đoán ở đầu `rest`, và số bit cần để đoán ra nó.
fn guessable_prefix(rest: &[char]) -> Option<(usize, f64)> {
    let word = COMMON_WORDS
        .iter()
        .filter(|w| {
            w.len() <= rest.len()
                && w.chars()
                    .zip(rest)
                    .all(|(expected, c)| expected == plain(*c))
        })
        .map(|w| w.len())
        .max();
    if let Some(len) = word {
        return Some((len, 7.0));
    }
    let repeated = rest.iter().take_while(|c| **c == rest[0]).count();
    if repeated >= 3 {
        return Some((repeated, 5.0 + (repeated as f64).log2()));
    }
    let run = KEY_ROWS
        .iter()
        .flat_map(|row| [row.chars().collect::<Vec<_>>(), row.chars().rev().collect()])
        .filter_map(|row| {
            let first = rest[0].to_ascii_lowercase();
            let start = row.iter().position(|c| *c == first)?;
            let same = row[start..]
                .iter()
                .zip(rest)
                .take_while(|(expected, c)| **expected == c.to_ascii_lowercase());
            Some(same.count())
        })
        .max()
        .unwrap_or(0);
    // Ba chữ cái liền nhau trong bảng chữ cái hay xuất hiện tình cờ trong chuỗi ngẫu nhiên.
    let shortest = if rest[0].is_ascii_digit() { 3 } else { 4 };
    if run >= shortest {
        return Some((run, 4.0 + (run as f64).log2()));
    }
    let is_year = rest.len() >= 4
        && rest[..4].iter().all(char::is_ascii_digit)
        && matches!((rest[0], rest[1]), ('1', '9') | ('2', '0'));
    is_year.then_some((4, 7.0))
}

/// Số bit của một dãy chữ cái liền nhau. Chữ thường có thể là một từ, nên được tính như
/// từ trong từ điển chứ không như ký tự ngẫu nhiên. Xen kẽ hoa thường, quá ngắn, hoặc
/// không có nguyên âm thì không phải là một từ.
fn letters_bits(run: &[char]) -> f64 {
    let len = run.len() as f64;
    let inner_upper = run.iter().skip(1).filter(|c| c.is_uppercase()).count();
    let all_upper = run.iter().all(|c| c.is_uppercase());
    if inner_upper > 0 && !all_upper {
        return len * 5.7;
    }
    let vowel = |c: &char| !c.is_ascii() || "aeiouy".contains(c.to_ascii_lowercase());
    if run.len() <= 3 || !run.iter().any(vowel) {
        return len * 4.7;
    }
    let case = if run[0].is_uppercase() { 1.0 } else { 0.0 };
    (len * 4.7).min(11.0 + (len - 5.0).max(0.0) * 3.0) + case
}

/// Ước lượng số bit (log2 số lần thử) để đoán ra `chars`, bằng cách tách thành các đoạn
/// dễ đoán, các từ, và ký tự ngẫu nhiên.
fn estimate_bits(chars: &[char]) -> f64 {
    // `abcabcabc` chỉ khó hơn `abc` một chút.
    let len = chars.len();
    for unit in 1..=len / 2 {
        if len.is_multiple_of(unit) && chars.chunks(unit).all(|c| c == &chars[..unit]) {
            return estimate_bits(&chars[..unit]) + ((len / unit) as f64).log2();
        }
    }
    let mut bits = 0.0;
    let mut i = 0;
    while i < len {
        if let Some((taken, cost)) = guessable_prefix(&chars[i..]) {
            let upper = chars[i..i + taken].iter().any(|c| c.is_uppercase());
            bits += cost + if upper { 1.0 } else { 0.0 };
            i += taken;
        } else if chars[i].is_alphabetic() {
            let end = (i + 1..len)
                .find(|&j| !chars[j].is_alphabetic() || guessable_prefix(&chars[j..]).is_some())
                .unwrap_or(len);
            bits += letters_bits(&chars[i..end]);
            i = end;
        } else {
            bits += match chars[i] {
                c if c.is_ascii_digit() => 3.3,
                // Dấu chấm than hay dấu cách ở cuối hoặc giữa các từ gần như ai cũng dùng.
                ' ' | '-' | '_' | '.' => 1.0,
                '!' if i + 1 == len => 1.0,
                _ => 5.0,
            };
            i += 1;
        }
    }
    bits
}

/// Đánh giá độ mạnh của mật khẩu theo số lần thử cần để đoán ra nó, không theo việc có
/// đủ loại ký tự hay không: `Password123!` đủ cả bốn loại nhưng bị đoán ra ngay.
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
    let bits = estimate_bits(&chars);
    let (score, percent, feedback) = if chars.len() < 8 || bits < 25.0 {
        (
            1,
            25,
            "Weak - Use at least 8 characters with numbers & symbols",
        )
    } else if bits < 35.0 {
        (1, 35, "Weak - Add uppercase letters, numbers, or symbols")
    } else if bits < 50.0 {
        (2, 55, "Fair - Good, but can be stronger with more length")
    } else if bits < 70.0 {
        (3, 82, "Strong - Safe and reliable master password")
    } else {
        (4, 96, "Excellent - Highly secure and resilient")
    };

    PasswordStrength {
        score,
        percent,
        // Bão hòa ở số nguyên lớn nhất mà JSON giữ được chính xác.
        guesses: bits.min(53.0).exp2() as u64,
        feedback: feedback.to_string(),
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

    #[test]
    fn strength_follows_how_hard_a_password_is_to_guess() {
        let score = |password: &str| evaluate_password_strength(password).score;
        for weak in [
            "Password123!",
            "Password1234",
            "P@ssw0rd2024",
            "Qwerty12345678!!",
            "qwertyuiopasdfghjklzxcvb",
            "aaaaaaaaaaaaaaaa",
            "abcabcabcabcabcabc",
            "Admin@123456",
            "anhyeuem1990",
            "aB3$x",
        ] {
            assert_eq!(score(weak), 1, "{weak}");
        }
        assert_eq!(score("sunflower-42"), 1);
        assert_eq!(score("vK7#mQ2x"), 2);
        assert!(score("correct horse battery staple") >= 3);
        assert_eq!(score("xR7#mQ2$vK9!pL4@wZ8"), 4);
        assert_eq!(score(""), 0);
        assert!(score("mật khẩu của tôi") >= 1);
        // What the app generates is never flagged as weak.
        for _ in 0..500 {
            let long = generate_password(r#"{"length":20}"#);
            assert!(score(&long) >= 3, "{long}");
            let short = generate_password(r#"{"length":16}"#);
            assert!(score(&short) >= 2, "{short}");
        }
    }
}
