// SPDX-License-Identifier: AGPL-3.0-or-later
//! Snippets and their highlights (R-3.2.29): the words of a text the search matched, by the same
//! rules the index matched them with, and a short window of the text around the first of them.

use crate::model::Span;

use super::language::Stemmer;
use super::plan::{Piece, Plan, Term};
use super::words::{Word, within_one_edit, words};

/// About how many characters a snippet holds.
pub(crate) const SNIPPET_CHARS: usize = 160;
/// How many characters of context come before the first match.
const LEAD_CHARS: usize = 40;
const ELLIPSIS: &str = "…";

/// Whether the text word `w` matches the query word `t`.
fn matches(w: &Word, t: &Term, stemmer: &mut Stemmer) -> bool {
    (t.prefix && w.norm.starts_with(&t.norm))
        || (t.fuzzy && within_one_edit(&w.norm, &t.norm))
        || stemmer.stem(&w.norm) == t.stem
}

/// The spans of `text` the plan matches, in order: each matching word, and each run of words
/// that is one of its phrases; under `or`, the words and phrases of each branch the document
/// holds whole, so a word of a branch the document only partly holds is not marked. `others`
/// are the document's other searchable fields (a note's title, tags and path; a task's tags):
/// the index matches a branch across all of them, so a branch counts as held whole through
/// them too, though only spans of `text` are marked.
pub(crate) fn highlights(
    text: &str,
    others: &[&str],
    plan: &Plan,
    stemmer: &mut Stemmer,
) -> Vec<Span> {
    let ws = words(text);
    let others: Vec<Vec<Word>> = others.iter().map(|o| words(o)).collect();
    let doc = DocWords {
        ws: &ws,
        others: &others,
    };
    let mut found = Found::default();
    collect(&plan.text, &doc, stemmer, &mut found);
    let mut marked: Vec<Option<Span>> = vec![None; ws.len()];
    for &i in &found.words {
        marked[i] = Some(ws[i].span);
    }
    for (i, n) in found.phrases {
        marked[i] = Some(Span::new(ws[i].span.start, ws[i + n - 1].span.end));
        for m in &mut marked[i + 1..i + n] {
            *m = None;
        }
    }
    let mut out: Vec<Span> = marked.into_iter().flatten().collect();
    out.sort_by_key(|s| s.start);
    // A word inside a phrase span is already covered.
    let mut kept: Vec<Span> = Vec::with_capacity(out.len());
    for s in out {
        match kept.last() {
            Some(last) if s.start < last.end => {}
            _ => kept.push(s),
        }
    }
    kept
}

/// The marks of some pieces: the text words they match, and the runs `(first word, length)`
/// their phrases match, in typed order.
#[derive(Default)]
struct Found {
    words: Vec<usize>,
    phrases: Vec<(usize, usize)>,
}

/// The words of a document: those of the text that is marked, and those of its other fields,
/// each field on its own (a phrase never runs from one into the next).
struct DocWords<'a> {
    ws: &'a [Word],
    others: &'a [Vec<Word>],
}

/// The runs `(first word, length)` of `ws` that are `phrase`, left to right, not overlapping.
fn phrase_runs(ws: &[Word], phrase: &[Term], stemmer: &mut Stemmer) -> Vec<(usize, usize)> {
    let n = phrase.len();
    let mut runs = Vec::new();
    let mut i = 0;
    while n > 0 && i + n <= ws.len() {
        if (0..n).all(|k| stemmer.stem(&ws[i + k].norm) == phrase[k].stem) {
            runs.push((i, n));
            i += n;
        } else {
            i += 1;
        }
    }
    runs
}

/// Adds the marks of `pieces` in the marked text to `found`, and returns whether the document
/// holds every piece: a word or phrase in the marked text or another field, an `or` through a
/// branch it holds whole (whose marks alone are kept).
fn collect(pieces: &[Piece], doc: &DocWords, stemmer: &mut Stemmer, found: &mut Found) -> bool {
    let mut all = true;
    for p in pieces {
        let hit = match p {
            Piece::Word(t) => {
                let before = found.words.len();
                for (i, w) in doc.ws.iter().enumerate() {
                    if matches(w, t, stemmer) {
                        found.words.push(i);
                    }
                }
                found.words.len() > before
                    || doc.others.iter().flatten().any(|w| matches(w, t, stemmer))
            }
            Piece::Phrase(phrase) => {
                let runs = phrase_runs(doc.ws, phrase, stemmer);
                let here = !runs.is_empty();
                found.phrases.extend(runs);
                here || doc
                    .others
                    .iter()
                    .any(|o| !phrase_runs(o, phrase, stemmer).is_empty())
            }
            Piece::Any(branches) => {
                let mut any = false;
                for b in branches {
                    let mut part = Found::default();
                    if collect(b, doc, stemmer, &mut part) {
                        found.words.extend(part.words);
                        found.phrases.extend(part.phrases);
                        any = true;
                    }
                }
                any
            }
        };
        all &= hit;
    }
    all
}

/// A window of `text` around the first of `marks` (spans of `text`, in order), whitespace
/// collapsed to single spaces, with `…` where text was cut, and the marks inside it moved into
/// the window's text. Without marks the window is the text's beginning.
pub(crate) fn cut(text: &str, marks: &[Span]) -> (String, Vec<Span>) {
    let first = marks.first().map_or(0, |m| m.start);
    // Start up to LEAD_CHARS characters before the first mark, after a space.
    let mut start = text[..first]
        .char_indices()
        .rev()
        .nth(LEAD_CHARS - 1)
        .map_or(0, |(i, _)| i);
    if start > 0 {
        start = text[start..first]
            .char_indices()
            .find(|(_, c)| c.is_whitespace())
            .map_or(first, |(i, c)| start + i + c.len_utf8());
    }
    // End after about SNIPPET_CHARS characters, at a space, never inside a mark.
    let mut end = text.len();
    if let Some((i, _)) = text[start..].char_indices().nth(SNIPPET_CHARS) {
        let limit = start + i;
        end = text[start..limit]
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_whitespace())
            .map_or(limit, |(j, _)| start + j);
        end = end.max(marks.first().map_or(0, |m| m.end));
        if let Some(m) = marks.iter().find(|m| m.start < end && m.end > end) {
            end = m.end;
        }
    }
    let mut out = String::new();
    let mut map: Vec<(usize, usize)> = Vec::new();
    if start > 0 {
        out.push_str(ELLIPSIS);
    }
    let mut space = false;
    for (i, c) in text[start..end].char_indices() {
        let at = start + i;
        if c.is_whitespace() {
            space = !out.is_empty() && !out.ends_with(ELLIPSIS);
            continue;
        }
        if space {
            out.push(' ');
            space = false;
        }
        map.push((at, out.len()));
        out.push(c);
    }
    let body_end = out.len();
    if end < text.len() && !out.is_empty() {
        out.push_str(ELLIPSIS);
    }
    let pos = |byte: usize| -> usize {
        match map.binary_search_by_key(&byte, |(a, _)| *a) {
            Ok(k) => map[k].1,
            Err(k) => map.get(k).map_or(body_end, |(_, o)| *o),
        }
    };
    let spans = marks
        .iter()
        .filter(|m| m.start >= start && m.end <= end)
        .map(|m| {
            let last = char_at_len(text, m.end);
            Span::new(pos(m.start), pos(m.end - last) + last)
        })
        .collect();
    (out, spans)
}

/// The length of the character that ends at `end` in `text`.
fn char_at_len(text: &str, end: usize) -> usize {
    text[..end].chars().next_back().map_or(0, char::len_utf8)
}

#[cfg(test)]
mod tests {
    use super::super::language::Lang;
    use super::*;
    use proptest::prelude::*;

    fn marked(text: &str, query: &str) -> Vec<String> {
        let mut stemmer = Stemmer::new(Some(Lang::English));
        let plan = Plan::new(query, &mut stemmer, false);
        let (snip, spans) = cut(text, &highlights(text, &[], &plan, &mut stemmer));
        spans.iter().map(|s| snip[s.range()].to_owned()).collect()
    }

    #[test]
    fn marks_stems_prefixes_fuzzy_words_and_phrases() {
        // R-3.2.29: the snippet marks the words the search matched.
        assert_eq!(
            marked("We planned the plans.", "plan x"),
            ["planned", "plans"]
        );
        assert_eq!(
            marked("Planning a meeting", "metting plan"),
            ["Planning", "meeting"]
        );
        assert_eq!(
            marked("next week, the next steps, next", "\"next steps\""),
            ["next steps"]
        );
        assert_eq!(marked("nothing here", "zebra"), Vec::<String>::new());
    }

    #[test]
    fn under_or_marks_only_the_branches_the_text_holds_whole() {
        // R-3.2.29: the highlights are the words the hit matched; `paid bill` is not matched
        // by a text without `bill`, so its `paid` is not marked and the window shows `invoice`.
        let text = format!("Paid on time. {} the invoice is here.", "lorem ".repeat(50));
        for query in ["(paid bill) or invoice", "paid bill or invoice"] {
            let mut stemmer = Stemmer::new(Some(Lang::English));
            let plan = Plan::new(query, &mut stemmer, false);
            let (snip, spans) = cut(&text, &highlights(&text, &[], &plan, &mut stemmer));
            let got: Vec<&str> = spans.iter().map(|s| &snip[s.range()]).collect();
            assert_eq!(got, ["invoice"], "{query}: {snip}");
        }
        // A branch held whole is marked, a phrase in it too.
        assert_eq!(
            marked("paid the bill, no invoice", "(paid bill) or receipt"),
            ["paid", "bill"]
        );
        assert_eq!(
            marked("the next steps are paid", "(\"next steps\" zebra) or paid"),
            ["paid"]
        );
        assert_eq!(
            marked("the next steps are paid", "(\"next steps\" paid) or zebra"),
            ["next steps", "paid"]
        );
    }

    #[test]
    fn under_or_a_branch_counts_as_held_through_the_other_fields() {
        // R-3.2.29: the index matches a branch across all the document's fields, so `bill` in
        // the title holds `(paid bill)` whole and `paid` is marked; only the text is marked.
        let mut stemmer = Stemmer::new(Some(Lang::English));
        let text = "paid on time";
        for (query, others, want) in [
            ("(paid bill) or zebra", vec!["Bill"], vec!["paid"]),
            (
                "(paid \"due bill\") or zebra",
                vec!["Bill", "due bill"],
                vec!["paid"],
            ),
            ("(paid \"due bill\") or zebra", vec!["due", "bill"], vec![]),
            ("(paid bill) or zebra", vec![], vec![]),
        ] {
            let plan = Plan::new(query, &mut stemmer, false);
            let marks = highlights(text, &others, &plan, &mut stemmer);
            let got: Vec<&str> = marks.iter().map(|m| &text[m.range()]).collect();
            assert_eq!(got, want, "{query} {others:?}");
        }
    }

    #[test]
    fn cuts_around_the_first_match_and_collapses_whitespace() {
        let text = format!(
            "{}\n\nthe   invoice\tis due {}",
            "lorem ".repeat(30),
            "ipsum ".repeat(60)
        );
        let mut stemmer = Stemmer::new(Some(Lang::English));
        let plan = Plan::new("invoice", &mut stemmer, false);
        let (snip, spans) = cut(&text, &highlights(&text, &[], &plan, &mut stemmer));
        assert!(snip.starts_with("…lorem") && snip.ends_with('…'), "{snip}");
        assert!(snip.contains("lorem the invoice is due ipsum"), "{snip}");
        assert_eq!(&snip[spans[0].range()], "invoice");
        assert!(snip.chars().count() <= SNIPPET_CHARS + 2);
        // No marks: the beginning, uncut when short.
        assert_eq!(cut("a  b", &[]), ("a b".to_owned(), vec![]));
        assert_eq!(cut("", &[]), (String::new(), vec![]));
    }

    proptest! {
        /// R-3.2.29: every highlight span lies inside its snippet, on character boundaries,
        /// and holds exactly the text of the word or phrase it marks.
        #[test]
        fn every_highlight_lies_inside_its_snippet(
            text in "(\\PC|\\s){0,400}",
            query in "[a-zé ]{0,12}",
        ) {
            let mut stemmer = Stemmer::new(Some(Lang::French));
            let plan = Plan::new(&query, &mut stemmer, false);
            let marks = highlights(&text, &[], &plan, &mut stemmer);
            let (snip, spans) = cut(&text, &marks);
            let mut last = 0;
            for s in &spans {
                prop_assert!(s.start < s.end && s.end <= snip.len(), "{s:?} in {snip:?}");
                prop_assert!(snip.is_char_boundary(s.start) && snip.is_char_boundary(s.end));
                prop_assert!(s.start >= last);
                last = s.end;
            }
            let inside: Vec<&str> = marks.iter().map(|m| &text[m.range()]).collect();
            for s in &spans {
                let shown = &snip[s.range()];
                prop_assert!(inside.iter().any(|m| m.split_whitespace().collect::<Vec<_>>().join(" ") == shown));
            }
        }
    }
}
