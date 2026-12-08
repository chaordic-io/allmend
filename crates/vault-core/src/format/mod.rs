// SPDX-License-Identifier: AGPL-3.0-or-later
//! The lossless markdown layer: blocks with source spans, task lines and tokens, span edits.
//!
//! This is the only markdown parser and writer in the product (E12). [`ParsedNote::parse`]
//! reads a note into its elements, each with its byte [`Span`] in the original text; nothing is
//! re-serialised. Every write is a list of [`Edit`]s applied to the original text with
//! [`apply_edits`], so bytes outside the edits never change (R-3.1.25). Block structure comes
//! from pulldown-cmark's offset iterator; task lines, tokens, wiki links and tags are parsed by
//! hand (docs/decisions/2026-11-25-lossless-markdown-parsing-with-pulldown-cmark-offsets-and-a-.md).
//! The binding rules are `docs/SPEC.md` R-3.1.4 to R-3.1.26 and R-3.1.31.

mod comments;
mod context;
mod describe;
mod edit;
mod frontmatter;
pub(crate) mod inline;
mod line_endings;
mod lines;
mod outcome;
pub mod procedure;
mod prose;
mod stats_block;
mod table_edit;
mod task_line;
pub mod template;
#[cfg(test)]
pub(crate) mod test_notes;
pub(crate) use describe::{indent_width, leading};
pub(crate) use frontmatter::reads_back_plain;
pub(crate) use task_line::{token_starts_if_escaped, token_value_end};

pub use comments::{
    COMMENTS_MARKER, Comment, CommentError, CommentList, CommentListKind, LOG_MARKER,
    comment_stamp, comment_text, is_comment_stamp,
};
pub use context::{
    CONTEXT_MARKER, ContextError, ContextItem, ContextList, context_entries_with, context_entry,
    context_text, entry_link, link_key,
};
pub(crate) use edit::line_edits;
pub use edit::{Edit, EditError, FindReplaceError, apply_edits, find_replace_edits};
pub use frontmatter::yaml_scalar;
pub use line_endings::{dominant_ending, keep_line_endings, with_ending};
pub use lines::Line;
pub use outcome::{OUTCOME_MARKER, Outcome, OutcomeError};
pub use stats_block::{
    StatsBlock, StatsBlockError, StatsBlockErrorCode, StatsBlockKind, StatsSpec,
};
pub use table_edit::{MAX_TABLE_SIZE, TableCell, TableEdit, TableOp, edit_table, new_table};
pub use task_line::{
    TaskLine, add_token_in_line, is_valid_key, parse_task_line, remove_token_in_line,
    remove_token_value_in_line, render_task_line, set_status_in_line, set_token_in_line,
    token_value_writable,
};

use pulldown_cmark::{CodeBlockKind, Event, LinkType, Options, Parser, Tag as MdTag, TagEnd};
use serde::{Deserialize, Serialize};

use crate::model::{
    DescriptionLine, Frontmatter, Link, LinkKind, LinkSyntax, Location, Note, Span, TagOccurrence,
    Task, TaskStatus,
};
use crate::paths::VaultPath;
use lines::Lines;

/// Why a write helper could not produce an edit.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FormatError {
    /// The line is not a task line (R-3.1.11).
    #[error("not a task line: `{0}`")]
    NotATask(String),
    /// The token or frontmatter key cannot be written.
    #[error("`{0}` is not a valid key")]
    InvalidKey(String),
    /// The token value cannot be written (unbalanced parentheses, a line break, a backtick or
    /// `]]`).
    #[error("`{0}` cannot be written as a token value")]
    InvalidValue(String),
    /// The edited line would read back differently from what was asked for.
    #[error("the edited line would not read back as intended: `{0}`")]
    Unrepresentable(String),
    /// The note's frontmatter is not valid YAML, so it is not edited.
    #[error("the frontmatter cannot be edited because it is invalid: {0}")]
    InvalidFrontmatter(String),
    /// There is no task with this index in the note.
    #[error("the note has no task {0}")]
    NoSuchTask(usize),
    /// The edits could not be applied.
    #[error(transparent)]
    Edit(#[from] EditError),
    /// A table op names no table, or a row or column it cannot take (R-3.1.69): the field and
    /// why.
    #[error("invalid table op: {0}")]
    InvalidTable(String),
}

/// A heading (ATX `#` or setext).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Heading {
    /// 1 to 6.
    pub level: u8,
    /// The heading's text, inline markup removed, trimmed.
    pub text: String,
    /// 1-based first line.
    pub line: u32,
    /// From the start of its first line to the end of its last line, terminator included.
    pub span: Span,
    /// The marker (R-3.1.58): the run of `#` of an ATX heading, or the `=` / `-` underline
    /// of a setext heading.
    pub marker_span: Span,
}

/// A fenced or indented code block (R-3.1.8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CodeBlock {
    /// Fenced (```` ``` ```` or `~~~`) rather than indented.
    pub fenced: bool,
    /// The info string of a fenced block (`query`, `rust`), if not empty.
    pub info: Option<String>,
    /// 1-based first line.
    pub line: u32,
    /// 1-based last line.
    pub last_line: u32,
    /// The whole block, line-aligned, last terminator included.
    pub span: Span,
    /// The code inside the block, from its first line to its last.
    pub content_span: Span,
    /// The code itself, as the markdown parser reads it: without the indentation, `>` markers or list
    /// indentation that the block's lines carry after the first (R-3.6.53), and with its line
    /// breaks as `\n`. For a top-level fenced block with `\n` line breaks it is the text of
    /// `content_span`.
    pub code: String,
    /// The fence runs (```` ``` ```` or `~~~`, R-3.1.58): the opening one, then the closing
    /// one if the block is closed. Empty for an indented block (and left out of the JSON).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fence_spans: Vec<Span>,
}

/// A fenced code block whose info string starts with `query` (R-3.1.9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QueryBlock {
    /// The query text inside the fences.
    pub query: String,
    /// 1-based first line (the opening fence).
    pub line: u32,
    /// The whole block, line-aligned, last terminator included.
    pub span: Span,
    /// The query text's bytes.
    pub content_span: Span,
}

/// What a [`Block`] is (R-3.1.64).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockKind {
    /// A block quote (`>`), lazy continuation lines included; a quote inside one is its own.
    Quote,
    /// A thematic break (`---`, `***`, `___`).
    Rule,
    /// A GitHub Flavored Markdown pipe table (R-3.1.69).
    Table,
}

/// A block quote, a thematic break or a table, for editors (R-3.1.64).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Block {
    /// What the block is.
    pub kind: BlockKind,
    /// 1-based first line.
    pub line: u32,
    /// 1-based last line.
    pub last_line: u32,
    /// The whole block, line-aligned, last terminator included.
    pub span: Span,
    /// A table's rows and columns (R-3.1.69); left out of the JSON for other blocks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table: Option<Table>,
}

/// How a table's column is aligned, as its delimiter row says (`:--`, `--:`, `:-:`, R-3.1.69).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Alignment {
    /// `---`: no alignment given.
    None,
    /// `:---`.
    Left,
    /// `:---:`.
    Center,
    /// `---:`.
    Right,
}

/// A pipe table's columns and rows as GitHub Flavored Markdown reads them (R-3.1.69).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Table {
    /// One per column, from the delimiter row.
    pub alignments: Vec<Alignment>,
    /// The header row first, then the body rows; the delimiter row is not one.
    pub rows: Vec<TableRow>,
    /// The backslashes a cell's `\|` (or `\\|`) drops, its pipe being text, not a cell's edge, in
    /// order; left out of the JSON when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub escapes: Vec<Span>,
}

/// A table row (R-3.1.69).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TableRow {
    /// 1-based line.
    pub line: u32,
    /// The row's line, without its terminator.
    pub span: Span,
    /// One per column: each cell's text, white space at both ends left out (a blank cell's empty
    /// text one space in). A cell the row lacks is empty, at the end of the row's line; cells
    /// past the last column are not read.
    pub cells: Vec<Span>,
}

/// A list item, task or not (R-3.1.19).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ListItem {
    /// 1-based line of the item's marker.
    pub line: u32,
    /// 1-based last line of the item, trailing blank lines excluded.
    pub last_line: u32,
    /// The marker line's bytes, without terminator.
    pub line_span: Span,
    /// The whole item, line-aligned, last terminator included.
    pub span: Span,
    /// The enclosing list item, as an index into [`ParsedNote::list_items`].
    pub parent: Option<usize>,
    /// The task this item is, as an index into [`ParsedNote::tasks`].
    pub task: Option<usize>,
    /// The list marker (R-3.1.58): `-`, `*`, `+`, or the digits with `.` or `)`.
    pub marker_span: Span,
    /// For a task, its checkbox with the brackets (`[ ]`, `[x]`, R-3.1.58); left out of the
    /// JSON otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checkbox_span: Option<Span>,
}

/// What an inline style is (R-3.1.63).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InlineKind {
    /// `**strong**` or `__strong__`.
    Strong,
    /// `*emphasis*` or `_emphasis_`.
    Emphasis,
    /// `~~strikethrough~~` (two tildes; a single `~` is not one, as in Obsidian).
    Strikethrough,
    /// `` `code` `` (any run of backticks).
    Code,
}

/// An inline style in the body (R-3.1.63): strong, emphasis, strikethrough or a code span.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InlineStyle {
    /// What it is.
    pub kind: InlineKind,
    /// The whole style, its delimiters included.
    pub span: Span,
    /// The opening delimiter run (`**`, `_`, `~~`, `` ` ``).
    pub open_span: Span,
    /// The closing delimiter run.
    pub close_span: Span,
}

/// A formula (R-3.1.73): `$…$` inline or `$$…$$` display math, as pulldown-cmark reads it, with
/// the currency guard: inline math whose closing `$` is followed by a digit is text (`$20–$30`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MathSpan {
    /// `$$…$$` rather than `$…$`.
    pub display: bool,
    /// The whole formula, its dollars included.
    pub span: Span,
    /// The source between the dollars. In a block quote or list its lines keep their container
    /// markers and indentation (`> `), so it is the TeX only outside containers; see `tex`.
    pub content_span: Span,
    /// The TeX, as pulldown-cmark reads it: the text between the dollars without the container
    /// markers of its lines (R-3.1.73).
    pub tex: String,
}

/// A note's text taken apart, losslessly: every element has its span in [`Self::source`].
///
/// The JSON shape is the struct's public fields (the source text and line table are not
/// serialised; the caller already has the text).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ParsedNote {
    /// The note's path.
    pub path: VaultPath,
    /// The note's title (R-3.1.7).
    pub title: String,
    /// The frontmatter, if there is one.
    pub frontmatter: Option<Frontmatter>,
    /// Headings in order.
    pub headings: Vec<Heading>,
    /// Code blocks in order, query blocks included.
    pub code_blocks: Vec<CodeBlock>,
    /// `query` blocks in order.
    pub query_blocks: Vec<QueryBlock>,
    /// `stats` blocks in order (R-3.1.85).
    pub stats_blocks: Vec<StatsBlock>,
    /// List items in order, tasks included.
    pub list_items: Vec<ListItem>,
    /// Tasks in order.
    pub tasks: Vec<Task>,
    /// Every link in the body, in order (links inside token values excluded).
    pub links: Vec<Link>,
    /// Every `#tag` in the body, in order (tags inside token values excluded).
    pub tags: Vec<TagOccurrence>,
    /// Every blockquote `>` marker, in order (R-3.1.58); left out of the JSON when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub quote_markers: Vec<Span>,
    /// Every block quote and thematic break, in order of their start (R-3.1.64); left out of
    /// the JSON when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<Block>,
    /// Every inline style in the body, in order of their start (R-3.1.63); left out of the
    /// JSON when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub inline_styles: Vec<InlineStyle>,
    /// Every formula in the body, in order (R-3.1.73); left out of the JSON when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub math: Vec<MathSpan>,
    #[serde(skip)]
    source: String,
    #[serde(skip)]
    lines: Lines,
}

/// A list item while walking, before tasks are built.
struct RawItem {
    range: Span,
    first: usize,
    last: usize,
    parent: Option<usize>,
    heading_path: Vec<String>,
    task_line: Option<TaskLine>,
    marker: Span,
    checkbox: Option<Span>,
}

/// A markdown link or image while its text is collected.
struct OpenLink {
    image: bool,
    email: bool,
    dest: String,
    text: String,
    range: Span,
}

#[derive(Default)]
struct Walk {
    headings: Vec<Heading>,
    code_blocks: Vec<CodeBlock>,
    items: Vec<RawItem>,
    links: Vec<Link>,
    regions: Vec<Span>,
    quote_markers: Vec<Span>,
    blocks: Vec<Block>,
    styles: Vec<InlineStyle>,
    math: Vec<MathSpan>,
    /// The opening dollars of formulas the currency guard turned down (R-3.1.73).
    rejected: Vec<usize>,
}

impl Walk {
    /// Records a block quote or thematic break over `r`, line-aligned.
    fn add_block(&mut self, lines: &Lines, kind: BlockKind, r: Span) {
        let (first, last, span) = line_aligned(lines, r);
        self.blocks.push(Block {
            kind,
            line: line_no(first),
            last_line: line_no(last),
            span,
            table: None,
        });
    }
}

/// A table while walking (R-3.1.69).
struct OpenTable {
    range: Span,
    alignments: Vec<Alignment>,
    rows: Vec<TableRow>,
    /// Whether the table starts on a list item's marker line (`- a | b`), so it is not reported.
    on_marker_line: bool,
}

impl OpenTable {
    fn new(
        source: &str,
        lines: &Lines,
        range: Span,
        alignments: &[pulldown_cmark::Alignment],
    ) -> Self {
        use pulldown_cmark::Alignment as A;
        let line_start = lines
            .get(lines.index_of(range.start))
            .map_or(range.start, |l| l.start);
        let on_marker_line = !source.as_bytes()[line_start..range.start]
            .iter()
            .all(|b| matches!(b, b' ' | b'\t' | b'>'));
        Self {
            range,
            alignments: alignments
                .iter()
                .map(|a| match a {
                    A::None => Alignment::None,
                    A::Left => Alignment::Left,
                    A::Center => Alignment::Center,
                    A::Right => Alignment::Right,
                })
                .collect(),
            rows: Vec::new(),
            on_marker_line,
        }
    }

    /// Starts a row (the header or a body row) at `r`.
    fn start_row(&mut self, lines: &Lines, r: Span) {
        let n = lines.index_of(r.start);
        let l = lines.get(n).unwrap_or(Line {
            start: r.start,
            content_end: r.start,
            end: r.start,
        });
        self.rows.push(TableRow {
            line: line_no(n),
            span: Span::new(l.start, l.content_end),
            cells: Vec::new(),
        });
    }

    /// Adds a cell over `r` to the current row: its text, trimmed, kept inside the row's line (a
    /// cell the row lacks starts after it).
    fn add_cell(&mut self, source: &str, r: Span) {
        let Some(row) = self.rows.last_mut() else {
            return;
        };
        let end = r.end.clamp(row.span.start, row.span.end);
        let start = r.start.clamp(row.span.start, end);
        let text = &source.as_bytes()[start..end];
        let lead = text
            .iter()
            .take_while(|b| matches!(b, b' ' | b'\t'))
            .count();
        let trail = text[lead..]
            .iter()
            .rev()
            .take_while(|b| matches!(b, b' ' | b'\t'))
            .count();
        // A blank cell's empty text is one space in, where typing reads as `| x |`.
        row.cells.push(if lead == text.len() {
            let at = start + lead.min(1);
            Span::new(at, at)
        } else {
            Span::new(start + lead, end - trail)
        });
    }

    /// The table as a block, or none for one on a list item's marker line.
    fn finish(self, source: &str, lines: &Lines) -> Option<Block> {
        if self.on_marker_line {
            return None;
        }
        let (first, last, span) = line_aligned(lines, self.range);
        let escapes = self
            .rows
            .iter()
            .flat_map(|row| row.cells.iter())
            .flat_map(|cell| pipe_escapes(source, *cell))
            .collect();
        Some(Block {
            kind: BlockKind::Table,
            line: line_no(first),
            last_line: line_no(last),
            span,
            table: Some(Table {
                alignments: self.alignments,
                rows: self.rows,
                escapes,
            }),
        })
    }
}

/// The backslashes a table cell drops (R-3.1.69): the one in `\|` and both in `\\|`, which make
/// the pipe text, as pulldown-cmark's first pass does it (also inside a code span). Other
/// escapes stay as typed.
fn pipe_escapes(source: &str, cell: Span) -> Vec<Span> {
    let b = &source.as_bytes()[cell.range()];
    let at = |i: usize| b.get(i).copied();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match (b[i], at(i + 1), at(i + 2)) {
            (b'\\', Some(b'|'), _) => {
                out.push(Span::new(cell.start + i, cell.start + i + 1));
                i += 2;
            }
            (b'\\', Some(b'\\'), Some(b'|')) => {
                out.push(Span::new(cell.start + i, cell.start + i + 2));
                i += 3;
            }
            // Any other escaped character is skipped, its backslash kept.
            (b'\\', Some(c), _) if c.is_ascii_punctuation() => i += 2,
            _ => i += 1,
        }
    }
    out
}

impl Walk {
    /// Adds text the inline scanner reads (wiki links, tags), joined to the previous region
    /// when it continues it.
    fn add_region(&mut self, r: Span) {
        match self.regions.last_mut() {
            Some(last) if last.end == r.start => last.end = r.end,
            _ => self.regions.push(r),
        }
    }
}

/// A style's delimiter runs: `n` bytes at each end of `r`.
fn delimited(kind: InlineKind, r: Span, n: usize) -> InlineStyle {
    let n = n.min(r.len() / 2);
    InlineStyle {
        kind,
        span: r,
        open_span: Span::new(r.start, r.start + n),
        close_span: Span::new(r.end - n, r.end),
    }
}

fn line_no(n: usize) -> u32 {
    n.checked_add(1)
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(u32::MAX)
}

fn heading_level(level: pulldown_cmark::HeadingLevel) -> u8 {
    use pulldown_cmark::HeadingLevel as H;
    match level {
        H::H1 => 1,
        H::H2 => 2,
        H::H3 => 3,
        H::H4 => 4,
        H::H5 => 5,
        H::H6 => 6,
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| char::from(c).to_digit(16);
        if b[i] == b'%'
            && let (Some(h), Some(l)) = (
                b.get(i + 1).and_then(|&c| hex(c)),
                b.get(i + 2).and_then(|&c| hex(c)),
            )
        {
            out.push(u8::try_from(h * 16 + l).unwrap_or(b'%'));
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_owned())
}

fn has_scheme(dest: &str) -> bool {
    if dest.starts_with("//") {
        return true;
    }
    let Some((scheme, _)) = dest.split_once(':') else {
        return false;
    };
    let mut chars = scheme.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// Classifies a markdown link destination (R-3.1.24).
fn markdown_link(open: OpenLink) -> Link {
    let image = open.image;
    let text = Some(open.text.trim().to_owned()).filter(|t| !t.is_empty());
    let (kind, target, heading) = if open.email || has_scheme(&open.dest) {
        (LinkKind::External, open.dest, None)
    } else {
        let (path, heading) = match open.dest.split_once('#') {
            Some((p, h)) => (p, Some(percent_decode(h))),
            None => (open.dest.as_str(), None),
        };
        let kind = match (open.image, &heading) {
            (true, _) => LinkKind::Embed,
            (false, Some(_)) => LinkKind::Heading,
            (false, None) => LinkKind::Note,
        };
        (kind, percent_decode(path), heading)
    };
    Link {
        kind,
        syntax: LinkSyntax::Markdown,
        target,
        heading,
        text,
        text_span: None,
        span: open.range,
        image: image && kind == LinkKind::External,
    }
}

/// Line-aligned span from the line of `r.start` to the line of `r.end - 1`.
fn line_aligned(lines: &Lines, r: Span) -> (usize, usize, Span) {
    let first = lines.index_of(r.start);
    let last = lines.index_of(r.end.saturating_sub(1).max(r.start));
    let start = lines.get(first).map_or(r.start, |l| l.start);
    let end = lines.get(last).map_or(r.end, |l| l.end);
    (first, last, Span::new(start, end))
}

fn is_blank_line(source: &str, l: Line) -> bool {
    source[l.start..l.content_end].trim().is_empty()
}

/// The length of the run of `c` at the start of `s`.
fn run_of(s: &[u8], c: u8) -> usize {
    s.iter().take_while(|&&b| b == c).count()
}

/// The first byte at or after `from`, within the line ending at `end`, that is not a space or
/// tab (or, with `quotes`, a blockquote `>`).
fn skip_prefix(source: &str, from: usize, end: usize, quotes: bool) -> usize {
    from + source.as_bytes()[from..end]
        .iter()
        .take_while(|&&b| b == b' ' || b == b'\t' || (quotes && b == b'>'))
        .count()
}

/// A heading's marker (R-3.1.58): the `#` run of an ATX heading, else the underline run of the
/// last line of a setext heading.
fn heading_marker(source: &str, lines: &Lines, hr: Span) -> Span {
    let first = lines.get(lines.index_of(hr.start));
    let first_end = first.map_or(hr.end, |l| l.content_end);
    let at = skip_prefix(source, hr.start.min(first_end), first_end, false);
    let hashes = run_of(&source.as_bytes()[at..first_end], b'#');
    let after = source.as_bytes().get(at + hashes).copied();
    if (1..=6).contains(&hashes) && matches!(after, None | Some(b' ' | b'\t' | b'\r' | b'\n')) {
        return Span::new(at, at + hashes);
    }
    let last = lines.get(lines.index_of(hr.end.saturating_sub(1).max(hr.start)));
    let Some(last) = last else {
        return Span::new(at, at);
    };
    let at = skip_prefix(source, last.start, last.content_end, true);
    let c = source.as_bytes().get(at).copied().unwrap_or(b'=');
    let n = if c == b'=' || c == b'-' {
        run_of(&source.as_bytes()[at..last.content_end], c)
    } else {
        0
    };
    Span::new(at, at + n)
}

/// A fenced code block's fence runs (R-3.1.58): the opening one, and the closing one if the
/// last line is a closing fence.
fn fence_spans(source: &str, lines: &Lines, cr: Span, first: usize, last: usize) -> Vec<Span> {
    let Some(open_line) = lines.get(first) else {
        return Vec::new();
    };
    let at = skip_prefix(
        source,
        cr.start.max(open_line.start),
        open_line.content_end,
        false,
    );
    let fence = source.as_bytes().get(at).copied().unwrap_or(b'`');
    let n = run_of(&source.as_bytes()[at..open_line.content_end], fence);
    let mut spans = vec![Span::new(at, at + n)];
    if last > first
        && let Some(l) = lines.get(last)
    {
        let at = skip_prefix(source, l.start, l.content_end, true);
        let m = run_of(&source.as_bytes()[at..l.content_end], fence);
        if m >= n
            && n > 0
            && source.as_bytes()[at + m..l.content_end]
                .iter()
                .all(u8::is_ascii_whitespace)
        {
            spans.push(Span::new(at, at + m));
        }
    }
    spans
}

/// The `>` markers of a blockquote starting at `qr.start` (R-3.1.58): on each of its lines, the
/// first `>` at the quote's column after at most three spaces. Lazy continuation lines have
/// none.
fn quote_markers(source: &str, lines: &Lines, qr: Span, out: &mut Vec<Span>) {
    let first = lines.index_of(qr.start);
    let last = lines.index_of(qr.end.saturating_sub(1).max(qr.start));
    let Some(first_line) = lines.get(first) else {
        return;
    };
    let column = qr.start - first_line.start;
    for n in first..=last {
        let Some(l) = lines.get(n) else { break };
        let mut at = if n == first {
            qr.start
        } else if l.start + column <= l.content_end
            && source.as_bytes()[l.start..l.start + column]
                .iter()
                .all(|&b| b == b' ' || b == b'\t' || b == b'>')
        {
            l.start + column
        } else {
            l.start
        };
        let spaces = run_of(&source.as_bytes()[at..l.content_end], b' ');
        if spaces <= 3 {
            at += spaces;
            if source.as_bytes().get(at) == Some(&b'>') && at < l.content_end {
                out.push(Span::new(at, at + 1));
            }
        }
    }
}

/// The list marker at `at` (R-3.1.58): one of `-*+`, or digits and `.` or `)`.
fn list_marker(source: &str, at: usize, end: usize) -> Span {
    let b = &source.as_bytes()[at..end];
    let n = match b.first() {
        Some(b'-' | b'*' | b'+') => 1,
        Some(c) if c.is_ascii_digit() => {
            let digits = b.iter().take_while(|c| c.is_ascii_digit()).count();
            if matches!(b.get(digits), Some(b'.' | b')')) {
                digits + 1
            } else {
                0
            }
        }
        _ => 0,
    };
    Span::new(at, at + n)
}

/// The length of a leading UTF-8 byte order mark: 3, or 0 without one (R-3.1.4).
pub(crate) fn bom_len(source: &str) -> usize {
    if source.starts_with(lines::BOM) {
        lines::BOM.len()
    } else {
        0
    }
}

/// A code block being walked: what its start said, and its code so far.
struct OpenCode {
    fenced: bool,
    info: Option<String>,
    range: Span,
    /// From the first code text's start to the last one's end.
    content: Option<Span>,
    /// The code text, as the parser emits it.
    text: String,
}

/// Whether the formula over `r` (its dollars included) is math, and if so the span (R-3.1.73):
/// inline math whose closing `$` is followed by an ASCII digit is currency text, as pandoc's
/// `tex_math_dollars` reads it (`$20–$30`, `US$5 and US$10`).
fn math_span(source: &str, r: Span, display: bool, tex: &str) -> Option<MathSpan> {
    let n = if display { 2 } else { 1 };
    if r.len() < 2 * n || (!display && source.as_bytes().get(r.end).is_some_and(u8::is_ascii_digit))
    {
        return None;
    }
    Some(MathSpan {
        display,
        span: r,
        content_span: Span::new(r.start + n, r.end - n),
        tex: tex.to_owned(),
    })
}

/// Inert ASCII punctuation a turned-down formula's opening `$` is swapped for while
/// pulldown-cmark reads the text again (R-3.1.73): punctuation as `$` is, so emphasis flanking
/// reads the same, and special to none of `CommonMark`, strikethrough or tables at the place of a
/// `$` that can open a formula (one followed by a non-space).
const GUARD_MARKERS: &[u8] = b"%;,?/:\"'@^+";

/// The opening dollars of turned-down formulas, swapped for `marker` in the text pulldown-cmark
/// reads, so their spans parse as text does without math: links, code spans and styles in them
/// count (R-3.1.73), as `$` is text without math. The dollars are put back by position, not by
/// character, so the marker may be one the note holds too: a marker the note holds stays.
struct Guard {
    marker: u8,
    /// The guarded byte offsets in the source, sorted.
    at: Vec<usize>,
}

impl Guard {
    /// A guard for `source`, with the marker the note holds least (none, mostly), so a text
    /// put back by position rarely has another marker to tell apart.
    fn new(source: &str) -> Self {
        let count = |m: &u8| source.bytes().filter(|b| b == m).count();
        let marker = GUARD_MARKERS
            .iter()
            .copied()
            .min_by_key(count)
            .unwrap_or(b'%');
        Self {
            marker,
            at: Vec::new(),
        }
    }

    /// Adds turned-down formulas' opening dollars.
    fn add(&mut self, at: &mut Vec<usize>) {
        self.at.append(at);
        self.at.sort_unstable();
        self.at.dedup();
    }

    /// Whether `i` holds a guarded dollar.
    fn guards(&self, i: usize) -> bool {
        self.at.binary_search(&i).is_ok()
    }

    /// `source` with the guarded dollars swapped for the marker (the same length, so offsets
    /// stay the same).
    fn apply<'s>(&self, source: &'s str) -> std::borrow::Cow<'s, str> {
        if self.at.is_empty() {
            return std::borrow::Cow::Borrowed(source);
        }
        let mut bytes = source.as_bytes().to_vec();
        for &i in &self.at {
            if bytes.get(i) == Some(&b'$') {
                bytes[i] = self.marker;
            }
        }
        // Only ASCII `$` became ASCII, so the bytes are still UTF-8.
        std::borrow::Cow::Owned(String::from_utf8(bytes).unwrap_or_else(|_| source.to_owned()))
    }

    /// `text`, read by pulldown-cmark from `parsed` within `r`, with the markers that stand for
    /// guarded dollars read back as `$`, and every other marker kept. The text is found in its
    /// range as written (the last match for a link's destination, which follows its text);
    /// when escapes or entities make it differ, its markers pair in order with those of the
    /// range (after the `](` for a destination).
    fn restore<'a>(
        &self,
        parsed: &str,
        r: Span,
        text: pulldown_cmark::CowStr<'a>,
        dest: bool,
    ) -> pulldown_cmark::CowStr<'a> {
        let marker = char::from(self.marker);
        let Some(s) = parsed.get(r.range()) else {
            return text;
        };
        if !text.contains(marker) || !(r.start..r.end).any(|i| self.guards(i)) {
            return text;
        }
        let mut out = text.as_bytes().to_vec();
        let found = if dest {
            s.rfind(&*text)
        } else {
            s.find(&*text)
        };
        if let Some(o) = found {
            for (k, b) in out.iter_mut().enumerate() {
                if *b == self.marker && self.guards(r.start + o + k) {
                    *b = b'$';
                }
            }
        } else {
            let from = if dest {
                s.rfind("](").map_or(0, |p| p + 2)
            } else {
                0
            };
            let sources = s
                .bytes()
                .enumerate()
                .skip(from)
                .filter(|&(_, b)| b == self.marker);
            let targets: Vec<usize> = (0..out.len()).filter(|&k| out[k] == self.marker).collect();
            for ((i, _), k) in sources.zip(targets) {
                if self.guards(r.start + i) {
                    out[k] = b'$';
                }
            }
        }
        // Only ASCII markers became ASCII `$`, so the bytes are still UTF-8.
        String::from_utf8(out).map_or(text, Into::into)
    }

    /// `event`, read from `parsed` within `r`, with every text it carries restored.
    fn restore_event<'a>(&self, parsed: &str, r: Span, event: Event<'a>) -> Event<'a> {
        let restore = |t, dest| self.restore(parsed, r, t, dest);
        match event {
            Event::Text(t) => Event::Text(restore(t, false)),
            Event::Code(t) => Event::Code(restore(t, false)),
            Event::Start(MdTag::CodeBlock(CodeBlockKind::Fenced(info))) => Event::Start(
                MdTag::CodeBlock(CodeBlockKind::Fenced(restore(info, false))),
            ),
            Event::Start(MdTag::Link {
                link_type,
                dest_url,
                title,
                id,
            }) => Event::Start(MdTag::Link {
                link_type,
                dest_url: restore(dest_url, true),
                title,
                id,
            }),
            Event::Start(MdTag::Image {
                link_type,
                dest_url,
                title,
                id,
            }) => Event::Start(MdTag::Image {
                link_type,
                dest_url: restore(dest_url, true),
                title,
                id,
            }),
            other => other,
        }
    }
}

/// `raw`, inline markdown read without math, as heading and link text hold it: its text and code
/// spans, markup left out, line breaks as spaces (R-3.1.73's currency text).
fn plain_text(raw: &str) -> String {
    let mut out = String::new();
    // No strikethrough: its tildes stay in heading and link text, as `walk` keeps them.
    for event in Parser::new_ext(raw, Options::empty()) {
        match event {
            Event::Text(t) | Event::Code(t) => out.push_str(&t),
            Event::SoftBreak | Event::HardBreak => out.push(' '),
            _ => {}
        }
    }
    out
}

/// [`walk`], with formulas the currency guard turned down (R-3.1.73) read again: they swallowed
/// links and code spans pulldown-cmark had not formed yet, so the text is read again with their
/// opening dollars neutralised ([`Guard`]), and parses as it does without math.
fn walk_guarded(source: &str, body_start: usize, lines: &Lines, math: bool) -> Walk {
    let mut w = walk(source, body_start, lines, math, None);
    if !w.rejected.is_empty() {
        let mut guard = Guard::new(source);
        // Each pass neutralises at least one more dollar, so this ends; a paragraph's prices
        // take a pass per turned-down pair, other paragraphs read alongside.
        while !w.rejected.is_empty() {
            guard.add(&mut w.rejected);
            w = walk(source, body_start, lines, math, Some(&guard));
        }
    }
    w
}

#[allow(clippy::too_many_lines)] // One match over every event kind reads best in one place.
fn walk(source: &str, body_start: usize, lines: &Lines, math: bool, guard: Option<&Guard>) -> Walk {
    let mut w = Walk::default();
    let mut item_stack: Vec<usize> = Vec::new();
    let mut heading_stack: Vec<(u8, String)> = Vec::new();
    let mut heading: Option<(u8, Span, String)> = None;
    let mut code: Option<OpenCode> = None;
    let mut table: Option<OpenTable> = None;
    let mut open_links: Vec<OpenLink> = Vec::new();
    // Open strikethroughs: their range and tilde count.
    let mut strikes: Vec<(Span, usize)> = Vec::new();
    // A strikethrough's tildes stay in heading and link text and in the scanned text, as they
    // were before strikethrough was parsed (R-3.1.63): only the style is new.
    let keep_text = |w: &mut Walk,
                     heading: &mut Option<(u8, Span, String)>,
                     open_links: &mut Vec<OpenLink>,
                     d: Span| {
        let text = &source[d.range()];
        if let Some((_, _, h)) = heading {
            h.push_str(text);
        }
        if let Some(l) = open_links.last_mut() {
            l.text.push_str(text);
        }
        w.add_region(d);
    };
    let parsed = guard.map_or(std::borrow::Cow::Borrowed(source), |g| g.apply(source));
    let body = &parsed[body_start..];
    let mut options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES;
    if math {
        options |= Options::ENABLE_MATH;
    }
    for (event, r) in Parser::new_ext(body, options).into_offset_iter() {
        let r = Span::new(r.start + body_start, r.end + body_start);
        let event = match guard {
            Some(g) => g.restore_event(&parsed, r, event),
            None => event,
        };
        match event {
            Event::Start(MdTag::Heading { level, .. }) => {
                heading = Some((heading_level(level), r, String::new()));
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some((level, hr, text)) = heading.take() {
                    let (first, _, span) = line_aligned(lines, hr);
                    let text = text.trim().to_owned();
                    while heading_stack.last().is_some_and(|(l, _)| *l >= level) {
                        heading_stack.pop();
                    }
                    heading_stack.push((level, text.clone()));
                    w.headings.push(Heading {
                        level,
                        text,
                        line: line_no(first),
                        span,
                        marker_span: heading_marker(source, lines, hr),
                    });
                }
            }
            Event::Start(MdTag::CodeBlock(kind)) => {
                let (fenced, info) = match kind {
                    CodeBlockKind::Fenced(info) => {
                        (true, Some(info.trim().to_owned()).filter(|i| !i.is_empty()))
                    }
                    CodeBlockKind::Indented => (false, None),
                };
                code = Some(OpenCode {
                    fenced,
                    info,
                    range: r,
                    content: None,
                    text: String::new(),
                });
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some(OpenCode {
                    fenced,
                    info,
                    range: cr,
                    content,
                    text,
                }) = code.take()
                {
                    let (first, last, span) = line_aligned(lines, cr);
                    let content_span = content.unwrap_or_else(|| {
                        let after_fence = if fenced {
                            lines.get(first).map_or(cr.start, |l| l.end)
                        } else {
                            cr.start
                        };
                        Span::new(after_fence.min(span.end), after_fence.min(span.end))
                    });
                    let fence_spans = if fenced {
                        fence_spans(source, lines, cr, first, last)
                    } else {
                        Vec::new()
                    };
                    w.code_blocks.push(CodeBlock {
                        fenced,
                        info,
                        line: line_no(first),
                        last_line: line_no(last),
                        span,
                        content_span,
                        code: text,
                        fence_spans,
                    });
                }
            }
            Event::Start(MdTag::Item) => {
                // pulldown-cmark may start an item's range before its marker: at the previous
                // line's terminator when a tab is partly consumed as indentation, or inside the
                // indentation. The marker is the first non-blank byte from there.
                let marker = r.start
                    + source[r.start..r.end]
                        .bytes()
                        .take_while(|c| matches!(c, b' ' | b'\t' | b'\r' | b'\n'))
                        .count();
                let r = Span::new(marker.min(r.end), r.end);
                let (first, last_raw, _) = line_aligned(lines, r);
                let mut last = last_raw;
                while last > first && lines.get(last).is_some_and(|l| is_blank_line(source, l)) {
                    last -= 1;
                }
                let task_line = lines.get(first).and_then(|l| {
                    let prefix = &source[l.start..r.start];
                    if prefix.bytes().all(|c| c == b' ' || c == b'\t') {
                        parse_task_line(&source[l.start..l.content_end])
                    } else {
                        None
                    }
                });
                let line_end = lines.get(first).map_or(r.end, |l| l.content_end);
                let marker = list_marker(source, r.start, line_end.max(r.start));
                let checkbox = task_line.as_ref().and_then(|t| {
                    let start = lines.get(first)?.start + t.checkbox - 1;
                    Some(Span::new(start, start + 3))
                });
                w.items.push(RawItem {
                    range: r,
                    first,
                    last,
                    parent: item_stack.last().copied(),
                    heading_path: heading_stack.iter().map(|(_, t)| t.clone()).collect(),
                    task_line,
                    marker,
                    checkbox,
                });
                item_stack.push(w.items.len() - 1);
            }
            Event::End(TagEnd::Item) => {
                item_stack.pop();
            }
            Event::Start(MdTag::Emphasis) => {
                w.styles.push(delimited(InlineKind::Emphasis, r, 1));
            }
            Event::Start(MdTag::Strong) => {
                w.styles.push(delimited(InlineKind::Strong, r, 2));
            }
            Event::Start(MdTag::Strikethrough) => {
                let n = run_of(&source.as_bytes()[r.range()], b'~').min(r.len() / 2);
                keep_text(
                    &mut w,
                    &mut heading,
                    &mut open_links,
                    Span::new(r.start, r.start + n),
                );
                if n == 2 {
                    w.styles.push(delimited(InlineKind::Strikethrough, r, 2));
                }
                strikes.push((r, n));
            }
            Event::End(TagEnd::Strikethrough) => {
                if let Some((sr, n)) = strikes.pop() {
                    keep_text(
                        &mut w,
                        &mut heading,
                        &mut open_links,
                        Span::new(sr.end - n, sr.end),
                    );
                }
            }
            Event::Start(MdTag::BlockQuote(_)) => {
                quote_markers(source, lines, r, &mut w.quote_markers);
                w.add_block(lines, BlockKind::Quote, r);
            }
            Event::Rule => w.add_block(lines, BlockKind::Rule, r),
            Event::Start(MdTag::Table(alignments)) => {
                table = Some(OpenTable::new(source, lines, r, &alignments));
            }
            Event::Start(MdTag::TableHead | MdTag::TableRow) => {
                if let Some(t) = &mut table {
                    t.start_row(lines, r);
                }
            }
            Event::Start(MdTag::TableCell) => {
                if let Some(t) = &mut table {
                    t.add_cell(source, r);
                }
            }
            Event::End(TagEnd::Table) => {
                if let Some(block) = table.take().and_then(|t| t.finish(source, lines)) {
                    w.blocks.push(block);
                }
            }
            Event::Start(MdTag::Link {
                link_type,
                dest_url,
                ..
            }) => open_links.push(OpenLink {
                image: false,
                email: link_type == LinkType::Email,
                dest: dest_url.into_string(),
                text: String::new(),
                range: r,
            }),
            Event::Start(MdTag::Image {
                link_type,
                dest_url,
                ..
            }) => open_links.push(OpenLink {
                image: true,
                email: link_type == LinkType::Email,
                dest: dest_url.into_string(),
                text: String::new(),
                range: r,
            }),
            Event::End(TagEnd::Link | TagEnd::Image) => {
                if let Some(open) = open_links.pop() {
                    let text = open.text.clone();
                    w.links.push(markdown_link(open));
                    if let Some(outer) = open_links.last_mut() {
                        outer.text.push_str(&text);
                    }
                }
            }
            Event::Text(text) => {
                if let Some(open) = &mut code {
                    open.content = Some(match open.content {
                        Some(c) => Span::new(c.start, r.end),
                        None => r,
                    });
                    open.text.push_str(&text);
                    continue;
                }
                if let Some((_, _, h)) = &mut heading {
                    h.push_str(&text);
                }
                if let Some(l) = open_links.last_mut() {
                    l.text.push_str(&text);
                }
                w.add_region(r);
            }
            Event::Code(text) => {
                let n = run_of(&source.as_bytes()[r.range()], b'`');
                w.styles.push(delimited(InlineKind::Code, r, n));
                if let Some((_, _, h)) = &mut heading {
                    h.push_str(&text);
                }
                if let Some(l) = open_links.last_mut() {
                    l.text.push_str(&text);
                }
            }
            Event::InlineMath(ref tex) | Event::DisplayMath(ref tex) => {
                // Heading and link text keep the formula as written, as they did before math
                // was parsed (a title does not change, R-3.1.7); currency text reads as the
                // text it is, its markup left out as anywhere else (`$5 **bold** ($5)`).
                let display = matches!(event, Event::DisplayMath(_));
                let span = math_span(source, r, display, tex);
                let raw = &source[r.range()];
                let shown = if span.is_some() {
                    raw.to_owned()
                } else {
                    plain_text(raw)
                };
                if let Some((_, _, h)) = &mut heading {
                    h.push_str(&shown);
                }
                if let Some(l) = open_links.last_mut() {
                    l.text.push_str(&shown);
                }
                if let Some(m) = span {
                    // Nothing inside a formula is a link or tag (R-3.1.8): not scanned.
                    w.math.push(m);
                } else {
                    // Currency text is text: its links and tags count. The parse reads it again
                    // with its opening dollars neutralised (`Guard`); a span still turned down
                    // then is scanned as one text region.
                    w.rejected
                        .extend(r.start..r.start + if display { 2 } else { 1 });
                    w.add_region(r);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some((_, _, h)) = &mut heading {
                    h.push(' ');
                }
                if let Some(l) = open_links.last_mut() {
                    l.text.push(' ');
                }
            }
            _ => {}
        }
    }
    w
}

impl ParsedNote {
    /// Parses a note. Never fails and never panics: any text is a note (R-3.1.4 to R-3.1.24).
    #[must_use]
    pub fn parse(path: VaultPath, source: impl Into<String>) -> Self {
        Self::parse_with(path, source.into(), true)
    }

    /// The parse as it was before formulas were read (R-3.1.73): the oracle the math property
    /// tests compare with.
    #[cfg(test)]
    pub(crate) fn parse_without_math(path: VaultPath, source: impl Into<String>) -> Self {
        Self::parse_with(path, source.into(), false)
    }

    fn parse_with(path: VaultPath, source: String, math: bool) -> Self {
        let lines = Lines::new(&source);
        let frontmatter = frontmatter::parse(&source, &lines);
        // Without frontmatter the body starts after a byte order mark (R-3.1.4).
        let body_start = frontmatter
            .as_ref()
            .map_or_else(|| bom_len(&source), |f| f.span.end);
        let w = walk_guarded(&source, body_start, &lines, math);

        let mut body_links = w.links;
        let mut tags = Vec::new();
        for region in &w.regions {
            inline::scan(&source, *region, &mut body_links, &mut tags);
        }
        body_links.sort_by_key(|l| (l.span.start, l.span.end));

        let (tasks, item_task) = build_tasks(&source, &lines, &path, &w.items);
        // Tags and links written inside token values are part of the token, not the body.
        // Tokens never overlap; sorted by start, the one that could hold a span is the last
        // starting at or before it (a binary search keeps a long note linear, R-3.6.49).
        let mut token_spans: Vec<Span> = tasks
            .iter()
            .flat_map(|t| t.tokens.iter().map(|k| k.span))
            .collect();
        token_spans.sort_unstable_by_key(|t| t.start);
        let outside = |s: Span| {
            let at = token_spans.partition_point(|t| t.start <= s.start);
            !at.checked_sub(1)
                .is_some_and(|i| token_spans[i].contains(s))
        };
        body_links.retain(|l| outside(l.span));
        tags.retain(|t| outside(t.span));
        let mut inline_styles = w.styles;
        inline_styles.retain(|s| outside(s.span));
        inline_styles.sort_by_key(|s| (s.span.start, std::cmp::Reverse(s.span.end)));
        let mut math = w.math;
        math.retain(|m| outside(m.span));
        math.sort_by_key(|m| m.span.start);
        let tasks = attach_inline(tasks, &body_links, &tags);

        let list_items = w
            .items
            .iter()
            .enumerate()
            .map(|(i, it)| {
                let l = lines.get(it.first).unwrap_or(Line {
                    start: 0,
                    content_end: 0,
                    end: 0,
                });
                let end = lines.get(it.last).map_or(l.end, |e| e.end);
                ListItem {
                    line: line_no(it.first),
                    last_line: line_no(it.last),
                    line_span: Span::new(l.start, l.content_end),
                    span: Span::new(l.start, end),
                    parent: it.parent,
                    task: item_task[i],
                    marker_span: it.marker,
                    checkbox_span: item_task[i].and(it.checkbox),
                }
            })
            .collect();

        let mut quote_markers = w.quote_markers;
        quote_markers.sort_unstable();
        quote_markers.dedup();

        let query_blocks = w
            .code_blocks
            .iter()
            .filter(|c| {
                c.fenced
                    && c.info.as_deref().and_then(|i| i.split_whitespace().next()) == Some("query")
            })
            .map(|c| QueryBlock {
                query: c.code.clone(),
                line: c.line,
                span: c.span,
                content_span: c.content_span,
            })
            .collect();

        let stats_blocks = stats_block::stats_blocks(&w.code_blocks);

        let title = w
            .headings
            .iter()
            .find(|h| h.level == 1 && !h.text.is_empty())
            .map_or_else(|| path.file_stem().to_owned(), |h| h.text.clone());

        Self {
            path,
            title,
            frontmatter,
            headings: w.headings,
            code_blocks: w.code_blocks,
            query_blocks,
            stats_blocks,
            list_items,
            tasks,
            links: body_links,
            tags,
            quote_markers,
            blocks: w.blocks,
            inline_styles,
            math,
            source,
            lines,
        }
    }

    /// The text this was parsed from.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Every line, in order (R-3.1.4).
    #[must_use]
    pub fn lines(&self) -> &[Line] {
        self.lines.as_slice()
    }

    /// The line with 1-based number `n`.
    #[must_use]
    pub fn line(&self, n: u32) -> Option<Line> {
        let n = usize::try_from(n).ok()?.checked_sub(1)?;
        self.lines.get(n)
    }

    /// The note-level model: path, title and the reserved frontmatter fields.
    #[must_use]
    pub fn note(&self) -> Note {
        let fm = self.frontmatter.as_ref();
        let s = |f: fn(&Frontmatter) -> Option<&str>| fm.and_then(f).map(str::to_owned);
        Note {
            path: self.path.clone(),
            title: self.title.clone(),
            id: fm.and_then(Frontmatter::id),
            note_type: s(Frontmatter::note_type),
            key: s(Frontmatter::key),
            status: s(Frontmatter::status),
            tags: fm.map_or_else(Vec::new, Frontmatter::tags),
            tasks_heading: s(Frontmatter::tasks_heading),
            title_field: s(Frontmatter::title_field),
        }
    }

    /// Applies edits to this note's text (R-3.1.25).
    ///
    /// # Errors
    /// As [`apply_edits`].
    pub fn apply(&self, edits: &[Edit]) -> Result<String, EditError> {
        apply_edits(&self.source, edits)
    }

    fn task_line_edit(
        &self,
        task: usize,
        f: impl FnOnce(&str) -> Result<String, FormatError>,
    ) -> Result<Edit, FormatError> {
        let t = self.tasks.get(task).ok_or(FormatError::NoSuchTask(task))?;
        let span = t.location.line_span;
        Ok(Edit::replace(span, f(&self.source[span.range()])?))
    }

    /// An edit that sets a token on task `task`'s line only ([`set_token_in_line`]).
    ///
    /// # Errors
    /// [`FormatError::NoSuchTask`], or as [`set_token_in_line`].
    pub fn set_task_token(
        &self,
        task: usize,
        key: &str,
        value: Option<&str>,
    ) -> Result<Edit, FormatError> {
        self.task_line_edit(task, |l| set_token_in_line(l, key, value))
    }

    /// An edit that adds a token to task `task`'s line only ([`add_token_in_line`]).
    ///
    /// # Errors
    /// [`FormatError::NoSuchTask`], or as [`add_token_in_line`].
    pub fn add_task_token(
        &self,
        task: usize,
        key: &str,
        value: Option<&str>,
    ) -> Result<Edit, FormatError> {
        self.task_line_edit(task, |l| add_token_in_line(l, key, value))
    }

    /// An edit that removes every `key` token from task `task`'s line only
    /// ([`remove_token_in_line`]).
    ///
    /// # Errors
    /// [`FormatError::NoSuchTask`].
    pub fn remove_task_token(&self, task: usize, key: &str) -> Result<Edit, FormatError> {
        self.task_line_edit(task, |l| remove_token_in_line(l, key))
    }

    /// An edit that changes task `task`'s checkbox only ([`set_status_in_line`]).
    ///
    /// # Errors
    /// [`FormatError::NoSuchTask`].
    pub fn set_task_status(&self, task: usize, status: TaskStatus) -> Result<Edit, FormatError> {
        self.task_line_edit(task, |l| set_status_in_line(l, status))
    }

    /// An edit that sets a top-level frontmatter field to a string (R-3.1.31): it rewrites that
    /// key's lines, or adds a line before the closing fence, or adds a frontmatter block at the
    /// start of the note. New lines end in LF.
    ///
    /// # Errors
    /// [`FormatError::InvalidKey`] unless `key` is ASCII letters, digits, `_` and `-` starting
    /// with a letter; [`FormatError::InvalidFrontmatter`] if the YAML is invalid.
    pub fn set_frontmatter_field(&self, key: &str, value: &str) -> Result<Edit, FormatError> {
        if !is_valid_key(key) {
            return Err(FormatError::InvalidKey(key.to_owned()));
        }
        let line = format!("{key}: {}", yaml_scalar(value));
        let Some(fm) = &self.frontmatter else {
            let at = bom_len(&self.source);
            return Ok(Edit::insert(at, format!("---\n{line}\n---\n")));
        };
        if let Some(e) = &fm.error {
            return Err(FormatError::InvalidFrontmatter(e.clone()));
        }
        let edit = match fm.key_entry(key) {
            Some(entry) => {
                let last = self
                    .lines
                    .get(self.lines.index_of(entry.span.end.saturating_sub(1)));
                let term = last.map_or("\n", |l| &self.source[l.content_end..l.end]);
                let term = if term.is_empty() { "\n" } else { term };
                Edit::replace(entry.span, format!("{line}{term}"))
            }
            None => Edit::insert(fm.yaml_span.end, format!("{line}\n")),
        };
        self.verify_frontmatter_edit(fm, &edit, key, value)?;
        Ok(edit)
    }

    /// Re-reads the frontmatter after `edit` (R-3.1.31): it must still be valid, `key` must
    /// read back as `value` and every other top-level field must be unchanged. A layout the
    /// line-based edit cannot handle (a flow mapping, an odd block scalar) is refused rather
    /// than turned into invalid or different YAML.
    fn verify_frontmatter_edit(
        &self,
        before: &Frontmatter,
        edit: &Edit,
        key: &str,
        value: &str,
    ) -> Result<(), FormatError> {
        let mut text = String::with_capacity(self.source.len() + edit.replacement.len());
        text.push_str(&self.source[..edit.range.start]);
        text.push_str(&edit.replacement);
        text.push_str(&self.source[edit.range.end..]);
        let lines = Lines::new(&text);
        let after = frontmatter::parse(&text, &lines);
        let ok = after.as_ref().is_some_and(|a| {
            a.error.is_none()
                && a.fields.get(key).and_then(serde_json::Value::as_str) == Some(value)
                && a.fields.len()
                    == before.fields.len() + usize::from(!before.fields.contains_key(key))
                && before
                    .fields
                    .iter()
                    .all(|(k, v)| k == key || a.fields.get(k) == Some(v))
        });
        if ok {
            Ok(())
        } else {
            Err(FormatError::Unrepresentable(format!("{key}: {value}")))
        }
    }
}

/// Builds the tasks from the list items (R-3.1.11, R-3.1.19, R-3.1.20); returns them and, per
/// item, its task index.
fn build_tasks(
    source: &str,
    lines: &Lines,
    path: &VaultPath,
    items: &[RawItem],
) -> (Vec<Task>, Vec<Option<usize>>) {
    let mut item_task: Vec<Option<usize>> = vec![None; items.len()];
    let mut tasks: Vec<Task> = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let Some(tl) = &item.task_line else { continue };
        let Some(first) = lines.get(item.first) else {
            continue;
        };
        let end = lines.get(item.last).map_or(first.end, |l| l.end);
        let mut parent_item = item.parent;
        let mut parent = None;
        while let Some(p) = parent_item {
            if let Some(t) = item_task[p] {
                parent = Some(t);
                break;
            }
            parent_item = items[p].parent;
        }
        let index = tasks.len();
        if let Some(p) = parent {
            tasks[p].subtasks.push(index);
        }
        item_task[i] = Some(index);
        let tokens = tl
            .tokens
            .iter()
            .map(|t| crate::model::Token {
                span: t.span.shift(first.start),
                ..t.clone()
            })
            .collect();
        tasks.push(Task {
            status: tl.status,
            title: tl.title.clone(),
            tags: Vec::new(),
            links: Vec::new(),
            tokens,
            parent,
            subtasks: Vec::new(),
            description: description(source, lines, items, i, tl),
            location: Location {
                path: path.clone(),
                line: line_no(item.first),
                last_line: line_no(item.last),
                line_span: Span::new(first.start, first.content_end),
                span: Span::new(first.start, end),
                heading_path: item.heading_path.clone(),
            },
        });
    }
    (tasks, item_task)
}

/// The description lines of item `i`: its lines after the first, minus blank lines and the
/// lines of task items nested in it (R-3.1.20).
fn description(
    source: &str,
    lines: &Lines,
    items: &[RawItem],
    i: usize,
    tl: &TaskLine,
) -> Vec<DescriptionLine> {
    let item = &items[i];
    let nested: Vec<(usize, usize)> = items
        .iter()
        .skip(i + 1)
        .take_while(|o| o.range.start < item.range.end)
        .filter(|o| o.task_line.is_some())
        .map(|o| (o.first, o.last))
        .collect();
    let content_indent = tl.checkbox.saturating_sub(1);
    (item.first + 1..=item.last)
        .filter(|n| !nested.iter().any(|(a, b)| (a..=b).contains(&n)))
        .filter_map(|n| {
            let l = lines.get(n)?;
            if is_blank_line(source, l) {
                return None;
            }
            let text = &source[l.start..l.content_end];
            let strip = text
                .bytes()
                .take(content_indent)
                .take_while(|&c| c == b' ' || c == b'\t')
                .count();
            Some(DescriptionLine {
                line: line_no(n),
                span: Span::new(l.start, l.content_end),
                text: text[strip..].to_owned(),
            })
        })
        .collect()
}

/// The elements of `all` (sorted by start) whose span lies in `line`: found by binary search,
/// so attaching them to every task stays linear in a long note (R-3.6.49).
fn on_line<T>(all: &[T], line: Span, span: fn(&T) -> Span) -> impl Iterator<Item = &T> {
    let first = all.partition_point(|x| span(x).start < line.start);
    all[first..]
        .iter()
        .take_while(move |x| span(x).start <= line.end)
        .filter(move |x| line.contains(span(x)))
}

/// Gives each task the tags and links on its own line, outside its tokens.
fn attach_inline(mut tasks: Vec<Task>, links: &[Link], tags: &[TagOccurrence]) -> Vec<Task> {
    let mut tags: Vec<&TagOccurrence> = tags.iter().collect();
    tags.sort_by_key(|g| g.span.start);
    for t in &mut tasks {
        let line = t.location.line_span;
        t.links = on_line(links, line, |l| l.span).cloned().collect();
        t.tags = on_line(&tags, line, |g| g.span)
            .map(|g| g.tag.clone())
            .collect();
    }
    tasks
}

#[cfg(test)]
mod tests;
