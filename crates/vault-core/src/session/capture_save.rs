// SPDX-License-Identifier: AGPL-3.0-or-later
//! Saving quick capture (R-3.7.15, R-3.10.8): the `#Name` project, the list's defaults, and new
//! projects made on the way (R-3.3.58).

use super::api::{
    ApplyResult, CapturePreview, CaptureRequest, CaptureResult, Op, TaskAddress, TaskDefaults,
    UnknownProject,
};
use super::{ApiError, Session};
use crate::capture::{CaptureProject, DateOrder, Field, ProjectPhrase};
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

    /// Fills in a capture's project: whether it exists, and its key (R-3.7.15). A `#Name` is
    /// found by title, folder name or key; a typed `@project(key)` by its key, as the index
    /// reads the token (R-3.2.21).
    pub(crate) fn resolve_capture_project(&self, preview: &mut CapturePreview) {
        if let Some(p) = &mut preview.project {
            self.resolve_project(p);
        }
    }

    fn resolve_project(&self, p: &mut CaptureProject) {
        let found = if p.token {
            self.index
                .projects_resolved()
                .by_key(&p.name)
                .map(|p| p.key.as_str().to_owned())
        } else {
            self.project_named(&p.name).map(|(key, _)| key)
        };
        p.exists = found.is_some();
        p.key = found;
    }

    /// The key of the existing project `value` names, by key, else by title or folder name
    /// ignoring case and accents (R-3.3.45): what a `project` field is written as. A project
    /// is never set silently to one that does not exist
    /// (docs/proposals/open-vaults-and-unknown-projects.md).
    ///
    /// # Errors
    /// `notFound` (field `project`) when no project has that key or name; `invalid` for a
    /// `project` with no value.
    pub fn existing_project_key(&self, value: Option<&str>) -> Result<String, ApiError> {
        let value = value.map_or_default(str::trim);
        if value.is_empty() {
            return Err(
                ApiError::invalid("field `project`: a project needs a key").with_field("project")
            );
        }
        let projects = self.index.projects_resolved();
        projects
            .by_key(value)
            .or_else(|| projects.by_name(value))
            .map(|p| p.key.as_str().to_owned())
            .ok_or_else(|| {
                ApiError::not_found(format!(
                    "field `project`: no project has the key or name `{value}`; create the \
                     project first (a folder whose `index.md` says `type: project`)"
                ))
                .with_field("project")
            })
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
        key: Option<&str>,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(VaultPath, String), ApiError> {
        let plan = self.checked_new_project(name, folder, key)?;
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

    /// The project [`Session::create_project_named`] would create for `name` in `folder`, with
    /// every check it makes before writing: the folder can hold a project
    /// ([`Session::project_folder`]), the plan is possible, and where storage folds case its
    /// folder is not another spelling of one holding files ([`Session::check_folder_spelling`]).
    /// Its one place, so a caller checking ahead cannot drift from what creating refuses.
    ///
    /// # Errors
    /// `invalid` as [`Session::create_project_named`] refuses; storage errors.
    fn checked_new_project(
        &self,
        name: &str,
        folder: &str,
        key: Option<&str>,
    ) -> Result<ops::NewProject, ApiError> {
        let folder = self.project_folder(folder)?;
        let plan = self
            .plan_new_project(name, key, folder.as_ref())
            .map_err(refusal)?;
        if let Some(parent) = plan.path.parent() {
            self.check_folder_spelling(&parent)?;
        }
        Ok(plan)
    }

    /// The project [`Session::create_project_named`] would create for `name` in `folder`
    /// (R-3.3.58).
    fn plan_new_project(
        &self,
        name: &str,
        key: Option<&str>,
        folder: Option<&VaultPath>,
    ) -> Result<ops::NewProject, OpError> {
        let set = ops::NoteSet::from_refs(self.notes.values(), self.vault.config().inbox.clone());
        ops::plan_project(&set, name, key, folder)
    }

    /// Whether a capture's `>target` names the project it is about to create, as
    /// [`crate::project::Projects::by_name`] will once it exists (R-3.7.15): its title, its
    /// folder's portable name or its planned key, ignoring case and accents.
    fn names_planned_project(
        &self,
        new: &NewProject,
        folder: Option<&VaultPath>,
        target: &str,
    ) -> bool {
        let name = new.name.as_str();
        let plan = self.plan_new_project(name, new.key.as_deref(), folder).ok();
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
    /// the project it names that does not exist yet in its `project_folder` (`""`: the vault's
    /// root; R-3.6.43) when its answer is `create` (absent: for a new `#Name`), as `actor`; its
    /// `vault` is not checked here. What was typed wins over its `defaults`: a typed date,
    /// priority, `#Name` or `@project(key)`; the list's project is used only when neither a
    /// project nor `>Name` was typed, or the typed one was dropped. With `>Name` and a project,
    /// the task goes to the `>` target with a `@project` token for the project. A typed
    /// `@project(key)` naming an existing project files the task there as `#Name` does; `drop`
    /// saves it without the project it named, in the list's project if it has one, else the
    /// Inbox (docs/proposals/open-vaults-and-unknown-projects.md).
    ///
    /// # Errors
    /// `invalid` for a locale with no grammar, a bad default, a project to create that cannot
    /// be made, or a typed `@project(key)` naming no project without an answer (field
    /// `unknown_project`); `notFound` for an unknown target or default project; storage
    /// errors.
    pub fn prepare_capture(
        &mut self,
        request: &CaptureRequest,
        actor: &Actor,
    ) -> Result<PreparedCapture, ApiError> {
        let text = request.text.as_str();
        let project_folder = request.project_folder.as_str();
        if let Some(parent) = &request.parent {
            // A subtask (R-3.6.158): it goes under its parent whatever was typed; a typed
            // `@project(key)` stays its token, for a project that exists or is made now.
            let parent = self.locate(parent)?;
            let preview = self.capture_preview_in_place(
                text,
                &request.ignored,
                &request.locale,
                request.date_order,
            )?;
            let mut defaults = request.defaults.clone().unwrap_or_default();
            defaults.project = None;
            let mut task = self.captured_task(&preview, text, &defaults)?;
            let named = named_project(preview.project.as_ref(), request, &mut task)?;
            let mut result = ApplyResult::default();
            let (key, created_project) =
                self.named_project_key(named, project_folder, actor, &mut result)?;
            if let Some(key) = key {
                task.tokens.push(("project".to_owned(), Some(key)));
            }
            return Ok(PreparedCapture {
                task,
                target: Target::Under { parent },
                created_project,
                changes: result.changes,
            });
        }
        let preview =
            self.capture_preview(text, &request.ignored, &request.locale, request.date_order)?;
        let defaults = request.defaults.clone().unwrap_or_default();
        let mut task = self.captured_task(&preview, text, &defaults)?;
        let named = named_project(preview.project.as_ref(), request, &mut task)?;
        // Every lookup that can fail runs before a new project is written, so a refused capture
        // leaves nothing behind. A `>Name` naming the project about to be created is looked up
        // once that project exists.
        let folder = match &named {
            Some(Named::New(_)) => self.project_folder(project_folder)?,
            _ => None,
        };
        let new_project = match &named {
            Some(Named::New(new)) => Some(new),
            _ => None,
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
        let (project, created_project) =
            self.named_project_key(named, project_folder, actor, &mut result)?;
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
            // No project typed, or a typed one the answer dropped: the list's project, if it
            // has one (R-3.10.8). Don't add a project only means "don't make it"; the task stays
            // in the list it was added in (product owner, 2026-12-26).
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

    /// The key of the project a capture names, creating it in `folder` first when it is new;
    /// with the key of the project created, if one was.
    fn named_project_key(
        &mut self,
        named: Option<Named>,
        folder: &str,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(Option<String>, Option<String>), ApiError> {
        Ok(match named {
            None => (None, None),
            Some(Named::Existing(key)) => (Some(key), None),
            Some(Named::New(new)) => {
                let (_, key) = self.create_project_named(
                    &new.name,
                    folder,
                    new.key.as_deref(),
                    actor,
                    result,
                )?;
                (Some(key.clone()), Some(key))
            }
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

/// The project a capture names, as its answer settles it.
enum Named {
    /// One that exists, by key.
    Existing(String),
    /// One to create.
    New(NewProject),
}

/// A project to create for a capture or a title edit: its name, and the key a token gave it.
struct NewProject {
    name: String,
    key: Option<String>,
}

/// What the project a capture's `preview` names comes to, with `request`'s answer for one that
/// does not exist (docs/proposals/open-vaults-and-unknown-projects.md): an existing one; a new
/// one to create (a new `#Name` without an answer, or `create`); or none (`drop`). A typed
/// `@project(key)` token is taken off `task`, which gets the project from where it goes, or a
/// token naming it written afresh, so no token naming no project is saved.
///
/// # Errors
/// `invalid` (field `unknown_project`) for a typed `@project(key)` naming no project without
/// an answer.
fn named_project(
    project: Option<&CaptureProject>,
    request: &CaptureRequest,
    task: &mut NewTask,
) -> Result<Option<Named>, ApiError> {
    let Some(p) = project else { return Ok(None) };
    if p.token {
        task.tokens.retain(|(k, _)| k != "project");
    }
    if let Some(key) = &p.key {
        return Ok(Some(Named::Existing(key.clone())));
    }
    match (request.unknown_project, p.token) {
        (Some(UnknownProject::Drop), _) => Ok(None),
        (Some(UnknownProject::Create), _) | (None, false) => Ok(Some(Named::New(new_project(
            p,
            request.project_name.as_deref(),
        )))),
        (None, true) => Err(unanswered(p)),
    }
}

/// The project `create` makes for `p`: named `name` when given, else as typed; a token's value
/// is its key.
fn new_project(p: &CaptureProject, name: Option<&str>) -> NewProject {
    NewProject {
        name: name.unwrap_or(&p.name).to_owned(),
        key: p.token.then(|| p.name.clone()),
    }
}

/// The refusal of a save naming a project that does not exist without saying what to do.
fn unanswered(p: &CaptureProject) -> ApiError {
    let named = if p.token {
        format!("`@project({})` names no project", p.name)
    } else {
        format!("no project is called `{}`", p.name)
    };
    ApiError::invalid(format!(
        "{named}: say in `unknown_project` whether to `create` it or `drop` it"
    ))
    .with_field("unknown_project")
    .with_refusal(super::Refusal::UnknownProject {
        name: p.name.clone(),
        token: p.token,
    })
}

impl Session {
    /// The project a title edit names (R-3.7.15; docs/proposals/open-vaults-and-unknown-projects.md):
    /// the first `#Name` or `#"Quoted name"` of `title` that is not a tag `task` has already,
    /// read as capture reads it, with whether it exists and its key; `None` when there is no
    /// such phrase. The app asks "Create project “Name”?" when it does not exist, and saves
    /// with [`super::api::Op::EditTitle`] and the answer.
    ///
    /// # Errors
    /// `notFound` for a task that is not there.
    pub fn title_project(
        &self,
        task: &TaskAddress,
        title: &str,
    ) -> Result<Option<CaptureProject>, ApiError> {
        Ok(self.title_phrase(task, title)?.map(|(_, p)| p))
    }

    fn title_phrase(
        &self,
        task: &TaskAddress,
        title: &str,
    ) -> Result<Option<(ProjectPhrase, CaptureProject)>, ApiError> {
        let at = self.locate(task)?;
        let tags = self
            .notes
            .get(&at.path)
            .and_then(|n| n.tasks.get(at.index))
            .map_or_default(|t| t.tags.clone());
        let phrase = crate::capture::project_phrases(title)
            .into_iter()
            .find(|p| !tags.iter().any(|t| eq_loose(t.as_str(), &p.name)));
        Ok(phrase.map(|phrase| {
            let mut project = CaptureProject {
                name: phrase.name.clone(),
                key: None,
                exists: false,
                token: false,
            };
            self.resolve_project(&mut project);
            (phrase, project)
        }))
    }

    /// [`super::api::Op::EditTitle`] as `actor`: the title written without the project phrase
    /// [`Session::title_project`] finds, then the project made when the answer is `create`,
    /// then the task given that project as triage gives it (R-3.1.48), unless it is in it
    /// already. Whatever can be refused (the answer, the project's name and folder) is checked
    /// before anything is written.
    ///
    /// # Errors
    /// `invalid` for a project that does not exist without an answer (field
    /// `unknown_project`), one that cannot be made, or a title that cannot be written;
    /// `notFound` for a missing task; storage errors.
    pub(crate) fn edit_title(
        &mut self,
        op: &Op,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let Op::EditTitle {
            task,
            title,
            unknown_project,
            project_name,
            project_folder,
        } = op
        else {
            return Err(ApiError::internal("not an edit_title op"));
        };
        let edit = EditTitle {
            task,
            title,
            answer: *unknown_project,
            name: project_name.as_deref(),
            folder: project_folder,
        };
        let at = self.locate(edit.task)?;
        let Some((phrase, project)) = self.title_phrase(edit.task, edit.title)? else {
            return self.write_title(&at, edit.title, actor, result);
        };
        let named = match (&project.key, edit.answer) {
            (Some(key), _) => Some(Named::Existing(key.clone())),
            (None, Some(UnknownProject::Drop)) => None,
            (None, Some(UnknownProject::Create)) => {
                let new = new_project(&project, edit.name);
                self.checked_new_project(&new.name, edit.folder, new.key.as_deref())?;
                Some(Named::New(new))
            }
            (None, None) => return Err(unanswered(&project)),
        };
        self.write_title(&at, &phrase.removed_from(edit.title), actor, result)?;
        let task = result.task.clone();
        let (key, _) = self.named_project_key(named, edit.folder, actor, result)?;
        let Some(key) = key else { return Ok(()) };
        let at = match &task {
            Some(task) => self.locate(task)?,
            None => at,
        };
        let current = self
            .index
            .task_project(&at.path, at.index)
            .map(|p| p.key.as_str().to_owned());
        if current.as_deref() != Some(key.as_str()) {
            self.run_on(
                &at,
                &|s, g| ops::triage(s, &at, &key, ops::TriageMode::Auto, g),
                actor,
                result,
            )?;
        }
        Ok(())
    }

    fn write_title(
        &mut self,
        at: &ops::TaskRef,
        title: &str,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let change = [ops::FieldChange::Title {
            title: title.to_owned(),
        }];
        self.run_on(
            at,
            &|s, g| ops::update_task(s, at, &change, g),
            actor,
            result,
        )?;
        Ok(())
    }
}

/// An [`super::api::Op::EditTitle`]'s fields.
struct EditTitle<'a> {
    task: &'a TaskAddress,
    title: &'a str,
    answer: Option<UnknownProject>,
    name: Option<&'a str>,
    folder: &'a str,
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
