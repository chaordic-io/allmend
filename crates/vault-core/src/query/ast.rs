// SPDX-License-Identifier: AGPL-3.0-or-later
//! The typed syntax tree of a query (`docs/SPEC.md` 3.2).
//!
//! The tree is generic over the payload of date terms: [`Query`] (the default, `D = DateSpec`) is
//! what [`parse`](super::parse) returns, with relative dates such as `today` still unresolved;
//! [`ResolvedQuery`] (`D = ResolvedDate`) is what [`Query::resolve_dates`] returns, with every
//! date term turned into concrete days, ready for [`ResolvedQuery::matches`].

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::model::{Estimate, Priority, TaskStatus};

/// A parsed query: the filter plus the view parameters of a `query` block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(bound(serialize = "D: Serialize", deserialize = "D: Deserialize<'de>"))]
pub struct Query<D = DateSpec> {
    /// The filter; `None` for a query with no filter terms (it matches every task, subject to the
    /// default status rule R-3.2.4).
    pub filter: Option<Expr<D>>,
    /// The `sort:` line's keys, in order; empty when the query has none.
    pub sort: Vec<SortKey>,
    /// The `group:` line's value, if the query has one.
    pub group: Option<Group>,
}

/// A query whose relative dates are resolved against a given day (R-3.2.5, R-3.2.6).
pub type ResolvedQuery = Query<ResolvedDate>;

impl Query {
    /// The Inbox as a query: open tasks with no project and no `@start` after today (R-3.2.26).
    #[must_use]
    pub fn inbox() -> Self {
        let future_start = Expr::Term(Term::Date {
            field: DateField::Start,
            spec: DateSpec::Compare {
                op: Comparison::Gt,
                anchor: DateAnchor::Today,
            },
        });
        Self {
            filter: Some(Expr::And(vec![
                Expr::Term(Term::Project(ProjectSpec::None)),
                Expr::Not(Box::new(future_start)),
            ])),
            sort: vec![],
            group: None,
        }
    }
}

/// A filter expression.
///
/// Invariant: `And` and `Or` hold at least two operands. The parser never builds one with fewer,
/// and the printer relies on it for `parse(print(e)) == e`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[serde(bound(serialize = "D: Serialize", deserialize = "D: Deserialize<'de>"))]
pub enum Expr<D = DateSpec> {
    /// A single term.
    Term(Term<D>),
    /// `-x`: tasks that `x` does not match.
    Not(Box<Expr<D>>),
    /// `x y …`: tasks every operand matches.
    And(Vec<Expr<D>>),
    /// `x or y …`: tasks at least one operand matches.
    Or(Vec<Expr<D>>),
}

/// A single filter term.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[serde(bound(serialize = "D: Serialize", deserialize = "D: Deserialize<'de>"))]
pub enum Term<D = DateSpec> {
    /// A bare word or `"quoted phrase"`: matches the task's title or description (R-3.2.2).
    Text(String),
    /// `is:open`, `is:done`, `is:cancelled`.
    Status(TaskStatus),
    /// `is:blocked`: an open task with an open blocker (R-3.2.34). Not a status term: the
    /// default `is:open` rule (R-3.2.4) still applies beside it.
    Blocked,
    /// `due:…`, `start:…`, `done:…`.
    Date {
        /// Which date of the task.
        field: DateField,
        /// The days it must fall on.
        spec: D,
    },
    /// `p:high`, `p:>=medium`: priority, compared by importance (R-3.2.7).
    Priority {
        /// How the task's priority's importance compares with `value`'s.
        op: Comparison,
        /// The level.
        value: Priority,
    },
    /// `status:<name>` or `status:none`: an open task's in-between status (R-3.2.30).
    StatusName(StatusSpec),
    /// `#tag`, stored without the `#`; matches nested tags too (R-3.2.8).
    Tag(String),
    /// `in:<path prefix>` (R-3.2.9).
    In(String),
    /// `note:"<title>"`: tasks located in that note (R-3.2.10).
    Note(String),
    /// `project:<key or title>` or `project:none` (R-3.2.11).
    Project(ProjectSpec),
    /// `links:[[Note]]`: tasks that link to a note (R-3.2.12).
    Links(String),
    /// `assign:me`, `assign:<handle>`, `assign:none` (R-3.2.13).
    Assign(Assignee),
    /// `procedure:<name>`: runs of that procedure, tasks whose `@procedure` names it by path,
    /// path without `.md` or file name (R-3.2.35).
    Procedure(String),
    /// `vault:<name>` (R-3.2.14).
    Vault(String),
    /// `has:<token key>`: the task carries that token (R-3.2.15).
    Has(String),
    /// `field:<name><op><value>`: a typed comparison on a token's value (R-3.2.16).
    Field {
        /// The token key, as typed.
        name: String,
        /// The comparison; only `Eq` for text values.
        op: Comparison,
        /// The value, typed by its syntax.
        value: FieldValue,
    },
}

/// What a `status:` term asks for (R-3.2.30).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusSpec {
    /// `status:none`: no in-between status (closed tasks included).
    None,
    /// `status:<name>`: that status, compared ignoring case.
    Named(String),
}

/// The date of a task a date term filters on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DateField {
    /// `@due`; only its date part counts.
    Due,
    /// `@start`.
    Start,
    /// `@done`.
    Done,
}

/// A comparison operator: `=` (or none), `<`, `<=`, `>`, `>=`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Comparison {
    /// Equal.
    Eq,
    /// Less than.
    Lt,
    /// Less than or equal.
    Le,
    /// Greater than.
    Gt,
    /// Greater than or equal.
    Ge,
}

/// The days a date term asks for, as written: relative to "today" or absolute (R-3.2.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DateSpec {
    /// `none`: the task has no such date.
    None,
    /// `overdue` (due only): before today.
    Overdue,
    /// `today`, `<=2026-12-01`, `>=tomorrow`: a comparison with one day.
    Compare {
        /// The operator.
        op: Comparison,
        /// The day compared with.
        anchor: DateAnchor,
    },
    /// `nextNd`: the N days starting today.
    Next(u32),
    /// `lastNd`: the N days ending today.
    Last(u32),
    /// `this-week`: the seven days of the week containing today.
    ThisWeek,
}

/// A single day in a date term: relative (`today`, `tomorrow`, `yesterday`) or absolute.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DateAnchor {
    /// The caller's local date.
    Today,
    /// The day after today.
    Tomorrow,
    /// The day before today.
    Yesterday,
    /// An ISO date, `YYYY-MM-DD`.
    Date(#[serde(with = "date_serde")] Date),
}

/// A date term resolved to concrete days.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResolvedDate {
    /// The task has no such date.
    Absent,
    /// The date lies in `from..=to`; an open end is `None`. Both bounds are inclusive.
    Range {
        /// The first day, or `None` for no lower bound.
        #[serde(with = "date_serde::opt")]
        from: Option<Date>,
        /// The last day, or `None` for no upper bound.
        #[serde(with = "date_serde::opt")]
        to: Option<Date>,
    },
    /// No day at all (a bound beyond the representable calendar, such as `<-9999-01-01`).
    Empty,
}

/// A value of a `project:` term.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectSpec {
    /// `project:none`: tasks with no project (the Inbox).
    None,
    /// A project key or title (`project:"none"` is a project named "none").
    Named(String),
}

/// A value of an `assign:` term.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Assignee {
    /// `assign:me`: the handle passed to [`ResolvedQuery::matches`].
    Me,
    /// `assign:none`: no assignee.
    None,
    /// A handle (`assign:"me"` is the handle "me").
    Handle(String),
}

/// A `field:` value, typed by its syntax (R-3.2.16).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldValue {
    /// `-12`, `3`: an integer.
    Number(i64),
    /// `30m`, `2h`, `1h30m`: a duration, in the format's `@est` syntax.
    Duration(Estimate),
    /// `2026-12-01`.
    Date(#[serde(with = "date_serde")] Date),
    /// Anything else, or any quoted value.
    Text(String),
}

/// A `sort:` key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortKey {
    /// `due`
    Due,
    /// `start`
    Start,
    /// `done`
    Done,
    /// `p`
    Priority,
    /// `title`
    Title,
    /// `path`
    Path,
    /// `project`
    Project,
    /// `completed`: by the completion date (`@done`, else `@cancelled`), newest first, none
    /// last (R-3.2.25).
    Completed,
}

/// A `group:` value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    /// `project`
    Project,
    /// `due`
    Due,
    /// `done`: by completion day (`@done`, else `@cancelled`), newest first, none last.
    Done,
    /// `status`: by status, open without one first, then the vault's statuses, done, cancelled (R-3.2.25).
    Status,
    /// `none`
    None,
}

impl SortKey {
    /// Every sort key, with its spelling in a `sort:` line.
    pub const ALL: [(SortKey, &'static str); 8] = [
        (SortKey::Due, "due"),
        (SortKey::Start, "start"),
        (SortKey::Done, "done"),
        (SortKey::Priority, "p"),
        (SortKey::Title, "title"),
        (SortKey::Path, "path"),
        (SortKey::Project, "project"),
        (SortKey::Completed, "completed"),
    ];

    /// The key's spelling in a `sort:` line.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        spelling(&Self::ALL, self)
    }
}

impl Group {
    /// Every group value, with its spelling in a `group:` line.
    pub const ALL: [(Group, &'static str); 5] = [
        (Group::Project, "project"),
        (Group::Due, "due"),
        (Group::Done, "done"),
        (Group::Status, "status"),
        (Group::None, "none"),
    ];

    /// The value's spelling in a `group:` line.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        spelling(&Self::ALL, self)
    }
}

/// Every status, with its spelling after `is:`.
pub(crate) const STATUS_NAMES: [(TaskStatus, &str); 3] = [
    (TaskStatus::Open, "open"),
    (TaskStatus::Done, "done"),
    (TaskStatus::Cancelled, "cancelled"),
];

/// A status's spelling after `is:`.
pub(crate) fn status_name(status: TaskStatus) -> &'static str {
    spelling(&STATUS_NAMES, status)
}

impl DateField {
    /// Every date field, with its key.
    pub const ALL: [(DateField, &'static str); 3] = [
        (DateField::Due, "due"),
        (DateField::Start, "start"),
        (DateField::Done, "done"),
    ];

    /// The field's key (`due`, `start`, `done`).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        spelling(&Self::ALL, self)
    }
}

impl Comparison {
    /// The operator's spelling; `Eq` is written `=` (most terms print it as nothing).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Comparison::Eq => "=",
            Comparison::Lt => "<",
            Comparison::Le => "<=",
            Comparison::Gt => ">",
            Comparison::Ge => ">=",
        }
    }

    /// Whether `ordering` (the task's value compared with the query's) satisfies the operator.
    #[must_use]
    pub fn holds(self, ordering: std::cmp::Ordering) -> bool {
        use std::cmp::Ordering::{Equal, Greater, Less};
        match self {
            Comparison::Eq => ordering == Equal,
            Comparison::Lt => ordering == Less,
            Comparison::Le => ordering != Greater,
            Comparison::Gt => ordering == Greater,
            Comparison::Ge => ordering != Less,
        }
    }
}

/// Looks a value up in a spelling table. Every table lists every variant, so the fallback is
/// unreachable.
fn spelling<T: PartialEq + Copy>(table: &[(T, &'static str)], value: T) -> &'static str {
    table
        .iter()
        .find(|(v, _)| *v == value)
        .map_or("", |(_, s)| s)
}

/// Serialises a `jiff` date as its ISO string, without needing `jiff`'s `serde` feature.
pub(crate) mod date_serde {
    use jiff::civil::Date;
    use serde::{Deserialize, Deserializer, Serializer};

    #[allow(clippy::trivially_copy_pass_by_ref)] // serde's `with` passes a reference
    pub fn serialize<S: Serializer>(date: &Date, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(date)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Date, D::Error> {
        let text = String::deserialize(d)?;
        super::super::parse::iso_date(&text)
            .ok_or_else(|| serde::de::Error::custom("expected a date as YYYY-MM-DD"))
    }

    pub mod opt {
        use jiff::civil::Date;
        use serde::{Deserialize, Deserializer, Serializer};

        #[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)] // serde's `with` passes a reference
        pub fn serialize<S: Serializer>(date: &Option<Date>, s: S) -> Result<S::Ok, S::Error> {
            match date {
                Some(d) => s.collect_str(d),
                None => s.serialize_none(),
            }
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Date>, D::Error> {
            deserialize_with(d, |text| {
                super::super::super::parse::iso_date(text).ok_or("expected a date as YYYY-MM-DD")
            })
        }

        /// An optional date read from its text with `parse` (its error becomes the serde error).
        pub(crate) fn deserialize_with<'de, D, E>(
            d: D,
            parse: impl Fn(&str) -> Result<Date, E>,
        ) -> Result<Option<Date>, D::Error>
        where
            D: Deserializer<'de>,
            E: std::fmt::Display,
        {
            Option::<String>::deserialize(d)?
                .map(|text| parse(&text).map_err(serde::de::Error::custom))
                .transpose()
        }
    }
}
