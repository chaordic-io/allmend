// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a note embed draws (R-3.10.40; docs/proposals/notes-round.md §3.3): the embedded note's
//! text, or the section under a heading, cut line by line from the note as the session has it and
//! parsed, with the embeds inside it resolved the same way to a depth of [`EMBED_DEPTH`]. A cycle,
//! a deeper embed, or one past the [`EMBED_NOTES`] budget draws as a link, so the work always
//! ends. No write; the app draws the result read-only.

use super::Session;
use super::api::{Embed, EmbedAt, LinkQuery, NoteEmbed};
use crate::format::{Heading, Line, ParsedNote};
use crate::index::{LinkRef, LinkTarget};
use crate::model::LinkKind;
use crate::paths::VaultPath;

/// How deep embeds draw: an embed in an embed in an embed (R-3.10.40; notes-round §Q10 (a)).
pub const EMBED_DEPTH: usize = 3;
/// The most lines one embedded note or section draws (R-3.10.40).
pub const EMBED_LINES: usize = 300;
/// The most notes one embed draws, itself and every embed inside it, in reading order: past
/// it an embed draws as a link (R-3.10.40), so a note of many embeds of notes of many embeds
/// stays bounded (at most this many times [`EMBED_LINES`] lines).
pub const EMBED_NOTES: usize = 50;

/// Where an embed stands: the notes drawn above it (the note it is written in first) and the
/// budget of notes left.
struct Walk {
    chain: Vec<VaultPath>,
    left: usize,
}

/// The lines `[first, end)` of `note` without blank lines at either end.
fn trimmed(note: &ParsedNote, mut first: usize, mut end: usize) -> (usize, usize) {
    let src = note.source();
    let blank = |l: &Line| src[l.start..l.content_end].trim().is_empty();
    let lines = note.lines();
    while first < end && lines.get(first).is_some_and(blank) {
        first += 1;
    }
    while end > first && lines.get(end - 1).is_some_and(blank) {
        end -= 1;
    }
    (first, end)
}

/// The index of the line `byte` is on.
fn line_index(lines: &[Line], byte: usize) -> usize {
    lines.partition_point(|l| l.end <= byte)
}

/// The line range (0-based, end exclusive) an embed of `note` draws: the section under the
/// first heading matching `heading` (ignoring case, as links match headings, R-3.1.49) to the
/// next heading of the same or a higher level; else the whole note after its frontmatter and,
/// when nothing comes before it, its title heading. `None` for a heading the note doesn't have.
fn section<'n>(
    note: &'n ParsedNote,
    heading: Option<&str>,
) -> Option<(usize, usize, Option<&'n Heading>)> {
    let lines = note.lines();
    if let Some(h) = heading {
        let i = note.find_heading(h)?;
        let found = &note.headings[i];
        let end = note.headings[i + 1..]
            .iter()
            .find(|x| x.level <= found.level)
            .map_or(lines.len(), |x| line_index(lines, x.span.start));
        let first = line_index(lines, found.span.end).min(end);
        return Some((first, end, Some(found)));
    }
    let body = note.frontmatter.as_ref().map_or(0, |f| f.span.end);
    let (mut first, end) = trimmed(note, line_index(lines, body), lines.len());
    if let Some(title) = note.headings.first()
        && title.level == 1
        && title.text == note.title
        && line_index(lines, title.span.start) == first
    {
        first = line_index(lines, title.span.end);
    }
    Some((first, end, None))
}

impl Session {
    /// What the embed `link`, written in the note at `from`, draws (R-3.10.40): the note it
    /// names, or that note's section under `link.heading`, with the embeds alone on their lines
    /// inside it resolved in turn; a cycle, an embed deeper than [`EMBED_DEPTH`] or past
    /// [`EMBED_NOTES`] notes as a link. Reads the index alone; deterministic.
    #[must_use]
    pub fn embed(&self, from: &VaultPath, link: &LinkQuery) -> Embed {
        let mut walk = Walk {
            chain: vec![from.clone()],
            left: EMBED_NOTES,
        };
        let r = LinkRef {
            kind: link.kind,
            syntax: link.syntax,
            target: link.target.clone(),
        };
        self.embed_in(&mut walk, from, &r, link.heading.as_deref())
    }

    /// `link`, written in the note at `from` (the last of `walk`'s chain), as [`Self::embed`].
    fn embed_in(
        &self,
        walk: &mut Walk,
        from: &VaultPath,
        link: &LinkRef,
        heading: Option<&str>,
    ) -> Embed {
        let path = match self.resolve_link(from, link) {
            Some(LinkTarget::Note(path)) => path,
            Some(LinkTarget::File(path)) => return Embed::File { path },
            Some(LinkTarget::Task(..)) | None => return Embed::Missing,
        };
        let Some(note) = self.notes.get(&path) else {
            return Embed::Missing;
        };
        let title = note.title.clone();
        if walk.chain.contains(&path) {
            return Embed::Cycle { path, title };
        }
        if walk.chain.len() > EMBED_DEPTH {
            return Embed::TooDeep { path, title };
        }
        if walk.left == 0 {
            return Embed::Limit { path, title };
        }
        walk.left -= 1;
        let Some((first, end, found)) = section(note, heading) else {
            return Embed::MissingHeading {
                path,
                title,
                heading: heading.unwrap_or_default().to_owned(),
            };
        };
        let (first, end) = trimmed(note, first, end);
        let shown = end.min(first + EMBED_LINES);
        let lines = note.lines();
        let text = match (
            lines.get(first),
            shown.checked_sub(1).and_then(|l| lines.get(l)),
        ) {
            (Some(a), Some(b)) if shown > first => note.source()[a.start..b.end].to_owned(),
            _ => String::new(),
        };
        let parsed = ParsedNote::parse(path.clone(), text.clone());
        let link_states = parsed
            .links
            .iter()
            .map(|l| {
                let q = LinkQuery {
                    kind: l.kind,
                    syntax: l.syntax,
                    target: l.target.clone(),
                    heading: l.heading.clone(),
                    from: None,
                };
                self.link_state(&path, &q)
            })
            .collect();
        walk.chain.push(path.clone());
        let embeds = self.embeds_inside(walk, &path, &parsed);
        walk.chain.pop();
        Embed::Note(Box::new(NoteEmbed {
            path,
            title,
            heading: found.map(|h| h.text.clone()),
            line: found.map(|h| h.line),
            start_line: u32::try_from(first + 1).unwrap_or(u32::MAX),
            text,
            truncated: shown < end,
            parsed,
            link_states,
            embeds,
        }))
    }

    /// The embeds alone on their lines in `parsed` (an embed's text) that don't name a file,
    /// each resolved from the note `walk` is in.
    fn embeds_inside(
        &self,
        walk: &mut Walk,
        from: &VaultPath,
        parsed: &ParsedNote,
    ) -> Vec<EmbedAt> {
        let src = parsed.source();
        let lines = parsed.lines();
        let mut out = Vec::new();
        for l in parsed.links.iter().filter(|l| l.kind == LinkKind::Embed) {
            let i = line_index(lines, l.span.start);
            let Some(line) = lines.get(i) else { continue };
            if src[line.start..line.content_end].trim() != &src[l.span.start..l.span.end] {
                continue;
            }
            let r = LinkRef {
                kind: l.kind,
                syntax: l.syntax,
                target: l.target.clone(),
            };
            let embed = self.embed_in(walk, from, &r, l.heading.as_deref());
            if matches!(embed, Embed::File { .. }) {
                continue;
            }
            out.push(EmbedAt {
                line: u32::try_from(i + 1).unwrap_or(u32::MAX),
                embed,
            });
        }
        out
    }
}
