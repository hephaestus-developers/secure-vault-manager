//! # svm-vault
//!
//! Mô-đun nghiệp vụ quản lý vòng đời kho dữ liệu, phiên mở khóa trong RAM,
//! cơ chế tự động khóa (Auto-Lock), lịch sử sửa đổi (Revisions), tệp đính kèm
//! và các thao tác thêm, sửa, xóa mục lưu trữ.

pub mod attachment;
pub mod defaults;
pub mod items;
pub mod merge;
pub mod migration;
pub mod resolve;
pub mod service;
pub mod sync;

pub use attachment::AttachmentMeta;
pub use merge::{Change, ChangeKind, MergeCounts, Merged, Resolution, VaultRecords};
pub use migration::{convert_legacy_passkey_item, migrate_legacy_passkeys, MigrationReport};
pub use resolve::{mask_item_secrets, ResolvedVar};
pub use service::{zeroize_vault_item, SyncFile, VaultService};
pub use sync::{read_sync_file, SyncSource};

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::fs;
    use svm_crypto::generate_uuid_v4;
    use svm_domain::VaultItem;
    use svm_storage::VaultStorage;

    use super::*;

    #[test]
    fn two_sessions_cannot_overwrite_each_other() {
        let dir = std::env::temp_dir().join(format!("svm_lock_{}", generate_uuid_v4()));
        let open = || VaultService::with_storage(VaultStorage::new(dir.to_str().unwrap()));
        let add = |svc: &mut VaultService, title: &str| {
            svc.upsert_item(VaultItem {
                title: title.into(),
                ..Default::default()
            })
        };
        let mut app = open();
        app.create_vault("Personal", "pw").unwrap();
        add(&mut app, "First").unwrap();
        let file = || fs::read(dir.join("vault.svm")).unwrap();
        let saved = file();

        // A reader still sees the vault, and changes nothing on disk.
        let mut cli = open().allow_read_only();
        cli.unlock_with_credentials("", "pw").unwrap();
        assert!(cli.is_read_only());
        assert_eq!(cli.items().len(), 1);
        assert!(add(&mut cli, "Lost").is_err());
        assert!(cli.create_vault("Work", "").is_err());
        assert_eq!(cli.items().len(), 1);
        assert_eq!(file(), saved);
        // A writer is refused instead.
        let mut writer = open();
        assert!(writer.unlock_with_credentials("", "pw").is_err());
        assert!(writer.reset_vault().is_err());
        cli.lock();

        // Locking hands the right to write over, and the app then reads the new item.
        app.lock();
        cli.unlock_with_credentials("", "pw").unwrap();
        assert!(!cli.is_read_only());
        add(&mut cli, "Second").unwrap();
        drop(cli);
        // A wrong password does not keep the lock.
        assert!(writer.unlock_with_credentials("", "bad").is_err());
        app.unlock_with_credentials("", "pw").unwrap();
        assert_eq!(app.items().len(), 2);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn card_and_identity_details_are_saved_revealed_and_dropped_with_the_type() {
        let dir = std::env::temp_dir().join(format!("svm_details_{}", generate_uuid_v4()));
        let mut svc = VaultService::with_storage(VaultStorage::new(dir.to_str().unwrap()));
        svc.create_vault("Personal", "pw").unwrap();
        let card = svc
            .upsert_item_json(
                r#"{"title":"Visa","category":"card","cardNumber":"4111111111111111","cardDetails":{"pin":"4821"}}"#,
            )
            .unwrap();
        // The contact field of older versions, saved in `websiteUrl`.
        let identity = svc
            .upsert_item_json(
                r#"{"title":"Me","category":"identity","websiteUrl":"an@example.com / 0901234567","identityDetails":{"reminderAnswer":"Rex"}}"#,
            )
            .unwrap();

        svc.lock();
        svc.unlock_with_credentials("personal", "pw").unwrap();
        assert_eq!(svc.reveal_field(&card, "cardPin").unwrap(), "4821");
        assert_eq!(
            svc.reveal_field(&identity, "custom:Reminder Answer")
                .unwrap(),
            "Rex"
        );
        let find = |svc: &VaultService, id: &str| {
            svc.items().iter().find(|it| it.id == id).unwrap().clone()
        };
        assert_eq!(find(&svc, &card).card_details.card_type, "Visa");
        let mut item = find(&svc, &identity);
        assert_eq!(item.identity_details.email, "an@example.com");
        assert_eq!(item.identity_details.phone_default, "0901234567");
        assert_eq!(item.website_url, "");
        let list = svc
            .list_items_json(Some(r#"{"search":"an@example"}"#))
            .unwrap();
        assert!(list.contains(&identity) && !list.contains("0901234567"));

        item.category = svm_domain::Category::SecureNote;
        svc.upsert_item(item).unwrap();
        assert!(find(&svc, &identity).identity_details.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn server_details_are_saved_searched_revealed_and_dropped_with_the_type() {
        let dir = std::env::temp_dir().join(format!("svm_server_{}", generate_uuid_v4()));
        let mut svc = VaultService::with_storage(VaultStorage::new(dir.to_str().unwrap()));
        svc.create_vault("Personal", "pw").unwrap();
        let id = svc
            .upsert_item_json(
                r#"{"title":"Web","category":"server","websiteUrl":"10.0.0.5","serverDetails":{"consolePassword":"panel-secret","providerName":"Hetzner"}}"#,
            )
            .unwrap();
        svc.lock();
        svc.unlock_with_credentials("personal", "pw").unwrap();
        assert_eq!(
            svc.reveal_field(&id, "consolePassword").unwrap(),
            "panel-secret"
        );
        let list = svc
            .list_items_json(Some(r#"{"search":"hetzner"}"#))
            .unwrap();
        assert!(list.contains(&id) && !list.contains("panel-secret"));

        let mut item = svc.items()[0].clone();
        item.category = svm_domain::Category::SecureNote;
        svc.upsert_item(item).unwrap();
        assert!(svc.items()[0].server_details.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn wifi_networks_are_found_by_name_and_reveal_their_passwords() {
        let dir = std::env::temp_dir().join(format!("svm_wifi_{}", generate_uuid_v4()));
        let mut svc = VaultService::with_storage(VaultStorage::new(dir.to_str().unwrap()));
        svc.create_vault("Personal", "pw").unwrap();
        let id = svc
            .upsert_item_json(
                r#"{"title":"Net","category":"wifi","wifiSsid":"Garden_5G","wifiHidden":true,"wifiDetails":{"baseStationName":"Attic","baseStationPassword":"st-pw","attachedStoragePassword":"disk-pw"}}"#,
            )
            .unwrap();
        svc.lock();
        svc.unlock_with_credentials("personal", "pw").unwrap();
        assert!(svc.items()[0].wifi_hidden);
        let reveal = |field: &str| svc.reveal_field(&id, field).unwrap();
        assert_eq!(reveal("baseStationPassword"), "st-pw");
        assert_eq!(reveal("attachedStoragePassword"), "disk-pw");
        for query in ["garden", "attic"] {
            let filter = format!(r#"{{"search":"{query}"}}"#);
            let list = svc.list_items_json(Some(&filter)).unwrap();
            assert!(list.contains(&id) && !list.contains("st-pw"), "{query}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn bank_accounts_are_found_by_bank_and_reveal_their_secrets() {
        let dir = std::env::temp_dir().join(format!("svm_bank_{}", generate_uuid_v4()));
        let mut svc = VaultService::with_storage(VaultStorage::new(dir.to_str().unwrap()));
        svc.create_vault("Personal", "pw").unwrap();
        let id = svc
            .upsert_item_json(
                r#"{"title":"Salary","category":"bank_account","username":"An","bankAccountDetails":{"bankName":"Vietcombank","accountNumber":"0071001","iban":"GB82WEST","pin":"4821"}}"#,
            )
            .unwrap();
        svc.lock();
        svc.unlock_with_credentials("personal", "pw").unwrap();
        assert_eq!(svc.items()[0].category, svm_domain::Category::BankAccount);
        for (field, value) in [
            ("accountNumber", "0071001"),
            ("iban", "GB82WEST"),
            ("accountPin", "4821"),
        ] {
            assert_eq!(svc.reveal_field(&id, field).unwrap(), value);
        }
        let list = svc
            .list_items_json(Some(r#"{"search":"vietcom","category":"bank_account"}"#))
            .unwrap();
        assert!(list.contains(&id));
        assert!(!list.contains("0071001") && !list.contains("GB82WEST"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn crypto_wallets_are_found_by_app_and_reveal_their_secrets() {
        let dir = std::env::temp_dir().join(format!("svm_wallet_{}", generate_uuid_v4()));
        let mut svc = VaultService::with_storage(VaultStorage::new(dir.to_str().unwrap()));
        svc.create_vault("Personal", "pw").unwrap();
        let id = svc
            .upsert_item_json(
                r#"{"title":"Cold storage","category":"crypto_wallet","password":"app-pw","cryptoWalletDetails":{"walletApp":"Ledger","network":"Ethereum","recoveryPhrase":"abandon\nability","passphrase":"extra","pin":"4821","privateKey":"e9873d"}}"#,
            )
            .unwrap();
        svc.lock();
        svc.unlock_with_credentials("personal", "pw").unwrap();
        assert_eq!(svc.items()[0].category, svm_domain::Category::CryptoWallet);
        for (field, value) in [
            ("password", "app-pw"),
            ("recoveryPhrase", "abandon ability"),
            ("walletPassphrase", "extra"),
            ("walletPin", "4821"),
            ("walletPrivateKey", "e9873d"),
        ] {
            assert_eq!(svc.reveal_field(&id, field).unwrap(), value);
        }
        for search in ["ledger", "ether"] {
            let list = svc
                .list_items_json(Some(&format!(
                    r#"{{"search":"{search}","category":"crypto_wallet"}}"#
                )))
                .unwrap();
            assert!(list.contains(&id));
            assert!(!list.contains("abandon") && !list.contains("e9873d"));
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_vault_service_lifecycle_and_crud() {
        let dir = format!("/tmp/svm_test_vault_svc_{}", generate_uuid_v4());
        let mut svc = VaultService::with_storage(VaultStorage::new(&dir));

        // Kho chưa được khởi tạo thì không được phép mở khóa bằng bất kỳ mật khẩu nào
        assert!(!svc.is_configured());
        assert!(svc.unlock_with_credentials("personal", "anything").is_err());
        assert!(!svc.is_unlocked());

        let id = svc
            .create_vault("Personal Vault", "StrongMaster#2026")
            .expect("create vault");
        assert_eq!(id, "personal");
        assert!(svc.is_unlocked());

        // Upsert new item
        let new_item = VaultItem {
            title: "GitLab Enterprise".to_string(),
            username: "hai@hephaestus.io".to_string(),
            password: "GitLab#SuperSecret!99".to_string(),
            ..VaultItem::default()
        };
        let item_id = svc.upsert_item(new_item).expect("upsert item");

        let summary_list = svc.list_items_json(None).expect("list items");
        assert!(summary_list.contains("GitLab Enterprise"));
        assert!(!summary_list.contains("GitLab#SuperSecret!99"));

        let detail_json = svc.get_item_json(&item_id).expect("get item detail");
        assert!(detail_json.contains("GitLab#SuperSecret!99"));

        let revealed = svc
            .reveal_field(&item_id, "password")
            .expect("reveal password");
        assert_eq!(revealed, "GitLab#SuperSecret!99");

        // Lock and re-unlock
        svc.lock();
        assert!(!svc.is_unlocked());
        assert!(svc.list_items_json(None).is_err());
        assert!(svc.upsert_item(VaultItem::default()).is_err());
        assert!(svc.delete_vault("personal", "StrongMaster#2026").is_err());

        svc.unlock_with_credentials("personal", "StrongMaster#2026")
            .expect("unlock");
        assert!(svc.is_unlocked());
        assert!(svc.list_vaults_json().contains("\"configured\":true"));

        // Tạo thêm vault phụ để kiểm tra xóa vault cần đúng mật khẩu
        let work_id = svc
            .create_vault("Work Vault", "StrongMaster#2026")
            .expect("create work vault");
        assert!(svc.delete_vault(&work_id, "WrongPassword").is_err());
        svc.delete_vault(&work_id, "StrongMaster#2026")
            .expect("delete vault with right password");

        // Kiểm tra auto-lock khi vượt quá idle threshold
        svc.apply_settings_json(r#"{"auto_lock_minutes":1,"auto_empty_trash":false}"#);
        assert!(!svc.report_idle(30_000));
        assert!(svc.is_unlocked());
        assert!(svc.report_idle(60_000));
        assert!(!svc.is_unlocked());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v1_vault_upgrades_kdf_and_keeps_both_unlock_paths() {
        use svm_crypto::{
            chacha20_poly1305_encrypt, derive_kek, normalize_recovery_key, KdfParams,
            LEGACY_KDF_ITERATIONS,
        };
        let dir = std::env::temp_dir().join(format!("svm_kdf_{}", generate_uuid_v4()));
        let storage = VaultStorage::new(dir.to_string_lossy().to_string());
        let rec = "ABCD-EFGH-JKLM-NPQR-STUV-WXYZ";
        let dek = [9u8; 32];
        // Dựng tệp v1 đúng bố cục cũ
        let mut f = b"SVM1\x01".to_vec();
        for (secret, aad) in [
            ("pw".to_string(), &b"svm-master-dek-v1"[..]),
            (normalize_recovery_key(rec), &b"svm-recovery-dek-v1"[..]),
        ] {
            let kek = derive_kek(&secret, &[1; 16], LEGACY_KDF_ITERATIONS);
            f.extend_from_slice(&[1; 16]);
            f.extend_from_slice(&[2; 12]);
            f.extend_from_slice(&chacha20_poly1305_encrypt(&kek, &[2; 12], aad, &dek));
        }
        f.extend_from_slice(&[3; 12]);
        let payload = format!(r#"{{"vaults":[],"items":[],"recoveryKey":"{rec}"}}"#);
        f.extend_from_slice(&chacha20_poly1305_encrypt(
            &dek,
            &[3; 12],
            b"svm-vault-payload-v1",
            payload.as_bytes(),
        ));
        fs::create_dir_all(&dir).unwrap();
        fs::write(storage.vault_file_path(), &f).unwrap();

        assert!(storage.unlock_with_recovery(rec).is_ok());
        let mut svc = VaultService::with_storage(storage.clone());
        assert!(svc.unlock_with_credentials("", "wrong").is_err());
        svc.unlock_with_credentials("", "pw").unwrap();

        assert_eq!(
            fs::read(storage.vault_file_path()).unwrap()[4],
            svm_storage::header::VAULT_VERSION
        );
        let (h, d, _) = storage.unlock_with_password("pw").unwrap();
        assert_eq!(d, dek);
        assert_eq!(h.master_kdf, KdfParams::recommended());
        let (h, d, _) = storage.unlock_with_recovery(rec).unwrap();
        assert_eq!(d, dek);
        assert_eq!(h.recovery_kdf, KdfParams::recommended());

        // Ghi đĩa thất bại: báo lỗi và không giữ mục trong RAM
        fs::remove_dir_all(&dir).unwrap();
        fs::write(&dir, b"not a directory").unwrap();
        assert!(svc.upsert_item(VaultItem::default()).is_err());
        assert!(svc.items().is_empty());
        fs::remove_file(&dir).unwrap();
    }

    #[test]
    fn test_v2_vault_upgrades_to_v3_argon2id() {
        use svm_crypto::{
            chacha20_poly1305_encrypt, derive_kek, normalize_recovery_key, KdfParams,
            KDF_ITERATIONS,
        };
        let dir = std::env::temp_dir().join(format!("svm_v2_{}", generate_uuid_v4()));
        let storage = VaultStorage::new(dir.to_string_lossy().to_string());
        let rec = "ABCD-EFGH-JKLM-NPQR-STUV-WXYZ";
        let dek = [6u8; 32];
        let mut f = b"SVM1\x02".to_vec();
        f.extend_from_slice(&KDF_ITERATIONS.to_le_bytes());
        f.extend_from_slice(&KDF_ITERATIONS.to_le_bytes());
        for (secret, aad) in [
            ("pw".to_string(), &b"svm-master-dek-v1"[..]),
            (normalize_recovery_key(rec), &b"svm-recovery-dek-v1"[..]),
        ] {
            let kek = derive_kek(&secret, &[1; 16], KDF_ITERATIONS);
            f.extend_from_slice(&[1; 16]);
            f.extend_from_slice(&[2; 12]);
            f.extend_from_slice(&chacha20_poly1305_encrypt(&kek, &[2; 12], aad, &dek));
        }
        f.extend_from_slice(&[3; 12]);
        let payload = format!(r#"{{"vaults":[],"items":[],"recoveryKey":"{rec}"}}"#);
        f.extend_from_slice(&chacha20_poly1305_encrypt(
            &dek,
            &[3; 12],
            b"svm-vault-payload-v1",
            payload.as_bytes(),
        ));
        fs::create_dir_all(&dir).unwrap();
        fs::write(storage.vault_file_path(), &f).unwrap();

        // Mở bằng khóa khôi phục: chỉ khe Recovery được nâng, tệp đã chuyển sang định dạng hiện tại.
        let mut svc = VaultService::with_storage(storage.clone());
        svc.unlock_with_credentials("__recovery__", rec).unwrap();
        assert_eq!(
            storage.vault_format_version(),
            Some(svm_storage::header::VAULT_VERSION)
        );
        let (h, _, _) = storage.unlock_with_recovery(rec).unwrap();
        assert_eq!(h.recovery_kdf, KdfParams::recommended());
        assert_eq!(h.master_kdf, KdfParams::pbkdf2(KDF_ITERATIONS));
        svc.lock();

        // Mở bằng mật khẩu: khe Master được nâng lên Argon2id.
        svc.unlock_with_credentials("", "pw").unwrap();
        let (h, d, _) = storage.unlock_with_password("pw").unwrap();
        assert_eq!(d, dek);
        assert_eq!(h.master_kdf, KdfParams::recommended());
        assert!(!h.needs_kdf_upgrade());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_pq_identity_persists_and_requires_unlock() {
        let dir = std::env::temp_dir().join(format!("svm_pq_{}", generate_uuid_v4()));
        let storage = VaultStorage::new(dir.to_string_lossy().to_string());
        let mut svc = VaultService::with_storage(storage.clone());
        svc.create_vault("Personal", "pw").unwrap();
        let pk1 = svc.pq_public_key().unwrap();
        assert_eq!(svc.pq_public_key().unwrap(), pk1);
        svc.lock();
        assert!(svc.pq_public_key().is_err());
        svc.unlock_with_credentials("", "pw").unwrap();
        assert_eq!(svc.pq_public_key().unwrap(), pk1);
        let _ = fs::remove_dir_all(&dir);
    }

    fn passkey(credential_id: &str) -> svm_domain::PasskeyCredential {
        svm_domain::PasskeyCredential {
            credential_id: credential_id.to_string(),
            rp_id: "github.com".to_string(),
            user_name: "octocat".to_string(),
            private_key: format!("key-{credential_id}"),
            ..Default::default()
        }
    }

    fn fresh_vault(name: &str) -> (VaultService, String) {
        let dir = format!("/tmp/svm_test_vault_{name}_{}", generate_uuid_v4());
        let mut svc = VaultService::with_storage(VaultStorage::new(&dir));
        svc.create_vault("Personal Vault", "StrongMaster#2026")
            .expect("create vault");
        (svc, dir)
    }

    #[test]
    fn passkey_sign_ins_are_not_edits() {
        let (mut svc, dir) = fresh_vault("passkey_use");
        let mut legacy_counter = passkey("c1");
        legacy_counter.sign_count = 4;
        let item = VaultItem {
            title: "GitHub".to_string(),
            passkeys: vec![legacy_counter, passkey("c2")],
            ..VaultItem::default()
        };
        let id = svc.upsert_item(item).expect("upsert");
        let stale = svc.items().iter().find(|it| it.id == id).unwrap().clone();
        let updated_at = stale.updated_at;

        svc.record_passkey_use(&id, "c1", 5).expect("record use");
        let used = svc.items().iter().find(|it| it.id == id).unwrap().clone();
        assert_eq!(used.passkeys[0].sign_count, 5);
        assert!(used.passkeys[0].last_used_at > 0);
        assert_eq!(used.passkeys[1].last_used_at, 0);
        assert_eq!(used.updated_at, updated_at);
        assert_eq!(svc.list_history_json(&id).expect("history"), "[]");

        // Saving a copy taken before the sign-in keeps the newer usage record.
        svc.upsert_item(stale).expect("save stale copy");
        let saved = svc.items().iter().find(|it| it.id == id).unwrap();
        assert_eq!(saved.passkeys[0].sign_count, 5);
        assert_eq!(
            saved.passkeys[0].last_used_at,
            used.passkeys[0].last_used_at
        );

        // And it is on disk.
        svc.lock();
        svc.unlock_with_credentials("personal", "StrongMaster#2026")
            .expect("unlock");
        let reloaded = svc.items().iter().find(|it| it.id == id).unwrap();
        assert_eq!(reloaded.passkeys[0].sign_count, 5);
        assert!(svc.record_passkey_use(&id, "missing", 1).is_err());
        assert!(svc.record_passkey_use("missing", "c1", 1).is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn passkey_keys_never_leave_the_vault_but_survive_client_saves() {
        let (mut svc, dir) = fresh_vault("passkey_keys");
        let id = svc
            .upsert_item(VaultItem {
                title: "GitHub".to_string(),
                password: "hunter2".to_string(),
                passkeys: vec![passkey("c1"), passkey("c2")],
                ..VaultItem::default()
            })
            .expect("upsert");

        // What the app sees has no key, and saving it back keeps the keys.
        let client = svc.get_item_json(&id).expect("get");
        assert!(!client.contains("key-c1"));
        let mut edited = svc.get_item_json(&id).expect("get");
        edited = edited.replace("\"hunter2\"", "\"hunter3\"");
        svc.upsert_item_json(&edited).expect("save from client");
        let saved = svc.items().iter().find(|it| it.id == id).unwrap();
        assert_eq!(saved.password, "hunter3");
        assert_eq!(saved.passkeys[0].private_key, "key-c1");
        assert_eq!(saved.passkeys[1].private_key, "key-c2");
        let history = svc.list_history_json(&id).expect("history");
        assert!(!history.contains("key-c"));

        // A passkey without a key anywhere cannot sign and is dropped.
        let mut forged = saved.clone();
        forged.passkeys.push(svm_domain::PasskeyCredential {
            credential_id: "forged".to_string(),
            ..Default::default()
        });
        svc.upsert_item(forged).expect("save");
        assert_eq!(
            svc.items()
                .iter()
                .find(|it| it.id == id)
                .unwrap()
                .passkeys
                .len(),
            2
        );

        // Removing one passkey is an edit that history can undo.
        svc.remove_passkey(&id, "c1").expect("remove");
        let item = svc.items().iter().find(|it| it.id == id).unwrap();
        assert_eq!(item.passkeys.len(), 1);
        assert!(svc.remove_passkey(&id, "c1").is_err());
        let last = svc.item_revisions(&id).unwrap().1.last().unwrap().revision;
        svc.restore_history(&id, last).expect("restore");
        let item = svc.items().iter().find(|it| it.id == id).unwrap();
        assert_eq!(item.passkeys.len(), 2);
        assert_eq!(item.passkeys[0].private_key, "key-c1");

        // Only logins hold passkeys.
        let mut note = item.clone();
        note.category = svm_domain::Category::SecureNote;
        assert!(svc.upsert_item(note).is_err());

        // "Passkeys" in the sidebar is a filter on logins.
        let other = svc
            .upsert_item(VaultItem {
                title: "No passkey".to_string(),
                ..VaultItem::default()
            })
            .expect("upsert");
        for filter in [r#"{"hasPasskey":true}"#, r#"{"category":"passkey"}"#] {
            let list = svc.list_items_json(Some(filter)).expect("list");
            assert!(list.contains(&id), "{filter}");
            assert!(!list.contains(&other), "{filter}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unlocking_turns_legacy_passkey_items_into_logins_once() {
        let (mut svc, dir) = fresh_vault("passkey_migration");
        let login = svc
            .upsert_item(VaultItem {
                title: "GitHub".to_string(),
                username: "octocat".to_string(),
                password: "hunter2".to_string(),
                website_url: "https://github.com/login".to_string(),
                ..VaultItem::default()
            })
            .expect("login");
        // Items as the previous release stored them.
        let mut merged = VaultItem {
            id: "legacy-1".to_string(),
            title: "github.com Passkey".to_string(),
            category: svm_domain::Category::Passkey,
            username: "octocat".to_string(),
            vault_id: "personal".to_string(),
            passkeys: vec![passkey("c1")],
            ..VaultItem::default()
        };
        let mut apart = merged.clone();
        apart.id = "legacy-2".to_string();
        apart.username = "hubot".to_string();
        apart.passkeys = vec![passkey("c2")];
        svc.items.push(merged.clone());
        svc.items.push(apart);
        svc.persist().expect("persist");
        svc.lock();

        svc.unlock_with_credentials("personal", "StrongMaster#2026")
            .expect("unlock");
        let report = svc.take_migration_report().expect("report");
        assert_eq!((report.merged, report.converted), (1, 1));
        assert!(svc.take_migration_report().is_none());
        let gh = svc.items().iter().find(|it| it.id == login).unwrap();
        assert_eq!(gh.passkeys[0].private_key, "key-c1");
        assert_eq!(gh.password, "hunter2");
        assert!(svc.items().iter().all(|it| it.id != "legacy-1"));
        let hubot = svc.items().iter().find(|it| it.id == "legacy-2").unwrap();
        assert_eq!(hubot.category, svm_domain::Category::Login);
        assert_eq!(hubot.title, "github.com");

        // Written back at once, so the next unlock has nothing to do.
        svc.lock();
        svc.unlock_with_credentials("personal", "StrongMaster#2026")
            .expect("unlock again");
        assert!(svc.take_migration_report().is_none());

        // Imports of old backups convert the same way.
        merged.id = "legacy-3".to_string();
        svc.upsert_item(merged).expect("import");
        let imported = svc.items().iter().find(|it| it.id == "legacy-3").unwrap();
        assert_eq!(imported.category, svm_domain::Category::Login);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn logos_stay_out_of_lists_and_history_and_survive_a_restore() {
        let dir = std::env::temp_dir().join(format!("svm-logo-{}", svm_crypto::generate_uuid_v4()));
        let mut svc =
            VaultService::with_storage(svm_storage::VaultStorage::new(dir.to_string_lossy()));
        svc.create_vault("Personal", "MasterPass!123").unwrap();
        let logo = |tail: &str| format!("iVBORw0KGgo{tail}");
        let id = svc
            .upsert_item(svm_domain::VaultItem {
                title: "First".into(),
                custom_icon: logo("AAAA"),
                ..Default::default()
            })
            .unwrap();
        let get = |svc: &VaultService| svc.items().iter().find(|i| i.id == id).unwrap().clone();

        let plain = svc.list_items_json(None).unwrap();
        let with = svc
            .list_items_json(Some(r#"{"includeIcons":true}"#))
            .unwrap();
        assert!(!plain.contains("customIcon") && with.contains(&logo("AAAA")));

        // Changing only the logo is saved but is not a revision.
        let mut item = get(&svc);
        item.custom_icon = logo("BBBB");
        svc.upsert_item(item).unwrap();
        assert_eq!(get(&svc).custom_icon, logo("BBBB"));
        assert_eq!(svc.list_history_json(&id).unwrap(), "[]");

        let mut item = get(&svc);
        item.title = "Second".into();
        svc.upsert_item(item).unwrap();
        let history = svc.list_history_json(&id).unwrap();
        assert!(history.contains("First") && !history.contains("customIcon"));
        svc.restore_history(&id, 1).unwrap();
        let restored = get(&svc);
        assert_eq!(restored.title, "First");
        assert_eq!(restored.custom_icon, logo("BBBB"));

        // Part of the encrypted vault itself.
        svc.lock();
        svc.unlock_with_credentials("personal", "MasterPass!123")
            .unwrap();
        assert_eq!(get(&svc).custom_icon, logo("BBBB"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A vault in its own directory, with one item that was edited once and has a file.
    fn vault_with_attachment() -> (std::path::PathBuf, VaultService, String) {
        let dir = std::env::temp_dir().join(format!("svm_safe_{}", generate_uuid_v4()));
        let mut svc = VaultService::with_storage(VaultStorage::new(dir.to_str().unwrap()));
        svc.create_vault("Personal", "pw").unwrap();
        let id = svc
            .upsert_item(VaultItem {
                title: "Bank".into(),
                password: "old".into(),
                ..Default::default()
            })
            .unwrap();
        let mut item = svc.items()[0].clone();
        item.password = "new".into();
        svc.upsert_item(item).unwrap();
        let file = dir.join("contract.txt");
        fs::write(&file, "important").unwrap();
        svc.add_attachment(&id, file.to_str().unwrap()).unwrap();
        (dir, svc, id)
    }

    fn files(dir: &std::path::Path) -> usize {
        fs::read_dir(dir.join("attachments")).unwrap().count()
    }

    /// Makes every save fail until the returned bytes are put back.
    fn break_saving(dir: &std::path::Path) -> Vec<u8> {
        let vault = dir.join("vault.svm");
        let saved = fs::read(&vault).unwrap();
        fs::remove_file(&vault).unwrap();
        fs::create_dir(&vault).unwrap();
        fs::write(vault.join("x"), "x").unwrap();
        saved
    }

    fn repair_saving(dir: &std::path::Path, saved: &[u8]) {
        let vault = dir.join("vault.svm");
        fs::remove_dir_all(&vault).unwrap();
        fs::write(&vault, saved).unwrap();
    }

    #[test]
    fn first_run_setup_never_replaces_a_vault() {
        let (dir, mut svc, _) = vault_with_attachment();
        let before = fs::read(dir.join("vault.svm")).unwrap();
        let setup = r#"{"name":"New","initialSetup":true}"#;
        assert!(svc.create_vault(setup, "other").is_err());
        svc.lock();
        assert!(svc.create_vault(setup, "other").is_err());
        assert!(svc.create_vault("New", "other").is_err());
        assert!(!svc.is_unlocked());
        assert_eq!(fs::read(dir.join("vault.svm")).unwrap(), before);
        svc.unlock_with_credentials("", "pw").unwrap();
        assert_eq!(svc.items().len(), 1);
        // After a reset the setup works again.
        svc.reset_vault().unwrap();
        svc.create_vault(setup, "other").unwrap();
        assert!(svc.is_unlocked() && svc.items().is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn revisions_keep_unique_numbers_past_the_limit() {
        let (dir, mut svc, id) = vault_with_attachment();
        for i in 0..30 {
            let mut item = svc.items()[0].clone();
            item.password = format!("pw{i}");
            svc.upsert_item(item).unwrap();
        }
        let numbers = |svc: &VaultService| -> Vec<u32> {
            svc.revisions[0].1.iter().map(|r| r.revision).collect()
        };
        assert_eq!(numbers(&svc), (12..=31).collect::<Vec<_>>());
        svc.restore_history(&id, 31).unwrap();
        assert_eq!(svc.items()[0].password, "pw28");

        // Vaults saved by older versions repeat the last number.
        for rev in svc.revisions[0].1.iter_mut().skip(10) {
            rev.revision = 21;
        }
        svc.persist().unwrap();
        svc.lock();
        svc.unlock_with_credentials("", "pw").unwrap();
        let loaded = numbers(&svc);
        assert!(loaded.windows(2).all(|w| w[0] < w[1]), "{loaded:?}");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn an_item_brought_back_by_an_import_keeps_its_files_and_history() {
        const DAY: i64 = 86_400_000;
        let (dir, mut svc, id) = vault_with_attachment();
        svc.auto_empty_trash = true;
        let backup = svc.items()[0].clone();
        svc.trash_item(&id).unwrap();
        assert_eq!(svc.import_items(Vec::new(), vec![backup]).unwrap(), (1, 0));
        assert!(svc.trash.is_empty() && !svc.items()[0].trashed);

        // Older versions left the record behind; it must not expire a live item.
        let old = |id: &str| svm_domain::TrashItem {
            item_id: id.into(),
            trashed_at: now_ms() - 40 * DAY,
        };
        svc.trash.push(old(&id));
        assert_eq!(svc.purge_expired_trash(30).unwrap(), 0);
        svc.persist().unwrap();
        svc.lock();
        svc.unlock_with_credentials("", "pw").unwrap();
        assert!(svc.trash.is_empty());
        assert_eq!((svc.attachments.len(), files(&dir)), (1, 1));
        assert_eq!(svc.revisions.len(), 1);

        // What really is in the trash still expires.
        svc.trash_item(&id).unwrap();
        svc.trash[0] = old(&id);
        assert_eq!(svc.purge_expired_trash(30).unwrap(), 1);
        assert_eq!((svc.items().len(), files(&dir)), (0, 0));
        let _ = fs::remove_dir_all(dir);
    }

    fn now_ms() -> i64 {
        crate::defaults::current_timestamp_ms()
    }

    #[test]
    fn a_failed_save_changes_nothing() {
        let (dir, mut svc, id) = vault_with_attachment();
        let vault_id = svc.create_vault("Work", "").unwrap();
        let mut other = svc.items()[0].clone();
        other.id = "other".into();
        other.vault_id = vault_id.clone();
        svc.upsert_item(other).unwrap();
        let source = dir.join("contract.txt");
        let source = source.to_str().unwrap();
        svc.add_attachment("other", source).unwrap();
        let attachment = svc.attachments[0].id.clone();
        let state = svc.serialize_state();

        let saved = break_saving(&dir);
        assert!(svc.trash_item(&id).is_err());
        assert!(svc.purge_item(&id).is_err());
        assert!(svc.delete_attachment(&attachment).is_err());
        assert!(svc.add_attachment(&id, source).is_err());
        assert!(svc.delete_vault(&vault_id, "").is_err());
        assert!(svc.rename_vault(&vault_id, "X").is_err());
        assert!(svc
            .import_items(Vec::new(), vec![VaultItem::default()])
            .is_err());
        assert_eq!(svc.serialize_state(), state);
        assert_eq!(files(&dir), 2);
        repair_saving(&dir, &saved);

        assert!(svc.add_attachment("nobody", source).is_err());
        svc.delete_attachment(&attachment).unwrap();
        svc.delete_vault(&vault_id, "").unwrap();
        assert_eq!((svc.items().len(), files(&dir)), (1, 0));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn two_vaults_sync_through_their_records() {
        let (dir, mut desktop, id) = vault_with_attachment();
        let phone_dir = std::env::temp_dir().join(format!("svm_phone_{}", generate_uuid_v4()));
        let mut phone = VaultService::with_storage(VaultStorage::new(phone_dir.to_str().unwrap()));
        phone.create_vault("Personal", "other").unwrap();
        let none = HashMap::new();
        let swap = |a: &mut VaultService, b: &mut VaultService| {
            let first = a.merge_records(b.sync_records().unwrap(), &none).unwrap();
            let second = b.merge_records(a.sync_records().unwrap(), &none).unwrap();
            (first, second)
        };
        assert_eq!(swap(&mut desktop, &mut phone).1.added, 1);
        // Nothing left to do, so nothing is written and no history appears.
        let history = desktop.revisions.clone();
        let copies = || fs::read_dir(dir.join("backups")).map_or(0, |d| d.count());
        assert_eq!(copies(), 0);
        assert_eq!(swap(&mut desktop, &mut phone), Default::default());
        assert_eq!((copies(), &desktop.revisions), (0, &history));

        let mut item = phone.items()[0].clone();
        item.password = "from phone".into();
        phone.upsert_item(item).unwrap();
        let edited_at = phone.items()[0].updated_at;
        let backup = fs::read(dir.join("vault.svm")).unwrap();
        assert_eq!(swap(&mut desktop, &mut phone).0.updated, 1);
        let synced = &desktop.items()[0];
        assert_eq!(
            (synced.password.as_str(), synced.updated_at),
            ("from phone", edited_at)
        );
        assert_eq!(files(&dir), 1);
        let last = desktop.revisions[0].1.last().unwrap();
        assert_eq!(last.snapshot.password, "new");
        let copy = fs::read_dir(dir.join("backups")).unwrap().next().unwrap();
        assert_eq!(fs::read(copy.unwrap().path()).unwrap(), backup);

        // The versions survive locking, and a failed save keeps the attachment.
        phone.lock();
        phone.unlock_with_credentials("", "other").unwrap();
        phone.purge_item(&id).unwrap();
        let saved = break_saving(&dir);
        assert!(desktop
            .merge_records(phone.sync_records().unwrap(), &none)
            .is_err());
        assert_eq!((desktop.items().len(), files(&dir)), (1, 1));
        repair_saving(&dir, &saved);
        assert_eq!(swap(&mut desktop, &mut phone).0.deleted, 1);
        assert_eq!((desktop.items().len(), files(&dir)), (0, 0));

        // A restored backup beats the deletion, everywhere.
        let restored = VaultItem {
            id: id.clone(),
            password: "again".into(),
            ..Default::default()
        };
        desktop.import_items(Vec::new(), vec![restored]).unwrap();
        assert_eq!(swap(&mut desktop, &mut phone).1.added, 1);
        for dir in [dir, phone_dir] {
            let _ = fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn importing_an_unchanged_backup_leaves_the_history_alone() {
        let (dir, mut svc, _) = vault_with_attachment();
        let before = (svc.items().to_vec(), svc.revisions.clone());
        let backup = svc.items().to_vec();
        assert_eq!(svc.import_items(Vec::new(), backup).unwrap(), (1, 0));
        assert_eq!((svc.items().to_vec(), svc.revisions.clone()), before);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_copied_vault_file_gets_its_own_device_id() {
        let (dir, svc, _) = vault_with_attachment();
        let own = svc.device_id();
        assert_eq!(svc.storage().device_id(), own);
        let other = dir.join("copy");
        fs::create_dir_all(&other).unwrap();
        fs::copy(dir.join("vault.svm"), other.join("vault.svm")).unwrap();
        assert_ne!(VaultStorage::new(other.to_str().unwrap()).device_id(), own);
        let _ = fs::remove_dir_all(dir);
    }
}
