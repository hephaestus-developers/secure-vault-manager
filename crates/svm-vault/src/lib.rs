//! # svm-vault
//!
//! Mô-đun nghiệp vụ quản lý vòng đời kho dữ liệu, phiên mở khóa trong RAM,
//! cơ chế tự động khóa (Auto-Lock), lịch sử sửa đổi (Revisions), tệp đính kèm
//! và các thao tác thêm, sửa, xóa mục lưu trữ.

pub mod attachment;
pub mod defaults;
pub mod items;
pub mod service;

pub use attachment::AttachmentMeta;
pub use service::{zeroize_vault_item, VaultService};

#[cfg(test)]
mod tests {
    use std::fs;
    use svm_crypto::generate_uuid_v4;
    use svm_domain::VaultItem;
    use svm_storage::VaultStorage;

    use super::*;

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

        assert_eq!(fs::read(storage.vault_file_path()).unwrap()[4], 3);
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

        // Mở bằng khóa khôi phục: chỉ khe Recovery được nâng, tệp đã chuyển sang v3.
        let mut svc = VaultService::with_storage(storage.clone());
        svc.unlock_with_credentials("__recovery__", rec).unwrap();
        assert_eq!(storage.vault_format_version(), Some(3));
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
}
