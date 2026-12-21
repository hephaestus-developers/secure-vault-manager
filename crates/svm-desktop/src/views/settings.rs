//! Settings & Preferences: General, Security, Vaults, Browser, SSH, Developer and Data
//! pages, shown as a modal over the main window.

use std::rc::Rc;

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{h_flex, v_flex, Disableable as _, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    div, px, AnyElement, App, Context, Entity, ScrollHandle, SharedString, Subscription, Window,
};
use svm_domain::{JsonValue, VaultProfile};

use crate::{
    core::{Core, ExchangeFormat},
    i18n::{language, tr, tr_args, Language},
    platform,
    state::{AppEvent, AppState},
    theme::{metrics, Palette},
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
    Developer,
    Data,
}

const TABS: [(SettingsTab, &str, &str); 7] = [
    (SettingsTab::General, "General", "category_settings"),
    (SettingsTab::Security, "Security & Privacy", "shield_check"),
    (SettingsTab::Vaults, "Vaults Management", "folder_open"),
    (
        SettingsTab::Browser,
        "Browser Integration",
        "category_server",
    ),
    (SettingsTab::Ssh, "SSH Agent", "category_ssh"),
    (SettingsTab::Developer, "Developer", "category_developer"),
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

/// For how long an approval can be remembered, in minutes.
const APPROVAL_CHOICES: [(i64, &str); 4] = [
    (5, "5 minutes"),
    (10, "10 minutes (Default)"),
    (30, "30 minutes"),
    (60, "1 hour"),
];

const CLIPBOARD_CHOICES: [(i64, &str); 5] = [
    (10, "10 seconds"),
    (30, "30 seconds (Default)"),
    (60, "60 seconds"),
    (90, "90 seconds"),
    (0, "Never"),
];

/// What to add to an AI application so that it starts the MCP server.
fn mcp_config() -> String {
    let name = if cfg!(windows) {
        "svm-cli.exe"
    } else {
        "svm-cli"
    };
    // Installed next to this program.
    let program = std::env::current_exe()
        .ok()
        .map(|exe| exe.with_file_name(name))
        .filter(|path| path.is_file())
        .map_or_else(|| name.to_string(), |path| path.display().to_string());
    let program = JsonValue::String(program).to_json_string();
    format!(r#"{{"mcpServers":{{"svm":{{"command":{program},"args":["mcp","serve"]}}}}}}"#)
}

pub struct SettingsView {
    state: Entity<AppState>,
    tab: SettingsTab,
    socket_copied: bool,
    /// The AI assistant setup was just copied.
    mcp_copied: bool,
    /// The page column's scroll position: drives the bottom fade and is
    /// reset when another tab opens.
    page_scroll: ScrollHandle,
    /// The tab whose page height has been measured (scroll extents are only
    /// known after a layout, so each newly shown tab renders once more).
    measured_tab: Option<SettingsTab>,
    _subscriptions: Vec<Subscription>,
}

impl SettingsView {
    /// Opens the settings modal on `tab`.
    pub fn open(state: Entity<AppState>, tab: SettingsTab, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| Self::new(state, tab, window, cx));
        window.open_dialog(cx, move |dialog, _, _| {
            dialog
                .title(tr("Settings & Preferences"))
                .w(px(920.))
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
            socket_copied: false,
            mcp_copied: false,
            page_scroll: ScrollHandle::new(),
            measured_tab: None,
            _subscriptions: subscriptions,
        }
    }

    fn core(&self, cx: &App) -> Core {
        self.state.read(cx).core.clone()
    }

    fn render_nav(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *Palette::get(cx);
        v_flex()
            .w(px(230.))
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
                    .rounded(metrics::RADIUS_MD)
                    .cursor_pointer()
                    .text_sm()
                    .when(active, |el| {
                        el.bg(p.hover2).font_weight(gpui_kit::FontWeight::MEDIUM)
                    })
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
                        this.page_scroll.set_offset(gpui_kit::Point::default());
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
        let state = self.state.clone();

        let theme_choice = {
            let (a, b) = (state.clone(), state.clone());
            widgets::choice_w(
                "theme-choice",
                metrics::SETTING_CONTROL_W,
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
            widgets::choice_w("density-choice", metrics::SETTING_CONTROL_W, options)
        };
        let language_choice = {
            let options = Language::ALL
                .into_iter()
                .map(|l| {
                    let state = state.clone();
                    ChoiceOption::new(l.display_name(), l == lang, move |_, cx| {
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
                        self.switch("startup", startup, |s, on, cx| {
                            s.set_launch_on_startup(on, cx)
                        }),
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
        let favicons = s.setting_bool("favicon_fetch_enabled", false);
        // The key envelope on disk is the truth; the lock screen reads it too.
        let biometric = s.core.is_biometric_enabled();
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
            .child(widgets::section_card(tr("Privacy"), cx).child(setting_row(
                tr("Show Website Icons"),
                tr("Downloads each icon from the website itself. The website and your network provider can see which sites you look up."),
                self.preference_switch("favicon_fetch_enabled", favicons),
                cx,
            )))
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
                        widgets::input_action_button("change-password", tr("Change Master Password..."))
                            .w(metrics::SETTING_CONTROL_W)
                            .on_click(move |_, window, cx| change_password(core.clone(), window, cx)),
                        cx,
                    ))
                    .child(setting_row(
                        tr("Emergency Recovery Key"),
                        tr("Generate a new recovery key; the old one stops working."),
                        widgets::input_action_button("rotate-key", tr("Regenerate Key..."))
                            .w(metrics::SETTING_CONTROL_W)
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
                        widgets::input_action_button(
                            SharedString::from(format!("default-{id}")),
                            tr("Set Default"),
                        )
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
                        widgets::input_action_button(
                            SharedString::from(format!("edit-{}", vault.id)),
                            tr("Edit"),
                        )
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
                            widgets::outlined_icon_button(
                                SharedString::from(format!("delete-{}", vault.id)),
                                "trash",
                                if only_vault {
                                    tr("Delete this vault and reset application to setup wizard")
                                } else {
                                    tr("Permanently delete selected vault")
                                },
                            )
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
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_sm()
                                    .text_color(p.muted_foreground)
                                    .child(tr("Manage your isolated cryptographic vaults and default locations.")),
                            )
                            .child(
                                div().flex_none().child(
                                    widgets::primary_button("new-vault", tr("New Vault..."))
                                        .on_click(move |_, window, cx| {
                                            vault_form::open(new_state.clone(), None, window, cx)
                                        }),
                                ),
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
            let ext_installed = browser.has_extension_installed();
            let connected = ext_installed && browser.is_connected(&clients);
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
            } else if ext_installed {
                (tr("Not Connected"), p.muted_foreground)
            } else {
                (tr("Not Installed"), p.muted_foreground)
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
                            widgets::input_action_button(
                                SharedString::from(format!("install-{}", browser.id)),
                                tr("Install Extension"),
                            )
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
        let start_error = (!status.error.is_empty()).then(|| {
            let text = tr_args("The SSH agent could not start: %1", &[&status.error]);
            widgets::banner(Tone::Danger, text, cx)
        });
        // Shown while the vault is unlocked, whether or not the agent runs.
        let problems: Vec<AnyElement> = status
            .problems
            .iter()
            .map(|problem| {
                let text = tr_args(
                    "Key \"%1\" is not loaded. %2",
                    &[&problem.title, &problem.message()],
                );
                widgets::banner(Tone::Warning, text, cx).into_any_element()
            })
            .collect();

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
                    .children(start_error)
                    .children(problems)
                    .child(setting_row(
                        tr("SSH Auth Socket"),
                        socket.clone(),
                        widgets::input_action_button(
                            "copy-socket",
                            if self.socket_copied { tr("Copied!") } else { tr("Copy Path") },
                        )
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

    // ── Developer ──────────────────────────────────────────────────────

    fn render_developer(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = *Palette::get(cx);
        let s = self.state.read(cx);
        let cli = s.setting_bool("cli_access_enabled", false);
        let mcp = s.setting_bool("mcp_enabled", false);
        let minutes = s.setting_i64("approval_minutes", 10);
        let status = self.core(cx).access_status();
        let error = (cli && !status.running).then(|| {
            let text = tr_args("Command line access could not start: %1", &[&status.error]);
            widgets::banner(Tone::Danger, text, cx)
        });
        let remember = {
            let options = APPROVAL_CHOICES
                .into_iter()
                .map(|(value, label)| {
                    let state = self.state.clone();
                    ChoiceOption::new(tr(label), value == minutes, move |_, cx| {
                        state.update(cx, |s, cx| {
                            let value = JsonValue::Number(value as f64);
                            s.set_preference("approval_minutes", value, cx)
                        })
                    })
                })
                .collect();
            choice("approval-minutes", options)
        };
        let config = mcp_config();
        let copied_config = config.clone();

        let grants: Vec<AnyElement> = status
            .grants
            .iter()
            .enumerate()
            .map(|(ix, grant)| {
                let left = if grant.minutes_left > 0 {
                    tr_args("%1 minutes left", &[&grant.minutes_left.to_string()])
                } else {
                    tr("Until the vault is locked or the program closes")
                };
                let (core, id) = (self.core(cx), grant.id.clone());
                setting_row(
                    grant.label.clone(),
                    left,
                    widgets::secondary_button(("revoke", ix), tr("Revoke"))
                        .on_click(move |_, _, _| core.revoke_access(&id)),
                    cx,
                )
                .into_any_element()
            })
            .collect();
        let activity: Vec<AnyElement> =
            status
                .activity
                .iter()
                .take(20)
                .map(|entry| {
                    let (label, fg, bg) = if entry.allowed {
                        (tr("Allowed"), p.success, p.success.opacity(0.14))
                    } else {
                        (tr("Denied"), p.danger, p.danger_bg)
                    };
                    h_flex()
                        .gap_3()
                        .items_start()
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_family(widgets::mono_font(cx))
                                        .child(entry.what.clone()),
                                )
                                .child(div().text_xs().text_color(p.muted_foreground).child(
                                    format!(
                                        "{} · {}",
                                        entry.who,
                                        widgets::format_timestamp(entry.at_ms / 1000)
                                    ),
                                )),
                        )
                        .child(div().flex_none().child(widgets::tag(label, fg, bg)))
                        .into_any_element()
                })
                .collect();
        let nothing = |text: &str| {
            div()
                .text_xs()
                .italic()
                .text_color(p.muted_foreground)
                .child(tr(text))
        };

        v_flex()
            .gap_4()
            .child(
                widgets::section_card(tr("Command Line"), cx)
                    .child(setting_row(
                        tr("Allow Command Line Access"),
                        tr("svm-cli uses the vault through this app, so you approve access here instead of typing your master password in a terminal."),
                        self.switch("cli-access", cli, |s, on, cx| s.set_cli_access_enabled(on, cx)),
                        cx,
                    ))
                    .children(error),
            )
            .child(
                widgets::section_card(tr("AI Assistants (MCP)"), cx)
                    .child(setting_row(
                        tr("Allow AI Assistants"),
                        tr("Assistants see names, never secrets. They can ask to run a command with an environment you shared with them; you approve each command."),
                        Switch::new("mcp-enabled")
                            .checked(cli && mcp)
                            .disabled(!cli)
                            .on_click({
                                let state = self.state.clone();
                                move |on, _, cx| {
                                    state.update(cx, |s, cx| {
                                        s.set_preference("mcp_enabled", JsonValue::Bool(*on), cx)
                                    })
                                }
                            }),
                        cx,
                    ))
                    .when(!cli, |el| el.child(nothing("Needs command line access.")))
                    .when(cli && mcp, |el| {
                        el.child(setting_row(
                            tr("Setup"),
                            tr("Add this to the MCP settings of your assistant. For other formats: svm-cli mcp config --client <name>"),
                            widgets::input_action_button(
                                "copy-mcp",
                                if self.mcp_copied { tr("Copied!") } else { tr("Copy") },
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                                    copied_config.clone(),
                                ));
                                this.mcp_copied = true;
                                cx.notify();
                            })),
                            cx,
                        ))
                        .child(
                            div()
                                .p_3()
                                .rounded(px(6.))
                                .bg(p.field)
                                .text_sm()
                                .font_family(widgets::mono_font(cx))
                                .child(config),
                        )
                    }),
            )
            // Covers the SSH agent too, so it is not part of "Command Line".
            .child(
                widgets::section_card(tr("Approvals"), cx)
                    .child(setting_row(
                        tr("Remember Approvals For"),
                        tr("When you choose not to be asked again, commands in the same terminal and SSH requests for the same server are allowed for this long."),
                        remember,
                        cx,
                    )),
            )
            .child(
                widgets::section_card(tr("Allowed Right Now"), cx)
                    .when(grants.is_empty(), |el| el.child(nothing("No program has access.")))
                    .children(grants),
            )
            .child(
                widgets::section_card(tr("Recent Requests"), cx)
                    .when(activity.is_empty(), |el| {
                        el.child(nothing("Nothing yet. This list is cleared when the vault is locked."))
                    })
                    .children(activity),
            )
            .into_any_element()
    }

    // ── Data ───────────────────────────────────────────────────────────

    fn render_data(&self, cx: &mut Context<Self>) -> AnyElement {
        let auto_purge = self.state.read(cx).setting_bool("auto_empty_trash", true);
        let (core1, core2, core3) = (self.core(cx), self.core(cx), self.core(cx));
        let (core4, core5) = (self.core(cx), self.core(cx));
        let export_enc_state = self.state.clone();
        let export_sealed_state = self.state.clone();
        let export_plain_state = self.state.clone();
        let trash_state = self.state.clone();
        let reset_state = self.state.clone();

        v_flex()
            .gap_4()
            .child(super::sync::render_section(&self.core(cx), cx))
            .child(widgets::section_card(tr("Import Data"), cx).child(setting_row(
                tr("Import a Backup or Export"),
                tr("Import an encrypted .svm backup or a plaintext .json export of Secure Vault Manager."),
                widgets::primary_button("import", tr("Select File & Import..."))
                    .w(metrics::SETTING_CONTROL_W)
                    .on_click(move |_, window, cx| {
                        import_file(core1.clone(), window, cx)
                    }),
                cx,
            )))
            .child(
                widgets::section_card(tr("Export & Backup"), cx)
                    .child(setting_row(
                        tr("Encrypted Backup (Recommended)"),
                        tr("Export your vault encrypted with your master key. Safe to store on external drives or cloud backups."),
                        widgets::input_action_button("export-encrypted", tr("Export Encrypted Backup..."))
                            .w(metrics::SETTING_CONTROL_W)
                            .on_click(move |_, window, cx| {
                                let core = core2.clone();
                                select_export_vaults(&export_enc_state, window, cx, move |ids, window, cx| {
                                    export_encrypted(core.clone(), ids, window, cx);
                                });
                            }),
                        cx,
                    ))
                    .child(setting_row(
                        tr("Post-Quantum Sealed Backup"),
                        tr("Encrypt for another vault's public key (X25519 + ML-KEM-768). Only that vault can open it, no shared password needed."),
                        widgets::input_action_button("export-sealed", tr("Export for Recipient..."))
                            .w(metrics::SETTING_CONTROL_W)
                            .on_click(move |_, window, cx| {
                                let core = core4.clone();
                                select_export_vaults(&export_sealed_state, window, cx, move |ids, window, cx| {
                                    export_sealed(core.clone(), ids, window, cx);
                                });
                            }),
                        cx,
                    ))
                    .child(setting_row(
                        tr("Your Post-Quantum Public Key"),
                        tr("Share this key with people who want to send you a sealed backup. Compare the fingerprint with them over another channel."),
                        widgets::input_action_button("copy-pq-key", tr("Copy Public Key"))
                            .w(metrics::SETTING_CONTROL_W)
                            .on_click(move |_, window, cx| match core5.pq_public_key() {
                                Ok((key, fingerprint)) => {
                                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(key));
                                    window.push_notification(
                                        tr_args("Public key copied. Fingerprint: %1", &[&fingerprint]),
                                        cx,
                                    );
                                }
                                Err(err) => window.push_notification(SharedString::from(err), cx),
                            }),
                        cx,
                    ))
                    .child(setting_row(
                        tr("Unencrypted Export"),
                        tr("Export plaintext JSON with every field, passkeys included. Warning: Anyone who gains access to this file can read your secrets."),
                        widgets::input_action_button("export-plain", tr("Export Plaintext..."))
                            .w(metrics::SETTING_CONTROL_W)
                            .on_click(move |_, window, cx| {
                                let core = core3.clone();
                                select_export_vaults(&export_plain_state, window, cx, move |ids, window, cx| {
                                    export_plain(core.clone(), ids, window, cx);
                                });
                            }),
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
                        widgets::input_action_button("empty-trash", tr("Empty Trash Now"))
                            .on_click(move |_, window, cx| {
                                empty_trash(trash_state.clone(), window, cx)
                            }),
                        cx,
                    )),
            )
            .child(widgets::section_card(tr("Danger Zone"), cx).child(setting_row(
                tr("Reset All Data & Return to Setup"),
                tr("Permanently erase all vaults, secrets, and master passwords. Restores the application to its initial onboarding state."),
                widgets::danger_button("factory-reset", tr("Factory Reset..."))
                    .on_click(move |_, window, cx| factory_reset(reset_state.clone(), window, cx)),
                cx,
            )))
            .into_any_element()
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.measured_tab != Some(self.tab) {
            self.measured_tab = Some(self.tab);
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        let page = match self.tab {
            SettingsTab::General => self.render_general(cx),
            SettingsTab::Security => self.render_security(cx),
            SettingsTab::Vaults => self.render_vaults(cx),
            SettingsTab::Browser => self.render_browser(cx),
            SettingsTab::Ssh => self.render_ssh(cx),
            SettingsTab::Developer => self.render_developer(cx),
            SettingsTab::Data => self.render_data(cx),
        };
        let p = *Palette::get(cx);
        // Hint that the page continues below: fade the last lines into the
        // dialog background until the end is reached.
        let more_below = {
            let (offset, max) = (self.page_scroll.offset(), self.page_scroll.max_offset());
            max.y > px(1.) && -offset.y < max.y - px(1.)
        };
        h_flex()
            .h(px(520.))
            .items_start()
            .gap_4()
            .child(self.render_nav(cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        div()
                            .id("settings-page")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.page_scroll)
                            .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
                            .pr_2()
                            .child(div().w_full().min_w_0().child(page)),
                    )
                    .when(more_below, |el| {
                        el.child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .bottom_0()
                                .h(px(32.))
                                .bg(gpui_kit::linear_gradient(
                                    180.,
                                    gpui_kit::linear_color_stop(p.surface_overlay.opacity(0.), 0.),
                                    gpui_kit::linear_color_stop(p.surface_overlay, 1.),
                                )),
                        )
                    }),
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

pub(super) fn documents_dir() -> std::path::PathBuf {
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

fn import_file(core: Core, window: &mut Window, cx: &mut App) {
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
            let magic = std::fs::File::open(&path)
                .and_then(|mut f| {
                    use std::io::Read as _;
                    let mut buf = [0u8; 4];
                    f.read_exact(&mut buf)?;
                    Ok(buf)
                })
                .unwrap_or_default();
            let is_svm_magic = svm_core::is_svm_backup(&magic);
            let is_sealed = svm_core::is_sealed_backup(&magic);
            // Only this app's own files for now: an .svm backup or a .json export.
            let format = if is_svm_magic || is_sealed || lower.ends_with(".svm") {
                ExchangeFormat::Svm
            } else if lower.ends_with(".json") {
                ExchangeFormat::Json
            } else {
                let _ = cx.update(|window, cx| {
                    window.push_notification(
                        tr("Choose an .svm backup or a .json export of Secure Vault Manager."),
                        cx,
                    )
                });
                return;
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
                if is_sealed {
                    FormSpec::new(tr("Import Sealed Backup"), tr("Import"))
                        .description(tr("This backup was sealed for this vault's post-quantum key. It opens with the vault's own key, no password needed. Import it?"))
                        .job(move |_| core.import(format, &path_str, "").map(|c| c.to_string()))
                        .error_text(failed)
                        .on_done(done)
                        .open(window, cx);
                } else if format == ExchangeFormat::Svm {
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

type OnVaultsSelected = Rc<dyn Fn(Vec<String>, &mut Window, &mut App)>;

struct ExportVaultPicker {
    vaults: Vec<VaultProfile>,
    selected: Vec<bool>,
    on_confirm: OnVaultsSelected,
}

impl Render for ExportVaultPicker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *Palette::get(cx);
        let all_selected = self.selected.iter().all(|&v| v);
        let any_selected = self.selected.iter().any(|&v| v);

        v_flex()
            .gap_3()
            .child(
                div()
                    .text_sm()
                    .text_color(p.muted_foreground)
                    .child(tr("Choose which vaults to include in the exported file:")),
            )
            .child(
                Checkbox::new("export-select-all")
                    .checked(all_selected)
                    .label(tr("Select All Vaults"))
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.selected.fill(*checked);
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("export-vault-list")
                    .max_h(px(240.))
                    .overflow_y_scroll()
                    .child(
                        v_flex()
                            .gap_2()
                            .children(self.vaults.iter().enumerate().map(|(ix, vault)| {
                                let checked = self.selected.get(ix).copied().unwrap_or(false);
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .p_2()
                                    .rounded(px(6.))
                                    .border_1()
                                    .border_color(p.border)
                                    .bg(p.field)
                                    .child(
                                        Checkbox::new(("export-vault", ix))
                                            .checked(checked)
                                            .label(vault.name.clone())
                                            .on_click(cx.listener(
                                                move |this, next: &bool, _, cx| {
                                                    if let Some(slot) = this.selected.get_mut(ix) {
                                                        *slot = *next;
                                                    }
                                                    cx.notify();
                                                },
                                            )),
                                    )
                            })),
                    ),
            )
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .pt_1()
                    .child(
                        widgets::secondary_button("export-vaults-cancel", tr("Cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        widgets::primary_button("export-vaults-next", tr("Continue"))
                            .disabled(!any_selected)
                            .on_click(cx.listener(|this, _, window, cx| {
                                let ids: Vec<String> = this
                                    .vaults
                                    .iter()
                                    .zip(this.selected.iter())
                                    .filter(|&(_, &on)| on)
                                    .map(|(v, _)| v.id.clone())
                                    .collect();
                                window.close_dialog(cx);
                                (this.on_confirm)(ids, window, cx);
                            })),
                    ),
            )
    }
}

fn select_export_vaults(
    state: &Entity<AppState>,
    window: &mut Window,
    cx: &mut App,
    on_confirm: impl Fn(Vec<String>, &mut Window, &mut App) + 'static,
) {
    let vaults = state.read(cx).vaults.clone();
    if vaults.len() <= 1 {
        on_confirm(Vec::new(), window, cx);
        return;
    }
    let picker = cx.new(|_| ExportVaultPicker {
        selected: vec![true; vaults.len()],
        vaults,
        on_confirm: Rc::new(on_confirm),
    });
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .title(tr("Select Vaults to Export"))
            .w(px(440.))
            .child(picker.clone())
    });
}

fn export_encrypted(core: Core, vault_ids: Vec<String>, window: &mut Window, cx: &mut App) {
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
                        core.export(ExchangeFormat::Svm, &path, &v[0], &vault_ids)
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

fn export_sealed(core: Core, vault_ids: Vec<String>, window: &mut Window, cx: &mut App) {
    let target = cx.prompt_for_new_path(&documents_dir(), Some("svm_sealed_backup.svm"));
    window
        .spawn(cx, async move |cx| {
            let Ok(Ok(Some(path))) = target.await else {
                return;
            };
            let path = path.to_string_lossy().to_string();
            let _ = cx.update(move |window, cx| {
                FormSpec::new(tr("Seal Backup for Recipient"), tr("Export"))
                    .description(tr("Paste the recipient's post-quantum public key (starts with svmpq1:). Verify its fingerprint with them before sending the file."))
                    .text(tr("Recipient Public Key"), "svmpq1:...", "")
                    .validate(|v| {
                        svm_crypto::HybridPublicKey::from_text(&v[0])
                            .map(|_| ())
                            .map_err(|_| tr("This is not a valid post-quantum public key."))
                    })
                    .job(move |v| {
                        let fingerprint = svm_crypto::HybridPublicKey::from_text(&v[0])
                            .map_err(|e| e.message().to_string())?
                            .fingerprint_hex();
                        core.export_sealed(&path, &v[0], &vault_ids)
                            .map(|_| fingerprint)
                    })
                    .on_done(|fingerprint, window, cx| {
                        window.push_notification(
                            tr_args(
                                "Sealed backup saved. Recipient fingerprint: %1",
                                &[&fingerprint],
                            ),
                            cx,
                        )
                    })
                    .open(window, cx);
            });
        })
        .detach();
}

fn export_plain(core: Core, vault_ids: Vec<String>, window: &mut Window, cx: &mut App) {
    dialogs::ask(window, cx, dialogs::Question { title: tr("Security Risk Warning"), message: tr("You are about to export your entire password vault in PLAINTEXT format.\nAnyone who accesses this file will be able to read your passwords, cards, and keys.\n\nAre you sure you want to proceed?"), ok: tr("Export Anyway"), cancel: tr("Cancel"), danger: true }, move |yes, window, cx| {
            if !yes {
                return;
            }
            let target = cx.prompt_for_new_path(&documents_dir(), Some("svm_export.json"));
            let core = core.clone();
            let vault_ids = vault_ids.clone();
            window.spawn(cx, async move |cx| {
                let Ok(Ok(Some(path))) = target.await else {
                    return;
                };
                let path_str = path.to_string_lossy().to_string();
                // Plaintext exports are JSON only. Refuse another name rather than
                // write JSON into it, or quietly save to a file nobody confirmed.
                if !path_str.to_lowercase().ends_with(".json") {
                    let _ = cx.update(|window, cx| {
                        window.push_notification(tr("Choose a file name ending in .json."), cx)
                    });
                    return;
                }
                let result = cx
                    .background_spawn(async move {
                        core.export(ExchangeFormat::Json, &path_str, "", &vault_ids)
                    })
                    .await;
                let _ = cx.update(move |window, cx| match result {
                    Ok(()) => window.push_notification(tr("Plaintext file exported successfully."), cx),
                    Err(err) => window.push_notification(err, cx),
                });
            })
            .detach();
        });
}
