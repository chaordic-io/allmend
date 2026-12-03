// SPDX-License-Identifier: AGPL-3.0-or-later
//! Writing a task's `Context:` list (R-3.1.72, R-3.10.34; docs/proposals/context-packs.md §3.3)
//! and "Give this to an agent" (R-3.6.85): the list, an assignee and the task's `@id` in one
//! change of the note.

use super::task::update_task;
use super::{FieldChange, FileChange, NoteSet, OpError, OpOutcome, TaskRef};
use crate::ids::IdGen;
use crate::model::KnownKey;
use crate::model::fold::eq_folded;
use crate::paths::VaultPath;

/// Edits the task's context list (R-3.1.72) as "Give this to an agent" and "Edit context" do
/// (R-3.6.85): every bullet the list has stays as written, unless an entry of `remove` names it
/// ([`names`]); each entry of `add` (made an entry as [`given_entries`] says) that names no
/// bullet left is appended, then each text of `add_text` (a note for the agent, a bullet without
/// a link written as given, R-3.10.34) that no bullet has as its text. With `assign` it adds that assignee (`agent:<name>`, a handle) to
/// its `@assign` unless it is there in any letter case; the task gets an `@id` when anything is
/// written, and always with `assign` (so Give can name it in the ready prompt). Only the list's
/// lines and the task's line change, in one change of the note. Nothing to change writes nothing.
///
/// A bullet the person never saw (one without a link, a link that resolves to nothing) is not
/// in what the app sends, so it cannot be lost: only `remove` takes a bullet out (decision
/// 2026-11-30-give-and-edit-context-send-what-to-add-and-remove).
///
/// # Errors
/// [`OpError::InvalidContext`] for an entry that cannot be an item or a list that would not read
/// back; a missing task; an assignee that cannot be written on the line.
pub fn set_context(
    set: &NoteSet<'_>,
    task: &TaskRef,
    add: &[String],
    add_text: &[String],
    remove: &[String],
    assign: Option<&str>,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let (note, t) = set.task(task)?;
    let mut entries = edited_entries(set, task, add, remove);
    // Text for the agent (R-3.6.85 "Add a note for the agent"): a bullet written as given, once.
    let texts = text_entries(add_text)?;
    appended(&mut entries, &texts);
    let edit = note
        .context_edit_with_text(task.index, &entries, &texts)
        .map_err(OpError::InvalidContext)?;
    let changes: Vec<FieldChange> = assign
        .map(str::trim)
        .filter(|who| !who.is_empty())
        .filter(|who| !t.assignees().iter().any(|a| eq_folded(a, who)))
        .map(|who| FieldChange::Add {
            key: KnownKey::Assign.as_str().to_owned(),
            value: Some(who.to_owned()),
        })
        .into_iter()
        .collect();
    // Give ends with a task an agent can be pointed at (R-3.6.85): with an assignee, a task
    // without an `@id` gets one even when the list and the assignee are as they were.
    let needs_id = assign.is_some_and(|who| !who.trim().is_empty()) && t.id().is_none();
    if edit.is_none() && changes.is_empty() && !needs_id {
        return Ok(OpOutcome {
            task_id: t.id(),
            ..OpOutcome::default()
        });
    }
    let out = update_task(set, task, &changes, id_gen)?;
    match edit {
        Some(edit) => Ok(joined(out, task, edit)),
        None => Ok(out),
    }
}

/// What a list becomes with an edit (R-3.3.90, [`context_change`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextChange {
    /// The entries it becomes.
    pub entries: Vec<String>,
    /// Each entry of `remove` that names no bullet of the list, as given.
    pub unmatched: Vec<String>,
}

/// What the task's list becomes with `add` and `remove`, matched as [`set_context`] matches
/// them, without writing: the CLI's `edit --context`/`--uncontext` (vault-cli#5), so the app
/// and the CLI take off and keep the same bullets.
#[must_use]
pub fn context_change(
    set: &NoteSet<'_>,
    task: &TaskRef,
    add: &[String],
    remove: &[String],
) -> ContextChange {
    let (entries, unmatched) = edited(set, task, add, remove);
    ContextChange { entries, unmatched }
}

/// The entries the task's list becomes with `add` and `remove` ([`set_context`]): its bullets as
/// written, in order, without those an entry of `remove` names; then each entry of `add` that
/// names none of them.
fn edited_entries(
    set: &NoteSet<'_>,
    task: &TaskRef,
    add: &[String],
    remove: &[String],
) -> Vec<String> {
    edited(set, task, add, remove).0
}

/// [`edited_entries`], and each entry of `remove` that names no bullet.
fn edited(
    set: &NoteSet<'_>,
    task: &TaskRef,
    add: &[String],
    remove: &[String],
) -> (Vec<String>, Vec<String>) {
    let Some(note) = set.get(&task.path) else {
        return (Vec::new(), Vec::new());
    };
    let items = note.context(task.index).map_or_default(|l| l.items);
    let remove: Vec<&str> = remove
        .iter()
        .map(|r| r.trim())
        .filter(|r| !r.is_empty())
        .collect();
    let unmatched = remove
        .iter()
        .filter(|r| !items.iter().any(|i| names(set, task, r, i)))
        .map(|r| (*r).to_owned())
        .collect();
    let kept: Vec<&crate::format::ContextItem> = items
        .iter()
        .filter(|i| !remove.iter().any(|r| names(set, task, r, i)))
        .collect();
    let mut out: Vec<String> = kept.iter().map(|i| i.entry.clone()).collect();
    for e in given_entries(note, task.index, add) {
        if !kept.iter().any(|i| names(set, task, &e, i)) {
            out.push(e);
        }
    }
    (out, unmatched)
}

/// Whether `given` (a link, a task id or a note name, as the app, the CLI or MCP give one) names
/// the bullet `item` of the task's list: a bullet without a link only by its text exactly as
/// written (`[[Budget]]` is not a bullet `Budget`, delta2#1); one with a link when the given
/// entry's link has the same key ([`crate::format::link_key`]) or resolves from the task's note
/// to the same note (or file path) with the same heading.
fn names(
    set: &NoteSet<'_>,
    task: &TaskRef,
    given: &str,
    item: &crate::format::ContextItem,
) -> bool {
    use crate::format::{context_entry, entry_link, link_key};
    let Some(link) = &item.link else {
        return given.trim() == item.entry;
    };
    let Some(g) = entry_link(&context_entry(given)) else {
        return false;
    };
    if link_key(&g) == link_key(link) {
        return true;
    }
    let resolved = resolved_key(set, &task.path, &g);
    resolved.is_some() && resolved_key(set, &task.path, link) == resolved
}

/// `out` (an operation on the task's line, as `update_task` makes) with the task's context list
/// replaced by `links`, the whole list (each made an entry as [`given_entries`] says, a bullet
/// left out removed), when given, then each text of `add_text` (a summary, a note for whoever
/// works on the task, written as [`crate::format::context_text`] says) that no bullet has as its
/// text appended as a bullet without a link, in the same change of its note (R-3.1.72,
/// R-3.3.89: MCP `update_task`'s `context` and `context_add_text`, which the CLI's
/// `--context`/`--uncontext` and `--context-text` give). The list is read from the note as `set`
/// has it: `out`'s own edits are on the task's line only. Neither given leaves `out` as it is.
///
/// # Errors
/// [`OpError::InvalidContext`] as [`set_context`]; a missing task.
pub fn with_context(
    set: &NoteSet<'_>,
    task: &TaskRef,
    out: OpOutcome,
    links: Option<&[String]>,
    add_text: &[String],
) -> Result<OpOutcome, OpError> {
    let (note, _) = set.task(task)?;
    let texts = text_entries(add_text)?;
    let mut entries = match links {
        Some(links) => kept_as_written(set, task, &given_entries(note, task.index, links)),
        None if texts.is_empty() => return Ok(out),
        None => note.context(task.index).map_or_default(|l| l.entries()),
    };
    appended(&mut entries, &texts);
    match note
        .context_edit_with_text(task.index, &entries, &texts)
        .map_err(OpError::InvalidContext)?
    {
        Some(edit) => Ok(joined(out, task, edit)),
        None => Ok(out),
    }
}

/// The entries a list of links, ids and names given by the app, the CLI or MCP is written as
/// (R-3.1.72): blank ones left out; one that is exactly, as written, a bullet without a link the
/// task's list has is that bullet, kept as written; every other one made an entry by
/// [`crate::format::context_entry`] (so `[[Budget]]` is a link even when a bullet `Budget` is
/// there: review question delta2#1, assumed 2026-11-30); each link once (the first spelling).
fn given_entries(note: &crate::format::ParsedNote, index: usize, links: &[String]) -> Vec<String> {
    use crate::format::context_entries_with;
    let unlinked: Vec<String> = note.context(index).map_or_default(|l| {
        l.items
            .into_iter()
            .filter(|i| i.link.is_none())
            .map(|i| i.entry)
            .collect()
    });
    let mut out: Vec<String> = Vec::new();
    for raw in links {
        let raw = raw.trim();
        if raw.is_empty() {
            continue;
        }
        if unlinked.iter().any(|u| u == raw) {
            if !out.iter().any(|o| o == raw) {
                out.push(raw.to_owned());
            }
        } else {
            out = context_entries_with(&out, &[raw.to_owned()], &[]);
        }
    }
    out
}

/// The texts of `add_text` as their bullets are written ([`crate::format::context_text`]),
/// blank ones left out, each once.
fn text_entries(add_text: &[String]) -> Result<Vec<String>, OpError> {
    let mut out: Vec<String> = Vec::new();
    for raw in add_text {
        if let Some(t) = crate::format::context_text(raw).map_err(OpError::InvalidContext)?
            && !out.contains(&t)
        {
            out.push(t);
        }
    }
    Ok(out)
}

/// `entries` with each of `texts` that is not one of them appended (a text the list has as a
/// bullet is not written again).
fn appended(entries: &mut Vec<String>, texts: &[String]) {
    for t in texts {
        if !entries.contains(t) {
            entries.push(t.clone());
        }
    }
}

/// `out` with `edit` joined to its edits of the task's note.
fn joined(mut out: OpOutcome, task: &TaskRef, edit: crate::format::Edit) -> OpOutcome {
    let existing = out.changes.iter_mut().find_map(|c| match c {
        FileChange::Edit { path, edits } if *path == task.path => Some(edits),
        _ => None,
    });
    if let Some(edits) = existing {
        edits.push(edit);
    } else {
        out.changes.push(FileChange::Edit {
            path: task.path.clone(),
            edits: vec![edit],
        });
        out.changes.sort_by(|a, b| a.path().cmp(b.path()));
    }
    out
}

/// `entries` with each one that names what an item of the task's list already names replaced by
/// that item as written (its spelling and its ` — why` kept, R-3.1.72 "Minimal writes"), so a
/// list given back as bare links rewrites nothing the person wrote. An entry names what an item
/// names when their links have the same key ([`crate::format::link_key`]), or resolve from the
/// task's note to the same note (or the same file path) with the same heading, however each was
/// written (`[[Budget 2027]]` and `[[Plans/Budget 2027]]`); an entry without a link is the
/// bullet it is exactly ([`given_entries`]). Each entry takes the unused item with its own link
/// key first, else the first unused item it names; one that names only items earlier entries
/// took is dropped, so each item is written once and no bullet given back loses its line.
fn kept_as_written(set: &NoteSet<'_>, task: &TaskRef, entries: &[String]) -> Vec<String> {
    let Some(note) = set.get(&task.path) else {
        return entries.to_vec();
    };
    let Some(list) = note.context(task.index) else {
        return entries.to_vec();
    };
    // An item matched by an earlier entry is not written again: two spellings of one note
    // (`[[Budget 2027]]` and `[[Plans/Budget 2027]]`) are one bullet (R-3.1.72, each link once).
    let mut used = vec![false; list.items.len()];
    entries
        .iter()
        .filter_map(|e| {
            if crate::format::entry_link(e).is_none() {
                return Some(e.clone());
            }
            // Only an exact match keeps a bullet without a link, and `given_entries` made it
            // already: `[[Budget]]` of a bullet `Budget` is a new link, not that bullet (delta2#1).
            let same = |i: &crate::format::ContextItem| i.link.is_some() && names(set, task, e, i);
            // Each bullet given back keeps its own line: the unused item with the same link key
            // first, then the first unused one it names. `[[Budget#Missing]]` of a note without
            // that heading names `[[Budget]]`'s note too, and must not take that bullet's place
            // and lose its own (E-Never lose an edit).
            let key = crate::format::entry_link(e).map(|l| crate::format::link_key(&l));
            let unused = |n: &usize| !used[*n];
            let own = (0..list.items.len()).filter(unused).find(|&n| {
                list.items[n]
                    .link
                    .as_ref()
                    .is_some_and(|l| Some(crate::format::link_key(l)) == key)
            });
            let pick = own.or_else(|| {
                (0..list.items.len())
                    .filter(unused)
                    .find(|&n| same(&list.items[n]))
            });
            match pick {
                Some(n) => {
                    used[n] = true;
                    Some(list.items[n].entry.clone())
                }
                None if list.items.iter().any(same) => None,
                None => Some(e.clone()),
            }
        })
        .collect()
}

/// What a link written in the note `from` names, resolved: the note it resolves to (else, for a
/// file, its folded path: a markdown destination relative to `from`'s folder, a wiki target with
/// a folder as written) and its heading folded (none when the note has no such heading); `None` for a task link (its key is its id) or one
/// that names nothing found.
fn resolved_key(
    set: &NoteSet<'_>,
    from: &VaultPath,
    link: &crate::model::Link,
) -> Option<(String, String)> {
    use crate::model::fold::fold;
    use crate::model::{LinkKind, LinkSyntax};
    if matches!(link.kind, LinkKind::Task | LinkKind::External) || link.target.trim().is_empty() {
        return None;
    }
    let heading = link.heading.as_deref().map_or_default(|h| fold(h.trim()));
    if let Some(n) = set.resolve_link(from, link) {
        // A heading the note doesn't have names the whole note, as the pack reads the link
        // (R-3.10.34), so removing that item takes off the bullet that brought it.
        let has = link.heading.as_deref().is_some_and(|h| n.has_heading(h));
        let heading = if has { heading } else { String::new() };
        return Some((n.path.as_str().to_owned(), heading));
    }
    let path = match link.syntax {
        LinkSyntax::Markdown => {
            super::links::resolve_relative(from.parent().as_ref(), &link.target)?
        }
        LinkSyntax::Wiki if link.target.contains('/') => link.target.trim().to_owned(),
        LinkSyntax::Wiki => return None,
    };
    Some((format!("file:{}", fold(&path)), heading))
}
