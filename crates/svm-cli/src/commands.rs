//! Bộ thực thi các lệnh nghiệp vụ của `svm-cli` (`execute_cli`).

use svm_crypto::{
    evaluate_password_strength, generate_password, generate_recovery_key, HybridPublicKey,
};
use svm_domain::{
    bank_account_type_name, database_type_id, field_suggestions, wallet_network_name,
    wallet_type_name, wifi_security_name, AutofillMode, Category, CustomField, DatabaseEngine,
    FieldKind, JsonValue, VaultItem,
};
use svm_ssh_agent::{
    complete_ssh_item, generate_ssh_keypair, inspect_private_key, SshKeyAlgorithm,
};
use svm_totp::{generate_totp, parse_otpauth_uri};
use svm_transfer::{
    export_items_sealed_to_file, export_items_to_file, is_sealed_backup,
    parse_import_file_with_identity,
};
use svm_vault::{zeroize_vault_item, VaultService};

use crate::args::{
    command_index, describe_command, extract_positionals, find_flag_value, find_flag_values,
    has_flag, parse_format_str, print_help, split_command, BANK_FLAGS, CARD_FLAGS, DATABASE_FLAGS,
    IDENTITY_FLAGS, SERVER_FLAGS, WALLET_FLAGS, WIFI_FLAGS,
};

use crate::backend::{ask_hidden, given_password, open_local, storage, AppClient, Backend};
use crate::{completions, environments, mcp, secrets, ssh_tools};

/// Arguments that belong to the command (after the command word).
fn command_scope(args: &[String]) -> &[String] {
    command_index(args).map_or(args, |cmd| &args[cmd..])
}

/// Thực thi lệnh CLI từ danh sách đối số và trả về chuỗi kết quả JSON.
pub fn execute_cli(args: &[String]) -> Result<String, String> {
    let (args, command) = split_command(args);
    let positionals = extract_positionals(args);

    if has_flag(args, "--version") || has_flag(args, "-v") {
        return Ok("svm-cli 2026.12.2".to_string());
    }
    if has_flag(args, "--help") || has_flag(args, "-h") || positionals.is_empty() {
        print_help();
        return Ok(String::new());
    }

    let cmd = positionals[0].as_str();
    match cmd {
        "version" => Ok("svm-cli 2026.12.2".to_string()),
        "help" => {
            print_help();
            Ok(String::new())
        }
        "status" => {
            let password = given_password(args)?;
            let mut svc = VaultService::with_storage(storage(args)).allow_read_only();
            let data_dir = svc.storage().base_path.clone();
            let app = AppClient::connect(&data_dir, "cli", describe_command(args))?;
            if let (Some(password), true) = (&password, svc.is_configured()) {
                svc.unlock_with_credentials("personal", password)
                    .map_err(|e| e.message().to_string())?;
            } else if app.is_none() {
                let _ = svc.unlock_biometric();
            }
            let unlocked = svc.is_unlocked() || app.as_ref().is_some_and(|app| app.unlocked);
            let mut obj = JsonValue::new_object();
            obj.insert("configured", JsonValue::Bool(svc.is_configured()));
            obj.insert("unlocked", JsonValue::Bool(unlocked));
            obj.insert("app", JsonValue::Bool(app.is_some()));
            obj.insert("dataDir", JsonValue::String(data_dir));
            // Known only when the vault was opened here.
            if svc.is_unlocked() || app.is_none() {
                obj.insert("itemCount", JsonValue::Number(svc.items().len() as f64));
            }
            if let Some(v) = svc.storage().vault_format_version() {
                obj.insert("vaultFormatVersion", JsonValue::Number(v as f64));
            }
            Ok(obj.to_json_string())
        }
        "init" => {
            let password = match given_password(args)? {
                Some(password) => password,
                None => {
                    let typed = ask_hidden("New master password: ").ok_or(
                        "Missing master password. Use --password-stdin or SVM_MASTER_PASSWORD.",
                    )?;
                    if ask_hidden("Type it again: ").as_ref() != Some(&typed) {
                        return Err("The passwords do not match".to_string());
                    }
                    typed
                }
            };
            if password.trim().is_empty() {
                return Err("The master password cannot be empty".to_string());
            }
            let vault_name =
                find_flag_value(args, "--name").unwrap_or_else(|| "Personal Vault".to_string());
            let mut svc = VaultService::with_storage(storage(args));
            let recovery_key = generate_recovery_key();
            let mut meta = JsonValue::new_object();
            meta.insert("initialSetup", JsonValue::Bool(true));
            meta.insert("name", JsonValue::String(vault_name.clone()));
            meta.insert("recoveryKey", JsonValue::String(recovery_key.clone()));

            let vault_id = svc
                .create_vault(&meta.to_json_string(), &password)
                .map_err(|e| e.message().to_string())?;

            let mut out = JsonValue::new_object();
            out.insert("initialized", JsonValue::Bool(true));
            out.insert("vaultId", JsonValue::String(vault_id));
            out.insert("name", JsonValue::String(vault_name));
            out.insert("recoveryKey", JsonValue::String(recovery_key));
            Ok(out.to_json_string())
        }
        "vault" => {
            let sub = positionals.get(1).map(|s| s.as_str()).unwrap_or("list");
            let mut vault = Backend::open(args)?;
            match sub {
                "list" => Ok(vault.list_vaults()?.to_json_string()),
                "create" => {
                    let name = positionals
                        .get(2)
                        .cloned()
                        .or_else(|| find_flag_value(args, "--name"))
                        .ok_or_else(|| "Missing vault name".to_string())?;
                    let id = vault.create_vault(&name)?;
                    let mut out = JsonValue::new_object();
                    out.insert("id", JsonValue::String(id));
                    out.insert("name", JsonValue::String(name));
                    Ok(out.to_json_string())
                }
                "delete" => {
                    let id = positionals
                        .get(2)
                        .ok_or_else(|| "Missing vault ID".to_string())?;
                    vault.act("delete_vault", id)?;
                    Ok(format!(r#"{{"deleted":true,"vaultId":"{id}"}}"#))
                }
                "default" => {
                    let id = positionals
                        .get(2)
                        .ok_or_else(|| "Missing vault ID".to_string())?;
                    vault.act("set_default_vault", id)?;
                    Ok(format!(r#"{{"defaultVaultId":"{id}"}}"#))
                }
                other => Err(format!("Unknown vault subcommand: {other}")),
            }
        }
        "item" => {
            let sub = positionals.get(1).map(|s| s.as_str()).unwrap_or("list");
            let mut vault = Backend::open(args)?;
            match sub {
                "list" => {
                    let mut filter = JsonValue::new_object();
                    if let Some(cat) = find_flag_value(args, "--category") {
                        if Category::parse_str(&cat) == Category::Passkey {
                            // Passkeys are part of logins since v4; this lists the
                            // logins that hold one.
                            eprintln!(
                                "warning: --category passkey is deprecated; listing logins with a passkey"
                            );
                            filter.insert("hasPasskey", JsonValue::Bool(true));
                        } else {
                            filter.insert("category", JsonValue::String(cat));
                        }
                    }
                    if let Some(q) = find_flag_value(args, "--search") {
                        filter.insert("search", JsonValue::String(q));
                    }
                    filter.insert(
                        "includeTrashed",
                        JsonValue::Bool(has_flag(args, "--trashed")),
                    );
                    Ok(vault.list_items(filter)?.to_json_string())
                }
                "get" => {
                    let id = positionals
                        .get(2)
                        .ok_or_else(|| "Missing item ID".to_string())?;
                    let item = vault.item_json(id, has_flag(args, "--reveal"))?;
                    Ok(item.to_json_string())
                }
                "add" => {
                    let title = find_flag_value(args, "--title")
                        .or_else(|| positionals.get(2).cloned())
                        .unwrap_or_else(|| "CLI Entry".to_string());
                    let username = find_flag_value(args, "--username")
                        .or_else(|| find_flag_value(args, "--user"))
                        .unwrap_or_default();
                    let password = find_flag_value(args, "--pass")
                        .or_else(|| find_flag_value(command_scope(args), "--password"))
                        .unwrap_or_default();
                    let url = find_flag_value(args, "--url").unwrap_or_default();
                    let totp = find_flag_value(args, "--totp").unwrap_or_default();
                    let cat_str =
                        find_flag_value(args, "--category").unwrap_or_else(|| "login".to_string());

                    let vault_id = vault.vault_id(find_flag_value(args, "--vault").as_deref())?;

                    let category = item_category(&cat_str)?;
                    let mut item = VaultItem {
                        vault_id,
                        title,
                        category,
                        website_autofill: if url.trim().is_empty() {
                            AutofillMode::default()
                        } else {
                            AutofillMode::default_for(category)
                        },
                        username,
                        password,
                        website_url: url,
                        notes: find_flag_value(args, "--notes").unwrap_or_default(),
                        has_totp: !totp.is_empty(),
                        totp_secret: totp,
                        ..Default::default()
                    };
                    set_detail_fields(&mut item, args)?;
                    let id = vault.save_item(item)?;
                    Ok(format!(r#"{{"saved":true,"id":"{id}"}}"#))
                }
                "edit" => {
                    let id = positionals
                        .get(2)
                        .ok_or_else(|| "Missing item ID".to_string())?;
                    let mut item = vault.load_item(id)?;
                    if item.trashed {
                        zeroize_vault_item(&mut item);
                        return Err("Item is in the trash; restore it first".to_string());
                    }
                    // A rule left at its default follows the new category, and a first
                    // website gets the default rule.
                    let default_rule = item.website_url.trim().is_empty()
                        || item.website_autofill == AutofillMode::default_for(item.category);
                    let mut changed = false;
                    if let Some(v) = find_flag_value(args, "--pass")
                        .or_else(|| find_flag_value(command_scope(args), "--password"))
                    {
                        item.password = v;
                        changed = true;
                    }
                    let mut set = |field: &mut String, flags: &[&str]| {
                        if let Some(v) = flags.iter().find_map(|f| find_flag_value(args, f)) {
                            *field = v;
                            changed = true;
                        }
                    };
                    set(&mut item.title, &["--title"]);
                    set(&mut item.username, &["--username", "--user"]);
                    set(&mut item.website_url, &["--url"]);
                    set(&mut item.notes, &["--notes"]);
                    set(&mut item.totp_secret, &["--totp"]);
                    if let Some(cat) = find_flag_value(args, "--category") {
                        if !item.passkeys.is_empty() && item_category(&cat)? != Category::Login {
                            return Err("A login with a passkey stays a login".to_string());
                        }
                        item.category = item_category(&cat)?;
                        changed = true;
                    }
                    if default_rule && !item.website_url.trim().is_empty() {
                        item.website_autofill = AutofillMode::default_for(item.category);
                    }
                    changed |= set_detail_fields(&mut item, args)?;
                    if has_flag(args, "--favorite") || has_flag(args, "--unfavorite") {
                        item.favorite = has_flag(args, "--favorite");
                        changed = true;
                    }
                    if !changed {
                        zeroize_vault_item(&mut item);
                        return Err("Nothing to change: pass at least one field flag".to_string());
                    }
                    item.has_totp = !item.totp_secret.is_empty();
                    let id = vault.save_item(item)?;
                    Ok(format!(r#"{{"saved":true,"id":"{id}"}}"#))
                }
                "move" => {
                    let id = positionals
                        .get(2)
                        .ok_or_else(|| "Missing item ID".to_string())?;
                    let target = positionals
                        .get(3)
                        .cloned()
                        .or_else(|| find_flag_value(args, "--vault"))
                        .ok_or_else(|| "Missing target vault (ID or name)".to_string())?;
                    let vault_id = vault.vault_id(Some(&target))?;
                    let mut item = vault.load_item(id)?;
                    if item.vault_id == vault_id {
                        zeroize_vault_item(&mut item);
                        return Ok(format!(
                            r#"{{"moved":false,"id":"{id}","vaultId":"{vault_id}"}}"#
                        ));
                    }
                    item.vault_id = vault_id.clone();
                    vault.save_item(item)?;
                    Ok(format!(
                        r#"{{"moved":true,"id":"{id}","vaultId":"{vault_id}"}}"#
                    ))
                }
                "trash" => {
                    let id = positionals
                        .get(2)
                        .ok_or_else(|| "Missing item ID".to_string())?;
                    vault.act("trash_item", id)?;
                    Ok(format!(r#"{{"trashed":true,"id":"{id}"}}"#))
                }
                "restore" => {
                    let id = positionals
                        .get(2)
                        .ok_or_else(|| "Missing item ID".to_string())?;
                    vault.act("restore_item", id)?;
                    Ok(format!(r#"{{"restored":true,"id":"{id}"}}"#))
                }
                "purge" => {
                    let id = positionals
                        .get(2)
                        .ok_or_else(|| "Missing item ID".to_string())?;
                    vault.act("purge_item", id)?;
                    Ok(format!(r#"{{"purged":true,"id":"{id}"}}"#))
                }
                other => Err(format!("Unknown item subcommand: {other}")),
            }
        }
        "read" => secrets::read(args),
        "run" => secrets::run(args, command),
        "inject" => secrets::inject(args),
        "env" => environments::execute(args),
        "mcp" => mcp::execute(args),
        "completions" => {
            completions::script(positionals.get(1).map(String::as_str).unwrap_or_default())
        }
        "totp" => {
            let secret_or_uri = positionals
                .get(1)
                .ok_or_else(|| "Missing TOTP secret or otpauth:// URI".to_string())?;
            let ts = find_flag_value(args, "--time")
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0);
            let cfg = parse_otpauth_uri(secret_or_uri).map_err(|e| e.message().to_string())?;
            let (code, remaining) = generate_totp(secret_or_uri, ts);
            let mut out = JsonValue::new_object();
            out.insert("code", JsonValue::String(code));
            out.insert("remaining", JsonValue::Number(remaining as f64));
            if !cfg.issuer.is_empty() {
                out.insert("issuer", JsonValue::String(cfg.issuer));
            }
            if !cfg.account.is_empty() {
                out.insert("account", JsonValue::String(cfg.account));
            }
            Ok(out.to_json_string())
        }
        "password" => {
            let sub = positionals.get(1).map(|s| s.as_str()).unwrap_or("generate");
            match sub {
                "generate" => {
                    let length = find_flag_value(args, "--length")
                        .and_then(|v| v.parse::<i64>().ok())
                        .unwrap_or(20);
                    let mut opts = JsonValue::new_object();
                    opts.insert("length", JsonValue::Number(length as f64));
                    opts.insert("uppercase", JsonValue::Bool(!has_flag(args, "--no-upper")));
                    opts.insert("lowercase", JsonValue::Bool(!has_flag(args, "--no-lower")));
                    opts.insert("digits", JsonValue::Bool(!has_flag(args, "--no-digits")));
                    opts.insert("symbols", JsonValue::Bool(!has_flag(args, "--no-symbols")));
                    let pwd = generate_password(&opts.to_json_string());
                    let eval = evaluate_password_strength(&pwd);
                    let mut out = JsonValue::new_object();
                    out.insert("password", JsonValue::String(pwd));
                    out.insert("score", JsonValue::Number(eval.score as f64));
                    out.insert("percent", JsonValue::Number(eval.percent as f64));
                    Ok(out.to_json_string())
                }
                "strength" => {
                    let pwd = positionals
                        .get(2)
                        .ok_or_else(|| "Missing password to evaluate".to_string())?;
                    Ok(evaluate_password_strength(pwd).to_json_string())
                }
                other => Err(format!("Unknown password subcommand: {other}")),
            }
        }
        "ssh" => {
            let sub = positionals.get(1).map(|s| s.as_str()).unwrap_or("keygen");
            match sub {
                "git-setup" => return ssh_tools::git_setup(args),
                "doctor" => return ssh_tools::doctor(),
                _ => {}
            }
            if sub != "keygen" {
                return Err(format!("Unknown ssh subcommand: {sub}"));
            }
            let comment = find_flag_value(args, "--comment")
                .unwrap_or_else(|| "user@secure-vault".to_string());
            let kind = find_flag_value(args, "--type").unwrap_or_else(|| "ed25519".to_string());
            let bits = find_flag_value(args, "--bits");
            let algorithm = match (kind.to_ascii_lowercase().as_str(), bits.as_deref()) {
                ("ed25519", None) => SshKeyAlgorithm::Ed25519,
                ("rsa", None | Some("3072")) => SshKeyAlgorithm::Rsa3072,
                ("rsa", Some("4096")) => SshKeyAlgorithm::Rsa4096,
                ("rsa", Some(_)) => return Err("--bits must be 3072 or 4096".to_string()),
                ("ed25519", Some(_)) => return Err("--bits is only for --type rsa".to_string()),
                _ => return Err(format!("Unknown key type: {kind} (use ed25519 or rsa)")),
            };
            let kp = generate_ssh_keypair(algorithm, &comment)?;
            let mut out = JsonValue::new_object();
            out.insert("publicKey", JsonValue::String(kp.public_key_openssh));
            out.insert("fingerprint", JsonValue::String(kp.fingerprint_sha256));
            out.insert("privateKeyPem", JsonValue::String(kp.private_key_pem));
            Ok(out.to_json_string())
        }
        "identity" => {
            let mut svc = open_local(args)?;
            let pk = svc.pq_public_key().map_err(|e| e.message().to_string())?;
            let mut out = JsonValue::new_object();
            out.insert("publicKey", JsonValue::String(pk.to_text()));
            out.insert("fingerprint", JsonValue::String(pk.fingerprint_hex()));
            out.insert(
                "algorithm",
                JsonValue::String("X25519+ML-KEM-768".to_string()),
            );
            Ok(out.to_json_string())
        }
        "export" => {
            let fmt_str = find_flag_value(args, "--format").unwrap_or_else(|| "json".to_string());
            let output_path = find_flag_value(args, "--output")
                .ok_or_else(|| "Missing --output <FILE>".to_string())?;
            let key = find_flag_value(args, "--key").unwrap_or_default();
            if let Some(recipient) = find_flag_value(args, "--recipient") {
                // `--recipient @path` đọc khóa công khai từ tệp.
                let text = match recipient.strip_prefix('@') {
                    Some(path) => std::fs::read_to_string(path)
                        .map_err(|e| format!("Cannot read recipient key file: {e}"))?,
                    None => recipient,
                };
                let pk = HybridPublicKey::from_text(&text).map_err(|e| e.message().to_string())?;
                let svc = open_local(args)?;
                export_items_sealed_to_file(svc.items(), &pk, &output_path)
                    .map_err(|e| e.message().to_string())?;
                let mut out = JsonValue::new_object();
                out.insert("exported", JsonValue::Bool(true));
                out.insert("format", JsonValue::String("svm-sealed".to_string()));
                out.insert(
                    "recipientFingerprint",
                    JsonValue::String(pk.fingerprint_hex()),
                );
                out.insert("output", JsonValue::String(output_path));
                out.insert("count", JsonValue::Number(svc.items().len() as f64));
                return Ok(out.to_json_string());
            }
            let svc = open_local(args)?;
            let fmt = parse_format_str(&fmt_str)?;
            export_items_to_file(fmt, svc.items(), &output_path, &key)
                .map_err(|e| e.message().to_string())?;
            let mut out = JsonValue::new_object();
            out.insert("exported", JsonValue::Bool(true));
            out.insert("format", JsonValue::String(fmt_str));
            out.insert("output", JsonValue::String(output_path));
            out.insert("count", JsonValue::Number(svc.items().len() as f64));
            Ok(out.to_json_string())
        }
        "import" => {
            let fmt_str = find_flag_value(args, "--format").unwrap_or_else(|| "json".to_string());
            let input_path = find_flag_value(args, "--input")
                .ok_or_else(|| "Missing --input <FILE>".to_string())?;
            let key = find_flag_value(args, "--key").unwrap_or_default();
            let mut svc = open_local(args)?;
            let fmt = parse_format_str(&fmt_str)?;
            let sealed = std::fs::read(&input_path)
                .map(|b| is_sealed_backup(&b))
                .unwrap_or(false);
            let identity = if sealed {
                Some(svc.pq_identity().map_err(|e| e.message().to_string())?)
            } else {
                None
            };
            let items = parse_import_file_with_identity(fmt, &input_path, &key, identity.as_ref())
                .map_err(|e| e.message().to_string())?;
            let count = items.len();
            for item in items {
                svc.upsert_item(item).map_err(|e| e.message().to_string())?;
            }
            let mut out = JsonValue::new_object();
            out.insert("imported", JsonValue::Bool(true));
            out.insert("format", JsonValue::String(fmt_str));
            out.insert("count", JsonValue::Number(count as f64));
            Ok(out.to_json_string())
        }
        other => Err(format!(
            "Unknown command '{other}'. Run 'svm-cli --help' for usage."
        )),
    }
}

/// The type `--category` names. Passkeys are not a type: browsers save them
/// into logins.
fn item_category(name: &str) -> Result<Category, String> {
    match Category::parse_str(name) {
        Category::Passkey => Err(
            "Passkeys are saved into logins by the browser extension; use --category login"
                .to_string(),
        ),
        category => Ok(category),
    }
}

/// Writes the card, identity, database, server, Wi-Fi, bank account, crypto wallet and
/// custom field flags of `args` into `item`; returns whether there were any.
fn set_detail_fields(item: &mut VaultItem, args: &[String]) -> Result<bool, String> {
    let category = item.category;
    let card = &mut item.card_details;
    // In the order of `CARD_FLAGS`.
    let targets: [&mut String; CARD_FLAGS.len()] = [
        &mut card.card_type,
        &mut item.card_number,
        &mut card.valid_from,
        &mut item.card_expiry,
        &mut item.card_cvv,
        &mut card.issuing_bank,
        &mut card.phone_local,
        &mut card.phone_toll_free,
        &mut card.phone_intl,
        &mut card.pin,
        &mut card.credit_limit,
        &mut card.cash_withdrawal_limit,
    ];
    let card_changed = set_flagged(
        CARD_FLAGS.into_iter().zip(targets),
        category == Category::Card,
        "card",
        args,
    )?;
    let identity = &mut item.identity_details;
    // In the order of `IDENTITY_FLAGS`.
    let targets: [&mut String; IDENTITY_FLAGS.len()] = [
        &mut item.card_number,
        &mut identity.first_name,
        &mut identity.initial,
        &mut identity.last_name,
        &mut identity.gender,
        &mut identity.birth_date,
        &mut identity.occupation,
        &mut identity.company,
        &mut identity.department,
        &mut identity.job_title,
        &mut identity.street,
        &mut identity.district,
        &mut identity.city,
        &mut identity.state,
        &mut identity.postal_code,
        &mut identity.country,
        &mut identity.phone_default,
        &mut identity.phone_home,
        &mut identity.phone_cell,
        &mut identity.phone_business,
        &mut identity.email,
        &mut identity.internet_username,
    ];
    let identity_changed = set_flagged(
        IDENTITY_FLAGS.into_iter().zip(targets),
        category == Category::Identity,
        "identity",
        args,
    )?;
    let server = &mut item.server_details;
    // In the order of `SERVER_FLAGS`.
    let targets: [&mut String; SERVER_FLAGS.len()] = [
        &mut server.console_url,
        &mut server.console_username,
        &mut server.console_password,
        &mut server.provider_name,
        &mut server.provider_website,
        &mut server.support_url,
        &mut server.support_phone,
    ];
    let server_changed = set_flagged(
        SERVER_FLAGS.into_iter().zip(targets),
        category == Category::Server,
        "server",
        args,
    )?;
    let bank = &mut item.bank_account_details;
    // In the order of `BANK_FLAGS`.
    let targets: [&mut String; BANK_FLAGS.len()] = [
        &mut bank.bank_name,
        &mut bank.account_type,
        &mut bank.account_number,
        &mut bank.routing_number,
        &mut bank.swift,
        &mut bank.iban,
        &mut bank.pin,
        &mut bank.branch_name,
        &mut bank.branch_phone,
        &mut bank.branch_address,
    ];
    let bank_changed = set_flagged(
        BANK_FLAGS.into_iter().zip(targets),
        category == Category::BankAccount,
        "bank_account",
        args,
    )?;
    if find_flag_value(args, "--account-type").is_some() {
        bank.account_type = bank_account_type_name(&bank.account_type);
    }
    let wallet = &mut item.crypto_wallet_details;
    // In the order of `WALLET_FLAGS`.
    let targets: [&mut String; WALLET_FLAGS.len()] = [
        &mut wallet.wallet_app,
        &mut wallet.wallet_type,
        &mut wallet.recovery_phrase,
        &mut wallet.passphrase,
        &mut wallet.pin,
        &mut wallet.network,
        &mut wallet.address,
        &mut wallet.private_key,
        &mut wallet.derivation_path,
    ];
    let wallet_changed = set_flagged(
        WALLET_FLAGS.into_iter().zip(targets),
        category == Category::CryptoWallet,
        "crypto_wallet",
        args,
    )?;
    if find_flag_value(args, "--wallet-type").is_some() {
        wallet.wallet_type = wallet_type_name(&wallet.wallet_type);
    }
    if find_flag_value(args, "--network").is_some() {
        wallet.network = wallet_network_name(&wallet.network);
    }
    let wifi_changed = set_wifi_fields(item, args)?;
    let database_changed = set_database_fields(item, args)?;
    let custom_changed = set_custom_fields(item, args)?;
    let key_changed = match find_flag_value(args, "--ssh-key") {
        Some(_) if category != Category::SshKey => {
            return Err("--ssh-key is only for --category ssh_key items".to_string());
        }
        Some(path) => {
            let key = std::fs::read_to_string(&path)
                .map_err(|e| format!("Cannot read the SSH key file: {e}"))?;
            inspect_private_key(&key).map_err(|e| e.message().replace("%1", e.detail()))?;
            item.ssh_private_key = key;
            true
        }
        None => false,
    };
    complete_ssh_item(item);
    Ok(card_changed
        || identity_changed
        || server_changed
        || wifi_changed
        || bank_changed
        || wallet_changed
        || database_changed
        || custom_changed
        || key_changed)
}

/// Applies the `WIFI_FLAGS`.
fn set_wifi_fields(item: &mut VaultItem, args: &[String]) -> Result<bool, String> {
    let mut hidden = String::new();
    let details = &mut item.wifi_details;
    // In the order of `WIFI_FLAGS`.
    let targets: [&mut String; WIFI_FLAGS.len()] = [
        &mut item.wifi_ssid,
        &mut item.wifi_security,
        &mut hidden,
        &mut details.base_station_name,
        &mut details.base_station_password,
        &mut details.server_address,
        &mut details.airport_id,
        &mut details.attached_storage_password,
    ];
    let changed = set_flagged(
        WIFI_FLAGS.into_iter().zip(targets),
        item.category == Category::Wifi,
        "wifi",
        args,
    )?;
    if find_flag_value(args, "--wifi-security").is_some() {
        item.wifi_security = wifi_security_name(&item.wifi_security);
    }
    if find_flag_value(args, "--wifi-hidden").is_some() {
        item.wifi_hidden = match hidden.trim().to_lowercase().as_str() {
            "yes" | "true" => true,
            "no" | "false" => false,
            _ => return Err("--wifi-hidden needs yes or no".to_string()),
        };
    }
    Ok(changed)
}

/// Applies the `DATABASE_FLAGS`. Changing the type to a known engine also moves a
/// port that is unset or the previous engine's default.
fn set_database_fields(item: &mut VaultItem, args: &[String]) -> Result<bool, String> {
    let previous = DatabaseEngine::find(&item.db_type);
    let mut port = String::new();
    // In the order of `DATABASE_FLAGS`.
    let targets: [&mut String; DATABASE_FLAGS.len()] = [
        &mut item.db_type,
        &mut item.db_host,
        &mut port,
        &mut item.db_name,
    ];
    let changed = set_flagged(
        DATABASE_FLAGS.into_iter().zip(targets),
        item.category == Category::Database,
        "database",
        args,
    )?;
    if find_flag_value(args, "--db-type").is_some() {
        item.db_type = database_type_id(&item.db_type);
        if let Some(engine) = DatabaseEngine::find(&item.db_type) {
            item.db_port = engine.port_replacing(previous, item.db_port);
        }
    }
    if find_flag_value(args, "--db-port").is_some() {
        item.db_port = match port.trim() {
            "" => 0,
            port => port
                .parse::<u16>()
                .ok()
                .filter(|port| *port > 0)
                .map(i32::from)
                .ok_or("--db-port needs a number from 1 to 65535")?,
        };
    }
    Ok(changed)
}

/// Applies `--field` and `--secret-field`: sets the custom field with that label,
/// adding it if needed, or removes it when the value is empty. A label suggested
/// for the item's type brings its group and kind.
fn set_custom_fields(item: &mut VaultItem, args: &[String]) -> Result<bool, String> {
    let mut changed = false;
    for (flag, secret) in [("--field", false), ("--secret-field", true)] {
        for pair in find_flag_values(args, flag) {
            let (label, value) = pair
                .split_once('=')
                .map(|(label, value)| (label.trim(), value))
                .filter(|(label, _)| !label.is_empty())
                .ok_or_else(|| format!("{flag} needs LABEL=VALUE"))?;
            changed = true;
            let same = |other: &str| other.to_lowercase() == label.to_lowercase();
            if value.is_empty() {
                item.custom_fields.retain(|f| !same(&f.label));
                continue;
            }
            if let Some(field) = item.custom_fields.iter_mut().find(|f| same(&f.label)) {
                field.value = value.to_string();
                if secret {
                    field.kind = FieldKind::Concealed;
                }
                continue;
            }
            let suggested = field_suggestions(item.category).find(|s| same(s.label));
            item.custom_fields.push(CustomField {
                id: format!("cf-{}", svm_crypto::generate_uuid_v4()),
                label: suggested.map_or(label, |s| s.label).to_string(),
                value: value.to_string(),
                kind: match suggested {
                    _ if secret => FieldKind::Concealed,
                    Some(s) => s.kind,
                    None => FieldKind::Text,
                },
                is_list: false,
                group: suggested.map_or("", |s| s.group).to_string(),
            });
        }
    }
    Ok(changed)
}

/// Writes the value of each flag present in `args` to its target. Flags of
/// another item type are refused: the item would not show their values.
fn set_flagged<'a>(
    targets: impl Iterator<Item = (&'static str, &'a mut String)>,
    allowed: bool,
    category: &str,
    args: &[String],
) -> Result<bool, String> {
    let mut changed = false;
    for (flag, target) in targets {
        if let Some(value) = find_flag_value(args, flag) {
            if !allowed {
                return Err(format!("{flag} is only for --category {category} items"));
            }
            *target = value;
            changed = true;
        }
    }
    Ok(changed)
}
