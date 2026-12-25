//! Which languages there are, and the one in use.

use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A language the interface can be shown in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    English,
    Spanish,
    Portuguese,
    French,
    German,
    Japanese,
    Chinese,
    Hindi,
    Indonesian,
    Bengali,
    Arabic,
}

impl Language {
    /// In the order they are offered.
    pub const ALL: [Self; 11] = [
        Self::English,
        Self::Spanish,
        Self::Portuguese,
        Self::French,
        Self::German,
        Self::Japanese,
        Self::Chinese,
        Self::Hindi,
        Self::Indonesian,
        Self::Bengali,
        Self::Arabic,
    ];

    /// Its locale: the name of its file, and what the settings keep.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Spanish => "es",
            Self::Portuguese => "pt-BR",
            Self::French => "fr",
            Self::German => "de",
            Self::Japanese => "ja",
            Self::Chinese => "zh-CN",
            Self::Hindi => "hi",
            Self::Indonesian => "id",
            Self::Bengali => "bn",
            Self::Arabic => "ar",
        }
    }

    /// Whether it is written from right to left.
    #[must_use]
    pub const fn is_rtl(self) -> bool {
        matches!(self, Self::Arabic)
    }

    /// What it calls itself.
    #[must_use]
    pub fn own_name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Spanish => "Español",
            Self::Portuguese => "Português (Brasil)",
            Self::French => "Français",
            Self::German => "Deutsch",
            Self::Japanese => "日本語",
            Self::Chinese => "简体中文",
            Self::Hindi => "हिन्दी",
            Self::Indonesian => "Bahasa Indonesia",
            Self::Bengali => "বাংলা",
            Self::Arabic => "العربية",
        }
    }

    /// Its English name.
    #[must_use]
    pub fn english_name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Spanish => "Spanish",
            Self::Portuguese => "Portuguese",
            Self::French => "French",
            Self::German => "German",
            Self::Japanese => "Japanese",
            Self::Chinese => "Chinese",
            Self::Hindi => "Hindi",
            Self::Indonesian => "Indonesian",
            Self::Bengali => "Bengali",
            Self::Arabic => "Arabic",
        }
    }

    /// The translations, `{"English": "translation"}`; `None` for English, which is in the code.
    #[must_use]
    pub fn source(self) -> Option<&'static str> {
        match self {
            Self::English => None,
            Self::Spanish => Some(include_str!("../locales/es.json")),
            Self::Portuguese => Some(include_str!("../locales/pt-BR.json")),
            Self::French => Some(include_str!("../locales/fr.json")),
            Self::German => Some(include_str!("../locales/de.json")),
            Self::Japanese => Some(include_str!("../locales/ja.json")),
            Self::Chinese => Some(include_str!("../locales/zh-CN.json")),
            Self::Hindi => Some(include_str!("../locales/hi.json")),
            Self::Indonesian => Some(include_str!("../locales/id.json")),
            Self::Bengali => Some(include_str!("../locales/bn.json")),
            Self::Arabic => Some(include_str!("../locales/ar.json")),
        }
    }

    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|language| language.id() == id)
    }

    /// The language of a locale such as `es-MX` or `zh_Hans_CN`, if it is one of these.
    #[must_use]
    pub fn from_locale(locale: &str) -> Option<Self> {
        let language = locale.split(['-', '_', '.']).next()?;
        // Its older code.
        let language = if language == "in" { "id" } else { language };
        Self::ALL.into_iter().find(|known| {
            let id = known.id();
            id.split('-').next().unwrap_or(id) == language
        })
    }

    /// The first of the languages this computer is set to that is one of these, else English.
    #[must_use]
    pub fn system() -> Self {
        sys_locale::get_locales()
            .find_map(|locale| Self::from_locale(&locale))
            .unwrap_or(Self::English)
    }
}

static CURRENT: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static HERE: Cell<Option<Language>> = const { Cell::new(None) };
}

/// The language texts are in now.
#[must_use]
pub fn current() -> Language {
    HERE.get()
        .unwrap_or_else(|| Language::ALL[CURRENT.load(Ordering::Relaxed)])
}

/// Shows texts in `language` from now on. What is on screen must be drawn again.
pub fn set(language: Language) {
    CURRENT.store(language as usize, Ordering::Relaxed);
}

/// Runs `body` with texts in `language` on this thread only: tests run beside each other.
pub fn with<T>(language: Language, body: impl FnOnce() -> T) -> T {
    struct Back(Option<Language>);
    impl Drop for Back {
        fn drop(&mut self) {
            HERE.set(self.0);
        }
    }
    let _back = Back(HERE.replace(Some(language)));
    body()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_computer_s_locale_finds_its_language() {
        for (locale, language) in [
            ("en-US", Some(Language::English)),
            ("es-MX", Some(Language::Spanish)),
            ("pt-PT", Some(Language::Portuguese)),
            ("zh-Hans-CN", Some(Language::Chinese)),
            ("in_ID.UTF-8", Some(Language::Indonesian)),
            ("da-DK", None),
            ("", None),
        ] {
            assert_eq!(Language::from_locale(locale), language, "{locale}");
        }
    }

    #[test]
    fn ids_and_order_match() {
        for (ix, language) in Language::ALL.into_iter().enumerate() {
            assert_eq!(language as usize, ix);
            assert_eq!(Language::from_id(language.id()), Some(language));
        }
    }

    #[test]
    fn a_language_is_used_only_inside() {
        with(Language::German, || {
            assert_eq!(current(), Language::German);
        });
        assert_eq!(current(), Language::English);
    }
}
