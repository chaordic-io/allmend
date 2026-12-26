// SPDX-License-Identifier: AGPL-3.0-or-later
//! Moving tasks: move with subtree, triage, promote to note (R-3.1.44, R-3.1.48, R-3.1.53).

use serde::{Deserialize, Serialize};

use super::create::{Insertion, Target, insert, insertion_point};
use super::set::{NoteSet, TaskRef};
use super::task::{invalid_id_warning, with_id};
use super::{Changes, Ids, OpError, OpOutcome};
use crate::format::{Edit, ParsedNote, parse_task_line, remove_token_in_line};
use crate::ids::IdGen;
use crate::model::{KnownKey, Span, Task};
use crate::paths::{FORBIDDEN_CHARS, VaultPath};

/// The lines of `t`'s subtree, re-indented from the task's own indent to `indent`, each ending
/// in LF (R-3.1.44). The first line is replaced by `first`.
fn block(note: &ParsedNote, t: &Task, first: &str, indent: &str) -> String {
    let src = note.source();
    let line = &src[t.location.line_span.range()];
    let old_indent = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
    let mut out = String::new();
    for (i, l) in note
        .lines()
        .iter()
        .filter(|l| {
            l.start >= t.location.span.start
                && l.end <= t.location.span.end
                && l.start < t.location.span.end
        })
        .enumerate()
    {
        let text = if i == 0 {
            first
        } else {
            &src[l.start..l.content_end]
        };
        if text.trim().is_empty() {
            out.push('\n');
            continue;
        }
        let body = text.strip_prefix(old_indent).unwrap_or(text);
        let body = if i == 0 {
            text.trim_start_matches([' ', '\t'])
        } else {
            body
        };
        out.push_str(indent);
        out.push_str(body);
        out.push('\n');
    }
    out
}

fn move_with(
    set: &NoteSet<'_>,
    task: &TaskRef,
    at: &Insertion,
    first_line: &dyn Fn(&str) -> Result<String, OpError>,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let (note, t) = set.task(task)?;
    let span = t.location.span;
    if at.path == task.path && !at.create && at.offset > span.start && at.offset < span.end {
        return Err(OpError::IntoOwnSubtree);
    }
    let original = &note.source()[t.location.line_span.range()];
    let mut ids = Ids::new(set, id_gen);
    let (line, id) = with_id(&first_line(original)?, &mut ids)?;
    let mut changes = Changes::default();
    changes.edit(&task.path, Edit::delete(span));
    insert(&mut changes, at, &block(note, t, &line, &at.indent));
    let warnings = invalid_id_warning(&line, task).into_iter().collect();
    Ok(OpOutcome {
        changes: changes.into_vec(),
        task_id: id,
        created_id: None,
        warnings,
    })
}

/// Moves a task with its subtree (subtasks and description) to `target`, within a note or
/// between notes (R-3.1.44). The lines are re-indented to the target and end in LF; the task
/// gets an `@id` if it has none.
///
/// # Errors
/// [`OpError::IntoOwnSubtree`]; a missing task, note or project.
pub fn move_task(
    set: &NoteSet<'_>,
    task: &TaskRef,
    target: &Target,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    if let Target::Under { parent } = target
        && parent.path == task.path
    {
        let (_, moved) = set.task(task)?;
        let (_, p) = set.task(parent)?;
        if moved.location.span.contains(p.location.line_span) {
            return Err(OpError::IntoOwnSubtree);
        }
    }
    if let Target::Before { task: before } = target
        && before == task
    {
        set.task(task)?;
        return Ok(OpOutcome::default());
    }
    let at = insertion_point(set, target)?;
    move_with(set, task, &at, &|l| Ok(l.to_owned()), id_gen)
}

/// How triage treats a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriageMode {
    /// 01 "Triage": a top-level task in the inbox note moves into the project; any other
    /// task gets `@project(key)`.
    Auto,
    /// "Move to project": always move the task into the project note.
    Move,
}

/// Assigns a task to a project (R-3.1.48). Moving into the project removes its `@project`
/// token (the location says it); otherwise `@project(key)` is set, rewriting an existing one.
///
/// # Errors
/// [`OpError::UnknownProject`]; a missing task.
pub fn triage(
    set: &NoteSet<'_>,
    task: &TaskRef,
    key: &str,
    mode: TriageMode,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    if set.projects().by_key(key).is_none() {
        return Err(OpError::UnknownProject(key.to_owned()));
    }
    let (_, t) = set.task(task)?;
    let moves = mode == TriageMode::Move || (&task.path == set.inbox() && t.parent.is_none());
    let project = KnownKey::Project.as_str();
    if moves {
        let at = insertion_point(
            set,
            &Target::Project {
                key: key.to_owned(),
                section: None,
            },
        )?;
        move_with(
            set,
            task,
            &at,
            &|l| Ok(remove_token_in_line(l, project)?),
            id_gen,
        )
    } else {
        let key = key.to_owned();
        super::update_task(
            set,
            task,
            &[super::FieldChange::Set {
                key: project.to_owned(),
                value: Some(key),
            }],
            id_gen,
        )
    }
}

/// Takes a task out of its project, "No project" in the project picker
/// (docs/proposals/open-vaults-and-unknown-projects.md §3): its `@project` token goes; with
/// `to_inbox` (a top-level task whose project is the folder it is in, 01 "Which project a task
/// belongs to") it also moves with its subtree to the inbox note, the reverse of triage
/// (R-3.1.48).
///
/// # Errors
/// A missing task.
pub fn clear_project(
    set: &NoteSet<'_>,
    task: &TaskRef,
    to_inbox: bool,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let project = KnownKey::Project.as_str();
    if to_inbox {
        let at = insertion_point(set, &Target::Inbox)?;
        move_with(
            set,
            task,
            &at,
            &|l| Ok(remove_token_in_line(l, project)?),
            id_gen,
        )
    } else {
        super::update_task(
            set,
            task,
            &[super::FieldChange::Remove {
                key: project.to_owned(),
            }],
            id_gen,
        )
    }
}

/// The note title for a promoted task: its title without tags and without wiki-link brackets.
/// Tags are removed by their spans in the title, so `#work` leaves `#workshop` and
/// `[[Spec#work]]` alone (R-3.1.53).
fn promoted_title(t: &Task) -> String {
    let mut links = Vec::new();
    let mut tags = Vec::new();
    crate::format::inline::scan(&t.title, Span::new(0, t.title.len()), &mut links, &mut tags);
    let mut title = String::with_capacity(t.title.len());
    let mut cursor = 0;
    for tag in &tags {
        title.push_str(&t.title[cursor..tag.span.start]);
        cursor = tag.span.end;
    }
    title.push_str(&t.title[cursor..]);
    let title = title.replace("![[", "").replace("[[", "").replace("]]", "");
    title.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A file stem from a title: unportable characters become `-`, trailing dots and spaces go;
/// `Untitled` when nothing is left.
pub(crate) fn stem_of(title: &str) -> String {
    portable_stem(title).unwrap_or_else(|| UNTITLED.to_owned())
}

/// The stem of a note whose title has no character a file name can use (R-3.1.53, R-3.3.58).
pub(crate) const UNTITLED: &str = "Untitled";

/// [`stem_of`], or `None` when the title has no character a file name can use.
pub(crate) fn portable_stem(title: &str) -> Option<String> {
    let s: String = title
        .chars()
        .map(|c| {
            if FORBIDDEN_CHARS.contains(&c) || c == '/' || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    let s = s.trim_end_matches(['.', ' ']).trim_start();
    (!s.is_empty()).then(|| s.to_owned())
}

/// A promoted note's file stem (R-3.1.53): [`stem_of`], with `#`, `[` and `]` also replaced by
/// `-`, so that the `[[name]]` link written in the task resolves to the note (a `#` would start
/// a heading part, brackets would end the link).
fn promoted_stem(title: &str) -> String {
    stem_of(&title.replace(['#', '[', ']'], "-"))
}

/// The first free path `folder/stem.md`, `folder/stem 2.md`, … (free ignoring letter case); a
/// stem that cannot name a file (a reserved name, too long) gives `folder/Note k.md`.
pub(crate) fn free_path(
    set: &NoteSet<'_>,
    folder: Option<&VaultPath>,
    stem: &str,
) -> Result<VaultPath, OpError> {
    let taken = |p: &VaultPath| {
        set.notes()
            .iter()
            .any(|n| n.path.case_key() == p.case_key())
    };
    for k in 1..1000 {
        let name = if k == 1 {
            format!("{stem}.md")
        } else {
            format!("{stem} {k}.md")
        };
        let in_folder = |name: &str| match folder {
            Some(f) => f.join(name),
            None => VaultPath::new(name),
        };
        let path = in_folder(&name).or_else(|_| in_folder(&format!("Note {k}.md")))?;
        if !taken(&path) {
            return Ok(path);
        }
    }
    Err(OpError::Exists(VaultPath::new(&format!("{stem}.md"))?))
}

/// What a link to the new note at `path` names: its file stem, or its path without `.md` when a
/// note of `set` has that stem already (in any letter case), so the link names the new note.
fn link_target(set: &NoteSet<'_>, path: &VaultPath) -> String {
    let stem = path.file_stem();
    let ambiguous = set
        .notes()
        .iter()
        .any(|n| crate::model::fold::eq_folded(n.path.file_stem(), stem));
    if ambiguous {
        path.as_str().trim_end_matches(".md").to_owned()
    } else {
        stem.to_owned()
    }
}

/// "New note for this task" (R-3.6.160): creates a note titled after the task as promote does
/// (tags and link brackets removed; `Untitled` when nothing is left), holding `# <title>` alone,
/// in `folder` (the task's project's folder) or else the folder of the task's note, at the first
/// free name (` 2`, ` 3`…), and links it into the task's `Context:` list ([`set_context`], which
/// gives the task an `@id`), in one change. The task's title and description stay as they are.
///
/// # Errors
/// A missing task; a list that would not read back ([`OpError::InvalidContext`]).
///
/// [`set_context`]: super::context::set_context
pub fn new_note_for_task(
    set: &NoteSet<'_>,
    task: &TaskRef,
    folder: Option<&VaultPath>,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let (_, t) = set.task(task)?;
    let title = promoted_title(t);
    let title = if title.is_empty() {
        UNTITLED.to_owned()
    } else {
        title
    };
    let folder = folder.cloned().or_else(|| task.path.parent());
    let path = free_path(set, folder.as_ref(), &promoted_stem(&title))?;
    let link = format!("[[{}]]", link_target(set, &path));
    let mut out = super::context::set_context(set, task, &[link], &[], &[], None, id_gen)?;
    out.changes.push(super::FileChange::Create {
        path,
        content: format!("# {title}\n"),
    });
    out.changes.sort_by(|a, b| a.path().cmp(b.path()));
    Ok(out)
}

/// Promotes a task to a note (R-3.1.53, 06 "Promote to note"): creates a note titled after the
/// task (tags and link brackets removed) in the task's folder, or at `path`, holding the
/// task's description; deletes the description lines; and rewrites the task's title as a link
/// to the note, keeping the title's tags and every token.
///
/// # Errors
/// [`OpError::InvalidTitle`] for an empty title; [`OpError::Exists`] if `path` is taken;
/// [`OpError::NotANote`] if `path` is not a note; a missing task.
pub fn promote_to_note(
    set: &NoteSet<'_>,
    task: &TaskRef,
    path: Option<VaultPath>,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let (note, t) = set.task(task)?;
    let title = promoted_title(t);
    if title.is_empty() {
        return Err(OpError::InvalidTitle(t.title.clone()));
    }
    let path = match path {
        Some(p)
            if set
                .notes()
                .iter()
                .any(|n| n.path.case_key() == p.case_key()) =>
        {
            return Err(OpError::Exists(p));
        }
        Some(p) => {
            super::create::require_note_path(&p)?;
            p
        }
        None => free_path(set, task.path.parent().as_ref(), &promoted_stem(&title))?,
    };
    let target = link_target(set, &path);
    let mut new_title = format!("[[{target}]]");
    for tag in &t.tags {
        new_title.push_str(" #");
        new_title.push_str(tag.as_str());
    }
    let src = note.source();
    let line = &src[t.location.line_span.range()];
    let parsed = parse_task_line(line).ok_or_else(|| OpError::InvalidTitle(t.title.clone()))?;
    let mut new_line = format!("{} {new_title}", &line[..parsed.checkbox + 2]);
    for k in &parsed.tokens {
        new_line.push(' ');
        new_line.push_str(&line[k.span.range()]);
    }
    let mut ids = Ids::new(set, id_gen);
    let (new_line, id) = with_id(&new_line, &mut ids)?;
    let mut content = format!("# {title}\n");
    if !t.description.is_empty() {
        content.push('\n');
        for d in &t.description {
            content.push_str(&d.text);
            content.push('\n');
        }
    }
    let mut changes = Changes::default();
    changes.edit(
        &task.path,
        Edit::replace(t.location.line_span, new_line.clone()),
    );
    changes.delete_description(&task.path, note, t);
    changes.create(&path, &content);
    let warnings = invalid_id_warning(&new_line, task).into_iter().collect();
    Ok(OpOutcome {
        changes: changes.into_vec(),
        task_id: id,
        created_id: None,
        warnings,
    })
}
