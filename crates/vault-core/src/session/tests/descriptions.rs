// SPDX-License-Identifier: AGPL-3.0-or-later
//! Task descriptions in lists (R-3.6.167): each row's first prose line as the preview card shows a
//! line, and a capture that writes its description in the same save (R-3.10.8).

use proptest::prelude::*;

use super::*;
use crate::session::api::PreviewPart;

const NOTE: &str = "# Inbox\n\n\
- [ ] Plain\n\
- [ ] Call Bob\n  Ask about [[Plan|the plan]] and **the budget**.\n  Second line.\n\
- [ ] Commented first\n  Comments:\n    - 2026-11-25 10:00 app: not this\n  Real prose.\n\
- [ ] Only context\n  Context:\n    - [[Plan]]\n\
- [ ] Hidden\n  <!-- a note to self -->\n  Shown line.\n\
- [ ] Parent\n  - [ ] Child\n    Child's own.\n";

fn rows(s: &Session) -> Vec<(String, String)> {
    s.query_tasks_with(
        &TaskQuery::Builtin {
            view: BuiltinView::Inbox,
        },
        None,
    )
    .unwrap()
    .tasks
    .unwrap()
    .iter()
    .map(|r| (r.title.clone(), shown_text(&r.description)))
    .collect()
}

#[test]
fn r_3_6_167_a_row_carries_its_prose_s_first_line() {
    let (s, _) = session(&[("Inbox.md", NOTE), ("Plan.md", "# Plan\n")]);
    let got = rows(&s);
    let line = |title: &str| {
        got.iter()
            .find(|(t, _)| t == title)
            .map_or_else(|| panic!("{title} in {got:?}"), |(_, d)| d.clone())
    };
    assert_eq!(line("Plain"), "");
    // Links as their text, style markers dropped, the first line only.
    assert_eq!(line("Call Bob"), "Ask about the plan and the budget.");
    let call = s
        .query_tasks_with(
            &TaskQuery::Builtin {
                view: BuiltinView::Inbox,
            },
            None,
        )
        .unwrap()
        .tasks
        .unwrap()
        .into_iter()
        .find(|r| r.title == "Call Bob")
        .unwrap();
    assert!(
        call.description
            .iter()
            .any(|p| matches!(p, PreviewPart::Link { text } if text == "the plan")),
        "{:?}",
        call.description
    );
    // Comments and the context list are not prose (R-3.1.61); a comment hides nothing after it.
    assert_eq!(line("Commented first"), "Real prose.");
    assert_eq!(line("Only context"), "");
    assert_eq!(line("Hidden"), "Shown line.");
    // A subtask's description is its own, not its parent's.
    assert_eq!(line("Parent"), "");
    assert_eq!(line("Child"), "Child's own.");
}

#[test]
fn r_3_6_167_a_long_line_is_cut_with_an_ellipsis() {
    let long = "word ".repeat(40);
    let (s, _) = session(&[(
        "Inbox.md",
        &format!(
            "# Inbox\n\n- [ ] Long\n  {long}\n- [ ] Exact\n  {}\n",
            "x".repeat(120)
        ),
    )]);
    let got = rows(&s);
    let long_line = &got.iter().find(|(t, _)| t == "Long").unwrap().1;
    assert!(long_line.ends_with('…'), "{long_line}");
    // At most 120 characters, the "…" included (R-3.6.167, `TaskRow.description`).
    assert!(long_line.chars().count() <= 120, "{long_line}");
    // Exactly at the limit: whole, no ellipsis.
    assert_eq!(
        got.iter().find(|(t, _)| t == "Exact").unwrap().1,
        "x".repeat(120)
    );
}

fn read(fs: &MemoryFs) -> String {
    String::from_utf8(fs.read(&vp("Inbox.md")).unwrap().unwrap()).unwrap()
}

fn with_description(text: &str, lines: &[&str]) -> CaptureRequest {
    CaptureRequest {
        description: lines.iter().map(|l| (*l).to_owned()).collect(),
        ..capture_request(text, None)
    }
}

#[test]
fn r_3_10_8_a_capture_writes_its_description_as_written_in_the_same_save() {
    let (mut s, fs) = session(&[("Inbox.md", "# Inbox\n")]);
    let done = s
        .capture(
            &with_description(
                "Call Bob tomorrow",
                &[
                    "Ask about @due(2026-01-01) and #budget",
                    "",
                    "  ",
                    "See [[Plan]]",
                ],
            ),
            &APP,
        )
        .unwrap();
    let text = read(&fs);
    // The title is read as a capture; the description is not: its token and tag stay text, blank
    // lines are dropped.
    assert!(
        text.contains("  Ask about @due(2026-01-01) and #budget\n  See [[Plan]]\n"),
        "{text}"
    );
    let detail = s.get_task(&done.task).unwrap();
    assert_eq!(
        detail.description,
        ["Ask about @due(2026-01-01) and #budget", "See [[Plan]]"]
    );
    assert_ne!(detail.task.due, None);
    // Two changes, both in the result: undoing them leaves the note as it was.
    assert_eq!(done.changes.len(), 2, "{:?}", done.changes);
    for c in done.changes.iter().rev() {
        s.undo(c.as_str(), &APP).unwrap();
    }
    assert_eq!(read(&fs), "# Inbox\n");
}

#[test]
fn r_3_10_8_a_capture_without_a_description_writes_one_change() {
    let (mut s, fs) = session(&[("Inbox.md", "# Inbox\n")]);
    let done = s
        .capture(&with_description("Plain", &["", " "]), &APP)
        .unwrap();
    assert_eq!(done.changes.len(), 1);
    // The task line alone (capture gives it an `@id`): no description line under it.
    let text = read(&fs);
    assert!(
        text.starts_with("# Inbox\n") && text.contains("- [ ] Plain"),
        "{text}"
    );
    assert_eq!(text.lines().count(), 2, "{text}");
}

#[test]
fn r_3_6_167_a_multi_line_comment_hides_every_line_it_spans() {
    let (s, _) = session(&[(
        "Inbox.md",
        "# Inbox\n\n- [ ] T\n  <!-- private\n  note to self -->\n  Real.\n",
    )]);
    assert_eq!(rows(&s), [("T".to_owned(), "Real.".to_owned())]);
}

#[test]
fn r_3_6_167_a_cut_line_holds_120_characters_with_its_ellipsis() {
    let (s, _) = session(&[(
        "Inbox.md",
        &format!("# Inbox\n\n- [ ] T\n  {}\n", "y".repeat(121)),
    )]);
    let line = &rows(&s)[0].1;
    assert_eq!(*line, format!("{}…", "y".repeat(119)));
}

/// The non-blank `lines` trimmed, as a description reads them back.
fn trimmed(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.trim().to_owned())
        .collect()
}

/// The prose of the captured task, each line trimmed.
fn prose(s: &Session, done: &CaptureResult) -> Vec<String> {
    trimmed(&s.get_task(&done.task).unwrap().description)
}

fn records(s: &Session) -> usize {
    s.vault().history().records().unwrap().len()
}

#[test]
fn r_3_10_8_a_refused_description_writes_nothing() {
    // A subtask line or a block's label would not read back as prose (R-3.1.61).
    for lines in [&["- [ ] eggs"][..], &["Comments:"], &["Fine", "- [ ] eggs"]] {
        for title in ["Buy food", "Buy food #Groceries"] {
            let (mut s, fs) = session(&[("Inbox.md", "# Inbox\n")]);
            let before = records(&s);
            let e = s
                .capture(&with_description(title, lines), &APP)
                .expect_err(&format!("{lines:?}"));
            assert_eq!(
                (e.code, e.field),
                ("invalid", Some("description")),
                "{lines:?}"
            );
            // Neither the task nor a new project was written.
            assert_eq!(read(&fs), "# Inbox\n", "{lines:?}");
            assert_eq!(records(&s), before, "{lines:?}");
            assert!(s.list_projects().is_empty(), "{lines:?}");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]
    // R-3.10.8: a capture whose description lines may start like markdown structure either
    // writes them as the task's prose or is refused and writes nothing.
    #[test]
    fn r_3_10_8_a_capture_round_trips_its_description_or_writes_nothing(
        lines in proptest::collection::vec("(- \\[ \\] |[-#>* ]{0,2})[A-Za-z0-9 .,!?:]{0,12}", 0..4),
    ) {
        let (mut s, fs) = session(&[("Inbox.md", "# Inbox\n")]);
        let before = records(&s);
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        match s.capture(&with_description("Task", &refs), &APP) {
            Ok(done) => prop_assert_eq!(prose(&s, &done), trimmed(&lines)),
            Err(e) => {
                prop_assert_eq!(e.code, "invalid");
                prop_assert_eq!(read(&fs), "# Inbox\n");
                prop_assert_eq!(records(&s), before);
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]
    // R-3.10.8: what a capture's description holds comes back as the task's prose, blank lines
    // left out, each line as written (trailing spaces aside).
    #[test]
    fn r_3_10_8_a_captured_description_round_trips_as_the_task_s_prose(
        lines in proptest::collection::vec("[A-Za-z0-9 .,!?]{0,24}", 0..5),
    ) {
        let (mut s, _) = session(&[("Inbox.md", "# Inbox\n")]);
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        let done = s.capture(&with_description("Task", &refs), &APP).unwrap();
        prop_assert_eq!(prose(&s, &done), trimmed(&lines));
    }
}
