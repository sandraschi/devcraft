//! DevCraft interface translations.
//!
//! The engine and the row format live in `craft-i18n-tsv`, shared with the
//! other fleet apps. This module supplies DevCraft's own catalogs and picks
//! the locales the picker offers.

pub use craft_i18n_tsv::{
    active, check_all, fmt, match_tags, offered, pseudo, set_active, system_lang, t, tc, tid, trn,
    Lang,
};

/// The embedded catalogs, `(locale code, TSV text)`.
pub static CATALOGS: &[(&str, &str)] = &[
    ("en", include_str!("../i18n/en.tsv")),
    ("de", include_str!("../i18n/de.tsv")),
    ("fr", include_str!("../i18n/fr.tsv")),
    ("es", include_str!("../i18n/es.tsv")),
    ("ja", include_str!("../i18n/ja.tsv")),
    ("ko", include_str!("../i18n/ko.tsv")),
    ("zh", include_str!("../i18n/zh.tsv")),
];

/// Locales the picker offers: those whose script the bundled font draws.
pub static OFFERED: &[Lang] = &[Lang::En, Lang::De, Lang::Fr, Lang::Es];

/// Install the catalogs. Called once before the first frame.
pub fn init() {
    craft_i18n_tsv::init(CATALOGS, OFFERED);
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn engine() -> craft_i18n_tsv::I18n {
        let (i18n, problems) = craft_i18n_tsv::I18n::new(CATALOGS, OFFERED);
        assert!(problems.is_empty(), "{problems:?}");
        i18n
    }

    #[test]
    fn catalogs_parse_clean() {
        let i18n = engine();
        assert!(i18n.check_all().is_empty(), "{:?}", i18n.check_all());
    }

    #[test]
    fn every_english_row_resolves_in_every_locale() {
        let i18n = engine();
        for lang in Lang::ALL {
            assert!(!i18n.t(lang, "Fleet").is_empty());
            assert_eq!(i18n.t(lang, "No such key anywhere"), "No such key anywhere");
        }
        assert_ne!(i18n.t(Lang::De, "Fleet"), "Fleet");
    }
}
