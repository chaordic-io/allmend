// SPDX-License-Identifier: AGPL-3.0-or-later
//! Procedures in the session's shapes (R-3.10.43; docs/proposals/procedures.md): the vault's
//! procedures, starting one, deciding a decision with its option, making one with the example
//! (R-3.1.90), and marking or unmarking a note. Each write is one change through history as the given actor, so it can be undone
//! (R-3.3.11). The text is made by [`crate::format::procedure`] and [`crate::ops`].

use super::api::{
    ApplyResult, DecisionOption, NoteSummary, Op, ProcedureSummary, RunPreview, RunPreviewRequest,
    RunState,
};
use super::{ApiError, Session};
use crate::format::ParsedNote;
use crate::format::procedure::{Procedure, decision_at, run_procedure};
use crate::history::Actor;
use crate::index::{Progress, RelatedTask};
use crate::model::fold::fold;
use crate::ops::{self, NoteSet, RunStart, Target};
use crate::paths::VaultPath;
use crate::vault::procedure_example::procedure_example;
use jiff::civil::DateTime;
use std::collections::BTreeMap;

/// Calls `f` with the [`RunStart`] a start request names, started at `now`: the one place
/// `start_procedure` and its preview read a request, so the preview and the run cannot
/// disagree (R-3.10.54).
fn with_start<R>(
    now: DateTime,
    procedure: &VaultPath,
    inputs: &BTreeMap<String, String>,
    target: Option<&Target>,
    title: Option<&str>,
    f: impl FnOnce(&RunStart<'_>) -> R,
) -> R {
    let inputs: Vec<(String, String)> =
        inputs.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    f(&RunStart {
        procedure,
        target,
        inputs: &inputs,
        title,
        date: now.date(),
        time: now.time(),
    })
}

/// The task at `index` of `note` as a [`RelatedTask`].
fn related(note: &ParsedNote, index: usize) -> RelatedTask {
    let t = &note.tasks[index];
    RelatedTask {
        line: t.location.line,
        id: t.id(),
        title: t.title.trim().to_owned(),
        status: t.status,
    }
}

impl Session {
    /// The vault's procedures (R-3.10.43): every note marked `type: procedure` (R-3.1.77), with
    /// the key of the project whose folder holds it and its inputs, by title (folded), then
    /// path.
    #[must_use]
    pub fn procedures(&self) -> Vec<ProcedureSummary> {
        let projects = self.index.projects_resolved();
        let mut out: Vec<ProcedureSummary> = self
            .notes
            .values()
            .filter_map(|n| {
                let p = Procedure::read(n)?;
                Some(ProcedureSummary {
                    vault: self.id.clone(),
                    path: n.path.clone(),
                    title: p.title,
                    project: projects
                        .project_at(&n.path)
                        .map(|p| p.key.as_str().to_owned()),
                    inputs: p.inputs,
                })
            })
            .collect();
        out.sort_by(|a, b| {
            fold(&a.title)
                .cmp(&fold(&b.title))
                .then_with(|| a.path.cmp(&b.path))
        });
        out
    }

    /// The procedures offered where a run is started (§Q4 (a), R-3.10.43): in the project
    /// `project` (its key, folder path, title or folder name, as [`Session::find_project`]
    /// resolves it, R-3.3.103), that project's own procedures, then the vault-wide ones;
    /// elsewhere (`None`, or a name no project has) only the vault-wide ones.
    #[must_use]
    pub fn offered_procedures(&self, project: Option<&str>) -> Vec<ProcedureSummary> {
        let all = self.procedures();
        let key = project
            .map(str::trim)
            .and_then(|p| self.find_project(p))
            .map(|x| x.key);
        let own = all
            .iter()
            .filter(|s| key.is_some() && s.project == key)
            .cloned();
        let wide = all.iter().filter(|s| s.project.is_none()).cloned();
        own.chain(wide).collect()
    }

    /// What starting a procedure with `request` would write (R-3.10.54), read without writing:
    /// the run's title and target, its steps and the procedure's sections as a branch would add
    /// them today. Nothing is written and nothing recorded.
    ///
    /// # Errors
    /// As `start_procedure` (R-3.10.43): the same refusals for the same values.
    pub fn preview_run(&self, request: &RunPreviewRequest) -> Result<RunPreview, ApiError> {
        let set = NoteSet::from_refs(self.notes.values(), self.vault.config().inbox.clone());
        let preview = with_start(
            self.now(),
            &request.procedure,
            &request.inputs,
            request.target.as_ref(),
            request.title.as_deref(),
            |start| ops::preview_run(&set, start),
        )?;
        Ok(preview)
    }

    /// The run the task at `index` of `note` is in (R-3.10.44), as its panel shows it; `None`
    /// outside a run.
    #[must_use]
    pub fn run_state(&self, note: &ParsedNote, index: usize) -> Option<RunState> {
        // Most tasks are in no run: answer that before building the vault-wide set.
        crate::format::procedure::run_root(note, index)?;
        let set = NoteSet::from_refs(self.notes.values(), self.vault.config().inbox.clone());
        let view = ops::run_view(&set, note, index)?;
        let root = &note.tasks[view.root];
        // The run task's own progress (R-3.2.32), as its row shows it.
        let progress = self
            .index
            .task(&note.path, view.root)
            .and_then(|t| t.progress())
            .unwrap_or(Progress { done: 0, total: 0 });
        Some(RunState {
            task: related(note, view.root),
            named: run_procedure(root).unwrap_or_default().to_owned(),
            procedure: view.procedure.map(|p| NoteSummary {
                vault: self.id.clone(),
                path: p.path.clone(),
                title: p.title.clone(),
            }),
            progress,
            waiting: view.waiting.map(|i| related(note, i)),
            pending: view.pending.iter().map(|&i| related(note, i)).collect(),
            changed: view.changed,
        })
    }

    /// The options of the task at `index` of `note` when it is a decision (R-3.10.44).
    #[must_use]
    pub fn decision_options(note: &ParsedNote, index: usize) -> Vec<DecisionOption> {
        decision_at(note, index).map_or_else(Vec::new, |d| {
            d.options
                .iter()
                .enumerate()
                .map(|(n, o)| DecisionOption {
                    number: u32::try_from(n + 1).unwrap_or(u32::MAX),
                    line: note.tasks[o.task].location.line,
                    label: o.label.clone(),
                    section: o.section.clone(),
                    ticked: o.ticked,
                })
                .collect()
        })
    }

    /// The procedure ops (R-3.10.43); `false` for the others.
    pub(super) fn apply_procedure_op(
        &mut self,
        op: &Op,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<bool, ApiError> {
        match op {
            Op::StartProcedure {
                procedure,
                inputs,
                target,
                title,
            } => {
                let now = self.now();
                let applied = with_start(
                    now,
                    procedure,
                    inputs,
                    target.as_ref(),
                    title.as_deref(),
                    |start| self.run(&|s, g| ops::start_procedure(s, start, g), actor, result),
                )?;
                result.created = super::files::created_path(&applied);
            }
            Op::ContinueRun { task } => {
                let now = self.now();
                let at = self.locate(task)?;
                self.run(
                    &|s, g| ops::continue_run_of(s, &at, now.date(), now.time(), g),
                    actor,
                    result,
                )?;
            }
            Op::MarkProcedure { note } => {
                self.run(&|s, _| ops::mark_procedure(s, note), actor, result)?;
            }
            Op::CreateProcedure {
                folder,
                name,
                locale,
            } => {
                self.create_note_with(
                    folder,
                    name,
                    |_, title| Ok(procedure_example(locale, title)),
                    actor,
                    result,
                )?;
            }
            Op::UnmarkProcedure { note } => {
                self.run(&|s, _| ops::unmark_procedure(s, note), actor, result)?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
