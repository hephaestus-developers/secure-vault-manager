//! The QR code phones scan to join a saved Wi-Fi network.
//!
//! Whoever scans it gets the password, so the code is shown only on request and
//! for a limited time, and is painted directly rather than kept as an image.

use std::time::Duration;

use gpui_kit::component::{h_flex, v_flex, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    div, fill, point, px, size, AnyElement, App, Bounds, Context, Entity, Hsla, SharedString,
    Subscription, Task, Window,
};
use qrcodegen::{QrCode, QrCodeEcc};
use svm_domain::{VaultItem, WifiQrError};

use crate::{
    i18n::tr,
    state::{AppEvent, AppState},
    theme::Palette,
    widgets::{self, Tone},
};

/// How long the code stays visible.
const SHOWN_DURATION: Duration = Duration::from_secs(60);

/// Side of the painted code, quiet zone included.
const CODE_SIZE: f32 = 280.;

/// Light modules required around a code for it to be readable.
const QUIET_ZONE: i32 = 4;

pub fn open(state: Entity<AppState>, item_id: String, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| WifiQrView::new(state, item_id, window, cx));
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .title(tr("Wi-Fi QR Code"))
            .w(px(400.))
            .child(view.clone())
    });
}

fn encode(item: &VaultItem) -> Result<QrCode, SharedString> {
    let mut text = item.wifi_qr_text().map_err(|err| {
        tr(match err {
            WifiQrError::NotWifi => "This item is not a Wi-Fi network.",
            WifiQrError::NoName => "Enter the network name first.",
            WifiQrError::NoPassword => {
                "This network is secured. Enter its password, or choose No Security."
            }
            WifiQrError::Enterprise => {
                "Enterprise networks need an account and sign-in settings that a QR code cannot hold. Set them up on the phone."
            }
        })
    })?;
    let code = QrCode::encode_text(&text, QrCodeEcc::Medium);
    svm_crypto::zeroize_string(&mut text);
    code.map_err(|_| tr("The network name and password are too long for a QR code."))
}

struct WifiQrView {
    state: Entity<AppState>,
    item_id: String,
    name: SharedString,
    /// The code, why there is none, or `None` once its time is up.
    code: Option<Result<QrCode, SharedString>>,
    _hide: Option<Task<()>>,
    _lock: Subscription,
}

impl WifiQrView {
    fn new(
        state: Entity<AppState>,
        item_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let lock = cx.subscribe_in(&state, window, |this, _, event: &AppEvent, window, cx| {
            if let AppEvent::Locked = event {
                this.hide(cx);
                window.close_all_dialogs(cx);
            }
        });
        let mut this = Self {
            state,
            item_id,
            name: SharedString::default(),
            code: None,
            _hide: None,
            _lock: lock,
        };
        this.show(cx);
        this
    }

    /// Reads the item and shows its code for [`SHOWN_DURATION`].
    fn show(&mut self, cx: &mut Context<Self>) {
        let core = self.state.read(cx).core.clone();
        self.code = Some(match core.get_item(&self.item_id) {
            Ok(item) => {
                self.name = item.wifi_ssid.clone().into();
                encode(&item)
            }
            Err(err) => Err(err.into()),
        });
        self._hide = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SHOWN_DURATION).await;
            let _ = this.update(cx, |this, cx| {
                // An explanation holds nothing secret.
                if let Some(Ok(_)) = this.code {
                    this.hide(cx);
                }
            });
        }));
        cx.notify();
    }

    fn hide(&mut self, cx: &mut Context<Self>) {
        self.code = None;
        cx.notify();
    }
}

/// Runs of dark modules as `(x, y, length)`.
fn dark_runs(code: &QrCode) -> Vec<(i32, i32, i32)> {
    let mut runs = Vec::new();
    for y in 0..code.size() {
        let mut x = 0;
        while x < code.size() {
            let start = x;
            while code.get_module(x, y) {
                x += 1;
            }
            if x > start {
                runs.push((start, y, x - start));
            }
            x += 1;
        }
    }
    runs
}

/// Dark on white in every theme: many cameras do not read inverted codes.
pub(super) fn render_code(code: &QrCode) -> impl IntoElement {
    let modules = code.size() + 2 * QUIET_ZONE;
    let runs = dark_runs(code);
    gpui_kit::canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            window.paint_quad(fill(bounds, Hsla::white()));
            // Whole device pixels per module keep the edges sharp.
            let scale = window.scale_factor();
            let module = (CODE_SIZE * scale / modules as f32).floor().max(1.) / scale;
            let margin = (CODE_SIZE - module * modules as f32) / 2.;
            let margin = (margin * scale).floor() / scale;
            let at = |n: i32| px(margin + module * (n + QUIET_ZONE) as f32);
            for (x, y, length) in runs {
                let origin = bounds.origin + point(at(x), at(y));
                let area = size(px(module * length as f32), px(module));
                window.paint_quad(fill(Bounds::new(origin, area), Hsla::black()));
            }
        },
    )
    .size(px(CODE_SIZE))
    .flex_none()
}

impl Render for WifiQrView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *Palette::get(cx);
        let hint = |text: SharedString| {
            div()
                .text_sm()
                .text_center()
                .text_color(p.muted_foreground)
                .child(text)
        };
        let body: AnyElement = match &self.code {
            Some(Ok(code)) => v_flex()
                .gap_3()
                .items_center()
                .child(render_code(code))
                .child(div().text_center().child(self.name.clone()))
                .child(hint(tr(
                    "Scan this code with the phone's camera to join the network.",
                )))
                .child(widgets::banner(
                    Tone::Warning,
                    tr("Anyone who scans this code gets the Wi-Fi password. It is hidden after one minute."),
                    cx,
                ))
                .into_any_element(),
            Some(Err(reason)) => {
                widgets::banner(Tone::Warning, reason.clone(), cx).into_any_element()
            }
            None => hint(tr("The QR code is hidden.")).into_any_element(),
        };
        v_flex().gap_4().child(body).child(
            h_flex()
                .justify_end()
                .gap_2()
                .when(self.code.is_none(), |el| {
                    el.child(
                        widgets::secondary_button("show-qr-again", tr("Show Again"))
                            .on_click(cx.listener(|this, _, _, cx| this.show(cx))),
                    )
                })
                .child(
                    widgets::primary_button("close-qr", tr("Close"))
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use svm_domain::Category;

    #[test]
    fn painted_codes_scan_back_to_the_network() {
        let item = VaultItem {
            category: Category::Wifi,
            wifi_ssid: "Cà phê; 5G".into(),
            password: r#"p@ss\w:rd"#.into(),
            wifi_hidden: true,
            ..Default::default()
        };
        let code = encode(&item).expect("code");
        const SCALE: i32 = 4;
        let side = (code.size() + 2 * QUIET_ZONE) * SCALE;
        let mut pixels = vec![255u8; (side * side) as usize];
        for (x, y, length) in dark_runs(&code) {
            for row in 0..SCALE {
                let start = ((y + QUIET_ZONE) * SCALE + row) * side + (x + QUIET_ZONE) * SCALE;
                pixels[start as usize..(start + length * SCALE) as usize].fill(0);
            }
        }
        let read = svm_totp::decode_qr_luma(&pixels, side as u32, side as u32).expect("readable");
        assert_eq!(read, item.wifi_qr_text().unwrap());
    }

    #[gpui_kit::test]
    fn the_code_hides_after_a_while_and_on_locking(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::base::Root;
        use gpui_kit::test::TestWindowExt as _;

        let dir = std::env::temp_dir().join(format!("svm-qr-{}", svm_crypto::generate_uuid_v4()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let core = crate::core::Core::open_at(&dir);
        core.create_initial_vault("Test", "correct horse battery", "recovery-key")
            .expect("vault");
        let id = core
            .upsert_item(&VaultItem {
                title: "Home".into(),
                category: Category::Wifi,
                wifi_ssid: "Home".into(),
                password: "secret-pw".into(),
                ..Default::default()
            })
            .expect("item");
        let state = cx.update(|cx| {
            gpui_kit::init(cx);
            crate::theme::init(false, cx);
            AppState::for_test(core, cx)
        });
        let mut view = None;
        let window = cx.open_window(size(px(500.), px(700.)), |window, cx| {
            let qr = cx.new(|cx| WifiQrView::new(state.clone(), id, window, cx));
            view = Some(qr.clone());
            Root::new(qr, window, cx)
        });
        let view = view.expect("view");
        let shown = |cx: &mut gpui_kit::TestAppContext| {
            cx.update(|cx| matches!(view.read(cx).code, Some(Ok(_))))
        };
        cx.update_window(window.into(), |_, window, cx| window.render_frame(cx))
            .expect("window");
        assert!(shown(cx));
        cx.executor().advance_clock(SHOWN_DURATION);
        cx.run_until_parked();
        assert!(!shown(cx));

        cx.update(|cx| view.update(cx, |this, cx| this.show(cx)));
        assert!(shown(cx));
        cx.update(|cx| state.update(cx, |s, cx| s.lock(cx)));
        cx.run_until_parked();
        assert!(!shown(cx));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
