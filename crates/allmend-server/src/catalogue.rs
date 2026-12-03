// SPDX-License-Identifier: AGPL-3.0-or-later
//! The message catalogue for the HTML pages allmend-server serves (the OAuth sign-in and consent pages).
//! One TOML file per locale in `crates/allmend-server/locales/`, compiled in; the locale is picked from
//! `Accept-Language`, falling back to en-US. Text is never hard-coded in the pages (E8).

use std::collections::HashMap;
use std::sync::OnceLock;

/// The locales that have a catalogue, with their files. The first is the fallback.
const FILES: &[(&str, &str)] = &[
    // en-US first: the fallback. Within a language the first file is the one a bare or other
    // regional tag gets (`en`, `en-AU` → en-US; `de`, `de-AT` → de-DE), as in the app (R-3.6.5).
    ("en-US", include_str!("../locales/en-US.toml")),
    ("en-GB", include_str!("../locales/en-GB.toml")),
    ("de-DE", include_str!("../locales/de-DE.toml")),
    ("de-CH", include_str!("../locales/de-CH.toml")),
    ("fr-FR", include_str!("../locales/fr-FR.toml")),
    ("it-IT", include_str!("../locales/it-IT.toml")),
    ("es-ES", include_str!("../locales/es-ES.toml")),
    ("nl-NL", include_str!("../locales/nl-NL.toml")),
    ("sv", include_str!("../locales/sv.toml")),
    ("da", include_str!("../locales/da.toml")),
    ("nb", include_str!("../locales/nb.toml")),
    ("fi", include_str!("../locales/fi.toml")),
];

/// One locale's messages.
#[derive(Debug)]
pub struct Messages {
    lang: String,
    texts: HashMap<String, String>,
}

impl Messages {
    /// The BCP 47 tag for `<html lang>`.
    #[must_use]
    pub fn lang(&self) -> &str {
        &self.lang
    }

    /// The text for `key`, with `{name}` placeholders replaced by the given values (which the
    /// caller escapes for its context). A missing key shows the key itself (the tests forbid it).
    #[must_use]
    pub fn text(&self, key: &str, args: &[(&str, &str)]) -> String {
        let mut text = self
            .texts
            .get(key)
            .cloned()
            .unwrap_or_else(|| key.to_owned());
        for (name, value) in args {
            text = text.replace(&format!("{{{name}}}"), value);
        }
        text
    }
}

/// A catalogue's texts, with the keys it does not set taken from its `base` catalogue (a
/// regional variant names its language's main catalogue and keeps only what differs).
fn resolved(source: &str) -> HashMap<String, String> {
    let table: toml::Table = toml::from_str(source).unwrap_or_default();
    let mut texts: HashMap<String, String> = match table.get("base").and_then(|b| b.as_str()) {
        Some(base) => FILES
            .iter()
            .find(|(l, _)| *l == base)
            .map_or_else(HashMap::new, |(_, s)| resolved(s)),
        None => HashMap::new(),
    };
    texts.extend(
        table
            .into_iter()
            .filter_map(|(k, v)| v.as_str().map(|s| (k, s.to_owned()))),
    );
    texts.remove("base");
    texts
}

fn all() -> &'static Vec<Messages> {
    static ALL: OnceLock<Vec<Messages>> = OnceLock::new();
    ALL.get_or_init(|| {
        FILES
            .iter()
            .map(|(lang, source)| {
                // The files are compiled in and checked by the tests; an unreadable one is empty.
                Messages {
                    lang: (*lang).to_owned(),
                    texts: resolved(source),
                }
            })
            .collect()
    })
}

/// The messages for an `Accept-Language` header (R-3.11.7): the first listed language (by quality)
/// that has a catalogue, matching the full tag, else the first catalogue of its primary language
/// (`no` and `nn` count as `nb`); else en-US.
#[must_use]
pub fn for_accept_language(header: Option<&str>) -> &'static Messages {
    let catalogues = all();
    let mut wanted: Vec<(f32, String)> = header
        .unwrap_or("")
        .split(',')
        .filter_map(|part| {
            let mut pieces = part.trim().split(';');
            let tag = pieces.next()?.trim().to_ascii_lowercase();
            let q = pieces
                .find_map(|p| {
                    p.trim()
                        .strip_prefix("q=")
                        .and_then(|q| q.parse::<f32>().ok())
                })
                .unwrap_or(1.0);
            (!tag.is_empty() && q > 0.0).then_some((q, tag))
        })
        .collect();
    wanted.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, tag) in &wanted {
        // Norwegian in general, and Nynorsk, are served the Bokmål catalogue.
        let primary = match tag.split('-').next().unwrap_or(tag) {
            "no" | "nn" => "nb",
            p => p,
        };
        if let Some(m) = catalogues
            .iter()
            .find(|m| m.lang.eq_ignore_ascii_case(tag))
            .or_else(|| {
                catalogues.iter().find(|m| {
                    m.lang
                        .split('-')
                        .next()
                        .is_some_and(|p| p.eq_ignore_ascii_case(primary))
                })
            })
        {
            return m;
        }
    }
    &catalogues[0]
}

/// Every key the pages use.
pub const KEYS: &[&str] = &[
    "sign_in_title",
    "sign_in_intro",
    "redirect_notice",
    "loopback_warning",
    "email",
    "password",
    "sign_in",
    "sign_in_failed",
    "consent_title",
    "consent_intro",
    "vaults",
    "no_vaults",
    "access",
    "read_only",
    "read_write",
    "allow",
    "deny",
    "error_title",
    "error_body",
    "expired",
];

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    fn placeholders(text: &str) -> Vec<&str> {
        let mut found: Vec<&str> = text
            .split('{')
            .skip(1)
            .filter_map(|rest| rest.split_once('}').map(|(name, _)| name))
            .collect();
        found.sort_unstable();
        // A text may use a placeholder twice; what matters is that it uses the same ones.
        found.dedup();
        found
    }

    // R-3.11.7
    #[test]
    fn every_catalogue_has_every_key_and_nothing_else() {
        let english = resolved(FILES[0].1);
        for (lang, source) in FILES {
            let table: toml::Table = toml::from_str(source).unwrap();
            let texts = resolved(source);
            for key in KEYS {
                let text = texts.get(*key).filter(|s| !s.is_empty());
                assert!(text.is_some(), "{lang}: {key}");
                // The same placeholders as en-US, so every value the server fills in appears.
                assert_eq!(
                    placeholders(text.unwrap()),
                    placeholders(&english[*key]),
                    "{lang}: {key}"
                );
            }
            for key in table.keys() {
                assert!(
                    ["lang", "base"].contains(&key.as_str()) || KEYS.contains(&key.as_str()),
                    "{lang}: unused key {key}"
                );
            }
            if let Some(base) = table.get("base").and_then(|b| b.as_str()) {
                assert!(
                    FILES.iter().any(|(l, _)| *l == base) && base != *lang,
                    "{lang}: base {base}"
                );
            }
            assert_eq!(table["lang"].as_str(), Some(*lang));
            if *lang == "de-CH" {
                assert!(!source.contains('ß'), "de-CH never uses ß");
            }
        }
    }

    // R-3.11.7
    #[test]
    fn picks_a_locale_and_fills_placeholders() {
        let pick = |header: &str| for_accept_language(Some(header)).lang();
        assert_eq!(for_accept_language(None).lang(), "en-US");
        // de-CH has had a catalogue since the translations were added (this expected en-US before).
        assert_eq!(pick("de-CH, en;q=0.5"), "de-CH");
        assert_eq!(pick("de-AT"), "de-DE");
        assert_eq!(pick("de"), "de-DE");
        assert_eq!(pick("en"), "en-US");
        assert_eq!(pick("en-AU"), "en-US");
        assert_eq!(pick("en-GB"), "en-GB");
        assert_eq!(pick("no"), "nb");
        assert_eq!(pick("nn-NO"), "nb");
        assert_eq!(pick("fr-CA"), "fr-FR");
        assert_eq!(pick("ja, sv;q=0.8, fi;q=0.9"), "fi");
        assert_eq!(pick("fr;q=0, ja"), "en-US");
        assert_eq!(pick(";;,"), "en-US");
        for (lang, _) in FILES {
            assert_eq!(pick(lang), *lang);
        }
        let m = for_accept_language(Some("en-US"));
        assert_eq!(
            m.text("sign_in_title", &[("client", "Claude")]),
            "Sign in to connect Claude"
        );
        assert_eq!(m.text("missing_key", &[]), "missing_key");
    }
}
