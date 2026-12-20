//! # svm-storage
//!
//! Mô-đun quản lý lưu trữ tệp nhị phân mã hóa `vault.svm`, tệp companion sinh trắc học
//! `biometric.env`, ghi nguyên tử `.tmp -> rename`, cấu hình `settings.json` và tệp đính kèm.

pub mod atomic;
pub mod header;
pub mod vault_file;
pub mod vault_lock;

pub use atomic::{atomic_write_file, atomic_write_private_file, resolve_default_data_dir};
pub use header::VaultHeader;
pub use vault_file::VaultStorage;
pub use vault_lock::VaultLock;

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use svm_crypto::random_bytes;
    use svm_domain::JsonValue;

    use super::*;

    #[test]
    fn test_storage_encrypt_unlock_and_recovery() {
        let dir = format!("/tmp/svm_test_storage_{}", svm_crypto::generate_uuid_v4());
        let storage = VaultStorage::new(&dir);

        let mut dek = [0u8; 32];
        random_bytes(&mut dek);
        let rec_key = "SVM-ABCD-EFGH-JKLM-NPQR";
        let mut header = VaultStorage::create_header(&dek, "MasterPass123!", rec_key);

        let payload = "{\"vaults\":[],\"items\":[]}";
        storage
            .save_vault_payload(&header, &dek, payload)
            .expect("save payload");

        // Wrong password must fail
        assert!(storage.unlock_with_password("WrongPass").is_err());

        // Correct password must succeed
        let (_, unlocked_dek, unlocked_json) = storage
            .unlock_with_password("MasterPass123!")
            .expect("unlock with master");
        assert_eq!(unlocked_dek, dek);
        assert_eq!(unlocked_json, payload);

        // Recovery key must succeed
        let (_, rec_dek, rec_json) = storage
            .unlock_with_recovery("svm-abcd-efgh-jklm-npqr")
            .expect("unlock with recovery");
        assert_eq!(rec_dek, dek);
        assert_eq!(rec_json, payload);

        // Change master password
        VaultStorage::rewrap_master_password(&mut header, &dek, "NewMasterPass999!");
        storage
            .save_vault_payload(&header, &dek, payload)
            .expect("save rewrapped");
        assert!(storage.unlock_with_password("MasterPass123!").is_err());
        assert!(storage.unlock_with_password("NewMasterPass999!").is_ok());

        // Rotate recovery key
        let new_rec_key = "ABCD-EFGH-JKLM-NPQR-STUV-WXYZ";
        VaultStorage::rewrap_recovery_key(&mut header, &dek, new_rec_key);
        storage
            .save_vault_payload(&header, &dek, payload)
            .expect("save rewrapped recovery key");
        assert!(storage
            .unlock_with_recovery("SECURE-VAULT-RECOVERY-KEY-1")
            .is_err());
        assert!(storage.unlock_with_recovery(new_rec_key).is_ok());

        // Streaming 64KB chunked attachment roundtrip (~150KB > 2 chunks)
        let src_att = PathBuf::from(&dir).join("big_secret.bin");
        let dst_att = PathBuf::from(&dir).join("big_secret_restored.bin");
        let original_data: Vec<u8> = (0..150_000).map(|i| (i % 251) as u8).collect();
        fs::write(&src_att, &original_data).expect("write src");

        let written = storage
            .store_attachment_file(&dek, "att-chunked-1", &src_att)
            .expect("store chunked");
        assert_eq!(written, original_data.len() as u64);

        storage
            .export_attachment_file(&dek, "att-chunked-1", &dst_att)
            .expect("export chunked");
        assert_eq!(fs::read(&dst_att).expect("read restored"), original_data);

        // Truncated attachment must fail AEAD/stream verification
        let bin_path = PathBuf::from(&dir).join("attachments/att-chunked-1.bin");
        let mut enc_bytes = fs::read(&bin_path).expect("read enc");
        enc_bytes.truncate(enc_bytes.len() - 4);
        fs::write(&bin_path, &enc_bytes).expect("truncate");
        assert!(storage.load_attachment(&dek, "att-chunked-1").is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v3_header_is_authenticated_and_algorithms_recorded() {
        let dir = std::env::temp_dir().join(format!("svm_v3_{}", svm_crypto::generate_uuid_v4()));
        let storage = VaultStorage::new(dir.to_string_lossy().to_string());
        let dek = [4u8; 32];
        let header = VaultStorage::create_header(&dek, "pw", "ABCD-EFGH-JKLM-NPQR");
        storage.save_vault_payload(&header, &dek, "{}").unwrap();

        let bytes = fs::read(storage.vault_file_path()).unwrap();
        assert_eq!(&bytes[0..4], b"SVM1");
        assert_eq!(bytes[4], header::VAULT_VERSION);
        assert_eq!(bytes[5], svm_crypto::AEAD_ID_CHACHA20_POLY1305);
        assert_eq!(bytes[6], svm_crypto::KdfParams::recommended().id());
        assert_eq!(storage.vault_format_version(), Some(header::VAULT_VERSION));

        let (h, _, json) = storage.unlock_with_password("pw").unwrap();
        assert_eq!(json, "{}");
        assert_eq!(h.master_kdf, svm_crypto::KdfParams::recommended());

        // Sửa nonce của khe Recovery: khe Master vẫn mở được DEK nhưng Payload phải bị từ chối.
        let mut tampered = bytes.clone();
        let recovery_nonce_at = 6 + header::KEY_SLOT_LEN + svm_crypto::KDF_PARAMS_LEN + 16;
        tampered[recovery_nonce_at] ^= 1;
        fs::write(storage.vault_file_path(), &tampered).unwrap();
        assert!(storage.unlock_with_password("pw").is_err());

        // ID thuật toán lạ phải bị từ chối rõ ràng.
        let mut unknown = bytes.clone();
        unknown[5] = 42;
        fs::write(storage.vault_file_path(), &unknown).unwrap();
        assert!(matches!(
            storage.unlock_with_password("pw"),
            Err(svm_domain::DomainError::Parse(_))
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_first_launch_language_is_vietnamese_and_saved_choice_wins() {
        let dir = std::env::temp_dir().join(format!(
            "svm_test_language_{}",
            svm_crypto::generate_uuid_v4()
        ));
        let storage = VaultStorage::new(dir.to_string_lossy().into_owned());
        // No settings file yet: the default applies.
        let fresh = JsonValue::parse(&storage.load_settings()).expect("settings json");
        assert_eq!(fresh.get_str_or("language", ""), "vi");

        // A saved choice is kept on the next load.
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(storage.settings_file_path(), r#"{"language":"en"}"#).expect("write");
        let saved = JsonValue::parse(&storage.load_settings()).expect("settings json");
        assert_eq!(saved.get_str_or("language", ""), "en");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn older_files_open_and_are_backed_up_once_before_the_upgrade() {
        for version in [header::VAULT_VERSION_V3, header::VAULT_VERSION_V4] {
            check_upgrade_from(version);
        }
    }

    fn check_upgrade_from(version: u8) {
        let dir = std::env::temp_dir().join(format!("svm_v4_{}", svm_crypto::generate_uuid_v4()));
        let storage = VaultStorage::new(dir.to_string_lossy().to_string());
        let dek = [7u8; 32];
        let header = VaultStorage::create_header(&dek, "pw", "ABCD-EFGH-JKLM-NPQR");

        // A file written by an earlier version: same layout, older version byte.
        let nonce = [1u8; 12];
        let payload = svm_crypto::chacha20_poly1305_encrypt(
            &dek,
            &nonce,
            &header.payload_aad_as(version),
            b"{\"items\":[]}",
        );
        let mut old = header.to_bytes_as(version);
        old.extend_from_slice(&nonce);
        old.extend_from_slice(&payload);
        fs::create_dir_all(&dir).unwrap();
        fs::write(storage.vault_file_path(), &old).unwrap();

        let (h, _, json) = storage.unlock_with_password("pw").unwrap();
        assert_eq!(json, "{\"items\":[]}");
        assert_eq!(storage.vault_format_version(), Some(version));

        storage.save_vault_payload(&h, &dek, "{}").unwrap();
        let backup = storage.upgrade_backup_path(version);
        assert_eq!(fs::read(&backup).unwrap(), old);
        assert_eq!(storage.vault_format_version(), Some(header::VAULT_VERSION));
        assert_eq!(storage.unlock_with_password("pw").unwrap().2, "{}");

        // Later writes leave the backup alone.
        storage.save_vault_payload(&h, &dek, "{\"a\":1}").unwrap();
        assert_eq!(fs::read(&backup).unwrap(), old);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn files_from_a_newer_version_are_refused_and_left_alone() {
        let dir = std::env::temp_dir().join(format!("svm_new_{}", svm_crypto::generate_uuid_v4()));
        let storage = VaultStorage::new(dir.to_string_lossy().to_string());
        let header = VaultStorage::create_header(&[7u8; 32], "pw", "ABCD-EFGH-JKLM-NPQR");
        storage
            .save_vault_payload(&header, &[7u8; 32], "{}")
            .unwrap();
        let mut newer = fs::read(storage.vault_file_path()).unwrap();
        newer[4] = header::VAULT_VERSION + 1;
        fs::write(storage.vault_file_path(), &newer).unwrap();

        for err in [
            storage.unlock_with_password("pw").unwrap_err(),
            storage
                .unlock_with_recovery("ABCD-EFGH-JKLM-NPQR")
                .unwrap_err(),
        ] {
            assert_eq!(err.message(), svm_domain::VAULT_TOO_NEW);
        }
        assert_eq!(fs::read(storage.vault_file_path()).unwrap(), newer);
        let _ = fs::remove_dir_all(&dir);
    }
}
