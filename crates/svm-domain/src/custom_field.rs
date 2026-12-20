//! # custom_field
//!
//! Định nghĩa cấu trúc trường tùy biến (Custom Fields) và phân loại kiểu dữ liệu.

use crate::json::JsonValue;

/// Kiểu dữ liệu xác định cách hiển thị trên giao diện người dùng và cơ chế bảo vệ bộ nhớ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    /// Văn bản thông thường, hiển thị rõ ràng trên giao diện.
    Text,
    /// Trường bí mật (Mật khẩu phụ, PIN, Token), mặc định bị ẩn và cần quyền để mở xem.
    Concealed,
    /// Giá trị logic Đúng / Sai (Bật / Tắt tùy chọn).
    Boolean,
    /// Ngày tháng định dạng ISO 8601 (YYYY-MM-DD).
    Date,
}

impl FieldKind {
    /// Trả về chuỗi định danh của `FieldKind`.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Concealed => "concealed",
            Self::Boolean => "boolean",
            Self::Date => "date",
        }
    }

    /// Phân tích chuỗi hoặc mã số nguyên thành `FieldKind`.
    pub fn parse_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "concealed" | "password" | "secret" | "hidden" | "1" => Self::Concealed,
            "boolean" | "bool" | "2" => Self::Boolean,
            "date" | "3" => Self::Date,
            _ => Self::Text,
        }
    }
}

/// Trường tùy biến do người dùng định nghĩa, có mặt trên toàn bộ 11 danh mục của `VaultItem`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomField {
    /// Định danh UUID duy nhất của trường tùy biến.
    pub id: String,
    /// Tên nhãn hiển thị do người dùng đặt (ví dụ: "Mã PIN phụ", "IP dự phòng").
    pub label: String,
    /// Giá trị lưu trữ dạng chuỗi.
    pub value: String,
    /// Phân loại kiểu hiển thị và bảo vệ bộ nhớ.
    pub kind: FieldKind,
    /// Trường chứa một danh sách có thứ tự (ví dụ mã khôi phục): `value` lưu
    /// mỗi giá trị trên một dòng. Chỉ áp dụng cho `Text` và `Concealed`.
    pub is_list: bool,
    /// Nhóm hiển thị của trường trong mục (xem [`crate::suggestion`]); rỗng nghĩa là
    /// nhóm "Custom Fields" chung.
    pub group: String,
}

impl CustomField {
    /// Các giá trị của trường theo thứ tự; trường đơn có đúng một giá trị.
    pub fn values(&self) -> Vec<&str> {
        if self.is_list {
            self.value.lines().filter(|v| !v.is_empty()).collect()
        } else {
            vec![&self.value]
        }
    }

    /// Chuyển đổi `CustomField` sang đối tượng `JsonValue`.
    pub fn to_json(&self) -> JsonValue {
        let mut obj = JsonValue::new_object();
        obj.insert("id", JsonValue::String(self.id.clone()));
        obj.insert("label", JsonValue::String(self.label.clone()));
        obj.insert("value", JsonValue::String(self.value.clone()));
        obj.insert("kind", JsonValue::String(self.kind.as_str().to_string()));
        // Chỉ ghi khi cần, để bản ghi của trường đơn giữ nguyên như trước.
        if self.is_list {
            obj.insert("isList", JsonValue::Bool(true));
        }
        if !self.group.is_empty() {
            obj.insert("group", JsonValue::String(self.group.clone()));
        }
        obj
    }

    /// Khôi phục `CustomField` từ đối tượng `JsonValue`.
    pub fn from_json(val: &JsonValue) -> Option<Self> {
        let label = val.get_string("label").unwrap_or_default();
        let id = val
            .get_string("id")
            .unwrap_or_else(|| format!("cf-{}", label.len()));
        let value = val.get_string("value").unwrap_or_default();
        let kind = FieldKind::parse_str(val.get_str_or("kind", "text"));
        let is_list = matches!(kind, FieldKind::Text | FieldKind::Concealed)
            && val.get("isList").and_then(|v| v.as_bool()).unwrap_or(false);
        Some(Self {
            id,
            label,
            value,
            kind,
            is_list,
            group: val.get_string("group").unwrap_or_default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(value: &str, is_list: bool) -> CustomField {
        CustomField {
            id: "cf-1".into(),
            label: "Codes".into(),
            value: value.into(),
            kind: FieldKind::Concealed,
            is_list,
            group: String::new(),
        }
    }

    #[test]
    fn list_fields_round_trip_in_order() {
        let list = field("b2\na1\nc3", true);
        let restored = CustomField::from_json(&list.to_json()).expect("field");
        assert_eq!(restored, list);
        assert_eq!(restored.values(), ["b2", "a1", "c3"]);
    }

    #[test]
    fn single_fields_keep_their_format() {
        // Giá trị nhiều dòng sẵn có (khóa PEM, địa chỉ) không bị coi là danh sách.
        let single = field("line 1\nline 2", false);
        let json = single.to_json();
        assert!(json.get("isList").is_none());
        assert!(json.get("group").is_none());
        let restored = CustomField::from_json(&json).expect("field");
        assert_eq!(restored.values(), ["line 1\nline 2"]);
    }
}
