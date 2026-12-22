//! Thin, thread-safe handle on the Rust core.
//!
//! Links `svm-core` directly and calls its `FfiContext` methods, which speak
//! the JSON contract in docs/04. FFI Contract.md. Calls that may run a KDF (unlock, create, change password) take
//! the lock briefly, so views run them on the background executor.

use std::{
    ffi::{c_char, c_void, CStr},
    sync::{Arc, Mutex, MutexGuard, OnceLock},
};

use futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};
use gpui_kit::SharedString;
use svm_core::{FaviconRequest, FfiContext};
use svm_domain::{JsonValue, VaultItem, VaultProfile};

use crate::i18n::tr_args;

/// Events the core pushes, possibly from its own worker threads.
#[derive(Clone, Debug)]
pub enum CoreEvent {
    VaultLocked,
    VaultUnlocked,
    ItemsChanged,
    /// Another program asks to use the vault; answer with
    /// [`Core::prompt_respond`] in time or the core denies it.
    Prompt(PromptRequest),
    /// The core gave up waiting on a prompt (timeout).
    PromptCancelled(String),
    /// Browser bridge / SSH agent state or connected clients changed.
    ServicesChanged,
    SettingsChanged,
    /// A command line tool needs the vault, which is locked.
    UnlockRequested,
    /// The browser extension's popup asked to copy a value (see
    /// [`ClipboardRequest`]).
    ClipboardCopy(ClipboardRequest),
    Other,
}

/// A value the extension popup wants on the clipboard. The popup closes right
/// after copying and so cannot clear it; the app copies it instead and wipes
/// sensitive values after the clipboard timeout.
#[derive(Clone)]
pub struct ClipboardRequest {
    pub value: String,
    pub sensitive: bool,
}

impl std::fmt::Debug for ClipboardRequest {
    // Never print the value (it is usually a password or 2FA code).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClipboardRequest")
            .field("sensitive", &self.sensitive)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug)]
pub struct PromptRequest {
    pub request_id: String,
    /// `ssh_sign`, `cli_access`, `purge_item`, `delete_vault`, `mcp_access`, `mcp_run`
    /// or `mcp_save`.
    pub kind: String,
    /// What the core knows about the request; see `svm-core`'s `approvals.rs`.
    details: JsonValue,
}

impl PromptRequest {
    pub fn detail(&self, key: &str) -> &str {
        self.details.get_str_or(key, "")
    }

    #[cfg(test)]
    pub fn for_test(payload: &str) -> Self {
        match CoreEvent::from_raw(4, payload) {
            CoreEvent::Prompt(request) => request,
            other => panic!("not a prompt: {other:?}"),
        }
    }

    /// For how many minutes the answer can be remembered; 0 when it cannot.
    pub fn remember_minutes(&self) -> i64 {
        self.details.get_i64_or("remember_minutes", 0)
    }
}

/// A permission another program has right now.
#[derive(Clone, Debug)]
pub struct AccessGrant {
    pub id: String,
    pub label: String,
    /// 0 when it lasts until the vault is locked.
    pub minutes_left: i64,
}

/// One use of the vault by another program.
#[derive(Clone, Debug)]
pub struct AccessRecord {
    pub at_ms: i64,
    pub who: String,
    pub what: String,
    pub allowed: bool,
}

/// State of the channel for command line tools, and who used the vault.
#[derive(Clone, Debug, Default)]
pub struct AccessStatus {
    pub running: bool,
    pub error: String,
    pub grants: Vec<AccessGrant>,
    pub activity: Vec<AccessRecord>,
}

impl CoreEvent {
    fn from_raw(kind: i32, payload: &str) -> Self {
        // Kinds mirror svm-core's EVENT_* constants.
        let json = || JsonValue::parse(payload).unwrap_or_else(|_| JsonValue::new_object());
        match kind {
            1 => Self::VaultLocked,
            2 => Self::VaultUnlocked,
            3 => Self::ItemsChanged,
            4 => {
                let json = json();
                let request_id = json.get_str_or("request_id", "").to_string();
                if request_id.is_empty() {
                    return Self::Other;
                }
                Self::Prompt(PromptRequest {
                    request_id,
                    kind: json.get_str_or("kind", "").to_string(),
                    details: json,
                })
            }
            5 => Self::PromptCancelled(json().get_str_or("request_id", "").to_string()),
            7 | 8 | 10 | 14 => Self::ServicesChanged,
            11 => Self::SettingsChanged,
            12 => {
                let json = json();
                let value = json.get_str_or("value", "").to_string();
                if value.is_empty() {
                    return Self::Other;
                }
                Self::ClipboardCopy(ClipboardRequest {
                    value,
                    sensitive: json.get_bool_or("sensitive", true),
                })
            }
            13 => Self::UnlockRequested,
            _ => Self::Other,
        }
    }
}

static EVENTS: OnceLock<UnboundedSender<CoreEvent>> = OnceLock::new();

unsafe extern "C" fn on_core_event(kind: i32, payload: *const c_char, _user_data: *mut c_void) {
    let payload = if payload.is_null() {
        String::new()
    } else {
        // SAFETY: the core passes a NUL-terminated UTF-8 string that stays
        // valid for the duration of the callback.
        unsafe { CStr::from_ptr(payload) }
            .to_string_lossy()
            .into_owned()
    };
    if let Some(tx) = EVENTS.get() {
        let _ = tx.unbounded_send(CoreEvent::from_raw(kind, &payload));
    }
}

pub type CoreResult<T> = Result<T, String>;

/// Vault id the core reserves for recovery-key unlocks
/// (`VaultService::unlock_with_credentials`).
const RECOVERY_UNLOCK_MODE: &str = "__recovery__";

#[derive(Clone)]
pub struct Core {
    ctx: Arc<Mutex<Box<FfiContext>>>,
}

pub struct VaultList {
    pub configured: bool,
    pub vaults: Vec<VaultProfile>,
}

impl Core {
    /// Opens the core on the default data directory and returns the receiver
    /// of its events. Call once per process.
    pub fn open() -> (Self, UnboundedReceiver<CoreEvent>) {
        svm_core::harden_process();
        let (tx, rx) = unbounded();
        let _ = EVENTS.set(tx);
        let mut ctx = svm_core::create_context("");
        let callback: unsafe extern "C" fn(i32, *const c_char, *mut c_void) = on_core_event;
        ctx.set_event_callback(callback as usize, 0);
        (
            Self {
                ctx: Arc::new(Mutex::new(ctx)),
            },
            rx,
        )
    }

    /// A core on its own data directory, so tests never touch the user's vaults.
    #[cfg(test)]
    pub fn open_at(dir: &std::path::Path) -> Self {
        Self {
            ctx: Arc::new(Mutex::new(svm_core::create_context(&dir.to_string_lossy()))),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Box<FfiContext>> {
        self.ctx
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Keeps the core busy, as an unlock does while it checks the password.
    #[cfg(test)]
    pub fn hold_for(&self, time: std::time::Duration) {
        let _guard = self.lock();
        std::thread::sleep(time);
    }

    pub fn is_biometric_available() -> bool {
        svm_core::is_biometric_available()
    }

    pub fn is_unlocked(&self) -> bool {
        self.lock().is_unlocked()
    }

    pub fn list_vaults(&self) -> VaultList {
        let res = self.lock().list_vaults();
        let json = res
            .success
            .then(|| JsonValue::parse(&res.value).ok())
            .flatten();
        let Some(json) = json else {
            return VaultList {
                configured: false,
                vaults: Vec::new(),
            };
        };
        VaultList {
            configured: json.get_bool_or("configured", false),
            vaults: json
                .get("vaults")
                .and_then(JsonValue::as_array)
                .map(|arr| arr.iter().filter_map(VaultProfile::from_json).collect())
                .unwrap_or_default(),
        }
    }

    /// First-run setup: creates the primary vault and leaves it unlocked.
    pub fn create_initial_vault(
        &self,
        name: &str,
        password: &str,
        recovery_key: &str,
    ) -> CoreResult<String> {
        let mut meta = JsonValue::new_object();
        meta.insert("id", JsonValue::String("personal".into()));
        meta.insert("name", JsonValue::String(name.into()));
        meta.insert("iconName", JsonValue::String("vault_personal".into()));
        meta.insert(
            "description",
            JsonValue::String("Primary personal credentials & logins".into()),
        );
        meta.insert("isDefault", JsonValue::Bool(true));
        meta.insert("initialSetup", JsonValue::Bool(true));
        meta.insert("recoveryKey", JsonValue::String(recovery_key.into()));
        let res = self.lock().create_vault(&meta.to_json_string(), password);
        if res.success {
            Ok(res.value)
        } else {
            Err(res.error_message)
        }
    }

    /// Unlocks with the master password.
    pub fn unlock(&self, vault_id: &str, secret: &str) -> CoreResult<()> {
        bool_result(self.lock().unlock_vault(vault_id, secret))
    }

    /// Recovers access with the emergency recovery key and sets a new master
    /// password (the core re-wraps the vault key under it).
    pub fn unlock_with_recovery(&self, recovery_key: &str, new_password: &str) -> CoreResult<()> {
        let mut payload = JsonValue::new_object();
        payload.insert("recoveryKey", JsonValue::String(recovery_key.into()));
        payload.insert("newPassword", JsonValue::String(new_password.into()));
        bool_result(
            self.lock()
                .unlock_vault(RECOVERY_UNLOCK_MODE, &payload.to_json_string()),
        )
    }

    /// Passkey items from before v4 the last unlock turned into logins, once:
    /// `(merged into an existing login, turned into a login of their own)`.
    pub fn take_passkey_migration(&self) -> Option<(usize, usize)> {
        self.lock().take_passkey_migration()
    }

    pub fn unlock_biometric(&self) -> CoreResult<()> {
        if !self.is_biometric_enabled() {
            return Err("Biometric unlock is not enabled".into());
        }
        // Không giữ mutex `self.ctx` khi gọi Windows Hello / OS auth,
        // vì LockScreen::render() trên UI thread cũng gọi `is_biometric_enabled()`.
        if !svm_core::authenticate_os_user("Unlock Secure Vault Manager") {
            return Err("Biometric or OS authentication failed or cancelled".into());
        }
        bool_result(self.lock().unlock_biometric_verified())
    }

    pub fn enable_biometric(&self, password: &str) -> CoreResult<()> {
        bool_result(self.lock().enable_biometric(password))
    }

    pub fn lock_vault(&self) -> CoreResult<()> {
        bool_result(self.lock().lock_vault())
    }

    pub fn report_idle(&self, idle_ms: u64) {
        self.lock().report_idle(idle_ms);
    }

    /// Lists every item of `vault_id` (trashed included) as summaries: the
    /// secrets are not part of a summary, see [`Core::get_item`].
    pub fn list_items(&self, vault_id: &str) -> CoreResult<Vec<VaultItem>> {
        let mut filter = JsonValue::new_object();
        filter.insert("vaultId", JsonValue::String(vault_id.into()));
        filter.insert("includeTrashed", JsonValue::Bool(true));
        filter.insert("includeIcons", JsonValue::Bool(true));
        let res = self.lock().list_items(&filter.to_json_string());
        if !res.success {
            return Err(res.error_message);
        }
        let json = JsonValue::parse(&res.value)?;
        Ok(json
            .get("items")
            .and_then(JsonValue::as_array)
            .map(|arr| arr.iter().filter_map(VaultItem::from_json).collect())
            .unwrap_or_default())
    }

    pub fn get_item(&self, item_id: &str) -> CoreResult<VaultItem> {
        let res = self.lock().get_item(item_id);
        if !res.success {
            return Err(res.error_message);
        }
        let json = JsonValue::parse(&res.value)?;
        VaultItem::from_json(&json).ok_or_else(|| "Malformed item".to_string())
    }

    /// Creates or updates an item and returns its id.
    pub fn upsert_item(&self, item: &VaultItem) -> CoreResult<String> {
        let res = self.lock().upsert_item(&item.to_json().to_json_string());
        if res.success {
            Ok(res.value)
        } else {
            Err(res.error_message)
        }
    }

    pub fn trash_item(&self, item_id: &str) -> CoreResult<()> {
        bool_result(self.lock().trash_item(item_id))
    }

    pub fn restore_item(&self, item_id: &str) -> CoreResult<()> {
        bool_result(self.lock().restore_item(item_id))
    }

    pub fn purge_item(&self, item_id: &str) -> CoreResult<()> {
        bool_result(self.lock().purge_item(item_id))
    }

    /// Returns the current code, the seconds it stays valid, and how long codes last.
    pub fn totp(&self, item_id_or_secret: &str, unix_ts: u64) -> Option<(String, i32, i32)> {
        let res = self.lock().generate_totp(item_id_or_secret, unix_ts);
        res.success
            .then_some((res.code, res.remaining_seconds, res.period_seconds))
    }

    pub fn settings(&self) -> JsonValue {
        let res = self.lock().get_settings();
        if res.success {
            JsonValue::parse(&res.value).unwrap_or_else(|_| JsonValue::new_object())
        } else {
            JsonValue::new_object()
        }
    }

    pub fn save_settings(&self, settings: &JsonValue) -> CoreResult<()> {
        bool_result(self.lock().save_settings(&settings.to_json_string()))
    }

    // ── Vault management ───────────────────────────────────────────────

    /// Creates an additional vault (the session must be unlocked).
    pub fn create_vault(&self, name: &str, icon: &str, description: &str) -> CoreResult<String> {
        // Name the vault `vault_<ms>`: without an id the
        // core ignores the rest of the metadata (icon, description).
        let millis = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or_default();
        let mut meta = JsonValue::new_object();
        meta.insert("id", JsonValue::String(format!("vault_{millis}")));
        meta.insert("name", JsonValue::String(name.into()));
        meta.insert("iconName", JsonValue::String(icon.into()));
        meta.insert("description", JsonValue::String(description.into()));
        meta.insert("isDefault", JsonValue::Bool(false));
        meta.insert("createdAt", JsonValue::Number(millis as f64));
        meta.insert("initialSetup", JsonValue::Bool(false));
        string_result(self.lock().create_vault(&meta.to_json_string(), ""))
    }

    /// Renames a vault and updates its icon and description.
    pub fn update_vault(
        &self,
        vault_id: &str,
        name: &str,
        icon: &str,
        description: &str,
    ) -> CoreResult<()> {
        let mut meta = JsonValue::new_object();
        meta.insert("name", JsonValue::String(name.into()));
        meta.insert("iconName", JsonValue::String(icon.into()));
        meta.insert("description", JsonValue::String(description.into()));
        bool_result(self.lock().rename_vault(vault_id, &meta.to_json_string()))
    }

    pub fn delete_vault(&self, vault_id: &str) -> CoreResult<()> {
        bool_result(self.lock().delete_vault(vault_id, ""))
    }

    pub fn set_default_vault(&self, vault_id: &str) -> CoreResult<()> {
        bool_result(self.lock().set_default_vault(vault_id))
    }

    /// Erases every vault and returns the core to its first-run state.
    pub fn reset_vault(&self) -> CoreResult<()> {
        bool_result(self.lock().reset_vault())
    }

    pub fn change_password(&self, old: &str, new: &str) -> CoreResult<()> {
        bool_result(self.lock().change_password(old, new))
    }

    /// Replaces the emergency recovery key and returns the new one.
    pub fn rotate_recovery_key(&self, password: &str) -> CoreResult<String> {
        string_result(self.lock().rotate_recovery_key(password))
    }

    /// Whether the user turned biometric unlock on (see Settings → Security).
    pub fn is_biometric_enabled(&self) -> bool {
        self.lock().is_biometric_enabled()
    }

    pub fn disable_biometric(&self) -> CoreResult<()> {
        bool_result(self.lock().disable_biometric())
    }

    // ── Items: extras ──────────────────────────────────────────────────

    /// Purges every trashed item.
    pub fn empty_trash(&self) -> CoreResult<()> {
        bool_result(self.lock().purge_item("__all_trash__"))
    }

    /// Earlier versions of an item, newest first: (revision, unix ms,
    /// snapshot).
    pub fn list_history(&self, item_id: &str) -> CoreResult<Vec<(i32, i64, VaultItem)>> {
        let json = json_result(self.lock().list_history(item_id))?;
        let mut revisions: Vec<_> = json
            .as_array()
            .map(|list| {
                list.iter()
                    .filter_map(|r| {
                        let snapshot = VaultItem::from_json(r.get("snapshot")?)?;
                        Some((
                            r.get_i64_or("revision", 0) as i32,
                            r.get_i64_or("timestamp", 0),
                            snapshot,
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        revisions.sort_by_key(|r| std::cmp::Reverse(r.0));
        Ok(revisions)
    }

    pub fn restore_history(&self, item_id: &str, revision: i32) -> CoreResult<()> {
        bool_result(self.lock().restore_history(item_id, revision))
    }

    pub fn list_attachments(&self, item_id: &str) -> CoreResult<Vec<Attachment>> {
        let json = json_result(self.lock().list_attachments(item_id))?;
        Ok(json
            .as_array()
            .map(|list| {
                list.iter()
                    .map(|a| Attachment {
                        id: a.get_str_or("id", "").to_string(),
                        file_name: a.get_str_or("fileName", "").to_string(),
                        size_bytes: a.get_i64_or("sizeBytes", 0).max(0) as u64,
                    })
                    .filter(|a| !a.id.is_empty())
                    .collect()
            })
            .unwrap_or_default())
    }

    pub fn add_attachment(&self, item_id: &str, path: &str) -> CoreResult<String> {
        string_result(self.lock().add_attachment(item_id, path))
    }

    pub fn export_attachment(&self, attachment_id: &str, path: &str) -> CoreResult<()> {
        bool_result(self.lock().export_attachment(attachment_id, path))
    }

    pub fn delete_attachment(&self, attachment_id: &str) -> CoreResult<()> {
        bool_result(self.lock().delete_attachment(attachment_id))
    }

    /// Reads a QR code from an RGBA image; an `otpauth://` URI is reduced to
    /// its secret, unless the site uses settings the codes depend on.
    pub fn decode_totp_qr(&self, width: u32, height: u32, rgba: &[u8]) -> CoreResult<String> {
        let decoded = string_result(svm_core::decode_qr_rgba(width, height, rgba))?;
        let decoded = decoded.trim().to_string();
        if !decoded.to_ascii_lowercase().starts_with("otpauth://") {
            return Ok(decoded);
        }
        string_result(svm_core::totp_secret_from_uri(&decoded))
    }

    /// The request for the icon of `domain`, when the settings allow one. Reading
    /// and downloading it do not lock the core: a download can take seconds, and
    /// the UI thread needs the core to list items.
    pub fn favicon_request(&self, domain: &str) -> Option<FaviconRequest> {
        self.lock().favicon_request(domain).ok()
    }

    // ── Sync ───────────────────────────────────────────────────────────

    /// The remembered sync file and when it was last synced (Unix ms).
    pub fn sync_file(&self) -> Option<(String, i64)> {
        let status = json_result(self.lock().sync_status()).ok()?;
        Some((status.get_string("path")?, status.get_i64_or("syncedAt", 0)))
    }

    /// Reads the sync file and returns what syncing would change. An empty password
    /// means the remembered one.
    pub fn sync_preview(&self, path: &str, password: &str) -> CoreResult<SyncPreview> {
        json_result(self.lock().sync_preview(path, password))
            .map(|json| SyncPreview::from_json(&json))
    }

    /// Carries out the last preview; `choices` are `(item id, "mine" | "theirs")`.
    pub fn sync_apply(&self, choices: &[(String, &'static str)]) -> CoreResult<SyncCounts> {
        let mut json = JsonValue::new_object();
        for (id, choice) in choices {
            json.insert(id.clone(), JsonValue::String((*choice).into()));
        }
        json_result(self.lock().sync_apply(&json.to_json_string()))
            .map(|json| SyncCounts::from_json(&json))
    }

    /// The vault as a sync file for a phone on the local network.
    pub fn sync_export(&self, password: &str) -> CoreResult<Vec<u8>> {
        self.lock().sync_export(password)
    }

    /// Merges what the phone sent back.
    pub fn sync_receive(&self, file: &[u8], password: &str) -> CoreResult<SyncCounts> {
        json_result(self.lock().sync_receive(file, password))
            .map(|json| SyncCounts::from_json(&json))
    }

    pub fn sync_forget(&self) -> CoreResult<()> {
        string_result(self.lock().sync_forget()).map(|_| ())
    }

    // ── Import / export ────────────────────────────────────────────────

    /// Imports `path` and returns the number of imported items.
    pub fn import(&self, format: ExchangeFormat, path: &str, password: &str) -> CoreResult<usize> {
        let preview = json_result(self.lock().import_preview(format as i32, path, password))?;
        let preview_id = preview.get_str_or("preview_id", "").to_string();
        if preview_id.is_empty() {
            return Err("Invalid import preview identifier".into());
        }
        let summary = json_result(self.lock().import_execute(&preview_id))?;
        Ok(summary.get_i64_or("imported", 0).max(0) as usize)
    }

    pub fn export(
        &self,
        format: ExchangeFormat,
        path: &str,
        password: &str,
        vault_ids: &[String],
    ) -> CoreResult<()> {
        bool_result(
            self.lock()
                .export_vault_filtered(format as i32, path, password, vault_ids),
        )
    }

    /// This vault's post-quantum public key: `(svmpq1:..., fingerprint)`.
    pub fn pq_public_key(&self) -> CoreResult<(String, String)> {
        let obj = json_result(self.lock().get_pq_public_key())?;
        Ok((
            obj.get_str_or("publicKey", "").to_string(),
            obj.get_str_or("fingerprint", "").to_string(),
        ))
    }

    /// Seals the selected vaults' items for a recipient's post-quantum public key.
    pub fn export_sealed(
        &self,
        path: &str,
        recipient_public_key: &str,
        vault_ids: &[String],
    ) -> CoreResult<()> {
        bool_result(
            self.lock()
                .export_vault_sealed(path, recipient_public_key, vault_ids),
        )
    }

    // ── Background services ────────────────────────────────────────────

    pub fn start_bridge(&self) -> CoreResult<()> {
        bool_result(self.lock().start_bridge())
    }

    pub fn stop_bridge(&self) -> CoreResult<()> {
        bool_result(self.lock().stop_bridge())
    }

    /// Registers the native-messaging manifests with installed browsers.
    pub fn install_native_host(&self) -> CoreResult<()> {
        bool_result(self.lock().native_host_install())
    }

    /// Browser names of the connected extension clients (lower-case).
    pub fn bridge_clients(&self) -> Vec<String> {
        let res = self.lock().bridge_clients_list();
        let Some(json) = res
            .success
            .then(|| JsonValue::parse(&res.value).ok())
            .flatten()
        else {
            return Vec::new();
        };
        let array = json
            .as_array()
            .or_else(|| json.get("clients").and_then(JsonValue::as_array));
        array
            .map(|clients| {
                clients
                    .iter()
                    .map(|c| c.get_str_or("browser", "").to_lowercase())
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn start_ssh_agent(&self) -> CoreResult<()> {
        bool_result(self.lock().start_ssh_agent())
    }

    pub fn stop_ssh_agent(&self) -> CoreResult<()> {
        bool_result(self.lock().stop_ssh_agent())
    }

    pub fn ssh_agent_status(&self) -> SshAgentStatus {
        let json =
            json_result(self.lock().ssh_agent_status()).unwrap_or_else(|_| JsonValue::new_object());
        SshAgentStatus {
            running: json.get_bool_or("running", false),
            loaded_keys: json.get_i64_or("loaded_keys", 0).max(0) as usize,
            problems: json
                .get("problems")
                .and_then(|v| v.as_array())
                .map(|list| list.iter().map(SshKeyProblem::from_json).collect())
                .unwrap_or_default(),
            socket_path: json.get_str_or("socket_path", "").to_string(),
            error: json.get_str_or("error", "").to_string(),
        }
    }

    pub fn prompt_respond(&self, request_id: &str, approved: bool, remember: bool) {
        let _ = self.lock().prompt_respond(request_id, approved, remember);
    }

    pub fn start_cli_channel(&self) -> CoreResult<()> {
        bool_result(self.lock().start_cli_channel())
    }

    pub fn stop_cli_channel(&self) -> CoreResult<()> {
        bool_result(self.lock().stop_cli_channel())
    }

    pub fn access_status(&self) -> AccessStatus {
        let Ok(json) = json_result(self.lock().access_status()) else {
            return AccessStatus::default();
        };
        let list = |key: &str| {
            json.get(key)
                .and_then(JsonValue::as_array)
                .unwrap_or_default()
        };
        let text = |entry: &JsonValue, key: &str| entry.get_str_or(key, "").to_string();
        AccessStatus {
            running: json.get_bool_or("running", false),
            error: text(&json, "error"),
            grants: list("grants")
                .iter()
                .map(|g| AccessGrant {
                    id: text(g, "id"),
                    label: text(g, "label"),
                    minutes_left: g.get_i64_or("minutesLeft", 0),
                })
                .collect(),
            activity: list("activity")
                .iter()
                .map(|a| AccessRecord {
                    at_ms: a.get_i64_or("at", 0),
                    who: text(a, "who"),
                    what: text(a, "what"),
                    allowed: a.get_bool_or("allowed", false),
                })
                .collect(),
        }
    }

    /// Withdraws one permission, or all of them when `grant_id` is empty.
    pub fn revoke_access(&self, grant_id: &str) {
        self.lock().revoke_access(grant_id);
    }
}

/// File formats of import/export (svm-core `SVM_FORMAT_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExchangeFormat {
    /// Encrypted `.svm` backup.
    Svm = 1,
    /// Plaintext JSON export, with the same records as a backup.
    Json = 2,
}

/// An encrypted file attached to an item.
#[derive(Clone, Debug)]
pub struct Attachment {
    pub id: String,
    pub file_name: String,
    pub size_bytes: u64,
}

/// Why the SSH agent could not load the key of an item.
pub struct SshKeyProblem {
    pub item_id: String,
    pub title: String,
    /// Translation key, with `detail` as its `%1`.
    reason: String,
    detail: String,
}

impl SshKeyProblem {
    fn from_json(json: &JsonValue) -> Self {
        let get = |key: &str| json.get_str_or(key, "").to_string();
        Self {
            item_id: get("id"),
            title: get("title"),
            reason: get("reason"),
            detail: get("detail"),
        }
    }

    pub fn message(&self) -> SharedString {
        tr_args(&self.reason, &[&self.detail])
    }
}

pub struct SshAgentStatus {
    pub running: bool,
    pub loaded_keys: usize,
    /// Items whose private key the agent cannot use.
    pub problems: Vec<SshKeyProblem>,
    pub socket_path: String,
    /// Why the agent could not start.
    pub error: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncChangeKind {
    Added,
    Updated,
    Deleted,
    Conflict,
}

/// One item that syncing changes in this vault.
#[derive(Clone, Debug)]
pub struct SyncChange {
    pub kind: SyncChangeKind,
    pub id: String,
    pub title: String,
    pub mine_at: i64,
    pub theirs_at: i64,
    /// JSON names of the fields that differ.
    pub fields: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct SyncPreview {
    /// The file is a backup sealed for this vault: it is merged, not written.
    pub is_sealed: bool,
    pub outgoing: usize,
    pub changes: Vec<SyncChange>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SyncCounts {
    pub received: usize,
    pub sent: usize,
}

impl SyncCounts {
    fn from_json(json: &JsonValue) -> Self {
        let count = |key| json.get_i64_or(key, 0).max(0) as usize;
        Self {
            received: count("added") + count("updated") + count("deleted") + count("conflicts"),
            sent: count("outgoing"),
        }
    }
}

impl SyncPreview {
    fn from_json(json: &JsonValue) -> Self {
        let list = |json: &JsonValue, key: &str| {
            let values = json.get(key).and_then(|v| v.as_array());
            values.unwrap_or_default().to_vec()
        };
        let change = |json: &JsonValue| {
            Some(SyncChange {
                kind: match json.get_str_or("kind", "") {
                    "added" => SyncChangeKind::Added,
                    "updated" => SyncChangeKind::Updated,
                    "deleted" => SyncChangeKind::Deleted,
                    "conflict" => SyncChangeKind::Conflict,
                    _ => return None,
                },
                id: json.get_string("id")?,
                title: json.get_string("title").unwrap_or_default(),
                mine_at: json.get_i64_or("mineAt", 0),
                theirs_at: json.get_i64_or("theirsAt", 0),
                fields: list(json, "fields")
                    .iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect(),
            })
        };
        Self {
            is_sealed: json.get_bool_or("isSealed", false),
            outgoing: json.get_i64_or("outgoing", 0).max(0) as usize,
            changes: list(json, "changes").iter().filter_map(change).collect(),
        }
    }
}

fn string_result(res: svm_core::ffi::FfiStringResult) -> CoreResult<String> {
    if res.success {
        Ok(res.value)
    } else {
        Err(res.error_message)
    }
}

fn json_result(res: svm_core::ffi::FfiStringResult) -> CoreResult<JsonValue> {
    JsonValue::parse(&string_result(res)?).map_err(|e| e.to_string())
}

fn bool_result(res: svm_core::ffi::FfiBoolResult) -> CoreResult<()> {
    if res.success && res.value {
        Ok(())
    } else if res.error_message.is_empty() {
        Err("Operation failed".to_string())
    } else {
        Err(res.error_message)
    }
}

/// Generates an emergency recovery key: six groups of four characters from an
/// alphabet without the look-alikes O/0 and I/1.
pub fn generate_recovery_key() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut out = String::with_capacity(29);
    let mut buf = [0u8; 1];
    for group in 0..6 {
        if group > 0 {
            out.push('-');
        }
        let mut n = 0;
        while n < 4 {
            svm_crypto::random_bytes(&mut buf);
            // 256 is a multiple of 32: no modulo bias.
            out.push(ALPHABET[(buf[0] as usize) % ALPHABET.len()] as char);
            n += 1;
        }
    }
    out
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{sync::mpsc, thread, time::Duration};

    #[test]
    fn a_slow_favicon_does_not_block_the_core() {
        let dir = std::env::temp_dir().join("svm-desktop-slow-favicon");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("favicons")).expect("temp dir");
        let core = Core::open_at(&dir);
        let mut settings = JsonValue::new_object();
        settings.insert("favicon_fetch_enabled", JsonValue::Bool(true));
        core.save_settings(&settings).expect("settings");
        // A cached icon that is a pipe: reading it waits for the writer below,
        // like a download waiting for a server.
        let pipe = dir.join("favicons/slow.example.bin");
        let made = std::process::Command::new("mkfifo").arg(&pipe).status();
        assert!(made.expect("mkfifo").success());

        let fetching = core.clone();
        let fetch = thread::spawn(move || {
            let request = fetching.favicon_request("https://slow.example")?;
            request.fetch()
        });
        // Opening the pipe returns once the fetch is reading it.
        let mut writer = std::fs::OpenOptions::new()
            .write(true)
            .open(&pipe)
            .expect("pipe");
        let (done, listed) = mpsc::channel();
        let listing = core.clone();
        thread::spawn(move || {
            listing.list_vaults();
            let _ = done.send(());
        });
        let free = listed.recv_timeout(Duration::from_secs(5)).is_ok();
        let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        std::io::Write::write_all(&mut writer, &png).expect("icon");
        drop(writer);
        assert_eq!(fetch.join().expect("fetch").as_deref(), Some(&png[..]));
        assert!(free, "the core was locked during the fetch");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
