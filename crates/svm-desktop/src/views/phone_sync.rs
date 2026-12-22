//! Syncing with a phone on the same network: the QR code it scans, the question whether it
//! may have the vault, and how it went.

use futures::channel::mpsc::UnboundedReceiver;
use futures::StreamExt as _;
use gpui_kit::component::{h_flex, spinner::Spinner, v_flex, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    div, px, AnyElement, App, Context, Entity, SharedString, Subscription, Task, Window,
};
use qrcodegen::{QrCode, QrCodeEcc};

use super::wifi_qr::render_code;
use crate::{
    core::SyncCounts,
    i18n::{tr, tr_args},
    lan::{LanStep, LanSync},
    state::{AppEvent, AppState},
    theme::Palette,
    widgets::{self, Tone},
};

pub fn open(state: Entity<AppState>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| PhoneSync::new(state, window, cx));
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .title(tr("Sync with a Phone"))
            .w(px(440.))
            // A click beside it must not end a sync.
            .overlay_closable(false)
            .child(view.clone())
    });
}

enum Stage {
    Code(QrCode),
    Asking { name: SharedString, code: String },
    Sending,
    Reviewing,
    Done(SyncCounts),
    Failed(SharedString),
}

struct PhoneSync {
    state: Entity<AppState>,
    stage: Stage,
    /// Ends when dropped, as when the dialog is closed.
    sync: Option<LanSync>,
    _steps: Option<Task<()>>,
    _lock: Subscription,
}

impl PhoneSync {
    fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let lock = cx.subscribe_in(&state, window, |this, _, event: &AppEvent, window, cx| {
            if let AppEvent::Locked = event {
                this.sync = None;
                this.stage = Stage::Failed(tr("The sync was cancelled."));
                window.close_all_dialogs(cx);
            }
        });
        let mut this = Self {
            state,
            stage: Stage::Sending,
            sync: None,
            _steps: None,
            _lock: lock,
        };
        this.start(cx);
        this
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        let started = LanSync::start(self.state.read(cx).core.clone());
        self.follow(started, cx);
    }

    fn follow(
        &mut self,
        started: Result<(LanSync, UnboundedReceiver<LanStep>), String>,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        let (sync, mut steps) = match started {
            Ok(started) => started,
            Err(err) => {
                self.stage = Stage::Failed(tr(&err));
                return;
            }
        };
        self.stage = match QrCode::encode_text(&sync.ticket, QrCodeEcc::Medium) {
            Ok(code) => Stage::Code(code),
            Err(err) => Stage::Failed(err.to_string().into()),
        };
        self.sync = Some(sync);
        self._steps = Some(cx.spawn(async move |this, cx| {
            while let Some(step) = steps.next().await {
                if this.update(cx, |this, cx| this.take(step, cx)).is_err() {
                    break;
                }
            }
        }));
    }

    fn take(&mut self, step: LanStep, cx: &mut Context<Self>) {
        self.stage = match step {
            LanStep::Connected { name, code } => Stage::Asking {
                name: if name.is_empty() {
                    tr("Phone")
                } else {
                    name.into()
                },
                code,
            },
            LanStep::Sent => Stage::Reviewing,
            LanStep::Finished(result) => {
                self.sync = None;
                match result {
                    Ok(counts) => Stage::Done(counts),
                    Err(err) => Stage::Failed(tr(&err)),
                }
            }
        };
        cx.notify();
    }

    fn allow(&mut self, cx: &mut Context<Self>) {
        if let Some(sync) = &self.sync {
            sync.answer(true);
            self.stage = Stage::Sending;
            cx.notify();
        }
    }

    fn refuse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(sync) = &self.sync {
            sync.answer(false);
        }
        window.close_dialog(cx);
    }

    fn render_stage(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = *Palette::get(cx);
        let hint = |text: SharedString| {
            div()
                .text_sm()
                .text_center()
                .text_color(p.muted_foreground)
                .child(text)
        };
        let waiting = |text: SharedString, detail: SharedString| {
            v_flex()
                .gap_3()
                .py_6()
                .items_center()
                .child(Spinner::new())
                .child(div().text_center().child(text))
                .child(hint(detail))
                .into_any_element()
        };
        match &self.stage {
            Stage::Code(code) => v_flex()
                .gap_3()
                .items_center()
                .child(render_code(code))
                .child(hint(tr("In the app on your phone, open Sync and choose Scan the Computer's Code. Both devices must be on the same network.")))
                .child(hint(tr("The code works once, for two minutes.")))
                .into_any_element(),
            Stage::Asking { name, code } => v_flex()
                .gap_3()
                .items_center()
                .child(
                    div()
                        .text_center()
                        .child(tr_args("%1 wants to sync with this vault.", &[name])),
                )
                .child(
                    div()
                        .py_2()
                        .text_size(px(36.))
                        .font_family(widgets::mono_font(cx))
                        .child(spaced(code)),
                )
                .child(widgets::banner(
                    Tone::Warning,
                    tr("Allow only if your phone shows the same number. The phone gets every item in this vault."),
                    cx,
                ))
                .into_any_element(),
            Stage::Sending => waiting(tr("Sending the vault to the phone..."), "".into()),
            Stage::Reviewing => waiting(
                tr("Continue on your phone"),
                tr("Look through the changes there and choose Sync."),
            ),
            Stage::Done(counts) => v_flex()
                .gap_2()
                .py_4()
                .items_center()
                .child(div().text_center().child(if counts.received == 0 {
                    tr("Your phone is in sync. Nothing changed on this computer.")
                } else {
                    tr_args(
                        "Your phone is in sync. %1 items changed on this computer.",
                        &[&counts.received.to_string()],
                    )
                }))
                .child(hint(tr("Attachments and edit history are not synced.")))
                .into_any_element(),
            Stage::Failed(reason) => v_flex()
                .gap_3()
                .child(widgets::banner(Tone::Warning, reason.clone(), cx))
                .child(hint(tr("If the phone cannot connect, check that both devices are on the same Wi-Fi and that the firewall of this computer lets the app accept connections.")))
                .into_any_element(),
        }
    }
}

/// `123456` as `123 456`, easier to compare.
fn spaced(code: &str) -> String {
    match code.split_at_checked(3) {
        Some((start, end)) => format!("{start} {end}"),
        None => code.to_string(),
    }
}

impl Render for PhoneSync {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let close = |label: &str| {
            widgets::secondary_button("phone-sync-close", tr(label))
                .on_click(|_, window, cx| window.close_dialog(cx))
        };
        let buttons = h_flex().justify_end().gap_2();
        let buttons = match &self.stage {
            Stage::Asking { .. } => buttons
                .child(
                    widgets::secondary_button("phone-sync-refuse", tr("Refuse"))
                        .on_click(cx.listener(|this, _, window, cx| this.refuse(window, cx))),
                )
                .child(
                    widgets::primary_button("phone-sync-allow", tr("Allow"))
                        .on_click(cx.listener(|this, _, _, cx| this.allow(cx))),
                ),
            Stage::Done(_) => buttons.child(
                widgets::primary_button("phone-sync-done", tr("Close"))
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            ),
            Stage::Failed(_) => buttons.child(close("Close")).child(
                widgets::primary_button("phone-sync-again", tr("Show a New Code"))
                    .on_click(cx.listener(|this, _, _, cx| this.start(cx))),
            ),
            _ => buttons.child(close("Cancel")),
        };
        v_flex().gap_4().child(self.render_stage(cx)).child(buttons)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Core;
    use crate::lan::tests::{phone, start_here};
    use std::time::{Duration, Instant};
    use svm_lan::Message;

    #[gpui_kit::test]
    fn the_dialog_follows_the_phone(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::base::Root;
        use gpui_kit::test::TestWindowExt as _;

        let dir =
            std::env::temp_dir().join(format!("svm-phone-ui-{}", svm_crypto::generate_uuid_v4()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let core = Core::open_at(&dir);
        core.create_initial_vault("Personal", "correct horse battery", "recovery-key")
            .expect("vault");
        let state = cx.update(|cx| {
            gpui_kit::init(cx);
            crate::theme::init(false, cx);
            AppState::for_test(core.clone(), cx)
        });
        let mut view = None;
        let window = cx.open_window(gpui_kit::size(px(500.), px(700.)), |window, cx| {
            let sync = cx.new(|cx| PhoneSync::new(state.clone(), window, cx));
            view = Some(sync.clone());
            Root::new(sync, window, cx)
        });
        let view = view.expect("view");
        cx.executor().allow_parking();
        // The steps come from another thread.
        let wait = |cx: &mut gpui_kit::TestAppContext, is: fn(&Stage) -> bool| {
            let started = Instant::now();
            while !view.read_with(cx, |view, _| is(&view.stage)) {
                assert!(started.elapsed() < Duration::from_secs(20), "stuck");
                std::thread::sleep(Duration::from_millis(20));
                cx.run_until_parked();
            }
            cx.update_window(window.into(), |_, window, cx| window.render_frame(cx))
                .expect("window");
        };
        let show = |cx: &mut gpui_kit::TestAppContext| {
            let started = start_here(core.clone());
            let peer = view.update(cx, |view, cx| {
                view.follow(Ok(started), cx);
                assert!(matches!(view.stage, Stage::Code(_)));
                phone(view.sync.as_ref().expect("sync"))
            });
            wait(cx, |stage| matches!(stage, Stage::Asking { .. }));
            peer
        };

        let mut peer = show(cx);
        view.update(cx, |view, cx| view.allow(cx));
        let Ok(Message::File(file)) = peer.receive(Duration::from_secs(20)) else {
            panic!("no vault");
        };
        wait(cx, |stage| matches!(stage, Stage::Reviewing));
        peer.send(&Message::File(file)).expect("send");
        assert_eq!(peer.receive(Duration::from_secs(20)), Ok(Message::Done));
        wait(cx, |stage| matches!(stage, Stage::Done(_)));

        let mut peer = show(cx);
        cx.update(|cx| state.update(cx, |state, cx| state.lock(cx)));
        wait(cx, |stage| matches!(stage, Stage::Failed(_)));
        assert!(peer.receive(Duration::from_secs(20)).is_err());
        assert_eq!(spaced("012345"), "012 345");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
