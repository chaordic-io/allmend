// SPDX-License-Identifier: AGPL-3.0-or-later
//! Blockers (R-3.1.70, R-3.2.34): each task's `@blocked-by` ids, resolved through the index's
//! id table, and the reverse edges (the tasks naming an id). Blocked is worked out when asked,
//! one lookup per edge, and never walks the chain, so a cycle of blockers cannot loop.

use serde::{Deserialize, Serialize};

use super::Index;
use super::view::TaskRef;
use crate::ids::TaskId;
use crate::model::TaskStatus;
use crate::paths::VaultPath;

/// A task another task points at, or that points at it: where it is and what it shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkedTask {
    /// Its `@id`, if any.
    pub id: Option<TaskId>,
    /// The note it is in.
    pub path: VaultPath,
    /// Its line, 1-based.
    pub line: u32,
    /// Its title.
    pub title: String,
    /// Its own checkbox (R-3.2.41): a task closed with its tree stays open here.
    pub status: TaskStatus,
    /// Whether it counts as open (R-3.2.41): `false` for a task closed with a task above it,
    /// which is never an open blocker (R-3.2.34). Clients read which blockers are open from this,
    /// never from `status`.
    pub open: bool,
}

/// One `@blocked-by` of a task (R-3.1.70): its value as written (trimmed) and the task it
/// resolves to, `None` for a missing blocker (an invalid id, or no task of the vault has it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blocker {
    /// The value as written, trimmed.
    pub id: String,
    /// The task it names, the first in path order with that `@id` (R-3.2.22).
    pub task: Option<LinkedTask>,
}

impl Index {
    /// The task an `@blocked-by` value names: the first in path order with that `@id`
    /// (R-3.1.70, R-3.2.22); `None` for an invalid id or one no task has.
    #[must_use]
    pub fn resolve_blocker(&self, value: &str) -> Option<TaskRef<'_>> {
        self.task_by_id(&TaskId::parse(value.trim()).ok()?)
    }
}

impl TaskRef<'_> {
    /// Whether the task is blocked (R-3.2.34): open, with at least one `@blocked-by` that
    /// resolves to an open task. One lookup per blocker.
    #[must_use]
    pub fn is_blocked(&self) -> bool {
        self.status_open()
            && self.blocker_values().iter().any(|v| {
                self.index()
                    .resolve_blocker(v)
                    .is_some_and(|b| b.status_open())
            })
    }

    /// Every `@blocked-by`, each once in written order, resolved (R-3.2.34).
    #[must_use]
    pub fn blockers(&self) -> Vec<Blocker> {
        self.blocker_values()
            .iter()
            .map(|v| Blocker {
                id: v.clone(),
                task: self.index().resolve_blocker(v).map(|t| t.linked()),
            })
            .collect()
    }

    /// The tasks whose `@blocked-by` resolves to this one, in path and line order (R-3.2.34):
    /// none when it has no `@id`, or when another task earlier in path order has the same id
    /// (the id resolves to that one, R-3.2.22). [`TaskRef::blocks`] and
    /// [`TaskRef::is_blocking`] both read it, so they never disagree.
    fn waiting(&self) -> impl Iterator<Item = TaskRef<'_>> {
        let index = self.index();
        let edges = self.id().and_then(|id| {
            let is_target = index.task_by_id(id).is_some_and(|t| {
                t.note_path() == self.note_path() && t.position() == self.position()
            });
            is_target
                .then(|| index.derived.blocked_by.get(id))
                .flatten()
        });
        edges
            .into_iter()
            .flatten()
            .filter_map(move |(p, i)| index.task(p, *i))
    }

    /// The tasks whose `@blocked-by` resolves to this one, in path and line order (R-3.2.34):
    /// none when it has no `@id`, or when another task earlier in path order has the same id
    /// (the id resolves to that one).
    #[must_use]
    pub fn blocks(&self) -> Vec<LinkedTask> {
        self.waiting().map(|t| t.linked()).collect()
    }

    /// Whether an open task waits on this one (R-3.2.34): one of [`TaskRef::blocks`] is open.
    /// Completing it then asks for an Outcome (R-3.6.71).
    #[must_use]
    pub fn is_blocking(&self) -> bool {
        self.waiting().any(|t| t.status_open())
    }

    /// This task as another one's blocker or blocked task.
    #[must_use]
    pub fn linked(&self) -> LinkedTask {
        LinkedTask {
            id: self.id().cloned(),
            path: self.note_path().clone(),
            line: self.line(),
            title: self.title_text().to_owned(),
            status: self.checkbox(),
            open: self.status_open(),
        }
    }
}
