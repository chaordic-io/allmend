// SPDX-License-Identifier: AGPL-3.0-or-later
//! Conflict callouts found again in a note's text, and resolved (R-3.4.13, R-3.6.24;
//! docs/proposals/app-sync.md §3.5, §4.6).
//!
//! [`callouts`] reads the callouts the merge wrote back out of a note as it is now. [`plan`]
//! turns a choice into edits of only the callout's lines and the local text it stands against:
//! "mine" removes the callout, "both" turns the quote back into plain text, "theirs" replaces
//! the local text with the quoted lines. The local text of a text callout is not marked in the
//! file (the format stays as it is, §4.6): the merge's history record keeps it, and "theirs" is
//! refused when that text is not right before the callout any more (§Q10 (a)). A task-title
//! callout knows its local side (the task line above it) and a frontmatter callout its keys.
//! Pure: no IO.

use std::ops::Range;

use jiff::civil::DateTime;

use super::{ConflictInfo, ConflictKind};
use crate::format::{Edit, Line, ParsedNote, apply_edits, parse_task_line};
use crate::model::Span;
use crate::paths::VaultPath;

/// What the merge writes before the remote side's actor in a callout's header (R-3.4.13).
pub const LABEL_PREFIX: &str = "Remote version — ";

/// A conflict callout as it is in a note now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Callout {
    /// From the start of its `[!conflict]` line to the end of its last quote line, terminators
    /// included.
    pub span: Range<usize>,
    /// The 1-based line of its `[!conflict]` line.
    pub line: u32,
    /// The spaces and tabs before its `>`: empty, or a task's content indent for a title
    /// callout (R-3.4.8).
    pub indent: String,
    /// The header after `[!conflict]`, trimmed (`Remote version — device:phone, 2026-12-22
    /// 09:30`).
    pub label: String,
    /// Each quoted line without its `>`, the one space after it, and its terminator.
    pub quoted: Vec<String>,
    /// Whether its header line is inside a fenced code block: an example of the format there
    /// (a guide quoting it) unless a merge record says the merge wrote it (a clash on a line of
    /// code).
    pub in_code: bool,
    /// Each quote line's bytes, terminator included.
    quote_lines: Vec<Range<usize>>,
    /// The header line's terminator.
    terminator: String,
}

/// The indent and label of a `> [!conflict]` line (any letter case, as lint finds it).
fn header(content: &str) -> Option<(&str, &str)> {
    let trimmed = content.trim_start_matches([' ', '\t']);
    let indent = &content[..content.len() - trimmed.len()];
    let rest = trimmed.strip_prefix('>')?.trim_start_matches([' ', '\t']);
    let tag = rest.get(..11)?;
    tag.eq_ignore_ascii_case("[!conflict]")
        .then(|| (indent, rest[11..].trim()))
}

/// The conflict callouts in `note`, in order, from its line table (the one the format reads:
/// LF, CRLF and a lone CR each end a line, a leading BOM is not part of the first). One inside
/// a fenced code block is marked [`Callout::in_code`].
#[must_use]
pub fn callouts(note: &ParsedNote) -> Vec<Callout> {
    let text = note.source();
    let lines = note.lines();
    let fenced = |at: usize| {
        note.code_blocks
            .iter()
            .any(|b| b.fenced && b.span.start <= at && at < b.span.end)
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i];
        let Some((indent, label)) = header(&text[l.start..l.content_end]) else {
            i += 1;
            continue;
        };
        let prefix = format!("{indent}>");
        let mut quoted = Vec::new();
        let mut quote_lines = Vec::new();
        let mut j = i + 1;
        while let Some(q) = lines.get(j) {
            let content = &text[q.start..q.content_end];
            let Some(rest) = content.strip_prefix(&prefix) else {
                break;
            };
            if header(content).is_some() {
                break;
            }
            quoted.push(rest.strip_prefix(' ').unwrap_or(rest).to_owned());
            quote_lines.push(q.start..q.end);
            j += 1;
        }
        out.push(Callout {
            span: l.start..lines[j - 1].end,
            line: u32::try_from(i + 1).unwrap_or(u32::MAX),
            indent: indent.to_owned(),
            label: label.to_owned(),
            quoted,
            in_code: fenced(l.start),
            quote_lines,
            terminator: text[l.content_end..l.end].to_owned(),
        });
        i = j;
    }
    out
}

/// Who and when a callout's header names (R-3.4.13): the remote actor as written, and its edit
/// time (a local time in the vault's zone) when the header has one.
#[must_use]
pub fn parse_label(label: &str) -> (String, Option<DateTime>) {
    let rest = label.strip_prefix(LABEL_PREFIX).unwrap_or(label);
    if let Some((who, when)) = rest.rsplit_once(", ")
        && let Ok(at) = DateTime::strptime("%Y-%m-%d %H:%M", when.trim())
    {
        return (who.to_owned(), Some(at));
    }
    (rest.to_owned(), None)
}

/// Which side a resolution keeps (R-3.6.24).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Keep {
    /// The text in place: the callout goes.
    Mine,
    /// The quoted text, in place of the local text.
    Theirs,
    /// Both: the quote becomes plain text below the local text.
    Both,
}

/// Why "Keep theirs" cannot be done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// The local text is unknown (no merge record) or no longer right before the callout
    /// (§Q10 (a): "Edit the note to choose").
    LocalUnknown,
}

impl Callout {
    /// The quote as plain text: each line at the callout's indent, with its own terminator.
    #[must_use]
    pub fn unquoted(&self, text: &str) -> String {
        let mut out = String::new();
        for (line, range) in self.quoted.iter().zip(&self.quote_lines) {
            let raw = &text[range.clone()];
            let content_len = raw.trim_end_matches(['\n', '\r']).len();
            out.push_str(&self.indent);
            out.push_str(line);
            out.push_str(&raw[content_len..]);
        }
        out
    }

    /// Whether the merge record's `entry` is this callout: the same quote, split into lines
    /// exactly as the merge split it when it wrote the callout.
    #[must_use]
    pub fn is_written_by(&self, entry: &ConflictInfo) -> bool {
        match entry.kind {
            ConflictKind::Title => {
                self.quoted.len() == 1
                    && self.quoted[0] == entry.remote.trim_start().trim_end_matches(['\n', '\r'])
            }
            _ => super::engine::split_lines(&entry.remote) == self.quoted,
        }
    }

    /// The line right above the callout, without its terminator.
    fn line_before(&self, text: &str) -> Option<Range<usize>> {
        let before = &text[..self.span.start];
        let body = before
            .strip_suffix("\r\n")
            .or_else(|| before.strip_suffix('\n'))
            .or_else(|| before.strip_suffix('\r'))?;
        let start = body.rfind(['\n', '\r']).map_or(0, |i| i + 1);
        Some(start..body.len())
    }

    /// Where `local` ends right before the callout, starting a line; `None` when it does not.
    /// A local text that ended the note without a terminator got one before the callout.
    #[must_use]
    pub fn local_before(&self, text: &str, local: &str) -> Option<Range<usize>> {
        let before = &text[..self.span.start];
        let ended;
        let local = if local.is_empty() || local.ends_with(['\n', '\r']) {
            local
        } else {
            ended = format!("{local}\n");
            &ended
        };
        if !before.ends_with(local) {
            return None;
        }
        let start = before.len() - local.len();
        let at_line_start = start == 0 || before[..start].ends_with(['\n', '\r']);
        at_line_start.then_some(start..self.span.start)
    }

    /// The frontmatter entries the quote holds, by key, each with its terminator (`ending`);
    /// `None` unless the quote reads as YAML entries.
    fn quoted_entries(&self, ending: &str) -> Option<Vec<(String, String)>> {
        if self.quoted.is_empty() {
            return None;
        }
        let mut synthetic = format!("---{ending}");
        for l in &self.quoted {
            synthetic.push_str(l);
            synthetic.push_str(ending);
        }
        synthetic.push_str("---");
        synthetic.push_str(ending);
        let path = VaultPath::new("conflict.md").ok()?;
        let note = ParsedNote::parse(path, synthetic.clone());
        let fm = note.frontmatter.as_ref()?;
        if fm.error.is_some() || fm.keys.is_empty() {
            return None;
        }
        // Every quoted line belongs to an entry: none is left behind.
        let mut at = fm.yaml_span.start;
        for k in &fm.keys {
            if k.span.start != at {
                return None;
            }
            at = k.span.end;
        }
        if at != fm.yaml_span.end || fm.span.end != synthetic.len() {
            return None;
        }
        Some(
            fm.keys
                .iter()
                .map(|k| {
                    (
                        k.key.clone(),
                        synthetic[k.span.start..k.span.end].to_owned(),
                    )
                })
                .collect(),
        )
    }
}

/// What a callout is about when no merge record says (R-3.4.8, R-3.4.11): a title callout is
/// indented under a task line and quotes one task line; a frontmatter callout follows the
/// frontmatter (after blank lines and other callouts only) and quotes YAML entries.
#[must_use]
pub fn guess_kind(text: &str, note: &ParsedNote, c: &Callout) -> ConflictKind {
    if title_quote(c).is_some() && c.line_before(text).is_some_and(|l| is_task(&text[l])) {
        return ConflictKind::Title;
    }
    if let Some(fm) = &note.frontmatter
        && fm.span.end <= c.span.start
        && lines_between(note, fm.span.end, c.span.start).all(|l| {
            let content = text[l.start..l.content_end].trim();
            content.is_empty() || content.starts_with('>')
        })
        && c.quoted_entries("\n").is_some()
    {
        return ConflictKind::Frontmatter;
    }
    ConflictKind::Text
}

/// The lines of `note` that start at or after `from` and end at or before `to`.
fn lines_between(note: &ParsedNote, from: usize, to: usize) -> impl Iterator<Item = &Line> {
    note.lines()
        .iter()
        .filter(move |l| l.start >= from && l.end <= to)
}

fn is_task(line: &str) -> bool {
    parse_task_line(line).is_some()
}

/// The `@id` of a task line, if it has one.
fn task_id(line: &str) -> Option<String> {
    parse_task_line(line)?
        .tokens
        .into_iter()
        .find(|t| t.key == "id")
        .and_then(|t| t.value)
}

/// What a title callout quotes (R-3.4.8): indented, one task line.
fn title_quote(c: &Callout) -> Option<&str> {
    match c.quoted.as_slice() {
        [one] if !c.indent.is_empty() && is_task(one) => Some(one.as_str()),
        _ => None,
    }
}

/// For a title callout: the task line above it, and the quoted remote task line; `None` unless
/// the line above is the task the quote belongs to. That is the task with the quote's `@id`;
/// without an id on both lines, the task line the merge's record kept, as it was. A line that
/// came between them since (a subtask typed under the task) is never taken for the task.
fn title_lines<'a>(
    text: &str,
    c: &'a Callout,
    record: Option<&ConflictInfo>,
) -> Option<(Range<usize>, &'a str)> {
    let remote = title_quote(c)?;
    let above = c.line_before(text)?;
    let line = &text[above.clone()];
    if !is_task(line) {
        return None;
    }
    // Without an id on both lines (none, or a raw edit that took one away on one side), the
    // merge record says which line the task is: the one it kept, unchanged since.
    let same = match (task_id(line), task_id(remote)) {
        (Some(a), Some(r)) => a == r,
        _ => record.is_some_and(|r| r.local.trim_end_matches(['\n', '\r']) == line),
    };
    same.then_some((above, remote))
}

/// The text the local side has: the record's local text when it is still right before the
/// callout (a text callout), the task line above (a title callout), the entries with the
/// quoted keys (a frontmatter callout); else the record's text, else the lines right above the
/// callout up to a blank line, as a hint.
#[must_use]
pub fn mine_text(
    text: &str,
    note: &ParsedNote,
    c: &Callout,
    kind: ConflictKind,
    record: Option<&ConflictInfo>,
) -> String {
    match kind {
        ConflictKind::Title => {
            if let Some((above, _)) = title_lines(text, c, record) {
                return text[above].trim_start().to_owned();
            }
        }
        ConflictKind::Frontmatter => {
            if let Some(entries) = frontmatter_entries(note, c) {
                return entries
                    .iter()
                    .map(|(range, _)| &text[range.clone()])
                    .collect();
            }
        }
        ConflictKind::Text => {}
    }
    if let Some(r) = record {
        return r.local.clone();
    }
    paragraph_above(note, c)
}

/// The non-blank lines right above the callout.
fn paragraph_above(note: &ParsedNote, c: &Callout) -> String {
    let text = note.source();
    let lines: Vec<&Line> = lines_between(note, 0, c.span.start).collect();
    let first = lines
        .iter()
        .rposition(|l| text[l.start..l.content_end].trim().is_empty())
        .map_or(0, |i| i + 1);
    lines
        .get(first)
        .map_or_else(String::new, |l| text[l.start..c.span.start].to_owned())
}

/// The blank line right after the callout when the merge put it there to end the quote
/// (`record.separated`), to go with the callout on Keep mine and Keep theirs: neither side had
/// it (assumed 2026-12-22, not confirmed). Its end, else the callout's.
fn end_with_separator(text: &str, c: &Callout, record: Option<&ConflictInfo>) -> usize {
    let rest = &text[c.span.end..];
    let blank = ["\r\n", "\n", "\r"]
        .into_iter()
        .find(|t| rest.starts_with(t));
    match (record, blank) {
        (Some(r), Some(t)) if r.separated => c.span.end + t.len(),
        _ => c.span.end,
    }
}

/// The note's frontmatter entries for each key the quote holds, with the quoted entry that
/// replaces each; `None` unless every quoted key is in the frontmatter.
fn frontmatter_entries(note: &ParsedNote, c: &Callout) -> Option<Vec<(Range<usize>, String)>> {
    let fm = note.frontmatter.as_ref()?;
    let ending = if note.source()[fm.span.start..fm.span.end].contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    c.quoted_entries(ending)?
        .into_iter()
        .map(|(key, entry)| {
            fm.keys
                .iter()
                .find(|k| k.key == key)
                .map(|k| (k.span.start..k.span.end, entry))
        })
        .collect()
}

/// The edits that resolve `c` in `text` (`note` is `text` parsed): only the callout's lines
/// (with the blank line the merge added after it, for "mine" and "theirs"), and for "theirs"
/// the local text it replaces. `record` is what the merge's record kept for it, if found.
///
/// # Errors
/// [`Refused::LocalUnknown`] for "theirs" when the local side is not known in the text now.
pub fn plan(
    text: &str,
    note: &ParsedNote,
    c: &Callout,
    kind: ConflictKind,
    keep: Keep,
    record: Option<&ConflictInfo>,
) -> Result<Vec<Edit>, Refused> {
    let edit =
        |range: Range<usize>, with: String| Edit::replace(Span::new(range.start, range.end), with);
    let local = record.map(|r| r.local.as_str());
    // The callout with the blank line the merge added after it.
    let gone = c.span.start..end_with_separator(text, c, record);
    match (keep, kind) {
        (Keep::Mine, _) => Ok(vec![edit(gone, String::new())]),
        (Keep::Both, ConflictKind::Title) => {
            // The remote title as a line of the task's description: unquoted as a task line,
            // it would be a subtask with the same `@id`. Its tokens were merged field by field
            // into the task line already (R-3.4.5 to R-3.4.7). A quote that is no task line
            // with a title is unquoted as it is, so no text is lost.
            let title = match c.quoted.as_slice() {
                [one] => parse_task_line(one)
                    .map(|t| t.title.trim().to_owned())
                    .filter(|t| !t.is_empty()),
                _ => None,
            };
            let with = title.map_or_else(
                || c.unquoted(text),
                |t| format!("{}{t}{}", c.indent, c.terminator),
            );
            Ok(vec![edit(c.span.clone(), with)])
        }
        (Keep::Both, _) => Ok(vec![edit(c.span.clone(), c.unquoted(text))]),
        (Keep::Theirs, ConflictKind::Title) => {
            let (above, remote) = title_lines(text, c, record).ok_or(Refused::LocalUnknown)?;
            let line = &text[above.clone()];
            let indent = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
            Ok(vec![
                edit(above, format!("{indent}{remote}")),
                edit(gone, String::new()),
            ])
        }
        (Keep::Theirs, ConflictKind::Frontmatter) => {
            if let Some(entries) = frontmatter_entries(note, c) {
                let mut edits: Vec<Edit> = entries
                    .into_iter()
                    .map(|(range, entry)| edit(range, entry))
                    .collect();
                edits.push(edit(gone, String::new()));
                return Ok(edits);
            }
            // Clashing lines of frontmatter that is not valid YAML (R-3.4.11): the recorded
            // local lines, right before the callout or found once inside the frontmatter's
            // YAML, starting a line there.
            if let Some(range) = local.and_then(|l| c.local_before(text, l)) {
                return Ok(vec![edit(range.start..gone.end, c.unquoted(text))]);
            }
            let fm = note.frontmatter.as_ref().ok_or(Refused::LocalUnknown)?;
            let local = local
                .filter(|l| !l.is_empty())
                .ok_or(Refused::LocalUnknown)?;
            let yaml = fm.yaml_span.start..fm.yaml_span.end;
            let mut found = text[yaml.clone()]
                .match_indices(local)
                .map(|(at, _)| yaml.start + at)
                .filter(|&at| at == 0 || text[..at].ends_with(['\n', '\r']));
            let (Some(start), None) = (found.next(), found.next()) else {
                return Err(Refused::LocalUnknown);
            };
            Ok(vec![
                edit(start..start + local.len(), c.unquoted(text)),
                edit(gone, String::new()),
            ])
        }
        (Keep::Theirs, ConflictKind::Text) => {
            let range = local
                .and_then(|l| c.local_before(text, l))
                .ok_or(Refused::LocalUnknown)?;
            Ok(vec![edit(range.start..gone.end, c.unquoted(text))])
        }
    }
}

/// `text` with `c` resolved as `keep` ([`plan`], then the edits applied).
///
/// # Errors
/// As [`plan`].
pub fn resolve(
    text: &str,
    note: &ParsedNote,
    c: &Callout,
    kind: ConflictKind,
    keep: Keep,
    record: Option<&ConflictInfo>,
) -> Result<String, Refused> {
    let edits = plan(text, note, c, kind, keep, record)?;
    // The edits are disjoint by construction: the local text ends where the callout starts,
    // and frontmatter entries end before it.
    apply_edits(text, &edits).map_err(|_| Refused::LocalUnknown)
}
