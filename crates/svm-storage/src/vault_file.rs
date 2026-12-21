//! Bộ quản lý đọc/ghi tệp mã hóa `vault.svm`, `biometric.env`, `settings.json` và tệp đính kèm.

use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Định dạng cũ: điểm kết thúc tệp không được xác thực (chỉ còn hỗ trợ đọc).
const ATTACHMENT_STREAM_MAGIC_V1: &[u8; 4] = b"SVMA";
/// Định dạng hiện tại: cờ "chunk cuối" nằm trong AAD nên không thể cắt bớt tệp.
const ATTACHMENT_STREAM_MAGIC: &[u8; 4] = b"SVMC";
const ATTACHMENT_CHUNK_SIZE: usize = 65_536;

fn build_chunk_aad_v2(attachment_id: &str, chunk_idx: u64, is_last: bool) -> Vec<u8> {
    let mut aad = Vec::with_capacity(AAD_ATTACHMENT_V2.len() + attachment_id.len() + 9);
    aad.extend_from_slice(AAD_ATTACHMENT_V2);
    aad.extend_from_slice(attachment_id.as_bytes());
    aad.extend_from_slice(&chunk_idx.to_le_bytes());
    aad.push(is_last as u8);
    aad
}

/// Đọc tới khi đầy bộ đệm hoặc hết luồng, trả về số byte đã đọc.
fn read_full<R: Read>(reader: &mut R, buf: &mut [u8]) -> Result<usize, DomainError> {
    let mut filled = 0usize;
    while filled < buf.len() {
        let n = reader
            .read(&mut buf[filled..])
            .map_err(|e| DomainError::Io(e.to_string()))?;
        if n == 0 {
            break;
        }
        filled += n;
    }
    Ok(filled)
}

fn build_chunk_aad(chunk_idx: u64) -> Vec<u8> {
    let mut aad = Vec::with_capacity(AAD_ATTACHMENT.len() + 8);
    aad.extend_from_slice(AAD_ATTACHMENT);
    aad.extend_from_slice(&chunk_idx.to_le_bytes());
    aad
}

fn build_chunk_aad_with_id(attachment_id: &str, chunk_idx: u64) -> Vec<u8> {
    let mut aad = Vec::with_capacity(AAD_ATTACHMENT.len() + attachment_id.len() + 8);
    aad.extend_from_slice(AAD_ATTACHMENT);
    aad.extend_from_slice(attachment_id.as_bytes());
    aad.extend_from_slice(&chunk_idx.to_le_bytes());
    aad
}

use svm_crypto::{
    chacha20_poly1305_decrypt, chacha20_poly1305_encrypt, derive_key, hex_decode, hex_encode,
    is_valid_kdf_iterations, normalize_recovery_key, random_bytes, sha256, zeroize_slice,
    zeroize_string, KdfParams, AEAD_ID_CHACHA20_POLY1305, LEGACY_KDF_ITERATIONS,
};
use svm_domain::{DomainError, JsonValue, VAULT_TOO_NEW};
use svm_system::{OsKeystore, SecretStore};

use crate::atomic::{
    atomic_write_private_file, create_private_temp, ensure_secure_dir, resolve_default_data_dir,
};
use crate::header::{
    VaultHeader, AAD_ATTACHMENT, AAD_ATTACHMENT_V2, AAD_BIOMETRIC, AAD_MASTER_DEK, AAD_PAYLOAD,
    AAD_RECOVERY_DEK, HEADER_LEN, HEADER_LEN_V1, HEADER_LEN_V2, HEADER_PREFIX_LEN, VAULT_MAGIC,
    VAULT_VERSION, VAULT_VERSION_V1, VAULT_VERSION_V2, VAULT_VERSION_V3, VAULT_VERSION_V4,
    VAULT_VERSION_V5,
};

/// Phong bì `vault.svm` đã tách: header, Payload Nonce, Payload mã hóa và AAD tương ứng phiên bản.
struct RawEnvelope {
    header: VaultHeader,
    payload_nonce: [u8; 12],
    encrypted_payload: Vec<u8>,
    payload_aad: Vec<u8>,
}

impl RawEnvelope {
    fn decrypt_payload(&self, dek: &[u8; 32]) -> Result<String, DomainError> {
        let plain_bytes = chacha20_poly1305_decrypt(
            dek,
            &self.payload_nonce,
            &self.payload_aad,
            &self.encrypted_payload,
        )?;
        String::from_utf8(plain_bytes).map_err(|e| DomainError::Parse(e.to_string()))
    }
}

/// Thử mở khe khóa: dẫn xuất KEK theo tham số của khe rồi giải bọc DEK.
fn unwrap_slot(
    secret: &str,
    kdf: &KdfParams,
    salt: &[u8; 16],
    nonce: &[u8; 12],
    aad: &[u8],
    wrapped: &[u8; 48],
) -> Result<[u8; 32], DomainError> {
    let mut kek = derive_key(secret, salt, kdf)?;
    let res = chacha20_poly1305_decrypt(&kek, nonce, aad, wrapped);
    zeroize_slice(&mut kek);
    let mut dek_vec = res.map_err(|_| DomainError::WrongPassword)?;
    let mut dek = [0u8; 32];
    dek.copy_from_slice(&dek_vec[..32]);
    zeroize_slice(&mut dek_vec);
    Ok(dek)
}

/// Bộ quản lý hệ thống tệp lưu trữ của kho dữ liệu.
#[derive(Debug, Clone)]
pub struct VaultStorage {
    /// Đường dẫn thư mục gốc chứa các tệp kho dữ liệu.
    pub base_path: String,
    /// Nơi giữ khóa mở kho bằng sinh trắc học.
    secrets: Arc<dyn SecretStore>,
}

impl VaultStorage {
    /// Khởi tạo một đối tượng lưu trữ mới với đường dẫn chỉ định.
    ///
    /// # Arguments
    /// * `base_path` - Đường dẫn thư mục dữ liệu trên hệ điều hành.
    pub fn new(base_path: impl Into<String>) -> Self {
        let raw = base_path.into();
        let resolved = if raw.trim().is_empty() {
            Self::default_data_dir()
        } else {
            raw
        };
        Self {
            base_path: resolved,
            secrets: Arc::new(OsKeystore),
        }
    }

    /// Dùng `secrets` thay cho kho bí mật của hệ điều hành.
    pub fn with_secret_store(mut self, secrets: Arc<dyn SecretStore>) -> Self {
        self.secrets = secrets;
        self
    }

    /// Xác định thư mục dữ liệu mặc định của người dùng trên hệ điều hành.
    pub fn default_data_dir() -> String {
        resolve_default_data_dir()
    }

    fn ensure_dirs(&self) -> Result<(), DomainError> {
        let base = Path::new(&self.base_path);
        ensure_secure_dir(base)?;
        ensure_secure_dir(&base.join("attachments"))?;
        Ok(())
    }

    fn biometric_keystore_account(&self) -> String {
        let digest = hex_encode(&sha256(self.base_path.as_bytes()));
        format!("biometric-wrapping-key::{}", &digest[..16])
    }

    /// Đường dẫn tới tệp nhị phân kho mã hóa `vault.svm`.
    pub fn vault_file_path(&self) -> PathBuf {
        Path::new(&self.base_path).join("vault.svm")
    }

    /// Đường dẫn tới tệp sinh trắc học `biometric.env`.
    pub fn biometric_file_path(&self) -> PathBuf {
        Path::new(&self.base_path).join("biometric.env")
    }

    /// Đường dẫn tới tệp cấu hình `settings.json`.
    pub fn settings_file_path(&self) -> PathBuf {
        Path::new(&self.base_path).join("settings.json")
    }

    /// Đường dẫn tới tệp danh sách client trình duyệt `bridge_clients.json`.
    pub fn clients_file_path(&self) -> PathBuf {
        Path::new(&self.base_path).join("bridge_clients.json")
    }

    /// Kiểm tra xem tệp kho `vault.svm` đã tồn tại trên đĩa hay chưa.
    pub fn vault_exists(&self) -> bool {
        self.vault_file_path().exists()
    }

    /// Ghi nguyên tử (Atomic Write) dữ liệu ra tệp thông qua tệp tạm `.tmp` rồi đổi tên.
    pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), DomainError> {
        atomic_write_private_file(path, bytes)
    }

    /// Sao lưu an toàn tệp kho cũ sang `vault.svm.abandoned.<timestamp>` và đặt lại kho dữ liệu.
    pub fn backup_and_reset_vault(&self) -> Result<Option<PathBuf>, DomainError> {
        let vault_file = self.vault_file_path();
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);

        // Chuyển tệp đính kèm sang bản sao lưu trước: thiếu chúng thì bản sao lưu không trọn vẹn.
        let att_dir = Path::new(&self.base_path).join("attachments");
        let att_backup = Path::new(&self.base_path).join(format!("attachments.abandoned.{ts}"));
        let att_moved = att_dir.exists();
        if att_moved {
            fs::rename(&att_dir, &att_backup)
                .map_err(|e| DomainError::Io(format!("Không thể sao lưu tệp đính kèm: {e}")))?;
        }

        let backup_path = if vault_file.exists() {
            let backup_target =
                Path::new(&self.base_path).join(format!("vault.svm.abandoned.{ts}"));
            if let Err(e) = fs::rename(&vault_file, &backup_target) {
                if att_moved {
                    let _ = fs::rename(&att_backup, &att_dir);
                }
                return Err(DomainError::Io(format!(
                    "Không thể sao lưu tệp kho cũ: {e}"
                )));
            }
            Some(backup_target)
        } else {
            None
        };

        let bio_file = self.biometric_file_path();
        if bio_file.exists() {
            let _ = fs::remove_file(bio_file);
        }
        let _ = self.secrets.delete(&self.biometric_keystore_account());

        let clients_file = self.clients_file_path();
        if clients_file.exists() {
            let _ = fs::remove_file(clients_file);
        }

        Ok(backup_path)
    }

    /// Tạo mới hoàn toàn cấu trúc bọc khóa `VaultHeader` cho DEK từ Master Password và Recovery Key.
    pub fn create_header(dek: &[u8; 32], master_password: &str, recovery_key: &str) -> VaultHeader {
        VaultHeader::create(dek, master_password, recovery_key)
    }

    /// Cập nhật lại khóa bọc Master Password trên `VaultHeader` hiện có (giữ nguyên DEK và Recovery Key).
    pub fn rewrap_master_password(header: &mut VaultHeader, dek: &[u8; 32], new_password: &str) {
        header.rewrap_master_password(dek, new_password);
    }

    /// Cập nhật lại khóa bọc Recovery Key trên `VaultHeader` hiện có (giữ nguyên DEK và Master Password).
    pub fn rewrap_recovery_key(header: &mut VaultHeader, dek: &[u8; 32], new_recovery_key: &str) {
        header.rewrap_recovery_key(dek, new_recovery_key);
    }

    /// Mã hóa payload JSON bằng DEK và lưu nguyên tử xuống tệp `vault.svm`.
    pub fn save_vault_payload(
        &self,
        header: &VaultHeader,
        dek: &[u8; 32],
        payload_json: &str,
    ) -> Result<(), DomainError> {
        self.ensure_dirs()?;
        self.backup_before_upgrade()?;
        let mut payload_nonce = [0u8; 12];
        random_bytes(&mut payload_nonce);

        // Luôn ghi định dạng mới nhất; header nằm trong AAD nên không thể bị sửa lén.
        let header_bytes = header.to_bytes_v3();
        let encrypted_payload = chacha20_poly1305_encrypt(
            dek,
            &payload_nonce,
            &header.payload_aad_v3(),
            payload_json.as_bytes(),
        );

        let mut file_bytes = Vec::with_capacity(HEADER_LEN + encrypted_payload.len());
        file_bytes.extend_from_slice(&header_bytes);
        file_bytes.extend_from_slice(&payload_nonce);
        file_bytes.extend_from_slice(&encrypted_payload);

        Self::atomic_write(&self.vault_file_path(), &file_bytes)
    }

    /// Đường dẫn bản sao giữ lại khi nâng tệp phiên bản `from` lên định dạng hiện tại.
    pub fn upgrade_backup_path(&self, from: u8) -> PathBuf {
        Path::new(&self.base_path).join(format!("vault.svm.v{from}-backup"))
    }

    /// Trước lần ghi đầu tiên lên tệp định dạng cũ, sao nguyên tệp (vẫn mã hóa) sang
    /// `vault.svm.v<cũ>-backup`, một lần duy nhất: bản app cũ không đọc được định dạng
    /// mới, và việc chuyển đổi dữ liệu đi kèm cần đường lùi. Không sao được thì không ghi.
    fn backup_before_upgrade(&self) -> Result<(), DomainError> {
        let Some(from) = self.vault_format_version() else {
            return Ok(());
        };
        if from >= VAULT_VERSION {
            return Ok(());
        }
        let target = self.upgrade_backup_path(from);
        if target.exists() {
            return Ok(());
        }
        let bytes = fs::read(self.vault_file_path()).map_err(|e| DomainError::Io(e.to_string()))?;
        Self::atomic_write(&target, &bytes)
    }

    /// Định danh ngẫu nhiên của thiết bị này, tạo ở lần gọi đầu. Nằm ngoài `vault.svm` để
    /// bản sao của kho trên máy khác không dùng chung định danh.
    pub fn device_id(&self) -> String {
        let path = Path::new(&self.base_path).join("device-id");
        let stored = fs::read_to_string(&path).unwrap_or_default();
        let stored = stored.trim();
        if stored.len() == 32 && stored.bytes().all(|b| b.is_ascii_hexdigit()) {
            return stored.to_string();
        }
        let mut bytes = [0u8; 16];
        random_bytes(&mut bytes);
        let id = hex_encode(&bytes);
        // Không ghi được thì lần sau là một định danh khác, vẫn không trùng với ai.
        let _ = Self::atomic_write(&path, id.as_bytes());
        id
    }

    /// Chép tệp kho (vẫn mã hóa) vào `backups/` trước khi gộp với thiết bị khác, giữ lại
    /// vài bản gần nhất. Không chép được thì không gộp.
    pub fn backup_before_sync(&self) -> Result<PathBuf, DomainError> {
        const KEPT: usize = 5;
        const PREFIX: &str = "before-sync-";
        let io = |e: std::io::Error| DomainError::Io(e.to_string());
        let dir = Path::new(&self.base_path).join("backups");
        let bytes = fs::read(self.vault_file_path()).map_err(io)?;
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        // Đệm số 0 để thứ tự tên cũng là thứ tự thời gian.
        let target = dir.join(format!("{PREFIX}{ms:015}.svm"));
        Self::atomic_write(&target, &bytes)?;
        let mut copies: Vec<PathBuf> = fs::read_dir(&dir)
            .map_err(io)?
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(PREFIX))
            .map(|e| e.path())
            .collect();
        copies.sort();
        for old in copies.iter().rev().skip(KEPT) {
            let _ = fs::remove_file(old);
        }
        Ok(target)
    }

    /// Đọc tệp `vault.svm` (v1 đến v6) và tách header, Payload Nonce, Payload mã hóa.
    fn read_raw_envelope(&self) -> Result<RawEnvelope, DomainError> {
        let path = self.vault_file_path();
        let bytes = fs::read(&path).map_err(|e| DomainError::Io(e.to_string()))?;
        let too_short = || DomainError::Parse("Corrupted vault.svm file (too short)".to_string());
        if bytes.len() < HEADER_LEN_V1 + 16 {
            return Err(too_short());
        }
        if &bytes[0..4] != VAULT_MAGIC {
            return Err(DomainError::Parse(
                "Invalid vault.svm magic or version".to_string(),
            ));
        }

        if bytes[4] > VAULT_VERSION {
            return Err(DomainError::Parse(VAULT_TOO_NEW.to_string()));
        }
        if matches!(
            bytes[4],
            VAULT_VERSION | VAULT_VERSION_V5 | VAULT_VERSION_V4 | VAULT_VERSION_V3
        ) {
            if bytes.len() < HEADER_LEN + 16 {
                return Err(too_short());
            }
            let header = VaultHeader::from_bytes_v3(&bytes[..HEADER_PREFIX_LEN])?;
            let mut payload_nonce = [0u8; 12];
            payload_nonce.copy_from_slice(&bytes[HEADER_PREFIX_LEN..HEADER_LEN]);
            let payload_aad = header.payload_aad_as(bytes[4]);
            return Ok(RawEnvelope {
                header,
                payload_nonce,
                encrypted_payload: bytes[HEADER_LEN..].to_vec(),
                payload_aad,
            });
        }

        // Định dạng cũ v1/v2: PBKDF2, AAD Payload cố định. Chỉ đọc, lần ghi sau sẽ thành định dạng hiện tại.
        let (master_iterations, recovery_iterations, mut pos) = match bytes[4] {
            VAULT_VERSION_V1 => (LEGACY_KDF_ITERATIONS, LEGACY_KDF_ITERATIONS, 5),
            VAULT_VERSION_V2 => {
                if bytes.len() < HEADER_LEN_V2 + 16 {
                    return Err(too_short());
                }
                let read_u32 = |at: usize| {
                    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
                };
                (read_u32(5), read_u32(9), 13)
            }
            _ => {
                return Err(DomainError::Parse(
                    "Invalid vault.svm magic or version".to_string(),
                ))
            }
        };
        if !is_valid_kdf_iterations(master_iterations)
            || !is_valid_kdf_iterations(recovery_iterations)
        {
            return Err(DomainError::Parse(
                "Invalid KDF parameters in vault.svm".to_string(),
            ));
        }

        let mut take = |out: &mut [u8]| {
            out.copy_from_slice(&bytes[pos..pos + out.len()]);
            pos += out.len();
        };
        let mut master_salt = [0u8; 16];
        take(&mut master_salt);
        let mut master_nonce = [0u8; 12];
        take(&mut master_nonce);
        let mut master_wrapped_dek = [0u8; 48];
        take(&mut master_wrapped_dek);
        let mut recovery_salt = [0u8; 16];
        take(&mut recovery_salt);
        let mut recovery_nonce = [0u8; 12];
        take(&mut recovery_nonce);
        let mut recovery_wrapped_dek = [0u8; 48];
        take(&mut recovery_wrapped_dek);
        let mut payload_nonce = [0u8; 12];
        take(&mut payload_nonce);

        Ok(RawEnvelope {
            header: VaultHeader {
                aead_id: AEAD_ID_CHACHA20_POLY1305,
                master_kdf: KdfParams::pbkdf2(master_iterations),
                recovery_kdf: KdfParams::pbkdf2(recovery_iterations),
                master_salt,
                master_nonce,
                master_wrapped_dek,
                recovery_salt,
                recovery_nonce,
                recovery_wrapped_dek,
            },
            payload_nonce,
            encrypted_payload: bytes[pos..].to_vec(),
            payload_aad: AAD_PAYLOAD.to_vec(),
        })
    }

    /// Phiên bản định dạng của tệp `vault.svm` trên đĩa (None nếu chưa có hoặc không đọc được).
    pub fn vault_format_version(&self) -> Option<u8> {
        let mut f = File::open(self.vault_file_path()).ok()?;
        let mut head = [0u8; 5];
        f.read_exact(&mut head).ok()?;
        (&head[0..4] == VAULT_MAGIC).then_some(head[4])
    }

    /// Mở khóa và giải mã tệp `vault.svm` bằng Master Password.
    pub fn unlock_with_password(
        &self,
        password: &str,
    ) -> Result<(VaultHeader, [u8; 32], String), DomainError> {
        let env = self.read_raw_envelope()?;
        let h = &env.header;
        let mut dek = unwrap_slot(
            password,
            &h.master_kdf,
            &h.master_salt,
            &h.master_nonce,
            AAD_MASTER_DEK,
            &h.master_wrapped_dek,
        )?;
        match env.decrypt_payload(&dek) {
            Ok(json_str) => Ok((env.header, dek, json_str)),
            Err(e) => {
                zeroize_slice(&mut dek);
                Err(e)
            }
        }
    }

    /// Mở khóa và giải mã tệp `vault.svm` bằng Emergency Recovery Key.
    pub fn unlock_with_recovery(
        &self,
        recovery_key: &str,
    ) -> Result<(VaultHeader, [u8; 32], String), DomainError> {
        let env = self.read_raw_envelope()?;
        let h = &env.header;
        let try_key = |secret: &str| {
            unwrap_slot(
                secret,
                &h.recovery_kdf,
                &h.recovery_salt,
                &h.recovery_nonce,
                AAD_RECOVERY_DEK,
                &h.recovery_wrapped_dek,
            )
        };
        let norm_rec = normalize_recovery_key(recovery_key);
        let mut dek = match try_key(&norm_rec) {
            Ok(dek) => dek,
            Err(DomainError::WrongPassword) => {
                // Khóa khôi phục cũ có thể được tạo trước khi chuẩn hóa định dạng.
                let raw_norm = recovery_key.trim().to_uppercase();
                if raw_norm == norm_rec {
                    return Err(DomainError::WrongPassword);
                }
                try_key(&raw_norm)?
            }
            Err(e) => return Err(e),
        };
        match env.decrypt_payload(&dek) {
            Ok(json_str) => Ok((env.header, dek, json_str)),
            Err(e) => {
                zeroize_slice(&mut dek);
                Err(e)
            }
        }
    }

    /// Lưu khóa bọc sinh trắc học vào `biometric.env` kết hợp khóa ngẫu nhiên lưu trong OS Keystore.
    pub fn save_biometric_envelope(&self, dek: &[u8; 32]) -> Result<(), DomainError> {
        self.ensure_dirs()?;
        let mut bio_key = [0u8; 32];
        random_bytes(&mut bio_key);
        let mut bio_key_hex = hex_encode(&bio_key);
        let ks_res = self
            .secrets
            .set(&self.biometric_keystore_account(), &bio_key_hex);
        zeroize_string(&mut bio_key_hex);
        if let Err(e) = ks_res {
            zeroize_slice(&mut bio_key);
            return Err(e);
        }

        let mut nonce = [0u8; 12];
        random_bytes(&mut nonce);
        let wrapped = chacha20_poly1305_encrypt(&bio_key, &nonce, AAD_BIOMETRIC, dek);
        zeroize_slice(&mut bio_key);
        let mut out = Vec::with_capacity(4 + 12 + wrapped.len());
        out.extend_from_slice(b"SVMB");
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&wrapped);
        Self::atomic_write(&self.biometric_file_path(), &out)
    }

    /// Xóa tệp khóa bọc sinh trắc học `biometric.env` và bí mật trong OS Keystore.
    pub fn remove_biometric_envelope(&self) -> Result<(), DomainError> {
        let p = self.biometric_file_path();
        if p.exists() {
            fs::remove_file(p).map_err(|e| DomainError::Io(e.to_string()))?;
        }
        let _ = self.secrets.delete(&self.biometric_keystore_account());
        Ok(())
    }

    /// Mở khóa bằng tệp khóa bọc sinh trắc học `biometric.env` và khóa bọc từ OS Keystore.
    pub fn unlock_with_biometric(&self) -> Result<(VaultHeader, [u8; 32], String), DomainError> {
        let bio_path = self.biometric_file_path();
        let bio_bytes = fs::read(&bio_path)
            .map_err(|_| DomainError::NotFound("Biometric unlock not enabled".to_string()))?;
        if bio_bytes.len() < 4 + 12 + 48 || &bio_bytes[0..4] != b"SVMB" {
            return Err(DomainError::Crypto(
                "Invalid biometric envelope".to_string(),
            ));
        }
        let mut nonce = [0u8; 12];
        nonce.copy_from_slice(&bio_bytes[4..16]);

        let mut bio_key_hex = self.secrets.get(&self.biometric_keystore_account())?;
        let mut key_bytes = hex_decode(&bio_key_hex)
            .map_err(|_| DomainError::Crypto("Invalid biometric key in OS Keystore".to_string()))?;
        zeroize_string(&mut bio_key_hex);
        if key_bytes.len() != 32 {
            zeroize_slice(&mut key_bytes);
            return Err(DomainError::Crypto(
                "Invalid biometric key length in OS Keystore".to_string(),
            ));
        }
        let mut bio_key = [0u8; 32];
        bio_key.copy_from_slice(&key_bytes);
        zeroize_slice(&mut key_bytes);

        let dek_res = chacha20_poly1305_decrypt(&bio_key, &nonce, AAD_BIOMETRIC, &bio_bytes[16..]);
        zeroize_slice(&mut bio_key);
        let mut dek_vec = dek_res?;

        let mut dek = [0u8; 32];
        dek.copy_from_slice(&dek_vec[..32]);
        zeroize_slice(&mut dek_vec);

        let env = self.read_raw_envelope()?;
        match env.decrypt_payload(&dek) {
            Ok(json_str) => Ok((env.header, dek, json_str)),
            Err(e) => {
                zeroize_slice(&mut dek);
                Err(e)
            }
        }
    }

    /// Kiểm tra định danh tệp đính kèm chỉ chứa ký tự an toàn `[a-zA-Z0-9_-]` để chống Path Traversal.
    fn validate_attachment_id(attachment_id: &str) -> Result<(), DomainError> {
        if attachment_id.is_empty()
            || attachment_id.len() > 128
            || !attachment_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(DomainError::InvalidArg("Invalid attachment_id".to_string()));
        }
        Ok(())
    }

    /// Mã hóa streaming theo từng chunk 64KB từ luồng đọc nguồn xuống tệp đính kèm.
    pub fn store_attachment_stream<R: Read>(
        &self,
        dek: &[u8; 32],
        attachment_id: &str,
        mut reader: R,
    ) -> Result<u64, DomainError> {
        Self::validate_attachment_id(attachment_id)?;
        self.ensure_dirs()?;
        let final_path = Path::new(&self.base_path)
            .join("attachments")
            .join(format!("{attachment_id}.bin"));
        let tmp_path = Path::new(&self.base_path)
            .join("attachments")
            .join(format!("{attachment_id}.bin.tmp"));

        let out_file = File::create(&tmp_path).map_err(|e| DomainError::Io(e.to_string()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600));
        }

        let write_res: Result<u64, DomainError> = (|| {
            let mut writer = BufWriter::new(out_file);
            writer
                .write_all(ATTACHMENT_STREAM_MAGIC)
                .map_err(|e| DomainError::Io(e.to_string()))?;
            writer
                .write_all(&(ATTACHMENT_CHUNK_SIZE as u32).to_le_bytes())
                .map_err(|e| DomainError::Io(e.to_string()))?;

            let mut buf = vec![0u8; ATTACHMENT_CHUNK_SIZE];
            let mut next = vec![0u8; ATTACHMENT_CHUNK_SIZE];
            let mut total_bytes: u64 = 0;
            let mut chunk_idx: u64 = 0;
            let mut filled = read_full(&mut reader, &mut buf)?;

            // Đọc trước một chunk để biết chunk hiện tại có phải chunk cuối không.
            // Tệp rỗng vẫn ghi đúng một chunk cuối rỗng.
            loop {
                let next_filled = read_full(&mut reader, &mut next)?;
                let is_last = next_filled == 0;

                total_bytes += filled as u64;
                let mut nonce = [0u8; 12];
                random_bytes(&mut nonce);
                let aad = build_chunk_aad_v2(attachment_id, chunk_idx, is_last);
                let ct = chacha20_poly1305_encrypt(dek, &nonce, &aad, &buf[..filled]);
                zeroize_slice(&mut buf[..filled]);

                writer
                    .write_all(&(ct.len() as u32).to_le_bytes())
                    .map_err(|e| DomainError::Io(e.to_string()))?;
                writer
                    .write_all(&nonce)
                    .map_err(|e| DomainError::Io(e.to_string()))?;
                writer
                    .write_all(&ct)
                    .map_err(|e| DomainError::Io(e.to_string()))?;
                chunk_idx += 1;
                if is_last {
                    break;
                }
                std::mem::swap(&mut buf, &mut next);
                filled = next_filled;
            }
            zeroize_slice(&mut buf);
            zeroize_slice(&mut next);

            // Sentinel 0u32 đánh dấu kết thúc luồng chunk toàn vẹn
            writer
                .write_all(&0u32.to_le_bytes())
                .map_err(|e| DomainError::Io(e.to_string()))?;
            writer.flush().map_err(|e| DomainError::Io(e.to_string()))?;
            let inner_file = writer
                .into_inner()
                .map_err(|e| DomainError::Io(e.to_string()))?;
            inner_file
                .sync_all()
                .map_err(|e| DomainError::Io(e.to_string()))?;
            Ok(total_bytes)
        })();

        match write_res {
            Ok(total) => {
                fs::rename(&tmp_path, &final_path).map_err(|e| DomainError::Io(e.to_string()))?;
                Ok(total)
            }
            Err(e) => {
                let _ = fs::remove_file(&tmp_path);
                Err(e)
            }
        }
    }

    /// Mã hóa streaming trực tiếp một tệp trên đĩa thành tệp đính kèm.
    pub fn store_attachment_file(
        &self,
        dek: &[u8; 32],
        attachment_id: &str,
        src_path: &Path,
    ) -> Result<u64, DomainError> {
        let file = File::open(src_path).map_err(|_| {
            DomainError::NotFound(format!("Source file not found: {}", src_path.display()))
        })?;
        self.store_attachment_stream(dek, attachment_id, BufReader::new(file))
    }

    /// Mã hóa và lưu tệp đính kèm từ buffer bytes.
    pub fn store_attachment(
        &self,
        dek: &[u8; 32],
        attachment_id: &str,
        raw_bytes: &[u8],
    ) -> Result<(), DomainError> {
        self.store_attachment_stream(dek, attachment_id, Cursor::new(raw_bytes))?;
        Ok(())
    }

    /// Giải mã streaming tệp đính kèm ra đối tượng `Write` (hỗ trợ cả chunk 64KB lẫn định dạng cũ).
    pub fn load_attachment_to_writer<W: Write>(
        &self,
        dek: &[u8; 32],
        attachment_id: &str,
        mut writer: W,
    ) -> Result<(), DomainError> {
        Self::validate_attachment_id(attachment_id)?;
        let path = Path::new(&self.base_path)
            .join("attachments")
            .join(format!("{attachment_id}.bin"));
        let mut file = File::open(&path)
            .map_err(|_| DomainError::NotFound(format!("Attachment {attachment_id} not found")))?;

        let mut magic = [0u8; 4];
        if file
            .read_exact(&mut magic)
            .map_err(|_| DomainError::Crypto("Corrupted attachment file".to_string()))
            .is_ok()
            && (&magic == ATTACHMENT_STREAM_MAGIC || &magic == ATTACHMENT_STREAM_MAGIC_V1)
        {
            let is_v2 = &magic == ATTACHMENT_STREAM_MAGIC;
            let mut reader = BufReader::new(file);
            let mut chunk_sz_bytes = [0u8; 4];
            reader
                .read_exact(&mut chunk_sz_bytes)
                .map_err(|_| DomainError::Crypto("Corrupted attachment header".to_string()))?;
            let max_chunk_sz = u32::from_le_bytes(chunk_sz_bytes) as usize;
            if max_chunk_sz == 0 || max_chunk_sz > 16 * 1024 * 1024 {
                return Err(DomainError::Crypto(
                    "Invalid attachment chunk size".to_string(),
                ));
            }

            let mut chunk_idx: u64 = 0;
            let mut saw_last = false;
            loop {
                let mut len_buf = [0u8; 4];
                reader
                    .read_exact(&mut len_buf)
                    .map_err(|_| DomainError::Crypto("Truncated attachment stream".to_string()))?;
                let ct_len = u32::from_le_bytes(len_buf) as usize;
                if ct_len == 0 {
                    if is_v2 && !saw_last {
                        return Err(DomainError::Crypto(
                            "Truncated attachment stream".to_string(),
                        ));
                    }
                    break;
                }
                if saw_last {
                    return Err(DomainError::Crypto(
                        "Unexpected data after last attachment chunk".to_string(),
                    ));
                }
                if ct_len < 16 || ct_len > max_chunk_sz + 16 {
                    return Err(DomainError::Crypto(
                        "Corrupted attachment chunk length".to_string(),
                    ));
                }

                let mut nonce = [0u8; 12];
                reader
                    .read_exact(&mut nonce)
                    .map_err(|_| DomainError::Crypto("Truncated attachment nonce".to_string()))?;
                let mut ct = vec![0u8; ct_len];
                reader
                    .read_exact(&mut ct)
                    .map_err(|_| DomainError::Crypto("Truncated attachment chunk".to_string()))?;

                let mut plain = if is_v2 {
                    let mid_aad = build_chunk_aad_v2(attachment_id, chunk_idx, false);
                    match chacha20_poly1305_decrypt(dek, &nonce, &mid_aad, &ct) {
                        Ok(p) => p,
                        Err(_) => {
                            let last_aad = build_chunk_aad_v2(attachment_id, chunk_idx, true);
                            let p = chacha20_poly1305_decrypt(dek, &nonce, &last_aad, &ct)?;
                            saw_last = true;
                            p
                        }
                    }
                } else {
                    let aad_with_id = build_chunk_aad_with_id(attachment_id, chunk_idx);
                    match chacha20_poly1305_decrypt(dek, &nonce, &aad_with_id, &ct) {
                        Ok(p) => p,
                        Err(_) => {
                            let legacy_aad = build_chunk_aad(chunk_idx);
                            chacha20_poly1305_decrypt(dek, &nonce, &legacy_aad, &ct)?
                        }
                    }
                };
                writer
                    .write_all(&plain)
                    .map_err(|e| DomainError::Io(e.to_string()))?;
                zeroize_slice(&mut plain);
                chunk_idx += 1;
            }
            writer.flush().map_err(|e| DomainError::Io(e.to_string()))?;
            return Ok(());
        }

        // Tương thích ngược định dạng single-blob cũ
        drop(file);
        let data = fs::read(&path)
            .map_err(|_| DomainError::NotFound(format!("Attachment {attachment_id} not found")))?;
        if data.len() < 12 + 16 {
            return Err(DomainError::Crypto("Corrupted attachment file".to_string()));
        }
        let mut nonce = [0u8; 12];
        nonce.copy_from_slice(&data[0..12]);
        let mut plain = chacha20_poly1305_decrypt(dek, &nonce, AAD_ATTACHMENT, &data[12..])?;
        writer
            .write_all(&plain)
            .map_err(|e| DomainError::Io(e.to_string()))?;
        zeroize_slice(&mut plain);
        writer.flush().map_err(|e| DomainError::Io(e.to_string()))
    }

    /// Giải mã streaming tệp đính kèm trực tiếp ra tệp đích trên đĩa.
    pub fn export_attachment_file(
        &self,
        dek: &[u8; 32],
        attachment_id: &str,
        dst_path: &Path,
    ) -> Result<(), DomainError> {
        // Ghi ra tệp tạm rồi đổi tên: tệp đích không bao giờ chứa dữ liệu dở dang.
        let (tmp_path, out_file) = create_private_temp(dst_path)?;
        let res = self
            .load_attachment_to_writer(dek, attachment_id, BufWriter::new(&out_file))
            .and_then(|()| {
                out_file
                    .sync_all()
                    .map_err(|e| DomainError::Io(e.to_string()))
            });
        drop(out_file);
        let res = res.and_then(|()| {
            fs::rename(&tmp_path, dst_path).map_err(|e| DomainError::Io(e.to_string()))
        });
        if res.is_err() {
            let _ = fs::remove_file(&tmp_path);
        }
        res
    }

    /// Đọc và giải mã tệp đính kèm vào RAM (cho tệp nhỏ).
    pub fn load_attachment(
        &self,
        dek: &[u8; 32],
        attachment_id: &str,
    ) -> Result<Vec<u8>, DomainError> {
        let mut out = Vec::new();
        self.load_attachment_to_writer(dek, attachment_id, &mut out)?;
        Ok(out)
    }

    /// Xóa tệp đính kèm trên đĩa.
    pub fn delete_attachment_file(&self, attachment_id: &str) -> Result<(), DomainError> {
        Self::validate_attachment_id(attachment_id)?;
        let path = Path::new(&self.base_path)
            .join("attachments")
            .join(format!("{attachment_id}.bin"));
        if path.exists() {
            fs::remove_file(&path).map_err(|e| DomainError::Io(e.to_string()))?;
        }
        Ok(())
    }

    /// Tạo cấu trúc đối tượng JSON mặc định chứa toàn bộ các thuộc tính hệ thống.
    pub fn default_settings() -> JsonValue {
        let mut def = JsonValue::new_object();
        def.insert("version", JsonValue::Number(1.0));
        def.insert("theme", JsonValue::String("dark".to_string()));
        // First launch shows Vietnamese; the user's choice is saved over it.
        def.insert("language", JsonValue::String("vi".to_string()));
        def.insert("list_density", JsonValue::String("comfortable".to_string()));
        def.insert("auto_lock_minutes", JsonValue::Number(15.0));
        def.insert("clipboard_clear_seconds", JsonValue::Number(30.0));
        def.insert("clear_clipboard_on_lock", JsonValue::Bool(true));
        def.insert("lock_on_sleep", JsonValue::Bool(true));
        def.insert("close_to_tray", JsonValue::Bool(true));
        def.insert("launch_on_startup", JsonValue::Bool(false));
        def.insert("start_minimized", JsonValue::Bool(false));
        def.insert("biometric_enabled", JsonValue::Bool(false));
        def.insert("browser_bridge_enabled", JsonValue::Bool(true));
        def.insert("ssh_agent_enabled", JsonValue::Bool(false));
        def.insert("ssh_prompt_approval", JsonValue::Bool(true));
        def.insert("cli_access_enabled", JsonValue::Bool(false));
        def.insert("approval_minutes", JsonValue::Number(10.0));
        def.insert("mcp_enabled", JsonValue::Bool(false));
        def.insert("auto_empty_trash", JsonValue::Bool(true));
        def.insert("favicon_fetch_enabled", JsonValue::Bool(false));

        let mut sec = JsonValue::new_object();
        sec.insert("configured", JsonValue::Bool(false));
        def.insert("security", sec);
        def.insert("vaults", JsonValue::new_array());

        def
    }

    /// The interface language and theme the user chose in the desktop app
    /// (`("vi" | "en", "dark" | "light")`), for the browser extension to match.
    pub fn ui_preferences(&self) -> (String, String) {
        let settings =
            JsonValue::parse(&self.load_settings()).unwrap_or_else(|_| JsonValue::new_object());
        (
            settings.get_str_or("language", "vi").to_string(),
            settings.get_str_or("theme", "dark").to_string(),
        )
    }

    /// Đọc cấu hình `settings.json` từ đĩa (hợp nhất với mặc định nếu thiếu trường).
    pub fn load_settings(&self) -> String {
        let path = self.settings_file_path();
        let mut def = Self::default_settings();
        if let Ok(content) = fs::read_to_string(&path) {
            if let Ok(mut parsed) = JsonValue::parse(&content) {
                if let (JsonValue::Object(parsed_entries), JsonValue::Object(ref mut def_entries)) =
                    (&mut parsed, &mut def)
                {
                    for (k, v) in parsed_entries.drain(..) {
                        if k == "security" {
                            if let JsonValue::Object(sec_entries) = v {
                                if let Some(JsonValue::Object(def_sec)) = def_entries
                                    .iter_mut()
                                    .find(|(dk, _)| dk == "security")
                                    .map(|(_, dv)| dv)
                                {
                                    for (sk, sv) in sec_entries {
                                        if let Some(target) =
                                            def_sec.iter_mut().find(|(tdk, _)| tdk == &sk)
                                        {
                                            target.1 = sv;
                                        } else {
                                            def_sec.push((sk, sv));
                                        }
                                    }
                                }
                            }
                        } else if let Some(target) = def_entries.iter_mut().find(|(dk, _)| dk == &k)
                        {
                            target.1 = v;
                        } else {
                            def_entries.push((k, v));
                        }
                    }
                    return def.to_json_string();
                }
                return content;
            }
        }
        def.to_json_string()
    }

    /// Lưu cấu hình `settings.json` xuống đĩa.
    pub fn save_settings(&self, json: &str) -> Result<(), DomainError> {
        let _ = JsonValue::parse(json).map_err(DomainError::Parse)?;
        self.ensure_dirs()?;
        Self::atomic_write(&self.settings_file_path(), json.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_attachment_path_traversal_rejected_and_aad_roundtrip() {
        let dir = std::env::temp_dir().join(format!(
            "svm_vault_file_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let storage = VaultStorage::new(dir.to_string_lossy().to_string());
        let dek = [0x42u8; 32];

        assert!(storage.store_attachment(&dek, "../evil", b"abc").is_err());
        assert!(storage.store_attachment(&dek, "sub/file", b"abc").is_err());
        assert!(storage.load_attachment(&dek, "../evil").is_err());
        assert!(storage.delete_attachment_file("../evil").is_err());

        storage
            .store_attachment(&dek, "att_123-ok", b"hello-aad-bound")
            .unwrap();
        let loaded = storage.load_attachment(&dek, "att_123-ok").unwrap();
        assert_eq!(loaded, b"hello-aad-bound");

        // Nếu đổi tên file đính kèm sang ID khác để đánh tráo (file swap), giải mã phải thất bại do AAD gắn attachment_id
        let src = dir.join("attachments").join("att_123-ok.bin");
        let swapped = dir.join("attachments").join("att_other.bin");
        fs::copy(&src, &swapped).unwrap();
        assert!(storage.load_attachment(&dek, "att_other").is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    fn temp_storage() -> (PathBuf, VaultStorage) {
        let dir = std::env::temp_dir().join(format!("svm_vf_{}", svm_crypto::generate_uuid_v4()));
        let storage = VaultStorage::new(dir.to_string_lossy().to_string());
        (dir, storage)
    }

    #[test]
    fn test_attachment_truncation_detected_and_v1_still_readable() {
        let dek = [0x42u8; 32];
        let (dir, storage) = temp_storage();
        for len in [0usize, 1, 65_535, 65_536, 65_537, 131_072, 200_000] {
            let data: Vec<u8> = (0..len).map(|i| i as u8).collect();
            storage.store_attachment(&dek, "a", &data).unwrap();
            assert_eq!(storage.load_attachment(&dek, "a").unwrap(), data);
        }

        // Cắt còn 2 chunk đầu rồi giả mạo dấu kết thúc
        let path = dir.join("attachments/a.bin");
        let full = fs::read(&path).unwrap();
        let chunk = 4 + 12 + 65_536 + 16;
        let mut cut = full[..8 + 2 * chunk].to_vec();
        cut.extend_from_slice(&0u32.to_le_bytes());
        fs::write(&path, &cut).unwrap();
        assert!(storage.load_attachment(&dek, "a").is_err());

        // Xuất thất bại không được để lại tệp đích hay tệp tạm
        let out = dir.join("out");
        fs::create_dir(&out).unwrap();
        assert!(storage
            .export_attachment_file(&dek, "a", &out.join("x"))
            .is_err());
        assert_eq!(fs::read_dir(&out).unwrap().count(), 0);

        // Tệp SVMA cũ vẫn đọc được
        let nonce = [7u8; 12];
        let ct =
            chacha20_poly1305_encrypt(&dek, &nonce, &build_chunk_aad_with_id("old", 0), b"legacy");
        let mut old = ATTACHMENT_STREAM_MAGIC_V1.to_vec();
        old.extend_from_slice(&65_536u32.to_le_bytes());
        old.extend_from_slice(&(ct.len() as u32).to_le_bytes());
        old.extend_from_slice(&nonce);
        old.extend_from_slice(&ct);
        old.extend_from_slice(&0u32.to_le_bytes());
        fs::write(dir.join("attachments/old.bin"), &old).unwrap();
        assert_eq!(storage.load_attachment(&dek, "old").unwrap(), b"legacy");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_reset_keeps_attachments_in_backup() {
        let (dir, storage) = temp_storage();
        storage
            .store_attachment(&[0x42u8; 32], "a", b"keep me")
            .unwrap();
        fs::write(storage.vault_file_path(), b"vault").unwrap();
        storage.backup_and_reset_vault().unwrap();
        let kept = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .find(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("attachments.abandoned.")
            })
            .expect("attachment backup");
        assert!(kept.path().join("a.bin").exists());
        assert!(!dir.join("attachments").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn test_export_does_not_change_folder_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, _) = temp_storage();
        fs::create_dir_all(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        crate::atomic_write_file(&dir.join("export.csv"), b"x").unwrap();
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o755);
        assert_eq!(mode(&dir.join("export.csv")), 0o600);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn biometric_unlock_works_with_a_store_the_app_provides() {
        #[derive(Debug, Default)]
        struct Memory(std::sync::Mutex<std::collections::HashMap<String, String>>);
        impl SecretStore for Memory {
            fn set(&self, account: &str, secret: &str) -> Result<(), DomainError> {
                self.0.lock().unwrap().insert(account.into(), secret.into());
                Ok(())
            }
            fn get(&self, account: &str) -> Result<String, DomainError> {
                let secret = self.0.lock().unwrap().get(account).cloned();
                secret.ok_or_else(|| DomainError::NotFound("none".into()))
            }
            fn delete(&self, account: &str) -> Result<(), DomainError> {
                self.0.lock().unwrap().remove(account);
                Ok(())
            }
        }
        let (dir, storage) = temp_storage();
        let store = Arc::new(Memory::default());
        let storage = storage.with_secret_store(store.clone());
        let dek = [7u8; 32];
        let header = VaultStorage::create_header(&dek, "pw", "SVM-ABCD-EFGH-JKLM-NPQR");
        storage.save_vault_payload(&header, &dek, "{}").unwrap();
        storage.save_biometric_envelope(&dek).unwrap();
        assert_eq!(storage.unlock_with_biometric().unwrap().1, dek);
        storage.remove_biometric_envelope().unwrap();
        assert!(store.0.lock().unwrap().is_empty());
        assert!(storage.unlock_with_biometric().is_err());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn only_the_last_copies_before_a_sync_are_kept() {
        let (dir, storage) = temp_storage();
        assert!(storage.backup_before_sync().is_err());
        fs::create_dir_all(&dir).unwrap();
        fs::write(storage.vault_file_path(), "vault").unwrap();
        let mut last = PathBuf::new();
        for _ in 0..7 {
            last = storage.backup_before_sync().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        assert_eq!(fs::read_dir(dir.join("backups")).unwrap().count(), 5);
        assert_eq!(fs::read(last).unwrap(), b"vault");
        let _ = fs::remove_dir_all(dir);
    }
}
