//! # svm-transfer
//!
//! Mô-đun phân tích cú pháp tệp nhập và xuất dữ liệu tương thích với các trình quản lý
//! mật khẩu phổ biến (1Password `.1pux`, Bitwarden JSON/CSV, KeePass XML, và SVM native format).

pub mod exporters;
pub mod format;
pub mod importers;

pub use exporters::{
    export_bundle_sealed_to_bytes, export_bundle_sealed_to_file, export_bundle_to_bytes,
    export_bundle_to_file, export_items_sealed_to_bytes, export_items_sealed_to_file,
    export_items_to_bytes, export_items_to_file,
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
    fn test_csv_export_and_import_roundtrip() {
        let item = VaultItem {
            id: "test-1".to_string(),
            title: "GitHub, Inc.".to_string(),
            category: Category::Login,
            username: "octocat".to_string(),
            password: "Pass\"123".to_string(),
            website_url: "https://github.com".to_string(),
            notes: "Line 1\nLine 2".to_string(),
            totp_secret: "JBSWY3DPEHPK3PXP".to_string(),
            ..Default::default()
        };

        let bytes = export_items_to_bytes(TransferFormat::Csv, &[item], "").expect("export csv");
        let imported = parse_import_bytes(TransferFormat::Csv, &bytes, "").expect("import csv");
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].title, "GitHub, Inc.");
        assert_eq!(imported[0].username, "octocat");
        assert_eq!(imported[0].password, "Pass\"123");
        assert_eq!(imported[0].totp_secret, "JBSWY3DPEHPK3PXP");
    }

    #[test]
    fn test_csv_passkey_export_and_import_roundtrip() {
        let item = VaultItem {
            id: "pk-1".to_string(),
            title: "Google Passkey".to_string(),
            category: Category::Passkey,
            username: "alice@gmail.com".to_string(),
            password: "pkcs8-private-key-base64".to_string(),
            website_url: "https://accounts.google.com".to_string(),
            has_passkey: true,
            passkey_credential_id: "cred-id-b64url".to_string(),
            passkey_rp_id: "google.com".to_string(),
            passkey_algorithm: -7,
            passkey_user_handle: "user-handle-b64url".to_string(),
            passkey_sign_count: 12,
            ..Default::default()
        };

        let bytes = export_items_to_bytes(TransferFormat::Csv, &[item], "").expect("export csv");
        let imported = parse_import_bytes(TransferFormat::Csv, &bytes, "").expect("import csv");
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].category, Category::Passkey);
        assert!(imported[0].has_passkey);
        assert_eq!(imported[0].passkey_rp_id, "google.com");
        assert_eq!(imported[0].passkey_credential_id, "cred-id-b64url");
        assert_eq!(imported[0].passkey_user_handle, "user-handle-b64url");
        assert_eq!(imported[0].passkey_algorithm, -7);
        assert_eq!(imported[0].passkey_sign_count, 12);
        assert_eq!(imported[0].password, "pkcs8-private-key-base64");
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
    fn test_onepux_zip_and_bitwarden_and_keepass_importers() {
        use std::io::{Cursor, Write};
        use zip::write::SimpleFileOptions;
        use zip::ZipWriter;

        // 1. Real .1pux ZIP archive
        let export_data = r#"{
            "accounts": [{
                "vaults": [{
                    "items": [{
                        "categoryUuid": "001",
                        "overview": { "title": "1P Corp Login", "url": "https://corp.local" },
                        "details": {
                            "loginFields": [
                                { "designation": "username", "value": "alice@corp" },
                                { "designation": "password", "value": "CorrectHorse!99" }
                            ],
                            "notesPlain": "Corporate account",
                            "sections": [{ "fields": [{ "title": "OTP", "value": { "totp": "JBSWY3DPEHPK3PXP" } }] }]
                        }
                    }]
                }]
            }]
        }"#;
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zip_w = ZipWriter::new(&mut buf);
            zip_w
                .start_file("export.data", SimpleFileOptions::default())
                .expect("start_file");
            zip_w.write_all(export_data.as_bytes()).expect("write");
            zip_w.finish().expect("finish");
        }
        let zip_bytes = buf.into_inner();
        let parsed_1p =
            parse_import_bytes(TransferFormat::OnePux, &zip_bytes, "").expect("parse 1pux");
        assert_eq!(parsed_1p.len(), 1);
        assert_eq!(parsed_1p[0].title, "1P Corp Login");
        assert_eq!(parsed_1p[0].username, "alice@corp");
        assert_eq!(parsed_1p[0].totp_secret, "JBSWY3DPEHPK3PXP");

        // 2. Bitwarden encrypted rejection & card parsing
        assert!(
            parse_import_bytes(TransferFormat::BitwardenJson, br#"{"encrypted":true}"#, "")
                .is_err()
        );
        let bw_card = br#"{"items":[{"type":3,"name":"Corp Visa","card":{"cardholderName":"Alice","number":"4111222233334444","expMonth":"09","expYear":"2029","code":"999"}}]}"#;
        let parsed_bw =
            parse_import_bytes(TransferFormat::BitwardenJson, bw_card, "").expect("parse bw");
        assert_eq!(parsed_bw[0].category, Category::Card);
        assert_eq!(parsed_bw[0].card_expiry, "09/29");

        // 3. KeePass XML skips <History> entries and computes real strength score
        let kp_xml = br#"<KeePassFile><Root><Group><Entry>
            <String><Key>Title</Key><Value>Active Entry</Value></String>
            <String><Key>UserName</Key><Value>bob</Value></String>
            <String><Key>Password</Key><Value>123</Value></String>
            <History><Entry><String><Key>Title</Key><Value>Old Revision</Value></String></Entry></History>
        </Entry></Group></Root></KeePassFile>"#;
        let parsed_kp =
            parse_import_bytes(TransferFormat::KeePassXml, kp_xml, "").expect("parse kp");
        assert_eq!(parsed_kp.len(), 1);
        assert_eq!(parsed_kp[0].title, "Active Entry");
        assert!(parsed_kp[0].password_strength_score < 60);
    }

    #[test]
    fn test_onepux_keeps_dates_and_structured_fields() {
        use svm_domain::FieldKind;
        let export_data = r#"{
            "accounts": [{ "vaults": [{ "items": [{
                "categoryUuid": "004",
                "overview": { "title": "Passport" },
                "details": { "sections": [{ "fields": [
                    { "title": "Issued", "value": { "date": 1765843200 } },
                    { "title": "Expires", "value": { "monthYear": 203104 } },
                    { "title": "Contact", "value": { "email": { "email_address": "a@b.c", "provider": null } } },
                    { "title": "Home", "value": { "address": { "street": "1 Main St", "city": "Hanoi", "country": "vn" } } },
                    { "title": "Card", "value": { "creditCardNumber": "4111111111111111" } },
                    { "title": "Bad month", "value": { "monthYear": 203113 } }
                ] }] }
            }] }] }]
        }"#;
        let items = parse_import_bytes(TransferFormat::OnePux, export_data.as_bytes(), "")
            .expect("parse 1pux json");
        let fields: Vec<(&str, &str, FieldKind)> = items[0]
            .custom_fields
            .iter()
            .map(|f| (f.label.as_str(), f.value.as_str(), f.kind))
            .collect();
        assert_eq!(
            fields,
            vec![
                ("Issued", "2025-12-16", FieldKind::Date),
                ("Expires", "04/2031", FieldKind::Text),
                ("Contact", "a@b.c", FieldKind::Text),
                ("Home", "1 Main St, Hanoi, vn", FieldKind::Text),
                ("Card", "4111111111111111", FieldKind::Concealed),
            ]
        );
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
            },
            VaultProfile {
                id: "work-uuid".to_string(),
                name: "Work".to_string(),
                icon_name: "vault_work".to_string(),
                description: String::new(),
                item_count: 1,
                is_default: false,
                created_at: 1_700_000_000_000,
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
}
