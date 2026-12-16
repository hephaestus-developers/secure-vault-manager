//! Small modal forms shared by the settings pages: password prompts,
//! type-to-confirm deletions, the recovery-key reveal and yes/no questions.
//!
//! A form collects text fields, validates them on the UI thread, then runs
//! its job (which may run a KDF) on the background executor and reports the
//! result back on the UI thread.

use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, Disableable as _, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{div, px, App, Context, Entity, SharedString, Window};

use crate::{
    i18n::tr,
    theme::Palette,
    widgets::{self, Tone},
};

type Validate = Rc<dyn Fn(&[String]) -> Result<(), SharedString>>;
type Job = Box<dyn FnOnce() -> Result<String, String> + Send>;
type MakeJob = Rc<dyn Fn(Vec<String>) -> Job>;
type OnDone = Rc<dyn Fn(String, &mut Window, &mut App)>;
type ErrorText = Rc<dyn Fn(String) -> SharedString>;

struct FieldSpec {
    label: SharedString,
    placeholder: SharedString,
    secret: bool,
    value: String,
}

/// Describes a form; open it with [`FormSpec::open`].
pub struct FormSpec {
    title: SharedString,
    description: SharedString,
    fields: Vec<FieldSpec>,
    submit_label: SharedString,
    danger: bool,
    /// The first field must equal this text before the form can submit.
    confirm_text: Option<String>,
    validate: Validate,
    make_job: MakeJob,
    on_done: OnDone,
    error_text: ErrorText,
}

impl FormSpec {
    pub fn new(title: impl Into<SharedString>, submit_label: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            description: SharedString::default(),
            fields: Vec::new(),
            submit_label: submit_label.into(),
            danger: false,
            confirm_text: None,
            validate: Rc::new(|_| Ok(())),
            make_job: Rc::new(|_| Box::new(|| Ok(String::new()))),
            on_done: Rc::new(|_, _, _| {}),
            error_text: Rc::new(SharedString::from),
        }
    }

    pub fn description(mut self, text: impl Into<SharedString>) -> Self {
        self.description = text.into();
        self
    }

    pub fn password(mut self, label: impl Into<SharedString>) -> Self {
        self.fields.push(FieldSpec {
            label: label.into(),
            placeholder: SharedString::default(),
            secret: true,
            value: String::new(),
        });
        self
    }

    pub fn text(
        mut self,
        label: impl Into<SharedString>,
        placeholder: impl Into<SharedString>,
        value: impl Into<String>,
    ) -> Self {
        self.fields.push(FieldSpec {
            label: label.into(),
            placeholder: placeholder.into(),
            secret: false,
            value: value.into(),
        });
        self
    }

    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    /// Requires the first field to read exactly `text` (case-insensitive
    /// when `text` is upper-case only, like "RESET").
    pub fn confirm_text(mut self, text: impl Into<String>) -> Self {
        self.confirm_text = Some(text.into());
        self
    }

    pub fn validate(mut self, f: impl Fn(&[String]) -> Result<(), SharedString> + 'static) -> Self {
        self.validate = Rc::new(f);
        self
    }

    /// The work to run off the UI thread with the field values.
    pub fn job(
        mut self,
        f: impl Fn(Vec<String>) -> Result<String, String> + Clone + Send + 'static,
    ) -> Self {
        self.make_job = Rc::new(move |values| {
            let f = f.clone();
            Box::new(move || f(values))
        });
        self
    }

    /// Runs on the UI thread after the job succeeded; the dialog is closed.
    pub fn on_done(mut self, f: impl Fn(String, &mut Window, &mut App) + 'static) -> Self {
        self.on_done = Rc::new(f);
        self
    }

    /// Maps a job error to the message shown in the form.
    pub fn error_text(mut self, f: impl Fn(String) -> SharedString + 'static) -> Self {
        self.error_text = Rc::new(f);
        self
    }

    pub fn open(self, window: &mut Window, cx: &mut App) {
        let title = self.title.clone();
        let form = cx.new(|cx| FormDialog::new(self, window, cx));
        window.open_dialog(cx, move |dialog, _, _| {
            dialog
                .title(title.clone())
                .w(px(460.))
                // Enter submits through the form itself; the dialog's own
                // confirm binding must not close it first.
                .on_ok(|_, _, _| false)
                .child(form.clone())
        });
    }
}

struct FormDialog {
    spec: FormSpec,
    inputs: Vec<Entity<InputState>>,
    busy: bool,
    error: Option<SharedString>,
}

impl FormDialog {
    fn new(spec: FormSpec, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let inputs: Vec<_> = spec
            .fields
            .iter()
            .map(|field| {
                cx.new(|cx| {
                    InputState::new(window, cx)
                        .masked(field.secret)
                        .placeholder(field.placeholder.clone())
                        .default_value(field.value.clone())
                })
            })
            .collect();
        for input in &inputs {
            cx.subscribe_in(
                input,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.submit(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            )
            .detach();
        }
        if let Some(first) = inputs.first().cloned() {
            window.defer(cx, move |window, cx| {
                first.update(cx, |input, cx| input.focus(window, cx))
            });
        }
        Self {
            spec,
            inputs,
            busy: false,
            error: None,
        }
    }

    fn values(&self, cx: &App) -> Vec<String> {
        self.inputs
            .iter()
            .map(|input| input.read(cx).value().to_string())
            .collect()
    }

    fn confirmed(&self, cx: &App) -> bool {
        let Some(expected) = &self.spec.confirm_text else {
            return true;
        };
        let typed = self
            .inputs
            .first()
            .map(|i| i.read(cx).value().to_string())
            .unwrap_or_default();
        if expected.chars().all(|c| !c.is_lowercase()) {
            typed.trim().to_uppercase() == *expected
        } else {
            typed == *expected
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.confirmed(cx) {
            return;
        }
        let values = self.values(cx);
        if let Err(err) = (self.spec.validate)(&values) {
            self.error = Some(err);
            cx.notify();
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let job = (self.spec.make_job)(values);
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_spawn(async move { job() }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(value) => {
                        let on_done = this.spec.on_done.clone();
                        window.close_dialog(cx);
                        on_done(value, window, cx);
                    }
                    Err(err) => {
                        this.error = Some((this.spec.error_text)(err));
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }
}

impl Render for FormDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::get(cx);
        let can_submit = !self.busy && self.confirmed(cx);
        let mut body = v_flex().gap_3();
        if !self.spec.description.is_empty() {
            body = body.child(
                div()
                    .text_sm()
                    .text_color(p.muted_foreground)
                    .child(self.spec.description.clone()),
            );
        }
        for (field, input) in self.spec.fields.iter().zip(&self.inputs) {
            body = body.child(
                v_flex()
                    .gap_1()
                    .when(!field.label.is_empty(), |el| {
                        el.child(widgets::caption(field.label.clone(), cx))
                    })
                    .child(
                        Input::new(input)
                            .when(field.secret, |el| el.mask_toggle())
                            .disabled(self.busy),
                    ),
            );
        }
        body.when_some(self.error.clone(), |el, err| {
            el.child(widgets::banner(Tone::Danger, err, cx))
        })
        .child(
            h_flex()
                .justify_end()
                .gap_2()
                .pt_1()
                .child(
                    Button::new("form-cancel")
                        .ghost()
                        .label(tr("Cancel"))
                        .disabled(self.busy)
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                )
                .child(
                    Button::new("form-submit")
                        .with_variant(if self.spec.danger {
                            ButtonVariant::Danger
                        } else {
                            ButtonVariant::Primary
                        })
                        .label(self.spec.submit_label.clone())
                        .loading(self.busy)
                        .disabled(!can_submit)
                        .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                ),
        )
    }
}

/// A yes/no question for [`ask`].
pub struct Question {
    pub title: SharedString,
    pub message: SharedString,
    pub ok: SharedString,
    pub cancel: SharedString,
    /// Styles the confirm button as destructive.
    pub danger: bool,
}

/// Asks a yes/no question; `on_answer` receives the choice (closing the
/// dialog counts as "no").
pub fn ask(
    window: &mut Window,
    cx: &mut App,
    question: Question,
    on_answer: impl Fn(bool, &mut Window, &mut App) + 'static,
) {
    let Question {
        title,
        message,
        ok: ok_label,
        cancel: cancel_label,
        danger,
    } = question;
    let on_answer = Rc::new(on_answer);
    let answered = Rc::new(std::cell::Cell::new(false));
    window.open_alert_dialog(cx, move |alert, _, _| {
        let (on_ok, on_cancel, on_close) =
            (on_answer.clone(), on_answer.clone(), on_answer.clone());
        let (a1, a2, a3) = (answered.clone(), answered.clone(), answered.clone());
        alert
            .title(title.clone())
            .description(message.clone())
            .ok_text(ok_label.clone())
            .cancel_text(cancel_label.clone())
            .ok_variant(if danger {
                ButtonVariant::Danger
            } else {
                ButtonVariant::Primary
            })
            .show_cancel(true)
            .on_ok(move |_, window, cx| {
                if !a1.replace(true) {
                    on_ok(true, window, cx);
                }
                true
            })
            .on_cancel(move |_, window, cx| {
                if !a2.replace(true) {
                    on_cancel(false, window, cx);
                }
                true
            })
            .on_close(move |_, window, cx| {
                if !a3.replace(true) {
                    on_close(false, window, cx);
                }
            })
    });
}

/// Shows a newly generated recovery key with a copy button.
pub fn show_recovery_key(key: String, window: &mut Window, cx: &mut App) {
    let key: SharedString = key.into();
    window.open_dialog(cx, move |dialog, _, cx| {
        let p = Palette::get(cx);
        let copy_key = key.clone();
        dialog
            .title(tr("Your New Emergency Recovery Key"))
            .w(px(480.))
            .child(
                v_flex()
                    .gap_3()
                    .child(widgets::banner(
                        Tone::Warning,
                        tr("Write this key down and store it offline. It is the only way to recover your vault if you forget your master password."),
                        cx,
                    ))
                    .child(
                        div()
                            .p_3()
                            .rounded(px(6.))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.field)
                            .text_center()
                            .text_lg()
                            .font_family(widgets::mono_font(cx))
                            .child(key.clone()),
                    )
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("copy-recovery")
                                    .outline()
                                    .label(tr("Copy to Clipboard"))
                                    .on_click(move |_, window, cx| {
                                        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                                            copy_key.to_string(),
                                        ));
                                        window.push_notification(tr("Copied!"), cx);
                                    }),
                            )
                            .child(
                                Button::new("saved-recovery")
                                    .primary()
                                    .label(tr("I Have Saved My Key"))
                                    .on_click(|_, window, cx| window.close_dialog(cx)),
                            ),
                    ),
            )
    });
}
