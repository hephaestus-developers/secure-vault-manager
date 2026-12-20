//! Declarative description of the fields each item category shows, shared by
//! the read-only inspector and the editor.

use svm_domain::{
    bank_account_type_name, database_type_id, database_type_name, is_plausible_wallet_address,
    is_recovery_phrase_length, is_valid_iban, is_valid_routing_number, is_valid_swift,
    wallet_network_name, wallet_type_name, wifi_security_name, Category, VaultItem,
    BANK_ACCOUNT_TYPES, GROUP_ADDITIONAL, GROUP_INTERNET, WALLET_TYPES, WIFI_NO_SECURITY,
};

use crate::i18n::{tr, tr_args};

/// Item types the user can pick. Passkeys are part of logins, not a type.
pub const ALL_CATEGORIES: [Category; 11] = Category::CREATABLE;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    Username,
    Password,
    Website,
    TotpSecret,
    CardNumber,
    CardExpiry,
    CardCvv,
    CardType,
    CardValidFrom,
    CardBank,
    CardPhoneLocal,
    CardPhoneTollFree,
    CardPhoneIntl,
    CardPin,
    CardCreditLimit,
    CardCashLimit,
    FirstName,
    Initial,
    LastName,
    Gender,
    BirthDate,
    Occupation,
    Company,
    Department,
    JobTitle,
    Street,
    District,
    City,
    State,
    PostalCode,
    Country,
    PhoneDefault,
    PhoneHome,
    PhoneCell,
    PhoneBusiness,
    Email,
    InternetUsername,
    DbType,
    DbHost,
    DbPort,
    DbName,
    ServerConsoleUrl,
    ServerConsoleUsername,
    ServerConsolePassword,
    ServerProviderName,
    ServerProviderWebsite,
    ServerSupportUrl,
    ServerSupportPhone,
    WifiSsid,
    WifiSecurity,
    /// "Yes" or empty.
    WifiHidden,
    WifiBaseStationName,
    WifiBaseStationPassword,
    WifiServerAddress,
    WifiAirportId,
    WifiStoragePassword,
    BankName,
    BankAccountType,
    BankAccountNumber,
    BankRoutingNumber,
    BankSwift,
    BankIban,
    BankPin,
    BankBranchName,
    BankBranchPhone,
    BankBranchAddress,
    WalletApp,
    WalletType,
    WalletRecoveryPhrase,
    WalletPassphrase,
    WalletPin,
    WalletNetwork,
    WalletAddress,
    WalletPrivateKey,
    WalletDerivationPath,
    SshPrivateKey,
    SshPublicKey,
    SshFingerprint,
}

#[derive(Clone, Copy)]
pub struct FieldSpec {
    pub field: Field,
    pub label: &'static str,
    pub placeholder: &'static str,
    /// Masked until revealed, and cleared from the clipboard after copying.
    pub concealed: bool,
    /// Rendered in a monospace face (keys, fingerprints, numbers).
    pub mono: bool,
    /// Title of the optional group the field belongs to; `None` for the
    /// category's primary details.
    pub group: Option<&'static str>,
}

impl FieldSpec {
    const fn within(mut self, group: &'static str) -> Self {
        self.group = Some(group);
        self
    }
}

const fn spec(field: Field, label: &'static str, placeholder: &'static str) -> FieldSpec {
    FieldSpec {
        field,
        label,
        placeholder,
        concealed: false,
        mono: false,
        group: None,
    }
}

const fn secret(field: Field, label: &'static str, placeholder: &'static str) -> FieldSpec {
    FieldSpec {
        field,
        label,
        placeholder,
        concealed: true,
        mono: true,
        group: None,
    }
}

const fn mono(field: Field, label: &'static str, placeholder: &'static str) -> FieldSpec {
    FieldSpec {
        field,
        label,
        placeholder,
        concealed: false,
        mono: true,
        group: None,
    }
}

pub fn category_label(category: Category) -> &'static str {
    match category {
        Category::Login => "Logins",
        Category::Passkey => "Passkeys",
        Category::Card => "Credit Cards",
        Category::Identity => "Identities",
        Category::SecureNote => "Secure Notes",
        Category::SshKey => "SSH Keys",
        Category::Database => "Databases",
        Category::Server => "Servers",
        Category::Wifi => "Wi-Fi Networks",
        Category::BankAccount => "Bank Accounts",
        Category::CryptoWallet => "Crypto Wallets",
        Category::Environment => "Environments",
    }
}

pub fn category_icon(category: Category) -> &'static str {
    match category {
        Category::Login => "category_login",
        Category::Passkey => "category_passkey",
        Category::Card => "category_card",
        Category::Identity => "category_identity",
        Category::SecureNote => "category_note",
        Category::SshKey => "category_ssh",
        Category::Database => "category_database",
        Category::Server => "category_server",
        Category::Wifi => "category_wifi",
        Category::BankAccount => "category_bank",
        Category::CryptoWallet => "category_wallet",
        Category::Environment => "category_environment",
    }
}

/// Index into the palette's six category tones.
pub fn category_tone(category: Category) -> usize {
    match category {
        Category::Login | Category::Server => 0,
        Category::Passkey | Category::Wifi => 1,
        Category::Card | Category::BankAccount => 2,
        Category::Identity | Category::Environment => 3,
        Category::SecureNote | Category::Database => 4,
        Category::SshKey | Category::CryptoWallet => 5,
    }
}

/// Title of the primary details card.
pub fn section_title(category: Category) -> &'static str {
    match category {
        // Passkey items from before v4 are shown, and saved, as logins.
        Category::Login | Category::Passkey => "Login Credentials",
        Category::Card => "Credit Card Details",
        Category::Identity => "Identity Profile",
        Category::SecureNote => "Secure Note Content",
        Category::SshKey => "SSH Key Credentials",
        Category::Database => "Database Connection Details",
        Category::Server => "Server Credentials",
        Category::Wifi => "Wi-Fi Network Credentials",
        Category::BankAccount => "Bank Account Details",
        Category::CryptoWallet => "Crypto Wallet Details",
        Category::Environment => "Variables",
    }
}

/// Whether items of `category` keep several websites, each with its autofill rule.
pub fn has_website_rules(category: Category) -> bool {
    matches!(category, Category::Login | Category::Database)
}

const CONTACT: &str = "Contact Information";
const ADDITIONAL: &str = "Additional Details";
const WORK: &str = "Work";
const ADDRESS: &str = "Address & Phones";
const INTERNET: &str = "Internet Details";
const CONSOLE: &str = "Admin Console";
const PROVIDER: &str = "Hosting Provider";
const BASE_STATION: &str = "Base Station";
const BRANCH: &str = "Branch Information";
const WALLET: &str = "Wallet";

/// Whether `field` holds an address that can be opened in the browser.
pub fn is_link(field: Field) -> bool {
    use Field::*;
    matches!(
        field,
        Website | ServerConsoleUrl | ServerProviderWebsite | ServerSupportUrl | WifiServerAddress
    )
}

/// What looks mistyped in `value`, shown under its input. Only a hint: saving is
/// never refused, as other banks and wallets may use other formats.
pub fn input_hint(field: Field, value: &str) -> Option<&'static str> {
    if value.trim().is_empty() {
        return None;
    }
    match field {
        Field::BankIban if !is_valid_iban(value) => {
            Some("This does not look like a complete IBAN. Check it for typing mistakes.")
        }
        Field::BankSwift if !is_valid_swift(value) => {
            Some("A SWIFT / BIC code has 8 or 11 letters and digits, such as DEUTDEFF.")
        }
        Field::BankRoutingNumber if !is_valid_routing_number(value) => {
            Some("This is not a valid US routing number. Ignore this for banks elsewhere.")
        }
        Field::WalletRecoveryPhrase if !is_recovery_phrase_length(value) => {
            Some("A recovery phrase usually has 12, 15, 18, 21, or 24 words. Check that none is missing.")
        }
        Field::WalletAddress if !is_plausible_wallet_address(value) => {
            Some("This does not look like a complete wallet address. Check it before sending anything to it.")
        }
        _ => None,
    }
}

/// Whether the editor offers to generate a password for `field`.
pub fn can_generate(field: Field) -> bool {
    matches!(
        field,
        Field::Password
            | Field::ServerConsolePassword
            | Field::WifiBaseStationPassword
            | Field::WifiStoragePassword
    )
}

/// Titles of the field groups of `category`, in order; `None` is the primary one.
pub fn groups(category: Category) -> Vec<Option<&'static str>> {
    let mut groups: Vec<_> = fields(category).iter().map(|s| s.group).collect();
    groups.dedup();
    groups
}

/// Title of the group of `category` that shows custom fields saved under `key`;
/// `None` when they belong among the item's general custom fields.
pub fn custom_group(category: Category, key: &str) -> Option<&'static str> {
    let title = match key {
        GROUP_ADDITIONAL => ADDITIONAL,
        GROUP_INTERNET => INTERNET,
        _ => return None,
    };
    groups(category).contains(&Some(title)).then_some(title)
}

pub fn fields(category: Category) -> Vec<FieldSpec> {
    use Field::*;
    match category {
        Category::Login | Category::Passkey => vec![
            spec(Username, "Username / Email", "user@example.com"),
            secret(Password, "Password", "Account password"),
            spec(Website, "Website / URL", "https://example.com/login"),
            secret(
                TotpSecret,
                "One-Time Code (2FA)",
                "otpauth://… or BASE32 secret",
            ),
        ],
        Category::Card => vec![
            spec(Username, "Cardholder Name", "NAME ON CARD"),
            spec(CardType, "Card Type", "Visa, Mastercard, JCB..."),
            secret(CardNumber, "Card Number", "4111 2222 3333 4444"),
            mono(CardValidFrom, "Valid From (MM/YY)", "12/23"),
            mono(CardExpiry, "Expires (MM/YY)", "12/28"),
            secret(CardCvv, "Security Code (CVV)", "123"),
            spec(CardBank, "Issuing Bank", "Bank name").within(CONTACT),
            spec(CardPhoneLocal, "Phone (Local)", "1900 1234").within(CONTACT),
            spec(CardPhoneTollFree, "Phone (Toll Free)", "1800 1234").within(CONTACT),
            spec(CardPhoneIntl, "Phone (International)", "+84 24 1234 5678").within(CONTACT),
            spec(Website, "Website", "https://bank.example.com").within(CONTACT),
            secret(CardPin, "PIN", "Card PIN").within(ADDITIONAL),
            spec(CardCreditLimit, "Credit Limit", "50,000,000 VND").within(ADDITIONAL),
            spec(CardCashLimit, "Cash Withdrawal Limit", "10,000,000 VND").within(ADDITIONAL),
        ],
        Category::Identity => vec![
            spec(Username, "Full Name", "Full legal name"),
            spec(FirstName, "First Name", "First name"),
            spec(Initial, "Initial", "Middle name or initial"),
            spec(LastName, "Last Name", "Last name"),
            spec(Gender, "Gender", "Gender"),
            mono(BirthDate, "Birth Date", "DD/MM/YYYY"),
            secret(
                CardNumber,
                "ID / Passport Number",
                "National ID or Passport",
            ),
            spec(Occupation, "Occupation", "Engineer").within(WORK),
            spec(Company, "Company", "Company name").within(WORK),
            spec(Department, "Department", "Engineering").within(WORK),
            spec(JobTitle, "Job Title", "Team Lead").within(WORK),
            spec(Street, "Street Address", "12 Example Street").within(ADDRESS),
            spec(District, "Ward / District", "Ward, district").within(ADDRESS),
            spec(City, "City", "City name").within(ADDRESS),
            spec(State, "State / Province", "State or province").within(ADDRESS),
            mono(PostalCode, "Postal Code", "100000").within(ADDRESS),
            spec(Country, "Country", "Vietnam").within(ADDRESS),
            spec(PhoneDefault, "Phone (Default)", "0901 234 567").within(ADDRESS),
            spec(PhoneHome, "Phone (Home)", "024 1234 5678").within(ADDRESS),
            spec(PhoneCell, "Phone (Cell)", "0901 234 567").within(ADDRESS),
            spec(PhoneBusiness, "Phone (Business)", "024 1234 5678").within(ADDRESS),
            spec(Email, "Email", "contact@domain.com").within(INTERNET),
            spec(Website, "Website", "https://example.com").within(INTERNET),
            spec(InternetUsername, "Username", "Usual online username").within(INTERNET),
        ],
        Category::SecureNote => vec![],
        Category::SshKey => vec![
            secret(
                SshPrivateKey,
                "Private Key",
                "-----BEGIN OPENSSH PRIVATE KEY-----",
            ),
            secret(Password, "Key Passphrase", "Optional passphrase"),
            mono(SshPublicKey, "Public Key", "ssh-ed25519 AAAAC3..."),
            mono(
                SshFingerprint,
                "Key Fingerprint (SHA256)",
                "SHA256:abc123...",
            ),
        ],
        Category::Database => vec![
            spec(DbType, "Database Type", "PostgreSQL, MySQL, Oracle..."),
            mono(DbHost, "Database Host", "localhost"),
            mono(DbPort, "Database Port", "5432"),
            mono(DbName, "Database Name", "app"),
            spec(Username, "Username", "Database user"),
            secret(Password, "Password", "Account password"),
            spec(Website, "Management URL", "https://console.example.com").within(ADDITIONAL),
        ],
        Category::Server => vec![
            mono(
                Website,
                "Server Host / IP Address",
                "192.168.1.100 or server.domain.com",
            ),
            spec(Username, "Admin Username", "root / admin"),
            secret(Password, "Password / Root Secret", "root_password"),
            spec(
                ServerConsoleUrl,
                "Console URL",
                "https://console.example.com",
            )
            .within(CONSOLE),
            spec(ServerConsoleUsername, "Console Username", "admin").within(CONSOLE),
            secret(
                ServerConsolePassword,
                "Console Password",
                "Account password",
            )
            .within(CONSOLE),
            spec(ServerProviderName, "Provider Name", "Company name").within(PROVIDER),
            spec(
                ServerProviderWebsite,
                "Provider Website",
                "https://example.com",
            )
            .within(PROVIDER),
            spec(
                ServerSupportUrl,
                "Support URL",
                "https://support.example.com",
            )
            .within(PROVIDER),
            spec(ServerSupportPhone, "Support Phone", "1900 1234").within(PROVIDER),
        ],
        Category::BankAccount => vec![
            spec(BankName, "Bank Name", "Bank name"),
            spec(Username, "Name on Account", "Full legal name"),
            spec(BankAccountType, "Account Type", "Checking, Savings, ATM..."),
            secret(BankAccountNumber, "Account Number", "0123456789"),
            mono(BankRoutingNumber, "Routing Number", "021000021"),
            mono(BankSwift, "SWIFT / BIC", "DEUTDEFF"),
            secret(BankIban, "IBAN", "DE89 3704 0044 0532 0130 00"),
            secret(BankPin, "PIN", "Account PIN"),
            spec(Website, "Website", "https://bank.example.com"),
            spec(BankBranchName, "Branch Name", "Main branch").within(BRANCH),
            spec(BankBranchPhone, "Branch Phone", "024 1234 5678").within(BRANCH),
            spec(BankBranchAddress, "Branch Address", "12 Example Street").within(BRANCH),
        ],
        // The variables are custom fields.
        Category::Environment => Vec::new(),
        Category::CryptoWallet => vec![
            spec(WalletApp, "Wallet App / Device", "MetaMask, Ledger..."),
            spec(
                WalletType,
                "Wallet Type",
                "Software Wallet, Hardware Wallet...",
            ),
            secret(
                WalletRecoveryPhrase,
                "Recovery Phrase",
                "12 or 24 words, in order",
            ),
            secret(
                WalletPassphrase,
                "Passphrase (25th Word)",
                "Optional passphrase",
            ),
            secret(Password, "Password", "Account password"),
            secret(WalletPin, "PIN", "Wallet PIN"),
            spec(Website, "Website", "https://wallet.example.com"),
            spec(WalletNetwork, "Network", "Bitcoin, Ethereum, Solana...").within(WALLET),
            mono(WalletAddress, "Wallet Address", "0x… or bc1…").within(WALLET),
            secret(
                WalletPrivateKey,
                "Private Key",
                "Private key of this address",
            )
            .within(WALLET),
            mono(WalletDerivationPath, "Derivation Path", "m/44'/60'/0'/0/0").within(WALLET),
        ],
        Category::Wifi => vec![
            spec(WifiSsid, "Network Name (SSID)", "MyHome_5GHz"),
            spec(WifiSecurity, "Security Type", "WPA2/WPA3"),
            secret(
                Password,
                "Wi-Fi Password / Key",
                "WPA2/WPA3 network password",
            ),
            spec(WifiHidden, "Hidden Network", ""),
            spec(
                WifiBaseStationName,
                "Base Station Name",
                "Living Room Router",
            )
            .within(BASE_STATION),
            secret(
                WifiBaseStationPassword,
                "Base Station Password",
                "Account password",
            )
            .within(BASE_STATION),
            mono(WifiServerAddress, "Server / IP Address", "192.168.1.1").within(BASE_STATION),
            mono(WifiAirportId, "AirPort ID", "00:1A:2B:3C:4D:5E").within(BASE_STATION),
            secret(
                WifiStoragePassword,
                "Attached Storage Password",
                "Account password",
            )
            .within(BASE_STATION),
        ],
    }
}

pub fn get(item: &VaultItem, field: Field) -> String {
    use Field::*;
    match field {
        Username => item.username.clone(),
        Password => item.password.clone(),
        Website => item.website_url.clone(),
        TotpSecret => item.totp_secret.clone(),
        CardNumber => item.card_number.clone(),
        CardExpiry => item.card_expiry.clone(),
        CardCvv => item.card_cvv.clone(),
        CardType => item.card_details.card_type.clone(),
        CardValidFrom => item.card_details.valid_from.clone(),
        CardBank => item.card_details.issuing_bank.clone(),
        CardPhoneLocal => item.card_details.phone_local.clone(),
        CardPhoneTollFree => item.card_details.phone_toll_free.clone(),
        CardPhoneIntl => item.card_details.phone_intl.clone(),
        CardPin => item.card_details.pin.clone(),
        CardCreditLimit => item.card_details.credit_limit.clone(),
        CardCashLimit => item.card_details.cash_withdrawal_limit.clone(),
        FirstName => item.identity_details.first_name.clone(),
        Initial => item.identity_details.initial.clone(),
        LastName => item.identity_details.last_name.clone(),
        Gender => item.identity_details.gender.clone(),
        BirthDate => item.identity_details.birth_date.clone(),
        Occupation => item.identity_details.occupation.clone(),
        Company => item.identity_details.company.clone(),
        Department => item.identity_details.department.clone(),
        JobTitle => item.identity_details.job_title.clone(),
        Street => item.identity_details.street.clone(),
        District => item.identity_details.district.clone(),
        City => item.identity_details.city.clone(),
        State => item.identity_details.state.clone(),
        PostalCode => item.identity_details.postal_code.clone(),
        Country => item.identity_details.country.clone(),
        PhoneDefault => item.identity_details.phone_default.clone(),
        PhoneHome => item.identity_details.phone_home.clone(),
        PhoneCell => item.identity_details.phone_cell.clone(),
        PhoneBusiness => item.identity_details.phone_business.clone(),
        Email => item.identity_details.email.clone(),
        InternetUsername => item.identity_details.internet_username.clone(),
        DbType => database_type_name(&item.db_type),
        DbHost => item.db_host.clone(),
        DbPort => {
            if item.db_port > 0 {
                item.db_port.to_string()
            } else {
                String::new()
            }
        }
        DbName => item.db_name.clone(),
        ServerConsoleUrl => item.server_details.console_url.clone(),
        ServerConsoleUsername => item.server_details.console_username.clone(),
        ServerConsolePassword => item.server_details.console_password.clone(),
        ServerProviderName => item.server_details.provider_name.clone(),
        ServerProviderWebsite => item.server_details.provider_website.clone(),
        ServerSupportUrl => item.server_details.support_url.clone(),
        ServerSupportPhone => item.server_details.support_phone.clone(),
        WifiSsid => item.wifi_ssid.clone(),
        BankAccountType => {
            let name = &item.bank_account_details.account_type;
            if BANK_ACCOUNT_TYPES.contains(&name.as_str()) {
                tr(name).to_string()
            } else {
                name.clone()
            }
        }
        BankName => item.bank_account_details.bank_name.clone(),
        BankAccountNumber => item.bank_account_details.account_number.clone(),
        BankRoutingNumber => item.bank_account_details.routing_number.clone(),
        BankSwift => item.bank_account_details.swift.clone(),
        BankIban => item.bank_account_details.iban.clone(),
        BankPin => item.bank_account_details.pin.clone(),
        BankBranchName => item.bank_account_details.branch_name.clone(),
        BankBranchPhone => item.bank_account_details.branch_phone.clone(),
        BankBranchAddress => item.bank_account_details.branch_address.clone(),
        WalletApp => item.crypto_wallet_details.wallet_app.clone(),
        WalletType => {
            let name = &item.crypto_wallet_details.wallet_type;
            if WALLET_TYPES.contains(&name.as_str()) {
                tr(name).to_string()
            } else {
                name.clone()
            }
        }
        WalletRecoveryPhrase => item.crypto_wallet_details.recovery_phrase.clone(),
        WalletPassphrase => item.crypto_wallet_details.passphrase.clone(),
        WalletPin => item.crypto_wallet_details.pin.clone(),
        WalletNetwork => item.crypto_wallet_details.network.clone(),
        WalletAddress => item.crypto_wallet_details.address.clone(),
        WalletPrivateKey => item.crypto_wallet_details.private_key.clone(),
        WalletDerivationPath => item.crypto_wallet_details.derivation_path.clone(),
        WifiSecurity if item.wifi_security == WIFI_NO_SECURITY => tr(WIFI_NO_SECURITY).to_string(),
        WifiSecurity => item.wifi_security.clone(),
        WifiHidden if item.wifi_hidden => tr("Yes").to_string(),
        WifiHidden => String::new(),
        WifiBaseStationName => item.wifi_details.base_station_name.clone(),
        WifiBaseStationPassword => item.wifi_details.base_station_password.clone(),
        WifiServerAddress => item.wifi_details.server_address.clone(),
        WifiAirportId => item.wifi_details.airport_id.clone(),
        WifiStoragePassword => item.wifi_details.attached_storage_password.clone(),
        SshPrivateKey => item.ssh_private_key.clone(),
        SshPublicKey => item.ssh_public_key.clone(),
        SshFingerprint => item.ssh_fingerprint.clone(),
    }
}

/// Writes an edited value back. Read-only metadata is ignored.
pub fn set(item: &mut VaultItem, field: Field, value: String) {
    use Field::*;
    match field {
        Username => item.username = value,
        Password => item.password = value,
        Website => item.website_url = value,
        TotpSecret => {
            item.has_totp = !value.trim().is_empty();
            item.totp_secret = value;
        }
        CardNumber => item.card_number = value,
        CardExpiry => item.card_expiry = value,
        CardCvv => item.card_cvv = value,
        CardType => item.card_details.card_type = value,
        CardValidFrom => item.card_details.valid_from = value,
        CardBank => item.card_details.issuing_bank = value,
        CardPhoneLocal => item.card_details.phone_local = value,
        CardPhoneTollFree => item.card_details.phone_toll_free = value,
        CardPhoneIntl => item.card_details.phone_intl = value,
        CardPin => item.card_details.pin = value,
        CardCreditLimit => item.card_details.credit_limit = value,
        CardCashLimit => item.card_details.cash_withdrawal_limit = value,
        FirstName => item.identity_details.first_name = value,
        Initial => item.identity_details.initial = value,
        LastName => item.identity_details.last_name = value,
        Gender => item.identity_details.gender = value,
        BirthDate => item.identity_details.birth_date = value,
        Occupation => item.identity_details.occupation = value,
        Company => item.identity_details.company = value,
        Department => item.identity_details.department = value,
        JobTitle => item.identity_details.job_title = value,
        Street => item.identity_details.street = value,
        District => item.identity_details.district = value,
        City => item.identity_details.city = value,
        State => item.identity_details.state = value,
        PostalCode => item.identity_details.postal_code = value,
        Country => item.identity_details.country = value,
        PhoneDefault => item.identity_details.phone_default = value,
        PhoneHome => item.identity_details.phone_home = value,
        PhoneCell => item.identity_details.phone_cell = value,
        PhoneBusiness => item.identity_details.phone_business = value,
        Email => item.identity_details.email = value,
        InternetUsername => item.identity_details.internet_username = value,
        DbType => item.db_type = database_type_id(&value),
        DbHost => item.db_host = value,
        DbPort => item.db_port = value.trim().parse().unwrap_or(0),
        DbName => item.db_name = value,
        ServerConsoleUrl => item.server_details.console_url = value,
        ServerConsoleUsername => item.server_details.console_username = value,
        ServerConsolePassword => item.server_details.console_password = value,
        ServerProviderName => item.server_details.provider_name = value,
        ServerProviderWebsite => item.server_details.provider_website = value,
        ServerSupportUrl => item.server_details.support_url = value,
        ServerSupportPhone => item.server_details.support_phone = value,
        WifiSsid => item.wifi_ssid = value,
        // Known types are shown translated and stored in English.
        BankAccountType => {
            item.bank_account_details.account_type = BANK_ACCOUNT_TYPES
                .into_iter()
                .find(|name| value.trim() == tr(name).as_ref())
                .map_or_else(|| bank_account_type_name(&value), str::to_string)
        }
        BankName => item.bank_account_details.bank_name = value,
        BankAccountNumber => item.bank_account_details.account_number = value,
        BankRoutingNumber => item.bank_account_details.routing_number = value,
        BankSwift => item.bank_account_details.swift = value,
        BankIban => item.bank_account_details.iban = value,
        BankPin => item.bank_account_details.pin = value,
        BankBranchName => item.bank_account_details.branch_name = value,
        BankBranchPhone => item.bank_account_details.branch_phone = value,
        BankBranchAddress => item.bank_account_details.branch_address = value,
        WalletApp => item.crypto_wallet_details.wallet_app = value,
        WalletType => {
            item.crypto_wallet_details.wallet_type = WALLET_TYPES
                .into_iter()
                .find(|name| value.trim() == tr(name).as_ref())
                .map_or_else(|| wallet_type_name(&value), str::to_string)
        }
        WalletRecoveryPhrase => item.crypto_wallet_details.recovery_phrase = value,
        WalletPassphrase => item.crypto_wallet_details.passphrase = value,
        WalletPin => item.crypto_wallet_details.pin = value,
        WalletNetwork => item.crypto_wallet_details.network = wallet_network_name(&value),
        WalletAddress => item.crypto_wallet_details.address = value,
        WalletPrivateKey => item.crypto_wallet_details.private_key = value,
        WalletDerivationPath => item.crypto_wallet_details.derivation_path = value,
        // "No Security" is shown translated and stored in English.
        WifiSecurity if value.trim() == tr(WIFI_NO_SECURITY).as_ref() => {
            item.wifi_security = WIFI_NO_SECURITY.to_string()
        }
        WifiSecurity => item.wifi_security = wifi_security_name(&value),
        WifiHidden => item.wifi_hidden = !value.is_empty(),
        WifiBaseStationName => item.wifi_details.base_station_name = value,
        WifiBaseStationPassword => item.wifi_details.base_station_password = value,
        WifiServerAddress => item.wifi_details.server_address = value,
        WifiAirportId => item.wifi_details.airport_id = value,
        WifiStoragePassword => item.wifi_details.attached_storage_password = value,
        SshPrivateKey => item.ssh_private_key = value,
        SshPublicKey => item.ssh_public_key = value,
        SshFingerprint => item.ssh_fingerprint = value,
    }
}

fn join_present<const N: usize>(parts: [&String; N], separator: &str) -> String {
    parts
        .into_iter()
        .filter(|part| !part.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(separator)
}

/// One line under the title in the item list.
pub fn subtitle(item: &VaultItem) -> String {
    match item.category {
        Category::Card => join_present(
            [
                &item.card_details.card_type,
                &item.username,
                &item.card_expiry,
            ],
            " · ",
        ),
        Category::Identity => {
            let id = &item.identity_details;
            let names = [&id.first_name, &id.initial, &id.last_name];
            if !item.username.is_empty() {
                item.username.clone()
            } else if names.iter().any(|name| !name.is_empty()) {
                join_present(names, " ")
            } else {
                id.email.clone()
            }
        }
        Category::Wifi => item.wifi_ssid.clone(),
        Category::BankAccount => join_present(
            [&item.bank_account_details.bank_name, &item.username],
            " · ",
        ),
        Category::CryptoWallet => join_present(
            [
                &item.crypto_wallet_details.wallet_app,
                &item.crypto_wallet_details.network,
            ],
            " · ",
        ),
        Category::SshKey => item.ssh_fingerprint.clone(),
        Category::Environment => {
            let count = item.custom_fields.len().to_string();
            tr_args("%1 variables", &[&count]).to_string()
        }
        Category::Database => {
            if item.db_host.is_empty() {
                database_type_name(&item.db_type)
            } else if item.db_type.is_empty() {
                item.db_host.clone()
            } else {
                format!("{} · {}", database_type_name(&item.db_type), item.db_host)
            }
        }
        _ => {
            if item.username.is_empty() {
                item.website_url.clone()
            } else {
                item.username.clone()
            }
        }
    }
}

/// The name of `field` in an `svm://` reference; see `svm_domain::item_field`.
pub fn reference_name(field: Field) -> Option<&'static str> {
    use Field::*;
    Some(match field {
        Username => "username",
        Password => "password",
        Website => "url",
        TotpSecret => "totp",
        CardNumber => "card-number",
        CardExpiry => "card-expiry",
        CardCvv => "card-cvv",
        CardPin => "card-pin",
        BankAccountNumber => "account-number",
        BankIban => "iban",
        BankSwift => "swift",
        BankPin => "account-pin",
        WalletRecoveryPhrase => "recovery-phrase",
        WalletPassphrase => "wallet-passphrase",
        WalletPin => "wallet-pin",
        WalletAddress => "wallet-address",
        WalletPrivateKey => "wallet-private-key",
        DbType => "type",
        DbHost => "host",
        DbPort => "port",
        DbName => "database",
        ServerConsoleUrl => "console-url",
        ServerConsoleUsername => "console-username",
        ServerConsolePassword => "console-password",
        WifiSsid => "ssid",
        WifiBaseStationPassword => "base-station-password",
        WifiStoragePassword => "storage-password",
        SshPrivateKey => "private-key",
        SshPublicKey => "public-key",
        SshFingerprint => "fingerprint",
        _ => return None,
    })
}

/// Human-readable COSE algorithm.
pub fn format_passkey_algorithm(cose: i32) -> String {
    match cose {
        -7 => "ES256 (ECDSA P-256 / SHA-256) • COSE -7".into(),
        -8 => "EdDSA (Ed25519 / Ed448) • COSE -8".into(),
        -35 => "ES384 (ECDSA P-384 / SHA-384) • COSE -35".into(),
        -36 => "ES512 (ECDSA P-521 / SHA-512) • COSE -36".into(),
        -37 => "PS256 (RSASSA-PSS / SHA-256) • COSE -37".into(),
        -257 => "RS256 (RSASSA-PKCS1-v1_5 / SHA-256) • COSE -257".into(),
        0 => String::new(),
        other => format!("COSE {other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_editable_field_round_trips() {
        for category in ALL_CATEGORIES {
            for spec in fields(category) {
                let mut item = VaultItem::default();
                let value = match spec.field {
                    Field::DbPort => "6543",
                    _ => "value-1",
                };
                set(&mut item, spec.field, value.to_string());
                // Shown as a translated "Yes", whatever was entered.
                if spec.field == Field::WifiHidden {
                    assert!(item.wifi_hidden && !get(&item, spec.field).is_empty());
                    set(&mut item, spec.field, String::new());
                    assert!(!item.wifi_hidden && get(&item, spec.field).is_empty());
                    continue;
                }
                assert_eq!(
                    get(&item, spec.field),
                    value,
                    "{category:?}/{:?}",
                    spec.field
                );
            }
        }
    }

    #[test]
    fn references_name_the_field_shown() {
        for category in ALL_CATEGORIES {
            for spec in fields(category) {
                let Some(name) = reference_name(spec.field) else {
                    assert!(!spec.concealed, "{:?}", spec.field);
                    continue;
                };
                let mut item = VaultItem::default();
                set(&mut item, spec.field, "6543".to_string());
                let value = svm_domain::item_field(&item, name);
                // The type of a database is stored as an ID.
                if spec.field != Field::DbType {
                    assert_eq!(value.as_deref(), Ok("6543"), "{name}");
                }
            }
        }
    }

    #[test]
    fn card_fields_come_in_three_groups_and_hide_the_secrets() {
        let specs = fields(Category::Card);
        let mut groups: Vec<_> = specs.iter().map(|s| s.group).collect();
        groups.dedup();
        assert_eq!(groups, [None, Some(CONTACT), Some(ADDITIONAL)]);
        let concealed: Vec<_> = specs
            .iter()
            .filter(|s| s.concealed)
            .map(|s| s.field)
            .collect();
        assert_eq!(
            concealed,
            [Field::CardNumber, Field::CardCvv, Field::CardPin]
        );
    }

    #[test]
    fn bank_account_fields_hide_the_secrets_and_keep_types_in_english() {
        assert_eq!(groups(Category::BankAccount), [None, Some(BRANCH)]);
        let concealed: Vec<_> = fields(Category::BankAccount)
            .iter()
            .filter(|s| s.concealed)
            .map(|s| s.field)
            .collect();
        assert_eq!(
            concealed,
            [Field::BankAccountNumber, Field::BankIban, Field::BankPin]
        );
        let mut item = VaultItem::default();
        for name in BANK_ACCOUNT_TYPES {
            set(&mut item, Field::BankAccountType, tr(name).to_string());
            assert_eq!(item.bank_account_details.account_type, name);
            assert_eq!(get(&item, Field::BankAccountType), tr(name).as_ref());
        }
        assert!(input_hint(Field::BankSwift, "DEUT").is_some());
        assert!(input_hint(Field::BankSwift, "DEUTDEFF").is_none());
        assert!(input_hint(Field::BankIban, " ").is_none());
        assert!(input_hint(Field::BankAccountNumber, "x").is_none());
    }

    #[test]
    fn crypto_wallet_fields_hide_the_secrets_and_keep_types_in_english() {
        assert_eq!(groups(Category::CryptoWallet), [None, Some(WALLET)]);
        let concealed: Vec<_> = fields(Category::CryptoWallet)
            .iter()
            .filter(|s| s.concealed)
            .map(|s| s.field)
            .collect();
        assert_eq!(
            concealed,
            [
                Field::WalletRecoveryPhrase,
                Field::WalletPassphrase,
                Field::Password,
                Field::WalletPin,
                Field::WalletPrivateKey
            ]
        );
        let mut item = VaultItem::default();
        for name in WALLET_TYPES {
            set(&mut item, Field::WalletType, tr(name).to_string());
            assert_eq!(item.crypto_wallet_details.wallet_type, name);
            assert_eq!(get(&item, Field::WalletType), tr(name).as_ref());
        }
        assert!(input_hint(Field::WalletRecoveryPhrase, "abandon ability").is_some());
        assert!(input_hint(Field::WalletRecoveryPhrase, &"abandon ".repeat(12)).is_none());
        assert!(input_hint(Field::WalletAddress, "0x1234").is_some());
        assert!(input_hint(Field::WalletAddress, "").is_none());
    }

    #[test]
    fn wifi_fields_come_in_two_groups_and_hide_the_secrets() {
        assert_eq!(groups(Category::Wifi), [None, Some(BASE_STATION)]);
        let concealed: Vec<_> = fields(Category::Wifi)
            .iter()
            .filter(|s| s.concealed)
            .map(|s| s.field)
            .collect();
        assert_eq!(
            concealed,
            [
                Field::Password,
                Field::WifiBaseStationPassword,
                Field::WifiStoragePassword
            ]
        );
    }

    #[test]
    fn server_fields_come_in_three_groups_and_hide_the_secrets() {
        assert_eq!(
            groups(Category::Server),
            [None, Some(CONSOLE), Some(PROVIDER)]
        );
        let concealed: Vec<_> = fields(Category::Server)
            .iter()
            .filter(|s| s.concealed)
            .map(|s| s.field)
            .collect();
        assert_eq!(concealed, [Field::Password, Field::ServerConsolePassword]);
    }

    #[test]
    fn every_field_text_is_in_both_catalogs() {
        for code in ["en", "vi"] {
            let bytes = crate::assets::resource(&format!("i18n/{code}.json")).unwrap();
            let catalog = svm_domain::JsonValue::parse(&String::from_utf8_lossy(bytes)).unwrap();
            for spec in fields(Category::Card)
                .into_iter()
                .chain(fields(Category::Identity))
                .chain(fields(Category::SshKey))
                .chain(fields(Category::Database))
                .chain(fields(Category::Server))
                .chain(fields(Category::Wifi))
                .chain(fields(Category::BankAccount))
                .chain(fields(Category::CryptoWallet))
            {
                for key in [Some(spec.label), Some(spec.placeholder), spec.group]
                    .into_iter()
                    .flatten()
                    .filter(|key| !key.is_empty())
                {
                    assert!(catalog.get(key).is_some(), "{code}: {key}");
                }
            }
        }
    }

    #[test]
    fn identity_fields_come_in_four_groups_and_hide_the_secrets() {
        let specs = fields(Category::Identity);
        let mut groups: Vec<_> = specs.iter().map(|s| s.group).collect();
        groups.dedup();
        assert_eq!(groups, [None, Some(WORK), Some(ADDRESS), Some(INTERNET)]);
        let concealed: Vec<_> = specs
            .iter()
            .filter(|s| s.concealed)
            .map(|s| s.field)
            .collect();
        assert_eq!(concealed, [Field::CardNumber]);
    }

    #[test]
    fn every_suggestion_has_a_group_and_a_translation() {
        let bytes = crate::assets::resource("i18n/vi.json").unwrap();
        let catalog = svm_domain::JsonValue::parse(&String::from_utf8_lossy(bytes)).unwrap();
        for s in svm_domain::FIELD_SUGGESTIONS {
            assert!(custom_group(s.category, s.group).is_some(), "{}", s.label);
            assert!(catalog.get(s.label).is_some(), "{}", s.label);
        }
        assert_eq!(custom_group(Category::Login, GROUP_INTERNET), None);
    }

    #[test]
    fn identity_subtitle_falls_back_to_names_then_email() {
        let mut item = VaultItem {
            category: Category::Identity,
            ..Default::default()
        };
        item.identity_details.email = "an@example.com".into();
        assert_eq!(subtitle(&item), "an@example.com");
        item.identity_details.first_name = "An".into();
        item.identity_details.last_name = "Nguyen".into();
        assert_eq!(subtitle(&item), "An Nguyen");
        item.username = "Nguyễn Văn An".into();
        assert_eq!(subtitle(&item), "Nguyễn Văn An");
    }

    #[test]
    fn database_types_show_their_name_and_keep_unknown_ones() {
        let mut item = VaultItem {
            category: Category::Database,
            db_type: "postgresql".into(),
            ..Default::default()
        };
        assert_eq!(subtitle(&item), "PostgreSQL");
        item.db_host = "db.lan".into();
        assert_eq!(subtitle(&item), "PostgreSQL · db.lan");
        set(&mut item, Field::DbType, "SQL Server".into());
        assert_eq!(item.db_type, "sqlserver");
        set(&mut item, Field::DbType, "Firebird".into());
        assert_eq!(get(&item, Field::DbType), "Firebird");
        item.db_type.clear();
        assert_eq!(subtitle(&item), "db.lan");
    }

    #[test]
    fn card_subtitle_skips_missing_parts() {
        let mut item = VaultItem {
            category: Category::Card,
            card_expiry: "12/28".into(),
            ..Default::default()
        };
        assert_eq!(subtitle(&item), "12/28");
        item.card_details.card_type = "JCB".into();
        item.username = "NGUYEN VAN A".into();
        assert_eq!(subtitle(&item), "JCB · NGUYEN VAN A · 12/28");
    }

    #[test]
    fn totp_flag_follows_secret() {
        let mut item = VaultItem::default();
        set(&mut item, Field::TotpSecret, "JBSWY3DPEHPK3PXP".into());
        assert!(item.has_totp);
        set(&mut item, Field::TotpSecret, " ".into());
        assert!(!item.has_totp);
    }
}
