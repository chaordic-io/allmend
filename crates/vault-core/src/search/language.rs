// SPDX-License-Identifier: AGPL-3.0-or-later
//! The stemmer of the device's UI language (R-3.2.29). Every UI locale has a Snowball stemmer
//! (Tantivy's): English, German (also for `de-CH`), French, Italian, Spanish, Dutch, Swedish,
//! Danish, Norwegian (`nb`), Finnish; another language is matched unstemmed. The web build has no
//! stemmer (it searches as R-3.2.24 does, docs/SPEC.md R-3.2.29).

use std::collections::HashMap;

/// A stemmer language, by the UI locale's language subtag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Lang {
    Danish,
    Dutch,
    English,
    Finnish,
    French,
    German,
    Italian,
    Norwegian,
    Portuguese,
    Spanish,
    Swedish,
}

impl Lang {
    /// The language of a locale (`de-CH`, `nb`, `en_GB.UTF-8`), or `None` when it has no
    /// stemmer.
    pub(crate) fn for_locale(locale: &str) -> Option<Self> {
        let tag = locale
            .split(['-', '_', '.'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        Some(match tag.as_str() {
            "da" => Self::Danish,
            "nl" => Self::Dutch,
            "en" => Self::English,
            "fi" => Self::Finnish,
            "fr" => Self::French,
            "de" | "gsw" => Self::German,
            "it" => Self::Italian,
            "nb" | "nn" | "no" => Self::Norwegian,
            "pt" => Self::Portuguese,
            "es" => Self::Spanish,
            "sv" => Self::Swedish,
            _ => return None,
        })
    }

    /// Its name, as `allmend index status` shows it and the index folder is named.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Danish => "danish",
            Self::Dutch => "dutch",
            Self::English => "english",
            Self::Finnish => "finnish",
            Self::French => "french",
            Self::German => "german",
            Self::Italian => "italian",
            Self::Norwegian => "norwegian",
            Self::Portuguese => "portuguese",
            Self::Spanish => "spanish",
            Self::Swedish => "swedish",
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn tantivy(self) -> tantivy::tokenizer::Language {
        use tantivy::tokenizer::Language as T;
        match self {
            Self::Danish => T::Danish,
            Self::Dutch => T::Dutch,
            Self::English => T::English,
            Self::Finnish => T::Finnish,
            Self::French => T::French,
            Self::German => T::German,
            Self::Italian => T::Italian,
            Self::Norwegian => T::Norwegian,
            Self::Portuguese => T::Portuguese,
            Self::Spanish => T::Spanish,
            Self::Swedish => T::Swedish,
        }
    }
}

/// The name of an optional language: `none` without a stemmer.
pub(crate) fn lang_name(lang: Option<Lang>) -> &'static str {
    lang.map_or("none", Lang::name)
}

/// Stems normalised words (NFC lower case) in one language, remembering each word's stem.
pub(crate) struct Stemmer {
    #[cfg(not(target_arch = "wasm32"))]
    analyzer: Option<tantivy::tokenizer::TextAnalyzer>,
    cache: HashMap<String, String>,
}

impl Stemmer {
    /// A stemmer for `lang`; `None` (and the web build) gives every word back as it is.
    pub(crate) fn new(lang: Option<Lang>) -> Self {
        #[cfg(target_arch = "wasm32")]
        let _ = lang;
        Self {
            #[cfg(not(target_arch = "wasm32"))]
            analyzer: lang.map(|l| {
                tantivy::tokenizer::TextAnalyzer::builder(
                    tantivy::tokenizer::RawTokenizer::default(),
                )
                .filter(tantivy::tokenizer::Stemmer::new(l.tantivy()))
                .build()
            }),
            cache: HashMap::new(),
        }
    }

    /// The stem of `word` (already normalised).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn stem(&mut self, word: &str) -> String {
        use tantivy::tokenizer::TokenStream as _;
        if let Some(s) = self.cache.get(word) {
            return s.clone();
        }
        let stem = match self.analyzer.as_mut() {
            Some(analyzer) => {
                let mut stream = analyzer.token_stream(word);
                if stream.advance() {
                    stream.token().text.clone()
                } else {
                    word.to_owned()
                }
            }
            None => word.to_owned(),
        };
        self.cache.insert(word.to_owned(), stem.clone());
        stem
    }

    /// The word itself: the web build has no stemmer.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn stem(&mut self, word: &str) -> String {
        self.cache
            .entry(word.to_owned())
            .or_insert_with(|| word.to_owned())
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ui_locale_has_a_stemmer() {
        // R-3.2.29: the 12 catalogue locales; de-CH stems as German, nb as Norwegian.
        let cases = [
            ("en-US", Lang::English),
            ("en-GB", Lang::English),
            ("de-DE", Lang::German),
            ("de-CH", Lang::German),
            ("fr-FR", Lang::French),
            ("it-IT", Lang::Italian),
            ("es-ES", Lang::Spanish),
            ("nl-NL", Lang::Dutch),
            ("sv", Lang::Swedish),
            ("da", Lang::Danish),
            ("nb", Lang::Norwegian),
            ("fi", Lang::Finnish),
            ("de_CH.UTF-8", Lang::German),
        ];
        for (locale, lang) in cases {
            assert_eq!(Lang::for_locale(locale), Some(lang), "{locale}");
        }
        assert_eq!(Lang::for_locale("ja-JP"), None);
        assert_eq!(Lang::for_locale(""), None);
        assert_eq!(lang_name(None), "none");
        assert_eq!(lang_name(Some(Lang::Norwegian)), "norwegian");
    }

    #[test]
    fn stems_in_the_language_and_keeps_words_without_one() {
        let mut en = Stemmer::new(Some(Lang::English));
        assert_eq!(en.stem("planning"), "plan");
        assert_eq!(en.stem("planning"), "plan");
        let mut de = Stemmer::new(Some(Lang::German));
        assert_eq!(de.stem("häuser"), de.stem("haus"));
        let mut none = Stemmer::new(None);
        assert_eq!(none.stem("planning"), "planning");
    }
}
