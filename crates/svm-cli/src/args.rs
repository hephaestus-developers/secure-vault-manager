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
    println!("  item edit <ITEM_ID> [--title <T>] [--username <U>] [--password <P>] [--url <URL>]");
    println!("           [--totp <S>] [--notes <N>] [--category <CAT>] [--favorite|--unfavorite]");
    println!(
        "  item move <ITEM_ID> <VAULT>              Move an item to another vault (ID or name)"
    );
    println!("  item trash <ITEM_ID>                    Move an item to trash");
    println!("  item restore <ITEM_ID>                  Restore an item from trash");
    println!("  item purge <ITEM_ID|__all_trash__>      Permanently delete item(s)");
    println!("  totp <SECRET_OR_OTPAUTH_URI> [--time <UNIX_SECS>]   Generate RFC 6238 TOTP code");
    println!("  password generate [--length <N>] [--no-symbols]     Generate a strong password");
    println!("  password strength <PASSWORD>            Evaluate password entropy & score");
    println!("  ssh keygen [--comment <COMMENT>]        Generate an OpenSSH Ed25519 keypair");
    println!("  identity                                Show this vault's post-quantum public key");
    println!("  export --format <svm|json|csv> --output <FILE> [--key <BACKUP_PW>]");
    println!("  export --recipient <svmpq1:KEY|@FILE> --output <FILE>");
    println!("                                          Seal a backup for another vault (X25519+ML-KEM-768)");
    println!("  import --format <svm|json|1pux|xml|csv> --input <FILE> [--key <BACKUP_PW>]");
    println!(
        "                                          Sealed backups open with this vault's own key"
    );
    println!("  version                                 Print CLI version");
    println!("  help                                    Print this help message");
}

/// Tìm giá trị đi kèm của một cờ dòng lệnh (hỗ trợ cả `--flag val` và `--flag=val`).
pub fn find_flag_value(args: &[String], flag: &str) -> Option<String> {
    for i in 0..args.len() {
        if args[i] == flag {
            return args.get(i + 1).cloned();
        }
        if let Some(rest) = args[i].strip_prefix(&format!("{flag}=")) {
            return Some(rest.to_string());
        }
    }
    None
}

/// Kiểm tra xem một cờ boolean có xuất hiện trong danh sách đối số hay không.
pub fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

/// Ánh xạ tên định dạng trên CLI sang `TransferFormat`.
pub fn parse_format_str(fmt: &str) -> TransferFormat {
    match fmt.trim().to_ascii_lowercase().as_str() {
        "svm" | "1" => TransferFormat::Svm,
        "json" | "bitwarden" | "2" => TransferFormat::BitwardenJson,
        "1pux" | "1password" | "3" => TransferFormat::OnePux,
        "xml" | "keepass" | "4" => TransferFormat::KeePassXml,
        _ => TransferFormat::Csv,
    }
}

/// Tách danh sách các đối số vị trí (positional arguments) bằng cách bỏ qua các cờ toàn cục.
pub fn extract_positionals(args: &[String]) -> Vec<String> {
    positional_indices(args)
        .into_iter()
        .map(|i| args[i].clone())
        .collect()
}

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
        if arg.starts_with("--") {
            continue;
        }
        positionals.push(idx);
    }
    positionals
}
