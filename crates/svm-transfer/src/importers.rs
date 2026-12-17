//! Bộ phân tích cú pháp nhập dữ liệu từ các định dạng SVM Encrypted Backup, Bitwarden JSON, 1Password .1pux (ZIP/JSON), KeePass XML và CSV.

use std::fs;
use std::io::{Cursor, Read};
use std::time::{SystemTime, UNIX_EPOCH};

use svm_crypto::{
    chacha20_poly1305_decrypt, derive_kek, derive_key, evaluate_password_strength,
    format_fingerprint, generate_uuid_v4, hybrid_open, is_valid_kdf_iterations, zeroize_slice,
    HybridSecretKey, KdfParams, AEAD_ID_CHACHA20_POLY1305, HYBRID_KEM_ID_X25519_MLKEM768,
    KDF_PARAMS_LEN, LEGACY_KDF_ITERATIONS,
};
use svm_domain::{
    Category, CustomField, DomainError, FieldKind, JsonValue, VaultItem, VaultProfile,
};

/// Kết quả phân tích tệp nhập gồm danh sách vault (nếu có) và danh sách mục.
#[derive(Debug, Clone, Default)]
pub struct ImportBundle {
    pub vaults: Vec<VaultProfile>,
    pub items: Vec<VaultItem>,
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

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(1_700_000_000_000)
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

    // Nếu tệp là .1pux chuẩn (ZIP archive chứa export.data)
    if raw_bytes.len() >= 4 && raw_bytes[0..4] == [0x50, 0x4B, 0x03, 0x04] {
        return parse_onepux_zip(raw_bytes).map(|items| ImportBundle {
            vaults: Vec::new(),
            items,
        });
    }

    let text = String::from_utf8_lossy(raw_bytes);
    let trimmed = text.trim();

    match format {
        TransferFormat::OnePux => {
            if trimmed.starts_with('{') || trimmed.starts_with('[') {
                parse_onepux_or_json(trimmed).map(|items| ImportBundle {
                    vaults: Vec::new(),
                    items,
                })
            } else {
                Err(DomainError::InvalidArg(
                    "Invalid .1pux file: expected ZIP archive or JSON".to_string(),
                ))
            }
        }
        TransferFormat::BitwardenJson | TransferFormat::Svm => {
            if trimmed.starts_with('{') || trimmed.starts_with('[') {
                parse_json_bundle(trimmed)
            } else if trimmed.starts_with('<') {
                Ok(ImportBundle {
                    vaults: Vec::new(),
                    items: parse_keepass_xml(trimmed),
                })
            } else {
                Ok(ImportBundle {
                    vaults: Vec::new(),
                    items: parse_csv_items(trimmed),
                })
            }
        }
        TransferFormat::KeePassXml => {
            if trimmed.starts_with('<') {
                Ok(ImportBundle {
                    vaults: Vec::new(),
                    items: parse_keepass_xml(trimmed),
                })
            } else if trimmed.starts_with('{') {
                parse_json_bundle(trimmed)
            } else {
                Ok(ImportBundle {
                    vaults: Vec::new(),
                    items: parse_csv_items(trimmed),
                })
            }
        }
        TransferFormat::Csv => {
            if trimmed.starts_with('{') || trimmed.starts_with('[') {
                parse_json_bundle(trimmed)
            } else {
                Ok(ImportBundle {
                    vaults: Vec::new(),
                    items: parse_csv_items(trimmed),
                })
            }
        }
    }
}

fn parse_json_bundle(json_str: &str) -> Result<ImportBundle, DomainError> {
    let items = parse_json_items(json_str)?;
    let mut vaults = Vec::new();
    if let Ok(val) = JsonValue::parse(json_str) {
        if let Some(arr) = val.get("vaults").and_then(|v| v.as_array()) {
            for entry in arr {
                if let Some(vp) = VaultProfile::from_json(entry) {
                    vaults.push(vp);
                }
            }
        }
    }
    Ok(ImportBundle { vaults, items })
}

fn score_for_password(password: &str) -> i32 {
    if password.is_empty() {
        0
    } else {
        evaluate_password_strength(password).percent
    }
}

fn parse_onepux_zip(raw_bytes: &[u8]) -> Result<Vec<VaultItem>, DomainError> {
    let reader = Cursor::new(raw_bytes);
    let mut archive = zip::ZipArchive::new(reader)
        .map_err(|e| DomainError::Parse(format!("Invalid .1pux ZIP archive: {e}")))?;

    let mut data_file = archive
        .by_name("export.data")
        .map_err(|e| DomainError::Parse(format!("Missing export.data inside .1pux: {e}")))?;
    let mut json_text = String::new();
    data_file
        .read_to_string(&mut json_text)
        .map_err(|e| DomainError::Parse(format!("Unreadable export.data inside .1pux: {e}")))?;
    parse_onepux_or_json(&json_text)
}

fn parse_onepux_or_json(json_str: &str) -> Result<Vec<VaultItem>, DomainError> {
    let val = JsonValue::parse(json_str).map_err(DomainError::Parse)?;
    let Some(accounts) = val.get("accounts").and_then(|v| v.as_array()) else {
        return parse_json_items(json_str);
    };

    let now = now_ms();
    let mut items = Vec::new();
    for acc in accounts {
        let Some(vaults) = acc.get("vaults").and_then(|v| v.as_array()) else {
            continue;
        };
        for vault in vaults {
            let Some(v_items) = vault.get("items").and_then(|v| v.as_array()) else {
                continue;
            };
            for entry in v_items {
                if let Some(parsed) = parse_onepux_entry(entry, now) {
                    items.push(parsed);
                }
            }
        }
    }
    Ok(items)
}

fn parse_onepux_entry(entry: &JsonValue, now: i64) -> Option<VaultItem> {
    let overview = entry.get("overview");
    let details = entry.get("details");
    let title = overview
        .and_then(|o| o.get_string("title"))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "1Password Item".to_string());

    let mut website_url = overview
        .and_then(|o| o.get_string("url"))
        .unwrap_or_default();
    if website_url.is_empty() {
        if let Some(urls) = overview
            .and_then(|o| o.get("urls"))
            .and_then(|u| u.as_array())
        {
            if let Some(first) = urls.first() {
                website_url = first.get_string("url").unwrap_or_default();
            }
        }
    }

    let cat_uuid = entry.get_string("categoryUuid").unwrap_or_default();
    let category = match cat_uuid.as_str() {
        "002" => Category::Card,
        "003" => Category::SecureNote,
        "004" => Category::Identity,
        "102" => Category::Database,
        "109" => Category::Wifi,
        "110" | "111" => Category::Server,
        "114" => Category::SshKey,
        _ => Category::Login,
    };

    let favorite = entry.get_i64_or("favIndex", 0) > 0;
    let trashed = entry.get_string("state").as_deref() == Some("trashed");
    let mut item = VaultItem {
        id: generate_uuid_v4(),
        vault_id: String::new(),
        title,
        category,
        website_url,
        favorite,
        trashed,
        created_at: now,
        updated_at: now,
        ..Default::default()
    };

    if let Some(det) = details {
        item.notes = det.get_string("notesPlain").unwrap_or_default();
        if let Some(login_fields) = det.get("loginFields").and_then(|v| v.as_array()) {
            for lf in login_fields {
                let desig = lf.get_string("designation").unwrap_or_default();
                let val = lf.get_string("value").unwrap_or_default();
                if desig == "username" && item.username.is_empty() {
                    item.username = val;
                } else if desig == "password" && item.password.is_empty() {
                    item.password = val;
                }
            }
        }
        if let Some(sections) = det.get("sections").and_then(|v| v.as_array()) {
            for sec in sections {
                let Some(fields) = sec.get("fields").and_then(|v| v.as_array()) else {
                    continue;
                };
                for f in fields {
                    let label = f.get_string("title").unwrap_or_default();
                    let val_obj = f.get("value");
                    if let Some(totp_val) = val_obj.and_then(|v| v.get_string("totp")) {
                        if !totp_val.is_empty() && item.totp_secret.is_empty() {
                            item.totp_secret = totp_val;
                            item.has_totp = true;
                            continue;
                        }
                    }
                    let Some((value, kind)) = val_obj.and_then(onepux_field_value) else {
                        continue;
                    };
                    if label.is_empty() || value.is_empty() {
                        continue;
                    }
                    item.custom_fields.push(CustomField {
                        id: generate_uuid_v4(),
                        label,
                        value,
                        kind,
                    });
                }
            }
        }
    }

    item.password_strength_score = score_for_password(&item.password);
    Some(item)
}

/// Reads a 1Password section field value (`{"<type>": ...}`) as a custom
/// field. Covers the plain-string types plus dates (Unix seconds),
/// month/year (`YYYYMM`), e-mail objects and addresses, which were
/// previously dropped on import.
fn onepux_field_value(value: &JsonValue) -> Option<(String, FieldKind)> {
    let (kind, inner) = value.as_object()?.first()?;
    let text = |v: &JsonValue| v.as_str().map(str::to_string);
    match kind.as_str() {
        "concealed" | "creditCardNumber" => Some((text(inner)?, FieldKind::Concealed)),
        "string" | "url" | "phone" | "totp" | "menu" | "gender" | "creditCardType" => {
            Some((text(inner)?, FieldKind::Text))
        }
        "email" => text(inner)
            .or_else(|| inner.get_string("email_address"))
            .map(|v| (v, FieldKind::Text)),
        "date" => {
            let secs = inner.as_i64()?;
            Some((iso_date_from_unix(secs), FieldKind::Date))
        }
        "monthYear" => {
            let ym = inner.as_i64()?;
            let (year, month) = (ym / 100, ym % 100);
            if !(1..=12).contains(&month) || year <= 0 {
                return None;
            }
            Some((format!("{month:02}/{year:04}"), FieldKind::Text))
        }
        "address" => {
            let parts: Vec<String> = ["street", "city", "state", "zip", "country"]
                .iter()
                .filter_map(|k| inner.get_string(k))
                .filter(|v| !v.trim().is_empty())
                .collect();
            (!parts.is_empty()).then(|| (parts.join(", "), FieldKind::Text))
        }
        _ => None,
    }
}

/// `YYYY-MM-DD` (UTC) for a Unix timestamp in seconds.
fn iso_date_from_unix(secs: i64) -> String {
    // Civil-from-days (H. Hinnant), valid for the whole proleptic Gregorian range.
    let days = secs.div_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

fn parse_json_items(json_str: &str) -> Result<Vec<VaultItem>, DomainError> {
    let val = JsonValue::parse(json_str).map_err(DomainError::Parse)?;
    if val.get_bool_or("encrypted", false) && val.get("items").is_none() {
        return Err(DomainError::InvalidArg(
            "Encrypted Bitwarden JSON cannot be imported directly; please export unencrypted JSON"
                .to_string(),
        ));
    }

    let arr_slice = if let Some(arr) = val.as_array() {
        arr
    } else if let Some(arr) = val.get("items").and_then(|v| v.as_array()) {
        arr
    } else {
        return Ok(Vec::new());
    };

    let mut items = Vec::new();
    let now = now_ms();

    for entry in arr_slice {
        // Kiểm tra nếu là định dạng VaultItem trực tiếp của SVM
        if entry.get("vaultId").is_some() || entry.get("websiteUrl").is_some() {
            if let Some(mut it) = VaultItem::from_json(entry) {
                if it.id.is_empty() {
                    it.id = generate_uuid_v4();
                }
                it.password_strength_score = score_for_password(&it.password);
                items.push(it);
                continue;
            }
        }

        // Hỗ trợ chuẩn Bitwarden JSON & 1Password JSON
        let title = entry
            .get_string("name")
            .or_else(|| entry.get_string("title"))
            .unwrap_or_else(|| "Imported Item".to_string());
        let notes = entry.get_string("notes").unwrap_or_default();
        let favorite = entry.get_bool_or("favorite", false);
        let bw_type = entry.get_i64_or("type", 0);

        let mut item = VaultItem {
            id: generate_uuid_v4(),
            vault_id: String::new(),
            title,
            notes,
            favorite,
            created_at: now,
            updated_at: now,
            ..Default::default()
        };

        if bw_type == 2 || entry.get("secureNote").is_some() {
            item.category = Category::SecureNote;
        } else if bw_type == 3 || entry.get("card").is_some() {
            item.category = Category::Card;
            if let Some(card) = entry.get("card") {
                item.username = card.get_string("cardholderName").unwrap_or_default();
                item.card_number = card.get_string("number").unwrap_or_default();
                let exp_m = card.get_string("expMonth").unwrap_or_default();
                let exp_y = card.get_string("expYear").unwrap_or_default();
                if !exp_m.is_empty() && !exp_y.is_empty() {
                    let short_y = if exp_y.len() == 4 {
                        &exp_y[2..]
                    } else {
                        &exp_y
                    };
                    item.card_expiry = format!("{exp_m:0>2}/{short_y}");
                }
                item.card_cvv = card.get_string("code").unwrap_or_default();
            }
        } else if bw_type == 4 || entry.get("identity").is_some() {
            item.category = Category::Identity;
            if let Some(id_obj) = entry.get("identity") {
                item.username = id_obj
                    .get_string("email")
                    .or_else(|| id_obj.get_string("username"))
                    .unwrap_or_default();
                for (k, label) in [
                    ("firstName", "First Name"),
                    ("lastName", "Last Name"),
                    ("phone", "Phone"),
                    ("address1", "Address"),
                    ("city", "City"),
                    ("country", "Country"),
                    ("company", "Company"),
                ] {
                    if let Some(v) = id_obj.get_string(k).filter(|s| !s.is_empty()) {
                        item.custom_fields.push(CustomField {
                            id: generate_uuid_v4(),
                            label: label.to_string(),
                            value: v,
                            kind: FieldKind::Text,
                        });
                    }
                }
            }
        } else if let Some(ssh) = entry.get("sshKey") {
            item.category = Category::SshKey;
            item.ssh_public_key = ssh.get_string("publicKey").unwrap_or_default();
            item.ssh_fingerprint = ssh.get_string("keyFingerprint").unwrap_or_default();
            let priv_k = ssh.get_string("privateKey").unwrap_or_default();
            if !priv_k.is_empty() {
                item.notes = priv_k;
            }
        } else if let Some(login) = entry.get("login") {
            item.category = Category::Login;
            item.username = login.get_string("username").unwrap_or_default();
            item.password = login.get_string("password").unwrap_or_default();
            item.totp_secret = login.get_string("totp").unwrap_or_default();
            item.has_totp = !item.totp_secret.is_empty();
            if let Some(uris) = login.get("uris").and_then(|u| u.as_array()) {
                for (idx, uri_obj) in uris.iter().enumerate() {
                    let uri = uri_obj.get_string("uri").unwrap_or_default();
                    if idx == 0 {
                        item.website_url = uri;
                    } else if !uri.is_empty() {
                        item.custom_fields.push(CustomField {
                            id: generate_uuid_v4(),
                            label: format!("URL {}", idx + 1),
                            value: uri,
                            kind: FieldKind::Text,
                        });
                    }
                }
            }
        } else {
            item.username = entry.get_string("username").unwrap_or_default();
            item.password = entry.get_string("password").unwrap_or_default();
            item.website_url = entry.get_string("url").unwrap_or_default();
        }

        if let Some(fields) = entry.get("fields").and_then(|f| f.as_array()) {
            for f in fields {
                let label = f.get_string("name").unwrap_or_default();
                let value = f.get_string("value").unwrap_or_default();
                let ftype = f.get_i64_or("type", 0);
                let kind = if ftype == 1 {
                    FieldKind::Concealed
                } else if ftype == 2 {
                    FieldKind::Boolean
                } else {
                    FieldKind::Text
                };
                item.custom_fields.push(CustomField {
                    id: generate_uuid_v4(),
                    label,
                    value,
                    kind,
                });
            }
        }

        item.password_strength_score = score_for_password(&item.password);
        items.push(item);
    }

    Ok(items)
}

fn parse_csv_items(csv_text: &str) -> Vec<VaultItem> {
    let rows = parse_csv_rows(csv_text);
    if rows.is_empty() {
        return Vec::new();
    }

    let headers: Vec<String> = rows[0]
        .iter()
        .map(|h| h.trim().to_ascii_lowercase())
        .collect();

    let find_col = |names: &[&str]| -> Option<usize> {
        for &n in names {
            if let Some(idx) = headers.iter().position(|h| h == n) {
                return Some(idx);
            }
        }
        for &n in names {
            if let Some(idx) = headers.iter().position(|h| h.contains(n)) {
                return Some(idx);
            }
        }
        None
    };

    let idx_title = find_col(&["title", "name", "account"]).unwrap_or(0);
    let idx_url = find_col(&["url", "website", "login_uri"]);
    let idx_user = find_col(&["username", "user", "login_username", "email"]);
    let idx_pass = find_col(&["password", "pass", "login_password", "secret"]);
    let idx_notes = find_col(&["notes", "note", "extra", "comments"]);
    let idx_totp = find_col(&["totp", "otp", "login_totp"]);
    let idx_cat = find_col(&["category", "type"]);
    let idx_pk_rp_id = find_col(&["passkey_rp_id", "passkeyrpid", "rp_id", "rpid"]);
    let idx_pk_cred_id = find_col(&[
        "passkey_credential_id",
        "passkeycredentialid",
        "credential_id",
        "credentialid",
    ]);
    let idx_pk_user_handle = find_col(&[
        "passkey_user_handle",
        "passkeyuserhandle",
        "user_handle",
        "userhandle",
    ]);
    let idx_pk_algo = find_col(&["passkey_algorithm", "passkeyalgorithm"]);
    let idx_pk_sign_count = find_col(&[
        "passkey_sign_count",
        "passkeysigncount",
        "sign_count",
        "signcount",
    ]);

    let now = now_ms();
    let mut items = Vec::new();

    for row in rows.iter().skip(1) {
        if row.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        let get_cell = |opt_idx: Option<usize>| -> String {
            opt_idx
                .and_then(|i| row.get(i))
                .map(|s| s.trim().to_string())
                .unwrap_or_default()
        };

        let title = row
            .get(idx_title)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Imported Credential".to_string());
        let password = get_cell(idx_pass);
        let totp_secret = get_cell(idx_totp);
        let category_str = get_cell(idx_cat);
        let category = if category_str.is_empty() {
            Category::Login
        } else {
            Category::parse_str(&category_str)
        };

        let score = if password.is_empty() {
            80
        } else {
            evaluate_password_strength(&password).percent
        };

        let passkey_rp_id = get_cell(idx_pk_rp_id);
        let passkey_credential_id = get_cell(idx_pk_cred_id);
        let passkey_user_handle = get_cell(idx_pk_user_handle);
        let passkey_algorithm = get_cell(idx_pk_algo).parse::<i32>().unwrap_or(-7);
        let passkey_sign_count = get_cell(idx_pk_sign_count).parse::<u32>().unwrap_or(0);
        let has_passkey = category == Category::Passkey
            || !passkey_credential_id.is_empty()
            || !passkey_rp_id.is_empty();

        items.push(VaultItem {
            id: generate_uuid_v4(),
            vault_id: String::new(),
            title,
            category,
            username: get_cell(idx_user),
            password,
            website_url: get_cell(idx_url),
            notes: get_cell(idx_notes),
            has_totp: !totp_secret.is_empty(),
            totp_secret,
            has_passkey,
            passkey_credential_id,
            passkey_rp_id,
            passkey_algorithm,
            passkey_user_handle,
            passkey_sign_count,
            created_at: now,
            updated_at: now,
            password_strength_score: score,
            ..Default::default()
        });
    }

    items
}

fn parse_csv_rows(input: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut current_row = Vec::new();
    let mut current_cell = String::new();
    let mut in_quotes = false;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    current_cell.push('"');
                    let _ = chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                current_cell.push(ch);
            }
        } else {
            match ch {
                '"' => in_quotes = true,
                ',' => {
                    current_row.push(std::mem::take(&mut current_cell));
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        let _ = chars.next();
                    }
                    current_row.push(std::mem::take(&mut current_cell));
                    rows.push(std::mem::take(&mut current_row));
                }
                '\n' => {
                    current_row.push(std::mem::take(&mut current_cell));
                    rows.push(std::mem::take(&mut current_row));
                }
                c => current_cell.push(c),
            }
        }
    }
    if !current_cell.is_empty() || !current_row.is_empty() {
        current_row.push(current_cell);
        rows.push(current_row);
    }
    rows
}

fn strip_xml_history_blocks(xml: &str) -> String {
    let mut cleaned = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(start) = rest.find("<History>") {
        cleaned.push_str(&rest[..start]);
        if let Some(end_rel) = rest[start..].find("</History>") {
            rest = &rest[start + end_rel + "</History>".len()..];
        } else {
            rest = "";
            break;
        }
    }
    cleaned.push_str(rest);
    cleaned
}

fn parse_keepass_xml(xml: &str) -> Vec<VaultItem> {
    let sanitized = strip_xml_history_blocks(xml);
    let mut items = Vec::new();
    let now = now_ms();

    for entry_block in sanitized.split("<Entry>").skip(1) {
        let end = entry_block.find("</Entry>").unwrap_or(entry_block.len());
        let block = &entry_block[..end];

        let mut title = String::new();
        let mut username = String::new();
        let mut password = String::new();
        let mut url = String::new();
        let mut notes = String::new();
        let mut totp_secret = String::new();
        let mut custom_fields = Vec::new();

        for str_block in block.split("<String>").skip(1) {
            let s_end = str_block.find("</String>").unwrap_or(str_block.len());
            let sb = &str_block[..s_end];
            let key = extract_xml_tag(sb, "Key");
            let val = extract_xml_tag(sb, "Value");
            match key.as_str() {
                "Title" => title = val,
                "UserName" => username = val,
                "Password" => password = val,
                "URL" => url = val,
                "Notes" => notes = val,
                "TOTP Seed" | "otp" => totp_secret = val,
                _ if !key.is_empty() && !val.is_empty() => {
                    let is_protected = sb.contains("Protected=\"True\"");
                    custom_fields.push(CustomField {
                        id: generate_uuid_v4(),
                        label: key,
                        value: val,
                        kind: if is_protected {
                            FieldKind::Concealed
                        } else {
                            FieldKind::Text
                        },
                    });
                }
                _ => {}
            }
        }

        if !title.is_empty() || !username.is_empty() || !password.is_empty() {
            let score = score_for_password(&password);
            items.push(VaultItem {
                id: generate_uuid_v4(),
                vault_id: String::new(),
                title: if title.is_empty() {
                    "KeePass Entry".to_string()
                } else {
                    title
                },
                category: Category::Login,
                username,
                password,
                website_url: url,
                notes,
                has_totp: !totp_secret.is_empty(),
                totp_secret,
                custom_fields,
                created_at: now,
                updated_at: now,
                password_strength_score: score,
                ..Default::default()
            });
        }
    }

    items
}

fn extract_xml_tag(block: &str, tag: &str) -> String {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    if let Some(start_tag) = block.find(&open) {
        if let Some(gt_rel) = block[start_tag..].find('>') {
            let content_start = start_tag + gt_rel + 1;
            if let Some(end_rel) = block[content_start..].find(&close) {
                return block[content_start..content_start + end_rel]
                    .replace("&amp;", "&")
                    .replace("&lt;", "<")
                    .replace("&gt;", ">")
                    .replace("&quot;", "\"")
                    .replace("&apos;", "'");
            }
        }
    }
    String::new()
}
