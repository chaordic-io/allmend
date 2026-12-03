// SPDX-License-Identifier: AGPL-3.0-or-later
//! Parse errors: a byte span and a message key the UI localises (R-3.2.18).

use serde::{Deserialize, Serialize};

/// Why a query does not parse, and where.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{} at bytes {}..{}", .kind.english(), .start, .end)]
pub struct ParseError {
    /// What is wrong.
    pub kind: ErrorKind,
    /// The first byte of the offending text in the query.
    pub start: usize,
    /// One past its last byte (`start == end` at the end of the input).
    pub end: usize,
}

impl ParseError {
    pub(crate) fn new(kind: ErrorKind, span: std::ops::Range<usize>) -> Self {
        Self {
            kind,
            start: span.start,
            end: span.end,
        }
    }

    /// The message key for the UI's catalogue, such as `query.unknown_key`.
    #[must_use]
    pub fn key(&self) -> &'static str {
        self.kind.key()
    }
}

/// The kinds of parse error. Each has a stable message key ([`ErrorKind::key`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// A `"` with no closing `"` on the same line.
    UnterminatedQuote,
    /// A `[[` with no closing `]]` on the same line.
    UnterminatedLink,
    /// A `(` with no matching `)`.
    UnclosedParen,
    /// A `)` with no matching `(`.
    UnexpectedParen,
    /// `()`.
    EmptyGroup,
    /// `or` with nothing on one side, or `-` with nothing after it.
    MissingOperand,
    /// `""`.
    EmptyPhrase,
    /// A quoted part mixed with other text in one word (`ab"cd"`).
    MixedQuoting,
    /// `foo:` where `foo` is not a known key.
    UnknownKey,
    /// A key with no value (`due:`).
    MissingValue,
    /// An `is:` value other than `open`, `done`, `cancelled`.
    InvalidStatus,
    /// A date term's value is not a date form (R-3.2.6).
    InvalidDate,
    /// `overdue` on `start:` or `done:`.
    OverdueNotDue,
    /// A priority other than `high`, `medium` or `low` (R-3.2.7).
    InvalidPriority,
    /// `#` with no tag, or a tag with characters a tag cannot hold.
    InvalidTag,
    /// A `has:` or `field:` name that is empty or not a token key.
    InvalidFieldName,
    /// `field:<name>` without `=`, `<`, `<=`, `>` or `>=`.
    MissingOperator,
    /// `<`, `<=`, `>` or `>=` with a text value.
    OrderingOnText,
    /// A `sort:` line with an unknown, missing or repeated key.
    InvalidSort,
    /// A `group:` line with an unknown or missing value.
    InvalidGroup,
    /// A second `sort:` or `group:` line.
    DuplicateParameter,
    /// `sort:` or `group:` inside a filter line instead of on a line of its own.
    ParameterNotOnOwnLine,
    /// Parentheses or `-` nested deeper than the parser allows.
    TooDeep,
}

impl ErrorKind {
    /// The stable message key, `query.<snake_case kind>`.
    #[must_use]
    pub fn key(self) -> &'static str {
        self.texts().0
    }

    /// The English message, for logs, the CLI and `Display`.
    #[must_use]
    pub fn english(self) -> &'static str {
        self.texts().1
    }

    fn texts(self) -> (&'static str, &'static str) {
        match self {
            Self::UnterminatedQuote => ("query.unterminated_quote", "the quote is not closed"),
            Self::UnterminatedLink => ("query.unterminated_link", "the [[link]] is not closed"),
            Self::UnclosedParen => ("query.unclosed_paren", "the parenthesis is not closed"),
            Self::UnexpectedParen => ("query.unexpected_paren", "this parenthesis closes nothing"),
            Self::EmptyGroup => ("query.empty_group", "the parentheses are empty"),
            Self::MissingOperand => ("query.missing_operand", "a term is missing here"),
            Self::EmptyPhrase => ("query.empty_phrase", "the quoted phrase is empty"),
            Self::MixedQuoting => (
                "query.mixed_quoting",
                "quote the whole value, not part of a word",
            ),
            Self::UnknownKey => ("query.unknown_key", "unknown filter key"),
            Self::MissingValue => ("query.missing_value", "the filter has no value"),
            Self::InvalidStatus => (
                "query.invalid_status",
                "`is:` takes open, done, cancelled or blocked, and `status:` a status name",
            ),
            Self::InvalidDate => ("query.invalid_date", "not a date or date range"),
            Self::OverdueNotDue => ("query.overdue_not_due", "overdue only applies to due:"),
            Self::InvalidPriority => (
                "query.invalid_priority",
                "the priority must be high, medium or low",
            ),
            Self::InvalidTag => ("query.invalid_tag", "not a valid tag"),
            Self::InvalidFieldName => ("query.invalid_field_name", "not a valid field name"),
            Self::MissingOperator => (
                "query.missing_operator",
                "the field needs =, <, <=, > or >=",
            ),
            Self::OrderingOnText => (
                "query.ordering_on_text",
                "text values can only be compared with =",
            ),
            Self::InvalidSort => ("query.invalid_sort", "not a valid sort key"),
            Self::InvalidGroup => (
                "query.invalid_group",
                "group must be project, due, done, status or none",
            ),
            Self::DuplicateParameter => {
                ("query.duplicate_parameter", "this parameter is given twice")
            }
            Self::ParameterNotOnOwnLine => (
                "query.parameter_not_on_own_line",
                "sort: and group: go on a line of their own",
            ),
            Self::TooDeep => ("query.too_deep", "the query is nested too deeply"),
        }
    }
}
