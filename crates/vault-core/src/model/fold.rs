//! How names, words and tags are compared: NFC, then Unicode lower case. One definition for the
//! query evaluator, the index and link resolution, so that `#café` typed in NFC matches a tag a
//! macOS editor saved in NFD, wherever it is compared.

use unicode_normalization::UnicodeNormalization;

/// NFC, then Unicode lower case.
pub(crate) fn fold(s: &str) -> String {
    // ASCII is its own NFC form: the common case skips the normaliser.
    if s.is_ascii() {
        return s.to_ascii_lowercase();
    }
    s.nfc().flat_map(char::to_lowercase).collect()
}

/// Whether `a` and `b` are the same name once folded.
pub(crate) fn eq_folded(a: &str, b: &str) -> bool {
    a.nfc()
        .flat_map(char::to_lowercase)
        .eq(b.nfc().flat_map(char::to_lowercase))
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
    nested_within(&fold(tag), &fold(ancestor))
}

#[cfg(test)]
mod tests {
    use super::*;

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
