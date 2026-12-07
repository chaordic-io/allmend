// SPDX-License-Identifier: AGPL-3.0-or-later
//! Tests of a task's comments (R-3.1.89).

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use super::*;
use crate::format::apply_edits;
use crate::paths::VaultPath;
use proptest::prelude::*;

const AT: &str = "2026-12-06 14:02";

fn parse(text: &str) -> ParsedNote {
    ParsedNote::parse(VaultPath::new("a.md").unwrap(), text.to_owned())
}

fn add(text: &str, index: usize, author: &str, comment: &str) -> String {
    let edit = parse(text)
        .comment_add_edit(index, AT, author, &comment_text(comment).unwrap())
        .unwrap();
    apply_edits(text, &[edit]).unwrap()
}

fn edit(text: &str, index: usize, n: usize, comment: &str) -> String {
    match parse(text)
        .comment_edit_edit(index, n, &comment_text(comment).unwrap())
        .unwrap()
    {
        Some(e) => apply_edits(text, &[e]).unwrap(),
        None => text.to_owned(),
    }
}

fn delete(text: &str, index: usize, n: usize) -> String {
    let e = parse(text).comment_delete_edit(index, n).unwrap();
    apply_edits(text, &[e]).unwrap()
}

fn texts(text: &str, index: usize) -> Vec<(Option<String>, Option<String>, String)> {
    parse(text)
        .comments(index)
        .into_iter()
        .map(|c| (c.at, c.author, c.text))
        .collect()
}

fn said(
    at: Option<&str>,
    author: Option<&str>,
    text: &str,
) -> (Option<String>, Option<String>, String) {
    (
        at.map(str::to_owned),
        author.map(str::to_owned),
        text.to_owned(),
    )
}

#[test]
fn r_3_1_89_comments_are_the_bullets_under_the_marker() {
    // R-3.1.89: the proposal's example.
    let text = "- [ ] Draft the venue shortlist @assign(agent:claude) @id(t-4k2m)\n  Comments:\n    - 2026-12-06 14:02 agent:claude: 5 venues found, 3 fit; see [[Venue shortlist]]\n    - 2026-12-06 15:10 wille: Go with Hall B\n";
    let note = parse(text);
    let c = note.comments(0);
    assert_eq!(c.len(), 2);
    assert_eq!(c[0].at.as_deref(), Some("2026-12-06 14:02"));
    assert_eq!(c[0].author.as_deref(), Some("agent:claude"));
    assert_eq!(c[0].text, "5 venues found, 3 fit; see [[Venue shortlist]]");
    assert_eq!((c[0].line, c[0].last_line), (3, 3));
    assert_eq!(c[1].author.as_deref(), Some("wille"));
    assert_eq!(c[1].text, "Go with Hall B");
    let list = note.comment_list(0, CommentListKind::Comments).unwrap();
    assert_eq!((list.line, list.last_line), (2, 4));
    // Not a list: another case, text after the marker, inside code, a bullet.
    for text in [
        "- [ ] Q\n  comments:\n    - 2026-12-06 14:02 a: x\n",
        "- [ ] Q\n  Comments: x\n    - 2026-12-06 14:02 a: x\n",
        "- [ ] Q\n  ```\n  Comments:\n    - 2026-12-06 14:02 a: x\n  ```\n",
        "- [ ] Q\n  - Comments:\n      - 2026-12-06 14:02 a: x\n",
    ] {
        assert_eq!(parse(text).comments(0), vec![], "{text}");
    }
    // A bullet at the marker's own indentation is no comment; a subtask has none of its parent's.
    assert_eq!(texts("- [ ] Q\n  Comments:\n  - x\n", 0), vec![]);
    assert_eq!(
        texts("- [ ] Q\n  Comments:\n    - x\n  - [ ] Sub\n", 1),
        vec![]
    );
}

#[test]
fn r_3_1_89_a_comment_may_have_several_lines() {
    // R-3.1.89 (§Q4 (a)): lines indented under the bullet are the comment's, blank lines
    // between them too; a line at the marker's indentation ends the list.
    let text = "- [ ] Q\n  Comments:\n    - 2026-12-06 14:02 app: First line\n      second line\n\n      after a blank\n        indented more\n    - 2026-12-06 15:00 app: next\n  Outcome: done\n";
    let c = parse(text).comments(0);
    assert_eq!(c.len(), 2);
    assert_eq!(
        c[0].text,
        "First line\nsecond line\n\nafter a blank\n  indented more"
    );
    assert_eq!((c[0].line, c[0].last_line), (3, 7));
    assert_eq!(c[1].text, "next");
    assert_eq!(parse(text).outcome(0).unwrap().text, "done");
    // A nested bullet under a comment is its text.
    assert_eq!(
        texts(
            "- [ ] Q\n  Comments:\n    - 2026-12-06 14:02 app: Steps:\n      - one\n      - two\n",
            0
        ),
        vec![said(Some(AT), Some("app"), "Steps:\n- one\n- two")]
    );
}

#[test]
fn r_3_1_89_a_log_list_is_read_as_comments() {
    // R-3.1.89: the agent guide's earlier work log (R-3.3.80); a bullet without a time and
    // author is its text as written, one with a time but no author has a time.
    let text = "- [ ] Q\n  Log:\n    - Read [[Spec]]\n    - 2026-11-29 10:40 Drafted the outline\n    - 2026-11-29 11:00 agent:claude: Done\n  Comments:\n    - 2026-12-06 14:02 app: Thanks\n";
    assert_eq!(
        texts(text, 0),
        vec![
            said(None, None, "Read [[Spec]]"),
            said(Some("2026-11-29 10:40"), None, "Drafted the outline"),
            said(Some("2026-11-29 11:00"), Some("agent:claude"), "Done"),
            said(Some(AT), Some("app"), "Thanks"),
        ]
    );
    // `Log: [[Note]]` is a link, not a list.
    assert_eq!(texts("- [ ] Q\n  Log: [[Venue search log]]\n", 0), vec![]);
    // Not a time: an impossible date, no space after it.
    assert_eq!(
        texts(
            "- [ ] Q\n  Log:\n    - 2026-13-01 10:00 a: x\n    - 2026-11-29 10:40:x\n",
            0
        ),
        vec![
            said(None, None, "2026-13-01 10:00 a: x"),
            said(None, None, "2026-11-29 10:40:x")
        ]
    );
}

#[test]
fn r_3_1_89_a_text_is_written_as_given() {
    assert_eq!(comment_text("  hi  ").unwrap(), "hi");
    assert_eq!(
        comment_text("\n\n a\r\n  b \r\rc\n\n").unwrap(),
        "a\n  b\n\nc"
    );
    assert_eq!(comment_text(" \n\t\n"), Err(CommentError::Blank));
    assert_eq!(comment_text(""), Err(CommentError::Blank));
    assert!(is_comment_stamp("2026-12-06 14:02"));
    assert!(!is_comment_stamp("2026-12-06 24:02"));
    assert!(!is_comment_stamp("2026-12-06T14:02"));
    let now = jiff::civil::date(2026, 12, 6).at(9, 5, 30, 0);
    assert_eq!(comment_stamp(&now), "2026-12-06 09:05");
}

#[test]
fn r_3_1_89_adding_appends_a_bullet_or_makes_the_list() {
    // A new list after the description, before the first subtask.
    assert_eq!(
        add(
            "- [ ] Q @id(t-q1)\n  Find venues.\n  - [ ] Sub\n",
            0,
            "agent:claude",
            "Found 5"
        ),
        "- [ ] Q @id(t-q1)\n  Find venues.\n  Comments:\n    - 2026-12-06 14:02 agent:claude: Found 5\n  - [ ] Sub\n"
    );
    // No description: directly under the task line, at the checkbox.
    assert_eq!(
        add("- [ ] Q", 0, "app", "x"),
        "- [ ] Q\n  Comments:\n    - 2026-12-06 14:02 app: x\n"
    );
    assert_eq!(
        add("1. [ ] Q\n", 0, "app", "x"),
        "1. [ ] Q\n   Comments:\n     - 2026-12-06 14:02 app: x\n"
    );
    // A nested task: at its own content indentation.
    assert_eq!(
        add("- [ ] P\n  - [ ] Q\n  - [ ] R\n", 1, "app", "x"),
        "- [ ] P\n  - [ ] Q\n    Comments:\n      - 2026-12-06 14:02 app: x\n  - [ ] R\n"
    );
    // Appended after the last comment, at its bullets' indentation, its marker kept.
    assert_eq!(
        add(
            "- [ ] Q\n  Comments:\n      * 2026-12-05 10:00 app: one\n        more\n  - [ ] Sub\n",
            0,
            "app",
            "two\nlines"
        ),
        "- [ ] Q\n  Comments:\n      * 2026-12-05 10:00 app: one\n        more\n      - 2026-12-06 14:02 app: two\n        lines\n  - [ ] Sub\n"
    );
    // Several lines and paragraphs.
    assert_eq!(
        add("- [ ] Q\n", 0, "app", "a\n\nb"),
        "- [ ] Q\n  Comments:\n    - 2026-12-06 14:02 app: a\n\n      b\n"
    );
    // A `Log:` list stays as it is: the comments go into a `Comments:` list after it, a blank
    // line between so the marker is no part of the log's last bullet.
    assert_eq!(
        add("- [ ] Q\n  Log:\n    - did a thing\n", 0, "app", "x"),
        "- [ ] Q\n  Log:\n    - did a thing\n\n  Comments:\n    - 2026-12-06 14:02 app: x\n"
    );
    // After the `Context:` list.
    assert_eq!(
        add("- [ ] Q\n  Context:\n    - [[A]]\n", 0, "app", "x"),
        "- [ ] Q\n  Context:\n    - [[A]]\n\n  Comments:\n    - 2026-12-06 14:02 app: x\n"
    );
}

#[test]
fn r_3_1_89_the_blank_line_under_a_bullet_is_kept_when_the_note_has_no_final_newline() {
    // R-3.1.89: the bullet above is the note's last line, without a terminator (as Obsidian often
    // saves): the terminator is not the blank line that keeps `Comments:` out of the bullet.
    // Before, only the terminator was written and the list joined the bullet in other editors.
    for list in ["  Context:\n    - [[A]]", "  Log:\n    - did a thing"] {
        let out = add(&format!("- [ ] Q\n{list}"), 0, "app", "x");
        assert_eq!(
            out,
            format!("- [ ] Q\n{list}\n\n  Comments:\n    - 2026-12-06 14:02 app: x\n")
        );
        assert_eq!(
            texts(&out, 0).last().unwrap(),
            &said(Some(AT), Some("app"), "x")
        );
    }
    // A CRLF note the same, with its own ending.
    assert_eq!(
        add("- [ ] Q\r\n  Context:\r\n    - [[A]]", 0, "app", "x"),
        "- [ ] Q\r\n  Context:\r\n    - [[A]]\r\n\r\n  Comments:\r\n    - 2026-12-06 14:02 app: x\r\n"
    );
}

#[test]
fn r_3_1_89_comments_go_above_the_outcome() {
    // R-3.1.89: above `Outcome:`, a blank line keeping it out of the last bullet.
    assert_eq!(
        add(
            "- [x] Q\n  Text.\n  Outcome: yes\n  - [x] A\n",
            0,
            "app",
            "x"
        ),
        "- [x] Q\n  Text.\n  Comments:\n    - 2026-12-06 14:02 app: x\n\n  Outcome: yes\n  - [x] A\n"
    );
    // A second comment goes after the first, the blank line staying where it is.
    let once = add("- [x] Q\n  Outcome: yes\n", 0, "app", "one");
    assert_eq!(
        add(&once, 0, "app", "two"),
        "- [x] Q\n  Comments:\n    - 2026-12-06 14:02 app: one\n    - 2026-12-06 14:02 app: two\n\n  Outcome: yes\n"
    );
}

#[test]
fn r_3_1_89_a_new_list_never_joins_a_table_or_quote_above() {
    assert_eq!(
        add("- [ ] Q\n  > context\n", 0, "app", "x"),
        "- [ ] Q\n  > context\n\n  Comments:\n    - 2026-12-06 14:02 app: x\n"
    );
    assert_eq!(
        add(
            "- [ ] Q\n  | a | b |\n  | - | - |\n  - [ ] A\n",
            0,
            "app",
            "x"
        ),
        "- [ ] Q\n  | a | b |\n  | - | - |\n\n  Comments:\n    - 2026-12-06 14:02 app: x\n  - [ ] A\n"
    );
    // A line outside the item right below gets a blank line after the list.
    assert_eq!(
        add("- [ ] Q\n  ---\nParagraph\n", 0, "app", "x"),
        "- [ ] Q\n  ---\n  Comments:\n    - 2026-12-06 14:02 app: x\n\nParagraph\n"
    );
}

#[test]
fn r_3_1_89_crlf_notes_keep_their_shape() {
    let out = add("- [ ] Q\r\n  Text\r\n  - [ ] A\r\n", 0, "app", "a\nb");
    assert_eq!(
        out,
        "- [ ] Q\r\n  Text\r\n  Comments:\r\n    - 2026-12-06 14:02 app: a\r\n      b\r\n  - [ ] A\r\n"
    );
    assert_eq!(
        edit(&out, 0, 0, "c\nd"),
        "- [ ] Q\r\n  Text\r\n  Comments:\r\n    - 2026-12-06 14:02 app: c\r\n      d\r\n  - [ ] A\r\n"
    );
}

#[test]
fn r_3_1_89_editing_replaces_the_text_and_keeps_the_head() {
    let text = "- [ ] Q\n  Comments:\n    *   2026-12-05 10:00   app:  one\n        more\n    - 2026-12-06 14:02 app: two\n";
    assert_eq!(
        edit(text, 0, 0, "uno"),
        "- [ ] Q\n  Comments:\n    *   2026-12-05 10:00   app: uno\n    - 2026-12-06 14:02 app: two\n"
    );
    assert_eq!(
        edit(text, 0, 1, "dos\ntres"),
        "- [ ] Q\n  Comments:\n    *   2026-12-05 10:00   app:  one\n        more\n    - 2026-12-06 14:02 app: dos\n      tres\n"
    );
    // The same text writes nothing.
    assert_eq!(parse(text).comment_edit_edit(0, 1, "two").unwrap(), None);
    // A comment with no time and author is replaced from its bullet's text on.
    assert_eq!(
        edit("- [ ] Q\n  Log:\n    - old entry\n", 0, 0, "new entry"),
        "- [ ] Q\n  Log:\n    - new entry\n"
    );
    assert_eq!(
        parse(text).comment_edit_edit(0, 2, "x"),
        Err(CommentError::NoSuchComment(2))
    );
    assert_eq!(
        parse(text).comment_edit_edit(0, 0, " "),
        Err(CommentError::Blank)
    );
}

#[test]
fn r_3_1_89_deleting_takes_the_lines_off() {
    let text = "- [ ] Q\n  Comments:\n    - 2026-12-05 10:00 app: one\n      more\n    - 2026-12-06 14:02 app: two\n  - [ ] Sub\n";
    assert_eq!(
        delete(text, 0, 0),
        "- [ ] Q\n  Comments:\n    - 2026-12-06 14:02 app: two\n  - [ ] Sub\n"
    );
    // The last comment takes the marker with it.
    assert_eq!(delete(&delete(text, 0, 0), 0, 0), "- [ ] Q\n  - [ ] Sub\n");
    assert_eq!(
        delete(
            "- [ ] Q\n  Comments:\n    - 2026-12-05 10:00 app: one",
            0,
            0
        ),
        "- [ ] Q"
    );
    assert_eq!(
        parse(text).comment_delete_edit(0, 5),
        Err(CommentError::NoSuchComment(5))
    );
    // Another task's comments are not counted.
    assert_eq!(
        parse(text).comment_delete_edit(1, 0),
        Err(CommentError::NoSuchComment(0))
    );
}

#[test]
fn r_3_1_89_adding_then_deleting_gives_the_text_back() {
    // Minimal writes: the blank lines an add put around a new list go with its only comment.
    for text in [
        "- [ ] Q\n  Text.\n  Log:\n    - a\n",
        "- [x] Q\n  Outcome: yes\n  - [x] A\n",
        "- [ ] Q\n  | a | b |\n  | - | - |\n  - [ ] A\n",
        "- [ ] Q\n  > context\n",
        "- [ ] Q\n  ---\nParagraph\n",
        "- [ ] Q\n  Context:\n    - [[A]]\n",
        "- [ ] Q\n  Comments:\n    - 2026-12-05 10:00 app: one\n",
    ] {
        let with = add(text, 0, "app", "x\n\ny");
        assert_ne!(with, text);
        let n = parse(&with).comments(0).len() - 1;
        assert_eq!(delete(&with, 0, n), text, "{with:?}");
    }
}

#[test]
fn r_3_1_89_a_refusal_says_why() {
    // A line that would be a task, a heading, a quote or a code block is no comment's text.
    for bad in [
        "x\n- [ ] task",
        "x\n# Heading",
        "x\n> quote",
        "x\n```",
        "x\n---",
    ] {
        assert_eq!(
            parse("- [ ] Q\n").comment_add_edit(0, AT, "app", bad),
            Err(CommentError::NotText(bad.to_owned())),
            "{bad}"
        );
    }
    // A fence left open: the list would be code.
    assert_eq!(
        parse("- [ ] Q\n  ```\n  code\n").comment_add_edit(0, AT, "app", "x"),
        Err(CommentError::NoRoom)
    );
    assert_eq!(
        parse("- [ ] Q\n").comment_add_edit(0, AT, "app", "  "),
        Err(CommentError::Blank)
    );
}

#[test]
fn r_3_1_89_links_in_comments_are_the_task_s() {
    // R-3.1.89, R-3.2.23: a comment is description text, so its links are the task's.
    let text = add("- [ ] Q @id(t-q1)\n", 0, "app", "See [[Venue shortlist]]");
    let note = parse(&text);
    assert!(note.links.iter().any(|l| l.target == "Venue shortlist"));
}

#[test]
fn r_3_1_72_context_goes_above_the_comments() {
    // R-3.1.72 with R-3.1.89: a new `Context:` list goes above `Comments:`.
    let text = "- [ ] Q\n  Comments:\n    - 2026-12-06 14:02 app: x\n";
    let edit = parse(text)
        .context_edit(0, &["[[A]]".to_owned()])
        .unwrap()
        .unwrap();
    assert_eq!(
        apply_edits(text, &[edit]).unwrap(),
        "- [ ] Q\n  Context:\n    - [[A]]\n\n  Comments:\n    - 2026-12-06 14:02 app: x\n"
    );
}

fn note_text() -> impl Strategy<Value = String> {
    crate::format::test_notes::note_from(vec![
        "- [ ] Q",
        "- [x] Done thing @id(t-aa1)",
        "  - [ ] Option A",
        "    - [ ] deep",
        "  Context line",
        "  - a bullet",
        "  Context:",
        "    - [[Old]]",
        "  Comments:",
        "    - 2026-12-01 09:00 app: earlier",
        "      more of it",
        "    - 2026-12-01 09:30 agent:claude: theirs",
        "  Log:",
        "    - an entry",
        "  Outcome: earlier",
        "",
        "# Heading",
        "Paragraph",
        "  ```",
        "  | a | b |",
        "  | - | - |",
        "  > quoted",
        "  ---",
    ])
}

fn comment() -> impl Strategy<Value = String> {
    prop_oneof![
        "[A-Za-z][A-Za-z0-9 ,.;:!?'()-]{0,30}",
        Just("See [[Venue]] and [[@t-9a1b]]".to_owned()),
        Just("first\nsecond".to_owned()),
        Just("para\n\nnext para".to_owned()),
        Just("steps:\n- one\n- two".to_owned()),
        Just("Outcome: not the outcome".to_owned()),
        // Continuation lines indented past the text column, tabs and CRLF, kept as written.
        Just("a\n    b".to_owned()),
        Just("a\r\n\tb\r\n".to_owned()),
        Just("  lead\ttab  \n\n  ".to_owned()),
        Just("Grüße — 東京 😀\n  ünïcode".to_owned()),
    ]
}

/// Any text a person may type or paste into a comment box: line breaks of every kind, tabs,
/// spaces and other whitespace anywhere, non-ASCII, markdown punctuation.
fn raw_text() -> impl Strategy<Value = String> {
    "[ \t\r\na-zA-Z0-9éßü東😀\u{a0}\u{3000}\\[\\]#>*`|:-]{0,40}"
}

/// Whether the lines of `a` are those of `b` with lines added between them: no line lost.
fn keeps_every_line(a: &str, b: &str) -> bool {
    let mut lines = b.lines();
    a.lines().all(|l| lines.any(|m| m == l))
}

proptest! {
    #[test]
    fn r_3_1_89_a_text_is_normalised_once(raw in raw_text()) {
        // R-3.1.89: `comment_text` is idempotent (an edit compares the text as read with the
        // normalised `expected`), and a text it accepts is written to a task with nothing else
        // and reads back as exactly that text, unless it is refused as not being plain text or
        // having no room.
        let Ok(body) = comment_text(&raw) else {
            prop_assert!(raw.trim().is_empty(), "{raw:?}");
            return Ok(());
        };
        prop_assert_eq!(comment_text(&body), Ok(body.clone()));
        prop_assert!(!body.contains('\r'));
        prop_assert!(body.lines().all(|l| l == l.trim_end()));
        prop_assert_eq!(body.trim_start(), body.as_str());
        let bare = "- [ ] T\n";
        match parse(bare).comment_add_edit(0, AT, "app", &body) {
            Ok(edit) => {
                let after = apply_edits(bare, &[edit]).unwrap();
                prop_assert_eq!(texts(&after, 0), vec![said(Some(AT), Some("app"), &body)]);
            }
            Err(e) => prop_assert!(matches!(e, CommentError::NoRoom | CommentError::NotText(_)), "{e}"),
        }
    }

    #[test]
    fn r_3_1_89_adding_never_drops_text_and_reads_back(text in note_text(), raw in comment(), pick in 0usize..8) {
        // R-3.1.89: a comment added reads back as given, after the comments there were; every
        // byte of the note is kept (the edit only inserts), every other task's description and
        // the task's other lines are as they were, and deleting it again gives the text back.
        let note = parse(&text);
        let index = pick % note.tasks.len();
        let body = comment_text(&raw).unwrap();
        let before = note.comments(index);
        let edit = match note.comment_add_edit(index, AT, "app", &body) {
            Ok(e) => e,
            Err(e) => {
                prop_assert!(matches!(e, CommentError::NoRoom | CommentError::NotText(_)), "{e}");
                return Ok(());
            }
        };
        prop_assert!(edit.range.is_empty(), "adding replaced text");
        let (after, back) = crate::format::test_notes::applied_keeping_tasks(&text, &edit)?;
        prop_assert!(keeps_every_line(&text, &after));
        let now = back.comments(index);
        prop_assert_eq!(now.len(), before.len() + 1);
        let added = now.iter().find(|c| !before.iter().any(|b| b.text == c.text && b.at == c.at && b.author == c.author && b.line <= c.line)).or(now.last()).unwrap();
        prop_assert_eq!(&added.text, &body);
        for i in 0..note.tasks.len() {
            prop_assert_eq!(back.outcome(i).map(|o| o.text), note.outcome(i).map(|o| o.text));
            prop_assert_eq!(back.context(i).map(|c| c.entries()), note.context(i).map(|c| c.entries()));
            if i != index {
                prop_assert_eq!(back.comments(i).len(), note.comments(i).len());
            }
        }
        let n = now.iter().position(|c| c.line == added.line).unwrap();
        // Writing it again as it is changes nothing; taking it off gives the text back (but for
        // a hand-written `Comments:` line without comments, which goes with the last one, and a
        // blank line the person wrote beside the new list, which may go with it: both notes give
        // the same note with the comment, R-3.1.89).
        prop_assert_eq!(back.comment_edit_edit(index, n, &body).unwrap(), None);
        let empty_marker = note
            .comment_list(index, CommentListKind::Comments)
            .is_some_and(|l| l.items.is_empty());
        if let Ok(del) = back.comment_delete_edit(index, n)
            && !empty_marker
        {
            let undone = apply_edits(&after, &[del]).unwrap();
            let solid = |t: &str| t.lines().filter(|l| !l.trim().is_empty()).map(str::to_owned).collect::<Vec<_>>();
            prop_assert_eq!(solid(&undone), solid(&text));
            prop_assert!(undone.len() <= text.len(), "{undone:?}");
            // Added again, it gives the same note: only such a blank line differs.
            let again = parse(&undone).comment_add_edit(index, AT, "app", &body).unwrap();
            prop_assert_eq!(apply_edits(&undone, &[again]).unwrap(), after);
        }
    }

    #[test]
    fn r_3_1_89_editing_reads_back_and_keeps_the_rest(text in note_text(), raw in comment(), pick in 0usize..8, which in 0usize..4) {
        // R-3.1.89: an edited comment reads back with the new text, its time and author as they
        // were, every other comment and line of the note as it was.
        let note = parse(&text);
        let index = pick % note.tasks.len();
        let before = note.comments(index);
        if before.is_empty() {
            return Ok(());
        }
        let n = which % before.len();
        let body = comment_text(&raw).unwrap();
        let edit = match note.comment_edit_edit(index, n, &body) {
            Ok(Some(e)) => e,
            Ok(None) => {
                prop_assert_eq!(&before[n].text, &body);
                return Ok(());
            }
            Err(e) => {
                prop_assert!(matches!(e, CommentError::NoRoom | CommentError::NotText(_)), "{e}");
                return Ok(());
            }
        };
        let (_, back) = crate::format::test_notes::applied_keeping_tasks(&text, &edit)?;
        let now = back.comments(index);
        prop_assert_eq!(now.len(), before.len());
        for (i, (a, b)) in before.iter().zip(&now).enumerate() {
            prop_assert_eq!(&a.at, &b.at);
            prop_assert_eq!(&a.author, &b.author);
            if i == n {
                prop_assert_eq!(&b.text, &body);
            } else {
                prop_assert_eq!(&a.text, &b.text);
            }
        }
        prop_assert_eq!(back.outcome(index).map(|o| o.text), note.outcome(index).map(|o| o.text));
    }

    #[test]
    fn r_3_1_89_parsing_changes_nothing(text in note_text()) {
        // R-3.1.25: reading the comments writes nothing; every comment's text is in the note.
        let note = parse(&text);
        prop_assert_eq!(note.source(), text.as_str());
        for i in 0..note.tasks.len() {
            for c in note.comments(i) {
                prop_assert!(c.line <= c.last_line);
                for l in c.text.lines() {
                    prop_assert!(text.contains(l), "{l:?}");
                }
            }
        }
    }
}

#[test]
fn r_3_1_89_a_lazy_first_line_left_of_a_tab_indented_checkbox_sets_no_indentation() {
    // The first description line is taken into Q's item lazily, at 4 or 5 spaces: left of Q's
    // checkbox column (a tab and two spaces) by display width though it has more bytes. The
    // marker goes at the checkbox column, so the list stays in Q's item (R-3.1.20, R-3.1.89).
    for lazy in ["    ", "     "] {
        let text = format!("- [ ] P\n\t- [ ] Q\n{lazy}text\n");
        let out = add(&text, 1, "app", "Hi");
        assert_eq!(
            out,
            format!("{text}\t  Comments:\n\t    - {AT} app: Hi\n"),
            "{lazy:?}"
        );
        assert_eq!(texts(&out, 1), vec![said(Some(AT), Some("app"), "Hi")]);
    }
    // After a quote as Q's last description line: a blank line, then the checkbox column.
    let text = "- [ ] P\n\t- [ ] Q\n     text\n\t  > quote\n";
    let out = add(text, 1, "app", "Hi");
    assert_eq!(
        out,
        format!("{text}\n\t  Comments:\n\t    - {AT} app: Hi\n")
    );
    assert_eq!(texts(&out, 1), vec![said(Some(AT), Some("app"), "Hi")]);
}
