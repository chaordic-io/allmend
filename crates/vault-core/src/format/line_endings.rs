// SPDX-License-Identifier: AGPL-3.0-or-later
//! A note's line endings: the one lines the core adds take, and keeping them when a whole new
//! text replaces the note (R-3.1.4, R-3.3.43).

use std::borrow::Cow;
use std::collections::HashMap;

use super::lines::Lines;
use crate::diff::matches;

/// The line ending of `text` that lines the core adds to it take (R-3.1.4): CRLF when most of its
/// lines that end in a terminator end in CRLF, else LF. An empty note, or one whose only line has
/// no terminator, gets LF; a note whose one line ends in CRLF gets CRLF.
#[must_use]
pub fn dominant_ending(text: &str) -> &'static str {
    let mut crlf = 0_usize;
    let mut other = 0_usize;
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\r' if bytes.get(i + 1) == Some(&b'\n') => {
                crlf += 1;
                i += 1;
            }
            b'\r' | b'\n' => other += 1,
            _ => {}
        }
        i += 1;
    }
    if crlf > other { "\r\n" } else { "\n" }
}

/// `text` with every line terminator in it (LF, CRLF or a lone CR) made `ending`: the text of
/// lines the core adds to a note, given that note's [`dominant_ending`].
#[must_use]
pub fn with_ending<'a>(text: &'a str, ending: &str) -> Cow<'a, str> {
    let uniform = if ending == "\n" {
        !text.contains('\r')
    } else {
        // CRLF: every CR is followed by an LF and every LF follows a CR.
        text.replace("\r\n", "").find(['\r', '\n']).is_none()
    };
    if uniform {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    let mut rest = text;
    while let Some(at) = rest.find(['\r', '\n']) {
        out.push_str(&rest[..at]);
        out.push_str(ending);
        let len = if rest[at..].starts_with("\r\n") { 2 } else { 1 };
        rest = &rest[at + len..];
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// `text` with the line terminators of `reference`, the version it was edited from, when `text`
/// ends its lines in LF only and `reference` has CR or CRLF terminators (an editor that works on
/// LF text, R-3.6.20). A line kept from `reference`, or edited in its place, keeps the terminator
/// it had there; a line added beyond the ones it replaced ends in `reference`'s
/// [`dominant_ending`] (R-3.1.4). A `text` with a CR of its own is taken as it is: its line
/// endings are the writer's choice.
#[must_use]
pub fn keep_line_endings<'a>(reference: &str, text: &'a str) -> Cow<'a, str> {
    if text.contains('\r') || !reference.contains('\r') {
        return Cow::Borrowed(text);
    }
    let old = split(reference);
    let new = split(text);
    let mut table = HashMap::new();
    let a = intern(&mut table, &old);
    let b = intern(&mut table, &new);
    // For each new line, the old line whose terminator it takes: its match, or, inside a
    // changed stretch, the old line at the same place in that stretch.
    let mut source: Vec<Option<usize>> = vec![None; new.len()];
    let mut from = (0, 0);
    for (i, j) in matches(&a, &b)
        .into_iter()
        .chain(std::iter::once((old.len(), new.len())))
    {
        for (k, slot) in source[from.1..j].iter_mut().enumerate() {
            *slot = Some(from.0 + k).filter(|&o| o < i);
        }
        if let Some(slot) = source.get_mut(j) {
            *slot = Some(i);
        }
        from = (i + 1, j + 1);
    }
    let added = dominant_ending(reference);
    let mut out = String::with_capacity(text.len() + new.len());
    for ((content, terminator), at) in new.iter().zip(source) {
        out.push_str(content);
        if terminator.is_empty() {
            continue;
        }
        let ending = match at.map(|o| old[o].1) {
            Some(kept) if !kept.is_empty() => kept,
            _ => added,
        };
        // An empty line's LF right after a lone CR would read as one CRLF break, losing the
        // line: it ends in CR like the line before it.
        if ending == "\n" && content.is_empty() && out.ends_with('\r') {
            out.push('\r');
        } else {
            out.push_str(ending);
        }
    }
    Cow::Owned(out)
}

/// The ids of `lines`' texts in `table`, equal texts getting the same id.
fn intern<'s>(table: &mut HashMap<&'s str, u32>, lines: &[(&'s str, &str)]) -> Vec<u32> {
    lines
        .iter()
        .map(|&(content, _)| {
            let next = u32::try_from(table.len()).unwrap_or(u32::MAX);
            *table.entry(content).or_insert(next)
        })
        .collect()
}

/// Each line's text and terminator. A byte order mark stays in the first line's text, so the
/// pieces put together give the text back.
fn split(text: &str) -> Vec<(&str, &str)> {
    Lines::new(text)
        .as_slice()
        .iter()
        .enumerate()
        .map(|(n, l)| {
            let start = if n == 0 { 0 } else { l.start };
            (&text[start..l.content_end], &text[l.content_end..l.end])
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn r_3_1_4_one_line_edited_in_a_crlf_note_keeps_crlf_everywhere() {
        // R-3.1.4: the edited line keeps its CRLF, and so does every other line.
        let before = "# Plan\r\n\r\n- [ ] Draft\r\n- [ ] Send\r\n";
        let edited = "# Plan\n\n- [ ] Draft the copy\n- [ ] Send\n";
        assert_eq!(
            keep_line_endings(before, edited),
            "# Plan\r\n\r\n- [ ] Draft the copy\r\n- [ ] Send\r\n"
        );
    }

    #[test]
    fn r_3_1_4_a_mixed_file_keeps_each_lines_ending() {
        let before = "a\r\nb\nc\rd\r\n";
        assert_eq!(keep_line_endings(before, "a\nb\nc\nd\n"), before);
        assert_eq!(
            keep_line_endings(before, "a\nB\nc\nd\n"),
            "a\r\nB\nc\rd\r\n"
        );
    }

    #[test]
    fn r_3_1_4_added_lines_take_the_notes_ending_and_removed_lines_go() {
        // R-3.1.4: lines the core adds end in the note's dominant ending, CRLF here. (Until
        // 2026-11-27 they ended in LF; the product owner's answer that day changed R-3.1.4.)
        let before = "a\r\nb\r\nc\r\n";
        assert_eq!(
            keep_line_endings(before, "a\nb\nnew 1\nnew 2\nc\n"),
            "a\r\nb\r\nnew 1\r\nnew 2\r\nc\r\n"
        );
        assert_eq!(keep_line_endings(before, "a\nc\n"), "a\r\nc\r\n");
        // A stretch of two lines replaced by three: the first two keep their places' CRLF.
        assert_eq!(
            keep_line_endings(before, "a\nx\ny\nz\n"),
            "a\r\nx\r\ny\r\nz\r\n"
        );
        // In a note mostly in LF, an added line ends in LF; kept lines keep their CRLF.
        assert_eq!(
            keep_line_endings("a\r\nb\nc\n", "a\nb\nnew\nc\n"),
            "a\r\nb\nnew\nc\n"
        );
    }

    #[test]
    fn r_3_1_4_the_last_line_and_the_bom() {
        // A last line that had no terminator and gets one gets the note's ending (CRLF, R-3.1.4);
        // one that loses it has none.
        assert_eq!(keep_line_endings("a\r\nb", "a\nb\nc"), "a\r\nb\r\nc");
        assert_eq!(keep_line_endings("a\r\nb\r\n", "a\nb"), "a\r\nb");
        assert_eq!(
            keep_line_endings("\u{FEFF}a\r\nb\r\n", "\u{FEFF}a\nb!\n"),
            "\u{FEFF}a\r\nb!\r\n"
        );
    }

    #[test]
    fn an_empty_line_after_a_lone_cr_stays_a_line() {
        // "\r" then "\n" would read as one CRLF break and drop the empty line.
        assert_eq!(keep_line_endings("a\r", "a\n\n"), "a\r\r");
    }

    #[test]
    fn text_with_its_own_cr_or_an_lf_reference_is_taken_as_it_is() {
        assert!(matches!(
            keep_line_endings("a\r\n", "b\r\n"),
            Cow::Borrowed("b\r\n")
        ));
        assert!(matches!(
            keep_line_endings("a\n", "b\n"),
            Cow::Borrowed("b\n")
        ));
    }

    #[test]
    fn r_3_1_4_the_dominant_ending() {
        assert_eq!(dominant_ending(""), "\n");
        assert_eq!(dominant_ending("one line"), "\n");
        assert_eq!(dominant_ending("one line\r\n"), "\r\n");
        assert_eq!(dominant_ending("one line\n"), "\n");
        assert_eq!(dominant_ending("a\r\nb\r\nc\n"), "\r\n");
        // A tie, and lone CRs, are not a majority of CRLF.
        assert_eq!(dominant_ending("a\r\nb\n"), "\n");
        assert_eq!(dominant_ending("a\r\nb\rc\r"), "\n");
        assert_eq!(dominant_ending("\u{FEFF}a\r\nb\r\n"), "\r\n");
    }

    #[test]
    fn r_3_1_4_with_ending_makes_every_terminator_one() {
        assert!(matches!(with_ending("a\nb\n", "\n"), Cow::Borrowed(_)));
        assert!(matches!(with_ending("a\r\nb", "\r\n"), Cow::Borrowed(_)));
        assert_eq!(with_ending("a\nb\r\nc\rd", "\r\n"), "a\r\nb\r\nc\r\nd");
        assert_eq!(with_ending("a\nb\r\nc\rd\r\n", "\n"), "a\nb\nc\nd\n");
        assert_eq!(with_ending("\n", "\r\n"), "\r\n");
        assert_eq!(with_ending("\r", "\r\n"), "\r\n");
    }

    fn line_text() -> impl Strategy<Value = String> {
        "[ab#\\- \u{e9}]{0,4}"
    }

    fn terminator() -> impl Strategy<Value = &'static str> {
        prop_oneof![Just("\n"), Just("\r\n"), Just("\r")]
    }

    proptest! {
        /// The result reads as `text` (only terminators differ), and LF text of `reference`
        /// itself gives `reference` back byte for byte.
        #[test]
        fn keeps_the_text_and_round_trips(
            old in prop::collection::vec((line_text(), terminator()), 0..12),
            new in prop::collection::vec(line_text(), 0..12),
            last in any::<bool>(),
        ) {
            let reference: String = old.iter().flat_map(|(t, e)| [t.as_str(), e]).collect();
            let lf = reference.replace("\r\n", "\n").replace('\r', "\n");
            prop_assert_eq!(keep_line_endings(&reference, &lf), reference.as_str());
            let mut text = new.join("\n");
            if last && !text.is_empty() {
                text.push('\n');
            }
            let kept = keep_line_endings(&reference, &text);
            prop_assert_eq!(kept.replace("\r\n", "\n").replace('\r', "\n"), text);
        }

        /// A note in CRLF only stays in CRLF only, whatever LF text is written over it
        /// (R-3.1.4); over an LF note the text is written as it is.
        #[test]
        fn a_crlf_note_stays_crlf(
            old in prop::collection::vec(line_text(), 1..12),
            new in prop::collection::vec(line_text(), 1..12),
            last in any::<bool>(),
        ) {
            let reference: String = old.iter().flat_map(|t| [t.as_str(), "\r\n"]).collect();
            let mut text = new.join("\n");
            if last {
                text.push('\n');
            }
            let kept = keep_line_endings(&reference, &text);
            prop_assert_eq!(kept.replace("\r\n", ""), text.replace('\n', ""));
            prop_assert!(!kept.replace("\r\n", "").contains(['\r', '\n']));
            let lf: String = old.iter().flat_map(|t| [t.as_str(), "\n"]).collect();
            prop_assert_eq!(keep_line_endings(&lf, &text), text.as_str());
        }

        /// `with_ending` changes terminators only, and leaves one kind.
        #[test]
        fn with_ending_keeps_the_text(
            lines in prop::collection::vec((line_text(), terminator()), 0..12),
            crlf in any::<bool>(),
        ) {
            let text: String = lines.iter().flat_map(|(t, e)| [t.as_str(), e]).collect();
            let ending = if crlf { "\r\n" } else { "\n" };
            let out = with_ending(&text, ending);
            // Read back as lines: a CR then an empty line's LF is one CRLF break.
            let expected: String = split(&text)
                .iter()
                .flat_map(|&(t, e)| [t, if e.is_empty() { "" } else { ending }])
                .collect();
            prop_assert_eq!(out.as_ref(), expected.as_str());
        }
    }
}
