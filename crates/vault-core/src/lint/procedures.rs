// SPDX-License-Identifier: AGPL-3.0-or-later
//! The procedure checks (R-3.1.80): in a procedure, an option naming no section, a `{{…}}` that
//! is no input, and an `inputs:` that is no list of names; in a run, a `@procedure` naming no
//! procedure, a decided decision whose branch is not in the run yet, and a section added more
//! than [`LOOP_PASSES`] times.

use std::collections::BTreeMap;

use super::{Code, Diagnostic, diag};
use crate::format::ParsedNote;
use crate::format::procedure::{
    Branch, LOOP_PASSES, Procedure, branch_of, decision_at, run_procedure, subtree,
};
use crate::format::template::{is_variable, variable_name};
use crate::model::Span;
use crate::model::fold::fold;
use crate::ops::NoteSet;
use crate::paths::VaultPath;

/// Every procedure and run check of the vault, on `set` with the procedures' tasks in it. A
/// run written in a note in `templates` (R-3.1.75) or in a procedure (R-3.1.77) is none: its
/// tasks are no tasks, so it gets no run checks.
pub(super) fn lint_procedures(
    set: &NoteSet<'_>,
    templates: Option<&VaultPath>,
    out: &mut Vec<Diagnostic>,
) {
    for n in set.notes() {
        if let Some(p) = Procedure::read(n) {
            lint_procedure(n, &p, out);
        }
        if crate::ops::hides_tasks(templates, n) {
            continue;
        }
        for (root, t) in n.tasks.iter().enumerate() {
            if t.token(crate::format::procedure::RUN_KEY).is_some() {
                lint_run(set, n, root, out);
            }
        }
    }
}

fn lint_procedure(n: &ParsedNote, p: &Procedure, out: &mut Vec<Diagnostic>) {
    out.extend(procedure_problems(n, p).into_iter().map(|(d, _)| d));
}

/// The per-note problems of the procedure `p` read from `n` (R-3.1.80): an `inputs:` that is no
/// list of names, an option naming no `##` section, a `{{…}}` in a step that is no input. Each
/// with the section or input it names (`None` for `inputs:`), which the app's message names
/// (`session::procedure_check`, R-3.10.52); lint reports the same diagnostics, so the two never
/// disagree.
pub(crate) fn procedure_problems(
    n: &ParsedNote,
    p: &Procedure,
) -> Vec<(Diagnostic, Option<String>)> {
    let path = n.path.as_str();
    let mut out = Vec::new();
    if p.inputs_invalid {
        out.push((
            diag(
                Code::ProcedureInvalidInputs,
                path,
                Some(n),
                n.frontmatter.as_ref().map(|f| f.span),
                "`inputs:` is a list of names (no `:`, `{`, `}` or line break, and none of \
                 title, date, time or cursor)"
                    .to_owned(),
            ),
            None,
        ));
    }
    for d in &p.decisions {
        for o in &d.options {
            let Some(section) = &o.section else { continue };
            if p.section(section).is_none() {
                out.push((
                    diag(
                        Code::ProcedureMissingSection,
                        path,
                        Some(n),
                        Some(n.tasks[o.task].location.line_span),
                        format!(
                            "the option points at `{section}`, which is no `##` section of the procedure"
                        ),
                    ),
                    Some(section.clone()),
                ));
            }
        }
    }
    let steps = p
        .main
        .iter()
        .chain(p.sections.iter().flat_map(|s| s.steps.iter()));
    for &i in steps {
        let span = n.tasks[i].location.span;
        let text = &n.source()[span.range()];
        for (at, inner) in placeholders(text) {
            if is_variable(inner) || p.input(inner).is_some() {
                continue;
            }
            let start = span.start + at;
            out.push((
                diag(
                    Code::ProcedureUnknownInput,
                    path,
                    Some(n),
                    Some(Span::new(start, start + inner.len() + 4)),
                    format!(
                        "`{{{{{inner}}}}}` is no input of the procedure (`inputs:`) and no template \
                         variable, so a run keeps it as written"
                    ),
                ),
                Some(inner.trim().to_owned()),
            ));
        }
    }
    out
}

/// Each `{{…}}` on one line of `text`: its offset and the text inside.
fn placeholders(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(close) = text[pos..].find("}}").map(|c| pos + c) {
        if let Some(open) = text[pos..close].rfind("{{").map(|o| pos + o) {
            let inner = &text[open + 2..close];
            if !inner.contains(['\n', '\r']) && !variable_name(inner).is_empty() {
                out.push((open, inner));
            }
        }
        pos = close + 2;
    }
    out
}

fn lint_run(set: &NoteSet<'_>, n: &ParsedNote, root: usize, out: &mut Vec<Diagnostic>) {
    let path = n.path.as_str();
    let task = &n.tasks[root];
    let named = run_procedure(task).unwrap_or("");
    let procedure = set
        .resolve_wiki(named)
        .and_then(|p| Procedure::read(p).map(|r| (p, r)));
    if procedure.is_none() {
        let span = task
            .token(crate::format::procedure::RUN_KEY)
            .map_or(task.location.line_span, |t| t.span);
        out.push(diag(
            Code::UnknownProcedure,
            path,
            Some(n),
            Some(span),
            format!("`{named}` names no procedure (a note with `type: procedure`), so the run cannot continue"),
        ));
    }
    let mut passes: BTreeMap<String, (String, usize)> = BTreeMap::new();
    for i in subtree(n, root) {
        let Some(d) = decision_at(n, i) else { continue };
        for o in d.options.iter().filter(|o| o.continued) {
            if let Some(s) = &o.section {
                passes.entry(fold(s)).or_insert_with(|| (s.clone(), 0)).1 += 1;
            }
        }
        let span = Some(n.tasks[i].location.line_span);
        match branch_of(n, &d) {
            Branch::None => {}
            Branch::Ambiguous => out.push(diag(
                Code::ProcedureBranchPending,
                path,
                Some(n),
                span,
                "the decision is done with several options ticked; untick all but the one \
                 chosen, then `allmend lint --fix` adds its branch"
                    .to_owned(),
            )),
            Branch::Pending { section, .. } => {
                let found = procedure
                    .as_ref()
                    .is_some_and(|(_, p)| p.section(&section).is_some());
                let message = if found {
                    format!(
                        "the branch `{section}` is not in the run yet; `allmend lint --fix` adds it"
                    )
                } else {
                    format!(
                        "the branch `{section}` is not in the run, and the procedure has no such section to add"
                    )
                };
                out.push(diag(
                    Code::ProcedureBranchPending,
                    path,
                    Some(n),
                    span,
                    message,
                ));
            }
        }
    }
    for (name, count) in passes.values() {
        if *count > LOOP_PASSES {
            out.push(diag(
                Code::ProcedureLoop,
                path,
                Some(n),
                Some(task.location.line_span),
                format!("the section `{name}` was added to the run {count} times"),
            ));
        }
    }
}
