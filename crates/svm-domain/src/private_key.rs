//! # private_key
//!
//! Tách và chuẩn hóa khối PEM của khóa riêng (`-----BEGIN ... PRIVATE KEY-----`).
//!
//! Ô nhập một dòng của giao diện và thao tác dán có thể làm mất ngắt dòng, trong khi
//! `ssh` chỉ đọc được PEM có ngắt dòng đúng; [`PrivateKeyPem`] dựng lại dạng chuẩn.

use std::fmt;

/// Khối PEM của một khóa riêng.
#[derive(Clone, PartialEq, Eq)]
pub struct PrivateKeyPem {
    /// Nhãn, ví dụ `OPENSSH PRIVATE KEY`.
    pub label: String,
    /// Các dòng `Tên: giá trị` của PEM mã hóa kiểu cũ (`Proc-Type`, `DEK-Info`).
    pub headers: Vec<(String, String)>,
    /// Nội dung base64, không có khoảng trắng.
    pub body: String,
}

impl PrivateKeyPem {
    /// Tìm khóa riêng đầu tiên trong `text`; trả về khóa và phần văn bản còn lại.
    pub fn find(text: &str) -> Option<(Self, String)> {
        const BEGIN: &str = "-----BEGIN ";
        const DASHES: &str = "-----";
        let mut from = 0;
        while let Some(start) = text[from..].find(BEGIN).map(|i| i + from) {
            let label_start = start + BEGIN.len();
            let label_end = text[label_start..].find(DASHES)? + label_start;
            from = label_end;
            let label = &text[label_start..label_end];
            if !label.ends_with("PRIVATE KEY") || label.contains('\n') {
                continue;
            }
            let content_start = label_end + DASHES.len();
            let footer = format!("-----END {label}-----");
            let content_end = text[content_start..].find(&footer)? + content_start;
            let (headers, body) = parse_content(&text[content_start..content_end])?;
            let before = text[..start].trim();
            let after = text[content_end + footer.len()..].trim();
            let rest = [before, after]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            let label = label.to_string();
            return Some((
                Self {
                    label,
                    headers,
                    body,
                },
                rest,
            ));
        }
        None
    }
}

fn parse_content(content: &str) -> Option<(Vec<(String, String)>, String)> {
    let mut tokens = content.split_whitespace().peekable();
    let mut headers = Vec::new();
    while let Some(name) = tokens.peek().and_then(|token| token.strip_suffix(':')) {
        tokens.next();
        headers.push((name.to_string(), tokens.next()?.to_string()));
    }
    let body: String = tokens.collect();
    let base64 = |c: char| c.is_ascii_alphanumeric() || "+/=".contains(c);
    (!body.is_empty() && body.chars().all(base64)).then_some((headers, body))
}

impl fmt::Display for PrivateKeyPem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // `ssh-keygen` ngắt dòng ở 70 ký tự cho định dạng OpenSSH, 64 cho PEM cổ điển.
        let width = if self.label.starts_with("OPENSSH") {
            70
        } else {
            64
        };
        writeln!(f, "-----BEGIN {}-----", self.label)?;
        for (name, value) in &self.headers {
            writeln!(f, "{name}: {value}")?;
        }
        if !self.headers.is_empty() {
            writeln!(f)?;
        }
        let mut rest = self.body.as_str();
        while !rest.is_empty() {
            let (line, next) = rest.split_at(width.min(rest.len()));
            writeln!(f, "{line}")?;
            rest = next;
        }
        writeln!(f, "-----END {}-----", self.label)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flattened_keys_get_their_lines_back() {
        let body = "QUJD".repeat(40);
        let key = PrivateKeyPem {
            label: "OPENSSH PRIVATE KEY".into(),
            headers: Vec::new(),
            body: body.clone(),
        };
        let pem = key.to_string();
        assert_eq!(pem.lines().nth(1).unwrap().len(), 70);
        for text in [
            pem.clone(),
            pem.replace('\n', " "),
            pem.replace('\n', ""),
            pem.replace('\n', "\r\n"),
        ] {
            let (found, rest) = PrivateKeyPem::find(&text).expect("key");
            assert_eq!(found.to_string(), pem);
            assert_eq!(rest, "");
        }

        let old = format!(
            "-----BEGIN RSA PRIVATE KEY-----\nProc-Type: 4,ENCRYPTED\nDEK-Info: AES-128-CBC,00FF\n\n{}\n{}\n-----END RSA PRIVATE KEY-----\n",
            &body[..64],
            &body[64..128],
        );
        let (found, _) = PrivateKeyPem::find(&old.replace('\n', " ")).expect("key");
        assert_eq!(found.to_string(), old);
    }

    #[test]
    fn finds_the_key_among_other_text() {
        let text = "Prod server\n-----BEGIN CERTIFICATE-----\nQUJD\n-----END CERTIFICATE-----\n\
                    -----BEGIN PRIVATE KEY-----\nQUJD\n-----END PRIVATE KEY-----\nport 2222";
        let (key, rest) = PrivateKeyPem::find(text).expect("key");
        assert_eq!(key.label, "PRIVATE KEY");
        assert_eq!(
            rest,
            "Prod server\n-----BEGIN CERTIFICATE-----\nQUJD\n-----END CERTIFICATE-----\nport 2222"
        );
        for not_a_key in [
            "",
            "-----BEGIN PRIVATE KEY-----",
            "-----BEGIN PRIVATE KEY----- -----END PRIVATE KEY-----",
            "-----BEGIN PUBLIC KEY-----\nQUJD\n-----END PUBLIC KEY-----",
            "-----BEGIN PRIVATE KEY-----\nđ không phải base64\n-----END PRIVATE KEY-----",
        ] {
            assert!(PrivateKeyPem::find(not_a_key).is_none(), "{not_a_key}");
        }
    }
}
