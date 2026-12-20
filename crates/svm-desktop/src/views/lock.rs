//! Lock screen: unlock with the master password or biometrics, or recover
//! access with the emergency recovery key and a new master password. Drawn as a
//! vault door that opens onto the workspace (see [`vault_door`]).

use std::time::{Duration, Instant};

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::Disableable as _;
use gpui_kit::prelude::*;
use gpui_kit::{div, px, relative, App, Context, Entity, SharedString, Window};

use super::vault_door::{self, Motion};
use crate::{
    core::Core,
    i18n::{language, tr, Language},
    state::{AppEvent, AppState},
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
    /// Whether biometric unlock is offered. Never asked for while rendering: the
    /// core does not answer until the password is checked, which froze the lock.
    biometric: bool,
    busy: bool,
    motion: Motion,
    error: Option<SharedString>,
    placeholder_lang: Language,
}

/// How often the lock screen looks whether biometric unlock can be offered.
const BIOMETRIC_CHECK: Duration = Duration::from_secs(3);

/// Only when the platform supports it *and* the user turned it on: availability
/// alone showed the button after "Biometric Unlock" was switched off in Settings.
fn offers_biometric(core: &Core) -> bool {
    Core::is_biometric_available() && core.is_biometric_enabled()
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
        cx.subscribe(&state, |this, _, event: &AppEvent, cx| {
            // Locked again before the vault could be shown.
            if matches!(event, AppEvent::Locked)
                && matches!(
                    this.motion,
                    Motion::Turning { .. } | Motion::Releasing { .. }
                )
            {
                this.motion = Motion::Still;
                cx.notify();
            }
        })
        .detach();
        input.update(cx, |input, cx| input.focus(window, cx));
        let core = state.read(cx).core.clone();
        let biometric = offers_biometric(&core);
        // The keyring may become available after the app has started.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(BIOMETRIC_CHECK).await;
            let core = core.clone();
            let offered = cx
                .background_spawn(async move { offers_biometric(&core) })
                .await;
            let alive = this.update(cx, |this, cx| {
                if this.biometric != offered {
                    this.biometric = offered;
                    cx.notify();
                }
            });
            if alive.is_err() {
                break;
            }
        })
        .detach();
        Self {
            state,
            input,
            new_password,
            confirm_password,
            recovery_mode: false,
            biometric,
            busy: false,
            motion: Motion::Still,
            error: None,
            placeholder_lang: language(),
        }
    }

    /// Turns the lock green, for [`vault_door::RELEASE`].
    pub fn release(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        self.error = None;
        self.motion = Motion::Releasing {
            since: now,
            from: self.motion.frame(now).angle,
            speed: self.motion.speed(now),
        };
        cx.notify();
    }

    /// Slides the door open over the workspace; the window drops this view after
    /// [`vault_door::OPENING`].
    pub fn open(&mut self, cx: &mut Context<Self>) {
        self.motion = Motion::Opening {
            since: Instant::now(),
        };
        cx.notify();
    }

    /// Counts the opening from now.
    pub fn restart_opening(&mut self) {
        if let Motion::Opening { since } = &mut self.motion {
            *since = Instant::now();
        }
    }

    /// Closes the door, after the vault was locked. What it covers is already gone.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.motion = Motion::Closing {
            since: Instant::now(),
        };
        cx.notify();
    }

    #[cfg(test)]
    pub fn typed(&self, cx: &App) -> SharedString {
        self.input.read(cx).value()
    }

    fn is_opening(&self) -> bool {
        matches!(
            self.motion,
            Motion::Releasing { .. } | Motion::Opening { .. }
        )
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
        if self.is_opening() {
            return;
        }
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
        if self.busy || self.is_opening() {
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
        if self.is_opening() {
            return;
        }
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
        if !cx.reduce_motion() {
            self.motion = Motion::Turning {
                since: Instant::now(),
            };
        }
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            // Unlocking runs the KDF: keep it off the UI thread.
            let result = cx.background_spawn(async move { op(core) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(()) => {
                        this.clear_inputs(window, cx);
                        // The door is already opening when the core's own event came first.
                        if !this.is_opening() {
                            this.state.update(cx, |s, cx| s.mark_unlocked(cx));
                        }
                    }
                    // Unlocked another way in the meantime, such as from the browser.
                    Err(_) if this.is_opening() => {}
                    Err(err) => {
                        let now = Instant::now();
                        this.motion = Motion::Returning {
                            since: now,
                            from: this.motion.frame(now).angle,
                        };
                        this.error = Some(if err == svm_domain::VAULT_TOO_NEW {
                            tr(svm_domain::VAULT_TOO_NEW)
                        } else {
                            failure_message
                        });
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
        let biometric = self.biometric;
        let (title, subtitle) = if self.recovery_mode {
            (
                tr("Emergency Recovery Key"),
                Some(tr(
                    "Enter your recovery key and choose a new master password.",
                )),
            )
        } else {
            (tr("Unlock Secure Vault Manager"), None)
        };

        let frame = self.motion.frame(Instant::now());
        if frame.moving {
            window.request_animation_frame();
        }
        // Recovery needs more fields: a smaller lock, higher up.
        let (center, radius) = if self.recovery_mode {
            (0.13, px(44.))
        } else {
            (0.34, px(80.))
        };

        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .children(vault_door::doors(
                frame,
                self.error.is_some(),
                center,
                radius,
                &p,
            ))
            // Kept while the door closes, unseen, so typing can start right away.
            .when(frame.panel_opacity > 0. || !self.is_opening(), |el| {
                el.child(
                    div()
                        .absolute()
                        .top(relative(center))
                        .left_0()
                        .w_full()
                        .mt(radius + px(16.))
                        .flex()
                        .justify_center()
                        .opacity(frame.panel_opacity)
                        .child(
                            div()
                                .w(px(400.))
                                .flex()
                                .flex_col()
                                .gap(px(12.))
                                .px(px(24.))
                                .py(px(18.))
                                .rounded(metrics::RADIUS_XL)
                                .border_1()
                                .border_color(p.border_strong)
                                .bg(p.surface_overlay)
                                .shadow_xl()
                                .child(
                                    div()
                                        .text_center()
                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                        .child(title),
                                )
                                .when_some(subtitle, |el, subtitle| {
                                    el.child(
                                        div()
                                            .text_center()
                                            .text_sm()
                                            .text_color(p.muted_foreground)
                                            .child(subtitle),
                                    )
                                })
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
                                                    .tooltip(tr(
                                                        "Unlock with Biometrics (Touch / Face ID)",
                                                    ))
                                                    .disabled(self.busy)
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.unlock_biometric(window, cx)
                                                    })),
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
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.submit(window, cx)
                                                })),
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
                                            cx.listener(|this, _, window, cx| {
                                                this.toggle_recovery(window, cx)
                                            }),
                                        ),
                                    ),
                                ),
                        ),
                )
            })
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
