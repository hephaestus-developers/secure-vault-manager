//! # crypto_wallet
//!
//! Thông tin của mục `CryptoWallet` ([`CryptoWalletDetails`]), các loại ví và mạng gợi ý,
//! và phép kiểm tra lỗi gõ của cụm từ khôi phục và địa chỉ ví.

text_record! {
    /// Thông tin của mục `CryptoWallet`, ngoài mật khẩu và trang web của ví (nằm trực
    /// tiếp trong `VaultItem`). Mọi trường đều tùy chọn.
    CryptoWalletDetails {
        /// Ứng dụng hoặc thiết bị ví, ví dụ MetaMask hay Ledger.
        wallet_app => "walletApp",
        /// Loại ví, nhập tự do hoặc chọn từ [`WALLET_TYPES`].
        wallet_type => "walletType",
        /// Cụm từ khôi phục, các từ cách nhau một dấu cách (bí mật).
        recovery_phrase => "recoveryPhrase",
        /// Passphrase BIP-39, còn gọi là "từ thứ 25" (bí mật).
        passphrase => "passphrase",
        /// Mã PIN của ví (bí mật).
        pin => "pin",
        /// Mạng của địa chỉ, nhập tự do hoặc chọn từ [`WALLET_NETWORKS`].
        network => "network",
        /// Địa chỉ ví.
        address => "address",
        /// Khóa riêng của địa chỉ (bí mật).
        private_key => "privateKey",
        /// Đường dẫn dẫn xuất (BIP-32), ví dụ `m/44'/60'/0'/0/0`.
        derivation_path => "derivationPath",
    }
}

impl CryptoWalletDetails {
    /// Phần được phép xuất hiện trong danh sách tóm tắt: ứng dụng, loại ví và mạng.
    /// Địa chỉ không phải bí mật nhưng cho phép tra ra số dư, nên không có ở đây.
    pub fn summary(&self) -> Self {
        Self {
            wallet_app: self.wallet_app.clone(),
            wallet_type: self.wallet_type.clone(),
            network: self.network.clone(),
            ..Default::default()
        }
    }
}

/// Các loại ví gợi ý cho người dùng; `wallet_type` vẫn nhận giá trị tự do.
pub const WALLET_TYPES: [&str; 5] = [
    "Software Wallet",
    "Hardware Wallet",
    "Paper Wallet",
    "Multisig Wallet",
    "Other",
];

/// Các mạng gợi ý cho người dùng; `network` vẫn nhận giá trị tự do.
pub const WALLET_NETWORKS: [&str; 10] = [
    "Bitcoin",
    "Ethereum",
    "Solana",
    "BNB Smart Chain",
    "Polygon",
    "Tron",
    "Cardano",
    "XRP Ledger",
    "Litecoin",
    "Dogecoin",
];

/// Đưa loại ví người dùng gõ về cách viết trong [`WALLET_TYPES`]; giá trị không nhận
/// ra được giữ nguyên.
pub fn wallet_type_name(value: &str) -> String {
    known_name(&WALLET_TYPES, value)
}

/// Đưa tên mạng người dùng gõ về cách viết trong [`WALLET_NETWORKS`]; giá trị không
/// nhận ra được giữ nguyên.
pub fn wallet_network_name(value: &str) -> String {
    known_name(&WALLET_NETWORKS, value)
}

fn known_name(names: &[&str], value: &str) -> String {
    names
        .iter()
        .find(|name| value.trim().eq_ignore_ascii_case(name))
        .map_or_else(|| value.to_string(), |name| name.to_string())
}

/// `value` có số từ của một cụm từ khôi phục: BIP-39 (12, 15, 18, 21, 24), Monero
/// (13, 25) hoặc SLIP-39 (20, 33). Không kiểm tra từng từ.
pub fn is_recovery_phrase_length(value: &str) -> bool {
    matches!(
        value.split_whitespace().count(),
        12 | 13 | 15 | 18 | 20 | 21 | 24 | 25 | 33
    )
}

/// `value` có thể là một địa chỉ ví đầy đủ. Địa chỉ `0x` được kiểm tra chữ số và độ
/// dài; địa chỉ `bc1`, `ltc1` và `addr1` được kiểm tra cả checksum; các dạng khác
/// (kể cả tên miền như `name.eth`) chỉ cần không chứa khoảng trắng.
pub fn is_plausible_wallet_address(value: &str) -> bool {
    let address = value.trim();
    if address.is_empty() || address.contains(char::is_whitespace) {
        return false;
    }
    if address.contains('.') {
        return true;
    }
    if let Some(digits) = address
        .strip_prefix("0x")
        .or_else(|| address.strip_prefix("0X"))
    {
        // 40 chữ số với các mạng EVM, tối đa 64 với Sui, Aptos và Starknet.
        return matches!(digits.len(), 40 | 62..=64)
            && digits.bytes().all(|b| b.is_ascii_hexdigit());
    }
    let lower = address.to_ascii_lowercase();
    if ["bc1", "ltc1", "addr1"]
        .iter()
        .any(|p| lower.starts_with(p))
    {
        // Bech32 không cho phép lẫn chữ hoa và chữ thường.
        return (address == lower || address == address.to_ascii_uppercase())
            && has_bech32_checksum(&lower);
    }
    true
}

/// `address` (chữ thường) có checksum Bech32 (BIP-173) hoặc Bech32m (BIP-350) đúng.
fn has_bech32_checksum(address: &str) -> bool {
    const CHARSET: &str = "qpzry9x8gf2tvdw0s3jn54khce6mua7l";
    const GENERATOR: [u32; 5] = [
        0x3b6a_57b2,
        0x2650_8e6d,
        0x1ea1_19fa,
        0x3d42_33dd,
        0x2a14_62b3,
    ];
    let Some((prefix, data)) = address.rsplit_once('1') else {
        return false;
    };
    if data.len() < 6 {
        return false;
    }
    let values: Option<Vec<u32>> = data
        .chars()
        .map(|c| CHARSET.find(c).map(|i| i as u32))
        .collect();
    let Some(values) = values else {
        return false;
    };
    let checksum = prefix
        .bytes()
        .map(|b| u32::from(b >> 5))
        .chain([0])
        .chain(prefix.bytes().map(|b| u32::from(b & 31)))
        .chain(values)
        .fold(1u32, |sum, value| {
            let top = sum >> 25;
            let next = (sum & 0x01ff_ffff) << 5 ^ value;
            GENERATOR
                .iter()
                .enumerate()
                .filter(|(i, _)| top >> i & 1 == 1)
                .fold(next, |next, (_, g)| next ^ g)
        });
    matches!(checksum, 1 | 0x2bc8_30a3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_value_round_trips_under_its_own_key() {
        let mut wallet = CryptoWalletDetails::default();
        assert!(wallet.is_empty());
        for (i, value) in wallet.values_mut().into_iter().enumerate() {
            *value = format!("value-{i}");
        }
        assert_eq!(CryptoWalletDetails::from_json(&wallet.to_json()), wallet);
    }

    #[test]
    fn known_names_are_recognised_and_others_kept() {
        assert_eq!(wallet_type_name(" hardware wallet "), "Hardware Wallet");
        assert_eq!(wallet_type_name("Vault"), "Vault");
        assert_eq!(wallet_network_name("bitcoin"), "Bitcoin");
        assert_eq!(wallet_network_name("Base"), "Base");
    }

    #[test]
    fn recovery_phrases_are_counted() {
        for words in [12, 15, 18, 21, 24, 25] {
            assert!(is_recovery_phrase_length(&"word ".repeat(words)), "{words}");
        }
        for words in [0, 1, 11, 14, 23, 26] {
            assert!(
                !is_recovery_phrase_length(&"word\n".repeat(words)),
                "{words}"
            );
        }
    }

    #[test]
    fn wallet_addresses_are_checked() {
        for address in [
            "0x52908400098527886E0F7030069857D2E4169EE7",
            "bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t4",
            "BC1QW508D6QEJXTDG4Y5R3ZARVARY0C5XW7KV8F3T4",
            "bc1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vqzk5jj0",
            "1BvBMSEYstWetqTFn5Au4m4GFg7xJaNVN2",
            "vitalik.eth",
        ] {
            assert!(is_plausible_wallet_address(address), "{address}");
        }
        for address in [
            "",
            "0x52908400098527886E0F7030069857D2E4169EE",
            "0x52908400098527886E0F7030069857D2E4169EEg",
            "bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t5",
            "bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3T4",
            "bc1",
            "bc1é",
            "1BvBMSEYstWetq TFn5Au4m4GFg7xJaNVN2",
        ] {
            assert!(!is_plausible_wallet_address(address), "{address}");
        }
    }
}
