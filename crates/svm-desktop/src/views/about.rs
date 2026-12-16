//! About and Keyboard Shortcuts dialogs.

use gpui_kit::component::{h_flex, v_flex, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{div, px, AnyElement, App, ClipboardItem, FontWeight, SharedString, Window};

use crate::{
    i18n::{tr, tr_args},
    theme::{metrics, Palette},
    widgets,
};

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

/// Product name: a brand, shown untranslated in the About dialog.
const PRODUCT: &str = "Secure Vault Manager";

/// One line for bug reports: product, version and platform.
fn version_info() -> String {
    format!(
        "{PRODUCT} {} ({} {})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    )
}

/// The release year, from the calendar version (`2026.12.0` → `2026`).
fn release_year() -> &'static str {
    env!("CARGO_PKG_VERSION")
        .split('.')
        .next()
        .unwrap_or_default()
}

/// What protects the user's data, stated concretely (algorithms in use).
const HIGHLIGHTS: [(&str, &str, &str); 4] = [
    (
        "lock_neutral",
        "Encrypted on your device",
        "ChaCha20-Poly1305 with an Argon2id-derived key",
    ),
    (
        "shield_check",
        "Post-quantum sealed backups",
        "Hybrid X25519 + ML-KEM-768 key exchange",
    ),
    (
        "category_login",
        "Passkeys & two-factor codes",
        "FIDO2 / WebAuthn passkeys and TOTP",
    ),
    (
        "category_ssh",
        "Built-in SSH agent",
        "Sign with Ed25519 keys kept in the vault",
    ),
];

pub fn open_about(window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, |dialog, _, cx| {
        let p = *Palette::get(cx);

        let hero = v_flex()
            .items_center()
            .gap(metrics::SPACE_SM)
            .pt(metrics::SPACE_SM)
            .child(widgets::app_logo(px(72.), cx))
            .child(
                div()
                    .pt(metrics::SPACE_XS)
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(PRODUCT),
            )
            .child(
                div()
                    .text_sm()
                    .text_center()
                    .text_color(p.muted_foreground)
                    .child(tr(
                        "Passwords, passkeys and keys, encrypted on this device.",
                    )),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap(metrics::SPACE_XS)
                    .text_xs()
                    .text_color(p.muted_foreground)
                    .child(tr_args("Version %1", &[env!("CARGO_PKG_VERSION")]))
                    .child("·")
                    .child(format!(
                        "{} {}",
                        std::env::consts::OS,
                        std::env::consts::ARCH
                    ))
                    .child(
                        widgets::row_icon_button(
                            "about-copy-version",
                            "copy",
                            tr("Copy Version Info"),
                        )
                        .on_click(|_, window, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(version_info()));
                            window.push_notification(tr("Copied!"), cx);
                        }),
                    ),
            );

        let highlights = v_flex()
            .gap(metrics::SPACE_MD)
            .children(HIGHLIGHTS.iter().map(|(icon, title, detail)| {
                h_flex()
                    .gap(metrics::SPACE_MD)
                    .items_center()
                    .child(
                        div()
                            .size(px(32.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(metrics::RADIUS_LG)
                            .bg(p.info_bg)
                            .child(widgets::icon(icon, px(16.), p.info)),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(tr(title)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .truncate()
                                    .child(tr(detail)),
                            ),
                    )
            }));

        let row = |label: SharedString, value: AnyElement| {
            h_flex()
                .gap(metrics::SPACE_MD)
                .items_center()
                .min_h(px(28.))
                .text_sm()
                .child(
                    div()
                        .w(px(120.))
                        .flex_none()
                        .text_color(p.muted_foreground)
                        .child(label),
                )
                .child(div().flex_1().min_w_0().truncate().child(value))
        };
        let details = v_flex()
            .child(row(tr("Developer"), author().into_any_element()))
            .child(row(
                tr("License"),
                env!("CARGO_PKG_LICENSE").into_any_element(),
            ))
            .child(row(tr("Built with"), "Rust · GPUI Kit".into_any_element()))
            .child(row(
                tr("Source code"),
                // Sized to its text so it lines up with the other values.
                h_flex()
                    .child(
                        widgets::link_button("about-repo", tr("View on GitHub"))
                            .tooltip(REPOSITORY)
                            .on_click(|_, _, cx| cx.open_url(REPOSITORY)),
                    )
                    .into_any_element(),
            ));

        let divider = || div().h(px(1.)).w_full().bg(p.border);

        dialog.title(tr("About")).w(px(460.)).child(
            v_flex()
                .gap(metrics::SPACE_LG)
                .child(hero)
                .child(divider())
                .child(highlights)
                .child(divider())
                .child(details)
                .child(
                    h_flex()
                        .pt(metrics::SPACE_XS)
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.muted_foreground)
                                .child(format!("© {} {}", release_year(), author())),
                        )
                        .child(
                            widgets::primary_button("about-close", tr("Close"))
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
                        widgets::primary_button("shortcuts-close", tr("Close"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    ),
                ),
        )
    });
}
