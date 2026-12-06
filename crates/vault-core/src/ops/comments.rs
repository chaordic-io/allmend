// SPDX-License-Identifier: AGPL-3.0-or-later
//! Commenting on a task (R-3.1.89, R-3.10.51; docs/proposals/task-comments-and-notes.md step 1):
//! adding a comment to its `Comments:` list, and editing or deleting one's own, each one minimal
//! edit of the task's note.

use super::{FileChange, NoteSet, OpError, OpOutcome, TaskRef};
use crate::format::{Comment, CommentError, Edit, comment_text};

/// Adds a comment by `author` (the actor, as R-3.3.8 writes it) at `at` (`YYYY-MM-DD HH:MM`,
/// local in the vault's zone) with `text` (written as [`comment_text`] makes it) to the task's
/// `Comments:` list, which is made when missing (R-3.1.89).
///
/// # Errors
/// [`OpError::InvalidComment`] for a blank text, one that would read back as other markdown, or
/// a task whose description leaves no room for it; a missing task.
pub fn add_comment(
    set: &NoteSet<'_>,
    task: &TaskRef,
    at: &str,
    author: &str,
    text: &str,
) -> Result<OpOutcome, OpError> {
    let (note, t) = set.task(task)?;
    let text = comment_text(text).map_err(OpError::InvalidComment)?;
    let edit = note
        .comment_add_edit(task.index, at, author, &text)
        .map_err(OpError::InvalidComment)?;
    Ok(written(task, t.id(), edit))
}

/// Makes comment `index` of the task (as [`crate::format::ParsedNote::comments`] counts) say
/// `text` (R-3.1.89): only `author`'s own comment, and, with `expected`, only while its text is
/// that (as it was read). The same text writes nothing.
///
/// # Errors
/// [`OpError::InvalidComment`] (with [`CommentError::NoSuchComment`] for an index the task has
/// no comment at); [`OpError::NotOwnComment`] for another author's comment;
/// [`OpError::CommentChanged`] when its text is no longer `expected`; a missing task.
pub fn edit_comment(
    set: &NoteSet<'_>,
    task: &TaskRef,
    index: usize,
    author: &str,
    expected: Option<&str>,
    text: &str,
) -> Result<OpOutcome, OpError> {
    let (note, t) = set.task(task)?;
    own_comment(&note.comments(task.index), index, author, expected)?;
    let text = comment_text(text).map_err(OpError::InvalidComment)?;
    match note
        .comment_edit_edit(task.index, index, &text)
        .map_err(OpError::InvalidComment)?
    {
        Some(edit) => Ok(written(task, t.id(), edit)),
        None => Ok(OpOutcome {
            task_id: t.id(),
            ..OpOutcome::default()
        }),
    }
}

/// Takes comment `index` of the task off (R-3.1.89): only `author`'s own comment, and, with
/// `expected`, only while its text is that; the list's `Comments:` line goes with its last
/// comment.
///
/// # Errors
/// As [`edit_comment`].
pub fn delete_comment(
    set: &NoteSet<'_>,
    task: &TaskRef,
    index: usize,
    author: &str,
    expected: Option<&str>,
) -> Result<OpOutcome, OpError> {
    let (note, t) = set.task(task)?;
    own_comment(&note.comments(task.index), index, author, expected)?;
    let edit = note
        .comment_delete_edit(task.index, index)
        .map_err(OpError::InvalidComment)?;
    Ok(written(task, t.id(), edit))
}

/// Checks that comment `index` of `comments` is there, is `author`'s and, with `expected`, still
/// says that (compared as written, or as [`comment_text`] makes the expected text).
fn own_comment(
    comments: &[Comment],
    index: usize,
    author: &str,
    expected: Option<&str>,
) -> Result<(), OpError> {
    let c = comments
        .get(index)
        .ok_or(OpError::InvalidComment(CommentError::NoSuchComment(index)))?;
    if c.author.as_deref() != Some(author) {
        return Err(OpError::NotOwnComment {
            index,
            author: c.author.clone(),
        });
    }
    if let Some(want) = expected
        && want != c.text
        && comment_text(want).ok().as_deref() != Some(c.text.as_str())
    {
        return Err(OpError::CommentChanged(index));
    }
    Ok(())
}

/// The outcome of one edit to the task's note.
fn written(task: &TaskRef, id: Option<crate::ids::TaskId>, edit: Edit) -> OpOutcome {
    OpOutcome {
        changes: vec![FileChange::Edit {
            path: task.path.clone(),
            edits: vec![edit],
        }],
        task_id: id,
        ..OpOutcome::default()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use crate::format::{ParsedNote, apply_edits};
    use crate::paths::VaultPath;

    const AT: &str = "2026-12-06 14:02";
    const TEXT: &str = "- [ ] Q @id(t-4k2m)\n  Comments:\n    - 2026-12-05 10:00 agent:claude: mine\n    - 2026-12-05 11:00 app: yours\n";

    fn notes(text: &str) -> Vec<ParsedNote> {
        vec![ParsedNote::parse(VaultPath::new("a.md").unwrap(), text)]
    }

    fn task() -> TaskRef {
        TaskRef {
            path: VaultPath::new("a.md").unwrap(),
            index: 0,
        }
    }

    fn result(notes: &[ParsedNote], out: &OpOutcome) -> String {
        match &out.changes[..] {
            [FileChange::Edit { edits, .. }] => apply_edits(notes[0].source(), edits).unwrap(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn r_3_1_89_a_comment_is_added_with_its_time_and_author() {
        let n = notes("- [ ] Q @id(t-4k2m)\n");
        let set = NoteSet::new(&n, VaultPath::new("Inbox.md").unwrap());
        let out = add_comment(
            &set,
            &task(),
            AT,
            "agent:claude",
            "  Found it\r\nsee [[A]] ",
        )
        .unwrap();
        assert_eq!(out.task_id.as_ref().unwrap().as_str(), "t-4k2m");
        assert_eq!(
            result(&n, &out),
            "- [ ] Q @id(t-4k2m)\n  Comments:\n    - 2026-12-06 14:02 agent:claude: Found it\n      see [[A]]\n"
        );
        assert_eq!(
            add_comment(&set, &task(), AT, "app", " \n "),
            Err(OpError::InvalidComment(CommentError::Blank))
        );
    }

    #[test]
    fn r_3_1_89_only_the_author_edits_or_deletes_a_comment() {
        // R-3.1.89 (§Q3 (a)): your own comments are editable and deletable, nobody else's.
        let n = notes(TEXT);
        let set = NoteSet::new(&n, VaultPath::new("Inbox.md").unwrap());
        let out = edit_comment(&set, &task(), 0, "agent:claude", Some("mine"), "changed").unwrap();
        assert_eq!(
            result(&n, &out),
            TEXT.replace("claude: mine", "claude: changed")
        );
        assert_eq!(
            edit_comment(&set, &task(), 1, "agent:claude", None, "x"),
            Err(OpError::NotOwnComment {
                index: 1,
                author: Some("app".into())
            })
        );
        assert_eq!(
            delete_comment(&set, &task(), 0, "app", None),
            Err(OpError::NotOwnComment {
                index: 0,
                author: Some("agent:claude".into())
            })
        );
        let out = delete_comment(&set, &task(), 1, "app", Some("yours")).unwrap();
        assert_eq!(
            result(&n, &out),
            "- [ ] Q @id(t-4k2m)\n  Comments:\n    - 2026-12-05 10:00 agent:claude: mine\n"
        );
        // The same text writes nothing.
        let out = edit_comment(&set, &task(), 1, "app", None, "yours").unwrap();
        assert!(out.changes.is_empty());
        // No such comment.
        assert_eq!(
            delete_comment(&set, &task(), 2, "app", None),
            Err(OpError::InvalidComment(CommentError::NoSuchComment(2)))
        );
        // A work log entry has no author, so nobody edits it through Allmend.
        let n = notes("- [ ] Q\n  Log:\n    - an entry\n");
        let set = NoteSet::new(&n, VaultPath::new("Inbox.md").unwrap());
        assert_eq!(
            delete_comment(&set, &task(), 0, "app", None),
            Err(OpError::NotOwnComment {
                index: 0,
                author: None
            })
        );
    }

    #[test]
    fn r_3_1_89_an_edit_is_conditional_on_the_comment_unchanged() {
        let n = notes(TEXT);
        let set = NoteSet::new(&n, VaultPath::new("Inbox.md").unwrap());
        assert_eq!(
            edit_comment(&set, &task(), 1, "app", Some("what I read"), "x"),
            Err(OpError::CommentChanged(1))
        );
        assert_eq!(
            delete_comment(&set, &task(), 1, "app", Some("what I read")),
            Err(OpError::CommentChanged(1))
        );
        // The expected text compares as a comment's text is written.
        assert!(delete_comment(&set, &task(), 1, "app", Some(" yours \n")).is_ok());
    }
}
