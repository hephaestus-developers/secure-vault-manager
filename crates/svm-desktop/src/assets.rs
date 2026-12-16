//! Asset source: the application's own SVG icons and translation catalogs,
//! embedded at build time, layered over the GPUI Kit default assets (the icons
//! the stock components draw).

use std::{borrow::Cow, collections::HashMap, sync::LazyLock};

use gpui_kit::{AssetSource, Result, SharedString};

mod embedded {
    include!(concat!(env!("OUT_DIR"), "/embedded_resources.rs"));
}

/// Base icon name (file stem without directory) → asset path.
static ICON_INDEX: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
    let mut map = HashMap::new();
    for (path, _) in embedded::FILES {
        if let Some(rest) = path.strip_prefix("icons/") {
            if let Some(stem) = rest.rsplit('/').next().and_then(|f| f.strip_suffix(".svg")) {
                map.entry(stem).or_insert(*path);
            }
        }
    }
    map
});

/// Returns the raw bytes of an embedded resource, e.g. `i18n/vi.json`.
pub fn resource(path: &str) -> Option<&'static [u8]> {
    embedded::FILES
        .iter()
        .find(|(p, _)| *p == path)
        .map(|(_, b)| *b)
}

/// Returns all embedded font binaries (`resources/fonts/*.ttf`) for GPUI registration.
pub fn font_bytes() -> Vec<Cow<'static, [u8]>> {
    embedded::FILES
        .iter()
        .filter(|(p, _)| p.starts_with("fonts/"))
        .map(|(_, b)| Cow::Borrowed(*b))
        .collect()
}

/// Resolves an icon by base name (`copy`, `category_login`, …) to its asset
/// path. Monochrome icons are tinted at draw time, so the theme-neutral file
/// is preferred; `_dark` is the fallback for icons shipped only in variants.
pub fn icon_path(name: &str) -> SharedString {
    if let Some(path) = ICON_INDEX.get(name) {
        return SharedString::new_static(path);
    }
    if let Some(path) = ICON_INDEX.get(format!("{name}_dark").as_str()) {
        return SharedString::new_static(path);
    }
    SharedString::new_static("icons/actions/info.svg")
}

/// Resolves a multi-colour icon (rendered as an image, not tinted) for the
/// given appearance.
pub fn themed_image_path(name: &str, dark: bool) -> SharedString {
    let suffix = if dark { "_dark" } else { "_light" };
    if let Some(path) = ICON_INDEX.get(format!("{name}{suffix}").as_str()) {
        return SharedString::new_static(path);
    }
    icon_path(name)
}

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(bytes) = resource(path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut out: Vec<SharedString> = embedded::FILES
            .iter()
            .filter(|(p, _)| p.starts_with(path))
            .map(|(p, _)| SharedString::new_static(p))
            .collect();
        out.extend(gpui_kit::assets::Assets.list(path)?);
        Ok(out)
    }
}
