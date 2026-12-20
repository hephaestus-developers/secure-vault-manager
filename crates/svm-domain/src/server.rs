//! # server
//!
//! Thông tin mở rộng của mục `Server` ([`ServerDetails`]): trang quản trị và nhà
//! cung cấp hosting.

text_record! {
    /// Thông tin bổ sung của mục `Server`, ngoài host, tên đăng nhập và mật khẩu của
    /// chính máy chủ (nằm trực tiếp trong `VaultItem`). Mọi trường đều tùy chọn.
    ServerDetails {
        /// URL trang quản trị.
        console_url => "consoleUrl",
        /// Tên đăng nhập trang quản trị.
        console_username => "consoleUsername",
        /// Mật khẩu trang quản trị (bí mật).
        console_password => "consolePassword",
        /// Tên nhà cung cấp hosting.
        provider_name => "providerName",
        /// Trang web của nhà cung cấp.
        provider_website => "providerWebsite",
        /// Trang hỗ trợ của nhà cung cấp.
        support_url => "supportUrl",
        /// Số điện thoại hỗ trợ của nhà cung cấp.
        support_phone => "supportPhone",
    }
}

impl ServerDetails {
    /// Phần được phép xuất hiện trong danh sách tóm tắt: URL trang quản trị và tên
    /// nhà cung cấp.
    pub fn summary(&self) -> Self {
        Self {
            console_url: self.console_url.clone(),
            provider_name: self.provider_name.clone(),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_value_round_trips_under_its_own_key() {
        let mut server = ServerDetails::default();
        assert!(server.is_empty());
        for (i, value) in server.values_mut().into_iter().enumerate() {
            *value = format!("value-{i}");
        }
        assert!(!server.is_empty());
        assert_eq!(ServerDetails::from_json(&server.to_json()), server);
    }
}
