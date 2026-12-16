//! Item inspector: read-only details with reveal/copy and a live one-time
//! code, and the editor used both for new items and for changes.

use std::{
    collections::HashSet,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use gpui_kit::component::button::Button;
use gpui_kit::component::date_picker::{DatePicker, DatePickerState};
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{h_flex, v_flex, Side, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    div, px, relative, AnyElement, App, Context, Entity, EventEmitter, FontWeight, Hsla,
    SharedString, Task, Window,
};
use svm_domain::{Category, CustomField, FieldKind, VaultItem};

use super::fields::{self, Field, FieldSpec, ALL_CATEGORIES};
use super::{dialogs, history};
use crate::{
    core::Attachment,
    i18n::{tr, tr_args},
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
    kind: FieldKind,
    label: Entity<InputState>,
    value: CustomValue,
}

/// The value control of a custom field, matching its kind.
enum CustomValue {
    /// Text and concealed fields, and date fields whose stored value is not
    /// an ISO date (kept verbatim rather than dropped).
    Text(Entity<InputState>),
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

struct Editor {
    is_new: bool,
    category: Category,
    title: Entity<InputState>,
    inputs: Vec<(FieldSpec, Entity<InputState>)>,
    notes: Entity<TextareaState>,
    custom: Vec<CustomFieldEditor>,
}

pub struct ItemDetail {
    state: Entity<AppState>,
    /// Full (decrypted) record of the shown item.
    item: Option<VaultItem>,
    editor: Option<Editor>,
    revealed: HashSet<Field>,
    revealed_custom: HashSet<String>,
    totp: Option<(String, i32)>,
    confirm_purge: bool,
    error: Option<SharedString>,
    attachments: Vec<Attachment>,
    _totp_task: Option<Task<()>>,
}

/// How long a revealed secret stays visible.
const REVEAL_DURATION: Duration = Duration::from_secs(10);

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
            error: None,
            attachments: Vec::new(),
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
        self.error = None;
        self.attachments.clear();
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

    /// Fills the SSH fields with a new Ed25519 key pair generated by the core.
    fn generate_ssh_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(editor), Some(item)) = (&self.editor, &self.item) else {
            return;
        };
        let title = editor.title.read(cx).value().trim().to_string();
        let title = if title.is_empty() {
            "Generated SSH Key (Ed25519)".to_string()
        } else {
            title
        };
        let comment = editor
            .inputs
            .iter()
            .find(|(spec, _)| spec.field == Field::Username)
            .map(|(_, input)| input.read(cx).value().trim().to_string())
            .filter(|c| !c.is_empty())
            .unwrap_or_else(|| "user@secure-vault".to_string());
        let core = self.state.read(cx).core.clone();
        let generated = core
            .generate_ssh_key(&item.vault_id, &title, &comment)
            .and_then(|id| core.get_item(&id));
        let generated = match generated {
            Ok(generated) => generated,
            Err(err) => {
                self.error = Some(err.into());
                cx.notify();
                return;
            }
        };
        let Some(editor) = &mut self.editor else {
            return;
        };
        for (spec, input) in &editor.inputs {
            let value = match spec.field {
                Field::SshPublicKey => &generated.ssh_public_key,
                Field::SshFingerprint => &generated.ssh_fingerprint,
                _ => continue,
            };
            input.update(cx, |input, cx| input.set_value(value.clone(), window, cx));
        }
        editor.notes.update(cx, |notes, cx| {
            notes.set_value(generated.notes.clone(), window, cx)
        });
        let is_new = editor.is_new;
        editor.is_new = false;
        if let Some(item) = &mut self.item {
            item.is_ssh_loaded = true;
            if is_new {
                // Keep editing the item the core just created.
                item.id = generated.id.clone();
            } else if generated.id != item.id {
                let _ = core.purge_item(&generated.id);
            }
        }
        cx.notify();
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

    fn copy(
        &mut self,
        value: String,
        sensitive: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if value.is_empty() {
            return;
        }
        self.state
            .update(cx, |s, cx| s.copy_to_clipboard(value, sensitive, cx));
        use gpui_kit::component::WindowExt as _;
        window.push_notification(tr("Copied to clipboard"), cx);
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
        let inputs = fields::fields(item.category)
            .into_iter()
            .filter(|spec| !spec.read_only)
            .map(|spec| {
                let input = text_input(
                    fields::get(item, spec.field),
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
        let custom = item
            .custom_fields
            .iter()
            .map(|f| CustomFieldEditor {
                id: f.id.clone(),
                kind: f.kind,
                label: text_input(f.label.clone(), "Label", false, window, cx),
                value: CustomValue::new(f.kind, &f.value, window, cx),
            })
            .collect();
        Editor {
            is_new,
            category: item.category,
            title,
            inputs,
            notes,
            custom,
        }
    }

    pub fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = &self.item else { return };
        if self.editor.is_some() || item.trashed {
            return;
        }
        self.editor = Some(Self::build_editor(item, false, window, cx));
        self.confirm_purge = false;
        cx.notify();
    }

    /// Switches the category of an item being created, keeping typed values
    /// of the fields both categories share.
    fn change_category(&mut self, category: Category, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut item) = self.collect(cx) else {
            return;
        };
        item.category = category;
        self.editor = Some(Self::build_editor(&item, true, window, cx));
        self.item = Some(item);
        cx.notify();
    }

    /// Builds the edited record from the editor inputs.
    fn collect(&self, cx: &App) -> Option<VaultItem> {
        let editor = self.editor.as_ref()?;
        let mut item = self.item.clone()?;
        item.category = editor.category;
        item.title = editor.title.read(cx).value().trim().to_string();
        for (spec, input) in &editor.inputs {
            fields::set(&mut item, spec.field, input.read(cx).value().to_string());
        }
        item.notes = editor.notes.read(cx).value().to_string();
        item.custom_fields = editor
            .custom
            .iter()
            .map(|f| CustomField {
                id: f.id.clone(),
                label: f.label.read(cx).value().trim().to_string(),
                value: f.value.value(cx),
                kind: f.kind,
            })
            // A yes/no field always has a value; keep it only once labelled.
            .filter(|f| {
                !f.label.is_empty() || (f.kind != FieldKind::Boolean && !f.value.is_empty())
            })
            .collect();
        if item.category == Category::Passkey {
            item.has_passkey = true;
        }
        Some(item)
    }

    pub fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        let Some(editor) = &mut self.editor else {
            return;
        };
        let mut raw = [0u8; 8];
        svm_crypto::random_bytes(&mut raw);
        let id = format!(
            "cf-{}",
            raw.iter().map(|b| format!("{b:02x}")).collect::<String>()
        );
        let label = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Label")));
        let value = CustomValue::new(kind, "", window, cx);
        label.update(cx, |input, cx| input.focus(window, cx));
        editor.custom.push(CustomFieldEditor {
            id,
            kind,
            label,
            value,
        });
        cx.notify();
    }

    // ── Rendering ──────────────────────────────────────────────────────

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
        let is_url = field == Field::Website
            && (value.starts_with("https://") || value.starts_with("http://"));
        let row_id = format!("{field:?}");
        // Scored on save (1-49 = weak); see `VaultService::upsert_item`.
        let weak = field == Field::Password && (1..50).contains(&item.password_strength_score);

        Some(
            h_flex()
                .gap_2()
                .items_start()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .child(
                            h_flex()
                                .gap(metrics::SPACE_SM)
                                .items_center()
                                .child(widgets::field_label(tr(spec.label), cx))
                                .when(weak, |el| {
                                    el.child(widgets::tag(tr("Weak"), p.warning, p.warning_bg))
                                }),
                        )
                        .child(
                            div()
                                .text_sm()
                                .overflow_hidden()
                                .when(spec.mono, |el| el.font_family(widgets::mono_font(cx)))
                                .when(is_url, |el| el.text_color(p.info))
                                .child(shown),
                        ),
                )
                .when(spec.concealed, |el| {
                    el.child(
                        widgets::row_icon_button(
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
                        widgets::row_icon_button(
                            SharedString::from(format!("open-{row_id}")),
                            "external_link",
                            tr("Open Website"),
                        )
                        .on_click(move |_, _, cx| cx.open_url(&url)),
                    )
                })
                .when(!spec.read_only || spec.mono, |el| {
                    let sensitive = spec.concealed;
                    el.child(
                        widgets::row_icon_button(
                            SharedString::from(format!("copy-{row_id}")),
                            "copy",
                            tr("Copy"),
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.copy(value.clone(), sensitive, window, cx)
                            },
                        )),
                    )
                })
                .into_any_element(),
        )
    }

    fn render_totp_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = *Palette::get(cx);
        let (code, remaining) = self.totp.clone().unwrap_or_else(|| ("--- ---".into(), 30));
        let display = if code.len() == 6 {
            format!("{}  {}", &code[..3], &code[3..])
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
        let fraction = (remaining.clamp(0, 30) as f32) / 30.0;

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
                            .child(
                                widgets::row_icon_button("copy-totp", "copy", tr("Copy 2FA Code"))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.copy(code.clone(), true, window, cx)
                                    })),
                            ),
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
        tone: gpui_kit::Hsla,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let favicon = self.state.read(cx).favicon(website_url);
        if favicon.is_none() && !website_url.trim().is_empty() {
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
            .child(match favicon {
                Some(image) => gpui_kit::img(image).size(px(30.)).into_any_element(),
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
                    .child(self.render_logo(item.category, &item.website_url, tone, cx))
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

        let rows: Vec<AnyElement> = fields::fields(item.category)
            .into_iter()
            .filter_map(|spec| self.render_field_row(spec, item, cx))
            .collect();

        let custom_rows: Vec<AnyElement> = item
            .custom_fields
            .iter()
            .map(|f| self.render_custom_row(f, cx))
            .collect();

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
            .when(!rows.is_empty(), |el| {
                el.child(
                    Self::card(tr(fields::section_title(item.category)), cx)
                        .children(interleave_dividers(rows, p.border)),
                )
            })
            .when(!custom_rows.is_empty(), |el| {
                el.child(
                    Self::card(tr("Custom Fields"), cx)
                        .children(interleave_dividers(custom_rows, p.border)),
                )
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
                                el.child(
                                    widgets::row_icon_button(
                                        "copy-notes",
                                        "copy",
                                        tr("Copy Notes"),
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            this.copy(notes_text.clone(), false, window, cx)
                                        },
                                    )),
                                )
                            }),
                    ),
                )
            })
            .child(self.render_attachments(item.trashed, cx))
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
        h_flex()
            .gap_2()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(widgets::field_label(f.label.clone(), cx))
                    .child(
                        div()
                            .text_sm()
                            .when(concealed, |el| el.font_family(widgets::mono_font(cx)))
                            .child(shown),
                    ),
            )
            .when(concealed, |el| {
                let id = id.clone();
                el.child(
                    widgets::row_icon_button(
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
            .child(
                widgets::row_icon_button(
                    SharedString::from(format!("copy-cf-{id}")),
                    "copy",
                    tr("Copy"),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.copy(value.clone(), concealed, window, cx)
                })),
            )
            .into_any_element()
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
                    .child(self.render_logo(editor.category, &edit_url, tone, cx))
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
                    let generate = spec.field == Field::Password;
                let scan = spec.field == Field::TotpSecret;
                    labeled(
                        tr(spec.label),
                        h_flex()
                            .gap_2()
                            .child(div().flex_1().min_w_0().child(
                                Input::new(input).when(spec.concealed, |el| el.mask_toggle()),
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
                    .into_any_element()
                })
                .collect();
        let ssh_generator = (editor.category == Category::SshKey).then(|| {
            widgets::input_action_button("generate-ssh", tr("Generate Ed25519 SSH Keypair"))
                .icon(widgets::button_icon("category_ssh"))
                .on_click(cx.listener(|this, _, window, cx| this.generate_ssh_key(window, cx)))
        });

        let custom_inputs: Vec<AnyElement> = editor
            .custom
            .iter()
            .enumerate()
            .map(|(i, f)| {
                h_flex()
                    .gap_2()
                    .child(div().w(px(160.)).child(Input::new(&f.label)))
                    .child(
                        div().flex_1().min_w_0().child(match &f.value {
                            CustomValue::Text(input) => Input::new(input)
                                .when(f.kind == FieldKind::Concealed, |el| el.mask_toggle())
                                .into_any_element(),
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
                    )
                    .into_any_element()
            })
            .collect();

        v_flex()
            .gap_4()
            .child(editor_header)
            .when_some(self.error.clone(), |el, err| {
                el.child(widgets::banner(Tone::Danger, err, cx))
            })
            .when(!field_inputs.is_empty(), |el| {
                el.child(
                    Self::card(tr(fields::section_title(editor.category)), cx)
                        .children(field_inputs)
                        .children(ssh_generator),
                )
            })
            .child(
                Self::card(tr("Custom Fields"), cx)
                    .when(custom_inputs.is_empty(), |el| {
                        el.child(
                            div()
                                .text_xs()
                                .italic()
                                .text_color(p.muted_foreground)
                                .child(tr("No custom fields yet.")),
                        )
                    })
                    .children(custom_inputs)
                    .child(
                        h_flex()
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
                            ),
                    ),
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
                .child(
                    div()
                        .w_full()
                        .max_w(metrics::INSPECTOR_MAX_W)
                        .p(metrics::SPACE_XL)
                        .child(body),
                ),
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
}
