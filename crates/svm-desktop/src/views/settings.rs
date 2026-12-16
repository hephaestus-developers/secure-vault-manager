//! Settings & Preferences: General, Security, Vaults, Browser, SSH and Data
//! pages, shown as a modal over the main window (like the Qt dialog).

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{h_flex, v_flex, Disableable as _, Sizable as _, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{div, px, AnyElement, App, Context, Entity, SharedString, Subscription, Window};
use svm_domain::JsonValue;

use crate::{
    core::{Core, ExchangeFormat},
    i18n::{language, tr, tr_args, Language},
    platform,
    state::{AppEvent, AppState},
    theme::Palette,
    views::{
        dialogs::{self, FormSpec},
        vault_form,
    },
    widgets::{self, choice, setting_row, ChoiceOption, Tone},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Security,
    Vaults,
    Browser,
    Ssh,
    Data,
}

const TABS: [(SettingsTab, &str, &str); 6] = [
    (SettingsTab::General, "General", "category_settings"),
    (SettingsTab::Security, "Security & Privacy", "shield_check"),
    (SettingsTab::Vaults, "Vaults Management", "folder_open"),
    (
        SettingsTab::Browser,
        "Browser Integration",
        "category_server",
    ),
    (SettingsTab::Ssh, "SSH Agent & Dev", "category_ssh"),
    (SettingsTab::Data, "Data & Backup", "trash"),
];

const AUTO_LOCK_CHOICES: [(i64, &str); 6] = [
    (1, "1 minute"),
    (5, "5 minutes"),
    (15, "15 minutes (Default)"),
    (30, "30 minutes"),
    (60, "1 hour"),
    (0, "Never"),
];

const CLIPBOARD_CHOICES: [(i64, &str); 5] = [
    (10, "10 seconds"),
    (30, "30 seconds (Default)"),
    (60, "60 seconds"),
    (90, "90 seconds"),
    (0, "Never"),
];

const IMPORT_FORMATS: [(ExchangeFormat, &str); 4] = [
    (ExchangeFormat::BitwardenJson, "Bitwarden (JSON)"),
    (ExchangeFormat::OnePassword, "1Password (1PUX)"),
    (ExchangeFormat::KeePassXml, "KeePass (XML)"),
    (ExchangeFormat::Csv, "CSV Spreadsheet"),
];

pub struct SettingsView {
    state: Entity<AppState>,
    tab: SettingsTab,
    import_format: ExchangeFormat,
    socket_copied: bool,
    _subscriptions: Vec<Subscription>,
}

impl SettingsView {
    /// Opens the settings modal on `tab`.
    pub fn open(state: Entity<AppState>, tab: SettingsTab, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| Self::new(state, tab, window, cx));
        window.open_dialog(cx, move |dialog, _, _| {
            dialog
                .title(tr("Settings & Preferences"))
                .w(px(820.))
                .child(view.clone())
        });
    }

    fn new(
        state: Entity<AppState>,
        tab: SettingsTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = vec![
            cx.observe(&state, |_, _, cx| cx.notify()),
            // Locking (or a factory reset) closes the settings: most pages
            // need an unlocked session.
            cx.subscribe_in(&state, window, |_, _, event: &AppEvent, window, cx| {
                if let AppEvent::Locked = event {
                    window.close_all_dialogs(cx);
                }
            }),
        ];
        Self {
            state,
            tab,
            import_format: ExchangeFormat::BitwardenJson,
            socket_copied: false,
            _subscriptions: subscriptions,
        }
    }

    fn core(&self, cx: &App) -> Core {
        self.state.read(cx).core.clone()
    }

    fn render_nav(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *Palette::get(cx);
        v_flex()
            .w(px(210.))
            .flex_none()
            .gap_0p5()
            .pr_3()
            .border_r_1()
            .border_color(p.border)
            .children(TABS.iter().map(|(tab, label, icon)| {
                let active = self.tab == *tab;
                let tab = *tab;
                div()
                    .id(SharedString::from(format!("settings-tab-{label}")))
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(34.))
                    .px_2()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_sm()
                    .when(active, |el| el.bg(p.selection))
                    .when(!active, |el| el.hover(|s| s.bg(p.hover1)))
                    .child(widgets::icon(
                        icon,
                        px(16.),
                        if active {
                            p.foreground
                        } else {
                            p.muted_foreground
                        },
                    ))
                    .child(div().truncate().child(tr(label)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tab = tab;
                        cx.notify();
                    }))
            }))
    }

    // ── General ────────────────────────────────────────────────────────

    fn render_general(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = self.state.read(cx);
        let dark = s.dark_theme();
        let compact = s.setting_str("list_density", "comfortable") == "compact";
        let lang = language();
        let startup = s.setting_bool("launch_on_startup", false);
        let tray = s.setting_bool("close_to_tray", true);
        let minimized = s.setting_bool("start_minimized", false);
        let favicons = s.setting_bool("favicon_fetch_enabled", false);
        let state = self.state.clone();

        let theme_choice = {
            let (a, b) = (state.clone(), state.clone());
            choice(
                "theme-choice",
                vec![
                    ChoiceOption::new(tr("Dark Theme"), dark, move |_, cx| {
                        a.update(cx, |s, cx| s.set_dark_theme(true, cx))
                    }),
                    ChoiceOption::new(tr("Light Theme"), !dark, move |_, cx| {
                        b.update(cx, |s, cx| s.set_dark_theme(false, cx))
                    }),
                ],
            )
        };
        let density_choice = {
            let options = [
                ("comfortable", tr("Comfortable")),
                ("compact", tr("Compact")),
            ]
            .into_iter()
            .map(|(value, label)| {
                let state = state.clone();
                ChoiceOption::new(label, (value == "compact") == compact, move |_, cx| {
                    state.update(cx, |s, cx| {
                        s.set_preference("list_density", JsonValue::String(value.into()), cx)
                    })
                })
            })
            .collect();
            choice("density-choice", options)
        };
        let language_choice = {
            let options = [
                (Language::English, "English"),
                (Language::Vietnamese, "Tiếng Việt"),
            ]
            .into_iter()
            .map(|(l, label)| {
                let state = state.clone();
                ChoiceOption::new(label, l == lang, move |_, cx| {
                    state.update(cx, |s, cx| s.set_language(l, cx))
                })
            })
            .collect();
            choice("language-choice", options)
        };

        v_flex()
            .gap_4()
            .child(
                widgets::section_card(tr("Appearance"), cx)
                    .child(setting_row(
                        tr("Color Theme"),
                        tr("Choose your preferred application visual appearance."),
                        theme_choice,
                        cx,
                    ))
                    .child(setting_row(
                        tr("List Density"),
                        tr("Adjust item row height and spacing in the vault list."),
                        density_choice,
                        cx,
                    )),
            )
            .child(widgets::section_card(tr("Language"), cx).child(setting_row(
                tr("Application Language"),
                tr("Select the language for all user interface text."),
                language_choice,
                cx,
            )))
            .child(
                widgets::section_card(tr("System Behavior"), cx)
                    .child(setting_row(
                        tr("Launch on Startup"),
                        tr("Automatically start Secure Vault Manager when your computer boots."),
                        self.switch("startup", startup, |s, on, cx| s.set_launch_on_startup(on, cx)),
                        cx,
                    ))
                    .child(setting_row(
                        tr("Close to System Tray"),
                        tr("Keep running in the system tray when the window is closed."),
                        self.preference_switch("close_to_tray", tray),
                        cx,
                    ))
                    .child(setting_row(
                        tr("Start Minimized"),
                        tr("Start the application quietly in the background on startup."),
                        self.preference_switch("start_minimized", minimized),
                        cx,
                    ))
                    .child(setting_row(
                        tr("Fetch Website Favicons"),
                        tr("Download website icons for login items. Sends the site's domain to the website."),
                        self.preference_switch("favicon_fetch_enabled", favicons),
                        cx,
                    )),
            )
            .into_any_element()
    }

    fn switch(
        &self,
        id: &'static str,
        checked: bool,
        apply: impl Fn(&mut AppState, bool, &mut Context<AppState>) + 'static,
    ) -> impl IntoElement {
        let state = self.state.clone();
        Switch::new(id)
            .checked(checked)
            .on_click(move |on, _, cx| state.update(cx, |s, cx| apply(s, *on, cx)))
    }

    fn preference_switch(&self, key: &'static str, checked: bool) -> impl IntoElement {
        self.switch(key, checked, move |s, on, cx| {
            s.set_preference(key, JsonValue::Bool(on), cx)
        })
    }

    // ── Security ───────────────────────────────────────────────────────

    fn render_security(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = self.state.read(cx);
        let minutes = s.setting_i64("auto_lock_minutes", 15);
        let seconds = s.setting_i64("clipboard_clear_seconds", 30);
        let sleep = s.setting_bool("lock_on_sleep", true);
        let clear_on_lock = s.setting_bool("clear_clipboard_on_lock", true);
        let biometric = s.setting_bool("biometric_enabled", false);
        let biometric_available = Core::is_biometric_available();

        let int_choice =
            |id: &'static str, key: &'static str, current: i64, items: &[(i64, &str)]| {
                let options = items
                    .iter()
                    .map(|(value, label)| {
                        let state = self.state.clone();
                        let value = *value;
                        ChoiceOption::new(tr(label), value == current, move |_, cx| {
                            state.update(cx, |s, cx| {
                                s.set_preference(key, JsonValue::Number(value as f64), cx)
                            })
                        })
                    })
                    .collect();
                choice(id, options)
            };

        let state = self.state.clone();
        let biometric_switch = Switch::new("biometric")
            .checked(biometric)
            .disabled(!biometric_available)
            .on_click(move |on, window, cx| {
                let on = *on;
                let ok = state.update(cx, |s, cx| s.set_biometric_enabled(on, cx));
                if !ok {
                    window.push_notification(
                        tr("Could not change biometric unlock. Check that your system keyring is available."),
                        cx,
                    );
                }
            });

        let core = self.core(cx);
        let core2 = core.clone();
        v_flex()
            .gap_4()
            .child(
                widgets::section_card(tr("Auto-Lock"), cx)
                    .child(setting_row(
                        tr("Inactivity Lock"),
                        tr("Automatically lock your vault after a period of user inactivity."),
                        int_choice("auto-lock", "auto_lock_minutes", minutes, &AUTO_LOCK_CHOICES),
                        cx,
                    ))
                    .child(setting_row(
                        tr("Lock on System Sleep"),
                        tr("Lock the vault when the computer sleeps or the session is locked."),
                        self.preference_switch("lock_on_sleep", sleep),
                        cx,
                    )),
            )
            .child(
                widgets::section_card(tr("Clipboard Security"), cx)
                    .child(setting_row(
                        tr("Clear Clipboard"),
                        tr("Remove copied secrets from the clipboard after a delay."),
                        int_choice(
                            "clipboard-clear",
                            "clipboard_clear_seconds",
                            seconds,
                            &CLIPBOARD_CHOICES,
                        ),
                        cx,
                    ))
                    .child(setting_row(
                        tr("Clear on Vault Lock"),
                        tr("Remove copied secrets from the clipboard when the vault locks."),
                        self.preference_switch("clear_clipboard_on_lock", clear_on_lock),
                        cx,
                    )),
            )
            .child(widgets::section_card(tr("Biometrics"), cx).child(setting_row(
                tr("Biometric Unlock"),
                if biometric_available {
                    tr("Unlock with your fingerprint or face via the system keyring.")
                } else {
                    tr("Biometric hardware or the system keyring is not available on this device.")
                },
                biometric_switch,
                cx,
            )))
            .child(
                widgets::section_card(tr("Master Password & Emergency Key"), cx)
                    .child(setting_row(
                        tr("Master Password"),
                        tr("Change the password that encrypts your vaults."),
                        Button::new("change-password")
                            .outline()
                            .small()
                            .label(tr("Change Master Password..."))
                            .on_click(move |_, window, cx| change_password(core.clone(), window, cx)),
                        cx,
                    ))
                    .child(setting_row(
                        tr("Emergency Recovery Key"),
                        tr("Generate a new recovery key; the old one stops working."),
                        Button::new("rotate-key")
                            .outline()
                            .small()
                            .label(tr("Regenerate Key..."))
                            .on_click(move |_, window, cx| rotate_recovery_key(core2.clone(), window, cx)),
                        cx,
                    )),
            )
            .into_any_element()
    }

    // ── Vaults ─────────────────────────────────────────────────────────

    fn render_vaults(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = *Palette::get(cx);
        let vaults = self.state.read(cx).vaults.clone();
        let only_vault = vaults.len() <= 1;
        let mut list = v_flex().gap_2();
        for vault in &vaults {
            let id = vault.id.clone();
            let state = self.state.clone();
            let edit_state = self.state.clone();
            let edit_vault = vault.clone();
            let delete_state = self.state.clone();
            let delete_vault = vault.clone();
            list = list.child(
                h_flex()
                    .gap_3()
                    .p_3()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.field)
                    .child(widgets::icon(&vault.icon_name, px(20.), p.foreground))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_sm().truncate().child(vault.name.clone()))
                            .when(!vault.description.is_empty(), |el| {
                                el.child(
                                    div()
                                        .text_xs()
                                        .truncate()
                                        .text_color(p.muted_foreground)
                                        .child(vault.description.clone()),
                                )
                            }),
                    )
                    .child(if vault.is_default {
                        div()
                            .px_2()
                            .py_0p5()
                            .rounded(px(4.))
                            .bg(p.selection)
                            .text_xs()
                            .child(tr("Default"))
                            .into_any_element()
                    } else {
                        Button::new(SharedString::from(format!("default-{id}")))
                            .ghost()
                            .xsmall()
                            .label(tr("Set Default"))
                            .on_click(move |_, window, cx| {
                                let id = id.clone();
                                let result = state.update(cx, |s, cx| {
                                    s.update_vaults(|core| core.set_default_vault(&id), cx)
                                });
                                if let Err(err) = result {
                                    window.push_notification(err, cx);
                                }
                            })
                            .into_any_element()
                    })
                    .child(
                        Button::new(SharedString::from(format!("edit-{}", vault.id)))
                            .ghost()
                            .xsmall()
                            .label(tr("Edit"))
                            .on_click(move |_, window, cx| {
                                vault_form::open(
                                    edit_state.clone(),
                                    Some(edit_vault.clone()),
                                    window,
                                    cx,
                                )
                            }),
                    )
                    .when(!vault.is_default || only_vault, |el| {
                        el.child(
                            Button::new(SharedString::from(format!("delete-{}", vault.id)))
                                .ghost()
                                .xsmall()
                                .icon(widgets::button_icon("trash"))
                                .tooltip(if only_vault {
                                    tr("Delete this vault and reset application to setup wizard")
                                } else {
                                    tr("Permanently delete selected vault")
                                })
                                .on_click(move |_, window, cx| {
                                    delete_vault_dialog(
                                        delete_state.clone(),
                                        delete_vault.clone(),
                                        only_vault,
                                        window,
                                        cx,
                                    )
                                }),
                        )
                    }),
            );
        }

        let new_state = self.state.clone();
        v_flex()
            .gap_4()
            .child(
                widgets::section_card(tr("Active Vaults"), cx)
                    .child(
                        h_flex()
                            .gap_3()
                            .child(
                                div()
                                    .flex_1()
                                    .text_sm()
                                    .text_color(p.muted_foreground)
                                    .child(tr("Manage your isolated cryptographic vaults and default locations.")),
                            )
                            .child(
                                Button::new("new-vault")
                                    .primary()
                                    .small()
                                    .label(tr("New Vault..."))
                                    .on_click(move |_, window, cx| {
                                        vault_form::open(new_state.clone(), None, window, cx)
                                    }),
                            ),
                    )
                    .child(list),
            )
            .into_any_element()
    }

    // ── Browser ────────────────────────────────────────────────────────

    fn render_browser(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = *Palette::get(cx);
        let enabled = self
            .state
            .read(cx)
            .setting_bool("browser_bridge_enabled", true);
        let clients = if enabled {
            self.core(cx).bridge_clients()
        } else {
            Vec::new()
        };
        let installed: Vec<_> = platform::BROWSERS
            .iter()
            .filter(|b| b.is_installed())
            .collect();

        let mut rows = v_flex().gap_2();
        if installed.is_empty() {
            rows = rows.child(
                v_flex()
                    .gap_1()
                    .p_3()
                    .child(div().text_sm().child(tr("No web browsers detected on this machine")))
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.muted_foreground)
                            .child(tr("Install a supported browser such as Google Chrome or Mozilla Firefox to enable browser extension integration.")),
                    ),
            );
        }
        for browser in installed {
            let connected = browser.is_connected(&clients);
            let description = if !browser.supported {
                tr("Browser integration is not yet supported for this browser")
            } else if connected && enabled {
                tr("Extension active and syncing in real time")
            } else {
                tr(browser.description)
            };
            let (badge, badge_color) = if !browser.supported {
                (tr("Unsupported"), p.muted_foreground)
            } else if !enabled {
                (tr("Integration Off"), p.warning)
            } else if connected {
                (tr("Active"), p.success)
            } else {
                (tr("Not Connected"), p.muted_foreground)
            };
            let store = browser.store_url;
            let icon: AnyElement = if browser.icon.starts_with("browser_") {
                gpui_kit::img(crate::assets::icon_path(browser.icon))
                    .size(px(28.))
                    .into_any_element()
            } else {
                widgets::icon(browser.icon, px(28.), p.muted_foreground).into_any_element()
            };
            rows = rows.child(
                h_flex()
                    .gap_3()
                    .p_3()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.field)
                    .child(icon)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_sm().child(browser.name))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .child(description),
                            ),
                    )
                    .child(div().text_xs().text_color(badge_color).child(badge))
                    .when(browser.supported && !connected && !store.is_empty(), |el| {
                        el.child(
                            Button::new(SharedString::from(format!("install-{}", browser.id)))
                                .outline()
                                .xsmall()
                                .label(tr("Install Extension"))
                                .on_click(move |_, _, cx| cx.open_url(store)),
                        )
                    }),
            );
        }

        v_flex()
            .gap_4()
            .child(
                widgets::section_card(tr("Web Browser Integration"), cx)
                    .child(setting_row(
                        tr("Enable Browser Integration"),
                        tr("Automatically connect, sync two-way lock/unlock state, and enable autofill in supported web browsers."),
                        self.switch("bridge", enabled, |s, on, cx| s.set_bridge_enabled(on, cx)),
                        cx,
                    ))
                    .child(widgets::banner(
                        Tone::Info,
                        tr("The application automatically registers security manifests for browsers installed on this device. Extensions communicate over an encrypted local channel."),
                        cx,
                    )),
            )
            .child(widgets::section_card(tr("Detected System Browsers"), cx).child(rows))
            .into_any_element()
    }

    // ── SSH ────────────────────────────────────────────────────────────

    fn render_ssh(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = *Palette::get(cx);
        let s = self.state.read(cx);
        let enabled = s.setting_bool("ssh_agent_enabled", false);
        let prompt = s.setting_bool("ssh_prompt_approval", true);
        let status = self.core(cx).ssh_agent_status();
        let socket: SharedString = if status.socket_path.is_empty() {
            "~/.svm/ssh-agent.sock".into()
        } else {
            status.socket_path.clone().into()
        };
        let policy = {
            let options = [
                (true, tr("Prompt to approve each request (Recommended)")),
                (false, tr("Automatically allow when vault is unlocked")),
            ]
            .into_iter()
            .map(|(value, label)| {
                let state = self.state.clone();
                ChoiceOption::new(label, value == prompt, move |_, cx| {
                    state.update(cx, |s, cx| {
                        s.set_preference("ssh_prompt_approval", JsonValue::Bool(value), cx)
                    })
                })
            })
            .collect();
            choice("ssh-policy", options)
        };
        let copy_socket = socket.clone();
        let status_text = if status.running {
            tr_args(
                "Running · %1 keys loaded",
                &[&status.loaded_keys.to_string()],
            )
        } else {
            tr("Stopped")
        };

        v_flex()
            .gap_4()
            .child(
                widgets::section_card(tr("SSH Agent Daemon"), cx)
                    .child(setting_row(
                        tr("Enable Secure SSH Agent"),
                        tr("Seamlessly provide SSH authentication keys stored in your vault to Git, SSH, and developer tools."),
                        self.switch("ssh-agent", enabled, |s, on, cx| s.set_ssh_agent_enabled(on, cx)),
                        cx,
                    ))
                    .child(setting_row(
                        tr("Status"),
                        status_text,
                        div(),
                        cx,
                    ))
                    .child(setting_row(
                        tr("SSH Auth Socket"),
                        socket.clone(),
                        Button::new("copy-socket")
                            .outline()
                            .small()
                            .label(if self.socket_copied { tr("Copied!") } else { tr("Copy Path") })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                                    copy_socket.to_string(),
                                ));
                                this.socket_copied = true;
                                cx.notify();
                                cx.spawn(async move |this, cx| {
                                    cx.background_executor()
                                        .timer(std::time::Duration::from_millis(2500))
                                        .await;
                                    let _ = this.update(cx, |this, cx| {
                                        this.socket_copied = false;
                                        cx.notify();
                                    });
                                })
                                .detach();
                            })),
                        cx,
                    ))
                    .child(
                        v_flex()
                            .gap_1()
                            .p_3()
                            .rounded(px(6.))
                            .bg(p.field)
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .child(tr("Add this line to your ~/.bashrc or ~/.zshrc file:")),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_family(widgets::mono_font(cx))
                                    .child(format!("export SSH_AUTH_SOCK=\"{socket}\"")),
                            ),
                    ),
            )
            .child(widgets::section_card(tr("Authorization Policy"), cx).child(setting_row(
                tr("Signing Requests"),
                tr("Decide whether SVM should ask for explicit user consent before signing SSH requests."),
                policy,
                cx,
            )))
            .into_any_element()
    }

    // ── Data ───────────────────────────────────────────────────────────

    fn render_data(&self, cx: &mut Context<Self>) -> AnyElement {
        let auto_purge = self.state.read(cx).setting_bool("auto_empty_trash", true);
        let format_choice = {
            let options = IMPORT_FORMATS
                .iter()
                .map(|(format, label)| {
                    let format = *format;
                    let view = cx.entity().downgrade();
                    ChoiceOption::new(*label, format == self.import_format, move |_, cx| {
                        let _ = view.update(cx, |this, cx| {
                            this.import_format = format;
                            cx.notify();
                        });
                    })
                })
                .collect();
            choice("import-format", options)
        };
        let import_format = self.import_format;
        let (core1, core2, core3) = (self.core(cx), self.core(cx), self.core(cx));
        let trash_state = self.state.clone();
        let reset_state = self.state.clone();

        v_flex()
            .gap_4()
            .child(widgets::section_card(tr("Import Data"), cx).child(setting_row(
                tr("Import from Password Managers"),
                tr("Import logins, secure notes, credit cards, and SSH keys from other applications."),
                h_flex()
                    .gap_2()
                    .child(format_choice)
                    .child(
                        Button::new("import")
                            .primary()
                            .small()
                            .label(tr("Select File & Import..."))
                            .on_click(move |_, window, cx| {
                                import_file(core1.clone(), import_format, window, cx)
                            }),
                    ),
                cx,
            )))
            .child(
                widgets::section_card(tr("Export & Backup"), cx)
                    .child(setting_row(
                        tr("Encrypted Backup (Recommended)"),
                        tr("Export your vault encrypted with your master key. Safe to store on external drives or cloud backups."),
                        Button::new("export-encrypted")
                            .outline()
                            .small()
                            .label(tr("Export Encrypted Backup..."))
                            .on_click(move |_, window, cx| export_encrypted(core2.clone(), window, cx)),
                        cx,
                    ))
                    .child(setting_row(
                        tr("Unencrypted Export"),
                        tr("Export plaintext CSV/JSON. Warning: Anyone who gains access to this file can read your secrets."),
                        Button::new("export-plain")
                            .outline()
                            .small()
                            .label(tr("Export Plaintext..."))
                            .on_click(move |_, window, cx| export_plain(core3.clone(), window, cx)),
                        cx,
                    )),
            )
            .child(
                widgets::section_card(tr("Trash Maintenance"), cx)
                    .child(setting_row(
                        tr("Auto-Purge Trash"),
                        tr("Automatically delete items that have been in the trash for longer than 30 days."),
                        self.preference_switch("auto_empty_trash", auto_purge),
                        cx,
                    ))
                    .child(setting_row(
                        tr("Manual Trash Clean"),
                        tr("Immediately empty all discarded credentials across your vaults."),
                        Button::new("empty-trash")
                            .outline()
                            .small()
                            .label(tr("Empty Trash Now"))
                            .on_click(move |_, window, cx| {
                                empty_trash(trash_state.clone(), window, cx)
                            }),
                        cx,
                    )),
            )
            .child(widgets::section_card(tr("Danger Zone"), cx).child(setting_row(
                tr("Reset All Data & Return to Setup"),
                tr("Permanently erase all vaults, secrets, and master passwords. Restores the application to its initial onboarding state."),
                Button::new("factory-reset")
                    .danger()
                    .small()
                    .label(tr("Factory Reset..."))
                    .on_click(move |_, window, cx| factory_reset(reset_state.clone(), window, cx)),
                cx,
            )))
            .into_any_element()
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match self.tab {
            SettingsTab::General => self.render_general(cx),
            SettingsTab::Security => self.render_security(cx),
            SettingsTab::Vaults => self.render_vaults(cx),
            SettingsTab::Browser => self.render_browser(cx),
            SettingsTab::Ssh => self.render_ssh(cx),
            SettingsTab::Data => self.render_data(cx),
        };
        h_flex()
            .h(px(480.))
            .items_start()
            .gap_4()
            .child(self.render_nav(cx))
            .child(
                div()
                    .id("settings-page")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .pr_2()
                    .child(page),
            )
    }
}

// ── Actions behind the buttons ─────────────────────────────────────────

fn change_password(core: Core, window: &mut Window, cx: &mut App) {
    FormSpec::new(tr("Change Master Password"), tr("Update Password"))
        .password(tr("Current Master Password"))
        .password(tr("New Master Password"))
        .password(tr("Confirm New Master Password"))
        .validate(|v| {
            if v[0].is_empty() {
                Err(tr("Please enter your current Master Password."))
            } else if v[1].chars().count() < 8 {
                Err(tr("New password must be at least 8 characters."))
            } else if v[1] != v[2] {
                Err(tr("New passwords do not match."))
            } else {
                Ok(())
            }
        })
        .job(move |v| core.change_password(&v[0], &v[1]).map(|_| String::new()))
        .error_text(|_| tr("Current master password is incorrect."))
        .on_done(|_, window, cx| {
            window.push_notification(tr("Master Password updated successfully!"), cx)
        })
        .open(window, cx);
}

fn rotate_recovery_key(core: Core, window: &mut Window, cx: &mut App) {
    FormSpec::new(tr("Regenerate Emergency Key"), tr("Regenerate Key"))
        .description(tr(
            "Your current recovery key will stop working. Enter your Master Password to confirm:",
        ))
        .password(String::new())
        .validate(|v| {
            if v[0].is_empty() {
                Err(tr("Please enter your Master Password."))
            } else {
                Ok(())
            }
        })
        .job(move |v| core.rotate_recovery_key(&v[0]))
        .error_text(|_| tr("Incorrect master password."))
        .on_done(dialogs::show_recovery_key)
        .open(window, cx);
}

fn delete_vault_dialog(
    state: Entity<AppState>,
    vault: svm_domain::VaultProfile,
    only_vault: bool,
    window: &mut Window,
    cx: &mut App,
) {
    if only_vault {
        let state2 = state.clone();
        FormSpec::new(tr("Delete Vault & Reset App?"), tr("Delete Vault & Reset to Setup"))
            .description(tr_args(
                "This is your only remaining vault. Deleting \"%1\" will permanently erase ALL secrets, reset your Master Password, and return Secure Vault Manager to the initial Setup Wizard.\n\nType the vault name below to confirm:",
                &[&vault.name],
            ))
            .text(String::new(), vault.name.clone(), "")
            .confirm_text(vault.name.clone())
            .danger()
            .on_done(move |_, window, cx| {
                if let Err(err) = state2.update(cx, |s, cx| s.factory_reset(cx)) {
                    window.push_notification(err, cx);
                }
            })
            .open(window, cx);
        return;
    }
    let id = vault.id.clone();
    FormSpec::new(
        tr("Permanently Delete Vault?"),
        tr("I understand, delete this vault"),
    )
    .description(tr_args(
        "This action will erase ALL secrets inside \"%1\". Type the vault name below to confirm:",
        &[&vault.name],
    ))
    .text(String::new(), vault.name.clone(), "")
    .confirm_text(vault.name.clone())
    .danger()
    .on_done(move |_, window, cx| {
        let id = id.clone();
        let result = state.update(cx, |s, cx| {
            s.update_vaults(|core| core.delete_vault(&id), cx)
        });
        if let Err(err) = result {
            window.push_notification(err, cx);
        }
    })
    .open(window, cx);
}

fn factory_reset(state: Entity<AppState>, window: &mut Window, cx: &mut App) {
    FormSpec::new(tr("Factory Reset Secure Vault Manager?"), tr("Erase All Data & Reset"))
        .description(tr("This action will PERMANENTLY ERASE all vaults, credentials, and master keys. Secure Vault Manager will return to the Welcome & Setup wizard.\n\nType \"RESET\" below to confirm:"))
        .text(String::new(), "RESET", "")
        .confirm_text("RESET")
        .danger()
        .on_done(move |_, window, cx| {
            if let Err(err) = state.update(cx, |s, cx| s.factory_reset(cx)) {
                window.push_notification(err, cx);
            }
        })
        .open(window, cx);
}

/// Asks, then permanently deletes every trashed item.
pub fn empty_trash(state: Entity<AppState>, window: &mut Window, cx: &mut App) {
    let core = state.read(cx).core.clone();
    dialogs::ask(
        window,
        cx,
        dialogs::Question {
            title: tr("Empty Trash?"),
            message: tr(
                "All items in the trash will be permanently deleted. This cannot be undone.",
            ),
            ok: tr("Empty Trash"),
            cancel: tr("Cancel"),
            danger: true,
        },
        move |yes, window, cx| {
            if !yes {
                return;
            }
            let result = core.empty_trash();
            state.update(cx, |s, cx| s.reload_items(cx));
            match result {
                Ok(()) => {
                    window.push_notification(tr("All deleted items in trash have been purged."), cx)
                }
                Err(err) => window.push_notification(
                    if err.is_empty() {
                        tr("Unable to empty trash while vault is locked.")
                    } else {
                        err.into()
                    },
                    cx,
                ),
            }
        },
    );
}

fn documents_dir() -> std::path::PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    let docs = home.join("Documents");
    if docs.is_dir() {
        docs
    } else {
        home
    }
}

fn import_file(core: Core, format: ExchangeFormat, window: &mut Window, cx: &mut App) {
    let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some(tr("Select Import File")),
    });
    window
        .spawn(cx, async move |cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let path_str = path.to_string_lossy().to_string();
            let lower = path_str.to_lowercase();
            let format = if lower.ends_with(".svm") {
                ExchangeFormat::Svm
            } else if lower.ends_with(".1pux") {
                ExchangeFormat::OnePassword
            } else if lower.ends_with(".xml") {
                ExchangeFormat::KeePassXml
            } else if lower.ends_with(".csv") {
                ExchangeFormat::Csv
            } else {
                format
            };
            let _ = cx.update(move |window, cx| {
                let done = |count: String, window: &mut Window, cx: &mut App| {
                    window.push_notification(
                        tr_args(
                            "Import complete: %1 items imported into your vault.",
                            &[&count],
                        ),
                        cx,
                    )
                };
                let failed = |err: String| -> SharedString {
                    if err.is_empty() {
                        tr("Could not parse or import the selected file.")
                    } else {
                        err.into()
                    }
                };
                if format == ExchangeFormat::Svm {
                    let core = core.clone();
                    let path_str = path_str.clone();
                    FormSpec::new(tr("Encrypted Backup Password"), tr("Import"))
                        .description(tr("Enter password to decrypt this .svm backup:"))
                        .password(String::new())
                        .validate(|v| {
                            if v[0].is_empty() {
                                Err(tr("Please enter a password."))
                            } else {
                                Ok(())
                            }
                        })
                        .job(move |v| core.import(format, &path_str, &v[0]).map(|c| c.to_string()))
                        .error_text(failed)
                        .on_done(done)
                        .open(window, cx);
                } else {
                    FormSpec::new(tr("Import Data"), tr("Import"))
                        .description(tr_args(
                            "Import items from %1 into the active vault?",
                            &[&path.display().to_string()],
                        ))
                        .job(move |_| core.import(format, &path_str, "").map(|c| c.to_string()))
                        .error_text(failed)
                        .on_done(done)
                        .open(window, cx);
                }
            });
        })
        .detach();
}

fn export_encrypted(core: Core, window: &mut Window, cx: &mut App) {
    let target = cx.prompt_for_new_path(&documents_dir(), Some("svm_backup.svm"));
    window
        .spawn(cx, async move |cx| {
            let Ok(Ok(Some(path))) = target.await else {
                return;
            };
            let path = path.to_string_lossy().to_string();
            let _ = cx.update(move |window, cx| {
                FormSpec::new(tr("Backup Encryption Password"), tr("Export"))
                    .description(tr("Enter a password to encrypt this .svm backup:"))
                    .password(tr("Password"))
                    .password(tr("Confirm Password"))
                    .validate(|v| {
                        if v[0].is_empty() {
                            Err(tr("Please enter a password."))
                        } else if v[0] != v[1] {
                            Err(tr("Backup passwords do not match."))
                        } else {
                            Ok(())
                        }
                    })
                    .job(move |v| {
                        core.export(ExchangeFormat::Svm, &path, &v[0])
                            .map(|_| String::new())
                    })
                    .on_done(|_, window, cx| {
                        window.push_notification(
                            tr("Vault backup successfully encrypted and saved."),
                            cx,
                        )
                    })
                    .open(window, cx);
            });
        })
        .detach();
}

fn export_plain(core: Core, window: &mut Window, cx: &mut App) {
    dialogs::ask(window, cx, dialogs::Question { title: tr("Security Risk Warning"), message: tr("You are about to export your entire password vault in PLAINTEXT format.\nAnyone who accesses this file will be able to read your passwords, cards, and keys.\n\nAre you sure you want to proceed?"), ok: tr("Export Anyway"), cancel: tr("Cancel"), danger: true }, move |yes, window, cx| {
            if !yes {
                return;
            }
            let target = cx.prompt_for_new_path(&documents_dir(), Some("svm_export.csv"));
            let core = core.clone();
            window.spawn(cx, async move |cx| {
                let Ok(Ok(Some(path))) = target.await else {
                    return;
                };
                let path_str = path.to_string_lossy().to_string();
                let format = if path_str.to_lowercase().ends_with(".json") {
                    ExchangeFormat::BitwardenJson
                } else {
                    ExchangeFormat::Csv
                };
                let result = cx
                    .background_spawn(async move { core.export(format, &path_str, "") })
                    .await;
                let _ = cx.update(move |window, cx| match result {
                    Ok(()) => window.push_notification(tr("Plaintext file exported successfully."), cx),
                    Err(err) => window.push_notification(err, cx),
                });
            })
            .detach();
        });
}
