// SPDX-License-Identifier: AGPL-3.0-or-later
//! The decision handoff read back (R-3.10.31; docs/proposals/agent-collaboration.md "Summary"
//! 5, step 4): what each blocker of a task answered, its Outcome, its ticked options and the
//! notes they link to, so an agent reads a person's decision in one call (MCP `get_task`, the
//! CLI's `show`, the app's detail panel).

use std::collections::HashSet;

use super::Session;
use super::api::{ANSWER_NOTE_TEXT_BYTES, Answer, AnswerNote};
use crate::index::{LinkTarget, RelatedTask, TaskRef as IndexTask};
use crate::model::{Span, TaskStatus};
use crate::paths::VaultPath;

impl Session {
    /// What each blocker of `t` that resolves answered, in its `@blocked-by` order (R-3.10.31).
    /// A missing blocker has no answer; an open one may have ticked options already.
    #[must_use]
    pub fn answers(&self, t: &IndexTask<'_>) -> Vec<Answer> {
        t.blockers()
            .into_iter()
            .filter_map(|b| {
                let blocker = self.index.resolve_blocker(&b.id)?;
                let mut answer = self.answer_of(blocker.note_path(), blocker.position())?;
                answer.id = b.id;
                Some(answer)
            })
            .collect()
    }

    /// The answer task `index` of `path` holds (R-3.10.31), `None` when the note or task is gone.
    #[must_use]
    pub fn answer_of(&self, path: &VaultPath, index: usize) -> Option<Answer> {
        let note = self.notes.get(path)?;
        let task = note.tasks.get(index)?;
        let outcome = note.outcome(index);
        let ticked: Vec<(RelatedTask, Span)> = task
            .subtasks
            .iter()
            .filter_map(|&i| {
                let sub = note.tasks.get(i)?;
                (sub.status == TaskStatus::Done).then(|| {
                    (
                        RelatedTask {
                            line: sub.location.line,
                            id: sub.id(),
                            title: sub.title.clone(),
                            status: sub.status,
                        },
                        sub.location.line_span,
                    )
                })
            })
            .collect();
        // The lines whose links are the answer's: the Outcome's, then each ticked option's.
        let spans: Vec<Span> = outcome
            .iter()
            .map(|o| o.span)
            .chain(ticked.iter().map(|(_, s)| *s))
            .collect();
        let mut seen = HashSet::new();
        let notes = self
            .index
            .links_from(path)
            .into_iter()
            .filter_map(|l| {
                let at = spans.iter().position(|s| s.contains(l.span))?;
                match l.resolved? {
                    LinkTarget::Note(p) => Some((at, l.span.start, p)),
                    LinkTarget::Task(..) | LinkTarget::File(_) => None,
                }
            })
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .filter(|(_, _, p)| seen.insert(p.clone()))
            .filter_map(|(_, _, p)| {
                let linked = self.notes.get(&p)?;
                let text = linked.source();
                Some(AnswerNote {
                    title: linked.title.clone(),
                    text: (text.len() <= ANSWER_NOTE_TEXT_BYTES).then(|| text.to_owned()),
                    path: p,
                })
            })
            .collect();
        Some(Answer {
            id: task.id().map_or_else(String::new, |i| i.to_string()),
            outcome: outcome.map(|o| o.text),
            ticked: ticked.into_iter().map(|(r, _)| r).collect(),
            notes,
        })
    }
}
