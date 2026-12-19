//! # field_list
//!
//! Tách một danh sách được dán vào (mã khôi phục, token, cặp `Nhãn: giá trị`…)
//! thành các giá trị riêng cho trường dạng danh sách ([`CustomField`](crate::CustomField)).
//!
//! Bộ tách không bao giờ âm thầm bỏ nội dung: dòng trông giống tiêu đề hay
//! lời hướng dẫn vẫn được trả về, chỉ với `likely = false`.

/// Một giá trị tách được từ danh sách.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListEntry {
    /// Nhãn đi kèm, nếu dòng có dạng `Nhãn: giá trị`.
    pub label: Option<String>,
    /// Giá trị đã bỏ ký hiệu đầu dòng và khoảng trắng thừa.
    pub value: String,
    /// `false` nếu dòng trông giống tiêu đề hoặc văn xuôi hơn là một giá trị.
    pub likely: bool,
}

/// Tách `text` thành các giá trị, theo đúng thứ tự xuất hiện.
///
/// Mỗi dòng là một giá trị; một dòng nhiều cột được tách theo tab hoặc từ hai
/// khoảng trắng trở lên. Khoảng trắng đơn được giữ nguyên vì có mã dạng
/// `1234 5678`. Khối PEM là một giá trị không thể tách nên trả về danh sách rỗng.
pub fn parse_field_list(text: &str) -> Vec<ListEntry> {
    if text.contains("-----BEGIN ") {
        return Vec::new();
    }
    let mut entries: Vec<ListEntry> = text
        .lines()
        .flat_map(|line| split_cells(strip_markers(line)))
        .filter_map(|cell| parse_cell(&cell))
        .collect();
    // Không dòng nào giống mã (ví dụ danh sách từ ngữ): để người dùng tự bỏ bớt.
    if entries.iter().all(|e| !e.likely) {
        entries.iter_mut().for_each(|e| e.likely = true);
    }
    entries
}

fn trim(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || matches!(c, '\u{feff}' | '\u{200b}'))
}

/// Bỏ các ký hiệu đầu dòng, kể cả khi lồng nhau như `☐ 1. `.
fn strip_markers(line: &str) -> &str {
    let mut rest = trim(line);
    while let Some(next) = strip_marker(rest) {
        rest = trim(next);
    }
    rest
}

fn strip_marker(s: &str) -> Option<&str> {
    const SYMBOLS: [char; 12] = ['•', '◦', '▪', '●', '○', '■', '□', '☐', '☑', '☒', '✓', '✔'];
    if let Some(rest) = s.strip_prefix(SYMBOLS) {
        return Some(rest);
    }
    let spaced = |rest: &str| rest.is_empty() || rest.starts_with(char::is_whitespace);
    for marker in ["[ ]", "[x]", "[X]", "-", "*", "–"] {
        if let Some(rest) = s.strip_prefix(marker).filter(|r| spaced(r)) {
            return Some(rest);
        }
    }
    // `1.`, `1)`, `1:`; phải có khoảng trắng theo sau để không phá `1.2.3.4`.
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=3).contains(&digits) {
        return s[digits..]
            .strip_prefix(['.', ')', ':'])
            .filter(|r| spaced(r));
    }
    None
}

/// Chia một dòng thành các cột; nhãn kết thúc bằng `:` được ghép lại với cột
/// ngay sau nó (`IP dự phòng:    10.0.0.1`).
fn split_cells(line: &str) -> Vec<String> {
    let mut raw: Vec<String> = vec![String::new()];
    let mut gap = String::new();
    for c in line.chars() {
        if c.is_whitespace() {
            gap.push(c);
            continue;
        }
        if gap.contains('\t') || gap.chars().count() >= 2 {
            raw.push(String::new());
        } else if !gap.is_empty() {
            if let Some(cell) = raw.last_mut() {
                cell.push(' ');
            }
        }
        gap.clear();
        if let Some(cell) = raw.last_mut() {
            cell.push(c);
        }
    }

    let mut cells: Vec<String> = Vec::with_capacity(raw.len());
    for cell in raw {
        // Một cột chỉ gồm số thứ tự (`2.`) không mang giá trị nào.
        let cell = strip_markers(&cell);
        if cell.is_empty() {
            continue;
        }
        match cells.last_mut().filter(|prev| prev.ends_with(':')) {
            Some(prev) => {
                prev.push(' ');
                prev.push_str(cell);
            }
            None => cells.push(cell.to_string()),
        }
    }
    cells
}

fn parse_cell(cell: &str) -> Option<ListEntry> {
    let cell = trim(cell);
    if cell.is_empty() {
        return None;
    }
    // Cần khoảng trắng sau dấu hai chấm để giữ nguyên URL, IPv6 và `ab:cd`.
    if let Some((label, value)) = cell.split_once(": ") {
        let (label, value) = (trim(label), trim(value));
        if !label.is_empty() && !value.is_empty() {
            return Some(ListEntry {
                label: Some(label.to_string()),
                value: value.to_string(),
                likely: value.split_whitespace().count() < 6 || looks_like_code(value),
            });
        }
    }
    Some(ListEntry {
        label: None,
        value: cell.to_string(),
        likely: looks_like_code(cell),
    })
}

/// Phân biệt một mã với tiêu đề hay câu văn.
fn looks_like_code(s: &str) -> bool {
    if s.ends_with(':') || s.contains("://") || s.chars().count() < 4 {
        return false;
    }
    let has_digit = |w: &str| w.chars().any(|c| c.is_ascii_digit());
    let words: Vec<&str> = s.split_whitespace().collect();
    if let [word] = words.as_slice() {
        // `Codes`, `Github`: một từ viết hoa chữ đầu là tiêu đề, không phải mã.
        let mut chars = word.chars();
        let title_case = chars.next().is_some_and(char::is_uppercase)
            && chars.all(|c| c.is_alphabetic() && c.is_lowercase());
        return !title_case;
    }
    // Mã chia nhóm: mọi nhóm đều có chữ số, hoặc dài bằng nhau và có chữ số.
    let len = words[0].chars().count();
    words.iter().all(|w| has_digit(w))
        || (has_digit(s) && words.iter().all(|w| w.chars().count() == len))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(text: &str) -> Vec<String> {
        parse_field_list(text)
            .into_iter()
            .filter(|e| e.likely)
            .map(|e| e.value)
            .collect()
    }

    #[test]
    fn one_code_per_line_with_any_marker() {
        for text in [
            "a1b2-c3d4\ne5f6-g7h8",
            "a1b2-c3d4\r\n\r\n  e5f6-g7h8  \r\n",
            "1. a1b2-c3d4\n2. e5f6-g7h8",
            "1)  a1b2-c3d4\n10)\te5f6-g7h8",
            "- a1b2-c3d4\n* e5f6-g7h8",
            "•a1b2-c3d4\n☐ 2. e5f6-g7h8",
            "[ ] a1b2-c3d4\n[x] e5f6-g7h8",
            "\u{feff}a1b2-c3d4\ne5f6-g7h8",
        ] {
            assert_eq!(values(text), ["a1b2-c3d4", "e5f6-g7h8"], "{text:?}");
        }
    }

    #[test]
    fn columns_split_but_grouped_codes_stay_whole() {
        assert_eq!(
            values("1. 1234 5678   6. 8765 4321\n2. 1111 2222\t7. 3333 4444"),
            ["1234 5678", "8765 4321", "1111 2222", "3333 4444"]
        );
        assert_eq!(values("ab1c de2f\ngh3i jklm"), ["ab1c de2f", "gh3i jklm"]);
    }

    #[test]
    fn values_that_resemble_markers_are_untouched() {
        assert_eq!(
            values("10.0.0.1\n-abc123\n12345678"),
            ["10.0.0.1", "-abc123", "12345678"]
        );
    }

    #[test]
    fn headings_and_prose_are_returned_but_not_likely() {
        let entries = parse_field_list(
            "GitHub recovery codes\nCodes:\nKeep this safe\nhttps://github.com\n\na1b2c-3d4e5\nabcdefgh",
        );
        assert_eq!(entries.len(), 6);
        let likely: Vec<_> = entries.iter().filter(|e| e.likely).collect();
        assert_eq!(likely.len(), 2);
        assert_eq!(likely[0].value, "a1b2c-3d4e5");
        assert_eq!(likely[1].value, "abcdefgh");
    }

    #[test]
    fn labels_are_kept() {
        let entries = parse_field_list(
            "Mã PIN phụ: 4821\nIP dự phòng:    10.0.0.1\nNote: each code can only be used once",
        );
        assert_eq!(entries[0].label.as_deref(), Some("Mã PIN phụ"));
        assert_eq!(entries[0].value, "4821");
        assert!(entries[0].likely);
        assert_eq!(entries[1].label.as_deref(), Some("IP dự phòng"));
        assert_eq!(entries[1].value, "10.0.0.1");
        assert!(!entries[2].likely);
    }

    #[test]
    fn word_lists_are_all_selected() {
        assert_eq!(values("Alpha\nBravo"), ["Alpha", "Bravo"]);
    }

    #[test]
    fn nothing_to_split() {
        assert!(parse_field_list("").is_empty());
        assert!(parse_field_list(" \n\t\n1.\n").is_empty());
        let pem = "-----BEGIN PRIVATE KEY-----\nMIIB\nAAAA\n-----END PRIVATE KEY-----";
        assert!(parse_field_list(pem).is_empty());
    }
}
