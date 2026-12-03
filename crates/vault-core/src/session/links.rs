// SPDX-License-Identifier: AGPL-3.0-or-later
//! Links the app writes and shows (R-3.10.38; docs/proposals/friendlier-linking.md §3.1): the
//! core alone writes link syntax, and every link it writes is checked to resolve back to what was
//! picked, by parsing it and resolving it with the vault's one resolver (R-3.1.49).

use super::Session;
use super::api::{LinkPreview, LinkQuery, LinkState, LinkTo};
use super::error::ApiError;
use super::files::file_kind;
use crate::format::ParsedNote;
use crate::ids::TaskId;
use crate::index::{LinkRef, LinkTarget};
use crate::model::LinkKind;
use crate::paths::VaultPath;
use crate::query::TaskView as _;

/// Whether `s` can stand inside `[[…]]` as a target or a heading: no brackets, no `|` (which
/// starts a link's text), no `#` (which starts a heading) and no line break.
pub(super) fn wiki_safe(s: &str) -> bool {
    !s.is_empty() && !s.contains(['[', ']', '|', '#', '\n', '\r'])
}

/// Why `text` can't be a link's text (R-3.1.23): `[`, `]` or a line break.
fn text_refusal(text: &str) -> Option<ApiError> {
    text.contains(['[', ']', '\n', '\r']).then(|| {
        ApiError::invalid("a link's text can't hold `[`, `]` or a line break").with_field("text")
    })
}

impl Session {
    /// What to write inside `[[…]]` so the link resolves back to `note` (R-3.10.38): its title
    /// when the title resolves to it, else its file name without `.md`, else its path without
    /// `.md`; `None` when none of them does (a name with `#`, `|` or a bracket in it).
    #[must_use]
    pub fn link_target(&self, note: &VaultPath) -> Option<String> {
        let title = self.notes.get(note).map(|n| n.title.clone());
        let stem = note.file_name().strip_suffix(".md").map(str::to_owned);
        let path = note.as_str().strip_suffix(".md").map(str::to_owned);
        [title, stem, path]
            .into_iter()
            .flatten()
            .find(|c| wiki_safe(c) && self.index.resolve_name(c).as_ref() == Some(note))
    }

    /// The text of a link from the note at `from` to `to` (R-3.10.38): `[[T]]`, `[[T|text]]`,
    /// `[[T#Heading]]`, `[[@id]]` or `[text](https://…)`; `text` only when it differs from what
    /// the link's chip would show anyway, and never in a table cell (R-3.1.69). The link is
    /// parsed and resolved before it is given, so it always points at `to`.
    ///
    /// # Errors
    /// `invalid` (field `text`) for a text with `[`, `]` or a line break; `invalid` for a note
    /// no wiki link can name, a heading or an address that can't be written, or a task with no
    /// `@id` (give it one first, `Op::EnsureId`); `not_found` for a missing note or task.
    pub fn link_for(
        &self,
        from: &VaultPath,
        to: &LinkTo,
        text: Option<&str>,
        in_table_cell: bool,
    ) -> Result<String, ApiError> {
        let text = text
            .map(str::trim)
            .filter(|t| !t.is_empty() && !in_table_cell);
        if let Some(t) = text
            && let Some(refused) = text_refusal(t)
        {
            return Err(refused);
        }
        let (written, expected, heading) = match to {
            LinkTo::Note { path, heading } => {
                let note = self
                    .notes
                    .get(path)
                    .ok_or_else(|| ApiError::not_found(format!("no note `{path}`")))?;
                let target = self.link_target(path).ok_or_else(|| {
                    ApiError::invalid(format!(
                        "`{path}` has `#`, `|` or a bracket in its name, so no link can name it"
                    ))
                })?;
                if let Some(h) = heading
                    && !wiki_safe(h)
                {
                    return Err(ApiError::invalid(
                        "a heading with `#`, `|` or a bracket can't be linked to",
                    ));
                }
                let inner = match heading {
                    Some(h) => format!("{target}#{h}"),
                    None => target,
                };
                // The chip of a plain note link shows the note's title: the same text adds nothing.
                let text = text.filter(|t| heading.is_some() || *t != note.title);
                let written = match text {
                    Some(t) => format!("[[{inner}|{t}]]"),
                    None => format!("[[{inner}]]"),
                };
                (written, LinkTarget::Note(path.clone()), heading.clone())
            }
            LinkTo::Task { id } => {
                let task = self
                    .index
                    .task_by_id(id)
                    .ok_or_else(|| ApiError::not_found(format!("no task `{id}`")))?;
                let text = text.filter(|t| *t != task.title());
                let written = match text {
                    Some(t) => format!("[[@{id}|{t}]]"),
                    None => format!("[[@{id}]]"),
                };
                let at = LinkTarget::Task(task.note_path().clone(), task.position());
                (written, at, None)
            }
            LinkTo::File { path } => {
                if !self.files.paths().any(|p| p == path) {
                    return Err(ApiError::not_found(format!("no file `{path}`")));
                }
                if !wiki_safe(path.as_str()) {
                    return Err(ApiError::invalid(format!(
                        "`{path}` has `#`, `|` or a bracket in its name, so no link can name it"
                    )));
                }
                let written = match text.filter(|t| *t != path.file_name()) {
                    Some(t) => format!("[[{path}|{t}]]"),
                    None => format!("[[{path}]]"),
                };
                (written, LinkTarget::File(path.clone()), None)
            }
            LinkTo::Web { address } => {
                let ok = (address.starts_with("https://") || address.starts_with("http://"))
                    && !address.contains(|c: char| {
                        c.is_whitespace() || matches!(c, '(' | ')' | '<' | '>')
                    });
                if !ok {
                    return Err(ApiError::invalid(
                        "a web link's address starts with http:// or https:// and has no spaces or brackets",
                    )
                    .with_field("address"));
                }
                // In a table cell a `|` ends the cell (R-3.1.69): the address's is written
                // percent-encoded, `%7C`, which the browser reads as the same address (review
                // question delta1#2; assumed 2026-11-30, not confirmed).
                let written = if in_table_cell {
                    address.replace('|', "%7C")
                } else {
                    address.clone()
                };
                let shown = text
                    .filter(|t| !(in_table_cell && t.contains('|')))
                    .unwrap_or(&written);
                return Self::checked_web(from, &format!("[{shown}]({written})"), &written);
            }
        };
        self.checked(from, &written, &expected, heading.as_deref())
    }

    /// `written` if, parsed in `from`, it is one link resolving to `expected` with `heading`.
    fn checked(
        &self,
        from: &VaultPath,
        written: &str,
        expected: &LinkTarget,
        heading: Option<&str>,
    ) -> Result<String, ApiError> {
        let parsed = ParsedNote::parse(from.clone(), written);
        let ok = match parsed.links.as_slice() {
            [link] => {
                let r = LinkRef {
                    kind: link.kind,
                    syntax: link.syntax,
                    target: link.target.clone(),
                };
                self.resolve_link(from, &r).as_ref() == Some(expected)
                    && link.heading.as_deref() == heading
            }
            _ => false,
        };
        if ok {
            Ok(written.to_owned())
        } else {
            Err(ApiError::invalid(
                "this can't be written as a link that points where it should",
            ))
        }
    }

    fn checked_web(from: &VaultPath, written: &str, address: &str) -> Result<String, ApiError> {
        let parsed = ParsedNote::parse(from.clone(), written);
        match parsed.links.as_slice() {
            [link] if link.kind == LinkKind::External && link.target == address => {
                Ok(written.to_owned())
            }
            _ => {
                Err(ApiError::invalid("this address can't be written as a link")
                    .with_field("address"))
            }
        }
    }

    /// What each of `links`, written in `from`, points at now, for chips (R-3.10.38): from the
    /// index alone, in order, one state per link.
    #[must_use]
    pub fn link_states(&self, from: &VaultPath, links: &[LinkQuery]) -> Vec<LinkState> {
        links.iter().map(|q| self.link_state(from, q)).collect()
    }

    pub(super) fn link_state(&self, from: &VaultPath, q: &LinkQuery) -> LinkState {
        let from = q.from.as_ref().unwrap_or(from);
        if q.kind == LinkKind::External {
            return LinkState::Web {
                address: q.target.clone(),
            };
        }
        let r = LinkRef {
            kind: q.kind,
            syntax: q.syntax,
            target: q.target.clone(),
        };
        match self.resolve_link(from, &r) {
            Some(LinkTarget::Note(path)) => {
                let note = self.notes.get(&path);
                LinkState::Note {
                    title: note.map_or_else(|| path.as_str().to_owned(), |n| n.title.clone()),
                    // The vault's one heading match, as lint and context packs use (R-3.1.49).
                    heading_found: q
                        .heading
                        .as_ref()
                        .map(|h| note.is_some_and(|n| n.has_heading(h))),
                    path,
                }
            }
            Some(LinkTarget::Task(path, i)) => match self.index.task(&path, i) {
                Some(t) => LinkState::Task {
                    title: t.title().to_owned(),
                    status: t.checkbox(),
                    status_name: t.shown_status().map(str::to_owned),
                    blocked: t.is_blocked(),
                    // Without `stale`, which reads history: chips read the index alone.
                    held_by: self.hold_by(&path, i).map_or_else(Vec::new, |h| h.by),
                    line: t.line(),
                    path,
                },
                None => LinkState::Missing,
            },
            Some(LinkTarget::File(path)) => LinkState::File {
                file_kind: file_kind(&path),
                path,
            },
            None => LinkState::Missing,
        }
    }

    /// What a preview card shows for a link written in `from` (R-3.10.38), on hover or focus:
    /// a note's title, folder and first lines; a task's detail; a web address as it is; `None`
    /// for a link that points nowhere.
    #[must_use]
    pub fn link_preview(&self, from: &VaultPath, link: &LinkQuery) -> Option<LinkPreview> {
        match self.link_state(from, link) {
            LinkState::Note { path, title, .. } => {
                let note = self.notes.get(&path)?;
                Some(LinkPreview::Note {
                    folder: path.parent().map(|p| p.as_str().to_owned()),
                    lines: self.preview_lines(note),
                    title,
                    path,
                })
            }
            LinkState::Task { path, line, .. } => {
                let id = TaskId::parse(link.target.trim()).ok();
                let address = super::api::TaskAddress {
                    vault: self.id.clone(),
                    path,
                    line,
                    id,
                };
                self.get_task(&address)
                    .ok()
                    .map(|t| LinkPreview::Task { task: Box::new(t) })
            }
            LinkState::Web { address } => Some(LinkPreview::Web { address }),
            LinkState::File { path, file_kind } => Some(LinkPreview::File { path, file_kind }),
            LinkState::Missing => None,
        }
    }
}
