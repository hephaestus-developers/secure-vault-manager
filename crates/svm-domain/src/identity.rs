//! # identity
//!
//! Thông tin mở rộng của mục `Identity` ([`IdentityDetails`]).

use std::net::Ipv4Addr;

text_record! {
    /// Thông tin bổ sung của mục `Identity`, ngoài họ tên đầy đủ, số giấy tờ và
    /// trang web (nằm trực tiếp trong `VaultItem`). Mọi trường đều tùy chọn.
    IdentityDetails {
        /// Tên.
        first_name => "firstName",
        /// Tên đệm hoặc chữ cái viết tắt.
        initial => "initial",
        /// Họ.
        last_name => "lastName",
        /// Giới tính.
        gender => "gender",
        /// Ngày sinh.
        birth_date => "birthDate",
        /// Nghề nghiệp.
        occupation => "occupation",
        /// Công ty.
        company => "company",
        /// Phòng ban.
        department => "department",
        /// Chức danh.
        job_title => "jobTitle",
        /// Số nhà, tên đường.
        street => "street",
        /// Phường/xã, quận/huyện.
        district => "district",
        /// Thành phố.
        city => "city",
        /// Tỉnh/bang.
        state => "state",
        /// Mã bưu chính.
        postal_code => "postalCode",
        /// Quốc gia.
        country => "country",
        /// Điện thoại mặc định.
        phone_default => "phoneDefault",
        /// Điện thoại nhà.
        phone_home => "phoneHome",
        /// Điện thoại di động.
        phone_cell => "phoneCell",
        /// Điện thoại cơ quan.
        phone_business => "phoneBusiness",
        /// Tên người dùng thường dùng trên Internet.
        internet_username => "internetUsername",
        /// Địa chỉ email.
        email => "email",
    }
}

impl IdentityDetails {
    /// Phần được phép xuất hiện trong danh sách tóm tắt: tên, công ty và email.
    pub fn summary(&self) -> Self {
        Self {
            first_name: self.first_name.clone(),
            initial: self.initial.clone(),
            last_name: self.last_name.clone(),
            company: self.company.clone(),
            email: self.email.clone(),
            ..Default::default()
        }
    }

    /// Chuyển giá trị của ô "Email / Số điện thoại" cũ, từng lưu trong `websiteUrl`,
    /// sang `email` và `phone_default`.
    ///
    /// Chỉ chuyển khi nhận ra toàn bộ giá trị và ô đích còn trống; nếu không,
    /// `contact` giữ nguyên.
    pub(crate) fn take_legacy_contact(&mut self, contact: &mut String) {
        let (mut email, mut phone) = (None, None);
        for part in contact.split([',', ';', '/', '|']).map(str::trim) {
            let slot = match part {
                "" => continue,
                p if is_email(p) => &mut email,
                p if is_phone(p) => &mut phone,
                _ => return,
            };
            if slot.replace(part.to_string()).is_some() {
                return;
            }
        }
        if (email.is_some() && !self.email.is_empty())
            || (phone.is_some() && !self.phone_default.is_empty())
            || (email.is_none() && phone.is_none())
        {
            return;
        }
        if let Some(email) = email {
            self.email = email;
        }
        if let Some(phone) = phone {
            self.phone_default = phone;
        }
        contact.clear();
    }
}

fn is_email(text: &str) -> bool {
    text.split_once('@').is_some_and(|(user, host)| {
        !user.is_empty()
            && host.contains('.')
            && !host.contains('@')
            && !text.contains(|c: char| c.is_whitespace() || c == ':')
    })
}

fn is_phone(text: &str) -> bool {
    text.chars().filter(char::is_ascii_digit).count() >= 6
        && text
            .chars()
            .all(|c| c.is_ascii_digit() || " +-.()".contains(c))
        && text.parse::<Ipv4Addr>().is_err()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_value_round_trips_under_its_own_key() {
        let mut identity = IdentityDetails::default();
        assert!(identity.is_empty());
        for (i, value) in identity.values_mut().into_iter().enumerate() {
            *value = format!("value-{i}");
        }
        assert!(!identity.is_empty());
        assert_eq!(IdentityDetails::from_json(&identity.to_json()), identity);
    }

    #[test]
    fn legacy_contacts_move_only_when_fully_recognised() {
        // (old value, email, phone, what stays in the website)
        for (old, email, phone, left) in [
            ("an@example.com", "an@example.com", "", ""),
            ("+84 (90) 123-4567", "", "+84 (90) 123-4567", ""),
            ("090.123.4567", "", "090.123.4567", ""),
            (
                "an@example.com / 0901234567",
                "an@example.com",
                "0901234567",
                "",
            ),
            ("https://example.com", "", "", "https://example.com"),
            ("https://me@example.com", "", "", "https://me@example.com"),
            ("example.com", "", "", "example.com"),
            ("192.168.100.200", "", "", "192.168.100.200"),
            ("a@b.com, c@d.com", "", "", "a@b.com, c@d.com"),
            ("an@example.com (work)", "", "", "an@example.com (work)"),
            ("", "", "", ""),
        ] {
            let mut identity = IdentityDetails::default();
            let mut contact = old.to_string();
            identity.take_legacy_contact(&mut contact);
            assert_eq!(
                (
                    identity.email.as_str(),
                    identity.phone_default.as_str(),
                    contact.as_str()
                ),
                (email, phone, left),
                "{old}"
            );
        }

        // Never over a value that is already there.
        let mut identity = IdentityDetails {
            email: "new@example.com".into(),
            ..Default::default()
        };
        let mut contact = "old@example.com".to_string();
        identity.take_legacy_contact(&mut contact);
        assert_eq!(identity.email, "new@example.com");
        assert_eq!(contact, "old@example.com");
    }
}
