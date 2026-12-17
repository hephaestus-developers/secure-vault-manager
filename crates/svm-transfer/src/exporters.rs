//! Bộ kết xuất dữ liệu kho (`VaultItem`) ra các định dạng tệp sao lưu mã hóa SVM, JSON và CSV.

use svm_crypto::{
    chacha20_poly1305_encrypt, derive_key, hybrid_seal, random_bytes, zeroize_slice,
    HybridPublicKey, KdfParams, AEAD_ID_CHACHA20_POLY1305, HYBRID_KEM_ID_X25519_MLKEM768,
};
use svm_domain::{DomainError, JsonValue, VaultItem, VaultProfile};

use crate::format::{
    TransferFormat, AAD_BACKUP_V3, AAD_SEALED, BACKUP_MAGIC_V3, BACKUP_V3_HEADER_LEN,
    SEALED_HEADER_LEN, SEALED_MAGIC,
};

fn items_and_vaults_to_json_bytes(items: &[VaultItem], vaults: &[VaultProfile]) -> Vec<u8> {
    let mut arr = JsonValue::new_array();
    for it in items {
        arr.push(it.to_json());
    }
    let mut root = JsonValue::new_object();
    if !vaults.is_empty() {
        let mut vault_arr = JsonValue::new_array();
        for v in vaults {
            vault_arr.push(v.to_json());
        }
        root.insert("vaults", vault_arr);
    }
    root.insert("items", arr);
    root.to_json_string().into_bytes()
}

/// Xuất `VaultItem` thành bản sao lưu niêm phong cho người nhận (KEM lai X25519 + ML-KEM-768).
/// Chỉ người giữ khóa bí mật tương ứng mới giải mã được; không cần mật khẩu chung.
pub fn export_items_sealed_to_bytes(
    items: &[VaultItem],
    recipient: &HybridPublicKey,
) -> Result<Vec<u8>, DomainError> {
    export_bundle_sealed_to_bytes(items, &[], recipient)
}

/// Xuất `VaultItem` cùng danh sách `VaultProfile` thành bản sao lưu niêm phong cho người nhận.
pub fn export_bundle_sealed_to_bytes(
    items: &[VaultItem],
    vaults: &[VaultProfile],
    recipient: &HybridPublicKey,
) -> Result<Vec<u8>, DomainError> {
    let mut header = Vec::with_capacity(SEALED_HEADER_LEN);
    header.extend_from_slice(SEALED_MAGIC);
    header.push(HYBRID_KEM_ID_X25519_MLKEM768);
    header.push(AEAD_ID_CHACHA20_POLY1305);
    header.extend_from_slice(&recipient.fingerprint());

    let mut aad = AAD_SEALED.to_vec();
    aad.extend_from_slice(&header);
    let mut json_bytes = items_and_vaults_to_json_bytes(items, vaults);
    let sealed = hybrid_seal(recipient, &aad, &json_bytes);
    zeroize_slice(&mut json_bytes);

    let mut out = header;
    out.extend_from_slice(&sealed?);
    Ok(out)
}

/// Xuất `VaultItem` thành tệp sao lưu niêm phong cho người nhận.
pub fn export_items_sealed_to_file(
    items: &[VaultItem],
    recipient: &HybridPublicKey,
    dst_path: &str,
) -> Result<(), DomainError> {
    export_bundle_sealed_to_file(items, &[], recipient, dst_path)
}

/// Xuất `VaultItem` cùng danh sách `VaultProfile` thành tệp sao lưu niêm phong cho người nhận.
pub fn export_bundle_sealed_to_file(
    items: &[VaultItem],
    vaults: &[VaultProfile],
    recipient: &HybridPublicKey,
    dst_path: &str,
) -> Result<(), DomainError> {
    let bytes = export_bundle_sealed_to_bytes(items, vaults, recipient)?;
    svm_storage::atomic_write_file(std::path::Path::new(dst_path), &bytes)
}

/// Xuất danh sách `VaultItem` ra tệp trên đĩa theo định dạng `TransferFormat`.
pub fn export_items_to_file(
    format: TransferFormat,
    items: &[VaultItem],
    dst_path: &str,
    password: &str,
) -> Result<(), DomainError> {
    export_bundle_to_file(format, items, &[], dst_path, password)
}

/// Xuất danh sách `VaultItem` cùng metadata `VaultProfile` ra tệp trên đĩa.
pub fn export_bundle_to_file(
    format: TransferFormat,
    items: &[VaultItem],
    vaults: &[VaultProfile],
    dst_path: &str,
    password: &str,
) -> Result<(), DomainError> {
    let bytes = export_bundle_to_bytes(format, items, vaults, password)?;
    svm_storage::atomic_write_file(std::path::Path::new(dst_path), &bytes)
}

/// Xuất danh sách `VaultItem` thành mảng byte theo định dạng `TransferFormat`.
pub fn export_items_to_bytes(
    format: TransferFormat,
    items: &[VaultItem],
    password: &str,
) -> Result<Vec<u8>, DomainError> {
    export_bundle_to_bytes(format, items, &[], password)
}

/// Xuất danh sách `VaultItem` cùng metadata `VaultProfile` thành mảng byte.
pub fn export_bundle_to_bytes(
    format: TransferFormat,
    items: &[VaultItem],
    vaults: &[VaultProfile],
    password: &str,
) -> Result<Vec<u8>, DomainError> {
    match format {
        TransferFormat::Svm => {
            if password.is_empty() {
                return Err(DomainError::InvalidArg(
                    "Password is required for encrypted backup export".to_string(),
                ));
            }
            let kdf = KdfParams::recommended();
            let mut salt = [0u8; 16];
            let mut nonce = [0u8; 12];
            random_bytes(&mut salt);
            random_bytes(&mut nonce);

            let mut out = Vec::with_capacity(BACKUP_V3_HEADER_LEN);
            out.extend_from_slice(BACKUP_MAGIC_V3);
            out.push(AEAD_ID_CHACHA20_POLY1305);
            out.extend_from_slice(&kdf.to_bytes());
            let mut aad = AAD_BACKUP_V3.to_vec();
            aad.extend_from_slice(&out);
            out.extend_from_slice(&salt);
            out.extend_from_slice(&nonce);

            let mut kek = derive_key(password, &salt, &kdf)?;
            let mut json_bytes = items_and_vaults_to_json_bytes(items, vaults);
            let ct = chacha20_poly1305_encrypt(&kek, &nonce, &aad, &json_bytes);
            zeroize_slice(&mut kek);
            zeroize_slice(&mut json_bytes);
            out.extend_from_slice(&ct);
            Ok(out)
        }
        TransferFormat::Csv => {
            let mut csv = String::from(
                "title,category,username,password,url,totp,notes,passkey_rp_id,passkey_credential_id,passkey_user_handle,passkey_algorithm,passkey_sign_count\n",
            );
            for it in items {
                if it.trashed {
                    continue;
                }
                let is_passkey = it.has_passkey
                    || it.category == svm_domain::Category::Passkey
                    || !it.passkey_credential_id.is_empty()
                    || !it.passkey_rp_id.is_empty();
                let algo = if is_passkey {
                    it.passkey_algorithm.to_string()
                } else {
                    String::new()
                };
                let sign_count = if is_passkey {
                    it.passkey_sign_count.to_string()
                } else {
                    String::new()
                };
                csv.push_str(&escape_csv_cell(&it.title));
                csv.push(',');
                csv.push_str(&escape_csv_cell(it.category.as_str()));
                csv.push(',');
                csv.push_str(&escape_csv_cell(&it.username));
                csv.push(',');
                csv.push_str(&escape_csv_cell(&it.password));
                csv.push(',');
                csv.push_str(&escape_csv_cell(&it.website_url));
                csv.push(',');
                csv.push_str(&escape_csv_cell(&it.totp_secret));
                csv.push(',');
                csv.push_str(&escape_csv_cell(&it.notes));
                csv.push(',');
                csv.push_str(&escape_csv_cell(&it.passkey_rp_id));
                csv.push(',');
                csv.push_str(&escape_csv_cell(&it.passkey_credential_id));
                csv.push(',');
                csv.push_str(&escape_csv_cell(&it.passkey_user_handle));
                csv.push(',');
                csv.push_str(&escape_csv_cell(&algo));
                csv.push(',');
                csv.push_str(&escape_csv_cell(&sign_count));
                csv.push('\n');
            }
            Ok(csv.into_bytes())
        }
        _ => {
            let mut arr = JsonValue::new_array();
            for it in items {
                if it.trashed {
                    continue;
                }
                arr.push(it.to_json());
            }
            let mut root = JsonValue::new_object();
            root.insert("encrypted", JsonValue::Bool(false));
            root.insert("items", arr);
            Ok(root.to_json_string().into_bytes())
        }
    }
}

fn escape_csv_cell(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}
