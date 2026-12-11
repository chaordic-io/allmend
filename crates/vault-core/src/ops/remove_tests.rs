// SPDX-License-Identifier: AGPL-3.0-or-later
//! `set_description` replaces a task's prose and keeps its blocks (R-3.1.61;
//! docs/decisions/2026-12-08-the-task-details-description-box-holds-only-the-prose.md).

use proptest::prelude::*;

use super::*;
use crate::format::apply_edits;
use crate::ops::FileChange;
use crate::paths::VaultPath;

fn path() -> VaultPath {
    VaultPath::new("n.md").unwrap()
}

fn parse(text: &str) -> ParsedNote {
    ParsedNote::parse(path(), text)
}

fn tref(index: usize) -> TaskRef {
    TaskRef {
        path: path(),
        index,
    }
}

/// The note after setting task `index`'s prose to `lines`, or the error.
fn set(text: &str, index: usize, lines: &[&str]) -> Result<String, OpError> {
    let notes = [parse(text)];
    let set = NoteSet::new(&notes, VaultPath::new("Inbox.md").unwrap());
    let lines: Vec<String> = lines.iter().map(|l| (*l).to_owned()).collect();
    let out = set_description(&set, &tref(index), &lines)?;
    Ok(match out.changes.as_slice() {
        [] => text.to_owned(),
        [FileChange::Edit { edits, .. }] => apply_edits(text, edits).unwrap(),
        other => panic!("unexpected changes {other:?}"),
    })
}

fn prose(text: &str, index: usize) -> Vec<String> {
    parse(text)
        .description_prose(index)
        .iter()
        .map(|d| d.text.clone())
        .collect()
}

/// Every structured line of task `index`, as written.
fn blocks(text: &str, index: usize) -> Vec<String> {
    let note = parse(text);
    note.description_structured(index)
        .iter()
        .map(|d| text[d.span.range()].to_owned())
        .collect()
}

/// A task with prose, comments, a context list and an Outcome.
const FULL: &str = "# N\n\n- [ ] Plan @id(t-plan1)\n  Compare three options.\n  Ask the agency.\n  Context:\n    - [[Budget]] the numbers\n  Comments:\n    - 2026-12-06 14:02 agent:claude: Looked at\n      three vendors.\n    - 2026-12-07 09:00 app: Thanks\n  Outcome: Sanity\n- [ ] Next\n";

#[test]
fn r_3_1_61_the_prose_is_the_description_outside_the_blocks() {
    assert_eq!(
        prose(FULL, 0),
        ["Compare three options.", "Ask the agency."]
    );
    assert_eq!(
        blocks(FULL, 0),
        [
            "  Context:",
            "    - [[Budget]] the numbers",
            "  Comments:",
            "    - 2026-12-06 14:02 agent:claude: Looked at",
            "      three vendors.",
            "    - 2026-12-07 09:00 app: Thanks",
            "  Outcome: Sanity",
        ]
    );
    // A `Log:` list is a block too (R-3.1.89, R-3.3.80).
    let log = "- [ ] T\n  Words.\n  Log:\n    - did a thing\n";
    assert_eq!(prose(log, 0), ["Words."]);
    assert_eq!(blocks(log, 0), ["  Log:", "    - did a thing"]);
}

#[test]
fn r_3_1_61_editing_a_word_keeps_every_block_byte_for_byte() {
    // Regression: the box held the lists, and a changed word failed the read-back.
    let after = set(FULL, 0, &["Compare four options.", "Ask the agency."]).unwrap();
    assert_eq!(after, FULL.replace("three options", "four options"));
}

#[test]
fn r_3_1_61_clearing_the_prose_keeps_every_block() {
    // Regression: `[]` deleted the comments, the context list and the Outcome with the prose.
    let after = set(FULL, 0, &[]).unwrap();
    assert_eq!(
        after,
        FULL.replace("  Compare three options.\n  Ask the agency.\n", "")
    );
    assert_eq!(blocks(&after, 0), blocks(FULL, 0));
    assert_eq!(prose(&after, 0), Vec::<String>::new());
}

#[test]
fn r_3_1_61_new_prose_goes_under_the_task_line_above_the_blocks() {
    let bare = "- [ ] T\n  Comments:\n    - 2026-12-06 14:02 app: hi\n";
    assert_eq!(
        set(bare, 0, &["Why it matters."]).unwrap(),
        "- [ ] T\n  Why it matters.\n  Comments:\n    - 2026-12-06 14:02 app: hi\n"
    );
    // No description at all: the task's indentation plus two spaces, as before.
    assert_eq!(
        set("  - [ ] T\n", 0, &["One", "Two"]).unwrap(),
        "  - [ ] T\n    One\n    Two\n"
    );
    // The note's last line without a terminator.
    assert_eq!(set("- [ ] T", 0, &["One"]).unwrap(), "- [ ] T\n  One\n");
}

#[test]
fn r_3_1_61_interleaved_prose_is_written_where_its_first_line_was() {
    // Prose above and below a list: the new prose goes where the first old prose line was, the
    // later prose lines go (decision 2026-12-08, placement).
    let text = "- [ ] T\n  Intro.\n  Context:\n    - [[A]]\n  Later words.\n  Outcome: done\n";
    assert_eq!(prose(text, 0), ["Intro.", "Later words."]);
    assert_eq!(
        set(text, 0, &["Rewritten."]).unwrap(),
        "- [ ] T\n  Rewritten.\n  Context:\n    - [[A]]\n  Outcome: done\n"
    );
    // A line only changed below the list is changed there; the rest stays as written.
    assert_eq!(
        set(text, 0, &["Intro.", "Later, other words."]).unwrap(),
        "- [ ] T\n  Intro.\n  Context:\n    - [[A]]\n  Later, other words.\n  Outcome: done\n"
    );
    // Prose only below the list: new lines go before its first line.
    let below = "- [ ] T\n  Context:\n    - [[A]]\n\n  Later.\n";
    assert_eq!(
        set(below, 0, &["First.", "Later."]).unwrap(),
        "- [ ] T\n  Context:\n    - [[A]]\n\n  First.\n  Later.\n"
    );
}

#[test]
fn r_3_1_61_unchanged_lines_stay_as_written() {
    // A minimal edit: only the changed line is rewritten; a deeper-indented line kept as is.
    let text = "- [ ] T\n  One.\n     Deeper two.\n  Three.\n";
    let after = set(text, 0, &["One.", "   Deeper two.", "Three, changed."]).unwrap();
    assert_eq!(
        after,
        "- [ ] T\n  One.\n     Deeper two.\n  Three, changed.\n"
    );
    // The same prose writes nothing.
    let notes = [parse(FULL)];
    let set_ = NoteSet::new(&notes, VaultPath::new("Inbox.md").unwrap());
    let lines: Vec<String> = prose(FULL, 0);
    assert_eq!(
        set_description(&set_, &tref(0), &lines).unwrap().changes,
        Vec::new()
    );
}

#[test]
fn r_3_1_61_subtasks_and_other_tasks_are_unchanged() {
    let text = "- [ ] Plan\n    Old one.\n    Old two.\n  - [ ] Sub\n    Sub words.\n- [ ] Bare\n";
    assert_eq!(
        set(text, 0, &["New text."]).unwrap(),
        "- [ ] Plan\n    New text.\n  - [ ] Sub\n    Sub words.\n- [ ] Bare\n"
    );
}

#[test]
fn r_3_1_61_a_run_s_inputs_are_kept() {
    let text = "- [ ] Onboard Acme @procedure(procedures/Onboard.md)\n  Inputs:\n  - client: Acme\n  Be kind.\n  - [ ] Step\n";
    assert_eq!(prose(text, 0), ["Be kind."]);
    assert_eq!(blocks(text, 0), ["  Inputs:", "  - client: Acme"]);
    let after = set(text, 0, &[]).unwrap();
    assert_eq!(
        after,
        "- [ ] Onboard Acme @procedure(procedures/Onboard.md)\n  Inputs:\n  - client: Acme\n  - [ ] Step\n"
    );
    // On a task outside a run the same lines are prose.
    let plain = "- [ ] T\n  Inputs:\n  - client: Acme\n";
    assert_eq!(prose(plain, 0), ["Inputs:", "- client: Acme"]);
}

#[test]
fn r_3_1_61_a_marker_in_a_code_block_is_prose() {
    let text = "- [ ] T\n  ```\n  Outcome: not one\n  ```\n";
    assert_eq!(prose(text, 0), ["```", "Outcome: not one", "```"]);
    assert_eq!(blocks(text, 0), Vec::<String>::new());
}

#[test]
fn r_3_1_61_lines_that_would_not_read_back_are_refused() {
    // A task line, a blank line, a line break, and a line that would start a block.
    for bad in [
        &["- [ ] not a line"][..],
        &[""],
        &["a\nb"],
        &["Outcome: sneaked in"],
        &["Comments:"],
    ] {
        assert!(
            matches!(set(FULL, 0, bad), Err(OpError::InvalidDescription(_))),
            "{bad:?}"
        );
    }
}

/// A prose line: words, never a marker, a list item, a heading or other markdown.
fn prose_line() -> impl Strategy<Value = String> {
    "[A-Za-z][A-Za-z0-9 ,.]{0,20}".prop_map(|s| s.trim_end().to_owned())
}

/// A block, as the lines under a task at two spaces.
fn block() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("  Comments:\n    - 2026-12-06 14:02 app: a comment\n      on two lines\n".to_owned()),
        Just("  Log:\n    - did a thing\n".to_owned()),
        Just("  Context:\n    - [[Budget]] the numbers\n    - Ask Sam first\n".to_owned()),
        Just("  Outcome: Sanity\n".to_owned()),
    ]
}

/// A task whose description is prose and blocks in any order (each block once), then a subtask
/// and another task.
fn note() -> impl Strategy<Value = String> {
    (
        prop::collection::vec(prop::collection::vec(prose_line(), 0..3), 4),
        prop::collection::vec(block(), 0..4),
    )
        .prop_map(|(prose, blocks)| {
            let mut kinds = std::collections::HashSet::new();
            let mut out = "# N\n\n- [ ] Task @id(t-task1)\n".to_owned();
            for (i, chunk) in prose.iter().enumerate() {
                for l in chunk {
                    out.push_str("  ");
                    out.push_str(l);
                    out.push('\n');
                }
                if let Some(b) = blocks.get(i)
                    && kinds.insert(b.lines().next().unwrap_or_default().to_owned())
                {
                    out.push_str(b);
                }
            }
            out.push_str("  - [ ] Sub\n- [ ] Other\n  Other words.\n");
            out
        })
}

proptest! {
    #[test]
    fn r_3_1_61_setting_the_prose_keeps_the_blocks(
        text in (note(), any::<bool>())
            .prop_map(|(t, crlf)| if crlf { t.replace('\n', "\r\n") } else { t }),
        lines in prop::collection::vec(prose_line(), 0..4),
    ) {
        let before = parse(&text);
        prop_assume!(!before.tasks.is_empty());
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        let after = set(&text, 0, &refs).unwrap();
        prop_assert_eq!(blocks(&after, 0), blocks(&text, 0));
        let back = parse(&after);
        prop_assert_eq!(back.comments(0).into_iter().map(|c| c.text).collect::<Vec<_>>(),
            before.comments(0).into_iter().map(|c| c.text).collect::<Vec<_>>());
        prop_assert_eq!(back.context(0).map(|c| c.entries()), before.context(0).map(|c| c.entries()));
        prop_assert_eq!(back.outcome(0).map(|o| o.text), before.outcome(0).map(|o| o.text));
        prop_assert_eq!(prose(&after, 0), lines.clone());
        prop_assert_eq!(&back.tasks[1].title, "Sub");
        prop_assert_eq!(back.tasks.len(), before.tasks.len());
        // The note still round-trips (R-3.1.25), and setting the same prose again writes nothing.
        prop_assert_eq!(back.source(), after.as_str());
        prop_assert_eq!(set(&after, 0, &refs).unwrap(), after.clone());
        // Clearing it keeps the blocks too.
        let cleared = set(&after, 0, &[]).unwrap();
        prop_assert_eq!(blocks(&cleared, 0), blocks(&text, 0));
        prop_assert!(prose(&cleared, 0).is_empty());
    }
}

#[test]
fn r_3_1_4_an_edited_prose_line_keeps_its_terminator_and_added_lines_take_the_notes_ending() {
    // A CRLF note: editing one word keeps the CRLF; a line replaced by two gives the added one
    // CRLF too.
    let crlf =
        "- [ ] T\r\n  Compare three options.\r\n  Comments:\r\n    - 2026-12-06 14:02 app: hi\r\n";
    assert_eq!(
        set(crlf, 0, &["Compare four options."]).unwrap(),
        "- [ ] T\r\n  Compare four options.\r\n  Comments:\r\n    - 2026-12-06 14:02 app: hi\r\n"
    );
    assert_eq!(
        set(crlf, 0, &["Compare four options.", "Ask Sam."]).unwrap(),
        "- [ ] T\r\n  Compare four options.\r\n  Ask Sam.\r\n  Comments:\r\n    - 2026-12-06 14:02 app: hi\r\n"
    );
    // A lone-CR note: the edited line keeps its CR; an added line takes the note's dominant
    // ending, LF (R-3.1.4).
    let cr = "- [ ] T\r  Compare three options.\r  Comments:\r    - 2026-12-06 14:02 app: hi\r";
    assert_eq!(dominant_ending(cr), "\n");
    assert_eq!(
        set(cr, 0, &["Compare four options."]).unwrap(),
        "- [ ] T\r  Compare four options.\r  Comments:\r    - 2026-12-06 14:02 app: hi\r"
    );
    assert_eq!(
        set(cr, 0, &["Compare four options.", "Ask Sam."]).unwrap(),
        "- [ ] T\r  Compare four options.\n  Ask Sam.\r  Comments:\r    - 2026-12-06 14:02 app: hi\r"
    );
    // The note's last line, without a terminator, still has none after the edit.
    assert_eq!(
        set("- [ ] T\r\n  Old.", 0, &["New.", "More."]).unwrap(),
        "- [ ] T\r\n  New.\r\n  More."
    );
}

#[test]
fn r_3_10_8_a_new_description_is_checked_without_a_note() {
    let ok =
        |l: &[&str]| check_new_description(&l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
    assert!(ok(&["Plain", "- milk", "# Head"]).is_ok());
    for bad in [&["- [ ] eggs"][..], &["Comments:"], &[""], &["a\nb"]] {
        assert!(
            matches!(ok(bad), Err(OpError::InvalidDescription(_))),
            "{bad:?}"
        );
    }
}
