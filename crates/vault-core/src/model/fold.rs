// SPDX-License-Identifier: AGPL-3.0-or-later
//! How names, words and tags are compared: NFC, then Unicode lower case. One definition for the
//! query evaluator, the index and link resolution, so that `#café` typed in NFC matches a tag a
//! macOS editor saved in NFD, wherever it is compared.

use unicode_normalization::UnicodeNormalization;

/// NFC, then Unicode lower case, then NFC again: lower case can add a combining mark (`İ` is
/// `i` and U+0307) that belongs before one already there, so without it a folded word could
/// fold to something else. The search index stores folded words: a change here raises the
/// search schema's `SCHEMA_VERSION` (`crate::search::engine`), so every device rebuilds it.
pub(crate) fn fold(s: &str) -> String {
    // ASCII is its own NFC form: the common case skips the normaliser.
    if s.is_ascii() {
        return s.to_ascii_lowercase();
    }
    s.nfc().flat_map(char::to_lowercase).nfc().collect()
}

/// Whether `a` and `b` are the same name once folded.
pub(crate) fn eq_folded(a: &str, b: &str) -> bool {
    // ASCII folds to its ASCII lower case ([`fold`]), with no normaliser and no copy: the query
    // filter compares every candidate of a search this way (R-3.2.29).
    if a.is_ascii() && b.is_ascii() {
        return a.eq_ignore_ascii_case(b);
    }
    a.nfc()
        .flat_map(char::to_lowercase)
        .nfc()
        .eq(b.nfc().flat_map(char::to_lowercase).nfc())
}

/// Whether `a` and `b` are the same name ignoring case and accents (R-3.7.15): decomposed, the
/// combining marks dropped, then lower case, so `Café` matches `cafe`.
pub(crate) fn eq_loose(a: &str, b: &str) -> bool {
    use unicode_normalization::char::is_combining_mark;
    let loose = |s: &str| {
        s.nfd()
            .filter(|c| !is_combining_mark(*c))
            .flat_map(char::to_lowercase)
            .collect::<Vec<char>>()
    };
    loose(a) == loose(b)
}

/// Whether tag `tag` is `ancestor` or nested under it (`work/client` is within `work`,
/// `workshop` is not), comparing the strings as given (R-3.1.22).
pub(crate) fn nested_within(tag: &str, ancestor: &str) -> bool {
    tag == ancestor
        || tag
            .strip_prefix(ancestor)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// [`nested_within`] on folded names: how a query's `#tag` and the index match (R-3.2.8).
pub(crate) fn tag_within_folded(tag: &str, ancestor: &str) -> bool {
    // ASCII without a copy, as [`eq_folded`]: a search's `#tag` filter runs this on every tag of
    // every candidate (R-3.2.29).
    if tag.is_ascii() && ancestor.is_ascii() {
        let n = ancestor.len();
        return tag
            .get(..n)
            .is_some_and(|head| head.eq_ignore_ascii_case(ancestor))
            && (tag.len() == n || tag.as_bytes()[n] == b'/');
    }
    nested_within(&fold(tag), &fold(ancestor))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// Names in ASCII and out of it, with the characters folding cares about: letters in both
    /// cases, `/`, combining marks, `İ`, `ß`.
    fn name() -> impl Strategy<Value = String> {
        prop::collection::vec(
            prop::sample::select(vec![
                "a", "A", "b", "B", "z", "/", "-", "1", "é", "É", "e\u{301}", "İ", "ß", "\u{307}",
            ]),
            0..6,
        )
        .prop_map(|parts| parts.concat())
    }

    proptest! {
        /// The copy-free ASCII paths answer as the folding they stand for (R-3.2.29's filter).
        #[test]
        fn the_ascii_shortcuts_agree_with_folding(a in name(), b in name()) {
            prop_assert_eq!(eq_folded(&a, &b), fold(&a) == fold(&b));
            prop_assert_eq!(tag_within_folded(&a, &b), nested_within(&fold(&a), &fold(&b)));
            let nested = format!("{b}/{a}");
            prop_assert!(tag_within_folded(&nested, &b.to_uppercase()) || !b.is_ascii());
        }
    }

    #[test]
    fn a_folded_word_folds_to_itself() {
        // Regression (proptest `both_searches_split_alike`, 2026-11-29): `İ` lower-cases to `i`
        // and U+0307, which canonical order puts after U+0C55 (class 84 before 230).
        let once = fold("İ\u{c55}");
        assert_eq!(once, "i\u{c55}\u{307}");
        assert_eq!(fold(&once), once);
        assert!(eq_folded("İ\u{c55}", &once));
    }

    #[test]
    fn r_3_7_15_loose_names_ignore_case_and_accents() {
        assert!(eq_loose("Café Plans", "cafe plans"));
        assert!(eq_loose("ÉCOLE", "e\u{301}cole"));
        assert!(eq_loose("Zürich", "zurich"));
        assert!(!eq_loose("Website", "Websites"));
        // ß has no decomposition: it is not `ss`.
        assert!(!eq_loose("Straße", "strasse"));
    }

    #[test]
    fn nfd_and_nfc_fold_alike() {
        let nfd = "cafe\u{301}";
        assert!(eq_folded(nfd, "CAFÉ"));
        assert!(tag_within_folded(&format!("{nfd}/x"), "Café"));
        assert!(!tag_within_folded("cafés", "café"));
    }
}
