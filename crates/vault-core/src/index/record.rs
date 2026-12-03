// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the index keeps per file: plain, serialisable records extracted from a [`ParsedNote`].

use serde::{Deserialize, Serialize};

use crate::format::ParsedNote;
use crate::ids::{NoteId, TaskId};
use crate::model::{DateValue, LinkKind, LinkSyntax, Priority, Span, Task, TaskStatus};
use crate::paths::VaultPath;
use crate::vault::ContentHash;

/// One indexed file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FileEntry {
    pub path: VaultPath,
    pub hash: ContentHash,
    pub source: String,
    /// Where the body starts (after the frontmatter).
    pub body_start: usize,
    pub title: String,
    pub id: Option<NoteId>,
    pub note_type: Option<String>,
    /// The frontmatter `key`.
    pub key: Option<String>,
    pub status: Option<String>,
    /// The frontmatter `title` (a project's title, R-3.1.36).
    pub title_field: Option<String>,
    /// Frontmatter tags, then body tags, each once.
    pub tags: Vec<String>,
    pub tasks: Vec<TaskRecord>,
    pub links: Vec<LinkRecord>,
    /// `query` blocks: their first line and their text.
    pub queries: Vec<(u32, String)>,
    /// Headings: their line and their text.
    pub headings: Vec<(u32, String)>,
}

/// One task, with its tokens already read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TaskRecord {
    pub line: u32,
    pub status: TaskStatus,
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    /// Every token: key and value (`None` for a flag).
    pub tokens: Vec<(String, Option<String>)>,
    pub parent: Option<usize>,
    pub id: Option<TaskId>,
    /// `@due`, `@start`, `@done` and `@cancelled` as written; their day depends on the viewer's zone
    /// (R-3.2.5), so it is read per query ([`super::TaskRef`]).
    pub due: Option<DateValue>,
    pub start: Option<DateValue>,
    pub done: Option<DateValue>,
    pub cancelled: Option<DateValue>,
    pub priority: Option<Priority>,
    /// `@status` as written, trimmed (R-3.1.65), whatever the checkbox says.
    pub status_token: Option<String>,
    pub assignees: Vec<String>,
    /// Every `@blocked-by` value, trimmed, each once in written order (R-3.1.70).
    pub blocked_by: Vec<String>,
    pub project_token: Option<String>,
    pub heading_path: Vec<String>,
}

/// One link in a note, with the task it is written in (its line or description), if any.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LinkRecord {
    pub kind: LinkKind,
    pub markdown: bool,
    pub target: String,
    pub heading: Option<String>,
    pub task: Option<usize>,
    pub span: Span,
}

impl FileEntry {
    /// Extracts the records from a parsed note.
    pub fn from_parsed(parsed: &ParsedNote, hash: ContentHash) -> Self {
        let note = parsed.note();
        let mut tags: Vec<String> = Vec::new();
        for t in note.tags.iter().chain(parsed.tags.iter().map(|o| &o.tag)) {
            if !tags.iter().any(|x| x == t.as_str()) {
                tags.push(t.as_str().to_owned());
            }
        }
        let links = parsed
            .links
            .iter()
            .map(|l| LinkRecord {
                kind: l.kind,
                markdown: l.syntax == LinkSyntax::Markdown,
                target: l.target.clone(),
                heading: l.heading.clone(),
                task: owning_task(&parsed.tasks, l.span),
                span: l.span,
            })
            .collect();
        FileEntry {
            path: parsed.path.clone(),
            hash,
            source: parsed.source().to_owned(),
            body_start: parsed.frontmatter.as_ref().map_or(0, |f| f.span.end),
            title: parsed.title.clone(),
            id: note.id.clone(),
            note_type: note.note_type.clone(),
            key: note.key.clone(),
            status: note.status.clone(),
            title_field: note.title_field.clone(),
            tags,
            tasks: parsed.tasks.iter().map(TaskRecord::from_task).collect(),
            links,
            queries: parsed
                .query_blocks
                .iter()
                .map(|q| (q.line, q.query.clone()))
                .collect(),
            headings: parsed
                .headings
                .iter()
                .map(|h| (h.line, h.text.clone()))
                .collect(),
        }
    }

    /// The note's body text, without the frontmatter.
    pub fn body(&self) -> &str {
        self.source.get(self.body_start..).unwrap_or("")
    }
}

impl TaskRecord {
    fn from_task(task: &Task) -> Self {
        TaskRecord {
            line: task.location.line,
            status: task.status,
            title: task.title.clone(),
            description: task
                .description
                .iter()
                .map(|d| d.text.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            tags: task.tags.iter().map(|t| t.as_str().to_owned()).collect(),
            tokens: task
                .tokens
                .iter()
                .map(|t| (t.key.clone(), t.value.clone()))
                .collect(),
            parent: task.parent,
            id: task.id(),
            due: task.due(),
            start: task.start(),
            done: task.done(),
            cancelled: task.cancelled(),
            priority: task.priority(),
            status_token: task.status_token().map(str::to_owned),
            assignees: task.assignees().into_iter().map(str::to_owned).collect(),
            blocked_by: task.blocked_by().into_iter().map(str::to_owned).collect(),
            project_token: task.project().map(str::to_owned),
            heading_path: task.location.heading_path.clone(),
        }
    }
}

/// The task a link is written in: the innermost task whose line or description holds it.
fn owning_task(tasks: &[Task], span: Span) -> Option<usize> {
    tasks.iter().enumerate().rev().find_map(|(i, t)| {
        let on_line = t.location.line_span.contains(span);
        let in_description = t.description.iter().any(|d| d.span.contains(span));
        (on_line || in_description).then_some(i)
    })
}
