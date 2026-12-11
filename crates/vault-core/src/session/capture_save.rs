// SPDX-License-Identifier: AGPL-3.0-or-later
//! Saving quick capture (R-3.7.15, R-3.10.8): the `#Name` project, the list's defaults, and new
//! projects made on the way (R-3.3.58).

use super::api::{ApplyResult, CapturePreview, CaptureRequest, CaptureResult, TaskDefaults};
use super::{ApiError, Session};
use crate::capture::{DateOrder, Field};
use crate::history::{Actor, ChangeId};
use crate::model::Span;
use crate::model::fold::eq_loose;
use crate::ops::{self, NewTask, OpError, Target};
use crate::paths::VaultPath;

/// A capture ready to be written: the task, where it goes, and what preparing it wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedCapture {
    /// The task.
    pub task: NewTask,
    /// Where it goes.
    pub target: Target,
    /// The key of the project its `#Name` created, if it did.
    pub created_project: Option<String>,
    /// The history changes creating that project made.
    pub changes: Vec<ChangeId>,
}

impl Session {
    /// The project named `name` (R-3.7.15): its title, folder name or key, ignoring case and
    /// accents, first in path order.
    pub(crate) fn project_named(&self, name: &str) -> Option<(String, VaultPath)> {
        self.index
            .projects_resolved()
            .by_name(name)
            .map(|p| (p.key.as_str().to_owned(), p.note.clone()))
    }

    /// Fills in a capture's `#Name` project: whether it exists, and its key (R-3.7.15).
    pub(crate) fn resolve_capture_project(&self, preview: &mut CapturePreview) {
        if let Some(p) = &mut preview.project {
            let found = self.project_named(&p.name);
            p.exists = found.is_some();
            p.key = found.map(|(key, _)| key);
        }
    }

    /// Creates the project `name` in `folder` (`""`: the vault's root; R-3.3.58):
    /// `<folder>/<name>/index.md` marked `type: project` and titled `# <name>`. Returns its
    /// `index.md` and its key.
    ///
    /// # Errors
    /// `invalid` when a project of that name exists or a note is in its folder already, the
    /// name is not one non-empty line, the folder cannot hold a project
    /// ([`Session::project_folder`]), or, where storage folds case, it is another spelling of
    /// a folder holding files ([`Session::check_folder_spelling`]); storage errors.
    pub(crate) fn create_project_named(
        &mut self,
        name: &str,
        folder: &str,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(VaultPath, String), ApiError> {
        let folder = self.project_folder(folder)?;
        let plan = self
            .plan_new_project(name, folder.as_ref())
            .map_err(refusal)?;
        if let Some(parent) = plan.path.parent() {
            self.check_folder_spelling(&parent)?;
        }
        // A note written into its folder meanwhile: refused like a taken name.
        self.run(&|s, _| ops::create_project(s, &plan), actor, result)
            .map_err(|e| match e.code {
                "conflict" => ApiError::invalid(e.message),
                _ => e,
            })?;
        result.created = Some(plan.path.clone());
        let key = self
            .index
            .projects_resolved()
            .list
            .iter()
            .find(|p| p.note == plan.path)
            .map_or(plan.key, |p| p.key.as_str().to_owned());
        Ok((plan.path, key))
    }

    /// The project [`Session::create_project_named`] would create for `name` in `folder`
    /// (R-3.3.58).
    fn plan_new_project(
        &self,
        name: &str,
        folder: Option<&VaultPath>,
    ) -> Result<ops::NewProject, OpError> {
        let set = ops::NoteSet::from_refs(self.notes.values(), self.vault.config().inbox.clone());
        ops::plan_project(&set, name, None, folder)
    }

    /// Whether a capture's `>target` names the project its `#name` is about to create, as
    /// [`crate::project::Projects::by_name`] will once it exists (R-3.7.15): its title, its
    /// folder's portable name or its planned key, ignoring case and accents.
    fn names_planned_project(&self, name: &str, folder: Option<&VaultPath>, target: &str) -> bool {
        let plan = self.plan_new_project(name, folder).ok();
        let folder = plan.as_ref().and_then(|p| p.path.parent());
        crate::project::is_named(
            target,
            name.trim(),
            folder.as_ref().map(VaultPath::file_name),
            plan.as_ref().map(|p| p.key.as_str()),
        )
    }

    /// A repeat's first due date found from today gives way to the list's day (R-3.7.8), in local
    /// time, before the times are stored: without a time the list's due default takes its place;
    /// a typed time joins the list's day ("stand-up daily 9am" in Saturday's list is due Saturday
    /// at 09:00), except a time already past on a list whose day is today: there the date found
    /// from today stands (the rule's next day), so the new task is not overdue at once (R-3.7.5;
    /// review questions vault-core-session#1, #2).
    fn list_day_for_first_due(
        &self,
        task: &mut NewTask,
        preview: &CapturePreview,
        defaults: &TaskDefaults,
    ) {
        let Some(day) = defaults.due else { return };
        if !preview.due_from_today {
            return;
        }
        let time = task
            .tokens
            .iter()
            .find(|(k, _)| k == "due")
            .and_then(|(_, v)| Some(v.as_deref()?.split_once('T')?.1.to_owned()));
        // On a list whose day is today, a time already past keeps the date found from today (the
        // rule's next day); a time still to come joins today, as on any other list's day.
        let passed_today = |time: &str| {
            day == self.today()
                && format!("{day}T{time}")
                    .parse::<jiff::civil::DateTime>()
                    .is_ok_and(|at| at < self.now())
        };
        match time {
            Some(time) if passed_today(&time) => {}
            Some(time) => {
                task.tokens.retain(|(k, _)| k != "due");
                task.tokens
                    .push(("due".to_owned(), Some(format!("{day}T{time}"))));
            }
            None => task.tokens.retain(|(k, _)| k != "due"),
        }
    }

    /// The task the capture `preview` of `text` saves as, its times stored and the list's
    /// `defaults` added (R-3.7.14, R-3.10.8).
    fn captured_task(
        &self,
        preview: &CapturePreview,
        text: &str,
        defaults: &TaskDefaults,
    ) -> Result<NewTask, ApiError> {
        let mut task = preview.to_new_task(text);
        self.list_day_for_first_due(&mut task, preview, defaults);
        self.store_times(&mut task);
        apply_defaults(&mut task, defaults, &self.vault.config().statuses())?;
        Ok(task)
    }

    /// The task a capture `request` stands for and where it goes (R-3.7.15, R-3.10.8), creating
    /// the project a new `#Name` names in its `project_folder` (`""`: the vault's root;
    /// R-3.6.43), as `actor`; its `vault` is not checked here. What was typed wins over its
    /// `defaults`: a typed
    /// date, priority or `#Name`; the list's project is used only when neither `#Name` nor
    /// `>Name` was typed. With `>Name` and `#Name`, the task goes to the `>` target with a
    /// `@project` token for the `#` project.
    ///
    /// # Errors
    /// `invalid` for a locale with no grammar or a bad default; `notFound` for an unknown
    /// target or default project; storage errors.
    pub fn prepare_capture(
        &mut self,
        request: &CaptureRequest,
        actor: &Actor,
    ) -> Result<PreparedCapture, ApiError> {
        let text = request.text.as_str();
        let project_folder = request.project_folder.as_str();
        if let Some(parent) = &request.parent {
            // A subtask (R-3.6.158): it goes under its parent whatever was typed.
            let parent = self.locate(parent)?;
            let preview = self.capture_preview_in_place(
                text,
                &request.ignored,
                &request.locale,
                request.date_order,
            )?;
            let mut defaults = request.defaults.clone().unwrap_or_default();
            defaults.project = None;
            let task = self.captured_task(&preview, text, &defaults)?;
            return Ok(PreparedCapture {
                task,
                target: Target::Under { parent },
                created_project: None,
                changes: Vec::new(),
            });
        }
        let preview =
            self.capture_preview(text, &request.ignored, &request.locale, request.date_order)?;
        let defaults = request.defaults.clone().unwrap_or_default();
        let mut task = self.captured_task(&preview, text, &defaults)?;
        // Every lookup that can fail runs before a new project is written, so a refused capture
        // leaves nothing behind. A `>Name` naming the project this `#Name` creates is looked up
        // once that project exists.
        let new_project = preview
            .project
            .as_ref()
            .filter(|p| p.key.is_none())
            .map(|p| p.name.as_str());
        let folder = match new_project {
            Some(_) => self.project_folder(project_folder)?,
            None => None,
        };
        let typed_target = match &preview.target {
            Some(name)
                if !new_project
                    .is_some_and(|p| self.names_planned_project(p, folder.as_ref(), name)) =>
            {
                Some(self.capture_target(name)?)
            }
            _ => None,
        };
        let mut result = ApplyResult::default();
        let mut created_project = None;
        let project = match preview.project.as_ref().map(|p| (&p.name, &p.key)) {
            Some((_, Some(key))) => Some(key.clone()),
            Some((name, None)) => {
                let (_, key) =
                    self.create_project_named(name, project_folder, actor, &mut result)?;
                created_project = Some(key.clone());
                Some(key)
            }
            None => None,
        };
        let target = match (&preview.target, project) {
            (Some(name), project) => {
                let target = match typed_target {
                    Some(target) => target,
                    None => self.capture_target(name)?,
                };
                if let Some(key) = project
                    && !matches!(&target, Target::Project { key: k, .. } if *k == key)
                {
                    task.tokens.push(("project".to_owned(), Some(key)));
                }
                target
            }
            (None, Some(key)) => Target::Project { key, section: None },
            (None, None) => match &defaults.project {
                Some(key) => {
                    if self.index.projects_resolved().by_key(key).is_none() {
                        return Err(
                            ApiError::not_found(format!("no project has the key `{key}`"))
                                .with_field("defaults"),
                        );
                    }
                    Target::Project {
                        key: key.clone(),
                        section: None,
                    }
                }
                None => Target::Inbox,
            },
        };
        Ok(PreparedCapture {
            task,
            target,
            created_project,
            changes: result.changes,
        })
    }

    /// A capture read for a task that goes under another (R-3.6.158): its `>Name` and `#Name`
    /// phrases are kept as title text, as though their chips had been clicked back to text, so
    /// nothing typed moves it elsewhere or makes a project. Dates, priority, recurrence and
    /// assignees are read as always. Each round turns at least one more phrase into text, so it
    /// ends.
    ///
    /// # Errors
    /// As [`Session::capture_preview`].
    pub(crate) fn capture_preview_in_place(
        &self,
        text: &str,
        ignored: &[Span],
        locale: &str,
        date_order: Option<DateOrder>,
    ) -> Result<CapturePreview, ApiError> {
        let mut ignored = ignored.to_vec();
        loop {
            let preview = self.capture_preview(text, &ignored, locale, date_order)?;
            let placing: Vec<Span> = preview
                .chips
                .iter()
                .filter(|c| matches!(c.field, Field::Target | Field::Project))
                .map(|c| Span::new(c.span.start, c.span.end))
                .filter(|span| !ignored.contains(span))
                .collect();
            if placing.is_empty() {
                return Ok(preview);
            }
            ignored.extend(placing);
        }
    }

    /// Saves a capture as `actor` (R-3.10.8, R-3.7.15).
    ///
    /// # Errors
    /// As [`Session::prepare_capture`]; `notFound` for another vault.
    pub fn capture(
        &mut self,
        request: &CaptureRequest,
        actor: &Actor,
    ) -> Result<CaptureResult, ApiError> {
        self.check_vault(&request.vault)?;
        // Its description, as written, in the same save (R-3.10.8, R-3.6.167): a description is
        // its non-blank lines (R-3.1.20), so blank ones are dropped, not refused. Lines that
        // would not read back are refused before anything (the task, a new project) is written.
        let lines: Vec<String> = request
            .description
            .iter()
            .flat_map(|l| l.split(['\n', '\r']))
            .filter(|l| !l.trim().is_empty())
            .map(str::to_owned)
            .collect();
        if !lines.is_empty() {
            ops::check_new_description(&lines)
                .map_err(|e| ApiError::from(e).with_field("description"))?;
        }
        let prepared = self.prepare_capture(request, actor)?;
        let mut result = ApplyResult {
            changes: prepared.changes,
            ..ApplyResult::default()
        };
        self.run(
            &|s, g| ops::create_task(s, &prepared.task, &prepared.target, g),
            actor,
            &mut result,
        )?;
        let task = result
            .task
            .clone()
            .ok_or_else(|| ApiError::internal("the new task is not indexed"))?;
        if !lines.is_empty() {
            let at = self.locate(&task)?;
            self.run_on(
                &at,
                &|s, _| ops::set_description(s, &at, &lines),
                actor,
                &mut result,
            )?;
        }
        Ok(CaptureResult {
            task,
            created_project: prepared.created_project,
            inbox: matches!(prepared.target, Target::Inbox),
            changes: result.changes,
        })
    }
}

/// A refused project plan as the app sees it: a taken name is `invalid`, not a conflict.
fn refusal(e: OpError) -> ApiError {
    match e {
        OpError::Exists(path) => {
            ApiError::invalid(format!("a project or note at `{path}` already exists"))
        }
        e => e.into(),
    }
}

/// Adds the list's fields the capture did not type (R-3.10.8): `@due` (a repeat's first due
/// date found from today has given way already, [`Session::list_day_for_first_due`]), `@p`, `@status` (a status
/// of the vault, `statuses`, written as it spells it, R-3.6.57), and a `#tag` at
/// the end of the title unless the title has it (typed `#tag`, which capture saves as `\#tag`,
/// becomes the tag where it is).
fn apply_defaults(
    task: &mut NewTask,
    defaults: &TaskDefaults,
    statuses: &[String],
) -> Result<(), ApiError> {
    let has = |task: &NewTask, key: &str| task.tokens.iter().any(|(k, _)| k == key);
    if let Some(due) = defaults.due
        && !has(task, "due")
    {
        task.tokens.push(("due".to_owned(), Some(due.to_string())));
    }
    if let Some(p) = defaults.priority
        && !has(task, "p")
    {
        task.tokens
            .push(("p".to_owned(), Some(p.as_str().to_owned())));
    }
    if let Some(name) = &defaults.status {
        let spelled = crate::model::defined_status(statuses, name).ok_or_else(|| {
            ApiError::invalid(format!("`{name}` is not a status of this vault"))
                .with_field("defaults")
        })?;
        if !has(task, "status") {
            task.tokens
                .push(("status".to_owned(), Some(spelled.to_owned())));
        }
    }
    if let Some(tag) = &defaults.tag {
        let tag = crate::model::Tag::new(tag)
            .map_err(|e| ApiError::invalid(e.to_string()).with_field("defaults"))?;
        let written = format!("#{}", tag.as_str());
        let is_tag =
            |w: &str| eq_loose(w.trim_end_matches([',', '.', ';', ':', '!', '?']), &written);
        let present = task.title.split_whitespace().any(is_tag);
        // Capture saves a typed `#errand` escaped, as title text (R-3.7.14); where it is the
        // list's tag, it is that tag, written where it was typed rather than added again.
        let typed = (!present)
            .then(|| {
                let mut at = 0;
                task.title.split(' ').find_map(|w| {
                    let start = at;
                    at += w.len() + 1;
                    w.strip_prefix('\\')
                        .filter(|rest| is_tag(rest))
                        .map(|_| start)
                })
            })
            .flatten();
        if let Some(start) = typed {
            task.title.remove(start);
        } else if !present {
            task.title = if task.title.is_empty() {
                written
            } else {
                format!("{} {written}", task.title)
            };
        }
    }
    Ok(())
}
