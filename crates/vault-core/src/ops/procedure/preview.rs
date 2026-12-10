// SPDX-License-Identifier: AGPL-3.0-or-later
//! The run preview (R-3.10.54; docs/proposals/procedure-guidance.md §3.5): what "Start
//! procedure" would write, read from the very outcome [`start_procedure`] gives, which is never
//! applied. The branches are the procedure's sections filled in as [`continue_run`] fills one.

use serde::{Deserialize, Serialize};

use super::{
    RunStart, Target, Texts, apply_into, default_target, procedure_link, procedure_note, run_title,
    start_procedure,
};
use crate::format::ParsedNote;
use crate::format::procedure::{Procedure, RunVars, decision_at, read_inputs, run_steps, subtree};
use crate::format::template::scratch_path;
use crate::ids::SeededIdGen;
use crate::model::DateValue;
use crate::ops::{NoteSet, OpError};

/// One step of a previewed run, as its task would be written (R-3.10.54).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewStep {
    /// How deep it is: 0 for a step right under the run's task (or a section's top level).
    pub depth: usize,
    /// Its title as task lists give it: the line without its tokens, trimmed.
    pub title: String,
    /// `@due`, a relative one made a date.
    pub due: Option<DateValue>,
    /// `@start`, a relative one made a date.
    pub start: Option<DateValue>,
    /// The first `@remind`, a relative one made a date.
    pub remind: Option<DateValue>,
    /// Whether it is a decision point (R-3.1.77).
    pub decision: bool,
    /// A decision's options in order (each a direct subtask, not listed among the steps); empty
    /// for any other step.
    pub options: Vec<PreviewOption>,
}

/// One option of a previewed decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewOption {
    /// Its label (the text before `→`, else its title).
    pub label: String,
    /// The section it leads to, named as the procedure's heading spells it (as written when the
    /// procedure has no such section); null for an option that only records the choice.
    pub section: Option<String>,
}

/// A section of the procedure, as deciding an option for it would add it today (R-3.1.79).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewSection {
    /// Its heading's text.
    pub name: String,
    /// Its steps, filled in from the same inputs.
    pub steps: Vec<PreviewStep>,
}

/// What starting a procedure would write (R-3.10.54).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunPreview {
    /// The run's title, without the link to the procedure.
    pub title: String,
    /// Where the run goes: the target given, else the default (§Q2 (a)).
    pub target: Target,
    /// The main path's steps under the run's task, in order.
    pub steps: Vec<PreviewStep>,
    /// Every `##` section of the procedure, in order.
    pub sections: Vec<PreviewSection>,
}

/// The steps of `note` in `tasks` (document order), each a [`PreviewStep`], `depth` 0 for a task
/// whose parent is `base`: a decision's options are its `options`, never steps, and their
/// subtasks are left out with them.
fn steps_of(note: &ParsedNote, tasks: &[usize], base: Option<usize>) -> Vec<PreviewStep> {
    let mut out = Vec::new();
    let mut hidden: Vec<usize> = Vec::new();
    for &i in tasks {
        let t = &note.tasks[i];
        if hidden.contains(&i) || t.parent.is_some_and(|p| hidden.contains(&p)) {
            hidden.push(i);
            continue;
        }
        let decision = decision_at(note, i);
        if let Some(d) = &decision {
            hidden.extend(d.options.iter().map(|o| o.task));
        }
        let mut depth = 0;
        let mut up = t.parent;
        while up.is_some() && up != base {
            depth += 1;
            up = up.and_then(|p| note.tasks[p].parent);
        }
        out.push(PreviewStep {
            depth,
            title: t.title.trim().to_owned(),
            due: t.due(),
            start: t.start(),
            remind: t.reminders().first().copied(),
            decision: decision.is_some(),
            options: decision
                .into_iter()
                .flat_map(|d| d.options)
                .map(|o| PreviewOption {
                    label: o.label,
                    section: o.section,
                })
                .collect(),
        });
    }
    out
}

/// Every option's section named as `proc` spells it, so the app finds it among `sections`.
fn canonical(proc: &Procedure, steps: &mut [PreviewStep]) {
    for o in steps.iter_mut().flat_map(|s| s.options.iter_mut()) {
        if let Some(name) = o.section.as_deref().and_then(|n| proc.section(n)) {
            o.section = Some(name.name.clone());
        }
    }
}

/// What [`start_procedure`] would write for `start`, read back without writing (R-3.10.54): the
/// run's title, its target, its steps and the procedure's sections as a branch would add them
/// on the run's start day. The ids it would get are never shown, so they come from a generator
/// of the preview's own and the vault's is left untouched.
///
/// # Errors
/// As [`start_procedure`]: the same refusals for the same values.
pub fn preview_run(set: &NoteSet<'_>, start: &RunStart<'_>) -> Result<RunPreview, OpError> {
    let mut ids = SeededIdGen::new(0);
    let outcome = start_procedure(set, start, &mut ids)?;
    let mut texts = Texts::new();
    apply_into(set, &outcome.changes, &mut texts)?;
    let broken = || OpError::InvalidInputs("the run would not read back as written");
    let (path, text) = texts.into_iter().next().ok_or_else(broken)?;
    let note = ParsedNote::parse(path, text);
    let root_id = outcome.task_id.ok_or_else(broken)?;
    let root = note
        .tasks
        .iter()
        .position(|t| t.id().as_ref() == Some(&root_id))
        .ok_or_else(broken)?;
    let proc_note = procedure_note(set, start.procedure)?;
    let proc =
        Procedure::read(proc_note).ok_or_else(|| OpError::NotAProcedure(proc_note.path.clone()))?;
    let title = run_title(set, &note, root, &proc_note.path);
    let mut steps = steps_of(&note, &subtree(&note, root), Some(root));
    canonical(&proc, &mut steps);
    // A branch is filled in as `continue_run` fills it: from the run's `Inputs:` lines.
    let inputs = read_inputs(&note.tasks[root]);
    let link = procedure_link(set, &proc_note.path);
    let vars = RunVars {
        inputs: &inputs,
        date: start.date,
        time: start.time,
        title: &title,
        link: link.as_deref(),
    };
    let sections = proc
        .sections
        .iter()
        .map(|s| {
            let block = ParsedNote::parse(scratch_path(), run_steps(proc_note, &s.steps, &vars));
            let all: Vec<usize> = (0..block.tasks.len()).collect();
            let mut steps = steps_of(&block, &all, None);
            canonical(&proc, &mut steps);
            PreviewSection {
                name: s.name.clone(),
                steps,
            }
        })
        .collect();
    Ok(RunPreview {
        title,
        target: start
            .target
            .cloned()
            .unwrap_or_else(|| default_target(set, &proc_note.path)),
        steps,
        sections,
    })
}
