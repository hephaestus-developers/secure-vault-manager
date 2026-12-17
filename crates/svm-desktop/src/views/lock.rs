//! Lock screen: unlock with the master password or biometrics, or recover
//! access with the emergency recovery key and a new master password.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::Disableable as _;
use gpui_kit::prelude::*;
use gpui_kit::{div, px, App, Context, Entity, SharedString, Window};

use crate::{
    core::Core,
    i18n::{language, tr, Language},
    state::AppState,
    theme::{metrics, Palette},
    widgets::{self, Tone},
};

pub struct LockScreen {
    state: Entity<AppState>,
    /// Master password, or the recovery key in recovery mode.
    input: Entity<InputState>,
    new_password: Entity<InputState>,
    confirm_password: Entity<InputState>,
    recovery_mode: bool,
    busy: bool,
    error: Option<SharedString>,
    placeholder_lang: Language,
}

impl LockScreen {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(tr("Master password..."))
        });
        let new_password = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(tr("Enter master password..."))
        });
        let confirm_password = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(tr("Repeat master password..."))
        });
        for entity in [&input, &new_password, &confirm_password] {
            cx.subscribe_in(entity, window, |this, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.submit(window, cx);
                }
            })
            .detach();
        }
        input.update(cx, |input, cx| input.focus(window, cx));
        Self {
            state,
            input,
            new_password,
            confirm_password,
            recovery_mode: false,
            busy: false,
            error: None,
            placeholder_lang: language(),
        }
    }

    fn primary_placeholder(&self) -> SharedString {
        if self.recovery_mode {
            "XXXX-XXXX-XXXX-XXXX-XXXX-XXXX".into()
        } else {
            tr("Master password...")
        }
    }

    fn clear_inputs(&self, window: &mut Window, cx: &mut App) {
        for entity in [&self.input, &self.new_password, &self.confirm_password] {
            entity.update(cx, |input, cx| input.set_value("", window, cx));
        }
    }

    fn toggle_recovery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.recovery_mode = !self.recovery_mode;
        self.error = None;
        self.clear_inputs(window, cx);
        let masked = !self.recovery_mode;
        let placeholder = self.primary_placeholder();
        self.input.update(cx, |input, cx| {
            input.set_masked(masked, window, cx);
            input.set_placeholder(placeholder, window, cx);
            input.focus(window, cx);
        });
        cx.notify();
    }

    fn validate_recovery(&self, key: &str, cx: &App) -> Result<String, SharedString> {
        if key.is_empty() {
            return Err(tr("Please enter your Emergency Recovery Key."));
        }
        let new_pw = self.new_password.read(cx).value().to_string();
        if new_pw.is_empty() {
            return Err(tr("New master password cannot be empty."));
        }
        if new_pw.chars().count() < 8 {
            return Err(tr("Master password must be at least 8 characters."));
        }
        if new_pw != self.confirm_password.read(cx).value() {
            return Err(tr("Passwords do not match."));
        }
        Ok(new_pw)
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let raw = self.input.read(cx).value().to_string();
        let (core, vault) = {
            let s = self.state.read(cx);
            (s.core.clone(), s.primary_vault_id())
        };
        if self.recovery_mode {
            let key = normalize_recovery_key(&raw);
            match self.validate_recovery(&key, cx) {
                Ok(new_pw) => self.run_unlock(
                    window,
                    cx,
                    core,
                    tr("Invalid Recovery Key. Please check and try again."),
                    move |core: Core| core.unlock_with_recovery(&key, &new_pw),
                ),
                Err(err) => {
                    self.error = Some(err);
                    cx.notify();
                }
            }
        } else if raw.is_empty() {
            self.error = Some(tr("Please enter your master password."));
            cx.notify();
        } else {
            self.run_unlock(
                window,
                cx,
                core,
                tr("Incorrect master password. Please try again."),
                move |core: Core| core.unlock(&vault, &raw),
            );
        }
    }

    fn unlock_biometric(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let core = self.state.read(cx).core.clone();
        self.run_unlock(
            window,
            cx,
            core,
            tr("Biometric authentication failed or was cancelled. Please try again."),
            |core: Core| core.unlock_biometric(),
        );
    }

    fn run_unlock(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        core: Core,
        failure_message: SharedString,
        op: impl FnOnce(Core) -> Result<(), String> + Send + 'static,
    ) {
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            // Unlocking runs the KDF: keep it off the UI thread.
            let result = cx.background_spawn(async move { op(core) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(()) => {
                        this.clear_inputs(window, cx);
                        this.state.update(cx, |s, cx| s.mark_unlocked(cx));
                    }
                    Err(_) => {
                        this.error = Some(failure_message);
                        this.input.update(cx, |input, cx| {
                            input.set_value("", window, cx);
                            input.focus(window, cx);
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

/// Normalises a typed recovery key: strips
/// separators, accepts an optional `SVM` prefix, and regroups the 24-character
/// key as `XXXX-…` (16-character legacy keys become `SVM-XXXX-…`). Anything
/// else is passed through trimmed and upper-cased for the core to reject.
fn normalize_recovery_key(raw: &str) -> String {
    let upper = raw.trim().to_uppercase();
    let clean: String = upper.chars().filter(|c| c.is_alphanumeric()).collect();
    let body = match clean.strip_prefix("SVM") {
        Some(rest) if clean.len() == 19 || clean.len() == 27 => rest,
        _ => clean.as_str(),
    };
    let group = |s: &str| {
        s.as_bytes()
            .chunks(4)
            .map(|c| String::from_utf8_lossy(c).into_owned())
            .collect::<Vec<_>>()
            .join("-")
    };
    match body.len() {
        24 if body.is_ascii() => group(body),
        16 if body.is_ascii() => format!("SVM-{}", group(body)),
        _ => upper,
    }
}

impl Render for LockScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.placeholder_lang != language() {
            self.placeholder_lang = language();
            let placeholder = self.primary_placeholder();
            self.input.update(cx, |input, cx| {
                input.set_placeholder(placeholder, window, cx)
            });
            self.new_password.update(cx, |input, cx| {
                input.set_placeholder(tr("Enter master password..."), window, cx)
            });
            self.confirm_password.update(cx, |input, cx| {
                input.set_placeholder(tr("Repeat master password..."), window, cx)
            });
        }

        let p = *Palette::get(cx);
        // Offer biometrics only when the platform supports it *and* the user
        // turned it on: availability alone showed the button after
        // "Biometric Unlock" was switched off in Settings.
        let biometric =
            Core::is_biometric_available() && self.state.read(cx).core.is_biometric_enabled();
        let (title, subtitle) = if self.recovery_mode {
            (
                tr("Emergency Recovery Key"),
                tr("Enter your recovery key and choose a new master password."),
            )
        } else {
            (
                tr("Unlock Secure Vault Manager"),
                tr("Enter your master password to decrypt your vaults"),
            )
        };

        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p_5()
            .bg(p.chrome)
            .child(
                div()
                    .w(px(440.))
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .px(px(32.))
                    .py(px(28.))
                    .rounded(metrics::RADIUS_XL)
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .shadow_lg()
                    .child(
                        div()
                            .flex()
                            .justify_center()
                            .child(widgets::app_logo(px(56.), cx)),
                    )
                    .child(
                        div()
                            .text_center()
                            .text_lg()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_center()
                            .text_sm()
                            .text_color(p.muted_foreground)
                            .child(subtitle),
                    )
                    .child(
                        Input::new(&self.input)
                            .when(!self.recovery_mode, |el| el.mask_toggle())
                            .disabled(self.busy),
                    )
                    .when(self.recovery_mode, |el| {
                        el.child(widgets::field_label(tr("New Master Password"), cx))
                            .child(
                                Input::new(&self.new_password)
                                    .mask_toggle()
                                    .disabled(self.busy),
                            )
                            .child(
                                Input::new(&self.confirm_password)
                                    .mask_toggle()
                                    .disabled(self.busy),
                            )
                    })
                    .when_some(self.error.clone(), |el, err| {
                        el.child(widgets::banner(Tone::Danger, err, cx))
                    })
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .when(biometric && !self.recovery_mode, |el| {
                                el.child(
                                    div().flex_1().min_w_0().child(
                                        widgets::secondary_button(
                                            "unlock-biometric",
                                            tr("Biometrics"),
                                        )
                                        .w_full()
                                        .icon(widgets::button_icon("shield_check"))
                                        .tooltip(tr("Unlock with Biometrics (Touch / Face ID)"))
                                        .disabled(self.busy)
                                        .on_click(
                                            cx.listener(|this, _, window, cx| {
                                                this.unlock_biometric(window, cx)
                                            }),
                                        ),
                                    ),
                                )
                            })
                            .child(
                                div().flex_1().min_w_0().child(
                                    widgets::primary_button(
                                        "unlock",
                                        if self.recovery_mode {
                                            tr("Restore & Unlock Vault")
                                        } else {
                                            tr("Unlock Vault")
                                        },
                                    )
                                    .w_full()
                                    .loading(self.busy)
                                    .on_click(
                                        cx.listener(|this, _, window, cx| this.submit(window, cx)),
                                    ),
                                ),
                            ),
                    )
                    .child(
                        div().flex().justify_center().child(
                            widgets::link_button(
                                "toggle-recovery",
                                if self.recovery_mode {
                                    tr("Back")
                                } else {
                                    tr("Forgot password? Use Recovery Key")
                                },
                            )
                            .on_click(
                                cx.listener(|this, _, window, cx| this.toggle_recovery(window, cx)),
                            ),
                        ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::normalize_recovery_key;

    #[test]
    fn recovery_key_is_normalized() {
        assert_eq!(
            normalize_recovery_key("abcd efgh-jkmn pqrs-tuvw xyz2"),
            "ABCD-EFGH-JKMN-PQRS-TUVW-XYZ2"
        );
        assert_eq!(
            normalize_recovery_key("svm-ABCD-EFGH-JKMN-PQRS-TUVW-XYZ2"),
            "ABCD-EFGH-JKMN-PQRS-TUVW-XYZ2"
        );
        assert_eq!(
            normalize_recovery_key("abcdefghjkmnpqrs"),
            "SVM-ABCD-EFGH-JKMN-PQRS"
        );
        assert_eq!(normalize_recovery_key(" short "), "SHORT");
    }
}
