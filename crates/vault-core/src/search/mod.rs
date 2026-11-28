//! Ranked full-text search (R-3.2.29; docs/proposals/search-and-rag.md step 1): the app's search
//! and quick open, MCP `search`, `mimirbase search`. Notes and tasks in a Tantivy index per device
//! (`engine`, not in the web build), with words split, stemmed, matched and highlighted here so
//! the index and the snippets agree. The session ([`crate::session::Session::search`]) applies the
//! query-language filter and builds the hits.
//!
//! The suggestion search (`[[`, the capture pickers) is the index's own (R-3.2.24).

#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod engine;
pub(crate) mod language;
pub(crate) mod plan;
pub(crate) mod snippet;
pub(crate) mod words;

#[cfg(test)]
mod tests;

use crate::format::ParsedNote;
use crate::paths::VaultPath;

/// One document of the index: a note, or one of its tasks.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Doc {
    /// The note.
    pub path: VaultPath,
    /// The task's position in the note, `None` for the note itself.
    pub task: Option<usize>,
}

/// Where an index is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))] // the web build keeps no index on disk
pub(crate) enum Storage {
    /// `.mimirbase/local/search/`.
    Disk,
    /// In memory, for this session only.
    Memory,
}

impl Storage {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Disk => "disk",
            Self::Memory => "memory",
        }
    }
}

/// What the index takes from one task.
#[derive(Debug, Clone)]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))] // the web build has no index to fill
pub(crate) struct TaskText<'a> {
    pub index: usize,
    pub title: &'a str,
    pub tags: Vec<&'a str>,
    pub description: String,
}

/// What the index takes from one note: its fields (R-3.2.29) and the version they are of.
#[derive(Debug, Clone)]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))] // the web build has no index to fill
pub(crate) struct NoteText<'a> {
    pub path: &'a VaultPath,
    /// The note's content hash, as hex.
    pub hash: String,
    pub title: &'a str,
    pub headings: Vec<&'a str>,
    /// Frontmatter tags, then body tags.
    pub tags: Vec<&'a str>,
    /// The text after the frontmatter.
    pub body: &'a str,
    /// The line the body starts on, 1-based.
    pub body_line: u32,
    pub tasks: Vec<TaskText<'a>>,
}

impl<'a> NoteText<'a> {
    /// A note's fields, `tags` being its frontmatter and body tags as the index lists them.
    pub(crate) fn new(note: &'a ParsedNote, hash: String, tags: Vec<&'a str>) -> Self {
        let source = note.source();
        let body_start = note.frontmatter.as_ref().map_or(0, |f| f.span.end);
        let body = source.get(body_start..).unwrap_or("");
        let body_line = source
            .get(..body_start)
            .map_or(0, |head| head.matches('\n').count());
        Self {
            path: &note.path,
            hash,
            title: &note.title,
            headings: note.headings.iter().map(|h| h.text.as_str()).collect(),
            tags,
            body,
            body_line: u32::try_from(body_line + 1).unwrap_or(u32::MAX),
            tasks: note
                .tasks
                .iter()
                .enumerate()
                .map(|(index, t)| TaskText {
                    index,
                    title: &t.title,
                    tags: t.tags.iter().map(crate::model::Tag::as_str).collect(),
                    description: t
                        .description
                        .iter()
                        .map(|d| d.text.as_str())
                        .collect::<Vec<_>>()
                        .join("\n"),
                })
                .collect(),
        }
    }
}

/// Whether a note is searched at all: never one under `.mimirbase/` (templates, settings).
pub(crate) fn searchable(path: &VaultPath) -> bool {
    !crate::paths::is_vault_dir(path)
}
