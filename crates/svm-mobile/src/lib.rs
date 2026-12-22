//! # svm-mobile
//!
//! The vault for a phone app: the same core as the desktop app, without its channels to
//! browsers, terminals and SSH. Kotlin calls it through UniFFI.
//!
//! Unlocking, creating and syncing derive keys, which takes a noticeable time, so call
//! this from a background thread. Everything is refused while the vault is locked.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use svm_domain::{DomainError, VaultItem};
use svm_lan::{LanError, Message, Peer, Stopper, Ticket};
use svm_storage::VaultStorage;
use svm_system::SecretStore;
use svm_vault::{ChangeKind, Resolution, SyncFile, SyncSource, VaultService};

uniffi::setup_scaffolding!();

/// Why a call failed. `detail` is an English text for the user or the log; it never holds
/// a secret.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum VaultError {
    Locked,
    WrongPassword,
    NotFound { detail: String },
    Conflict { detail: String },
    Invalid { detail: String },
    Failed { detail: String },
}

impl std::fmt::Display for VaultError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Locked => f.write_str("The vault is locked"),
            Self::WrongPassword => f.write_str("Wrong password"),
            Self::NotFound { detail }
            | Self::Conflict { detail }
            | Self::Invalid { detail }
            | Self::Failed { detail } => f.write_str(detail),
        }
    }
}

impl std::error::Error for VaultError {}

impl From<DomainError> for VaultError {
    fn from(error: DomainError) -> Self {
        let detail = error.message().to_string();
        match error {
            DomainError::Locked => Self::Locked,
            DomainError::WrongPassword => Self::WrongPassword,
            DomainError::NotFound(_) => Self::NotFound { detail },
            DomainError::Conflict(_) => Self::Conflict { detail },
            DomainError::InvalidArg(_) | DomainError::Parse(_) => Self::Invalid { detail },
            _ => Self::Failed { detail },
        }
    }
}

impl From<LanError> for VaultError {
    fn from(error: LanError) -> Self {
        let detail = error.message().to_string();
        match error {
            LanError::NotATicket | LanError::OtherVersion => Self::Invalid { detail },
            _ => Self::Failed { detail },
        }
    }
}

impl From<uniffi::UnexpectedUniFFICallbackError> for VaultError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Failed {
            detail: error.reason,
        }
    }
}

type Result<T> = std::result::Result<T, VaultError>;

/// Where the app keeps the key for unlocking with a fingerprint: on Android, encrypted
/// with a key of the Android Keystore that asks for the fingerprint.
#[uniffi::export(with_foreign)]
pub trait KeyStore: Send + Sync {
    fn set(&self, account: String, secret: String) -> Result<()>;
    /// `NotFound` when nothing is stored for `account`.
    fn get(&self, account: String) -> Result<String>;
    fn delete(&self, account: String) -> Result<()>;
}

struct AppKeyStore(Arc<dyn KeyStore>);

impl std::fmt::Debug for AppKeyStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AppKeyStore")
    }
}

fn store_error(error: VaultError) -> DomainError {
    match error {
        VaultError::NotFound { detail } => DomainError::NotFound(detail),
        other => DomainError::Crypto(other.to_string()),
    }
}

impl SecretStore for AppKeyStore {
    fn set(&self, account: &str, secret: &str) -> std::result::Result<(), DomainError> {
        self.0
            .set(account.to_string(), secret.to_string())
            .map_err(store_error)
    }

    fn get(&self, account: &str) -> std::result::Result<String, DomainError> {
        self.0.get(account.to_string()).map_err(store_error)
    }

    fn delete(&self, account: &str) -> std::result::Result<(), DomainError> {
        self.0.delete(account.to_string()).map_err(store_error)
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct VaultInfo {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub is_default: bool,
}

/// An item as lists show it, without secrets.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ItemSummary {
    pub id: String,
    pub vault_id: String,
    pub title: String,
    /// `login`, `card`, `secure_note` …, see `docs/10`.
    pub category: String,
    pub username: String,
    pub website: String,
    pub favorite: bool,
    pub archived: bool,
    pub trashed: bool,
    pub has_totp: bool,
    pub has_passkey: bool,
    pub updated_at: i64,
}

impl From<&VaultItem> for ItemSummary {
    fn from(item: &VaultItem) -> Self {
        Self {
            id: item.id.clone(),
            vault_id: item.vault_id.clone(),
            title: item.title.clone(),
            category: item.category.as_str().to_string(),
            username: item.username.clone(),
            website: item.website_url.clone(),
            favorite: item.favorite,
            archived: item.archived,
            trashed: item.trashed,
            has_totp: !item.totp_secret.is_empty(),
            has_passkey: item.has_passkey(),
            updated_at: item.updated_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TotpCode {
    pub code: String,
    pub seconds_left: u32,
    pub period: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SyncChangeKind {
    Added,
    Updated,
    Deleted,
    /// Edited on both devices.
    Conflict,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct SyncChange {
    pub kind: SyncChangeKind,
    pub item_id: String,
    pub title: String,
    /// When each side was last edited (Unix ms), `0` when it has no such item.
    pub mine_at: i64,
    pub theirs_at: i64,
    /// JSON names of the fields that differ.
    pub fields: Vec<String>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct SyncPreview {
    /// Nothing was at the location yet.
    pub is_new: bool,
    /// A backup sealed for this vault: it is merged, and there is nothing to write back.
    pub is_sealed: bool,
    pub changes: Vec<SyncChange>,
    pub outgoing: u32,
}

/// What to do with an item in [`SyncChangeKind::Conflict`]; both are kept by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SyncChoice {
    Both,
    Mine,
    Theirs,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct SyncResult {
    pub added: u32,
    pub updated: u32,
    pub deleted: u32,
    pub conflicts: u32,
    pub outgoing: u32,
    /// The new contents of the sync file. Write them, then call `sync_saved`.
    pub file: Option<Vec<u8>>,
}

/// Where the vault syncs to; the password stays inside the vault.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncLocation {
    /// What the app stored: a path or a content URI.
    pub location: String,
    pub synced_at: i64,
}

#[derive(Default)]
struct PendingSync(Option<(SyncSource, String)>);

impl PendingSync {
    fn clear(&mut self) {
        if let Some((_, mut password)) = self.0.take() {
            svm_crypto::zeroize_string(&mut password);
        }
    }
}

struct Inner {
    vault: VaultService,
    sync: PendingSync,
    /// Of the last finished sync, until the app says where it wrote the file.
    unsaved_password: String,
}

impl Inner {
    fn preview(&mut self, source: SyncSource, password: String) -> Result<SyncPreview> {
        let merged = self.vault.preview_sync(&source)?;
        let changes = merged.changes.iter().map(|change| SyncChange {
            kind: match change.kind {
                ChangeKind::Added => SyncChangeKind::Added,
                ChangeKind::Updated => SyncChangeKind::Updated,
                ChangeKind::Deleted => SyncChangeKind::Deleted,
                ChangeKind::Conflict => SyncChangeKind::Conflict,
            },
            item_id: change.item_id.clone(),
            title: change.title.clone(),
            mine_at: change.mine_at,
            theirs_at: change.theirs_at,
            fields: change.fields.clone(),
        });
        let preview = SyncPreview {
            is_new: source.is_new(),
            is_sealed: source.is_sealed(),
            changes: changes.collect(),
            outgoing: merged.outgoing as u32,
        };
        self.sync.0 = Some((source, password));
        Ok(preview)
    }

    /// Also returns the password of the file.
    fn apply(&mut self, choices: HashMap<String, SyncChoice>) -> Result<(SyncResult, String)> {
        let Some((source, password)) = self.sync.0.take() else {
            return Err(VaultError::Conflict {
                detail: "Preview the sync first".to_string(),
            });
        };
        let choices = choices
            .into_iter()
            .map(|(id, choice)| {
                let choice = match choice {
                    SyncChoice::Both => Resolution::Both,
                    SyncChoice::Mine => Resolution::Mine,
                    SyncChoice::Theirs => Resolution::Theirs,
                };
                (id, choice)
            })
            .collect();
        let (counts, file) = self.vault.sync_with(&source, &password, &choices)?;
        let result = SyncResult {
            added: counts.added as u32,
            updated: counts.updated as u32,
            deleted: counts.deleted as u32,
            conflicts: counts.conflicts as u32,
            outgoing: counts.outgoing as u32,
            file,
        };
        Ok((result, password))
    }
}

/// One vault file in the app's own directory.
#[derive(uniffi::Object)]
pub struct Vault(Mutex<Inner>);

impl Vault {
    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn unlocked(&self) -> Result<MutexGuard<'_, Inner>> {
        let inner = self.inner();
        if inner.vault.is_unlocked() {
            Ok(inner)
        } else {
            Err(VaultError::Locked)
        }
    }
}

#[uniffi::export]
impl Vault {
    /// `data_dir` is private to the app, such as `Context.filesDir`.
    #[uniffi::constructor]
    pub fn new(data_dir: String, key_store: Arc<dyn KeyStore>) -> Result<Arc<Self>> {
        if data_dir.trim().is_empty() {
            return Err(VaultError::Invalid {
                detail: "The data directory is missing".to_string(),
            });
        }
        let storage =
            VaultStorage::new(data_dir).with_secret_store(Arc::new(AppKeyStore(key_store)));
        Ok(Arc::new(Self(Mutex::new(Inner {
            vault: VaultService::with_storage(storage),
            sync: PendingSync::default(),
            unsaved_password: String::new(),
        }))))
    }

    /// Whether a vault was set up here.
    pub fn exists(&self) -> bool {
        self.inner().vault.is_configured()
    }

    pub fn is_unlocked(&self) -> bool {
        self.inner().vault.is_unlocked()
    }

    /// Sets up the vault and leaves it unlocked. Returns the recovery key, to be shown
    /// once. Refused when there is a vault already.
    pub fn create(&self, name: String, password: String) -> Result<String> {
        if password.is_empty() {
            return Err(VaultError::Invalid {
                detail: "The master password cannot be empty".to_string(),
            });
        }
        let mut inner = self.inner();
        if inner.vault.is_configured() {
            return Err(VaultError::Conflict {
                detail: "A vault already exists here".to_string(),
            });
        }
        inner.vault.create_vault(&name, &password)?;
        Ok(inner.vault.recovery_key().to_string())
    }

    pub fn unlock(&self, password: String) -> Result<()> {
        Ok(self.inner().vault.unlock_with_credentials("", &password)?)
    }

    /// Unlocks with the recovery key and sets a new master password.
    pub fn unlock_with_recovery_key(&self, key: String, new_password: String) -> Result<()> {
        use svm_domain::JsonValue;
        if new_password.is_empty() {
            return Err(VaultError::Invalid {
                detail: "The master password cannot be empty".to_string(),
            });
        }
        let mut payload = JsonValue::new_object();
        payload.insert("recoveryKey", JsonValue::String(key));
        payload.insert("newPassword", JsonValue::String(new_password));
        let mut payload = payload.to_json_string();
        let result = self
            .inner()
            .vault
            .unlock_with_credentials("__recovery__", &payload);
        svm_crypto::zeroize_string(&mut payload);
        Ok(result?)
    }

    pub fn lock(&self) {
        let mut inner = self.inner();
        inner.vault.lock();
        inner.sync.clear();
        svm_crypto::zeroize_string(&mut inner.unsaved_password);
    }

    pub fn change_password(&self, old: String, new: String) -> Result<()> {
        Ok(self.unlocked()?.vault.change_password(&old, &new)?)
    }

    /// Replaces the recovery key, for a user who lost it. Returns the new one, to be shown
    /// once; the old one stops working.
    pub fn new_recovery_key(&self, password: String) -> Result<String> {
        Ok(self.unlocked()?.vault.rotate_recovery_key(&password)?)
    }

    /// Lets the key store unlock the vault from now on.
    pub fn enable_biometric(&self) -> Result<()> {
        Ok(self.unlocked()?.vault.enable_biometric("")?)
    }

    pub fn disable_biometric(&self) -> Result<()> {
        Ok(self.inner().vault.disable_biometric()?)
    }

    pub fn is_biometric_enabled(&self) -> bool {
        self.inner().vault.is_biometric_enabled()
    }

    /// Unlocks with the key from the key store, after the app checked the fingerprint.
    pub fn unlock_biometric(&self) -> Result<()> {
        Ok(self.inner().vault.unlock_biometric_verified()?)
    }

    pub fn vaults(&self) -> Result<Vec<VaultInfo>> {
        let inner = self.unlocked()?;
        let vaults = inner.vault.vaults().iter().map(|v| VaultInfo {
            id: v.id.clone(),
            name: v.name.clone(),
            icon: v.icon_name.clone(),
            is_default: v.is_default,
        });
        Ok(vaults.collect())
    }

    /// Adds an empty vault next to the others and returns its id.
    pub fn add_vault(&self, name: String) -> Result<String> {
        use svm_domain::JsonValue;
        let name = vault_name(&name)?;
        let millis = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |time| time.as_millis());
        let mut meta = JsonValue::new_object();
        meta.insert("id", JsonValue::String(format!("vault_{millis}")));
        meta.insert("name", JsonValue::String(name));
        meta.insert("iconName", JsonValue::String("vault_personal".into()));
        meta.insert("createdAt", JsonValue::Number(millis as f64));
        let mut inner = self.unlocked()?;
        Ok(inner.vault.create_vault(&meta.to_json_string(), "")?)
    }

    pub fn rename_vault(&self, id: String, name: String) -> Result<()> {
        use svm_domain::JsonValue;
        let mut meta = JsonValue::new_object();
        meta.insert("name", JsonValue::String(vault_name(&name)?));
        let mut inner = self.unlocked()?;
        Ok(inner.vault.rename_vault(&id, &meta.to_json_string())?)
    }

    /// New items go to this vault, on this device.
    pub fn set_default_vault(&self, id: String) -> Result<()> {
        Ok(self.unlocked()?.vault.set_default_vault(&id)?)
    }

    /// Deletes a vault with all its items for good, on the other devices too after a sync.
    /// `Conflict` for the default vault.
    pub fn delete_vault(&self, id: String) -> Result<()> {
        Ok(self.unlocked()?.vault.delete_vault(&id, "")?)
    }

    pub fn items(&self) -> Result<Vec<ItemSummary>> {
        let inner = self.unlocked()?;
        Ok(inner.vault.items().iter().map(ItemSummary::from).collect())
    }

    /// The whole item as JSON (`docs/10`), secrets included except passkey keys.
    pub fn item_json(&self, id: String) -> Result<String> {
        Ok(self.unlocked()?.vault.get_item_json(&id)?)
    }

    /// Adds or replaces an item given as JSON and returns its id.
    pub fn save_item_json(&self, json: String) -> Result<String> {
        Ok(self.unlocked()?.vault.upsert_item_json(&json)?)
    }

    pub fn trash_item(&self, id: String) -> Result<()> {
        Ok(self.unlocked()?.vault.trash_item(&id)?)
    }

    pub fn restore_item(&self, id: String) -> Result<()> {
        Ok(self.unlocked()?.vault.restore_item(&id)?)
    }

    /// Deletes an item for good, on every device that syncs.
    pub fn delete_item(&self, id: String) -> Result<()> {
        Ok(self.unlocked()?.vault.purge_item(&id)?)
    }

    /// One secret of an item, such as `password`, for copying.
    pub fn reveal(&self, id: String, field: String) -> Result<String> {
        Ok(self.unlocked()?.vault.reveal_field(&id, &field)?)
    }

    /// The current 2FA code; `None` when the item has none.
    pub fn totp(&self, id: String) -> Result<Option<TotpCode>> {
        let inner = self.unlocked()?;
        let item = inner.vault.items().iter().find(|it| it.id == id);
        let item = item.ok_or_else(|| VaultError::NotFound {
            detail: format!("Item {id} not found"),
        })?;
        if item.totp_secret.trim().is_empty() {
            return Ok(None);
        }
        let (code, seconds_left) = svm_totp::generate_totp(&item.totp_secret, 0);
        Ok((!code.is_empty()).then(|| TotpCode {
            code,
            seconds_left,
            period: svm_totp::totp_period(&item.totp_secret),
        }))
    }

    /// Logins to offer on the page `url`, by the same rules as the browser extension.
    /// Items without a website are left out: they belong nowhere in particular.
    pub fn logins_for(&self, url: String) -> Result<Vec<ItemSummary>> {
        let inner = self.unlocked()?;
        let items = inner.vault.items().iter();
        Ok(items
            .filter(|it| it.category == svm_domain::Category::Login)
            .filter(|it| !it.trashed && !it.archived)
            .filter(|it| svm_webauthn::fill_website(it, &url).is_some())
            .map(ItemSummary::from)
            .collect())
    }

    /// Where the vault synced last, if anywhere.
    pub fn sync_location(&self) -> Result<Option<SyncLocation>> {
        let inner = self.unlocked()?;
        Ok(inner.vault.sync_file().map(|file| SyncLocation {
            location: file.path.clone(),
            synced_at: file.synced_at,
        }))
    }

    /// Reads the contents of a sync file (`None` when it does not exist yet) and says what
    /// syncing would change. An empty `password` means the one remembered in the vault.
    pub fn sync_preview(&self, file: Option<Vec<u8>>, password: String) -> Result<SyncPreview> {
        let mut inner = self.unlocked()?;
        inner.sync.clear();
        let password = if password.is_empty() {
            let known = inner.vault.sync_file();
            known.map(|f| f.password.clone()).unwrap_or_default()
        } else {
            password
        };
        let identity = inner.vault.pq_identity()?;
        let source = SyncSource::open(file.as_deref(), &password, Some(&identity))?;
        inner.preview(source, password)
    }

    /// Carries out the last `sync_preview`. Before writing the returned file, check that
    /// the old one did not change in the meantime; if it did, preview again.
    pub fn sync_apply(&self, choices: HashMap<String, SyncChoice>) -> Result<SyncResult> {
        let mut inner = self.unlocked()?;
        let (result, password) = inner.apply(choices)?;
        inner.unsaved_password = password;
        Ok(result)
    }

    /// Says what syncing with the computer would change, once it let us in.
    pub fn computer_preview(&self, link: Arc<ComputerLink>) -> Result<SyncPreview> {
        let mut inner = self.unlocked()?;
        inner.sync.clear();
        let file = link.file.lock().unwrap_or_else(|e| e.into_inner()).take();
        let source = SyncSource::open(Some(&file.ok_or(LanError::Closed)?), &link.password, None)?;
        inner.preview(source, link.password.clone())
    }

    /// Carries out the last `computer_preview` on this phone. Then `link.send_back()` does
    /// the same on the computer.
    pub fn computer_apply(
        &self,
        link: Arc<ComputerLink>,
        choices: HashMap<String, SyncChoice>,
    ) -> Result<SyncResult> {
        let mut inner = self.unlocked()?;
        // Rather nothing than half of it, when that is known already.
        if !link.peer().as_ref().is_some_and(Peer::is_open) {
            return Err(LanError::Closed.into());
        }
        let (mut result, mut password) = inner.apply(choices)?;
        svm_crypto::zeroize_string(&mut password);
        *link.file.lock().unwrap_or_else(|e| e.into_inner()) = result.file.take();
        Ok(result)
    }

    /// Remembers `location` and its password after the file was written there.
    pub fn sync_saved(&self, location: String) -> Result<()> {
        let mut inner = self.unlocked()?;
        if inner.unsaved_password.is_empty() {
            return Err(VaultError::Conflict {
                detail: "There is no finished sync to remember".to_string(),
            });
        }
        let file = SyncFile {
            path: location,
            password: std::mem::take(&mut inner.unsaved_password),
            synced_at: svm_vault::defaults::current_timestamp_ms(),
        };
        Ok(inner.vault.set_sync_file(Some(file))?)
    }

    pub fn sync_forget(&self) -> Result<()> {
        Ok(self.unlocked()?.vault.set_sync_file(None)?)
    }
}

/// How long the user may take to allow the sync on the computer, and to look for it.
const APPROVAL_TIME: Duration = Duration::from_secs(150);
/// For the computer to merge and save.
const SAVE_TIME: Duration = Duration::from_secs(60);

/// The connection to a computer on the same network, for one sync: `connect`, compare the
/// `code`, `wait_for_approval`, `Vault.computer_preview`, `Vault.computer_apply`,
/// `send_back`. All but `code` and `hang_up` wait for the network.
#[derive(uniffi::Object)]
pub struct ComputerLink {
    peer: Mutex<Option<Peer>>,
    stop: Stopper,
    code: String,
    password: String,
    /// The computer's vault, then the merged one; encrypted.
    file: Mutex<Option<Vec<u8>>>,
}

impl Drop for ComputerLink {
    fn drop(&mut self) {
        svm_crypto::zeroize_string(&mut self.password);
    }
}

impl ComputerLink {
    fn peer(&self) -> MutexGuard<'_, Option<Peer>> {
        self.peer.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[uniffi::export]
impl ComputerLink {
    /// `ticket` is the text of the QR code, `device_name` what the computer calls this phone.
    #[uniffi::constructor]
    pub fn connect(ticket: String, device_name: String) -> Result<Arc<Self>> {
        let peer = svm_lan::connect(&Ticket::parse(&ticket)?, &device_name, &Stopper::default())?;
        Ok(Arc::new(Self {
            stop: peer.stopper(),
            code: peer.code().to_string(),
            password: peer.file_password().to_string(),
            peer: Mutex::new(Some(peer)),
            file: Mutex::default(),
        }))
    }

    /// Six digits that the computer shows too, unless somebody is in between.
    pub fn code(&self) -> String {
        self.code.clone()
    }

    /// Returns once the user allowed the sync on the computer and its vault arrived.
    pub fn wait_for_approval(&self) -> Result<()> {
        let mut peer = self.peer();
        let received = match peer.as_mut() {
            Some(peer) => peer.receive(APPROVAL_TIME),
            None => Err(LanError::Closed),
        };
        if !matches!(received, Ok(Message::File(_))) {
            // The computer is not to wait for us any more.
            *peer = None;
        }
        match received? {
            Message::File(file) => {
                *self.file.lock().unwrap_or_else(|e| e.into_inner()) = Some(file);
                Ok(())
            }
            Message::Refused => Err(VaultError::Failed {
                detail: "The computer refused the sync.".into(),
            }),
            _ => Err(LanError::Closed.into()),
        }
    }

    /// Sends the merged vault and returns once the computer saved it.
    pub fn send_back(&self) -> Result<()> {
        let file = self.file.lock().unwrap_or_else(|e| e.into_inner()).take();
        let file = file.ok_or(LanError::Closed)?;
        // Dropped at the end: the sync is over either way.
        let mut peer = self.peer().take().ok_or(LanError::Closed)?;
        peer.send(&Message::File(file))?;
        match peer.receive(SAVE_TIME)? {
            Message::Done => Ok(()),
            _ => Err(VaultError::Failed {
                detail: "The computer could not save the changes.".into(),
            }),
        }
    }

    /// Ends the connection, also while something waits for it.
    pub fn hang_up(&self) {
        // A thread that waits holds the lock, and lets go of the peer when it is stopped.
        if let Ok(mut peer) = self.peer.try_lock() {
            if let Some(mut peer) = peer.take() {
                let _ = peer.send(&Message::Refused);
            }
        }
        self.stop.stop();
    }
}

/// What the QR code of a website says about its one-time passwords.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TotpSetup {
    /// What an item keeps in `totpSecret`.
    pub secret: String,
    pub issuer: String,
    pub account: String,
}

/// Reads the QR code the computer shows for syncing, like `read_totp_qr`. The text is for
/// `ComputerLink.connect`.
#[uniffi::export]
pub fn read_sync_qr(pixels: Vec<u8>, width: u32, height: u32) -> Result<Option<String>> {
    let Some(text) = read_qr(pixels, width, height)? else {
        return Ok(None);
    };
    Ticket::parse(&text)?;
    Ok(Some(text))
}

fn read_qr(mut pixels: Vec<u8>, width: u32, height: u32) -> Result<Option<String>> {
    let mut text = svm_totp::decode_qr_luma(&pixels, width, height);
    if matches!(text, Err(DomainError::NotFound(_))) {
        // A page in dark mode may show it light on dark.
        pixels.iter_mut().for_each(|pixel| *pixel = !*pixel);
        text = svm_totp::decode_qr_luma(&pixels, width, height);
    }
    match text {
        Ok(text) => Ok(Some(text)),
        Err(DomainError::NotFound(_)) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Reads the QR code in a grey picture, one byte for each pixel. `None` when there is no
/// readable code, `Invalid` when it is not one for one-time passwords.
#[uniffi::export]
pub fn read_totp_qr(pixels: Vec<u8>, width: u32, height: u32) -> Result<Option<TotpSetup>> {
    let Some(text) = read_qr(pixels, width, height)? else {
        return Ok(None);
    };
    let foreign = || VaultError::Invalid {
        detail: "Not a QR code for one-time passwords".into(),
    };
    // Without the scheme any text that happens to be Base32 would pass for a key.
    let is_uri = text
        .trim()
        .get(..10)
        .is_some_and(|start| start.eq_ignore_ascii_case("otpauth://"));
    if !is_uri {
        return Err(foreign());
    }
    let setup = svm_totp::parse_otpauth_uri(&text).map_err(|_| foreign())?;
    if !setup.kind.eq_ignore_ascii_case("totp") {
        return Err(foreign());
    }
    Ok(Some(TotpSetup {
        secret: setup.stored_secret(),
        issuer: setup.issuer,
        account: setup.account,
    }))
}

fn vault_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(VaultError::Invalid {
            detail: "The vault name cannot be empty".into(),
        });
    }
    Ok(name.to_string())
}

/// A random password with letters, and with digits and symbols if wanted.
#[uniffi::export]
pub fn generate_password(length: u32, digits: bool, symbols: bool) -> String {
    let length = length.clamp(8, 128);
    svm_crypto::generate_password(&format!(
        r#"{{"length":{length},"digits":{digits},"symbols":{symbols}}}"#
    ))
}

/// How hard a password is to guess, from 0 to 100.
#[uniffi::export]
pub fn password_strength(password: String) -> u32 {
    svm_crypto::evaluate_password_strength(&password)
        .percent
        .max(0) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Memory(Mutex<HashMap<String, String>>);

    impl KeyStore for Memory {
        fn set(&self, account: String, secret: String) -> Result<()> {
            self.0.lock().unwrap().insert(account, secret);
            Ok(())
        }
        fn get(&self, account: String) -> Result<String> {
            let secret = self.0.lock().unwrap().get(&account).cloned();
            secret.ok_or(VaultError::NotFound {
                detail: "none".into(),
            })
        }
        fn delete(&self, account: String) -> Result<()> {
            self.0.lock().unwrap().remove(&account);
            Ok(())
        }
    }

    #[test]
    fn a_phone_unlocks_fills_and_syncs() {
        let root =
            std::env::temp_dir().join(format!("svm_mobile_{}", svm_crypto::generate_uuid_v4()));
        let open = |name: &str| {
            let dir = root.join(name).to_string_lossy().into_owned();
            Vault::new(dir, Arc::new(Memory::default())).unwrap()
        };
        let phone = open("phone");
        assert!(!phone.exists());
        assert_eq!(phone.items().unwrap_err(), VaultError::Locked);
        let recovery = phone.create("Personal".into(), "pw".into()).unwrap();
        assert!(phone.create("Again".into(), "pw".into()).is_err());

        phone.enable_biometric().unwrap();
        phone.lock();
        assert_eq!(
            phone.unlock("no".into()).unwrap_err(),
            VaultError::WrongPassword
        );
        phone.unlock_biometric().unwrap();
        phone.lock();
        phone
            .unlock_with_recovery_key(recovery.clone(), "new".into())
            .unwrap();
        assert_eq!(
            phone.new_recovery_key("no".into()).unwrap_err(),
            VaultError::WrongPassword
        );
        let replaced = phone.new_recovery_key("new".into()).unwrap();
        phone.lock();
        assert!(phone
            .unlock_with_recovery_key(recovery, "x".into())
            .is_err());
        phone
            .unlock_with_recovery_key(replaced, "new".into())
            .unwrap();
        phone.lock();
        phone.unlock("new".into()).unwrap();

        let id = phone
            .save_item_json(
                r#"{"title":"Mail","username":"me","password":"secret",
                    "websiteUrl":"https://accounts.example.com","totpSecret":"JBSWY3DPEHPK3PXP"}"#
                    .into(),
            )
            .unwrap();
        let logins = |url: &str| phone.logins_for(url.into()).unwrap().len();
        assert_eq!(logins("https://mail.example.com/login"), 1);
        assert_eq!(logins("https://example.com.evil.net"), 0);
        assert_eq!(phone.totp(id.clone()).unwrap().unwrap().code.len(), 6);
        assert_eq!(
            phone.reveal(id.clone(), "password".into()).unwrap(),
            "secret"
        );

        // The first sync creates the file, the other device reads it.
        let none = HashMap::new;
        assert!(phone.sync_preview(None, "shared".into()).unwrap().is_new);
        let file = phone.sync_apply(none()).unwrap().file;
        phone.sync_saved("content://shared.svm".into()).unwrap();
        assert!(phone.sync_saved("again".into()).is_err());
        assert_eq!(
            phone.sync_location().unwrap().unwrap().location,
            "content://shared.svm"
        );
        let tablet = open("tablet");
        tablet.create("Personal".into(), "pw".into()).unwrap();
        assert!(tablet.sync_apply(none()).is_err());
        assert!(tablet.sync_preview(file.clone(), "wrong".into()).is_err());
        let preview = tablet.sync_preview(file, "shared".into()).unwrap();
        assert_eq!(preview.changes[0].kind, SyncChangeKind::Added);
        tablet.sync_apply(none()).unwrap();
        tablet.delete_item(id).unwrap();
        tablet.sync_preview(None, "shared".into()).unwrap();
        let file = tablet.sync_apply(none()).unwrap().file;
        // The remembered password is used; the deletion arrives.
        phone.sync_preview(file, String::new()).unwrap();
        assert_eq!(phone.sync_apply(none()).unwrap().deleted, 1);
        assert!(phone.items().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn vaults_are_added_renamed_and_deleted() {
        let root =
            std::env::temp_dir().join(format!("svm_vaults_{}", svm_crypto::generate_uuid_v4()));
        let vault = Vault::new(
            root.to_string_lossy().into_owned(),
            Arc::new(Memory::default()),
        )
        .unwrap();
        vault.create("Personal".into(), "pw".into()).unwrap();
        assert!(vault.add_vault("  ".into()).is_err());
        // A name is only a name, whatever it looks like.
        let work = vault.add_vault(" {\"id\":\"personal\"} ".into()).unwrap();
        let names = || -> Vec<String> {
            let vaults = vault.vaults().unwrap();
            vaults.into_iter().map(|v| v.name).collect()
        };
        assert_eq!(names(), ["Personal", "{\"id\":\"personal\"}"]);
        vault.rename_vault(work.clone(), "Work".into()).unwrap();
        assert!(vault.rename_vault(work.clone(), String::new()).is_err());
        assert_eq!(names(), ["Personal", "Work"]);

        for (title, id) in [("Mail", "personal"), ("Build server", &work)] {
            let item = format!(r#"{{"category":"login","title":"{title}","vaultId":"{id}"}}"#);
            vault.save_item_json(item).unwrap();
        }
        vault.set_default_vault(work.clone()).unwrap();
        assert!(matches!(
            vault.delete_vault(work.clone()),
            Err(VaultError::Conflict { .. })
        ));
        vault.set_default_vault("personal".into()).unwrap();
        vault.delete_vault(work).unwrap();
        assert_eq!(names(), ["Personal"]);
        let items = vault.items().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Mail");

        vault.lock();
        assert!(vault.add_vault("Late".into()).is_err());
        let _ = std::fs::remove_dir_all(root);
    }

    /// `otpauth://totp/GitHub:octocat?secret=JBSWY3DPEHPK3PXP&issuer=GitHub`
    const QR: [&str; 33] = [
        "#######.####.#...###.##...#######",
        "#.....#.#..#.#..#.#.#...#.#.....#",
        "#.###.#..#...###.##.##..#.#.###.#",
        "#.###.#....###....#.###...#.###.#",
        "#.###.#.#..##....#..##....#.###.#",
        "#.....#.###.#.#.#...#.#.#.#.....#",
        "#######.#.#.#.#.#.#.#.#.#.#######",
        "........##....#.#......##........",
        "###..##.##.###.#.#....#.#####..##",
        ".#.##...#...#..##...#####..#.#.##",
        ".#....##.##.#..#.#.#...##.#...#.#",
        "..#..#....###.##..###.#.######.#.",
        ".#..###.###....#.#.#...#..##...##",
        "###.##...##..#.###..#.###.#..#..#",
        "..#######..#.###.###..##.#.####.#",
        ".....#.##.#...##...#..##.#...#...",
        ".#..#.#.#####..#.#.#...##.#..#.##",
        "...##.......#.###.#.#..#####..###",
        "#...#.#...#.##.#.#####.#..#####.#",
        "#.#..#..#.###......#..###..#.....",
        ".####.##.#...#..##.##...#.#.....#",
        ".....#.##.#..#.###..#..##..#..###",
        "####.####.##.####.###.####...#..#",
        "..#..#..#.#....##.##..##...##..##",
        "##....##..###..##.#.#...######...",
        "........##..#.##..#.#.###...###.#",
        "#######...#.##.##.##..#.#.#.#...#",
        "#.....#.##.##.#...#.#...#...#..##",
        "#.###.#..#..#..#.#.....#######.##",
        "#.###.#..#......#.##....##..###..",
        "#.###.#.#####.########.##...#...#",
        "#.....#.#...........#.#.##...#...",
        "#######.##.####..#.#....#.#.#...#",
    ];

    #[test]
    fn reads_the_qr_code_of_a_website() {
        let (scale, border) = (4, 4);
        let side = (QR.len() + 2 * border) * scale;
        let picture = |dark: u8, light: u8| -> Vec<u8> {
            let module = |at: usize| (at / scale).checked_sub(border);
            let is_dark = |x: usize, y: usize| {
                let row = module(y).and_then(|y| QR.get(y))?;
                Some(row.as_bytes().get(module(x)?)? == &b'#')
            };
            (0..side * side)
                .map(|at| is_dark(at % side, at / side).unwrap_or(false))
                .map(|is_dark| if is_dark { dark } else { light })
                .collect()
        };
        let read = |pixels| read_totp_qr(pixels, side as u32, side as u32);
        for pixels in [picture(0, 255), picture(230, 20)] {
            let setup = read(pixels).unwrap().unwrap();
            assert_eq!(setup.secret, "JBSWY3DPEHPK3PXP");
            assert_eq!(setup.issuer, "GitHub");
            assert_eq!(setup.account, "octocat");
        }
        assert_eq!(read(vec![255; side * side]), Ok(None));
        assert!(read(vec![255; 3]).is_err());
    }

    #[test]
    fn a_phone_syncs_with_a_computer_on_the_network() {
        let root =
            std::env::temp_dir().join(format!("svm_link_{}", svm_crypto::generate_uuid_v4()));
        let open = |name: &str| {
            let dir = root.join(name).to_string_lossy().into_owned();
            let vault = Vault::new(dir, Arc::new(Memory::default())).unwrap();
            vault.create("Personal".into(), name.into()).unwrap();
            vault
        };
        let (phone, computer) = (open("phone"), open("computer"));
        let save = |vault: &Vault, json: &str| vault.save_item_json(json.into()).unwrap();
        save(&phone, r#"{"title":"From the phone"}"#);
        save(&computer, r#"{"id":"mail","title":"Mail","password":"1"}"#);

        // The computer's side of one sync, as the desktop app does it.
        let serve = |allow: bool| {
            let host = svm_lan::Host::open_for(vec![std::net::Ipv4Addr::LOCALHOST]).unwrap();
            let ticket = host.ticket().to_text();
            let computer = computer.clone();
            let thread = std::thread::spawn(move || {
                let mut peer = host.accept(Duration::from_secs(10)).unwrap();
                let password = peer.file_password().to_string();
                if !allow {
                    peer.send(&Message::Refused).unwrap();
                    return (peer.code().to_string(), Ok(Message::Refused));
                }
                let file = computer.inner().vault.export_for_sync(&password).unwrap();
                peer.send(&Message::File(file)).unwrap();
                let answer = peer.receive(Duration::from_secs(20));
                if let Ok(Message::File(file)) = &answer {
                    let source = SyncSource::open(Some(file), &password, None).unwrap();
                    let mut inner = computer.inner();
                    inner.vault.merge_source(&source, &HashMap::new()).unwrap();
                    peer.send(&Message::Done).unwrap();
                }
                (peer.code().to_string(), answer)
            });
            (ticket, thread)
        };
        let connect = |ticket| ComputerLink::connect(ticket, "Pixel".into()).unwrap();

        let (ticket, thread) = serve(true);
        let link = connect(ticket);
        assert!(phone.computer_preview(link.clone()).is_err());
        link.wait_for_approval().unwrap();
        let preview = phone.computer_preview(link.clone()).unwrap();
        assert_eq!((preview.changes.len(), preview.outgoing), (1, 1));
        let result = phone.computer_apply(link.clone(), HashMap::new()).unwrap();
        assert_eq!((result.added, result.file), (1, None));
        link.send_back().unwrap();
        assert!(link.send_back().is_err());
        assert_eq!(thread.join().unwrap().0, link.code());
        assert_eq!(phone.items().unwrap().len(), 2);
        assert_eq!(computer.items().unwrap().len(), 2);
        // The session's password is not kept as that of a sync file.
        assert!(phone.sync_saved("x".into()).is_err());
        assert!(phone.sync_location().unwrap().is_none());

        // Edited on both sides: the answer on the phone counts on the computer too.
        save(&phone, r#"{"id":"mail","title":"Mail","password":"phone"}"#);
        save(
            &computer,
            r#"{"id":"mail","title":"Mail","password":"computer"}"#,
        );
        let (ticket, thread) = serve(true);
        let link = connect(ticket);
        link.wait_for_approval().unwrap();
        let preview = phone.computer_preview(link.clone()).unwrap();
        assert_eq!(preview.changes[0].kind, SyncChangeKind::Conflict);
        let choices = HashMap::from([("mail".to_string(), SyncChoice::Mine)]);
        // An edit made on the computer in the meantime survives.
        save(&computer, r#"{"title":"Late"}"#);
        phone.computer_apply(link.clone(), choices).unwrap();
        link.send_back().unwrap();
        thread.join().unwrap().1.unwrap();
        assert_eq!(computer.items().unwrap().len(), 3);
        let password = computer.reveal("mail".into(), "password".into());
        assert_eq!(password.unwrap(), "phone");

        // The computer says no; the phone gives up while it looks at the changes.
        let (ticket, thread) = serve(false);
        let link = connect(ticket);
        assert!(link.wait_for_approval().is_err());
        thread.join().unwrap().1.unwrap();
        let (ticket, thread) = serve(true);
        let link = connect(ticket);
        link.wait_for_approval().unwrap();
        phone.computer_preview(link.clone()).unwrap();
        link.hang_up();
        assert_eq!(thread.join().unwrap().1, Ok(Message::Refused));
        assert!(phone.computer_apply(link, HashMap::new()).is_err());
        assert_eq!(phone.items().unwrap().len(), 2);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_new_phone_does_not_rename_the_vault_it_joins() {
        let root =
            std::env::temp_dir().join(format!("svm_join_{}", svm_crypto::generate_uuid_v4()));
        let open = |dir: &str, name: &str| {
            let dir = root.join(dir).to_string_lossy().into_owned();
            let vault = Vault::new(dir, Arc::new(Memory::default())).unwrap();
            vault.create(name.into(), "pw".into()).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(5));
            vault
        };
        let (desktop, phone) = (open("desktop", "Family"), open("phone", "Personal"));
        desktop.sync_preview(None, "shared".into()).unwrap();
        let file = desktop.sync_apply(HashMap::new()).unwrap().file;
        phone.sync_preview(file, "shared".into()).unwrap();
        let file = phone.sync_apply(HashMap::new()).unwrap().file;
        desktop.sync_preview(file, "shared".into()).unwrap();
        desktop.sync_apply(HashMap::new()).unwrap();
        for vault in [&desktop, &phone] {
            let vaults = vault.vaults().unwrap();
            assert_eq!(vaults.len(), 1);
            assert_eq!(vaults[0].name, "Family");
        }
        let _ = std::fs::remove_dir_all(root);
    }
}
