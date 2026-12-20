//! Tiện ích phân tích đối số dòng lệnh (`args`) và hiển thị hướng dẫn sử dụng (`print_help`) cho `svm-cli`.

use svm_transfer::TransferFormat;

/// In thông điệp hướng dẫn sử dụng chi tiết ra luồng `stdout`.
pub fn print_help() {
    println!("svm-cli 2026.12.0 - Secure Vault Manager Command Line Interface");
    println!();
    println!("USAGE:");
    println!("  svm-cli [--data-dir <DIR>] [--password <PW>] <COMMAND> [ARGS...]");
    println!("  The master password is --password before the command (or --master-password,");
    println!("  or SVM_MASTER_PASSWORD). After `item add`/`item edit`, --password is the item's.");
    println!();
    println!("COMMANDS:");
    println!("  status                                  Show vault configuration & lock status");
    println!("  init --password <PW> [--name <NAME>]    Initialize a new encrypted vault");
    println!("  vault list                              List all vault profiles");
    println!("  vault create <NAME>                     Create a new vault profile");
    println!("  vault delete <VAULT_ID>                 Delete a non-default vault profile");
    println!("  vault default <VAULT_ID>                Set the active default vault");
    println!("  item list [--category <CAT>] [--search <Q>]   List vault items");
    println!("  item get <ITEM_ID> [--reveal]           Inspect an item (secrets masked unless --reveal)");
    println!("  item add --title <T> [--username <U>] [--password <P>] [--url <URL>] [--totp <S>]");
    println!("           [--notes <N>] [--category <CAT>] [--vault <VAULT>]");
    println!("           [--field <LABEL=VALUE>]... [--secret-field <LABEL=VALUE>]...");
    println!(
        "           [CARD FLAGS | IDENTITY FLAGS | DATABASE FLAGS | SERVER FLAGS | WIFI FLAGS | BANK FLAGS |"
    );
    println!("            WALLET FLAGS]");
    println!("  item edit <ITEM_ID> [--title <T>] [--username <U>] [--password <P>] [--url <URL>]");
    println!("           [--totp <S>] [--notes <N>] [--category <CAT>] [--favorite|--unfavorite]");
    println!("           [--field <LABEL=VALUE>]... [--secret-field <LABEL=VALUE>]...");
    println!(
        "           [CARD FLAGS | IDENTITY FLAGS | DATABASE FLAGS | SERVER FLAGS | WIFI FLAGS | BANK FLAGS |"
    );
    println!("            WALLET FLAGS]");
    println!(
        "           --field adds or changes a custom field, and removes it when VALUE is empty."
    );
    println!("           Suggested for cards: Interest Rate, Issue Number. For identities: Zalo,");
    println!(
        "           Telegram, WhatsApp, Reminder Question, Reminder Answer. For databases: SID,"
    );
    println!("           Alias, Connection Options.");
    println!("           --ssh-key <FILE> reads the private key of an ssh_key item; --pass is its");
    println!("           passphrase. The public key and fingerprint are filled in from it.");
    println!("           CARD FLAGS (--category card; --username is the cardholder, --url the bank's site):");
    println!("           [--card-type <T>] [--card-number <N>] [--valid-from <MM/YY>] [--expiry <MM/YY>]");
    println!("           [--cvv <C>] [--bank <B>] [--phone-local <P>] [--phone-toll-free <P>]");
    println!("           [--phone-intl <P>] [--pin <PIN>] [--credit-limit <L>] [--cash-limit <L>]");
    println!("           IDENTITY FLAGS (--category identity; --username is the full name):");
    println!("           [--first-name <N>] [--initial <I>] [--last-name <N>] [--gender <G>]");
    println!("           [--birth-date <D>] [--id-number <N>] [--occupation <O>] [--company <C>]");
    println!("           [--department <D>] [--job-title <T>] [--street <S>] [--district <D>]");
    println!("           [--city <C>] [--state <S>] [--postal-code <P>] [--country <C>]");
    println!(
        "           [--phone <P>] [--phone-home <P>] [--phone-cell <P>] [--phone-business <P>]"
    );
    println!("           [--email <E>] [--internet-username <U>]");
    println!("           DATABASE FLAGS (--category database; --url is the management website):");
    println!("           [--db-type <T>] [--db-host <H>] [--db-port <P>] [--db-name <N>]");
    println!("           A known type such as mysql or oracle brings its default port.");
    println!("           SERVER FLAGS (--category server; --url is the host or IP address):");
    println!("           [--console-url <URL>] [--console-username <U>] [--console-password <P>]");
    println!("           [--provider <NAME>] [--provider-url <URL>] [--support-url <URL>]");
    println!("           [--support-phone <P>]");
    println!(
        "           BANK FLAGS (--category bank_account; --username is the name on the account,"
    );
    println!("           --url the bank's site):");
    println!("           [--bank-name <B>] [--account-type <T>] [--account-number <N>]");
    println!("           [--routing-number <N>] [--swift <CODE>] [--iban <IBAN>]");
    println!("           [--account-pin <PIN>] [--branch <NAME>] [--branch-phone <P>]");
    println!("           [--branch-address <A>]");
    println!("           Account types: Checking, Savings, Line of Credit, ATM, Money Market,");
    println!("           Loan, Other, or any other text.");
    println!("           WALLET FLAGS (--category crypto_wallet; --pass is the app's password,");
    println!("           --url the wallet's site):");
    println!("           [--wallet-app <NAME>] [--wallet-type <T>] [--recovery-phrase <WORDS>]");
    println!("           [--wallet-passphrase <P>] [--wallet-pin <PIN>] [--network <NAME>]");
    println!("           [--wallet-address <A>] [--wallet-private-key <KEY>]");
    println!("           [--derivation-path <PATH>]");
    println!("           Wallet types: Software Wallet, Hardware Wallet, Paper Wallet,");
    println!("           Multisig Wallet, Other, or any other text.");
    println!("           WIFI FLAGS (--category wifi; --pass is the network password):");
    println!("           [--ssid <NAME>] [--wifi-security <TYPE>] [--wifi-hidden <yes|no>]");
    println!("           [--base-station <NAME>] [--base-station-password <P>]");
    println!("           [--base-station-address <HOST>] [--airport-id <ID>]");
    println!("           [--storage-password <P>]");
    println!("           Security types: none, WEP, WPA, WPA2 Personal, WPA2/WPA3,");
    println!("           WPA3 Personal, WPA2 Enterprise, WPA3 Enterprise, or any other text.");
    println!(
        "  item move <ITEM_ID> <VAULT>              Move an item to another vault (ID or name)"
    );
    println!("  item trash <ITEM_ID>                    Move an item to trash");
    println!("  item restore <ITEM_ID>                  Restore an item from trash");
    println!("  item purge <ITEM_ID|__all_trash__>      Permanently delete item(s)");
    println!("  totp <SECRET_OR_OTPAUTH_URI> [--time <UNIX_SECS>]   Generate RFC 6238 TOTP code");
    println!("  password generate [--length <N>] [--no-symbols]     Generate a strong password");
    println!("  password strength <PASSWORD>            Evaluate password entropy & score");
    println!("  ssh keygen [--type <ed25519|rsa>] [--bits <3072|4096>] [--comment <COMMENT>]");
    println!(
        "                                          Generate an SSH keypair (default: ed25519)"
    );
    println!("  identity                                Show this vault's post-quantum public key");
    println!("  export --format <svm|json> --output <FILE> [--key <BACKUP_PW>]");
    println!("  export --recipient <svmpq1:KEY|@FILE> --output <FILE>");
    println!("                                          Seal a backup for another vault (X25519+ML-KEM-768)");
    println!("  import --format <svm|json> --input <FILE> [--key <BACKUP_PW>]");
    println!(
        "                                          Sealed backups open with this vault's own key"
    );
    println!("  version                                 Print CLI version");
    println!("  help                                    Print this help message");
}

/// Tìm giá trị đi kèm của một cờ dòng lệnh (hỗ trợ cả `--flag val` và `--flag=val`).
pub fn find_flag_value(args: &[String], flag: &str) -> Option<String> {
    find_flag_values(args, flag).into_iter().next()
}

/// Mọi giá trị của một cờ có thể lặp lại, theo thứ tự.
pub fn find_flag_values(args: &[String], flag: &str) -> Vec<String> {
    let prefix = format!("{flag}=");
    let mut values = Vec::new();
    for (i, arg) in args.iter().enumerate() {
        if arg == flag {
            values.extend(args.get(i + 1).cloned());
        } else if let Some(rest) = arg.strip_prefix(&prefix) {
            values.push(rest.to_string());
        }
    }
    values
}

/// Kiểm tra xem một cờ boolean có xuất hiện trong danh sách đối số hay không.
pub fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

/// Ánh xạ tên định dạng trên CLI sang `TransferFormat`: chỉ `svm` và `json`.
pub fn parse_format_str(fmt: &str) -> Result<TransferFormat, String> {
    match fmt.trim().to_ascii_lowercase().as_str() {
        "svm" | "1" => Ok(TransferFormat::Svm),
        "json" | "2" => Ok(TransferFormat::Json),
        other => Err(format!(
            "Unsupported format '{other}': use svm (encrypted) or json (plaintext)"
        )),
    }
}

/// Tách danh sách các đối số vị trí (positional arguments) bằng cách bỏ qua các cờ toàn cục.
pub fn extract_positionals(args: &[String]) -> Vec<String> {
    positional_indices(args)
        .into_iter()
        .map(|i| args[i].clone())
        .collect()
}

/// Flags of the credit card fields; each takes a value.
pub const CARD_FLAGS: [&str; 12] = [
    "--card-type",
    "--card-number",
    "--valid-from",
    "--expiry",
    "--cvv",
    "--bank",
    "--phone-local",
    "--phone-toll-free",
    "--phone-intl",
    "--pin",
    "--credit-limit",
    "--cash-limit",
];

/// Flags of the identity fields; each takes a value.
pub const IDENTITY_FLAGS: [&str; 22] = [
    "--id-number",
    "--first-name",
    "--initial",
    "--last-name",
    "--gender",
    "--birth-date",
    "--occupation",
    "--company",
    "--department",
    "--job-title",
    "--street",
    "--district",
    "--city",
    "--state",
    "--postal-code",
    "--country",
    "--phone",
    "--phone-home",
    "--phone-cell",
    "--phone-business",
    "--email",
    "--internet-username",
];

/// Flags of the database fields; each takes a value.
pub const DATABASE_FLAGS: [&str; 4] = ["--db-type", "--db-host", "--db-port", "--db-name"];

/// Flags of the server fields; each takes a value.
pub const SERVER_FLAGS: [&str; 7] = [
    "--console-url",
    "--console-username",
    "--console-password",
    "--provider",
    "--provider-url",
    "--support-url",
    "--support-phone",
];

/// Flags of the Wi-Fi fields; each takes a value.
pub const WIFI_FLAGS: [&str; 8] = [
    "--ssid",
    "--wifi-security",
    "--wifi-hidden",
    "--base-station",
    "--base-station-password",
    "--base-station-address",
    "--airport-id",
    "--storage-password",
];

/// Flags of the bank account fields; each takes a value.
pub const BANK_FLAGS: [&str; 10] = [
    "--bank-name",
    "--account-type",
    "--account-number",
    "--routing-number",
    "--swift",
    "--iban",
    "--account-pin",
    "--branch",
    "--branch-phone",
    "--branch-address",
];

/// Flags of the crypto wallet fields; each takes a value.
pub const WALLET_FLAGS: [&str; 9] = [
    "--wallet-app",
    "--wallet-type",
    "--recovery-phrase",
    "--wallet-passphrase",
    "--wallet-pin",
    "--network",
    "--wallet-address",
    "--wallet-private-key",
    "--derivation-path",
];

/// Index in `args` of the command word (the first positional), if any.
pub fn command_index(args: &[String]) -> Option<usize> {
    positional_indices(args).first().copied()
}

fn positional_indices(args: &[String]) -> Vec<usize> {
    let mut positionals = Vec::new();
    let mut skip_next = false;
    for (idx, arg) in args.iter().enumerate() {
        if idx == 0 {
            continue;
        }
        if skip_next {
            skip_next = false;
            continue;
        }
        if matches!(
            arg.as_str(),
            "--data-dir"
                | "--password"
                | "--master-password"
                | "--vault"
                | "--notes"
                | "--ssh-key"
                | "--type"
                | "--bits"
                | "--field"
                | "--secret-field"
                | "--name"
                | "--category"
                | "--search"
                | "--title"
                | "--username"
                | "--user"
                | "--pass"
                | "--url"
                | "--totp"
                | "--time"
                | "--length"
                | "--comment"
                | "--format"
                | "--output"
                | "--input"
                | "--key"
                | "--recipient"
        ) {
            skip_next = true;
            continue;
        }
        if CARD_FLAGS.contains(&arg.as_str())
            || IDENTITY_FLAGS.contains(&arg.as_str())
            || DATABASE_FLAGS.contains(&arg.as_str())
            || SERVER_FLAGS.contains(&arg.as_str())
            || WIFI_FLAGS.contains(&arg.as_str())
            || BANK_FLAGS.contains(&arg.as_str())
            || WALLET_FLAGS.contains(&arg.as_str())
        {
            skip_next = true;
            continue;
        }
        if arg.starts_with("--") {
            continue;
        }
        positionals.push(idx);
    }
    positionals
}
