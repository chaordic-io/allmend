// SPDX-License-Identifier: AGPL-3.0-or-later
//! The canonical printer (R-3.2.18): `Query::to_string()` gives text that parses back to the same
//! query. The filter comes first on one line, then `sort:` and `group:` lines.

use std::fmt::{self, Display, Formatter, Write};

use super::ast::{
    Assignee, Comparison, DateAnchor, DateSpec, Expr, FieldValue, ProjectSpec, Query, StatusSpec,
    Term, status_name,
};
use super::parse::{field_value, looks_like_key};

impl Display for Query {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let mut lines = Vec::new();
        if let Some(e) = &self.filter {
            lines.push(e.to_string());
        }
        if !self.sort.is_empty() {
            let keys: Vec<_> = self.sort.iter().map(|k| k.as_str()).collect();
            lines.push(format!("sort: {}", keys.join(", ")));
        }
        if let Some(g) = self.group {
            lines.push(format!("group: {}", g.as_str()));
        }
        f.write_str(&lines.join("\n"))
    }
}

impl Display for Expr {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Expr::Term(t) => t.fmt(f),
            Expr::Not(inner) => {
                f.write_char('-')?;
                operand(f, inner, matches!(**inner, Expr::And(_) | Expr::Or(_)))
            }
            Expr::And(xs) => {
                for (i, x) in xs.iter().enumerate() {
                    if i > 0 {
                        f.write_char(' ')?;
                    }
                    operand(f, x, matches!(x, Expr::And(_) | Expr::Or(_)))?;
                }
                Ok(())
            }
            Expr::Or(xs) => {
                for (i, x) in xs.iter().enumerate() {
                    if i > 0 {
                        f.write_str(" or ")?;
                    }
                    operand(f, x, matches!(x, Expr::Or(_)))?;
                }
                Ok(())
            }
        }
    }
}

fn operand(f: &mut Formatter<'_>, e: &Expr, parens: bool) -> fmt::Result {
    if parens { write!(f, "({e})") } else { e.fmt(f) }
}

impl Display for Term {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Term::Text(s) if bare_word_ok(s) => f.write_str(s),
            Term::Text(s) => quoted(f, s),
            Term::Status(s) => write!(f, "is:{}", status_name(*s)),
            Term::Blocked => f.write_str("is:blocked"),
            Term::Date { field, spec } => {
                write!(f, "{}:", field.as_str())?;
                date_spec(f, *spec)
            }
            Term::Priority { op, value } => write!(f, "p:{}{value}", op_prefix(*op)),
            Term::StatusName(StatusSpec::None) => f.write_str("status:none"),
            Term::StatusName(StatusSpec::Named(v)) => keyed(f, "status", v, &["none"]),
            Term::Tag(t) => write!(f, "#{t}"),
            Term::In(v) => keyed(f, "in", v, &[]),
            Term::Note(v) => keyed(f, "note", v, &[]),
            Term::Vault(v) => keyed(f, "vault", v, &[]),
            Term::Project(ProjectSpec::None) => f.write_str("project:none"),
            Term::Project(ProjectSpec::Named(v)) => keyed(f, "project", v, &["none"]),
            Term::Links(v) if wiki_ok(v) => write!(f, "links:[[{v}]]"),
            Term::Links(v) => keyed(f, "links", v, &[]),
            Term::Procedure(v) => keyed(f, "procedure", v, &[]),
            Term::Assign(Assignee::Me) => f.write_str("assign:me"),
            Term::Assign(Assignee::None) => f.write_str("assign:none"),
            Term::Assign(Assignee::Handle(v)) => keyed(f, "assign", v, &["me", "none"]),
            Term::Has(name) => write!(f, "has:{name}"),
            Term::Field { name, op, value } => {
                write!(f, "field:{name}{}", op.as_str())?;
                match value {
                    FieldValue::Number(n) => write!(f, "{n}"),
                    FieldValue::Duration(e) => write!(f, "{e}"),
                    FieldValue::Date(d) => write!(f, "{d}"),
                    FieldValue::Text(s) if field_text_bare_ok(s) => f.write_str(s),
                    FieldValue::Text(s) => quoted(f, s),
                }
            }
        }
    }
}

fn date_spec(f: &mut Formatter<'_>, spec: DateSpec) -> fmt::Result {
    match spec {
        DateSpec::None => f.write_str("none"),
        DateSpec::Overdue => f.write_str("overdue"),
        DateSpec::ThisWeek => f.write_str("this-week"),
        DateSpec::Next(n) => write!(f, "next{n}d"),
        DateSpec::Last(n) => write!(f, "last{n}d"),
        DateSpec::Compare { op, anchor } => {
            f.write_str(op_prefix(op))?;
            match anchor {
                DateAnchor::Today => f.write_str("today"),
                DateAnchor::Tomorrow => f.write_str("tomorrow"),
                DateAnchor::Yesterday => f.write_str("yesterday"),
                DateAnchor::Date(d) => write!(f, "{d}"),
            }
        }
    }
}

/// `Eq` is written as nothing in `p:` and date terms.
fn op_prefix(op: Comparison) -> &'static str {
    if op == Comparison::Eq {
        ""
    } else {
        op.as_str()
    }
}

fn keyed(f: &mut Formatter<'_>, key: &str, value: &str, reserved: &[&str]) -> fmt::Result {
    write!(f, "{key}:")?;
    if bare_value_ok(value) && !reserved.contains(&value) {
        f.write_str(value)
    } else {
        quoted(f, value)
    }
}

/// `"…"` with `\` and `"` escaped.
fn quoted(f: &mut Formatter<'_>, s: &str) -> fmt::Result {
    f.write_char('"')?;
    for c in s.chars() {
        if matches!(c, '"' | '\\') {
            f.write_char('\\')?;
        }
        f.write_char(c)?;
    }
    f.write_char('"')
}

/// A value that lexes as one plain segment.
fn bare_value_ok(s: &str) -> bool {
    !s.is_empty()
        && !s.contains("[[")
        && !s
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '"' | '(' | ')'))
}

/// A text term that reads back as the same text term, not as a key, tag, `-` or `or`.
fn bare_word_ok(s: &str) -> bool {
    bare_value_ok(s) && !s.starts_with(['-', '#']) && s != "or" && !looks_like_key(s)
}

/// A `field:` text value that is not read back as an operator, date, number or duration.
fn field_text_bare_ok(s: &str) -> bool {
    bare_value_ok(s)
        && !s.starts_with(['<', '>', '='])
        && matches!(field_value(s.to_owned()), FieldValue::Text(_))
}

/// A link target printable as `[[…]]`.
fn wiki_ok(s: &str) -> bool {
    !s.is_empty() && !s.contains("]]") && !s.ends_with(']') && !s.contains(['\n', '\r'])
}
