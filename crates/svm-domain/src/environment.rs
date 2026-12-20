//! Biến môi trường: tên hợp lệ, đọc và ghi tệp `.env`, và các biến của một mục
//! `Environment` (mỗi biến là một trường tùy biến: nhãn là tên biến).

use crate::secret_ref::SECRET_REF_SCHEME;
use crate::{CustomField, FieldKind, VaultItem};

/// Một biến môi trường.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvVar {
    pub name: String,
    pub value: String,
}

/// Tên biến môi trường hợp lệ: chữ cái ASCII, số, gạch dưới; không bắt đầu bằng số.
pub fn is_env_name(name: &str) -> bool {
    !name.starts_with(|c: char| c.is_ascii_digit())
        && !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Biến này nên được che: giá trị là tham chiếu thì không phải bí mật, còn lại đoán
/// theo tên. Đoán dư thì chỉ bất tiện, nên mặc định là che.
pub fn env_field_kind(name: &str, value: &str) -> FieldKind {
    const PLAIN: [&str; 14] = [
        "PORT",
        "HOST",
        "HOSTNAME",
        "ENV",
        "NODE_ENV",
        "DEBUG",
        "LOG_LEVEL",
        "REGION",
        "TZ",
        "LANG",
        "STAGE",
        "TIMEOUT",
        "MODE",
        "ENVIRONMENT",
    ];
    let name = name.to_ascii_uppercase();
    let plain = PLAIN
        .iter()
        .any(|word| name == *word || name.ends_with(&format!("_{word}")));
    if plain || value.starts_with(SECRET_REF_SCHEME) {
        FieldKind::Text
    } else {
        FieldKind::Concealed
    }
}

/// Đọc nội dung tệp `.env`.
///
/// Hỗ trợ `export`, chú thích, nháy đơn (nguyên văn), nháy kép (`\n`, `\r`, `\t`, `\"`,
/// `\\`, `\$`) và giá trị trong nháy trải nhiều dòng. Không thay thế `$BIẾN`: giữ nguyên
/// văn. Biến lặp lại thì lấy giá trị sau. Lỗi nêu số dòng, không nêu giá trị.
pub fn parse_dotenv(text: &str) -> Result<Vec<EnvVar>, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut vars: Vec<EnvVar> = Vec::new();
    let mut rest = text;
    let mut line = 1;
    while !rest.is_empty() {
        let error = |why: &str| format!("Line {line}: {why}");
        let (first, after) = rest.split_once('\n').unwrap_or((rest, ""));
        let trimmed = first.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            rest = after;
            line += 1;
            continue;
        }
        let (name, _) = first
            .split_once('=')
            .ok_or_else(|| error("expected NAME=VALUE"))?;
        let start = name.len() + 1;
        let name = name.trim();
        let name = name
            .strip_prefix("export ")
            .map_or(name, |name| name.trim_start());
        if !is_env_name(name) {
            return Err(error("not a valid variable name"));
        }
        let raw = rest[start..].trim_start_matches([' ', '\t']);
        let quote = raw.chars().next().filter(|c| matches!(c, '"' | '\''));
        let (value, remaining) = match quote {
            Some(quote) => {
                let (value, used) =
                    unquote(&raw[1..], quote).ok_or_else(|| error("missing closing quote"))?;
                let tail = &raw[1 + used..];
                let (tail, next) = tail.split_once('\n').unwrap_or((tail, ""));
                let tail = tail.trim();
                if !tail.is_empty() && !tail.starts_with('#') {
                    return Err(error("unexpected text after the closing quote"));
                }
                (value, next)
            }
            None => {
                let (value, next) = raw.split_once('\n').unwrap_or((raw, ""));
                // `#` chỉ mở chú thích khi đứng đầu hoặc sau khoảng trắng.
                let comment = value
                    .char_indices()
                    .find(|(i, c)| {
                        *c == '#' && value[..*i].chars().last().is_none_or(char::is_whitespace)
                    })
                    .map_or(value.len(), |(i, _)| i);
                (value[..comment].trim().to_string(), next)
            }
        };
        line += rest[..rest.len() - remaining.len()].matches('\n').count();
        rest = remaining;
        match vars.iter_mut().find(|v| v.name == name) {
            Some(var) => var.value = value,
            None => vars.push(EnvVar {
                name: name.to_string(),
                value,
            }),
        }
    }
    Ok(vars)
}

/// Giá trị tới dấu nháy đóng, và số byte đã đọc gồm cả dấu nháy.
fn unquote(text: &str, quote: char) -> Option<(String, usize)> {
    let mut out = String::new();
    let mut chars = text.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            _ if c == quote => return Some((out, i + 1)),
            // Xuống dòng kiểu Windows trong tệp; `\r` viết bằng ký tự thoát thì giữ.
            '\r' if text[i + 1..].starts_with('\n') => {}
            '\\' if quote == '"' => match chars.next()?.1 {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                c @ ('"' | '\\' | '$' | '`') => out.push(c),
                other => {
                    out.push('\\');
                    out.push(other);
                }
            },
            _ => out.push(c),
        }
    }
    None
}

/// Ghi các biến thành nội dung tệp `.env` mà [`parse_dotenv`] đọc lại y nguyên.
pub fn format_dotenv(vars: &[EnvVar]) -> String {
    let plain = |value: &str| {
        value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:@%+,".contains(c))
    };
    let mut out = String::new();
    for var in vars {
        out.push_str(&var.name);
        out.push('=');
        if plain(&var.value) {
            out.push_str(&var.value);
        } else {
            out.push('"');
            for c in var.value.chars() {
                match c {
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\t' => out.push_str("\\t"),
                    '"' | '\\' | '$' | '`' => {
                        out.push('\\');
                        out.push(c);
                    }
                    _ => out.push(c),
                }
            }
            out.push('"');
        }
        out.push('\n');
    }
    out
}

impl VaultItem {
    /// Các biến của mục `Environment`, theo thứ tự.
    pub fn env_vars(&self) -> Vec<EnvVar> {
        self.custom_fields
            .iter()
            .map(|f| EnvVar {
                name: f.label.clone(),
                value: f.value.clone(),
            })
            .collect()
    }

    /// Đặt một biến của mục `Environment`; `id` dùng khi biến chưa có. `kind` là `None`
    /// thì giữ kiểu hiện có, hoặc đoán theo tên cho biến mới.
    pub fn set_env_var(&mut self, id: String, name: &str, value: &str, kind: Option<FieldKind>) {
        if let Some(field) = self.custom_fields.iter_mut().find(|f| f.label == name) {
            field.value = value.to_string();
            if let Some(kind) = kind {
                field.kind = kind;
            }
            return;
        }
        self.custom_fields.push(CustomField {
            id,
            label: name.to_string(),
            value: value.to_string(),
            kind: kind.unwrap_or_else(|| env_field_kind(name, value)),
            is_list: false,
            group: String::new(),
        });
    }

    /// Lý do các biến của mục `Environment` không dùng được, nếu có.
    pub fn env_error(&self) -> Option<String> {
        let mut seen = std::collections::HashSet::new();
        for field in &self.custom_fields {
            if !is_env_name(&field.label) {
                return Some(format!(
                    "\"{}\" is not a valid variable name: use letters, digits, and _",
                    field.label
                ));
            }
            if !seen.insert(field.label.as_str()) {
                return Some(format!("The variable {} is set twice", field.label));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(text: &str) -> Vec<(String, String)> {
        parse_dotenv(text)
            .unwrap()
            .into_iter()
            .map(|v| (v.name, v.value))
            .collect()
    }

    #[test]
    fn dotenv_files_are_read() {
        let text = "\u{feff}# comment\r\n\r\nA=1\r\nexport B = two words # note\nC='raw $X \\n'\nD=\"a\\nb \\\"q\\\" \\$X\" # note\nE=a#b\nF=\nG=\"line 1\nline 2\"\nH=$A\nA=2\nI=x=y";
        let expected = [
            ("A", "2"),
            ("B", "two words"),
            ("C", "raw $X \\n"),
            ("D", "a\nb \"q\" $X"),
            ("E", "a#b"),
            ("F", ""),
            ("G", "line 1\nline 2"),
            ("H", "$A"),
            ("I", "x=y"),
        ];
        assert_eq!(
            pairs(text),
            expected.map(|(a, b)| (a.to_string(), b.to_string()))
        );
    }

    #[test]
    fn dotenv_errors_name_the_line_but_no_value() {
        for (text, line) in [
            ("A=1\n2B=s3cret", 2),
            ("A=\"x\ny\"\nnot a pair s3cret", 3),
            ("A='s3cret", 1),
            ("A=\"s3cret\" tail", 1),
        ] {
            let error = parse_dotenv(text).unwrap_err();
            assert!(error.starts_with(&format!("Line {line}:")), "{error}");
            assert!(!error.contains("s3cret"), "{error}");
        }
    }

    #[test]
    fn written_files_read_back_the_same() {
        let vars: Vec<EnvVar> = [
            "",
            "plain",
            "a b",
            " pad ",
            "#x",
            "it's \"q\" \\ $HOME `id`",
            "l1\nl2\r\n\tx",
            "tiếng Việt",
            "svm://Work/API Key/password",
        ]
        .iter()
        .enumerate()
        .map(|(i, value)| EnvVar {
            name: format!("V{i}"),
            value: value.to_string(),
        })
        .collect();
        assert_eq!(parse_dotenv(&format_dotenv(&vars)).unwrap(), vars);
    }

    #[test]
    fn secrets_are_concealed_unless_clearly_plain() {
        assert_eq!(env_field_kind("DB_PASSWORD", "x"), FieldKind::Concealed);
        assert_eq!(env_field_kind("ANYTHING", "x"), FieldKind::Concealed);
        assert_eq!(env_field_kind("DB_PORT", "5432"), FieldKind::Text);
        assert_eq!(env_field_kind("KEY", "svm://a/b/c"), FieldKind::Text);
    }
}
