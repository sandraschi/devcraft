//! DevCraft interface translations, on `craft-i18n` (storytold/craft-libs).
//!
//! The engine, the TSV row format, CLDR plural rules and locale matching live
//! in `craft-i18n`. This module keeps the small fleet-facing shape the app was
//! written against (`Lang`, `t`, `trn`, `fmt`, `offered`, and the frame-scoped
//! `set_active`/`active`) so call sites do not care which engine is under
//! them, and supplies DevCraft's own catalogs.

use std::sync::{
    atomic::{AtomicU8, Ordering},
    LazyLock,
};

/// A locale the app can offer, mapping to a craft-i18n locale code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Lang {
    #[default]
    En,
    De,
    Fr,
    Es,
    Ja,
    Ko,
    Zh,
}

impl Lang {
    pub const ALL: [Self; 7] = [
        Self::En,
        Self::De,
        Self::Fr,
        Self::Es,
        Self::Ja,
        Self::Ko,
        Self::Zh,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::De => "de",
            Self::Fr => "fr",
            Self::Es => "es",
            Self::Ja => "ja",
            Self::Ko => "ko",
            Self::Zh => "zh",
        }
    }

    /// Name in its own language, ASCII only: the bundled UI fonts draw Latin,
    /// so a CJK name would render as boxes.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::De => "Deutsch",
            Self::Fr => "Francais",
            Self::Es => "Espanol",
            Self::Ja => "Nihongo",
            Self::Ko => "Hangugeo",
            Self::Zh => "Zhongwen",
        }
    }

    /// Parse a saved code or system tag: case-insensitive, `_` or `-`
    /// separators, region and script stripped. Unknown tags are English.
    pub fn from_code(code: &str) -> Self {
        let base = code
            .trim()
            .split(['-', '_'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        match base.as_str() {
            "de" => Self::De,
            "fr" => Self::Fr,
            "es" => Self::Es,
            "ja" => Self::Ja,
            "ko" => Self::Ko,
            "zh" => Self::Zh,
            _ => Self::En,
        }
    }

    fn to_craft(self) -> craft_i18n::Lang {
        ENGINE
            .from_code(self.code())
            .unwrap_or(craft_i18n::Lang::EN)
    }
}

/// The catalogs, one entry per locale.
static EMBEDDED: &craft_i18n::Embedded = &[
    ("en", "", include_str!("../i18n/en.tsv")),
    ("de", "", include_str!("../i18n/de.tsv")),
    ("fr", "", include_str!("../i18n/fr.tsv")),
    ("es", "", include_str!("../i18n/es.tsv")),
    ("ja", "", include_str!("../i18n/ja.tsv")),
    ("ko", "", include_str!("../i18n/ko.tsv")),
    ("zh", "", include_str!("../i18n/zh.tsv")),
];

/// Locales the picker offers: those whose script the bundled font draws.
pub static OFFERED: &[Lang] = &[
    Lang::En,
    Lang::De,
    Lang::Fr,
    Lang::Es,
    Lang::Ja,
    Lang::Ko,
    Lang::Zh,
];

static ENGINE: LazyLock<craft_i18n::I18n> = LazyLock::new(|| {
    let offered: Vec<&str> = OFFERED.iter().map(|l| l.code()).collect();
    let (i18n, problems) = craft_i18n::I18n::new(EMBEDDED, &offered);
    for p in &problems {
        eprintln!("translation catalog: {p}");
    }
    i18n
});

/// Warm the catalogs at startup so the first frame does not pay for parsing.
pub fn init() {
    LazyLock::force(&ENGINE);
}

/// English-as-key lookup. Never fails.
pub fn t(lang: Lang, key: &str) -> String {
    ENGINE.t(lang.to_craft(), key).to_string()
}

/// Lookup with context: a `menu` row wins over the plain row.
pub fn tc(lang: Lang, context: &str, key: &str) -> String {
    ENGINE.tc(lang.to_craft(), context, key).to_string()
}

/// Plural lookup: `one` and `other` are the English forms, `n` picks the
/// locale's CLDR form.
pub fn trn(lang: Lang, one: &str, other: &str, n: i64) -> String {
    let count = u64::try_from(n.max(0)).unwrap_or(0);
    ENGINE.trn(lang.to_craft(), count, one, other)
}

/// Fill `{name}` placeholders in one pass.
pub fn fmt(template: &str, args: &[(&str, &str)]) -> String {
    craft_i18n::fmt(template, args)
}

/// The machine's preferred interface locale, English when nothing matches.
pub fn system_lang() -> Lang {
    Lang::from_code(ENGINE.code(ENGINE.system_lang()))
}

/// The locales the picker offers.
pub fn offered() -> &'static [Lang] {
    OFFERED
}

/// Every problem found while parsing the catalogs.
pub fn check_all() -> Vec<String> {
    ENGINE.check_all()
}

/// The active interface locale, set once per frame by the app shell.
///
/// Page modules draw from their own state with no handle to the app, so they
/// read this instead of threading a locale through every signature. A
/// single-threaded egui frame writes and reads it on the same thread.
static ACTIVE: AtomicU8 = AtomicU8::new(u8::MAX);

/// Stamp the active locale for this frame.
pub fn set_active(lang: Lang) {
    ACTIVE.store(lang as u8, Ordering::Relaxed);
}

/// The locale stamped for this frame, English before the shell sets one.
pub fn active() -> Lang {
    match ACTIVE.load(Ordering::Relaxed) {
        0 => Lang::En,
        1 => Lang::De,
        2 => Lang::Fr,
        3 => Lang::Es,
        4 => Lang::Ja,
        5 => Lang::Ko,
        6 => Lang::Zh,
        _ => Lang::En,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn catalogs_parse_clean() {
        assert!(check_all().is_empty(), "{:?}", check_all());
    }

    #[test]
    fn every_locale_resolves_and_missing_text_stays_english() {
        for lang in Lang::ALL {
            assert!(!t(lang, "Fleet").is_empty());
            assert_eq!(t(lang, "No such key anywhere"), "No such key anywhere");
        }
        assert_ne!(t(Lang::De, "Fleet"), "Fleet");
    }

    #[test]
    fn plurals_come_from_cldr() {
        assert_eq!(trn(Lang::En, "{n} item", "{n} items", 1), "1 item");
        assert_eq!(trn(Lang::En, "{n} item", "{n} items", 4), "4 items");
    }

    #[test]
    fn active_locale_round_trips() {
        set_active(Lang::De);
        assert_eq!(active(), Lang::De);
        set_active(Lang::En);
        assert_eq!(active(), Lang::En);
    }
}
