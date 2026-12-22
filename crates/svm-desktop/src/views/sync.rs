//! Syncing with a phone (see `phone_sync.rs`), and with a file that other devices use too: choosing it, looking over what
//! changes, and settling items edited on both sides.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gpui_kit::component::{h_flex, v_flex, Disableable as _, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{div, px, AnyElement, App, Context, Entity, SharedString, Window};

use super::dialogs::FormSpec;
use super::settings::documents_dir;
use crate::{
    core::{Core, SyncChange, SyncChangeKind, SyncCounts, SyncPreview},
    i18n::{tr, tr_args},
    state::AppState,
    theme::{metrics, Palette},
    widgets::{self, ChoiceOption, Tone},
};

/// The sync section of the settings page about data.
pub fn render_section(state: &Entity<AppState>, cx: &App) -> AnyElement {
    let core = &state.read(cx).core;
    let phone = state.clone();
    let card = widgets::section_card(tr("Sync Between Devices"), cx).child(widgets::setting_row(
        tr("Sync with a Phone"),
        tr("Your phone scans a QR code and syncs directly over the local network. Nothing goes through the Internet."),
        widgets::primary_button("sync-phone", tr("Show QR Code..."))
            .w(metrics::SETTING_CONTROL_W)
            .on_click(move |_, window, cx| super::phone_sync::open(phone.clone(), window, cx)),
        cx,
    ));
    let (create, open) = (core.clone(), core.clone());
    let Some((path, synced_at)) = core.sync_file() else {
        return card
            .child(widgets::setting_row(
                tr("Create a Sync File"),
                tr("Write an encrypted file that your other devices can sync with. Keep it in a folder they share, or carry it over yourself. Attachments and history are not included."),
                widgets::input_action_button("sync-create", tr("Create Sync File..."))
                    .w(metrics::SETTING_CONTROL_W)
                    .on_click(move |_, window, cx| create_file(create.clone(), window, cx)),
                cx,
            ))
            .child(widgets::setting_row(
                tr("Use an Existing Sync File"),
                tr("Merge a sync file or a backup of another device into this vault. You see every change before it is made."),
                widgets::input_action_button("sync-open", tr("Select File & Sync..."))
                    .w(metrics::SETTING_CONTROL_W)
                    .on_click(move |_, window, cx| open_file(open.clone(), window, cx)),
                cx,
            ))
            .into_any_element();
    };
    let (now, forget, now_path) = (core.clone(), core.clone(), path.clone());
    card.child(widgets::setting_row(
        tr_args(
            "Last synced: %1",
            &[&widgets::format_timestamp(synced_at)],
        ),
        path,
        widgets::primary_button("sync-now", tr("Sync Now"))
            .w(metrics::SETTING_CONTROL_W)
            .on_click(move |_, window, cx| {
                sync_remembered(now.clone(), now_path.clone(), window, cx)
            }),
        cx,
    ))
    .child(widgets::setting_row(
        tr("Sync with Another File"),
        tr("Merge a sync file or a backup of another device into this vault. You see every change before it is made."),
        widgets::input_action_button("sync-open", tr("Select File & Sync..."))
            .w(metrics::SETTING_CONTROL_W)
            .on_click(move |_, window, cx| open_file(open.clone(), window, cx)),
        cx,
    ))
    .child(widgets::setting_row(
        tr("Stop Using This File"),
        tr("This vault forgets the file and its password. The file itself stays where it is."),
        widgets::input_action_button("sync-forget", tr("Forget File"))
            .w(metrics::SETTING_CONTROL_W)
            .on_click(move |_, window, cx| {
                if let Err(err) = forget.sync_forget() {
                    window.push_notification(SharedString::from(err), cx);
                }
                window.refresh();
            }),
        cx,
    ))
    .into_any_element()
}

fn create_file(core: Core, window: &mut Window, cx: &mut App) {
    let target = cx.prompt_for_new_path(&documents_dir(), Some("svm_sync.svm"));
    window
        .spawn(cx, async move |cx| {
            let Ok(Ok(Some(path))) = target.await else {
                return;
            };
            let _ = cx.update(move |window, cx| ask_password(core, path, None, window, cx));
        })
        .detach();
}

fn open_file(core: Core, window: &mut Window, cx: &mut App) {
    let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some(tr("Select Sync File")),
    });
    window
        .spawn(cx, async move |cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = cx.update(move |window, cx| ask_password(core, path, None, window, cx));
        })
        .detach();
}

/// Syncs without asking for the password, unless it no longer opens the file.
fn sync_remembered(core: Core, path: String, window: &mut Window, cx: &mut App) {
    window
        .spawn(cx, async move |cx| {
            let job = (core.clone(), path.clone());
            let preview = cx
                .background_spawn(async move { job.0.sync_preview(&job.1, "") })
                .await;
            let _ = cx.update(move |window, cx| match preview {
                Ok(preview) => review(core, preview, window, cx),
                Err(err) => ask_password(core, path.into(), Some(err), window, cx),
            });
        })
        .detach();
}

/// Whether the file at `path` opens with this vault's own key instead of a password.
fn is_sealed(path: &Path) -> bool {
    use std::io::Read as _;
    let mut magic = [0u8; 4];
    let read = std::fs::File::open(path).and_then(|mut file| file.read_exact(&mut magic));
    read.is_ok() && svm_core::is_sealed_backup(&magic)
}

fn ask_password(
    core: Core,
    path: PathBuf,
    problem: Option<String>,
    window: &mut Window,
    cx: &mut App,
) {
    let is_new = !path.exists();
    let sealed = is_sealed(&path);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let path = path.to_string_lossy().to_string();
    let mut description = if is_new {
        tr("Choose a password for the sync file. Your other devices need it once; it is then kept inside each vault.")
    } else if sealed {
        tr("This backup was sealed for this vault's post-quantum key. It opens with the vault's own key, no password needed.")
    } else {
        tr_args("Enter the password of %1:", &[&name])
    };
    if let Some(problem) = problem {
        description = format!("{problem}\n{description}").into();
    }
    let mut form =
        FormSpec::new(tr("Sync Between Devices"), tr("Continue")).description(description);
    if !sealed {
        form = form.password(tr("Password"));
    }
    if is_new {
        form = form.password(tr("Confirm Password"));
    }
    // The form's job hands back text, so the preview travels beside it.
    let found = std::sync::Arc::new(std::sync::Mutex::new(None));
    let (store, job_core) = (found.clone(), core.clone());
    form.validate(move |values| {
        if values.first().is_some_and(String::is_empty) {
            Err(tr("Please enter a password."))
        } else if is_new && values[0] != values[1] {
            Err(tr("Passwords do not match."))
        } else {
            Ok(())
        }
    })
    .job(move |values| {
        let password = values.first().map_or("", String::as_str);
        let preview = job_core.sync_preview(&path, password)?;
        *store.lock().unwrap_or_else(|e| e.into_inner()) = Some(preview);
        Ok(String::new())
    })
    .on_done(move |_, window, cx| {
        let preview = found.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(preview) = preview {
            review(core.clone(), preview, window, cx);
        }
    })
    .open(window, cx);
}

/// Shows what changes here, or syncs at once when nothing does.
fn review(core: Core, preview: SyncPreview, window: &mut Window, cx: &mut App) {
    if preview.changes.is_empty() {
        window
            .spawn(cx, async move |cx| {
                let result = cx
                    .background_spawn(async move { core.sync_apply(&[]) })
                    .await;
                let _ = cx.update(|window, cx| {
                    let message = match result {
                        Ok(counts) => finished(counts),
                        Err(err) => err.into(),
                    };
                    window.push_notification(message, cx);
                    window.refresh();
                });
            })
            .detach();
        return;
    }
    let view = cx.new(|_| SyncReview {
        core,
        preview,
        choices: HashMap::new(),
        busy: false,
        error: None,
    });
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .title(tr("Review Sync"))
            .w(px(560.))
            .child(view.clone())
    });
}

fn finished(counts: SyncCounts) -> SharedString {
    if counts.received == 0 && counts.sent == 0 {
        return tr("Everything is already in sync.");
    }
    tr_args(
        "Sync complete: %1 items changed here, %2 sent to the file.",
        &[&counts.received.to_string(), &counts.sent.to_string()],
    )
}

/// What the interface calls a field; several details share one name.
fn field_name(json_name: &str) -> SharedString {
    tr(match json_name {
        "title" => "Title",
        "username" => "Username",
        "password" => "Password",
        "websiteUrl" | "websiteAutofill" | "additionalWebsites" => "Website",
        "notes" => "Notes",
        "totpSecret" => "One-Time Password",
        "passkeys" => "Passkey",
        "customFields" => "Custom Fields",
        "customIcon" => "Logo",
        _ => "Other details",
    })
}

struct SyncReview {
    core: Core,
    preview: SyncPreview,
    /// Answers for items in conflict; both versions are kept without one.
    choices: HashMap<String, &'static str>,
    busy: bool,
    error: Option<SharedString>,
}

impl SyncReview {
    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let core = self.core.clone();
        let choices: Vec<_> = self
            .choices
            .iter()
            .map(|(id, c)| (id.clone(), *c))
            .collect();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_spawn(async move { core.sync_apply(&choices) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(counts) => {
                        window.close_dialog(cx);
                        window.push_notification(finished(counts), cx);
                        window.refresh();
                    }
                    Err(err) => {
                        this.error = Some(err.into());
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn render_conflict(
        &self,
        ix: usize,
        change: &SyncChange,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = *Palette::get(cx);
        let current = self.choices.get(&change.id).copied().unwrap_or("both");
        let options = [
            ("both", "Keep both"),
            ("mine", "Keep this device's"),
            ("theirs", "Keep the other device's"),
        ];
        let view = cx.entity();
        let options = options
            .into_iter()
            .map(|(value, label)| {
                let (view, id) = (view.clone(), change.id.clone());
                ChoiceOption::new(tr(label), value == current, move |_, cx| {
                    view.update(cx, |this, cx| {
                        this.choices.insert(id.clone(), value);
                        cx.notify();
                    })
                })
            })
            .collect();
        let mut names: Vec<SharedString> = Vec::new();
        for field in &change.fields {
            let name = field_name(field);
            if !names.contains(&name) {
                names.push(name);
            }
        }
        let times = tr_args(
            "Edited here %1, there %2",
            &[
                &widgets::format_timestamp(change.mine_at),
                &widgets::format_timestamp(change.theirs_at),
            ],
        );
        h_flex()
            .gap_3()
            .items_center()
            .p_2()
            .rounded(px(6.))
            .border_1()
            .border_color(p.border)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_sm().truncate().child(title_of(change)))
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.muted_foreground)
                            .child(names.join(", ")),
                    )
                    .child(div().text_xs().text_color(p.muted_foreground).child(times)),
            )
            .child(widgets::choice_w(("sync-choice", ix), px(210.), options))
            .into_any_element()
    }

    fn render_group(&self, kind: SyncChangeKind, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = *Palette::get(cx);
        let changes: Vec<_> = self
            .preview
            .changes
            .iter()
            .enumerate()
            .filter(|(_, c)| c.kind == kind)
            .collect();
        if changes.is_empty() {
            return None;
        }
        let title = match kind {
            SyncChangeKind::Added => "New here (%1)",
            SyncChangeKind::Updated => "Updated here (%1)",
            SyncChangeKind::Deleted => "Deleted here (%1)",
            SyncChangeKind::Conflict => "Edited on both devices (%1)",
        };
        let mut group = v_flex().gap_1().child(widgets::field_label(
            tr_args(title, &[&changes.len().to_string()]),
            cx,
        ));
        for (ix, change) in changes {
            group = group.child(if kind == SyncChangeKind::Conflict {
                self.render_conflict(ix, change, cx)
            } else {
                div()
                    .text_sm()
                    .truncate()
                    .when(kind == SyncChangeKind::Deleted, |el| {
                        el.text_color(p.danger)
                    })
                    .child(title_of(change))
                    .into_any_element()
            });
        }
        Some(group.into_any_element())
    }
}

fn title_of(change: &SyncChange) -> SharedString {
    if change.title.trim().is_empty() {
        tr("Untitled")
    } else {
        change.title.clone().into()
    }
}

impl Render for SyncReview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_conflicts = self
            .preview
            .changes
            .iter()
            .any(|c| c.kind == SyncChangeKind::Conflict);
        let has_deletions = self
            .preview
            .changes
            .iter()
            .any(|c| c.kind == SyncChangeKind::Deleted);
        let mut list = v_flex().gap_3();
        for kind in [
            SyncChangeKind::Conflict,
            SyncChangeKind::Deleted,
            SyncChangeKind::Updated,
            SyncChangeKind::Added,
        ] {
            list = list.children(self.render_group(kind, cx));
        }
        let p = *Palette::get(cx);
        let note = if self.preview.is_sealed {
            tr("This is a one-time backup: changes made here are not written back to it.")
        } else {
            tr_args(
                "%1 items will be sent to the file.",
                &[&self.preview.outgoing.to_string()],
            )
        };
        v_flex()
            .gap_3()
            .child(
                div()
                    .id("sync-changes")
                    .max_h(px(360.))
                    .overflow_y_scroll()
                    .child(list),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(p.muted_foreground)
                    .child(note),
            )
            .when(has_conflicts, |el| {
                el.child(widgets::banner(
                    Tone::Info,
                    tr("Keeping both leaves the later edit in place and adds the other one as a copy. When you keep only one, the other goes to the item's history."),
                    cx,
                ))
            })
            .when(has_deletions, |el| {
                el.child(widgets::banner(
                    Tone::Warning,
                    tr("Deleted items also lose their attachments on this device."),
                    cx,
                ))
            })
            .when_some(self.error.clone(), |el, err| {
                el.child(widgets::banner(Tone::Danger, err, cx))
            })
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .pt_1()
                    .child(
                        widgets::secondary_button("sync-cancel", tr("Cancel"))
                            .disabled(self.busy)
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        widgets::primary_button("sync-apply", tr("Sync"))
                            .loading(self.busy)
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, window, cx| this.apply(window, cx))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use svm_domain::VaultItem;

    #[gpui_kit::test]
    fn a_conflict_is_shown_and_settled(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::base::Root;
        use gpui_kit::test::TestWindowExt as _;

        let root = std::env::temp_dir().join(format!("svm-sync-ui-{}", std::process::id()));
        let file = root.join("shared.svm").to_string_lossy().to_string();
        let device = |name: &str| {
            let dir = root.join(name);
            std::fs::create_dir_all(&dir).expect("temp dir");
            let core = Core::open_at(&dir);
            core.create_initial_vault("Personal", "correct horse battery", "recovery-key")
                .expect("vault");
            core
        };
        let (here, there) = (device("here"), device("there"));
        let sync = |core: &Core| {
            core.sync_preview(&file, "shared").expect("preview");
            core.sync_apply(&[]).expect("sync")
        };
        let edit = |core: &Core, id: &str, password: &str| {
            let mut item = core.get_item(id).expect("item");
            item.password = password.into();
            core.upsert_item(&item).expect("edit");
        };
        let item = VaultItem {
            title: "Mail".into(),
            password: "old".into(),
            vault_id: "personal".into(),
            ..Default::default()
        };
        let id = here.upsert_item(&item).expect("add");
        sync(&here);
        sync(&there);
        edit(&here, &id, "mine");
        edit(&there, &id, "theirs");
        sync(&there);

        let state = cx.update(|cx| {
            gpui_kit::init(cx);
            crate::theme::init(false, cx);
            crate::state::AppState::for_test(here.clone(), cx)
        });
        let window = cx.open_window(gpui_kit::size(px(1000.), px(900.)), |window, cx| {
            let view = cx.new(|_| gpui_kit::Empty);
            Root::new(view, window, cx)
        });
        let preview = here.sync_preview(&file, "").expect("remembered password");
        assert_eq!(preview.changes.len(), 1);
        assert_eq!(preview.changes[0].kind, SyncChangeKind::Conflict);
        assert_eq!(preview.changes[0].fields, ["password"]);
        let view = cx
            .update_window(window.into(), |_, window, cx| {
                crate::views::settings::SettingsView::open(
                    state,
                    crate::views::settings::SettingsTab::Data,
                    window,
                    cx,
                );
                window.render_frame(cx);
                review(here.clone(), preview.clone(), window, cx);
                window.render_frame(cx);
                assert!(window.has_active_dialog(cx));
                let view = cx.new(|_| SyncReview {
                    core: here.clone(),
                    preview,
                    choices: HashMap::from([(id.clone(), "theirs")]),
                    busy: false,
                    error: None,
                });
                view.update(cx, |view, cx| view.apply(window, cx));
                view
            })
            .expect("window");
        cx.executor().allow_parking();
        cx.run_until_parked();
        view.read_with(cx, |view, _| {
            assert!(!view.busy);
            assert_eq!(view.error, None);
        });
        assert_eq!(here.get_item(&id).expect("item").password, "theirs");
        assert_eq!(here.list_items("personal").expect("items").len(), 1);
        // Nothing is left to do, and the choice reaches the other device.
        assert_eq!(sync(&there).received, 0);
        assert_eq!(there.get_item(&id).expect("item").password, "theirs");
        let _ = std::fs::remove_dir_all(&root);
    }
}
