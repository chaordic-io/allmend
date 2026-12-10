// SPDX-License-Identifier: AGPL-3.0-or-later
//! Procedures as operations (R-3.1.77 to R-3.1.79; docs/proposals/procedures.md): marking a
//! note a procedure, starting a run (the procedure's main path copied into a note as real
//! tasks), and continuing a run when a decision is decided (the chosen option's section added
//! after the decision, the steps waiting on the decision moved to the branch's last step).
//! The text comes from [`crate::format::procedure`]; nothing here assembles markdown but the
//! run's own task line and indentation.

use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;

use super::create::{Insertion, insert, insertion_point, new_task_line};
use super::set::{NoteSet, TaskRef};
use super::task::{complete, set_statuses, with_id};
use super::{Changes, FileChange, Ids, NewTask, OpError, OpOutcome, Target};
use crate::format::procedure::{
    Branch, CONTINUED_KEY, LOOP_PASSES, PROCEDURE_TYPE, Procedure, RUN_KEY, RunVars, VERSION_KEY,
    branch_of, decision_at, fingerprint, inputs_lines, is_procedure, options_of, read_inputs,
    run_procedure, run_root, run_steps, run_version, subtree,
};
use crate::format::template::scratch_path;
use crate::format::{
    Edit, ParsedNote, add_token_in_line, apply_edits, line_edits, set_token_in_line,
};
use crate::ids::{IdGen, TaskId};
use crate::model::fold::fold;
use crate::model::{DateValue, KnownKey, LinkSyntax, TaskStatus};
use crate::paths::{VaultPath, without_md};

/// The procedure note at `path` (letter case ignored, R-3.1.3).
///
/// # Errors
/// [`OpError::NoSuchNote`]; [`OpError::NotAProcedure`] for a note not marked `type: procedure`.
pub fn procedure_note<'a>(set: &NoteSet<'a>, path: &VaultPath) -> Result<&'a ParsedNote, OpError> {
    let note = note_at(set, path)?;
    if is_procedure(note) {
        Ok(note)
    } else {
        Err(OpError::NotAProcedure(note.path.clone()))
    }
}

/// The note at `path`, letter case ignored (R-3.1.3).
fn note_at<'a>(set: &NoteSet<'a>, path: &VaultPath) -> Result<&'a ParsedNote, OpError> {
    set.get(path)
        .or_else(|| {
            set.notes()
                .iter()
                .copied()
                .find(|n| n.path.case_key() == path.case_key())
        })
        .ok_or_else(|| OpError::NoSuchNote(path.clone()))
}

/// The procedure a run's `@procedure` value names: resolved as a `[[link]]` is (R-3.1.49), and
/// only when that note is a procedure.
fn named_procedure<'a>(set: &NoteSet<'a>, value: &str) -> Option<&'a ParsedNote> {
    set.resolve_wiki(value).filter(|n| is_procedure(n))
}

/// What a wiki link from a run names the procedure at `path` by (R-3.1.78): its title, else its
/// file name, else its path (without `.md`), the first that names no other note and holds none
/// of `#`, `|`, `[`, `]`; `None` when none does.
#[must_use]
pub fn procedure_link(set: &NoteSet<'_>, path: &VaultPath) -> Option<String> {
    let title = set.get(path).map(|n| n.title.clone());
    let md = |s: &str| {
        Some(without_md(s))
            .filter(|b| b.len() < s.len())
            .map(str::to_owned)
    };
    let stem = md(path.file_name());
    let full = md(path.as_str());
    [title, stem, full].into_iter().flatten().find(|c| {
        !c.trim().is_empty()
            && !c.contains(['#', '|', '[', ']', '\n', '\r'])
            && set.resolve_wiki(c).is_some_and(|n| &n.path == path)
    })
}

/// Marks the note `path` (letter case ignored) a procedure (R-3.10.43): `type: procedure` in its frontmatter, one
/// line (the frontmatter made when it has none). A procedure already writes nothing.
///
/// # Errors
/// [`OpError::NoSuchNote`]; [`OpError::OtherType`] when its `type:` names something else;
/// [`OpError::Format`] for a frontmatter that cannot be edited.
pub fn mark_procedure(set: &NoteSet<'_>, path: &VaultPath) -> Result<OpOutcome, OpError> {
    let note = note_at(set, path)?;
    if is_procedure(note) {
        return Ok(OpOutcome::default());
    }
    if let Some(fm) = &note.frontmatter
        && fm.error.is_none()
        && let Some(kind) = fm.fields.get("type")
        && !(kind.is_null() || kind.as_str().is_some_and(str::is_empty))
    {
        return Err(OpError::OtherType {
            note: note.path.clone(),
            kind: kind.as_str().unwrap_or_default().to_owned(),
        });
    }
    let text = note.apply(&[note.set_frontmatter_field("type", PROCEDURE_TYPE)?])?;
    let mut changes = Changes::default();
    changes.edit(
        &note.path,
        super::project::edit_between(note.source(), &text),
    );
    Ok(OpOutcome {
        changes: changes.into_vec(),
        ..OpOutcome::default()
    })
}

/// Makes the procedure `path` a plain note again (R-3.10.43): its `type: procedure` line goes
/// (the frontmatter with it when nothing else is left), the note and its tasks stay. A note
/// that is no procedure writes nothing.
///
/// # Errors
/// [`OpError::NoSuchNote`]; [`OpError::Format`] when the line cannot be removed.
pub fn unmark_procedure(set: &NoteSet<'_>, path: &VaultPath) -> Result<OpOutcome, OpError> {
    let note = note_at(set, path)?;
    if !is_procedure(note) {
        return Ok(OpOutcome::default());
    }
    let mut changes = Changes::default();
    changes.edit(&note.path, super::project::remove_type_line(note)?);
    Ok(OpOutcome {
        changes: changes.into_vec(),
        ..OpOutcome::default()
    })
}

/// What starting a procedure takes (R-3.1.78).
#[derive(Debug, Clone, Copy)]
pub struct RunStart<'a> {
    /// The procedure note.
    pub procedure: &'a VaultPath,
    /// Where the run's task goes; `None`: the procedure's project's note when it is in a
    /// project's folder, else the Inbox (§Q2 (a)).
    pub target: Option<&'a Target>,
    /// The inputs' values by name (names compare as `{{…}}` names do).
    pub inputs: &'a [(String, String)],
    /// The run's title; `None`: the procedure's title, `: ` and the first input given.
    pub title: Option<&'a str>,
    /// The day the run starts: `{{date}}` and what `@due(+2d)` counts from.
    pub date: Date,
    /// `{{time}}`.
    pub time: Time,
}

/// The inputs in the procedure's order, named as it writes them, each with its value given
/// (trimmed; empty when not given).
fn given_inputs(
    proc: &Procedure,
    given: &[(String, String)],
) -> Result<Vec<(String, String)>, OpError> {
    let mut out: Vec<(String, String)> = proc
        .inputs
        .iter()
        .map(|n| (n.clone(), String::new()))
        .collect();
    for (name, value) in given {
        let written = proc
            .input(name)
            .ok_or_else(|| OpError::UnknownInput(name.clone()))?;
        if value.contains(['\n', '\r']) {
            return Err(OpError::InvalidInput(name.clone(), "it has a line break"));
        }
        if let Some(slot) = out.iter_mut().find(|(n, _)| n == written) {
            value.trim().clone_into(&mut slot.1);
        }
    }
    Ok(out)
}

/// The tasks of `text` as (parent, token keys without `id`), which inputs must not change.
fn shape(text: &str) -> Vec<(Option<usize>, Vec<String>)> {
    ParsedNote::parse(scratch_path(), text)
        .tasks
        .iter()
        .map(|t| {
            let keys = t
                .tokens
                .iter()
                .filter(|k| k.key != KnownKey::Id.as_str())
                .map(|k| k.key.clone())
                .collect();
            (t.parent, keys)
        })
        .collect()
}

/// The steps' text with the inputs filled in, refused when a value changes their shape: adds or
/// removes a task or a token, or moves a task (R-3.1.78).
fn filled_steps(note: &ParsedNote, steps: &[usize], vars: &RunVars<'_>) -> Result<String, OpError> {
    let text = run_steps(note, steps, vars);
    let bare = RunVars {
        inputs: &[],
        ..*vars
    };
    let want = shape(&run_steps(note, steps, &bare));
    if shape(&text) == want {
        return Ok(text);
    }
    for one in vars.inputs {
        let alone = RunVars {
            inputs: std::slice::from_ref(one),
            ..*vars
        };
        if shape(&run_steps(note, steps, &alone)) != want {
            return Err(OpError::InvalidInput(
                one.0.clone(),
                "it would change the steps (a token, task or list item in it)",
            ));
        }
    }
    Err(OpError::InvalidInputs(
        "together the values would change the steps",
    ))
}

/// `block` (tasks at the left margin) with a new `@id` on every task, and `@blocked-by` the
/// nearest decision before it on every top-level step after one (R-3.1.78); with the id of its
/// last top-level step.
fn number_steps(block: &str, ids: &mut Ids<'_>) -> Result<(String, Option<TaskId>), OpError> {
    let parsed = ParsedNote::parse(scratch_path(), block);
    let mut edits = Vec::with_capacity(parsed.tasks.len());
    let mut decision: Option<TaskId> = None;
    let mut last = None;
    for (i, t) in parsed.tasks.iter().enumerate() {
        let span = t.location.line_span;
        let mut line = block[span.range()].to_owned();
        let top = t.parent.is_none();
        if top && let Some(d) = &decision {
            line = add_token_in_line(&line, KnownKey::BlockedBy.as_str(), Some(d.as_str()))?;
        }
        let id = ids.task_id()?;
        line = set_token_in_line(&line, KnownKey::Id.as_str(), Some(id.as_str()))?;
        edits.push(Edit::replace(span, line));
        if top {
            if decision_at(&parsed, i).is_some() {
                decision = Some(id.clone());
            }
            last = Some(id);
        }
    }
    Ok((apply_edits(block, &edits)?, last))
}

/// `block`'s lines with `indent` before each non-blank one.
fn indented(block: &str, indent: &str) -> String {
    let mut out = String::with_capacity(block.len() + indent.len() * 8);
    for l in block.split_inclusive('\n') {
        if !l.trim().is_empty() {
            out.push_str(indent);
        }
        out.push_str(l);
    }
    out
}

/// Where a run goes by default (§Q2 (a)): the project's note for a procedure in a project's
/// folder, else the Inbox.
fn default_target(set: &NoteSet<'_>, procedure: &VaultPath) -> Target {
    match set.projects().project_at(procedure) {
        Some(p) => Target::Project {
            key: p.key.as_str().to_owned(),
            section: None,
        },
        None => Target::Inbox,
    }
}

/// Starts the procedure `start.procedure` (R-3.1.78): one task for the run at its target, its
/// title then a link to the procedure and `@procedure(<path>)`, its inputs as `Inputs:` lines,
/// and the main path's steps as its subtasks, filled in ([`run_steps`]), every task with a new
/// `@id`, every step after a decision `@blocked-by` it. Nothing is written into the procedure.
///
/// # Errors
/// [`OpError::NoSuchNote`], [`OpError::NotAProcedure`]; [`OpError::UnknownInput`],
/// [`OpError::InvalidInput`], [`OpError::InvalidInputs`]; [`OpError::IntoProcedure`] for a target
/// that is a procedure;
/// [`OpError::InvalidTitle`]; as `create_task`'s target.
pub fn start_procedure(
    set: &NoteSet<'_>,
    start: &RunStart<'_>,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let note = procedure_note(set, start.procedure)?;
    let proc = Procedure::read(note).ok_or_else(|| OpError::NotAProcedure(note.path.clone()))?;
    let inputs = given_inputs(&proc, start.inputs)?;
    let target = start
        .target
        .cloned()
        .unwrap_or_else(|| default_target(set, &note.path));
    let at: Insertion = insertion_point(set, &target)?;
    let into_procedure = set
        .notes()
        .iter()
        .find(|n| n.path.case_key() == at.path.case_key())
        .is_some_and(|n| is_procedure(n));
    if into_procedure || at.path.case_key() == note.path.case_key() {
        return Err(OpError::IntoProcedure(at.path));
    }
    let given_title = start.title.map(str::trim).filter(|t| !t.is_empty());
    let first_input = inputs.iter().find(|(_, v)| !v.is_empty());
    let title = match (given_title, first_input) {
        (Some(t), _) => t.to_owned(),
        (None, Some((_, v))) => format!("{}: {v}", proc.title),
        (None, None) => proc.title.clone(),
    };
    let proc_link = procedure_link(set, &note.path);
    let vars = RunVars {
        inputs: &inputs,
        date: start.date,
        time: start.time,
        title: &title,
        link: proc_link.as_deref(),
    };
    let steps = filled_steps(note, &proc.main, &vars)?;
    let head = match &proc_link {
        Some(l) => format!("{title} [[{l}]]"),
        None => title.clone(),
    };
    let line = new_task_line(
        "",
        &NewTask {
            title: head,
            tokens: vec![
                (RUN_KEY.to_owned(), Some(note.path.as_str().to_owned())),
                (VERSION_KEY.to_owned(), Some(fingerprint(note, &proc))),
            ],
        },
    )
    .map_err(|e| match (e, given_title, first_input) {
        // A title made from an input that cannot be one is that input's fault.
        (OpError::InvalidTitle(_), None, Some((name, _))) => {
            OpError::InvalidInput(name.clone(), "it cannot be written in the run's title")
        }
        (OpError::InvalidTitle(_), _, _) => OpError::InvalidTitle(title.clone()),
        (e, _, _) => e,
    })?;
    let mut ids = Ids::new(set, id_gen);
    let (line, root_id) = with_id(&line, &mut ids)?;
    let (steps, _) = number_steps(&steps, &mut ids)?;
    let mut block = format!("{line}\n");
    block.push_str(&indented(&inputs_lines(&inputs), "  "));
    block.push_str(&indented(&steps, "  "));
    // The run reads back as written: its task, its inputs and every step under it.
    let parsed = ParsedNote::parse(scratch_path(), block.as_str());
    let want_tasks = 1 + shape(&steps).len();
    let given: Vec<(String, String)> = inputs
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .cloned()
        .collect();
    let reads_back = parsed.tasks.len() == want_tasks
        && parsed.tasks.first().is_some_and(|r| {
            run_procedure(r) == Some(note.path.as_str()) && read_inputs(r) == given
        })
        && parsed.tasks.iter().skip(1).all(|t| t.parent.is_some());
    if !reads_back {
        return Err(OpError::InvalidInputs(
            "the run would not read back as written",
        ));
    }
    let mut changes = Changes::default();
    insert(&mut changes, &at, &indented(&block, &at.indent));
    Ok(OpOutcome {
        changes: changes.into_vec(),
        task_id: root_id,
        ..OpOutcome::default()
    })
}

/// The run's title as `{{title}}` takes it: its task's title without the link to the
/// procedure `procedure` at its end. A last link to anything else is the title's own, kept: a
/// procedure [`procedure_link`] cannot name gets no link, and the title may end with one.
fn run_title(set: &NoteSet<'_>, note: &ParsedNote, root: usize, procedure: &VaultPath) -> String {
    let task = &note.tasks[root];
    let title = task.title.trim_end();
    task.links
        .last()
        .filter(|l| {
            l.syntax == LinkSyntax::Wiki
                && l.heading.is_none()
                && set
                    .resolve_wiki(&l.target)
                    .is_some_and(|n| n.path.case_key() == procedure.case_key())
        })
        .and_then(|l| note.source().get(l.span.range()))
        .and_then(|raw| title.strip_suffix(raw))
        .map_or(title, str::trim_end)
        .to_owned()
}

/// Continues the run the decision `decision` is in (R-3.1.79), when it is done with exactly one
/// option ticked that points at a section and is not `@continued` yet: the procedure's section
/// (as the procedure is now, §Q1 (a)) is added right after the decision, at its indentation,
/// filled in from the run's `Inputs:` with `date` the day it is added, every task with a new
/// `@id`; the option gets `@continued`; and every task of the run `@blocked-by` the decision
/// waits on the branch's last step instead. Anything else (no run, no such procedure or
/// section) writes nothing.
///
/// # Errors
/// [`OpError::NoSuchTask`]; id exhaustion; a token edit that cannot be written.
pub fn continue_run(
    set: &NoteSet<'_>,
    decision: &TaskRef,
    date: Date,
    time: Time,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let (note, d) = set.task(decision)?;
    let Some((root, option, proc_note, section)) = pending(set, note, decision.index) else {
        return Ok(OpOutcome::default());
    };
    let inputs = read_inputs(&note.tasks[root]);
    let title = run_title(set, note, root, &proc_note.path);
    let proc_link = procedure_link(set, &proc_note.path);
    let vars = RunVars {
        inputs: &inputs,
        date,
        time,
        title: &title,
        link: proc_link.as_deref(),
    };
    let steps = run_steps(proc_note, &section, &vars);
    let mut ids = Ids::new(set, id_gen);
    let (steps, last) = number_steps(&steps, &mut ids)?;
    let src = note.source();
    let mut edits = Vec::new();
    if !steps.is_empty() {
        let line = &src[d.location.line_span.range()];
        let indent = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
        let end = d.location.span.end;
        let gap = if end == src.len() && !src.is_empty() && !src.ends_with(['\n', '\r']) {
            "\n"
        } else {
            ""
        };
        edits.push(Edit::insert(
            end,
            format!("{gap}{}", indented(&steps, indent)),
        ));
    }
    let o = &note.tasks[option];
    let oline = &src[o.location.line_span.range()];
    edits.push(Edit::replace(
        o.location.line_span,
        add_token_in_line(oline, CONTINUED_KEY, None)?,
    ));
    if let (Some(did), Some(last)) = (d.id(), last) {
        for i in subtree(note, root) {
            for tok in note.tasks[i].tokens_with(KnownKey::BlockedBy.as_str()) {
                if tok.value.as_deref().map(str::trim) == Some(did.as_str()) {
                    edits.push(Edit::replace(
                        tok.span,
                        format!("@{}({last})", KnownKey::BlockedBy.as_str()),
                    ));
                }
            }
        }
    }
    let mut changes = Changes::default();
    for e in edits {
        changes.edit(&decision.path, e);
    }
    Ok(OpOutcome {
        changes: changes.into_vec(),
        ..OpOutcome::default()
    })
}

/// The branch the decision at `index` has pending (R-3.1.79), when it can be added: its run's
/// task, the ticked option, the procedure and the section's steps.
fn pending<'a>(
    set: &NoteSet<'a>,
    note: &ParsedNote,
    index: usize,
) -> Option<(usize, usize, &'a ParsedNote, Vec<usize>)> {
    let d = decision_at(note, index)?;
    let Branch::Pending { option, section } = branch_of(note, &d) else {
        return None;
    };
    let root = run_root(note, index)?;
    let proc_note = named_procedure(set, run_procedure(&note.tasks[root])?)?;
    let steps = Procedure::read(proc_note)?.section(&section)?.steps.clone();
    Some((root, option, proc_note, steps))
}

/// Whether `note` holds no tasks of the vault: a note in `templates`, the vault's templates
/// folder (R-3.1.75), or a procedure (R-3.1.77).
#[must_use]
pub fn hides_tasks(templates: Option<&VaultPath>, note: &ParsedNote) -> bool {
    crate::index::hides_tasks_of(
        templates.map_or("", VaultPath::as_str),
        &note.path,
        note.frontmatter.as_ref().and_then(|f| f.note_type()),
    )
}

/// The decisions, in path and document order, whose branch is pending and can be added; with
/// `within`, only in the run whose task that is. A run written in a template or a procedure
/// is none ([`hides_tasks`]).
fn pending_in<'s>(
    set: &'s NoteSet<'_>,
    within: Option<&'s TaskRef>,
    templates: Option<&'s VaultPath>,
) -> impl Iterator<Item = TaskRef> + 's {
    set.notes()
        .iter()
        .filter(move |n| within.is_none_or(|w| w.path == n.path))
        .filter(move |n| !hides_tasks(templates, n))
        .flat_map(move |n| {
            (0..n.tasks.len())
                .filter(move |&i| match within {
                    Some(w) => run_root(n, i) == Some(w.index),
                    None => run_root(n, i).is_some(),
                })
                .filter(move |&i| pending(set, n, i).is_some())
                .map(move |index| TaskRef {
                    path: n.path.clone(),
                    index,
                })
        })
}

/// Continues every run whose branch is pending (R-3.1.79, `lint --fix`): each decision done with
/// one option ticked whose branch is not in the run yet, as [`continue_run`] does, one after
/// the other, so a branch that brings a decided decision with it is continued too. Runs
/// written in a note in `templates` or in a procedure are none and left as they are.
///
/// # Errors
/// As [`continue_run`].
pub fn continue_pending(
    set: &NoteSet<'_>,
    templates: Option<&VaultPath>,
    date: Date,
    time: Time,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    continue_within(set, None, templates, date, time, id_gen)
}

/// Continues the run the task `task` is in (R-3.10.44, "Continue the run"): every decision of
/// it whose branch is pending, as [`continue_pending`] does for the vault. A task in no run, or
/// a run with nothing pending, writes nothing.
///
/// # Errors
/// [`OpError::NoSuchTask`]; as [`continue_run`].
pub fn continue_run_of(
    set: &NoteSet<'_>,
    task: &TaskRef,
    date: Date,
    time: Time,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let (note, _) = set.task(task)?;
    let Some(root) = run_root(note, task.index) else {
        return Ok(OpOutcome::default());
    };
    let root = TaskRef {
        path: task.path.clone(),
        index: root,
    };
    let id = note.tasks[root.index].id();
    continue_within(set, Some((&root, id.as_ref())), None, date, time, id_gen)
}

/// [`continue_pending`], with `within` only in that run (its task and `@id`, which finds it
/// again after a branch went in above it), runs in `templates` left out.
///
/// One branch goes in per pass, on the vault as the passes before left it. A branch's steps are
/// written open (R-3.1.78), so one never brings a decided decision with it; still, each branch
/// pending at the start may lead to at most [`LOOP_PASSES`] more, the count past which lint
/// calls a loop runaway (R-3.1.80), so no text can make continuing run on.
fn continue_within(
    set: &NoteSet<'_>,
    within: Option<(&TaskRef, Option<&TaskId>)>,
    templates: Option<&VaultPath>,
    date: Date,
    time: Time,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let passes = pending_in(set, within.map(|(r, _)| r), templates)
        .count()
        .saturating_mul(LOOP_PASSES.saturating_add(1));
    let mut texts = Texts::new();
    let mut made = OpOutcome::default();
    for _ in 0..passes {
        let parsed = reparsed(&texts);
        let now = overlaid(set, &parsed);
        let run = within.map(|(r, id)| {
            id.and_then(|i| now.find_task(i))
                .unwrap_or_else(|| r.clone())
        });
        let Some(r) = pending_in(&now, run.as_ref(), templates).next() else {
            break;
        };
        let out = continue_run(&now, &r, date, time, id_gen)?;
        let done = out.changes.is_empty();
        apply_into(&now, &out.changes, &mut texts)?;
        made.warnings.extend(out.warnings);
        made.task_id = made.task_id.or(out.task_id);
        made.created_id = made.created_id.or(out.created_id);
        if done {
            break;
        }
    }
    made.changes = composed(set, &texts);
    Ok(made)
}

/// Notes' texts after some changes, by path.
type Texts = std::collections::BTreeMap<VaultPath, String>;

/// `texts` parsed.
fn reparsed(texts: &Texts) -> Vec<ParsedNote> {
    texts
        .iter()
        .map(|(p, t)| ParsedNote::parse(p.clone(), t.clone()))
        .collect()
}

/// `set` with `changed` in place of its notes of the same paths.
fn overlaid<'a>(set: &NoteSet<'a>, changed: &'a [ParsedNote]) -> NoteSet<'a> {
    NoteSet::from_refs(
        set.notes()
            .iter()
            .copied()
            .filter(|n| !changed.iter().any(|c| c.path == n.path))
            .chain(changed.iter()),
        set.inbox().clone(),
    )
}

/// Applies `changes` (made on `set`) to `texts`.
fn apply_into(set: &NoteSet<'_>, changes: &[FileChange], texts: &mut Texts) -> Result<(), OpError> {
    for c in changes {
        match c {
            FileChange::Edit { path, edits } => {
                let text = set.note(path)?.apply(edits)?;
                texts.insert(path.clone(), text);
            }
            FileChange::Create { path, content } => {
                texts.insert(path.clone(), content.clone());
            }
        }
    }
    Ok(())
}

/// The changes that take `set`'s notes to `texts` (R-3.1.79): each note's line edits
/// ([`line_edits`]), so lines that did not change are never rewritten; a note `set` lacks is
/// created. Notes whose text is the same are left out.
fn composed(set: &NoteSet<'_>, texts: &Texts) -> Vec<FileChange> {
    let mut changes = Changes::default();
    for (path, text) in texts {
        match set.get(path) {
            Some(n) => {
                for e in line_edits(n.source(), text) {
                    changes.edit(path, e);
                }
            }
            None => changes.create(path, text),
        }
    }
    changes
        .into_vec()
        .into_iter()
        .filter(|c| !matches!(c, FileChange::Edit { edits, .. } if edits.is_empty()))
        .collect()
}

/// A run as its tasks' panel shows it (R-3.10.44): indices into the run's note.
#[derive(Debug, Clone)]
pub struct RunView<'a> {
    /// The run's task.
    pub root: usize,
    /// The procedure its `@procedure` names, when that is a procedure of the vault.
    pub procedure: Option<&'a ParsedNote>,
    /// The first open decision of the run, in document order.
    pub waiting: Option<usize>,
    /// The decisions whose branch is pending and can be added (R-3.1.79), in document order.
    pub pending: Vec<usize>,
    /// Whether the procedure's steps changed since the run started (R-3.1.81): its
    /// [`fingerprint`] now is not the one the run recorded. `false` for a run that recorded
    /// none, or whose procedure is gone.
    pub changed: bool,
}

/// The run the task at `index` of `note` is in, as [`RunView`]; `None` outside a run.
#[must_use]
pub fn run_view<'a>(set: &NoteSet<'a>, note: &ParsedNote, index: usize) -> Option<RunView<'a>> {
    let root = run_root(note, index)?;
    let procedure = run_procedure(&note.tasks[root]).and_then(|v| named_procedure(set, v));
    let tasks = subtree(note, root);
    let waiting = tasks
        .iter()
        .copied()
        .find(|&i| note.tasks[i].status == TaskStatus::Open && decision_at(note, i).is_some());
    let pending_at = tasks
        .iter()
        .copied()
        .filter(|&i| pending(set, note, i).is_some())
        .collect();
    let changed = match (run_version(&note.tasks[root]), procedure) {
        (Some(v), Some(p)) => Procedure::read(p).is_some_and(|proc| fingerprint(p, &proc) != v),
        _ => false,
    };
    Some(RunView {
        root,
        procedure,
        waiting,
        pending: pending_at,
        changed,
    })
}

/// `first`, then `second` on the vault as `first` leaves it, as one outcome on `set`'s texts
/// (R-3.1.79): each note's edits are the line edits from its text to its text after both
/// ([`line_edits`]), so lines neither changed are never rewritten; a note `first` creates is
/// created with its final text. The ids and warnings of both are kept, `first`'s first.
///
/// # Errors
/// As `second`; an edit that cannot be applied.
pub(crate) fn then(
    set: &NoteSet<'_>,
    first: OpOutcome,
    second: &dyn Fn(&NoteSet<'_>, &mut dyn IdGen) -> Result<OpOutcome, OpError>,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let mut texts = Texts::new();
    apply_into(set, &first.changes, &mut texts)?;
    let parsed = reparsed(&texts);
    let after = overlaid(set, &parsed);
    let next = second(&after, id_gen)?;
    if next.changes.is_empty() && next.warnings.is_empty() {
        // Nothing more: `first` stays as it was made, its edits untouched.
        return Ok(OpOutcome {
            task_id: first.task_id.or(next.task_id),
            created_id: first.created_id.or(next.created_id),
            ..first
        });
    }
    apply_into(&after, &next.changes, &mut texts)?;
    let mut warnings = first.warnings;
    warnings.extend(next.warnings);
    Ok(OpOutcome {
        changes: composed(set, &texts),
        task_id: first.task_id.or(next.task_id),
        created_id: first.created_id.or(next.created_id),
        warnings,
    })
}

/// After a completion: continues the run when the completed task is a decision of a run, or an
/// option of one (R-3.1.79). The task is found again by its `@id`, which a recurring task's
/// next instance above it would not move.
pub(crate) fn continue_after(
    set: &NoteSet<'_>,
    task: &TaskRef,
    id: Option<&TaskId>,
    when: &DateValue,
    zone: &TimeZone,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let at = id
        .and_then(|i| set.find_task(i))
        .unwrap_or_else(|| task.clone());
    let Ok((note, t)) = set.task(&at) else {
        return Ok(OpOutcome::default());
    };
    let (date, time) = when.local(zone);
    let time = time.unwrap_or(Time::midnight());
    let candidates = [Some(at.index), t.parent];
    for index in candidates.into_iter().flatten() {
        if decision_at(note, index).is_some() {
            let r = TaskRef {
                path: at.path.clone(),
                index,
            };
            let out = continue_run(set, &r, date, time, id_gen)?;
            if !out.changes.is_empty() {
                return Ok(out);
            }
        }
    }
    Ok(OpOutcome::default())
}

/// Whether the task is in a run (R-3.1.78): it or an ancestor has `@procedure`.
pub(crate) fn in_run(set: &NoteSet<'_>, task: &TaskRef) -> bool {
    set.get(&task.path)
        .is_some_and(|n| run_root(n, task.index).is_some())
}

/// Decides the decision `decision` (R-3.1.79, R-3.10.43): ticks the option `option` (its
/// number among the direct subtasks, from 1, or its label or title, letter case aside) unless
/// it is ticked already and cancels every other option not cancelled yet, then completes the decision as [`complete`] does (with `outcome`),
/// which continues a run, all in one change.
///
/// # Errors
/// [`OpError::NoSuchOption`]; as [`complete`].
pub fn decide(
    set: &NoteSet<'_>,
    decision: &TaskRef,
    option: &str,
    when: &DateValue,
    zone: &TimeZone,
    outcome: Option<&str>,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let (note, d) = set.task(decision)?;
    let options = options_of(note, d);
    let wanted = option.trim();
    let chosen = wanted
        .parse::<usize>()
        .ok()
        .and_then(|n| n.checked_sub(1))
        .and_then(|n| options.get(n))
        .or_else(|| {
            let f = fold(wanted);
            options
                .iter()
                .find(|o| fold(&o.label) == f || fold(note.tasks[o.task].title.trim()) == f)
        })
        .ok_or_else(|| OpError::NoSuchOption(option.to_owned()))?;
    // The chosen option ticked, every other one cancelled (open or ticked; one cancelled
    // already stays as it is), so exactly one is ticked and its branch can follow (R-3.1.79).
    let statuses: Vec<(TaskRef, TaskStatus)> = options
        .iter()
        .map(|o| {
            let status = if o.task == chosen.task {
                TaskStatus::Done
            } else {
                TaskStatus::Cancelled
            };
            let at = TaskRef {
                path: decision.path.clone(),
                index: o.task,
            };
            (at, status)
        })
        .collect();
    // The outcome names the chosen option, as completing it alone would (R-3.1.79).
    let chosen_at = TaskRef {
        path: decision.path.clone(),
        index: chosen.task,
    };
    let first = set_statuses(set, &statuses, &chosen_at, when, zone, id_gen)?;
    let id = d.id();
    let index = decision.index;
    let path = decision.path.clone();
    then(
        set,
        first,
        &|s, g| {
            let at = id
                .as_ref()
                .and_then(|i| s.find_task(i))
                .unwrap_or_else(|| TaskRef {
                    path: path.clone(),
                    index,
                });
            let done = complete(s, &at, when, zone, outcome, g)?;
            // A decision done already (ticked in an editor) writes nothing on completing: the
            // run still goes on with the option now ticked, in the same change (R-3.1.79).
            if done.changes.is_empty() && in_run(s, &at) {
                return continue_after(s, &at, id.as_ref(), when, zone, g);
            }
            Ok(done)
        },
        id_gen,
    )
}

mod preview;
pub use preview::{PreviewOption, PreviewSection, PreviewStep, RunPreview, preview_run};

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests;
