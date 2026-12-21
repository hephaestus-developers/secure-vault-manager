//! Đọc các tệp xuất của Secure Vault Manager: bản sao lưu mã hóa (`.svm`, kể cả bản
//! niêm phong cho người nhận) và JSON không mã hóa.

use std::fs;

use svm_crypto::{
    chacha20_poly1305_decrypt, derive_kek, derive_key, evaluate_password_strength,
    format_fingerprint, generate_uuid_v4, hybrid_open, is_valid_kdf_iterations, zeroize_slice,
    HybridSecretKey, KdfParams, AEAD_ID_CHACHA20_POLY1305, HYBRID_KEM_ID_X25519_MLKEM768,
    KDF_PARAMS_LEN, LEGACY_KDF_ITERATIONS,
};
use svm_domain::{DomainError, JsonValue, Tombstone, TrashItem, VaultItem, VaultProfile};

/// Kết quả phân tích tệp nhập gồm danh sách vault (nếu có) và danh sách mục.
#[derive(Debug, Clone, Default)]
pub struct ImportBundle {
    pub vaults: Vec<VaultProfile>,
    pub items: Vec<VaultItem>,
    pub trash: Vec<TrashItem>,
    pub tombstones: Vec<Tombstone>,
}

use crate::format::{
    is_sealed_backup, TransferFormat, AAD_BACKUP, AAD_BACKUP_V3, AAD_SEALED, BACKUP_MAGIC,
    BACKUP_MAGIC_V2, BACKUP_MAGIC_V3, BACKUP_V3_HEADER_LEN, SEALED_HEADER_LEN,
};

/// Giải mã bản sao lưu niêm phong (`SVH1`) bằng khóa định danh hậu lượng tử của kho nhận.
pub fn parse_sealed_backup(
    raw_bytes: &[u8],
    identity: &HybridSecretKey,
) -> Result<Vec<VaultItem>, DomainError> {
    parse_sealed_backup_bundle(raw_bytes, identity).map(|b| b.items)
}

/// Giải mã bản sao lưu niêm phong (`SVH1`), giữ nguyên cả metadata `vaults` nếu có.
pub fn parse_sealed_backup_bundle(
    raw_bytes: &[u8],
    identity: &HybridSecretKey,
) -> Result<ImportBundle, DomainError> {
    if !is_sealed_backup(raw_bytes) || raw_bytes.len() < SEALED_HEADER_LEN {
        return Err(DomainError::Parse("Not a sealed SVM backup".to_string()));
    }
    if raw_bytes[4] != HYBRID_KEM_ID_X25519_MLKEM768 || raw_bytes[5] != AEAD_ID_CHACHA20_POLY1305 {
        return Err(DomainError::Parse(format!(
            "Unsupported sealed backup algorithms (kem {}, cipher {})",
            raw_bytes[4], raw_bytes[5]
        )));
    }
    let header = &raw_bytes[..SEALED_HEADER_LEN];
    let own = identity.public_key();
    if header[6..] != own.fingerprint() {
        return Err(DomainError::Crypto(format!(
            "This backup was encrypted for another vault's key ({}), not this vault ({})",
            format_fingerprint(&header[6..]),
            own.fingerprint_hex()
        )));
    }
    let mut aad = AAD_SEALED.to_vec();
    aad.extend_from_slice(header);
    let mut plain = hybrid_open(identity, &aad, &raw_bytes[SEALED_HEADER_LEN..])?;
    let text = String::from_utf8(plain.clone()).map_err(|e| DomainError::Parse(e.to_string()));
    zeroize_slice(&mut plain);
    parse_json_bundle(&text?)
}

/// Như [`parse_import_file`], nhưng mở được cả bản sao lưu niêm phong nếu có khóa định danh.
pub fn parse_import_file_with_identity(
    format: TransferFormat,
    src_path: &str,
    password: &str,
    identity: Option<&HybridSecretKey>,
) -> Result<Vec<VaultItem>, DomainError> {
    parse_import_bundle_with_identity(format, src_path, password, identity).map(|b| b.items)
}

/// Phân tích tệp nhập, trả về cả danh sách `VaultProfile` (nếu có) và `VaultItem`.
pub fn parse_import_bundle_with_identity(
    format: TransferFormat,
    src_path: &str,
    password: &str,
    identity: Option<&HybridSecretKey>,
) -> Result<ImportBundle, DomainError> {
    let raw_bytes = fs::read(src_path).map_err(|e| DomainError::Io(e.to_string()))?;
    match identity {
        Some(sk) if is_sealed_backup(&raw_bytes) => parse_sealed_backup_bundle(&raw_bytes, sk),
        _ => parse_import_bundle_bytes(format, &raw_bytes, password),
    }
}

fn parse_backup_v3(raw_bytes: &[u8], password: &str) -> Result<ImportBundle, DomainError> {
    if raw_bytes.len() < BACKUP_V3_HEADER_LEN + 16 {
        return Err(DomainError::Parse("Corrupted SVM backup".to_string()));
    }
    if raw_bytes[4] != AEAD_ID_CHACHA20_POLY1305 {
        return Err(DomainError::Parse(format!(
            "Unsupported backup cipher id {}",
            raw_bytes[4]
        )));
    }
    let kdf_end = 5 + KDF_PARAMS_LEN;
    let kdf = KdfParams::from_bytes(&raw_bytes[5..kdf_end])?;
    if password.is_empty() {
        return Err(DomainError::InvalidArg(
            "Password is required to decrypt SVM backup".to_string(),
        ));
    }
    let mut salt = [0u8; 16];
    salt.copy_from_slice(&raw_bytes[kdf_end..kdf_end + 16]);
    let mut nonce = [0u8; 12];
    nonce.copy_from_slice(&raw_bytes[kdf_end + 16..BACKUP_V3_HEADER_LEN]);
    let mut aad = AAD_BACKUP_V3.to_vec();
    aad.extend_from_slice(&raw_bytes[..kdf_end]);

    let mut kek = derive_key(password, &salt, &kdf)?;
    let res = chacha20_poly1305_decrypt(&kek, &nonce, &aad, &raw_bytes[BACKUP_V3_HEADER_LEN..]);
    zeroize_slice(&mut kek);
    let mut plain = res?;
    let text = String::from_utf8(plain.clone()).map_err(|e| DomainError::Parse(e.to_string()));
    zeroize_slice(&mut plain);
    parse_json_bundle(&text?)
}

/// Phân tích tệp nguồn và trích xuất danh sách `VaultItem` để xem trước hoặc nhập vào kho.
pub fn parse_import_file(
    format: TransferFormat,
    src_path: &str,
    password: &str,
) -> Result<Vec<VaultItem>, DomainError> {
    let raw_bytes = fs::read(src_path).map_err(|e| DomainError::Io(e.to_string()))?;
    parse_import_bytes(format, &raw_bytes, password)
}

/// Phân tích mảng byte dữ liệu nguồn theo định dạng `TransferFormat`.
pub fn parse_import_bytes(
    format: TransferFormat,
    raw_bytes: &[u8],
    password: &str,
) -> Result<Vec<VaultItem>, DomainError> {
    parse_import_bundle_bytes(format, raw_bytes, password).map(|b| b.items)
}

/// Phân tích mảng byte dữ liệu nguồn, trả về cả `vaults` (nếu có) và `items`.
pub fn parse_import_bundle_bytes(
    format: TransferFormat,
    raw_bytes: &[u8],
    password: &str,
) -> Result<ImportBundle, DomainError> {
    if raw_bytes.is_empty() {
        return Ok(ImportBundle::default());
    }

    if is_sealed_backup(raw_bytes) {
        return Err(DomainError::InvalidArg(
            "This backup is encrypted for a recipient's post-quantum key; import it into the recipient's unlocked vault".to_string(),
        ));
    }
    if raw_bytes.len() >= 4 && &raw_bytes[0..4] == BACKUP_MAGIC_V3 {
        return parse_backup_v3(raw_bytes, password);
    }

    // Nếu tệp bắt đầu bằng magic SVMB / SVB2 (Encrypted Backup)
    let is_v2 = raw_bytes.len() > 36 && &raw_bytes[0..4] == BACKUP_MAGIC_V2;
    if is_v2 || (raw_bytes.len() > 32 && &raw_bytes[0..4] == BACKUP_MAGIC) {
        let (iterations, body) = if is_v2 {
            let iters =
                u32::from_le_bytes([raw_bytes[4], raw_bytes[5], raw_bytes[6], raw_bytes[7]]);
            (iters, &raw_bytes[8..])
        } else {
            (LEGACY_KDF_ITERATIONS, &raw_bytes[4..])
        };
        if !is_valid_kdf_iterations(iterations) {
            return Err(DomainError::Parse(
                "Invalid KDF parameters in backup".to_string(),
            ));
        }
        let mut salt = [0u8; 16];
        salt.copy_from_slice(&body[0..16]);
        let mut nonce = [0u8; 12];
        nonce.copy_from_slice(&body[16..28]);
        if password.is_empty() {
            return Err(DomainError::InvalidArg(
                "Password is required to decrypt SVM backup".to_string(),
            ));
        }
        let kek = derive_kek(password, &salt, iterations);
        let plain = chacha20_poly1305_decrypt(&kek, &nonce, AAD_BACKUP, &body[28..])?;
        let text = String::from_utf8(plain).map_err(|e| DomainError::Parse(e.to_string()))?;
        return parse_json_bundle(&text);
    }

    match format {
        // An encrypted backup is recognised above by its magic bytes.
        TransferFormat::Svm => Err(DomainError::InvalidArg(
            "This is not a Secure Vault Manager encrypted backup (.svm)".to_string(),
        )),
        TransferFormat::Json => {
            let text = String::from_utf8_lossy(raw_bytes);
            parse_json_bundle(text.trim())
        }
    }
}

/// Reads a plaintext export of Secure Vault Manager: `{ schemaVersion, vaults, items }`,
/// or the bare `items` array of older exports. Files of other apps are refused.
fn parse_json_bundle(json_str: &str) -> Result<ImportBundle, DomainError> {
    let not_ours =
        || DomainError::InvalidArg("This is not a Secure Vault Manager JSON export".to_string());
    let val = JsonValue::parse(json_str).map_err(|_| not_ours())?;
    if val.get_i64_or("schemaVersion", 0) > crate::format::BACKUP_SCHEMA_VERSION {
        return Err(DomainError::InvalidArg(
            "This backup was made by a newer version of Secure Vault Manager. Update the app to import it."
                .to_string(),
        ));
    }
    let entries = val
        .as_array()
        .or_else(|| val.get("items").and_then(|v| v.as_array()))
        .ok_or_else(not_ours)?;
    let mut items = Vec::with_capacity(entries.len());
    for entry in entries {
        // Every record of ours has an id and a category; anything else is another app's.
        if entry.get("category").is_none() {
            return Err(not_ours());
        }
        let mut item = VaultItem::from_json(entry).ok_or_else(not_ours)?;
        if item.id.is_empty() {
            item.id = generate_uuid_v4();
        }
        item.password_strength_score = score_for_password(&item.password);
        items.push(item);
    }
    let list = |key: &str| val.get(key).and_then(|v| v.as_array()).unwrap_or_default();
    Ok(ImportBundle {
        vaults: list("vaults")
            .iter()
            .filter_map(VaultProfile::from_json)
            .collect(),
        items,
        trash: list("trash")
            .iter()
            .filter_map(TrashItem::from_json)
            .collect(),
        tombstones: list("tombstones")
            .iter()
            .filter_map(Tombstone::from_json)
            .collect(),
    })
}

fn score_for_password(password: &str) -> i32 {
    if password.is_empty() {
        0
    } else {
        evaluate_password_strength(password).percent
    }
}
