//! Links between notes, headings, tasks and files (R-3.1.23, R-3.1.24).

use serde::{Deserialize, Serialize};

use super::Span;
use crate::ids::TaskId;

/// What a link points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    /// A note (`[[Note title]]`, `[[path/to/note]]`, `[text](note.md)`).
    Note,
    /// A heading in a note (`[[Note#Heading]]`, `[text](note.md#heading)`); an empty target
    /// means the note the link is in (`[[#Heading]]`).
    Heading,
    /// A task, by id (`[[@t-8f2k]]`).
    Task,
    /// An embedded file or note (`![[image.png]]`, `![alt](image.png)`).
    Embed,
    /// A URL with a scheme (`https:`, `mailto:`) or starting with `//`; not part of the vault.
    External,
}

/// How a link was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkSyntax {
    /// `[[...]]` or `![[...]]`.
    Wiki,
    /// `[text](destination)` or `![alt](destination)`, including reference links and autolinks.
    Markdown,
}

/// A link written in a note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    /// What it points at.
    pub kind: LinkKind,
    /// How it was written.
    pub syntax: LinkSyntax,
    /// The target: a note title or path, a file path, a task id (`t-8f2k`), or a URL. Wiki
    /// targets are trimmed; markdown paths are percent-decoded.
    pub target: String,
    /// The heading part after `#`, if any.
    pub heading: Option<String>,
    /// The link text of a markdown link (`text` in `[text](x)`), if any.
    pub text: Option<String>,
    /// The bytes of the whole link in the note.
    pub span: Span,
}

impl Link {
    /// The task id a [`LinkKind::Task`] link points at, if it is valid.
    #[must_use]
    pub fn task_id(&self) -> Option<TaskId> {
        if self.kind == LinkKind::Task {
            TaskId::parse(&self.target).ok()
        } else {
            None
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn task_id_only_for_task_links() {
        let mut l = Link {
            kind: LinkKind::Task,
            syntax: LinkSyntax::Wiki,
            target: "t-8f2k".into(),
            heading: None,
            text: None,
            span: Span::new(0, 12),
        };
        assert_eq!(l.task_id().unwrap().as_str(), "t-8f2k");
        l.kind = LinkKind::Note;
        assert_eq!(l.task_id(), None);
        let json = serde_json::to_value(&l).unwrap();
        assert_eq!(json["kind"], "note");
        assert_eq!(json["syntax"], "wiki");
    }
}
