//! The core API used by the desktop front-end: a vault context ([`FfiContext`])
//! with typed result payloads.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use svm_bridge::BridgeServer;
use svm_crypto::{
    generate_password as crypto_generate_password, generate_uuid_v4, HybridPublicKey,
};
use svm_domain::{Category, JsonValue, VaultItem, VaultProfile};
use svm_ipc::{channel_address, LocalServer, CLI_CHANNEL};
use svm_ssh_agent::{complete_ssh_item, SshAgentServer};
use svm_storage::VaultStorage;
use svm_totp::generate_totp as totp_generate;
use svm_transfer::{
    export_bundle_sealed_to_file, export_bundle_to_file, is_sealed_backup,
    parse_import_bundle_with_identity, TransferFormat,
};
use svm_vault::VaultService;

use crate::approvals::{ask_ssh_sign, Answer, Approvals};
use crate::context::{
    CoreRuntime, SvmContext, SvmEventCallback, EVENT_ACCESS_CHANGED, EVENT_BRIDGE_STATUS,
    EVENT_ITEMS_CHANGED, EVENT_SETTINGS_CHANGED, EVENT_SSH_STATUS, EVENT_VAULT_LOCKED,
    EVENT_VAULT_UNLOCKED,
};

/// Result payloads returned by [`FfiContext`] methods.
pub mod ffi {
    /// String result payload.
    #[derive(Debug, Clone)]
    pub struct FfiStringResult {
        pub success: bool,
        pub value: String,
        pub error_message: String,
    }

    /// Boolean result payload.
    #[derive(Debug, Clone)]
    pub struct FfiBoolResult {
        pub success: bool,
        pub value: bool,
        pub error_message: String,
    }

    /// TOTP generation result payload.
    #[derive(Debug, Clone)]
    pub struct FfiTotpResult {
        pub success: bool,
        pub code: String,
        pub remaining_seconds: i32,
        pub error_message: String,
    }

    /// Favicon raw bytes payload.
    #[derive(Debug, Clone)]
    pub struct FfiFaviconResult {
        pub success: bool,
        pub data: Vec<u8>,
        pub error_message: String,
    }
}

pub struct FfiContext {
    pub(crate) inner: SvmContext,
}

pub fn create_context(data_dir: &str) -> Box<FfiContext> {
    let dir = if data_dir.trim().is_empty() {
        None
    } else {
        Some(data_dir.to_string())
    };

    let effective_dir = dir
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(svm_storage::resolve_default_data_dir);
    let storage = VaultStorage::new(effective_dir.clone());

    let runtime = CoreRuntime {
        vault_service: VaultService::with_storage(storage),
        ssh_agent: SshAgentServer::new(),
        bridge: BridgeServer::new(effective_dir),
        import_previews: Vec::new(),
        pending_prompts: Vec::new(),
        approvals: Approvals::default(),
        cli_server: LocalServer::default(),
        cli_error: String::new(),
        stopping: false,
    };

    Box::new(FfiContext {
        inner: SvmContext {
            data_dir: dir,
            unlocked: AtomicBool::new(false),
            event_callback: None,
            event_user_data: std::ptr::null_mut(),
            runtime: Mutex::new(runtime),
        },
    })
}

pub fn harden_process() -> bool {
    svm_system::harden_current_process();
    true
}

pub fn is_biometric_available() -> bool {
    svm_system::is_biometric_available()
}

pub fn parse_otpauth(uri: &str) -> ffi::FfiStringResult {
    match svm_totp::parse_otpauth_uri(uri) {
        Ok(cfg) => ffi_str_ok(cfg.to_json().to_json_string()),
        Err(_) => ffi_str_ok("{}".to_string()),
    }
}

pub fn decode_qr_rgba(width: u32, height: u32, rgba_bytes: &[u8]) -> ffi::FfiStringResult {
    match svm_totp::decode_qr_rgba(rgba_bytes, width, height) {
        Ok(content) => ffi_str_ok(content),
        Err(e) => ffi_str_err(e.message()),
    }
}

pub fn generate_password(options_json: &str) -> String {
    crypto_generate_password(options_json)
}

impl FfiContext {
    pub fn set_event_callback(&mut self, callback_ptr: usize, user_data_ptr: usize) {
        if callback_ptr == 0 {
            self.inner.event_callback = None;
            self.inner.event_user_data = std::ptr::null_mut();
        } else {
            let cb: SvmEventCallback = unsafe { std::mem::transmute(callback_ptr) };
            self.inner.event_callback = cb;
            self.inner.event_user_data = user_data_ptr as *mut std::ffi::c_void;
        }
    }

    pub fn is_unlocked(&self) -> bool {
        self.inner.unlocked.load(Ordering::Acquire)
    }

    /// What the last unlock changed in passkey items from before v4, once:
    /// `(merged into an existing login, turned into a login of their own)`.
    pub fn take_passkey_migration(&self) -> Option<(usize, usize)> {
        let mut rt = self.inner.runtime.lock().ok()?;
        rt.vault_service
            .take_migration_report()
            .map(|r| (r.merged, r.converted))
    }

    pub fn list_vaults(&self) -> ffi::FfiStringResult {
        if let Ok(rt) = self.inner.runtime.lock() {
            ffi_str_ok(rt.vault_service.list_vaults_json())
        } else {
            ffi_str_err("Runtime mutex poisoned")
        }
    }

    pub fn create_vault(&mut self, name: &str, password: &str) -> ffi::FfiStringResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_str_err("Runtime mutex poisoned");
        };

        match rt.vault_service.create_vault(name, password) {
            Ok(vault_id) => {
                self.inner.unlocked.store(true, Ordering::Release);
                self.inner.emit_event(EVENT_VAULT_UNLOCKED, "{}");
                ffi_str_ok(vault_id)
            }
            Err(e) => ffi_str_err(e.message()),
        }
    }

    pub fn unlock_vault(&mut self, vault_id: &str, password: &str) -> ffi::FfiBoolResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_bool_err("Runtime mutex poisoned");
        };

        match rt.vault_service.unlock_with_credentials(vault_id, password) {
            Ok(()) => {
                self.inner.unlocked.store(true, Ordering::Release);
                rt.sync_ssh_keys();
                drop(rt);
                self.inner.emit_event(EVENT_VAULT_UNLOCKED, "{}");
                ffi_bool_ok(true)
            }
            Err(e) => ffi_bool_err(e.message()),
        }
    }

    pub fn unlock_biometric(&mut self) -> ffi::FfiBoolResult {
        {
            let Ok(rt) = self.inner.runtime.lock() else {
                return ffi_bool_err("Runtime mutex poisoned");
            };
            if !rt.vault_service.is_biometric_enabled() {
                return ffi_bool_err("Biometric unlock is not enabled");
            }
        }

        // Không giữ mutex runtime trong lúc chờ hộp thoại sinh trắc học của hệ điều hành,
        // tránh deadlock với luồng giao diện (UI thread).
        if !svm_system::authenticate_os_user("Unlock Secure Vault Manager") {
            return ffi_bool_err("Biometric or OS authentication failed or cancelled");
        }

        self.unlock_biometric_verified()
    }

    pub fn unlock_biometric_verified(&mut self) -> ffi::FfiBoolResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_bool_err("Runtime mutex poisoned");
        };

        match rt.vault_service.unlock_biometric_verified() {
            Ok(()) => {
                self.inner.unlocked.store(true, Ordering::Release);
                rt.sync_ssh_keys();
                drop(rt);
                self.inner.emit_event(EVENT_VAULT_UNLOCKED, "{}");
                ffi_bool_ok(true)
            }
            Err(e) => ffi_bool_err(e.message()),
        }
    }

    pub fn lock_vault(&mut self) -> ffi::FfiBoolResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_bool_err("Runtime mutex poisoned");
        };

        rt.vault_service.lock();
        self.inner.unlocked.store(false, Ordering::Release);
        rt.after_lock();
        drop(rt);
        self.inner.emit_event(EVENT_VAULT_LOCKED, "{}");
        ffi_bool_ok(true)
    }

    pub fn change_password(&mut self, old_pass: &str, new_pass: &str) -> ffi::FfiBoolResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_bool_err("Runtime mutex poisoned");
        };

        match rt.vault_service.change_password(old_pass, new_pass) {
            Ok(()) => ffi_bool_ok(true),
            Err(e) => ffi_bool_err(e.message()),
        }
    }

    pub fn rotate_recovery_key(&mut self, password: &str) -> ffi::FfiStringResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_str_err("Runtime mutex poisoned");
        };

        match rt.vault_service.rotate_recovery_key(password) {
            Ok(new_key) => ffi_str_ok(new_key),
            Err(e) => ffi_str_err(e.message()),
        }
    }

    pub fn delete_vault(&mut self, vault_id: &str, password: &str) -> ffi::FfiBoolResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_bool_err("Runtime mutex poisoned");
        };

        match rt.vault_service.delete_vault(vault_id, password) {
            Ok(()) => {
                rt.sync_ssh_keys();
                if !rt.vault_service.is_unlocked() {
                    self.inner.unlocked.store(false, Ordering::Release);
                }
                ffi_bool_ok(true)
            }
            Err(e) => ffi_bool_err(e.message()),
        }
    }

    pub fn rename_vault(&mut self, vault_id: &str, new_name: &str) -> ffi::FfiBoolResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_bool_err("Runtime mutex poisoned");
        };

        match rt.vault_service.rename_vault(vault_id, new_name) {
            Ok(()) => ffi_bool_ok(true),
            Err(e) => ffi_bool_err(e.message()),
        }
    }

    pub fn set_default_vault(&mut self, vault_id: &str) -> ffi::FfiBoolResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_bool_err("Runtime mutex poisoned");
        };

        match rt.vault_service.set_default_vault(vault_id) {
            Ok(()) => ffi_bool_ok(true),
            Err(e) => ffi_bool_err(e.message()),
        }
    }

    pub fn enable_biometric(&mut self, password: &str) -> ffi::FfiBoolResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_bool_err("Runtime mutex poisoned");
        };

        match rt.vault_service.enable_biometric(password) {
            Ok(()) => ffi_bool_ok(true),
            Err(e) => ffi_bool_err(e.message()),
        }
    }

    /// Whether biometric unlock is set up for this vault (its key envelope
    /// exists). Readable while locked, so the lock screen can offer it.
    pub fn is_biometric_enabled(&self) -> bool {
        self.inner
            .runtime
            .lock()
            .is_ok_and(|rt| rt.vault_service.is_biometric_enabled())
    }

    pub fn disable_biometric(&mut self) -> ffi::FfiBoolResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_bool_err("Runtime mutex poisoned");
        };

        match rt.vault_service.disable_biometric() {
            Ok(()) => ffi_bool_ok(true),
            Err(e) => ffi_bool_err(e.message()),
        }
    }

    pub fn report_idle(&mut self, idle_ms: u64) {
        if let Ok(mut rt) = self.inner.runtime.lock() {
            if rt.vault_service.report_idle(idle_ms) {
                self.inner.unlocked.store(false, Ordering::Release);
                rt.after_lock();
                drop(rt);
                self.inner.emit_event(EVENT_VAULT_LOCKED, "{}");
            }
        }
    }

    pub fn reset_vault(&mut self) -> ffi::FfiBoolResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_bool_err("Runtime mutex poisoned");
        };

        match rt.vault_service.reset_vault() {
            Ok(_) => {
                self.inner.unlocked.store(false, Ordering::Release);
                rt.after_lock();
                drop(rt);
                self.inner.emit_event(EVENT_VAULT_LOCKED, "{}");
                ffi_bool_ok(true)
            }
            Err(e) => ffi_bool_err(e.message()),
        }
    }

    // Items
    pub fn list_items(&self, filter_json: &str) -> ffi::FfiStringResult {
        let Ok(rt) = self.inner.runtime.lock() else {
            return ffi_str_err("Runtime mutex poisoned");
        };

        let filter = if filter_json.trim().is_empty() {
            None
        } else {
            Some(filter_json)
        };

        match rt.vault_service.list_items_json(filter) {
            Ok(json) => ffi_str_ok(json),
            Err(e) => ffi_str_err(e.message()),
        }
    }

    pub fn get_item(&self, item_id: &str) -> ffi::FfiStringResult {
        let Ok(rt) = self.inner.runtime.lock() else {
            return ffi_str_err("Runtime mutex poisoned");
        };

        match rt.vault_service.get_item_json(item_id) {
            Ok(json) => ffi_str_ok(json),
            Err(e) => ffi_str_err(e.message()),
        }
    }

    pub fn upsert_item(&mut self, item_json: &str) -> ffi::FfiStringResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_str_err("Runtime mutex poisoned");
        };

        // SSH keys get their public key and fingerprint from the private key.
        let ssh_item = JsonValue::parse(item_json)
            .ok()
            .and_then(|json| VaultItem::from_json(&json))
            .filter(|item| item.category == Category::SshKey);
        let saved = match ssh_item {
            Some(mut item) => {
                complete_ssh_item(&mut item);
                rt.vault_service.upsert_item(item)
            }
            None => rt.vault_service.upsert_item_json(item_json),
        };
        match saved {
            Ok(item_id) => {
                rt.sync_ssh_keys();
                drop(rt);
                self.inner.emit_event(EVENT_ITEMS_CHANGED, "{}");
                ffi_str_ok(item_id)
            }
            Err(e) => ffi_str_err(e.message()),
        }
    }

    pub fn trash_item(&mut self, item_id: &str) -> ffi::FfiBoolResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_bool_err("Runtime mutex poisoned");
        };

        match rt.vault_service.trash_item(item_id) {
            Ok(()) => {
                rt.sync_ssh_keys();
                drop(rt);
                self.inner.emit_event(EVENT_ITEMS_CHANGED, "{}");
                ffi_bool_ok(true)
            }
            Err(e) => ffi_bool_err(e.message()),
        }
    }

    pub fn restore_item(&mut self, item_id: &str) -> ffi::FfiBoolResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_bool_err("Runtime mutex poisoned");
        };

        match rt.vault_service.restore_item(item_id) {
            Ok(()) => {
                rt.sync_ssh_keys();
                drop(rt);
                self.inner.emit_event(EVENT_ITEMS_CHANGED, "{}");
                ffi_bool_ok(true)
            }
            Err(e) => ffi_bool_err(e.message()),
        }
    }

    pub fn purge_item(&mut self, item_id: &str) -> ffi::FfiBoolResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_bool_err("Runtime mutex poisoned");
        };

        match rt.vault_service.purge_item(item_id) {
            Ok(()) => {
                rt.sync_ssh_keys();
                drop(rt);
                self.inner.emit_event(EVENT_ITEMS_CHANGED, "{}");
                ffi_bool_ok(true)
            }
            Err(e) => ffi_bool_err(e.message()),
        }
    }

    pub fn reveal_field(&self, item_id: &str, field_id: &str) -> ffi::FfiStringResult {
        let Ok(rt) = self.inner.runtime.lock() else {
            return ffi_str_err("Runtime mutex poisoned");
        };

        match rt.vault_service.reveal_field(item_id, field_id) {
            Ok(value) => ffi_str_ok(value),
            Err(e) => ffi_str_err(e.message()),
        }
    }

    // History
    pub fn list_history(&self, item_id: &str) -> ffi::FfiStringResult {
        let Ok(rt) = self.inner.runtime.lock() else {
            return ffi_str_err("Runtime mutex poisoned");
        };

        match rt.vault_service.list_history_json(item_id) {
            Ok(json) => ffi_str_ok(json),
            Err(e) => ffi_str_err(e.message()),
        }
    }

    pub fn restore_history(&mut self, item_id: &str, revision: i32) -> ffi::FfiBoolResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_bool_err("Runtime mutex poisoned");
        };

        match rt.vault_service.restore_history(item_id, revision as u32) {
            Ok(()) => {
                rt.sync_ssh_keys();
                drop(rt);
                self.inner.emit_event(EVENT_ITEMS_CHANGED, "{}");
                ffi_bool_ok(true)
            }
            Err(e) => ffi_bool_err(e.message()),
        }
    }

    // Attachments
    pub fn list_attachments(&self, item_id: &str) -> ffi::FfiStringResult {
        let Ok(rt) = self.inner.runtime.lock() else {
            return ffi_str_err("Runtime mutex poisoned");
        };

        match rt.vault_service.list_attachments_json(item_id) {
            Ok(json) => ffi_str_ok(json),
            Err(e) => ffi_str_err(e.message()),
        }
    }

    pub fn add_attachment(&mut self, item_id: &str, src_path: &str) -> ffi::FfiStringResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_str_err("Runtime mutex poisoned");
        };

        match rt.vault_service.add_attachment(item_id, src_path) {
            Ok(meta_json) => {
                drop(rt);
                self.inner.emit_event(EVENT_ITEMS_CHANGED, "{}");
                ffi_str_ok(meta_json)
            }
            Err(e) => ffi_str_err(e.message()),
        }
    }

    pub fn export_attachment(&self, attachment_id: &str, dst_path: &str) -> ffi::FfiBoolResult {
        let Ok(rt) = self.inner.runtime.lock() else {
            return ffi_bool_err("Runtime mutex poisoned");
        };

        match rt.vault_service.export_attachment(attachment_id, dst_path) {
            Ok(()) => ffi_bool_ok(true),
            Err(e) => ffi_bool_err(e.message()),
        }
    }

    pub fn delete_attachment(&mut self, attachment_id: &str) -> ffi::FfiBoolResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_bool_err("Runtime mutex poisoned");
        };

        match rt.vault_service.delete_attachment(attachment_id) {
            Ok(()) => {
                drop(rt);
                self.inner.emit_event(EVENT_ITEMS_CHANGED, "{}");
                ffi_bool_ok(true)
            }
            Err(e) => ffi_bool_err(e.message()),
        }
    }

    // TOTP
    pub fn generate_totp(&self, item_id_or_secret: &str, unix_ts: u64) -> ffi::FfiTotpResult {
        let secret = if let Ok(rt) = self.inner.runtime.lock() {
            rt.vault_service
                .items()
                .iter()
                .find(|it| it.id == item_id_or_secret)
                .map(|it| it.totp_secret.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| item_id_or_secret.to_string())
        } else {
            item_id_or_secret.to_string()
        };

        let (code, rem) = totp_generate(&secret, unix_ts);
        ffi::FfiTotpResult {
            success: !code.is_empty(),
            code,
            remaining_seconds: rem as i32,
            error_message: String::new(),
        }
    }

    // Import & Export
    pub fn import_preview(
        &self,
        format: i32,
        file_path: &str,
        password: &str,
    ) -> ffi::FfiStringResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_str_err("Runtime mutex poisoned");
        };

        if !rt.vault_service.is_unlocked() {
            return ffi_str_err("Vault is locked");
        }
        let Some(tf) = TransferFormat::from_code(format) else {
            return ffi_str_err(
                "Only .svm backups and JSON exports of Secure Vault Manager are supported",
            );
        };
        // Bản sao lưu niêm phong cho khóa hậu lượng tử của kho này: mở bằng khóa định danh.
        let identity = if file_is_sealed_backup(file_path) {
            match rt.vault_service.pq_identity() {
                Ok(sk) => Some(sk),
                Err(e) => return ffi_str_err(e.message()),
            }
        } else {
            None
        };
        match parse_import_bundle_with_identity(tf, file_path, password, identity.as_ref()) {
            Ok(bundle) => {
                let preview_id = format!("prev-{}", generate_uuid_v4());
                let count = bundle.items.len();
                let vaults_count = bundle.vaults.len();
                rt.clear_import_previews();
                rt.import_previews.push((preview_id.clone(), bundle));

                let mut obj = JsonValue::new_object();
                obj.insert("preview_id", JsonValue::String(preview_id));
                obj.insert("items_count", JsonValue::Number(count as f64));
                obj.insert("vaults_count", JsonValue::Number(vaults_count as f64));
                ffi_str_ok(obj.to_json_string())
            }
            Err(e) => ffi_str_err(e.message()),
        }
    }

    pub fn import_execute(&mut self, preview_id: &str) -> ffi::FfiStringResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_str_err("Runtime mutex poisoned");
        };

        let pos = rt
            .import_previews
            .iter()
            .position(|(id, _)| id == preview_id);
        let Some(idx) = pos else {
            return ffi_str_err("Import preview session not found or expired");
        };

        let (_, bundle) = rt.import_previews.remove(idx);
        let mut vault_id_map: HashMap<String, String> = HashMap::new();
        let created_vaults = !bundle.vaults.is_empty();
        for vp in bundle.vaults {
            let old_id = vp.id.clone();
            if let Ok(target_id) = rt.vault_service.ensure_imported_vault(vp) {
                vault_id_map.insert(old_id, target_id);
            }
        }

        let mut imported = 0usize;
        let mut failed = 0usize;
        let default_vid = rt.vault_service.default_vault_id();

        for mut item in bundle.items {
            if let Some(mapped) = vault_id_map.get(&item.vault_id) {
                item.vault_id = mapped.clone();
            } else if !item.vault_id.trim().is_empty()
                && rt
                    .vault_service
                    .vaults()
                    .iter()
                    .all(|v| v.id != item.vault_id)
            {
                // Tương thích ngược với tệp backup cũ không lưu metadata `vaults`:
                // đưa các mục mồ côi về vault mặc định để không bị ẩn khỏi giao diện.
                item.vault_id = default_vid.clone();
            }
            complete_ssh_item(&mut item);
            match rt.vault_service.upsert_item(item) {
                Ok(_) => imported += 1,
                Err(_) => failed += 1,
            }
        }

        if imported > 0 || created_vaults {
            let is_unlocked = rt.vault_service.is_unlocked();
            let items = rt.vault_service.items();
            let ssh_prompt = rt.vault_service.ssh_prompt_approval();
            rt.ssh_agent.sync_keys(is_unlocked, items, ssh_prompt);
            drop(rt);
            self.inner
                .emit_event(EVENT_ITEMS_CHANGED, "{\"action\":\"import\"}");
        }

        let mut obj = JsonValue::new_object();
        obj.insert("imported", JsonValue::Number(imported as f64));
        obj.insert("failed", JsonValue::Number(failed as f64));
        ffi_str_ok(obj.to_json_string())
    }

    /// Khóa công khai hậu lượng tử (X25519 + ML-KEM-768) của kho để người khác gửi bản sao lưu
    /// niêm phong. JSON: `{"publicKey","fingerprint","algorithm"}`.
    pub fn get_pq_public_key(&self) -> ffi::FfiStringResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_str_err("Runtime mutex poisoned");
        };
        if !rt.vault_service.is_unlocked() {
            return ffi_str_err("Vault is locked");
        }
        match rt.vault_service.pq_public_key() {
            Ok(pk) => ffi_str_ok(pq_public_key_json(&pk)),
            Err(e) => ffi_str_err(e.message()),
        }
    }

    /// Xuất các mục (lọc theo `vault_ids`, rỗng = tất cả) thành bản sao lưu niêm phong cho
    /// khóa công khai hậu lượng tử của người nhận (`svmpq1:...`).
    pub fn export_vault_sealed(
        &self,
        file_path: &str,
        recipient_public_key: &str,
        vault_ids: &[String],
    ) -> ffi::FfiBoolResult {
        let recipient = match HybridPublicKey::from_text(recipient_public_key) {
            Ok(pk) => pk,
            Err(e) => return ffi_bool_err(e.message()),
        };
        let Ok(rt) = self.inner.runtime.lock() else {
            return ffi_bool_err("Runtime mutex poisoned");
        };
        if !rt.vault_service.is_unlocked() {
            return ffi_bool_err("Vault is locked");
        }
        let vaults: Vec<VaultProfile> = rt
            .vault_service
            .vaults()
            .iter()
            .filter(|v| vault_ids.is_empty() || vault_ids.iter().any(|id| id == &v.id))
            .cloned()
            .collect();
        let items: Vec<VaultItem> = rt
            .vault_service
            .items()
            .iter()
            .filter(|it| vault_ids.is_empty() || vault_ids.iter().any(|v| v == &it.vault_id))
            .cloned()
            .collect();
        match export_bundle_sealed_to_file(&items, &vaults, &recipient, file_path) {
            Ok(()) => ffi_bool_ok(true),
            Err(e) => ffi_bool_err(e.message()),
        }
    }

    /// Exports items from the unlocked vaults matching `vault_ids` (or all vaults if empty).
    pub fn export_vault_filtered(
        &self,
        format: i32,
        file_path: &str,
        password: &str,
        vault_ids: &[String],
    ) -> ffi::FfiBoolResult {
        let Ok(rt) = self.inner.runtime.lock() else {
            return ffi_bool_err("Runtime mutex poisoned");
        };

        if !rt.vault_service.is_unlocked() {
            return ffi_bool_err("Vault is locked");
        }
        let Some(tf) = TransferFormat::from_code(format) else {
            return ffi_bool_err(
                "Only .svm backups and JSON exports of Secure Vault Manager are supported",
            );
        };
        let vaults: Vec<VaultProfile> = rt
            .vault_service
            .vaults()
            .iter()
            .filter(|v| vault_ids.is_empty() || vault_ids.iter().any(|id| id == &v.id))
            .cloned()
            .collect();
        let items: Vec<VaultItem> = if vault_ids.is_empty() {
            rt.vault_service.items().to_vec()
        } else {
            rt.vault_service
                .items()
                .iter()
                .filter(|it| vault_ids.iter().any(|vid| vid == &it.vault_id))
                .cloned()
                .collect()
        };
        match export_bundle_to_file(tf, &items, &vaults, file_path, password) {
            Ok(()) => ffi_bool_ok(true),
            Err(e) => ffi_bool_err(e.message()),
        }
    }

    // SSH
    pub fn start_ssh_agent(&mut self) -> ffi::FfiBoolResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_bool_err("Runtime mutex poisoned");
        };

        let ctx_raw = &self.inner as *const SvmContext as usize;
        rt.ssh_agent
            .set_approval_callback(move |request| ask_ssh_sign(ctx_raw, request));
        rt.ssh_agent.sync_keys(
            rt.vault_service.is_unlocked(),
            rt.vault_service.items(),
            rt.vault_service.ssh_prompt_approval(),
        );
        let started = rt.ssh_agent.start();
        self.inner
            .emit_event(EVENT_SSH_STATUS, &format!("{{\"running\":{started}}}"));
        if started {
            ffi_bool_ok(true)
        } else {
            ffi_bool_err("The SSH agent could not start")
        }
    }

    pub fn stop_ssh_agent(&mut self) -> ffi::FfiBoolResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_bool_err("Runtime mutex poisoned");
        };

        let stopping = rt.begin_stop_ssh();
        drop(rt);
        stopping.wait();
        self.inner
            .emit_event(EVENT_SSH_STATUS, "{\"running\":false}");
        ffi_bool_ok(true)
    }

    /// Mở kênh cho `svm-cli` và MCP.
    pub fn start_cli_channel(&mut self) -> ffi::FfiBoolResult {
        self.start_cli_channel_at(&channel_address(CLI_CHANNEL))
    }

    pub(crate) fn start_cli_channel_at(&mut self, address: &str) -> ffi::FfiBoolResult {
        let ctx_raw = &self.inner as *const SvmContext as usize;
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_bool_err("Runtime mutex poisoned");
        };
        rt.stopping = false;
        let started = rt.cli_server.start(address, move |stream, peer| {
            crate::cli_requests::serve(ctx_raw, stream, peer);
        });
        rt.cli_error = started
            .as_ref()
            .err()
            .map(ToString::to_string)
            .unwrap_or_default();
        drop(rt);
        self.inner.emit_event(EVENT_ACCESS_CHANGED, "{}");
        match started {
            Ok(()) => ffi_bool_ok(true),
            Err(e) => ffi_bool_err(e),
        }
    }

    /// Đóng kênh cho `svm-cli`; các yêu cầu đang chờ bị từ chối.
    pub fn stop_cli_channel(&mut self) -> ffi::FfiBoolResult {
        let stopping = {
            let Ok(mut rt) = self.inner.runtime.lock() else {
                return ffi_bool_err("Runtime mutex poisoned");
            };
            rt.approvals.revoke("");
            rt.begin_stop_cli()
        };
        stopping.wait();
        if let Ok(mut rt) = self.inner.runtime.lock() {
            rt.stopping = false;
        }
        self.inner.emit_event(EVENT_ACCESS_CHANGED, "{}");
        ffi_bool_ok(true)
    }

    /// Trạng thái kênh CLI, các quyền đang cấp và nhật ký truy cập.
    pub fn access_status(&self) -> ffi::FfiStringResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_str_err("Runtime mutex poisoned");
        };
        let mut out = JsonValue::new_object();
        out.insert("running", JsonValue::Bool(rt.cli_server.is_running()));
        out.insert("error", JsonValue::String(rt.cli_error.clone()));
        rt.approvals.write_json(&mut out);
        ffi_str_ok(out.to_json_string())
    }

    /// Thu hồi một quyền đã cấp, hoặc tất cả khi `grant_id` rỗng.
    pub fn revoke_access(&mut self, grant_id: &str) {
        if let Ok(mut rt) = self.inner.runtime.lock() {
            rt.approvals.revoke(grant_id);
        }
        self.inner.emit_event(EVENT_ACCESS_CHANGED, "{}");
    }

    pub fn ssh_agent_status(&self) -> ffi::FfiStringResult {
        let Ok(rt) = self.inner.runtime.lock() else {
            return ffi_str_err("Runtime mutex poisoned");
        };

        ffi_str_ok(rt.ssh_agent.status_json())
    }

    // Bridge
    pub fn start_bridge(&mut self) -> ffi::FfiBoolResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_bool_err("Runtime mutex poisoned");
        };

        let ctx_raw = &self.inner as *const SvmContext as usize;
        rt.bridge.start(move |req_json| {
            crate::browser_requests::dispatch_bridge_request(ctx_raw, req_json)
        });
        self.inner
            .emit_event(EVENT_BRIDGE_STATUS, "{\"listening\":true}");
        ffi_bool_ok(true)
    }

    pub fn stop_bridge(&mut self) -> ffi::FfiBoolResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_bool_err("Runtime mutex poisoned");
        };

        let stopping = rt.bridge.begin_stop();
        drop(rt);
        stopping.wait();
        self.inner
            .emit_event(EVENT_BRIDGE_STATUS, "{\"listening\":false}");
        ffi_bool_ok(true)
    }

    pub fn bridge_clients_list(&self) -> ffi::FfiStringResult {
        let Ok(rt) = self.inner.runtime.lock() else {
            return ffi_str_err("Runtime mutex poisoned");
        };

        ffi_str_ok(rt.bridge.list_clients_json())
    }

    pub fn native_host_install(&self) -> ffi::FfiBoolResult {
        let Ok(rt) = self.inner.runtime.lock() else {
            return ffi_bool_err("Runtime mutex poisoned");
        };

        let dir = &rt.vault_service.storage().base_path;
        match rt.bridge.install_manifests(dir) {
            Ok(_) => ffi_bool_ok(true),
            Err(e) => ffi_bool_err(e.message()),
        }
    }

    // Settings
    pub fn get_settings(&self) -> ffi::FfiStringResult {
        let Ok(rt) = self.inner.runtime.lock() else {
            return ffi_str_err("Runtime mutex poisoned");
        };

        let text = rt.vault_service.storage().load_settings();
        let Some(mut settings) = JsonValue::parse(&text)
            .ok()
            .filter(|_| rt.vault_service.is_unlocked())
        else {
            return ffi_str_ok(text);
        };
        // Giá trị thật nằm trong phần mã hóa của kho.
        settings.insert(
            "ssh_prompt_approval",
            JsonValue::Bool(rt.vault_service.ssh_prompt_approval()),
        );
        ffi_str_ok(settings.to_json_string())
    }

    pub fn save_settings(&mut self, settings_json: &str) -> ffi::FfiBoolResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_bool_err("Runtime mutex poisoned");
        };

        let ssh_prompt = JsonValue::parse(settings_json)
            .ok()
            .and_then(|s| s.get("ssh_prompt_approval")?.as_bool());
        if let Some(ask) = ssh_prompt {
            if rt.vault_service.is_unlocked() && ask != rt.vault_service.ssh_prompt_approval() {
                if let Err(e) = rt.vault_service.set_ssh_prompt_approval(ask) {
                    return ffi_bool_err(e.message());
                }
            }
        }
        rt.vault_service.apply_settings_json(settings_json);
        let is_unlocked = rt.vault_service.is_unlocked();
        let items = rt.vault_service.items();
        let ssh_prompt = rt.vault_service.ssh_prompt_approval();
        rt.ssh_agent.sync_keys(is_unlocked, items, ssh_prompt);
        if let Err(e) = rt.vault_service.storage().save_settings(settings_json) {
            return ffi_bool_err(e.message());
        }
        drop(rt);
        self.inner.emit_event(EVENT_SETTINGS_CHANGED, settings_json);
        ffi_bool_ok(true)
    }

    /// Tải favicon của `domain`. Chặn cho tới khi tải xong: nơi gọi có khóa bao quanh
    /// `FfiContext` phải dùng [`FfiContext::favicon_request`] rồi tải sau khi nhả khóa.
    pub fn fetch_favicon(&self, domain: &str) -> ffi::FfiFaviconResult {
        match self.favicon_request(domain) {
            Ok(request) => match request.fetch() {
                Some(data) => ffi::FfiFaviconResult {
                    success: true,
                    data,
                    error_message: String::new(),
                },
                None => ffi_fav_err("Favicon not found"),
            },
            Err(message) => ffi_fav_err(message),
        }
    }

    /// Kiểm tra cài đặt và tên miền, chưa đọc đĩa hay truy cập mạng.
    pub fn favicon_request(&self, domain: &str) -> Result<crate::FaviconRequest, &'static str> {
        let Ok(rt) = self.inner.runtime.lock() else {
            return Err("Runtime mutex poisoned");
        };
        if !rt.vault_service.favicon_fetch_enabled() {
            return Err("Favicon fetching disabled");
        }
        let host =
            crate::browser_requests::normalize_favicon_domain(domain).ok_or("Invalid domain")?;
        let base_path = &rt.vault_service.storage().base_path;
        Ok(crate::FaviconRequest::new(
            host,
            std::path::Path::new(base_path).join("favicons"),
        ))
    }

    /// Trả lời một câu hỏi phê duyệt; `remember` nhớ câu đồng ý trong số phút đã cài đặt.
    pub fn prompt_respond(
        &mut self,
        request_id: &str,
        approved: bool,
        remember: bool,
    ) -> ffi::FfiBoolResult {
        let Ok(rt) = self.inner.runtime.lock() else {
            return ffi_bool_err("Runtime mutex poisoned");
        };

        let found = rt
            .pending_prompts
            .iter()
            .find(|(id, _)| id == request_id)
            .map(|(_, waiter)| std::sync::Arc::clone(waiter));

        if let Some(waiter) = found {
            let (lock, cvar) = &*waiter;
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            *guard = Some(Answer { approved, remember });
            cvar.notify_all();
            ffi_bool_ok(true)
        } else {
            ffi_bool_err("Prompt request not found or timed out")
        }
    }
}

fn ffi_str_ok(val: String) -> ffi::FfiStringResult {
    ffi::FfiStringResult {
        success: true,
        value: val,
        error_message: String::new(),
    }
}

fn ffi_str_err(msg: impl ToString) -> ffi::FfiStringResult {
    ffi::FfiStringResult {
        success: false,
        value: String::new(),
        error_message: msg.to_string(),
    }
}

fn ffi_bool_ok(val: bool) -> ffi::FfiBoolResult {
    ffi::FfiBoolResult {
        success: true,
        value: val,
        error_message: String::new(),
    }
}

fn ffi_bool_err(msg: impl ToString) -> ffi::FfiBoolResult {
    ffi::FfiBoolResult {
        success: false,
        value: false,
        error_message: msg.to_string(),
    }
}

fn ffi_fav_err(msg: impl ToString) -> ffi::FfiFaviconResult {
    ffi::FfiFaviconResult {
        success: false,
        data: Vec::new(),
        error_message: msg.to_string(),
    }
}

/// Đọc 4 byte đầu để nhận diện bản sao lưu niêm phong `SVH1`.
fn file_is_sealed_backup(path: &str) -> bool {
    use std::io::Read as _;
    let mut head = [0u8; 4];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut head))
        .map(|_| is_sealed_backup(&head))
        .unwrap_or(false)
}

/// JSON mô tả khóa công khai hậu lượng tử dùng chung cho desktop và CLI.
pub fn pq_public_key_json(pk: &HybridPublicKey) -> String {
    let mut obj = JsonValue::new_object();
    obj.insert("publicKey", JsonValue::String(pk.to_text()));
    obj.insert("fingerprint", JsonValue::String(pk.fingerprint_hex()));
    obj.insert(
        "algorithm",
        JsonValue::String("X25519+ML-KEM-768".to_string()),
    );
    obj.to_json_string()
}
