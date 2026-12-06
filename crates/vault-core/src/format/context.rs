// SPDX-License-Identifier: AGPL-3.0-or-later
//! A task's `Context:` list (docs/proposals/context-packs.md §3.3, step 5b; R-3.1.72): the notes
//! and tasks a person or an agent attached to a task, and notes in their own words, kept in the
//! task's description as a line `Context:` followed by one bullet per link or note.
//!
//! The list is ordinary description text (R-3.1.20), so it reads the same in any editor and
//! round-trips as all text does (R-3.1.25); its links are the task's links (R-3.2.23). It never
//! holds a copy of a note: a pack gives its links as links, its other bullets word for word
//! (decision 2026-11-30-a-context-pack-is-text-and-links-the-agent-follows-the-links). Only
//! `vault-core` reads or writes it (E12).

use serde::{Deserialize, Serialize};

use super::{Edit, ParsedNote, dominant_ending, with_ending};
use crate::ids::TaskId;
use crate::model::{Link, LinkKind, Span};
use crate::paths::VaultPath;

/// What starts a context list, after the task's content indentation: always this English word,
/// as `Outcome:` and the token keys are, whatever language the note is in (R-3.1.72).
pub const CONTEXT_MARKER: &str = "Context:";

/// The markers of the description lines a new list goes above (R-3.1.72, R-3.1.89): the work log of the
/// agent guide (R-3.3.80), the comments (R-3.1.89) and the Outcome (R-3.1.71).
const BELOW_MARKERS: [&str; 3] = [
    super::LOG_MARKER,
    super::COMMENTS_MARKER,
    super::OUTCOME_MARKER,
];

/// A task's context list as read (R-3.1.72).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextList {
    /// The `Context:` line, 1-based.
    pub line: u32,
    /// The list's last line (the marker's when it has no items), 1-based.
    pub last_line: u32,
    /// The items, in written order.
    pub items: Vec<ContextItem>,
}

/// One bullet of a context list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextItem {
    /// The line, 1-based.
    pub line: u32,
    /// The line's bytes, without its terminator.
    pub span: Span,
    /// The text after the bullet marker, trimmed: the link and an optional reason.
    pub entry: String,
    /// The link the entry starts with, `None` when it starts with none (such a bullet is kept
    /// in the text, and a pack gives it word for word).
    pub link: Option<Link>,
}

impl ContextList {
    /// The entries, in written order.
    #[must_use]
    pub fn entries(&self) -> Vec<String> {
        self.items.iter().map(|i| i.entry.clone()).collect()
    }
}

/// Why a context list cannot be written (R-3.1.72); each case carries the entry.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ContextError {
    /// An entry has a line break.
    #[error("`{0}` cannot be written as a context item: it must be one line")]
    LineBreak(String),
    /// An entry does not start with a link to a note, a heading, a task or a file.
    #[error(
        "`{0}` cannot be written as a context item: it must start with a link to a note, a task or a file (`[[Note]]`, `[[Note#Heading]]`, `[[@t-…]]`, `[text](path)`)"
    )]
    NotALink(String),
    /// The list would not read back as the task's context list, or would change the rest of the
    /// note (a code block, table or quote, or the lines around it).
    #[error(
        "the context list cannot be written into this task: its description leaves no room for it without changing a code block, table, quote or the lines around it"
    )]
    NoRoom,
    /// A text for whoever works on the task would not read back as a bullet without a link of
    /// the task's list: it starts with a link (a note, heading, task or file), or the bullet
    /// would be a task, a quote or other markdown, not that text.
    #[error(
        "`{0}` cannot be written as text for whoever works on the task: it would read back as a link, a task or other markdown, not as this text; attach a link as a link (`context`, `--context`), and start a text with words"
    )]
    NotText(String),
}

/// The entry a link given by a person or an agent is written as (R-3.1.72): trimmed; a text
/// that starts with `[` or `![` is written as given; a task id (`t-…`, or `@t-…`) becomes
/// `[[@t-…]]`; anything else is a note name, `[[name]]`.
#[must_use]
pub fn context_entry(raw: &str) -> String {
    let raw = raw.trim();
    if raw.starts_with('[') || raw.starts_with("![") {
        return raw.to_owned();
    }
    let bare = raw.strip_prefix('@').unwrap_or(raw);
    if TaskId::parse(bare).is_ok() {
        return format!("[[@{bare}]]");
    }
    format!("[[{raw}]]")
}

/// The entry a text for whoever works on the task is written as (R-3.1.72, R-3.10.34: a summary,
/// a note for the agent; decision
/// 2026-11-30-a-context-pack-is-text-and-links-the-agent-follows-the-links): trimmed, with the
/// list markers it starts with (`- `, `* `, `+ `) taken off, since the bullet it is written as is
/// one already (`- Ask Sam` is the bullet `- Ask Sam`, not `- - Ask Sam`); `None` for a blank
/// one. Every other character is kept as given, a link inside it too (`See [[Budget]]` stays
/// text).
///
/// # Errors
/// [`ContextError::LineBreak`] for a text with a line break; [`ContextError::NotText`] for one
/// that would not read back as exactly this text in a bullet without a link: one that starts
/// with a link to a note, a heading, a task or a file (`[[Budget]] has the numbers` would attach
/// `Budget`), or that the bullet would make a task, a quote or other markdown (`[ ] x`, `> x`,
/// a heading `# x`, a code fence).
pub fn context_text(raw: &str) -> Result<Option<String>, ContextError> {
    if raw.contains(['\n', '\r']) {
        return Err(ContextError::LineBreak(raw.trim().to_owned()));
    }
    let mut text = raw.trim();
    while let Some(rest) = text.strip_prefix(['-', '*', '+'])
        && (rest.is_empty() || rest.starts_with([' ', '\t']))
    {
        text = rest.trim_start();
    }
    if text.is_empty() {
        return Ok(None);
    }
    // Written by the writer itself, as the only bullet of a new list and after one, it must
    // read back as this text (the writer checks the rest of the note is unchanged).
    let reads_back = |note: &str, before: &[&str]| {
        let Ok(path) = VaultPath::new("entry.md") else {
            return false;
        };
        let note = ParsedNote::parse(path, note.to_owned());
        let mut entries: Vec<String> = before.iter().map(|e| (*e).to_owned()).collect();
        entries.push(text.to_owned());
        let Ok(Some(edit)) = note.context_edit_with_text(0, &entries, &[text.to_owned()]) else {
            return false;
        };
        let Ok(written) = super::apply_edits(note.source(), &[edit]) else {
            return false;
        };
        let Ok(path) = VaultPath::new("entry.md") else {
            return false;
        };
        let back = ParsedNote::parse(path, written);
        // Nothing else of the note may change: a text the bullet makes a heading (`# Plan`), a
        // quote, a rule, a table or a code block would add to the note's headings or blocks.
        back.tasks.len() == 1
            && back.headings.len() == note.headings.len()
            && back.blocks.len() == note.blocks.len()
            && back.code_blocks.len() == note.code_blocks.len()
            && back.context(0).is_some_and(|l| {
                l.items
                    .last()
                    .is_some_and(|i| i.link.is_none() && i.entry == text)
            })
    };
    if reads_back("- [ ] T\n", &[]) && reads_back("- [ ] T\n  Context:\n    - x\n", &["x"]) {
        Ok(Some(text.to_owned()))
    } else {
        Err(ContextError::NotText(text.to_owned()))
    }
}

/// The link an entry starts with, as the parse reads it in a list item (R-3.1.72); `None` when
/// it starts with none, or with a link outside the vault (a URL).
#[must_use]
pub fn entry_link(entry: &str) -> Option<Link> {
    let path = VaultPath::new("entry.md").ok()?;
    let note = ParsedNote::parse(path, format!("- {}\n", entry.trim()));
    note.links
        .into_iter()
        .find(|l| l.span.start == 2 && l.kind != LinkKind::External)
}

/// A key that says which note, heading, task or file a link names, as written: its kind
/// (an embed and a link to a note are one), its target (without `.md`, in any letter case) and
/// heading folded as names are (`model::fold`: NFC, then lower case), so `--uncontext` finds an
/// entry however it was spelled, in NFC or NFD (R-3.3.90).
#[must_use]
pub fn link_key(link: &Link) -> (bool, String, String) {
    let fold = |s: &str| crate::model::fold::fold(s.trim());
    let target = fold(&link.target);
    let target = target
        .strip_suffix(".md")
        .map_or(target.clone(), str::to_owned);
    (
        link.kind == LinkKind::Task,
        target,
        link.heading.as_deref().map_or_default(fold),
    )
}

/// The list `current` becomes with the entries of `add` (each made an entry by
/// [`context_entry`]) appended unless one with the same link is there, and every entry whose link
/// is one of `remove`'s taken out (R-3.3.90).
#[must_use]
pub fn context_entries_with(current: &[String], add: &[String], remove: &[String]) -> Vec<String> {
    let key = |e: &str| entry_link(e).map(|l| link_key(&l));
    let removed: Vec<_> = remove
        .iter()
        .filter_map(|r| key(&context_entry(r)))
        .collect();
    let mut out: Vec<String> = current
        .iter()
        .filter(|e| key(e).is_none_or(|k| !removed.contains(&k)))
        .cloned()
        .collect();
    for a in add {
        let e = context_entry(a);
        let k = key(&e);
        let there = out.iter().any(|o| *o == e || (k.is_some() && key(o) == k));
        if !there && k.as_ref().is_none_or(|k| !removed.contains(k)) {
            out.push(e);
        }
    }
    out
}

/// The entries of a list's bullets that have no link (R-3.1.72: kept as written).
fn unlinked_entries(list: Option<&ContextList>) -> Vec<String> {
    list.map_or_default(|l| {
        l.items
            .iter()
            .filter(|i| i.link.is_none())
            .map(|i| i.entry.clone())
            .collect()
    })
}

/// The display width of a line's indentation: a tab to the next multiple of four.
pub(crate) fn indent_width(raw: &str) -> usize {
    let mut w = 0;
    for c in raw.chars() {
        match c {
            ' ' => w += 1,
            '\t' => w += 4 - w % 4,
            _ => break,
        }
    }
    w
}

/// A line's indentation, as written.
fn leading(raw: &str) -> &str {
    &raw[..raw.len() - raw.trim_start_matches([' ', '\t']).len()]
}

/// Whether a description line's text is `marker` after at most three spaces (R-3.1.72), or,
/// with `prefix`, starts with it.
fn is_marker(text: &str, marker: &str, prefix: bool) -> bool {
    let lead = text.len() - text.trim_start_matches(' ').len();
    let rest = &text[lead..];
    lead <= 3
        && if prefix {
            rest.starts_with(marker)
        } else {
            rest.trim_end() == marker
        }
}

/// The text after a bullet marker (`-`, `*` or `+` and a space), `None` for another line.
fn bullet_text(trimmed: &str) -> Option<&str> {
    ["- ", "* ", "+ "]
        .iter()
        .find_map(|m| trimmed.strip_prefix(m))
        .map(str::trim)
}

/// The bullets' indentation for a marker at `indent`: two spaces deeper, and at least at
/// `content` (two past the checkbox), so a marker the task took in lazily still has its bullets
/// in the item.
fn deeper(indent: &str, content: usize) -> String {
    let b = format!("{indent}  ");
    if indent_width(&b) < content {
        " ".repeat(content)
    } else {
        b
    }
}

/// The list's text: the marker, then each entry on a line of its own at `bullets`.
fn list_body(entries: &[String], ending: &str, bullets: &str) -> String {
    let mut out = CONTEXT_MARKER.to_owned();
    for e in entries {
        out.push_str(ending);
        out.push_str(bullets);
        out.push_str("- ");
        out.push_str(e);
    }
    out
}

impl ParsedNote {
    /// Whether the note has a heading that a link's `#heading` names (R-3.10.34): compared
    /// trimmed and folded as names are (`model::fold`: NFC, then lower case), so a link typed in
    /// NFC names a heading an editor saved in NFD. The pack and the list's edits read a link's
    /// heading through this one rule.
    #[must_use]
    pub fn has_heading(&self, heading: &str) -> bool {
        self.find_heading(heading).is_some()
    }

    /// The index in `headings` of the first heading matching `heading` as links match headings
    /// (trimmed and folded, as [`ParsedNote::has_heading`] says); the one rule
    /// links, context packs and embeds share (R-3.10.40).
    #[must_use]
    pub fn find_heading(&self, heading: &str) -> Option<usize> {
        let want = crate::model::fold::fold(heading.trim());
        self.headings
            .iter()
            .position(|h| crate::model::fold::fold(h.text.trim()) == want)
    }

    /// Whether the span lies in a code block.
    fn in_code(&self, span: Span) -> bool {
        self.code_blocks.iter().any(|c| c.span.contains(span))
    }

    /// Task `index`'s context list (R-3.1.72): its first description line outside a code block
    /// whose text, after at most three spaces, is `Context:`, followed by the description lines
    /// right below it (no line between) that are bullets indented deeper than it; `None` when it
    /// has none.
    #[must_use]
    pub fn context(&self, index: usize) -> Option<ContextList> {
        let task = self.tasks.get(index)?;
        let src = self.source();
        let lines: Vec<_> = task
            .description
            .iter()
            .filter(|d| !self.in_code(d.span))
            .collect();
        let at = lines
            .iter()
            .position(|d| is_marker(&d.text, CONTEXT_MARKER, false))?;
        let marker = lines[at];
        let depth = indent_width(&src[marker.span.range()]);
        let mut last = marker.line;
        let mut items = Vec::new();
        for d in &lines[at + 1..] {
            let raw = &src[d.span.range()];
            if d.line != last + 1 || indent_width(raw) <= depth {
                break;
            }
            let trimmed = raw.trim_start_matches([' ', '\t']);
            let Some(entry) = bullet_text(trimmed) else {
                break;
            };
            // The entry's first byte: after the indentation, the marker and its spaces.
            let after_marker = &trimmed[2..];
            let start = d.span.start
                + (raw.len() - trimmed.len())
                + 2
                + (after_marker.len() - after_marker.trim_start().len());
            let link = self
                .links
                .iter()
                .find(|l| {
                    l.span.start == start && d.span.contains(l.span) && l.kind != LinkKind::External
                })
                .cloned();
            items.push(ContextItem {
                line: d.line,
                span: d.span,
                entry: entry.to_owned(),
                link,
            });
            last = d.line;
        }
        Some(ContextList {
            line: marker.line,
            last_line: last,
            items,
        })
    }

    /// The edit that writes `entries` as task `index`'s context list (R-3.1.72): an existing
    /// list (its `Context:` line and its bullets) is replaced where it is, its indentation kept;
    /// otherwise a new list goes after the task's other description lines above its first
    /// subtask and above its `Log:` and `Outcome:` lines, at the first description line's
    /// indentation, else at the task's checkbox column, each bullet two spaces deeper. An empty
    /// list removes the list. `None` when the task has exactly this list (or none and `entries`
    /// is empty). Entries are written as given ([`context_entry`] makes one from a link).
    ///
    /// # Errors
    /// [`ContextError::LineBreak`] or [`ContextError::NotALink`] for an entry that cannot be an
    /// item; [`ContextError::NoRoom`] when no placement reads back as exactly that list with the
    /// rest of the note unchanged. A missing task is `Ok(None)`.
    pub fn context_edit(
        &self,
        index: usize,
        entries: &[String],
    ) -> Result<Option<Edit>, ContextError> {
        self.context_edit_with_text(index, entries, &[])
    }

    /// [`ParsedNote::context_edit`], where an entry of `texts` may also be a bullet without a
    /// link: text the person wrote for the agent ("Add a note for the agent", R-3.6.85), which
    /// a pack gives word for word (R-3.10.34).
    ///
    /// # Errors
    /// As [`ParsedNote::context_edit`].
    pub fn context_edit_with_text(
        &self,
        index: usize,
        entries: &[String],
        texts: &[String],
    ) -> Result<Option<Edit>, ContextError> {
        let entries: Vec<String> = entries.iter().map(|e| e.trim().to_owned()).collect();
        let current = self.context(index);
        let unlinked = unlinked_entries(current.as_ref());
        for e in &entries {
            if e.contains(['\n', '\r']) {
                return Err(ContextError::LineBreak(e.clone()));
            }
            // A bullet without a link is kept as written (R-3.1.72): given back exactly, it is
            // written again; a new one only as text the caller gives as text.
            if entry_link(e).is_none()
                && !unlinked.contains(e)
                && !texts.iter().any(|t| t.trim() == e)
            {
                return Err(ContextError::NotALink(e.clone()));
            }
        }
        if self.tasks.get(index).is_none() {
            return Ok(None);
        }
        match &current {
            Some(c) if c.entries() == entries => return Ok(None),
            None if entries.is_empty() => return Ok(None),
            _ => {}
        }
        let src = self.source();
        let ending = dominant_ending(src);
        let checkbox = self.checkbox_column(index);
        let content = indent_width(&checkbox) + 2;
        let mut candidates = Vec::new();
        if let Some(c) = &current {
            let first = self.line(c.line).ok_or(ContextError::NoRoom)?;
            let last = self.line(c.last_line).ok_or(ContextError::NoRoom)?;
            let indent = leading(&src[first.start..first.content_end]).to_owned();
            if entries.is_empty() {
                if last.end == last.content_end && c.line > 1 {
                    // The list ends the note without a terminator: the break before it goes.
                    let above = self.line(c.line - 1).ok_or(ContextError::NoRoom)?;
                    candidates.push(Edit::delete(Span::new(above.content_end, last.content_end)));
                } else {
                    // The blank lines a write put around the list go with it, so writing and
                    // removing a list gives the text back (Minimal writes).
                    if let Some((from, to)) = self.list_with_its_blanks(index, c) {
                        candidates.push(Edit::delete(Span::new(from, to)));
                    }
                    candidates.push(Edit::delete(Span::new(first.start, last.end)));
                }
            } else {
                let span = Span::new(first.start + indent.len(), last.content_end);
                let mut bodies = Vec::new();
                // The bullets the list keeps are their lines as written (their marker, indentation
                // and spacing), so only the lines that change are rewritten (Minimal writes).
                bodies.extend(self.kept_lines_body(c, &entries, ending, indent.len()));
                if let Some(i) = c.items.first() {
                    let written = leading(&src[i.span.range()]).to_owned();
                    bodies.push(list_body(&entries, ending, &written));
                }
                bodies.push(list_body(&entries, ending, &deeper(&indent, content)));
                // A marker without bullets may have text right below it, which the last bullet
                // would take in as its lazy continuation: a blank line after the list keeps it
                // out (R-3.1.72), and is tried first.
                if c.items.is_empty() && self.would_join_a_bullet(c.last_line + 1) {
                    let blank: Vec<String> =
                        bodies.iter().map(|b| format!("{b}{ending}")).collect();
                    candidates.extend(blank.into_iter().map(|b| Edit::replace(span, b)));
                }
                candidates.extend(bodies.into_iter().map(|b| Edit::replace(span, b)));
            }
        } else {
            candidates = self.insert_candidates(index, &entries, ending, &checkbox)?;
        }
        candidates
            .into_iter()
            .map(|mut e| {
                if let std::borrow::Cow::Owned(t) = with_ending(&e.replacement, ending) {
                    e.replacement = t;
                }
                e
            })
            .find(|e| self.context_reads_back(e, index, &entries, texts))
            .map(Some)
            .ok_or(ContextError::NoRoom)
    }

    /// The list `c` written as `entries`, each entry that is a bullet of `c` (its entry text, each
    /// bullet used once, in order of the list) that bullet's line as written, the marker's line
    /// as written after its first `skip` bytes, and a new entry at the first bullet's
    /// indentation as `- <entry>`; `None` when no bullet is kept.
    fn kept_lines_body(
        &self,
        c: &ContextList,
        entries: &[String],
        ending: &str,
        skip: usize,
    ) -> Option<String> {
        let src = self.source();
        let first = c.items.first()?;
        let marker = self.line(c.line)?;
        let bullets = leading(&src[first.span.range()]);
        let mut used = vec![false; c.items.len()];
        let mut kept = false;
        let mut out = src[marker.start + skip..marker.content_end].to_owned();
        for e in entries {
            out.push_str(ending);
            let at = (0..c.items.len()).find(|&n| !used[n] && c.items[n].entry == *e);
            if let Some(n) = at {
                used[n] = true;
                kept = true;
                out.push_str(&src[c.items[n].span.range()]);
            } else {
                out.push_str(bullets);
                out.push_str("- ");
                out.push_str(e);
            }
        }
        kept.then_some(out)
    }

    /// Whether line `n` is text a bullet right above it would take in as its lazy continuation:
    /// a non-blank line that is no bullet, no task and no fence.
    pub(super) fn would_join_a_bullet(&self, n: u32) -> bool {
        let Some(l) = self.line(n) else {
            return false;
        };
        let t = self.source()[l.start..l.content_end].trim_start_matches([' ', '\t']);
        !t.trim().is_empty()
            && bullet_text(t).is_none()
            && !t.starts_with("```")
            && !t.starts_with("~~~")
            && !self.tasks.iter().any(|x| x.location.line == n)
    }

    /// The bytes removing task `index`'s list `c` takes: its lines, with the blank line after it
    /// and the one before it when a write of this list would have put them there, that is, when
    /// writing the list into the note without them gives this note back. The checks still
    /// decide.
    fn list_with_its_blanks(&self, index: usize, c: &ContextList) -> Option<(usize, usize)> {
        let src = self.source();
        let blank = |n: u32| {
            self.line(n)
                .filter(|l| src[l.start..l.content_end].trim().is_empty())
        };
        let (first, last) = (self.line(c.line)?, self.line(c.last_line)?);
        let before = c.line.checked_sub(1).and_then(blank).map(|l| l.start);
        let after = blank(c.last_line + 1).map(|l| l.end);
        let entries = c.entries();
        [(before, after), (None, after), (before, None)]
            .into_iter()
            .filter(|(b, a)| b.is_some() || a.is_some())
            .map(|(b, a)| (b.unwrap_or(first.start), a.unwrap_or(last.end)))
            .find(|&(from, to)| {
                let Ok(without) = super::apply_edits(src, &[Edit::delete(Span::new(from, to))])
                else {
                    return false;
                };
                let note = Self::parse(self.path.clone(), without.clone());
                note.context_edit(index, &entries)
                    .ok()
                    .flatten()
                    .and_then(|e| super::apply_edits(&without, &[e]).ok())
                    .is_some_and(|back| back == src)
            })
    }

    /// Where a new list may go (R-3.1.72), best first: after the task's description lines above
    /// its first subtask and above its `Log:` or `Outcome:` line, with a blank line after it
    /// when such a line follows (else without, then with).
    fn insert_candidates(
        &self,
        index: usize,
        entries: &[String],
        ending: &str,
        checkbox: &str,
    ) -> Result<Vec<Edit>, ContextError> {
        let task = &self.tasks[index];
        let content = indent_width(checkbox) + 2;
        let mut candidates = Vec::new();
        let above_sub = self.description_above_subtasks(index);
        let below = above_sub.iter().find(|d| {
            !self.in_code(d.span) && BELOW_MARKERS.iter().any(|m| is_marker(&d.text, m, true))
        });
        // The line the list goes after: the one above the `Log:` or `Outcome:` line, else
        // the last description line above the first subtask, else the task's own.
        let after = match below {
            Some(b) => b.line - 1,
            None => above_sub.last().map_or(task.location.line, |d| d.line),
        };
        // A first description line written lazily, left of the content column, sets no
        // indentation: the bullets must be in the task's item.
        let place = self
            .new_line_after(index, after, ending, true)
            .ok_or(ContextError::NoRoom)?;
        let (gap, indent) = (&place.gap, &place.indent);
        let text = format!(
            "{gap}{indent}{}{ending}",
            list_body(entries, ending, &deeper(indent, content))
        );
        // A line right below that the last bullet would take in as its lazy continuation
        // (the `Log:` or `Outcome:` line, a line after a table, a rule or a fence) is kept
        // out by a blank line after the list; the checks decide.
        if below.is_some() {
            candidates.push(Edit::insert(place.at, format!("{text}{ending}")));
            candidates.push(Edit::insert(place.at, text));
        } else {
            candidates.push(Edit::insert(place.at, text.clone()));
            candidates.push(Edit::insert(place.at, format!("{text}{ending}")));
        }
        Ok(candidates)
    }

    /// Whether this note with `edit` applied reads back as exactly `entries` as task `index`'s
    /// context list (none when empty), with every task's title and parent, the blocks and every
    /// other description line as they were (R-3.1.72).
    fn context_reads_back(
        &self,
        edit: &Edit,
        index: usize,
        entries: &[String],
        texts: &[String],
    ) -> bool {
        let Some(parsed) = self.applied_same_tasks(edit) else {
            return false;
        };
        let list = parsed.context(index);
        let unlinked = unlinked_entries(self.context(index).as_ref());
        let list_ok = if entries.is_empty() {
            list.is_none()
        } else {
            list.as_ref().is_some_and(|l| {
                l.entries() == entries
                    && l.items.iter().all(|i| {
                        i.link.is_some()
                            || unlinked.contains(&i.entry)
                            || texts.iter().any(|t| t.trim() == i.entry)
                    })
            })
        };
        list_ok
            && self.blocks_kept(&parsed, edit)
            && self.other_descriptions_kept(&parsed, index, &|note| {
                note.context(index).map(|c| (c.line, c.last_line))
            })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use crate::format::apply_edits;
    use proptest::prelude::*;

    fn parse(text: &str) -> ParsedNote {
        ParsedNote::parse(VaultPath::new("a.md").unwrap(), text.to_owned())
    }

    fn write(text: &str, index: usize, entries: &[&str]) -> String {
        let note = parse(text);
        let entries: Vec<String> = entries.iter().map(|e| (*e).to_owned()).collect();
        match note.context_edit(index, &entries).unwrap() {
            Some(e) => apply_edits(text, &[e]).unwrap(),
            None => text.to_owned(),
        }
    }

    fn entries(text: &str, index: usize) -> Option<Vec<String>> {
        parse(text).context(index).map(|c| c.entries())
    }

    #[test]
    fn r_3_1_72_a_context_list_is_the_marker_and_the_bullets_below_it() {
        // R-3.1.72: the proposal's example.
        let text = "- [ ] Draft the venue shortlist @assign(agent:claude) @id(t-4k2m)\n  Find three venues for 80 people near the station.\n  Context:\n    - [[Venue requirements]]\n    - [[Budget 2027#Events]] — the events line\n    - [[@t-9a1b]]\n  - [ ] Check catering options\n";
        let note = parse(text);
        let list = note.context(0).unwrap();
        assert_eq!(list.line, 3);
        assert_eq!(list.last_line, 6);
        assert_eq!(
            list.entries(),
            [
                "[[Venue requirements]]",
                "[[Budget 2027#Events]] — the events line",
                "[[@t-9a1b]]"
            ]
        );
        let links: Vec<_> = list
            .items
            .iter()
            .map(|i| i.link.as_ref().unwrap().target.clone())
            .collect();
        assert_eq!(links, ["Venue requirements", "Budget 2027", "t-9a1b"]);
        assert_eq!(list.items[2].link.as_ref().unwrap().kind, LinkKind::Task);
        // The subtask is no item, and the subtask has no list of its own.
        assert_eq!(note.context(1), None);
        // A bullet without a link is an item that attaches nothing; the list ends at a line
        // that is no deeper bullet.
        let note =
            parse("- [ ] Q\n  Context:\n    * just words\n    + [x](a.md)\n  more\n    - [[B]]\n");
        let list = note.context(0).unwrap();
        assert_eq!(list.entries(), ["just words", "[x](a.md)"]);
        assert!(list.items[0].link.is_none());
        assert_eq!(list.items[1].link.as_ref().unwrap().target, "a.md");
        // Not a list: another case, text after the marker, inside code, a bullet, a URL.
        for text in [
            "- [ ] Q\n  context:\n    - [[A]]\n",
            "- [ ] Q\n  Context: [[A]]\n",
            "- [ ] Q\n  ```\n  Context:\n    - [[A]]\n  ```\n",
            "- [ ] Q\n  - Context:\n",
        ] {
            assert_eq!(entries(text, 0), None, "{text}");
        }
        assert!(
            parse("- [ ] Q\n  Context:\n    - https://example.com\n")
                .context(0)
                .unwrap()
                .items[0]
                .link
                .is_none()
        );
        // Only the first list counts; a marker with no bullets is an empty list.
        assert_eq!(
            entries("- [ ] Q\n  Context:\n  Context:\n    - [[A]]\n", 0),
            Some(vec![])
        );
        // A bullet at the marker's own indentation is no item.
        assert_eq!(entries("- [ ] Q\n  Context:\n  - [[A]]\n", 0), Some(vec![]));
    }

    #[test]
    fn r_3_1_72_entries_are_made_from_links_ids_and_names() {
        assert_eq!(context_entry(" [[A]] "), "[[A]]");
        assert_eq!(context_entry("![[a.pdf]]"), "![[a.pdf]]");
        assert_eq!(context_entry("t-4k2m"), "[[@t-4k2m]]");
        assert_eq!(context_entry("@t-4k2m"), "[[@t-4k2m]]");
        assert_eq!(
            context_entry("Venue requirements"),
            "[[Venue requirements]]"
        );
        assert!(entry_link("[[A#H]] — why").is_some());
        assert!(entry_link("why [[A]]").is_none());
        assert!(entry_link("[web](https://example.com)").is_none());
        // Adding and removing by link, whatever the spelling.
        let current = vec![
            "[[Venue requirements]] — sizes".to_owned(),
            "[[@t-9a1b]]".to_owned(),
        ];
        assert_eq!(
            context_entries_with(&current, &["venue requirements".into(), "B".into()], &[]),
            ["[[Venue requirements]] — sizes", "[[@t-9a1b]]", "[[B]]"]
        );
        assert_eq!(
            context_entries_with(&current, &[], &["t-9a1b".into(), "[[Nope]]".into()]),
            ["[[Venue requirements]] — sizes"]
        );
    }

    #[test]
    fn r_3_1_72_writing_a_list_goes_above_log_outcome_and_subtasks() {
        // After the description, before the first subtask, at its indentation.
        assert_eq!(
            write(
                "- [ ] Q @id(t-q1)\n  Find venues.\n  - [ ] Sub\n",
                0,
                &["[[A]]", "[[@t-9a1b]]"]
            ),
            "- [ ] Q @id(t-q1)\n  Find venues.\n  Context:\n    - [[A]]\n    - [[@t-9a1b]]\n  - [ ] Sub\n"
        );
        // No description: directly under the task line, at the checkbox.
        assert_eq!(
            write("1. [ ] Q\n", 0, &["[[A]]"]),
            "1. [ ] Q\n   Context:\n     - [[A]]\n"
        );
        assert_eq!(
            write("- [ ] Q", 0, &["[[A]]"]),
            "- [ ] Q\n  Context:\n    - [[A]]\n"
        );
        // Above `Log:` and `Outcome:`, a blank line keeping them out of the last bullet.
        assert_eq!(
            write(
                "- [ ] Q\n  Text.\n  Log:\n    - did a thing\n",
                0,
                &["[[A]]"]
            ),
            "- [ ] Q\n  Text.\n  Context:\n    - [[A]]\n\n  Log:\n    - did a thing\n"
        );
        assert_eq!(
            write("- [x] Q\n  Outcome: yes\n  - [x] A\n", 0, &["[[A]]"]),
            "- [x] Q\n  Context:\n    - [[A]]\n\n  Outcome: yes\n  - [x] A\n"
        );
        // A nested task: at its own content indentation.
        assert_eq!(
            write("- [ ] P\n  - [ ] Q\n  - [ ] R\n", 1, &["[[A]]"]),
            "- [ ] P\n  - [ ] Q\n    Context:\n      - [[A]]\n  - [ ] R\n"
        );
        // An existing list is replaced in place; the same list writes nothing; empty removes.
        let text = "- [ ] Q\n    Context:\n      * [[Old]]\n  - [ ] A\n";
        assert_eq!(
            write(text, 0, &["[[New]]", "[[Two]] — why"]),
            "- [ ] Q\n    Context:\n      - [[New]]\n      - [[Two]] — why\n  - [ ] A\n"
        );
        assert_eq!(
            parse(text).context_edit(0, &["[[Old]]".into()]).unwrap(),
            None
        );
        assert_eq!(write(text, 0, &[]), "- [ ] Q\n  - [ ] A\n");
        assert_eq!(write("- [ ] Q\n  Context:\n    - [[A]]", 0, &[]), "- [ ] Q");
        assert_eq!(parse("- [ ] Q\n").context_edit(0, &[]).unwrap(), None);
    }

    #[test]
    fn r_3_1_72_a_refusal_says_why() {
        let note = parse("- [ ] Q\n");
        assert_eq!(
            note.context_edit(0, &["[[A]]\n- [[B]]".into()]),
            Err(ContextError::LineBreak("[[A]]\n- [[B]]".into()))
        );
        assert_eq!(
            note.context_edit(0, &["no link".into()]),
            Err(ContextError::NotALink("no link".into()))
        );
        // A list a quote took in lazily can't be removed without changing the quote.
        assert_eq!(
            parse("- [ ] First\n  > quoted\n  Context:\n    - [[Old]]\n").context_edit(0, &[]),
            Err(ContextError::NoRoom)
        );
        // A fence left open: the list would be code.
        assert_eq!(
            parse("- [ ] Q\n  ```\n  code\n").context_edit(0, &["[[A]]".into()]),
            Err(ContextError::NoRoom)
        );
    }

    #[test]
    fn r_3_1_72_a_new_list_never_joins_a_table_or_quote_above() {
        assert_eq!(
            write("- [ ] Q\n  > context\n", 0, &["[[A]]"]),
            "- [ ] Q\n  > context\n\n  Context:\n    - [[A]]\n"
        );
        assert_eq!(
            write(
                "- [ ] Q\n  | a | b |\n  | - | - |\n  - [ ] A\n",
                0,
                &["[[A]]"]
            ),
            "- [ ] Q\n  | a | b |\n  | - | - |\n\n  Context:\n    - [[A]]\n  - [ ] A\n"
        );
        // A line outside the item right below gets a blank line after the list.
        let out = write("- [ ] Q\n  ---\nParagraph\n", 0, &["[[A]]"]);
        assert_eq!(
            out,
            "- [ ] Q\n  ---\n  Context:\n    - [[A]]\n\nParagraph\n"
        );
    }

    #[test]
    fn r_3_1_72_writing_then_removing_a_list_gives_the_text_back() {
        // Minimal writes: the blank lines a write puts around a list (above `Log:`/`Outcome:`,
        // under a table or quote, before a line outside the item) go when it is removed, so
        // attaching and clearing again and again adds nothing.
        for text in [
            "- [ ] Q\n  Text.\n  Log:\n",
            "- [x] Q\n  Outcome: yes\n  - [x] A\n",
            "- [ ] Q\n  | a | b |\n  | - | - |\n  - [ ] A\n",
            "- [ ] Q\n  > context\n",
            "- [ ] Q\n  ---\nParagraph\n",
            "- [ ] Q\n  Text.\n\n  Log:\n",
        ] {
            let mut now = text.to_owned();
            for _ in 0..3 {
                let with = write(&now, 0, &["[[A]]"]);
                assert_ne!(with, now, "{text:?}");
                now = write(&with, 0, &[]);
                assert_eq!(now, text, "{with:?}");
            }
        }
        // A blank line the person wrote stays.
        assert_eq!(
            write(
                "- [ ] Q\n  Text.\n  Context:\n    - [[A]]\n\n  - [ ] Sub\n",
                0,
                &[]
            ),
            "- [ ] Q\n  Text.\n\n  - [ ] Sub\n"
        );
    }

    #[test]
    fn r_3_1_72_filling_an_empty_marker_keeps_the_text_below_out_of_the_list() {
        // R-3.1.72: a blank line after the list when a line below would be taken into its last
        // bullet.
        assert_eq!(
            write(
                "- [ ] Q\n  Context:\n  See the notes below.\n",
                0,
                &["[[A]]"]
            ),
            "- [ ] Q\n  Context:\n    - [[A]]\n\n  See the notes below.\n"
        );
        // A subtask or the note's end below needs none.
        assert_eq!(
            write("- [ ] Q\n  Context:\n  - [ ] Sub\n", 0, &["[[A]]"]),
            "- [ ] Q\n  Context:\n    - [[A]]\n  - [ ] Sub\n"
        );
        assert_eq!(
            write("- [ ] Q\n  Context:\n", 0, &["[[A]]"]),
            "- [ ] Q\n  Context:\n    - [[A]]\n"
        );
    }

    #[test]
    fn r_3_1_72_an_unlinked_bullet_given_back_is_kept() {
        // R-3.1.72: a bullet without a link attaches nothing and is kept as written; given back
        // as it is, it is written again, its line as it was (its `*` marker too: R-3.1.72 "a
        // bullet the list keeps is its line as written", decision
        // 2026-11-30-give-and-edit-context-send-what-to-add-and-remove; this test expected `-`
        // before), while a new one is still refused.
        let text = "- [ ] Q\n  Context:\n    * just words\n    - [[A]]\n";
        assert_eq!(
            write(text, 0, &["just words", "[[A]]", "[[B]]"]),
            "- [ ] Q\n  Context:\n    * just words\n    - [[A]]\n    - [[B]]\n"
        );
        assert_eq!(
            parse(text).context_edit(0, &["other words".into()]),
            Err(ContextError::NotALink("other words".into()))
        );
    }

    #[test]
    fn r_3_1_72_links_match_in_nfc_and_nfd() {
        // R-3.1.72: an entry whose link, letter case aside, an item has is that item; names
        // compare as `model::fold` folds them, so macOS's NFD matches NFC text.
        let nfc = vec!["[[Café]]".to_owned()];
        let nfd = "Cafe\u{301}".to_owned();
        assert_eq!(
            context_entries_with(&nfc, std::slice::from_ref(&nfd), &[]),
            nfc
        );
        assert_eq!(
            context_entries_with(&nfc, &[], std::slice::from_ref(&nfd)),
            [] as [String; 0]
        );
        assert_eq!(
            link_key(&entry_link("[[Notes/A.MD#Héading]]").unwrap()),
            link_key(&entry_link("[[notes/a#He\u{301}ading]]").unwrap())
        );
    }

    #[test]
    fn r_3_1_72_crlf_notes_keep_their_shape() {
        let text = "- [ ] Q\r\n  Text\r\n  - [ ] A\r\n";
        let out = write(text, 0, &["[[A]]", "[[B]]"]);
        assert_eq!(
            out,
            "- [ ] Q\r\n  Text\r\n  Context:\r\n    - [[A]]\r\n    - [[B]]\r\n  - [ ] A\r\n"
        );
        let out2 = write(&out, 0, &["[[C]]"]);
        assert_eq!(
            out2,
            "- [ ] Q\r\n  Text\r\n  Context:\r\n    - [[C]]\r\n  - [ ] A\r\n"
        );
    }

    fn note_text() -> impl Strategy<Value = String> {
        crate::format::test_notes::note_from(vec![
            "- [ ] Q",
            "- [x] Done thing @id(t-aa1)",
            "  - [ ] Option A",
            "    - [ ] deep",
            "  Context line",
            "  - a bullet",
            "  Context:",
            "    - [[Old]]",
            "  Log:",
            "  Outcome: earlier",
            "",
            "# Heading",
            "Paragraph",
            "  ```",
            "  | a | b |",
            "  | - | - |",
            "  > quoted",
            "  ---",
        ])
    }

    /// The lines of task `index`'s item (its line to the line before the next task that is not
    /// one of its subtasks) and the line right after it.
    fn own_item_lines(note: &ParsedNote, index: usize) -> Vec<String> {
        let inside = |mut i: usize| loop {
            match note.tasks[i].parent {
                Some(p) if p == index => break true,
                Some(p) => i = p,
                None => break false,
            }
        };
        let from = note.tasks[index].location.line;
        let to = note
            .tasks
            .iter()
            .enumerate()
            .skip(index + 1)
            .find(|(i, _)| !inside(*i))
            .map_or(u32::MAX, |(_, t)| t.location.line);
        let src = note.source();
        (from..=to)
            .map_while(|n| note.line(n).map(|l| src[l.start..l.content_end].to_owned()))
            .collect()
    }

    fn entry() -> impl Strategy<Value = String> {
        prop_oneof![
            "[A-Za-z][A-Za-z0-9 ]{0,12}".prop_map(|n| format!("[[{}]]", n.trim())),
            Just("[[Budget 2027#Events]]".to_owned()),
            Just("[[@t-9a1b]]".to_owned()),
            Just("[file](files/a.pdf)".to_owned()),
            Just("[[Venue]] — the sizes".to_owned()),
        ]
    }

    proptest! {
        #[test]
        fn r_3_1_72_context_round_trips(text in note_text(), list in prop::collection::vec(entry(), 0..4), pick in 0usize..8) {
            // R-3.1.72: a written list reads back as written, every other task and line keeps
            // its text, writing it again changes nothing, the bytes outside the edit are kept
            // (R-3.1.25), and parsing alone changes nothing.
            let note = parse(&text);
            let index = pick % note.tasks.len();
            let edit = match note.context_edit(index, &list) {
                Ok(e) => e,
                Err(e) => {
                    prop_assert_eq!(e, ContextError::NoRoom);
                    // Only a code block, table, quote or rule in the task's own item (or on the
                    // line right after it) leaves no room: in plain text every list is written.
                    // (`---` under the marker makes it a heading; removing one of two lists
                    // would make the other the task's.)
                    let own = own_item_lines(&note, index);
                    prop_assert!(
                        own.iter().any(|l| ["```", "|", ">", "---"].iter().any(|m| l.trim_start().starts_with(m)))
                            || own.iter().filter(|l| l.trim() == "Context:").count() > 1,
                        "refused for no reason: {text:?}"
                    );
                    return Ok(());
                }
            };
            let Some(edit) = edit else {
                let now = note.context(index).map_or_default(|c| c.entries());
                prop_assert_eq!(now, list);
                return Ok(());
            };
            let (_, back) = crate::format::test_notes::applied_keeping_tasks(&text, &edit)?;
            let got = back.context(index).map_or_default(|c| c.entries());
            prop_assert_eq!(&got, &list);
            // Checked here on their own, not by the writer's read-back: every description line
            // but the list's is kept, task by task; the blocks keep their kinds and sizes; a new
            // list sits above the task's `Log:` or `Outcome:` line.
            let without_list = |n: &ParsedNote, i: usize| -> Vec<String> {
                let list = if i == index { n.context(i) } else { None };
                let mut out = Vec::new();
                for d in &n.tasks[i].description {
                    if list.as_ref().is_none_or(|c| d.line < c.line || d.line > c.last_line) {
                        out.push(d.text.clone());
                    }
                }
                out
            };
            for i in 0..note.tasks.len() {
                prop_assert_eq!(without_list(&back, i), without_list(&note, i), "task {}", i);
            }
            let sizes = |n: &ParsedNote| n.blocks.iter().map(|b| (b.kind, b.last_line - b.line)).collect::<Vec<_>>();
            prop_assert_eq!(sizes(&back), sizes(&note));
            if note.context(index).is_none() && !list.is_empty() {
                let first_sub = back.tasks[index].subtasks.first().map_or(u32::MAX, |&s| back.tasks[s].location.line);
                let marker = back.tasks[index].description.iter().find(|d| {
                    d.line < first_sub && !back.code_blocks.iter().any(|c| c.span.contains(d.span)) && (d.text.trim_start().starts_with("Log:") || d.text.trim_start().starts_with("Outcome:"))
                });
                if let (Some(m), Some(c)) = (marker, back.context(index)) {
                    prop_assert!(c.last_line < m.line, "the list is not above `{}`", m.text);
                }
            }
            for i in 0..note.tasks.len() {
                prop_assert_eq!(back.outcome(i).map(|o| o.text), note.outcome(i).map(|o| o.text));
                if i != index {
                    prop_assert_eq!(
                        back.context(i).map(|c| c.entries()),
                        note.context(i).map(|c| c.entries())
                    );
                }
            }
            prop_assert_eq!(back.context_edit(index, &list).unwrap(), None);
        }
    }

    #[test]
    fn r_3_10_34_a_text_is_written_word_for_word_unless_it_would_read_back_otherwise() {
        // Decision 2026-11-30-a-context-pack-is-text-and-links-the-agent-follows-the-links: a
        // text for the agent (the app's "Add a note", MCP's `context_add_text`, the CLI's
        // `--context-text`) is written as given, trimmed, a leading list marker dropped as the
        // bullet is one already; one that would read back as a link, a task or a quote is
        // refused, never written as something else.
        let ok = |t: &str| context_text(t).unwrap();
        assert_eq!(ok("  Ask Sam first "), Some("Ask Sam first".into()));
        assert_eq!(
            ok("See [[Budget]] — the 2027 line"),
            Some("See [[Budget]] — the 2027 line".into())
        );
        assert_eq!(ok("- Ask Sam"), Some("Ask Sam".into()));
        assert_eq!(ok("* - + Ask Sam"), Some("Ask Sam".into()));
        assert_eq!(ok("1. first, then 2."), Some("1. first, then 2.".into()));
        assert_eq!(
            ok("[docs](https://example.com) say so"),
            Some("[docs](https://example.com) say so".into())
        );
        assert_eq!(ok("-Ask"), Some("-Ask".into()));
        assert_eq!(ok("  "), None);
        assert_eq!(ok("- "), None);
        assert_eq!(ok(" - * "), None);
        for bad in [
            "[[Budget]] has the numbers",
            "[[@t-9a1b]]",
            "[a](a.pdf) here",
            "[ ] box",
            "- [x] done",
            "> quote",
            ">",
            // A heading inside the list item would be a heading of the note (R-3.1.72 "other
            // markdown"): later tasks' heading path and `[[Note#Plan]]` would change.
            "# Plan",
            "###### x",
            "```",
        ] {
            assert!(
                matches!(context_text(bad), Err(ContextError::NotText(_))),
                "{bad}"
            );
        }
        assert!(matches!(
            context_text("two\nlines"),
            Err(ContextError::LineBreak(_))
        ));
    }

    proptest! {
        #[test]
        fn r_3_10_34_a_text_reads_back_as_written(raw in "[ -~À-ÿ—\\t]{0,40}") {
            // Decision 2026-11-30-a-context-pack-is-text-and-links-the-agent-follows-the-links:
            // a text taken is written into a task's list as a bullet without a link that reads
            // back as exactly that text, the end of what was given; any other is refused.
            match context_text(&raw) {
                Ok(None) => prop_assert!(raw.trim_start_matches(['-', '*', '+', ' ', '\t']).trim().is_empty()),
                Ok(Some(t)) => {
                    prop_assert!(raw.trim().ends_with(&t), "{raw:?} -> {t:?}");
                    let text = "- [ ] Task @id(t-0001)\n  Context:\n    - [[A]]\n";
                    let note = parse(text);
                    let entries = vec!["[[A]]".to_owned(), t.clone()];
                    let edit = note.context_edit_with_text(0, &entries, std::slice::from_ref(&t)).unwrap().unwrap();
                    let back = parse(&apply_edits(text, &[edit]).unwrap());
                    let items = back.context(0).unwrap().items;
                    prop_assert_eq!(items.len(), 2);
                    prop_assert!(items[1].link.is_none());
                    prop_assert_eq!(&items[1].entry, &t);
                    prop_assert_eq!(back.tasks.len(), 1);
                    prop_assert_eq!(back.headings.len(), note.headings.len());
                    prop_assert_eq!(&back.blocks, &note.blocks);
                    prop_assert_eq!(back.code_blocks.len(), note.code_blocks.len());
                }
                Err(e) => prop_assert!(matches!(e, ContextError::NotText(_)), "{e}"),
            }
        }
    }
}
