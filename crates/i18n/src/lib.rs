//! The languages of the interface.
//!
//! Every text a user sees is written `tr!("Download")` in the code, in English. That text is
//! also its key: `locales/<language>.json` has its translation, and a text without one is shown
//! in English. Values go in as with `format!`: `tr!("Remove {name}?")`. A translation names the
//! same values, in the order its language needs; `{}` twice are `{0}` and `{1}` there.
//!
//! A word that other languages have two for says where it is: `tr!("Light" in "effort")`, with the
//! key `Light|effort`.
//!
//! What the model reads or writes, the log and names of products are not translated. This crate's
//! test `translations` checks that nothing else is left out, and that no translation is missing
//! or left over.

mod language;

// `tr!` names this crate from outside, also in the tests here.
#[cfg(test)]
extern crate self as i18n;

use std::collections::HashMap;
use std::sync::OnceLock;

pub use i18n_macros::tr;
pub use language::{Language, current, set, with};

type Texts = HashMap<&'static str, &'static str>;

/// The translations of `language`; none for English.
fn texts(language: Language) -> &'static Texts {
    static TEXTS: [OnceLock<Texts>; Language::ALL.len()] =
        [const { OnceLock::new() }; Language::ALL.len()];
    TEXTS[language as usize].get_or_init(|| {
        language
            .source()
            .map_or_else(Texts::new, |source| match serde_json::from_str(source) {
                // Texts without anything to unescape stay where they are in the program; the
                // others are kept for as long as it runs.
                Ok(texts) => {
                    let texts: HashMap<String, String> = texts;
                    let keep = |text: String| -> &'static str { text.leak() };
                    texts
                        .into_iter()
                        .map(|(key, text)| {
                            // `filled` takes the braces of a text with values for what they are;
                            // one without is shown as it is here.
                            let mut text = if values(&key).is_empty() {
                                filled(&text, &[])
                            } else {
                                text
                            };
                            // The dot or crescent a Hindi word may end in is drawn past the
                            // text's width, and GPUI then breaks a label that fits in two. A
                            // thin space makes room for it.
                            if text.ends_with(['\u{901}', '\u{902}']) {
                                text.push('\u{2009}');
                            }
                            (keep(key), keep(text))
                        })
                        .collect()
                }
                Err(_) => Texts::new(),
            })
    })
}

/// A text of the interface where `tr!` can't be: in a constant, or in one that the model reads in
/// English too. It stays English; [`of`] translates it where it is shown.
#[macro_export]
macro_rules! mark {
    ($text:literal) => {
        $text
    };
}

/// A text written with [`mark!`] in the current language; any other text as it is.
#[must_use]
pub fn of(text: &str) -> &str {
    texts(current()).get(text).copied().unwrap_or(text)
}

/// The English of a text shown in the current language, for a search to find it by both.
#[must_use]
pub fn english(text: &str) -> Option<&'static str> {
    static ENGLISH: [OnceLock<Texts>; Language::ALL.len()] =
        [const { OnceLock::new() }; Language::ALL.len()];
    let language = current();
    let english = ENGLISH[language as usize].get_or_init(|| {
        let mut pairs: Vec<_> = texts(language)
            .iter()
            .map(|(key, text)| (*text, *key))
            .collect();
        // Two English texts may share a translation: always the same one of them.
        pairs.sort_unstable_by(|a, b| b.cmp(a));
        pairs.into_iter().collect()
    });
    english.get(text).copied()
}

/// `key` in the current language. For `tr!`: `english` is the text without doubled braces.
#[doc(hidden)]
#[must_use]
pub fn text(key: &'static str, english: &'static str) -> &'static str {
    texts(current()).get(key).copied().unwrap_or(english)
}

/// `key` in the current language, with its values by name or number. For `tr!`.
#[doc(hidden)]
#[must_use]
pub fn fill(key: &str, values: &[(&str, String)]) -> String {
    filled(texts(current()).get(key).copied().unwrap_or(key), values)
}

fn filled(text: &str, values: &[(&str, String)]) -> String {
    let mut out = String::with_capacity(text.len() + 32);
    let mut unnamed = 0;
    let mut rest = text;
    while let Some(at) = rest.find(['{', '}']) {
        out.push_str(&rest[..at]);
        let found = &rest[at..];
        if let Some(after) = found.strip_prefix("{{") {
            out.push('{');
            rest = after;
            continue;
        }
        if let Some(after) = found.strip_prefix("}}") {
            out.push('}');
            rest = after;
            continue;
        }
        let Some(end) = found.find('}').filter(|end| *end > 0) else {
            rest = &found[1..];
            continue;
        };
        let place = found[1..end].split(':').next().unwrap_or_default().trim();
        let numbered;
        let name = if place.is_empty() {
            numbered = unnamed.to_string();
            unnamed += 1;
            &numbered
        } else {
            place
        };
        if let Some((_, value)) = values.iter().find(|(given, _)| *given == name) {
            out.push_str(value);
        }
        rest = &found[end + 1..];
    }
    out.push_str(rest);
    out
}

/// The values a text names, sorted: a translation must have the same.
#[must_use]
pub fn values(text: &str) -> Vec<String> {
    let mut unnamed = 0;
    let mut names = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('{') {
        let found = &rest[at..];
        if let Some(after) = found.strip_prefix("{{") {
            rest = after;
            continue;
        }
        let Some(end) = found.find('}') else { break };
        let place = found[1..end].split(':').next().unwrap_or_default().trim();
        if place.is_empty() {
            names.push(unnamed.to_string());
            unnamed += 1;
        } else {
            names.push(place.to_owned());
        }
        rest = &found[end + 1..];
    }
    names.sort();
    names
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn english_is_what_the_code_says() {
        let name = "Sculta";
        assert_eq!(tr!("Download"), "Download");
        assert_eq!(tr!("Remove {name}?"), "Remove Sculta?");
        assert_eq!(tr!("{} of {total}", 1, total = 2), "1 of 2");
        assert_eq!(tr!("{:.1} GB {{x}}", 1.25), "1.2 GB {x}");
        assert_eq!(tr!("{{x}}"), "{x}");
        assert_eq!(tr!("Light" in "effort"), "Light");
    }

    #[test]
    fn a_translation_shows_single_braces() {
        for language in Language::ALL {
            with(language, || {
                let text = tr!("It must be a JSON object, like {{\"mcpServers\": {{…}}}}.");
                assert!(text.contains(r#"{"mcpServers": {…}}"#), "{text}");
            });
        }
    }

    #[test]
    fn a_text_without_a_translation_stays_english() {
        with(Language::Spanish, || {
            let name = "Sculta";
            assert_eq!(tr!("no such text"), "no such text");
            assert_eq!(
                tr!("{{no}} such {name}, {:.0}%", 41.7),
                "{no} such Sculta, 42%"
            );
        });
    }

    #[test]
    fn values_go_where_the_translation_wants_them() {
        let values = [("0", "1".to_owned()), ("1", "2".to_owned())];
        assert_eq!(fill("{1} / {0}", &values), "2 / 1");
        assert_eq!(fill("{} / {}", &values), "1 / 2");
        assert_eq!(
            super::values("{b:.0} {} {{x}} {a} {}"),
            ["0", "1", "a", "b"]
        );
    }

    #[test]
    fn a_translation_leads_back_to_its_english() {
        with(Language::Spanish, || {
            assert_eq!(english("Descargar"), Some("Download"));
            assert_eq!(english("no such text"), None);
        });
    }

    #[test]
    fn every_file_can_be_read() {
        for language in Language::ALL {
            if let Some(source) = language.source() {
                let texts: Result<HashMap<String, String>, _> = serde_json::from_str(source);
                assert!(texts.is_ok(), "{language:?}: {texts:?}");
            }
        }
    }
}
