//! # svm-cli
//!
//! Công cụ dòng lệnh không giao diện (Headless CLI) dành cho quản trị viên hệ thống,
//! kịch bản tự động hóa DevOps và tích hợp CI/CD của Secure Vault Manager.

pub mod args;
pub mod backend;
pub mod commands;
pub mod completions;
pub mod environments;
pub mod mask;
pub mod mcp;
pub mod secrets;
pub mod ssh_tools;

use std::env;
use std::process::ExitCode;

pub use commands::execute_cli;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    match execute_cli(&args) {
        Ok(output) => {
            if !output.is_empty() {
                println!("{output}");
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("Error: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vec_args(slice: &[&str]) -> Vec<String> {
        slice.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn test_cli_totp_password_and_ssh() {
        let totp_out = execute_cli(&vec_args(&[
            "svm-cli",
            "totp",
            "JBSWY3DPEHPK3PXP",
            "--time",
            "1700000000",
        ]))
        .expect("totp");
        assert!(totp_out.contains(r#""code":"#));
        assert!(totp_out.contains(r#""remaining":10"#));

        let gen_out = execute_cli(&vec_args(&[
            "svm-cli", "password", "generate", "--length", "24",
        ]))
        .expect("password generate");
        assert!(gen_out.contains(r#""password":"#));

        let ssh_out = execute_cli(&vec_args(&[
            "svm-cli",
            "ssh",
            "keygen",
            "--comment",
            "ci@hephaestus.io",
        ]))
        .expect("ssh keygen");
        assert!(ssh_out.contains("ssh-ed25519"));
        assert!(ssh_out.contains("SHA256:"));
    }

    #[test]
    fn test_cli_vault_init_and_item_crud() {
        let dir = "/tmp/svm-cli-unit-test";
        let _ = std::fs::remove_dir_all(dir);

        let init_out = execute_cli(&vec_args(&[
            "svm-cli",
            "--data-dir",
            dir,
            "--password",
            "CliTestPass!2026",
            "init",
            "--name",
            "DevOps Vault",
        ]))
        .expect("init");
        assert!(init_out.contains(r#""initialized":true"#));

        let add_out = execute_cli(&vec_args(&[
            "svm-cli",
            "--data-dir",
            dir,
            "--password",
            "CliTestPass!2026",
            "item",
            "add",
            "--title",
            "GitLab Production",
            "--username",
            "root",
            "--pass",
            "SuperSecret!99",
            "--url",
            "https://gitlab.example.com",
        ]))
        .expect("item add");
        assert!(add_out.contains(r#""saved":true"#));

        let list_out = execute_cli(&vec_args(&[
            "svm-cli",
            "--data-dir",
            dir,
            "--password",
            "CliTestPass!2026",
            "item",
            "list",
            "--search",
            "gitlab",
        ]))
        .expect("item list");
        assert!(list_out.contains("GitLab Production"));

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn test_cli_card_fields() {
        let dir = std::env::temp_dir().join("svm-cli-card-test");
        let dir = dir.to_str().expect("utf-8 temp dir").to_string();
        let _ = std::fs::remove_dir_all(&dir);
        let run = |extra: &[&str]| {
            let mut args = vec!["svm-cli", "--data-dir", &dir, "--password", "Master!2026"];
            args.extend_from_slice(extra);
            execute_cli(&vec_args(&args))
        };
        run(&["init"]).expect("init");
        // Flags before the positionals must not be taken for the item id.
        let flags = [
            "--bank",
            "ACB",
            "--pin",
            "4821",
            "--card-number",
            "3530111333300000",
            "--credit-limit",
            "50000000",
            "--category",
            "card",
        ];
        let added = run(&[&["item", "add", "--title", "Trip"], &flags[..]].concat()).expect("add");
        let added = svm_domain::JsonValue::parse(&added).expect("json");
        let id = added.get_string("id").expect("id");

        let masked = run(&["item", "get", &id]).expect("get");
        assert!(!masked.contains("4821") && !masked.contains("3530111333300000"));
        assert!(masked.contains(r#""cardType":"JCB""#), "{masked}");
        run(&[
            "item",
            "edit",
            "--phone-intl",
            "+84 28",
            "--cvv",
            "123",
            &id,
        ])
        .expect("edit");
        let shown = run(&["item", "get", &id, "--reveal"]).expect("reveal");
        for part in [
            r#""pin":"4821""#,
            r#""issuingBank":"ACB""#,
            r#""phoneIntl":"+84 28""#,
            r#""cardCvv":"123""#,
        ] {
            assert!(shown.contains(part), "{part}: {shown}");
        }
        assert!(run(&["item", "list", "--search", "acb"])
            .unwrap()
            .contains(&id));
        assert!(run(&["item", "add", "--title", "X", "--pin", "1"]).is_err());
        // Another type shows none of these fields, so it keeps none.
        run(&["item", "edit", &id, "--category", "login"]).expect("retype");
        assert!(!run(&["item", "get", &id, "--reveal"])
            .unwrap()
            .contains("cardDetails"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_cli_identity_fields() {
        let dir = std::env::temp_dir().join("svm-cli-identity-test");
        let dir = dir.to_str().expect("utf-8 temp dir").to_string();
        let _ = std::fs::remove_dir_all(&dir);
        let run = |extra: &[&str]| {
            let mut args = vec!["svm-cli", "--data-dir", &dir, "--password", "Master!2026"];
            args.extend_from_slice(extra);
            execute_cli(&vec_args(&args))
        };
        run(&["init"]).expect("init");
        // Every flag gets its own name as value, to catch swapped targets.
        let mut add = vec!["item", "add", "--category", "identity", "--title", "Me"];
        for flag in args::IDENTITY_FLAGS {
            add.extend([flag, &flag[2..]]);
        }
        let added = run(&add).expect("add");
        let added = svm_domain::JsonValue::parse(&added).expect("json");
        let id = added.get_string("id").expect("id");
        let shown = run(&["item", "get", &id, "--reveal"]).expect("reveal");
        let shown = svm_domain::JsonValue::parse(&shown).expect("json");
        assert_eq!(shown.get_string("cardNumber").as_deref(), Some("id-number"));
        let details = shown.get("identityDetails").expect("details");
        let pairs = details.as_object().expect("object");
        assert_eq!(pairs.len(), args::IDENTITY_FLAGS.len() - 1);
        for (key, value) in pairs {
            let mut flag = String::new();
            for c in key.chars() {
                if c.is_ascii_uppercase() {
                    flag.push('-');
                }
                flag.push(c.to_ascii_lowercase());
            }
            let flag = if flag == "phone-default" {
                "phone"
            } else {
                &flag
            };
            assert_eq!(value.as_str(), Some(flag), "{key}");
        }

        let masked = run(&["item", "get", &id]).expect("get");
        assert!(!masked.contains(r#":"id-number""#));
        assert!(run(&["item", "list", "--search", "company"])
            .unwrap()
            .contains(&id));
        assert!(run(&["item", "edit", &id, "--pin", "1"]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_cli_database_fields() {
        let dir = std::env::temp_dir().join("svm-cli-database-test");
        let dir = dir.to_str().expect("utf-8 temp dir").to_string();
        let _ = std::fs::remove_dir_all(&dir);
        let run = |extra: &[&str]| {
            let mut args = vec!["svm-cli", "--data-dir", &dir, "--password", "Master!2026"];
            args.extend_from_slice(extra);
            execute_cli(&vec_args(&args))
        };
        run(&["init"]).expect("init");
        let add = [
            "item",
            "add",
            "--title",
            "Search",
            "--category",
            "database",
            "--db-type",
            "Elastic",
            "--db-host",
            "es.lan",
            "--url",
            "https://es.lan:5601",
            "--field",
            "sid=ORCL",
        ];
        let added = svm_domain::JsonValue::parse(&run(&add).expect("add")).expect("json");
        let id = added.get_string("id").expect("id");
        let load = || {
            let json = run(&["item", "get", &id, "--reveal"]).expect("get");
            let json = svm_domain::JsonValue::parse(&json).expect("json");
            svm_domain::VaultItem::from_json(&json).expect("item")
        };
        let item = load();
        assert_eq!(
            (item.db_type.as_str(), item.db_host.as_str(), item.db_port),
            ("elasticsearch", "es.lan", 9200)
        );
        assert_eq!(item.website_autofill, svm_domain::AutofillMode::HostPort);
        assert_eq!(item.custom_fields[0].label, "SID");
        assert_eq!(item.custom_fields[0].group, "additional");

        run(&["item", "edit", "--db-type", "oracle", &id]).expect("retype");
        assert_eq!(load().db_port, 1521);
        run(&["item", "edit", &id, "--db-port", "1600", "--db-name", "app"]).expect("port");
        run(&["item", "edit", &id, "--db-type", "MySQL"]).expect("retype");
        let item = load();
        assert_eq!((item.db_port, item.db_name.as_str()), (1600, "app"));
        for port in ["0", "70000", "x"] {
            assert!(
                run(&["item", "edit", &id, "--db-port", port]).is_err(),
                "{port}"
            );
        }
        assert!(run(&["item", "add", "--title", "X", "--db-host", "h"]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_cli_server_fields() {
        let dir = std::env::temp_dir().join("svm-cli-server-test");
        let dir = dir.to_str().expect("utf-8 temp dir").to_string();
        let _ = std::fs::remove_dir_all(&dir);
        let run = |extra: &[&str]| {
            let mut args = vec!["svm-cli", "--data-dir", &dir, "--password", "Master!2026"];
            args.extend_from_slice(extra);
            execute_cli(&vec_args(&args))
        };
        run(&["init"]).expect("init");
        // Every flag gets its own name as value, to catch swapped targets.
        let mut add = vec!["item", "add", "--category", "server", "--title", "Web"];
        add.extend(["--url", "10.0.0.5"]);
        for flag in args::SERVER_FLAGS {
            add.extend([flag, &flag[2..]]);
        }
        let added = svm_domain::JsonValue::parse(&run(&add).expect("add")).expect("json");
        let id = added.get_string("id").expect("id");
        let load = |extra: &[&str]| {
            let json = run(&[&["item", "get", &id], extra].concat()).expect("get");
            let json = svm_domain::JsonValue::parse(&json).expect("json");
            svm_domain::VaultItem::from_json(&json).expect("item")
        };
        let item = load(&["--reveal"]);
        assert_eq!(item.website_url, "10.0.0.5");
        let expected = svm_domain::ServerDetails {
            console_url: "console-url".into(),
            console_username: "console-username".into(),
            console_password: "console-password".into(),
            provider_name: "provider".into(),
            provider_website: "provider-url".into(),
            support_url: "support-url".into(),
            support_phone: "support-phone".into(),
        };
        assert_eq!(item.server_details, expected);
        assert_eq!(load(&[]).server_details.console_password, "********");

        run(&["item", "edit", "--provider", "Hetzner", &id]).expect("edit");
        assert!(run(&["item", "list", "--search", "hetzner"])
            .unwrap()
            .contains(&id));
        assert!(run(&["item", "add", "--title", "X", "--provider", "h"]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_cli_wifi_fields() {
        let dir = std::env::temp_dir().join("svm-cli-wifi-test");
        let dir = dir.to_str().expect("utf-8 temp dir").to_string();
        let _ = std::fs::remove_dir_all(&dir);
        let run = |extra: &[&str]| {
            let mut args = vec!["svm-cli", "--data-dir", &dir, "--password", "Master!2026"];
            args.extend_from_slice(extra);
            execute_cli(&vec_args(&args))
        };
        run(&["init"]).expect("init");
        // Flags get their own name as value, to catch swapped targets.
        let mut add = vec!["item", "add", "--category", "wifi", "--title", "Net"];
        for flag in args::WIFI_FLAGS {
            let value = if flag == "--wifi-hidden" {
                "yes"
            } else {
                &flag[2..]
            };
            add.extend([flag, value]);
        }
        let added = svm_domain::JsonValue::parse(&run(&add).expect("add")).expect("json");
        let id = added.get_string("id").expect("id");
        let load = |extra: &[&str]| {
            let json = run(&[&["item", "get", &id], extra].concat()).expect("get");
            let json = svm_domain::JsonValue::parse(&json).expect("json");
            svm_domain::VaultItem::from_json(&json).expect("item")
        };
        let item = load(&["--reveal"]);
        assert_eq!(
            (item.wifi_ssid.as_str(), item.wifi_security.as_str()),
            ("ssid", "wifi-security")
        );
        assert!(item.wifi_hidden);
        let expected = svm_domain::WifiDetails {
            base_station_name: "base-station".into(),
            base_station_password: "base-station-password".into(),
            server_address: "base-station-address".into(),
            airport_id: "airport-id".into(),
            attached_storage_password: "storage-password".into(),
        };
        assert_eq!(item.wifi_details, expected);
        let masked = load(&[]).wifi_details;
        assert_eq!(masked.base_station_password, "********");
        assert_eq!(masked.attached_storage_password, "********");

        let edit = ["item", "edit", "--wifi-security", "none", &id];
        run(&[&edit[..], &["--wifi-hidden", "no"]].concat()).expect("edit");
        let item = load(&[]);
        assert_eq!(item.wifi_security, svm_domain::WIFI_NO_SECURITY);
        assert!(!item.wifi_hidden);
        assert!(run(&["item", "edit", &id, "--wifi-hidden", "maybe"]).is_err());
        assert!(run(&["item", "add", "--title", "X", "--ssid", "n"]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_cli_bank_account_fields() {
        let dir = std::env::temp_dir().join("svm-cli-bank-test");
        let dir = dir.to_str().expect("utf-8 temp dir").to_string();
        let _ = std::fs::remove_dir_all(&dir);
        let run = |extra: &[&str]| {
            let mut args = vec!["svm-cli", "--data-dir", &dir, "--password", "Master!2026"];
            args.extend_from_slice(extra);
            execute_cli(&vec_args(&args))
        };
        run(&["init"]).expect("init");
        // Every flag gets its own name as value, to catch swapped targets.
        let mut add = vec!["item", "add", "--category", "bank_account"];
        add.extend(["--title", "Salary", "--username", "An"]);
        for flag in args::BANK_FLAGS {
            add.extend([flag, &flag[2..]]);
        }
        let added = svm_domain::JsonValue::parse(&run(&add).expect("add")).expect("json");
        let id = added.get_string("id").expect("id");
        let load = |extra: &[&str]| {
            let json = run(&[&["item", "get", &id], extra].concat()).expect("get");
            let json = svm_domain::JsonValue::parse(&json).expect("json");
            svm_domain::VaultItem::from_json(&json).expect("item")
        };
        let item = load(&["--reveal"]);
        assert_eq!(item.category, svm_domain::Category::BankAccount);
        let expected = svm_domain::BankAccountDetails {
            bank_name: "bank-name".into(),
            account_type: "account-type".into(),
            account_number: "account-number".into(),
            routing_number: "routing-number".into(),
            swift: "swift".into(),
            iban: "iban".into(),
            pin: "account-pin".into(),
            branch_name: "branch".into(),
            branch_phone: "branch-phone".into(),
            branch_address: "branch-address".into(),
        };
        assert_eq!(item.bank_account_details, expected);
        let masked = load(&[]).bank_account_details;
        for value in [masked.account_number, masked.iban, masked.pin] {
            assert_eq!(value, "********");
        }

        run(&["item", "edit", "--account-type", "money market", &id]).expect("edit");
        assert_eq!(load(&[]).bank_account_details.account_type, "Money Market");
        assert!(run(&["item", "edit", &id, "--pin", "1"]).is_err());
        assert!(run(&["item", "add", "--title", "X", "--iban", "1"]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_cli_crypto_wallet_fields() {
        let dir = std::env::temp_dir().join("svm-cli-wallet-test");
        let dir = dir.to_str().expect("utf-8 temp dir").to_string();
        let _ = std::fs::remove_dir_all(&dir);
        let run = |extra: &[&str]| {
            let mut args = vec!["svm-cli", "--data-dir", &dir, "--password", "Master!2026"];
            args.extend_from_slice(extra);
            execute_cli(&vec_args(&args))
        };
        run(&["init"]).expect("init");
        // Every flag gets its own name as value, to catch swapped targets.
        let mut add = vec!["item", "add", "--category", "crypto_wallet"];
        add.extend(["--title", "Cold storage", "--pass", "app-password"]);
        for flag in args::WALLET_FLAGS {
            add.extend([flag, &flag[2..]]);
        }
        let added = svm_domain::JsonValue::parse(&run(&add).expect("add")).expect("json");
        let id = added.get_string("id").expect("id");
        let load = |extra: &[&str]| {
            let json = run(&[&["item", "get", &id], extra].concat()).expect("get");
            let json = svm_domain::JsonValue::parse(&json).expect("json");
            svm_domain::VaultItem::from_json(&json).expect("item")
        };
        let item = load(&["--reveal"]);
        assert_eq!(item.category, svm_domain::Category::CryptoWallet);
        assert_eq!(item.password, "app-password");
        let expected = svm_domain::CryptoWalletDetails {
            wallet_app: "wallet-app".into(),
            wallet_type: "wallet-type".into(),
            recovery_phrase: "recovery-phrase".into(),
            passphrase: "wallet-passphrase".into(),
            pin: "wallet-pin".into(),
            network: "network".into(),
            address: "wallet-address".into(),
            private_key: "wallet-private-key".into(),
            derivation_path: "derivation-path".into(),
        };
        assert_eq!(item.crypto_wallet_details, expected);
        let masked = load(&[]).crypto_wallet_details;
        assert_eq!(masked.address, "wallet-address");
        for value in [
            masked.recovery_phrase,
            masked.passphrase,
            masked.pin,
            masked.private_key,
        ] {
            assert_eq!(value, "********");
        }

        run(&["item", "edit", "--network", "ethereum", &id]).expect("edit");
        assert_eq!(load(&[]).crypto_wallet_details.network, "Ethereum");
        assert!(run(&["item", "edit", &id, "--iban", "1"]).is_err());
        assert!(run(&["item", "add", "--title", "X", "--recovery-phrase", "a b"]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_cli_ssh_keys() {
        let dir = std::env::temp_dir().join("svm-cli-ssh-key-test");
        let dir = dir.to_str().expect("utf-8 temp dir").to_string();
        let _ = std::fs::remove_dir_all(&dir);
        let run = |extra: &[&str]| {
            let mut args = vec!["svm-cli", "--data-dir", &dir, "--password", "Master!2026"];
            args.extend_from_slice(extra);
            execute_cli(&vec_args(&args))
        };
        run(&["init"]).expect("init");
        let fixture = |name: &str| {
            let dir = env!("CARGO_MANIFEST_DIR");
            format!("{dir}/../svm-ssh-agent/tests/fixtures/{name}.pem")
        };
        let add = ["item", "add", "--title", "Prod", "--category", "ssh_key"];
        let key = fixture("rsa_pkcs8_passphrase");
        let added = run(&[&add[..], &["--ssh-key", &key, "--pass", "secret"]].concat());
        let added = svm_domain::JsonValue::parse(&added.expect("add")).expect("json");
        let id = added.get_string("id").expect("id");
        let masked = run(&["item", "get", &id]).expect("get");
        assert!(masked.contains("ssh-rsa AAAA") && masked.contains("SHA256:"));
        assert!(!masked.contains("PRIVATE KEY"));
        let shown = run(&["item", "get", &id, "--reveal"]).expect("reveal");
        assert!(shown.contains("BEGIN ENCRYPTED PRIVATE KEY"));

        let ecdsa = fixture("ecdsa");
        let added = run(&[&add[..], &["--ssh-key", &ecdsa]].concat()).expect("add ecdsa");
        let added = svm_domain::JsonValue::parse(&added).expect("json");
        let id = added.get_string("id").expect("id");
        let shown = run(&["item", "get", &id]).expect("get");
        assert!(shown.contains("ecdsa-sha2-nistp256 AAAA"));
        assert!(run(&["item", "add", "--title", "X", "--ssh-key", &key]).is_err());
        let rsa = run(&["ssh", "keygen", "--type", "rsa"]).expect("keygen");
        assert!(rsa.contains("ssh-rsa AAAA"));
        assert!(run(&["ssh", "keygen", "--type", "rsa", "--bits", "1024"]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_cli_custom_and_suggested_fields() {
        let dir = std::env::temp_dir().join("svm-cli-custom-field-test");
        let dir = dir.to_str().expect("utf-8 temp dir").to_string();
        let _ = std::fs::remove_dir_all(&dir);
        let run = |extra: &[&str]| {
            let mut args = vec!["svm-cli", "--data-dir", &dir, "--password", "Master!2026"];
            args.extend_from_slice(extra);
            execute_cli(&vec_args(&args))
        };
        run(&["init"]).expect("init");
        let add = ["item", "add", "--title", "Me", "--category", "identity"];
        let fields = [
            "--field",
            "zalo=0901",
            "--field",
            "Reminder Answer=Rex=1",
            "--field",
            "Blog=x",
            "--secret-field",
            "Code=s3cret",
        ];
        let added = run(&[&add[..], &fields[..]].concat()).expect("add");
        let added = svm_domain::JsonValue::parse(&added).expect("json");
        let id = added.get_string("id").expect("id");
        let load = |reveal: bool| {
            let mut args = vec!["item", "get", &id];
            args.extend(reveal.then_some("--reveal"));
            let json = svm_domain::JsonValue::parse(&run(&args).expect("get")).expect("json");
            let item = svm_domain::VaultItem::from_json(&json).expect("item");
            item.custom_fields
                .into_iter()
                .map(|f| format!("{}={} {}", f.label, f.value, f.group))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            load(true),
            [
                "Zalo=0901 internet",
                "Reminder Answer=Rex=1 internet",
                "Blog=x ",
                "Code=s3cret "
            ]
        );
        assert_eq!(
            load(false),
            [
                "Zalo=0901 internet",
                "Reminder Answer=******** internet",
                "Blog=x ",
                "Code=******** "
            ]
        );
        run(&[
            "item",
            "edit",
            "--field",
            "Zalo=0902",
            "--field",
            "blog=",
            &id,
        ])
        .expect("edit");
        assert_eq!(load(true)[0], "Zalo=0902 internet");
        assert_eq!(load(true).len(), 3);
        assert!(run(&["item", "edit", &id, "--field", "no value"]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_cli_item_edit_move_and_masked_get() {
        let dir = std::env::temp_dir().join("svm-cli-edit-move-test");
        let dir = dir.to_str().expect("utf-8 temp dir").to_string();
        let _ = std::fs::remove_dir_all(&dir);
        let run = |extra: &[&str]| {
            let mut args = vec!["svm-cli", "--data-dir", &dir, "--password", "Master!2026"];
            args.extend_from_slice(extra);
            execute_cli(&vec_args(&args))
        };
        run(&["init"]).expect("init");
        run(&["vault", "create", "--name", "Work"]).expect("vault create");

        // `--password` after `item add` is the item's password, not the master one.
        let add = run(&[
            "item",
            "add",
            "--title",
            "Mail",
            "--password",
            "Item!pw",
            "--vault",
            "work",
        ])
        .expect("item add");
        let id = add
            .split(r#""id":""#)
            .nth(1)
            .and_then(|s| s.split('"').next());
        let id = id.expect("item id").to_string();

        let masked = run(&["item", "get", &id]).expect("item get");
        assert!(!masked.contains("Item!pw"), "secret leaked: {masked}");
        assert!(masked.contains(r#""password":"********""#));
        assert!(run(&["item", "get", &id, "--reveal"])
            .expect("reveal")
            .contains("Item!pw"));

        run(&["item", "edit", &id, "--password", "New!pw", "--favorite"]).expect("edit");
        let revealed = run(&["item", "get", &id, "--reveal"]).expect("reveal");
        assert!(revealed.contains("New!pw") && revealed.contains(r#""isFavorite":true"#));
        assert!(run(&["item", "edit", &id]).is_err(), "edit with no change");

        let moved = run(&["item", "move", &id, "personal"]).expect("move");
        assert!(moved.contains(r#""moved":true"#));
        assert!(run(&["item", "get", &id])
            .expect("get")
            .contains(r#""vaultId":"personal""#));
        assert!(run(&["item", "move", &id, "missing"]).is_err());

        // Passkeys live in logins: no passkey items, and the old filter lists logins with one.
        let err = run(&["item", "add", "--title", "Key", "--category", "passkey"]).unwrap_err();
        assert!(err.contains("--category login"), "{err}");
        assert!(run(&["item", "edit", &id, "--category", "passkey"]).is_err());
        let listed = run(&["item", "list", "--category", "passkey"]).expect("list");
        assert!(!listed.contains(&id), "{listed}");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
