//! Item inspector: read-only details with reveal/copy and a live one-time
//! code, and the editor used both for new items and for changes.

use std::{
    collections::HashSet,
    path::PathBuf,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::date_picker::{DatePicker, DatePickerState};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{h_flex, v_flex, Disableable as _, Side, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    div, px, relative, AnyElement, App, Context, Entity, EventEmitter, FontWeight, Hsla, Image,
    SharedString, Subscription, Task, Window,
};
use svm_domain::{
    detect_card_type, env_field_kind, field_suggestions, item_field, parse_dotenv,
    parse_field_list, AutofillMode, Category, CustomField, DatabaseEngine, FieldKind, ListEntry,
    SecretRef, SshAgentMode, VaultItem, Website, BANK_ACCOUNT_TYPES, CARD_TYPES, DATABASE_ENGINES,
    GROUP_ADDITIONAL, WALLET_NETWORKS, WALLET_TYPES, WIFI_SECURITY_TYPES,
};
use svm_ssh_agent::{
    generate_ssh_keypair, inspect_private_key, GeneratedSshKey, SshKeyAlgorithm, SshKeyError,
};

use super::fields::{self, Field, FieldSpec, ALL_CATEGORIES};
use super::{dialogs, history, wifi_qr};
use crate::{
    core::Attachment,
    i18n::{tr, tr_args},
    logo,
    state::{AppEvent, AppState},
    theme::{metrics, Palette},
    widgets::{self, Tone},
};

pub enum DetailEvent {
    /// An item was created or updated; carries its id.
    Saved(String),
    /// The shown item left the current view (trashed, restored or purged).
    Removed,
    /// The shown item changed in place (e.g. favourite toggled).
    Changed,
    /// The editor was dismissed without saving.
    EditorClosed,
}

struct CustomFieldEditor {
    id: String,
    /// See [`CustomField::group`].
    group: String,
    kind: FieldKind,
    label: Entity<InputState>,
    value: CustomValue,
    /// A value with line breaks, which the input shows on one line.
    multiline: Option<String>,
}

/// The text as entered: the original `multiline` one if it was not changed.
fn untouched(multiline: Option<&String>, value: String) -> String {
    match multiline {
        Some(original) if single_line(original) == value => original.clone(),
        _ => value,
    }
}

/// The value control of a custom field, matching its kind.
enum CustomValue {
    /// Text and concealed fields, and date fields whose stored value is not
    /// an ISO date (kept verbatim rather than dropped).
    Text(Entity<InputState>),
    /// Ordered values of a list field, text or concealed.
    List(Vec<Entity<InputState>>),
    /// Yes/no fields.
    Flag(bool),
    /// Date fields, stored as `YYYY-MM-DD`.
    Date(Entity<DatePickerState>),
}

/// Stored representation of a yes/no custom field.
fn flag_value(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "true" | "1" | "yes" | "on"
    )
}

/// Parses a stored `YYYY-MM-DD` custom-field date.
fn parse_field_date(value: &str) -> Option<jiff::civil::Date> {
    jiff::civil::Date::strptime("%Y-%m-%d", value.trim()).ok()
}

impl CustomValue {
    fn list<'a>(
        kind: FieldKind,
        values: impl IntoIterator<Item = &'a str>,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        Self::List(
            values
                .into_iter()
                .map(|value| list_value_input(kind, value, window, cx))
                .collect(),
        )
    }

    fn new(kind: FieldKind, value: &str, window: &mut Window, cx: &mut App) -> Self {
        let text = |masked: bool, window: &mut Window, cx: &mut App| {
            let value = value.to_string();
            cx.new(|cx| {
                InputState::new(window, cx)
                    .masked(masked)
                    .placeholder(tr("Value"))
                    .default_value(value)
            })
        };
        match kind {
            FieldKind::Boolean => Self::Flag(flag_value(value)),
            FieldKind::Date if value.trim().is_empty() || parse_field_date(value).is_some() => {
                let date = parse_field_date(value);
                Self::Date(cx.new(|cx| {
                    let mut state = DatePickerState::new(window, cx).date_format("%Y-%m-%d");
                    if let Some(date) = date {
                        state.set_date(date, window, cx);
                    }
                    state
                }))
            }
            FieldKind::Concealed => Self::Text(text(true, window, cx)),
            FieldKind::Text | FieldKind::Date => Self::Text(text(false, window, cx)),
        }
    }

    fn value(&self, cx: &App) -> String {
        match self {
            Self::Text(input) => input.read(cx).value().to_string(),
            Self::List(inputs) => inputs
                .iter()
                .map(|input| input.read(cx).value().trim().to_string())
                .filter(|value| !value.is_empty())
                .collect::<Vec<_>>()
                .join("\n"),
            Self::Flag(on) => on.to_string(),
            Self::Date(picker) => match picker.read(cx).date() {
                gpui_kit::component::calendar::Date::Single(Some(date)) => {
                    date.strftime("%Y-%m-%d").to_string()
                }
                _ => String::new(),
            },
        }
    }
}

fn list_value_input(
    kind: FieldKind,
    value: &str,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    let value = value.to_string();
    cx.new(|cx| {
        InputState::new(window, cx)
            .masked(kind == FieldKind::Concealed)
            .placeholder(tr("Value"))
            .default_value(value)
    })
}

/// A pasted list waiting to become a custom field. It lives in the editor, so
/// the pasted secrets are dropped with it (save, cancel, vault lock).
struct ListImport {
    /// Parsed values and whether each one is selected.
    entries: Vec<(ListEntry, bool)>,
    /// Name of the one field that holds the list.
    name: Entity<InputState>,
    concealed: bool,
    revealed: bool,
    /// Set when the list was pasted into a custom field's value input.
    source: Option<PasteSource>,
}

struct PasteSource {
    /// Id of the custom field the paste was aimed at.
    field_id: String,
    /// The input itself, and the pasted text on one line, for inserting it
    /// there after all.
    input: Entity<InputState>,
    text: String,
}

/// Most values one pasted list may hold.
const MAX_LIST_ENTRIES: usize = 100;

/// Joins pasted lines with spaces: a single-line input drops the line breaks
/// and would otherwise glue the values together.
fn single_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Splits the selected `entries` into the values of the list, in order, and
/// the `label: value` pairs, which become fields of their own.
fn selected_values(entries: &[(ListEntry, bool)]) -> (Vec<String>, Vec<(String, String)>) {
    let mut values = Vec::new();
    let mut labelled = Vec::new();
    for (entry, _) in entries.iter().filter(|(_, selected)| *selected) {
        match &entry.label {
            Some(label) => labelled.push((label.clone(), entry.value.clone())),
            None => values.push(entry.value.clone()),
        }
    }
    (values, labelled)
}

/// Title of the card holding the fields the user named.
fn custom_title(category: Category) -> &'static str {
    match category {
        Category::Environment => "Variables",
        _ => "Custom Fields",
    }
}

fn new_custom_field_id() -> String {
    let mut raw = [0u8; 8];
    svm_crypto::random_bytes(&mut raw);
    format!(
        "cf-{}",
        raw.iter().map(|b| format!("{b:02x}")).collect::<String>()
    )
}

/// Short name of an autofill rule, for the button that picks it.
fn autofill_short(mode: AutofillMode) -> SharedString {
    tr(match mode {
        AutofillMode::Anywhere => "Anywhere",
        AutofillMode::ExactHost => "Exact Host",
        AutofillMode::HostPort => "Host and Port",
        AutofillMode::Never => "Never Fill",
    })
}

/// Full name of an autofill rule, for its menu entry.
fn autofill_label(mode: AutofillMode) -> SharedString {
    tr(match mode {
        AutofillMode::Anywhere => "Fill anywhere on this website",
        AutofillMode::ExactHost => "Only fill on this exact host",
        AutofillMode::HostPort => "Only fill on this exact host and port",
        AutofillMode::Never => "Never fill on this website",
    })
}

/// What `mode` does for `url`, naming the actual site; `None` without a host.
fn autofill_caption(mode: AutofillMode, url: &str) -> Option<SharedString> {
    let host = svm_webauthn::extract_normalized_host(url)?;
    Some(match mode {
        AutofillMode::Anywhere => match svm_webauthn::registrable_domain(&host) {
            Some(domain) => tr_args(
                "This item will fill anywhere on %1, including its subdomains.",
                &[&domain],
            ),
            None => tr_args("This item will fill only on %1.", &[&host]),
        },
        AutofillMode::ExactHost => tr_args(
            "This item will fill only on %1, never on its subdomains or parent domains.",
            &[&host],
        ),
        AutofillMode::HostPort => tr_args(
            "This item will fill only on %1 and the port of this address.",
            &[&host],
        ),
        AutofillMode::Never => tr_args(
            "This website is ignored when filling on %1; it is kept as a link.",
            &[&host],
        ),
    })
}

/// An additional website being edited.
struct WebsiteEditor {
    url: Entity<InputState>,
    autofill: AutofillMode,
}

struct Editor {
    is_new: bool,
    category: Category,
    title: Entity<InputState>,
    inputs: Vec<(FieldSpec, Entity<InputState>)>,
    /// Autofill rule of the primary website, edited among `inputs`.
    website_autofill: AutofillMode,
    additional_websites: Vec<WebsiteEditor>,
    notes: Entity<TextareaState>,
    custom: Vec<CustomFieldEditor>,
    list_import: Option<ListImport>,
    /// Titles of the optional field groups that are unfolded.
    open_groups: HashSet<&'static str>,
    /// The SSH key pair being generated.
    generating_ssh: Option<Task<()>>,
    /// How the SSH agent treats the key.
    ssh_agent_mode: SshAgentMode,
    /// Whether AI assistants may run commands with the environment.
    ai_access: bool,
    /// The database engine last recognised in the type input.
    engine: Option<&'static DatabaseEngine>,
    _engine_watch: Option<Subscription>,
    /// See [`VaultItem::custom_icon`], and the image it holds.
    custom_icon: String,
    logo: Option<Arc<Image>>,
    /// The picture being chosen or scaled; dropped with the editor.
    choosing_logo: Option<Task<()>>,
}

pub struct ItemDetail {
    state: Entity<AppState>,
    /// Full (decrypted) record of the shown item.
    item: Option<VaultItem>,
    editor: Option<Editor>,
    revealed: HashSet<Field>,
    revealed_custom: HashSet<String>,
    totp: Option<(String, i32, i32)>,
    confirm_purge: bool,
    /// Why the SSH agent cannot use the shown item's key.
    ssh_problem: Option<SharedString>,
    error: Option<SharedString>,
    attachments: Vec<Attachment>,
    /// Id of the copy button showing its confirmation, and the timer ending it.
    copied: Option<(SharedString, Task<()>)>,
    /// Credential ids of the passkeys showing their technical details.
    open_passkeys: HashSet<String>,
    /// Credential id of the passkey whose Remove button asks for confirmation.
    confirm_remove_passkey: Option<String>,
    /// The logo the user picked for the shown item.
    logo: Option<Arc<Image>>,
    _totp_task: Option<Task<()>>,
}

/// How long a revealed secret stays visible.
const REVEAL_DURATION: Duration = Duration::from_secs(10);

/// How long a copy button shows that it copied.
const COPIED_DURATION: Duration = Duration::from_millis(1500);

impl EventEmitter<DetailEvent> for ItemDetail {}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl ItemDetail {
    pub fn new(state: Entity<AppState>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&state, |this, _, event: &AppEvent, cx| {
            if matches!(event, AppEvent::Locked) {
                this.clear(cx);
            }
        })
        .detach();
        Self {
            state,
            item: None,
            editor: None,
            revealed: HashSet::new(),
            revealed_custom: HashSet::new(),
            totp: None,
            confirm_purge: false,
            ssh_problem: None,
            error: None,
            attachments: Vec::new(),
            copied: None,
            open_passkeys: HashSet::new(),
            confirm_remove_passkey: None,
            logo: None,
            _totp_task: None,
        }
    }

    /// Drops every decrypted value this view holds.
    fn clear(&mut self, cx: &mut Context<Self>) {
        self.item = None;
        self.editor = None;
        self.revealed.clear();
        self.revealed_custom.clear();
        self.totp = None;
        self.confirm_purge = false;
        self.ssh_problem = None;
        self.error = None;
        self.attachments.clear();
        self.copied = None;
        self.open_passkeys.clear();
        self.logo = None;
        self.confirm_remove_passkey = None;
        self._totp_task = None;
        cx.notify();
    }

    fn reload_attachments(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.item.as_ref().map(|i| i.id.clone()) else {
            return;
        };
        let core = self.state.read(cx).core.clone();
        self.attachments = core.list_attachments(&id).unwrap_or_default();
        cx.notify();
    }

    fn attach_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item_id) = self.item.as_ref().map(|i| i.id.clone()) else {
            return;
        };
        let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Attach Encrypted File")),
        });
        let core = self.state.read(cx).core.clone();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let path = path.to_string_lossy().to_string();
            let result = cx
                .background_spawn(async move { core.add_attachment(&item_id, &path) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                if let Err(err) = result {
                    window.push_notification(tr_args("Attach Failed: %1", &[&err]), cx);
                }
                this.reload_attachments(cx);
            });
        })
        .detach();
    }

    fn export_attachment(
        &mut self,
        attachment: Attachment,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        let target = cx.prompt_for_new_path(&home, Some(&attachment.file_name));
        let core = self.state.read(cx).core.clone();
        cx.spawn_in(window, async move |_, cx| {
            let Ok(Ok(Some(path))) = target.await else {
                return;
            };
            let shown = path.display().to_string();
            let path = path.to_string_lossy().to_string();
            let result = cx
                .background_spawn(async move { core.export_attachment(&attachment.id, &path) })
                .await;
            let _ = cx.update(|window, cx| match result {
                Ok(()) => {
                    window.push_notification(tr_args("Decrypted file saved to %1", &[&shown]), cx)
                }
                Err(err) => window.push_notification(err, cx),
            });
        })
        .detach();
    }

    fn delete_attachment(
        &mut self,
        attachment: Attachment,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let core = self.state.read(cx).core.clone();
        let view = cx.entity().downgrade();
        dialogs::ask(
            window,
            cx,
            dialogs::Question {
                title: tr("Delete Attachment?"),
                message: tr_args(
                    "\"%1\" will be permanently deleted.",
                    &[&attachment.file_name],
                ),
                ok: tr("Delete"),
                cancel: tr("Cancel"),
                danger: true,
            },
            move |yes, window, cx| {
                if !yes {
                    return;
                }
                if let Err(err) = core.delete_attachment(&attachment.id) {
                    window.push_notification(err, cx);
                }
                let _ = view.update(cx, |this, cx| this.reload_attachments(cx));
            },
        );
    }

    fn open_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.item.as_ref().map(|i| i.id.clone()) else {
            return;
        };
        let view = cx.entity().downgrade();
        let shown = id.clone();
        history::open(
            self.state.clone(),
            id,
            move |window, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.show(Some(shown.clone()), window, cx);
                    cx.emit(DetailEvent::Changed);
                });
            },
            window,
            cx,
        );
    }

    fn open_wifi_qr(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(item) = &self.item {
            wifi_qr::open(self.state.clone(), item.id.clone(), window, cx);
        }
    }

    /// Hides a revealed secret again after [`REVEAL_DURATION`].
    fn schedule_hide(
        &mut self,
        field: Option<Field>,
        custom: Option<String>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REVEAL_DURATION).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(field) = field {
                    this.revealed.remove(&field);
                }
                if let Some(id) = &custom {
                    this.revealed_custom.remove(id);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn generate_password(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, input)) = self.editor.as_ref().and_then(|e| e.inputs.get(index)) else {
            return;
        };
        let password = svm_crypto::password::generate_password(
            r#"{"length":20,"uppercase":true,"lowercase":true,"digits":true,"symbols":true}"#,
        );
        input.update(cx, |input, cx| input.set_value(password, window, cx));
    }

    /// Fills the 2FA secret from a QR code: an image on the clipboard, or
    /// else an image file the user picks.
    fn scan_qr(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, input)) = self.editor.as_ref().and_then(|e| e.inputs.get(index)) else {
            return;
        };
        let input = input.downgrade();
        let core = self.state.read(cx).core.clone();
        let clipboard_image = cx.read_from_clipboard().and_then(|item| {
            item.entries().iter().find_map(|entry| match entry {
                gpui_kit::ClipboardEntry::Image(image) => Some(image.bytes().to_vec()),
                _ => None,
            })
        });
        let picked = clipboard_image.is_none().then(|| {
            cx.prompt_for_paths(gpui_kit::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(tr("Select 2FA QR Code Image")),
            })
        });
        cx.spawn_in(window, async move |_, cx| {
            let bytes = match (clipboard_image, picked) {
                (Some(bytes), _) => bytes,
                (None, Some(picked)) => {
                    let Ok(Ok(Some(paths))) = picked.await else {
                        return;
                    };
                    let Some(path) = paths.into_iter().next() else {
                        return;
                    };
                    std::fs::read(&path).unwrap_or_default()
                }
                (None, None) => return,
            };
            let result = cx
                .background_spawn(async move {
                    let rgba = image::load_from_memory(&bytes)
                        .map_err(|_| tr("Could not load the selected image file.").to_string())?
                        .to_rgba8();
                    core.decode_totp_qr(rgba.width(), rgba.height(), rgba.as_raw())
                        .ok()
                        .filter(|secret| !secret.is_empty())
                        .ok_or_else(|| {
                            tr("No valid QR code could be detected in the image.").to_string()
                        })
                })
                .await;
            let _ = cx.update(|window, cx| match result {
                Ok(secret) => {
                    let _ = input.update(cx, |input, cx| input.set_value(secret, window, cx));
                }
                Err(err) => window.push_notification(err, cx),
            });
        })
        .detach();
    }

    /// Makes the picture in a file the user picks the logo of the edited item.
    fn choose_logo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Select Logo Image")),
        });
        let picked = async move {
            let Ok(Ok(Some(paths))) = picked.await else {
                return None;
            };
            paths.into_iter().next()
        };
        self.prepare_logo(
            picked,
            |path: PathBuf| logo::prepare_file(&path),
            window,
            cx,
        );
    }

    fn paste_logo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let image = cx.read_from_clipboard().and_then(|item| {
            item.entries().iter().find_map(|entry| match entry {
                gpui_kit::ClipboardEntry::Image(image) => Some(image.bytes().to_vec()),
                _ => None,
            })
        });
        let Some(image) = image else {
            window.push_notification(tr("The clipboard does not contain an image."), cx);
            return;
        };
        let image = std::future::ready(Some(image));
        self.prepare_logo(image, |bytes: Vec<u8>| logo::prepare(&bytes), window, cx);
    }

    /// Scales the picture from `source` in the background, as photos take a while.
    fn prepare_logo<T: Send + 'static>(
        &mut self,
        source: impl std::future::Future<Output = Option<T>> + 'static,
        prepare: fn(T) -> Result<String, SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        editor.choosing_logo = Some(cx.spawn_in(window, async move |this, cx| {
            let Some(source) = source.await else { return };
            let icon = cx.background_spawn(async move { prepare(source) }).await;
            let _ = this.update_in(cx, |this, window, cx| match icon {
                Ok(icon) => this.set_logo(icon, cx),
                Err(err) => window.push_notification(err, cx),
            });
        }));
    }

    /// Sets the logo of the edited item; an empty `icon` brings the default back.
    fn set_logo(&mut self, icon: String, cx: &mut Context<Self>) {
        if let Some(editor) = &mut self.editor {
            editor.logo = logo::image(&icon);
            editor.custom_icon = icon;
            cx.notify();
        }
    }

    /// The logo in the editor: a button with the ways to change it.
    fn render_logo_button(
        &self,
        editor: &Editor,
        website_url: &str,
        tone: Hsla,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = *Palette::get(cx);
        let detail = cx.entity().downgrade();
        let custom = !editor.custom_icon.is_empty();
        let logo = self.render_logo(editor.category, website_url, editor.logo.clone(), tone, cx);
        Button::new("edit-logo")
            .ghost()
            .size(px(56.))
            .p_0()
            .flex_none()
            .tooltip(tr("Change Logo"))
            .child(
                div().relative().child(logo).child(
                    div()
                        .absolute()
                        .right(px(-4.))
                        .bottom(px(-4.))
                        .size(px(20.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .border_1()
                        .border_color(p.border)
                        .bg(p.background)
                        .child(widgets::icon("edit", px(11.), p.muted_foreground)),
                ),
            )
            .dropdown_menu(move |menu, _, _| {
                let entry = |label: &str, run: fn(&mut Self, &mut Window, &mut Context<Self>)| {
                    let detail = detail.clone();
                    widgets::menu_item(tr(label)).on_click(move |_, window, cx| {
                        let _ = detail.update(cx, |this, cx| run(this, window, cx));
                    })
                };
                menu.min_w(px(200.))
                    .item(entry("Choose Image...", Self::choose_logo))
                    .item(entry("Paste from Clipboard", Self::paste_logo))
                    .when(custom, |menu| {
                        menu.item(entry("Use Default Logo", |this, _, cx| {
                            this.set_logo(String::new(), cx)
                        }))
                    })
            })
            .into_any_element()
    }

    /// Fills the SSH fields with a new key pair. It is made in the background,
    /// as RSA takes a while, and saved with the item.
    fn generate_ssh_key(
        &mut self,
        algorithm: SshKeyAlgorithm,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        let job = cx
            .background_spawn(async move { generate_ssh_keypair(algorithm, "user@secure-vault") });
        // Dropped with the editor, so a closed form is never filled in.
        editor.generating_ssh = Some(cx.spawn_in(window, async move |this, cx| {
            let generated = job.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.fill_ssh_key(algorithm, generated, window, cx)
            });
        }));
        cx.notify();
    }

    fn fill_ssh_key(
        &mut self,
        algorithm: SshKeyAlgorithm,
        generated: Result<GeneratedSshKey, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        if let Some(task) = editor.generating_ssh.take() {
            task.detach();
        }
        match generated {
            Ok(key) => {
                for (spec, input) in &editor.inputs {
                    let value = match spec.field {
                        Field::SshPrivateKey => single_line(&key.private_key_pem),
                        Field::SshPublicKey => key.public_key_openssh.clone(),
                        Field::SshFingerprint => key.fingerprint_sha256.clone(),
                        // The passphrase of the key before; the new one has none.
                        Field::Password => String::new(),
                        _ => continue,
                    };
                    input.update(cx, |input, cx| input.set_value(value, window, cx));
                }
                if editor.title.read(cx).value().trim().is_empty() {
                    let title = tr_args("SSH Key (%1)", &[algorithm.name()]);
                    editor
                        .title
                        .update(cx, |input, cx| input.set_value(title, window, cx));
                }
            }
            Err(err) => self.error = Some(err.into()),
        }
        cx.notify();
    }

    /// What the private key input holds: its type and fingerprint, or why it
    /// cannot be used.
    fn ssh_key_caption(editor: &Editor, text: &str, cx: &App) -> Option<(SharedString, bool)> {
        if text.trim().is_empty() {
            return None;
        }
        let problem = |err: SshKeyError| Some((tr_args(err.message(), &[err.detail()]), true));
        let info = match inspect_private_key(text) {
            Ok(info) => info,
            Err(err) => return problem(err),
        };
        let has_passphrase = editor.inputs.iter().any(|(spec, input)| {
            spec.field == Field::Password && !input.read(cx).value().is_empty()
        });
        if info.encrypted && !has_passphrase {
            return problem(SshKeyError::PassphraseRequired);
        }
        let name = info.name()?;
        Some((
            tr_args(
                "%1 key. The public key and fingerprint are filled in when you save.",
                &[&name],
            ),
            false,
        ))
    }

    /// The private key on one masked line; a pasted key keeps its line breaks
    /// as spaces, and saving restores them.
    fn render_private_key_input(
        &self,
        editor: &Editor,
        input: &Entity<InputState>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = *Palette::get(cx);
        let caption = Self::ssh_key_caption(editor, &input.read(cx).value(), cx);
        let target = input.clone();
        v_flex()
            .gap_1()
            .child(
                Input::new(input)
                    .mask_toggle()
                    .on_paste(move |clipboard, window, cx| {
                        let Some(text) = clipboard.text().filter(|t| t.contains('\n')) else {
                            return false;
                        };
                        target.update(cx, |input, cx| {
                            input.replace(single_line(&text), window, cx)
                        });
                        true
                    }),
            )
            .when_some(caption, |el, (text, problem)| {
                el.child(
                    div()
                        .text_xs()
                        .text_color(if problem {
                            p.warning
                        } else {
                            p.muted_foreground
                        })
                        .child(text),
                )
            })
            .into_any_element()
    }

    pub fn show(&mut self, id: Option<String>, _window: &mut Window, cx: &mut Context<Self>) {
        self.clear(cx);
        let Some(id) = id else { return };
        let core = self.state.read(cx).core.clone();
        match core.get_item(&id) {
            Ok(item) => {
                if item.has_totp {
                    self.start_totp(item.id.clone(), cx);
                }
                if item.category == Category::SshKey {
                    self.ssh_problem = core
                        .ssh_agent_status()
                        .problems
                        .iter()
                        .find(|problem| problem.item_id == item.id)
                        .map(|problem| problem.message());
                }
                self.logo = logo::image(&item.custom_icon);
                self.item = Some(item);
                self.reload_attachments(cx);
            }
            Err(err) => self.error = Some(err.into()),
        }
        cx.notify();
    }

    pub fn create(&mut self, category: Category, window: &mut Window, cx: &mut Context<Self>) {
        self.clear(cx);
        let item = VaultItem {
            category,
            vault_id: self.state.read(cx).active_vault.clone(),
            ..VaultItem::default()
        };
        self.editor = Some(Self::build_editor(&item, true, window, cx));
        self.item = Some(item);
        self.watch_engine(window, cx);
        if let Some(editor) = &self.editor {
            editor.title.update(cx, |input, cx| input.focus(window, cx));
        }
        cx.notify();
    }

    fn start_totp(&mut self, item_id: String, cx: &mut Context<Self>) {
        let core = self.state.read(cx).core.clone();
        self.totp = core.totp(&item_id, now_unix());
        self._totp_task = Some(cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let code = core.totp(&item_id, now_unix());
            if this
                .update(cx, |this, cx| {
                    this.totp = code;
                    cx.notify();
                })
                .is_err()
            {
                break;
            }
        }));
    }

    // ── Clipboard ──────────────────────────────────────────────────────

    /// Copies `value` and confirms it on the copy button `button`.
    fn copy(
        &mut self,
        button: SharedString,
        value: String,
        sensitive: bool,
        cx: &mut Context<Self>,
    ) {
        if value.is_empty() {
            return;
        }
        self.state
            .update(cx, |s, cx| s.copy_to_clipboard(value, sensitive, cx));
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_DURATION).await;
            let _ = this.update(cx, |this, cx| {
                this.copied = None;
                cx.notify();
            });
        });
        // Replacing the previous timer cancels it.
        self.copied = Some((button, timer));
        cx.notify();
    }

    /// The copy button of an inspector row.
    fn copy_button(
        &self,
        id: impl Into<SharedString>,
        tooltip: SharedString,
        value: String,
        sensitive: bool,
        cx: &mut Context<Self>,
    ) -> Button {
        let id = id.into();
        let copied = self.copied.as_ref().is_some_and(|(b, _)| *b == id);
        widgets::copy_button(id.clone(), tooltip, copied, cx).on_click(
            cx.listener(move |this, _, _, cx| this.copy(id.clone(), value.clone(), sensitive, cx)),
        )
    }

    // ── Mutations ──────────────────────────────────────────────────────

    pub fn is_editing(&self) -> bool {
        self.editor.is_some()
    }

    fn toggle_favorite(&mut self, cx: &mut Context<Self>) {
        let Some(item) = &mut self.item else { return };
        item.favorite = !item.favorite;
        let core = self.state.read(cx).core.clone();
        match core.upsert_item(item) {
            Ok(_) => cx.emit(DetailEvent::Changed),
            Err(err) => self.error = Some(err.into()),
        }
        cx.notify();
    }

    fn trash(&mut self, cx: &mut Context<Self>) {
        let Some(item) = &self.item else { return };
        let core = self.state.read(cx).core.clone();
        let result = if item.trashed {
            core.restore_item(&item.id)
        } else {
            core.trash_item(&item.id)
        };
        match result {
            Ok(()) => cx.emit(DetailEvent::Removed),
            Err(err) => self.error = Some(err.into()),
        }
        cx.notify();
    }

    fn toggle_passkey_details(&mut self, credential_id: &str, cx: &mut Context<Self>) {
        if !self.open_passkeys.remove(credential_id) {
            self.open_passkeys.insert(credential_id.to_string());
        }
        cx.notify();
    }

    /// Removes a passkey from the login after a second click. The site keeps
    /// its copy of the public key, so it still lists it until removed there.
    fn remove_passkey(&mut self, credential_id: &str, cx: &mut Context<Self>) {
        if self.confirm_remove_passkey.as_deref() != Some(credential_id) {
            self.confirm_remove_passkey = Some(credential_id.to_string());
            cx.notify();
            return;
        }
        self.confirm_remove_passkey = None;
        let Some(mut item) = self.item.clone() else {
            return;
        };
        // Saved like any edit, so the revision history can bring it back. The
        // vault keeps the private keys of the passkeys still listed.
        item.passkeys.retain(|p| p.credential_id != credential_id);
        let core = self.state.read(cx).core.clone();
        match core.upsert_item(&item) {
            Ok(_) => {
                self.open_passkeys.remove(credential_id);
                self.item = Some(item);
                self.state.update(cx, |s, cx| s.reload_items(cx));
            }
            Err(err) => self.error = Some(err.into()),
        }
        cx.notify();
    }

    fn purge(&mut self, cx: &mut Context<Self>) {
        if !self.confirm_purge {
            self.confirm_purge = true;
            cx.notify();
            return;
        }
        let Some(item) = &self.item else { return };
        let core = self.state.read(cx).core.clone();
        match core.purge_item(&item.id) {
            Ok(()) => cx.emit(DetailEvent::Removed),
            Err(err) => self.error = Some(err.into()),
        }
        cx.notify();
    }

    // ── Editing ────────────────────────────────────────────────────────

    fn build_editor(item: &VaultItem, is_new: bool, window: &mut Window, cx: &mut App) -> Editor {
        let text_input =
            |value: String, placeholder: &str, masked: bool, window: &mut Window, cx: &mut App| {
                let placeholder = tr(placeholder);
                cx.new(|cx| {
                    InputState::new(window, cx)
                        .masked(masked)
                        .placeholder(placeholder)
                        .default_value(value)
                })
            };
        let title = text_input(item.title.clone(), "Title", false, window, cx);
        // Groups holding a value start unfolded, so nothing saved is out of sight.
        let open_groups = fields::fields(item.category)
            .into_iter()
            .filter(|spec| !fields::get(item, spec.field).is_empty())
            .filter_map(|spec| spec.group)
            .chain(
                item.custom_fields
                    .iter()
                    .filter_map(|f| fields::custom_group(item.category, &f.group)),
            )
            // The management URL, SID and connection options are part of most connections.
            .chain(
                (item.category == Category::Database)
                    .then(|| fields::custom_group(item.category, GROUP_ADDITIONAL))
                    .flatten(),
            )
            .collect();
        let inputs = fields::fields(item.category)
            .into_iter()
            .map(|spec| {
                let value = fields::get(item, spec.field);
                let input = text_input(
                    match spec.field {
                        Field::SshPrivateKey | Field::WalletRecoveryPhrase => single_line(&value),
                        _ => value,
                    },
                    spec.placeholder,
                    spec.concealed,
                    window,
                    cx,
                );
                (spec, input)
            })
            .collect();
        let notes = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(tr("Add notes or remarks..."))
                .default_value(item.notes.clone())
        });
        let additional_websites = item
            .additional_websites
            .iter()
            .map(|w| WebsiteEditor {
                url: text_input(
                    w.url.clone(),
                    "https://example.com/login",
                    false,
                    window,
                    cx,
                ),
                autofill: w.autofill,
            })
            .collect();
        let custom = item
            .custom_fields
            .iter()
            .map(|f| CustomFieldEditor {
                id: f.id.clone(),
                group: f.group.clone(),
                kind: f.kind,
                label: text_input(f.label.clone(), "Label", false, window, cx),
                value: if f.is_list {
                    CustomValue::list(f.kind, f.values(), window, cx)
                } else if f.value.contains('\n') {
                    CustomValue::new(f.kind, &single_line(&f.value), window, cx)
                } else {
                    CustomValue::new(f.kind, &f.value, window, cx)
                },
                multiline: (!f.is_list && f.value.contains('\n')).then(|| f.value.clone()),
            })
            .collect();
        Editor {
            is_new,
            // Passkey items from before v4 are saved as the logins they are.
            category: match item.category {
                Category::Passkey => Category::Login,
                category => category,
            },
            title,
            inputs,
            website_autofill: if item.website_url.trim().is_empty() {
                AutofillMode::default_for(item.category)
            } else {
                item.website_autofill
            },
            additional_websites,
            notes,
            custom,
            list_import: None,
            open_groups,
            generating_ssh: None,
            ssh_agent_mode: item.ssh_agent_mode,
            ai_access: item.ai_access,
            engine: DatabaseEngine::find(&item.db_type),
            _engine_watch: None,
            custom_icon: item.custom_icon.clone(),
            logo: logo::image(&item.custom_icon),
            choosing_logo: None,
        }
    }

    /// Follows the database type input, so that the port and the sample
    /// management URL match the engine typed or picked there.
    fn watch_engine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = self.editor_input(Field::DbType) else {
            return;
        };
        let watch = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
            if let InputEvent::Change = event {
                this.engine_changed(window, cx);
            }
        });
        if let Some(editor) = &mut self.editor {
            editor._engine_watch = Some(watch);
        }
        self.show_engine_samples(window, cx);
    }

    fn editor_input(&self, field: Field) -> Option<Entity<InputState>> {
        let inputs = &self.editor.as_ref()?.inputs;
        let (_, input) = inputs.iter().find(|(spec, _)| spec.field == field)?;
        Some(input.clone())
    }

    fn engine_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(type_input), Some(port_input)) = (
            self.editor_input(Field::DbType),
            self.editor_input(Field::DbPort),
        ) else {
            return;
        };
        let Some(engine) = DatabaseEngine::find(&type_input.read(cx).value()) else {
            return;
        };
        let Some(editor) = &mut self.editor else {
            return;
        };
        let previous = editor.engine.replace(engine);
        let typed = port_input.read(cx).value().trim().to_string();
        // Anything but a number is left for the user to correct.
        let current = if typed.is_empty() {
            Some(0)
        } else {
            typed.parse().ok()
        };
        if let Some(port) = current {
            let port = engine.port_replacing(previous, port);
            let port = if port > 0 {
                port.to_string()
            } else {
                String::new()
            };
            if port != typed {
                port_input.update(cx, |input, cx| input.set_value(port, window, cx));
            }
        }
        self.show_engine_samples(window, cx);
        cx.notify();
    }

    fn show_engine_samples(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(engine) = self.editor.as_ref().and_then(|e| e.engine) else {
            return;
        };
        let port = match engine.default_port {
            0 => String::new(),
            port => port.to_string(),
        };
        for (field, sample) in [
            (Field::DbPort, port),
            (Field::Website, engine.console_url.to_string()),
        ] {
            if let Some(input) = self.editor_input(field) {
                input.update(cx, |input, cx| input.set_placeholder(sample, window, cx));
            }
        }
    }

    pub fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = &self.item else { return };
        if self.editor.is_some() || item.trashed {
            return;
        }
        self.editor = Some(Self::build_editor(item, false, window, cx));
        self.watch_engine(window, cx);
        self.confirm_purge = false;
        cx.notify();
    }

    /// Switches the category of an item being created, keeping typed values
    /// of the fields both categories share.
    fn change_category(&mut self, category: Category, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut item) = self.collect(cx) else {
            return;
        };
        // A rule left at its default follows the new category's default.
        if item.website_autofill == AutofillMode::default_for(item.category) {
            item.website_autofill = AutofillMode::default_for(category);
        }
        item.category = category;
        let list_import = self.editor.as_mut().and_then(|e| e.list_import.take());
        let mut editor = Self::build_editor(&item, true, window, cx);
        editor.list_import = list_import;
        self.editor = Some(editor);
        self.item = Some(item);
        self.watch_engine(window, cx);
        cx.notify();
    }

    /// Builds the edited record from the editor inputs.
    fn collect(&self, cx: &App) -> Option<VaultItem> {
        let editor = self.editor.as_ref()?;
        let mut item = self.item.clone()?;
        item.category = editor.category;
        item.title = editor.title.read(cx).value().trim().to_string();
        for (spec, input) in &editor.inputs {
            let value = input.read(cx).value().to_string();
            // The input shows the key on one line; an untouched key stays as it is.
            if spec.field == Field::SshPrivateKey && value == single_line(&item.ssh_private_key) {
                continue;
            }
            fields::set(&mut item, spec.field, value);
        }
        // Only logins and databases show the autofill rules and the other websites; other
        // categories must not keep rules nobody can see.
        if fields::has_website_rules(item.category) {
            // Without a website there is nothing to apply the rule to.
            item.website_autofill = if item.website_url.trim().is_empty() {
                AutofillMode::default()
            } else {
                editor.website_autofill
            };
            item.additional_websites = editor
                .additional_websites
                .iter()
                .map(|w| Website::new(w.url.read(cx).value().trim(), w.autofill))
                .filter(|w| !w.url.is_empty())
                .collect();
        } else {
            item.website_autofill = AutofillMode::Anywhere;
            item.additional_websites.clear();
        }
        item.ssh_agent_mode = editor.ssh_agent_mode;
        item.ai_access = editor.ai_access;
        item.custom_icon = editor.custom_icon.clone();
        item.notes = editor.notes.read(cx).value().to_string();
        item.custom_fields = editor
            .custom
            .iter()
            .map(|f| CustomField {
                id: f.id.clone(),
                label: f.label.read(cx).value().trim().to_string(),
                value: untouched(f.multiline.as_ref(), f.value.value(cx)),
                kind: f.kind,
                is_list: matches!(f.value, CustomValue::List(_)),
                group: f.group.clone(),
            })
            // A yes/no field always has a value; keep it only once labelled.
            // A suggested field that was never filled in is not worth keeping.
            .filter(|f| f.group.is_empty() || !f.value.is_empty())
            .filter(|f| {
                !f.label.is_empty() || (f.kind != FieldKind::Boolean && !f.value.is_empty())
            })
            .collect();
        Some(item)
    }

    pub fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Saving now would silently drop the values still in the preview.
        if self
            .editor
            .as_ref()
            .is_some_and(|e| e.list_import.is_some())
        {
            window.push_notification(tr("Add or cancel the pasted list before saving."), cx);
            return;
        }
        let Some(mut item) = self.collect(cx) else {
            return;
        };
        if item.title.is_empty() {
            item.title =
                tr_args("Untitled %1", &[&tr(fields::category_label(item.category))]).to_string();
        }
        let core = self.state.read(cx).core.clone();
        match core.upsert_item(&item) {
            Ok(id) => {
                self.show(Some(id.clone()), window, cx);
                cx.emit(DetailEvent::Saved(id));
            }
            Err(err) => {
                self.error = Some(err.into());
                cx.notify();
            }
        }
    }

    pub fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &self.editor else { return };
        if editor.is_new {
            self.clear(cx);
        } else {
            let id = self.item.as_ref().map(|i| i.id.clone());
            self.show(id, window, cx);
        }
        cx.emit(DetailEvent::EditorClosed);
    }

    fn add_custom_field(&mut self, kind: FieldKind, window: &mut Window, cx: &mut Context<Self>) {
        self.insert_custom_field(kind, "", "", window, cx);
    }

    /// Adds an empty custom field to `group`; a given `label` stays editable.
    fn insert_custom_field(
        &mut self,
        kind: FieldKind,
        label: &str,
        group: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        let id = new_custom_field_id();
        let labelled = !label.is_empty();
        let label = label.to_string();
        let label = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("Label"))
                .default_value(label)
        });
        let value = CustomValue::new(kind, "", window, cx);
        let first = match &value {
            CustomValue::Text(input) if labelled => input,
            _ => &label,
        };
        first.update(cx, |input, cx| input.focus(window, cx));
        editor.custom.push(CustomFieldEditor {
            id,
            group: group.to_string(),
            kind,
            label,
            value,
            multiline: None,
        });
        cx.notify();
    }

    /// Adds the variables of a `.env` file, replacing those with the same name.
    fn add_dotenv(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let vars = match parse_dotenv(text) {
            Ok(vars) if !vars.is_empty() => vars,
            Ok(_) => {
                window.push_notification(tr("There are no variables in it."), cx);
                return;
            }
            Err(err) => {
                window.push_notification(tr_args("Not a valid .env file: %1", &[&err]), cx);
                return;
            }
        };
        let Some(editor) = &mut self.editor else {
            return;
        };
        for var in vars {
            let same = |f: &CustomFieldEditor| f.label.read(cx).value().trim() == var.name;
            let existing = editor.custom.iter().position(same);
            let kind = match existing {
                Some(ix) => editor.custom[ix].kind,
                None => env_field_kind(&var.name, &var.value),
            };
            let value = CustomValue::new(kind, &single_line(&var.value), window, cx);
            // Leading and trailing spaces count in a variable.
            let exact = single_line(&var.value) != var.value;
            let multiline = exact.then(|| var.value.clone());
            if let Some(ix) = existing {
                editor.custom[ix].value = value;
                editor.custom[ix].multiline = multiline;
                continue;
            }
            editor.custom.push(CustomFieldEditor {
                id: new_custom_field_id(),
                group: String::new(),
                kind,
                label: cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder(tr("Name"))
                        .default_value(var.name.clone())
                }),
                value,
                multiline,
            });
        }
        cx.notify();
    }

    fn paste_dotenv(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let clipboard = cx.read_from_clipboard().and_then(|item| item.text());
        self.add_dotenv(&clipboard.unwrap_or_default(), window, cx);
    }

    fn import_dotenv(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Import .env File")),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let text = cx
                .background_spawn(async move { std::fs::read_to_string(path) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| match text {
                Ok(text) => this.add_dotenv(&text, window, cx),
                Err(err) => window.push_notification(
                    tr_args("Not a valid .env file: %1", &[&err.to_string()]),
                    cx,
                ),
            });
        })
        .detach();
    }

    /// The `svm://` reference to a field of the shown item: by name where the names are
    /// unique, otherwise by ID. `None` when command line access is off.
    fn reference(&self, field: &str, cx: &App) -> Option<String> {
        let state = self.state.read(cx);
        if !state.setting_bool("cli_access_enabled", false) {
            return None;
        }
        let item = self.item.as_ref()?;
        let vault = state.vaults.iter().find(|v| v.id == item.vault_id)?;
        let same = |a: &str, b: &str| a.trim().to_lowercase() == b.trim().to_lowercase();
        let vaults = state.vaults.iter().filter(|v| same(&v.name, &vault.name));
        let titles = state.items.iter().filter(|it| {
            !it.trashed && it.vault_id == item.vault_id && same(&it.title, &item.title)
        });
        let pick = |count: usize, name: &str, id: &str| {
            if count == 1 && !name.trim().is_empty() {
                name.trim().to_string()
            } else {
                id.to_string()
            }
        };
        let reference = SecretRef {
            vault: pick(vaults.count(), &vault.name, &vault.id),
            item: pick(titles.count(), &item.title, &item.id),
            field: field.to_string(),
            totp: field == "totp",
        };
        Some(reference.to_string())
    }

    /// The button that copies the reference to `field`.
    fn reference_button(
        &self,
        row: &str,
        field: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Option<Button> {
        let reference = self.reference(field?, cx)?;
        let id = SharedString::from(format!("ref-{row}"));
        let copied = self.copied.as_ref().is_some_and(|(b, _)| *b == id);
        let button = if copied {
            widgets::copy_button(id.clone(), "", true, cx)
        } else {
            widgets::icon_button(id.clone(), "link", tr("Copy Secret Reference"))
        };
        Some(button.on_click(
            cx.listener(move |this, _, _, cx| this.copy(id.clone(), reference.clone(), false, cx)),
        ))
    }

    /// How to use the shown environment from a terminal, and by whom it may be used.
    fn render_environment_use(&self, item: &VaultItem, cx: &mut Context<Self>) -> AnyElement {
        let p = *Palette::get(cx);
        let name = item.title.replace('\'', r"'\''");
        let command = format!("svm-cli run --env '{name}' -- ");
        let cli = self
            .state
            .read(cx)
            .setting_bool("cli_access_enabled", false);
        let access = if item.ai_access {
            tr("AI assistants can run commands with this environment. You approve each one.")
        } else {
            tr("AI assistants cannot use this environment.")
        };
        Self::card(tr("Use in Terminal"), cx)
            .child(widgets::value_row(
                widgets::field_label(tr("Run a command with these variables"), cx),
                self.copy_button("copy-run", tr("Copy"), command.clone(), false, cx),
                div()
                    .text_sm()
                    .font_family(widgets::mono_font(cx))
                    .child(format!("{command}…")),
            ))
            .when(!cli, |el| {
                el.child(widgets::banner(
                    Tone::Info,
                    tr("Turn on command line access in Settings → Developer to run it without typing your master password."),
                    cx,
                ))
            })
            .child(
                div()
                    .text_xs()
                    .text_color(p.muted_foreground)
                    .child(access),
            )
            .into_any_element()
    }

    /// Who may use the edited item besides the user.
    fn render_access_editor(&self, editor: &Editor, cx: &mut Context<Self>) -> Option<AnyElement> {
        let row = match editor.category {
            Category::SshKey => {
                let detail = cx.entity().downgrade();
                let options = [
                    (SshAgentMode::Standard, tr("Use the Setting")),
                    (SshAgentMode::AlwaysAsk, tr("Always Ask")),
                    (SshAgentMode::Off, tr("Do Not Offer")),
                ]
                .into_iter()
                .map(|(mode, label)| {
                    let detail = detail.clone();
                    widgets::ChoiceOption::new(
                        label,
                        mode == editor.ssh_agent_mode,
                        move |_, cx| {
                            let _ = detail.update(cx, |this, cx| {
                                if let Some(editor) = &mut this.editor {
                                    editor.ssh_agent_mode = mode;
                                }
                                cx.notify();
                            });
                        },
                    )
                })
                .collect();
                widgets::setting_row(
                    tr("SSH Agent"),
                    tr("Whether this key is offered to SSH and Git, and whether each use needs your approval."),
                    widgets::choice("ssh-agent-mode", options),
                    cx,
                )
                .into_any_element()
            }
            Category::Environment => widgets::setting_row(
                tr("Allow AI Assistants"),
                tr("An assistant can ask to run a command with these variables. You approve each command, but a command can do anything with the secrets it gets."),
                Switch::new("ai-access")
                    .checked(editor.ai_access)
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        if let Some(editor) = &mut this.editor {
                            editor.ai_access = *on;
                        }
                        cx.notify();
                    })),
                cx,
            )
            .into_any_element(),
            _ => return None,
        };
        Some(Self::card(tr("Access"), cx).child(row).into_any_element())
    }

    fn add_website(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        let url =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("https://example.com/login")));
        url.update(cx, |input, cx| input.focus(window, cx));
        editor.additional_websites.push(WebsiteEditor {
            url,
            autofill: AutofillMode::default_for(editor.category),
        });
        cx.notify();
    }

    /// Removes the primary website (`None`), the next one taking its place,
    /// or additional website `Some(ix)`.
    fn remove_website(&mut self, site: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        match site {
            Some(ix) => {
                if ix < editor.additional_websites.len() {
                    editor.additional_websites.remove(ix);
                }
            }
            None => {
                let next = (!editor.additional_websites.is_empty())
                    .then(|| editor.additional_websites.remove(0));
                let (url, autofill) = match next {
                    Some(next) => (next.url.read(cx).value().to_string(), next.autofill),
                    None => (String::new(), AutofillMode::default_for(editor.category)),
                };
                editor.website_autofill = autofill;
                if let Some((_, input)) = editor
                    .inputs
                    .iter()
                    .find(|(spec, _)| spec.field == Field::Website)
                {
                    input.update(cx, |input, cx| input.set_value(url, window, cx));
                }
            }
        }
        cx.notify();
    }

    /// Sets the autofill rule of the primary website (`None`) or of
    /// additional website `Some(ix)`.
    fn set_autofill(&mut self, site: Option<usize>, mode: AutofillMode, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        match site {
            None => editor.website_autofill = mode,
            Some(ix) => {
                if let Some(website) = editor.additional_websites.get_mut(ix) {
                    website.autofill = mode;
                }
            }
        }
        cx.notify();
    }

    /// Previews the list on the clipboard as a new custom field.
    fn paste_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        let entries = parse_field_list(&text);
        if entries.is_empty() {
            window.push_notification(tr("The clipboard does not contain a list."), cx);
        } else if entries.len() > MAX_LIST_ENTRIES {
            window.push_notification(
                tr_args(
                    "The list is too long (at most %1 values).",
                    &[&MAX_LIST_ENTRIES.to_string()],
                ),
                cx,
            );
        } else {
            self.open_list_import(entries, true, None, window, cx);
        }
    }

    /// Offers to split a list pasted into the value of a custom field. Returns
    /// whether it took the paste; anything else is left to the input.
    fn offer_list_import(
        &mut self,
        field_id: &str,
        input: &Entity<InputState>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if text.trim().lines().count() < 2 {
            return false;
        }
        // A variable holds one value.
        if self
            .editor
            .as_ref()
            .is_some_and(|e| e.category == Category::Environment)
        {
            return false;
        }
        let entries = parse_field_list(text);
        if entries.len() > MAX_LIST_ENTRIES || entries.iter().filter(|e| e.likely).count() < 2 {
            return false;
        }
        let Some(field) = self
            .editor
            .as_ref()
            .and_then(|e| e.custom.iter().find(|f| f.id == field_id))
        else {
            return false;
        };
        let concealed = field.kind == FieldKind::Concealed;
        let source = PasteSource {
            field_id: field_id.to_string(),
            input: input.clone(),
            text: single_line(text),
        };
        self.open_list_import(entries, concealed, Some(source), window, cx);
        true
    }

    fn open_list_import(
        &mut self,
        entries: Vec<ListEntry>,
        concealed: bool,
        source: Option<PasteSource>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        // A label already typed next to the target input names the list.
        let name = source
            .as_ref()
            .and_then(|s| editor.custom.iter().find(|f| f.id == s.field_id))
            .map(|f| f.label.read(cx).value().trim().to_string())
            .filter(|label| !label.is_empty())
            .unwrap_or_else(|| tr("Recovery code").to_string());
        editor.list_import = Some(ListImport {
            entries: entries
                .into_iter()
                .map(|entry| {
                    let selected = entry.likely;
                    (entry, selected)
                })
                .collect(),
            name: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(tr("Label"))
                    .default_value(name)
            }),
            concealed,
            revealed: false,
            source,
        });
        cx.notify();
    }

    fn update_list_import(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut ListImport)) {
        if let Some(import) = self.editor.as_mut().and_then(|e| e.list_import.as_mut()) {
            f(import);
            cx.notify();
        }
    }

    /// Turns the selected values of the preview into one custom field. A list
    /// pasted into an existing field extends the values it already has.
    fn confirm_list_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        let Some(import) = editor.list_import.take() else {
            return;
        };
        let (pasted, labelled) = selected_values(&import.entries);
        let kind = if import.concealed {
            FieldKind::Concealed
        } else {
            FieldKind::Text
        };
        let name = import.name.read(cx).value().trim().to_string();
        let name = if name.is_empty() {
            tr("Recovery code").to_string()
        } else {
            name
        };

        let mut at = editor.custom.len();
        let mut id = new_custom_field_id();
        // What is pasted into a field stays in the group of that field.
        let mut group = String::new();
        let mut values: Vec<String> = Vec::new();
        if let Some(ix) = import
            .source
            .as_ref()
            .and_then(|s| editor.custom.iter().position(|f| f.id == s.field_id))
        {
            let current = editor.custom[ix].value.value(cx);
            group = editor.custom[ix].group.clone();
            values.extend(current.lines().map(str::to_string));
            if pasted.is_empty() && !values.is_empty() {
                // Only labelled pairs were pasted: leave the field as it is.
                values.clear();
                at = ix + 1;
            } else {
                id = editor.custom.remove(ix).id;
                at = ix;
            }
        }
        values.extend(pasted);

        let mut added = Vec::with_capacity(labelled.len() + 1);
        if !values.is_empty() {
            let value = match values.as_slice() {
                [only] => CustomValue::new(kind, only, window, cx),
                _ => CustomValue::list(kind, values.iter().map(String::as_str), window, cx),
            };
            added.push((id, name, value));
        }
        for (label, value) in labelled {
            let value = CustomValue::new(kind, &value, window, cx);
            added.push((new_custom_field_id(), label, value));
        }
        let added: Vec<CustomFieldEditor> = added
            .into_iter()
            .map(|(id, label, value)| CustomFieldEditor {
                id,
                multiline: None,
                group: group.clone(),
                kind,
                label: cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder(tr("Label"))
                        .default_value(label)
                }),
                value,
            })
            .collect();
        editor.custom.splice(at..at, added);
        cx.notify();
    }

    /// Inserts the intercepted paste into its input as one value after all.
    fn paste_list_as_one(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let import = self.editor.as_mut().and_then(|e| e.list_import.take());
        if let Some(source) = import.and_then(|i| i.source) {
            source.input.update(cx, |input, cx| {
                input.replace(source.text, window, cx);
                input.focus(window, cx);
            });
        }
        cx.notify();
    }

    /// Adds an empty value at the end of list field `field`.
    fn add_list_value(&mut self, field: usize, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.editor.as_mut().and_then(|e| e.custom.get_mut(field));
        if let Some(CustomFieldEditor {
            kind,
            value: CustomValue::List(inputs),
            ..
        }) = field
        {
            let input = list_value_input(*kind, "", window, cx);
            input.update(cx, |input, cx| input.focus(window, cx));
            inputs.push(input);
            cx.notify();
        }
    }

    fn remove_list_value(&mut self, field: usize, value: usize, cx: &mut Context<Self>) {
        let field = self.editor.as_mut().and_then(|e| e.custom.get_mut(field));
        if let Some(CustomValue::List(inputs)) = field.map(|f| &mut f.value) {
            if value < inputs.len() {
                inputs.remove(value);
                cx.notify();
            }
        }
    }

    // ── Rendering ──────────────────────────────────────────────────────

    /// Preview of a pasted list: the field's name and its values, in order.
    fn render_list_import(&self, import: &ListImport, cx: &mut Context<Self>) -> AnyElement {
        let p = *Palette::get(cx);
        let selected = import.entries.iter().filter(|(_, on)| *on).count();
        let hidden = import.concealed && !import.revealed;
        let mut number = 0;
        let rows: Vec<AnyElement> = import
            .entries
            .iter()
            .enumerate()
            .map(|(ix, (entry, on))| {
                // Lines that look like headings stay readable, so it is clear
                // why they are not selected.
                let value = if hidden && (entry.likely || *on) {
                    widgets::masked(&entry.value)
                } else {
                    entry.value.clone().into()
                };
                let text: SharedString = match &entry.label {
                    Some(label) => format!("{label}: {value}").into(),
                    // Numbered as it will be in the field.
                    None if *on => {
                        number += 1;
                        format!("{number}.  {value}").into()
                    }
                    None => value,
                };
                Checkbox::new(("list-entry", ix))
                    .checked(*on)
                    .label(text)
                    .on_click(cx.listener(move |this, next: &bool, _, cx| {
                        let next = *next;
                        this.update_list_import(cx, |import| {
                            if let Some((_, on)) = import.entries.get_mut(ix) {
                                *on = next;
                            }
                        });
                    }))
                    .into_any_element()
            })
            .collect();

        v_flex()
            .gap_3()
            .p_3()
            .rounded(px(6.))
            .border_1()
            .border_color(p.border)
            .bg(p.field)
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .child(tr_args(
                                "Pasted list: %1 of %2 values selected",
                                &[&selected.to_string(), &import.entries.len().to_string()],
                            )),
                    )
                    .when(import.concealed, |el| {
                        el.child(
                            widgets::row_icon_button(
                                "list-reveal",
                                if import.revealed { "eye_off" } else { "eye" },
                                if import.revealed {
                                    tr("Hide")
                                } else {
                                    tr("Reveal")
                                },
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.update_list_import(cx, |i| i.revealed = !i.revealed)
                            })),
                        )
                    }),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(widgets::field_label(tr("Field name"), cx))
                    .child(Input::new(&import.name)),
            )
            .child(
                v_flex()
                    .id("list-entries")
                    .gap_2()
                    .max_h(px(260.))
                    .overflow_y_scroll()
                    .children(rows),
            )
            .child(
                Checkbox::new("list-concealed")
                    .checked(import.concealed)
                    .label(tr("Hide values"))
                    .on_click(cx.listener(|this, next: &bool, _, cx| {
                        let next = *next;
                        this.update_list_import(cx, |i| i.concealed = next)
                    })),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .justify_end()
                    .gap_2()
                    .child(
                        widgets::secondary_button("list-cancel", tr("Cancel")).on_click(
                            cx.listener(|this, _, _, cx| {
                                if let Some(editor) = &mut this.editor {
                                    editor.list_import = None;
                                }
                                cx.notify();
                            }),
                        ),
                    )
                    .when(import.source.is_some(), |el| {
                        el.child(
                            widgets::secondary_button("list-as-one", tr("Paste as One Value"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.paste_list_as_one(window, cx)
                                })),
                        )
                    })
                    .child(
                        widgets::primary_button(
                            "list-confirm",
                            tr_args("Add %1 Values", &[&selected.to_string()]),
                        )
                        .disabled(selected == 0)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.confirm_list_import(window, cx)),
                        ),
                    ),
            )
            .into_any_element()
    }

    fn card(title: SharedString, cx: &App) -> gpui_kit::Div {
        widgets::section_card(title, cx)
    }

    fn render_empty(&self, cx: &App) -> AnyElement {
        let p = Palette::get(cx);
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_3()
            .child(widgets::icon("shield_check", px(40.), p.muted_foreground))
            .child(
                div()
                    .text_color(p.muted_foreground)
                    .child(tr("Select an item to view its details")),
            )
            .when_some(self.error.clone(), |el, err| {
                el.child(widgets::banner(Tone::Danger, err, cx))
            })
            .into_any_element()
    }

    fn render_field_row(
        &self,
        spec: FieldSpec,
        item: &VaultItem,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let p = *Palette::get(cx);
        let field = spec.field;
        if field == Field::TotpSecret {
            return item.has_totp.then(|| self.render_totp_row(cx));
        }
        // An item with several websites or a non-default rule lists them all.
        if field == Field::Website && fields::has_website_rules(item.category) {
            let websites = item.websites();
            let plain = websites.len() == 1 && websites[0].autofill == AutofillMode::Anywhere;
            if !websites.is_empty() && !plain {
                return Some(self.render_websites(tr(spec.label), &websites, cx));
            }
        }
        let value = fields::get(item, field);
        if value.is_empty() {
            return None;
        }
        let revealed = self.revealed.contains(&field);
        let shown: SharedString = if spec.concealed && !revealed {
            widgets::masked(&value)
        } else {
            value.clone().into()
        };
        let is_url = fields::is_link(field)
            && (value.starts_with("https://") || value.starts_with("http://"));
        let row_id = format!("{field:?}");
        // Scored on save (1-49 = weak); see `VaultService::upsert_item`.
        let weak = field == Field::Password && (1..50).contains(&item.password_strength_score);

        let actions = h_flex()
            .flex_none()
            .gap_2()
            .when(spec.concealed, |el| {
                el.child(
                    widgets::icon_button(
                        SharedString::from(format!("reveal-{row_id}")),
                        if revealed { "eye_off" } else { "eye" },
                        if revealed { tr("Hide") } else { tr("Reveal") },
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.revealed.remove(&field) {
                            this.revealed.insert(field);
                            this.schedule_hide(Some(field), None, cx);
                        }
                        cx.notify();
                    })),
                )
            })
            .when(is_url, |el| {
                let url = value.clone();
                el.child(
                    widgets::icon_button(
                        SharedString::from(format!("open-{row_id}")),
                        "external_link",
                        tr("Open Website"),
                    )
                    .on_click(move |_, _, cx| cx.open_url(&url)),
                )
            })
            .when(field != Field::WifiHidden, |el| {
                let sensitive = spec.concealed;
                el.children(self.reference_button(&row_id, fields::reference_name(field), cx))
                    .child(self.copy_button(
                        format!("copy-{row_id}"),
                        tr("Copy"),
                        value.clone(),
                        sensitive,
                        cx,
                    ))
            });
        let label = h_flex()
            .gap(metrics::SPACE_SM)
            .items_center()
            .child(widgets::field_label(tr(spec.label), cx))
            .when(weak, |el| {
                el.child(widgets::tag(tr("Weak"), p.warning, p.warning_bg))
            });
        let value = div()
            .text_sm()
            .overflow_hidden()
            .when(spec.mono, |el| el.font_family(widgets::mono_font(cx)))
            .when(is_url, |el| el.text_color(p.info))
            .child(shown);
        Some(widgets::value_row(label, actions, value).into_any_element())
    }

    /// Every website of an item, each with its own Open and Copy buttons and
    /// its autofill rule when it is not the default one.
    fn render_websites(
        &self,
        label: SharedString,
        websites: &[Website],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = *Palette::get(cx);
        let rows: Vec<AnyElement> = websites
            .iter()
            .enumerate()
            .map(|(ix, website)| {
                let url = website.url.clone();
                let openable = url.starts_with("https://") || url.starts_with("http://");
                let rule = (website.autofill != AutofillMode::Anywhere)
                    .then(|| autofill_label(website.autofill));
                h_flex()
                    .gap_2()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_sm()
                                    .overflow_hidden()
                                    .when(openable, |el| el.text_color(p.info))
                                    .child(url.clone()),
                            )
                            .when_some(rule, |el, rule| {
                                el.child(div().text_xs().text_color(p.muted_foreground).child(rule))
                            }),
                    )
                    .when(openable, |el| {
                        let url = url.clone();
                        el.child(
                            widgets::icon_button(
                                SharedString::from(format!("open-site-{ix}")),
                                "external_link",
                                tr("Open Website"),
                            )
                            .on_click(move |_, _, cx| cx.open_url(&url)),
                        )
                    })
                    .child(self.copy_button(format!("copy-site-{ix}"), tr("Copy"), url, false, cx))
                    .into_any_element()
            })
            .collect();
        widgets::value_row(
            widgets::field_label(label, cx),
            div(),
            v_flex().gap_1().children(rows),
        )
        .into_any_element()
    }

    fn render_totp_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = *Palette::get(cx);
        let (code, remaining, period) = self
            .totp
            .clone()
            .unwrap_or_else(|| ("--- ---".into(), 30, 30));
        let display = if matches!(code.len(), 6 | 8) {
            let (first, second) = code.split_at(code.len() / 2);
            format!("{first} {second}")
        } else {
            code.clone()
        };
        let bar_color = if remaining <= 5 {
            p.danger
        } else if remaining <= 10 {
            p.warning
        } else {
            p.success
        };
        let period = period.max(1);
        let fraction = remaining.clamp(0, period) as f32 / period as f32;

        v_flex()
            .gap_1p5()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(widgets::field_label(tr("One-Time Code (2FA)"), cx))
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(bar_color)
                                    .child(format!("{remaining}s")),
                            )
                            .children(self.reference_button("totp", Some("totp"), cx))
                            .child(self.copy_button(
                                "copy-totp",
                                tr("Copy 2FA Code"),
                                code.clone(),
                                true,
                                cx,
                            )),
                    ),
            )
            .child(
                div()
                    .text_2xl()
                    .font_family(widgets::mono_font(cx))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.foreground)
                    .child(display),
            )
            .child(
                div()
                    .w_full()
                    .h(px(3.))
                    .rounded_full()
                    .bg(p.hover2)
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(relative(fraction))
                            .rounded_full()
                            .bg(bar_color),
                    ),
            )
            .into_any_element()
    }

    fn render_logo(
        &self,
        category: Category,
        website_url: &str,
        logo: Option<Arc<Image>>,
        tone: Hsla,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let favicon = self.state.read(cx).favicon(website_url);
        if logo.is_none() && favicon.is_none() && !website_url.trim().is_empty() {
            let state = self.state.clone();
            let url = website_url.to_string();
            cx.defer(move |cx| state.update(cx, |s, cx| s.request_favicons(vec![url], cx)));
        }
        div()
            .size(px(56.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(12.))
            .bg(tone.opacity(0.14))
            .child(match logo.map(|l| (l, 48.)).or(favicon.map(|f| (f, 30.))) {
                Some((image, size)) => gpui_kit::img(image).size(px(size)).into_any_element(),
                None => {
                    widgets::icon(fields::category_icon(category), px(28.), tone).into_any_element()
                }
            })
    }

    fn render_view(&self, item: &VaultItem, cx: &mut Context<Self>) -> AnyElement {
        let p = *Palette::get(cx);
        let tone = p.categories[fields::category_tone(item.category)];

        let updated = widgets::format_timestamp(item.updated_at);
        let header = h_flex()
            .flex_wrap()
            .items_start()
            .gap_3()
            .child(
                h_flex()
                    .flex_1()
                    .min_w(px(220.))
                    .items_center()
                    .gap_3()
                    .child(self.render_logo(
                        item.category,
                        &item.website_url,
                        self.logo.clone(),
                        tone,
                        cx,
                    ))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(item.title.clone()),
                            )
                            .child(
                                h_flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .items_center()
                                    .child(widgets::tag(
                                        tr(fields::category_label(item.category)),
                                        tone,
                                        tone.opacity(0.14),
                                    ))
                                    .when(!updated.is_empty(), |el| {
                                        el.child(
                                            div()
                                                .text_xs()
                                                .text_color(p.muted_foreground)
                                                .child(tr_args("Last modified: %1", &[&updated])),
                                        )
                                    }),
                            ),
                    ),
            )
            .child(if item.trashed {
                h_flex()
                    .gap(metrics::SPACE_SM)
                    .child(
                        widgets::secondary_button("restore", tr("Restore"))
                            .on_click(cx.listener(|this, _, _, cx| this.trash(cx))),
                    )
                    .child(
                        widgets::danger_button(
                            "purge",
                            if self.confirm_purge {
                                tr("Confirm Delete")
                            } else {
                                tr("Delete Permanently")
                            },
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.purge(cx))),
                    )
                    .into_any_element()
            } else {
                h_flex()
                    .gap(metrics::SPACE_SM)
                    .child(
                        widgets::action_icon_button(
                            "favorite",
                            if item.favorite { "star_filled" } else { "star" },
                            if item.favorite {
                                tr("Remove from Favorites")
                            } else {
                                tr("Add to Favorites")
                            },
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_favorite(cx))),
                    )
                    .child(
                        widgets::action_icon_button(
                            "history",
                            "sort_time",
                            tr("Revision History..."),
                        )
                        .on_click(cx.listener(|this, _, window, cx| this.open_history(window, cx))),
                    )
                    .child(
                        widgets::primary_button("edit", tr("Edit"))
                            .icon(widgets::button_icon("edit"))
                            .on_click(cx.listener(|this, _, window, cx| this.edit(window, cx))),
                    )
                    .child(
                        widgets::action_icon_button("trash", "trash", tr("Move to Trash"))
                            .on_click(cx.listener(|this, _, _, cx| this.trash(cx))),
                    )
                    .into_any_element()
            });

        // One card per field group; a group without any value is left out.
        let mut groups: Vec<(Option<&'static str>, Vec<AnyElement>)> =
            fields::groups(item.category)
                .into_iter()
                .map(|group| (group, Vec::new()))
                .collect();
        for spec in fields::fields(item.category) {
            if let Some(row) = self.render_field_row(spec, item, cx) {
                if let Some((_, rows)) = groups.iter_mut().find(|(g, _)| *g == spec.group) {
                    rows.push(row);
                }
            }
        }
        let mut custom_rows: Vec<AnyElement> = Vec::new();
        for f in &item.custom_fields {
            let row = self.render_custom_row(f, cx);
            let title = fields::custom_group(item.category, &f.group);
            match groups
                .iter_mut()
                .find(|(group, _)| group.is_some() && *group == title)
            {
                Some((_, rows)) => rows.push(row),
                None => custom_rows.push(row),
            }
        }
        let field_cards: Vec<AnyElement> = groups
            .into_iter()
            .filter(|(_, rows)| !rows.is_empty())
            .map(|(group, rows)| {
                let title = group.unwrap_or(fields::section_title(item.category));
                let wifi = group.is_none() && item.category == Category::Wifi && !item.trashed;
                Self::card(tr(title), cx)
                    .children(interleave_dividers(rows, p.border))
                    .when(wifi, |el| {
                        el.child(
                            h_flex().child(
                                widgets::secondary_button("wifi-qr", tr("Show QR Code"))
                                    .icon(widgets::button_icon("qr_code"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_wifi_qr(window, cx)
                                    })),
                            ),
                        )
                    })
                    .into_any_element()
            })
            .collect();

        let ssh_mode = match item.ssh_agent_mode {
            _ if item.category != Category::SshKey => None,
            SshAgentMode::Standard => None,
            SshAgentMode::AlwaysAsk => Some(tr("Every use of this key needs your approval.")),
            SshAgentMode::Off => Some(tr("This key is not offered to SSH and Git.")),
        };
        let is_note = item.category == Category::SecureNote;
        let notes_title = if is_note {
            tr("Secure Note Content")
        } else {
            tr("Notes")
        };
        let notes_text = item.notes.clone();
        let notes_empty = notes_text.trim().is_empty();
        // An empty Notes group is noise; a secure note always shows its body.
        let show_notes = is_note || !notes_empty;

        v_flex()
            .gap(metrics::SPACE_LG)
            .child(header)
            .when_some(self.error.clone(), |el, err| {
                el.child(widgets::banner(Tone::Danger, err, cx))
            })
            .when_some(self.ssh_problem.clone(), |el, problem| {
                let text = tr_args("SSH Agent cannot use this key. %1", &[&problem]);
                el.child(widgets::banner(Tone::Warning, text, cx))
            })
            .children(field_cards)
            .when(item.has_passkey(), |el| {
                el.child(self.render_passkeys(item, cx))
            })
            .when(!custom_rows.is_empty(), |el| {
                el.child(
                    Self::card(tr(custom_title(item.category)), cx)
                        .children(interleave_dividers(custom_rows, p.border)),
                )
            })
            .when(
                item.category == Category::Environment && !item.trashed,
                |el| el.child(self.render_environment_use(item, cx)),
            )
            .when_some(ssh_mode, |el, mode| {
                el.child(Self::card(tr("SSH Agent"), cx).child(div().text_sm().child(mode)))
            })
            .when(show_notes, |el| {
                el.child(
                    Self::card(notes_title, cx).child(
                        h_flex()
                            .gap_2()
                            .items_start()
                            .child(v_flex().flex_1().min_w_0().child(if notes_empty {
                                div()
                                    .text_sm()
                                    .italic()
                                    .text_color(p.muted_foreground)
                                    .child(tr("(empty)"))
                            } else {
                                div()
                                    .text_sm()
                                    .whitespace_normal()
                                    .child(notes_text.clone())
                            }))
                            .when(!notes_empty, |el| {
                                el.child(self.copy_button(
                                    "copy-notes",
                                    tr("Copy Notes"),
                                    notes_text,
                                    false,
                                    cx,
                                ))
                            }),
                    ),
                )
            })
            .child(self.render_attachments(item.trashed, cx))
            .into_any_element()
    }

    /// The passkeys of a login: where each signs in and when it was used, with
    /// the technical values behind a toggle.
    fn render_passkeys(&self, item: &VaultItem, cx: &mut Context<Self>) -> AnyElement {
        let p = *Palette::get(cx);
        let rows: Vec<AnyElement> = item
            .passkeys
            .iter()
            .enumerate()
            .map(|(i, pk)| {
                let cid = pk.credential_id.clone();
                let open = self.open_passkeys.contains(&cid);
                let confirming = self.confirm_remove_passkey.as_deref() == Some(cid.as_str());
                // The account name the site gave, when it is not the login's own.
                let account = (!pk.user_name.is_empty()
                    && !pk.user_name.eq_ignore_ascii_case(&item.username))
                .then(|| pk.user_name.clone());
                let used = if pk.last_used_at > 0 {
                    tr_args(
                        "Last used %1",
                        &[&widgets::format_timestamp(pk.last_used_at)],
                    )
                } else {
                    tr("Not used yet")
                };
                let created = tr_args("Created %1", &[&widgets::format_timestamp(pk.created_at)]);
                let toggle = {
                    let cid = cid.clone();
                    widgets::link_button(
                        SharedString::from(format!("passkey-details-{i}")),
                        if open {
                            tr("Hide Details")
                        } else {
                            tr("Show Details")
                        },
                    )
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.toggle_passkey_details(&cid, cx)),
                    )
                };
                let remove = {
                    let cid = cid.clone();
                    let id = SharedString::from(format!("passkey-remove-{i}"));
                    if confirming {
                        widgets::danger_button(id, tr("Confirm Remove"))
                    } else {
                        widgets::icon_button(id, "trash", tr("Remove Passkey"))
                    }
                    .on_click(cx.listener(move |this, _, _, cx| this.remove_passkey(&cid, cx)))
                };
                v_flex()
                    .gap_2()
                    .child(
                        h_flex()
                            .gap_3()
                            .items_start()
                            .child(widgets::icon(
                                fields::category_icon(Category::Passkey),
                                px(18.),
                                p.success,
                            ))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_0p5()
                                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(
                                        match &account {
                                            Some(name) => format!("{} ({name})", pk.rp_id),
                                            None => pk.rp_id.clone(),
                                        },
                                    ))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(p.muted_foreground)
                                            .child(format!("{created}. {used}.")),
                                    )
                                    // Its own row, so the link keeps to the left.
                                    .child(h_flex().child(toggle)),
                            )
                            .when(!item.trashed, |el| el.child(remove)),
                    )
                    .when(confirming, |el| {
                        el.child(widgets::banner(
                            Tone::Warning,
                            tr("The website still lists this passkey. Remove it there too."),
                            cx,
                        ))
                    })
                    .when(open, |el| {
                        el.child(
                            v_flex()
                                .gap_2()
                                .pl(px(30.))
                                .child(widgets::value_row(
                                    widgets::field_label(tr("Credential ID"), cx),
                                    self.copy_button(
                                        format!("copy-passkey-id-{i}"),
                                        tr("Copy Credential ID"),
                                        pk.credential_id.clone(),
                                        false,
                                        cx,
                                    ),
                                    div()
                                        .text_sm()
                                        .font_family(widgets::mono_font(cx))
                                        .whitespace_normal()
                                        .child(pk.credential_id.clone()),
                                ))
                                .when(!pk.user_handle.is_empty(), |el| {
                                    el.child(passkey_detail(
                                        "User Handle",
                                        pk.user_handle.clone(),
                                        true,
                                        cx,
                                    ))
                                })
                                .when(!pk.user_display_name.is_empty(), |el| {
                                    el.child(passkey_detail(
                                        "Display Name",
                                        pk.user_display_name.clone(),
                                        false,
                                        cx,
                                    ))
                                })
                                .child(passkey_detail(
                                    "Algorithm",
                                    fields::format_passkey_algorithm(pk.algorithm),
                                    false,
                                    cx,
                                ))
                                // Kept at 0 by passkeys created now; only older ones count.
                                .when(pk.sign_count > 0, |el| {
                                    el.child(passkey_detail(
                                        "Sign Count",
                                        pk.sign_count.to_string(),
                                        true,
                                        cx,
                                    ))
                                }),
                        )
                    })
                    .into_any_element()
            })
            .collect();
        Self::card(tr("Passkeys"), cx)
            .children(interleave_dividers(rows, p.border))
            .into_any_element()
    }

    fn render_attachments(&self, trashed: bool, cx: &mut Context<Self>) -> AnyElement {
        let p = *Palette::get(cx);
        // Same outline group as the other sections; with nothing attached it
        // collapses to its heading row and the Attach action.
        let mut card = v_flex()
            .gap(metrics::SPACE_MD)
            .p(metrics::SPACE_LG)
            .rounded(metrics::RADIUS_LG)
            .border_1()
            .border_color(p.border)
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(widgets::section_title(tr("Attachments"), cx))
                    .when(!trashed, |el| {
                        el.child(
                            widgets::toolbar_icon_button("attach", "plus", tr("Attach File..."))
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.attach_file(window, cx)),
                                ),
                        )
                    }),
            );
        for (ix, attachment) in self.attachments.iter().enumerate() {
            let (export, delete) = (attachment.clone(), attachment.clone());
            card = card.child(
                h_flex()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .rounded(metrics::RADIUS_MD)
                    .bg(p.field)
                    .child(widgets::icon("folder_empty", px(14.), p.muted_foreground))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .child(attachment.file_name.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.muted_foreground)
                            .child(format_size(attachment.size_bytes)),
                    )
                    .child(
                        widgets::row_icon_button(
                            ("export-att", ix),
                            "external_link",
                            tr("Export Attachment"),
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.export_attachment(export.clone(), window, cx)
                            },
                        )),
                    )
                    .when(!trashed, |el| {
                        el.child(
                            widgets::row_icon_button(("delete-att", ix), "trash", tr("Delete"))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.delete_attachment(delete.clone(), window, cx)
                                })),
                        )
                    }),
            );
        }
        card.into_any_element()
    }

    /// The numbered values of a list field, each with its own copy button.
    fn render_list_values(&self, f: &CustomField, cx: &mut Context<Self>) -> gpui_kit::Div {
        let p = *Palette::get(cx);
        let concealed = f.kind == FieldKind::Concealed;
        let hidden = concealed && !self.revealed_custom.contains(&f.id);
        let rows: Vec<AnyElement> = f
            .values()
            .into_iter()
            .enumerate()
            .map(|(ix, value)| {
                let shown = if hidden {
                    widgets::masked(value)
                } else {
                    value.to_string().into()
                };
                let number = (ix + 1).to_string();
                h_flex()
                    .gap_2()
                    .child(Self::list_number(ix, p.muted_foreground))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .when(concealed, |el| el.font_family(widgets::mono_font(cx)))
                            .child(shown),
                    )
                    .child(self.copy_button(
                        format!("copy-cf-{}-{number}", f.id),
                        tr_args("Copy Value %1", &[&number]),
                        value.to_string(),
                        concealed,
                        cx,
                    ))
                    .into_any_element()
            })
            .collect();
        v_flex().gap_0p5().children(rows)
    }

    /// The position of a value in its list; right-aligned so digits line up.
    fn list_number(ix: usize, color: Hsla) -> gpui_kit::Div {
        div()
            .flex_none()
            .w(px(24.))
            .text_sm()
            .text_right()
            .text_color(color)
            .child(format!("{}.", ix + 1))
    }

    fn render_custom_row(&self, f: &CustomField, cx: &mut Context<Self>) -> AnyElement {
        let concealed = f.kind == FieldKind::Concealed;
        let revealed = self.revealed_custom.contains(&f.id);
        let shown: SharedString = match f.kind {
            FieldKind::Concealed if !revealed => widgets::masked(&f.value),
            FieldKind::Boolean => {
                if flag_value(&f.value) {
                    tr("Yes")
                } else {
                    tr("No")
                }
            }
            _ => f.value.clone().into(),
        };
        let (id, value) = (f.id.clone(), f.value.clone());
        // The label may also name a standard field or another custom one.
        let by_label = self
            .item
            .as_ref()
            .is_some_and(|it| item_field(it, &f.label).as_ref() == Ok(&f.value));
        let field = if by_label { &f.label } else { &f.id };
        let field = (!f.value.is_empty()).then_some(field.as_str());
        let reference = self.reference_button(&format!("cf-{id}"), field, cx);
        let actions = h_flex()
            .flex_none()
            .gap_2()
            .when(concealed, |el| {
                let id = id.clone();
                el.child(
                    widgets::icon_button(
                        SharedString::from(format!("reveal-cf-{id}")),
                        if revealed { "eye_off" } else { "eye" },
                        if revealed { tr("Hide") } else { tr("Reveal") },
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.revealed_custom.remove(&id) {
                            this.revealed_custom.insert(id.clone());
                            this.schedule_hide(None, Some(id.clone()), cx);
                        }
                        cx.notify();
                    })),
                )
            })
            .children(reference)
            .child(self.copy_button(
                format!("copy-cf-{id}"),
                if f.is_list {
                    tr("Copy All")
                } else {
                    tr("Copy")
                },
                value,
                concealed,
                cx,
            ));
        let label = widgets::field_label(f.label.clone(), cx);
        let value = div().text_sm().overflow_hidden().map(|el| {
            if f.is_list {
                el.child(self.render_list_values(f, cx))
            } else {
                el.when(concealed, |el| el.font_family(widgets::mono_font(cx)))
                    .child(shown)
            }
        });
        widgets::value_row(label, actions, value).into_any_element()
    }

    /// Button that picks the autofill rule of a website in the editor.
    fn autofill_button(
        &self,
        site: Option<usize>,
        mode: AutofillMode,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = match site {
            None => SharedString::from("autofill-site"),
            Some(ix) => SharedString::from(format!("autofill-site-{ix}")),
        };
        let detail = cx.entity().downgrade();
        Button::new(id)
            .outline()
            .w(px(136.))
            .label(autofill_short(mode))
            .dropdown_caret(true)
            .tooltip(tr("Autofill"))
            .dropdown_menu(move |mut menu, _, _| {
                menu = menu.min_w(px(280.)).check_side(Side::Right);
                for option in AutofillMode::ALL {
                    let detail = detail.clone();
                    menu = menu.item(
                        widgets::menu_item(autofill_label(option))
                            .checked(option == mode)
                            .on_click(move |_, _, cx| {
                                let _ = detail
                                    .update(cx, |this, cx| this.set_autofill(site, option, cx));
                            }),
                    );
                }
                menu
            })
            .into_any_element()
    }

    /// The websites of an item in the editor: each address with its autofill
    /// rule, explained for that very site.
    fn render_website_inputs(
        &self,
        editor: &Editor,
        primary: &Entity<InputState>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = *Palette::get(cx);
        let sites: Vec<(Option<usize>, Entity<InputState>, AutofillMode)> =
            std::iter::once((None, primary.clone(), editor.website_autofill))
                .chain(
                    editor
                        .additional_websites
                        .iter()
                        .enumerate()
                        .map(|(ix, w)| (Some(ix), w.url.clone(), w.autofill)),
                )
                .collect();
        let rows: Vec<AnyElement> = sites
            .into_iter()
            .map(|(site, input, mode)| {
                let caption = autofill_caption(mode, &input.read(cx).value());
                v_flex()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(div().flex_1().min_w_0().child(Input::new(&input)))
                            .child(self.autofill_button(site, mode, cx))
                            .child(
                                widgets::icon_button(
                                    SharedString::from(match site {
                                        None => "remove-site".to_string(),
                                        Some(ix) => format!("remove-site-{ix}"),
                                    }),
                                    "minus",
                                    tr("Remove Website"),
                                )
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        this.remove_website(site, window, cx)
                                    },
                                )),
                            ),
                    )
                    .when_some(caption, |el, caption| {
                        el.child(
                            div()
                                .text_xs()
                                .text_color(p.muted_foreground)
                                .child(caption),
                        )
                    })
                    .into_any_element()
            })
            .collect();
        v_flex()
            .gap_3()
            .children(rows)
            .child(
                h_flex().child(
                    widgets::toolbar_icon_button("add-website", "plus", tr("Add Another Website"))
                        .on_click(cx.listener(|this, _, window, cx| this.add_website(window, cx))),
                ),
            )
            .into_any_element()
    }

    /// What the card type input shows while empty: the type recognised from the
    /// card number, as saving uses it.
    fn card_type_caption(
        editor: &Editor,
        input: &Entity<InputState>,
        cx: &App,
    ) -> Option<SharedString> {
        if !input.read(cx).value().trim().is_empty() {
            return None;
        }
        let (_, number) = editor
            .inputs
            .iter()
            .find(|(spec, _)| spec.field == Field::CardNumber)?;
        let name = detect_card_type(&number.read(cx).value())?;
        Some(tr_args(
            "Recognised from the card number: %1. It is saved unless you enter another type.",
            &[name],
        ))
    }

    /// A text input whose value can also be picked from `choices`.
    fn render_choice_input(
        id: &'static str,
        input: &Entity<InputState>,
        choices: Vec<SharedString>,
        caption: Option<SharedString>,
        on_choose: impl Fn(&mut Window, &mut App) + Clone + 'static,
        cx: &App,
    ) -> AnyElement {
        let p = *Palette::get(cx);
        let current = input.read(cx).value().trim().to_lowercase();
        let target = input.clone();
        v_flex()
            .gap_1()
            .child(
                h_flex()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(Input::new(input)))
                    .child(
                        Button::new(id)
                            .outline()
                            .label(tr("Choose"))
                            .dropdown_caret(true)
                            .dropdown_menu(move |mut menu, _, _| {
                                menu = menu
                                    .min_w(px(180.))
                                    .max_h(px(360.))
                                    .scrollable(true)
                                    .check_side(Side::Right);
                                for choice in choices.clone() {
                                    let target = target.clone();
                                    let on_choose = on_choose.clone();
                                    menu = menu.item(
                                        widgets::menu_item(choice.clone())
                                            .checked(choice.to_lowercase() == current)
                                            .on_click(move |_, window, cx| {
                                                target.update(cx, |input, cx| {
                                                    input.set_value(choice.clone(), window, cx)
                                                });
                                                on_choose(window, cx);
                                            }),
                                    );
                                }
                                menu
                            }),
                    ),
            )
            .when_some(caption, |el, caption| {
                el.child(
                    div()
                        .text_xs()
                        .text_color(p.muted_foreground)
                        .child(caption),
                )
            })
            .into_any_element()
    }

    /// Buttons adding the fields suggested for group `title` that it lacks.
    fn render_suggestions(
        &self,
        editor: &Editor,
        title: &'static str,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let buttons: Vec<AnyElement> = field_suggestions(editor.category)
            .filter(|s| fields::custom_group(editor.category, s.group) == Some(title))
            .filter(|s| {
                let (label, translated) = (s.label.to_lowercase(), tr(s.label).to_lowercase());
                !editor.custom.iter().any(|f| {
                    let current = f.label.read(cx).value().trim().to_lowercase();
                    current == label || current == translated
                })
            })
            .map(|s| {
                widgets::toolbar_icon_button(
                    SharedString::from(format!("suggest-{}", s.label)),
                    "plus",
                    tr(s.label),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.insert_custom_field(s.kind, &tr(s.label), s.group, window, cx)
                }))
                .into_any_element()
            })
            .collect();
        (!buttons.is_empty()).then(|| {
            h_flex()
                .flex_wrap()
                .gap_2()
                .children(buttons)
                .into_any_element()
        })
    }

    fn render_editor(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(editor) = &self.editor else {
            return div().into_any_element();
        };
        let p = *Palette::get(cx);
        let tone = p.categories[fields::category_tone(editor.category)];
        let labeled = |label: SharedString, field: AnyElement| {
            v_flex()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.muted_foreground)
                        .child(label),
                )
                .child(field)
        };

        let detail = cx.entity().downgrade();
        let current_cat = editor.category;
        let category_control = if editor.is_new {
            Button::new("editor-category")
                .outline()
                .icon(widgets::button_icon(fields::category_icon(current_cat)))
                .label(tr(fields::category_label(current_cat)))
                .dropdown_caret(true)
                .dropdown_menu(move |mut menu, _, _| {
                    menu = menu
                        .min_w(px(200.))
                        .max_h(px(360.))
                        .scrollable(true)
                        .check_side(Side::Right);
                    for &category in &ALL_CATEGORIES {
                        let detail = detail.clone();
                        menu = menu.item(
                            widgets::menu_item(tr(fields::category_label(category)))
                                .icon(widgets::button_icon(fields::category_icon(category)))
                                .checked(category == current_cat)
                                .on_click(move |_, window, cx| {
                                    let _ = detail.update(cx, |this, cx| {
                                        this.change_category(category, window, cx)
                                    });
                                }),
                        );
                    }
                    menu
                })
                .into_any_element()
        } else {
            widgets::tag(
                tr(fields::category_label(current_cat)),
                tone,
                tone.opacity(0.14),
            )
            .into_any_element()
        };

        let edit_url = editor
            .inputs
            .iter()
            .find(|(spec, _)| spec.field == Field::Website)
            .map(|(_, input)| input.read(cx).value().to_string())
            .unwrap_or_default();
        let editor_header = h_flex()
            .flex_wrap()
            .items_start()
            .gap_3()
            .child(
                h_flex()
                    .flex_1()
                    .min_w(px(240.))
                    .items_center()
                    .gap_3()
                    .child(self.render_logo_button(editor, &edit_url, tone, cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_2()
                            .child(Input::new(&editor.title))
                            .child(h_flex().child(category_control)),
                    ),
            )
            .child(
                h_flex()
                    .flex_none()
                    .gap_2()
                    .child(
                        widgets::secondary_button("cancel-edit", tr("Cancel"))
                            .on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx))),
                    )
                    .child(
                        widgets::primary_button("save-edit", tr("Save"))
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            );

        let field_inputs: Vec<AnyElement> =
            editor
                .inputs
                .iter()
                .enumerate()
                .map(|(ix, (spec, input))| {
                    if spec.field == Field::Website && fields::has_website_rules(editor.category) {
                        return labeled(tr(spec.label), self.render_website_inputs(editor, input, cx))
                            .into_any_element();
                    }
                    if spec.field == Field::CardType {
                        let choices = CARD_TYPES.into_iter().map(SharedString::from).collect();
                        let caption = Self::card_type_caption(editor, input, cx);
                        return labeled(
                            tr(spec.label),
                            Self::render_choice_input(
                                "card-type",
                                input,
                                choices,
                                caption,
                                |_, _| {},
                                cx,
                            ),
                        )
                        .into_any_element();
                    }
                    if spec.field == Field::DbType {
                        let choices = DATABASE_ENGINES.iter().map(|e| e.name.into()).collect();
                        let detail = cx.entity().downgrade();
                        // Setting a value does not emit a change, so tell the editor.
                        let on_choose = move |window: &mut Window, cx: &mut App| {
                            let _ = detail.update(cx, |this, cx| this.engine_changed(window, cx));
                        };
                        return labeled(
                            tr(spec.label),
                            Self::render_choice_input(
                                "db-type", input, choices, None, on_choose, cx,
                            ),
                        )
                        .into_any_element();
                    }
                    if spec.field == Field::SshPrivateKey {
                        return labeled(
                            tr(spec.label),
                            self.render_private_key_input(editor, input, cx),
                        )
                        .into_any_element();
                    }
                    if spec.field == Field::BankAccountType {
                        let choices = BANK_ACCOUNT_TYPES.map(tr).to_vec();
                        return labeled(
                            tr(spec.label),
                            Self::render_choice_input(
                                "bank-account-type",
                                input,
                                choices,
                                None,
                                |_, _| {},
                                cx,
                            ),
                        )
                        .into_any_element();
                    }
                    if matches!(spec.field, Field::WalletType | Field::WalletNetwork) {
                        let (id, choices) = if spec.field == Field::WalletType {
                            ("wallet-type", WALLET_TYPES.map(tr).to_vec())
                        } else {
                            ("wallet-network", WALLET_NETWORKS.map(SharedString::from).to_vec())
                        };
                        return labeled(
                            tr(spec.label),
                            Self::render_choice_input(id, input, choices, None, |_, _| {}, cx),
                        )
                        .into_any_element();
                    }
                    if spec.field == Field::WifiSecurity {
                        let choices = WIFI_SECURITY_TYPES.map(tr).to_vec();
                        return labeled(
                            tr(spec.label),
                            Self::render_choice_input(
                                "wifi-security",
                                input,
                                choices,
                                None,
                                |_, _| {},
                                cx,
                            ),
                        )
                        .into_any_element();
                    }
                    if spec.field == Field::WifiHidden {
                        let on = !input.read(cx).value().is_empty();
                        let target = input.clone();
                        return labeled(
                            tr(spec.label),
                            h_flex()
                                .h(px(32.))
                                .items_center()
                                .gap_2()
                                .child(Switch::new("wifi-hidden").checked(on).on_click(cx.listener(
                                    move |_, on: &bool, window, cx| {
                                        let value = if *on { tr("Yes") } else { "".into() };
                                        target.update(cx, |input, cx| {
                                            input.set_value(value, window, cx)
                                        });
                                        cx.notify();
                                    },
                                )))
                                .child(div().text_sm().child(if on { tr("Yes") } else { tr("No") }))
                                .into_any_element(),
                        )
                        .into_any_element();
                    }
                    if spec.field == Field::Gender {
                        let choices = ["Male", "Female", "Other"].map(tr).to_vec();
                        return labeled(
                            tr(spec.label),
                            Self::render_choice_input("gender", input, choices, None, |_, _| {}, cx),
                        )
                        .into_any_element();
                    }
                    let generate = fields::can_generate(spec.field);
                let scan = spec.field == Field::TotpSecret;
                let hint = fields::input_hint(spec.field, &input.read(cx).value());
                    // Words pasted one per line would otherwise be glued together.
                    let phrase = (spec.field == Field::WalletRecoveryPhrase).then(|| input.clone());
                    labeled(
                        tr(spec.label),
                        h_flex()
                            .gap_2()
                            .child(div().flex_1().min_w_0().child(
                                Input::new(input)
                                    .when(spec.concealed, |el| el.mask_toggle())
                                    .when_some(phrase, |el, target| {
                                        el.on_paste(move |clipboard, window, cx| {
                                            let Some(text) =
                                                clipboard.text().filter(|t| t.contains('\n'))
                                            else {
                                                return false;
                                            };
                                            target.update(cx, |input, cx| {
                                                input.replace(single_line(&text), window, cx)
                                            });
                                            true
                                        })
                                    }),
                            ))
                            .when(scan, |el| {
                            el.child(
                                widgets::input_action_button(("scan-qr", ix), tr("Scan QR"))
                                    .tooltip(tr("Read the 2FA secret from a QR code image (clipboard or file)"))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.scan_qr(ix, window, cx)
                                    })),
                            )
                        })
                        .when(generate, |el| {
                                el.child(
                                    widgets::input_action_button(("generate", ix), tr("Generate"))
                                        .tooltip(tr("Generate strong random password"))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.generate_password(ix, window, cx)
                                        })),
                                )
                            })
                            .into_any_element(),
                    )
                    .when_some(hint, |el, hint| {
                        el.child(
                            div()
                                .text_xs()
                                .text_color(p.muted_foreground)
                                .child(tr(hint)),
                        )
                    })
                    .into_any_element()
                })
                .collect();
        let mut groups: Vec<(Option<&'static str>, Vec<AnyElement>)> = Vec::new();
        for ((spec, _), input) in editor.inputs.iter().zip(field_inputs) {
            match groups.last_mut() {
                Some((group, inputs)) if *group == spec.group => inputs.push(input),
                _ => groups.push((spec.group, vec![input])),
            }
        }
        let mut ssh_generator = (editor.category == Category::SshKey).then(|| {
            let busy = editor.generating_ssh.is_some();
            let detail = cx.entity().downgrade();
            h_flex().child(
                Button::new("generate-ssh")
                    .outline()
                    .icon(widgets::button_icon("category_ssh"))
                    .label(if busy {
                        tr("Generating Key...")
                    } else {
                        tr("Generate Key Pair")
                    })
                    .disabled(busy)
                    .dropdown_caret(true)
                    .dropdown_menu(move |mut menu, _, _| {
                        for algorithm in SshKeyAlgorithm::ALL {
                            let detail = detail.clone();
                            let label = match algorithm {
                                SshKeyAlgorithm::Ed25519 => {
                                    tr_args("%1 (recommended)", &[algorithm.name()])
                                }
                                _ => algorithm.name().into(),
                            };
                            menu = menu.item(widgets::menu_item(label).on_click(
                                move |_, window, cx| {
                                    let _ = detail.update(cx, |this, cx| {
                                        this.generate_ssh_key(algorithm, window, cx)
                                    });
                                },
                            ));
                        }
                        menu
                    }),
            )
        });

        let all_custom_inputs: Vec<AnyElement> = editor
            .custom
            .iter()
            .enumerate()
            .map(|(i, f)| {
                // Pasting a list into any value offers to split it.
                let value_input = |input: &Entity<InputState>, cx: &mut Context<Self>| {
                    let view = cx.entity().downgrade();
                    let (field_id, target) = (f.id.clone(), input.clone());
                    Input::new(input)
                        .when(f.kind == FieldKind::Concealed, |el| el.mask_toggle())
                        .on_paste(move |clipboard, window, cx| {
                            let Some(text) = clipboard.text() else {
                                return false;
                            };
                            view.update(cx, |this, cx| {
                                this.offer_list_import(&field_id, &target, &text, window, cx)
                            })
                            .unwrap_or(false)
                        })
                };
                h_flex()
                    .gap_2()
                    .items_start()
                    .child(div().w(px(160.)).child(Input::new(&f.label)))
                    .child(
                        div().flex_1().min_w_0().child(match &f.value {
                            CustomValue::Text(input) => value_input(input, cx).into_any_element(),
                            CustomValue::List(inputs) => {
                                let rows: Vec<AnyElement> = inputs
                                    .iter()
                                    .enumerate()
                                    .map(|(n, input)| {
                                        h_flex()
                                            .gap_2()
                                            .child(Self::list_number(n, p.muted_foreground))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .child(value_input(input, cx)),
                                            )
                                            .child(
                                                widgets::icon_button(
                                                    SharedString::from(format!(
                                                        "remove-value-{i}-{n}"
                                                    )),
                                                    "minus",
                                                    tr_args(
                                                        "Remove Value %1",
                                                        &[&(n + 1).to_string()],
                                                    ),
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.remove_list_value(i, n, cx)
                                                })),
                                            )
                                            .into_any_element()
                                    })
                                    .collect();
                                v_flex()
                                    .gap_2()
                                    .children(rows)
                                    .child(
                                        // Lined up with the inputs, past the numbers.
                                        h_flex().pl(px(32.)).child(
                                            widgets::toolbar_icon_button(
                                                ("add-value", i),
                                                "plus",
                                                tr("Add Value"),
                                            )
                                            .on_click(
                                                cx.listener(move |this, _, window, cx| {
                                                    this.add_list_value(i, window, cx)
                                                }),
                                            ),
                                        ),
                                    )
                                    .into_any_element()
                            }
                            CustomValue::Date(picker) => DatePicker::new(picker)
                                .placeholder(tr("Pick a date"))
                                .cleanable(true)
                                .into_any_element(),
                            CustomValue::Flag(on) => h_flex()
                                .h(px(32.))
                                .items_center()
                                .gap_2()
                                .child(Switch::new(("cf-flag", i)).checked(*on).on_click(
                                    cx.listener(move |this, on: &bool, _, cx| {
                                        if let Some(field) =
                                            this.editor.as_mut().and_then(|e| e.custom.get_mut(i))
                                        {
                                            field.value = CustomValue::Flag(*on);
                                        }
                                        cx.notify();
                                    }),
                                ))
                                .child(div().text_sm().child(if *on {
                                    tr("Yes")
                                } else {
                                    tr("No")
                                }))
                                .into_any_element(),
                        }),
                    )
                    .child(
                        // Centred on the first input, also next to a taller list.
                        h_flex().h(px(32.)).child(
                            widgets::icon_button(("remove-cf", i), "trash", tr("Delete")).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    if let Some(editor) = &mut this.editor {
                                        if i < editor.custom.len() {
                                            editor.custom.remove(i);
                                        }
                                    }
                                    cx.notify();
                                }),
                            ),
                        ),
                    )
                    .into_any_element()
            })
            .collect();
        // Custom fields of a group follow its fixed fields; the others have
        // their own card.
        let mut custom_inputs: Vec<AnyElement> = Vec::new();
        for (f, input) in editor.custom.iter().zip(all_custom_inputs) {
            let title = fields::custom_group(editor.category, &f.group);
            match groups
                .iter_mut()
                .find(|(group, _)| group.is_some() && *group == title)
            {
                Some((_, inputs)) => inputs.push(input),
                None => custom_inputs.push(input),
            }
        }

        let field_cards: Vec<AnyElement> = groups
            .into_iter()
            .map(|(group, inputs)| {
                let Some(title) = group else {
                    return Self::card(tr(fields::section_title(editor.category)), cx)
                        .children(inputs)
                        .children(ssh_generator.take())
                        .into_any_element();
                };
                let open = editor.open_groups.contains(title);
                Self::card(tr(title), cx)
                    .when(open, |el| el.children(inputs))
                    .when(open, |el| {
                        el.children(self.render_suggestions(editor, title, cx))
                    })
                    .child(
                        h_flex().child(
                            widgets::link_button(
                                SharedString::from(format!("toggle-{title}")),
                                if open {
                                    tr("Hide Fields")
                                } else {
                                    tr("Show Fields")
                                },
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if let Some(editor) = &mut this.editor {
                                        if !editor.open_groups.remove(title) {
                                            editor.open_groups.insert(title);
                                        }
                                    }
                                    cx.notify();
                                },
                            )),
                        ),
                    )
                    .into_any_element()
            })
            .collect();

        let access = self.render_access_editor(editor, cx);
        let environment = editor.category == Category::Environment;
        let list_import = editor
            .list_import
            .as_ref()
            .map(|import| self.render_list_import(import, cx));

        v_flex()
            .gap_4()
            .child(editor_header)
            .when_some(self.error.clone(), |el, err| {
                el.child(widgets::banner(Tone::Danger, err, cx))
            })
            .children(field_cards)
            .children(access)
            .child(
                Self::card(tr(custom_title(editor.category)), cx)
                    .when(custom_inputs.is_empty(), |el| {
                        el.child(
                            div()
                                .text_xs()
                                .italic()
                                .text_color(p.muted_foreground)
                                .child(if environment {
                                    tr("No variables yet. A value can be a reference such as svm://Personal/GitHub/password.")
                                } else {
                                    tr("No custom fields yet.")
                                }),
                        )
                    })
                    .children(custom_inputs)
                    .children(list_import)
                    .child(if environment {
                        h_flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                widgets::toolbar_icon_button("add-variable", "plus", tr("Variable"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.add_custom_field(FieldKind::Text, window, cx)
                                    })),
                            )
                            .child(
                                widgets::toolbar_icon_button(
                                    "add-secret-variable",
                                    "plus",
                                    tr("Secret Variable"),
                                )
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.add_custom_field(FieldKind::Concealed, window, cx)
                                    },
                                )),
                            )
                            .child(
                                widgets::toolbar_icon_button("paste-env", "copy", tr("Paste .env"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.paste_dotenv(window, cx)
                                    })),
                            )
                            .child(
                                widgets::toolbar_icon_button(
                                    "import-env",
                                    "folder_open",
                                    tr("Import .env File"),
                                )
                                .on_click(cx.listener(
                                    |this, _, window, cx| this.import_dotenv(window, cx),
                                )),
                            )
                    } else {
                        h_flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                widgets::toolbar_icon_button(
                                    "add-text-field",
                                    "plus",
                                    tr("Text Field"),
                                )
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.add_custom_field(FieldKind::Text, window, cx)
                                    },
                                )),
                            )
                            .child(
                                widgets::toolbar_icon_button(
                                    "add-secret-field",
                                    "plus",
                                    tr("Hidden Field"),
                                )
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.add_custom_field(FieldKind::Concealed, window, cx)
                                    },
                                )),
                            )
                            .child(
                                widgets::toolbar_icon_button(
                                    "add-flag-field",
                                    "plus",
                                    tr("Yes/No Field"),
                                )
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.add_custom_field(FieldKind::Boolean, window, cx)
                                    },
                                )),
                            )
                            .child(
                                widgets::toolbar_icon_button(
                                    "add-date-field",
                                    "plus",
                                    tr("Date Field"),
                                )
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.add_custom_field(FieldKind::Date, window, cx)
                                    },
                                )),
                            )
                            .child(
                                widgets::toolbar_icon_button(
                                    "paste-list",
                                    "copy",
                                    tr("Paste List"),
                                )
                                .tooltip(tr(
                                    "Create one field holding the copied list, e.g. recovery codes",
                                ))
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.paste_list(window, cx)),
                                ),
                            )
                    }),
            )
            .child(
                Self::card(
                    if editor.category == Category::SecureNote {
                        tr("Secure Note Content")
                    } else {
                        tr("Notes")
                    },
                    cx,
                )
                .child(Textarea::new(&editor.notes).h(px(120.))),
            )
            .into_any_element()
    }
}

impl Render for ItemDetail {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *Palette::get(cx);
        let body = match (&self.editor, &self.item) {
            (Some(_), _) => self.render_editor(cx),
            (None, Some(item)) => {
                let item = item.clone();
                self.render_view(&item, cx)
            }
            (None, None) => {
                return div()
                    .size_full()
                    .bg(p.background)
                    .child(self.render_empty(cx))
            }
        };
        div().size_full().bg(p.background).child(
            div()
                .id("detail-scroll")
                .size_full()
                .overflow_y_scroll()
                .child(div().w_full().p(metrics::SPACE_XL).child(body)),
        )
    }
}

/// Inserts a subtle 1px hairline divider between adjacent rows in a section card.
fn interleave_dividers(rows: Vec<AnyElement>, border: Hsla) -> Vec<AnyElement> {
    let mut out = Vec::with_capacity(rows.len().saturating_mul(2));
    for (ix, row) in rows.into_iter().enumerate() {
        if ix > 0 {
            out.push(div().h(px(1.)).w_full().bg(border).into_any_element());
        }
        out.push(row);
    }
    out
}

/// Human-readable file size (B, KB, MB, GB).
/// One technical value of a passkey; `code` sets it in the monospace face.
fn passkey_detail(label: &str, value: String, code: bool, cx: &App) -> gpui_kit::Div {
    v_flex()
        .gap_0p5()
        .child(widgets::field_label(tr(label), cx))
        .child(
            div()
                .text_sm()
                .when(code, |el| el.font_family(widgets::mono_font(cx)))
                .whitespace_normal()
                .child(value),
        )
}

fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_values_keep_order_and_set_labelled_pairs_apart() {
        let entries: Vec<_> = parse_field_list("My codes\n1. a1b2-c3d4\nPIN: 4821\n2. e5f6-g7h8")
            .into_iter()
            .map(|e| {
                let on = e.likely;
                (e, on)
            })
            .collect();
        let (values, labelled) = selected_values(&entries);
        assert_eq!(values, ["a1b2-c3d4", "e5f6-g7h8"]);
        assert_eq!(labelled, [("PIN".to_string(), "4821".to_string())]);
        assert_eq!(single_line("a1\r\n\n b2 \n"), "a1 b2");
    }

    #[test]
    fn custom_flag_and_date_values_parse() {
        for yes in ["true", "1", "yes", "On", " TRUE "] {
            assert!(flag_value(yes), "{yes}");
        }
        for no in ["false", "0", "", "no", "maybe"] {
            assert!(!flag_value(no), "{no}");
        }
        let date = parse_field_date("2026-12-16").expect("iso date");
        assert_eq!(date.strftime("%Y-%m-%d").to_string(), "2026-12-16");
        assert!(parse_field_date("16/12/2026").is_none());
        assert!(parse_field_date("2026-02-30").is_none());
    }

    const CODES: &str = "GitHub recovery codes\n1. a1b2-c3d4\n2. e5f6-g7h8\n3. i9j0-k1l2\n";

    /// Runs `f` on an inspector in a headless window, over an unlocked vault
    /// in a temporary directory.
    fn with_detail(
        cx: &mut gpui_kit::TestAppContext,
        f: impl FnOnce(&Entity<ItemDetail>, &mut Window, &mut App),
    ) -> std::path::PathBuf {
        use gpui_kit::base::Root;

        let dir = std::env::temp_dir().join(format!("svm-desktop-{}", new_custom_field_id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let core = crate::core::Core::open_at(&dir);
        core.create_initial_vault("Test", "correct horse battery", "recovery-key")
            .expect("vault");
        let state = cx.update(|cx| {
            gpui_kit::init(cx);
            crate::theme::init(false, cx);
            AppState::for_test(core, cx)
        });
        let mut detail = None;
        let window = cx.open_window(gpui_kit::size(px(1000.), px(2000.)), |window, cx| {
            let view = cx.new(|cx| ItemDetail::new(state, window, cx));
            detail = Some(view.clone());
            Root::new(view, window, cx)
        });
        let detail = detail.expect("inspector");
        cx.update_window(window.into(), |_, window, cx| {
            detail.update(cx, |this, cx| this.create(Category::Login, window, cx));
            f(&detail, window, cx);
        })
        .expect("window");
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn custom_fields(detail: &Entity<ItemDetail>, cx: &App) -> Vec<(String, String, FieldKind)> {
        let item = detail.read(cx).collect(cx).expect("editor");
        item.custom_fields
            .into_iter()
            .map(|f| (f.label, f.value, f.kind))
            .collect()
    }

    /// Copies `text` and pastes it into the value of the last custom field.
    fn paste_into_last(detail: &Entity<ItemDetail>, text: &str, window: &mut Window, cx: &mut App) {
        use gpui_kit::test::TestWindowExt as _;

        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text.into()));
        detail.update(cx, |this, cx| {
            let field = this.editor.as_ref().and_then(|e| e.custom.last());
            let input = match field.map(|f| &f.value) {
                Some(CustomValue::Text(input)) => input,
                Some(CustomValue::List(inputs)) => inputs.last().expect("a value"),
                _ => panic!("no text input"),
            };
            input.update(cx, |input, cx| input.focus(window, cx));
        });
        window.render_frame(cx);
        window.press("secondary-v", cx);
        window.render_frame(cx);
    }

    #[gpui_kit::test]
    fn suggested_fields_are_added_relabelled_and_saved_in_their_group(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use gpui_kit::test::TestWindowExt as _;

        with_detail(cx, |detail, window, cx| {
            detail.update(cx, |this, cx| this.create(Category::Identity, window, cx));
            window.render_frame(cx);
            window.click("toggle-Internet Details", cx);
            window.render_frame(cx);
            for id in [
                "suggest-Zalo",
                "suggest-Telegram",
                "suggest-Reminder Answer",
            ] {
                window.click(id, cx);
                window.render_frame(cx);
            }
            // Zalo becomes Signal; Telegram is left empty.
            detail.update(cx, |this, cx| {
                let custom = &this.editor.as_ref().expect("editor").custom;
                let set = |input: &Entity<InputState>,
                           text: &'static str,
                           window: &mut Window,
                           cx: &mut App| {
                    input.update(cx, |input, cx| input.set_value(text, window, cx))
                };
                set(&custom[0].label, "Signal", window, cx);
                for (ix, text) in [(0, "0901"), (2, "Rex")] {
                    let CustomValue::Text(input) = &custom[ix].value else {
                        panic!("no text input");
                    };
                    set(input, text, window, cx);
                }
                this.save(window, cx);
            });
            let saved = detail.read(cx).item.clone().expect("saved item");
            let fields: Vec<_> = saved
                .custom_fields
                .iter()
                .map(|f| (f.label.clone(), f.value.as_str(), f.kind, f.group.as_str()))
                .collect();
            assert_eq!(
                fields,
                [
                    ("Signal".to_string(), "0901", FieldKind::Text, "internet"),
                    (
                        tr("Reminder Answer").to_string(),
                        "Rex",
                        FieldKind::Concealed,
                        "internet"
                    ),
                ]
            );
            // Shown, and edited again with the group unfolded.
            window.render_frame(cx);
            detail.update(cx, |this, cx| this.edit(window, cx));
            window.render_frame(cx);
            window.click("suggest-Zalo", cx);
            assert_eq!(
                detail
                    .read(cx)
                    .editor
                    .as_ref()
                    .expect("editor")
                    .custom
                    .len(),
                3
            );
        });
    }

    #[gpui_kit::test]
    fn pasted_ssh_keys_are_stored_intact_and_described(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;

        let pem = include_str!("../../../svm-ssh-agent/tests/fixtures/rsa_passphrase.pem");
        let legacy = include_str!("../../../svm-ssh-agent/tests/fixtures/rsa_pkcs1_legacy.pem");
        let public = include_str!("../../../svm-ssh-agent/tests/fixtures/rsa_passphrase.pub");
        with_detail(cx, |detail, window, cx| {
            let input = |field: Field, cx: &App| {
                let editor = detail.read(cx).editor.as_ref().expect("editor");
                let found = editor.inputs.iter().find(|(spec, _)| spec.field == field);
                found.expect("field").1.clone()
            };
            let caption = |cx: &App| {
                let editor = detail.read(cx).editor.as_ref().expect("editor");
                let text = input(Field::SshPrivateKey, cx).read(cx).value().to_string();
                ItemDetail::ssh_key_caption(editor, &text, cx)
            };
            for (key, problem) in [(pem, None), (legacy, Some(SshKeyError::LegacyEncryption))] {
                detail.update(cx, |this, cx| this.create(Category::SshKey, window, cx));
                window.render_frame(cx);
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(key.into()));
                input(Field::SshPrivateKey, cx).update(cx, |input, cx| input.focus(window, cx));
                window.render_frame(cx);
                window.press("secondary-v", cx);
                window.render_frame(cx);
                assert!(caption(cx).expect("caption").1, "a problem is shown");
                input(Field::Password, cx)
                    .update(cx, |input, cx| input.set_value("secret", window, cx));
                window.render_frame(cx);
                assert_eq!(caption(cx).expect("caption").1, problem.is_some());

                detail.update(cx, |this, cx| this.save(window, cx));
                window.render_frame(cx);
                let saved = detail.read(cx).item.clone().expect("saved item");
                assert_eq!(saved.ssh_private_key, key);
                let message = problem.as_ref().map(|p| tr(p.message()));
                assert_eq!(detail.read(cx).ssh_problem, message);
                if problem.is_none() {
                    assert_eq!(saved.ssh_public_key, public.trim());
                    assert!(saved.ssh_fingerprint.starts_with("SHA256:"));
                }
                // Saving again without touching the key keeps it.
                detail.update(cx, |this, cx| this.edit(window, cx));
                window.render_frame(cx);
                detail.update(cx, |this, cx| this.save(window, cx));
                let saved = detail.read(cx).item.clone().expect("saved item");
                assert_eq!(saved.ssh_private_key, key);
            }

            // A generated key replaces the fields, passphrase included.
            detail.update(cx, |this, cx| {
                this.create(Category::SshKey, window, cx);
                let algorithm = SshKeyAlgorithm::Ed25519;
                let key = generate_ssh_keypair(algorithm, "me");
                this.fill_ssh_key(algorithm, key.clone(), window, cx);
                this.save(window, cx);
                let (item, key) = (this.item.clone().expect("item"), key.expect("key"));
                assert_eq!(item.ssh_private_key, key.private_key_pem);
                assert_eq!(item.ssh_public_key, key.public_key_openssh);
                assert_eq!(item.ssh_fingerprint, key.fingerprint_sha256);
                assert!(item.title.contains("Ed25519"));
                assert!(this.ssh_problem.is_none());
            });
        });
    }

    #[gpui_kit::test]
    fn environments_take_dotenv_files_and_keep_exact_values(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;

        with_detail(cx, |detail, window, cx| {
            let key = "-----BEGIN-----\nab cd\n-----END-----";
            detail.update(cx, |this, cx| {
                this.create(Category::Environment, window, cx);
                this.add_dotenv("PORT=80\nTOKEN=a", window, cx);
                let text = format!("export TOKEN=b\nKEY=\"{key}\"\nPAD=' x '");
                this.add_dotenv(&text, window, cx);
                this.add_dotenv("not a file", window, cx);
                this.editor.as_mut().expect("editor").ai_access = true;
            });
            window.render_frame(cx);
            detail.update(cx, |this, cx| this.save(window, cx));
            window.render_frame(cx);
            let item = detail.read(cx).item.clone().expect("saved");
            assert!(item.ai_access);
            let shown = |item: &VaultItem| -> Vec<(String, String, FieldKind)> {
                let fields = item.custom_fields.iter();
                fields
                    .map(|f| (f.label.clone(), f.value.clone(), f.kind))
                    .collect()
            };
            let expected = [
                ("PORT", "80", FieldKind::Text),
                ("TOKEN", "b", FieldKind::Concealed),
                ("KEY", key, FieldKind::Concealed),
                ("PAD", " x ", FieldKind::Concealed),
            ]
            .map(|(name, value, kind)| (name.to_string(), value.to_string(), kind));
            assert_eq!(shown(&item), expected);
            // Editing something else keeps the line breaks.
            detail.update(cx, |this, cx| {
                this.edit(window, cx);
                this.save(window, cx);
            });
            assert_eq!(
                shown(detail.read(cx).item.as_ref().expect("saved")),
                expected
            );
        });
    }

    #[gpui_kit::test]
    fn every_category_renders_with_all_fields_filled_in(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;

        with_detail(cx, |detail, window, cx| {
            for category in ALL_CATEGORIES {
                detail.update(cx, |this, cx| {
                    this.create(category, window, cx);
                    for (spec, input) in &this.editor.as_ref().expect("editor").inputs {
                        if spec.field != Field::TotpSecret {
                            input.update(cx, |input, cx| input.set_value("12", window, cx));
                        }
                    }
                });
                window.render_frame(cx);
                detail.update(cx, |this, cx| this.save(window, cx));
                window.render_frame(cx);
                detail.update(cx, |this, cx| this.edit(window, cx));
                window.render_frame(cx);
                assert!(detail.read(cx).is_editing(), "{category:?}");
            }
        });
    }

    #[gpui_kit::test]
    fn wifi_networks_switch_hidden_on_and_open_their_qr_code(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;

        with_detail(cx, |detail, window, cx| {
            detail.update(cx, |this, cx| {
                this.create(Category::Wifi, window, cx);
                for (field, value) in [(Field::WifiSsid, "Home"), (Field::Password, "pw-12345")] {
                    let input = this.editor_input(field).expect("input");
                    input.update(cx, |input, cx| input.set_value(value, window, cx));
                }
            });
            window.render_frame(cx);
            window.click("wifi-hidden", cx);
            window.render_frame(cx);
            detail.update(cx, |this, cx| this.save(window, cx));
            window.render_frame(cx);
            let item = detail.read(cx).item.clone().expect("saved");
            assert!(item.wifi_hidden);
            assert_eq!(item.wifi_security, "WPA2/WPA3");
            assert!(!window.has_active_dialog(cx));
            window.click("wifi-qr", cx);
            window.render_frame(cx);
            assert!(window.has_active_dialog(cx));
        });
    }

    #[gpui_kit::test]
    fn paste_list_button_creates_and_saves_one_list_field(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;

        with_detail(cx, |detail, window, cx| {
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(CODES.into()));
            window.render_frame(cx);
            window.click("paste-list", cx);
            window.render_frame(cx);
            assert!(custom_fields(detail, cx).is_empty(), "only a preview yet");

            // Saving is held back until the preview is resolved.
            detail.update(cx, |this, cx| this.save(window, cx));
            assert!(detail.read(cx).is_editing());

            // The heading is not selected; leave out the last code as well.
            window.click(("list-entry", 3usize), cx);
            window.click("list-confirm", cx);
            let expected = vec![(
                tr("Recovery code").to_string(),
                "a1b2-c3d4\ne5f6-g7h8".to_string(),
                FieldKind::Concealed,
            )];
            assert_eq!(custom_fields(detail, cx), expected);

            detail.update(cx, |this, cx| this.save(window, cx));
            assert!(!detail.read(cx).is_editing());
            let saved = detail.read(cx).item.clone().expect("saved item");
            let [field] = saved.custom_fields.as_slice() else {
                panic!("one field expected");
            };
            assert!(field.is_list);
            assert_eq!(field.values(), ["a1b2-c3d4", "e5f6-g7h8"]);

            // Every value is copied on its own; the field copies them all.
            let text = |cx: &App| cx.read_from_clipboard().and_then(|c| c.text());
            window.render_frame(cx);
            window.click(SharedString::from(format!("copy-cf-{}-2", field.id)), cx);
            assert_eq!(text(cx).as_deref(), Some("e5f6-g7h8"));
            window.click(SharedString::from(format!("copy-cf-{}", field.id)), cx);
            assert_eq!(text(cx).as_deref(), Some("a1b2-c3d4\ne5f6-g7h8"));

            // A used code is removed, a new one added; the rest renumber.
            detail.update(cx, |this, cx| this.edit(window, cx));
            window.render_frame(cx);
            window.click("remove-value-0-0", cx);
            window.click(("add-value", 0usize), cx);
            window.input("new1-new2", cx);
            let fields = custom_fields(detail, cx);
            assert_eq!(fields[0].1, "e5f6-g7h8\nnew1-new2");
        });
    }

    #[gpui_kit::test]
    fn pasting_a_list_into_a_value_offers_to_split_it(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;

        with_detail(cx, |detail, window, cx| {
            let pending = |cx: &App| {
                let editor = detail.read(cx).editor.as_ref();
                editor.is_some_and(|e| e.list_import.is_some())
            };
            detail.update(cx, |this, cx| {
                this.add_custom_field(FieldKind::Concealed, window, cx)
            });

            // A single value is pasted as usual.
            paste_into_last(detail, "x9y8-z7w6", window, cx);
            assert!(!pending(cx));
            assert_eq!(custom_fields(detail, cx)[0].1, "x9y8-z7w6");

            // A list is held back, and can still be pasted as one value.
            detail.update(cx, |this, cx| {
                this.add_custom_field(FieldKind::Text, window, cx)
            });
            paste_into_last(detail, "a1b2-c3d4\ne5f6-g7h8", window, cx);
            assert!(pending(cx));
            assert_eq!(custom_fields(detail, cx).len(), 1);
            window.click("list-as-one", cx);
            assert!(!pending(cx));
            assert_eq!(custom_fields(detail, cx)[1].1, "a1b2-c3d4 e5f6-g7h8");

            // Splitting fills the field, keeping its label and kind.
            detail.update(cx, |this, cx| {
                this.add_custom_field(FieldKind::Text, window, cx);
                let label = &this.editor.as_ref().expect("editor").custom[2].label;
                label.update(cx, |input, cx| input.set_value("Code", window, cx));
            });
            paste_into_last(detail, CODES, window, cx);
            window.click("list-confirm", cx);
            let codes = "a1b2-c3d4\ne5f6-g7h8\ni9j0-k1l2";
            let fields = custom_fields(detail, cx);
            assert_eq!(fields.len(), 3);
            assert_eq!(fields[2], ("Code".into(), codes.into(), FieldKind::Text));

            // Pasting into a list extends that same field.
            paste_into_last(detail, "m1n2-o3p4\nq5r6-s7t8", window, cx);
            window.click("list-confirm", cx);
            let fields = custom_fields(detail, cx);
            assert_eq!(fields.len(), 3);
            assert_eq!(fields[2].1, format!("{codes}\nm1n2-o3p4\nq5r6-s7t8"));

            // Locking the vault drops a pending list with the editor.
            detail.update(cx, |this, cx| {
                this.add_custom_field(FieldKind::Text, window, cx)
            });
            paste_into_last(detail, CODES, window, cx);
            assert!(pending(cx));
            detail.update(cx, |this, cx| this.clear(cx));
            assert!(!pending(cx));
        });
    }

    #[gpui_kit::test]
    fn copy_button_confirms_in_place(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;

        with_detail(cx, |detail, window, cx| {
            let copied = |cx: &App| {
                let copied = detail.read(cx).copied.as_ref();
                copied.map(|(id, _)| id.to_string())
            };
            detail.update(cx, |this, cx| {
                this.editor = None;
                if let Some(item) = &mut this.item {
                    item.username = "ada".into();
                    item.website_url = "https://example.com".into();
                }
                cx.notify();
            });
            window.render_frame(cx);
            window.click("copy-Username", cx);
            assert_eq!(copied(cx).as_deref(), Some("copy-Username"));
            let text = |cx: &App| cx.read_from_clipboard().and_then(|c| c.text());
            assert_eq!(text(cx).as_deref(), Some("ada"));

            // Only the last copied row is confirmed.
            window.click("copy-Website", cx);
            assert_eq!(copied(cx).as_deref(), Some("copy-Website"));
            assert_eq!(text(cx).as_deref(), Some("https://example.com"));

            // Copy keeps the right-hand column; Open Website sits before it.
            let (user, site) = (window.find("copy-Username"), window.find("copy-Website"));
            assert_eq!(user.bounds().right(), site.bounds().right());
            let open = window.find("open-Website").bounds();
            assert!(open.right() < site.bounds().left());

            window.click("open-Website", cx);
        });
        assert_eq!(cx.opened_url().as_deref(), Some("https://example.com"));
    }

    #[gpui_kit::test]
    fn logins_keep_several_websites_with_their_own_rules(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;

        with_detail(cx, |detail, window, cx| {
            let website_input = |cx: &App| {
                let editor = detail.read(cx).editor.as_ref().expect("editor");
                let (_, input) = editor
                    .inputs
                    .iter()
                    .find(|(spec, _)| spec.field == Field::Website)
                    .expect("website input");
                input.clone()
            };
            let primary = website_input(cx);
            primary.update(cx, |input, cx| {
                input.set_value("https://accounts.google.com", window, cx)
            });
            window.render_frame(cx);
            window.click("add-website", cx);
            window.input("https://youtube.com", cx);
            detail.update(cx, |this, cx| {
                this.set_autofill(None, AutofillMode::ExactHost, cx);
                this.add_website(window, cx);
                this.set_autofill(Some(1), AutofillMode::Never, cx);
            });
            // Removing a website drops it; the empty third one is dropped on save.
            detail.update(cx, |this, cx| {
                this.add_website(window, cx);
                let sites = &this.editor.as_ref().expect("editor").additional_websites;
                sites[2].url.update(cx, |input, cx| {
                    input.set_value("https://old.example", window, cx)
                });
            });
            detail.update(cx, |this, cx| this.remove_website(Some(2), window, cx));
            detail.update(cx, |this, cx| this.save(window, cx));
            let item = detail.read(cx).item.clone().expect("saved");
            assert_eq!(item.website_autofill, AutofillMode::ExactHost);
            assert_eq!(
                item.additional_websites,
                [Website::new("https://youtube.com", AutofillMode::Anywhere)]
            );
            assert_eq!(
                svm_webauthn::fill_website(&item, "m.youtube.com").map(|w| w.url),
                Some("https://youtube.com".into())
            );
            assert!(svm_webauthn::fill_website(&item, "mail.google.com").is_none());

            // The view lists both websites, each with its own buttons.
            window.render_frame(cx);
            window.click("copy-site-1", cx);
            let text = cx.read_from_clipboard().and_then(|c| c.text());
            assert_eq!(text.as_deref(), Some("https://youtube.com"));
            assert!(window.try_find("open-site-0").is_some());

            // Removing the primary website promotes the next one.
            detail.update(cx, |this, cx| this.edit(window, cx));
            detail.update(cx, |this, cx| this.remove_website(None, window, cx));
            let item = detail.read(cx).collect(cx).expect("editor");
            assert_eq!(item.website_url, "https://youtube.com");
            assert_eq!(item.website_autofill, AutofillMode::Anywhere);
            assert!(item.additional_websites.is_empty());
        });
        assert_eq!(
            autofill_caption(AutofillMode::Anywhere, "https://accounts.google.com/x")
                .map(|c| c.to_string()),
            Some(
                tr_args(
                    "This item will fill anywhere on %1, including its subdomains.",
                    &["google.com"]
                )
                .to_string()
            )
        );
        assert!(autofill_caption(AutofillMode::Never, "").is_none());
    }

    #[gpui_kit::test]
    fn databases_follow_their_engine_and_keep_management_urls(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;

        with_detail(cx, |detail, window, cx| {
            let input = |field: Field, cx: &App| {
                let input = detail.read(cx).editor_input(field);
                input.expect("input")
            };
            let set = |field: Field, text: &'static str, window: &mut Window, cx: &mut App| {
                input(field, cx).update(cx, |input, cx| input.set_value(text, window, cx));
                if field == Field::DbType {
                    detail.update(cx, |this, cx| this.engine_changed(window, cx));
                }
            };
            let port = |cx: &App| input(Field::DbPort, cx).read(cx).value().to_string();

            // A URL typed for a login gets the stricter rule as a database.
            set(Field::Website, "https://kibana.lan:5601", window, cx);
            detail.update(cx, |this, cx| {
                this.change_category(Category::Database, window, cx)
            });
            window.render_frame(cx);
            set(Field::DbType, "MySQL", window, cx);
            assert_eq!(port(cx), "3306");
            set(Field::DbType, "Elasticsearch", window, cx);
            assert_eq!(port(cx), "9200");
            set(Field::DbPort, "9300", window, cx);
            set(Field::DbType, "Oracle", window, cx);
            assert_eq!(port(cx), "9300");
            set(Field::DbPort, "", window, cx);
            set(Field::DbType, "Redis", window, cx);
            assert_eq!(port(cx), "6379");

            for id in ["suggest-SID", "suggest-Alias", "suggest-Connection Options"] {
                window.click(id, cx);
                window.render_frame(cx);
            }
            detail.update(cx, |this, cx| {
                let custom = &this.editor.as_ref().expect("editor").custom;
                let CustomValue::Text(sid) = &custom[0].value else {
                    panic!("no text input");
                };
                sid.update(cx, |input, cx| input.set_value("ORCL", window, cx));
                this.add_website(window, cx);
                let sites = &this.editor.as_ref().expect("editor").additional_websites;
                sites[0].url.update(cx, |input, cx| {
                    input.set_value("https://cerebro.lan:9000", window, cx)
                });
                this.save(window, cx);
            });
            let item = detail.read(cx).item.clone().expect("saved");
            assert_eq!((item.db_type.as_str(), item.db_port), ("redis", 6379));
            assert_eq!(item.website_autofill, AutofillMode::HostPort);
            assert_eq!(
                item.additional_websites,
                [Website::new(
                    "https://cerebro.lan:9000",
                    AutofillMode::HostPort
                )]
            );
            let fields: Vec<_> = item
                .custom_fields
                .iter()
                .map(|f| (f.value.as_str(), f.group.as_str()))
                .collect();
            assert_eq!(fields, [("ORCL", "additional")]);
            window.render_frame(cx);
            assert!(window.try_find("open-site-1").is_some());

            // Editing changes nothing by itself.
            detail.update(cx, |this, cx| this.edit(window, cx));
            let unchanged = detail.read(cx).collect(cx).expect("editor");
            assert_eq!(unchanged, item);
        });
    }

    #[gpui_kit::test]
    fn logos_are_pasted_saved_listed_and_removed(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;

        let mut view = None;
        let dir = with_detail(cx, |detail, window, cx| {
            window.render_frame(cx);
            let png = logo::tests::noise(300, 300, image::ImageFormat::Png);
            let picture = Image::from_bytes(gpui_kit::ImageFormat::Png, png);
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_image(&picture));
            window.click("edit-logo", cx);
            window.render_frame(cx);
            detail.update(cx, |this, cx| this.paste_logo(window, cx));
            view = Some((detail.clone(), window.window_handle()));
        });
        cx.run_until_parked();
        let (detail, window) = view.expect("inspector");
        cx.update_window(window, |_, window, cx| {
            let editor = |cx: &App| {
                let editor = detail.read(cx).editor.as_ref().expect("editor");
                (editor.custom_icon.clone(), editor.logo.is_some())
            };
            let (icon, shown) = editor(cx);
            assert!(svm_domain::is_custom_icon(&icon) && shown);
            // Kept when the type of the new item changes.
            detail.update(cx, |this, cx| {
                this.change_category(Category::Wifi, window, cx)
            });
            assert_eq!(editor(cx).0, icon);
            let item = detail.read(cx).collect(cx).expect("item");
            assert_eq!(item.custom_icon, icon);
            window.render_frame(cx);
            // `(shown in the list, shown in the inspector)` once saved.
            let save = |window: &mut Window, cx: &mut App| {
                detail.update(cx, |this, cx| {
                    this.save(window, cx);
                    this.state.update(cx, |s, cx| s.reload_items(cx));
                });
                window.render_frame(cx);
                let this = detail.read(cx);
                let id = &this.item.as_ref().expect("saved").id;
                (this.state.read(cx).logo(id).is_some(), this.logo.is_some())
            };
            assert_eq!(save(window, cx), (true, true));
            detail.update(cx, |this, cx| this.edit(window, cx));
            assert_eq!(editor(cx).0, icon);
            detail.update(cx, |this, cx| this.set_logo(String::new(), cx));
            assert_eq!(editor(cx), (String::new(), false));
            assert_eq!(save(window, cx), (false, false));
        })
        .expect("window");
        // Saving brought the folder back.
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn typing_a_database_type_fills_in_its_port(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;

        let mut view = None;
        with_detail(cx, |detail, window, cx| {
            detail.update(cx, |this, cx| this.create(Category::Database, window, cx));
            let input = detail.read(cx).editor_input(Field::DbType).expect("type");
            input.update(cx, |input, cx| input.focus(window, cx));
            window.render_frame(cx);
            window.input("mysql", cx);
            view = Some(detail.clone());
        });
        // Input events are delivered once the update above is over.
        cx.run_until_parked();
        let detail = view.expect("inspector");
        cx.update(|cx| {
            let port = detail.read(cx).editor_input(Field::DbPort).expect("port");
            assert_eq!(port.read(cx).value().to_string(), "3306");
        });
    }

    #[gpui_kit::test]
    fn logins_list_their_passkeys_and_remove_one_on_confirmation(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use gpui_kit::test::TestWindowExt as _;
        use svm_domain::PasskeyCredential;

        let passkey = |cid: &str, user_name: &str| PasskeyCredential {
            credential_id: cid.into(),
            rp_id: "github.com".into(),
            user_handle: "2eO7iE7BT7GOYnC3Qa9x4g".into(),
            user_name: user_name.into(),
            user_display_name: "The Octocat".into(),
            algorithm: -7,
            private_key: "pkcs8".into(),
            backup_eligible: true,
            created_at: 1_766_102_400_000,
            ..Default::default()
        };
        with_detail(cx, |detail, window, cx| {
            let core = detail.read(cx).state.read(cx).core.clone();
            let login = VaultItem {
                title: "GitHub".into(),
                username: "octocat".into(),
                password: "hunter2".into(),
                website_url: "https://github.com".into(),
                passkeys: vec![passkey("cid-1", "octocat"), passkey("cid-2", "work")],
                ..VaultItem::default()
            };
            let id = core.upsert_item(&login).expect("save login");

            detail.update(cx, |this, cx| this.show(Some(id.clone()), window, cx));
            window.render_frame(cx);
            // The inspector never holds a private key.
            let shown = detail.read(cx).item.clone().expect("shown");
            assert!(shown.passkeys.iter().all(|p| p.private_key.is_empty()));
            assert!(window.try_find("passkey-details-1").is_some());
            assert!(window.try_find("copy-passkey-id-0").is_none());
            detail.update(cx, |this, cx| this.toggle_passkey_details("cid-1", cx));
            window.render_frame(cx);
            assert!(window.try_find("copy-passkey-id-0").is_some());

            // Editing the login keeps its passkeys and their keys.
            detail.update(cx, |this, cx| this.edit(window, cx));
            detail.update(cx, |this, cx| this.save(window, cx));
            let saved = core.get_item(&id).expect("reload");
            assert_eq!(saved.passkeys.len(), 2);
            assert_eq!(saved.password, "hunter2");

            // The first click only asks; the second removes that passkey alone.
            detail.update(cx, |this, cx| this.remove_passkey("cid-2", cx));
            assert_eq!(core.get_item(&id).expect("reload").passkeys.len(), 2);
            window.render_frame(cx);
            detail.update(cx, |this, cx| this.remove_passkey("cid-2", cx));
            let saved = core.get_item(&id).expect("reload");
            let left: Vec<_> = saved
                .passkeys
                .iter()
                .map(|p| p.credential_id.as_str())
                .collect();
            assert_eq!(left, ["cid-1"]);
            assert!(saved.passkeys[0].backup_eligible);
        });
    }
}
