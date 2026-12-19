//! # card
//!
//! Thông tin mở rộng của thẻ thanh toán ([`CardDetails`]) và nhận diện loại thẻ
//! từ số thẻ ([`detect_card_type`]).

/// Các loại thẻ gợi ý cho người dùng; `card_type` vẫn nhận giá trị tự do.
pub const CARD_TYPES: [&str; 10] = [
    "Visa",
    "Visa Electron",
    "Mastercard",
    "Maestro",
    "American Express",
    "JCB",
    "UnionPay",
    "Discover",
    "Diners Club",
    "NAPAS",
];

text_record! {
    /// Thông tin bổ sung của mục `Card`, ngoài chủ thẻ, số thẻ, ngày hết hạn, CVV và
    /// trang web (nằm trực tiếp trong `VaultItem`). Mọi trường đều tùy chọn.
    CardDetails {
        /// Loại thẻ (Visa, Mastercard, JCB, ...), xem [`CARD_TYPES`].
        card_type => "cardType",
        /// Ngày bắt đầu hiệu lực (MM/YY).
        valid_from => "validFrom",
        /// Ngân hàng phát hành.
        issuing_bank => "issuingBank",
        /// Số điện thoại nội địa của ngân hàng.
        phone_local => "phoneLocal",
        /// Số điện thoại miễn phí.
        phone_toll_free => "phoneTollFree",
        /// Số điện thoại gọi từ nước ngoài.
        phone_intl => "phoneIntl",
        /// Mã PIN của thẻ (bí mật).
        pin => "pin",
        /// Hạn mức tín dụng.
        credit_limit => "creditLimit",
        /// Hạn mức rút tiền mặt.
        cash_withdrawal_limit => "cashWithdrawalLimit",
    }
}

impl CardDetails {
    /// Phần được phép xuất hiện trong danh sách tóm tắt: loại thẻ và ngân hàng.
    pub fn summary(&self) -> Self {
        Self {
            card_type: self.card_type.clone(),
            issuing_bank: self.issuing_bank.clone(),
            ..Default::default()
        }
    }
}

/// Đoán loại thẻ từ đầu số của một số thẻ đầy đủ (12-19 chữ số, cho phép dấu cách
/// và gạch nối); `None` khi số chưa đủ hoặc không nhận ra.
///
/// Visa Electron dùng chung dải số với Visa nên luôn được đoán là Visa.
pub fn detect_card_type(number: &str) -> Option<&'static str> {
    let mut digits = String::with_capacity(19);
    for c in number.trim().chars() {
        match c {
            '0'..='9' => digits.push(c),
            ' ' | '-' => {}
            _ => return None,
        }
    }
    if !(12..=19).contains(&digits.len()) {
        return None;
    }
    let prefix: u32 = digits[..4].parse().ok()?;
    Some(match prefix {
        9704 => "NAPAS",
        3400..=3499 | 3700..=3799 => "American Express",
        3528..=3589 => "JCB",
        3000..=3059 | 3095 | 3600..=3699 | 3800..=3999 => "Diners Club",
        6011 | 6440..=6599 => "Discover",
        6200..=6299 => "UnionPay",
        2221..=2720 | 5100..=5599 => "Mastercard",
        5018 | 5020 | 5038 | 5893 | 6304 | 6759 | 6761..=6763 => "Maestro",
        4000..=4999 => "Visa",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_card_types_from_full_numbers() {
        for (number, expected) in [
            ("4111 1111 1111 1111", Some("Visa")),
            ("5555-5555-5555-4444", Some("Mastercard")),
            ("2223003122003222", Some("Mastercard")),
            ("378282246310005", Some("American Express")),
            ("3530111333300000", Some("JCB")),
            ("30569309025904", Some("Diners Club")),
            ("6011111111111117", Some("Discover")),
            ("6200000000000005", Some("UnionPay")),
            ("6759649826438453", Some("Maestro")),
            ("9704000000000018", Some("NAPAS")),
            ("1234567890123456", None),
            // Only the last digits, a masked number, or not a number at all.
            ("4111", None),
            ("4111 **** **** 1111", None),
            ("４111111111111111", None),
            ("", None),
        ] {
            assert_eq!(detect_card_type(number), expected, "{number}");
            assert!(expected.is_none_or(|t| CARD_TYPES.contains(&t)));
        }
    }

    #[test]
    fn every_value_round_trips_under_its_own_key() {
        let mut card = CardDetails::default();
        assert!(card.is_empty());
        for (i, value) in card.values_mut().into_iter().enumerate() {
            *value = format!("value-{i}");
        }
        assert!(!card.is_empty());
        assert_eq!(CardDetails::from_json(&card.to_json()), card);
    }
}
