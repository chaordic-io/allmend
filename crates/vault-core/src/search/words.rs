// SPDX-License-Identifier: AGPL-3.0-or-later
//! Words as ranked search sees them (R-3.2.29): runs of letters, digits and the combining marks
//! that belong to them, compared in NFC lower case, the same split as the suggestion search's
//! (R-3.2.24), which takes its words from [`split`]. The index, the query and the highlighting
//! all split text here, so a word the index matched is the word the snippet marks.

use unicode_normalization::char::is_combining_mark;

use crate::model::Span;
use crate::model::fold::fold;

/// Words longer than this (in bytes, normalised) are left out of the index and never match:
/// they are hashes, base64 and URLs run together, not words anyone searches for.
pub(crate) const MAX_WORD_BYTES: usize = 80;

/// One word of a text: where it is and its normalised form (NFC, lower case).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Word {
    /// Its bytes in the text.
    pub span: Span,
    /// NFC lower case.
    pub norm: String,
}

fn in_word(c: char) -> bool {
    c.is_alphanumeric() || is_combining_mark(c)
}

/// `text` in NFC lower case, as words are compared: [`fold`], the one folding of names, words
/// and tags.
pub(crate) fn normalise(text: &str) -> String {
    fold(text)
}

/// The words of `text`, in order, without those over [`MAX_WORD_BYTES`].
pub(crate) fn words(text: &str) -> Vec<Word> {
    let mut out = split(text);
    out.retain(|w| w.norm.len() <= MAX_WORD_BYTES);
    out
}

/// Every word of `text`, in order, however long: the split both searches share (R-3.2.24,
/// R-3.2.29).
pub(crate) fn split(text: &str) -> Vec<Word> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    let push = |s: usize, e: usize, out: &mut Vec<Word>| {
        out.push(Word {
            span: Span::new(s, e),
            norm: normalise(&text[s..e]),
        });
    };
    for (i, c) in text.char_indices() {
        match (in_word(c), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                push(s, i, &mut out);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        push(s, text.len(), &mut out);
    }
    out
}

/// Whether `a` and `b` are at most one edit apart: one character inserted, removed or
/// replaced, or two neighbours swapped (the Damerau distance the index's fuzzy terms use).
pub(crate) fn within_one_edit(a: &str, b: &str) -> bool {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let (short, long) = if a.len() <= b.len() {
        (&a, &b)
    } else {
        (&b, &a)
    };
    match long.len() - short.len() {
        0 => {
            let diffs: Vec<usize> = (0..short.len()).filter(|&i| short[i] != long[i]).collect();
            match diffs.as_slice() {
                [] | [_] => true,
                [i, j] => *j == i + 1 && short[*i] == long[*j] && short[*j] == long[*i],
                _ => false,
            }
        }
        1 => {
            let first = (0..short.len())
                .find(|&i| short[i] != long[i])
                .unwrap_or(short.len());
            short[first..] == long[first + 1..]
        }
        _ => false,
    }
}

/// How many characters a word has: the fuzzy rule counts letters, not bytes.
pub(crate) fn char_len(word: &str) -> usize {
    word.chars().count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn norms(text: &str) -> Vec<String> {
        words(text).into_iter().map(|w| w.norm).collect()
    }

    #[test]
    fn splits_on_everything_but_letters_digits_and_their_marks() {
        // R-3.2.29, as R-3.2.24: runs of letters and digits, in NFC lower case.
        assert_eq!(
            norms("Draft v2 — e-mail, ÉLAN"),
            ["draft", "v2", "e", "mail", "élan"]
        );
        // A decomposed é stays one word with its mark and compares equal to the composed one.
        assert_eq!(norms("Cafe\u{301} au lait"), ["café", "au", "lait"]);
        assert_eq!(norms("  "), Vec::<String>::new());
        let long = "x".repeat(MAX_WORD_BYTES + 1);
        assert_eq!(norms(&format!("a {long} b")), ["a", "b"]);
    }

    #[test]
    fn both_searches_fold_a_word_alike() {
        // R-3.2.24 and R-3.2.29 share one folding (model::fold): a Greek capital sigma folds
        // to σ in both, never to a final ς only one of them would hold.
        let index: Vec<String> = crate::index::derived::words("ΟΔΟΣ").into_iter().collect();
        assert_eq!(norms("ΟΔΟΣ"), index);
        assert_eq!(normalise("ΟΔΟΣ"), "οδοσ");
        // A mark NFC cannot compose stays in its word in both (a virama in Hindi).
        let hindi = "नमस्ते";
        assert_eq!(norms(hindi).len(), 1);
        assert_eq!(crate::index::derived::words(hindi).len(), 1);
    }

    #[test]
    fn one_edit_is_an_insert_a_delete_a_replace_or_a_swap() {
        assert!(within_one_edit("meeting", "meeting"));
        assert!(within_one_edit("meeting", "meting"));
        assert!(within_one_edit("meting", "meeting"));
        assert!(within_one_edit("meeting", "meetinh"));
        assert!(within_one_edit("meeting", "meetign"));
        assert!(!within_one_edit("größe", "grösse"));
        assert!(!within_one_edit("grüße", "grüsse"));
        assert!(within_one_edit("café", "cafe"));
        assert!(!within_one_edit("meeting", "mating"));
        assert!(!within_one_edit("meeting", "meet"));
        assert!(!within_one_edit("abcd", "badc"));
    }

    proptest! {
        /// Every word's span lies in the text on character boundaries and holds that word.
        #[test]
        fn word_spans_hold_their_words(text in "\\PC{0,60}") {
            for w in words(&text) {
                prop_assert!(w.span.start < w.span.end && w.span.end <= text.len());
                prop_assert!(text.is_char_boundary(w.span.start) && text.is_char_boundary(w.span.end));
                prop_assert_eq!(normalise(&text[w.span.range()]), w.norm);
            }
        }

        /// The suggestion search (R-3.2.24) and ranked search (R-3.2.29) see the same words with
        /// the same norms, and a norm folds to itself.
        #[test]
        fn both_searches_split_alike(text in "\\PC{0,60}") {
            let index = crate::index::derived::words(&text);
            let ranked: std::collections::BTreeSet<String> =
                split(&text).into_iter().map(|w| w.norm).collect();
            prop_assert_eq!(&ranked, &index);
            for w in words(&text) {
                prop_assert!(index.contains(&w.norm));
                prop_assert_eq!(crate::model::fold::fold(&w.norm), w.norm);
            }
        }

        /// The edit test is symmetric and agrees with a plain dynamic-programming distance.
        #[test]
        fn one_edit_matches_the_distance(a in "[abc]{0,6}", b in "[abc]{0,6}") {
            prop_assert_eq!(within_one_edit(&a, &b), within_one_edit(&b, &a));
            prop_assert_eq!(within_one_edit(&a, &b), damerau(&a, &b) <= 1);
        }
    }

    /// The optimal-string-alignment distance, for the property above.
    fn damerau(a: &str, b: &str) -> usize {
        let a: Vec<char> = a.chars().collect();
        let b: Vec<char> = b.chars().collect();
        let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
        for (i, row) in d.iter_mut().enumerate() {
            row[0] = i;
        }
        for (j, cell) in d[0].iter_mut().enumerate() {
            *cell = j;
        }
        for i in 1..=a.len() {
            for j in 1..=b.len() {
                let cost = usize::from(a[i - 1] != b[j - 1]);
                d[i][j] = (d[i - 1][j] + 1)
                    .min(d[i][j - 1] + 1)
                    .min(d[i - 1][j - 1] + cost);
                if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                    d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
                }
            }
        }
        d[a.len()][b.len()]
    }
}
