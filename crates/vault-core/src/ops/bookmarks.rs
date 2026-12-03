// SPDX-License-Identifier: AGPL-3.0-or-later
//! The bookmarks note's edits (R-3.3.99; docs/proposals/notes-round.md §3.5): a bookmark is a
//! list item of the note with a link, the item's first link; every other line is kept and
//! ignored. Each edit changes one line (two for a move) and nothing else.

use super::set::NoteSet;
use super::{OpError, OpOutcome};
use crate::format::{Edit, Line, ParsedNote, indent_width};
use crate::model::{Link, Span};
use crate::paths::VaultPath;

/// The heading a new bookmarks note gets: English in every locale, as `Inbox.md` is.
pub const BOOKMARKS_HEADING: &str = "# Bookmarks";

/// The bookmarks of `note` (R-3.3.99): per list item (as the parse finds them,
/// [`ParsedNote::list_items`]) that is not a task and holds a link on its marker line, that line
/// (1-based) and the index of its first link in `note.links`, in the note's order.
#[must_use]
pub fn bookmark_lines(note: &ParsedNote) -> Vec<(u32, usize)> {
    bookmark_items(note)
        .into_iter()
        .map(|(item, link)| (note.list_items[item].line, link))
        .collect()
}

/// [`bookmark_lines`] as indexes into `note.list_items` and `note.links`.
fn bookmark_items(note: &ParsedNote) -> Vec<(usize, usize)> {
    note.list_items
        .iter()
        .enumerate()
        .filter(|(_, item)| item.task.is_none())
        .filter_map(|(i, item)| {
            let on_line = |s: Span| s.start >= item.line_span.start && s.start < item.line_span.end;
            let first = note.links.iter().position(|k| on_line(k.span))?;
            Some((i, first))
        })
        .collect()
}

/// Where a new item goes after the last bookmark (R-3.3.99): after the item's last line that is
/// indented as its content, in columns with a tab to the next multiple of four (its
/// continuation lines stay with it), before any unindented line
/// the parse reads as a lazy continuation (other text, kept below); `None` without bookmarks.
fn after_last_bookmark(note: &ParsedNote, item: &str) -> Option<Edit> {
    let (last, _) = bookmark_items(note).into_iter().last()?;
    let it = &note.list_items[last];
    let src = note.source();
    // Columns, not bytes: a tab goes to the next multiple of four, as the parse reads it. The
    // marker itself is ASCII (`-`, `*`, `+`, digits and `.` or `)`), one column a byte.
    let marker_line = &src[it.line_span.start..it.marker_span.end];
    let marker_indent = marker_line.len() - marker_line.trim_start_matches([' ', '\t']).len();
    let content_col = indent_width(marker_line) + (marker_line.len() - marker_indent) + 1;
    let mut l = note.line(it.line)?;
    for next in (it.line + 1..=it.last_line).filter_map(|n| note.line(n)) {
        let text = &src[next.start..next.content_end];
        if text.trim().is_empty() {
            continue;
        }
        if indent_width(text) < content_col {
            break;
        }
        l = next;
    }
    Some(if l.end > l.content_end {
        Edit::insert(l.end, format!("{item}\n"))
    } else {
        Edit::insert(l.content_end, format!("\n{item}"))
    })
}

/// The line `line` (1-based) of `note`, when it is a bookmark.
fn bookmark_line(note: &ParsedNote, line: u32) -> Option<Line> {
    bookmark_lines(note)
        .iter()
        .any(|(n, _)| *n == line)
        .then(|| note.line(line))
        .flatten()
}

/// The line `line` of the note at `path`, when it is a bookmark whose link `is_written` accepts
/// (the link the caller read there, R-3.3.99).
fn written_bookmark(
    note: &ParsedNote,
    path: &VaultPath,
    line: u32,
    is_written: &dyn Fn(&Link) -> bool,
) -> Result<Line, OpError> {
    let (_, i) = bookmark_lines(note)
        .into_iter()
        .find(|(n, _)| *n == line)
        .ok_or_else(|| not_a_bookmark(path, line))?;
    if !note.links.get(i).is_some_and(is_written) {
        return Err(OpError::OtherBookmark {
            path: path.clone(),
            line,
        });
    }
    note.line(line).ok_or_else(|| not_a_bookmark(path, line))
}

fn not_a_bookmark(path: &VaultPath, line: u32) -> OpError {
    OpError::NotABookmark {
        path: path.clone(),
        line,
    }
}

/// Adds the bookmark `link` (its link text, `[[Plan]]`) to the note at `path` (R-3.3.99): a
/// list item after the last bookmark, else at the end of the note after a blank line; a missing
/// note is made, holding [`BOOKMARKS_HEADING`] and the item.
///
/// # Errors
/// [`OpError::NotANote`] for a path that is no note.
pub fn add_bookmark(set: &NoteSet<'_>, path: &VaultPath, link: &str) -> Result<OpOutcome, OpError> {
    super::require_note_path(path)?;
    let item = format!("- {link}");
    let change = match set.get(path) {
        None => super::FileChange::Create {
            path: path.clone(),
            content: format!("{BOOKMARKS_HEADING}\n\n{item}\n"),
        },
        Some(note) => {
            let src = note.source();
            let edit = after_last_bookmark(note, &item).unwrap_or_else(|| {
                let gap = if src.is_empty() || src.ends_with("\n\n") || src.ends_with("\r\n\r\n") {
                    ""
                } else if src.ends_with('\n') {
                    "\n"
                } else {
                    "\n\n"
                };
                Edit::insert(src.len(), format!("{gap}{item}\n"))
            });
            super::FileChange::Edit {
                path: path.clone(),
                edits: vec![edit],
            }
        }
    };
    Ok(OpOutcome {
        changes: vec![change],
        ..OpOutcome::default()
    })
}

/// The bytes that removing line `l` of `src` deletes: the line with its terminator, or, for a
/// last line without one, with the one terminator before it (`\r\n`, `\n` or `\r`; a blank
/// line before it is kept).
fn removal(src: &str, l: Line) -> Span {
    if l.end > l.content_end || l.start == 0 {
        Span::new(l.start, l.end)
    } else {
        let before = &src[..l.start];
        let terminator = if before.ends_with("\r\n") {
            2
        } else {
            usize::from(before.ends_with(['\n', '\r']))
        };
        Span::new(l.start - terminator, l.end)
    }
}

fn note_of<'a>(set: &NoteSet<'a>, path: &VaultPath) -> Result<&'a ParsedNote, OpError> {
    set.get(path)
        .ok_or_else(|| OpError::NoSuchNote(path.clone()))
}

/// Removes the bookmark on `line` of the note at `path` (R-3.3.99): that line alone, when its
/// link is one `is_written` accepts (the link the caller read on that line).
///
/// # Errors
/// [`OpError::NoSuchNote`]; [`OpError::NotABookmark`] when the line is no bookmark;
/// [`OpError::OtherBookmark`] when its link is another.
pub fn remove_bookmark(
    set: &NoteSet<'_>,
    path: &VaultPath,
    line: u32,
    is_written: &dyn Fn(&Link) -> bool,
) -> Result<OpOutcome, OpError> {
    let note = note_of(set, path)?;
    let l = written_bookmark(note, path, line, is_written)?;
    Ok(OpOutcome {
        changes: vec![super::FileChange::Edit {
            path: path.clone(),
            edits: vec![Edit::delete(removal(note.source(), l))],
        }],
        ..OpOutcome::default()
    })
}

/// Moves the bookmark on `line`, when its link is one `is_written` accepts, to just before the
/// bookmark on `before`, or after the last bookmark (`None`) (R-3.3.99): the line is taken out
/// and written there, every other line kept. A move to where it is changes nothing.
///
/// # Errors
/// [`OpError::NoSuchNote`]; [`OpError::NotABookmark`] when `line` or `before` is no bookmark;
/// [`OpError::OtherBookmark`] when the link on `line` is not one `is_written` accepts.
pub fn move_bookmark(
    set: &NoteSet<'_>,
    path: &VaultPath,
    line: u32,
    is_written: &dyn Fn(&Link) -> bool,
    before: Option<u32>,
) -> Result<OpOutcome, OpError> {
    let note = note_of(set, path)?;
    let src = note.source();
    let l = written_bookmark(note, path, line, is_written)?;
    let moved = &src[l.start..l.content_end];
    let insert = if let Some(b) = before {
        let at = bookmark_line(note, b).ok_or_else(|| not_a_bookmark(path, b))?;
        (b != line && at.start != l.end).then(|| Edit::insert(at.start, format!("{moved}\n")))
    } else if bookmark_lines(note).last().is_some_and(|(n, _)| *n == line) {
        None
    } else {
        after_last_bookmark(note, moved)
    };
    let changes = match insert {
        None => Vec::new(),
        Some(insert) => vec![super::FileChange::Edit {
            path: path.clone(),
            edits: vec![Edit::delete(removal(src, l)), insert],
        }],
    };
    Ok(OpOutcome {
        changes,
        ..OpOutcome::default()
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use crate::format::apply_edits;
    use crate::ops::FileChange;

    fn vp(s: &str) -> VaultPath {
        VaultPath::new(s).unwrap()
    }

    /// Any link: the tests of where an edit goes, which take the line as read.
    fn any(_: &Link) -> bool {
        true
    }

    #[test]
    fn r_3_3_99_a_line_holding_another_bookmark_now_is_refused() {
        // R-3.3.99: the caller's link is checked on the text the edit is made to.
        let p = vp("Bookmarks.md");
        let note = ParsedNote::parse(p.clone(), "- [[New]]\n- [[A]]\n- [[B]]\n");
        let notes = [note];
        let set = NoteSet::new(&notes, vp("Inbox.md"));
        let is_a = |l: &Link| l.target == "A";
        assert!(matches!(
            remove_bookmark(&set, &p, 1, &is_a),
            Err(OpError::OtherBookmark { line: 1, .. })
        ));
        assert!(matches!(
            move_bookmark(&set, &p, 1, &is_a, None),
            Err(OpError::OtherBookmark { line: 1, .. })
        ));
        assert_eq!(
            remove_bookmark(&set, &p, 2, &is_a).unwrap().changes.len(),
            1
        );
        assert_eq!(
            move_bookmark(&set, &p, 2, &is_a, None)
                .unwrap()
                .changes
                .len(),
            1
        );
    }

    fn after(text: &str, op: impl Fn(&NoteSet<'_>) -> Result<OpOutcome, OpError>) -> String {
        let note = ParsedNote::parse(vp("Bookmarks.md"), text);
        let notes = [note];
        let set = NoteSet::new(&notes, vp("Inbox.md"));
        match op(&set).unwrap().changes.as_slice() {
            [] => text.to_owned(),
            [FileChange::Edit { edits, .. }] => apply_edits(text, edits).unwrap(),
            [FileChange::Create { content, .. }] => content.clone(),
            other => panic!("{other:?}"),
        }
    }

    const NOTE: &str = "# Bookmarks\n\nMy pins:\n\n- [[Q3 plan]]\n* [[Handbook#Onboarding|Onboarding]] (start here)\n- [ ] a task [[X]]\n- no link\n1. [[views/Invoices]]\n\n```\n- [[In code]]\n```\n";

    #[test]
    fn r_3_3_99_bookmarks_are_list_items_with_a_link() {
        // R-3.3.99: lines that are not link list items are kept and ignored.
        let note = ParsedNote::parse(vp("Bookmarks.md"), NOTE);
        let lines: Vec<u32> = bookmark_lines(&note).iter().map(|(n, _)| *n).collect();
        assert_eq!(lines, [5, 6, 9]);
        let targets: Vec<&str> = bookmark_lines(&note)
            .iter()
            .map(|(_, i)| note.links[*i].target.as_str())
            .collect();
        assert_eq!(targets, ["Q3 plan", "Handbook", "views/Invoices"]);
        // The parse decides what a list item is (one implementation of the format): `-x` is no
        // marker, and `2.` inside a paragraph cannot start a list.
        let prose = ParsedNote::parse(vp("B.md"), "-x [[A]]\nText\n2. [[B]]\n");
        assert_eq!(bookmark_lines(&prose), []);
    }

    #[test]
    fn r_3_3_99_a_new_bookmark_goes_after_the_whole_last_item() {
        // R-3.3.99: a continuation line stays with the bookmark it belongs to.
        let p = vp("Bookmarks.md");
        let text = "# B\n- [[A]]\n  note about A\nAfter.\n";
        assert_eq!(
            after(text, |s| add_bookmark(s, &p, "[[C]]")),
            "# B\n- [[A]]\n  note about A\n- [[C]]\nAfter.\n"
        );
        let para = "- [[A]]\n\n  more on A\n";
        assert_eq!(
            after(para, |s| add_bookmark(s, &p, "[[C]]")),
            "- [[A]]\n\n  more on A\n- [[C]]\n"
        );
        let two = "# B\n- [[A]]\n  note about A\n- [[B]]\n";
        assert_eq!(
            after(two, |s| move_bookmark(s, &p, 2, &any, None)),
            "# B\n  note about A\n- [[B]]\n- [[A]]\n"
        );
    }

    #[test]
    fn r_3_3_99_tab_indented_lines_stay_with_the_last_bookmark() {
        // R-3.3.99: a tab is indentation to the next multiple of four columns (CommonMark, as the
        // parse reads it), so a tab-indented continuation line or nested item belongs to the
        // bookmark above it and a new or moved bookmark goes after it.
        let p = vp("Bookmarks.md");
        let nested = "- [[A]]\n\t- why A matters\n";
        assert_eq!(
            after(nested, |s| add_bookmark(s, &p, "[[C]]")),
            "- [[A]]\n\t- why A matters\n- [[C]]\n"
        );
        let continued = "- [[A]]\n\tnote about A\n";
        assert_eq!(
            after(continued, |s| add_bookmark(s, &p, "[[C]]")),
            "- [[A]]\n\tnote about A\n- [[C]]\n"
        );
        assert_eq!(
            after("- [[B]]\n- [[A]]\n\t- why A matters\n", |s| move_bookmark(
                s, &p, 1, &any, None
            )),
            "- [[A]]\n\t- why A matters\n- [[B]]\n"
        );
        assert_eq!(
            after("- [[B]]\n- [[A]]\n\tnote about A\n", |s| move_bookmark(
                s, &p, 1, &any, None
            )),
            "- [[A]]\n\tnote about A\n- [[B]]\n"
        );
        // An indented bookmark: a tab after a space still reaches column four, past its content.
        assert_eq!(
            after(" - [[A]]\n \tnote about A\nAfter.\n", |s| add_bookmark(
                s, &p, "[[C]]"
            )),
            " - [[A]]\n \tnote about A\n- [[C]]\nAfter.\n"
        );
    }

    #[test]
    fn r_3_3_99_removing_an_unterminated_last_bookmark_keeps_the_blank_line_before() {
        // R-3.3.99: that one line goes, with one line ending; every other line is kept.
        let p = vp("Bookmarks.md");
        assert_eq!(
            after("- [[A]]\n\n- [[B]]", |s| remove_bookmark(s, &p, 3, &any)),
            "- [[A]]\n"
        );
        assert_eq!(
            after("- [[A]]\r\n\r\n- [[B]]", |s| remove_bookmark(
                s, &p, 3, &any
            )),
            "- [[A]]\r\n"
        );
        assert_eq!(
            after("- [[A]]\n\n- [[B]]", |s| move_bookmark(
                s,
                &p,
                3,
                &any,
                Some(1)
            )),
            "- [[B]]\n- [[A]]\n"
        );
    }

    #[test]
    fn r_3_3_99_a_bookmark_is_added_as_one_line() {
        // R-3.3.99
        let p = vp("Bookmarks.md");
        let added = after(NOTE, |s| add_bookmark(s, &p, "[[New]]"));
        assert_eq!(
            added,
            NOTE.replace(
                "1. [[views/Invoices]]\n",
                "1. [[views/Invoices]]\n- [[New]]\n"
            )
        );
        assert_eq!(
            after("# Bookmarks\n- [[A]]", |s| add_bookmark(s, &p, "[[B]]")),
            "# Bookmarks\n- [[A]]\n- [[B]]"
        );
        assert_eq!(
            after("# Bookmarks", |s| add_bookmark(s, &p, "[[B]]")),
            "# Bookmarks\n\n- [[B]]\n"
        );
        assert_eq!(
            after("# Bookmarks\n", |s| add_bookmark(s, &p, "[[B]]")),
            "# Bookmarks\n\n- [[B]]\n"
        );
        // A missing note is made.
        let notes: [ParsedNote; 0] = [];
        let set = NoteSet::new(&notes, vp("Inbox.md"));
        let made = add_bookmark(&set, &p, "[[B]]").unwrap();
        assert_eq!(
            made.changes,
            [FileChange::Create {
                path: p.clone(),
                content: "# Bookmarks\n\n- [[B]]\n".into()
            }]
        );
        assert!(matches!(
            add_bookmark(&set, &vp("a.txt"), "[[B]]"),
            Err(OpError::NotANote(_))
        ));
    }

    #[test]
    fn r_3_3_99_a_bookmark_is_removed_alone() {
        // R-3.3.99
        let p = vp("Bookmarks.md");
        assert_eq!(
            after(NOTE, |s| remove_bookmark(s, &p, 6, &any)),
            NOTE.replace("* [[Handbook#Onboarding|Onboarding]] (start here)\n", "")
        );
        assert_eq!(
            after("# B\n- [[A]]\n- [[B]]", |s| remove_bookmark(s, &p, 3, &any)),
            "# B\n- [[A]]"
        );
        for line in [1, 7, 8, 12, 99] {
            let note = ParsedNote::parse(p.clone(), NOTE);
            let notes = [note];
            let set = NoteSet::new(&notes, vp("Inbox.md"));
            assert!(matches!(
                remove_bookmark(&set, &p, line, &any),
                Err(OpError::NotABookmark { .. })
            ));
        }
    }

    #[test]
    fn r_3_3_99_a_bookmark_moves_as_one_line() {
        // R-3.3.99
        let p = vp("Bookmarks.md");
        let text = "# B\n- [[A]]\n- [[B]]\n- [[C]]\n";
        assert_eq!(
            after(text, |s| move_bookmark(s, &p, 4, &any, Some(2))),
            "# B\n- [[C]]\n- [[A]]\n- [[B]]\n"
        );
        assert_eq!(
            after(text, |s| move_bookmark(s, &p, 2, &any, None)),
            "# B\n- [[B]]\n- [[C]]\n- [[A]]\n"
        );
        assert_eq!(
            after(text, |s| move_bookmark(s, &p, 2, &any, Some(4))),
            "# B\n- [[B]]\n- [[A]]\n- [[C]]\n"
        );
        // Where it is already: nothing.
        for (line, before) in [(2, Some(3)), (2, Some(2)), (4, None)] {
            assert_eq!(
                after(text, |s| move_bookmark(s, &p, line, &any, before)),
                text
            );
        }
        // Without a last line ending.
        let open = "# B\n- [[A]]\n- [[B]]";
        assert_eq!(
            after(open, |s| move_bookmark(s, &p, 3, &any, Some(2))),
            "# B\n- [[B]]\n- [[A]]"
        );
        assert_eq!(
            after(open, |s| move_bookmark(s, &p, 2, &any, None)),
            "# B\n- [[B]]\n- [[A]]"
        );
    }
}
