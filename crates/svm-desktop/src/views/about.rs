//! About and Keyboard Shortcuts dialogs.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{div, px, App, FontWeight, SharedString, Window};

use crate::{i18n::tr, theme::Palette, widgets};

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

fn author() -> &'static str {
    // "Name <email>" → "Name".
    env!("CARGO_PKG_AUTHORS")
        .split(':')
        .next()
        .unwrap_or_default()
        .split('<')
        .next()
        .unwrap_or_default()
        .trim()
}

pub fn open_about(window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, |dialog, _, cx| {
        let p = *Palette::get(cx);
        let version = format!("v{}", env!("CARGO_PKG_VERSION"));
        let info = |label: SharedString, value: SharedString| {
            h_flex()
                .gap_3()
                .py_1()
                .items_center()
                .text_sm()
                .child(
                    div()
                        .w(px(110.))
                        .flex_none()
                        .text_color(p.muted_foreground)
                        .child(label),
                )
                .child(div().flex_1().min_w_0().truncate().child(value))
        };
        let feature = |icon: &str, text: SharedString| {
            h_flex()
                .flex_1()
                .min_w_0()
                .gap_2()
                .px_3()
                .py_2()
                .rounded(px(6.))
                .border_1()
                .border_color(p.border)
                .bg(p.field)
                .items_center()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .child(widgets::icon(icon, px(14.), p.info))
                .child(div().flex_1().min_w_0().truncate().child(text))
        };
        dialog
            .title(tr("About Secure Vault Manager"))
            .w(px(540.))
            .child(
                v_flex()
                    .gap_4()
                    .child(
                        v_flex()
                            .items_center()
                            .gap_2()
                            .py_3()
                            .px_4()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.field)
                            .child(widgets::app_logo(px(52.), cx))
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(FontWeight::BOLD)
                                    .child(tr("Secure Vault Manager")),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(p.muted_foreground)
                                    .text_center()
                                    .child(tr("Zero-Knowledge Password & Secret Manager")),
                            )
                            .child(
                                div()
                                    .px_2p5()
                                    .py_0p5()
                                    .rounded_full()
                                    .bg(p.info_bg)
                                    .text_color(p.info)
                                    .font_family(widgets::mono_font(cx))
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(version),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_2()
                            .child(widgets::caption(tr("KEY FEATURES").to_uppercase(), cx))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(feature("lock_neutral", tr("Zero-Knowledge Encryption")))
                                    .child(feature(
                                        "shield_check",
                                        tr("FIDO2 / WebAuthn Passkeys"),
                                    )),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(feature("category_ssh", tr("TOTP & OpenSSH Agent")))
                                    .child(feature(
                                        "vault_safe",
                                        tr("Cross-Platform Architecture"),
                                    )),
                            ),
                    )
                    .child(
                        widgets::section_card(tr("Product Information"), cx)
                            .child(info(tr("Author:"), author().into()))
                            .child(div().h(px(1.)).w_full().bg(p.border))
                            .child(info(tr("License:"), env!("CARGO_PKG_LICENSE").into()))
                            .child(div().h(px(1.)).w_full().bg(p.border))
                            .child(info(tr("UI Toolkit:"), "GPUI (gpui-kit 1.0)".into()))
                            .child(div().h(px(1.)).w_full().bg(p.border))
                            .child(
                                h_flex()
                                    .gap_3()
                                    .py_1()
                                    .items_center()
                                    .text_sm()
                                    .child(
                                        div()
                                            .w(px(110.))
                                            .flex_none()
                                            .text_color(p.muted_foreground)
                                            .child(tr("Repository:")),
                                    )
                                    .child(
                                        div().flex_1().min_w_0().child(
                                            Button::new("about-repo")
                                                .link()
                                                .label(REPOSITORY)
                                                .on_click(|_, _, cx| cx.open_url(REPOSITORY)),
                                        ),
                                    ),
                            ),
                    )
                    .child(
                        h_flex().justify_end().child(
                            Button::new("about-close")
                                .primary()
                                .min_w(px(84.))
                                .label(tr("Close"))
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        ),
                    ),
            )
    });
}

/// The shortcut list (labels use Ctrl; macOS maps it to Cmd).
const SHORTCUTS: [(&str, &str); 10] = [
    ("Ctrl+N", "Create new item"),
    ("Ctrl+E", "Edit selected item"),
    ("Ctrl+S", "Save changes"),
    ("Ctrl+F", "Search vault"),
    ("Ctrl+B", "Toggle sidebar"),
    ("Ctrl+T", "Toggle theme"),
    ("Ctrl+L", "Lock vault"),
    ("Ctrl+,", "Open settings"),
    ("Ctrl+Q", "Quit application"),
    ("F1", "Keyboard shortcuts"),
];

pub fn open_shortcuts(window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, |dialog, _, cx| {
        let p = *Palette::get(cx);
        let mono = widgets::mono_font(cx);
        dialog.title(tr("Keyboard Shortcuts")).w(px(420.)).child(
            v_flex()
                .gap_1()
                .children(SHORTCUTS.iter().map(|(keys, label)| {
                    let keys = if cfg!(target_os = "macos") {
                        keys.replace("Ctrl", "Cmd")
                    } else {
                        keys.to_string()
                    };
                    h_flex()
                        .justify_between()
                        .py_1()
                        .text_sm()
                        .child(tr(label))
                        .child(
                            div()
                                .px_2()
                                .rounded(px(4.))
                                .border_1()
                                .border_color(p.border)
                                .bg(p.field)
                                .font_family(mono.clone())
                                .text_xs()
                                .child(keys),
                        )
                }))
                .child(
                    h_flex().justify_end().pt_3().child(
                        Button::new("shortcuts-close")
                            .primary()
                            .label(tr("Close"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    ),
                ),
        )
    });
}
