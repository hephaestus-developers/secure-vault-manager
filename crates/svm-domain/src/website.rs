//! # website
//!
//! Các trang web của một mục đăng nhập và quy tắc tự điền cho từng trang.

use crate::category::Category;
use crate::json::JsonValue;

/// Cách một trang web đã lưu tham gia vào việc tự điền.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum AutofillMode {
    /// Điền ở mọi nơi trên trang web: mọi tên miền con của cùng tên miền đăng ký
    /// (`accounts.google.com` → `google.com`, `mail.google.com`…).
    #[default]
    Anywhere,
    /// Chỉ điền trên đúng host đã lưu, không điền trên tên miền con hay tên miền cha.
    ExactHost,
    /// Chỉ điền trên đúng host và cổng đã lưu: các dịch vụ khác cổng trên cùng máy
    /// chủ là những trang khác nhau.
    HostPort,
    /// Không bao giờ dùng trang này để tự điền; chỉ giữ làm liên kết.
    Never,
}

impl AutofillMode {
    /// Mọi chế độ, theo thứ tự hiển thị.
    pub const ALL: [Self; 4] = [Self::Anywhere, Self::ExactHost, Self::HostPort, Self::Never];

    /// Quy tắc của trang web mới thêm vào mục loại `category`. Trang quản trị cơ sở
    /// dữ liệu hay nằm cùng máy chủ với dịch vụ khác nên chỉ khớp đúng cổng.
    pub const fn default_for(category: Category) -> Self {
        match category {
            Category::Database => Self::HostPort,
            _ => Self::Anywhere,
        }
    }

    /// Chuỗi định danh lưu trong JSON.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Anywhere => "anywhere",
            Self::ExactHost => "host",
            Self::HostPort => "host_port",
            Self::Never => "never",
        }
    }

    /// Phân tích chuỗi định danh; giá trị lạ trở về mặc định `Anywhere`.
    pub fn parse_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "host" | "exact" | "exact_host" => Self::ExactHost,
            "host_port" => Self::HostPort,
            "never" => Self::Never,
            _ => Self::Anywhere,
        }
    }
}

/// Một trang web đã lưu kèm quy tắc tự điền của nó.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Website {
    pub url: String,
    pub autofill: AutofillMode,
}

impl Website {
    pub fn new(url: impl Into<String>, autofill: AutofillMode) -> Self {
        Self {
            url: url.into(),
            autofill,
        }
    }

    pub fn to_json(&self) -> JsonValue {
        let mut obj = JsonValue::new_object();
        obj.insert("url", JsonValue::String(self.url.clone()));
        obj.insert("autofill", JsonValue::String(self.autofill.as_str().into()));
        obj
    }

    pub fn from_json(val: &JsonValue) -> Option<Self> {
        let url = val.get_string("url")?;
        Some(Self {
            url,
            autofill: AutofillMode::parse_str(val.get_str_or("autofill", "anywhere")),
        })
    }
}
