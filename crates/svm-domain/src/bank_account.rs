//! # bank_account
//!
//! Thông tin của mục `BankAccount` ([`BankAccountDetails`]), các loại tài khoản, và phép
//! kiểm tra lỗi gõ của IBAN, SWIFT/BIC và routing number.

text_record! {
    /// Thông tin của mục `BankAccount`, ngoài tên chủ tài khoản và trang web của ngân
    /// hàng (nằm trực tiếp trong `VaultItem`). Mọi trường đều tùy chọn.
    BankAccountDetails {
        /// Tên ngân hàng.
        bank_name => "bankName",
        /// Loại tài khoản, nhập tự do hoặc chọn từ [`BANK_ACCOUNT_TYPES`].
        account_type => "accountType",
        /// Số tài khoản (bí mật).
        account_number => "accountNumber",
        /// Routing number (ABA) của ngân hàng Mỹ, hoặc mã tương đương ở nước khác.
        routing_number => "routingNumber",
        /// Mã SWIFT/BIC.
        swift => "swift",
        /// Số tài khoản quốc tế (bí mật).
        iban => "iban",
        /// Mã PIN (bí mật).
        pin => "pin",
        /// Tên chi nhánh.
        branch_name => "branchName",
        /// Điện thoại chi nhánh.
        branch_phone => "branchPhone",
        /// Địa chỉ chi nhánh.
        branch_address => "branchAddress",
    }
}

impl BankAccountDetails {
    /// Phần được phép xuất hiện trong danh sách tóm tắt: tên ngân hàng và loại tài khoản.
    pub fn summary(&self) -> Self {
        Self {
            bank_name: self.bank_name.clone(),
            account_type: self.account_type.clone(),
            ..Default::default()
        }
    }
}

/// Các loại tài khoản gợi ý cho người dùng; `account_type` vẫn nhận giá trị tự do.
pub const BANK_ACCOUNT_TYPES: [&str; 7] = [
    "Checking",
    "Savings",
    "Line of Credit",
    "ATM",
    "Money Market",
    "Loan",
    "Other",
];

/// Đưa loại tài khoản người dùng gõ về cách viết trong [`BANK_ACCOUNT_TYPES`]; giá trị
/// không nhận ra được giữ nguyên.
pub fn bank_account_type_name(value: &str) -> String {
    BANK_ACCOUNT_TYPES
        .iter()
        .find(|name| value.trim().eq_ignore_ascii_case(name))
        .map_or_else(|| value.to_string(), |name| name.to_string())
}

/// `value` là IBAN đúng dạng và đúng số kiểm tra (ISO 13616); cho phép dấu cách.
pub fn is_valid_iban(value: &str) -> bool {
    let mut length = 0;
    let mut head = 0u32;
    let mut remainder = 0u32;
    let push = |remainder: u32, digit: u32| {
        if digit < 10 {
            (remainder * 10 + digit) % 97
        } else {
            (remainder * 100 + digit) % 97
        }
    };
    for c in value.chars().filter(|c| !c.is_whitespace()) {
        let Some(digit) = c.to_digit(36) else {
            return false;
        };
        // Hai chữ cái của nước, hai chữ số kiểm tra, rồi số tài khoản.
        match length {
            0 | 1 if digit < 10 => return false,
            2 | 3 if digit >= 10 => return false,
            _ => {}
        }
        // Bốn ký tự đầu được tính sau cùng.
        if length < 4 {
            head = head << 8 | digit;
        } else {
            remainder = push(remainder, digit);
        }
        length += 1;
    }
    if !(15..=34).contains(&length) {
        return false;
    }
    for digit in head.to_be_bytes() {
        remainder = push(remainder, digit.into());
    }
    remainder == 1
}

/// `value` có dạng mã SWIFT/BIC (ISO 9362): 8 hoặc 11 ký tự, ký tự 5-6 là mã nước.
pub fn is_valid_swift(value: &str) -> bool {
    let code = value.trim().as_bytes();
    matches!(code.len(), 8 | 11)
        && code.iter().all(u8::is_ascii_alphanumeric)
        && code[4..6].iter().all(u8::is_ascii_alphabetic)
}

/// `value` là routing number (ABA) của Mỹ: 9 chữ số, đúng số kiểm tra.
pub fn is_valid_routing_number(value: &str) -> bool {
    let code = value.trim().as_bytes();
    if code.len() != 9 || !code.iter().all(u8::is_ascii_digit) {
        return false;
    }
    let sum: u32 = code
        .iter()
        .zip([3, 7, 1].into_iter().cycle())
        .map(|(digit, weight)| u32::from(digit - b'0') * weight)
        .sum();
    sum > 0 && sum.is_multiple_of(10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_value_round_trips_under_its_own_key() {
        let mut bank = BankAccountDetails::default();
        assert!(bank.is_empty());
        for (i, value) in bank.values_mut().into_iter().enumerate() {
            *value = format!("value-{i}");
        }
        assert_eq!(BankAccountDetails::from_json(&bank.to_json()), bank);
    }

    #[test]
    fn account_types_are_recognised_and_others_kept() {
        assert_eq!(bank_account_type_name(" money market "), "Money Market");
        assert_eq!(bank_account_type_name("Escrow"), "Escrow");
    }

    #[test]
    fn ibans_are_checked() {
        for iban in [
            "GB82 WEST 1234 5698 7654 32",
            "DE89370400440532013000",
            "fr14 2004 1010 0505 0001 3M02 606",
            "NO9386011117947",
            "MT84MALT011000012345MTLCAST001S",
        ] {
            assert!(is_valid_iban(iban), "{iban}");
        }
        for iban in [
            "",
            "GB82 WEST 1234 5698 7654 33",
            "DE8937040044053201300",
            "0123456789012345",
            "GB8",
            "GB82-WEST-1234-5698-7654-32",
        ] {
            assert!(!is_valid_iban(iban), "{iban}");
        }
    }

    #[test]
    fn swift_codes_and_routing_numbers_are_checked() {
        for code in ["DEUTDEFF", "BFTVVNVX", "deutdeff500"] {
            assert!(is_valid_swift(code), "{code}");
        }
        for code in ["", "DEUTDEF", "DEUT12FF", "DEUTDEFF50", "DEUTDEFFé"] {
            assert!(!is_valid_swift(code), "{code}");
        }
        for number in ["021000021", "011401533"] {
            assert!(is_valid_routing_number(number), "{number}");
        }
        for number in ["", "021000022", "000000000", "02100002", "02100002x"] {
            assert!(!is_valid_routing_number(number), "{number}");
        }
    }
}
