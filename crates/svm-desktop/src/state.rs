//! Application-wide state shared by every view: lock state, vaults, items of
//! the active vault, and persisted preferences (theme, language).

use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};

use futures::StreamExt;
use gpui_kit::{App, AppContext, ClipboardItem, Context, Entity, EventEmitter, Image, ImageFormat};
use svm_domain::{JsonValue, VaultItem, VaultProfile};

use crate::{
    core::{Core, CoreEvent, PromptRequest, VaultList},
    i18n::{self, tr_args, Language},
    logo, platform, theme,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Onboarding,
    Locked,
    Main,
}

/// Notifications for views that must react to a change, beyond re-rendering.
#[derive(Clone, Debug)]
pub enum AppEvent {
    /// The vault was locked: views must drop every decrypted value they hold.
    Locked,
    ItemsReloaded,
    /// A prompt needs the user and no window may be open: show one.
    NeedWindow,
    /// Another launch asked for a new item (`--new-item`); see
    /// [`AppState::take_new_item_request`].
    NewItemRequested,
    /// The menubar's Item menu asked for an action on the selected item.
    ItemCommand(ItemCommand),
    /// The sidebar was collapsed or expanded ([`AppState::sidebar_collapsed`]).
    ToggleSidebar,
}

/// Tells, once, what unlocking changed in passkeys saved before they joined logins.
fn migration_notice(merged: usize, converted: usize) -> String {
    let (merged, converted) = (merged.to_string(), converted.to_string());
    match (merged.as_str(), converted.as_str()) {
        ("0", n) => tr_args("%1 passkeys are now logins of their own.", &[n]),
        (n, "0") => tr_args("%1 passkeys moved into their matching logins.", &[n]),
        (m, n) => tr_args(
            "%1 passkeys moved into their matching logins; %2 are now logins of their own.",
            &[m, n],
        ),
    }
    .to_string()
}

/// Actions the menubar's Item menu runs on the item selected in the list.
#[derive(Clone, Debug, PartialEq)]
pub enum ItemCommand {
    Edit,
    ToggleFavorite,
    MoveTo(String),
    Trash,
}

/// Items ready to be listed.
struct ListedItems {
    items: Vec<VaultItem>,
    logos: HashMap<String, Arc<Image>>,
}

impl ListedItems {
    /// Decodes the logos here once rather than for every row drawn.
    fn new(mut items: Vec<VaultItem>) -> Self {
        let logos = items
            .iter_mut()
            .filter_map(|item| {
                let icon = std::mem::take(&mut item.custom_icon);
                Some((item.id.clone(), logo::image(&icon)?))
            })
            .collect();
        Self { items, logos }
    }
}

/// What the workspace shows first, read while the lock screen is still up.
struct LoadedVault {
    migration: Option<(usize, usize)>,
    vaults: VaultList,
    items: Result<ListedItems, String>,
}

impl LoadedVault {
    fn read(core: &Core, active_vault: String) -> Self {
        let migration = core.take_passkey_migration();
        let vaults = core.list_vaults();
        let active = if vaults.vaults.iter().any(|v| v.id == active_vault) {
            active_vault
        } else {
            primary_vault(&vaults.vaults)
        };
        Self {
            migration,
            items: core.list_items(&active).map(ListedItems::new),
            vaults,
        }
    }
}

pub struct AppState {
    pub core: Core,
    /// A message for the workspace to show once ([`AppState::take_notice`]).
    notice: Option<String>,
    pub configured: bool,
    pub unlocked: bool,
    pub vaults: Vec<VaultProfile>,
    pub active_vault: String,
    /// Change it through [`Self::set_items`]. Their logos are in [`Self::logo`].
    pub items: Vec<VaultItem>,
    /// Grows with every change of `items`, so that views holding indices into
    /// it can tell that they are out of date.
    pub items_revision: u64,
    /// Id of the item selected in the workspace list, for the menubar's
    /// Item menu. Set by the workspace; cleared on lock.
    pub selected_item: Option<String>,
    /// Whether the workspace sidebar is collapsed to icons. Kept here so the
    /// View menu can name its entry "Expand" or "Collapse Sidebar".
    pub sidebar_collapsed: bool,
    settings: JsonValue,
    last_activity: Instant,
    /// SHA-256 of the secret this app last put on the clipboard, so it only
    /// ever wipes its own copy (the secret itself is not retained).
    copied_secret_digest: Option<[u8; 32]>,
    /// SSH signing requests waiting for the user, oldest first.
    pub pending_prompts: Vec<PromptRequest>,
    /// Website icons by host; `None` while fetching or when there is none.
    /// Logos the user picked, by item id.
    logos: HashMap<String, Arc<Image>>,
    favicons: HashMap<String, Option<Arc<Image>>>,
    /// Hosts whose icon is still to be fetched, and how many fetches are running.
    favicon_queue: VecDeque<String>,
    favicon_fetches: usize,
    /// Icons wait while the vault door opens.
    favicons_held: bool,
    /// The vault is open and being read; see [`Self::mark_unlocked`].
    loading: bool,
    /// The vault was locked or changed since that reading began.
    load_outdated: bool,
    /// A new item was requested from the command line; the workspace opens
    /// the editor once the vault is unlocked.
    new_item_requested: bool,
}

/// How often the idle check runs; bounds the auto-lock overshoot.
const IDLE_CHECK_INTERVAL: Duration = Duration::from_secs(10);

impl EventEmitter<AppEvent> for AppState {}

impl AppState {
    pub fn new(cx: &mut App) -> Entity<Self> {
        let (core, mut events) = Core::open();
        let settings = core.settings();
        let list = core.list_vaults();
        let state = cx.new(|_| Self {
            notice: None,
            unlocked: core.is_unlocked(),
            configured: list.configured,
            active_vault: primary_vault(&list.vaults),
            vaults: list.vaults,
            items: Vec::new(),
            items_revision: 0,
            selected_item: None,
            sidebar_collapsed: false,
            settings,
            core,
            last_activity: Instant::now(),
            copied_secret_digest: None,
            logos: HashMap::new(),
            favicons: HashMap::new(),
            favicon_queue: VecDeque::new(),
            favicon_fetches: 0,
            favicons_held: false,
            loading: false,
            load_outdated: false,
            new_item_requested: false,
            pending_prompts: Vec::new(),
        });
        state.update(cx, |this, _| this.start_services());

        // Core events arrive from core threads; apply them on the UI thread.
        let weak = state.downgrade();
        cx.spawn(async move |cx| {
            while let Some(event) = events.next().await {
                if weak
                    .update(cx, |this, cx| this.on_core_event(event, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        let weak = state.downgrade();
        cx.spawn(async move |cx| loop {
            cx.background_executor().timer(IDLE_CHECK_INTERVAL).await;
            if weak.update(cx, |this, cx| this.check_idle(cx)).is_err() {
                break;
            }
        })
        .detach();

        let weak = state.downgrade();
        let mut session_locks = platform::session_lock_events();
        cx.spawn(async move |cx| {
            while session_locks.next().await.is_some() {
                let alive = weak.update(cx, |this, cx| {
                    if (this.unlocked || this.loading) && this.setting_bool("lock_on_sleep", true) {
                        this.lock(cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        state
    }

    /// State over `core` without background services or session listeners.
    #[cfg(test)]
    pub fn for_test(core: Core, cx: &mut App) -> Entity<Self> {
        let list = core.list_vaults();
        cx.new(|_| Self {
            notice: None,
            unlocked: core.is_unlocked(),
            configured: list.configured,
            active_vault: primary_vault(&list.vaults),
            vaults: list.vaults,
            items: Vec::new(),
            items_revision: 0,
            selected_item: None,
            sidebar_collapsed: false,
            settings: JsonValue::new_object(),
            core,
            last_activity: Instant::now(),
            copied_secret_digest: None,
            logos: HashMap::new(),
            favicons: HashMap::new(),
            favicon_queue: VecDeque::new(),
            favicon_fetches: 0,
            favicons_held: false,
            loading: false,
            load_outdated: false,
            new_item_requested: false,
            pending_prompts: Vec::new(),
        })
    }

    // ── Background services ────────────────────────────────────────────

    /// Starts the browser bridge and SSH agent as configured.
    fn start_services(&mut self) {
        if self.setting_bool("browser_bridge_enabled", true) {
            self.enable_bridge();
        }
        if self.setting_bool("ssh_agent_enabled", false) {
            let _ = self.core.start_ssh_agent();
        }
        if self.setting_bool("cli_access_enabled", false) {
            let _ = self.core.start_cli_channel();
        }
    }

    fn enable_bridge(&self) {
        if let Err(err) = self.core.start_bridge() {
            eprintln!("[state] start_bridge failed: {err}");
        }
        if let Err(err) = self.core.install_native_host() {
            eprintln!("[state] native host install failed: {err}");
        }
    }

    /// Stops the background services; call before the process exits.
    pub fn shutdown(&mut self) {
        for request in self.pending_prompts.drain(..) {
            self.core.prompt_respond(&request.request_id, false, false);
        }
        let _ = self.core.stop_bridge();
        let _ = self.core.stop_ssh_agent();
        let _ = self.core.stop_cli_channel();
    }

    pub fn set_bridge_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.set_setting("browser_bridge_enabled", JsonValue::Bool(enabled));
        if enabled {
            self.enable_bridge();
        } else {
            let _ = self.core.stop_bridge();
        }
        cx.notify();
    }

    pub fn set_ssh_agent_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.set_setting("ssh_agent_enabled", JsonValue::Bool(enabled));
        let result = if enabled {
            self.core.start_ssh_agent()
        } else {
            self.core.stop_ssh_agent()
        };
        if let Err(err) = result {
            eprintln!("[state] ssh agent toggle failed: {err}");
        }
        cx.notify();
    }

    pub fn set_cli_access_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.set_setting("cli_access_enabled", JsonValue::Bool(enabled));
        let result = if enabled {
            self.core.start_cli_channel()
        } else {
            self.core.stop_cli_channel()
        };
        if let Err(err) = result {
            eprintln!("[state] command line access toggle failed: {err}");
        }
        cx.notify();
    }

    pub fn respond_prompt(
        &mut self,
        request_id: &str,
        approved: bool,
        remember: bool,
        cx: &mut Context<Self>,
    ) {
        self.pending_prompts.retain(|p| p.request_id != request_id);
        self.core.prompt_respond(request_id, approved, remember);
        cx.notify();
    }

    /// Records user input; resets the auto-lock countdown.
    pub fn note_activity(&mut self) {
        self.last_activity = Instant::now();
    }

    fn auto_lock_minutes(&self) -> u64 {
        self.settings.get_i64_or("auto_lock_minutes", 15).max(0) as u64
    }

    fn check_idle(&mut self, cx: &mut Context<Self>) {
        let minutes = self.auto_lock_minutes();
        if !self.unlocked || minutes == 0 {
            return;
        }
        let idle = self.last_activity.elapsed();
        if idle >= Duration::from_secs(minutes * 60) {
            // The core applies its own threshold and emits VaultLocked.
            self.core.report_idle(idle.as_millis() as u64);
            self.lock(cx);
        }
    }

    // ── Clipboard ──────────────────────────────────────────────────────

    /// Copies `value`; a sensitive value is wiped again after the configured
    /// delay and when the vault locks, unless the user copied something else.
    pub fn copy_to_clipboard(&mut self, value: String, sensitive: bool, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(value.clone()));
        if !sensitive {
            self.copied_secret_digest = None;
            return;
        }
        let digest = svm_crypto::sha256(value.as_bytes());
        self.copied_secret_digest = Some(digest);
        let seconds = self.clipboard_clear_seconds();
        if seconds == 0 {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(seconds))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.copied_secret_digest == Some(digest) {
                    this.wipe_own_clipboard(cx);
                }
            });
        })
        .detach();
    }

    fn wipe_own_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(digest) = self.copied_secret_digest.take() else {
            return;
        };
        let current = cx.read_from_clipboard().and_then(|c| c.text());
        if current.is_some_and(|text| svm_crypto::sha256(text.as_bytes()) == digest) {
            cx.write_to_clipboard(ClipboardItem::new_string(String::new()));
        }
    }

    pub fn screen(&self) -> Screen {
        if !self.configured {
            Screen::Onboarding
        } else if !self.unlocked {
            Screen::Locked
        } else {
            Screen::Main
        }
    }

    fn on_core_event(&mut self, event: CoreEvent, cx: &mut Context<Self>) {
        match event {
            CoreEvent::VaultLocked => self.mark_locked(cx),
            CoreEvent::VaultUnlocked => self.mark_unlocked(cx),
            CoreEvent::ItemsChanged => {
                self.load_outdated = true;
                self.refresh_vaults();
                self.reload_items(cx);
            }
            CoreEvent::Prompt(request) => {
                self.pending_prompts.push(request);
                cx.emit(AppEvent::NeedWindow);
                cx.notify();
            }
            CoreEvent::PromptCancelled(id) => {
                self.pending_prompts.retain(|p| p.request_id != id);
                cx.notify();
            }
            CoreEvent::UnlockRequested => {
                if !self.unlocked {
                    cx.emit(AppEvent::NeedWindow);
                }
            }
            CoreEvent::ServicesChanged => cx.notify(),
            CoreEvent::SettingsChanged => self.settings = self.core.settings(),
            CoreEvent::ClipboardCopy(request) => {
                self.copy_to_clipboard(request.value, request.sensitive, cx)
            }
            _ => {}
        }
    }

    // ── Lock lifecycle ─────────────────────────────────────────────────

    /// Called after a successful unlock or first-run setup.
    /// The message left by the last unlock, if any; returned once.
    pub fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }

    /// Loads the vault off the UI thread, where the lock keeps turning, and then
    /// shows it.
    pub fn mark_unlocked(&mut self, cx: &mut Context<Self>) {
        // Told twice: by the core's event and by whoever asked for the unlock.
        if self.unlocked || self.loading {
            return;
        }
        self.loading = true;
        self.load_outdated = false;
        let core = self.core.clone();
        let active = self.active_vault.clone();
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_spawn(async move { LoadedVault::read(&core, active) })
                .await;
            let _ = this.update(cx, |this, cx| this.show_loaded(loaded, cx));
        })
        .detach();
    }

    fn show_loaded(&mut self, loaded: LoadedVault, cx: &mut Context<Self>) {
        self.loading = false;
        if let Some((merged, converted)) = loaded.migration {
            self.notice = Some(migration_notice(merged, converted));
        }
        if !self.core.is_unlocked() {
            // Locked again meanwhile: the lock screen goes back to rest.
            cx.emit(AppEvent::Locked);
            cx.notify();
            return;
        }
        if self.load_outdated {
            self.mark_unlocked(cx);
            return;
        }
        // Some settings are kept inside the vault.
        self.settings = self.core.settings();
        self.apply_vaults(loaded.vaults);
        self.unlocked = true;
        self.last_activity = Instant::now();
        match loaded.items {
            Ok(items) => self.show_items(items),
            Err(err) => eprintln!("[state] list_items failed: {err}"),
        }
        cx.emit(AppEvent::ItemsReloaded);
        cx.notify();
    }

    pub fn lock(&mut self, cx: &mut Context<Self>) {
        let _ = self.core.lock_vault();
        self.mark_locked(cx);
    }

    fn mark_locked(&mut self, cx: &mut Context<Self>) {
        self.load_outdated = true;
        if !self.unlocked {
            return;
        }
        self.unlocked = false;
        self.set_items(Vec::new());
        self.selected_item = None;
        self.favicons_held = false;
        // The next unlock opens a fresh workspace with the sidebar expanded.
        self.sidebar_collapsed = false;
        self.favicons.clear();
        self.favicon_queue.clear();
        if self.settings.get_bool_or("clear_clipboard_on_lock", true) {
            self.wipe_own_clipboard(cx);
        }
        cx.emit(AppEvent::Locked);
        cx.notify();
    }

    pub fn primary_vault_id(&self) -> String {
        primary_vault(&self.vaults)
    }

    // ── Vaults & items ─────────────────────────────────────────────────

    /// Re-reads the vault list; keeps the active vault when it still exists.
    pub fn refresh_vaults(&mut self) {
        let list = self.core.list_vaults();
        self.apply_vaults(list);
    }

    fn apply_vaults(&mut self, list: VaultList) {
        self.configured = list.configured || !list.vaults.is_empty();
        if !list.vaults.iter().any(|v| v.id == self.active_vault) {
            self.active_vault = primary_vault(&list.vaults);
        }
        self.vaults = list.vaults;
    }

    /// Runs a vault-list mutation, then refreshes vaults and items.
    pub fn update_vaults(
        &mut self,
        op: impl FnOnce(&Core) -> Result<(), String>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let result = op(&self.core);
        self.refresh_vaults();
        self.reload_items(cx);
        result
    }

    /// Erases every vault and returns to the setup wizard.
    pub fn factory_reset(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let _ = self.core.stop_ssh_agent();
        self.core.reset_vault()?;
        self.unlocked = false;
        self.configured = false;
        self.vaults.clear();
        self.set_items(Vec::new());
        self.favicons_held = false;
        self.favicons.clear();
        self.favicon_queue.clear();
        self.settings = self.core.settings();
        self.wipe_own_clipboard(cx);
        cx.emit(AppEvent::Locked);
        cx.notify();
        Ok(())
    }

    pub fn set_active_vault(&mut self, vault_id: String, cx: &mut Context<Self>) {
        if self.active_vault != vault_id {
            self.active_vault = vault_id;
            self.reload_items(cx);
        }
    }

    fn set_items(&mut self, items: Vec<VaultItem>) {
        self.show_items(ListedItems::new(items));
    }

    fn show_items(&mut self, listed: ListedItems) {
        self.logos = listed.logos;
        self.items = listed.items;
        self.items_revision += 1;
    }

    pub fn reload_items(&mut self, cx: &mut Context<Self>) {
        if !self.unlocked {
            return;
        }
        match self.core.list_items(&self.active_vault) {
            Ok(items) => self.set_items(items),
            Err(err) => eprintln!("[state] list_items failed: {err}"),
        }
        cx.emit(AppEvent::ItemsReloaded);
        cx.notify();
    }

    pub fn request_new_item(&mut self, cx: &mut Context<Self>) {
        self.new_item_requested = true;
        cx.emit(AppEvent::NewItemRequested);
    }

    /// Consumes a pending command-line new-item request.
    /// Asks the workspace to run `command` on the selected item.
    pub fn item_command(&mut self, command: ItemCommand, cx: &mut Context<Self>) {
        if self.unlocked && self.selected_item.is_some() {
            cx.emit(AppEvent::ItemCommand(command));
        }
    }

    /// Asks the workspace to collapse or expand its sidebar (View menu).
    /// Collapses or expands the workspace sidebar (View menu, Ctrl+B).
    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        if self.unlocked {
            self.sidebar_collapsed = !self.sidebar_collapsed;
            cx.emit(AppEvent::ToggleSidebar);
            cx.notify();
        }
    }

    pub fn take_new_item_request(&mut self) -> bool {
        std::mem::take(&mut self.new_item_requested)
    }

    /// The logo the user picked for a listed item.
    pub fn logo(&self, item_id: &str) -> Option<Arc<Image>> {
        self.logos.get(item_id).cloned()
    }

    /// The website icon for `url`, once fetched (opt-in: the domain is sent
    /// to the website).
    pub fn favicon(&self, url: &str) -> Option<Arc<Image>> {
        if !self.setting_bool("favicon_fetch_enabled", false) {
            return None;
        }
        self.favicons.get(&favicon_host(url)?)?.clone()
    }

    /// Starts fetching the icons of `urls` not requested yet.
    pub fn request_favicons(&mut self, urls: Vec<String>, cx: &mut Context<Self>) {
        if !self.unlocked || !self.setting_bool("favicon_fetch_enabled", false) {
            return;
        }
        for host in urls.iter().filter_map(|url| favicon_host(url)) {
            if self.favicons.contains_key(&host) {
                continue;
            }
            self.favicons.insert(host.clone(), None);
            self.favicon_queue.push_back(host);
        }
        self.start_favicon_fetches(cx);
    }

    /// While held, requested icons wait: each one that arrives redraws the window.
    pub fn hold_favicons(&mut self, hold: bool, cx: &mut Context<Self>) {
        self.favicons_held = hold;
        self.start_favicon_fetches(cx);
    }

    fn start_favicon_fetches(&mut self, cx: &mut Context<Self>) {
        while !self.favicons_held
            && self.favicon_fetches < MAX_FAVICON_FETCHES
            && self.fetch_next_favicon(cx)
        {}
    }

    /// Starts fetching the next queued icon; `false` when there is none.
    fn fetch_next_favicon(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(host) = self.favicon_queue.pop_front() else {
            return false;
        };
        self.favicon_fetches += 1;
        let request = self.core.favicon_request(&host);
        cx.spawn(async move |this, cx| {
            if let Some(request) = request {
                let (request, cached) = cx
                    .background_spawn(async move {
                        let cached = request.cached();
                        (request, cached)
                    })
                    .await;
                if let Some(data) = cached.data {
                    let _ = this.update(cx, |this, cx| this.show_favicon(&host, data, cx));
                }
                if cached.needs_download {
                    let data = cx.background_spawn(async move { request.download() }).await;
                    if let Some(data) = data {
                        let _ = this.update(cx, |this, cx| this.show_favicon(&host, data, cx));
                    }
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.favicon_fetches -= 1;
                this.start_favicon_fetches(cx);
            });
        })
        .detach();
        true
    }

    fn show_favicon(&mut self, host: &str, data: Vec<u8>, cx: &mut Context<Self>) {
        let Some(format) = sniff_image_format(&data) else {
            return;
        };
        // Locking the vault meanwhile forgot the icons.
        if let Some(icon) = self.favicons.get_mut(host) {
            *icon = Some(Arc::new(Image::from_bytes(format, data)));
            cx.notify();
        }
    }

    // ── Preferences ────────────────────────────────────────────────────

    pub fn dark_theme(&self) -> bool {
        self.settings.get_str_or("theme", "dark") != "light"
    }

    pub fn language(&self) -> Language {
        Language::from_code(
            self.settings
                .get_str_or("language", Language::DEFAULT.code()),
        )
    }

    /// Seconds after which a copied secret is wiped from the clipboard
    /// (0 disables the wipe).
    pub fn clipboard_clear_seconds(&self) -> u64 {
        self.settings
            .get_i64_or("clipboard_clear_seconds", 30)
            .max(0) as u64
    }

    pub fn set_dark_theme(&mut self, dark: bool, cx: &mut Context<Self>) {
        self.set_setting(
            "theme",
            JsonValue::String(if dark { "dark" } else { "light" }.into()),
        );
        theme::apply(dark, None, cx);
        cx.notify();
    }

    pub fn set_language(&mut self, language: Language, cx: &mut Context<Self>) {
        self.set_setting("language", JsonValue::String(language.code().into()));
        i18n::set_language(language);
        cx.refresh_windows();
        cx.notify();
    }

    pub fn setting_bool(&self, key: &str, default: bool) -> bool {
        self.settings.get_bool_or(key, default)
    }

    pub fn setting_i64(&self, key: &str, default: i64) -> i64 {
        self.settings.get_i64_or(key, default)
    }

    pub fn setting_str(&self, key: &str, default: &str) -> String {
        self.settings.get_str_or(key, default).to_string()
    }

    /// Stores a plain preference (one without side effects).
    pub fn set_preference(&mut self, key: &str, value: JsonValue, cx: &mut Context<Self>) {
        self.set_setting(key, value);
        cx.notify();
    }

    pub fn set_launch_on_startup(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.set_setting("launch_on_startup", JsonValue::Bool(enabled));
        if let Err(err) = platform::set_launch_on_startup(enabled) {
            eprintln!("[state] autostart update failed: {err}");
        }
        cx.notify();
    }

    /// Turns biometric unlock on or off; returns whether it took effect.
    pub fn set_biometric_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) -> bool {
        let result = if enabled {
            // The unlocked session supplies the key; no password needed.
            self.core.enable_biometric("")
        } else {
            self.core.disable_biometric()
        };
        let ok = result.is_ok();
        if ok {
            self.set_setting("biometric_enabled", JsonValue::Bool(enabled));
        }
        cx.notify();
        ok
    }
    fn set_setting(&mut self, key: &str, value: JsonValue) {
        // Re-read first: the core writes this file too.
        self.settings = self.core.settings();
        if self.settings.as_object().is_none() {
            self.settings = JsonValue::new_object();
        }
        self.settings.insert(key, value);
        if let Err(err) = self.core.save_settings(&self.settings) {
            eprintln!("[state] save_settings failed: {err}");
        }
    }
}

fn primary_vault(vaults: &[VaultProfile]) -> String {
    vaults
        .iter()
        .find(|v| v.is_default)
        .or_else(|| vaults.first())
        .map(|v| v.id.clone())
        .unwrap_or_else(|| "personal".to_string())
}

/// Icons fetched at once. Each one blocks a background thread, for seconds when
/// the website does not answer.
const MAX_FAVICON_FETCHES: usize = 3;

/// The host part of a website URL (`https://www.github.com/x` → `www.github.com`).
fn favicon_host(url: &str) -> Option<String> {
    let url = url.trim();
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    let host = host.split(':').next()?.to_ascii_lowercase();
    (host.contains('.') && !host.is_empty()).then_some(host)
}

/// Recognises the image formats websites serve as icons.
fn sniff_image_format(bytes: &[u8]) -> Option<ImageFormat> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some(ImageFormat::Png),
        [0xFF, 0xD8, ..] => Some(ImageFormat::Jpeg),
        [0, 0, 1, 0, ..] => Some(ImageFormat::Ico),
        [b'G', b'I', b'F', ..] => Some(ImageFormat::Gif),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some(ImageFormat::Webp),
        [b'B', b'M', ..] => Some(ImageFormat::Bmp),
        _ => {
            let head = String::from_utf8_lossy(&bytes[..bytes.len().min(256)]).to_ascii_lowercase();
            head.contains("<svg").then_some(ImageFormat::Svg)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favicon_host_extracts_the_domain() {
        assert_eq!(
            favicon_host("https://github.com/login").as_deref(),
            Some("github.com")
        );
        assert_eq!(
            favicon_host("WWW.Example.org:8443/x?y").as_deref(),
            Some("www.example.org")
        );
        assert_eq!(
            favicon_host("ftp://user@files.example.net").as_deref(),
            Some("files.example.net")
        );
        assert_eq!(favicon_host("localhost"), None);
        assert_eq!(favicon_host(""), None);
    }

    #[test]
    fn sniffs_common_icon_formats() {
        assert!(matches!(
            sniff_image_format(b"\x89PNG\r\n"),
            Some(ImageFormat::Png)
        ));
        assert!(matches!(
            sniff_image_format(&[0, 0, 1, 0, 1, 0]),
            Some(ImageFormat::Ico)
        ));
        assert!(matches!(
            sniff_image_format(b"<?xml?><svg/>"),
            Some(ImageFormat::Svg)
        ));
        assert!(sniff_image_format(b"<html>").is_none());
    }

    #[gpui_kit::test]
    fn a_change_while_the_vault_is_read_is_not_missed(cx: &mut gpui_kit::TestAppContext) {
        let dir = std::env::temp_dir().join("svm-desktop-load-outdated");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let core = Core::open_at(&dir);
        core.create_initial_vault("Personal", "correct horse battery", "recovery-key")
            .expect("vault");
        core.lock_vault().expect("lock");
        let state = cx.update(|cx| AppState::for_test(core.clone(), cx));
        let vault = state.read_with(cx, |s, _| s.primary_vault_id());
        core.unlock(&vault, "correct horse battery")
            .expect("unlock");
        state.update(cx, |s, cx| {
            s.loading = true;
            let before = LoadedVault::read(&core, vault.clone());
            core.upsert_item(&VaultItem {
                title: "Added meanwhile".into(),
                vault_id: vault.clone(),
                ..Default::default()
            })
            .expect("item");
            s.on_core_event(CoreEvent::ItemsChanged, cx);
            s.show_loaded(before, cx);
            assert!(!s.unlocked);
        });
        cx.run_until_parked();
        state.read_with(cx, |s, _| {
            assert!(s.unlocked);
            assert_eq!(s.items.len(), 1);
        });
        let _ = std::fs::remove_dir_all(&dir);
    }
}
