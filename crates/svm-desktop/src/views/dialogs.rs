//! Small modal forms shared by the settings pages: password prompts,
//! type-to-confirm deletions, the recovery-key reveal and yes/no questions.
//!
//! A form collects text fields, validates them on the UI thread, then runs
//! its job (which may run a KDF) on the background executor and reports the
//! result back on the UI thread.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::component::button::ButtonVariant;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::dialog::DialogId;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, Disableable as _, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{div, px, App, Context, Entity, SharedString, Window};

use crate::{
    core::PromptRequest,
    i18n::{tr, tr_args},
    theme::{metrics, Palette},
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
                        el.child(widgets::field_label(field.label.clone(), cx))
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
                    widgets::secondary_button("form-cancel", tr("Cancel"))
                        .disabled(self.busy)
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                )
                .child(
                    if self.spec.danger {
                        widgets::danger_button("form-submit", self.spec.submit_label.clone())
                    } else {
                        widgets::primary_button("form-submit", self.spec.submit_label.clone())
                    }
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
    let answered = Rc::new(Cell::new(false));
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

/// A question of [`ask_access`] on screen.
pub struct AccessDialog {
    id: DialogId,
    answered: Rc<Cell<bool>>,
}

impl AccessDialog {
    /// Closes it if it still waits: the program that asked has given up.
    pub fn dismiss(self, window: &mut Window, cx: &mut App) {
        if !self.answered.replace(true) {
            window.close_dialog_by_id(self.id, cx);
        }
    }
}

/// The question opens by itself, so a key or click meant for something else must not
/// answer it with yes.
const ACCESS_DELAY: Duration = Duration::from_millis(700);

/// Title, question and the details to show for a request.
fn access_text(
    request: &PromptRequest,
) -> (SharedString, SharedString, Vec<(&'static str, String)>) {
    let target = request.detail("target");
    let (title, message) = match request.kind.as_str() {
        "ssh_sign" => (
            "SSH Signing Request",
            match request.detail("purpose") {
                "login" => tr("A program wants to sign in to a server with a key in your vault."),
                "git" => tr("A program wants to sign a Git commit or tag with a key in your vault."),
                "data" => tr("A program wants to sign data with a key in your vault."),
                _ => tr("A program wants to use a key in your vault, and did not say what for."),
            },
        ),
        "cli_access" => (
            "Command Line Access",
            tr("A command wants to use your vault. It will be able to read and change everything in it."),
        ),
        "purge_item" => (
            "Delete Permanently?",
            tr_args("A command wants to permanently delete \"%1\". This cannot be undone.", &[target]),
        ),
        "delete_vault" => (
            "Delete Vault?",
            tr_args("A command wants to delete the vault \"%1\" and everything in it.", &[target]),
        ),
        "mcp_run" => (
            "AI Assistant Wants to Run a Command",
            tr_args("The command will get all secrets in \"%1\". Allow it only if you understand what it does.", &[target]),
        ),
        "mcp_save" => (
            "AI Assistant Wants to Save a Login",
            tr_args("A new login \"%1\" with a generated password will be saved to your vault.", &[target]),
        ),
        _ => (
            "AI Assistant Access",
            tr("An AI assistant wants to see the names, usernames, and websites of your items, but no passwords or other secrets. This lasts until you lock the vault or close the assistant."),
        ),
    };
    let program = match request.detail("parent") {
        "" => request.detail("program").to_string(),
        parent => format!("{} ← {parent}", request.detail("program")),
    };
    let user = match request.detail("purpose") {
        "login" => request.detail("purpose_detail"),
        _ => request.detail("username"),
    };
    let rows = [
        ("Command", request.detail("command").to_string()),
        ("Folder", request.detail("cwd").to_string()),
        ("Server", request.detail("host").to_string()),
        ("Username", user.to_string()),
        ("Website", request.detail("url").to_string()),
        ("Key", request.detail("key").to_string()),
        ("Fingerprint", request.detail("fingerprint").to_string()),
        ("Program", program),
        ("Program Path", request.detail("program_path").to_string()),
    ];
    let rows = rows.into_iter().filter(|(_, value)| !value.is_empty());
    (tr(title), message, rows.collect())
}

/// Asks whether another program may use the vault. `on_answer` gets the decision and
/// whether to remember it; closing the dialog denies.
pub fn ask_access(
    window: &mut Window,
    cx: &mut App,
    request: &PromptRequest,
    on_answer: impl Fn(bool, bool, &mut App) + 'static,
) -> AccessDialog {
    let (title, message, rows) = access_text(request);
    let danger = matches!(request.kind.as_str(), "purge_item" | "delete_vault");
    let forwarded = !request.detail("forwarded").is_empty();
    let minutes = request.remember_minutes();
    let opened = Instant::now();
    let answered = Rc::new(Cell::new(false));
    let remember = Rc::new(Cell::new(false));
    let answer = {
        let (answered, remember) = (answered.clone(), remember.clone());
        Rc::new(move |approved: bool, cx: &mut App| {
            if !answered.replace(true) {
                on_answer(approved, remember.get(), cx);
            }
        })
    };
    let id = window.open_alert_dialog(cx, move |alert, _, cx| {
        let p = *Palette::get(cx);
        let (on_ok, on_cancel, on_close) = (answer.clone(), answer.clone(), answer.clone());
        let checked = remember.clone();
        let details = rows.iter().map(|(label, value)| {
            let code = *label != "Program" && *label != "Key";
            v_flex()
                .gap_0p5()
                .child(widgets::field_label(tr(label), cx))
                .child(
                    div()
                        .text_sm()
                        .whitespace_normal()
                        .when(code, |el| el.font_family(widgets::mono_font(cx)))
                        .child(value.clone()),
                )
        });
        alert
            .title(title.clone())
            .description(message.clone())
            .child(
                v_flex()
                    .id("access-details")
                    .max_h(px(300.))
                    .overflow_y_scroll()
                    .gap_2()
                    .p_3()
                    .rounded(metrics::RADIUS_MD)
                    .bg(p.field)
                    .children(details),
            )
            .when(forwarded, |el| {
                el.child(widgets::banner(
                    Tone::Warning,
                    tr("This request comes through a forwarded agent, from another computer."),
                    cx,
                ))
            })
            .when(minutes > 0, |el| {
                el.child(
                    Checkbox::new("access-remember")
                        .label(tr_args(
                            "Do not ask again for %1 minutes",
                            &[&minutes.to_string()],
                        ))
                        .checked(remember.get())
                        .on_click(move |on, window, _| {
                            checked.set(*on);
                            window.refresh();
                        }),
                )
            })
            .ok_text(tr("Allow"))
            .cancel_text(tr("Deny"))
            .ok_variant(if danger {
                ButtonVariant::Danger
            } else {
                ButtonVariant::Primary
            })
            .show_cancel(true)
            .on_ok(move |_, _, cx| {
                if opened.elapsed() < ACCESS_DELAY {
                    return false;
                }
                on_ok(true, cx);
                true
            })
            .on_cancel(move |_, _, cx| {
                on_cancel(false, cx);
                true
            })
            .on_close(move |_, _, cx| on_close(false, cx))
    });
    AccessDialog { id, answered }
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
                                widgets::secondary_button("copy-recovery", tr("Copy to Clipboard"))
                                    .on_click(move |_, window, cx| {
                                        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                                            copy_key.to_string(),
                                        ));
                                        window.push_notification(tr("Copied!"), cx);
                                    }),
                            )
                            .child(
                                widgets::primary_button("saved-recovery", tr("I Have Saved My Key"))
                                    .on_click(|_, window, cx| window.close_dialog(cx)),
                            ),
                    ),
            )
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui_kit::test]
    fn requests_of_other_programs_are_shown_and_answered_once(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::base::Root;
        use gpui_kit::test::TestWindowExt as _;

        let dir = std::env::temp_dir().join(format!("svm-ask-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let core = crate::core::Core::open_at(&dir);
        core.create_initial_vault("Test", "correct horse battery", "recovery-key")
            .expect("vault");
        let state = cx.update(|cx| {
            gpui_kit::init(cx);
            crate::theme::init(false, cx);
            crate::state::AppState::for_test(core, cx)
        });
        let window = cx.open_window(gpui_kit::size(px(1000.), px(900.)), |window, cx| {
            let view = cx.new(|_| gpui_kit::Empty);
            Root::new(view, window, cx)
        });
        cx.update_window(window.into(), |_, window, cx| {
            for kind in [
                "ssh_sign",
                "cli_access",
                "purge_item",
                "delete_vault",
                "mcp_access",
                "mcp_run",
                "mcp_save",
            ] {
                let request = PromptRequest::for_test(&format!(
                    r#"{{"request_id":"1","kind":"{kind}","program":"svm-cli","parent":"bash","command":"ls","target":"Dev","host":"example.com","forwarded":"yes","remember_minutes":10}}"#
                ));
                let answers = Rc::new(std::cell::RefCell::new(Vec::new()));
                let log = answers.clone();
                let dialog = ask_access(window, cx, &request, move |approved, remember, _| {
                    log.borrow_mut().push((approved, remember));
                });
                window.render_frame(cx);
                assert!(window.has_active_dialog(cx), "{kind}");
                // The program gave up: the question goes away without an answer.
                dialog.dismiss(window, cx);
                window.render_frame(cx);
                assert!(answers.borrow().is_empty());
            }
            state.update(cx, |s, cx| {
                s.set_preference("cli_access_enabled", svm_domain::JsonValue::Bool(true), cx);
                s.set_preference("mcp_enabled", svm_domain::JsonValue::Bool(true), cx);
            });
            crate::views::settings::SettingsView::open(
                state.clone(),
                crate::views::settings::SettingsTab::Developer,
                window,
                cx,
            );
            window.render_frame(cx);
            assert!(window.has_active_dialog(cx));
        })
        .expect("window");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
