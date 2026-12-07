// SPDX-License-Identifier: AGPL-3.0-or-later
//! Projects as marked folders (R-3.1.36): the folder a new project goes in (R-3.3.58,
//! R-3.6.43) and marking or unmarking a folder (R-3.10.22), each one change through history
//! as the given actor, so it can be undone
//! (docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md).

use super::api::ApplyResult;
use super::files::{folder_arg, is_under};
use super::{ApiError, Session};
use crate::history::Actor;
use crate::ops::{self, TaskRef};
use crate::paths::VaultPath;
use crate::project::ProjectStatus;
use crate::query::{Expr, ProjectSpec, Term};

impl Session {
    /// The folder a project can be made in or be (`""` or `/`: the vault's root, `None`): not a
    /// hidden folder, and not the views or the attachments folder or a folder inside them
    /// (R-3.10.22; inside them *assumed 2026-11-28, not confirmed*), whose notes have their own
    /// meaning.
    ///
    /// # Errors
    /// `invalid` for such a folder or a path that is not a folder.
    pub fn project_folder(&self, folder: &str) -> Result<Option<VaultPath>, ApiError> {
        let Some(path) = folder_arg(folder)? else {
            return Ok(None);
        };
        let views = VaultPath::new(&self.index.config().views_dir).ok();
        let attachments = &self.vault.config().attachments;
        if views
            .iter()
            .chain([attachments])
            .any(|f| is_under(&path, f) || &path == f)
        {
            return Err(ApiError::invalid(format!(
                "`{path}` is in the views or attachments folder, which hold no projects"
            )));
        }
        Ok(Some(path))
    }

    /// A folder to mark or unmark (R-3.10.22): a [`Session::project_folder`] other than the
    /// vault's root.
    ///
    /// # Errors
    /// `invalid` for the root and as [`Session::project_folder`].
    fn markable_folder(&self, folder: &str) -> Result<VaultPath, ApiError> {
        self.project_folder(folder)?
            .ok_or_else(|| ApiError::invalid("the vault's root cannot be a project"))
    }

    /// Makes `folder` a project as `actor` (R-3.10.22, [`ops::mark_project`]): `type: project`
    /// in its `index.md`, which is created when missing (`created`).
    ///
    /// # Errors
    /// `invalid` for the root, a hidden, views or attachments folder, a project already, or an
    /// `index.md` whose `type:` names something else; `notFound` for a folder that does not
    /// exist; storage errors.
    pub(crate) fn mark_project(
        &mut self,
        folder: &str,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let folder = self.markable_folder(folder)?;
        // The folder holds a file the session knows, or is an empty folder (it cannot be
        // hidden, `markable_folder`, so hidden folders such as `.git/` are not walked), or,
        // asked of storage only when neither says so, holds a file not read in yet.
        let inside = |p: &VaultPath| is_under(p, &folder);
        let exists = self.notes.keys().chain(self.files.paths()).any(inside)
            || self.vault.fs().shown_empty_folders()?.contains(&folder)
            || self.listing()?.files.iter().any(inside);
        if !exists {
            return Err(ApiError::not_found(format!("no folder `{folder}`")));
        }
        let applied = self.run(&|s, _| ops::mark_project(s, &folder), actor, result)?;
        result.created = super::files::created_path(&applied);
        Ok(())
    }

    /// Makes the project `folder` a plain folder again as `actor` (R-3.10.22,
    /// [`ops::unmark_project`]): its `type: project` line goes, the note stays.
    ///
    /// # Errors
    /// `invalid` for the root, a hidden, views or attachments folder, or a folder that is no
    /// project; storage errors.
    pub(crate) fn unmark_project(
        &mut self,
        folder: &str,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let folder = self.markable_folder(folder)?;
        self.run(&|s, _| ops::unmark_project(s, &folder), actor, result)?;
        Ok(())
    }

    /// The project `name` names (R-3.3.58's `project status`): by key, by its folder's path, else
    /// by title, folder name or key ignoring case and accents (R-3.7.15); `None` when none does.
    #[must_use]
    pub fn find_project(&self, name: &str) -> Option<super::api::ProjectSummary> {
        let folder = name.trim_matches('/');
        let all = self.list_projects();
        let key = all
            .iter()
            .position(|p| p.key == name)
            .or_else(|| all.iter().position(|p| p.folder == folder))
            .or_else(|| {
                let (key, _) = self.project_named(name)?;
                all.iter().position(|p| p.key == key)
            })?;
        all.into_iter().nth(key)
    }

    /// Sets the project `folder`'s status as `actor` (R-3.1.67, [`ops::set_project_status`]);
    /// with `complete_open`, every open task of the project's list (`project:<key>`, sub-projects
    /// included, R-3.10.5) is completed first, each its own change, as R-3.1.46 completes.
    ///
    /// # Errors
    /// `invalid` for a folder that is no project (and as [`Session::project_folder`]); storage
    /// errors.
    pub(crate) fn set_project_status(
        &mut self,
        folder: &str,
        status: ProjectStatus,
        complete_open: bool,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let folder = self.markable_folder(folder)?;
        let key = self
            .index
            .projects_resolved()
            .list
            .iter()
            .find(|p| p.folder.case_key() == folder.case_key())
            .map(|p| p.key.as_str().to_owned())
            .ok_or_else(|| ApiError::invalid(format!("`{folder}` is not a project")))?;
        if complete_open {
            let now = self.now_zoned();
            let zone = now.time_zone().clone();
            let stamp = self.completion_stamp();
            let query = crate::query::Query {
                filter: Some(Expr::Term(Term::Project(ProjectSpec::Named(key)))),
                sort: Vec::new(),
                group: None,
            }
            .resolve_dates(now.date(), self.vault.config().week_start);
            let mut open: Vec<TaskRef> = self
                .index
                .query(&query, "", &zone)
                .into_iter()
                .map(|h| TaskRef {
                    path: h.path,
                    index: h.task,
                })
                .collect();
            // Last first: a next instance goes in above its task (R-3.1.47), so the tasks
            // before it keep their places.
            open.sort_by(|a, b| (&b.path, b.index).cmp(&(&a.path, a.index)));
            // An agent completes only tasks it holds, once they are ready (R-3.3.79): every
            // one is checked before the first is written, and again in its own write.
            let gate = self.agent_completion(actor, &open);
            if let Some(gate) = &gate {
                let set =
                    ops::NoteSet::from_refs(self.notes.values(), self.vault.config().inbox.clone());
                for at in &open {
                    gate.check(&set, at)?;
                }
            }
            for at in open {
                self.run_on(
                    &at,
                    &|s, g| {
                        if let Some(gate) = &gate {
                            gate.check(s, &at)?;
                        }
                        ops::complete(s, &at, &stamp, &zone, None, g)
                    },
                    actor,
                    result,
                )?;
            }
        }
        self.run(
            &|s, _| ops::set_project_status(s, &folder, status),
            actor,
            result,
        )?;
        Ok(())
    }
}
