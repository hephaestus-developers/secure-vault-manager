//! Translation catalogs (`resources/i18n/*.json`), keyed by the English text.
//!
//! The catalogs are flat JSON objects keyed by the English source string, so
//! `tr("Unlock Vault")` returns the source string when no translation exists.
//! Positional placeholders use Qt's `%1`, `%2` … form (see [`tr_args`]).

use std::{
    collections::HashMap,
    sync::{LazyLock, RwLock},
};

use gpui_kit::SharedString;
use svm_domain::JsonValue;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    English,
    Vietnamese,
}

impl Language {
    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Vietnamese => "vi",
        }
    }

    pub fn from_code(code: &str) -> Self {
        if code.eq_ignore_ascii_case("vi") {
            Self::Vietnamese
        } else {
            Self::English
        }
    }
}

struct Catalog {
    language: Language,
    entries: HashMap<String, String>,
}

static CATALOG: LazyLock<RwLock<Catalog>> = LazyLock::new(|| {
    RwLock::new(Catalog {
        language: Language::English,
        entries: load(Language::English),
    })
});

fn load(language: Language) -> HashMap<String, String> {
    let path = format!("i18n/{}.json", language.code());
    let Some(bytes) = crate::assets::resource(&path) else {
        return HashMap::new();
    };
    let Ok(json) = JsonValue::parse(&String::from_utf8_lossy(bytes)) else {
        return HashMap::new();
    };
    json.as_object()
        .map(|pairs| {
            pairs
                .iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

pub fn set_language(language: Language) {
    let entries = load(language);
    if let Ok(mut cat) = CATALOG.write() {
        cat.language = language;
        cat.entries = entries;
    }
}

pub fn language() -> Language {
    CATALOG
        .read()
        .map(|c| c.language)
        .unwrap_or(Language::English)
}

/// Translates `key`. Returns the key itself when it has no translation.
pub fn tr(key: &str) -> SharedString {
    CATALOG
        .read()
        .ok()
        .and_then(|c| c.entries.get(key).cloned())
        .unwrap_or_else(|| key.to_string())
        .into()
}

/// Translates `key` and substitutes `%1`, `%2` … with `args`.
pub fn tr_args(key: &str, args: &[&str]) -> SharedString {
    let mut text = tr(key).to_string();
    // Replace higher indices first so `%1` does not clobber `%10`.
    for (i, arg) in args.iter().enumerate().rev() {
        text = text.replace(&format!("%{}", i + 1), arg);
    }
    text.into()
}
