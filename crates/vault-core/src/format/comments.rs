// SPDX-License-Identifier: AGPL-3.0-or-later
//! A task's comments (docs/proposals/task-comments-and-notes.md, step 1; R-3.1.89): a
//! `Comments:` description line followed by one bullet per comment, oldest first, each
//! `<YYYY-MM-DD HH:MM> <author>: <text>`, further lines of a comment indented under its bullet.
//! The work log of the agent guide's earlier convention (a `Log:` line and bullets, R-3.3.80) is
//! read as comments too, so old tasks keep their trail.
//!
//! The lists are ordinary description text (R-3.1.20): they read the same in any editor,
//! round-trip as all text does (R-3.1.25), and their links are the task's (R-3.2.23). Only
//! `vault-core` reads or writes them (E12); every write here is a minimal edit checked to read
//! back as exactly the comments meant, with the rest of the note unchanged.

use serde::{Deserialize, Serialize};

use super::context::indent_width;
use super::{Edit, ParsedNote, dominant_ending};
use crate::model::{DescriptionLine, Span};

/// What starts a task's comment list, after the task's content indentation: always this English
/// word, as `Context:` and `Outcome:` are (R-3.1.89).
pub const COMMENTS_MARKER: &str = "Comments:";

/// What starts the work log of the agent guide's earlier convention (R-3.3.80), read as comments.
pub const LOG_MARKER: &str = "Log:";

/// The shape of a comment's time, local in the vault's zone: `2026-12-06 14:02`.
const STAMP_FORMAT: &str = "%Y-%m-%d %H:%M";

/// The length of a time written in [`STAMP_FORMAT`].
const STAMP_LEN: usize = 16;

/// Which list a comment is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommentListKind {
    /// A `Comments:` list, the one Allmend writes.
    Comments,
    /// A `Log:` list (the agent guide's earlier work log), read as comments.
    Log,
}

impl CommentListKind {
    /// The marker line's text.
    #[must_use]
    pub fn marker(self) -> &'static str {
        match self {
            Self::Comments => COMMENTS_MARKER,
            Self::Log => LOG_MARKER,
        }
    }
}

/// One comment as read (R-3.1.89).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
    /// When it was written, as written (`2026-12-06 14:02`, local in the vault's zone); `None`
    /// for a bullet that does not start with a time (a work log entry).
    pub at: Option<String>,
    /// Who wrote it (the actor, `agent:claude`, `app`, `user:…`), as written; `None` for a
    /// bullet without one.
    pub author: Option<String>,
    /// The text: the bullet's after the time and author (the whole bullet's without them), then
    /// each further line without the bullet's indentation, joined with `\n`; trailing spaces of
    /// each line left out.
    pub text: String,
    /// The bullet's line, 1-based.
    pub line: u32,
    /// The comment's last line, 1-based.
    pub last_line: u32,
}

/// A task's `Comments:` or `Log:` list as read (R-3.1.89).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentList {
    /// Which list.
    pub kind: CommentListKind,
    /// The marker line, 1-based.
    pub line: u32,
    /// The list's last line (the marker's when it has no comments), 1-based.
    pub last_line: u32,
    /// The comments, in written order.
    pub items: Vec<Comment>,
}

/// Why a comment cannot be written (R-3.1.89).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CommentError {
    /// The text is empty or only whitespace.
    #[error("a comment needs text")]
    Blank,
    /// The text would not read back as exactly this comment: a line of it would be a task, a
    /// heading, a table, a quote, a rule or a code block, or another part of the note.
    #[error(
        "`{0}` cannot be written as a comment: it would read back as a task, heading, table, quote, rule or code block, not as this text"
    )]
    NotText(String),
    /// The task's description leaves no room for the comment without changing a code block,
    /// table, quote or the lines around it.
    #[error(
        "the comment cannot be written into this task: its description leaves no room for it without changing a code block, table, quote or the lines around it"
    )]
    NoRoom,
    /// The task has no comment at this index.
    #[error("the task has no comment {0}")]
    NoSuchComment(usize),
}

/// `raw` as a comment's text is written (R-3.1.89): line breaks made `\n`, each line's trailing
/// whitespace and the first line's leading whitespace left out, blank lines before and after the
/// text dropped; every other character kept as given, the blank lines between paragraphs too.
///
/// # Errors
/// [`CommentError::Blank`] for a text with nothing but whitespace.
pub fn comment_text(raw: &str) -> Result<String, CommentError> {
    let unified = raw.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = unified.lines().map(str::trim_end).collect();
    let first = lines.iter().position(|l| !l.is_empty());
    let last = lines.iter().rposition(|l| !l.is_empty());
    let (Some(first), Some(last)) = (first, last) else {
        return Err(CommentError::Blank);
    };
    let mut out = lines[first].trim_start().to_owned();
    for l in &lines[first + 1..=last] {
        out.push('\n');
        out.push_str(l);
    }
    Ok(out)
}

/// Whether `s` is a comment's time, `YYYY-MM-DD HH:MM` (a real date and time).
#[must_use]
pub fn is_comment_stamp(s: &str) -> bool {
    s.len() == STAMP_LEN && s.is_ascii() && jiff::civil::DateTime::strptime(STAMP_FORMAT, s).is_ok()
}

/// A comment's time for `now`: its local date and time to the minute, `2026-12-06 14:02`.
#[must_use]
pub fn comment_stamp(now: &jiff::civil::DateTime) -> String {
    now.strftime(STAMP_FORMAT).to_string()
}

/// A bullet's text split into its time, its author and the byte offset where the comment's own
/// text starts (R-3.1.89): a time `YYYY-MM-DD HH:MM` then a space, then a word without
/// whitespace ending in `:` (the author, the colon left out). A bullet without a time has
/// neither; one with a time but no such word has no author.
fn split_head(s: &str) -> (Option<String>, Option<String>, usize) {
    let Some(stamp) = s.get(..STAMP_LEN).filter(|t| is_comment_stamp(t)) else {
        return (None, None, 0);
    };
    let after = &s[STAMP_LEN..];
    if !after.is_empty() && !after.starts_with([' ', '\t']) {
        return (None, None, 0);
    }
    let lead = after.len() - after.trim_start().len();
    let rest = &after[lead..];
    let word_len = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let word = &rest[..word_len];
    let at = STAMP_LEN + lead;
    match word.strip_suffix(':') {
        Some(author) if !author.is_empty() => {
            let after_word = &rest[word_len..];
            let gap = after_word.len() - after_word.trim_start().len();
            (
                Some(stamp.to_owned()),
                Some(author.to_owned()),
                at + word_len + gap,
            )
        }
        _ => (Some(stamp.to_owned()), None, at),
    }
}

/// Whether a description line's text is `marker` after at most three spaces, trailing
/// whitespace ignored.
fn is_marker(text: &str, marker: &str) -> bool {
    let lead = text.len() - text.trim_start_matches(' ').len();
    lead <= 3 && text[lead..].trim_end() == marker
}

/// The text after a bullet marker (`-`, `*` or `+` and a space or tab) and its byte offset in
/// `trimmed`, `None` for another line.
fn bullet_start(trimmed: &str) -> Option<usize> {
    let rest = trimmed.strip_prefix(['-', '*', '+'])?;
    if !rest.starts_with([' ', '\t']) {
        return None;
    }
    let spaces = rest.len() - rest.trim_start_matches([' ', '\t']).len();
    Some(1 + spaces)
}

/// A line's indentation, as written.
fn leading(raw: &str) -> &str {
    &raw[..raw.len() - raw.trim_start_matches([' ', '\t']).len()]
}

/// `raw` without its indentation up to display column `cols` (a tab counting to the next
/// multiple of four): a further line of a comment without the comment's indentation.
fn strip_cols(raw: &str, cols: usize) -> &str {
    let mut w = 0;
    for (i, c) in raw.char_indices() {
        if w >= cols {
            return &raw[i..];
        }
        match c {
            ' ' => w += 1,
            '\t' => w += 4 - w % 4,
            _ => return &raw[i..],
        }
    }
    ""
}

/// The bullets' indentation for a marker at `indent`: two spaces deeper, and at least at
/// `content` (two past the checkbox).
fn deeper(indent: &str, content: usize) -> String {
    let b = format!("{indent}  ");
    if indent_width(&b) < content {
        " ".repeat(content)
    } else {
        b
    }
}

/// A comment's lines as written: the bullet `- <at> <author>: <first line>` at `bullet`, each
/// further line at `bullet` and two spaces (a blank line as a blank line), joined by `ending`.
fn render(bullet: &str, at: &str, author: &str, text: &str, ending: &str) -> String {
    let mut lines = text.split('\n');
    let mut out = format!(
        "{bullet}- {at} {author}: {}",
        lines.next().unwrap_or_default()
    );
    for l in lines {
        out.push_str(ending);
        if !l.is_empty() {
            out.push_str(bullet);
            out.push_str("  ");
            out.push_str(l);
        }
    }
    out
}

/// What a comment reads back as: its time, author and text.
type Said = (Option<String>, Option<String>, String);

fn said(c: &Comment) -> Said {
    (c.at.clone(), c.author.clone(), c.text.clone())
}

impl ParsedNote {
    /// Whether the span lies in a code block.
    fn span_in_code(&self, span: Span) -> bool {
        self.code_blocks.iter().any(|c| c.span.contains(span))
    }

    /// Task `index`'s list of `kind` (R-3.1.89): its first description line outside a code block
    /// whose text, after at most three spaces, is the marker, and the comments right below it.
    /// A comment is a bullet indented deeper than the marker (and no deeper than the list's
    /// first bullet), with the lines below it indented deeper than the bullet; blank lines
    /// between them are part of it when such a line follows. The first other line ends the list.
    #[must_use]
    pub fn comment_list(&self, index: usize, kind: CommentListKind) -> Option<CommentList> {
        let task = self.tasks.get(index)?;
        let at = task
            .description
            .iter()
            .position(|d| !self.span_in_code(d.span) && is_marker(&d.text, kind.marker()))?;
        Some(self.read_list(&task.description, at, kind))
    }

    /// The list whose marker is `lines[at]`.
    fn read_list(
        &self,
        lines: &[DescriptionLine],
        at: usize,
        kind: CommentListKind,
    ) -> CommentList {
        let src = self.source();
        let marker = &lines[at];
        let depth = indent_width(&src[marker.span.range()]);
        let mut last = marker.line;
        let mut items: Vec<Comment> = Vec::new();
        // The open comment: its bullet's indentation and its text's column.
        let mut open: Option<(usize, usize)> = None;
        for d in &lines[at + 1..] {
            let raw = &src[d.span.range()];
            let width = indent_width(raw);
            let gap = d.line - last - 1;
            if gap > 0 && !((last + 1)..d.line).all(|n| self.blank(n)) {
                break;
            }
            let trimmed = raw.trim_start_matches([' ', '\t']);
            let bullet = bullet_start(trimmed);
            let first_width = items
                .first()
                .and_then(|c| self.line(c.line))
                .map(|l| indent_width(&src[l.start..l.content_end]));
            let new_bullet = bullet.is_some()
                && width > depth
                && open.is_none_or(|(b, _)| width <= b)
                && first_width.is_none_or(|f| width <= f);
            if new_bullet {
                let skip = bullet.unwrap_or(0);
                let body = trimmed[skip..].trim();
                let (at, author, start) = split_head(body);
                items.push(Comment {
                    at,
                    author,
                    text: body[start..].trim().to_owned(),
                    line: d.line,
                    last_line: d.line,
                });
                open = Some((width, width + skip));
            } else if let (Some((b, col)), Some(c)) = (open, items.last_mut())
                && width > b
            {
                for _ in 0..gap {
                    c.text.push('\n');
                }
                c.text.push('\n');
                c.text.push_str(strip_cols(raw, col).trim_end());
                c.last_line = d.line;
            } else {
                break;
            }
            last = d.line;
        }
        CommentList {
            kind,
            line: marker.line,
            last_line: last,
            items,
        }
    }

    /// Whether line `n` is there and blank.
    fn blank(&self, n: u32) -> bool {
        self.line(n)
            .is_some_and(|l| self.source()[l.start..l.content_end].trim().is_empty())
    }

    /// Task `index`'s comment lists, the `Log:` one and the `Comments:` one, in line order.
    #[must_use]
    pub fn comment_lists(&self, index: usize) -> Vec<CommentList> {
        let mut lists: Vec<CommentList> = [CommentListKind::Log, CommentListKind::Comments]
            .into_iter()
            .filter_map(|k| self.comment_list(index, k))
            .collect();
        lists.sort_by_key(|l| l.line);
        lists
    }

    /// Task `index`'s comments (R-3.1.89): those of its `Log:` and `Comments:` lists, in line
    /// order; a comment's index in this list is what editing and deleting it name.
    #[must_use]
    pub fn comments(&self, index: usize) -> Vec<Comment> {
        self.comment_lists(index)
            .into_iter()
            .flat_map(|l| l.items)
            .collect()
    }

    /// The edit that adds a comment by `author` at `at` with `text` (already made a comment's
    /// text by [`comment_text`]) to task `index` (R-3.1.89): a bullet after the last comment of
    /// its `Comments:` list, at that list's bullets' indentation; without a list, a new one after
    /// the task's description lines above its first subtask and above its `Outcome:` line, at the
    /// first description line's indentation, its bullets two spaces deeper. A blank line goes
    /// before a new list when the line above is a table row, a quote or in another list item, and
    /// after it when a line below would be taken into its last bullet (an `Outcome:` line).
    ///
    /// # Errors
    /// [`CommentError::Blank`] for an empty text, [`CommentError::NotText`] for one that would
    /// read back as other markdown, [`CommentError::NoRoom`] when no placement reads back with
    /// the rest of the note unchanged, [`CommentError::NoSuchComment`] for a missing task.
    pub fn comment_add_edit(
        &self,
        index: usize,
        at: &str,
        author: &str,
        text: &str,
    ) -> Result<Edit, CommentError> {
        if text.trim().is_empty() {
            return Err(CommentError::Blank);
        }
        if self.tasks.get(index).is_none() {
            return Err(CommentError::NoSuchComment(0));
        }
        self.checked_add(index, at, author, text)?
            .ok_or_else(|| self.why_refused(text))
    }

    /// The first placement of a new comment that reads back (R-3.1.89), `None` when none does.
    fn checked_add(
        &self,
        index: usize,
        at: &str,
        author: &str,
        text: &str,
    ) -> Result<Option<Edit>, CommentError> {
        let ending = dominant_ending(self.source());
        let list = self.comment_list(index, CommentListKind::Comments);
        let (after, candidates) = match &list {
            Some(l) => (
                l.last_line,
                self.append_candidates(index, l, at, author, text, ending),
            ),
            None => self.new_list_candidates(index, at, author, text, ending)?,
        };
        // The new comment reads back after every comment above where it goes.
        let mut want: Vec<Said> = self.comments(index).iter().map(said).collect();
        let before = self
            .comments(index)
            .iter()
            .filter(|c| c.line <= after)
            .count();
        let new = (
            Some(at.to_owned()),
            Some(author.to_owned()),
            text.to_owned(),
        );
        want.insert(before, new);
        let kind = CommentListKind::Comments;
        Ok(candidates
            .into_iter()
            .find(|e| self.comments_read_back(e, index, kind, &want)))
    }

    /// Where a bullet goes after the list's last comment: right after it, or, for a list without
    /// comments followed by a line its bullet would take in, with a blank line after it first.
    fn append_candidates(
        &self,
        index: usize,
        list: &CommentList,
        at: &str,
        author: &str,
        text: &str,
        ending: &str,
    ) -> Vec<Edit> {
        let src = self.source();
        let Some(last) = self.line(list.last_line) else {
            return Vec::new();
        };
        let bullet = match list.items.first().and_then(|c| self.line(c.line)) {
            Some(l) => leading(&src[l.start..l.content_end]).to_owned(),
            None => {
                let content = indent_width(&self.checkbox_column(index)) + 2;
                let marker = self
                    .line(list.line)
                    .map_or("", |l| leading(&src[l.start..l.content_end]));
                deeper(marker, content)
            }
        };
        let gap = if last.end == last.content_end {
            ending
        } else {
            ""
        };
        let body = format!("{gap}{}{ending}", render(&bullet, at, author, text, ending));
        let blank_after = format!("{body}{ending}");
        if list.items.is_empty() && self.below_would_join(list.last_line + 1) {
            vec![
                Edit::insert(last.end, blank_after),
                Edit::insert(last.end, body),
            ]
        } else {
            vec![
                Edit::insert(last.end, body),
                Edit::insert(last.end, blank_after),
            ]
        }
    }

    /// Where a new list may go, best first (R-3.1.89): after the task's description lines above
    /// its first subtask and above its `Outcome:` line; and the line it goes after.
    fn new_list_candidates(
        &self,
        index: usize,
        at: &str,
        author: &str,
        text: &str,
        ending: &str,
    ) -> Result<(u32, Vec<Edit>), CommentError> {
        let task = &self.tasks[index];
        let content = indent_width(&self.checkbox_column(index)) + 2;
        let above_sub = self.description_above_subtasks(index);
        let outcome = above_sub.iter().find(|d| {
            !self.span_in_code(d.span) && {
                let lead = d.text.len() - d.text.trim_start_matches(' ').len();
                lead <= 3 && d.text[lead..].starts_with(super::OUTCOME_MARKER)
            }
        });
        let after = match outcome {
            Some(o) => o.line - 1,
            None => above_sub.last().map_or(task.location.line, |d| d.line),
        };
        let place = self
            .new_line_after(index, after, ending, true)
            .ok_or(CommentError::NoRoom)?;
        let mut gap = place.gap.clone();
        // Right under another list's bullet (a `Context:` or `Log:` list) the marker would be
        // that bullet's lazy continuation in other editors: a blank line keeps it out.
        if gap.is_empty() && after > task.location.line && self.in_description_item(after, index) {
            gap.push_str(ending);
        }
        let indent = &place.indent;
        let list = format!(
            "{gap}{indent}{COMMENTS_MARKER}{ending}{}{ending}",
            render(&deeper(indent, content), at, author, text, ending)
        );
        let with_blank = format!("{list}{ending}");
        let edits = if outcome.is_some() || self.below_would_join(after + 1) {
            vec![
                Edit::insert(place.at, with_blank),
                Edit::insert(place.at, list),
            ]
        } else {
            vec![
                Edit::insert(place.at, list),
                Edit::insert(place.at, with_blank),
            ]
        };
        Ok((after, edits))
    }

    /// Whether line `n` is in a list item inside task `index`'s item that is no task.
    pub(super) fn in_description_item(&self, n: u32, index: usize) -> bool {
        let task_line = self.tasks[index].location.line;
        self.list_items.iter().any(|li| {
            li.task.is_none() && li.line > task_line && (li.line..=li.last_line).contains(&n)
        })
    }

    /// Whether line `n` is text a bullet right above it would take in as its lazy continuation:
    /// a non-blank line that is no bullet, no task and no fence.
    fn below_would_join(&self, n: u32) -> bool {
        let Some(l) = self.line(n) else {
            return false;
        };
        let t = self.source()[l.start..l.content_end].trim_start_matches([' ', '\t']);
        !t.trim().is_empty()
            && bullet_start(t).is_none()
            && !t.starts_with("```")
            && !t.starts_with("~~~")
            && !self.tasks.iter().any(|x| x.location.line == n)
    }

    /// The edit that makes comment `n` of task `index` (as [`ParsedNote::comments`] counts) say
    /// `text` (already made a comment's text by [`comment_text`]): its bullet keeps its marker,
    /// indentation, time and author as written; its text and further lines are replaced. `None`
    /// when it says that already.
    ///
    /// # Errors
    /// [`CommentError::NoSuchComment`]; [`CommentError::Blank`], [`CommentError::NotText`] and
    /// [`CommentError::NoRoom`] as for adding.
    pub fn comment_edit_edit(
        &self,
        index: usize,
        n: usize,
        text: &str,
    ) -> Result<Option<Edit>, CommentError> {
        if text.trim().is_empty() {
            return Err(CommentError::Blank);
        }
        let (kind, comment) = self.nth_comment(index, n)?;
        if comment.text == text {
            return Ok(None);
        }
        let src = self.source();
        let ending = dominant_ending(src);
        let first = self
            .line(comment.line)
            .ok_or(CommentError::NoSuchComment(n))?;
        let last = self
            .line(comment.last_line)
            .ok_or(CommentError::NoSuchComment(n))?;
        let raw = &src[first.start..first.content_end];
        let lead = leading(raw);
        let skip = bullet_start(&raw[lead.len()..]).ok_or(CommentError::NoSuchComment(n))?;
        let body_at = lead.len() + skip;
        let body = &raw[body_at..];
        let (_, _, start) = split_head(body);
        // The time and author stay as written; the text starts one space after them (at the
        // bullet's text without them).
        let mut out = String::new();
        let from = if start > 0 {
            out.push(' ');
            first.start + body_at + body[..start].trim_end().len()
        } else {
            first.start + body_at
        };
        let mut lines = text.split('\n');
        out.push_str(lines.next().unwrap_or_default());
        let cont = " ".repeat(indent_width(lead) + skip);
        for l in lines {
            out.push_str(ending);
            if !l.is_empty() {
                out.push_str(&cont);
                out.push_str(l);
            }
        }
        let edit = Edit::replace(Span::new(from, last.content_end), out);
        let mut want: Vec<Said> = self.comments(index).iter().map(said).collect();
        want[n].2 = text.to_owned();
        if self.comments_read_back(&edit, index, kind, &want) {
            Ok(Some(edit))
        } else {
            Err(self.why_refused(text))
        }
    }

    /// The edit that takes comment `n` of task `index` off (R-3.1.89): its lines; the list's
    /// marker too when it was the list's only comment, with the blank lines a write of that
    /// comment would have put around the list, so adding and deleting a comment gives the text
    /// back.
    ///
    /// # Errors
    /// [`CommentError::NoSuchComment`]; [`CommentError::NoRoom`] when taking it off would change
    /// the rest of the note.
    pub fn comment_delete_edit(&self, index: usize, n: usize) -> Result<Edit, CommentError> {
        let (kind, comment) = self.nth_comment(index, n)?;
        let list = self
            .comment_list(index, kind)
            .ok_or(CommentError::NoSuchComment(n))?;
        let mut want: Vec<Said> = self.comments(index).iter().map(said).collect();
        want.remove(n);
        let (from_line, to_line) = if list.items.len() == 1 {
            (list.line, list.last_line)
        } else {
            (comment.line, comment.last_line)
        };
        let first = self.line(from_line).ok_or(CommentError::NoRoom)?;
        let last = self.line(to_line).ok_or(CommentError::NoRoom)?;
        let mut candidates = Vec::new();
        if last.end == last.content_end && from_line > 1 {
            // The lines end the note without a terminator: the break before them goes.
            let above = self.line(from_line - 1).ok_or(CommentError::NoRoom)?;
            candidates.push(Span::new(above.content_end, last.content_end));
        } else {
            if list.items.len() == 1
                && let (Some(at), Some(author)) = (&comment.at, &comment.author)
            {
                candidates.extend(self.comment_list_with_its_blanks(
                    index,
                    &list,
                    at,
                    author,
                    &comment.text,
                ));
            }
            candidates.push(Span::new(first.start, last.end));
        }
        candidates
            .into_iter()
            .map(Edit::delete)
            .find(|e| self.comments_read_back(e, index, kind, &want))
            .ok_or(CommentError::NoRoom)
    }

    /// The bytes taking the only comment of `list` off takes, with the blank line before and
    /// after the list when adding that comment to the note without them gives this note back, as
    /// the `Context:` list does (R-3.1.72): both blank lines first. Where a note with one of them
    /// and one without would both give this note (a blank line the person wrote beside where the
    /// list went), that blank line goes too.
    fn comment_list_with_its_blanks(
        &self,
        index: usize,
        list: &CommentList,
        at: &str,
        author: &str,
        text: &str,
    ) -> Vec<Span> {
        let src = self.source();
        let (Some(first), Some(last)) = (self.line(list.line), self.line(list.last_line)) else {
            return Vec::new();
        };
        let blank = |n: u32| self.line(n).filter(|_| self.blank(n));
        let before = list.line.checked_sub(1).and_then(blank).map(|l| l.start);
        let after = blank(list.last_line + 1).map(|l| l.end);
        [(before, after), (None, after), (before, None), (None, None)]
            .into_iter()
            .map(|(b, a)| Span::new(b.unwrap_or(first.start), a.unwrap_or(last.end)))
            .filter(|span| {
                let Ok(without) = super::apply_edits(src, &[Edit::delete(*span)]) else {
                    return false;
                };
                let note = Self::parse(self.path.clone(), without.clone());
                note.comment_add_edit(index, at, author, text)
                    .ok()
                    .and_then(|e| super::apply_edits(&without, &[e]).ok())
                    .is_some_and(|back| back == src)
            })
            .take(1)
            .collect()
    }

    /// Comment `n` of task `index` and the list it is in.
    fn nth_comment(
        &self,
        index: usize,
        n: usize,
    ) -> Result<(CommentListKind, Comment), CommentError> {
        self.comment_lists(index)
            .into_iter()
            .flat_map(|l| l.items.into_iter().map(move |c| (l.kind, c)))
            .nth(n)
            .ok_or(CommentError::NoSuchComment(n))
    }

    /// Why a comment with `text` was refused: [`CommentError::NotText`] when it can't be written
    /// even into a task with nothing else, else [`CommentError::NoRoom`].
    fn why_refused(&self, text: &str) -> CommentError {
        let Ok(path) = crate::paths::VaultPath::new("comment.md") else {
            return CommentError::NoRoom;
        };
        let bare = Self::parse(path, "- [ ] T\n".to_owned());
        match bare.checked_add(0, "2026-01-01 00:00", "app", text) {
            Ok(Some(_)) => CommentError::NoRoom,
            _ => CommentError::NotText(text.to_owned()),
        }
    }

    /// Whether this note with `edit` applied has exactly `want` as task `index`'s comments, with
    /// every task's title and parent, the blocks, headings and code blocks, the task's Outcome
    /// and `Context:` list and every description line outside its list of `kind` as they were.
    fn comments_read_back(
        &self,
        edit: &Edit,
        index: usize,
        kind: CommentListKind,
        want: &[Said],
    ) -> bool {
        let Some(parsed) = self.applied_same_tasks(edit) else {
            return false;
        };
        let got: Vec<Said> = parsed.comments(index).iter().map(said).collect();
        let headings = |n: &Self| {
            n.headings
                .iter()
                .map(|h| (h.level, h.text.clone()))
                .collect::<Vec<_>>()
        };
        got == want
            && self.blocks_kept(&parsed, edit)
            && headings(self) == headings(&parsed)
            && self.code_blocks.len() == parsed.code_blocks.len()
            && self.outcome(index).map(|o| o.text) == parsed.outcome(index).map(|o| o.text)
            && self.context(index).map(|c| c.entries())
                == parsed.context(index).map(|c| c.entries())
            && self.other_descriptions_kept(&parsed, index, &|note| {
                note.comment_list(index, kind)
                    .map(|l| (l.line, l.last_line))
            })
    }
}

#[cfg(test)]
#[path = "comments_tests.rs"]
mod tests;
