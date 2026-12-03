// SPDX-License-Identifier: AGPL-3.0-or-later
//! Operation tests. Each test names the `docs/SPEC.md` 3.1 rules it pins.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use jiff::civil::{Date, date};
use proptest::prelude::*;

use super::*;
use crate::format::{ParsedNote, apply_edits};
use crate::model::{DateValue, TaskStatus};
use jiff::tz::TimeZone;

/// Ids 1, 2, 3, … encode as `t-100000`, `t-200000`, `t-300000`, … .
struct Seq(u64);
impl IdGen for Seq {
    fn next_u64(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }
}

fn p(s: &str) -> VaultPath {
    VaultPath::new(s).unwrap()
}

fn parse_all(files: &[(&str, &str)]) -> Vec<ParsedNote> {
    files
        .iter()
        .map(|(path, text)| ParsedNote::parse(p(path), *text))
        .collect()
}

fn today() -> Date {
    date(2026, 11, 25)
}

/// The vault after applying `out`: path → text, for changed and created files only.
fn applied(notes: &[ParsedNote], out: &OpOutcome) -> BTreeMap<String, String> {
    out.changes
        .iter()
        .map(|c| match c {
            FileChange::Edit { path, edits } => {
                let n = notes.iter().find(|n| &n.path == path).unwrap();
                (path.to_string(), apply_edits(n.source(), edits).unwrap())
            }
            FileChange::Create { path, content } => (path.to_string(), content.clone()),
        })
        .collect()
}

fn one(notes: &[ParsedNote], out: &OpOutcome, path: &str) -> String {
    applied(notes, out)
        .remove(path)
        .unwrap_or_else(|| panic!("{path} not changed: {out:?}"))
}

fn tref(path: &str, index: usize) -> TaskRef {
    TaskRef {
        path: p(path),
        index,
    }
}

const PROJECT: &str = "---\ntype: project\nkey: web\n---\n# Web\n\n## Tasks\n- [ ] Pick a CMS @id(t-1a2b)\n  desc\n\n## Design\n- [ ] Moodboard\n";

#[test]
fn r_3_1_41_changes_are_per_file_in_path_order() {
    // R-3.1.41
    let notes = parse_all(&[("b.md", "- [ ] B\n"), ("a.md", "- [ ] A\n")]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = create_task(
        &set,
        &NewTask {
            title: "New".into(),
            tokens: vec![],
        },
        &Target::Inbox,
        &mut Seq(0),
    )
    .unwrap();
    assert_eq!(
        out.changes,
        vec![FileChange::Create {
            path: p("Inbox.md"),
            content: "- [ ] New @id(t-100000)\n".into()
        }]
    );
    assert_eq!(out.task_id.as_ref().unwrap().as_str(), "t-100000");
    assert_eq!(out.changes[0].path().as_str(), "Inbox.md");
    let json = serde_json::to_value(&out).unwrap();
    assert_eq!(json["changes"][0]["kind"], "create");
    assert_eq!(set.notes()[0].path.as_str(), "a.md");
    for e in [
        OpError::NoSuchNote(p("a.md")),
        OpError::NoSuchTask {
            path: p("a.md"),
            index: 1,
        },
        OpError::NoTaskWithId("t-1".into()),
        OpError::UnknownProject("x".into()),
        OpError::KeyTaken("x".into()),
        OpError::InvalidKey("x".into()),
        OpError::InvalidId("x".into()),
        OpError::InvalidTitle("x".into()),
        OpError::IntoOwnSubtree,
        OpError::OwnBlocker,
        OpError::DuplicateBlockerId("t-x".into()),
        OpError::Exists(p("a.md")),
    ] {
        assert_ne!(e.to_string(), "");
    }
}

#[test]
fn r_3_1_42_ensure_id_adds_lazily_and_never_overwrites() {
    // R-3.1.42
    let notes = parse_all(&[(
        "a.md",
        "- [ ] A @p(high)\n- [ ] B @id(t-8f2k)\n- [ ] C @id(oops)\n",
    )]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = ensure_id(&set, &tref("a.md", 0), &mut Seq(0)).unwrap();
    assert_eq!(
        one(&notes, &out, "a.md"),
        "- [ ] A @p(high) @id(t-100000)\n- [ ] B @id(t-8f2k)\n- [ ] C @id(oops)\n"
    );
    let out = ensure_id(&set, &tref("a.md", 1), &mut Seq(0)).unwrap();
    assert_eq!(out.changes, []);
    assert_eq!(out.task_id.unwrap().as_str(), "t-8f2k");
    assert_eq!(
        ensure_id(&set, &tref("a.md", 2), &mut Seq(0)),
        Err(OpError::InvalidId("oops".into()))
    );
    // Other operations go ahead and warn.
    let out = update_task(
        &set,
        &tref("a.md", 2),
        &[FieldChange::Set {
            key: "p".into(),
            value: Some("medium".into()),
        }],
        &mut Seq(0),
    )
    .unwrap();
    assert_eq!(
        one(&notes, &out, "a.md"),
        "- [ ] A @p(high)\n- [ ] B @id(t-8f2k)\n- [ ] C @p(medium) @id(oops)\n"
    );
    assert_eq!(
        out.warnings,
        vec![OpWarning::InvalidId {
            task: tref("a.md", 2),
            value: "oops".into()
        }]
    );
    assert_eq!(out.task_id, None);
    // New ids avoid every id, @prev and [[@...]] in the vault.
    let notes = parse_all(&[(
        "a.md",
        "- [ ] A\n- [ ] B @prev(t-100000)\n[[@t-200000]]\n---\n",
    )]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    assert!(set.id_taken("t-100000") && set.id_taken("t-200000"));
    let out = ensure_id(&set, &tref("a.md", 0), &mut Seq(0)).unwrap();
    assert_eq!(out.task_id.unwrap().as_str(), "t-300000");
    assert!(matches!(
        ensure_id(&set, &tref("a.md", 9), &mut Seq(0)),
        Err(OpError::NoSuchTask { .. })
    ));
    assert!(matches!(
        ensure_id(&set, &tref("x.md", 0), &mut Seq(0)),
        Err(OpError::NoSuchNote(_))
    ));
}

#[test]
fn r_3_1_43_create_in_inbox_and_notes() {
    // R-3.1.43
    let notes = parse_all(&[
        ("Inbox.md", "# Inbox\n- [ ] Old"),
        ("daily/d.md", "# D\n\n## Log\ntext\n\n## Other\n"),
    ]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let task = NewTask {
        title: "Call [[Sam]] #home".into(),
        tokens: vec![
            ("due".into(), Some("2026-11-28".into())),
            ("p".into(), Some("high".into())),
        ],
    };
    let out = create_task(&set, &task, &Target::Inbox, &mut Seq(0)).unwrap();
    assert_eq!(
        one(&notes, &out, "Inbox.md"),
        "# Inbox\n- [ ] Old\n- [ ] Call [[Sam]] #home @due(2026-11-28) @p(high) @id(t-100000)\n"
    );
    let to_log = Target::Note {
        path: p("daily/d.md"),
        heading: Some("Log".into()),
    };
    let out = create_task(
        &set,
        &NewTask {
            title: "X".into(),
            tokens: vec![],
        },
        &to_log,
        &mut Seq(0),
    )
    .unwrap();
    assert_eq!(
        one(&notes, &out, "daily/d.md"),
        "# D\n\n## Log\ntext\n- [ ] X @id(t-100000)\n\n## Other\n"
    );
    let to_new = Target::Note {
        path: p("daily/d.md"),
        heading: Some("New".into()),
    };
    let out = create_task(
        &set,
        &NewTask {
            title: "Y".into(),
            tokens: vec![],
        },
        &to_new,
        &mut Seq(0),
    )
    .unwrap();
    assert_eq!(
        one(&notes, &out, "daily/d.md"),
        "# D\n\n## Log\ntext\n\n## Other\n\n## New\n- [ ] Y @id(t-100000)\n"
    );
    let missing = Target::Note {
        path: p("new.md"),
        heading: Some("H".into()),
    };
    let out = create_task(
        &set,
        &NewTask {
            title: "Z".into(),
            tokens: vec![],
        },
        &missing,
        &mut Seq(0),
    )
    .unwrap();
    assert_eq!(one(&notes, &out, "new.md"), "## H\n- [ ] Z @id(t-100000)\n");
    let end = Target::Note {
        path: p("daily/d.md"),
        heading: None,
    };
    let out = create_task(&set, &NewTask::default(), &end, &mut Seq(0)).unwrap();
    assert!(one(&notes, &out, "daily/d.md").ends_with("## Other\n- [ ] @id(t-100000)\n"));
    for bad in ["a\nb", "x @due(2026-01-01)"] {
        let r = create_task(
            &set,
            &NewTask {
                title: bad.into(),
                tokens: vec![],
            },
            &Target::Inbox,
            &mut Seq(0),
        );
        assert!(matches!(r, Err(OpError::InvalidTitle(_))), "{bad}");
    }
    let bad_token = NewTask {
        title: "x".into(),
        tokens: vec![("p".into(), Some("(".into()))],
    };
    assert!(matches!(
        create_task(&set, &bad_token, &Target::Inbox, &mut Seq(0)),
        Err(OpError::Format(_))
    ));
}

#[test]
fn r_3_1_43_a_key_given_twice_gets_a_token_for_each_value() {
    // R-3.1.43: before the fix the second `@remind` replaced the first, so a capture with two
    // reminders saved one.
    let notes = parse_all(&[("Inbox.md", "")]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let task = NewTask {
        title: "Call".into(),
        tokens: vec![
            ("remind".into(), Some("2026-11-25T15:00".into())),
            ("due".into(), Some("2026-11-28".into())),
            ("remind".into(), Some("2026-11-27T09:00".into())),
            ("assign".into(), Some("sam".into())),
            ("assign".into(), Some("alex".into())),
        ],
    };
    let out = create_task(&set, &task, &Target::Inbox, &mut Seq(0)).unwrap();
    assert_eq!(
        one(&notes, &out, "Inbox.md"),
        "- [ ] Call @due(2026-11-28) @remind(2026-11-25T15:00) @remind(2026-11-27T09:00) @assign(sam) @assign(alex) @id(t-100000)\n"
    );
}

#[test]
fn r_3_1_43_create_in_projects_and_under_tasks() {
    // R-3.1.43
    let notes = parse_all(&[
        ("web/index.md", PROJECT),
        (
            "ops/index.md",
            "---\ntype: project\nkey: ops\ntasks_heading: Todo\n---\n# Ops\nintro",
        ),
        (
            "a.md",
            "- [ ] Parent\n  - [ ] Child\n    child desc\n- [ ] Next\n",
        ),
        ("b.md", "- [ ] P\n\t- [ ] Tabbed"),
    ]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let t = NewTask {
        title: "Host".into(),
        tokens: vec![],
    };
    let out = create_task(
        &set,
        &t,
        &Target::Project {
            key: "web".into(),
            section: None,
        },
        &mut Seq(0),
    )
    .unwrap();
    // With no `tasks_heading`, a project's task goes at the end of its note, not under an added
    // `## Tasks` (R-3.1.43, docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md).
    assert!(
        one(&notes, &out, "web/index.md")
            .ends_with("## Design\n- [ ] Moodboard\n- [ ] Host @id(t-100000)\n")
    );
    let out = create_task(
        &set,
        &t,
        &Target::Project {
            key: "web".into(),
            section: Some("Design".into()),
        },
        &mut Seq(0),
    )
    .unwrap();
    assert!(
        one(&notes, &out, "web/index.md")
            .ends_with("## Design\n- [ ] Moodboard\n- [ ] Host @id(t-100000)\n")
    );
    let out = create_task(
        &set,
        &t,
        &Target::Project {
            key: "ops".into(),
            section: None,
        },
        &mut Seq(0),
    )
    .unwrap();
    assert_eq!(
        one(&notes, &out, "ops/index.md"),
        "---\ntype: project\nkey: ops\ntasks_heading: Todo\n---\n# Ops\nintro\n\n## Todo\n- [ ] Host @id(t-100000)\n"
    );
    let out = create_task(
        &set,
        &t,
        &Target::Under {
            parent: tref("a.md", 0),
        },
        &mut Seq(0),
    )
    .unwrap();
    assert_eq!(
        one(&notes, &out, "a.md"),
        "- [ ] Parent\n  - [ ] Child\n    child desc\n  - [ ] Host @id(t-100000)\n- [ ] Next\n"
    );
    let out = create_task(
        &set,
        &t,
        &Target::Under {
            parent: tref("b.md", 1),
        },
        &mut Seq(0),
    )
    .unwrap();
    assert_eq!(
        one(&notes, &out, "b.md"),
        "- [ ] P\n\t- [ ] Tabbed\n\t  - [ ] Host @id(t-100000)\n"
    );
    let r = create_task(
        &set,
        &t,
        &Target::Project {
            key: "nope".into(),
            section: None,
        },
        &mut Seq(0),
    );
    assert_eq!(r, Err(OpError::UnknownProject("nope".into())));
}

#[test]
fn r_3_1_44_move_with_subtree() {
    // R-3.1.44
    let notes = parse_all(&[
        (
            "a.md",
            "# A\n- [ ] Move me\n  description\n  - [ ] sub\n- [ ] Stay @id(t-5555)\n",
        ),
        ("b.md", "# B\r\n- [ ] Target @id(t-7777)\r\n"),
    ]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = move_task(
        &set,
        &tref("a.md", 0),
        &Target::Under {
            parent: tref("b.md", 0),
        },
        &mut Seq(0),
    )
    .unwrap();
    let after = applied(&notes, &out);
    assert_eq!(after["a.md"], "# A\n- [ ] Stay @id(t-5555)\n");
    assert_eq!(
        after["b.md"],
        "# B\r\n- [ ] Target @id(t-7777)\r\n  - [ ] Move me @id(t-100000)\n    description\n    - [ ] sub\n"
    );
    // Within one note, to its end.
    let out = move_task(
        &set,
        &tref("a.md", 0),
        &Target::Note {
            path: p("a.md"),
            heading: None,
        },
        &mut Seq(0),
    )
    .unwrap();
    assert_eq!(
        one(&notes, &out, "a.md"),
        "# A\n- [ ] Stay @id(t-5555)\n- [ ] Move me @id(t-100000)\n  description\n  - [ ] sub\n"
    );
    // A subtask out to the top level.
    let out = move_task(
        &set,
        &tref("a.md", 1),
        &Target::Note {
            path: p("b.md"),
            heading: None,
        },
        &mut Seq(0),
    )
    .unwrap();
    assert_eq!(
        applied(&notes, &out)["b.md"],
        "# B\r\n- [ ] Target @id(t-7777)\r\n- [ ] sub @id(t-100000)\n"
    );
    // Regression (R-3.6.67: a dragged parent moves its subtree): before one of its own subtasks
    // is refused too, and writes nothing.
    assert_eq!(
        move_task(
            &set,
            &tref("a.md", 0),
            &Target::Before {
                task: tref("a.md", 1)
            },
            &mut Seq(0)
        ),
        Err(OpError::IntoOwnSubtree)
    );
    // Regression: under itself or one of its own subtasks is refused.
    for into in [0, 1] {
        assert_eq!(
            move_task(
                &set,
                &tref("a.md", 0),
                &Target::Under {
                    parent: tref("a.md", into)
                },
                &mut Seq(0)
            ),
            Err(OpError::IntoOwnSubtree)
        );
    }
}

#[test]
fn r_3_1_45_update_fields_touch_one_line() {
    // R-3.1.45
    let notes = parse_all(&[(
        "a.md",
        "x\n- [ ] Draft @due(2026-11-28) copy @zz(keep) @id(t-8f2k)\ny\n",
    )]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let changes = [
        FieldChange::Set {
            key: "p".into(),
            value: Some("high".into()),
        },
        FieldChange::Add {
            key: "remind".into(),
            value: Some("2026-11-28T09:00".into()),
        },
        FieldChange::Remove { key: "due".into() },
        FieldChange::Title {
            title: "Final copy #writing".into(),
        },
    ];
    let out = update_task(&set, &tref("a.md", 0), &changes, &mut Seq(0)).unwrap();
    assert_eq!(
        one(&notes, &out, "a.md"),
        "x\n- [ ] Final copy #writing @remind(2026-11-28T09:00) @p(high) @zz(keep) @id(t-8f2k)\ny\n"
    );
    for bad in ["a\nb", "@due(2026-01-01)"] {
        let r = update_task(
            &set,
            &tref("a.md", 0),
            &[FieldChange::Title { title: bad.into() }],
            &mut Seq(0),
        );
        assert!(matches!(r, Err(OpError::InvalidTitle(_))), "{bad}");
    }
    let out = update_task(
        &set,
        &tref("a.md", 0),
        &[FieldChange::Title {
            title: String::new(),
        }],
        &mut Seq(0),
    )
    .unwrap();
    assert_eq!(
        one(&notes, &out, "a.md"),
        "x\n- [ ] @due(2026-11-28) @zz(keep) @id(t-8f2k)\ny\n"
    );
    let none = update_task(&set, &tref("a.md", 0), &[], &mut Seq(0)).unwrap();
    assert_eq!(none.changes, []);
}

#[test]
fn r_3_1_46_status_changes() {
    // R-3.1.46
    let notes = parse_all(&[(
        "a.md",
        "- [ ] A @id(t-aaaa)\n- [x] B @done(2026-11-01) @id(t-bbbb)\n- [-] C @cancelled(2026-11-02) @id(t-cccc)\n",
    )]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = complete_today(&set, &tref("a.md", 0));
    assert!(one(&notes, &out, "a.md").starts_with("- [x] A @done(2026-11-25) @id(t-aaaa)\n"));
    let out = cancel_today(&set, &tref("a.md", 1));
    assert!(one(&notes, &out, "a.md").contains("- [-] B @cancelled(2026-11-25) @id(t-bbbb)\n"));
    let out = reopen(&set, &tref("a.md", 2), &mut Seq(0)).unwrap();
    assert!(one(&notes, &out, "a.md").ends_with("- [ ] C @id(t-cccc)\n"));
    let out = complete_today(&set, &tref("a.md", 2));
    assert!(one(&notes, &out, "a.md").ends_with("- [x] C @done(2026-11-25) @id(t-cccc)\n"));
    let same = complete_today(&set, &tref("a.md", 1));
    assert_eq!(same.changes, []);
    assert_eq!(same.task_id.unwrap().as_str(), "t-bbbb");
}

#[test]
fn r_3_1_46_completing_and_cancelling_clear_the_status_and_reopening_writes_none() {
    // R-3.1.46, R-3.1.65: ticking stays one click and clears `@status`
    // (docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md).
    let notes = parse_all(&[(
        "a.md",
        "- [ ] A @status(Blocked) @id(t-aaaa)\n- [ ] B @status(Waiting) @p(low) @id(t-bbbb)\n- [x] C @status(Blocked) @done(2026-11-01) @id(t-cccc)\n",
    )]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let closed = [
        (
            cancel_today(&set, &tref("a.md", 1)),
            "\n- [-] B @p(low) @cancelled(2026-11-25) @id(t-bbbb)\n",
        ),
        (
            complete_today(&set, &tref("a.md", 0)),
            "- [x] A @done(2026-11-25) @id(t-aaaa)\n",
        ),
    ];
    for (out, line) in &closed {
        assert!(one(&notes, out, "a.md").contains(line), "{line}");
    }
    // A `@status` left on a closed task (typed by hand) stays when it is reopened: reopening
    // writes none and removes none (R-3.1.46).
    let out = reopen(&set, &tref("a.md", 2), &mut Seq(0)).unwrap();
    assert!(one(&notes, &out, "a.md").ends_with("- [ ] C @status(Blocked) @id(t-cccc)\n"));
}

#[test]
fn r_3_1_47_a_next_instance_has_no_status() {
    // R-3.1.47: `@status` is dropped from the next instance, like `@done`.
    let notes = parse_all(&[(
        "a.md",
        "- [ ] Water @status(In progress) @due(2026-11-25) @every(day) @id(t-aaaa)\n",
    )]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = complete_today(&set, &tref("a.md", 0));
    let text = one(&notes, &out, "a.md");
    let mut lines = text.lines();
    assert!(
        lines
            .next()
            .unwrap()
            .starts_with("- [ ] Water @due(2026-11-26) @every(day) @prev(t-aaaa) @id(")
    );
    assert_eq!(
        lines.next(),
        Some("- [x] Water @due(2026-11-25) @every(day) @done(2026-11-25) @id(t-aaaa)")
    );
}

#[test]
fn r_3_1_66_set_task_status_sets_or_removes_it_and_reopens_a_closed_task() {
    // R-3.1.66: the status menu's status, or none; only the task line changes.
    let notes = parse_all(&[(
        "a.md",
        "x\n- [ ] A @due(2026-12-01) @id(t-aaaa)\n- [x] B @done(2026-11-01) @id(t-bbbb)\n- [-] C @status(Blocked) @cancelled(2026-11-02) @id(t-cccc)\n- [ ] D @status(Waiting) @id(t-dddd)\ny\n",
    )]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let status = |i: usize, name: Option<&str>| {
        let out = set_task_status(&set, &tref("a.md", i), name, &mut Seq(0)).unwrap();
        one(&notes, &out, "a.md")
    };
    // The canonical place: first among known tokens (R-3.1.16).
    assert!(
        status(0, Some("In progress"))
            .contains("\n- [ ] A @status(In progress) @due(2026-12-01) @id(t-aaaa)\n- [x] B")
    );
    assert!(status(1, Some("Blocked")).contains("\n- [ ] B @status(Blocked) @id(t-bbbb)\n"));
    assert!(status(2, None).contains("\n- [ ] C @id(t-cccc)\n"));
    assert!(status(3, Some("Blocked")).contains("\n- [ ] D @status(Blocked) @id(t-dddd)\ny\n"));
    assert!(status(3, None).contains("\n- [ ] D @id(t-dddd)\ny\n"));
    // Already as asked: nothing changes.
    for (i, name) in [(0, None), (3, Some("Waiting"))] {
        let out = set_task_status(&set, &tref("a.md", i), name, &mut Seq(0)).unwrap();
        assert_eq!(out.changes, [], "{i}");
    }
    // Every edit stays on the task's line.
    let out = set_task_status(&set, &tref("a.md", 2), Some("Waiting"), &mut Seq(0)).unwrap();
    let text = one(&notes, &out, "a.md");
    assert!(text.starts_with("x\n- [ ] A") && text.ends_with("@id(t-dddd)\ny\n"));
    assert!(text.contains("\n- [ ] C @status(Waiting) @id(t-cccc)\n"));
}

#[test]
fn r_3_1_66_update_task_setting_a_status_reopens_a_closed_task() {
    // R-3.1.66: `update_task` with `status` (MCP, the CLI's `edit`) reopens a done task;
    // removing it, or setting another field, does not.
    let notes = parse_all(&[(
        "a.md",
        "- [x] A @done(2026-11-01) @id(t-aaaa)\n- [x] B @status(Blocked) @done(2026-11-01) @id(t-bbbb)\n",
    )]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let set_status = [FieldChange::Set {
        key: "status".into(),
        value: Some("Waiting".into()),
    }];
    let out = update_task(&set, &tref("a.md", 0), &set_status, &mut Seq(0)).unwrap();
    assert!(one(&notes, &out, "a.md").starts_with("- [ ] A @status(Waiting) @id(t-aaaa)\n"));
    let remove = [FieldChange::Remove {
        key: "status".into(),
    }];
    let out = update_task(&set, &tref("a.md", 1), &remove, &mut Seq(0)).unwrap();
    assert!(one(&notes, &out, "a.md").ends_with("- [x] B @done(2026-11-01) @id(t-bbbb)\n"));
    let p = [FieldChange::Set {
        key: "p".into(),
        value: Some("high".into()),
    }];
    let out = update_task(&set, &tref("a.md", 0), &p, &mut Seq(0)).unwrap();
    assert!(
        one(&notes, &out, "a.md").starts_with("- [x] A @p(high) @done(2026-11-01) @id(t-aaaa)\n")
    );
}

/// Cancels task `r` of `set` on [`today`], as a date.
fn cancel_today(set: &NoteSet<'_>, r: &TaskRef) -> OpOutcome {
    cancel(set, r, &DateValue::Date(today()), &mut Seq(0)).unwrap()
}

/// Completes task `r` of `set` on [`today`], as a date (as MCP's `complete_task` with a `date`).
fn complete_today(set: &NoteSet<'_>, r: &TaskRef) -> OpOutcome {
    complete(
        set,
        r,
        &DateValue::Date(today()),
        &TimeZone::UTC,
        None,
        &mut Seq(0),
    )
    .unwrap()
}

/// Completes task `index` of `a.md` (holding `text`) on `on`: the file's new text and the outcome.
fn complete_in_a(text: &str, index: usize, on: Date) -> (String, OpOutcome) {
    complete_in_a_with(text, index, on, None)
}

/// [`complete_in_a`] with an Outcome.
fn complete_in_a_with(
    text: &str,
    index: usize,
    on: Date,
    outcome: Option<&str>,
) -> (String, OpOutcome) {
    let notes = parse_all(&[("a.md", text)]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = complete(
        &set,
        &tref("a.md", index),
        &DateValue::Date(on),
        &TimeZone::UTC,
        outcome,
        &mut Seq(0),
    )
    .unwrap();
    (one(&notes, &out, "a.md"), out)
}

#[test]
fn r_3_1_47_completing_a_recurring_task_inserts_the_next_instance_above() {
    // R-3.1.47
    let text = "## Weekly\n  - [ ] Weekly sync @every(monday) @start(2026-11-20) @remind(2026-11-23T09:00) @due(2026-11-23) @energy(low) @id(t-3m9a)\n";
    let (written, out) = complete_in_a(text, 0, today());
    assert_eq!(
        written,
        "## Weekly\n  - [ ] Weekly sync @start(2026-11-27) @due(2026-11-30) @remind(2026-11-30T09:00) @every(monday) @prev(t-3m9a) @id(t-100000) @energy(low)\n  - [x] Weekly sync @every(monday) @start(2026-11-20) @remind(2026-11-23T09:00) @due(2026-11-23) @done(2026-11-25) @energy(low) @id(t-3m9a)\n"
    );
    assert_eq!(out.created_id.unwrap().as_str(), "t-100000");
    // 01's example: no due date, completed on Tuesday 24 November.
    let (written, _) = complete_in_a("- [ ] Weekly sync @every(monday)\n", 0, date(2026, 11, 24));
    assert_eq!(
        written,
        "- [ ] Weekly sync @due(2026-11-30) @every(monday) @prev(t-100000) @id(t-200000)\n- [x] Weekly sync @every(monday) @done(2026-11-24) @id(t-100000)\n"
    );
    // An invalid rule completes without a next instance, with a warning.
    let notes = parse_all(&[(
        "a.md",
        "- [ ] X @every(fortnightly) @id(t-aaaa)\n- [ ] Y @every(day) @id(bad)\n",
    )]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = complete_today(&set, &tref("a.md", 0));
    assert_eq!(
        one(&notes, &out, "a.md"),
        "- [x] X @every(fortnightly) @done(2026-11-25) @id(t-aaaa)\n- [ ] Y @every(day) @id(bad)\n"
    );
    assert!(matches!(
        out.warnings[0],
        OpWarning::InvalidRecurrence { .. }
    ));
    // A task with an invalid id cannot be pointed at: no instance, a warning.
    let out = complete_today(&set, &tref("a.md", 1));
    assert!(out.created_id.is_none());
    assert!(matches!(out.warnings[0], OpWarning::InvalidId { .. }));
    assert_eq!(
        next_instance_line(
            "not a task",
            &TaskId::parse("t-aaaa").unwrap(),
            &TaskId::parse("t-bbbb").unwrap(),
            today(),
            &TimeZone::UTC
        ),
        None
    );
}

/// Completes task `index` of `a.md` (holding `text`) on [`today`] with the Outcome `outcome`:
/// one change to the note.
fn complete_with_outcome(text: &str, index: usize, outcome: &str) -> (String, OpOutcome) {
    let (written, out) = complete_in_a_with(text, index, today(), Some(outcome));
    assert_eq!(out.changes.len(), 1, "one change to the note");
    (written, out)
}

#[test]
fn r_3_1_71_completing_with_an_outcome_on_a_done_task_writes_only_the_outcome() {
    // R-3.1.71, R-3.3.80: a task already done gets only the Outcome; its `@done` stays.
    let text = "- [x] Which store? @done(2026-11-20) @id(t-aaaa)\n- [ ] B\n";
    let (written, out) = complete_with_outcome(text, 0, "Postgres");
    assert_eq!(
        written,
        "- [x] Which store? @done(2026-11-20) @id(t-aaaa)\n  Outcome: Postgres\n- [ ] B\n"
    );
    assert_eq!(out.task_id.unwrap().as_str(), "t-aaaa");
    assert!(out.created_id.is_none());
    // A recurring task already done: no next instance either.
    let text = "- [x] Water @every(day) @done(2026-11-20) @id(t-aaaa)\n";
    let (written, out) = complete_with_outcome(text, 0, "done");
    assert_eq!(
        written,
        "- [x] Water @every(day) @done(2026-11-20) @id(t-aaaa)\n  Outcome: done\n"
    );
    assert!(out.created_id.is_none());
}

#[test]
fn r_3_1_71_completing_a_recurring_task_with_an_outcome() {
    // R-3.1.47, R-3.1.71: the next instance goes above, the Outcome under the completed one.
    let text = "- [ ] Water @every(day) @id(t-aaaa)\n- [ ] B\n";
    let (written, out) = complete_with_outcome(text, 0, "watered");
    assert_eq!(
        written,
        "- [ ] Water @due(2026-11-26) @every(day) @prev(t-aaaa) @id(t-100000)\n- [x] Water @every(day) @done(2026-11-25) @id(t-aaaa)\n  Outcome: watered\n- [ ] B\n"
    );
    assert_eq!(out.created_id.unwrap().as_str(), "t-100000");
}

#[test]
fn r_3_1_71_completing_the_last_line_with_an_outcome() {
    // R-3.1.71: a task on the note's last line, with no line ending: the Outcome goes after
    // the whole completed line, never inside it.
    let (written, out) = complete_with_outcome("- [ ] Q", 0, "x");
    assert_eq!(
        written,
        "- [x] Q @done(2026-11-25) @id(t-100000)\n  Outcome: x\n"
    );
    assert_eq!(out.task_id.unwrap().as_str(), "t-100000");
}

#[test]
fn r_3_1_71_completing_with_an_outcome_above_a_line_outside_the_item() {
    // R-3.1.71 (assumed 2026-11-29, not confirmed; open review question "A line outside the
    // item right below the description makes the whole completion fail, instead of the Outcome
    // being separated by a trailing blank line"): after a table, a rule or a closing fence
    // with a paragraph right below, outside the item, the task is completed and the Outcome
    // written, with a blank line after it so the paragraph stays out of the item.
    for (text, written) in [
        (
            "- [ ] Q @id(t-aaaa)\n  | a |\n  | - |\nParagraph\n",
            "- [x] Q @done(2026-11-25) @id(t-aaaa)\n  | a |\n  | - |\n\n  Outcome: A\n\nParagraph\n",
        ),
        (
            "- [ ] Q @id(t-aaaa)\n  ---\nParagraph\n",
            "- [x] Q @done(2026-11-25) @id(t-aaaa)\n  ---\n  Outcome: A\n\nParagraph\n",
        ),
        (
            "- [ ] Q @id(t-aaaa)\n  ```\n  code\n  ```\nParagraph\n",
            "- [x] Q @done(2026-11-25) @id(t-aaaa)\n  ```\n  code\n  ```\n  Outcome: A\n\nParagraph\n",
        ),
    ] {
        let (out, _) = complete_with_outcome(text, 0, "A");
        assert_eq!(out, written, "{text}");
    }
}

#[test]
fn r_3_1_48_triage() {
    // R-3.1.48
    let notes = parse_all(&[
        ("web/index.md", PROJECT),
        (
            "Inbox.md",
            "- [ ] Captured @project(old) @id(t-0001)\n  note\n  - [ ] sub\n- [ ] Other\n",
        ),
        ("daily/d.md", "- [ ] Loose @id(t-0002)\n"),
    ]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = triage(
        &set,
        &tref("Inbox.md", 0),
        "web",
        TriageMode::Auto,
        &mut Seq(0),
    )
    .unwrap();
    let after = applied(&notes, &out);
    assert_eq!(after["Inbox.md"], "- [ ] Other\n");
    // At the end of the project's note (R-3.1.43, docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md).
    assert!(
        after["web/index.md"]
            .ends_with("- [ ] Moodboard\n- [ ] Captured @id(t-0001)\n  note\n  - [ ] sub\n")
    );
    let out = triage(
        &set,
        &tref("daily/d.md", 0),
        "web",
        TriageMode::Auto,
        &mut Seq(0),
    )
    .unwrap();
    assert_eq!(
        one(&notes, &out, "daily/d.md"),
        "- [ ] Loose @project(web) @id(t-0002)\n"
    );
    // A subtask in the inbox gets a token rather than leaving its parent.
    let out = triage(
        &set,
        &tref("Inbox.md", 1),
        "web",
        TriageMode::Auto,
        &mut Seq(0),
    )
    .unwrap();
    assert!(one(&notes, &out, "Inbox.md").contains("  - [ ] sub @project(web) @id(t-100000)\n"));
    let out = triage(
        &set,
        &tref("daily/d.md", 0),
        "web",
        TriageMode::Move,
        &mut Seq(0),
    )
    .unwrap();
    assert_eq!(applied(&notes, &out)["daily/d.md"], "");
    assert_eq!(
        triage(
            &set,
            &tref("daily/d.md", 0),
            "x",
            TriageMode::Auto,
            &mut Seq(0)
        ),
        Err(OpError::UnknownProject("x".into()))
    );
}

#[test]
fn r_3_1_49_link_resolution() {
    // R-3.1.49
    let notes = parse_all(&[
        ("notes/Plan.md", "# The Plan\n## Goals\n"),
        ("other/Plan.md", "# Other plan\n"),
        (
            "x.md",
            "[[notes/plan]] [[Plan]] [[the plan]] [[nope]] [p](notes/Plan.md) [q](Plan) [[#Local]] [[@t-1234]] [e](https://x)\n",
        ),
    ]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let x = set.get(&p("x.md")).unwrap();
    let got: Vec<Option<&str>> = x
        .links
        .iter()
        .map(|l| set.resolve_link(&x.path, l).map(|n| n.path.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            Some("notes/Plan.md"),
            Some("notes/Plan.md"),
            Some("notes/Plan.md"),
            None,
            Some("notes/Plan.md"),
            None,
            Some("x.md"),
            None,
            None
        ]
    );
    assert_eq!(set.resolve_wiki("  "), None);
    assert_eq!(set.find_task(&TaskId::parse("t-1234").unwrap()), None);
}

#[test]
fn r_3_1_49_note_rename_rewrites_links() {
    // R-3.1.49
    let notes = parse_all(&[
        (
            "notes/Plan.md",
            "# The Plan\n[self](Plan.md#goals) [up](../x.md) [web](https://e.org)\n",
        ),
        (
            "x.md",
            "[[notes/Plan]] [[Plan.md#Goals]] ![[Plan]] [[The Plan]] [m](notes/Plan.md#goals) [r][ref] [t](notes/Plan.md \"title\") [[Other]]\n\n[ref]: notes/Plan.md\n",
        ),
        ("Other.md", "x\n"),
    ]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = rename_note_links(&set, &p("notes/Plan.md"), &p("archive/Old Plan.md")).unwrap();
    let after = applied(&notes, &out);
    assert_eq!(
        after["x.md"],
        "[[archive/Old Plan]] [[Old Plan.md#Goals]] ![[Old Plan]] [[The Plan]] [m](archive/Old%20Plan.md#goals) [r][ref] [t](notes/Plan.md \"title\") [[Other]]\n\n[ref]: notes/Plan.md\n"
    );
    assert_eq!(
        after["notes/Plan.md"],
        "# The Plan\n[self](Old%20Plan.md#goals) [up](../x.md) [web](https://e.org)\n"
    );
    // The reference link and the destination with a title are reported, not rewritten.
    assert_eq!(out.warnings.len(), 2);
    assert!(
        out.warnings
            .iter()
            .all(|w| matches!(w, OpWarning::LinkNotRewritten { line: 1, .. }))
    );
    // A new file name another note already has is written as a path.
    let out = rename_note_links(&set, &p("notes/Plan.md"), &p("deep/Other.md")).unwrap();
    assert!(
        applied(&notes, &out)["x.md"]
            .starts_with("[[deep/Other]] [[deep/Other.md#Goals]] ![[deep/Other]]")
    );
    assert_eq!(
        rename_note_links(&set, &p("notes/Plan.md"), &p("other.md")),
        Err(OpError::Exists(p("other.md")))
    );
    assert!(matches!(
        rename_note_links(&set, &p("nope.md"), &p("y.md")),
        Err(OpError::NoSuchNote(_))
    ));
    // Angle-bracket destinations stay in that form.
    let notes = parse_all(&[("a.md", "x\n"), ("b.md", "[a](<a.md>)\n")]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = rename_note_links(&set, &p("a.md"), &p("c d.md")).unwrap();
    assert_eq!(one(&notes, &out, "b.md"), "[a](<c d.md>)\n");
}

#[test]
fn r_3_1_23_a_rename_keeps_the_link_text() {
    // R-3.1.23, R-3.1.49 (decision 2026-11-27, "All recommendations."): a link's text after `|`
    // stays as written; only its target is rewritten. Links resolve by the target.
    let notes = parse_all(&[
        ("notes/Plan.md", "# The Plan\n\n## Goals\n"),
        (
            "x.md",
            "[[notes/Plan|the plan]] [[Plan#Goals| our goals ]] [[The Plan|by title]] ![[Plan|embedded]] [[Plan|]]\n",
        ),
    ]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    for link in &notes[1].links {
        assert_eq!(
            set.resolve_link(&p("x.md"), link).map(|n| n.path.as_str()),
            Some("notes/Plan.md"),
            "{link:?}"
        );
    }
    let out = rename_note_links(&set, &p("notes/Plan.md"), &p("archive/Old Plan.md")).unwrap();
    assert_eq!(
        one(&notes, &out, "x.md"),
        "[[archive/Old Plan|the plan]] [[Old Plan#Goals| our goals ]] [[The Plan|by title]] ![[Old Plan|embedded]] [[Old Plan|]]\n"
    );
}

#[test]
fn r_3_1_49_a_rename_keeps_every_link_on_its_note() {
    // R-3.1.49 (docs/decisions/2026-11-27-a-rename-keeps-every-link-pointing-at-its-note.md):
    // links the new name would capture from another note get that note's path.
    let notes = parse_all(&[
        ("b/plan.md", "# B plan\n## H\n"),
        ("x/old.md", "# Old\n[[plan]]\n"),
        (
            "y.md",
            "[[plan]] [[Plan#H]] ![[plan.md]] [[old]] [[B plan]]\n",
        ),
    ]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = rename_note_links(&set, &p("x/old.md"), &p("a/plan.md")).unwrap();
    let after = applied(&notes, &out);
    assert_eq!(
        after["y.md"],
        "[[b/plan]] [[b/plan#H]] ![[b/plan.md]] [[a/plan]] [[B plan]]\n"
    );
    // The renamed note's own links are kept on their notes too.
    assert_eq!(after["x/old.md"], "# Old\n[[b/plan]]\n");

    // Titles: a link by title that the renamed note would take from another note with that
    // title, or lose to one, keeps its note.
    let notes = parse_all(&[
        ("m/t.md", "# Shared\n"),
        ("z/old.md", "# Shared\n"),
        ("a/old.md", "# Mine\n"),
        ("y.md", "[[Shared]] [[mine]]\n"),
    ]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = rename_note_links(&set, &p("z/old.md"), &p("a/new.md")).unwrap();
    assert_eq!(one(&notes, &out, "y.md"), "[[m/t]] [[mine]]\n");
    let notes = parse_all(&[
        ("m/t.md", "# Shared\n"),
        ("a/old.md", "# Shared\n"),
        ("y.md", "[[Shared]]\n"),
    ]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = rename_note_links(&set, &p("a/old.md"), &p("z/new.md")).unwrap();
    assert_eq!(one(&notes, &out, "y.md"), "[[z/new]]\n");
    // A rename that captures nothing changes only links to the renamed note.
    let out = rename_note_links(&set, &p("a/old.md"), &p("a/other.md")).unwrap();
    assert_eq!(out.changes, []);
}

#[test]
fn r_3_1_49_links_resolve_paths_ignoring_case() {
    // R-3.1.49, R-3.2.22 (docs/decisions/2026-11-27-one-link-resolver-matching-paths-ignoring-case.md):
    // lint, operations and the index resolve `[[Notes/plan]]` and `[p](Notes/plan.md)` alike.
    let notes = parse_all(&[
        ("notes/Plan.md", "# P\n"),
        (
            "x.md",
            "[[Notes/plan]] [p](Notes/plan.md) [q](NOTES/PLAN) [[nope/plan]]\n",
        ),
    ]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let x = set.get(&p("x.md")).unwrap();
    let ops: Vec<Option<String>> = x
        .links
        .iter()
        .map(|l| {
            set.resolve_link(&x.path, l)
                .map(|n| n.path.as_str().to_owned())
        })
        .collect();
    let mut index = crate::index::Index::new(crate::index::IndexConfig::default());
    for n in &notes {
        index.upsert(n.path.clone(), n.source());
    }
    let idx: Vec<Option<String>> = index
        .links_from(&p("x.md"))
        .into_iter()
        .map(|l| match l.resolved {
            Some(crate::index::LinkTarget::Note(p)) => Some(p.as_str().to_owned()),
            _ => None,
        })
        .collect();
    let plan = Some("notes/Plan.md".to_owned());
    assert_eq!(ops, [plan.clone(), plan.clone(), plan.clone(), None]);
    assert_eq!(idx, ops);
    let back = index.backlinks(&crate::index::BacklinkTarget::Note(p("notes/Plan.md")));
    assert_eq!(back.len(), 3);
}

#[test]
fn r_3_1_50_project_key_rename_and_r_3_1_38_ensure_key() {
    // R-3.1.50 R-3.1.38
    let notes = parse_all(&[
        ("web/index.md", PROJECT),
        // A folder project (R-3.1.36): its key comes from the folder's name.
        (
            "Generated One/index.md",
            "---\ntype: project\n---\n# Generated One\n",
        ),
        (
            "d.md",
            "- [ ] a @project(web) @id(t-0001)\n- [ ] b @project( web )\n- [ ] c @project(webx)\n",
        ),
    ]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = rename_project_key(&set, "web", "site").unwrap();
    let after = applied(&notes, &out);
    assert!(after["web/index.md"].starts_with("---\ntype: project\nkey: site\n---\n"));
    assert_eq!(
        after["d.md"],
        "- [ ] a @project(site) @id(t-0001)\n- [ ] b @project(site)\n- [ ] c @project(webx)\n"
    );
    assert_eq!(
        rename_project_key(&set, "web", "generated-one"),
        Err(OpError::KeyTaken("generated-one".into()))
    );
    assert_eq!(
        rename_project_key(&set, "web", "a b"),
        Err(OpError::InvalidKey("a b".into()))
    );
    assert_eq!(
        rename_project_key(&set, "nope", "x"),
        Err(OpError::UnknownProject("nope".into()))
    );
    assert_eq!(rename_project_key(&set, "web", "web").unwrap().changes, []);
    let out = ensure_project_key(&set, "generated-one").unwrap();
    assert_eq!(
        one(&notes, &out, "Generated One/index.md"),
        "---\ntype: project\nkey: generated-one\n---\n# Generated One\n"
    );
    assert_eq!(ensure_project_key(&set, "web").unwrap().changes, []);
    assert!(ensure_project_key(&set, "nope").is_err());
}

#[test]
fn r_3_1_51_indexer_generates_missing_instances() {
    // R-3.1.51
    let notes = parse_all(&[
        (
            "a.md",
            "- [x] Has next @every(day) @due(2026-11-20) @done(2026-11-20) @id(t-aaaa)\n- [x] Ticked by an agent @every(2d)\n- [x] Bad id @every(day) @id(x)\n- [x] Not recurring\n- [-] Cancelled @every(day)\n- [x] Bad rule @every(sometimes)\n",
        ),
        (
            "b.md",
            "- [ ] Next one @every(day) @due(2026-11-21) @prev(t-aaaa) @id(t-bbbb)\n",
        ),
    ]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = generate_missing_instances(&set, today(), &TimeZone::UTC, &mut Seq(0)).unwrap();
    assert_eq!(
        one(&notes, &out, "a.md"),
        "- [x] Has next @every(day) @due(2026-11-20) @done(2026-11-20) @id(t-aaaa)\n- [ ] Ticked by an agent @due(2026-11-27) @every(2d) @prev(t-100000) @id(t-200000)\n- [x] Ticked by an agent @every(2d) @done(2026-11-25) @id(t-100000)\n- [x] Bad id @every(day) @id(x)\n- [x] Not recurring\n- [-] Cancelled @every(day)\n- [x] Bad rule @every(sometimes)\n"
    );
    assert_eq!(out.changes.len(), 1);
    assert!(matches!(out.warnings[0], OpWarning::InvalidId { .. }));
    // Idempotent: after applying, nothing more is generated.
    let after = applied(&notes, &out);
    let again = parse_all(&[
        ("a.md", after["a.md"].as_str()),
        ("b.md", notes[1].source()),
    ]);
    let set = NoteSet::new(&again, p("Inbox.md"));
    assert_eq!(
        generate_missing_instances(&set, today(), &TimeZone::UTC, &mut Seq(5))
            .unwrap()
            .changes,
        []
    );
}

#[test]
fn r_3_1_52_dedup_keeps_the_lowest_id() {
    // R-3.1.52
    let notes = parse_all(&[
        (
            "a.md",
            "- [ ] B copy @prev(t-0001) @id(t-bbbb)\n- [ ] no id @prev(t-0001)\n- [ ] With sub @prev(t-0001) @id(t-cccc)\n  - [ ] sub\n",
        ),
        (
            "b.md",
            "- [ ] A copy @prev(t-0001) @id(t-aaaa)\n- [x] done copy @prev(t-0001) @id(t-0000)\n- [ ] single @prev(t-0009)\n",
        ),
    ]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = dedup_recurrence(&set);
    assert_eq!(
        one(&notes, &out, "a.md"),
        "- [ ] With sub @prev(t-0001) @id(t-cccc)\n  - [ ] sub\n"
    );
    assert!(!applied(&notes, &out).contains_key("b.md"));
    assert_eq!(
        out.warnings,
        vec![OpWarning::DuplicateInstanceKept {
            task: tref("a.md", 2)
        }]
    );
}

#[test]
fn r_3_1_53_promote_to_note() {
    // R-3.1.53
    let notes = parse_all(&[
        (
            "meetings/Kickoff.md",
            "- [ ] Draft copy for [[Landing page]] #writing @due(2026-11-28) @id(t-8f2k)\n  Budget is ~£2k.\n  - [ ] sub\n\n  More notes\n- [ ] Next\n",
        ),
        ("meetings/Draft copy for Landing page.md", "taken\n"),
    ]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = promote_to_note(&set, &tref("meetings/Kickoff.md", 0), None, &mut Seq(0)).unwrap();
    let after = applied(&notes, &out);
    assert_eq!(
        after["meetings/Draft copy for Landing page 2.md"],
        "# Draft copy for Landing page\n\nBudget is ~£2k.\nMore notes\n"
    );
    assert_eq!(
        after["meetings/Kickoff.md"],
        "- [ ] [[Draft copy for Landing page 2]] #writing @due(2026-11-28) @id(t-8f2k)\n  - [ ] sub\n\n- [ ] Next\n"
    );
    let out = promote_to_note(
        &set,
        &tref("meetings/Kickoff.md", 2),
        Some(p("n/Next.md")),
        &mut Seq(0),
    )
    .unwrap();
    let after = applied(&notes, &out);
    assert_eq!(after["n/Next.md"], "# Next\n");
    assert_eq!(
        after["meetings/Kickoff.md"].lines().last().unwrap(),
        "- [ ] [[Next]] @id(t-100000)"
    );
    let taken = Some(p("meetings/kickoff.md"));
    assert!(matches!(
        promote_to_note(&set, &tref("meetings/Kickoff.md", 2), taken, &mut Seq(0)),
        Err(OpError::Exists(_))
    ));
    let empty = parse_all(&[
        ("e.md", "- [ ] #tag @p(high)\n- [ ] a/b: c?\n"),
        ("b.md", "x\n"),
    ]);
    let set = NoteSet::new(&empty, p("Inbox.md"));
    assert!(matches!(
        promote_to_note(&set, &tref("e.md", 0), None, &mut Seq(0)),
        Err(OpError::InvalidTitle(_))
    ));
    let out = promote_to_note(&set, &tref("e.md", 1), None, &mut Seq(0)).unwrap();
    assert!(applied(&empty, &out).contains_key("a-b- c-.md"));
    // A stem another note has is linked by path.
    let out = promote_to_note(&set, &tref("e.md", 1), Some(p("sub/b.md")), &mut Seq(0)).unwrap();
    assert!(applied(&empty, &out)["e.md"].contains("[[sub/b]]"));
}

#[test]
fn r_3_1_53_promoted_file_names_keep_the_link_resolvable() {
    // R-3.1.53 (docs/decisions/2026-11-27-promoted-note-names-replace-link-syntax.md): `#`, `[`
    // and `]` become `-` in the file name only, so the task's `[[name]]` resolves to the new
    // note; a name no file can have falls back to `Note k.md` in the task's folder.
    let notes = parse_all(&[(
        "m/a.md",
        "- [ ] Release #1 checklist\n- [ ] Buy [milk]\n- [ ] CON\n",
    )]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    for (i, path, link, title) in [
        (
            0,
            "m/Release -1 checklist.md",
            "[[Release -1 checklist]]",
            "# Release #1 checklist\n",
        ),
        (1, "m/Buy -milk-.md", "[[Buy -milk-]]", "# Buy [milk]\n"),
        (2, "m/Note 1.md", "[[Note 1]]", "# CON\n"),
    ] {
        let out = promote_to_note(&set, &tref("m/a.md", i), None, &mut Seq(0)).unwrap();
        let after = applied(&notes, &out);
        assert_eq!(after[path], title, "{path}");
        let line = after["m/a.md"].lines().nth(i).unwrap().to_owned();
        assert!(line.contains(link), "{line}");
        // The link resolves to the promoted note.
        let all = parse_all(&[("m/a.md", &after["m/a.md"]), (path, &after[path])]);
        let set_after = NoteSet::new(&all, p("Inbox.md"));
        let a = set_after.get(&p("m/a.md")).unwrap();
        let l = &a.tasks[i].links[0];
        assert_eq!(
            set_after.resolve_link(&a.path, l).map(|n| n.path.as_str()),
            Some(path)
        );
    }
}

#[test]
fn r_3_1_53_promote_removes_whole_tags_only() {
    // R-3.1.53: tags are dropped by span; `#work` leaves `#workshop`'s text and a heading link
    // alone.
    let notes = parse_all(&[(
        "a.md",
        "- [ ] Plan #work #workshop now\n- [ ] Read [[Spec#work]] #work\n",
    )]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = promote_to_note(&set, &tref("a.md", 0), Some(p("x.md")), &mut Seq(0)).unwrap();
    assert_eq!(applied(&notes, &out)["x.md"], "# Plan now\n");
    let out = promote_to_note(&set, &tref("a.md", 1), Some(p("y.md")), &mut Seq(0)).unwrap();
    assert_eq!(applied(&notes, &out)["y.md"], "# Read Spec#work\n");
}

// ---------- properties ----------

fn task_line() -> impl Strategy<Value = String> {
    (
        prop_oneof![Just(""), Just("  "), Just("    ")],
        prop::sample::select(vec![' ', 'x', '-']),
        "[a-z]{1,6}",
        prop::option::of(prop::sample::select(vec![
            "@id(t-aaaa)",
            "@id(t-bbbb)",
            "@id(bad)",
        ])),
        prop::option::of(prop::sample::select(vec![
            "@every(day)",
            "@every(2w!)",
            "@every(nope)",
        ])),
        prop::option::of(Just("@due(2026-11-20) @zz(keep)")),
    )
        .prop_map(|(indent, c, title, id, every, more)| {
            let mut s = format!("{indent}- [{c}] {title}");
            for t in [every, more, id].into_iter().flatten() {
                s.push(' ');
                s.push_str(t);
            }
            s
        })
}

fn note_text() -> impl Strategy<Value = String> {
    let line = prop_oneof![5 => task_line(), 1 => Just("## Section".to_owned()), 1 => Just("  description".to_owned()), 1 => Just("plain text".to_owned()), 1 => Just(String::new())];
    (prop::collection::vec(line, 1..14), any::<bool>()).prop_map(|(lines, crlf)| {
        let nl = if crlf { "\r\n" } else { "\n" };
        let mut s = lines.join(nl);
        s.push_str(nl);
        s
    })
}

type Summary = Vec<(TaskStatus, String, Vec<(String, Option<String>)>)>;

fn summary(note: &ParsedNote, skip: &[usize]) -> Summary {
    note.tasks
        .iter()
        .enumerate()
        .filter(|(i, _)| !skip.contains(i))
        .map(|(_, t)| {
            (
                t.status,
                t.title.clone(),
                t.tokens
                    .iter()
                    .map(|k| (k.key.clone(), k.value.clone()))
                    .collect(),
            )
        })
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    /// R-3.1.41, R-3.1.45, R-3.1.46, R-3.1.47, R-3.1.42: in-place operations edit only the
    /// task's own line (plus an inserted instance line) and leave every other task as it was.
    #[test]
    fn r_3_1_41_in_place_ops_are_line_local(text in note_text(), pick in any::<prop::sample::Index>(), op in 0u8..6, seed in any::<u64>()) {
        let notes = vec![ParsedNote::parse(p("n.md"), text)];
        prop_assume!(!notes[0].tasks.is_empty());
        let set = NoteSet::new(&notes, p("Inbox.md"));
        let i = pick.index(notes[0].tasks.len());
        let r = tref("n.md", i);
        let mut g = crate::ids::SeededIdGen::new(seed);
        let out = match op {
            0 => complete(&set, &r, &DateValue::Date(today()), &TimeZone::UTC, None, &mut g),
            1 => cancel(&set, &r, &DateValue::Date(today()), &mut g),
            2 => reopen(&set, &r, &mut g),
            3 => ensure_id(&set, &r, &mut g),
            4 => update_task(&set, &r, &[FieldChange::Set { key: "p".into(), value: Some("2".into()) }, FieldChange::Remove { key: "zz".into() }], &mut g),
            _ => generate_missing_instances(&set, today(), &TimeZone::UTC, &mut g),
        };
        let Ok(out) = out else { return Ok(()) };
        for c in &out.changes {
            let FileChange::Edit { edits, .. } = c else { prop_assert!(false, "no file is created"); continue };
            prop_assert!(line_local(&notes[0], edits), "{:?}", edits);
            let new = ParsedNote::parse(p("n.md"), apply_edits(notes[0].source(), edits).unwrap());
            if op == 5 {
                continue;
            }
            let inserted = usize::from(new.tasks.len() > notes[0].tasks.len());
            let skip_new: Vec<usize> = (i..i + 1 + inserted).collect();
            prop_assert_eq!(summary(&notes[0], &[i]), summary(&new, &skip_new));
        }
    }

    /// R-3.1.44: moving a task keeps every task (the moved one gains at most an id), and the
    /// edits are line-local.
    #[test]
    fn r_3_1_44_move_keeps_every_task(text in note_text(), a in any::<prop::sample::Index>(), b in any::<prop::sample::Index>(), under in any::<bool>()) {
        let notes = vec![ParsedNote::parse(p("n.md"), text)];
        prop_assume!(!notes[0].tasks.is_empty());
        let set = NoteSet::new(&notes, p("Inbox.md"));
        let n = notes[0].tasks.len();
        let (from, to) = (a.index(n), b.index(n));
        let target = if under { Target::Under { parent: tref("n.md", to) } } else { Target::Note { path: p("n.md"), heading: None } };
        let Ok(out) = move_task(&set, &tref("n.md", from), &target, &mut Seq(0)) else { return Ok(()) };
        let FileChange::Edit { edits, .. } = &out.changes[0] else { unreachable!() };
        prop_assert!(line_local(&notes[0], edits));
        let new = ParsedNote::parse(p("n.md"), apply_edits(notes[0].source(), edits).unwrap());
        let strip = |v: Summary| {
            let mut v: Vec<_> = v.into_iter().map(|(s, t, k)| (s.marker(), t, k.into_iter().filter(|(k, _)| k != "id").collect::<Vec<_>>())).collect();
            v.sort();
            v
        };
        prop_assert_eq!(strip(summary(&notes[0], &[])), strip(summary(&new, &[])));
    }

    /// R-3.1.43: creating a task adds one task and changes no existing line.
    #[test]
    fn r_3_1_43_create_adds_one_task(text in note_text(), pick in any::<prop::sample::Index>(), under in any::<bool>()) {
        let notes = vec![ParsedNote::parse(p("n.md"), text)];
        prop_assume!(!notes[0].tasks.is_empty());
        let set = NoteSet::new(&notes, p("Inbox.md"));
        let target = if under {
            Target::Under { parent: tref("n.md", pick.index(notes[0].tasks.len())) }
        } else {
            Target::Note { path: p("n.md"), heading: Some("Section".into()) }
        };
        let out = create_task(&set, &NewTask { title: "Fresh".into(), tokens: vec![] }, &target, &mut Seq(0)).unwrap();
        let FileChange::Edit { edits, .. } = &out.changes[0] else { unreachable!() };
        prop_assert!(edits.iter().all(|e| e.range.is_empty()));
        let new = ParsedNote::parse(p("n.md"), apply_edits(notes[0].source(), edits).unwrap());
        prop_assert_eq!(new.tasks.len(), notes[0].tasks.len() + 1);
        prop_assert!(new.tasks.iter().any(|t| t.title == "Fresh"));
    }
}

#[test]
fn r_3_1_57_append_to_note() {
    // R-3.1.57
    let notes = parse_all(&[
        ("a.md", "# A\n\n## Log\nold\n\n## Other\nx"),
        ("b.md", "no newline"),
    ]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = append_to_note(&set, &p("a.md"), "new\r\nlines", Some("Log")).unwrap();
    assert_eq!(
        one(&notes, &out, "a.md"),
        "# A\n\n## Log\nold\nnew\nlines\n\n## Other\nx"
    );
    let out = append_to_note(&set, &p("b.md"), "more\n", None).unwrap();
    assert_eq!(one(&notes, &out, "b.md"), "no newline\nmore\n");
    let out = append_to_note(&set, &p("new.md"), "hello", Some("H")).unwrap();
    assert_eq!(one(&notes, &out, "new.md"), "## H\nhello\n");
}

#[test]
fn r_3_1_57_note_operations_write_only_notes() {
    // R-3.1.57 ("a missing note is created"; notes are `.md` files), R-3.3.13 (hidden folders
    // hold no notes): no note operation creates any other file.
    let notes = parse_all(&[("a.md", "- [ ] t\n")]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    for bad in [
        ".github/workflows/a.yml",
        "x.txt",
        ".allmend/config.md",
        "a/.git/x.md",
    ] {
        assert!(
            matches!(
                append_to_note(&set, &p(bad), "x", None),
                Err(OpError::NotANote(_))
            ),
            "{bad}"
        );
        let target = Target::Note {
            path: p(bad),
            heading: None,
        };
        assert!(matches!(
            create_task(&set, &NewTask::default(), &target, &mut Seq(0)),
            Err(OpError::NotANote(_))
        ));
        assert!(matches!(
            promote_to_note(&set, &tref("a.md", 0), Some(p(bad)), &mut Seq(0)),
            Err(OpError::NotANote(_))
        ));
        assert!(matches!(
            rename_note_links(&set, &p("a.md"), &p(bad)),
            Err(OpError::NotANote(_))
        ));
    }
}

#[test]
fn r_3_1_43_headings_are_trimmed_single_lines() {
    // R-3.1.43 (a missing heading is added as `## name`), R-3.1.41 (edits are line-local).
    let notes = parse_all(&[("a.md", "# A\n\n## Tasks\n- [ ] t\n")]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = append_to_note(&set, &p("a.md"), "x", Some("Tasks ")).unwrap();
    assert_eq!(one(&notes, &out, "a.md"), "# A\n\n## Tasks\n- [ ] t\nx\n");
    for bad in ["Log\n- [x] x @every(day)", "  ", "a\rb"] {
        assert!(matches!(
            append_to_note(&set, &p("a.md"), "x", Some(bad)),
            Err(OpError::InvalidHeading(_))
        ));
    }
}

#[test]
fn r_3_1_59_renaming_an_attachment_rewrites_every_link_form() {
    // R-3.1.59 (proposal attachments §Q8(a)): wiki by path and by name, embeds, markdown links
    // relative and from the root, with heading parts; a link to another file or a note stays.
    let notes = parse_all(&[
        (
            "x.md",
            "![[attachments/scan.png]] [[scan.png]] ![[Attachments/Scan.png#p=2]] [[scan]] [[other.png]]\n",
        ),
        (
            "sub/y.md",
            "![s](../attachments/scan.png) [s](/attachments/scan.png#top) [r][ref] [t](../attachments/scan.png \"title\")\n\n[ref]: ../attachments/scan.png\n",
        ),
        ("scan.md", "# Scan\n"),
    ]);
    let files = FileTable::new(&[p("attachments/scan.png"), p("attachments/other.png")]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = rename_file_links(
        &set,
        &files,
        &p("attachments/scan.png"),
        &p("img/Scan 1.png"),
    )
    .unwrap();
    let after = applied(&notes, &out);
    assert_eq!(
        after["x.md"],
        "![[img/Scan 1.png]] [[Scan 1.png]] ![[img/Scan 1.png#p=2]] [[scan]] [[other.png]]\n"
    );
    assert_eq!(
        after["sub/y.md"],
        "![s](../img/Scan%201.png) [s](../img/Scan%201.png#top) [r][ref] [t](../attachments/scan.png \"title\")\n\n[ref]: ../attachments/scan.png\n"
    );
    assert!(!after.contains_key("scan.md"));
    assert_eq!(out.warnings.len(), 2);
    // An embed's `|` text (R-3.1.23) stays as written.
    let notes = parse_all(&[(
        "x.md",
        "![[scan.png|a scan]] ![[attachments/scan.png#p=2|b]]\n",
    )]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out =
        rename_file_links(&set, &files, &p("attachments/scan.png"), &p("img/new.png")).unwrap();
    assert_eq!(
        one(&notes, &out, "x.md"),
        "![[new.png|a scan]] ![[img/new.png#p=2|b]]\n"
    );
    // A new name another file has is written as a path, and a link the new name would capture
    // from another file keeps that file.
    let notes = parse_all(&[("x.md", "[[scan.png]] [[other.png]]\n")]);
    let files = FileTable::new(&[p("a/scan.png"), p("b/other.png"), p("c/other.png")]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = rename_file_links(&set, &files, &p("a/scan.png"), &p("z/other.png")).unwrap();
    assert_eq!(one(&notes, &out, "x.md"), "[[z/other.png]] [[other.png]]\n");
    let out = rename_file_links(&set, &files, &p("a/scan.png"), &p("0/other.png")).unwrap();
    assert_eq!(one(&notes, &out, "x.md"), "[[other.png]] [[b/other.png]]\n");
    // Refusals.
    assert_eq!(
        rename_file_links(&set, &files, &p("a/scan.png"), &p("B/Other.png")),
        Err(OpError::Exists(p("B/Other.png")))
    );
    assert_eq!(
        rename_file_links(&set, &files, &p("a/none.png"), &p("x.png")),
        Err(OpError::NoSuchFile(p("a/none.png")))
    );
    assert_eq!(
        rename_file_links(&set, &files, &p("a/scan.png"), &p("x.md")),
        Err(OpError::NotAnAttachment(p("x.md")))
    );
    assert_eq!(
        rename_file_links(&set, &files, &p("a/scan.png"), &p(".allmend/x.png")),
        Err(OpError::NotAnAttachment(p(".allmend/x.png")))
    );
}

#[test]
fn r_3_1_59_a_renamed_link_that_would_not_read_back_is_reported() {
    // R-3.1.59: every link that resolves to the file keeps pointing at it. A wiki link cannot
    // hold `#` (it starts the heading part) or `[` `]`, so such a link is reported and left as
    // it is; a markdown link percent-encodes them and is rewritten.
    let notes = parse_all(&[(
        "x.md",
        "![[attachments/scan.png]] [[scan.png#p=2]] [s](attachments/scan.png)\n",
    )]);
    let files = FileTable::new(&[p("attachments/scan.png")]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    for (new, md) in [
        (
            "attachments/Invoice #12.pdf",
            "[s](attachments/Invoice%20%2312.pdf)",
        ),
        ("attachments/a [b].pdf", "[s](attachments/a%20[b].pdf)"),
    ] {
        let out = rename_file_links(&set, &files, &p("attachments/scan.png"), &p(new)).unwrap();
        let after = one(&notes, &out, "x.md");
        assert_eq!(
            after,
            format!("![[attachments/scan.png]] [[scan.png#p=2]] {md}\n"),
            "{new}"
        );
        assert_eq!(out.warnings.len(), 2, "{new}: {:?}", out.warnings);
        assert!(
            out.warnings
                .iter()
                .all(|w| matches!(w, OpWarning::LinkNotRewritten { line: 1, .. }))
        );
    }
    // Spacing inside a link that need not change is kept (minimal writes).
    let notes = parse_all(&[("x.md", "[[ other.png ]] [[scan.png]]\n")]);
    let files = FileTable::new(&[p("a/scan.png"), p("a/other.png")]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = rename_file_links(&set, &files, &p("a/scan.png"), &p("a/new.png")).unwrap();
    assert_eq!(one(&notes, &out, "x.md"), "[[ other.png ]] [[new.png]]\n");
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    /// R-3.1.23, R-3.1.49: renaming a note rewrites only the target of a wiki link to it; the
    /// text after `|` comes through byte for byte.
    #[test]
    fn r_3_1_23_rename_keeps_any_link_text(text in "[a-zA-Z0-9 äö#@!.|]{0,16}", by_path in any::<bool>(), embed in any::<bool>()) {
        let target = if by_path { "notes/Plan" } else { "Plan" };
        let open = if embed { "![[" } else { "[[" };
        let src = format!("See {open}{target}|{text}]] now\n");
        let notes = parse_all(&[("notes/Plan.md", "# P\n"), ("x.md", src.as_str())]);
        let set = NoteSet::new(&notes, p("Inbox.md"));
        let out = rename_note_links(&set, &p("notes/Plan.md"), &p("Done/Fresh.md")).unwrap();
        let new_target = if by_path { "Done/Fresh" } else { "Fresh" };
        prop_assert_eq!(one(&notes, &out, "x.md"), format!("See {open}{new_target}|{text}]] now\n"));
    }
}

#[test]
fn r_3_1_46_completing_writes_the_instant_in_utc_and_the_next_instance_counts_from_the_local_day() {
    // R-3.1.46, R-3.1.47, R-3.1.62: completed at 00:30 on Tuesday 24 November in Berlin, which is
    // 23:30Z on Monday 23 November: the stamp is the UTC instant, the next instance counts from
    // the completer's local day (Tuesday), so `@every(day)` is due Wednesday 25 November.
    let berlin = TimeZone::get("Europe/Berlin").unwrap();
    let when = DateValue::from_instant(
        berlin
            .to_zoned_datetime(date(2026, 11, 24).at(0, 30, 0, 0))
            .unwrap()
            .timestamp(),
    )
    .unwrap();
    assert_eq!(when.to_string(), "2026-11-23T23:30Z");
    let notes = parse_all(&[(
        "a.md",
        "- [ ] Water @every(day) @id(t-aaaa)\n- [ ] B @id(t-bbbb)\n",
    )]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = complete(&set, &tref("a.md", 0), &when, &berlin, None, &mut Seq(0)).unwrap();
    assert_eq!(
        one(&notes, &out, "a.md"),
        "- [ ] Water @due(2026-11-25) @every(day) @prev(t-aaaa) @id(t-100000)\n- [x] Water @every(day) @done(2026-11-23T23:30Z) @id(t-aaaa)\n- [ ] B @id(t-bbbb)\n"
    );
    let out = cancel(&set, &tref("a.md", 1), &when, &mut Seq(0)).unwrap();
    assert!(
        one(&notes, &out, "a.md").ends_with("- [-] B @cancelled(2026-11-23T23:30Z) @id(t-bbbb)\n")
    );
}

#[test]
fn r_3_1_51_a_missing_instance_counts_from_the_local_day_of_a_done_instant() {
    // R-3.1.51 with R-3.1.47: `@done(2026-11-23T23:30Z)` is Tuesday in Berlin.
    let berlin = TimeZone::get("Europe/Berlin").unwrap();
    let notes = parse_all(&[(
        "a.md",
        "- [x] Water @every(day) @done(2026-11-23T23:30Z) @id(t-aaaa)\n",
    )]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = generate_missing_instances(&set, today(), &berlin, &mut Seq(0)).unwrap();
    assert!(one(&notes, &out, "a.md").starts_with("- [ ] Water @due(2026-11-25) "));
}

proptest! {
    /// R-3.1.46, R-3.1.62: the stamp a completion writes reads back as the same instant (to the
    /// minute) and falls on the completer's local day.
    // The stamp comes from the clock, a `jiff::Timestamp`, so no instant past
    // `Timestamp::MAX` (9999-12-30T22:00Z) can be completed at: the old range's top
    // (253_402_300_799, 9999-12-31T23:59:59Z) made `Timestamp::from_second` itself fail in the
    // test. A file can still hold a later `Z` value; R-3.1.62 (an instant outside the four-digit
    // years is shown as written) covers it in
    // r_3_1_62_a_completion_past_the_last_instant_reads_as_written.
    #[test]
    fn r_3_1_46_completion_instant_round_trips(secs in 0i64..=jiff::Timestamp::MAX.as_second(), zone in prop::sample::select(vec!["UTC", "Europe/Berlin", "America/Los_Angeles", "Asia/Kolkata", "Pacific/Kiritimati"])) {
        let zone = TimeZone::get(zone).unwrap();
        let at = jiff::Timestamp::from_second(secs).unwrap();
        prop_assume!(at.to_zoned_datetime(zone.clone()).year() <= 9999);
        let when = DateValue::from_instant(at).unwrap();
        let text = when.to_string();
        prop_assert!(text.ends_with('Z') && text.len() == 17, "{}", text);
        let read: DateValue = text.parse().unwrap();
        prop_assert_eq!(read, when);
        let minute = at.as_second() - at.as_second().rem_euclid(60);
        prop_assert_eq!(read.instant().unwrap().as_second(), minute);
        prop_assert_eq!(read.local_date(&zone), jiff::Timestamp::from_second(minute).unwrap().to_zoned_datetime(zone).date());
    }
}

/// R-3.1.62, R-3.1.46: a `@done` written past the last instant the clock can name
/// (`jiff::Timestamp::MAX`, 9999-12-30T22:00Z) is a valid value that reads as written in every
/// zone; the note round-trips, and reopening and completing the task work on it, never a panic
/// or a silent change of the value.
#[test]
fn r_3_1_62_a_completion_past_the_last_instant_reads_as_written() {
    let text = "- [x] Ship @done(9999-12-31T23:59Z) @id(t-edge1)\n";
    let notes = parse_all(&[("a.md", text)]);
    assert_eq!(notes[0].source(), text);
    let done = notes[0].tasks[0].done().unwrap();
    assert_eq!(done.to_string(), "9999-12-31T23:59Z");
    assert_eq!(done.instant(), None);
    for zone in ["UTC", "Pacific/Kiritimati", "America/Los_Angeles"] {
        let zone = TimeZone::get(zone).unwrap();
        assert_eq!(done.local_date(&zone), date(9999, 12, 31));
    }
    let set = NoteSet::new(&notes, p("Inbox.md"));
    // Completing it again changes nothing; reopening removes only the stamp.
    assert_eq!(complete_today(&set, &tref("a.md", 0)).changes, []);
    let out = reopen(&set, &tref("a.md", 0), &mut Seq(0)).unwrap();
    assert_eq!(one(&notes, &out, "a.md"), "- [ ] Ship @id(t-edge1)\n");
}

#[test]
fn r_3_10_28_complete_subtasks_completes_every_open_subtask_in_one_change() {
    // R-3.10.28: every open subtask at any depth is completed, the parent and the closed ones
    // are left as they are, the task after the subtree too; one edit list for one note.
    let notes = parse_all(&[(
        "a.md",
        "# A\n- [ ] Parent @id(t-1111)\n  - [ ] One\n    - [ ] Deep\n  - [x] Two @done(2026-11-01)\n  - [-] Three\n- [ ] After\n",
    )]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let when: DateValue = "2026-11-29T09:30Z".parse().unwrap();
    let out =
        complete_subtasks(&set, &tref("a.md", 0), &when, &TimeZone::UTC, &mut Seq(0)).unwrap();
    assert_eq!(out.changes.len(), 1, "one note, one change");
    assert_eq!(
        one(&notes, &out, "a.md"),
        "# A\n- [ ] Parent @id(t-1111)\n  - [x] One @done(2026-11-29T09:30Z) @id(t-100000)\n    - [x] Deep @done(2026-11-29T09:30Z) @id(t-200000)\n  - [x] Two @done(2026-11-01)\n  - [-] Three\n- [ ] After\n"
    );
    // Nothing open below: nothing to write.
    let out =
        complete_subtasks(&set, &tref("a.md", 4), &when, &TimeZone::UTC, &mut Seq(0)).unwrap();
    assert_eq!(out.changes, []);
    // A recurring subtask gets its next instance, as completing it alone does (R-3.1.47).
    let notes = parse_all(&[(
        "b.md",
        "- [ ] P\n  - [ ] Water @every(day) @due(2026-11-29) @id(t-2222)\n",
    )]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out =
        complete_subtasks(&set, &tref("b.md", 0), &when, &TimeZone::UTC, &mut Seq(0)).unwrap();
    let after = one(&notes, &out, "b.md");
    assert!(
        after.contains(
            "- [x] Water @every(day) @due(2026-11-29) @done(2026-11-29T09:30Z) @id(t-2222)"
        ),
        "{after}"
    );
    assert!(
        after.contains("- [ ] Water @due(2026-11-30) @every(day) @prev(t-2222)"),
        "{after}"
    );
    assert!(out.created_id.is_some());
    // Two recurring subtasks: both get their next instance, with distinct fresh ids, and
    // `created_id` names the last one in note order.
    let notes = parse_all(&[(
        "c.md",
        "- [ ] P\n  - [ ] Water @every(day) @due(2026-11-29) @id(t-2222)\n  - [ ] Feed @every(day) @due(2026-11-29) @id(t-3333)\n",
    )]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out =
        complete_subtasks(&set, &tref("c.md", 0), &when, &TimeZone::UTC, &mut Seq(0)).unwrap();
    let after = ParsedNote::parse(p("c.md"), one(&notes, &out, "c.md"));
    let next = |prev: &str| {
        after
            .tasks
            .iter()
            .find(|t| t.token("prev").and_then(|v| v.value.as_deref()) == Some(prev))
            .and_then(crate::model::Task::id)
    };
    let (water, feed) = (next("t-2222"), next("t-3333"));
    assert!(
        water.is_some() && feed.is_some() && water != feed,
        "{after:?}"
    );
    assert_eq!(out.created_id, feed);
}

proptest! {
    /// R-3.10.28: whatever the nesting and statuses, completing all subtasks completes every open
    /// task in the subtree but the task itself, leaves its done and cancelled ones byte for byte
    /// as they were, changes no line outside the subtree, and adds one next instance per
    /// recurring open subtask, every id in the note distinct.
    #[test]
    fn r_3_10_28_complete_subtasks_closes_exactly_the_subtree(
        shape in proptest::collection::vec((0usize..4, 0u8..3, proptest::bool::ANY), 1..12),
        pick in 0usize..12,
    ) {
        let mut text = String::from("# N\n");
        let mut depth = 0usize;
        for (i, (d, status, recurring)) in shape.iter().enumerate() {
            // A level at most one deeper than the line before, so every line is a task.
            depth = if i == 0 { 0 } else { (*d).min(depth + 1) };
            let mark = [" ", "x", "-"][usize::from(*status)];
            let every = if *recurring { " @every(day) @due(2026-11-28)" } else { "" };
            let _ = writeln!(text, "{}- [{mark}] T{i}{every}", "  ".repeat(depth));
        }
        let notes = parse_all(&[("n.md", text.as_str())]);
        let note = &notes[0];
        let index = pick % note.tasks.len();
        let set = NoteSet::new(&notes, p("Inbox.md"));
        let when = DateValue::Date(date(2026, 11, 29));
        let out = complete_subtasks(&set, &tref("n.md", index), &when, &TimeZone::UTC, &mut Seq(0)).unwrap();
        let text_after = if out.changes.is_empty() { text.clone() } else { one(&notes, &out, "n.md") };
        let after = ParsedNote::parse(p("n.md"), text_after);
        let in_subtree = |tasks: &[crate::model::Task], i: usize| {
            let mut at = tasks[i].parent;
            while let Some(q) = at {
                if q == index { return true; }
                at = tasks[q].parent;
            }
            false
        };
        let line = |n: &ParsedNote, t: &crate::model::Task| n.source()[t.location.line_span.range()].to_owned();
        // The next instances name the task they follow with `@prev`; the generated ones never do.
        let (instances, kept): (Vec<_>, Vec<_>) = after.tasks.iter().partition(|t| t.token("prev").is_some());
        let recurring_open = (0..note.tasks.len())
            .filter(|&i| in_subtree(&note.tasks, i) && note.tasks[i].status == TaskStatus::Open && note.tasks[i].every().is_some())
            .count();
        prop_assert_eq!(instances.len(), recurring_open);
        prop_assert_eq!(kept.len(), note.tasks.len());
        for (i, (b, a)) in note.tasks.iter().zip(&kept).enumerate() {
            if in_subtree(&note.tasks, i) && b.status == TaskStatus::Open {
                prop_assert_eq!(a.status, TaskStatus::Done);
            } else {
                prop_assert_eq!(line(note, b), line(&after, a));
            }
        }
        let ids: Vec<TaskId> = after.tasks.iter().filter_map(crate::model::Task::id).collect();
        let distinct: std::collections::HashSet<&TaskId> = ids.iter().collect();
        prop_assert_eq!(distinct.len(), ids.len());
    }
}

#[test]
fn r_3_10_29_blocker_ops_go_ahead_on_a_task_with_an_invalid_id_and_warn() {
    // R-3.1.42: every operation other than pointing at the task goes ahead and reports its
    // invalid `@id`; add_blocker puts the new `@blocked-by` after the last one (R-3.10.29), and
    // remove_blocker removes every repeat of the id, trimmed.
    let notes = parse_all(&[(
        "a.md",
        "- [ ] A @blocked-by(t-bbbb) #tag @id(BAD)\n- [ ] B @id(t-bbbb)\n- [ ] C @id(t-cccc)\n",
    )]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = add_blocker(&set, &tref("a.md", 0), &tref("a.md", 2), &mut Seq(0)).unwrap();
    assert_eq!(
        one(&notes, &out, "a.md"),
        "- [ ] A @blocked-by(t-bbbb) @blocked-by(t-cccc) #tag @id(BAD)\n- [ ] B @id(t-bbbb)\n- [ ] C @id(t-cccc)\n"
    );
    assert_eq!(
        out.warnings,
        [OpWarning::InvalidId {
            task: tref("a.md", 0),
            value: "BAD".into()
        }]
    );
    let notes = parse_all(&[(
        "a.md",
        "- [ ] A @blocked-by(t-x) #tag @blocked-by( t-x ) @id(BAD)\n",
    )]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let out = remove_blocker(&set, &tref("a.md", 0), "t-x", &mut Seq(0)).unwrap();
    assert_eq!(one(&notes, &out, "a.md"), "- [ ] A #tag @id(BAD)\n");
    assert_eq!(
        out.warnings,
        [OpWarning::InvalidId {
            task: tref("a.md", 0),
            value: "BAD".into()
        }]
    );
}

#[test]
fn r_3_3_78_a_blocker_id_more_than_one_task_has_is_refused() {
    // R-3.3.78 (assumed 2026-11-29, not confirmed): by id, which of two tasks with the same id
    // was meant cannot be told; an id one task has, or none, passes (none is `not_found`
    // elsewhere).
    let notes = parse_all(&[
        ("a.md", "- [ ] A @id(t-dupe)\n- [ ] B @id(t-only)\n"),
        ("b.md", "- [ ] C @id(t-dupe)\n"),
    ]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let id = |s: &str| crate::ids::TaskId::parse(s).unwrap();
    assert!(matches!(
        check_blocker_id(&set, &id("t-dupe")),
        Err(OpError::DuplicateBlockerId(d)) if d == "t-dupe"
    ));
    assert!(check_blocker_id(&set, &id("t-only")).is_ok());
    assert!(check_blocker_id(&set, &id("t-none")).is_ok());
}

#[test]
fn r_3_3_78_blocker_changes_follow_title_and_fields() {
    // R-3.3.78: blockers by id are applied after `fields`, so a blocker `fields` removes and
    // `add` names again ends on the line (review finding vault-mcp#1); a removed id is read as
    // an added one is, without a leading `@` (vault-mcp#2); an added id twice is added once.
    let notes = parse_all(&[(
        "a.md",
        "- [ ] A @blocked-by(t-bbbb) @blocked-by(t-cccc) @id(t-aaaa)\n- [ ] B @id(t-bbbb)\n- [ ] C @id(t-cccc)\n",
    )]);
    let set = NoteSet::new(&notes, p("Inbox.md"));
    let id = |s: &str| crate::ids::TaskId::parse(s).unwrap();
    let task = tref("a.md", 0);
    let unset = vec![FieldChange::Remove {
        key: "blocked-by".into(),
    }];
    let changes = blocker_changes(&set, &task, unset, &[id("t-bbbb"), id("t-bbbb")], &[]).unwrap();
    let out = update_task(&set, &task, &changes, &mut Seq(0)).unwrap();
    assert!(one(&notes, &out, "a.md").starts_with("- [ ] A @blocked-by(t-bbbb) @id(t-aaaa)\n"));
    let changes = blocker_changes(&set, &task, vec![], &[], &[" @t-cccc ".into()]).unwrap();
    let out = update_task(&set, &task, &changes, &mut Seq(0)).unwrap();
    assert!(one(&notes, &out, "a.md").starts_with("- [ ] A @blocked-by(t-bbbb) @id(t-aaaa)\n"));
    // One already there, with nothing removing it, writes no second token.
    let changes = blocker_changes(&set, &task, vec![], &[id("t-cccc")], &[]).unwrap();
    assert_eq!(changes, []);
    assert!(matches!(
        blocker_changes(&set, &task, vec![], &[id("t-aaaa")], &[]),
        Err(OpError::OwnBlocker)
    ));
    assert!(matches!(
        blocker_changes(&set, &task, vec![], &[id("t-zzzz")], &[]),
        Err(OpError::NoTaskWithId(z)) if z == "t-zzzz"
    ));
}

proptest! {
    /// R-3.10.29, R-3.1.70: whatever ids the tasks carry (duplicates included), add_blocker
    /// either refuses, writing nothing, or writes a `@blocked-by` that resolves to the blocker
    /// it was given, never to the task itself or a third task.
    #[test]
    fn r_3_10_29_an_added_blocker_resolves_to_the_blocker(
        ids in proptest::collection::vec(proptest::option::of(0u8..3), 2..6),
        task in 0usize..6,
        blocker in 0usize..6,
    ) {
        let n = ids.len();
        let (task, blocker) = (task % n, blocker % n);
        let text = ids.iter().enumerate().fold(String::new(), |mut text, (i, id)| {
            let _ = match id {
                Some(k) => writeln!(text, "- [ ] T{i} @id(t-dup{k})"),
                None => writeln!(text, "- [ ] T{i}"),
            };
            text
        });
        let notes = parse_all(&[("a.md", text.as_str())]);
        let set = NoteSet::new(&notes, p("Inbox.md"));
        match add_blocker(&set, &tref("a.md", task), &tref("a.md", blocker), &mut Seq(0)) {
            Err(e) => prop_assert!(
                matches!(e, OpError::OwnBlocker | OpError::DuplicateBlockerId(_)),
                "{e}"
            ),
            Ok(out) if out.changes.is_empty() => {}
            Ok(out) => {
                let after = parse_all(&[("a.md", one(&notes, &out, "a.md").as_str())]);
                let set = NoteSet::new(&after, p("Inbox.md"));
                let t = &after[0].tasks[task];
                for b in t.blocked_by() {
                    let id = crate::ids::TaskId::parse(b).unwrap();
                    prop_assert_eq!(set.find_task(&id), Some(tref("a.md", blocker)));
                }
            }
        }
    }
}
