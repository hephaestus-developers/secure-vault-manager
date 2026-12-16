//! Translation catalogs (`resources/i18n/*.json`), keyed by the English text.
//!
//! The catalogs are flat JSON objects keyed by the English source string, so
//! `tr("Unlock Vault")` returns the source string when no translation exists.
//! Positional placeholders use the `%1`, `%2` … form (see [`tr_args`]).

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
    /// Every supported language, in the order menus list them.
    ///
    /// To add a language: add a variant, extend [`Language::code`] and
    /// [`Language::english_name`], list it here, ship
    /// `resources/i18n/<code>.json`, and translate the English name in every
    /// catalog. Menus and settings pick it up from here.
    pub const ALL: [Language; 2] = [Self::English, Self::Vietnamese];

    /// The UI language until the user picks one (first launch, a missing or
    /// unknown setting). Must match `VaultStorage::default_settings`.
    pub const DEFAULT: Language = Self::Vietnamese;

    /// Catalog file stem and persisted setting value (`en`, `vi`, ...).
    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Vietnamese => "vi",
        }
    }

    /// English name; also the translation key for [`Language::display_name`].
    pub fn english_name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Vietnamese => "Vietnamese",
        }
    }

    /// The language's name in the current UI language
    /// ("English"/"Vietnamese" in English, "Tiếng Anh"/"Tiếng Việt" in Vietnamese).
    pub fn display_name(self) -> SharedString {
        tr(self.english_name())
    }

    /// Parses a persisted code; unknown codes fall back to [`Language::DEFAULT`].
    pub fn from_code(code: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|l| l.code().eq_ignore_ascii_case(code))
            .unwrap_or(Self::DEFAULT)
    }
}

struct Catalog {
    language: Language,
    entries: HashMap<String, String>,
}

static CATALOG: LazyLock<RwLock<Catalog>> = LazyLock::new(|| {
    RwLock::new(Catalog {
        language: Language::DEFAULT,
        entries: load(Language::DEFAULT),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vietnamese_is_the_default_and_the_fallback() {
        assert_eq!(Language::DEFAULT, Language::Vietnamese);
        assert_eq!(Language::from_code(""), Language::Vietnamese);
        assert_eq!(Language::from_code("xx"), Language::Vietnamese);
        // An explicit choice still wins.
        assert_eq!(Language::from_code("en"), Language::English);
    }

    #[test]
    fn every_language_has_a_catalog_and_round_trips() {
        for lang in Language::ALL {
            assert_eq!(Language::from_code(lang.code()), lang);
            let catalog = load(lang);
            assert!(
                !catalog.is_empty(),
                "missing or empty resources/i18n/{}.json",
                lang.code()
            );
            // Every catalog must name every language.
            for named in Language::ALL {
                assert!(
                    catalog.contains_key(named.english_name()),
                    "resources/i18n/{}.json lacks \"{}\"",
                    lang.code(),
                    named.english_name()
                );
            }
        }
        let vi = load(Language::Vietnamese);
        assert_eq!(vi["English"], "Tiếng Anh");
        assert_eq!(vi["Vietnamese"], "Tiếng Việt");
        let en = load(Language::English);
        assert_eq!(en["Vietnamese"], "Vietnamese");
    }
}
