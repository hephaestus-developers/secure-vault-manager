//! Application design tokens: the light and dark palettes.
//!
//! The palette drives two things:
//! * a GPUI Component theme set ("SVM Light" / "SVM Dark") so the stock
//!   components (buttons, inputs, lists, dialogs …) follow the brand, and
//! * [`Palette`], read by the application's own views for the tokens the
//!   component theme has no slot for (status tones, category colours …).

use std::rc::Rc;

use gpui_kit::component::{Theme, ThemeMode, ThemeRegistry};
use gpui_kit::{rgba, App, Hsla, TextRenderingMode, Window};

/// One RGBA colour, `0xRRGGBBAA`.
#[derive(Clone, Copy)]
struct C(u32);

impl C {
    const fn rgb(v: u32) -> Self {
        Self((v << 8) | 0xff)
    }
    const fn rgba(v: u32, a: u8) -> Self {
        Self((v << 8) | a as u32)
    }
    fn hex(self) -> String {
        format!("#{:08x}", self.0)
    }
    fn hsla(self) -> Hsla {
        rgba(self.0).into()
    }
}

struct Tokens {
    background: C,
    chrome: C,
    surface: C,
    field: C,
    surface_overlay: C,
    foreground: C,
    muted_foreground: C,
    border: C,
    border_strong: C,
    border_input: C,
    border_focus: C,
    primary_foreground: C,
    selection: C,
    hover1: C,
    hover2: C,
    hover3: C,
    danger: C,
    danger_bg: C,
    danger_border: C,
    danger_foreground: C,
    success: C,
    success_bg: C,
    success_border: C,
    warning: C,
    warning_bg: C,
    warning_border: C,
    info: C,
    info_hover: C,
    info_pressed: C,
    info_bg: C,
    info_border: C,
    info_foreground: C,
    neutral_bg: C,
    neutral_border: C,
    categories: [C; 6],
}

// Slate greys follow the safe logo; petrol blue is reserved for actions and
// selection.
//
// Two surface tones only: `chrome` (title bar, sidebar, lock backdrop) and
// `background` (item list and inspector). `surface` is for raised things on
// top of those (dialogs' cards, the lock card); groups inside a pane are
// drawn with a hairline border, not a different fill.
const LIGHT: Tokens = Tokens {
    background: C::rgb(0xffffff),
    chrome: C::rgb(0xeef1f4),
    surface: C::rgb(0xffffff),
    field: C::rgb(0xf5f7f9),
    surface_overlay: C::rgb(0xffffff),
    foreground: C::rgb(0x17212b),
    muted_foreground: C::rgb(0x526070),
    border: C::rgb(0xe1e6eb),
    border_strong: C::rgb(0xc9d1d9),
    border_input: C::rgb(0x7a8896),
    border_focus: C::rgb(0x0d7480),
    primary_foreground: C::rgb(0xffffff),
    selection: C::rgba(0x0d7480, 0x1f),
    hover1: C::rgba(0x17212b, 0x0d),
    hover2: C::rgba(0x17212b, 0x17),
    hover3: C::rgba(0x17212b, 0x24),
    danger: C::rgb(0xb42335),
    danger_bg: C::rgb(0xfdeeee),
    danger_border: C::rgb(0xf2c4c8),
    danger_foreground: C::rgb(0xffffff),
    success: C::rgb(0x1b7a3d),
    success_bg: C::rgb(0xeaf6ee),
    success_border: C::rgb(0xb5dcc2),
    warning: C::rgb(0x8f5400),
    warning_bg: C::rgb(0xfdf4e3),
    warning_border: C::rgb(0xecd3a0),
    info: C::rgb(0x0d7480),
    info_hover: C::rgb(0x0b646e),
    info_pressed: C::rgb(0x08525a),
    info_bg: C::rgb(0xe3f1f2),
    info_border: C::rgb(0xa9d2d6),
    info_foreground: C::rgb(0xffffff),
    neutral_bg: C::rgb(0xeef1f4),
    neutral_border: C::rgb(0xd5dce3),
    categories: [
        C::rgb(0x1f5fa8),
        C::rgb(0x0b6b75),
        C::rgb(0x6a4bb5),
        C::rgb(0x9a3b8f),
        C::rgb(0x8f5400),
        C::rgb(0xb2453a),
    ],
};

const DARK: Tokens = Tokens {
    background: C::rgb(0x171e26),
    chrome: C::rgb(0x10151b),
    surface: C::rgb(0x1b232c),
    field: C::rgb(0x131a21),
    surface_overlay: C::rgb(0x232d38),
    foreground: C::rgb(0xe4eaf0),
    muted_foreground: C::rgb(0x97a5b3),
    border: C::rgb(0x29333e),
    border_strong: C::rgb(0x374553),
    border_input: C::rgb(0x6b7b8b),
    border_focus: C::rgb(0x5ec4cc),
    primary_foreground: C::rgb(0x0f1419),
    selection: C::rgba(0x5ec4cc, 0x29),
    hover1: C::rgba(0xffffff, 0x0d),
    hover2: C::rgba(0xffffff, 0x17),
    hover3: C::rgba(0xffffff, 0x24),
    danger: C::rgb(0xff8a8f),
    danger_bg: C::rgba(0xff8a8f, 0x1f),
    danger_border: C::rgba(0xff8a8f, 0x52),
    danger_foreground: C::rgb(0x2a0608),
    success: C::rgb(0x6fcf8e),
    success_bg: C::rgba(0x6fcf8e, 0x1f),
    success_border: C::rgba(0x6fcf8e, 0x4d),
    warning: C::rgb(0xf0b35a),
    warning_bg: C::rgba(0xf0b35a, 0x1f),
    warning_border: C::rgba(0xf0b35a, 0x4d),
    info: C::rgb(0x5ec4cc),
    info_hover: C::rgb(0x82d6dc),
    info_pressed: C::rgb(0x3fa7b0),
    info_bg: C::rgba(0x5ec4cc, 0x1f),
    info_border: C::rgba(0x5ec4cc, 0x52),
    info_foreground: C::rgb(0x06181a),
    neutral_bg: C::rgba(0x97a5b3, 0x1f),
    neutral_border: C::rgba(0x97a5b3, 0x47),
    categories: [
        C::rgb(0x7fb4ee),
        C::rgb(0x5ec4cc),
        C::rgb(0xb3a0f0),
        C::rgb(0xe09ad6),
        C::rgb(0xf0b35a),
        C::rgb(0xf29a8c),
    ],
};

const LIGHT_NAME: &str = "SVM Light";
const DARK_NAME: &str = "SVM Dark";

/// Colours the application's own views read, for the active appearance.
/// The full token set is kept even where phase-1 views do not read it yet.
#[allow(dead_code)]
#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub background: Hsla,
    pub chrome: Hsla,
    pub surface: Hsla,
    pub field: Hsla,
    pub surface_overlay: Hsla,
    pub foreground: Hsla,
    pub muted_foreground: Hsla,
    pub border: Hsla,
    pub border_strong: Hsla,
    pub border_focus: Hsla,
    pub selection: Hsla,
    pub hover1: Hsla,
    pub hover2: Hsla,
    pub danger: Hsla,
    pub danger_bg: Hsla,
    pub danger_border: Hsla,
    pub success: Hsla,
    pub success_bg: Hsla,
    pub success_border: Hsla,
    pub warning: Hsla,
    pub warning_bg: Hsla,
    pub warning_border: Hsla,
    pub info: Hsla,
    pub info_bg: Hsla,
    pub info_border: Hsla,
    pub neutral_bg: Hsla,
    pub neutral_border: Hsla,
    pub categories: [Hsla; 6],
}

impl gpui_kit::Global for Palette {}

impl Palette {
    fn from_tokens(t: &Tokens, dark: bool) -> Self {
        Self {
            dark,
            background: t.background.hsla(),
            chrome: t.chrome.hsla(),
            surface: t.surface.hsla(),
            field: t.field.hsla(),
            surface_overlay: t.surface_overlay.hsla(),
            foreground: t.foreground.hsla(),
            muted_foreground: t.muted_foreground.hsla(),
            border: t.border.hsla(),
            border_strong: t.border_strong.hsla(),
            border_focus: t.border_focus.hsla(),
            selection: t.selection.hsla(),
            hover1: t.hover1.hsla(),
            hover2: t.hover2.hsla(),
            danger: t.danger.hsla(),
            danger_bg: t.danger_bg.hsla(),
            danger_border: t.danger_border.hsla(),
            success: t.success.hsla(),
            success_bg: t.success_bg.hsla(),
            success_border: t.success_border.hsla(),
            warning: t.warning.hsla(),
            warning_bg: t.warning_bg.hsla(),
            warning_border: t.warning_border.hsla(),
            info: t.info.hsla(),
            info_bg: t.info_bg.hsla(),
            info_border: t.info_border.hsla(),
            neutral_bg: t.neutral_bg.hsla(),
            neutral_border: t.neutral_border.hsla(),
            categories: t.categories.map(C::hsla),
        }
    }

    pub fn get(cx: &App) -> &Self {
        cx.global::<Self>()
    }
}

fn component_colors(t: &Tokens) -> String {
    let pairs: Vec<(&str, C)> = vec![
        ("background", t.background),
        ("foreground", t.foreground),
        ("border", t.border),
        ("input.border", t.border_input),
        ("ring", t.border_focus),
        ("caret", t.foreground),
        ("selection.background", t.selection),
        ("primary.background", t.info),
        ("primary.hover.background", t.info_hover),
        ("primary.active.background", t.info_pressed),
        ("primary.foreground", t.info_foreground),
        ("secondary.background", t.hover2),
        ("secondary.hover.background", t.hover3),
        ("secondary.active.background", t.hover3),
        ("secondary.foreground", t.foreground),
        ("accent.background", t.hover1),
        ("accent.foreground", t.foreground),
        ("muted.background", t.field),
        ("muted.foreground", t.muted_foreground),
        ("popover.background", t.surface_overlay),
        ("popover.foreground", t.foreground),
        ("danger.background", t.danger),
        ("danger.foreground", t.danger_foreground),
        ("success.background", t.success),
        ("success.foreground", t.primary_foreground),
        ("warning.background", t.warning),
        ("warning.foreground", t.primary_foreground),
        ("info.background", t.info),
        ("info.foreground", t.info_foreground),
        ("link", t.info),
        ("link.hover", t.info_hover),
        ("link.active", t.info_pressed),
        ("list.background", t.surface),
        ("list.even.background", t.surface),
        ("list.head.background", t.surface),
        ("list.hover.background", t.hover1),
        ("list.active.background", t.selection),
        ("list.active.border", t.selection),
        ("list.highlight.foreground", t.info),
        ("table.background", t.surface),
        ("table.even.background", t.surface),
        ("table.head.background", t.chrome),
        ("table.head.foreground", t.muted_foreground),
        ("table.hover.background", t.hover1),
        ("table.active.background", t.selection),
        ("table.active.border", t.selection),
        ("table.row.border", t.border),
        ("sidebar.background", t.chrome),
        ("sidebar.foreground", t.foreground),
        ("sidebar.border", t.border),
        ("sidebar.accent.background", t.hover2),
        ("sidebar.accent.foreground", t.foreground),
        ("sidebar.primary.background", t.info),
        ("sidebar.primary.foreground", t.info_foreground),
        ("title_bar.background", t.chrome),
        ("title_bar.border", t.border),
        ("tab_bar.background", t.chrome),
        ("tab_bar.segmented.background", t.hover1),
        ("tab.background", t.chrome),
        ("tab.foreground", t.muted_foreground),
        ("tab.active.background", t.surface),
        ("tab.active.foreground", t.foreground),
        ("status_bar.background", t.chrome),
        ("status_bar.border", t.border),
        ("switch.background", t.border_strong),
        ("slider.background", t.info),
        ("slider.thumb.background", t.surface),
        ("progress.bar.background", t.info),
        ("skeleton.background", t.hover2),
        ("scrollbar.background", C::rgba(0x000000, 0)),
        ("scrollbar.thumb.background", t.hover3),
        ("scrollbar.thumb.hover.background", t.border_strong),
        ("accordion.background", t.surface),
        ("group_box.background", t.surface),
        ("group_box.foreground", t.foreground),
        ("description_list.label.foreground", t.muted_foreground),
        ("window.border", t.border_strong),
        ("overlay", C::rgba(0x000000, 0x66)),
        ("drag.border", t.border_focus),
        ("drop_target.background", t.selection),
        ("chart.1", t.categories[0]),
        ("chart.2", t.categories[1]),
        ("chart.3", t.categories[2]),
        ("chart.4", t.categories[3]),
        ("chart.5", t.categories[4]),
    ];
    pairs
        .iter()
        .map(|(k, c)| format!("{k:?}: {:?}", c.hex()))
        .collect::<Vec<_>>()
        .join(",\n")
}

fn theme_set_json() -> String {
    let theme = |name: &str, mode: &str, t: &Tokens| {
        format!(
            "{{\"name\": {name:?}, \"mode\": {mode:?}, \"radius\": 6, \"radius.lg\": 8, \
             \"font.family\": \"Inter\", \"font.size\": 16, \
             \"mono_font.family\": \"JetBrains Mono\", \"mono_font.size\": 14, \
             \"colors\": {{\n{}\n}}}}",
            component_colors(t)
        )
    };
    format!(
        "{{\"name\": \"Secure Vault Manager\", \"author\": \"Hephaestus Developers\", \"themes\": [{}, {}]}}",
        theme(LIGHT_NAME, "light", &LIGHT),
        theme(DARK_NAME, "dark", &DARK)
    )
}

/// Registers the SVM theme set with GPUI Component and applies `dark`.
pub fn init(dark: bool, cx: &mut App) {
    if let Err(err) = ThemeRegistry::global_mut(cx).load_themes_from_str(&theme_set_json()) {
        eprintln!("[theme] failed to load SVM theme set: {err:#}");
    }
    let themes = ThemeRegistry::global(cx).themes().clone();
    if let (Some(light), Some(dark_cfg)) = (themes.get(LIGHT_NAME), themes.get(DARK_NAME)) {
        let (light, dark_cfg) = (Rc::clone(light), Rc::clone(dark_cfg));
        let theme = Theme::global_mut(cx);
        theme.light_theme = light;
        theme.dark_theme = dark_cfg;
    }
    apply(dark, None, cx);
    // Bottom-right keeps toasts clear of the inspector's header actions.
    Theme::global_mut(cx).notification.placement = gpui_kit::Anchor::BottomRight;
}

/// Switches between the light and dark appearance.
pub fn apply(dark: bool, window: Option<&mut Window>, cx: &mut App) {
    cx.set_global(Palette::from_tokens(
        if dark { &DARK } else { &LIGHT },
        dark,
    ));
    Theme::change(
        if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        window,
        cx,
    );
    // Focus shows as the 1px border turning `border_focus` only, without the
    // translucent halo GPUI Kit paints outside it by default (too heavy).
    Theme::global_mut(cx).focus_ring = false;
    cx.set_text_rendering_mode(text_rendering_mode(dark));
    cx.refresh_windows();
}

/// How glyph edges are smoothed in each theme.
///
/// GPUI thickens dark text on a light background ("enhanced contrast") but
/// switches that off for light text, so on dark backgrounds Inter came out
/// thin; subpixel (ClearType) smoothing then adds orange/blue fringes that make
/// light-on-dark strokes look thinner and blurrier still. Grayscale smoothing
/// keeps them clean. The light theme keeps the platform default (subpixel where
/// the display supports it), which already renders crisply.
///
/// Tried and rejected: Medium weight in dark mode (reads as headings, ~15%
/// more ink) and `GPUI_FONTS_GAMMA=2.2` (~3% fuller dark text, but ~3% thinner
/// light text, since the gamma is global).
fn text_rendering_mode(dark: bool) -> TextRenderingMode {
    if dark {
        TextRenderingMode::Grayscale
    } else {
        TextRenderingMode::PlatformDefault
    }
}

/// Spacing, radius and layout sizes shared by the views, so the same
/// distances are reused instead of ad-hoc pixel values (4px grid).
pub mod metrics {
    use gpui_kit::{px, Pixels};

    /// Gap between an icon and its label, or tightly related items.
    pub const SPACE_XS: Pixels = px(4.);
    /// Gap inside a control group (buttons in a row, label → value).
    pub const SPACE_SM: Pixels = px(8.);
    /// Gap between rows of a group.
    pub const SPACE_MD: Pixels = px(12.);
    /// Inner padding of a group, gap between groups.
    pub const SPACE_LG: Pixels = px(16.);
    /// Pane padding, gap between major regions.
    pub const SPACE_XL: Pixels = px(24.);

    /// Badges and tags.
    pub const RADIUS_SM: Pixels = px(4.);
    /// Controls, list rows, menu rows, banners.
    pub const RADIUS_MD: Pixels = px(6.);
    /// Groups and cards inside a pane.
    pub const RADIUS_LG: Pixels = px(8.);
    /// Free-standing surfaces (lock card, onboarding window).
    pub const RADIUS_XL: Pixels = px(12.);

    /// Minimum width of title-bar and context menus.
    pub const MENU_MIN_W: Pixels = px(240.);
    /// Width of pickers and buttons in a settings row's control column.
    pub const SETTING_CONTROL_W: Pixels = px(215.);
    /// Readable line length for the item inspector's content column.
    pub const INSPECTOR_MAX_W: Pixels = px(880.);
}
