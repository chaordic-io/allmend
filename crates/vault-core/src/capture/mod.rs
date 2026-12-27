// SPDX-License-Identifier: AGPL-3.0-or-later
//! Natural-language quick capture into canonical task fields (`docs/SPEC.md` 3.7,
//! `docs/spec/06-ux.md` "Quick capture").
//!
//! [`parse`] reads what the user typed ("Call Bob tomorrow 3pm #work p1 every friday") and returns
//! the title, the fields as token values in the vault format (`docs/spec/01-vault-format.md`), and
//! a [`Chip`] per recognised phrase so the UI can highlight it. Clicking a chip turns it back into
//! plain text: [`Capture::without_chip`] (or [`parse_with_ignored`]) parses again with that span
//! left alone.
//!
//! The parser is one engine for every locale; the words come from a [`Grammar`] (per-locale data,
//! R-3.7.12). It is conservative: a phrase is recognised only when all of it matches, because a
//! wrong date is worse than a missed one (R-3.7.2).

mod grammar;
#[cfg(test)]
mod tests;

use std::ops::Range;

use jiff::Span;
use jiff::civil::{Date, DateTime, Time, Weekday};

use crate::format::parse_task_line;
use crate::model::{DateValue, KnownKey, Priority};
use crate::ops::NewTask;
use crate::recurrence::{MonthDay, Nth, Repeat, Rule, Unit, first_on_or_after};
use grammar::Period;
pub use grammar::{DateOrder, Grammar};

/// What the parser needs besides the text: the current civil time, the week start and the grammar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureContext {
    /// The current date and time on the user's device, floating (no time zone), like vault dates.
    pub now: DateTime,
    /// The first day of the week (vault `week_start`), used by "next week" and "next monday".
    pub week_start: Weekday,
    /// The words of the user's locale.
    pub grammar: Grammar,
    /// The time a reminder gets when the phrase names only a day ("remind me tomorrow").
    pub default_remind_time: Time,
}

impl CaptureContext {
    /// A context with the default reminder time of 09:00 (R-3.7.8).
    #[must_use]
    pub fn new(now: DateTime, week_start: Weekday, grammar: Grammar) -> Self {
        Self {
            now,
            week_start,
            grammar,
            default_remind_time: Time::constant(9, 0, 0, 0),
        }
    }
}

/// The task field a chip set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    /// `@due`.
    Due,
    /// `@start`.
    Start,
    /// `@remind`.
    Remind,
    /// `@every`.
    Every,
    /// `@p`.
    Priority,
    /// `@assign`.
    Assign,
    /// The note or project the task is written to (`>Name`).
    Target,
    /// The project the task goes into (`#Name`, R-3.7.15).
    Project,
}

/// The project a capture names with `#Name`, or with a typed `@project(key)` token (R-3.7.15).
/// The parser sets the name; the session fills in whether that project exists, and its key.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CaptureProject {
    /// The name as typed (quotes removed, whitespace collapsed); for a token, its value.
    pub name: String,
    /// The existing project's key; `None` for a project that does not exist.
    pub key: Option<String>,
    /// Whether that project exists. When not, a `#Name` is created on save unless the save's
    /// answer drops it; a token needs the answer (create or drop) and is refused without it
    /// (docs/proposals/open-vaults-and-unknown-projects.md).
    pub exists: bool,
    /// Whether a typed `@project(key)` token names it rather than a `#Name` phrase: then
    /// `name` is the token's value, looked up as a project key, and a project made from it
    /// keeps that value as its key, so the token matches it.
    #[serde(default)]
    pub token: bool,
}

/// A recognised phrase: its byte range in the input and the field it set.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Chip {
    /// Byte range in the input; it starts and ends on character boundaries.
    pub span: Range<usize>,
    /// The field the phrase set.
    pub field: Field,
}

/// The result of parsing a capture. Field values are token values in the vault format
/// (`docs/spec/01-vault-format.md`): `YYYY-MM-DD` or `YYYY-MM-DDTHH:MM`, `@every` rules, `1`–`4`.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Capture {
    /// The input with the chips removed and whitespace collapsed; tags and links stay.
    pub title: String,
    /// `@due` value.
    pub due: Option<String>,
    /// `@start` value (a date).
    pub start: Option<String>,
    /// `@remind` values (date and time), in input order.
    pub remind: Vec<String>,
    /// `@every` rule.
    pub every: Option<String>,
    /// `@p` value: `high`, `medium` or `low` (R-3.7.6).
    pub p: Option<String>,
    /// `@assign` handles, in input order, without the `@`.
    pub assign: Vec<String>,
    /// The name of the note or project to write the task to (from `>Name` or `>"Quoted name"`).
    pub target: Option<String>,
    /// The project named with `#Name` or `#"Quoted name"` (R-3.7.15).
    pub project: Option<CaptureProject>,
    /// The recognised phrases, in input order; they never overlap.
    pub chips: Vec<Chip>,
    /// The spans that were left as plain text on request ([`parse_with_ignored`]).
    pub ignored: Vec<Range<usize>>,
    /// Whether `due`'s date is a repeat's first due date found from today, with no phrase or
    /// typed token that set it (a time may have joined it, R-3.7.5): the list's default due
    /// date replaces that date on saving, the time kept (R-3.7.8).
    #[serde(skip)]
    pub due_from_today: bool,
}

impl Capture {
    /// Parses `input` again with chip `index` turned back into plain text, keeping the chips the
    /// user already turned back. An index out of range returns the capture unchanged.
    #[must_use]
    pub fn without_chip(&self, input: &str, ctx: &CaptureContext, index: usize) -> Capture {
        let Some(chip) = self.chips.get(index) else {
            return self.clone();
        };
        let mut ignored = self.ignored.clone();
        ignored.push(chip.span.clone());
        parse_with_ignored(input, ctx, &ignored)
    }

    /// The task this capture of `input` saves as (R-3.7.14, R-3.10.8). Tokens typed in the vault
    /// syntax (`@due(...)`, the flag `@due`) stay tokens on the saved line, in their order, and
    /// the recognised fields follow. The typed tokens are those [`Typed`] finds in the input, the
    /// same that keep a phrase for their field as text, so the two never disagree. Any other
    /// text that would read as a token on the saved line (an ignored span, or words the title's
    /// rejoining brings together) is escaped (`\@sam`), so it reads back as title text.
    #[must_use]
    pub fn to_new_task(&self, input: &str) -> NewTask {
        let typed = Typed::of(input, &merge_ranges(self.ignored.clone()));
        let chips = merge_ranges(self.chips.iter().map(|c| c.span.clone()).collect());
        let typed: Vec<&TypedToken> = typed
            .0
            .iter()
            .filter(|t| !overlaps(&chips, t.span.start, t.span.end))
            .collect();
        let mut removed: Vec<Range<usize>> = self.chips.iter().map(|c| c.span.clone()).collect();
        removed.extend(typed.iter().map(|t| t.span.clone()));
        removed.sort_by_key(|r| r.start);
        let words = title_words(input, &removed);
        // Every word the saved line would read as a token or a tag is escaped, found as the format
        // finds them on that line. Escaping a token can change how the line's backticks pair (a
        // refused token's value holding one, `@due(a ` b)`, no longer hides it), which can bring
        // out a token from text typed as code, so the tokens are found in one scan that reads on
        // through each as though it were escaped already; escaping a tag changes no token and no
        // other tag, so the tags are found once, on the line with the tokens escaped. Two linear
        // passes, where finding the escapes again until nothing changed was quadratic on a crafted
        // line (`@due(`) ` ` repeated, which brought out one more token per pass).
        let mut escape = vec![false; words.len()];
        escape_tokens(&words, &mut escape);
        escape_tags(&words, &mut escape);
        let (text, _) = join_words(&words, &escape);
        let (title, rest) = match parse_task_line(&format!("{LINE_PREFIX}{text}")) {
            Some(line) => (
                line.title,
                line.tokens.into_iter().map(|t| (t.key, t.value)).collect(),
            ),
            None => (text, Vec::new()),
        };
        let mut tokens: Vec<(String, Option<String>)> = typed
            .iter()
            .map(|t| (t.key.clone(), t.value.clone()))
            .collect();
        tokens.extend(rest);
        for (key, value) in [
            ("start", &self.start),
            ("due", &self.due),
            ("every", &self.every),
            ("p", &self.p),
        ] {
            if let Some(v) = value {
                tokens.push((key.to_owned(), Some(v.clone())));
            }
        }
        tokens.extend(
            self.remind
                .iter()
                .map(|r| ("remind".to_owned(), Some(r.clone()))),
        );
        tokens.extend(
            self.assign
                .iter()
                .map(|h| ("assign".to_owned(), Some(h.clone()))),
        );
        NewTask { title, tokens }
    }
}

/// Marks in `escape` each word that starts a token on the saved line, as the words join, with
/// each token found read on as escaped ([`crate::format::token_starts_if_escaped`]): escaping
/// exactly these leaves the line with no token, and each is needed, since the line read with
/// the escapes before it has a token there. Called before any word is marked.
fn escape_tokens(words: &[(usize, &str, bool)], escape: &mut [bool]) {
    let (text, starts) = join_words(words, escape);
    let token_starts: Vec<usize> =
        crate::format::token_starts_if_escaped(&format!("{LINE_PREFIX}{text}"), LINE_PREFIX.len())
            .into_iter()
            .map(|at| at - LINE_PREFIX.len())
            .collect();
    mark_starts(&starts, &token_starts, escape);
}

/// Capture never makes a tag (R-3.7.15): marks in `escape` each word the saved line would read
/// as a tag (a later `#word`, a `#Name` chip turned back into text), found as the format finds
/// tags on that line. A tag starts a word (after whitespace), so it is
/// found at a word's start.
fn escape_tags(words: &[(usize, &str, bool)], escape: &mut [bool]) {
    let (text, starts) = join_words(words, escape);
    let line = crate::format::ParsedNote::parse(
        crate::paths::VaultPath::new("capture.md").unwrap_or_else(|_| unreachable!()),
        format!("{LINE_PREFIX}{text}\n"),
    );
    let tag_starts: Vec<usize> = line
        .tags
        .iter()
        .filter_map(|t| t.span.start.checked_sub(LINE_PREFIX.len()))
        .collect();
    mark_starts(&starts, &tag_starts, escape);
}

/// Marks each word whose start is in `found` (sorted).
fn mark_starts(starts: &[usize], found: &[usize], escape: &mut [bool]) {
    for (k, at) in starts.iter().enumerate() {
        if found.binary_search(at).is_ok() {
            escape[k] = true;
        }
    }
}

/// What a capture is read as when it is a task line's text: tokens typed in the vault syntax are
/// found the way the format finds them (R-3.1.13, R-3.1.14).
const LINE_PREFIX: &str = "- [ ] ";

/// A token typed in the vault syntax: its byte range in the input, key and value.
struct TypedToken {
    span: Range<usize>,
    key: String,
    value: Option<String>,
}

/// The tokens typed in the vault syntax, outside the ignored spans, found the way the format
/// finds them in the input as typed: they stay tokens on the saved line, and a phrase for a
/// single-valued field one of them sets stays text (R-3.7.14). A token whose value the writer
/// refuses (a backtick or `]]`, R-3.1.27) is not one: it stays title text, escaped on save, so
/// the capture saves with the text as typed (assumed 2026-11-29, not confirmed; R-3.7.14).
/// Nor is a `@project` with no value (the flag `@project`, or `@project()`): it names no
/// project, so it stays title text, escaped on save, and nothing asks about a nameless project
/// (assumed 2026-12-27, not confirmed; review vault-core-capture#2).
struct Typed(Vec<TypedToken>);

impl Typed {
    fn of(input: &str, ignored: &[Range<usize>]) -> Self {
        let Some(line) = parse_task_line(&format!("{LINE_PREFIX}{input}")) else {
            return Self(Vec::new());
        };
        let tokens = line
            .tokens
            .into_iter()
            .map(|t| TypedToken {
                span: t.span.start - LINE_PREFIX.len()..t.span.end - LINE_PREFIX.len(),
                key: t.key,
                value: t.value,
            })
            .filter(|t| !overlaps(ignored, t.span.start, t.span.end))
            .filter(|t| {
                t.value
                    .as_deref()
                    .is_none_or(crate::format::token_value_writable)
            })
            .filter(|t| {
                t.key != "project" || t.value.as_deref().is_some_and(|v| !v.trim().is_empty())
            })
            .collect();
        Self(tokens)
    }

    /// Whether a typed token sets the single-valued field `key` (`start`, `due`, `every`, `p`).
    fn sets(&self, key: &str) -> bool {
        self.0.iter().any(|t| t.key == key)
    }

    /// The first typed token with `key`.
    fn first(&self, key: &str) -> Option<&TypedToken> {
        self.0.iter().find(|t| t.key == key)
    }
}

/// Parses a quick-capture line. It never fails: anything not recognised stays in the title.
#[must_use]
pub fn parse(input: &str, ctx: &CaptureContext) -> Capture {
    parse_with_ignored(input, ctx, &[])
}

/// Like [`parse`], but no phrase may touch an `ignored` byte range: those stay in the title as
/// typed (R-3.7.11). Ranges need not lie on character boundaries.
#[must_use]
pub fn parse_with_ignored(input: &str, ctx: &CaptureContext, ignored: &[Range<usize>]) -> Capture {
    let mut blocked = literal_regions(input);
    blocked.extend(ignored.iter().filter(|r| r.start < r.end).cloned());
    let blocked = merge_ranges(blocked);
    let typed = Typed::of(input, &merge_ranges(ignored.to_vec()));
    let parser = Parser {
        input,
        toks: tokenize(input, &blocked),
        blocked,
        g: &ctx.grammar,
        ctx,
        today: ctx.now.date(),
    };
    let hits = parser.scan(false);
    // A line with a rule is read again with positions away from it (R-3.7.7), unless that
    // loses the rule.
    let has_rule = |hits: &[Hit]| hits.iter().any(|h| matches!(h.kind, Kind::Every(..)));
    let hits = if has_rule(&hits) {
        let again = parser.scan(true);
        if has_rule(&again) { again } else { hits }
    } else {
        hits
    };
    let mut capture = parser.resolve(hits, &typed);
    capture.title = build_title(input, &capture.chips);
    capture.ignored = ignored.to_vec();
    capture
}

/// A `#Name` or `#"Quoted name"` phrase in a task title (R-3.7.15): its byte range and the name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectPhrase {
    /// Byte range in the title; it starts and ends on character boundaries.
    pub span: Range<usize>,
    /// The name, as capture reads it (quotes removed, whitespace collapsed).
    pub name: String,
}

impl ProjectPhrase {
    /// `title` with this phrase cut out: the text on its two sides joined with one space, or
    /// none where one side is empty or punctuation followed the phrase (it joins the word
    /// before, as capture glues it). Every other byte is kept as typed (R-3.1.25; review
    /// vault-core-capture#1), code spans and quoted phrases included.
    #[must_use]
    pub fn removed_from(&self, title: &str) -> String {
        let before = title[..self.span.start].trim_end();
        let after = title[self.span.end..].trim_start();
        let glue = before.is_empty() || after.is_empty() || after.starts_with(TRAILING);
        let mut out = String::with_capacity(before.len() + after.len() + 1);
        out.push_str(before);
        if !glue {
            out.push(' ');
        }
        out.push_str(after);
        out
    }
}

/// Every `#Name` or `#"Quoted name"` phrase of a task title, in order, read as capture reads the
/// first one (R-3.7.15): not inside links or code, starting with a letter or digit. A title edit
/// reads its project from them (docs/proposals/open-vaults-and-unknown-projects.md); no other
/// phrase is read, so the words are the same in every locale.
#[must_use]
pub fn project_phrases(title: &str) -> Vec<ProjectPhrase> {
    let blocked = merge_ranges(literal_regions(title));
    let grammar = Grammar::en_us();
    let ctx = CaptureContext::new(
        DateTime::constant(2000, 1, 1, 0, 0, 0, 0),
        Weekday::Monday,
        grammar.clone(),
    );
    let parser = Parser {
        input: title,
        toks: tokenize(title, &blocked),
        blocked,
        g: &grammar,
        ctx: &ctx,
        today: ctx.now.date(),
    };
    let mut phrases = Vec::new();
    let mut i = 0;
    while i < parser.toks.len() {
        let hit = parser
            .project(i)
            .filter(|h| !overlaps(&parser.blocked, h.span.start, h.span.end));
        match hit {
            Some(Hit {
                next,
                span,
                kind: Kind::Project(name),
            }) => {
                phrases.push(ProjectPhrase { span, name });
                i = next;
            }
            _ => i += 1,
        }
    }
    phrases
}

/// Trailing punctuation that is not part of a word ("tomorrow," or "p1.").
const TRAILING: &[char] = &[',', '.', ';', ':', '!', '?'];

/// A whitespace-separated word of the input.
struct Tok {
    start: usize,
    /// End of the word without its trailing punctuation.
    core_end: usize,
    end: usize,
    /// The core, lower-cased, for matching.
    lower: String,
    /// Inside a link, code span, literal token or ignored span: never part of a phrase.
    blocked: bool,
}

/// `ranges` sorted by start, overlapping and touching ones merged, so that [`overlaps`] can
/// binary search them.
fn merge_ranges(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.sort_by_key(|r| r.start);
    let mut out: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for r in ranges {
        match out.last_mut() {
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => out.push(r),
        }
    }
    out
}

/// Whether `start..end` overlaps one of `merged` (sorted and disjoint, from [`merge_ranges`]):
/// a binary search, so the scan stays linear in the input however many ranges it has.
fn overlaps(merged: &[Range<usize>], start: usize, end: usize) -> bool {
    let i = merged.partition_point(|r| r.end <= start);
    merged.get(i).is_some_and(|r| r.start < end)
}

/// The length of `raw`'s numeric date written with dots and a closing dot (`3.4.`,
/// `28.11.2026.`), which keeps that dot as part of the word: it is part of the date (R-3.7.4).
fn dotted_date_len(raw: &str) -> Option<usize> {
    let core = raw.trim_end_matches(TRAILING);
    let rest = &raw[core.len()..];
    let parts: Vec<&str> = core.split('.').collect();
    let numeric = (2..=3).contains(&parts.len())
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    (numeric && rest.starts_with('.')).then_some(core.len() + 1)
}

fn tokenize(input: &str, blocked: &[Range<usize>]) -> Vec<Tok> {
    let mut toks = Vec::new();
    let mut start = None;
    let mut push = |s: usize, e: usize| {
        let raw = &input[s..e];
        let core_end =
            s + dotted_date_len(raw).unwrap_or_else(|| raw.trim_end_matches(TRAILING).len());
        toks.push(Tok {
            start: s,
            core_end,
            end: e,
            lower: input[s..core_end].to_lowercase(),
            blocked: overlaps(blocked, s, e),
        });
    };
    for (i, c) in input.char_indices() {
        match (c.is_whitespace(), start) {
            (true, Some(s)) => {
                push(s, i);
                start = None;
            }
            (false, None) => start = Some(i),
            _ => {}
        }
    }
    if let Some(s) = start {
        push(s, input.len());
    }
    toks
}

/// Byte ranges that are literal text and never parsed: `[[links]]`, `[link text]`, `` `code` ``
/// and tokens typed in the vault syntax (`@due(...)`). An unclosed one runs to the end (R-3.7.2).
fn literal_regions(input: &str) -> Vec<Range<usize>> {
    let b = input.as_bytes();
    let find = |from: usize, pat: &[u8]| {
        b.get(from..)
            .and_then(|rest| rest.windows(pat.len()).position(|w| w == pat))
            .map_or(b.len(), |p| from + p + pat.len())
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let end = match b[i] {
            b'[' if b.get(i + 1) == Some(&b'[') => Some(find(i + 2, b"]]")),
            b'[' => Some(find(i + 1, b"]")),
            b'`' => Some(find(i + 1, b"`")),
            b'@' => {
                let key = b[i + 1..]
                    .iter()
                    .take_while(|c| c.is_ascii_alphanumeric() || **c == b'-' || **c == b'_')
                    .count();
                // The value is read as the format reads it (R-3.1.13), so a shortcut inside
                // `@x(a (b) p1 )` stays text; an unclosed one runs to the end (R-3.7.2).
                (key > 0 && b.get(i + 1 + key) == Some(&b'(')).then(|| {
                    crate::format::token_value_end(b, i + 1 + key)
                        .map_or(b.len(), |close| close + 1)
                })
            }
            _ => None,
        };
        match end {
            Some(e) => {
                out.push(i..e);
                i = e;
            }
            None => i += 1,
        }
    }
    out
}

/// What a recognised phrase means, before it is assigned to a field.
enum Kind {
    /// A date, with an explicit or implied time.
    Due(Date, Option<Time>),
    /// A time on its own.
    TimeOnly(Time),
    Start(Date),
    Remind(DateTime),
    /// A rule, and whether a phrase placed it in its period ("on the last day", "on 15").
    Every(Rule, bool),
    /// A position away from its rule ("on the last day of the month"): it places a rule that
    /// has none (R-3.7.7).
    Position(Pos, Option<Period>),
    Priority(String),
    Assign(String),
    Target(String),
    Project(String),
}

/// Where in its period a rule falls: "on 15", "on the first day", "on the last day", "on the
/// second tuesday".
#[derive(Clone, Copy)]
enum Pos {
    Day(u8),
    FirstDay,
    LastDay,
    Weekday(Nth, Weekday),
}

/// A phrase found by the scan: the next token index, the span and what it means.
struct Hit {
    next: usize,
    span: Range<usize>,
    kind: Kind,
}

/// A date phrase without its time: the token after it, the date and the time it implies.
type DateMatch = (usize, Date, Option<Time>);

enum When {
    Date(Date, Option<Time>),
    TimeOnly(Time),
}

struct Parser<'a> {
    input: &'a str,
    toks: Vec<Tok>,
    /// Literal regions and ignored spans, merged and sorted ([`merge_ranges`]); no phrase may
    /// overlap one, even in its whitespace.
    blocked: Vec<Range<usize>>,
    g: &'a Grammar,
    ctx: &'a CaptureContext,
    today: Date,
}

fn has(list: &[String], w: &str) -> bool {
    list.iter().any(|x| x == w)
}

/// A date the vault format can write (four-digit year).
fn writable(d: Date) -> Option<Date> {
    (1..=9999).contains(&d.year()).then_some(d)
}

/// A date in the vault format (R-3.1.17).
fn fmt_date(d: Date) -> String {
    DateValue::Date(d).to_string()
}

/// A floating date and time in the vault format (R-3.1.17).
fn fmt_datetime(d: Date, t: Time) -> String {
    DateValue::Floating(d.to_datetime(t)).to_string()
}

fn digits(s: &str, min: usize, max: usize) -> Option<u32> {
    (s.len() >= min && s.len() <= max && s.bytes().all(|c| c.is_ascii_digit()))
        .then(|| s.parse().ok())
        .flatten()
}

fn add(d: Date, n: u32, unit: Unit) -> Option<Date> {
    let n = i64::from(n);
    let span = match unit {
        Unit::Day => Span::new().try_days(n),
        Unit::Week => Span::new().try_weeks(n),
        Unit::Month => Span::new().try_months(n),
        Unit::Year => Span::new().try_years(n),
    }
    .ok()?;
    d.checked_add(span).ok().and_then(writable)
}

fn date_of(year: i16, month: u32, day: u32) -> Option<Date> {
    Date::new(year, i8::try_from(month).ok()?, i8::try_from(day).ok()?)
        .ok()
        .and_then(writable)
}

impl Parser<'_> {
    /// The lower-cased word at `i`, unless it is missing or blocked.
    fn word(&self, i: usize) -> Option<&str> {
        self.toks
            .get(i)
            .filter(|t| !t.blocked)
            .map(|t| t.lower.as_str())
    }

    /// The trailing punctuation of token `i`.
    fn tail(&self, i: usize) -> &str {
        self.toks
            .get(i)
            .map_or("", |t| &self.input[t.core_end..t.end])
    }

    /// The token after `i`, if a phrase may run on into it: a phrase never crosses punctuation
    /// (R-3.7.2).
    fn cont(&self, i: usize) -> Option<usize> {
        (self.tail(i).is_empty() && i + 1 < self.toks.len()).then_some(i + 1)
    }

    /// The token after `i` when only a comma (or nothing) separates them.
    fn cont_comma(&self, i: usize) -> Option<usize> {
        (matches!(self.tail(i), "" | ",") && i + 1 < self.toks.len()).then_some(i + 1)
    }

    /// Matches the words of `phrase` from `i`; returns the token after the last one.
    fn seq(&self, i: usize, phrase: &[String]) -> Option<usize> {
        let mut k = i;
        for (n, w) in phrase.iter().enumerate() {
            if n > 0 {
                k = self.cont(k)?;
            }
            if self.word(k)? != w {
                return None;
            }
        }
        (!phrase.is_empty()).then_some(k + 1)
    }

    fn hit(&self, i: usize, next: usize, kind: Kind) -> Hit {
        let end = self
            .toks
            .get(next - 1)
            .map_or(self.input.len(), |t| t.core_end);
        Hit {
            next,
            span: self.toks[i].start..end,
            kind,
        }
    }

    fn weekday(&self, w: &str) -> Option<usize> {
        self.g.weekdays.iter().position(|names| has(names, w))
    }

    fn month(&self, w: &str) -> Option<u32> {
        let m = self.g.months.iter().position(|names| has(names, w))?;
        u32::try_from(m + 1).ok()
    }

    fn number(&self, w: &str) -> Option<u32> {
        digits(w, 1, 4).or_else(|| self.g.numbers.iter().find(|(x, _)| x == w).map(|(_, n)| *n))
    }

    fn unit(&self, w: &str) -> Option<Unit> {
        self.g.units.iter().find(|(x, _)| x == w).map(|(_, u)| *u)
    }

    /// A day of the month: `28` or `28th`.
    fn day_number(&self, w: &str) -> Option<u32> {
        let num = self
            .g
            .ordinal_suffixes
            .iter()
            .find_map(|s| w.strip_suffix(s.as_str()))
            .unwrap_or(w);
        digits(num, 1, 2).filter(|d| (1..=31).contains(d))
    }

    fn weekday_value(i: usize) -> Option<Weekday> {
        Weekday::from_monday_zero_offset(i8::try_from(i).ok()?).ok()
    }

    /// The first day of next week, by the context's week start.
    fn next_week_start(&self) -> Option<Date> {
        let back = (self.today.weekday().to_monday_zero_offset()
            - self.ctx.week_start.to_monday_zero_offset())
        .rem_euclid(7);
        let this_week = self
            .today
            .checked_sub(Span::new().try_days(back).ok()?)
            .ok()?;
        add(this_week, 1, Unit::Week)
    }

    /// Today at `t`, or tomorrow if that time has passed (R-3.7.5).
    fn today_or_tomorrow(&self, t: Time) -> Option<Date> {
        if (t.hour(), t.minute()) < (self.ctx.now.hour(), self.ctx.now.minute()) {
            add(self.today, 1, Unit::Day)
        } else {
            writable(self.today)
        }
    }

    // ---- dates (R-3.7.3, R-3.7.4) ----

    fn date_core(&self, i: usize) -> Option<DateMatch> {
        self.relative_day(i)
            .or_else(|| self.next_phrase(i))
            .or_else(|| self.plain_weekday(i))
            .or_else(|| self.in_n_units(i))
            .or_else(|| self.iso_date(i))
            .or_else(|| self.numeric_date(i))
            .or_else(|| self.day_month(i))
            .or_else(|| self.month_day(i))
    }

    fn relative_day(&self, i: usize) -> Option<DateMatch> {
        let w = self.word(i)?;
        let rd = self.g.relative_days.iter().find(|r| r.word == w)?;
        let d = self
            .today
            .checked_add(Span::new().try_days(rd.days).ok()?)
            .ok()?;
        Some((i + 1, writable(d)?, rd.time))
    }

    /// "next monday" (that weekday in next week) and "next week" (its first day).
    fn next_phrase(&self, i: usize) -> Option<DateMatch> {
        if !has(&self.g.next, self.word(i)?) {
            return None;
        }
        let j = self.cont(i)?;
        let w = self.word(j)?;
        let start = self.next_week_start()?;
        if has(&self.g.week, w) {
            return Some((j + 1, start, None));
        }
        let wd = Self::weekday_value(self.weekday(w)?)?;
        let offset = (wd.to_monday_zero_offset() - self.ctx.week_start.to_monday_zero_offset())
            .rem_euclid(7);
        Some((
            j + 1,
            add(start, u32::try_from(offset).ok()?, Unit::Day)?,
            None,
        ))
    }

    /// A weekday name: its next instance after today.
    fn plain_weekday(&self, i: usize) -> Option<DateMatch> {
        let wd = Self::weekday_value(self.weekday(self.word(i)?)?)?;
        Some((i + 1, writable(self.today.nth_weekday(1, wd).ok()?)?, None))
    }

    fn in_n_units(&self, i: usize) -> Option<DateMatch> {
        if !has(&self.g.in_words, self.word(i)?) {
            return None;
        }
        let j = self.cont(i)?;
        let n = self.number(self.word(j)?)?;
        let k = self.cont(j)?;
        let unit = self.unit(self.word(k)?)?;
        Some((k + 1, add(self.today, n, unit)?, None))
    }

    /// `2026-11-28` or `2026-11-28T15:00`.
    fn iso_date(&self, i: usize) -> Option<DateMatch> {
        // The word is lower-cased; the format writes the separator as `T`.
        let word = self.word(i)?.replacen('t', "T", 1);
        let (date, time) = match word.parse::<DateValue>().ok()? {
            DateValue::Date(d) => (d, None),
            DateValue::Floating(at) => (at.date(), Some(at.time())),
            DateValue::Utc(_) | DateValue::Fixed(..) => return None,
        };
        Some((i + 1, writable(date)?, time))
    }

    /// `28/11`, `11/28` or `28.11.2026`: the parts in the grammar's order ([`DateOrder`]), split
    /// by one of its separators, a year of four digits. Without a year, `/` needs a two-digit
    /// part, so that fractions like `1/2` stay text, `.` needs a closing `.` (`3.4.`), so that
    /// numbers like `3.4` do, and `-` is never a date, so that ranges like `10-12` stay text
    /// (R-3.7.4).
    fn numeric_date(&self, i: usize) -> Option<DateMatch> {
        let word = self.word(i)?;
        // A closing `.` is kept in the word by the tokenizer ([`dotted_date_len`]).
        let (word, closed_dot) = match word.strip_suffix('.') {
            Some(w) => (w, true),
            None => (word, false),
        };
        let sep = *self
            .g
            .numeric_date_separators
            .iter()
            .find(|c| word.contains(**c))?;
        let parts: Vec<&str> = word.split(sep).collect();
        if closed_dot && sep != '.' {
            return None;
        }
        let order = self.g.numeric_date_order;
        let date = match parts[..] {
            [_, _, _] => {
                let (d, m, y) = order.positions();
                date_of(
                    i16::try_from(digits(parts[y], 4, 4)?).ok()?,
                    digits(parts[m], 1, 2)?,
                    digits(parts[d], 1, 2)?,
                )?
            }
            [first, second] => {
                let pair = (digits(first, 1, 2)?, digits(second, 1, 2)?);
                let (day, month) = if order.day_first() {
                    pair
                } else {
                    (pair.1, pair.0)
                };
                let closed = match sep {
                    '/' => first.len() == 2 || second.len() == 2,
                    '.' => closed_dot,
                    _ => false,
                };
                if !closed {
                    return None;
                }
                self.next_occurrence(month, day)?
            }
            _ => return None,
        };
        Some((i + 1, date, None))
    }

    /// `28 nov`, `28th november 2026`, `28th of november`.
    fn day_month(&self, i: usize) -> Option<DateMatch> {
        let day = self.day_number(self.word(i)?)?;
        let mut j = self.cont(i)?;
        if self
            .word(j)
            .is_some_and(|w| has(&self.g.day_month_joiners, w))
        {
            j = self.cont(j)?;
        }
        let month = self.month(self.word(j)?)?;
        self.with_year(j, month, day)
    }

    /// `nov 28`, `november 28th, 2026`.
    fn month_day(&self, i: usize) -> Option<DateMatch> {
        let month = self.month(self.word(i)?)?;
        let j = self.cont(i)?;
        let day = self.day_number(self.word(j)?)?;
        self.with_year(j, month, day)
    }

    /// Completes a day and month ending at token `j` with an optional year after it.
    fn with_year(&self, j: usize, month: u32, day: u32) -> Option<DateMatch> {
        if let Some(k) = self.cont_comma(j)
            && let Some(y) = self.word(k).and_then(|w| digits(w, 4, 4))
        {
            return Some((k + 1, date_of(i16::try_from(y).ok()?, month, day)?, None));
        }
        Some((j + 1, self.next_occurrence(month, day)?, None))
    }

    /// The next `month`-`day` on or after today; 29 February finds the next leap year.
    fn next_occurrence(&self, month: u32, day: u32) -> Option<Date> {
        (0..=8).find_map(|n| {
            let d = date_of(self.today.year().checked_add(n)?, month, day)?;
            (d >= self.today).then_some(d)
        })
    }

    // ---- times (R-3.7.5) ----

    fn clock_24h(w: &str) -> Option<Time> {
        let (h, m) = w.split_once(':')?;
        let (h, m) = (digits(h, 2, 2)?, digits(m, 2, 2)?);
        Time::new(i8::try_from(h).ok()?, i8::try_from(m).ok()?, 0, 0).ok()
    }

    /// `3`, `3:30` (hour and minutes before am/pm) and what follows them in the word.
    fn clock_12h(w: &str) -> Option<(u32, u32, &str)> {
        let hl = w.bytes().take_while(u8::is_ascii_digit).count();
        let h = digits(&w[..hl], 1, 2).filter(|h| (1..=12).contains(h))?;
        let rest = &w[hl..];
        match rest.strip_prefix(':') {
            Some(r) => Some((h, digits(r.get(..2)?, 2, 2).filter(|m| *m < 60)?, &r[2..])),
            None => Some((h, 0, rest)),
        }
    }

    fn meridiem(&self, w: &str) -> Option<u32> {
        if has(&self.g.am, w) {
            Some(0)
        } else if has(&self.g.pm, w) {
            Some(12)
        } else {
            None
        }
    }

    fn time_core(&self, i: usize) -> Option<(usize, Time)> {
        let w = self.word(i)?;
        if let Some((_, t)) = self.g.named_times.iter().find(|(x, _)| x == w) {
            return Some((i + 1, *t));
        }
        let make = |h: u32, m: u32, offset: u32| {
            Time::new(
                i8::try_from(h % 12 + offset).ok()?,
                i8::try_from(m).ok()?,
                0,
                0,
            )
            .ok()
        };
        if let Some((h, m, rest)) = Self::clock_12h(w) {
            if !rest.is_empty() {
                return Some((i + 1, make(h, m, self.meridiem(rest)?)?));
            }
            if let Some(j) = self.cont(i)
                && let Some(offset) = self.word(j).and_then(|x| self.meridiem(x))
            {
                return Some((j + 1, make(h, m, offset)?));
            }
        }
        Some((i + 1, Self::clock_24h(w)?))
    }

    /// A date core, optionally after a date prefix ("on friday").
    fn date_phrase(&self, i: usize) -> Option<DateMatch> {
        self.date_core(i).or_else(|| {
            if !has(&self.g.date_prefixes, self.word(i)?) {
                return None;
            }
            self.date_core(self.cont(i)?)
        })
    }

    /// A time, optionally after a time prefix ("at 3pm").
    fn time_phrase(&self, i: usize) -> Option<(usize, Time)> {
        self.time_core(i).or_else(|| {
            if !has(&self.g.time_prefixes, self.word(i)?) {
                return None;
            }
            self.time_core(self.cont(i)?)
        })
    }

    /// A date with an adjacent time on either side, or a time on its own.
    fn when(&self, i: usize) -> Option<(usize, When)> {
        if let Some((j, d, implied)) = self.date_phrase(i) {
            if let Some((e, t)) = self.cont(j - 1).and_then(|k| self.time_phrase(k)) {
                return Some((e, When::Date(d, Some(t))));
            }
            return Some((j, When::Date(d, implied)));
        }
        let (j, t) = self.time_phrase(i)?;
        if let Some((e, d, _)) = self.cont(j - 1).and_then(|k| self.date_phrase(k)) {
            return Some((e, When::Date(d, Some(t))));
        }
        Some((j, When::TimeOnly(t)))
    }

    fn due(&self, i: usize) -> Option<Hit> {
        let (next, when) = self.when(i)?;
        let kind = match when {
            When::Date(d, t) => Kind::Due(d, t),
            When::TimeOnly(t) => Kind::TimeOnly(t),
        };
        Some(self.hit(i, next, kind))
    }

    /// "from friday", "starting 1 dec" (R-3.7.8).
    fn start(&self, i: usize) -> Option<Hit> {
        self.g.start_prefixes.iter().find_map(|p| {
            let j = self.seq(i, p)?;
            let (next, d, _) = self.date_phrase(self.cont(j - 1)?)?;
            Some(self.hit(i, next, Kind::Start(d)))
        })
    }

    /// "remind me at 3pm", "remind tomorrow 9am" (R-3.7.8).
    fn remind(&self, i: usize) -> Option<Hit> {
        self.g.remind_prefixes.iter().find_map(|p| {
            let j = self.seq(i, p)?;
            let (next, when) = self.when(self.cont(j - 1)?)?;
            let at = match when {
                When::Date(d, t) => d.to_datetime(t.unwrap_or(self.ctx.default_remind_time)),
                When::TimeOnly(t) => self.today_or_tomorrow(t)?.to_datetime(t),
            };
            Some(self.hit(i, next, Kind::Remind(at)))
        })
    }

    // ---- recurrence (R-3.7.7) ----

    /// A repeat: "every <body>" or a repeat word ("monthly"), with a position right after it
    /// ("on the last day") and a completion suffix ("!", "from completion"). A repeat word
    /// without either is a repeat only where a phrase, punctuation or the end follows it, so
    /// "weekly report" stays text (R-3.7.2).
    fn every(&self, i: usize) -> Option<Hit> {
        let hit = self.rule(i)?;
        let adverb = !has(&self.g.every, self.word(i)?);
        let qualified =
            matches!(&hit.kind, Kind::Every(rule, placed) if *placed || rule.from_completion);
        (!adverb || qualified || self.ends_phrase(hit.next)).then_some(hit)
    }

    /// [`Parser::every`] without the check on what follows a repeat word.
    fn rule(&self, i: usize) -> Option<Hit> {
        let w = self.word(i)?;
        let (next, repeat) = if has(&self.g.every, w) {
            self.every_body(self.cont(i)?)?
        } else {
            let a = self.g.adverbs.iter().find(|a| a.word == w)?;
            let repeat = if a.n == 1 && a.unit == Unit::Day {
                Repeat::Day
            } else {
                Repeat::Interval {
                    n: a.n,
                    unit: a.unit,
                }
            };
            (i + 1, repeat)
        };
        let (next, repeat, placed) = self.attach_position(next, repeat);
        let last = next - 1;
        let rule = Rule {
            repeat,
            from_completion: false,
        };
        let mut hit = self.hit(i, next, Kind::Every(rule, placed));
        let from_completion = if self.tail(last).starts_with('!') {
            hit.span.end += 1;
            true
        } else if let Some(n) = self.cont(last).and_then(|k| {
            self.g
                .completion_suffixes
                .iter()
                .find_map(|s| self.seq(k, s))
        }) {
            hit = self.hit(i, n, hit.kind);
            true
        } else {
            false
        };
        if from_completion && let Kind::Every(rule, _) = &mut hit.kind {
            rule.from_completion = true;
        }
        Some(hit)
    }

    /// Whether token `k` may follow a repeat word: the end, punctuation before it, a typed
    /// token, or the start of another phrase.
    fn ends_phrase(&self, k: usize) -> bool {
        let Some(tok) = self.toks.get(k) else {
            return true;
        };
        !self.tail(k - 1).is_empty()
            || (tok.blocked && self.input[tok.start..].starts_with('@'))
            || self.target(k).is_some()
            || self.project(k).is_some()
            || self.assign(k).is_some()
            || self.priority(k).is_some()
            || self.rule(k).is_some()
            || self.position(k, false).is_some()
            || self.remind(k).is_some()
            || self.start(k).is_some()
            || self.due(k).is_some()
    }

    fn every_body(&self, j: usize) -> Option<(usize, Repeat)> {
        let w = self.word(j)?;
        if has(&self.g.every_day, w) {
            return Some((j + 1, Repeat::Day));
        }
        if has(&self.g.every_weekday, w) {
            return Some((j + 1, Repeat::Weekday));
        }
        if let Some(first) = self.weekday(w) {
            return self.weekday_list(j, first);
        }
        // The format's own shorthand: `2w`, `3d`.
        if w.ends_with(['d', 'w', 'm', 'y'])
            && digits(&w[..w.len() - 1], 1, 4).is_some_and(|n| n >= 1)
            && let Ok(rule) = w.parse::<Rule>()
            && !rule.from_completion
        {
            return Some((j + 1, rule.repeat));
        }
        let (n, k) = if has(&self.g.every_other, w) {
            (2, self.cont(j)?)
        } else if let Some(n) = self.number(w).filter(|n| *n >= 1) {
            (n, self.cont(j)?)
        } else {
            (1, j)
        };
        let unit = self.unit(self.word(k)?)?;
        Some((k + 1, Repeat::Interval { n, unit }))
    }

    /// "monday, wednesday and friday".
    /// The days in week order, without repeats: the canonical form (R-3.1.32).
    fn weekday_list(&self, j: usize, first: usize) -> Option<(usize, Repeat)> {
        let mut days = vec![Self::weekday_value(first)?];
        let mut k = j;
        while let Some((n, day)) = self.next_listed_weekday(k) {
            let day = Self::weekday_value(day)?;
            if !days.contains(&day) {
                days.push(day);
            }
            k = n;
        }
        days.sort_by_key(|d| d.to_monday_zero_offset());
        Some((k + 1, Repeat::Weekdays(days)))
    }

    /// The weekday after list item `k`, separated by a comma, a joiner word ("and") or both.
    fn next_listed_weekday(&self, k: usize) -> Option<(usize, usize)> {
        let mut n = self.cont_comma(k)?;
        if self.word(n).is_some_and(|w| has(&self.g.list_joiners, w)) {
            n = self.cont(n)?;
        }
        Some((n, self.weekday(self.word(n)?)?))
    }

    /// The rule ending before token `next` with the position right after it, if one places it:
    /// "year on 12-24|24 dec" for a yearly rule, else "on 1", "on the 15th", "[on] the last
    /// day [of the month]", "[on] the first monday" (R-3.7.7). Also whether one did.
    fn attach_position(&self, next: usize, repeat: Repeat) -> (usize, Repeat, bool) {
        let last = next - 1;
        let yearly = repeat
            == Repeat::Interval {
                n: 1,
                unit: Unit::Year,
            };
        if yearly && let Some((n, on)) = self.on_year(last) {
            return (n, on, true);
        }
        if let Some(k) = self.cont(last)
            && let Some((n, pos, period)) = self.position(k, true)
            && let Some(placed) = self.place(&repeat, pos, period)
        {
            return (n, placed, true);
        }
        (next, repeat, false)
    }

    /// "on 12-24", "on 24 dec", "on december 24th" after a yearly rule ending at token `k`.
    fn on_year(&self, k: usize) -> Option<(usize, Repeat)> {
        let on = self.cont(k)?;
        if !has(&self.g.on, self.word(on)?) {
            return None;
        }
        let mut m = self.cont(on)?;
        if self.word(m).is_some_and(|w| has(&self.g.the, w)) {
            m = self.cont(m)?;
        }
        let (next, month, day) = self.month_and_day(m)?;
        // Validated against a leap year, so 02-29 is allowed.
        date_of(2024, month, day)?;
        let (month, day) = (u8::try_from(month).ok()?, u8::try_from(day).ok()?);
        Some((next, Repeat::YearOn { month, day }))
    }

    /// A position from token `i`: "[on] [the] first|last day", "[on] [the] first … fourth|last
    /// <weekday>" or "on [the] <day>", then optionally "of [the] <period>". Away from its rule
    /// (`adjacent` false) it needs its "on" or its period, so that "the first day" in a title
    /// stays text. A day that begins a longer date phrase ("on 1 dec") is none.
    fn position(&self, i: usize, adjacent: bool) -> Option<(usize, Pos, Option<Period>)> {
        let mut k = i;
        let on = has(&self.g.on, self.word(k)?);
        if on {
            k = self.cont(k)?;
        }
        if self.word(k).is_some_and(|w| has(&self.g.the, w)) {
            k = self.cont(k)?;
        }
        let (end, pos) = self.ordinal_position(k).or_else(|| {
            let day = u8::try_from(self.day_number(self.word(k)?)?).ok()?;
            on.then_some((k + 1, Pos::Day(day)))
        })?;
        let (end, period) = self
            .of_period(end)
            .map_or((end, None), |(e, p)| (e, Some(p)));
        // "on 1 dec" is a date (R-3.7.4), never "on 1" with "dec" left over (R-3.7.2): a day
        // that a date phrase from here reads on past is no position.
        if matches!(pos, Pos::Day(_)) && self.due(i).is_some_and(|hit| hit.next > end) {
            return None;
        }
        (adjacent || on || period.is_some()).then_some((end, pos, period))
    }

    /// "first day", "last day", "second tuesday", "2nd tuesday" at token `k`.
    fn ordinal_position(&self, k: usize) -> Option<(usize, Pos)> {
        let nth = self.ordinal(self.word(k)?)?;
        let j = self.cont(k)?;
        let w = self.word(j)?;
        if has(&self.g.positions.day, w) {
            return match nth {
                Nth::First => Some((j + 1, Pos::FirstDay)),
                Nth::Last => Some((j + 1, Pos::LastDay)),
                _ => None,
            };
        }
        let day = Self::weekday_value(self.weekday(w)?)?;
        Some((j + 1, Pos::Weekday(nth, day)))
    }

    /// An ordinal word ("second"), or `1st` to `4th` with the grammar's ordinal suffix.
    fn ordinal(&self, w: &str) -> Option<Nth> {
        if let Some((_, nth)) = self.g.positions.ordinals.iter().find(|(x, _)| x == w) {
            return Some(*nth);
        }
        let n = self
            .g
            .ordinal_suffixes
            .iter()
            .find_map(|s| w.strip_suffix(s.as_str()))
            .and_then(|n| digits(n, 1, 1))?;
        Nth::ALL
            .get(usize::try_from(n.checked_sub(1)?).ok()?)
            .copied()
            .filter(|nth| *nth != Nth::Last)
    }

    /// "of [the] month|quarter|week|year" after the token before `end`.
    fn of_period(&self, end: usize) -> Option<(usize, Period)> {
        let o = self.cont(end - 1)?;
        if !has(&self.g.positions.of, self.word(o)?) {
            return None;
        }
        let mut p = self.cont(o)?;
        if self.word(p).is_some_and(|w| has(&self.g.the, w)) {
            p = self.cont(p)?;
        }
        let w = self.word(p)?;
        let (_, period) = self.g.positions.periods.iter().find(|(x, _)| x == w)?;
        Some((p + 1, *period))
    }

    /// `repeat` placed at `pos` (R-3.7.7): every N months on a day, the last day or an
    /// ordinal weekday (a quarter is three months); weekly on the week's first or last day,
    /// by the vault's `week_start`; yearly on its first or last day. `None` when the position
    /// does not fit the rule or its period.
    fn place(&self, repeat: &Repeat, pos: Pos, period: Option<Period>) -> Option<Repeat> {
        let Repeat::Interval { n, unit } = *repeat else {
            return None;
        };
        match (unit, n, period) {
            (Unit::Month, _, None | Some(Period::Month))
            | (Unit::Month, 3, Some(Period::Quarter)) => {
                let on = match pos {
                    Pos::Day(d) => MonthDay::Day(d),
                    Pos::FirstDay => MonthDay::Day(1),
                    Pos::LastDay => MonthDay::Last,
                    Pos::Weekday(nth, day) => MonthDay::Weekday(nth, day),
                };
                Some(Repeat::MonthOn { every: n, on })
            }
            (Unit::Week, 1, None | Some(Period::Week)) => {
                let day = match pos {
                    Pos::FirstDay => self.ctx.week_start,
                    Pos::LastDay => self.ctx.week_start.wrapping_sub(1),
                    _ => return None,
                };
                Some(Repeat::Weekdays(vec![day]))
            }
            (Unit::Year, 1, None | Some(Period::Year)) => match pos {
                Pos::FirstDay => Some(Repeat::YearOn { month: 1, day: 1 }),
                Pos::LastDay => Some(Repeat::YearOn { month: 12, day: 31 }),
                _ => None,
            },
            _ => None,
        }
    }

    /// A position away from its rule, as a phrase of its own (R-3.7.7).
    fn standalone_position(&self, i: usize) -> Option<Hit> {
        let (next, pos, period) = self.position(i, false)?;
        Some(self.hit(i, next, Kind::Position(pos, period)))
    }

    /// `12-24`, `24 dec` or `dec 24`, without a year.
    fn month_and_day(&self, m: usize) -> Option<(usize, u32, u32)> {
        let w = self.word(m)?;
        if let Some((a, b)) = w.split_once('-') {
            return Some((m + 1, digits(a, 2, 2)?, digits(b, 2, 2)?));
        }
        let n = self.cont(m)?;
        let w2 = self.word(n)?;
        if let (Some(day), Some(month)) = (self.day_number(w), self.month(w2)) {
            return Some((n + 1, month, day));
        }
        Some((n + 1, self.month(w)?, self.day_number(w2)?))
    }

    // ---- priority, assignee, target, project (R-3.7.6, R-3.7.9, R-3.7.15) ----

    fn priority(&self, i: usize) -> Option<Hit> {
        let w = self.word(i)?;
        let p = self.g.priority_prefixes.iter().find_map(|pre| {
            // `p1`–`p3`, `!1`–`!3`: high, medium, low (R-3.7.6).
            match w.strip_prefix(pre.as_str())? {
                "1" => Some(Priority::High),
                "2" => Some(Priority::Medium),
                "3" => Some(Priority::Low),
                _ => None,
            }
        })?;
        Some(self.hit(i, i + 1, Kind::Priority(p.as_str().to_owned())))
    }

    fn assign(&self, i: usize) -> Option<Hit> {
        self.word(i)?;
        let t = &self.toks[i];
        let handle = self.input[t.start..t.core_end].strip_prefix('@')?;
        // `@agent:` with nothing after the colon is no handle: the colon was read as punctuation.
        if handle.eq_ignore_ascii_case("agent") && self.input[t.core_end..t.end].starts_with(':') {
            return None;
        }
        // An agent is `agent:<name>` (R-3.2.33): the name follows the same rule as a person's
        // handle here.
        // The prefix counts in any letter case, as everywhere else (R-3.10.33).
        let name = crate::model::agent_of(handle).unwrap_or(handle);
        let ok = name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c))
            // The format's own token keys (`@due`, `@status`, …) are never assignees (R-3.7.9).
            && !KnownKey::ALL
                .iter()
                .any(|k| k.as_str().eq_ignore_ascii_case(handle));
        ok.then(|| self.hit(i, i + 1, Kind::Assign(handle.to_owned())))
    }

    fn target(&self, i: usize) -> Option<Hit> {
        self.named(i, '>', Kind::Target)
    }

    /// `#Name` or `#"Quoted name"`: a project (R-3.7.15).
    fn project(&self, i: usize) -> Option<Hit> {
        self.named(i, '#', Kind::Project)
    }

    /// A name after `sign` at word `i`: `<sign>Name` (the word without its trailing
    /// punctuation, starting with a letter or digit) or `<sign>"Quoted name"` (whitespace
    /// inside collapsed to one space).
    fn named(&self, i: usize, sign: char, kind: fn(String) -> Kind) -> Option<Hit> {
        self.word(i)?;
        let t = &self.toks[i];
        let rest = self.input[t.start..t.end].strip_prefix(sign)?;
        let after = t.start + sign.len_utf8();
        if let Some(quoted) = self.input[after..].strip_prefix('"') {
            let open = after + 1;
            let close = open + quoted.find('"')?;
            let name = self.input[open..close]
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            // The tokens are in input order, so the last one starting by `close` is found by
            // binary search.
            let last = self
                .toks
                .partition_point(|x| x.start <= close)
                .checked_sub(1)?;
            if name.is_empty() || self.toks[i..=last].iter().any(|x| x.blocked) {
                return None;
            }
            return Some(Hit {
                next: last + 1,
                span: t.start..close + 1,
                kind: kind(name),
            });
        }
        let name = &rest[..t.core_end - after];
        name.chars()
            .next()
            .is_some_and(char::is_alphanumeric)
            .then(|| self.hit(i, i + 1, kind(name.to_owned())))
    }

    // ---- scan and resolve ----

    /// Finds the phrases from left to right; the first matcher that matches at a word wins. A
    /// position away from its rule is looked for only in a line with a rule (`positions`), so
    /// that a line without one reads as before ("meet on the first monday": a due date).
    fn scan(&self, positions: bool) -> Vec<Hit> {
        let mut hits = Vec::new();
        let mut i = 0;
        while i < self.toks.len() {
            let hit = self
                .target(i)
                .or_else(|| self.project(i))
                .or_else(|| self.assign(i))
                .or_else(|| self.priority(i))
                .or_else(|| self.every(i))
                .or_else(|| positions.then(|| self.standalone_position(i)).flatten())
                .or_else(|| self.remind(i))
                .or_else(|| self.start(i))
                .or_else(|| self.due(i))
                .filter(|h| !overlaps(&self.blocked, h.span.start, h.span.end));
            match hit {
                Some(h) => {
                    i = h.next;
                    hits.push(h);
                }
                None => i += 1,
            }
        }
        hits
    }

    /// Assigns the phrases to fields. A single-valued field takes its first phrase; later ones,
    /// and every one for a field a typed token sets, stay text (R-3.7.10, R-3.7.14). Times on
    /// their own are placed last (R-3.7.5).
    fn resolve(&self, hits: Vec<Hit>, typed: &Typed) -> Capture {
        let mut c = Capture::default();
        let mut due: Option<(Date, Option<Time>)> = None;
        let mut times = Vec::new();
        // The rule recognised, and whether a phrase placed it in its period.
        let mut rule: Option<(Rule, bool)> = None;
        let mut start: Option<Date> = None;
        let mut positions = Vec::new();
        for h in hits {
            let field = match h.kind {
                Kind::Due(d, t) if due.is_none() && !typed.sets("due") => {
                    due = Some((d, t));
                    Field::Due
                }
                Kind::Start(d) if start.is_none() && !typed.sets("start") => {
                    start = Some(d);
                    Field::Start
                }
                Kind::Remind(at) => {
                    let v = fmt_datetime(at.date(), at.time());
                    if !c.remind.contains(&v) {
                        c.remind.push(v);
                    }
                    Field::Remind
                }
                Kind::Every(r, placed) if rule.is_none() && !typed.sets("every") => {
                    rule = Some((r, placed));
                    Field::Every
                }
                Kind::Position(pos, period) => {
                    positions.push((h.span, pos, period));
                    continue;
                }
                Kind::Priority(p) if c.p.is_none() && !typed.sets("p") => {
                    c.p = Some(p);
                    Field::Priority
                }
                Kind::Assign(a) => {
                    if !c.assign.contains(&a) {
                        c.assign.push(a);
                    }
                    Field::Assign
                }
                Kind::Target(name) if c.target.is_none() => {
                    c.target = Some(name);
                    Field::Target
                }
                // A typed `@project(key)` sets the project, so a `#Name` stays text (R-3.7.14).
                Kind::Project(name) if c.project.is_none() && !typed.sets("project") => {
                    c.project = Some(CaptureProject {
                        name,
                        key: None,
                        exists: false,
                        token: false,
                    });
                    Field::Project
                }
                Kind::TimeOnly(t) => {
                    times.push((h.span, t));
                    continue;
                }
                _ => continue,
            };
            c.chips.push(Chip {
                span: h.span,
                field,
            });
        }
        if let Some(t) = typed.first("project") {
            c.project = Some(CaptureProject {
                name: t.value.clone().unwrap_or_default(),
                key: None,
                exists: false,
                token: true,
            });
        }
        self.place_away(&mut c, &mut rule, positions);
        let from_today = self.first_due(&mut c, &mut due, &mut start, rule.as_ref(), typed);
        c.every = rule.map(|(r, _)| r.to_string());
        c.start = start.map(fmt_date);
        if let Some((span, t)) = times.into_iter().next() {
            // A time joins a due date found here, a repeat's first due date included (moved to
            // the rule's next day once the time has passed today). With no due date, a lone time
            // is today's or tomorrow's, unless a recurrence, a start date or a typed `@due`,
            // `@start` or `@every` makes that a guess: only a repeat whose first due date was
            // not found (a typed `@start`, a typed `@due`) keeps the time as text (R-3.7.5).
            let alone = c.every.is_none()
                && c.start.is_none()
                && !["due", "start", "every"].iter().any(|k| typed.sets(k));
            let placed = match (due, &from_today) {
                (Some((d, None)), Some(repeat)) => self.first_due_at(repeat, d, t),
                (Some((d, None)), None) => Some(d),
                (None, _) if alone => self.today_or_tomorrow(t),
                _ => None,
            };
            if let Some(d) = placed {
                due = Some((d, Some(t)));
                c.chips.push(Chip {
                    span,
                    field: Field::Due,
                });
                c.chips.sort_by_key(|chip| chip.span.start);
            }
        }
        c.chips.sort_by_key(|chip| chip.span.start);
        // The date found from today gives way to the list's day, with or without a time joined
        // (the list's day is a due date given, R-3.7.8; product owner's rule 2026-12-04).
        c.due_from_today = from_today.is_some() && due.is_some();
        c.due = due.map(|(d, t)| t.map_or_else(|| fmt_date(d), |t| fmt_datetime(d, t)));
        c
    }

    /// A position away from the rule places a rule that has none, as its own chip (R-3.7.7).
    fn place_away(
        &self,
        c: &mut Capture,
        rule: &mut Option<(Rule, bool)>,
        positions: Vec<(Range<usize>, Pos, Option<Period>)>,
    ) {
        let Some((r, placed)) = rule.as_mut() else {
            return;
        };
        if *placed {
            return;
        }
        if let Some((span, repeat)) = positions
            .into_iter()
            .find_map(|(span, pos, period)| Some((span, self.place(&r.repeat, pos, period)?)))
        {
            r.repeat = repeat;
            *placed = true;
            c.chips.push(Chip {
                span,
                field: Field::Every,
            });
        }
    }

    /// The first due date `first`, found from today for `repeat`, at time `t`: on a later day
    /// the rule falls on once `t` has passed today (R-3.7.5).
    fn first_due_at(&self, repeat: &Repeat, first: Date, t: Time) -> Option<Date> {
        if first != self.today || self.today_or_tomorrow(t) == Some(first) {
            return Some(first);
        }
        first
            .tomorrow()
            .ok()
            .and_then(|next| writable(first_on_or_after(repeat, next)))
    }

    /// The first due date of a repeating task without one (R-3.7.8, R-3.7.5): with a repeat
    /// (recognised or typed), "starting <date>" is the first day the rule falls on from that
    /// date, and the start chip becomes a due chip; without a starting date, every rule gets its
    /// first day from today ("daily" today, "every monday" the next Monday, today on a Monday;
    /// product owner 2026-12-04: "Every repeat should get a default first due date, unless we
    /// give it an explicit due date"). A typed `@start` without a due date makes none up before
    /// it. Returns the rule when the date was found from today.
    fn first_due(
        &self,
        c: &mut Capture,
        due: &mut Option<(Date, Option<Time>)>,
        start: &mut Option<Date>,
        rule: Option<&(Rule, bool)>,
        typed: &Typed,
    ) -> Option<Repeat> {
        if due.is_some() || typed.sets("due") {
            return None;
        }
        let typed_rule = || {
            typed
                .0
                .iter()
                .find(|t| t.key == "every")
                .and_then(|t| t.value.as_deref()?.parse::<Rule>().ok())
                .map(|r| r.repeat)
        };
        let repeat = rule.map(|(r, _)| r.repeat.clone()).or_else(typed_rule)?;
        if let Some(from) = *start {
            let first = writable(first_on_or_after(&repeat, from))?;
            *due = Some((first, None));
            *start = None;
            for chip in c.chips.iter_mut().filter(|chip| chip.field == Field::Start) {
                chip.field = Field::Due;
            }
            return None;
        }
        if typed.sets("start") {
            return None;
        }
        *due = Some((writable(first_on_or_after(&repeat, self.today))?, None));
        Some(repeat)
    }
}

/// The input without the chips, whitespace collapsed. Punctuation that followed a removed phrase
/// joins the word before it ("Call Bob tomorrow, then" gives "Call Bob, then").
fn build_title(input: &str, chips: &[Chip]) -> String {
    let spans: Vec<Range<usize>> = chips.iter().map(|c| c.span.clone()).collect();
    join_words(&title_words(input, &spans), &[]).0
}

/// The words of the input outside `removed` (sorted, disjoint byte ranges: the chips, and for
/// the saved line the typed tokens): each word's byte offset in the input, its text, and whether
/// it joins the word before it (punctuation that followed a removed phrase).
fn title_words<'a>(input: &'a str, removed: &[Range<usize>]) -> Vec<(usize, &'a str, bool)> {
    let mut pos = 0;
    let mut segments = Vec::with_capacity(removed.len() + 1);
    let mut after_chip = false;
    for span in removed {
        segments.push((pos, span.start, after_chip));
        pos = span.end;
        after_chip = true;
    }
    segments.push((pos, input.len(), after_chip));
    let mut words = Vec::new();
    for (from, to, after_chip) in segments {
        let text = &input[from..to];
        let mut first = true;
        for (i, c) in text.char_indices() {
            let starts = !c.is_whitespace()
                && text[..i]
                    .chars()
                    .next_back()
                    .is_none_or(char::is_whitespace);
            if starts {
                let end = text[i..]
                    .find(char::is_whitespace)
                    .map_or(text.len(), |e| i + e);
                let word = &text[i..end];
                words.push((
                    from + i,
                    word,
                    after_chip && first && word.starts_with(TRAILING),
                ));
                first = false;
            }
        }
    }
    words
}

/// The words joined by one space (none before a word that joins the one before it), with a `\`
/// before each word `escape` marks; also each word's byte offset in the result.
fn join_words(words: &[(usize, &str, bool)], escape: &[bool]) -> (String, Vec<usize>) {
    let mut out = String::new();
    let mut starts = Vec::with_capacity(words.len());
    for (k, (_, word, glue)) in words.iter().enumerate() {
        if !out.is_empty() && !glue {
            out.push(' ');
        }
        starts.push(out.len());
        if escape.get(k).copied().unwrap_or(false) {
            out.push('\\');
        }
        out.push_str(word);
    }
    (out, starts)
}
