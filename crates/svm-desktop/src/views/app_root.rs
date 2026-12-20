//! Window content: the unified title bar above whichever screen the vault
//! state calls for (onboarding, lock screen or the main workspace).
//!
//! Screens are built when entered and dropped when left, so locking discards
//! the workspace and every decrypted value its views held.

use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu};
use gpui_kit::component::{h_flex, TitleBar};
use gpui_kit::prelude::*;
use gpui_kit::{
    div, px, AnyView, App, Context, Entity, MouseButton, MouseDownEvent, SharedString,
    StyleRefinement, Task, Window,
};

use super::{
    about, dialogs,
    lock::LockScreen,
    onboarding::Onboarding,
    settings::{SettingsTab, SettingsView},
    vault_door, vault_form,
    workspace::Workspace,
};
use crate::{
    i18n::{language, tr, tr_args, Language},
    state::{AppState, ItemCommand, Screen},
    theme::{metrics, Palette},
    widgets, EditItem, LockVault, NewItem, OpenSettings, Quit, ShowShortcuts, ToggleSidebar,
};

pub struct AppRoot {
    state: Entity<AppState>,
    screen: Option<(Screen, AnyView)>,
    /// The lock screen on show, kept to play its opening after the unlock.
    lock: Option<Entity<LockScreen>>,
    /// Waits for the lock's last spin before the workspace is built.
    releasing: Option<Task<()>>,
    /// That spin is over.
    released: bool,
    /// The vault door opening over the workspace.
    opening: Option<Entity<LockScreen>>,
    /// The prompt currently on screen, if any.
    shown_prompt: Option<(String, dialogs::AccessDialog)>,
}

impl AppRoot {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_in(&state, window, |this, _, window, cx| {
            this.show_next_prompt(window, cx);
            cx.notify();
        })
        .detach();
        let this = Self {
            state,
            screen: None,
            lock: None,
            releasing: None,
            released: false,
            opening: None,
            shown_prompt: None,
        };
        // The last window may have closed while its door was opening.
        this.state.update(cx, |s, cx| s.hold_favicons(false, cx));
        // Prompts may have queued while no window was open.
        let entity = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            let _ = entity.update(cx, |this, cx| this.show_next_prompt(window, cx));
        });
        this
    }

    /// Asks the user about the oldest request of another program.
    fn show_next_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pending = self.state.read(cx).pending_prompts.first().cloned();
        let Some(request) = pending else {
            if let Some((_, dialog)) = self.shown_prompt.take() {
                dialog.dismiss(window, cx);
            }
            return;
        };
        if let Some((id, dialog)) = self.shown_prompt.take() {
            if id == request.request_id {
                self.shown_prompt = Some((id, dialog));
                return;
            }
            dialog.dismiss(window, cx);
        }
        window.activate_window();
        let state = self.state.clone();
        let id = request.request_id.clone();
        let dialog = dialogs::ask_access(window, cx, &request, move |approved, remember, cx| {
            state.update(cx, |s, cx| s.respond_prompt(&id, approved, remember, cx));
        });
        self.shown_prompt = Some((request.request_id.clone(), dialog));
    }

    fn open_settings(&self, tab: SettingsTab, window: &mut Window, cx: &mut App) {
        SettingsView::open(self.state.clone(), tab, window, cx);
    }

    fn render_menubar(
        &self,
        unlocked: bool,
        dark: bool,
        _cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let state = self.state.clone();
        let item = |state: &Entity<AppState>,
                    label: &str,
                    f: fn(&Entity<AppState>, &mut Window, &mut App)| {
            let state = state.clone();
            widgets::menu_item(tr(label)).on_click(move |_, window, cx| f(&state, window, cx))
        };
        let tab_item = |state: &Entity<AppState>, label: &str, tab: SettingsTab| {
            let state = state.clone();
            widgets::menu_item(tr(label))
                .on_click(move |_, w, cx| SettingsView::open(state.clone(), tab, w, cx))
        };

        let vault_menu = {
            let state = state.clone();
            widgets::menu_button("menu-vault", tr("Vault")).dropdown_menu(move |menu, _, _| {
                menu.min_w(metrics::MENU_MIN_W)
                    .item(
                        item(&state, "New Vault...", |r, w, cx| {
                            vault_form::open(r.clone(), None, w, cx)
                        })
                        .icon(widgets::button_icon("plus")),
                    )
                    .item(
                        tab_item(&state, "Manage Vaults...", SettingsTab::Vaults)
                            .icon(widgets::button_icon("vault_safe")),
                    )
                    .separator()
                    .item(
                        tab_item(&state, "Import Data...", SettingsTab::Data)
                            .icon(widgets::button_icon("folder_open")),
                    )
                    .item(
                        tab_item(&state, "Export / Backup...", SettingsTab::Data)
                            .icon(widgets::button_icon("external_link")),
                    )
                    .separator()
                    .item(
                        widgets::shortcut_menu_item(tr("Lock Vault"), LockVault)
                            .icon(widgets::button_icon("lock_neutral"))
                            .on_click({
                                let state = state.clone();
                                move |_, _, cx| state.update(cx, |s, cx| s.lock(cx))
                            }),
                    )
                    .item(
                        widgets::shortcut_menu_item(tr("Settings..."), OpenSettings)
                            .icon(widgets::button_icon("category_settings"))
                            .on_click({
                                let state = state.clone();
                                move |_, w, cx| {
                                    SettingsView::open(state.clone(), SettingsTab::General, w, cx)
                                }
                            }),
                    )
                    .separator()
                    .item(
                        widgets::danger_shortcut_menu_item(tr("Quit"), Quit)
                            .icon(widgets::button_icon("win_close"))
                            .on_click(|_, _, cx| cx.quit()),
                    )
            })
        };

        let item_menu = {
            let state = state.clone();
            widgets::menu_button("menu-item", tr("Item")).dropdown_menu(move |menu, window, cx| {
                let s = state.clone();
                let menu = menu
                    .min_w(metrics::MENU_MIN_W)
                    .item(
                        widgets::shortcut_menu_item(tr("New Item"), NewItem)
                            .icon(widgets::button_icon("plus"))
                            .on_click(move |_, _, cx| s.update(cx, |s, cx| s.request_new_item(cx))),
                    )
                    .separator();
                selected_item_entries(menu, &state, window, cx)
                    .separator()
                    .item(
                        tab_item(&state, "Browser Extension Setup...", SettingsTab::Browser)
                            .icon(widgets::button_icon("shield_check")),
                    )
                    .item(
                        tab_item(&state, "SSH Agent Configuration...", SettingsTab::Ssh)
                            .icon(widgets::button_icon("category_ssh")),
                    )
                    .item(
                        tab_item(
                            &state,
                            "Command Line & AI Access...",
                            SettingsTab::Developer,
                        )
                        .icon(widgets::button_icon("category_developer")),
                    )
            })
        };

        let view_menu = {
            let state = state.clone();
            widgets::menu_button("menu-view", tr("View")).dropdown_menu(move |menu, window, cx| {
                let collapsed = state.read(cx).sidebar_collapsed;
                let mut menu = menu.min_w(metrics::MENU_MIN_W);
                if unlocked {
                    menu = menu
                        .item(
                            widgets::shortcut_menu_item(
                                if collapsed {
                                    tr("Expand Sidebar")
                                } else {
                                    tr("Collapse Sidebar")
                                },
                                ToggleSidebar,
                            )
                            .icon(widgets::button_icon(if collapsed {
                                "sidebar_expand"
                            } else {
                                "sidebar_collapse"
                            }))
                            .on_click({
                                // Through AppState: a dispatched action starts at
                                // the focused element (the menu), never reaching
                                // the workspace's ToggleSidebar handler.
                                let state = state.clone();
                                move |_, _, cx| state.update(cx, |s, cx| s.toggle_sidebar(cx))
                            }),
                        )
                        .separator();
                }
                let menu = menu.submenu_with_icon(
                    Some(widgets::submenu_icon("theme_toggle")),
                    tr("Theme"),
                    window,
                    cx,
                    {
                        let state = state.clone();
                        move |sub, _, _| theme_items(sub, &state, dark)
                    },
                );
                let state = state.clone();
                menu.submenu_with_icon(
                    Some(widgets::submenu_icon("language")),
                    tr("Language"),
                    window,
                    cx,
                    move |sub, _, _| language_items(sub, &state),
                )
            })
        };

        let help_menu =
            widgets::menu_button("menu-help", tr("Help")).dropdown_menu(|menu, _, _| {
                // Two short entries: sized to its content, not MENU_MIN_W.
                menu.item(
                    widgets::shortcut_menu_item(tr("Keyboard Shortcuts"), ShowShortcuts)
                        .on_click(|_, w, cx| about::open_shortcuts(w, cx)),
                )
                .item(widgets::menu_item(tr("About")).on_click(|_, w, cx| about::open_about(w, cx)))
            });

        h_flex()
            .items_center()
            .gap_1()
            .when(unlocked, |el| el.child(vault_menu).child(item_menu))
            .child(view_menu)
            .child(help_menu)
    }

    fn screen_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyView {
        let wanted = self.state.read(cx).screen();
        if wanted != Screen::Main {
            // Locked again during the last spin.
            self.releasing = None;
            self.released = false;
        }
        if let Some((screen, view)) = &self.screen {
            if *screen == wanted {
                return view.clone();
            }
            let view = view.clone();
            if wanted == Screen::Main && self.spin_lock(cx) {
                return view;
            }
        }
        let state = self.state.clone();
        // Locking again drops a door still opening.
        self.opening = None;
        if let Some(lock) = self.lock.take() {
            if wanted == Screen::Main && !cx.reduce_motion() {
                self.open_door(lock, window, cx);
            }
        }
        let view: AnyView = match wanted {
            Screen::Onboarding => cx.new(|cx| Onboarding::new(state, window, cx)).into(),
            Screen::Locked => {
                let lock = cx.new(|cx| LockScreen::new(state, window, cx));
                // Not when the app starts locked.
                let was_open = matches!(self.screen, Some((Screen::Main, _)));
                if was_open && !cx.reduce_motion() {
                    lock.update(cx, |lock, cx| lock.close(cx));
                }
                self.lock = Some(lock.clone());
                lock.into()
            }
            Screen::Main => cx.new(|cx| Workspace::new(state, window, cx)).into(),
        };
        let title = match wanted {
            Screen::Onboarding => tr("Setup - Secure Vault Manager"),
            Screen::Locked => tr("Locked - Secure Vault Manager"),
            Screen::Main => tr("Secure Vault Manager"),
        };
        window.set_window_title(&title);
        self.screen = Some((wanted, view.clone()));
        view
    }

    /// Plays the lock's last spin, and says whether it is still playing. Building
    /// the workspace holds up a few frames: done after the spin, while nothing
    /// moves, that cannot be seen.
    fn spin_lock(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(lock) = self.lock.as_ref().filter(|_| !cx.reduce_motion()) else {
            return false;
        };
        if self.releasing.is_some() {
            return !self.released;
        }
        lock.update(cx, |lock, cx| lock.release(cx));
        self.releasing = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(vault_door::RELEASE).await;
            let _ = this.update(cx, |this, cx| {
                this.released = true;
                cx.notify();
            });
        }));
        true
    }

    /// Keeps the lock screen over the workspace until its door is open.
    fn open_door(&mut self, lock: Entity<LockScreen>, window: &mut Window, cx: &mut Context<Self>) {
        lock.update(cx, |lock, cx| lock.open(cx));
        let id = lock.entity_id();
        self.opening = Some(lock.clone());
        self.state.update(cx, |s, cx| s.hold_favicons(true, cx));
        // This frame also builds the workspace, which takes longer than the
        // others. The time counts from the next one, so no motion is skipped.
        cx.on_next_frame(window, move |_, _, cx| {
            lock.update(cx, |lock, _| lock.restart_opening());
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(vault_door::OPENING).await;
                let _ = this.update(cx, |this, cx| {
                    if this.opening.as_ref().is_some_and(|l| l.entity_id() == id) {
                        this.opening = None;
                        this.state.update(cx, |s, cx| s.hold_favicons(false, cx));
                        cx.notify();
                    }
                });
            })
            .detach();
        });
    }

    fn render_title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *Palette::get(cx);
        let dark = p.dark;
        let screen = self.state.read(cx).screen();
        let unlocked = screen == Screen::Main;
        let title: SharedString = match screen {
            Screen::Onboarding => tr("Setup - Secure Vault Manager"),
            Screen::Locked => tr("Locked - Secure Vault Manager"),
            Screen::Main => tr("Secure Vault Manager"),
        };
        // Unlocked, the centre names the open vault (the context the user
        // acts in); the product name follows in muted text.
        let vault_name: Option<SharedString> = unlocked
            .then(|| {
                let s = self.state.read(cx);
                s.vaults
                    .iter()
                    .find(|v| v.id == s.active_vault)
                    .map(|v| SharedString::from(v.name.clone()))
            })
            .flatten()
            .filter(|name| !name.trim().is_empty());

        TitleBar::new().child(
            h_flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .pr_2()
                .child(
                    h_flex()
                        .flex_none()
                        .items_center()
                        .gap_2()
                        .child(widgets::app_logo(px(18.), cx))
                        .child(
                            div()
                                .id("titlebar-menus")
                                // See `stop_titlebar_click` / `stop_titlebar_mouse_down`.
                                .on_mouse_down(MouseButton::Left, stop_titlebar_mouse_down)
                                .on_click(stop_titlebar_click)
                                .child(self.render_menubar(unlocked, dark, cx)),
                        ),
                )
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .px_2()
                        .justify_center()
                        .gap_1p5()
                        .text_xs()
                        .when_some(vault_name, |el, name| {
                            el.child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .text_color(p.foreground)
                                    .child(name),
                            )
                            .child(div().flex_none().text_color(p.muted_foreground).child("—"))
                        })
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_color(p.muted_foreground)
                                .child(title),
                        ),
                )
                .child(
                    h_flex()
                        .id("titlebar-actions")
                        .on_mouse_down(MouseButton::Left, stop_titlebar_mouse_down)
                        .on_click(stop_titlebar_click)
                        .flex_none()
                        .justify_end()
                        .items_center()
                        .gap_1()
                        .child({
                            let state = self.state.clone();
                            widgets::icon_button("titlebar-language", "language", tr("Language"))
                                .dropdown_menu_with_anchor(
                                    gpui_kit::Anchor::TopRight,
                                    move |menu, _, _| language_items(menu, &state),
                                )
                        })
                        .child(
                            widgets::icon_button(
                                "titlebar-theme",
                                "theme_toggle",
                                if dark {
                                    tr("Switch to Light theme (Ctrl+T)")
                                } else {
                                    tr("Switch to Dark theme (Ctrl+T)")
                                },
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.state.update(cx, |s, cx| s.set_dark_theme(!dark, cx));
                                },
                            )),
                        )
                        .when(unlocked, |el| {
                            el.child(
                                widgets::icon_button(
                                    "titlebar-settings",
                                    "category_settings",
                                    tr("Settings (Ctrl+,)"),
                                )
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.open_settings(SettingsTab::General, window, cx)
                                    },
                                )),
                            )
                        }),
                ),
        )
    }
}

/// Keeps clicks on title-bar controls (menus, language, theme, settings)
/// from reaching the title bar itself. GPUI Kit's `TitleBar` zooms the window
/// on a double click (Linux) and its buttons do not stop click propagation,
/// so double-clicking e.g. the theme toggle also maximised/restored the window.
/// Double-clicking the bar's empty space still zooms.
fn stop_titlebar_click(_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App) {
    cx.stop_propagation();
}

fn stop_titlebar_mouse_down(_: &MouseDownEvent, _: &mut Window, cx: &mut App) {
    cx.stop_propagation();
}

/// Actions on the item selected in the list (BR-VAULT-01: Move to Vault is
/// offered here as well as in the list's context menu). Disabled when no
/// live item is selected.
fn selected_item_entries(
    menu: PopupMenu,
    state: &Entity<AppState>,
    window: &mut Window,
    cx: &mut gpui_kit::Context<PopupMenu>,
) -> PopupMenu {
    let s = state.read(cx);
    let selected = s
        .selected_item
        .as_ref()
        .and_then(|id| s.items.iter().find(|it| &it.id == id))
        .filter(|it| !it.trashed)
        .map(|it| (it.vault_id.clone(), it.favorite));
    let vaults: Vec<(String, String, String)> = s
        .vaults
        .iter()
        .map(|v| (v.id.clone(), v.name.clone(), v.icon_name.clone()))
        .collect();
    let none = selected.is_none();
    let (current_vault, favorite) = selected.unwrap_or_default();
    let command = |command: ItemCommand| {
        let state = state.clone();
        move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
            state.update(cx, |s, cx| s.item_command(command.clone(), cx))
        }
    };

    menu.item(
        widgets::shortcut_menu_item(tr("Edit Item"), EditItem)
            .icon(widgets::button_icon("edit"))
            .disabled(none)
            .on_click(command(ItemCommand::Edit)),
    )
    .item(
        widgets::menu_item(if favorite {
            tr("Remove from Favorites")
        } else {
            tr("Add to Favorites")
        })
        .icon(widgets::button_icon(if favorite {
            "star_filled"
        } else {
            "star"
        }))
        .disabled(none)
        .on_click(command(ItemCommand::ToggleFavorite)),
    )
    .submenu_with_icon(
        Some(widgets::submenu_icon("vault_safe")),
        tr("Move to Vault"),
        window,
        cx,
        {
            let state = state.clone();
            move |sub, _, _| {
                if none {
                    return sub.item(widgets::menu_item(tr("No item selected")).disabled(true));
                }
                let mut sub = sub;
                let mut movable = 0;
                for (vault_id, name, icon) in &vaults {
                    let icon = if icon.is_empty() {
                        "vault_personal"
                    } else {
                        icon.as_str()
                    };
                    if *vault_id == current_vault {
                        sub = sub.item(
                            widgets::menu_item(tr_args("%1 (Current)", &[name]))
                                .icon(widgets::button_icon(icon))
                                .disabled(true),
                        );
                    } else {
                        movable += 1;
                        let (state, vault_id) = (state.clone(), vault_id.clone());
                        sub = sub.item(
                            widgets::menu_item(name.clone())
                                .icon(widgets::button_icon(icon))
                                .on_click(move |_, _, cx| {
                                    state.update(cx, |s, cx| {
                                        s.item_command(ItemCommand::MoveTo(vault_id.clone()), cx)
                                    })
                                }),
                        );
                    }
                }
                if movable == 0 {
                    sub = sub
                        .separator()
                        .item(widgets::menu_item(tr("No other vaults available")).disabled(true));
                }
                sub
            }
        },
    )
    .item(
        // Red only when it can run; a disabled entry reads as plain grey.
        if none {
            widgets::menu_item(tr("Move to Trash"))
        } else {
            widgets::danger_menu_item(tr("Move to Trash"))
        }
        .icon(widgets::button_icon("trash"))
        .disabled(none)
        .on_click(command(ItemCommand::Trash)),
    )
}

/// Light and Dark, marking the active theme.
fn theme_items(menu: PopupMenu, state: &Entity<AppState>, dark: bool) -> PopupMenu {
    [(tr("Light"), false), (tr("Dark"), true)]
        .into_iter()
        .fold(menu, |menu, (label, is_dark)| {
            let state = state.clone();
            menu.item(widgets::menu_item(label).checked(is_dark == dark).on_click(
                move |_, _, cx| {
                    if is_dark != dark {
                        state.update(cx, |s, cx| s.set_dark_theme(is_dark, cx));
                    }
                },
            ))
        })
}

/// One checkable entry per supported language, marking the active one.
/// Shared by the title-bar language button and the View menu.
fn language_items(menu: PopupMenu, state: &Entity<AppState>) -> PopupMenu {
    let current = language();
    Language::ALL.into_iter().fold(menu, |menu, lang| {
        let state = state.clone();
        menu.item(
            widgets::menu_item(lang.display_name())
                .checked(lang == current)
                .on_click(move |_, _, cx| {
                    if lang != language() {
                        state.update(cx, |s, cx| s.set_language(lang, cx));
                    }
                }),
        )
    })
}

impl Render for AppRoot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let screen = self.screen_view(window, cx);
        let p = *Palette::get(cx);
        div()
            .id("svm-root")
            .size_full()
            .flex()
            .flex_col()
            .bg(p.background)
            .text_color(p.foreground)
            // Pointer input counts as activity for the auto-lock countdown;
            // keystrokes are observed app-wide (see `main::register_actions`).
            .on_mouse_move(cx.listener(|this, _, _, cx| {
                this.state.update(cx, |s, _| s.note_activity());
            }))
            .capture_any_mouse_down(cx.listener(|this, _, _, cx| {
                this.state.update(cx, |s, _| s.note_activity());
            }))
            .on_action(|_: &crate::ShowShortcuts, window, cx| {
                super::about::open_shortcuts(window, cx)
            })
            .on_action(cx.listener(|this, _: &crate::OpenSettings, window, cx| {
                if this.state.read(cx).screen() == Screen::Main {
                    this.open_settings(SettingsTab::General, window, cx);
                }
            }))
            .child(self.render_title_bar(cx))
            .child(div().relative().flex_1().min_h_0().map(|el| {
                match self.opening.clone() {
                    // Every frame moves only the door: what is behind it is
                    // drawn again only when it changes.
                    Some(door) => el
                        .child(screen.cached(StyleRefinement::default().size_full()))
                        // Takes the clicks meant for what it still covers.
                        .child(div().absolute().inset_0().occlude().child(door)),
                    None => el.child(screen),
                }
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui_kit::test]
    fn unlocking_opens_the_door_over_the_workspace_and_locking_drops_it(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use gpui_kit::base::Root;

        let dir = std::env::temp_dir().join("svm-desktop-vault-door");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let core = crate::core::Core::open_at(&dir);
        core.create_initial_vault("Personal", "correct horse battery", "recovery-key")
            .expect("vault");
        core.lock_vault().expect("lock");
        let state = cx.update(|cx| {
            gpui_kit::init(cx);
            crate::theme::init(false, cx);
            cx.set_reduce_motion(false);
            AppState::for_test(core.clone(), cx)
        });
        let mut view = None;
        let window = cx.open_window(gpui_kit::size(px(1200.), px(800.)), |window, cx| {
            let root = cx.new(|cx| AppRoot::new(state.clone(), window, cx));
            view = Some(root.clone());
            Root::new(root, window, cx)
        });
        let root = view.expect("root");
        let unlock = |cx: &mut gpui_kit::TestAppContext| {
            core.unlock(
                &state.read_with(cx, |s, _| s.primary_vault_id()),
                "correct horse battery",
            )
            .expect("unlock");
            state.update(cx, |s, cx| s.mark_unlocked(cx));
        };
        let shown = |cx: &mut gpui_kit::TestAppContext| {
            cx.run_until_parked();
            cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
                .expect("draw");
            root.read_with(cx, |r, _| {
                (r.screen.as_ref().map(|(s, _)| *s), r.opening.is_some())
            })
        };
        // The workspace is built only once the lock has stopped turning.
        let opens = |cx: &mut gpui_kit::TestAppContext| {
            assert_eq!(shown(cx), (Some(Screen::Locked), false));
            cx.executor().advance_clock(vault_door::RELEASE);
            assert_eq!(shown(cx), (Some(Screen::Main), true));
        };
        let next_frame = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window.into(), |_, window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            })
            .expect("frame");
        };
        let workspace_renders = |cx: &mut gpui_kit::TestAppContext| {
            root.read_with(cx, |r, cx| {
                let (_, view) = r.screen.clone().expect("screen");
                view.downcast::<Workspace>()
                    .expect("workspace")
                    .read(cx)
                    .renders
            })
        };
        assert_eq!(shown(cx), (Some(Screen::Locked), false));

        // The lock keeps turning while the core is busy with the password.
        let busy = {
            let core = core.clone();
            std::thread::spawn(move || core.hold_for(std::time::Duration::from_secs(2)))
        };
        std::thread::sleep(std::time::Duration::from_millis(100));
        let drawing = std::time::Instant::now();
        for _ in 0..3 {
            next_frame(cx);
        }
        assert!(drawing.elapsed() < std::time::Duration::from_secs(1));
        busy.join().expect("core");

        unlock(cx);
        opens(cx);
        // Locked again before the door was open: nothing of the vault stays.
        state.update(cx, |s, cx| s.lock(cx));
        assert_eq!(shown(cx), (Some(Screen::Locked), false));

        // Locked again while the vault was being read: it is not shown.
        unlock(cx);
        state.update(cx, |s, cx| s.lock(cx));
        assert_eq!(shown(cx), (Some(Screen::Locked), false));

        // Locked again during the last spin: the door stays shut.
        unlock(cx);
        assert_eq!(shown(cx), (Some(Screen::Locked), false));
        state.update(cx, |s, cx| s.lock(cx));
        cx.executor().advance_clock(vault_door::RELEASE);
        assert_eq!(shown(cx), (Some(Screen::Locked), false));

        unlock(cx);
        opens(cx);
        state.update(cx, |s, cx| s.lock(cx));
        assert_eq!(shown(cx), (Some(Screen::Locked), false));
        // The password can be typed while the door is still closing.
        cx.update_window(window.into(), |_, window, cx| {
            use gpui_kit::test::TestWindowExt as _;
            window.render_frame(cx);
            window.press("x", cx);
        })
        .expect("type");
        let typed = root.read_with(cx, |r, cx| {
            r.lock.as_ref().expect("lock screen").read(cx).typed(cx)
        });
        assert_eq!(typed, "x");

        unlock(cx);
        opens(cx);
        // The moving door does not draw the workspace again; a change does.
        next_frame(cx);
        let before = workspace_renders(cx);
        for _ in 0..3 {
            next_frame(cx);
        }
        assert_eq!(workspace_renders(cx), before);
        state.update(cx, |s, cx| s.reload_items(cx));
        cx.run_until_parked();
        next_frame(cx);
        assert!(workspace_renders(cx) > before);
        cx.executor().advance_clock(vault_door::OPENING);
        assert_eq!(shown(cx), (Some(Screen::Main), false));

        state.update(cx, |s, cx| s.lock(cx));
        assert_eq!(shown(cx), (Some(Screen::Locked), false));
        cx.update(|cx| cx.set_reduce_motion(true));
        unlock(cx);
        assert_eq!(shown(cx), (Some(Screen::Main), false));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
