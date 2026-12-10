// SPDX-License-Identifier: AGPL-3.0-or-later
//! Procedures (R-3.1.77 to R-3.1.79; docs/proposals/procedures.md): a procedure is a note marked
//! `type: procedure` whose task list is the main path, whose `##` sections are branches, and
//! whose decision points are steps with options pointing at a section (`→ [[#Section]]`). This
//! module is pure: it reads a procedure from its parse, reads a run (the tasks a procedure was
//! started as) from a note, and gives the text of the steps that go into a run. Nothing here
//! writes a file; `crate::ops::procedure` turns this into edits.
//!
//! Reading changes nothing (R-3.1.25): a procedure is an ordinary note whose parse is read
//! once more, so parsing it and writing it back gives the same bytes.

use std::fmt::Write as _;

use jiff::civil::{Date, Time};
use serde::{Deserialize, Serialize};

use super::template::{
    TemplateVars, dedented_block, expand_variables_with, is_variable, relative_date, scratch_path,
    strip_ids, variable_name,
};
use super::{Edit, ParsedNote, apply_edits, remove_token_in_line, set_status_in_line};
use crate::model::fold::fold;
use crate::model::{KnownKey, Link, LinkKind, LinkSyntax, Task, TaskStatus};

/// The frontmatter `type:` that makes a note a procedure (R-3.1.77).
pub const PROCEDURE_TYPE: &str = "procedure";
/// The token that marks a run's task and names its procedure (R-3.1.78).
pub const RUN_KEY: &str = "procedure";
/// The flag on a run's chosen option once its branch is in the run (R-3.1.79).
pub const CONTINUED_KEY: &str = "continued";
/// The description line a run's inputs follow (R-3.1.78), always this English word.
pub const INPUTS_MARKER: &str = "Inputs:";
/// How many times a section may be added to one run before lint warns (R-3.1.79, §Q3 (a)).
pub const LOOP_PASSES: usize = 10;
/// The token on a run's task that records the procedure's version it started from
/// (R-3.1.81): its [`fingerprint`] then.
pub const VERSION_KEY: &str = "procedure-version";

/// Whether the note is a procedure: its frontmatter says `type: procedure` (R-3.1.77).
#[must_use]
pub fn is_procedure(note: &ParsedNote) -> bool {
    is_procedure_type(note.frontmatter.as_ref().and_then(|f| f.note_type()))
}

/// Whether `source`, a note's text, is a procedure, read from its frontmatter alone: the same
/// answer as [`is_procedure`] of its parse (a property test pins it), without parsing the body.
#[must_use]
pub fn is_procedure_source(source: &str) -> bool {
    let lines = super::lines::Lines::new(source);
    is_procedure_type(
        super::frontmatter::parse(source, &lines)
            .as_ref()
            .and_then(|f| f.note_type()),
    )
}

/// Whether a note whose frontmatter `type:` is `note_type` is a procedure (R-3.1.77).
#[must_use]
pub fn is_procedure_type(note_type: Option<&str>) -> bool {
    note_type == Some(PROCEDURE_TYPE)
}

/// A procedure as read from its note (R-3.1.77). Indices are into the note's task list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Procedure {
    /// The note's title.
    pub title: String,
    /// The inputs `inputs:` lists, as written, in order, each name once.
    pub inputs: Vec<String>,
    /// Whether `inputs:` is there but is not a list of names (lint's
    /// `procedure-invalid-inputs`); the names it does give are still read.
    pub inputs_invalid: bool,
    /// The main path's steps: the top-level tasks not under a `##` section.
    pub main: Vec<usize>,
    /// The `##` sections, in order.
    pub sections: Vec<Section>,
    /// Every decision point, in order.
    pub decisions: Vec<Decision>,
}

/// A `##` section of a procedure: a branch (R-3.1.77).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Section {
    /// The heading's text.
    pub name: String,
    /// The heading's line.
    pub line: u32,
    /// Its steps: the top-level tasks under it.
    pub steps: Vec<usize>,
}

/// A decision point: a task with at least one option pointing at a section (R-3.1.77).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    /// The decision's task.
    pub task: usize,
    /// Its direct subtasks, in order.
    pub options: Vec<Choice>,
}

/// One option of a decision: a direct subtask (R-3.1.77).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    /// The option's task.
    pub task: usize,
    /// Its title without the arrow and the section link.
    pub label: String,
    /// The section it continues with (the heading part of its link, as written); `None` for
    /// an option that only records the choice.
    pub section: Option<String>,
    /// Whether it is ticked (done).
    pub ticked: bool,
    /// Whether it has the `@continued` flag: its branch is in the run (R-3.1.79).
    pub continued: bool,
}

/// The option an arrow names: `<label> → [[…#Section]]` (or `->`) at the end of the title,
/// with the label and the link. `None` when the title does not end so.
fn arrow_target<'t>(src: &str, task: &'t Task) -> Option<(String, &'t Link)> {
    let link = task.links.last()?;
    if link.syntax != LinkSyntax::Wiki || link.kind != LinkKind::Heading {
        return None;
    }
    link.heading.as_ref()?;
    let raw = src.get(link.span.range())?;
    let before = task.title.trim_end().strip_suffix(raw)?.trim_end();
    let label = before
        .strip_suffix('→')
        .or_else(|| before.strip_suffix("->"))?
        .trim_end();
    Some((label.to_owned(), link))
}

/// `task`'s direct subtasks as options (R-3.1.77), whether or not any points at a section.
#[must_use]
pub fn options_of(note: &ParsedNote, task: &Task) -> Vec<Choice> {
    task.subtasks
        .iter()
        .filter_map(|&i| {
            let t = note.tasks.get(i)?;
            let (label, section) = match arrow_target(note.source(), t) {
                Some((label, link)) => (label, link.heading.clone()),
                None => (t.title.trim().to_owned(), None),
            };
            Some(Choice {
                task: i,
                label,
                section,
                ticked: t.status == TaskStatus::Done,
                continued: t.token(CONTINUED_KEY).is_some(),
            })
        })
        .collect()
}

/// The task at `index` as a decision: its options, when at least one points at a section.
#[must_use]
pub fn decision_at(note: &ParsedNote, index: usize) -> Option<Decision> {
    let task = note.tasks.get(index)?;
    let options = options_of(note, task);
    options
        .iter()
        .any(|o| o.section.is_some())
        .then_some(Decision {
            task: index,
            options,
        })
}

impl Procedure {
    /// The procedure the note is, or `None` when it is not marked `type: procedure`.
    #[must_use]
    pub fn read(note: &ParsedNote) -> Option<Self> {
        if !is_procedure(note) {
            return None;
        }
        let (inputs, inputs_invalid) = read_input_names(note);
        let mut sections: Vec<Section> = Vec::new();
        // Each level-1 or level-2 heading, in order: a `##` starts a section, a `#` returns to
        // the main path.
        let marks: Vec<(usize, Option<usize>)> = note
            .headings
            .iter()
            .filter(|h| h.level <= 2)
            .map(|h| {
                let section = (h.level == 2).then(|| {
                    sections.push(Section {
                        name: h.text.clone(),
                        line: h.line,
                        steps: Vec::new(),
                    });
                    sections.len() - 1
                });
                (h.span.start, section)
            })
            .collect();
        let mut main = Vec::new();
        for (i, t) in note.tasks.iter().enumerate() {
            if t.parent.is_some() {
                continue;
            }
            let area = marks
                .iter()
                .rfind(|(start, _)| *start <= t.location.line_span.start)
                .and_then(|(_, s)| *s);
            match area.and_then(|s| sections.get_mut(s)) {
                Some(s) => s.steps.push(i),
                None => main.push(i),
            }
        }
        let decisions = (0..note.tasks.len())
            .filter_map(|i| decision_at(note, i))
            .collect();
        Some(Self {
            title: note.title.clone(),
            inputs,
            inputs_invalid,
            main,
            sections,
            decisions,
        })
    }

    /// The first section called `name`, letter case and Unicode form ignored, as heading links
    /// resolve (R-3.1.55).
    #[must_use]
    pub fn section(&self, name: &str) -> Option<&Section> {
        let want = fold(name.trim());
        self.sections.iter().find(|s| fold(&s.name) == want)
    }

    /// The input `name` names ([`variable_name`]), as `inputs:` writes it.
    #[must_use]
    pub fn input(&self, name: &str) -> Option<&str> {
        let want = variable_name(name);
        self.inputs
            .iter()
            .find(|i| variable_name(i) == want)
            .map(String::as_str)
    }
}

/// The procedure's version as runs see it (R-3.1.81): the first 8 hex digits of the SHA-256 of
/// what a run is made from: its inputs, then the main path's steps and each section's name and
/// steps, each step's item dedented with its `@id`s dropped and its line endings made `\n`. Prose
/// outside the steps, the title, `@id`s and line endings do not change it.
#[must_use]
pub fn fingerprint(note: &ParsedNote, proc: &Procedure) -> String {
    use sha2::{Digest, Sha256};
    let src = note.source();
    let steps = |ids: &[usize]| -> String {
        let mut block = String::new();
        for &i in ids {
            if let Some(t) = note.tasks.get(i) {
                block.push_str(&dedented_block(src, t));
            }
        }
        strip_ids(&block).replace("\r\n", "\n").replace('\r', "\n")
    };
    let mut text = String::new();
    for input in &proc.inputs {
        let _ = writeln!(text, "input {input}");
    }
    let _ = writeln!(text, "main\n{}", steps(&proc.main));
    for s in &proc.sections {
        let _ = writeln!(text, "section {}\n{}", s.name, steps(&s.steps));
    }
    let digest = Sha256::digest(text.as_bytes());
    hex::encode(digest).chars().take(8).collect()
}

/// The procedure's version a run's task recorded when it started (R-3.1.81), trimmed; `None`
/// for a run started without one.
#[must_use]
pub fn run_version(task: &Task) -> Option<&str> {
    task.token(VERSION_KEY)
        .and_then(|t| t.value.as_deref())
        .map(str::trim)
        .filter(|v| !v.is_empty())
}

/// The names `inputs:` lists (each once, by [`variable_name`]), and whether it is malformed: not
/// a list (or one name), or holding an item that is no name (empty, not text or a number, with
/// a `:`, a brace or a line break, or one of the template variables, R-3.1.76).
fn read_input_names(note: &ParsedNote) -> (Vec<String>, bool) {
    let Some(value) = note
        .frontmatter
        .as_ref()
        .and_then(|f| f.fields.get("inputs"))
    else {
        return (Vec::new(), false);
    };
    let items: Vec<&serde_json::Value> = match value {
        serde_json::Value::Array(a) => a.iter().collect(),
        serde_json::Value::Null => Vec::new(),
        other => vec![other],
    };
    let mut names: Vec<String> = Vec::new();
    let mut invalid = false;
    for item in items {
        let name = match item {
            serde_json::Value::String(s) => s.trim().to_owned(),
            serde_json::Value::Number(n) => n.to_string(),
            _ => {
                invalid = true;
                continue;
            }
        };
        if !is_input_name(&name) {
            invalid = true;
            continue;
        }
        if !names
            .iter()
            .any(|n| variable_name(n) == variable_name(&name))
        {
            names.push(name);
        }
    }
    (names, invalid)
}

/// Whether `name` can be an input: not empty, one line, no `:`, `{` or `}`, and not one of the
/// template variables (R-3.1.76), which it would hide.
#[must_use]
pub fn is_input_name(name: &str) -> bool {
    !variable_name(name).is_empty()
        && !name.contains([':', '{', '}', '\n', '\r'])
        && !is_variable(name)
}

/// What a run's steps are made with (R-3.1.78).
#[derive(Debug, Clone, Copy)]
pub struct RunVars<'a> {
    /// The inputs' values by name, as given (empty values are left out).
    pub inputs: &'a [(String, String)],
    /// The day the steps are added: `{{date}}` and what `@due(+2d)` counts from.
    pub date: Date,
    /// `{{time}}`.
    pub time: Time,
    /// `{{title}}`: the run's title.
    pub title: &'a str,
    /// The wiki link target that names the procedure from the run's note: a same-note heading
    /// link `[[#Section]]` becomes `[[<link>#Section]]`. `None` leaves them as written.
    pub link: Option<&'a str>,
}

/// The date tokens whose relative values (`+2d`) a run makes dates (R-3.1.77).
const RELATIVE_KEYS: [KnownKey; 3] = [KnownKey::Start, KnownKey::Due, KnownKey::Remind];

/// The text the steps `steps` of the procedure `note` go into a run as (R-3.1.78): each step's
/// item (its subtasks and description) dedented to the left margin, in order, with every `@id`
/// dropped (R-3.1.76's [`strip_ids`]), every task written open ([`reopened`]), same-note
/// heading links pointed at the procedure,
/// `{{…}}` filled in from the inputs and the template variables (an input without a value
/// stays as written), and `@start`, `@due` and `@remind` values relative to `vars.date`
/// (`+2d`, `-1w`, `+1m`) made dates. Each line ends in `\n`; empty without steps.
#[must_use]
pub fn run_steps(note: &ParsedNote, steps: &[usize], vars: &RunVars<'_>) -> String {
    let src = note.source();
    let mut block = String::new();
    for &i in steps {
        if let Some(t) = note.tasks.get(i) {
            block.push_str(&dedented_block(src, t));
        }
    }
    if block.is_empty() {
        return block;
    }
    let block = reopened(&strip_ids(&block));
    let block = match vars.link {
        Some(link) => point_heading_links(&block, link),
        None => block,
    };
    let template = TemplateVars {
        title: vars.title.to_owned(),
        date: vars.date,
        time: vars.time,
    };
    let lookup = |name: &str| {
        vars.inputs
            .iter()
            .find(|(n, v)| variable_name(n) == name && !v.is_empty())
            .map(|(_, v)| v.clone())
    };
    let block = expand_variables_with(&block, &template, &lookup).text;
    relative_dates(&block, vars.date)
}

/// `text` with every task open (R-3.1.78): a ticked or cancelled step is written `[ ]`, and every
/// `@done(…)` and `@cancelled(…)` token is dropped, so a run's steps (and a branch's) are always
/// open whatever the procedure note says. Nothing else on a line changes.
fn reopened(text: &str) -> String {
    let parsed = ParsedNote::parse(scratch_path(), text);
    let done = KnownKey::Done.as_str();
    let cancelled = KnownKey::Cancelled.as_str();
    let edits: Vec<Edit> = parsed
        .tasks
        .iter()
        // `@continued` is the run's own mark that a branch is in (R-3.1.79): one copied from the
        // procedure would keep its option from ever adding its branch.
        .filter(|t| {
            t.status != TaskStatus::Open
                || t.token(done).is_some()
                || t.token(cancelled).is_some()
                || t.token(CONTINUED_KEY).is_some()
        })
        .filter_map(|t| {
            let span = t.location.line_span;
            let line = text.get(span.range())?;
            let line = set_status_in_line(line, TaskStatus::Open).ok()?;
            let line = remove_token_in_line(&line, done).ok()?;
            let line = remove_token_in_line(&line, cancelled).ok()?;
            let line = remove_token_in_line(&line, CONTINUED_KEY).ok()?;
            Some(Edit::replace(span, line))
        })
        .collect();
    apply_edits(text, &edits).unwrap_or_else(|_| text.to_owned())
}

/// `text` with every same-note wiki heading link (`[[#Section]]`, `![[#Section]]`) naming
/// `link`'s note instead: `[[<link>#Section]]`.
fn point_heading_links(text: &str, link: &str) -> String {
    let parsed = ParsedNote::parse(scratch_path(), text);
    let edits: Vec<Edit> = parsed
        .links
        .iter()
        .filter(|l| {
            l.syntax == LinkSyntax::Wiki
                && l.target.is_empty()
                && l.heading.is_some()
                && matches!(l.kind, LinkKind::Heading | LinkKind::Embed)
        })
        .filter_map(|l| {
            let raw = text.get(l.span.range())?;
            let open = if raw.starts_with("![[") { 3 } else { 2 };
            Some(Edit::insert(l.span.start + open, link))
        })
        .collect();
    apply_edits(text, &edits).unwrap_or_else(|_| text.to_owned())
}

/// `text` with each task's relative `@start`, `@due` and `@remind` values made dates counted
/// from `from` (R-3.1.77).
fn relative_dates(text: &str, from: Date) -> String {
    let parsed = ParsedNote::parse(scratch_path(), text);
    let mut edits = Vec::new();
    for task in &parsed.tasks {
        for token in &task.tokens {
            let relative = RELATIVE_KEYS.iter().any(|k| k.as_str() == token.key);
            let Some(day) = token
                .value
                .as_deref()
                .filter(|_| relative)
                .and_then(|v| relative_date(v.trim(), from))
            else {
                continue;
            };
            edits.push(Edit::replace(token.span, format!("@{}({day})", token.key)));
        }
    }
    apply_edits(text, &edits).unwrap_or_else(|_| text.to_owned())
}

/// The `Inputs:` lines a run's task gets (R-3.1.78): the marker, then `- <name>: <value>` for
/// each input with a value, in the procedure's order; empty when none has one. At the left
/// margin, each line ending in `\n`.
#[must_use]
pub fn inputs_lines(inputs: &[(String, String)]) -> String {
    let given: Vec<&(String, String)> = inputs.iter().filter(|(_, v)| !v.is_empty()).collect();
    if given.is_empty() {
        return String::new();
    }
    let mut out = format!("{INPUTS_MARKER}\n");
    for (name, value) in given {
        let _ = writeln!(out, "- {name}: {value}");
    }
    out
}

/// The inputs a run's task records (R-3.1.78): the bullets `- <name>: <value>` right below its
/// first `Inputs:` description line, in order; empty without one.
#[must_use]
pub fn read_inputs(task: &Task) -> Vec<(String, String)> {
    let mut lines = task.description.iter();
    if !lines.any(|l| l.text.trim() == INPUTS_MARKER) {
        return Vec::new();
    }
    lines.map_while(|l| input_item(&l.text)).collect()
}

/// A description line's text as an input, `- <name>: <value>`, else `None` (R-3.1.78).
fn input_item(text: &str) -> Option<(String, String)> {
    let item = text.trim_start().strip_prefix("- ")?;
    let (name, value) = item.split_once(':')?;
    Some((name.trim().to_owned(), value.trim().to_owned()))
}

/// The lines of a run's task's `Inputs:` block (R-3.1.78): its first `Inputs:` description line
/// and the inputs [`read_inputs`] reads below it, as the first and last line, 1-based; `None` for
/// a task without `@procedure` or without the line.
#[must_use]
pub fn inputs_lines_of(task: &Task) -> Option<(u32, u32)> {
    task.token(RUN_KEY)?;
    let at = task
        .description
        .iter()
        .position(|l| l.text.trim() == INPUTS_MARKER)?;
    let below = task.description[at + 1..]
        .iter()
        .take_while(|l| input_item(&l.text).is_some())
        .count();
    Some((task.description[at].line, task.description[at + below].line))
}

/// The run `index` is in: the nearest of the task and its ancestors with `@procedure`
/// (R-3.1.78).
#[must_use]
pub fn run_root(note: &ParsedNote, index: usize) -> Option<usize> {
    let mut at = Some(index);
    let mut seen = 0;
    while let Some(i) = at {
        let task = note.tasks.get(i)?;
        if task.token(RUN_KEY).is_some() {
            return Some(i);
        }
        at = task.parent;
        seen += 1;
        if seen > note.tasks.len() {
            return None;
        }
    }
    None
}

/// The procedure a run's task names: its `@procedure` value, trimmed.
#[must_use]
pub fn run_procedure(task: &Task) -> Option<&str> {
    task.token(RUN_KEY)
        .and_then(|t| t.value.as_deref())
        .map(str::trim)
        .filter(|v| !v.is_empty())
}

/// The tasks in the subtree of `root`, itself excluded, in document order.
#[must_use]
pub fn subtree(note: &ParsedNote, root: usize) -> Vec<usize> {
    let Some(r) = note.tasks.get(root) else {
        return Vec::new();
    };
    let span = r.location.span;
    (root + 1..note.tasks.len())
        .take_while(|&i| span.contains(note.tasks[i].location.span))
        .collect()
}

/// What a decided decision of a run does next (R-3.1.79).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Branch {
    /// Nothing to add: the decision is open, its ticked option has no section, or its branch
    /// is in the run already.
    None,
    /// The ticked option's section is to be added: the option's task and the section's name.
    Pending {
        /// The option's task.
        option: usize,
        /// The section.
        section: String,
    },
    /// Done with more than one option ticked: which one is meant is not known, so nothing is
    /// added until all but one are unticked.
    Ambiguous,
}

/// What the decision `d` of a run does next (R-3.1.79).
#[must_use]
pub fn branch_of(note: &ParsedNote, d: &Decision) -> Branch {
    let done = note
        .tasks
        .get(d.task)
        .is_some_and(|t| t.status == TaskStatus::Done);
    if !done {
        return Branch::None;
    }
    let ticked: Vec<&Choice> = d.options.iter().filter(|o| o.ticked).collect();
    match ticked.as_slice() {
        [one] => match (&one.section, one.continued) {
            (Some(section), false) => Branch::Pending {
                option: one.task,
                section: section.clone(),
            },
            _ => Branch::None,
        },
        [] => Branch::None,
        _ => Branch::Ambiguous,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
pub(crate) mod tests;
