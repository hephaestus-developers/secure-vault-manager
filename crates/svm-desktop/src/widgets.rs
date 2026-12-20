//! Small building blocks shared by the views.

use std::{collections::HashMap, rc::Rc, sync::Arc};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{h_flex, kbd::Kbd, v_flex, Icon, Side, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    div, px, svg, Action, AnyElement, App, DevicePixels, Div, ElementId, Hsla, KeyContext,
    Keystroke, Pixels, RenderImage, SharedString, SvgSize, Window,
};

use crate::{
    assets,
    i18n::tr,
    theme::{metrics, Palette},
};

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

/// Default-height ghost icon-only button, for secondary actions placed next
/// to a primary button (the inspector header's Favorite / History / Trash).
pub fn action_icon_button(
    id: impl Into<ElementId>,
    icon_name: &str,
    tooltip: impl Into<SharedString>,
) -> Button {
    Button::new(id)
        .ghost()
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

/// Copy button closing every inspector row. `copied` turns it into a check
/// mark, confirming on the spot which value is on the clipboard.
pub fn copy_button(
    id: impl Into<ElementId>,
    tooltip: impl Into<SharedString>,
    copied: bool,
    cx: &App,
) -> Button {
    if copied {
        let check = button_icon("check").text_color(Palette::get(cx).success);
        icon_button(id, "check", tr("Copied!")).icon(check)
    } else {
        icon_button(id, "copy", tooltip)
    }
}

/// Inspector row: the actions share the label's line, so the value below gets
/// the full width however many actions there are.
pub fn value_row(
    label: impl IntoElement,
    actions: impl IntoElement,
    value: impl IntoElement,
) -> Div {
    v_flex()
        .gap_0p5()
        .child(
            h_flex()
                .gap_2()
                .child(div().flex_1().min_w_0().child(label))
                .child(actions),
        )
        .child(value)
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
///
/// Rasterised for the exact device-pixel size it is painted at. Going through
/// `img()` would rasterise the SVG at its intrinsic 512px (×2) and let the GPU
/// shrink that ~20× without mipmaps, which leaves aliased edges and stray
/// bright pixels around the rounded corners and the hinges.
pub fn app_logo(size: Pixels, cx: &App) -> impl IntoElement {
    let dark = Palette::get(cx).dark;
    gpui_kit::canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            let device_px = (f32::from(size) * window.scale_factor()).round().max(1.) as u32;
            if let Some(image) = logo_image(dark, device_px, cx) {
                let _ = window.paint_image(
                    bounds,
                    bounds,
                    gpui_kit::Corners::default(),
                    image,
                    0,
                    false,
                );
            }
        },
    )
    .size(size)
    .flex_none()
}

/// Brand logos already rasterised, by (dark appearance, device-pixel size).
#[derive(Default)]
struct LogoCache(HashMap<(bool, u32), Arc<RenderImage>>);

impl gpui_kit::Global for LogoCache {}

fn logo_image(dark: bool, device_px: u32, cx: &mut App) -> Option<Arc<RenderImage>> {
    let key = (dark, device_px);
    if let Some(image) = cx.try_global::<LogoCache>().and_then(|c| c.0.get(&key)) {
        return Some(image.clone());
    }
    let bytes = assets::resource(&assets::themed_image_path("app_logo", dark))?;
    let renderer = cx.svg_renderer();
    let parsed = renderer.parse_svg(bytes).ok()?;
    let side = DevicePixels(device_px as i32);
    let image = renderer
        .render_parsed(&parsed, SvgSize::ExactSize(gpui_kit::size(side, side)))
        .ok()?;
    cx.default_global::<LogoCache>()
        .0
        .insert(key, image.clone());
    Some(image)
}

// ── Type scale ─────────────────────────────────────────────────────────
//
// Title `text_xl` semibold · section title `text_sm` semibold · body
// `text_sm` · label/meta `text_xs` muted. Uppercase is reserved for
// `overline` (navigation group headers, step counters); everything else is
// sentence case so hierarchy comes from size and weight, not capitals.

/// A small uppercase group header ("KEY FEATURES", "STEP 1 OF 4").
pub fn overline(text: impl Into<SharedString>, cx: &App) -> impl IntoElement {
    div()
        .text_xs()
        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
        .text_color(Palette::get(cx).muted_foreground)
        .child(SharedString::from(text.into().to_uppercase()))
}

/// The label above a value or a form control ("Username", "Vault Name").
pub fn field_label(text: impl Into<SharedString>, cx: &App) -> impl IntoElement {
    div()
        .text_xs()
        .font_weight(gpui_kit::FontWeight::MEDIUM)
        .text_color(Palette::get(cx).muted_foreground)
        .child(text.into())
}

/// The heading of a group of rows ("Login Credentials", "Appearance").
pub fn section_title(text: impl Into<SharedString>, cx: &App) -> impl IntoElement {
    div()
        .text_sm()
        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
        .text_color(Palette::get(cx).foreground)
        .child(text.into())
}

/// A small tinted label ("2FA", "Weak", a category name).
pub fn tag(text: impl Into<SharedString>, fg: Hsla, bg: Hsla) -> impl IntoElement {
    div()
        .flex_none()
        .px_1p5()
        .py_0p5()
        .rounded(metrics::RADIUS_SM)
        .bg(bg)
        .text_color(fg)
        .text_xs()
        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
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
        .rounded(metrics::RADIUS_MD)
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

/// Formats a unix timestamp in milliseconds (or seconds) as `YYYY-MM-DD HH:MM`
/// in the computer's time zone.
pub fn format_timestamp(ts: i64) -> String {
    format_timestamp_in(ts, jiff::tz::TimeZone::system())
}

fn format_timestamp_in(ts: i64, zone: jiff::tz::TimeZone) -> String {
    let secs = if ts > 100_000_000_000 { ts / 1000 } else { ts };
    if secs <= 0 {
        return String::new();
    }
    let Ok(time) = jiff::Timestamp::from_second(secs) else {
        return String::new();
    };
    // Without a known time zone the time is UTC, and has to say so.
    let format = if zone.is_unknown() {
        "%Y-%m-%d %H:%M UTC"
    } else {
        "%Y-%m-%d %H:%M"
    };
    time.to_zoned_datetime(zone).strftime(format).to_string()
}

/// A titled group of related rows (inspector sections, settings groups).
///
/// Drawn as a hairline outline on the pane's own background rather than a
/// filled card, so a pane reads as one surface with grouped content.
pub fn section_card(title: impl Into<SharedString>, cx: &App) -> Div {
    let p = Palette::get(cx);
    v_flex()
        .gap(metrics::SPACE_MD)
        .p(metrics::SPACE_LG)
        .rounded(metrics::RADIUS_LG)
        .border_1()
        .border_color(p.border)
        .child(section_title(title, cx))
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
    menu_row(label.into(), None, false)
}

/// A destructive (danger-tinted) menu item with the same comfortable spacing.
pub fn danger_menu_item(label: impl Into<SharedString>) -> PopupMenuItem {
    menu_row(label.into(), None, true)
}

/// A menu item that shows the keyboard shortcut bound to `action`.
///
/// The shortcut sits in a fixed-width, left-aligned column, so the shortcuts
/// of one menu line up with each other. (GPUI Kit's own `.action(…)` display
/// right-aligns them, so `Ctrl+L`, `Ctrl+,` and `Ctrl+Q` start at different
/// places.) Clicking still runs the item's `on_click`; the binding itself is
/// registered globally in `main.rs`.
pub fn shortcut_menu_item(label: impl Into<SharedString>, action: impl Action) -> PopupMenuItem {
    menu_row(label.into(), Some(Box::new(action)), false)
}

/// [`danger_menu_item`] with a shortcut column, like [`shortcut_menu_item`].
pub fn danger_shortcut_menu_item(
    label: impl Into<SharedString>,
    action: impl Action,
) -> PopupMenuItem {
    menu_row(label.into(), Some(Box::new(action)), true)
}

/// The icon of a submenu row. GPUI Kit puts a submenu's label right next to
/// its icon, while [`menu_item`] labels get [`metrics::SPACE_XS`] of extra
/// room; this margin keeps every label of a menu in one column.
pub fn submenu_icon(name: &str) -> Icon {
    button_icon(name).mr(metrics::SPACE_XS)
}

/// Width of the shortcut column ("Ctrl+Q", "Ctrl+,", "F1").
const MENU_SHORTCUT_W: Pixels = px(52.);

/// Contexts a menu shortcut may be bound in: global first, then the
/// workspace (Edit / Save are bound there only).
const SHORTCUT_CONTEXTS: [&str; 2] = ["", "SvmWorkspace"];

fn shortcut_text(action: &dyn Action, window: &Window) -> Option<String> {
    SHORTCUT_CONTEXTS.iter().find_map(|context| {
        let context = KeyContext::parse(context).unwrap_or_default();
        let binding = window.highest_precedence_binding_for_action_in_context(action, context)?;
        let key = binding.keystrokes().first()?;
        Some(Kbd::format(&Keystroke {
            modifiers: *key.modifiers(),
            key: key.key().into(),
            key_char: None,
        }))
    })
}

fn menu_row(label: SharedString, action: Option<Box<dyn Action>>, danger: bool) -> PopupMenuItem {
    PopupMenuItem::element(move |window, cx| {
        let p = Palette::get(cx);
        let shortcut = action
            .as_deref()
            .and_then(|action| shortcut_text(action, window));
        h_flex()
            .flex_1()
            .min_w_0()
            .gap(metrics::SPACE_MD)
            .py(metrics::SPACE_XS)
            .pl(metrics::SPACE_XS)
            .when(danger, |row| row.text_color(p.danger))
            .child(div().flex_1().min_w_0().truncate().child(label.clone()))
            .when_some(shortcut, |row, keys| {
                row.child(
                    div()
                        .w(MENU_SHORTCUT_W)
                        .flex_none()
                        .text_color(p.muted_foreground)
                        .child(keys),
                )
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_epoch_millis_and_seconds_in_the_time_zone() {
        use jiff::tz::{offset, TimeZone};

        let hanoi = TimeZone::fixed(offset(7));
        assert_eq!(format_timestamp_in(0, hanoi.clone()), "");
        // Past midnight there, still the day before in UTC.
        for ts in [1_700_000_000, 1_700_000_000_000] {
            assert_eq!(format_timestamp_in(ts, hanoi.clone()), "2023-11-15 05:13");
        }
        assert_eq!(
            format_timestamp_in(1_700_000_000, TimeZone::unknown()),
            "2023-11-14 22:13 UTC"
        );
    }
}
