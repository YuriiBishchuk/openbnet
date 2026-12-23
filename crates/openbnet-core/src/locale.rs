// SPDX-License-Identifier: GPL-3.0-or-later
//! The language the user chose for the client: what the publisher's pages,
//! catalog and shop are asked for in. One for the whole program.

use std::sync::RwLock;

/// Written as in the publisher's tables, as in its addresses, and in its own
/// words.
pub struct Locale {
    pub code: &'static str,
    pub dashed: &'static str,
    pub name: &'static str,
}

const fn locale(code: &'static str, dashed: &'static str, name: &'static str) -> Locale {
    Locale { code, dashed, name }
}

/// The languages of the official client, in its order.
pub const ALL: [Locale; 15] = [
    locale("deDE", "de-de", "Deutsch"),
    locale("enGB", "en-gb", "English (UK)"),
    locale("enUS", "en-us", "English (US)"),
    locale("esMX", "es-mx", "Español (AL)"),
    locale("esES", "es-es", "Español (EU)"),
    locale("frFR", "fr-fr", "Français"),
    locale("itIT", "it-it", "Italiano"),
    locale("jaJP", "ja-jp", "日本語"),
    locale("koKR", "ko-kr", "한국어"),
    locale("plPL", "pl-pl", "Polski"),
    locale("ptBR", "pt-br", "Português"),
    locale("ruRU", "ru-ru", "Русский"),
    locale("thTH", "th-th", "ไทย"),
    locale("zhCN", "zh-cn", "简体中文"),
    locale("zhTW", "zh-tw", "繁體中文"),
];

const ENGLISH: usize = 2;

/// Languages the client's own words come in that the publisher does not
/// offer. There is nothing to ask the publisher in them for, so `dashed` is
/// English's, and the pages stay in the language the publisher has them in.
pub const UI_ONLY: [Locale; 1] = [locale("ukUA", "en-us", "Українська")];

/// Every language the client can be in: the publisher's, then its own.
pub fn languages() -> impl Iterator<Item = &'static Locale> {
    ALL.iter().chain(UI_ONLY.iter())
}

static CURRENT: RwLock<&'static Locale> = RwLock::new(&ALL[ENGLISH]);

/// The one called `code`, else English.
pub fn find(code: &str) -> &'static Locale {
    languages().find(|locale| locale.code == code).unwrap_or(&ALL[ENGLISH])
}

pub fn current() -> &'static Locale {
    *CURRENT.read().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn set(code: &str) {
    *CURRENT.write().unwrap_or_else(|poisoned| poisoned.into_inner()) = find(code);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_language_is_english() {
        assert_eq!(find("deDE").dashed, "de-de");
        assert_eq!(find("xxXX").code, "enUS");
        assert_eq!(find("").code, "enUS");
        for locale in &ALL {
            let plain = locale.dashed.replace('-', "");
            assert_eq!(plain, locale.code.to_lowercase());
        }
    }

    /// A language only the client speaks is offered but asked for in English.
    #[test]
    fn a_language_only_of_its_own() {
        assert!(languages().any(|locale| locale.code == "ukUA"));
        assert_eq!(find("ukUA").name, "Українська");
        assert_eq!(find("ukUA").dashed, "en-us");
    }
}
