// SPDX-License-Identifier: AGPL-3.0-or-later
//! Span edits: the only way the format layer writes (R-3.1.25).

use serde::{Deserialize, Serialize};

use crate::model::Span;

/// Replace the bytes in `range` of the original text with `replacement`. An empty range is an
/// insertion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edit {
    /// The bytes of the original text to replace.
    pub range: Span,
    /// What to put there.
    pub replacement: String,
}

impl Edit {
    /// Replaces `range` with `replacement`.
    #[must_use]
    pub fn replace(range: Span, replacement: impl Into<String>) -> Self {
        Self {
            range,
            replacement: replacement.into(),
        }
    }

    /// Inserts `text` at byte `offset`.
    #[must_use]
    pub fn insert(offset: usize, text: impl Into<String>) -> Self {
        Self::replace(Span::new(offset, offset), text)
    }

    /// Deletes `range`.
    #[must_use]
    pub fn delete(range: Span) -> Self {
        Self::replace(range, String::new())
    }
}

/// Why find/replace edits cannot be made.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FindReplaceError {
    /// A `find` text is empty.
    #[error("`find` must not be empty")]
    Empty,
    /// A `find` text does not occur.
    #[error("`{0}` does not occur in the note")]
    Missing(String),
    /// A `find` text occurs more than once (occurrences may overlap).
    #[error("`{find}` occurs {count} times; make it unique")]
    Repeated {
        /// The text.
        find: String,
        /// How often it occurs.
        count: usize,
    },
    /// Two `find` texts overlap in the note.
    #[error("`{0}` and `{1}` overlap in the note")]
    Overlap(String, String),
}

/// Where `find` (not empty) occurs in `text`, overlapping occurrences included (`ab ab` occurs
/// twice in `ab ab ab`).
fn occurrences<'t>(text: &'t str, find: &'t str) -> impl Iterator<Item = usize> + 't {
    let step = find.chars().next().map_or(1, char::len_utf8);
    let mut from = 0;
    std::iter::from_fn(move || {
        let i = from + text.get(from..)?.find(find)?;
        from = i + step;
        Some(i)
    })
}

/// The span edits for find/replace pairs (R-3.10.6, R-3.3.43): every `find` is non-empty and
/// occurs exactly once in `text` (overlapping occurrences count), all are matched against the
/// same version, and their matches may not overlap. Each edit replaces only its match. The one
/// implementation behind the session's `EditNote` and MCP's `edit_note`.
///
/// # Errors
/// [`FindReplaceError`].
pub fn find_replace_edits<'a>(
    text: &str,
    pairs: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Result<Vec<Edit>, FindReplaceError> {
    let mut edits: Vec<(Edit, &str)> = Vec::new();
    for (find, replace) in pairs {
        if find.is_empty() {
            return Err(FindReplaceError::Empty);
        }
        let mut found = occurrences(text, find);
        match (found.next(), found.next()) {
            (Some(i), None) => {
                edits.push((Edit::replace(Span::new(i, i + find.len()), replace), find));
            }
            (None, _) => return Err(FindReplaceError::Missing(find.to_owned())),
            (Some(_), Some(_)) => {
                return Err(FindReplaceError::Repeated {
                    find: find.to_owned(),
                    count: 2 + found.count(),
                });
            }
        }
    }
    let mut sorted: Vec<&(Edit, &str)> = edits.iter().collect();
    sorted.sort_by_key(|(e, _)| e.range.start);
    for w in sorted.windows(2) {
        if w[1].0.range.start < w[0].0.range.end {
            return Err(FindReplaceError::Overlap(
                w[0].1.to_owned(),
                w[1].1.to_owned(),
            ));
        }
    }
    Ok(edits.into_iter().map(|(e, _)| e).collect())
}

/// Why a list of edits cannot be applied.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    /// The range ends before it starts or past the end of the text.
    #[error("the edit range {start}..{end} is outside the text of {len} bytes")]
    OutOfBounds {
        /// Range start.
        start: usize,
        /// Range end.
        end: usize,
        /// Text length.
        len: usize,
    },
    /// The range splits a UTF-8 character.
    #[error("the edit range {start}..{end} splits a character")]
    NotCharBoundary {
        /// Range start.
        start: usize,
        /// Range end.
        end: usize,
    },
    /// Two edits replace overlapping bytes.
    #[error("the edits at {first_start}..{first_end} and {second_start}..{second_end} overlap")]
    Overlap {
        /// Start of the earlier edit.
        first_start: usize,
        /// End of the earlier edit.
        first_end: usize,
        /// Start of the later edit.
        second_start: usize,
        /// End of the later edit.
        second_end: usize,
    },
}

/// The line edits that turn `old` into `new` (E12: minimal writes): a line-level diff whose
/// every changed stretch is one edit (an insertion, a deletion or a replacement of whole lines),
/// so lines both texts share are never rewritten. In a replaced stretch, a line `new` ends in
/// LF where `old` used CR or CRLF takes the terminator of the line it replaces (R-3.1.4,
/// [`super::keep_line_endings`]); an insertion is left to the caller's endings
/// (`ops::adopt_line_endings`). Applying the edits to `old` gives `new` up to those endings.
#[must_use]
pub(crate) fn line_edits(old: &str, new: &str) -> Vec<Edit> {
    fn ids<'s>(lines: &[&'s str], table: &mut std::collections::HashMap<&'s str, u32>) -> Vec<u32> {
        lines
            .iter()
            .map(|l| {
                let next = u32::try_from(table.len()).unwrap_or(u32::MAX);
                *table.entry(l).or_insert(next)
            })
            .collect()
    }
    let a: Vec<&str> = old.split_inclusive('\n').collect();
    let b: Vec<&str> = new.split_inclusive('\n').collect();
    let mut table = std::collections::HashMap::new();
    let ai = ids(&a, &mut table);
    let bi = ids(&b, &mut table);
    let mut starts = Vec::with_capacity(a.len() + 1);
    let mut at = 0;
    starts.push(0);
    for l in &a {
        at += l.len();
        starts.push(at);
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    for (x, y) in crate::diff::matches(&ai, &bi)
        .into_iter()
        .chain(std::iter::once((a.len(), b.len())))
    {
        if i < x || j < y {
            let range = Span::new(starts[i], starts[x]);
            let text = b[j..y].concat();
            let reference = &old[range.range()];
            let text = if reference.is_empty() || !reference.contains('\r') {
                text
            } else {
                super::keep_line_endings(reference, &text.replace("\r\n", "\n")).into_owned()
            };
            out.push(Edit::replace(range, text));
        }
        i = x + 1;
        j = y + 1;
    }
    out
}

/// Applies `edits` to `text`, all against the original offsets (R-3.1.25).
///
/// Bytes outside every edit's range are copied unchanged. Edits may come in any order;
/// insertions at the same offset are applied in the order given. An empty list returns `text`
/// unchanged.
///
/// # Errors
/// Returns an error, and changes nothing, if a range is out of bounds, splits a character, or
/// overlaps another edit.
pub fn apply_edits(text: &str, edits: &[Edit]) -> Result<String, EditError> {
    let mut order: Vec<&Edit> = edits.iter().collect();
    order.sort_by_key(|e| (e.range.start, e.range.end));
    let mut prev: Option<Span> = None;
    for e in &order {
        let Span { start, end } = e.range;
        if start > end || end > text.len() {
            return Err(EditError::OutOfBounds {
                start,
                end,
                len: text.len(),
            });
        }
        if !text.is_char_boundary(start) || !text.is_char_boundary(end) {
            return Err(EditError::NotCharBoundary { start, end });
        }
        if let Some(p) = prev
            && start < p.end
        {
            return Err(EditError::Overlap {
                first_start: p.start,
                first_end: p.end,
                second_start: start,
                second_end: end,
            });
        }
        prev = Some(e.range);
    }
    let extra: usize = order.iter().map(|e| e.replacement.len()).sum();
    let mut out = String::with_capacity(text.len() + extra);
    let mut cursor = 0;
    for e in order {
        out.push_str(&text[cursor..e.range.start]);
        out.push_str(&e.replacement);
        cursor = e.range.end;
    }
    out.push_str(&text[cursor..]);
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn r_3_10_6_find_replace_needs_each_text_exactly_once() {
        // R-3.10.6, R-3.3.43
        let text = "ab ab ab -- ---";
        assert_eq!(
            find_replace_edits(text, [("ab ab", "x")]),
            Err(FindReplaceError::Repeated {
                find: "ab ab".into(),
                count: 2
            })
        );
        assert_eq!(
            find_replace_edits("a --- b", [("--", "x")]),
            Err(FindReplaceError::Repeated {
                find: "--".into(),
                count: 2
            })
        );
        assert_eq!(
            find_replace_edits("", [("", "x")]),
            Err(FindReplaceError::Empty)
        );
        assert_eq!(
            find_replace_edits(text, [("zz", "x")]),
            Err(FindReplaceError::Missing("zz".into()))
        );
        assert_eq!(
            find_replace_edits("hello world", [("hello w", "a"), ("o wor", "b")]),
            Err(FindReplaceError::Overlap("hello w".into(), "o wor".into()))
        );
        // Same version, minimal spans.
        let edits =
            find_replace_edits("Daily log\nend", [("log", "notes"), ("end", "fin")]).unwrap();
        assert_eq!(
            edits,
            [
                Edit::replace(Span::new(6, 9), "notes"),
                Edit::replace(Span::new(10, 13), "fin")
            ]
        );
        assert_eq!(
            apply_edits("Daily log\nend", &edits).unwrap(),
            "Daily notes\nfin"
        );
        assert_eq!(
            find_replace_edits("é é", [("é", "e")])
                .unwrap_err()
                .to_string(),
            "`é` occurs 2 times; make it unique"
        );
    }

    #[test]
    fn r_3_1_25_applies_against_original_offsets() {
        // R-3.1.25
        let text = "hello world";
        let edits = [
            Edit::replace(Span::new(6, 11), "there"),
            Edit::insert(0, ">> "),
            Edit::delete(Span::new(4, 5)),
        ];
        assert_eq!(apply_edits(text, &edits).unwrap(), ">> hell there");
        assert_eq!(apply_edits(text, &[]).unwrap(), text);
    }

    #[test]
    fn r_3_1_25_insertions_at_one_offset_keep_their_order() {
        // R-3.1.25
        let edits = [
            Edit::insert(1, "a"),
            Edit::insert(1, "b"),
            Edit::replace(Span::new(1, 2), "Y"),
        ];
        assert_eq!(apply_edits("xyz", &edits).unwrap(), "xabYz");
    }

    #[test]
    fn r_3_1_25_rejects_bad_edits() {
        // R-3.1.25
        assert!(matches!(
            apply_edits("abc", &[Edit::insert(4, "x")]),
            Err(EditError::OutOfBounds { .. })
        ));
        assert!(matches!(
            apply_edits("abc", &[Edit::replace(Span::new(2, 1), "x")]),
            Err(EditError::OutOfBounds { .. })
        ));
        assert!(matches!(
            apply_edits("é", &[Edit::insert(1, "x")]),
            Err(EditError::NotCharBoundary { .. })
        ));
        let overlap = apply_edits(
            "abcdef",
            &[
                Edit::replace(Span::new(0, 3), "x"),
                Edit::replace(Span::new(2, 4), "y"),
            ],
        );
        assert!(matches!(overlap, Err(EditError::Overlap { .. })));
        for e in [
            EditError::OutOfBounds {
                start: 1,
                end: 2,
                len: 0,
            },
            EditError::NotCharBoundary { start: 1, end: 2 },
            EditError::Overlap {
                first_start: 0,
                first_end: 1,
                second_start: 0,
                second_end: 1,
            },
        ] {
            assert_ne!(e.to_string(), "");
        }
    }
}
