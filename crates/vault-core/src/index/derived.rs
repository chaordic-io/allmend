// SPDX-License-Identifier: AGPL-3.0-or-later
//! Lookup tables derived from the file entries. Each file contributes a set of
//! (table, key, value) facts; adding and removing a file apply the same facts, so the tables
//! after any sequence of upserts equal those of a fresh build (R-3.2.19).

use std::collections::{BTreeMap, BTreeSet};

use super::record::{FileEntry, LinkRecord};
use super::tree::FileTree;
use crate::ids::{NoteId, TaskId};
use crate::model::LinkKind;
use crate::ops::resolve::{Table, keys};
use crate::ops::resolve_relative;
use crate::paths::VaultPath;

/// A full-text document: a note (`None`) or one of its tasks.
pub(crate) type Doc = (VaultPath, Option<usize>);

type Multi<K, V> = BTreeMap<K, BTreeSet<V>>;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Derived {
    pub by_id: Multi<NoteId, VaultPath>,
    /// Folded paths.
    pub by_path: Multi<String, VaultPath>,
    /// Folded file names and stems.
    pub by_name: Multi<String, VaultPath>,
    /// Folded titles.
    pub by_title: Multi<String, VaultPath>,
    pub task_ids: Multi<TaskId, (VaultPath, usize)>,
    /// Each id a `@blocked-by` names (a valid task id), to the tasks naming it: the reverse
    /// edges of the blocker graph (R-3.2.34).
    pub blocked_by: Multi<TaskId, (VaultPath, usize)>,
    /// Link lookup keys (see [`link_key`]) to (source note, link index).
    pub link_keys: Multi<String, (VaultPath, usize)>,
    /// Full-text terms.
    pub terms: Multi<String, Doc>,
    /// The folded words of each heading, to (note, the heading's place among the note's
    /// headings): the suggestion search's headings (R-3.2.24) find theirs as notes find theirs
    /// in [`Derived::terms`], without splitting every heading of the vault on every key.
    pub heading_terms: Multi<String, (VaultPath, usize)>,
    /// Each note's task tree (R-3.2.32).
    pub trees: BTreeMap<VaultPath, FileTree>,
    /// The task counters (R-3.2.38).
    pub counters: super::stats::TaskCounters,
}

fn put<K: Ord, V: Ord>(map: &mut Multi<K, V>, key: K, value: V, insert: bool) {
    if insert {
        map.entry(key).or_default().insert(value);
    } else if let Some(set) = map.get_mut(&key) {
        set.remove(&value);
        if set.is_empty() {
            map.remove(&key);
        }
    }
}

impl Derived {
    /// Adds a file's facts; the tasks of a template (R-3.1.75) or a procedure (R-3.1.77),
    /// `hidden`, contribute none.
    pub fn add(&mut self, e: &FileEntry, hidden: bool) {
        self.apply(e, true, hidden);
    }

    /// Removes the facts [`Derived::add`] added with the same `hidden`.
    pub fn remove(&mut self, e: &FileEntry, hidden: bool) {
        self.apply(e, false, hidden);
    }

    fn apply(&mut self, e: &FileEntry, insert: bool, hidden: bool) {
        let p = &e.path;
        // A template's or a procedure's tasks are no tasks of the vault (R-3.1.75, R-3.1.77):
        // no tree, ids or blockers.
        let tasks = if hidden { &[][..] } else { &e.tasks[..] };
        // Removing works the tree out again from the same tasks, so it uncounts each task as
        // adding counted it (R-3.2.41).
        let tree = FileTree::of(tasks);
        if let Some(id) = &e.id {
            put(&mut self.by_id, id.clone(), p.clone(), insert);
        }
        for table in [Table::Path, Table::Name, Table::Title] {
            let map = match table {
                Table::Path => &mut self.by_path,
                Table::Name => &mut self.by_name,
                Table::Title => &mut self.by_title,
            };
            for key in keys(p, &e.title, table) {
                put(map, key, p.clone(), insert);
            }
        }
        for (i, t) in tasks.iter().enumerate() {
            if let Some(id) = &t.id {
                put(&mut self.task_ids, id.clone(), (p.clone(), i), insert);
            }
            // A task closed with a task above it counts as that one does (R-3.2.41).
            let settled = tree.closer(i).and_then(|c| tasks.get(c));
            let settled = settled.filter(|_| t.status == crate::model::TaskStatus::Open);
            self.counters.apply(settled.unwrap_or(t), insert);
            for blocker in t.blocked_by.iter().filter_map(|v| TaskId::parse(v).ok()) {
                put(&mut self.blocked_by, blocker, (p.clone(), i), insert);
            }
            let text = format!("{}\n{}", t.title, t.description);
            for term in words(&text) {
                put(&mut self.terms, term, (p.clone(), Some(i)), insert);
            }
        }
        for (i, l) in e.links.iter().enumerate() {
            if let Some(key) = link_key(p, l) {
                put(&mut self.link_keys, key, (p.clone(), i), insert);
            }
        }
        let text = format!("{}\n{}", e.title, e.body());
        for term in words(&text) {
            put(&mut self.terms, term, (p.clone(), None), insert);
        }
        for (i, (_, heading)) in e.headings.iter().enumerate() {
            for term in words(heading) {
                put(&mut self.heading_terms, term, (p.clone(), i), insert);
            }
        }
        if insert {
            self.trees.insert(p.clone(), tree);
        } else {
            self.trees.remove(p);
        }
    }
}

pub(crate) use crate::model::fold::fold;

/// The folded words of a text: maximal runs of letters and digits, with the combining marks
/// that belong to them (R-3.2.24). The same split as ranked search's (R-3.2.29), so both find
/// a word alike.
pub(crate) fn words(text: &str) -> BTreeSet<String> {
    crate::search::words::split(text)
        .into_iter()
        .map(|w| w.norm)
        .collect()
}

/// The key a link is filed under for backlinks: `w:<folded target>` for a wiki link,
/// `p:<folded vault path>` for a markdown link (resolved against its note's folder) or a link to
/// the note itself, `t:<id>` for a task link. External links have none. Paths are folded
/// because links resolve ignoring letter case (R-3.2.22).
pub(crate) fn link_key(from: &VaultPath, link: &LinkRecord) -> Option<String> {
    match link.kind {
        LinkKind::External => None,
        LinkKind::Task => Some(format!("t:{}", link.target)),
        _ if link.target.is_empty() => Some(format!("p:{}", fold(from.as_str()))),
        _ if link.markdown => resolve_relative(from.parent().as_ref(), &link.target)
            .map(|p| format!("p:{}", fold(&p))),
        _ => Some(format!("w:{}", fold(link.target.trim()))),
    }
}
