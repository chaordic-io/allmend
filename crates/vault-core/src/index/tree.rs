// SPDX-License-Identifier: AGPL-3.0-or-later
//! Each note's task tree (R-3.2.32): a task's depth, its direct subtasks and how many of them are
//! closed, worked out once when the note is indexed, so a list of thousands of deeply nested tasks
//! reads each task's place in constant time instead of walking its parents and subtasks. It also
//! knows, per task, the nearest done or cancelled task above it, which closes it with itself
//! (R-3.2.41).

use serde::{Deserialize, Serialize};

use super::record::TaskRecord;
use crate::ids::TaskId;
use crate::model::TaskStatus;

/// The task tree of one note, by task position.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct FileTree {
    depth: Vec<u32>,
    children: Vec<Vec<usize>>,
    closed: Vec<u32>,
    /// The nearest done or cancelled task above each task (its parent, its parent's parent, …).
    closer: Vec<Option<usize>>,
    /// The top-level task of each task's tree (itself for a top-level task).
    root: Vec<usize>,
}

impl FileTree {
    /// The tree of a note's tasks, in one pass: a parent always comes before its subtasks (the
    /// index's records and its cache guarantee it).
    pub fn of(tasks: &[TaskRecord]) -> Self {
        let n = tasks.len();
        let mut tree = Self {
            depth: vec![0; n],
            children: vec![Vec::new(); n],
            closed: vec![0; n],
            closer: vec![None; n],
            root: (0..n).collect(),
        };
        for (i, t) in tasks.iter().enumerate() {
            let Some(p) = t.parent.filter(|&p| p < i) else {
                continue;
            };
            tree.depth[i] = tree.depth[p].saturating_add(1);
            tree.root[i] = tree.root[p];
            tree.children[p].push(i);
            if t.status != TaskStatus::Open {
                tree.closed[p] = tree.closed[p].saturating_add(1);
            }
            tree.closer[i] = if tasks[p].status == TaskStatus::Open {
                tree.closer[p]
            } else {
                Some(p)
            };
        }
        tree
    }

    /// How many tasks the task is nested under: 0 for a top-level task.
    pub fn depth(&self, position: usize) -> u32 {
        self.depth.get(position).copied().unwrap_or(0)
    }

    /// The task's direct subtasks, in file order.
    pub fn children(&self, position: usize) -> &[usize] {
        self.children.get(position).map_or(&[], Vec::as_slice)
    }

    /// The nearest done or cancelled task above the task, by position: the one that closes it
    /// with itself (R-3.2.41); `None` when every task above it is open, or it is at the top.
    pub fn closer(&self, position: usize) -> Option<usize> {
        self.closer.get(position).copied().flatten()
    }

    /// The top-level task of the task's tree, by position: itself for a top-level task. A list's
    /// status choice goes by its status (R-3.2.41, R-3.10.18).
    pub fn root(&self, position: usize) -> usize {
        self.root.get(position).copied().unwrap_or(position)
    }

    /// How many of the task's direct subtasks are closed, of how many; `None` without subtasks.
    pub fn progress(&self, position: usize) -> Option<Progress> {
        let total = u32::try_from(self.children(position).len()).unwrap_or(u32::MAX);
        (total > 0).then(|| Progress {
            done: self.closed.get(position).copied().unwrap_or(0),
            total,
        })
    }
}

/// A parent task's progress (R-3.2.32): how many of its direct subtasks are closed (done or
/// cancelled), of how many.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    /// Direct subtasks that are done or cancelled.
    pub done: u32,
    /// Direct subtasks.
    pub total: u32,
}

/// A task next to another in its note's tree (R-3.2.32): its parent, or one of its subtasks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelatedTask {
    /// Its line, 1-based, in the same note.
    pub line: u32,
    /// `@id`, if any.
    pub id: Option<TaskId>,
    /// The title.
    pub title: String,
    /// The status.
    pub status: TaskStatus,
}

/// A note of tasks nested as each pair's first value says (at most one deeper than the task
/// before), with the status its second gives (0 open, 1 done, 2 cancelled), each with an `@id`
/// when `ids`: the trees the property tests of R-3.2.41 draw.
#[cfg(test)]
pub(crate) fn nested_note(tasks: &[(usize, u8)], ids: bool) -> String {
    use std::fmt::Write as _;
    let mut text = String::from("# N\n");
    let mut depth = 0usize;
    for (i, (d, mark)) in tasks.iter().enumerate() {
        depth = if i == 0 { 0 } else { (*d).min(depth + 1) };
        let (box_, token) = match mark {
            1 => ("x", " @done(2026-11-20)"),
            2 => ("-", " @cancelled(2026-11-20)"),
            _ => (" ", ""),
        };
        let id = if ids {
            format!(" @id(t-{i:04})")
        } else {
            String::new()
        };
        let _ = writeln!(text, "{}- [{box_}] T{i}{token}{id}", "  ".repeat(depth));
    }
    text
}
