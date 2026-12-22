//! Interface translations.
//!
//! Every string the app shows lives in `i18n/<code>.json`. English is the
//! base: a key missing from another language falls back to it. Adding a
//! language is a new JSON file plus one line in [`SOURCES`] -- no screen
//! needs editing.

use std::collections::HashMap;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};

/// `(code, file)` for every shipped language. English must stay first.
const SOURCES: &[(&str, &str)] = &[
    ("en", include_str!("../i18n/en.json")),
    ("ru", include_str!("../i18n/ru.json")),
];

/// The preference value meaning "follow the operating system".
pub const SYSTEM: &str = "system";

struct Language {
    code: &'static str,
    strings: HashMap<String, String>,
}

static LANGUAGES: LazyLock<Vec<Language>> = LazyLock::new(|| {
    SOURCES
        .iter()
        .map(|(code, source)| Language {
            code,
            // A malformed file is a build defect, caught by the tests
            // below; at run time it degrades to the English fallback.
            strings: serde_json::from_str(source).unwrap_or_default(),
        })
        .collect()
});

static CURRENT: AtomicUsize = AtomicUsize::new(0);

fn index_of(code: &str) -> usize {
    LANGUAGES
        .iter()
        .position(|language| language.code == code)
        .unwrap_or(0)
}

/// Maps a locale name (`ru_RU.UTF-8`, `ru-RU`) to a shipped language,
/// English when there is none.
fn code_for_locale(locale: &str) -> &'static str {
    let primary = locale
        .split(['_', '-', '.', '@'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    LANGUAGES[index_of(&primary)].code
}

/// Applies a stored preference: a language code, or [`SYSTEM`].
pub fn set_preference(preference: &str) {
    let code = if preference == SYSTEM {
        code_for_locale(&sys_locale::get_locale().unwrap_or_default())
    } else {
        preference
    };
    CURRENT.store(index_of(code), Ordering::Relaxed);
}

/// The code of the language in force.
pub fn current_code() -> &'static str {
    LANGUAGES[current()].code
}

/// `(code, own name)` of every language, in menu order: English, the
/// fallback, closes the list.
pub fn languages() -> impl Iterator<Item = (&'static str, &'static str)> {
    LANGUAGES
        .iter()
        .skip(1)
        .chain(&LANGUAGES[..1])
        .map(|language| {
            let name = language.strings.get("_name").map_or(language.code, |n| n);
            (language.code, name)
        })
}

fn current() -> usize {
    CURRENT.load(Ordering::Relaxed)
}

fn lookup(language: usize, key: &str) -> Option<&'static str> {
    let languages: &'static [Language] = &LANGUAGES;
    languages[language]
        .strings
        .get(key)
        .or_else(|| languages[0].strings.get(key))
        .map(String::as_str)
}

fn fill(template: &str, args: &[(&str, &str)]) -> String {
    // One pass, so a `{placeholder}` inside an argument (a room name) is
    // left alone.
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let found = args.iter().find_map(|(name, value)| {
            rest[1..]
                .strip_prefix(name)
                .and_then(|tail| tail.strip_prefix('}'))
                .map(|tail| (*value, tail))
        });
        match found {
            Some((value, tail)) => {
                out.push_str(value);
                rest = tail;
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The string for `key` in the current language. An unknown key shows as
/// itself, so a typo is visible rather than blank.
pub fn tr(key: &str) -> String {
    trf(key, &[])
}

/// [`tr`] with `{name}` placeholders replaced.
pub fn trf(key: &str, args: &[(&str, &str)]) -> String {
    trf_at(current(), key, args)
}

/// [`trf`] in an explicit language, for tests that must not depend on the
/// process-wide setting.
pub fn trf_in(code: &str, key: &str, args: &[(&str, &str)]) -> String {
    trf_at(index_of(code), key, args)
}

fn trf_at(language: usize, key: &str, args: &[(&str, &str)]) -> String {
    lookup(language, key).map_or_else(|| key.to_owned(), |text| fill(text, args))
}

fn plural_form(rule: &str, n: usize) -> &'static str {
    match rule {
        "east-slavic" => match (n % 10, n % 100) {
            (1, hundred) if hundred != 11 => "one",
            (2..=4, hundred) if !(12..=14).contains(&hundred) => "few",
            _ => "many",
        },
        _ if n == 1 => "one",
        _ => "other",
    }
}

/// The counted form of `key` (`key.one`, `key.few`, ...), with `{n}`
/// filled in.
pub fn trn(key: &str, n: usize) -> String {
    trn_at(current(), key, n)
}

fn trn_at(language: usize, key: &str, n: usize) -> String {
    let rule = lookup(language, "_plural").unwrap_or("one-other");
    let form = plural_form(rule, n);
    let number = n.to_string();
    let full = format!("{key}.{form}");
    if LANGUAGES[language].strings.contains_key(&full) {
        return trf_at(language, &full, &[("n", &number)]);
    }
    // Untranslated: English, by English rules.
    let english = format!("{key}.{}", plural_form("one-other", n));
    trf_at(0, &english, &[("n", &number)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_parses_and_has_only_known_keys() {
        for (code, source) in SOURCES {
            let strings: HashMap<String, String> =
                serde_json::from_str(source).unwrap_or_else(|e| panic!("{code}: {e}"));
            for key in strings.keys() {
                // `few`/`many` are forms English has no use for.
                let base = key.replace(".few", ".other").replace(".many", ".other");
                assert!(
                    LANGUAGES[0].strings.contains_key(&base),
                    "{code}: {key} is not in en.json"
                );
            }
        }
    }

    #[test]
    fn russian_translates_every_english_key() {
        let ru = &LANGUAGES[index_of("ru")].strings;
        for key in LANGUAGES[0].strings.keys() {
            if !key.ends_with(".other") {
                assert!(ru.contains_key(key), "ru.json lacks {key}");
            }
        }
    }

    #[test]
    fn russian_counts_decline() {
        let ru = index_of("ru");
        let word = |n| trn_at(ru, "members.members", n);
        assert_eq!(word(1), "1 УЧАСТНИК");
        assert_eq!(word(2), "2 УЧАСТНИКА");
        assert_eq!(word(5), "5 УЧАСТНИКОВ");
        assert_eq!(word(11), "11 УЧАСТНИКОВ");
        assert_eq!(word(21), "21 УЧАСТНИК");
        assert_eq!(word(112), "112 УЧАСТНИКОВ");
    }

    #[test]
    fn unknown_locales_and_keys_fall_back() {
        assert_eq!(code_for_locale("ru_RU.UTF-8"), "ru");
        assert_eq!(code_for_locale("ru-RU"), "ru");
        assert_eq!(code_for_locale("de_DE"), "en");
        assert_eq!(code_for_locale("C"), "en");
        assert_eq!(trf_in("ru", "no.such.key", &[]), "no.such.key");
    }

    #[test]
    fn arguments_are_not_expanded_twice() {
        assert_eq!(
            fill("#{name} {x}", &[("name", "{x}"), ("x", "y")]),
            "#{x} y"
        );
    }
}
