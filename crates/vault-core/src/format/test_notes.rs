// SPDX-License-Identifier: AGPL-3.0-or-later
//! Test helpers shared by the description-line writers' properties (R-3.1.71, R-3.1.72).

#![allow(clippy::unwrap_used)] // tests: a panic is the failure report

use proptest::prelude::*;

use super::{Edit, ParsedNote};

/// A note of `- [ ] First` and up to nine of `lines`, in LF or CRLF.
pub(crate) fn note_from(lines: Vec<&'static str>) -> impl Strategy<Value = String> {
    let line = prop::sample::select(lines);
    (
        prop::collection::vec(line, 1..10),
        prop_oneof![Just("\n"), Just("\r\n")],
    )
        .prop_map(|(lines, end)| {
            let mut text = String::from("- [ ] First\n");
            for l in lines {
                text.push_str(l);
                text.push_str(end);
            }
            text
        })
}

/// `text` with `edit` applied, checked to keep every byte outside the edit (R-3.1.25) and every
/// task's title and parent; the note it reads as.
pub(crate) fn applied_keeping_tasks(
    text: &str,
    edit: &Edit,
) -> Result<(String, ParsedNote), TestCaseError> {
    let after = super::apply_edits(text, std::slice::from_ref(edit)).unwrap();
    prop_assert_eq!(&after[..edit.range.start], &text[..edit.range.start]);
    prop_assert_eq!(
        &after[after.len() - (text.len() - edit.range.end)..],
        &text[edit.range.end..]
    );
    let note = ParsedNote::parse(
        crate::paths::VaultPath::new("a.md").unwrap(),
        text.to_owned(),
    );
    let back = ParsedNote::parse(crate::paths::VaultPath::new("a.md").unwrap(), after.clone());
    prop_assert_eq!(back.tasks.len(), note.tasks.len());
    for (a, b) in back.tasks.iter().zip(&note.tasks) {
        prop_assert_eq!(&a.title, &b.title);
        prop_assert_eq!(a.parent, b.parent);
    }
    Ok((after, back))
}
