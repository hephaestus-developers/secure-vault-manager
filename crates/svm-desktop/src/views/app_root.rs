//! Window content: the unified title bar above whichever screen the vault
//! state calls for (onboarding, lock screen or the main workspace).
//!
//! Screens are built when entered and dropped when left, so locking discards
//! the workspace and every decrypted value its views held.

use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu};
use gpui_kit::component::{h_flex, TitleBar};
use gpui_kit::prelude::*;
use gpui_kit::{
    div, px, AnyView, App, Context, Entity, MouseButton, MouseDownEvent, SharedString, Window,
};

use super::{
    about, dialogs,
    lock::LockScreen,
    onboarding::Onboarding,
    settings::{SettingsTab, SettingsView},
    vault_form,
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
    /// The SSH prompt currently on screen, if any.
    shown_prompt: Option<String>,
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
            shown_prompt: None,
        };
        // Prompts may have queued while no window was open.
        let entity = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            let _ = entity.update(cx, |this, cx| this.show_next_prompt(window, cx));
        });
        this
    }

    /// Asks the user about the oldest pending SSH signing request.
    fn show_next_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pending = self.state.read(cx).pending_prompts.first().cloned();
        let Some(request) = pending else {
            self.shown_prompt = None;
            return;
        };
        if self.shown_prompt.as_deref() == Some(request.request_id.as_str()) {
            return;
        }
        self.shown_prompt = Some(request.request_id.clone());
        window.activate_window();
        let state = self.state.clone();
        let id = request.request_id.clone();
        dialogs::ask(window, cx, dialogs::Question { title: tr("SSH Signing Request"), message: tr_args(
                "An SSH client is requesting a cryptographic signature using your vault key:\n\nKey: %1\nFingerprint: %2\n\nAllow this request?",
                &[&request.key, &request.fingerprint],
            ), ok: tr("Approve"), cancel: tr("Deny"), danger: false }, move |approved, _, cx| {
                state.update(cx, |s, cx| s.respond_prompt(&id, approved, cx));
            });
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
        if let Some((screen, view)) = &self.screen {
            if *screen == wanted {
                return view.clone();
            }
        }
        let state = self.state.clone();
        let view: AnyView = match wanted {
            Screen::Onboarding => cx.new(|cx| Onboarding::new(state, window, cx)).into(),
            Screen::Locked => cx.new(|cx| LockScreen::new(state, window, cx)).into(),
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
            .child(div().flex_1().min_h_0().child(screen))
    }
}
