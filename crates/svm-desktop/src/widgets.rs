//! Small building blocks shared by the views.

use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{h_flex, v_flex, Icon, Side, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    div, img, px, svg, AnyElement, App, Div, ElementId, Hsla, Pixels, SharedString, Window,
};

use crate::{assets, theme::Palette};

/// A monochrome application icon tinted with `color`.
pub fn icon(name: &str, size: Pixels, color: Hsla) -> impl IntoElement {
    svg()
        .path(assets::icon_path(name))
        .size(size)
        .flex_none()
        .text_color(color)
}

/// An application icon usable as a GPUI Component button icon.
pub fn button_icon(name: &str) -> Icon {
    Icon::empty().path(assets::icon_path(name)).small()
}

/// Primary action button (Save, Submit, Continue, Unlock).
pub fn primary_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id).primary().min_w(px(84.)).label(label)
}

/// Secondary action button paired with a primary action (Cancel, Back, Close).
pub fn secondary_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id).outline().min_w(px(84.)).label(label)
}

/// Destructive action button (Delete Permanently, Factory Reset).
pub fn danger_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id).danger().min_w(px(84.)).label(label)
}

/// Compact outlined button with a leading icon for toolbars and card headers.
pub fn toolbar_icon_button(
    id: impl Into<ElementId>,
    icon_name: &str,
    label: impl Into<SharedString>,
) -> Button {
    Button::new(id)
        .outline()
        .small()
        .icon(button_icon(icon_name))
        .label(label)
}

/// Outlined button sized to align next to a text `Input` (Generate, Scan QR).
pub fn input_action_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id).outline().label(label)
}

/// Default-sized outlined icon-only button matching `primary_button` / `secondary_button` height.
pub fn outlined_icon_button(
    id: impl Into<ElementId>,
    icon_name: &str,
    tooltip: impl Into<SharedString>,
) -> Button {
    Button::new(id)
        .outline()
        .icon(button_icon(icon_name))
        .tooltip(tooltip)
}

/// Ghost icon-only button for toolbars and titlebar actions.
pub fn icon_button(
    id: impl Into<ElementId>,
    icon_name: &str,
    tooltip: impl Into<SharedString>,
) -> Button {
    Button::new(id)
        .ghost()
        .small()
        .icon(button_icon(icon_name))
        .tooltip(tooltip)
}

/// Extra-small ghost icon-only button for dense list/field rows.
pub fn row_icon_button(
    id: impl Into<ElementId>,
    icon_name: &str,
    tooltip: impl Into<SharedString>,
) -> Button {
    Button::new(id)
        .ghost()
        .xsmall()
        .icon(button_icon(icon_name))
        .tooltip(tooltip)
}

/// Compact ghost text button for menu-bar triggers.
pub fn menu_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id).ghost().small().label(label)
}

/// Inline hyperlink-styled button.
pub fn link_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id).link().label(label)
}

/// The theme's monospace family (keys, fingerprints, one-time codes).
pub fn mono_font(cx: &App) -> SharedString {
    gpui_kit::component::Theme::global(cx)
        .mono_font_family
        .clone()
}

/// The multi-colour brand logo for the active appearance.
pub fn app_logo(size: Pixels, cx: &App) -> impl IntoElement {
    img(assets::themed_image_path("app_logo", Palette::get(cx).dark))
        .size(size)
        .flex_none()
}

/// An uppercase section caption ("CATEGORIES", "STEP 1 OF 4 …").
pub fn caption(text: impl Into<SharedString>, cx: &App) -> impl IntoElement {
    div()
        .text_xs()
        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
        .text_color(Palette::get(cx).muted_foreground)
        .child(text.into())
}

/// A tinted status banner (error, warning, success …).
#[derive(Clone, Copy)]
pub enum Tone {
    Danger,
    Warning,
    Info,
}

pub fn banner(tone: Tone, text: impl Into<SharedString>, cx: &App) -> impl IntoElement {
    let p = Palette::get(cx);
    let (fg, bg, border) = match tone {
        Tone::Danger => (p.danger, p.danger_bg, p.danger_border),
        Tone::Warning => (p.warning, p.warning_bg, p.warning_border),
        Tone::Info => (p.info, p.info_bg, p.info_border),
    };
    div()
        .px_3()
        .py_2()
        .rounded(px(6.))
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_color(fg)
        .text_sm()
        .child(text.into())
}

/// Masks a secret for display without revealing its length exactly.
pub fn masked(secret: &str) -> SharedString {
    if secret.is_empty() {
        SharedString::default()
    } else {
        "••••••••••••".into()
    }
}

/// Formats a unix timestamp in milliseconds (or seconds) as local-agnostic
/// `YYYY-MM-DD HH:MM` UTC.
pub fn format_timestamp(ts: i64) -> String {
    let secs = if ts > 100_000_000_000 { ts / 1000 } else { ts };
    if secs <= 0 {
        return String::new();
    }
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (h, m) = (rem / 3600, (rem % 3600) / 60);
    // Civil-from-days (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(mo <= 2);
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{m:02} UTC")
}

/// A titled card grouping related rows (detail sections, settings groups).
pub fn section_card(title: impl Into<SharedString>, cx: &App) -> Div {
    let p = Palette::get(cx);
    v_flex()
        .gap_3()
        .p_4()
        .rounded(px(8.))
        .border_1()
        .border_color(p.border)
        .bg(p.surface)
        .child(caption(title.into().to_uppercase(), cx))
}

/// A settings row: title and description on the left, the control on the
/// right.
pub fn setting_row(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    control: impl IntoElement,
    cx: &App,
) -> impl IntoElement {
    let p = Palette::get(cx);
    let description: SharedString = description.into();
    h_flex()
        .gap_4()
        .items_center()
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .child(div().text_sm().child(title.into()))
                .when(!description.is_empty(), |el| {
                    el.child(
                        div()
                            .text_xs()
                            .text_color(p.muted_foreground)
                            .child(description),
                    )
                }),
        )
        .child(div().flex_none().child(control))
}

pub type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// One entry of a [`choice`] menu.
pub struct ChoiceOption {
    pub label: SharedString,
    pub selected: bool,
    pub on_select: Handler,
}

impl ChoiceOption {
    pub fn new(
        label: impl Into<SharedString>,
        selected: bool,
        on_select: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            selected,
            on_select: Rc::new(on_select),
        }
    }
}

/// A drop-down picker showing the selected option (a combo box).
pub fn choice(id: impl Into<ElementId>, options: Vec<ChoiceOption>) -> AnyElement {
    choice_inner(id, None, options)
}

/// A drop-down picker with a fixed width so stacked choices align cleanly.
pub fn choice_w(id: impl Into<ElementId>, width: Pixels, options: Vec<ChoiceOption>) -> AnyElement {
    choice_inner(id, Some(width), options)
}

fn choice_inner(
    id: impl Into<ElementId>,
    width: Option<Pixels>,
    options: Vec<ChoiceOption>,
) -> AnyElement {
    let current = options
        .iter()
        .find(|o| o.selected)
        .map(|o| o.label.clone())
        .unwrap_or_default();
    let mut btn = Button::new(id)
        .outline()
        .label(current)
        .dropdown_caret(true);
    if let Some(w) = width {
        btn = btn.w(w);
    }
    btn.dropdown_menu(move |mut menu, _, _| {
        menu = menu.min_w(px(180.)).check_side(Side::Right);
        for option in &options {
            let on_select = option.on_select.clone();
            menu = menu.item(
                menu_item(option.label.clone())
                    .checked(option.selected)
                    .on_click(move |_, window, cx| on_select(window, cx)),
            );
        }
        menu
    })
    .into_any_element()
}

/// A comfortably spaced menu item (`~32px` tall) supporting icons, checkmarks,
/// and keyboard-shortcut hints.
pub fn menu_item(label: impl Into<SharedString>) -> PopupMenuItem {
    let label: SharedString = label.into();
    PopupMenuItem::element(move |_, _| {
        div()
            .flex_1()
            .min_w_0()
            .py(px(4.))
            .pl(px(4.))
            .child(label.clone())
    })
}

/// A destructive (danger-tinted) menu item with the same comfortable spacing.
pub fn danger_menu_item(label: impl Into<SharedString>) -> PopupMenuItem {
    let label: SharedString = label.into();
    PopupMenuItem::element(move |_, cx| {
        div()
            .flex_1()
            .min_w_0()
            .py(px(4.))
            .pl(px(4.))
            .text_color(Palette::get(cx).danger)
            .child(label.clone())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_epoch_millis_and_seconds() {
        assert_eq!(format_timestamp(0), "");
        assert_eq!(format_timestamp(1_700_000_000), "2023-11-14 22:13 UTC");
        assert_eq!(format_timestamp(1_700_000_000_000), "2023-11-14 22:13 UTC");
    }
}
