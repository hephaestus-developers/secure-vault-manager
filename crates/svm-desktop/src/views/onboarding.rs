//! First-run setup wizard: welcome, master password, emergency recovery key,
//! vault name and biometric preference.

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::Disableable as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    div, px, AnyElement, App, ClipboardItem, Context, Entity, FocusHandle, FontWeight,
    SharedString, Window,
};

use crate::{
    core::{generate_recovery_key, Core},
    i18n::{language, tr, Language},
    state::AppState,
    theme::{metrics, Palette},
    widgets::{self, Tone},
};

const STEPS: [&str; 4] = [
    "Overview & Security",
    "Master Password",
    "Emergency Backup",
    "Preferences & Finalize",
];

pub struct Onboarding {
    state: Entity<AppState>,
    step: usize,
    password: Entity<InputState>,
    confirm: Entity<InputState>,
    vault_name: Entity<InputState>,
    recovery_key: String,
    key_saved: bool,
    key_copied: bool,
    enable_biometric: bool,
    error: Option<SharedString>,
    busy: bool,
    placeholder_lang: Language,
    focus_handle: FocusHandle,
}

impl Onboarding {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(tr("Enter master password..."))
        });
        let confirm = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(tr("Repeat master password..."))
        });
        let vault_name =
            cx.new(|cx| InputState::new(window, cx).default_value(tr("Personal Vault")));
        for input in [&password, &confirm] {
            cx.subscribe_in(
                input,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        this.error = None;
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => this.next(window, cx),
                    _ => {}
                },
            )
            .detach();
        }
        // Focus the wizard so app shortcuts (theme, quit) dispatch from step 1,
        // which has no input to focus.
        let focus_handle = cx.focus_handle();
        let handle = focus_handle.clone();
        window.defer(cx, move |window, cx| window.focus(&handle, cx));
        Self {
            state,
            step: 0,
            password,
            confirm,
            vault_name,
            recovery_key: generate_recovery_key(),
            key_saved: false,
            key_copied: false,
            enable_biometric: Core::is_biometric_available(),
            error: None,
            busy: false,
            placeholder_lang: language(),
            focus_handle,
        }
    }

    fn validate_password(&self, cx: &App) -> Result<(), SharedString> {
        let pwd = self.password.read(cx).value();
        if pwd.trim().is_empty() {
            return Err(tr("Master password cannot be empty."));
        }
        if pwd.chars().count() < 8 {
            return Err(tr("Master password must be at least 8 characters."));
        }
        if pwd != self.confirm.read(cx).value() {
            return Err(tr("Passwords do not match."));
        }
        Ok(())
    }

    fn can_continue(&self, _cx: &App) -> bool {
        match self.step {
            2 => self.key_saved,
            _ => !self.busy,
        }
    }

    fn next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.step == 1 {
            if let Err(err) = self.validate_password(cx) {
                self.error = Some(err);
                cx.notify();
                return;
            }
        }
        if !self.can_continue(cx) {
            return;
        }
        self.error = None;
        if self.step + 1 < STEPS.len() {
            self.step += 1;
            if self.step == 1 {
                self.password
                    .update(cx, |input, cx| input.focus(window, cx));
            } else if self.step == 2 {
                window.focus(&self.focus_handle, cx);
            } else if self.step == 3 {
                self.vault_name
                    .update(cx, |input, cx| input.focus(window, cx));
            }
            cx.notify();
        } else {
            self.finish(window, cx);
        }
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        if self.step > 0 && !self.busy {
            self.step -= 1;
            self.error = None;
            cx.notify();
        }
    }

    fn finish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let password = self.password.read(cx).value().to_string();
        let mut name = self.vault_name.read(cx).value().trim().to_string();
        if name.is_empty() {
            name = tr("Personal Vault").to_string();
        }
        let recovery = self.recovery_key.clone();
        let biometric = self.enable_biometric && Core::is_biometric_available();
        let core = self.state.read(cx).core.clone();
        self.busy = true;
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    core.create_initial_vault(&name, &password, &recovery)?;
                    if biometric {
                        // Best effort: setup succeeds even if the OS declines.
                        let _ = core.enable_biometric(&password);
                    }
                    Ok::<_, String>(())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(()) => this.state.update(cx, |s, cx| s.mark_unlocked(cx)),
                    Err(err) => this.error = Some(err.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn copy_key(&mut self, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(self.recovery_key.clone()));
        self.key_copied = true;
        cx.notify();
    }

    fn save_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dir = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        let picked = cx.prompt_for_new_path(&dir, Some("svm-recovery-key.txt"));
        let contents = format!(
            "Secure Vault Manager — Emergency Recovery Key\n\n{}\n\n{}\n",
            self.recovery_key,
            tr("If you ever forget your master password, this recovery key is the ONLY way to restore access to your encrypted vault. Store it somewhere safe.")
        );
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = picked.await else {
                return;
            };
            let written = std::fs::write(&path, contents).map_err(|e| e.to_string());
            let _ = this.update(cx, |this, cx| {
                match written {
                    Ok(()) => this.key_saved = true,
                    Err(err) => this.error = Some(err.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ── Rendering ──────────────────────────────────────────────────────

    fn render_rail(&self, cx: &App) -> impl IntoElement {
        let p = Palette::get(cx);
        div()
            .w(px(280.))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .gap_4()
            .pl(px(22.))
            .pr(px(18.))
            .pt(px(28.))
            .pb(px(24.))
            .bg(p.chrome)
            .border_r_1()
            .border_color(p.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(widgets::app_logo(px(36.), cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(tr("Secure Vault")),
                            )
                            .child(widgets::overline(tr("PRIVATE & SECURE VAULT"), cx)),
                    ),
            )
            .child(div().h(px(1.)).bg(p.border))
            .children(STEPS.iter().enumerate().map(|(i, label)| {
                let active = i == self.step;
                let done = i < self.step;
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_2()
                    .py(px(6.))
                    .rounded(metrics::RADIUS_MD)
                    .when(active, |el| el.bg(p.hover2))
                    .child(
                        div()
                            .size(px(22.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .text_xs()
                            .border_1()
                            .border_color(if active || done {
                                p.info
                            } else {
                                p.border_strong
                            })
                            .when(done, |el| el.bg(p.info).text_color(p.surface))
                            .child(if done {
                                "✓".to_string()
                            } else {
                                (i + 1).to_string()
                            }),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(if active {
                                p.foreground
                            } else {
                                p.muted_foreground
                            })
                            .child(tr(label)),
                    )
            }))
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .p_3()
                    .rounded(px(8.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .child(widgets::icon("shield_check", px(18.), p.success))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(div().text_sm().child(tr("Completely Private")))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .child(tr("Stored locally on device")),
                            ),
                    ),
            )
    }

    fn header(&self, step_caption: &str, title: &str, desc: &str, cx: &App) -> impl IntoElement {
        let p = Palette::get(cx);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(widgets::overline(tr(step_caption), cx))
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr(title)),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(p.muted_foreground)
                    .child(tr(desc)),
            )
    }

    fn feature(icon: &str, title: &str, desc: &str, cx: &App) -> impl IntoElement {
        let p = Palette::get(cx);
        div()
            .flex()
            .gap_3()
            .p_3()
            .rounded(px(8.))
            .border_1()
            .border_color(p.border)
            .child(widgets::icon(icon, px(20.), p.info))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr(title)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.muted_foreground)
                            .child(tr(desc)),
                    ),
            )
    }

    fn render_step(&self, cx: &mut Context<Self>) -> AnyElement {
        match self.step {
            0 => div()
                .flex()
                .flex_col()
                .gap_4()
                .child(self.header(
                    "STEP 1 OF 4: WELCOME",
                    "Welcome to Secure Vault Manager",
                    "A fast, private vault designed to keep your passwords, secrets, and personal credentials safe and accessible only to you.",
                    cx,
                ))
                .child(Self::feature(
                    "shield_check",
                    "Private Local Storage",
                    "Your data is strongly encrypted and stored only on your computer. Nothing is ever sent to external servers.",
                    cx,
                ))
                .child(Self::feature(
                    "lock_neutral",
                    "Single Master Key",
                    "One master password unlocks all your credentials. Simple, secure, and completely in your control.",
                    cx,
                ))
                .child(Self::feature(
                    "info",
                    "Emergency Backup",
                    "A generated recovery key guarantees you can restore access if you ever forget your master password.",
                    cx,
                ))
                .into_any_element(),
            1 => {
                let pwd = self.password.read(cx).value();
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(self.header(
                        "STEP 2 OF 4: SECURITY",
                        "Create Your Master Password",
                        "This master password protects your vault. Choose a strong, memorable passphrase.\nFor your privacy, forgotten passwords cannot be reset without your emergency key.",
                        cx,
                    ))
                    .child(widgets::field_label(tr("Master Password"), cx))
                    .child(Input::new(&self.password).mask_toggle())
                    .child(strength_meter(&pwd, cx))
                    .child(widgets::field_label(tr("Confirm Master Password"), cx))
                    .child(Input::new(&self.confirm).mask_toggle())
                    .into_any_element()
            }
            2 => {
                let p = *Palette::get(cx);
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(self.header(
                        "STEP 3 OF 4: EMERGENCY BACKUP",
                        "Save Your Emergency Recovery Key",
                        "This emergency key is the only way to regain access to your vault if you ever forget your master password.",
                        cx,
                    ))
                    .child(
                        div()
                            .p_4()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(p.info_border)
                            .bg(p.info_bg)
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(widgets::field_label(tr("Emergency Recovery Key"), cx))
                            .child(
                                div()
                                    .font_family(widgets::mono_font(cx))
                                    .text_lg()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.foreground)
                                    .child(self.recovery_key.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                widgets::input_action_button(
                                    "copy-key",
                                    if self.key_copied { tr("Copied!") } else { tr("Copy Key") },
                                )
                                .icon(widgets::button_icon("copy"))
                                .on_click(cx.listener(|this, _, _, cx| this.copy_key(cx))),
                            )
                            .child(
                                widgets::input_action_button("save-key", tr("Save to File..."))
                                    .icon(widgets::button_icon("folder_open"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.save_key(window, cx)
                                    })),
                            ),
                    )
                    .child(widgets::banner(
                        Tone::Warning,
                        tr("If you ever forget your master password, this recovery key is the ONLY way to restore access to your encrypted vault. Store it somewhere safe."),
                        cx,
                    ))
                    .child(
                        Checkbox::new("key-saved")
                            .checked(self.key_saved)
                            .label(tr("I have saved this recovery key in a secure offline location."))
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.key_saved = *checked;
                                cx.notify();
                            })),
                    )
                    .into_any_element()
            }
            _ => {
                let p = *Palette::get(cx);
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(self.header(
                        "STEP 4 OF 4: FINALIZE",
                        "Personalize Your Vault",
                        "Vaults help organize passwords, keys, and cards. You can create more vaults (e.g. Work, Family) anytime from the sidebar.",
                        cx,
                    ))
                    .child(widgets::field_label(tr("Vault Name"), cx))
                    .child(Input::new(&self.vault_name))
                    .when(Core::is_biometric_available(), |el| {
                        el.child(
                            div()
                                .mt_2()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_4()
                                .p_3()
                                .rounded(px(8.))
                                .border_1()
                                .border_color(p.border)
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(tr("Biometric Quick Unlock")),
                                        )
                                        .child(
                                            div().text_xs().text_color(p.muted_foreground).child(tr(
                                                "Unlock quickly with Touch ID, Windows Hello, or Fingerprint without typing your master password.",
                                            )),
                                        ),
                                )
                                .child(
                                    div().flex_none().child(
                                        Switch::new("enable-biometric")
                                            .checked(self.enable_biometric)
                                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                                this.enable_biometric = *checked;
                                                cx.notify();
                                            })),
                                    ),
                                ),
                        )
                    })
                    .into_any_element()
            }
        }
    }
}

fn strength_meter(password: &str, cx: &App) -> impl IntoElement {
    let p = Palette::get(cx);
    let score = if password.is_empty() {
        None
    } else {
        Some(svm_crypto::evaluate_password_strength(password).score)
    };
    let (filled, color, label) = match score {
        None => (0, p.border, SharedString::default()),
        Some(4) => (4, p.success, tr("Excellent - Highly secure and resilient")),
        Some(3) => (
            3,
            p.success,
            tr("Strong - Safe and reliable master password"),
        ),
        Some(2) => (
            2,
            p.warning,
            tr("Fair - Good, but can be stronger with more length"),
        ),
        Some(_) => (
            1,
            p.danger,
            tr("Weak - Use at least 8 characters with numbers & symbols"),
        ),
    };
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().flex().gap_1().children((0..4).map(|i| {
            div()
                .flex_1()
                .h(px(4.))
                .rounded_full()
                .bg(if i < filled { color } else { p.border })
        })))
        .child(div().text_xs().text_color(color).child(label))
}

impl Render for Onboarding {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.placeholder_lang != language() {
            self.placeholder_lang = language();
            self.password.update(cx, |input, cx| {
                input.set_placeholder(tr("Enter master password..."), window, cx)
            });
            self.confirm.update(cx, |input, cx| {
                input.set_placeholder(tr("Repeat master password..."), window, cx)
            });
        }
        let p = *Palette::get(cx);
        let last = self.step + 1 == STEPS.len();
        let can_continue = self.can_continue(cx);
        let step = self.render_step(cx);

        div()
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p_5()
            .bg(p.chrome)
            .child(
                div()
                    .w(px(860.))
                    .h(px(550.))
                    .flex()
                    .rounded(metrics::RADIUS_XL)
                    .overflow_hidden()
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .shadow_lg()
                    .child(self.render_rail(cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .px(px(32.))
                            .py(px(28.))
                            .child(
                                div()
                                    .id("onboarding-step")
                                    .flex_1()
                                    .min_w_0()
                                    .w_full()
                                    .overflow_y_scroll()
                                    .pr_1()
                                    .child(div().w_full().min_w_0().child(step)),
                            )
                            .when_some(self.error.clone(), |el, err| {
                                el.child(div().pt_3().child(widgets::banner(Tone::Danger, err, cx)))
                            })
                            .child(
                                div()
                                    .pt_4()
                                    .flex()
                                    .justify_between()
                                    .child(
                                        widgets::secondary_button("back", tr("Back"))
                                            .disabled(self.step == 0 || self.busy)
                                            .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
                                    )
                                    .child(
                                        widgets::primary_button(
                                            "next",
                                            if last {
                                                tr("Complete Setup & Open Vault")
                                            } else {
                                                tr("Continue")
                                            },
                                        )
                                        .loading(self.busy)
                                        .disabled(!can_continue || self.busy)
                                        .on_click(
                                            cx.listener(|this, _, window, cx| {
                                                this.next(window, cx)
                                            }),
                                        ),
                                    ),
                            ),
                    ),
            )
    }
}
