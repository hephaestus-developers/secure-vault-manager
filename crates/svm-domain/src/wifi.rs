//! # wifi
//!
//! Thông tin mở rộng của mục `Wifi` ([`WifiDetails`]), các kiểu bảo mật, và nội dung
//! mã QR để điện thoại quét và kết nối ([`VaultItem::wifi_qr_text`]).

use crate::category::Category;
use crate::item::VaultItem;

text_record! {
    /// Thông tin về trạm phát của mục `Wifi`, ngoài tên mạng, kiểu bảo mật và mật khẩu
    /// mạng (nằm trực tiếp trong `VaultItem`). Mọi trường đều tùy chọn.
    WifiDetails {
        /// Tên trạm phát.
        base_station_name => "baseStationName",
        /// Mật khẩu quản trị trạm phát (bí mật).
        base_station_password => "baseStationPassword",
        /// Tên máy chủ hoặc địa chỉ IP của trạm phát.
        server_address => "serverAddress",
        /// AirPort ID.
        airport_id => "airportId",
        /// Mật khẩu ổ lưu trữ gắn vào trạm phát (bí mật).
        attached_storage_password => "attachedStoragePassword",
    }
}

impl WifiDetails {
    /// Phần được phép xuất hiện trong danh sách tóm tắt: tên trạm phát.
    pub fn summary(&self) -> Self {
        Self {
            base_station_name: self.base_station_name.clone(),
            ..Default::default()
        }
    }
}

/// Giá trị `wifiSecurity` của mạng không có mật khẩu.
pub const WIFI_NO_SECURITY: &str = "No Security";

/// Các kiểu bảo mật gợi ý cho người dùng; `wifiSecurity` vẫn nhận giá trị tự do.
pub const WIFI_SECURITY_TYPES: [&str; 8] = [
    WIFI_NO_SECURITY,
    "WEP",
    "WPA",
    "WPA2 Personal",
    "WPA2/WPA3",
    "WPA3 Personal",
    "WPA2 Enterprise",
    "WPA3 Enterprise",
];

/// Đưa kiểu bảo mật người dùng gõ về cách viết trong [`WIFI_SECURITY_TYPES`]; giá trị
/// không nhận ra được giữ nguyên.
pub fn wifi_security_name(value: &str) -> String {
    let typed = value.trim();
    if ["none", "open", "nopass"]
        .iter()
        .any(|alias| typed.eq_ignore_ascii_case(alias))
    {
        return WIFI_NO_SECURITY.to_string();
    }
    WIFI_SECURITY_TYPES
        .iter()
        .find(|name| typed.eq_ignore_ascii_case(name))
        .map_or_else(|| value.to_string(), |name| name.to_string())
}

/// Vì sao không tạo được mã QR cho một mạng.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiQrError {
    /// Mục không phải là mạng Wi-Fi.
    NotWifi,
    /// Chưa có tên mạng.
    NoName,
    /// Mạng có bảo mật nhưng chưa có mật khẩu.
    NoPassword,
    /// Mạng Enterprise cần tài khoản và cấu hình xác thực mà mã QR không mang được.
    Enterprise,
}

/// Thêm `\` trước các ký tự có nghĩa riêng trong mã QR Wi-Fi.
fn push_escaped(out: &mut String, value: &str) {
    for c in value.chars() {
        if matches!(c, '\\' | ';' | ',' | ':' | '"') {
            out.push('\\');
        }
        out.push(c);
    }
}

impl VaultItem {
    /// Nội dung mã QR để kết nối mạng (`WIFI:T:WPA;S:…;P:…;;`), đọc được bằng camera
    /// của iOS và Android. Chứa mật khẩu dạng rõ: nơi gọi phải xóa trắng sau khi dùng.
    ///
    /// `T:WPA` dùng cho mọi mạng WPA, WPA2 và WPA3 có mật khẩu. Kiểu bảo mật không nhận
    /// ra được coi là WPA khi có mật khẩu, là mạng mở khi không có.
    pub fn wifi_qr_text(&self) -> Result<String, WifiQrError> {
        if self.category != Category::Wifi {
            return Err(WifiQrError::NotWifi);
        }
        if self.wifi_ssid.is_empty() {
            return Err(WifiQrError::NoName);
        }
        let security = wifi_security_name(&self.wifi_security).to_lowercase();
        let has = |parts: &[&str]| parts.iter().any(|part| security.contains(part));
        if has(&["enterprise", "eap", "802.1x"]) {
            return Err(WifiQrError::Enterprise);
        }
        let auth = if security == WIFI_NO_SECURITY.to_lowercase() {
            "nopass"
        } else if has(&["wep"]) {
            "WEP"
        } else if has(&["wpa"]) || !self.password.is_empty() {
            "WPA"
        } else {
            "nopass"
        };
        if auth != "nopass" && self.password.is_empty() {
            return Err(WifiQrError::NoPassword);
        }
        // Đủ chỗ ngay từ đầu, để chuỗi không bị cấp phát lại và bỏ sót bản sao mật khẩu.
        let mut out = String::with_capacity(32 + 2 * (self.wifi_ssid.len() + self.password.len()));
        out.push_str("WIFI:T:");
        out.push_str(auth);
        out.push_str(";S:");
        push_escaped(&mut out, &self.wifi_ssid);
        if auth != "nopass" {
            out.push_str(";P:");
            push_escaped(&mut out, &self.password);
        }
        if self.wifi_hidden {
            out.push_str(";H:true");
        }
        out.push_str(";;");
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_value_round_trips_under_its_own_key() {
        let mut wifi = WifiDetails::default();
        assert!(wifi.is_empty());
        for (i, value) in wifi.values_mut().into_iter().enumerate() {
            *value = format!("value-{i}");
        }
        assert_eq!(WifiDetails::from_json(&wifi.to_json()), wifi);
    }

    #[test]
    fn security_names_are_recognised_and_others_kept() {
        assert_eq!(wifi_security_name(" wpa2 personal "), "WPA2 Personal");
        assert_eq!(wifi_security_name("none"), WIFI_NO_SECURITY);
        assert_eq!(wifi_security_name("WPA2-PSK (AES)"), "WPA2-PSK (AES)");
        assert_eq!(wifi_security_name(""), "");
    }

    #[test]
    fn qr_text_follows_the_security_type() {
        let text = |security: &str, password: &str| {
            VaultItem {
                category: Category::Wifi,
                wifi_ssid: "Home".into(),
                wifi_security: security.into(),
                password: password.into(),
                ..Default::default()
            }
            .wifi_qr_text()
        };
        for security in [
            "WPA",
            "WPA2 Personal",
            "WPA2/WPA3",
            "WPA3 Personal",
            "WPA2-PSK",
            "",
        ] {
            assert_eq!(
                text(security, "pw").as_deref(),
                Ok("WIFI:T:WPA;S:Home;P:pw;;"),
                "{security}"
            );
        }
        assert_eq!(text("WEP", "pw").as_deref(), Ok("WIFI:T:WEP;S:Home;P:pw;;"));
        // A leftover password of an open network is not given away.
        assert_eq!(
            text("No Security", "pw").as_deref(),
            Ok("WIFI:T:nopass;S:Home;;")
        );
        assert_eq!(text("", "").as_deref(), Ok("WIFI:T:nopass;S:Home;;"));
        assert_eq!(text("WPA2 Personal", ""), Err(WifiQrError::NoPassword));
        for security in ["WPA2 Enterprise", "WPA3 Enterprise", "WPA2-EAP"] {
            assert_eq!(text(security, "pw"), Err(WifiQrError::Enterprise));
        }
    }

    #[test]
    fn qr_text_escapes_special_characters_and_marks_hidden_networks() {
        let mut item = VaultItem {
            category: Category::Wifi,
            wifi_ssid: "Cà phê; 5G".into(),
            password: r#"a\b:c,"d" "#.into(),
            wifi_hidden: true,
            ..Default::default()
        };
        assert_eq!(
            item.wifi_qr_text().as_deref(),
            Ok(r#"WIFI:T:WPA;S:Cà phê\; 5G;P:a\\b\:c\,\"d\" ;H:true;;"#)
        );
        item.wifi_ssid.clear();
        assert_eq!(item.wifi_qr_text(), Err(WifiQrError::NoName));
        item.category = Category::Login;
        assert_eq!(item.wifi_qr_text(), Err(WifiQrError::NotWifi));
    }
}
