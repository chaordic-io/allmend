// SPDX-License-Identifier: AGPL-3.0-or-later
//! Which project a task belongs to (R-3.2.21), through `crate::project`'s resolver.

use super::Index;
use super::record::FileEntry;
use crate::model::Note;
use crate::paths::VaultPath;
use crate::project::{Project, Projects, Walked, is_index};

impl Index {
    /// Recomputes the projects from the `index.md` notes (R-3.1.36). Called when an index note
    /// changes, comes or goes; only those notes are read.
    pub(crate) fn refresh_projects(&mut self) {
        let notes: Vec<Note> = self
            .files
            .values()
            .filter(|e| is_index(&e.path))
            .map(|e| Note {
                path: e.path.clone(),
                title: e.title.clone(),
                id: e.id.clone(),
                note_type: e.note_type.clone(),
                key: e.key.clone(),
                status: e.status.clone(),
                tags: Vec::new(),
                tasks_heading: None,
                title_field: e.title_field.clone(),
            })
            .collect();
        self.projects = Projects::resolve(&notes).0;
    }

    /// The project of the task at `(path, task)`: its `@project(key)` token, else its parent
    /// task's project, else its location's (the shared walk, [`Projects::membership`]). A key
    /// that names no project gives none.
    pub(crate) fn task_project(&self, path: &VaultPath, task: usize) -> Option<&Project> {
        let entry = self.files.get(path)?;
        self.task_project_in(entry, task, || self.projects.project_at(path))
    }

    /// [`Index::task_project`] for task `task` of `entry`, with `location` giving the project
    /// whose folder holds the note, asked only when the task has no `@project` of its own or
    /// from a parent: a caller reading many tasks of one note looks that up once (R-3.2.28).
    pub(crate) fn task_project_in<'s>(
        &'s self,
        entry: &'s FileEntry,
        task: usize,
        location: impl FnOnce() -> Option<&'s Project>,
    ) -> Option<&'s Project> {
        let walked = Projects::walk(task, |i| {
            let t = entry.tasks.get(i)?;
            Some((t.project_token.as_deref(), t.parent))
        })?;
        match walked {
            Walked::Key(key, _) => self.projects.by_key(key),
            Walked::Location => location(),
        }
    }

    /// The project a project rolls up into.
    pub(crate) fn parent_project(&self, project: &Project) -> Option<&Project> {
        project
            .parent
            .as_ref()
            .and_then(|k| self.projects.by_key(k.as_str()))
    }

    /// The project and its ancestors, nearest first.
    pub(crate) fn project_chain<'a>(&'a self, project: Option<&'a Project>) -> Vec<&'a Project> {
        let mut chain: Vec<&Project> = Vec::new();
        let mut next = project;
        while let Some(p) = next {
            if chain.iter().any(|c| c.note == p.note) {
                break;
            }
            chain.push(p);
            next = self.parent_project(p);
        }
        chain
    }
}
