//! # svm-transfer
//!
//! Nhập và xuất dữ liệu của Secure Vault Manager: bản sao lưu mã hóa `.svm` (bằng mật khẩu,
//! hoặc niêm phong cho người nhận) và JSON không mã hóa có cùng nội dung. Tệp của ứng
//! dụng khác chưa được hỗ trợ.

pub mod exporters;
pub mod format;
pub mod importers;

pub use exporters::{
    export_bundle_sealed_to_bytes, export_bundle_sealed_to_file, export_bundle_to_bytes,
    export_bundle_to_file, export_items_sealed_to_bytes, export_items_sealed_to_file,
    export_items_to_bytes, export_items_to_file, Backup,
};
pub use format::{is_sealed_backup, is_svm_backup, TransferFormat};
pub use importers::{
    parse_import_bundle_bytes, parse_import_bundle_with_identity, parse_import_bytes,
    parse_import_file, parse_import_file_with_identity, parse_sealed_backup,
    parse_sealed_backup_bundle, ImportBundle,
};

#[cfg(test)]
mod tests {
    use svm_domain::{Category, VaultItem};

    use super::*;

    #[test]
    fn test_plaintext_json_export_keeps_every_field() {
        use svm_domain::{
            AutofillMode, CustomField, FieldKind, PasskeyCredential, VaultProfile, Website,
        };

        let passkey = |cid: &str, user_name: &str| PasskeyCredential {
            credential_id: cid.to_string(),
            rp_id: "google.com".to_string(),
            user_handle: "user-handle-b64url".to_string(),
            user_name: user_name.to_string(),
            user_display_name: "Alice Nguyen".to_string(),
            algorithm: -7,
            private_key: format!("pkcs8-{cid}"),
            sign_count: 12,
            backup_eligible: true,
            created_at: 1_766_102_400_000,
            last_used_at: 1_766_188_800_000,
        };
        let login = VaultItem {
            id: "pk-1".to_string(),
            vault_id: "work".to_string(),
            title: "Google".to_string(),
            username: "alice@gmail.com".to_string(),
            password: "real-password".to_string(),
            website_url: "https://accounts.google.com".to_string(),
            website_autofill: AutofillMode::ExactHost,
            additional_websites: vec![Website::new("https://youtube.com", AutofillMode::Never)],
            notes: "Line 1\nLine 2, with \"quotes\"".to_string(),
            totp_secret: "JBSWY3DPEHPK3PXP".to_string(),
            has_totp: true,
            custom_fields: vec![CustomField {
                id: "cf-1".to_string(),
                label: "Recovery codes".to_string(),
                value: "1111-2222\n3333-4444".to_string(),
                kind: FieldKind::Concealed,
                is_list: true,
                group: "internet".to_string(),
            }],
            card_details: svm_domain::CardDetails {
                issuing_bank: "ACB".to_string(),
                pin: "4821".to_string(),
                ..Default::default()
            },
            identity_details: svm_domain::IdentityDetails {
                email: "an@example.com".to_string(),
                ..Default::default()
            },
            server_details: svm_domain::ServerDetails {
                console_password: "panel-secret".to_string(),
                provider_name: "Hetzner".to_string(),
                ..Default::default()
            },
            wifi_hidden: true,
            wifi_details: svm_domain::WifiDetails {
                base_station_password: "station-secret".to_string(),
                ..Default::default()
            },
            bank_account_details: svm_domain::BankAccountDetails {
                account_number: "0071001".to_string(),
                ..Default::default()
            },
            crypto_wallet_details: svm_domain::CryptoWalletDetails {
                recovery_phrase: "abandon ability able".to_string(),
                ..Default::default()
            },
            passkeys: vec![passkey("cred-a", "alice"), passkey("cred-b", "alice-work")],
            created_at: 1_700_000_000_000,
            updated_at: 1_766_000_000_000,
            ..Default::default()
        };
        let trashed = VaultItem {
            id: "gone".to_string(),
            title: "Deleted".to_string(),
            trashed: true,
            ..Default::default()
        };
        let vaults = [VaultProfile {
            id: "work".to_string(),
            name: "Work".to_string(),
            icon_name: "vault_work".to_string(),
            description: String::new(),
            item_count: 1,
            is_default: false,
            created_at: 1_700_000_000_000,
            version: Default::default(),
        }];

        let bytes =
            export_bundle_to_bytes(TransferFormat::Json, &[login.clone(), trashed], &vaults, "")
                .expect("export json");
        let text = String::from_utf8(bytes.clone()).expect("utf-8");
        assert!(text.contains("\"encrypted\":false"));
        assert!(text.contains("\"schemaVersion\":4"));

        let bundle = parse_import_bundle_bytes(TransferFormat::Json, &bytes, "").expect("import");
        assert_eq!(bundle.vaults, vaults);
        // The trash stays out of a plaintext export.
        assert_eq!(bundle.items.len(), 1);
        let got = &bundle.items[0];
        assert_eq!(
            *got,
            VaultItem {
                password_strength_score: got.password_strength_score,
                ..login
            }
        );
    }

    #[test]
    fn test_backups_from_a_newer_schema_are_refused() {
        let item = r#"{"id":"a","vaultId":"personal","title":"x","category":"login"}"#;
        let newer = format!(r#"{{"schemaVersion":99,"items":[{item}]}}"#);
        let err = parse_import_bytes(TransferFormat::Json, newer.as_bytes(), "");
        assert!(err.unwrap_err().message().contains("newer version"));
        let current = format!(r#"{{"schemaVersion":2,"items":[{item}]}}"#);
        assert_eq!(
            parse_import_bytes(TransferFormat::Json, current.as_bytes(), "")
                .expect("import")
                .len(),
            1
        );
        let exported = export_items_to_bytes(TransferFormat::Json, &[], "").expect("export");
        assert!(String::from_utf8_lossy(&exported).contains("\"schemaVersion\":4"));
    }

    #[test]
    fn test_only_files_of_this_app_are_imported() {
        // Other apps' exports are left for a later redesign: refuse them clearly.
        let bitwarden =
            br#"{"encrypted":false,"items":[{"type":1,"name":"Mail","login":{"username":"a"}}]}"#;
        let csv = b"name,url,username,password\nMail,https://mail.com,a,b\n";
        for (format, bytes) in [
            (TransferFormat::Json, &bitwarden[..]),
            (TransferFormat::Json, &csv[..]),
            (TransferFormat::Svm, &bitwarden[..]),
        ] {
            let err = parse_import_bytes(format, bytes, "").unwrap_err();
            assert!(
                err.message().contains("Secure Vault Manager"),
                "{}",
                err.message()
            );
        }
        assert_eq!(TransferFormat::from_code(5), None);
        // Older exports wrote the bare item array.
        let bare = br#"[{"id":"a","vaultId":"personal","title":"x","category":"login"}]"#;
        assert_eq!(
            parse_import_bytes(TransferFormat::Json, bare, "")
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn test_encrypted_svm_backup_roundtrip() {
        let item = VaultItem {
            id: "test-2".to_string(),
            title: "Production DB".to_string(),
            category: Category::Database,
            username: "admin".to_string(),
            password: "SecretDBPassword!".to_string(),
            ..Default::default()
        };

        let encrypted =
            export_items_to_bytes(TransferFormat::Svm, &[item], "BackupKey#1").expect("export");
        let restored =
            parse_import_bytes(TransferFormat::Svm, &encrypted, "BackupKey#1").expect("import");
        assert_eq!(restored.len(), 1);
        assert_eq!(restored[0].title, "Production DB");

        // Định dạng mới: SVB3 + Argon2id, header nằm trong AAD.
        assert_eq!(&encrypted[0..4], b"SVB3");
        assert_eq!(encrypted[5], svm_crypto::KdfParams::recommended().id());
        assert!(parse_import_bytes(TransferFormat::Svm, &encrypted, "wrong").is_err());
        let mut tampered = encrypted.clone();
        tampered[7] ^= 1; // tham số KDF
        assert!(parse_import_bytes(TransferFormat::Svm, &tampered, "BackupKey#1").is_err());
    }

    #[test]
    fn test_legacy_svb2_backup_still_imports() {
        use svm_crypto::{chacha20_poly1305_encrypt, derive_kek, KDF_ITERATIONS};
        let json = br#"{"items":[{"id":"x","title":"Legacy","category":"login"}]}"#;
        let kek = derive_kek("pw", &[1; 16], KDF_ITERATIONS);
        let mut f = b"SVB2".to_vec();
        f.extend_from_slice(&KDF_ITERATIONS.to_le_bytes());
        f.extend_from_slice(&[1; 16]);
        f.extend_from_slice(&[2; 12]);
        f.extend_from_slice(&chacha20_poly1305_encrypt(
            &kek,
            &[2; 12],
            format::AAD_BACKUP,
            json,
        ));
        let items = parse_import_bytes(TransferFormat::Svm, &f, "pw").expect("legacy import");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Legacy");
    }

    #[test]
    fn test_sealed_backup_roundtrip_for_recipient_only() {
        use svm_crypto::HybridSecretKey;
        let item = VaultItem {
            id: "s-1".to_string(),
            title: "Shared Wi-Fi".to_string(),
            password: "correct horse".to_string(),
            ..Default::default()
        };
        let recipient = HybridSecretKey::generate();
        let sealed = export_items_sealed_to_bytes(&[item], &recipient.public_key()).expect("seal");
        assert!(is_sealed_backup(&sealed));
        assert!(is_svm_backup(&sealed));

        let items = parse_sealed_backup(&sealed, &recipient).expect("open");
        assert_eq!(items[0].title, "Shared Wi-Fi");
        assert_eq!(items[0].password, "correct horse");

        // Người khác, nhập bằng mật khẩu, hoặc tệp bị sửa: đều phải thất bại.
        assert!(parse_sealed_backup(&sealed, &HybridSecretKey::generate()).is_err());
        assert!(parse_import_bytes(TransferFormat::Svm, &sealed, "pw").is_err());
        let mut tampered = sealed.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 1;
        assert!(parse_sealed_backup(&tampered, &recipient).is_err());
        let mut wrong_alg = sealed.clone();
        wrong_alg[4] = 9;
        assert!(parse_sealed_backup(&wrong_alg, &recipient).is_err());
    }

    #[test]
    fn test_svm_multi_vault_bundle_roundtrip() {
        use svm_domain::VaultProfile;

        let vaults = vec![
            VaultProfile {
                id: "personal".to_string(),
                name: "Personal".to_string(),
                icon_name: "vault_personal".to_string(),
                description: String::new(),
                item_count: 1,
                is_default: true,
                created_at: 1_700_000_000_000,
                version: Default::default(),
            },
            VaultProfile {
                id: "work-uuid".to_string(),
                name: "Work".to_string(),
                icon_name: "vault_work".to_string(),
                description: String::new(),
                item_count: 1,
                is_default: false,
                created_at: 1_700_000_000_000,
                version: Default::default(),
            },
        ];
        let items = vec![
            VaultItem {
                id: "item-1".to_string(),
                vault_id: "personal".to_string(),
                title: "Personal Email".to_string(),
                ..Default::default()
            },
            VaultItem {
                id: "item-2".to_string(),
                vault_id: "work-uuid".to_string(),
                title: "Work VPN".to_string(),
                ..Default::default()
            },
        ];

        let bytes = export_bundle_to_bytes(TransferFormat::Svm, &items, &vaults, "Backup#2026")
            .expect("export bundle");
        let bundle = parse_import_bundle_bytes(TransferFormat::Svm, &bytes, "Backup#2026")
            .expect("import bundle");

        assert_eq!(bundle.vaults.len(), 2);
        assert_eq!(bundle.vaults[0].id, "personal");
        assert_eq!(bundle.vaults[1].id, "work-uuid");
        assert_eq!(bundle.vaults[1].name, "Work");
        assert_eq!(bundle.items.len(), 2);
        assert_eq!(bundle.items[0].vault_id, "personal");
        assert_eq!(bundle.items[1].vault_id, "work-uuid");
    }

    #[test]
    fn backups_carry_what_a_merge_needs() {
        use svm_domain::{EditVersion, RecordKind, Tombstone, TrashItem};
        let mut version = EditVersion::base("x");
        version.bump("device", 1_800_000_000_000);
        let items = [VaultItem {
            id: "a".into(),
            trashed: true,
            version: version.clone(),
            ..Default::default()
        }];
        let trash = [TrashItem {
            item_id: "a".into(),
            trashed_at: 5,
        }];
        let tombstones = [Tombstone {
            kind: RecordKind::Item,
            id: "gone".into(),
            version,
            deleted_at: 7,
            merged_into: String::new(),
        }];
        let backup = Backup {
            items: &items,
            trash: &trash,
            tombstones: &tombstones,
            ..Default::default()
        };
        let bytes = backup.encrypt("pw").unwrap();
        let bundle = parse_import_bundle_bytes(TransferFormat::Svm, &bytes, "pw").unwrap();
        assert_eq!(bundle.items[0].version, items[0].version);
        assert_eq!(
            (&bundle.trash[..], &bundle.tombstones[..]),
            (&trash[..], &tombstones[..])
        );
        assert!(backup.encrypt("").is_err());
    }
}
