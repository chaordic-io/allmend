// SPDX-License-Identifier: AGPL-3.0-or-later
//! "New note for this task" (R-3.6.160; docs/proposals/task-comments-and-notes.md step 3): a note
//! titled after the task, in its project's folder or else its note's folder, linked into the
//! task's `Context:` list (R-3.1.72) in one change.

use proptest::prelude::*;

use super::files::{apply, text, undo_all};
use super::*;
use crate::session::{ContextOptions, ContextTier};

fn new_note(path: &str, line: u32) -> Op {
    Op::NewNoteForTask {
        task: at(path, line),
    }
}

const EVENTS: &str = "---\ntype: project\n---\n# Events\n";

#[test]
fn r_3_6_160_the_note_goes_in_the_task_s_project_folder() {
    // §Q5 (a): the project's folder, not the subfolder the task's note is in.
    let (mut s, _) = session(&[
        ("Events/index.md", EVENTS),
        (
            "Events/planning/Kickoff.md",
            "# Kickoff\n\n- [ ] Draft the venue shortlist @id(t-venu)\n",
        ),
    ]);
    let r = apply(&mut s, new_note("Events/planning/Kickoff.md", 3));
    assert_eq!(r.created, Some(vp("Events/Draft the venue shortlist.md")));
    assert_eq!(
        text(&s, "Events/Draft the venue shortlist.md"),
        "# Draft the venue shortlist\n"
    );
    assert_eq!(
        text(&s, "Events/planning/Kickoff.md"),
        "# Kickoff\n\n- [ ] Draft the venue shortlist @id(t-venu)\n  Context:\n    - [[Draft the venue shortlist]]\n"
    );
}

#[test]
fn r_3_6_160_without_a_project_the_note_goes_beside_the_task_s_note() {
    let (mut s, fs) = session(&[("meetings/Kickoff.md", "- [ ] Book the venue @id(t-book)\n")]);
    let r = apply(&mut s, new_note("meetings/Kickoff.md", 1));
    assert_eq!(r.created, Some(vp("meetings/Book the venue.md")));
    // The toast's Undo takes back the note and the link together (`changes`, newest first).
    undo_all(&mut s, &r);
    assert!(
        fs.read(&vp("meetings/Book the venue.md"))
            .unwrap()
            .is_none()
    );
    assert_eq!(
        text(&s, "meetings/Kickoff.md"),
        "- [ ] Book the venue @id(t-book)\n"
    );
}

#[test]
fn r_3_6_160_a_taken_name_is_numbered_and_the_link_names_the_new_note() {
    // The name as create_note and promote number it (R-3.10.15); a stem another folder has
    // already is linked by its path, so the link never names the other note.
    let (mut s, _) = session(&[
        ("meetings/Kickoff.md", "- [ ] Book the venue @id(t-book)\n"),
        ("meetings/Book the venue.md", "# Book the venue\n"),
        ("archive/Book the venue 2.md", "# Book the venue 2\n"),
    ]);
    let r = apply(&mut s, new_note("meetings/Kickoff.md", 1));
    assert_eq!(r.created, Some(vp("meetings/Book the venue 2.md")));
    assert_eq!(
        text(&s, "meetings/Kickoff.md"),
        "- [ ] Book the venue @id(t-book)\n  Context:\n    - [[meetings/Book the venue 2]]\n"
    );
}

#[test]
fn r_3_6_160_the_title_loses_its_tags_and_link_brackets_and_the_list_keeps_its_bullets() {
    // Titled as promote titles (R-3.1.53); the list's bullets stay as written, the new link last.
    let (mut s, _) = session(&[(
        "Inbox.md",
        "- [ ] Call [[Sam]] about the #budget @id(t-call)\n  Context:\n    - Ask before Friday\n",
    )]);
    let r = apply(&mut s, new_note("Inbox.md", 1));
    assert_eq!(r.created, Some(vp("Call Sam about the.md")));
    assert_eq!(text(&s, "Call Sam about the.md"), "# Call Sam about the\n");
    assert_eq!(
        text(&s, "Inbox.md"),
        "- [ ] Call [[Sam]] about the #budget @id(t-call)\n  Context:\n    - Ask before Friday\n    - [[Call Sam about the]]\n"
    );
}

#[test]
fn r_3_6_160_a_task_without_an_id_gets_one() {
    // As every `set_context` write does (R-3.10.34), so an agent can be pointed at it.
    let (mut s, _) = session(&[("Inbox.md", "- [ ] Plan\n")]);
    let r = apply(&mut s, new_note("Inbox.md", 1));
    assert_eq!(r.created, Some(vp("Plan.md")));
    let inbox = text(&s, "Inbox.md");
    assert!(inbox.starts_with("- [ ] Plan @id(t-"), "{inbox}");
    assert!(
        inbox.ends_with(")\n  Context:\n    - [[Plan]]\n"),
        "{inbox}"
    );
}

#[test]
fn r_3_6_160_a_missing_task_is_not_found_and_writes_nothing() {
    let (mut s, fs) = session(&[("Inbox.md", "# Inbox\n")]);
    let err = s.apply_ops(&[new_note("Inbox.md", 5)], &APP).unwrap_err();
    assert_eq!(err.code, "notFound");
    assert!(fs.read(&vp("Untitled.md")).unwrap().is_none());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// R-3.6.160, R-3.1.72: whatever the task's title, the task's line is kept as written and
    /// the list's one link resolves to the note just made (never to another note of that name).
    #[test]
    fn r_3_6_160_the_link_always_names_the_new_note(title in "[A-Za-z][A-Za-z #\\[\\]]{0,14}") {
        let line = format!("- [ ] {title} @id(t-prop)");
        let inbox = format!("{line}\n");
        let (mut s, _) = session(&[("Inbox.md", inbox.as_str()), ("Old/Note.md", "# Note\n")]);
        let r = apply(&mut s, new_note("Inbox.md", 1));
        let created = r.created.clone().unwrap();
        let after = text(&s, "Inbox.md");
        prop_assert!(after.starts_with(&format!("{line}\n  Context:\n")), "{after}");
        let options = ContextOptions { include: Some(vec!["attached".into()]), exclude: Vec::new() };
        let pack = s.get_task_context(&at("Inbox.md", 1), &options).unwrap();
        let attached: Vec<&VaultPath> = pack
            .items
            .iter()
            .filter(|i| i.tier == ContextTier::Attached)
            .map(|i| &i.path)
            .collect();
        prop_assert_eq!(attached, vec![&created]);
    }
}
