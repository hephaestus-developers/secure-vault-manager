//! # suggestion
//!
//! Các trường gợi ý: trường tùy biến có sẵn nhãn, nhóm và kiểu cho từng danh mục.
//!
//! Khác với trường cố định của `CardDetails`/`IdentityDetails` (ứng dụng hiểu ý nghĩa,
//! nhãn không đổi được), trường gợi ý sau khi tạo là [`CustomField`] bình thường: người
//! dùng sửa nhãn để biến nó thành trường khác, hoặc xóa đi.

use crate::category::Category;
use crate::custom_field::{CustomField, FieldKind};
use crate::json::JsonValue;

/// Nhóm "Additional Details" của thẻ và cơ sở dữ liệu.
pub const GROUP_ADDITIONAL: &str = "additional";
/// Nhóm "Internet Details" của danh tính.
pub const GROUP_INTERNET: &str = "internet";

/// Một trường gợi ý.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldSuggestion {
    pub category: Category,
    /// Nhóm hiển thị, lưu vào [`CustomField::group`].
    pub group: &'static str,
    /// Nhãn tiếng Anh, cũng là khóa dịch của giao diện.
    pub label: &'static str,
    pub kind: FieldKind,
    /// Khóa của trường khi còn là trường cố định trong `cardDetails`/`identityDetails`;
    /// rỗng khi chưa từng là trường cố định.
    former_key: &'static str,
}

const fn suggestion(
    category: Category,
    group: &'static str,
    label: &'static str,
    kind: FieldKind,
    former_key: &'static str,
) -> FieldSuggestion {
    FieldSuggestion {
        category,
        group,
        label,
        kind,
        former_key,
    }
}

/// Mọi trường gợi ý, theo thứ tự hiển thị.
pub const FIELD_SUGGESTIONS: [FieldSuggestion; 10] = {
    use Category::{Card, Database, Identity};
    use FieldKind::{Concealed, Text};
    [
        suggestion(
            Card,
            GROUP_ADDITIONAL,
            "Interest Rate",
            Text,
            "interestRate",
        ),
        suggestion(Card, GROUP_ADDITIONAL, "Issue Number", Text, "issueNumber"),
        suggestion(Identity, GROUP_INTERNET, "Zalo", Text, "zalo"),
        suggestion(Identity, GROUP_INTERNET, "Telegram", Text, "telegram"),
        suggestion(Identity, GROUP_INTERNET, "WhatsApp", Text, "whatsapp"),
        suggestion(
            Identity,
            GROUP_INTERNET,
            "Reminder Question",
            Text,
            "reminderQuestion",
        ),
        suggestion(
            Identity,
            GROUP_INTERNET,
            "Reminder Answer",
            Concealed,
            "reminderAnswer",
        ),
        suggestion(Database, GROUP_ADDITIONAL, "SID", Text, ""),
        suggestion(Database, GROUP_ADDITIONAL, "Alias", Text, ""),
        suggestion(Database, GROUP_ADDITIONAL, "Connection Options", Text, ""),
    ]
};

/// Các trường gợi ý của `category`.
pub fn field_suggestions(category: Category) -> impl Iterator<Item = &'static FieldSuggestion> {
    FIELD_SUGGESTIONS
        .iter()
        .filter(move |s| s.category == category)
}

/// Chuyển giá trị của các trường gợi ý từng lưu như trường cố định trong `val` (JSON
/// của mục) thành trường tùy biến. ID cố định nên đọc lại nhiều lần vẫn ra một kết quả.
pub(crate) fn adopt_former_fields(
    category: Category,
    val: &JsonValue,
    custom_fields: &mut Vec<CustomField>,
) {
    let details = match category {
        Category::Card => val.get("cardDetails"),
        Category::Identity => val.get("identityDetails"),
        _ => None,
    };
    let Some(details) = details else { return };
    for s in field_suggestions(category) {
        let value = details.get_string(s.former_key).unwrap_or_default();
        let id = format!("cf-{}", s.former_key);
        if !value.is_empty() && custom_fields.iter().all(|f| f.id != id) {
            custom_fields.push(CustomField {
                id,
                label: s.label.to_string(),
                value,
                kind: s.kind,
                is_list: false,
                group: s.group.to_string(),
            });
        }
    }
}
