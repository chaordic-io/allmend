// SPDX-License-Identifier: AGPL-3.0-or-later
//! Lines the core adds take the note's dominant line ending (R-3.1.4): CRLF in a note mostly in
//! CRLF, LF otherwise, in every operation that inserts lines.

use proptest::prelude::*;

use super::*;
use crate::ops::{NewTask, Target};

/// Whether every terminator in `text` is CRLF.
fn only_crlf(text: &str) -> bool {
    !text.replace("\r\n", "").contains(['\r', '\n'])
}

fn bytes(fs: &MemoryFs, path: &str) -> String {
    String::from_utf8(fs.read(&vp(path)).unwrap().unwrap()).unwrap()
}

fn create_in(path: &str, title: &str) -> Op {
    Op::CreateTask {
        task: NewTask {
            title: title.into(),
            tokens: vec![],
        },
        target: Target::Note {
            path: vp(path),
            heading: None,
        },
    }
}

const CRLF: &str = "# N\r\n\r\n- [ ] One @id(t-one1)\r\n- [ ] Weekly @every(monday) @due(2026-11-23) @id(t-week)\r\n";

#[test]
fn r_3_1_4_create_task_in_a_crlf_note_ends_in_crlf() {
    let (mut s, fs) = session(&[("n.md", CRLF)]);
    s.apply_ops(&[create_in("n.md", "Two")], &APP).unwrap();
    let text = bytes(&fs, "n.md");
    assert!(text.starts_with(CRLF), "{text:?}");
    assert!(text[CRLF.len()..].starts_with("- [ ] Two @id("), "{text:?}");
    assert!(only_crlf(&text), "{text:?}");
}

#[test]
fn r_3_1_4_create_task_in_an_lf_note_ends_in_lf() {
    let lf = CRLF.replace("\r\n", "\n");
    let (mut s, fs) = session(&[("n.md", &lf)]);
    s.apply_ops(&[create_in("n.md", "Two")], &APP).unwrap();
    let text = bytes(&fs, "n.md");
    assert!(text.starts_with(&lf) && !text.contains('\r'), "{text:?}");
}

#[test]
fn r_3_1_4_a_single_line_note_takes_its_one_lines_ending() {
    // Its one line ends in CRLF: CRLF.
    let (mut s, fs) = session(&[("a.md", "# A\r\n")]);
    s.apply_ops(&[create_in("a.md", "x")], &APP).unwrap();
    let text = bytes(&fs, "a.md");
    assert!(
        text.starts_with("# A\r\n- [ ] x @id(") && only_crlf(&text),
        "{text:?}"
    );
    // No terminator: LF, for the break after it too.
    let (mut s, fs) = session(&[("b.md", "# B")]);
    s.apply_ops(&[create_in("b.md", "x")], &APP).unwrap();
    let text = bytes(&fs, "b.md");
    assert!(
        text.starts_with("# B\n- [ ] x @id(") && !text.contains('\r'),
        "{text:?}"
    );
}

#[test]
fn r_3_1_4_a_last_line_without_a_terminator_gets_the_notes_ending() {
    let (mut s, fs) = session(&[("n.md", "# N\r\n\r\nlast")]);
    s.apply_ops(
        &[Op::AppendToNote {
            path: vp("n.md"),
            text: "more\nand more".into(),
            heading: None,
        }],
        &APP,
    )
    .unwrap();
    assert_eq!(
        bytes(&fs, "n.md"),
        "# N\r\n\r\nlast\r\nmore\r\nand more\r\n"
    );
}

#[test]
fn r_3_1_4_append_to_note_under_a_new_heading_ends_in_crlf() {
    let (mut s, fs) = session(&[("n.md", "# N\r\n\r\nbody\r\n")]);
    s.apply_ops(
        &[Op::AppendToNote {
            path: vp("n.md"),
            text: "one\r\ntwo\rthree".into(),
            heading: Some("Log".into()),
        }],
        &APP,
    )
    .unwrap();
    assert_eq!(
        bytes(&fs, "n.md"),
        "# N\r\n\r\nbody\r\n\r\n## Log\r\none\r\ntwo\r\nthree\r\n"
    );
}

#[test]
fn r_3_1_4_a_moved_task_takes_the_ending_of_the_note_it_moves_to() {
    let (mut s, fs) = session(&[
        ("crlf.md", "# C\r\n\r\n- [ ] Stay\r\n"),
        ("lf.md", "# L\n\n- [ ] Go\n  - [ ] Child\n"),
    ]);
    s.apply_ops(
        &[Op::Move {
            task: at("lf.md", 3),
            before: None,
            note: vp("crlf.md"),
        }],
        &APP,
    )
    .unwrap();
    let crlf = bytes(&fs, "crlf.md");
    assert!(
        crlf.contains("- [ ] Go") && crlf.contains("  - [ ] Child"),
        "{crlf:?}"
    );
    assert!(only_crlf(&crlf), "{crlf:?}");
    assert_eq!(bytes(&fs, "lf.md"), "# L\n\n");
    // And back: an LF note gets LF lines.
    s.apply_ops(
        &[Op::Move {
            task: at("crlf.md", 4),
            before: None,
            note: vp("lf.md"),
        }],
        &APP,
    )
    .unwrap();
    let lf = bytes(&fs, "lf.md");
    assert!(lf.contains("- [ ] Go") && !lf.contains('\r'), "{lf:?}");
}

#[test]
fn r_3_1_4_the_next_instance_of_a_recurring_task_ends_in_crlf() {
    let (mut s, fs) = session(&[("n.md", CRLF)]);
    s.apply_ops(
        &[Op::Complete {
            task: at("n.md", 4),
            outcome: None,
            option: None,
        }],
        &APP,
    )
    .unwrap();
    let text = bytes(&fs, "n.md");
    assert_eq!(text.matches("Weekly").count(), 2, "{text:?}");
    assert!(only_crlf(&text), "{text:?}");
}

#[test]
fn r_3_1_4_promote_and_description_keep_a_crlf_note_in_crlf() {
    let (mut s, fs) = session(&[("n.md", CRLF)]);
    s.apply_ops(
        &[Op::SetDescription {
            task: at("n.md", 3),
            lines: vec!["first".into(), "second".into()],
        }],
        &APP,
    )
    .unwrap();
    let text = bytes(&fs, "n.md");
    assert!(text.contains("  first\r\n  second\r\n"), "{text:?}");
    assert!(only_crlf(&text), "{text:?}");
    s.apply_ops(
        &[Op::PromoteToNote {
            task: at("n.md", 3),
        }],
        &APP,
    )
    .unwrap();
    let text = bytes(&fs, "n.md");
    assert!(!text.contains("- [ ] One"), "{text:?}");
    assert!(only_crlf(&text), "{text:?}");
}

#[test]
fn r_3_1_4_lint_fix_adds_a_missing_instance_in_crlf() {
    // A done recurring task with no next instance: `lint --fix` adds it (R-3.1.47).
    let note =
        "# N\r\n\r\n- [x] Weekly @every(monday) @due(2026-11-23) @done(2026-11-23) @id(t-week)\r\n";
    let (mut s, fs) = session(&[("n.md", note)]);
    let now = s.now_zoned();
    s.run_op(&APP, None, &|set, g| {
        crate::lint::fix(set, None, now.date(), now.time_zone(), g)
    })
    .unwrap();
    let text = bytes(&fs, "n.md");
    assert!(text.contains("@prev(t-week)"), "{text:?}");
    assert!(only_crlf(&text), "{text:?}");
}

#[test]
fn r_3_1_4_a_new_frontmatter_field_ends_in_crlf() {
    // A key added to frontmatter, and frontmatter added to a note, are lines the core adds.
    use crate::format::{ParsedNote, apply_edits};
    use crate::ops::{FileChange, NoteSet, OpOutcome, adopt_line_endings};
    for (before, after) in [
        (
            "---\r\ntype: project\r\n---\r\n# Site\r\n",
            "---\r\ntype: project\r\nkey: site\r\n---\r\n# Site\r\n",
        ),
        ("# Site\r\n", "---\r\nkey: site\r\n---\r\n# Site\r\n"),
        (
            "---\ntype: project\n---\n# Site\n",
            "---\ntype: project\nkey: site\n---\n# Site\n",
        ),
    ] {
        let note = ParsedNote::parse(vp("projects/Site.md"), before);
        let edit = note.set_frontmatter_field("key", "site").unwrap();
        let notes = [note];
        let set = NoteSet::new(&notes, vp("Inbox.md"));
        let outcome = adopt_line_endings(
            &set,
            OpOutcome {
                changes: vec![FileChange::Edit {
                    path: vp("projects/Site.md"),
                    edits: vec![edit],
                }],
                ..OpOutcome::default()
            },
        );
        let [FileChange::Edit { edits, .. }] = outcome.changes.as_slice() else {
            panic!("{outcome:?}");
        };
        assert_eq!(apply_edits(before, edits).unwrap(), after);
    }
}

/// `text` without its `@id(…)` and `@prev(…)` tokens, which differ between two sessions.
fn without_ids(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = [rest.find(" @id("), rest.find(" @prev(")]
        .into_iter()
        .flatten()
        .min()
    {
        out.push_str(&rest[..at]);
        let close = rest[at..].find(')').map_or(rest.len(), |c| at + c + 1);
        rest = &rest[close..];
    }
    out.push_str(rest);
    out
}

/// An operation that adds lines to `n.md`.
fn op(choice: u8, n: usize) -> Op {
    match choice % 4 {
        0 => create_in("n.md", &format!("Task {n}")),
        1 => Op::AppendToNote {
            path: vp("n.md"),
            text: format!("line {n}\nline {n}b"),
            heading: n.is_multiple_of(2).then(|| format!("Head {n}")),
        },
        2 => Op::CreateTask {
            task: NewTask {
                title: format!("Sub {n}"),
                tokens: vec![],
            },
            target: Target::Inbox,
        },
        _ => Op::Complete {
            task: at("n.md", 4),
            outcome: None,
            option: None,
        },
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// A note in CRLF only stays in CRLF only after any sequence of operations, and the same
    /// operations on its LF copy give the same text in LF.
    #[test]
    fn a_crlf_note_gets_only_crlf(choices in prop::collection::vec(any::<u8>(), 1..6)) {
        let lf = CRLF.replace("\r\n", "\n");
        let (mut c, cfs) = session(&[("n.md", CRLF), ("Inbox.md", "# Inbox\r\n")]);
        let (mut l, lfs) = session(&[("n.md", &lf), ("Inbox.md", "# Inbox\n")]);
        for (n, choice) in choices.iter().enumerate() {
            let _ = c.apply_ops(&[op(*choice, n)], &APP);
            let _ = l.apply_ops(&[op(*choice, n)], &APP);
        }
        for path in ["n.md", "Inbox.md"] {
            let crlf = bytes(&cfs, path);
            let lf = bytes(&lfs, path);
            prop_assert!(only_crlf(&crlf), "{:?}", crlf);
            prop_assert!(!lf.contains('\r'), "{:?}", lf);
            prop_assert_eq!(without_ids(&crlf.replace("\r\n", "\n")), without_ids(&lf));
        }
    }
}

#[test]
fn r_3_1_4_a_heading_added_after_a_lone_cr_keeps_the_blank_line_before_it() {
    // Regression: in a note of lone CRs (classic Mac endings, R-3.4.2) the LF that starts the
    // blank line before a new heading followed the last line's CR, and the two read as one CRLF
    // break, so the blank line was lost. That LF is a CR, like the line before it, and a blank
    // line already there (`\r\r`) is not doubled.
    for (before, blank) in [("Notes\r", "Notes\r\r"), ("Notes\r\r", "Notes\r\r")] {
        let (mut s, fs) = session(&[("n.md", before)]);
        let op = Op::CreateTask {
            task: NewTask {
                title: "x".into(),
                tokens: vec![],
            },
            target: Target::Note {
                path: vp("n.md"),
                heading: Some("Tasks".into()),
            },
        };
        s.apply_ops(&[op], &APP).unwrap();
        let text = bytes(&fs, "n.md");
        let heading = format!("{blank}## Tasks\n- [ ] x @id(");
        assert!(text.starts_with(&heading), "{before:?}: {text:?}");
    }
}
