// SPDX-License-Identifier: AGPL-3.0-or-later
//! The hand-written task-line parser, the canonical renderer and single-line token edits
//! (R-3.1.11 to R-3.1.16, R-3.1.26, R-3.1.27).

use std::collections::HashMap;
use std::ops::Range;

use serde::Serialize;

use super::FormatError;
use super::edit::{Edit, apply_edits};
use crate::model::{KnownKey, Span, TaskStatus, Token};

/// A task line taken apart. Token spans are relative to the start of the line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TaskLine {
    /// Leading spaces and tabs.
    pub indent: String,
    /// The list marker: `-`, `*`, `+`, or digits followed by `.` or `)`.
    pub marker: String,
    /// From the checkbox character.
    pub status: TaskStatus,
    /// The text after the checkbox with tokens removed (R-3.1.15).
    pub title: String,
    /// The tokens, in written order.
    pub tokens: Vec<Token>,
    /// The byte of the checkbox character, relative to the line.
    pub checkbox: usize,
}

fn is_blank(b: u8) -> bool {
    b == b' ' || b == b'\t'
}

fn is_key_start(b: u8) -> bool {
    b.is_ascii_alphabetic()
}

fn is_key_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

/// Whether `key` is a valid token key: an ASCII letter, then ASCII letters, digits, `_`, `-`.
#[must_use]
pub fn is_valid_key(key: &str) -> bool {
    let b = key.as_bytes();
    !b.is_empty() && is_key_start(b[0]) && b.iter().all(|&c| is_key_char(c))
}

/// Length of the UTF-8 character starting with byte `b`.
fn char_len(b: u8) -> usize {
    match b {
        0xF0..=0xFF => 4,
        0xE0..=0xEF => 3,
        0xC0..=0xDF => 2,
        _ => 1,
    }
}

/// The `)` matching the `(` at `open` that starts a token's value, nested parentheses counted
/// (R-3.1.13), or `None` when it is unclosed. Shared with capture, so its literal regions read a
/// typed token's value as the format does (R-3.7.2).
pub(crate) fn token_value_end(b: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (k, &c) in b.iter().enumerate().skip(open) {
        match c {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(k);
                }
            }
            _ => {}
        }
    }
    None
}

/// Each `(` of `b` paired with its matching `)`, nested parentheses counted, sorted by the `(`:
/// what [`token_value_end`] gives for each, found in one stack pass. A `(` left unclosed has no
/// pair. Built once per line, so a token's value end is a lookup, not a scan to its `)` for
/// every `@` (which made nested or unclosed values quadratic).
fn paren_closes(b: &[u8]) -> Vec<(usize, usize)> {
    let mut open = Vec::new();
    let mut pairs = Vec::new();
    for (k, &c) in b.iter().enumerate() {
        match c {
            b'(' => open.push(k),
            b')' => {
                if let Some(o) = open.pop() {
                    pairs.push((o, k));
                }
            }
            _ => {}
        }
    }
    pairs.sort_unstable();
    pairs
}

/// The `)` matching the `(` at `open`, from the line's [`paren_closes`].
fn close_of(closes: &[(usize, usize)], open: usize) -> Option<usize> {
    closes
        .binary_search_by_key(&open, |&(o, _)| o)
        .ok()
        .map(|at| closes[at].1)
}

/// A token found on a line, as byte ranges of the line: copying its key and value is left to
/// the caller that needs them, since read on as escaped, nested values overlap and copying each
/// is quadratic in the line's length.
struct Found {
    span: Range<usize>,
    key: Range<usize>,
    value: Option<Range<usize>>,
}

/// Parses a token starting at `at` (a `@`), if one is there (R-3.1.13). `closes` gives the
/// line's matching parentheses ([`paren_closes`]), built on first need.
fn token_at(line: &str, at: usize, closes: &mut Option<Vec<(usize, usize)>>) -> Option<Found> {
    let b = line.as_bytes();
    let mut j = at + 1;
    if j >= b.len() || !is_key_start(b[j]) {
        return None;
    }
    while j < b.len() && is_key_char(b[j]) {
        j += 1;
    }
    let key = at + 1..j;
    let mut value = None;
    if j < b.len() && b[j] == b'(' {
        let close = close_of(closes.get_or_insert_with(|| paren_closes(b)), j)?;
        value = Some(j + 1..close);
        j = close + 1;
    }
    if j < b.len() && !is_blank(b[j]) {
        return None;
    }
    Some(Found {
        span: at..j,
        key,
        value,
    })
}

/// The maximal backtick runs of `b` from `from`, by length, each list holding run starts in
/// order. Built once per line, so finding a closing run is a lookup, not a scan to the end of
/// the line for every unmatched opener (which made crafted lines quadratic).
fn backtick_runs(b: &[u8], from: usize) -> HashMap<usize, Vec<usize>> {
    let mut runs: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut k = from;
    while k < b.len() {
        if b[k] == b'`' {
            let start = k;
            while k < b.len() && b[k] == b'`' {
                k += 1;
            }
            runs.entry(k - start).or_default().push(start);
        } else {
            k += 1;
        }
    }
    runs
}

/// The byte after the first backtick run of exactly `n` backticks starting at or after `from`.
fn code_span_end(runs: &HashMap<usize, Vec<usize>>, from: usize, n: usize) -> Option<usize> {
    let starts = runs.get(&n)?;
    let at = starts.partition_point(|&s| s < from);
    starts.get(at).map(|s| s + n)
}

/// Where tokens start on the line from `body` once each one found is escaped (`\@due`), in one
/// scan. A found token's `@` is skipped as an escaped one is, so the rest of it is read as text,
/// as it would be on the line with that escape written (its value's backticks open code spans).
/// Writing `\` before a token's `@` changes nothing before it, and no backtick run, wiki link or
/// blank after it, so escaping exactly these starts leaves the line with no token: capture finds
/// the escapes its saved line needs without parsing the line again per escape (R-3.7.14).
pub(crate) fn token_starts_if_escaped(line: &str, body: usize) -> Vec<usize> {
    scan_tokens(line, body, true)
        .into_iter()
        .map(|t| t.span.start)
        .collect()
}

/// The tokens on the line from `body`, their keys and values copied out ([`scan_tokens`]).
fn tokens_of(line: &str, body: usize) -> Vec<Token> {
    scan_tokens(line, body, false)
        .into_iter()
        .map(|t| Token {
            key: line[t.key].to_owned(),
            value: t.value.map(|v| line[v].to_owned()),
            span: Span::new(t.span.start, t.span.end),
        })
        .collect()
}

/// Scans the line from `body` for tokens, skipping escapes, code spans and wiki links (R-3.1.14).
/// With `escape_found`, each token found is read on as though its `@` were escaped
/// ([`token_starts_if_escaped`]).
fn scan_tokens(line: &str, body: usize, escape_found: bool) -> Vec<Found> {
    let b = line.as_bytes();
    let mut tokens = Vec::new();
    let mut runs = None;
    let mut closes = None;
    let mut i = body;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 1 + b.get(i + 1).map_or(0, |&c| char_len(c)),
            b'`' => {
                let mut n = 0;
                while i + n < b.len() && b[i + n] == b'`' {
                    n += 1;
                }
                let runs = runs.get_or_insert_with(|| backtick_runs(b, body));
                i = code_span_end(runs, i + n, n).unwrap_or(i + n);
            }
            b'[' if b.get(i + 1) == Some(&b'[') => {
                i = super::inline::wiki_link_close(line, i + 2, b.len()).map_or(i + 2, |k| k + 2);
            }
            b'@' if i > 0 && is_blank(b[i - 1]) => {
                if let Some(found) = token_at(line, i, &mut closes) {
                    i = if escape_found { i + 1 } else { found.span.end };
                    tokens.push(found);
                } else {
                    i += 1;
                }
            }
            c => i += char_len(c),
        }
    }
    tokens
}

/// The title: the body with tokens removed, pieces trimmed and joined by one space (R-3.1.15).
fn title_of(line: &str, body: usize, tokens: &[Token]) -> String {
    let mut pieces = Vec::new();
    let mut cursor = body.min(line.len());
    for t in tokens {
        pieces.push(&line[cursor..t.span.start]);
        cursor = t.span.end;
    }
    pieces.push(&line[cursor..]);
    pieces
        .into_iter()
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Parses one line (without its terminator) as a task line, or returns `None` if it is not one
/// (R-3.1.11): optional spaces or tabs, a list marker (`-`, `*`, `+`, or 1 to 9 digits and `.`
/// or `)`), 1 to 4 spaces or one tab, a checkbox `[ ]`, `[x]`, `[X]` or `[-]`, then the end of
/// the line or a space or tab.
#[must_use]
pub fn parse_task_line(line: &str) -> Option<TaskLine> {
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() && is_blank(b[i]) {
        i += 1;
    }
    let indent_end = i;
    match b.get(i) {
        Some(b'-' | b'*' | b'+') => i += 1,
        Some(c) if c.is_ascii_digit() => {
            let start = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            if i - start > 9 || !matches!(b.get(i), Some(b'.' | b')')) {
                return None;
            }
            i += 1;
        }
        _ => return None,
    }
    let marker_end = i;
    if b.get(i) == Some(&b'\t') {
        i += 1;
    } else {
        while i < b.len() && b[i] == b' ' && i - marker_end < 4 {
            i += 1;
        }
    }
    if i == marker_end || b.get(i) != Some(&b'[') || b.get(i + 2) != Some(&b']') {
        return None;
    }
    let status = TaskStatus::from_marker(char::from(*b.get(i + 1)?))?;
    let checkbox = i + 1;
    let after = i + 3;
    let body = match b.get(after) {
        None => after,
        Some(&c) if is_blank(c) => after + 1,
        Some(_) => return None,
    };
    let tokens = tokens_of(line, body);
    let title = title_of(line, body, &tokens);
    Some(TaskLine {
        indent: line[..indent_end].to_owned(),
        marker: line[indent_end..marker_end].to_owned(),
        status,
        title,
        tokens,
        checkbox,
    })
}

/// Renders a task line in canonical form (R-3.1.26): indent, marker, `[c]` with the canonical
/// status character, the title, then the tokens in canonical order. Known tokens are sorted by
/// [`KnownKey`] rank (stable, so repeated keys keep their order); unknown tokens follow in their
/// original order. Parts are separated by one space; there is no trailing space.
#[must_use]
pub fn render_task_line(line: &TaskLine) -> String {
    let mut tokens: Vec<&Token> = line.tokens.iter().collect();
    tokens.sort_by_key(|t| t.rank());
    let mut out = format!("{}{} [{}]", line.indent, line.marker, line.status.marker());
    if !line.title.is_empty() {
        out.push(' ');
        out.push_str(&line.title);
    }
    for t in tokens {
        out.push(' ');
        out.push_str(&t.text());
    }
    out
}

/// Whether `value` can be written as a token's value (R-3.1.27): balanced parentheses, no line
/// break, backtick or `]]`.
#[must_use]
pub fn token_value_writable(value: &str) -> bool {
    check_value("x", Some(value)).is_ok()
}

fn check_value(key: &str, value: Option<&str>) -> Result<(), FormatError> {
    if !is_valid_key(key) {
        return Err(FormatError::InvalidKey(key.to_owned()));
    }
    let Some(v) = value else { return Ok(()) };
    let mut depth = 0i32;
    for c in v.chars() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth < 0 {
                    break;
                }
            }
            _ => {}
        }
    }
    let bad = depth != 0 || v.contains(['\n', '\r', '`']) || v.contains("]]");
    if bad {
        return Err(FormatError::InvalidValue(v.to_owned()));
    }
    Ok(())
}

fn token_text(key: &str, value: Option<&str>) -> String {
    match value {
        Some(v) => format!("@{key}({v})"),
        None => format!("@{key}"),
    }
}

/// The span to delete to remove a token: the token and the spaces or tabs before it.
fn removal_span(line: &str, t: &Token) -> Span {
    let b = line.as_bytes();
    let mut start = t.span.start;
    while start > 0 && is_blank(b[start - 1]) {
        start -= 1;
    }
    Span::new(start, t.span.end)
}

/// Where a new token of `rank` goes (R-3.1.27): after the last known token of a rank not above
/// it; else before the first known token ranked above it; else before the run of tokens that
/// ends the line; else at the end of the line's text.
fn insertion(line: &str, parsed: &TaskLine, rank: usize, text: &str) -> Edit {
    let known = |t: &&Token| t.known().is_some();
    if let Some(t) = parsed
        .tokens
        .iter()
        .rev()
        .filter(known)
        .find(|t| t.rank() <= rank)
    {
        return Edit::insert(t.span.end, format!(" {text}"));
    }
    if let Some(t) = parsed.tokens.iter().filter(known).find(|t| t.rank() > rank) {
        return Edit::insert(t.span.start, format!("{text} "));
    }
    let content_end = line.trim_end_matches([' ', '\t']).len();
    let mut run_start = None;
    let mut cursor = content_end;
    for t in parsed.tokens.iter().rev() {
        if t.span.end <= cursor && line[t.span.end..cursor].bytes().all(is_blank) {
            run_start = Some(t.span.start);
            cursor = t.span.start;
        } else {
            break;
        }
    }
    match run_start {
        Some(start) => Edit::insert(start, format!("{text} ")),
        None => Edit::insert(content_end, format!(" {text}")),
    }
}

/// The canonical rank of a key: its [`KnownKey::rank`], or after every known key.
fn rank_of(key: &str) -> usize {
    key.parse::<KnownKey>()
        .map_or(KnownKey::ALL.len(), KnownKey::rank)
}

fn parse_or_err(line: &str) -> Result<TaskLine, FormatError> {
    parse_task_line(line).ok_or_else(|| FormatError::NotATask(line.to_owned()))
}

/// Checks that `new_line` carries exactly `expected` for `key`, so an edit never yields a line
/// that reads back differently.
fn verify(new_line: String, key: &str, expected: &[Option<&str>]) -> Result<String, FormatError> {
    let parsed = parse_or_err(&new_line)?;
    let got: Vec<Option<&str>> = parsed
        .tokens
        .iter()
        .filter(|t| t.key == key)
        .map(|t| t.value.as_deref())
        .collect();
    if got == expected {
        Ok(new_line)
    } else {
        Err(FormatError::Unrepresentable(new_line))
    }
}

/// Sets `@key(value)` (or the flag `@key` for `None`) on a task line (R-3.1.27). The first
/// existing token with that key is rewritten in place and later ones are removed; if there is
/// none, the token is inserted at its canonical position. Every other byte of the line is
/// kept.
///
/// # Errors
/// [`FormatError::NotATask`] if the line is not a task line; [`FormatError::InvalidKey`] or
/// [`FormatError::InvalidValue`] if the token cannot be written (a value may not contain
/// unbalanced parentheses, line breaks, backticks or `]]`).
pub fn set_token_in_line(
    line: &str,
    key: &str,
    value: Option<&str>,
) -> Result<String, FormatError> {
    check_value(key, value)?;
    let parsed = parse_or_err(line)?;
    let text = token_text(key, value);
    let mut same = parsed.tokens.iter().filter(|t| t.key == key);
    let edits: Vec<Edit> = match same.next() {
        Some(first) => std::iter::once(Edit::replace(first.span, text))
            .chain(same.map(|t| Edit::delete(removal_span(line, t))))
            .collect(),
        None => {
            vec![insertion(line, &parsed, rank_of(key), &text)]
        }
    };
    let new_line = apply_edits(line, &edits)?;
    verify(new_line, key, &[value])
}

/// Adds another `@key(value)` to a task line, after the last token with the same key or at the
/// canonical position (R-3.1.27). For repeatable keys (`@remind`, `@assign`).
///
/// # Errors
/// As [`set_token_in_line`].
pub fn add_token_in_line(
    line: &str,
    key: &str,
    value: Option<&str>,
) -> Result<String, FormatError> {
    check_value(key, value)?;
    let parsed = parse_or_err(line)?;
    let text = token_text(key, value);
    let mut expected: Vec<Option<&str>> = parsed
        .tokens
        .iter()
        .filter(|t| t.key == key)
        .map(|t| t.value.as_deref())
        .collect();
    expected.push(value);
    let edit = match parsed.tokens.iter().rev().find(|t| t.key == key) {
        Some(t) => Edit::insert(t.span.end, format!(" {text}")),
        None => insertion(line, &parsed, rank_of(key), &text),
    };
    let new_line = apply_edits(line, &[edit])?;
    verify(new_line, key, &expected)
}

/// Removes every token with `key` from a task line, each with the spaces before it (R-3.1.27).
/// A line without such a token is returned unchanged.
///
/// # Errors
/// [`FormatError::NotATask`] if the line is not a task line.
pub fn remove_token_in_line(line: &str, key: &str) -> Result<String, FormatError> {
    let parsed = parse_or_err(line)?;
    let edits: Vec<Edit> = parsed
        .tokens
        .iter()
        .filter(|t| t.key == key)
        .map(|t| Edit::delete(removal_span(line, t)))
        .collect();
    let new_line = apply_edits(line, &edits)?;
    verify(new_line, key, &[])
}

/// Removes every `@key(value)` whose value, trimmed, is `value` trimmed, each with the spaces
/// before it (R-3.1.27), leaving the key's other tokens: one value of a set such as
/// `@blocked-by` (R-3.1.70). A line without such a token is returned unchanged.
///
/// # Errors
/// [`FormatError::NotATask`] if the line is not a task line.
pub fn remove_token_value_in_line(
    line: &str,
    key: &str,
    value: &str,
) -> Result<String, FormatError> {
    let parsed = parse_or_err(line)?;
    let value = value.trim();
    let gone = |t: &Token| t.key == key && t.value.as_deref().map(str::trim) == Some(value);
    let edits: Vec<Edit> = parsed
        .tokens
        .iter()
        .filter(|t| gone(t))
        .map(|t| Edit::delete(removal_span(line, t)))
        .collect();
    let expected: Vec<Option<&str>> = parsed
        .tokens
        .iter()
        .filter(|t| t.key == key && !gone(t))
        .map(|t| t.value.as_deref())
        .collect();
    let new_line = apply_edits(line, &edits)?;
    verify(new_line, key, &expected)
}

/// Sets the checkbox character of a task line; nothing else changes (R-3.1.27).
///
/// # Errors
/// [`FormatError::NotATask`] if the line is not a task line.
pub fn set_status_in_line(line: &str, status: TaskStatus) -> Result<String, FormatError> {
    let parsed = parse_or_err(line)?;
    let c = parsed.checkbox;
    let mut s = String::with_capacity(line.len());
    s.push_str(&line[..c]);
    s.push(status.marker());
    s.push_str(&line[c + 1..]);
    Ok(s)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    fn keys(line: &str) -> Vec<(String, Option<String>)> {
        parse_task_line(line)
            .unwrap()
            .tokens
            .into_iter()
            .map(|t| (t.key, t.value))
            .collect()
    }

    #[test]
    fn r_3_1_11_recognises_task_lines() {
        // R-3.1.11
        for (line, indent, marker) in [
            ("- [ ] a", "", "-"),
            ("* [x] a", "", "*"),
            ("+ [X] a", "", "+"),
            ("  - [-] a", "  ", "-"),
            ("\t- [ ] a", "\t", "-"),
            ("1. [ ] a", "", "1."),
            ("12) [ ] a", "", "12)"),
            ("-    [ ] a", "", "-"),
            ("-\t[ ] a", "", "-"),
            ("- [ ]", "", "-"),
            ("- [ ]\ta", "", "-"),
        ] {
            let t = parse_task_line(line).unwrap_or_else(|| panic!("{line}"));
            assert_eq!(
                (t.indent.as_str(), t.marker.as_str()),
                (indent, marker),
                "{line}"
            );
        }
        for line in [
            "",
            "- a",
            "-[ ] a",
            "- [] a",
            "- [y] a",
            "- [ ]a",
            "-     [ ] a",
            "1234567890. [ ] a",
            "1 [ ] a",
            "> - [ ] a",
            "a - [ ] b",
            "- [ ",
            "-",
            "- [x",
        ] {
            assert!(parse_task_line(line).is_none(), "{line:?}");
        }
    }

    #[test]
    fn r_3_1_12_status_from_checkbox() {
        // R-3.1.12
        assert_eq!(parse_task_line("- [ ] a").unwrap().status, TaskStatus::Open);
        assert_eq!(parse_task_line("- [x] a").unwrap().status, TaskStatus::Done);
        assert_eq!(parse_task_line("- [X] a").unwrap().status, TaskStatus::Done);
        assert_eq!(
            parse_task_line("- [-] a").unwrap().status,
            TaskStatus::Cancelled
        );
    }

    #[test]
    fn r_3_1_13_token_syntax() {
        // R-3.1.13
        let line = "- [ ] Draft @due(2026-11-28) @p(high) @waiting @every(month on 1) @x-y_z(a (b) c) @id(t-8f2k)";
        assert_eq!(
            keys(line),
            [
                ("due".to_owned(), Some("2026-11-28".to_owned())),
                ("p".into(), Some("high".into())),
                ("waiting".into(), None),
                ("every".into(), Some("month on 1".into())),
                ("x-y_z".into(), Some("a (b) c".into())),
                ("id".into(), Some("t-8f2k".into())),
            ]
        );
        let t = parse_task_line(line).unwrap();
        assert_eq!(&line[t.tokens[0].span.range()], "@due(2026-11-28)");
        assert_eq!(
            keys("- [ ] a @k()"),
            [("k".to_owned(), Some(String::new()))]
        );
    }

    #[test]
    fn r_3_1_14_what_is_not_a_token() {
        // R-3.1.14
        for line in [
            "- [ ] mail sam@example.com",
            "- [ ] a @due(2026",
            "- [ ] a @due(x).",
            "- [ ] a @home's",
            "- [ ] a @1x",
            "- [ ] a @",
            "- [ ] a `@due(x)`",
            "- [ ] a ``code ` @due(x)``",
            "- [ ] a [[Note @due(x)]]",
            "- [ ] a \\@due(x)",
            "- [ ] a @due(x)(y)",
            "- [ ] (@due(x))",
        ] {
            assert!(keys(line).is_empty(), "{line}");
        }
        // An unclosed code span or wiki link does not hide later tokens.
        assert_eq!(keys("- [ ] a ` b @p(high)").len(), 1);
        assert_eq!(keys("- [ ] a [[ b @p(high)").len(), 1);
        assert_eq!(keys("- [ ] é \\é @p(high)").len(), 1);
        assert_eq!(keys("- [ ] trailing \\").len(), 0);
        assert_eq!(keys("- [ ] @p(high) first").len(), 1);
    }

    #[test]
    fn r_3_1_15_title_is_text_without_tokens() {
        // R-3.1.15
        let t = parse_task_line(
            "- [ ] Draft  copy @due(2026-11-28) for [[Landing page]] #writing @p(high) ",
        )
        .unwrap();
        assert_eq!(t.title, "Draft  copy for [[Landing page]] #writing");
        assert_eq!(parse_task_line("- [ ] @p(high)").unwrap().title, "");
        assert_eq!(parse_task_line("- [ ]").unwrap().title, "");
        assert_eq!(
            parse_task_line("- [ ]   spaced   ").unwrap().title,
            "spaced"
        );
    }

    #[test]
    fn r_3_1_26_canonical_render() {
        // R-3.1.26
        let t = parse_task_line("  * [X] Plan @id(t-a1b2) @energy(low) @due(2026-12-10) @remind(2026-12-09T09:00) @zz @remind(2026-12-10T08:00) @start(2026-12-01)").unwrap();
        assert_eq!(
            render_task_line(&t),
            "  * [x] Plan @start(2026-12-01) @due(2026-12-10) @remind(2026-12-09T09:00) @remind(2026-12-10T08:00) @id(t-a1b2) @energy(low) @zz"
        );
        assert_eq!(
            render_task_line(&parse_task_line("- [ ]").unwrap()),
            "- [ ]"
        );
        assert_eq!(
            render_task_line(&parse_task_line("- [-] @p(medium)").unwrap()),
            "- [-] @p(medium)"
        );
    }

    #[test]
    fn r_3_1_27_set_token_in_place_or_canonical_position() {
        // R-3.1.27
        // Replace in place, keep everything else, drop later duplicates.
        assert_eq!(
            set_token_in_line(
                "- [ ] A @due(1)  B @due(2) @p(high)",
                "due",
                Some("2026-11-28")
            )
            .unwrap(),
            "- [ ] A @due(2026-11-28)  B @p(high)"
        );
        // Insert after the last known token ranked at or before it.
        assert_eq!(
            set_token_in_line("- [ ] A @start(2026-12-01) @id(t-a1b2)", "p", Some("high")).unwrap(),
            "- [ ] A @start(2026-12-01) @p(high) @id(t-a1b2)"
        );
        // Insert before the first known token ranked after it.
        assert_eq!(
            set_token_in_line(
                "- [ ] A @p(medium) @id(t-a1b2)",
                "start",
                Some("2026-12-01")
            )
            .unwrap(),
            "- [ ] A @start(2026-12-01) @p(medium) @id(t-a1b2)"
        );
        // Only unknown tokens: insert before the trailing run of tokens.
        assert_eq!(
            set_token_in_line("- [ ] A @energy(low) @zz ", "due", Some("2026-11-28")).unwrap(),
            "- [ ] A @due(2026-11-28) @energy(low) @zz "
        );
        // Unknown tokens mid-title are not a trailing run.
        assert_eq!(
            set_token_in_line("- [ ] A @zz B", "due", Some("2026-11-28")).unwrap(),
            "- [ ] A @zz B @due(2026-11-28)"
        );
        // No tokens: append at the end of the text.
        assert_eq!(
            set_token_in_line("- [ ] A\t", "p", Some("high")).unwrap(),
            "- [ ] A @p(high)\t"
        );
        assert_eq!(
            set_token_in_line("- [ ]", "p", Some("high")).unwrap(),
            "- [ ] @p(high)"
        );
        // Unknown key goes after the known ones.
        assert_eq!(
            set_token_in_line("- [ ] A @id(t-a1b2)", "energy", Some("low")).unwrap(),
            "- [ ] A @id(t-a1b2) @energy(low)"
        );
        // Flags.
        assert_eq!(
            set_token_in_line("- [ ] A @w(x)", "w", None).unwrap(),
            "- [ ] A @w"
        );
    }

    #[test]
    fn r_3_1_27_rejects_unwritable_tokens() {
        // R-3.1.27
        assert!(matches!(
            set_token_in_line("- a", "p", Some("high")),
            Err(FormatError::NotATask(_))
        ));
        for key in ["", "1a", "a b", "é", "a(b"] {
            assert!(
                matches!(
                    set_token_in_line("- [ ] a", key, None),
                    Err(FormatError::InvalidKey(_))
                ),
                "{key}"
            );
        }
        for v in ["a)", "(a", "a\nb", "`x`", "]]", ")("] {
            assert!(
                matches!(
                    set_token_in_line("- [ ] a", "k", Some(v)),
                    Err(FormatError::InvalidValue(_))
                ),
                "{v}"
            );
        }
        assert!(add_token_in_line("- a", "k", None).is_err());
        assert!(add_token_in_line("- [ ] a", "k", Some(")")).is_err());
        assert!(remove_token_in_line("- a", "k").is_err());
        assert!(set_status_in_line("- a", TaskStatus::Done).is_err());
    }

    #[test]
    fn r_3_1_27_set_token_refuses_to_write_a_line_that_reads_back_differently() {
        // R-3.1.27
        // An unclosed backtick in the title does not hide the new token.
        assert_eq!(
            set_token_in_line("- [ ] a `b", "p", Some("high")).unwrap(),
            "- [ ] a `b @p(high)"
        );
        // A title ending in an escape still gets a visible token.
        assert_eq!(
            set_token_in_line("- [ ] a \\", "p", Some("high")).unwrap(),
            "- [ ] a \\ @p(high)"
        );
        let err = verify("- [ ] a".into(), "p", &[Some("1")]).unwrap_err();
        assert!(matches!(err, FormatError::Unrepresentable(_)));
    }

    #[test]
    fn r_3_1_70_removing_one_value_of_a_set_keeps_the_others() {
        // R-3.1.70, R-3.1.27: one `@blocked-by` value goes (each copy of it, trimmed), the
        // rest of the line stays byte for byte.
        let line =
            "- [ ] A @blocked-by(t-1a1a)  @blocked-by( t-2b2b ) @blocked-by(t-1a1a) @id(t-9z9z)";
        assert_eq!(
            remove_token_value_in_line(line, "blocked-by", "t-1a1a").unwrap(),
            "- [ ] A  @blocked-by( t-2b2b ) @id(t-9z9z)"
        );
        assert_eq!(
            remove_token_value_in_line(line, "blocked-by", "t-2b2b").unwrap(),
            "- [ ] A @blocked-by(t-1a1a) @blocked-by(t-1a1a) @id(t-9z9z)"
        );
        assert_eq!(
            remove_token_value_in_line(line, "blocked-by", "t-none").unwrap(),
            line
        );
        assert!(remove_token_value_in_line("- a", "blocked-by", "t-1a1a").is_err());
    }

    #[test]
    fn r_3_1_27_add_remove_and_status() {
        // R-3.1.27
        assert_eq!(
            add_token_in_line(
                "- [ ] A @remind(2026-11-28T09:00) @id(t-a1b2)",
                "remind",
                Some("2026-11-28T10:00")
            )
            .unwrap(),
            "- [ ] A @remind(2026-11-28T09:00) @remind(2026-11-28T10:00) @id(t-a1b2)"
        );
        assert_eq!(
            add_token_in_line("- [ ] A @id(t-a1b2)", "assign", Some("sam")).unwrap(),
            "- [ ] A @assign(sam) @id(t-a1b2)"
        );
        assert_eq!(
            remove_token_in_line("- [ ] @p(high) A @assign(a) B @assign(b)", "assign").unwrap(),
            "- [ ] @p(high) A B"
        );
        assert_eq!(
            remove_token_in_line("- [ ] @p(high) A", "p").unwrap(),
            "- [ ] A"
        );
        assert_eq!(remove_token_in_line("- [ ] A", "p").unwrap(), "- [ ] A");
        assert_eq!(
            set_status_in_line("  1. [ ] A @p(high)", TaskStatus::Done).unwrap(),
            "  1. [x] A @p(high)"
        );
        assert_eq!(
            set_status_in_line("- [X] é", TaskStatus::Cancelled).unwrap(),
            "- [-] é"
        );
        assert!(is_valid_key("a-b_1") && !is_valid_key("-a"));
    }

    proptest::proptest! {
        // The one-pass pairing gives every `(` the same `)` as scanning from it does.
        #[test]
        fn paren_closes_match_token_value_end(text in "[()a@ ]{0,40}") {
            let b = text.as_bytes();
            let closes = paren_closes(b);
            for (k, &c) in b.iter().enumerate() {
                if c == b'(' {
                    proptest::prop_assert_eq!(close_of(&closes, k), token_value_end(b, k));
                }
            }
        }
    }

    #[test]
    fn r_3_1_25_nested_and_unclosed_token_values_parse_in_linear_time() {
        // Review finding vault-core-capture (performance): each `@` scanned on to its value's
        // `)`, so nested or unclosed values made a line quadratic.
        let n = 50_000;
        let nested = format!("- [ ] x {}{}", "@a(]] ".repeat(n), ") ".repeat(n));
        let unclosed = format!("- [ ] x {}", "@a( ".repeat(n));
        for line in [&nested, &unclosed] {
            let started = std::time::Instant::now();
            let tokens = parse_task_line(line).unwrap().tokens.len();
            let escaped = token_starts_if_escaped(line, 8).len();
            assert!(
                started.elapsed() < std::time::Duration::from_secs(5),
                "took {:?}",
                started.elapsed()
            );
            assert_eq!(
                (tokens, escaped),
                if line == &nested { (1, n) } else { (0, 0) }
            );
        }
    }

    #[test]
    fn r_3_1_25_escaping_nested_tokens_copies_no_values() {
        // Read on as escaped, every nested `@a(` is a token whose value runs to its own `)`, so
        // copying each value made the escape scan quadratic in bytes copied.
        let n = 100_000;
        let nested = format!("- [ ] x {}{}", "@a(]] ".repeat(n), ") ".repeat(n));
        let started = std::time::Instant::now();
        let escaped = token_starts_if_escaped(&nested, 8).len();
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "took {:?}",
            started.elapsed()
        );
        assert_eq!(escaped, n);
    }
}
