//! Window content: the unified title bar above whichever screen the vault
//! state calls for (onboarding, lock screen or the main workspace).
//!
//! Screens are built when entered and dropped when left, so locking discards
//! the workspace and every decrypted value its views held.

use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::{h_flex, TitleBar};
use gpui_kit::prelude::*;
use gpui_kit::{div, px, AnyView, App, Context, Entity, SharedString, Window};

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
    state::{AppState, Screen},
    theme::Palette,
    widgets, LockVault, NewItem, OpenSettings, Quit, ShowShortcuts, ToggleSidebar, ToggleTheme,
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
        let next_language = match language() {
            Language::English => Language::Vietnamese,
            Language::Vietnamese => Language::English,
        };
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
            widgets::menu_button("menu-vault", tr("Vault"))
                .dropdown_menu(move |menu, _, _| {
                    menu.min_w(px(230.))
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
                            item(&state, "Lock Vault", |s, _, cx| {
                                s.update(cx, |s, cx| s.lock(cx))
                            })
                            .icon(widgets::button_icon("lock_neutral"))
                            .action(Box::new(LockVault)),
                        )
                        .item(
                            tab_item(&state, "Settings...", SettingsTab::General)
                                .icon(widgets::button_icon("category_settings"))
                                .action(Box::new(OpenSettings)),
                        )
                        .separator()
                        .item(
                            widgets::danger_menu_item(tr("Quit"))
                                .icon(widgets::button_icon("win_close"))
                                .action(Box::new(Quit))
                                .on_click(|_, _, cx| cx.quit()),
                        )
                })
        };

        let item_menu = {
            let state = state.clone();
            widgets::menu_button("menu-item", tr("Item"))
                .dropdown_menu(move |menu, _, _| {
                    let s = state.clone();
                    menu.min_w(px(240.))
                        .item(
                            widgets::menu_item(tr("New Item"))
                                .icon(widgets::button_icon("plus"))
                                .action(Box::new(NewItem))
                                .on_click(move |_, _, cx| {
                                    s.update(cx, |s, cx| s.request_new_item(cx))
                                }),
                        )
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
            widgets::menu_button("menu-view", tr("View"))
                .dropdown_menu(move |menu, _, _| {
                    let s_theme = state.clone();
                    let s_lang = state.clone();
                    let mut menu = menu.min_w(px(230.));
                    if unlocked {
                        menu = menu
                            .item(
                                widgets::menu_item(tr("Toggle Sidebar"))
                                    .icon(widgets::button_icon("sidebar_collapse"))
                                    .action(Box::new(ToggleSidebar))
                                    .on_click(|_, window, cx| {
                                        window.dispatch_action(Box::new(ToggleSidebar), cx);
                                    }),
                            )
                            .separator();
                    }
                    menu.item(
                            widgets::menu_item(if dark {
                                tr("Switch to Light Theme")
                            } else {
                                tr("Switch to Dark Theme")
                            })
                            .icon(widgets::button_icon("theme_toggle"))
                            .action(Box::new(ToggleTheme))
                            .on_click(move |_, _, cx| {
                                s_theme.update(cx, |s, cx| s.set_dark_theme(!dark, cx))
                            }),
                        )
                        .item(
                            widgets::menu_item(format!(
                                "{}: {}",
                                tr("Language"),
                                if next_language == Language::Vietnamese {
                                    "Tiếng Việt"
                                } else {
                                    "English"
                                }
                            ))
                            .on_click(move |_, _, cx| {
                                s_lang.update(cx, |s, cx| s.set_language(next_language, cx))
                            }),
                        )
                })
        };

        let help_menu = widgets::menu_button("menu-help", tr("Help"))
            .dropdown_menu(|menu, _, _| {
                menu.min_w(px(230.))
                    .item(
                        widgets::menu_item(tr("Keyboard Shortcuts"))
                            .action(Box::new(ShowShortcuts))
                            .on_click(|_, w, cx| about::open_shortcuts(w, cx)),
                    )
                    .item(
                        widgets::menu_item(tr("About Secure Vault Manager"))
                            .icon(widgets::button_icon("info"))
                            .on_click(|_, w, cx| about::open_about(w, cx)),
                    )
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
        let current_lang = language();
        let next_language = match current_lang {
            Language::English => Language::Vietnamese,
            Language::Vietnamese => Language::English,
        };
        let title: SharedString = match screen {
            Screen::Onboarding => tr("Setup - Secure Vault Manager"),
            Screen::Locked => tr("Locked - Secure Vault Manager"),
            Screen::Main => tr("Secure Vault Manager"),
        };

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
                        .child(self.render_menubar(unlocked, dark, cx)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .px_2()
                        .text_center()
                        .truncate()
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(p.foreground)
                        .child(title),
                )
                .child(
                    h_flex()
                        .flex_none()
                        .justify_end()
                        .items_center()
                        .gap_1()
                        .child(
                            widgets::menu_button(
                                "titlebar-language",
                                match current_lang {
                                    Language::English => "EN",
                                    Language::Vietnamese => "VI",
                                },
                            )
                            .tooltip(if next_language == Language::Vietnamese {
                                tr("Switch to Vietnamese")
                            } else {
                                tr("Switch to English")
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.state
                                    .update(cx, |s, cx| s.set_language(next_language, cx));
                            })),
                        )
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
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.state.update(cx, |s, cx| s.set_dark_theme(!dark, cx));
                            })),
                        )
                        .when(unlocked, |el| {
                            el.child(
                                widgets::icon_button(
                                    "titlebar-settings",
                                    "category_settings",
                                    tr("Settings (Ctrl+,)"),
                                )
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_settings(SettingsTab::General, window, cx)
                                })),
                            )
                        }),
                ),
        )
    }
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
