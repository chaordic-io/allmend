// SPDX-License-Identifier: AGPL-3.0-or-later
//! The query parser: a `query` block's text (or a search-bar line) to a [`Query`].
//!
//! Lines starting with `sort:` or `group:` are view parameters (R-3.2.17); every other line is
//! filter text. A newline between filter lines acts as whitespace (AND); quotes and `[[links]]` end
//! at the end of their line.

use std::ops::Range;

use jiff::civil::Date;

use super::ast::{
    Assignee, Comparison, DateAnchor, DateField, DateSpec, Expr, FieldValue, Group, ProjectSpec,
    Query, STATUS_NAMES, SortKey, StatusSpec, Term,
};
use super::error::{ErrorKind, ParseError};
use crate::model::{Estimate, Priority, Tag};

/// How deeply parentheses and `-` may nest. Deeper input is rejected, so that hostile input cannot
/// exhaust the stack.
pub const MAX_DEPTH: usize = 64;

/// Parses a query: filter lines plus optional `sort:` and `group:` lines.
///
/// # Errors
/// A [`ParseError`] with the byte span of the offending text and its message key.
pub fn parse(text: &str) -> Result<Query, ParseError> {
    parse_marking_bare(text).map(|(query, _)| query)
}

/// [`parse`], and for each text term in source order (the filter's terms in pre-order), whether
/// it was typed bare (`true`) or as a `"quoted phrase"` (`false`). Ranked
/// search reads a bare `follow-u` as words, the last one a prefix, and only quotes as a phrase
/// (R-3.2.29).
pub(crate) fn parse_marking_bare(text: &str) -> Result<(Query, Vec<bool>), ParseError> {
    let mut tokens = Vec::new();
    let mut sort: Option<Vec<SortKey>> = None;
    let mut group: Option<Group> = None;
    let mut line_start = 0;
    for raw in text.split('\n') {
        let line_end = line_start + raw.strip_suffix('\r').unwrap_or(raw).len();
        let line = &text[line_start..line_end];
        let indent = line.len() - line.trim_start().len();
        let body = line_start + indent;
        let trimmed = &text[body..line_end];
        if let Some(rest) = trimmed.strip_prefix("sort:") {
            if sort.is_some() {
                return Err(ParseError::new(
                    ErrorKind::DuplicateParameter,
                    body..line_end,
                ));
            }
            sort = Some(sort_line(rest, body + "sort:".len())?);
        } else if let Some(rest) = trimmed.strip_prefix("group:") {
            if group.is_some() {
                return Err(ParseError::new(
                    ErrorKind::DuplicateParameter,
                    body..line_end,
                ));
            }
            group = Some(group_line(rest, body + "group:".len())?);
        } else {
            lex_line(text, line_start..line_end, &mut tokens)?;
        }
        line_start += raw.len() + 1;
    }
    let mut parser = Parser {
        src: text,
        tokens: &tokens,
        pos: 0,
        depth: 0,
        bare: Vec::new(),
    };
    let filter = if tokens.is_empty() {
        None
    } else {
        let expr = parser.or()?;
        if let Some(tok) = parser.peek() {
            return Err(ParseError::new(
                ErrorKind::UnexpectedParen,
                tok.span.clone(),
            ));
        }
        Some(expr)
    };
    Ok((
        Query {
            filter,
            sort: sort.unwrap_or_default(),
            group,
        },
        parser.bare,
    ))
}

fn sort_line(rest: &str, offset: usize) -> Result<Vec<SortKey>, ParseError> {
    let mut keys = Vec::new();
    let mut at = offset;
    for item in rest.split(',') {
        let lead = item.len() - item.trim_start().len();
        let name = item.trim();
        let span = at + lead..at + lead + name.len();
        let key = SortKey::ALL
            .iter()
            .find(|(_, s)| *s == name)
            .map(|(k, _)| *k);
        match key {
            Some(k) if !keys.contains(&k) => keys.push(k),
            _ => return Err(ParseError::new(ErrorKind::InvalidSort, span)),
        }
        at += item.len() + 1;
    }
    Ok(keys)
}

fn group_line(rest: &str, offset: usize) -> Result<Group, ParseError> {
    let lead = rest.len() - rest.trim_start().len();
    let name = rest.trim();
    Group::ALL
        .iter()
        .find(|(_, s)| *s == name)
        .map(|(g, _)| *g)
        .ok_or_else(|| {
            ParseError::new(
                ErrorKind::InvalidGroup,
                offset + lead..offset + lead + name.len(),
            )
        })
}

// ---------------------------------------------------------------------------------------------
// Lexer

#[derive(Debug)]
struct Token {
    kind: TokenKind,
    span: Range<usize>,
}

#[derive(Debug)]
enum TokenKind {
    LParen,
    RParen,
    Minus,
    Word(Vec<Segment>),
}

/// A piece of a word. Spans are absolute byte offsets into the query text.
#[derive(Debug)]
enum Segment {
    /// Unquoted text.
    Plain(Range<usize>),
    /// `"…"`, with its escapes decoded.
    Quoted(String),
    /// `[[…]]`; the range is the text between the brackets.
    Wiki(Range<usize>),
}

fn lex_line(src: &str, line: Range<usize>, out: &mut Vec<Token>) -> Result<(), ParseError> {
    let end = line.end;
    let mut i = line.start;
    while i < end {
        let Some(c) = src[i..end].chars().next() else {
            break;
        };
        if c.is_whitespace() {
            i += c.len_utf8();
            continue;
        }
        let start = i;
        match c {
            '(' => {
                out.push(Token {
                    kind: TokenKind::LParen,
                    span: i..i + 1,
                });
                i += 1;
            }
            ')' => {
                out.push(Token {
                    kind: TokenKind::RParen,
                    span: i..i + 1,
                });
                i += 1;
            }
            '-' => {
                match src[i + 1..end].chars().next() {
                    Some(next) if !next.is_whitespace() => {}
                    _ => return Err(ParseError::new(ErrorKind::MissingOperand, i..i + 1)),
                }
                out.push(Token {
                    kind: TokenKind::Minus,
                    span: i..i + 1,
                });
                i += 1;
            }
            _ => {
                let (segments, next) = lex_word(src, i, end)?;
                out.push(Token {
                    kind: TokenKind::Word(segments),
                    span: start..next,
                });
                i = next;
            }
        }
    }
    Ok(())
}

/// Lexes one word starting at `i`; returns its segments and the offset after it.
fn lex_word(src: &str, mut i: usize, end: usize) -> Result<(Vec<Segment>, usize), ParseError> {
    let mut segments = Vec::new();
    let mut plain_start: Option<usize> = None;
    let flush = |segments: &mut Vec<Segment>, plain_start: &mut Option<usize>, at: usize| {
        if let Some(s) = plain_start.take() {
            segments.push(Segment::Plain(s..at));
        }
    };
    while i < end {
        let rest = &src[i..end];
        let Some(c) = rest.chars().next() else { break };
        if c.is_whitespace() || c == '(' || c == ')' {
            break;
        }
        if c == '"' {
            flush(&mut segments, &mut plain_start, i);
            let (text, next) = lex_quoted(src, i, end)?;
            segments.push(Segment::Quoted(text));
            i = next;
        } else if let Some(inner) = rest.strip_prefix("[[") {
            flush(&mut segments, &mut plain_start, i);
            let Some(close) = inner.find("]]") else {
                return Err(ParseError::new(ErrorKind::UnterminatedLink, i..end));
            };
            segments.push(Segment::Wiki(i + 2..i + 2 + close));
            i += 2 + close + 2;
        } else {
            plain_start.get_or_insert(i);
            i += c.len_utf8();
        }
    }
    flush(&mut segments, &mut plain_start, i);
    Ok((segments, i))
}

/// Lexes `"…"` starting at the quote at `start`. `\"` and `\\` are escapes; any other backslash
/// is literal.
fn lex_quoted(src: &str, start: usize, end: usize) -> Result<(String, usize), ParseError> {
    let mut text = String::new();
    let mut chars = src[start + 1..end].char_indices();
    while let Some((off, c)) = chars.next() {
        match c {
            '"' => return Ok((text, start + 1 + off + 1)),
            '\\' => match src[start + 1 + off + 1..end].chars().next() {
                Some(e @ ('"' | '\\')) => {
                    text.push(e);
                    chars.next();
                }
                _ => text.push('\\'),
            },
            _ => text.push(c),
        }
    }
    Err(ParseError::new(ErrorKind::UnterminatedQuote, start..end))
}

// ---------------------------------------------------------------------------------------------
// Parser

struct Parser<'a> {
    src: &'a str,
    tokens: &'a [Token],
    pos: usize,
    depth: usize,
    /// Per text term in source order, whether it was typed bare (see [`parse_marking_bare`]).
    bare: Vec<bool>,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn is_or(&self, tok: &Token) -> bool {
        matches!(&tok.kind, TokenKind::Word(segs)
            if matches!(segs.as_slice(), [Segment::Plain(r)] if &self.src[r.clone()] == "or"))
    }

    /// The span to blame when a term is missing: the current token, or the end of the input.
    fn here(&self) -> Range<usize> {
        self.peek()
            .map_or(self.src.len()..self.src.len(), |t| t.span.clone())
    }

    fn descend(&mut self, span: Range<usize>) -> Result<(), ParseError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(ParseError::new(ErrorKind::TooDeep, span));
        }
        Ok(())
    }

    /// `and ("or" and)*`
    fn or(&mut self) -> Result<Expr, ParseError> {
        let mut operands = vec![self.and()?];
        while let Some(tok) = self.peek() {
            if !self.is_or(tok) {
                break;
            }
            self.pos += 1;
            operands.push(self.and()?);
        }
        Ok(if operands.len() == 1 {
            operands.remove(0)
        } else {
            Expr::Or(operands)
        })
    }

    /// `unary+`, up to `or`, `)` or the end.
    fn and(&mut self) -> Result<Expr, ParseError> {
        let mut operands = Vec::new();
        while let Some(tok) = self.peek() {
            if self.is_or(tok) || matches!(tok.kind, TokenKind::RParen) {
                break;
            }
            operands.push(self.unary()?);
        }
        match operands.len() {
            0 if self.depth == 0
                && self
                    .peek()
                    .is_some_and(|t| matches!(t.kind, TokenKind::RParen)) =>
            {
                Err(ParseError::new(ErrorKind::UnexpectedParen, self.here()))
            }
            0 => Err(ParseError::new(ErrorKind::MissingOperand, self.here())),
            1 => Ok(operands.remove(0)),
            _ => Ok(Expr::And(operands)),
        }
    }

    fn unary(&mut self) -> Result<Expr, ParseError> {
        let tokens = self.tokens;
        let Some(tok) = tokens.get(self.pos) else {
            return Err(ParseError::new(ErrorKind::MissingOperand, self.here()));
        };
        let span = tok.span.clone();
        match &tok.kind {
            TokenKind::Minus => {
                self.pos += 1;
                if self
                    .peek()
                    .is_none_or(|t| self.is_or(t) || matches!(t.kind, TokenKind::RParen))
                {
                    return Err(ParseError::new(ErrorKind::MissingOperand, span));
                }
                self.descend(span)?;
                let inner = self.unary()?;
                self.depth -= 1;
                Ok(Expr::Not(Box::new(inner)))
            }
            TokenKind::LParen => {
                self.pos += 1;
                if let Some(t) = self.peek()
                    && matches!(t.kind, TokenKind::RParen)
                {
                    return Err(ParseError::new(
                        ErrorKind::EmptyGroup,
                        span.start..t.span.end,
                    ));
                }
                self.descend(span.clone())?;
                let inner = self.or()?;
                self.depth -= 1;
                match self.peek() {
                    Some(t) if matches!(t.kind, TokenKind::RParen) => {
                        self.pos += 1;
                        Ok(inner)
                    }
                    _ => Err(ParseError::new(ErrorKind::UnclosedParen, span)),
                }
            }
            TokenKind::RParen => Err(ParseError::new(ErrorKind::UnexpectedParen, span)),
            TokenKind::Word(segments) => {
                self.pos += 1;
                let t = term(self.src, segments, span)?;
                if matches!(t, Term::Text(_)) {
                    self.bare
                        .push(!segments.iter().any(|s| matches!(s, Segment::Quoted(_))));
                }
                Ok(Expr::Term(t))
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Terms

/// A key's value: its text, and whether it was quoted (or a `[[link]]`), which makes it literal
/// (R-3.2.2: never a keyword such as `none` or `me`).
struct Value {
    text: String,
    literal: bool,
    span: Range<usize>,
}

fn term(src: &str, segments: &[Segment], span: Range<usize>) -> Result<Term, ParseError> {
    let err = |kind| ParseError::new(kind, span.clone());
    let first = match segments.first() {
        Some(Segment::Plain(r)) => r.clone(),
        _ => return text_term(src, segments, span.clone()),
    };
    let head = &src[first.clone()];
    if let Some(tag) = head.strip_prefix('#') {
        if segments.len() > 1 || !is_valid_tag(tag) {
            return Err(err(ErrorKind::InvalidTag));
        }
        return Ok(Term::Tag(tag.to_owned()));
    }
    let Some(colon) = head.find(':').filter(|&c| is_key_name(&head[..c])) else {
        return text_term(src, segments, span);
    };
    let key = &head[..colon];
    let key_span = first.start..first.start + colon;
    let rest_start = first.start + colon + 1;
    if key == "field" {
        return field_term(src, first.end, rest_start, &segments[1..], span);
    }
    let value = value(src, rest_start..first.end, &segments[1..], span.end)?;
    let plain = |s: &str| !value.literal && value.text == s;
    let verr = |kind| ParseError::new(kind, value.span.clone());
    Ok(match key {
        "is" if value.text == "blocked" => Term::Blocked,
        "is" => Term::Status(
            STATUS_NAMES
                .iter()
                .find(|(_, s)| *s == value.text)
                .map(|(st, _)| *st)
                .ok_or_else(|| verr(ErrorKind::InvalidStatus))?,
        ),
        "due" | "start" | "done" => {
            let field = DateField::ALL
                .iter()
                .find(|(_, s)| *s == key)
                .map_or(DateField::Due, |f| f.0);
            if value.literal {
                return Err(verr(ErrorKind::InvalidDate));
            }
            Term::Date {
                field,
                spec: date_spec(&value.text, field).map_err(verr)?,
            }
        }
        "p" => {
            let (op, rest) = comparison(&value.text);
            let p = rest
                .parse::<Priority>()
                .map_err(|()| verr(ErrorKind::InvalidPriority))?;
            if value.literal {
                return Err(verr(ErrorKind::InvalidPriority));
            }
            Term::Priority { op, value: p }
        }
        "status" if plain("none") => Term::StatusName(StatusSpec::None),
        "status" if value.text.trim().is_empty() => return Err(verr(ErrorKind::MissingValue)),
        "status" => Term::StatusName(StatusSpec::Named(value.text.trim().to_owned())),
        "in" => Term::In(value.text),
        "note" => Term::Note(value.text),
        "vault" => Term::Vault(value.text),
        "links" => Term::Links(value.text),
        "procedure" => Term::Procedure(value.text),
        "project" if plain("none") => Term::Project(ProjectSpec::None),
        "project" => Term::Project(ProjectSpec::Named(value.text)),
        "assign" if plain("me") => Term::Assign(Assignee::Me),
        "assign" if plain("none") => Term::Assign(Assignee::None),
        "assign" => Term::Assign(Assignee::Handle(value.text)),
        "has" if is_field_name(&value.text) => Term::Has(value.text),
        "has" => return Err(verr(ErrorKind::InvalidFieldName)),
        "sort" | "group" => return Err(ParseError::new(ErrorKind::ParameterNotOnOwnLine, span)),
        _ => return Err(ParseError::new(ErrorKind::UnknownKey, key_span)),
    })
}

/// A bare word or a quoted phrase.
fn text_term(src: &str, segments: &[Segment], span: Range<usize>) -> Result<Term, ParseError> {
    match segments {
        [Segment::Quoted(t)] if t.is_empty() => Err(ParseError::new(ErrorKind::EmptyPhrase, span)),
        [Segment::Quoted(t)] => Ok(Term::Text(t.clone())),
        _ if segments.iter().any(|s| matches!(s, Segment::Quoted(_))) => {
            Err(ParseError::new(ErrorKind::MixedQuoting, span))
        }
        _ => Ok(Term::Text(src[span].to_owned())),
    }
}

/// The value after `key:`: the rest of the first plain segment plus the following segments.
fn value(
    src: &str,
    plain_rest: Range<usize>,
    more: &[Segment],
    word_end: usize,
) -> Result<Value, ParseError> {
    let span = plain_rest.start..word_end;
    let value = match more {
        [] => Value {
            text: src[plain_rest].to_owned(),
            literal: false,
            span: span.clone(),
        },
        [Segment::Quoted(t)] if plain_rest.is_empty() => Value {
            text: t.clone(),
            literal: true,
            span: span.clone(),
        },
        [Segment::Wiki(r)] if plain_rest.is_empty() => Value {
            text: src[r.clone()].to_owned(),
            literal: true,
            span: span.clone(),
        },
        _ if more.iter().any(|s| matches!(s, Segment::Quoted(_))) => {
            return Err(ParseError::new(ErrorKind::MixedQuoting, span));
        }
        _ => Value {
            text: src[span.clone()].to_owned(),
            literal: false,
            span: span.clone(),
        },
    };
    if value.text.is_empty() {
        return Err(ParseError::new(ErrorKind::MissingValue, span));
    }
    Ok(value)
}

fn field_term(
    src: &str,
    plain_end: usize,
    rest_start: usize,
    more: &[Segment],
    span: Range<usize>,
) -> Result<Term, ParseError> {
    let plain = &src[rest_start..plain_end];
    let name_len = plain.find(['<', '>', '=']).unwrap_or(plain.len());
    let name = &plain[..name_len];
    if !is_field_name(name) {
        return Err(ParseError::new(
            ErrorKind::InvalidFieldName,
            rest_start..rest_start + name_len,
        ));
    }
    let after_name = &plain[name_len..];
    if after_name.is_empty() {
        return Err(ParseError::new(ErrorKind::MissingOperator, span));
    }
    let (op, after_op) = comparison(after_name);
    let value_start = plain_end - after_op.len();
    let value = value(src, value_start..plain_end, more, span.end)?;
    let typed = if value.literal {
        FieldValue::Text(value.text)
    } else {
        field_value(value.text)
    };
    if matches!(typed, FieldValue::Text(_)) && op != Comparison::Eq {
        return Err(ParseError::new(ErrorKind::OrderingOnText, value.span));
    }
    Ok(Term::Field {
        name: name.to_owned(),
        op,
        value: typed,
    })
}

/// Types an unquoted `field:` value: an ISO date, an integer, a duration, else text.
pub(crate) fn field_value(text: String) -> FieldValue {
    if let Some(d) = iso_date(&text) {
        FieldValue::Date(d)
    } else if let Some(n) = integer(&text) {
        FieldValue::Number(n)
    } else if let Ok(e) = text.parse::<Estimate>() {
        FieldValue::Duration(e)
    } else {
        FieldValue::Text(text)
    }
}

/// Splits a leading comparison operator off; no operator means `Eq`.
fn comparison(text: &str) -> (Comparison, &str) {
    for (prefix, op) in [
        ("<=", Comparison::Le),
        (">=", Comparison::Ge),
        ("<", Comparison::Lt),
        (">", Comparison::Gt),
        ("=", Comparison::Eq),
    ] {
        if let Some(rest) = text.strip_prefix(prefix) {
            return (op, rest);
        }
    }
    (Comparison::Eq, text)
}

fn date_spec(text: &str, field: DateField) -> Result<DateSpec, ErrorKind> {
    match text {
        "none" => return Ok(DateSpec::None),
        "overdue" if field == DateField::Due => return Ok(DateSpec::Overdue),
        "overdue" => return Err(ErrorKind::OverdueNotDue),
        "this-week" => return Ok(DateSpec::ThisWeek),
        _ => {}
    }
    for (prefix, make) in [
        ("next", DateSpec::Next as fn(u32) -> DateSpec),
        ("last", DateSpec::Last),
    ] {
        if let Some(n) = text.strip_prefix(prefix).and_then(|r| r.strip_suffix('d')) {
            return day_count(n).map(make).ok_or(ErrorKind::InvalidDate);
        }
    }
    let (op, rest) = comparison(text);
    let anchor = match rest {
        "today" => DateAnchor::Today,
        "tomorrow" => DateAnchor::Tomorrow,
        "yesterday" => DateAnchor::Yesterday,
        _ => DateAnchor::Date(iso_date(rest).ok_or(ErrorKind::InvalidDate)?),
    };
    Ok(DateSpec::Compare { op, anchor })
}

/// `N` in `nextNd` / `lastNd`: ASCII digits, at least 1, fitting a `u32`.
fn day_count(text: &str) -> Option<u32> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok().filter(|&n| n > 0)
}

/// `YYYY-MM-DD` exactly (four-digit year), and a real calendar day.
pub(crate) fn iso_date(text: &str) -> Option<Date> {
    let b = text.as_bytes();
    let shape = b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && [0, 1, 2, 3, 5, 6, 8, 9]
            .iter()
            .all(|&i| b[i].is_ascii_digit());
    if !shape {
        return None;
    }
    let year = text[0..4].parse().ok()?;
    let month = text[5..7].parse().ok()?;
    let day = text[8..10].parse().ok()?;
    Date::new(year, month, day).ok()
}

/// `-?[0-9]+` fitting an `i64`.
pub(crate) fn integer(text: &str) -> Option<i64> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// A key before `:`: an ASCII letter, then ASCII letters, digits, `_` or `-`.
fn is_key_name(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// A token key in `has:` and `field:`: one or more ASCII letters, digits, `_` or `-`.
pub(crate) fn is_field_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// A tag after `#` (R-3.2.8): a valid tag name of the format (R-3.1.21).
pub(crate) fn is_valid_tag(tag: &str) -> bool {
    !tag.starts_with('#') && Tag::new(tag).is_ok()
}

/// Whether a bare word would lex as a `key:` term.
pub(crate) fn looks_like_key(s: &str) -> bool {
    s.find(':').is_some_and(|c| is_key_name(&s[..c]))
}
