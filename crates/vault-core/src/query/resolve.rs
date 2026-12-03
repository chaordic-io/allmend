// SPDX-License-Identifier: AGPL-3.0-or-later
//! Resolving relative dates (R-3.2.5, R-3.2.6): `today`, `nextNd`, `this-week` and the rest
//! become concrete, inclusive day ranges. Pure: "today" and the week start are arguments.

use jiff::Span;
use jiff::civil::{Date, Weekday};

use super::ast::{
    Comparison, DateAnchor, DateSpec, Expr, Query, ResolvedDate, ResolvedQuery, Term,
};

impl Query {
    /// Resolves every date term against `today` (the caller's local calendar date) and the
    /// vault's `week_start`.
    #[must_use]
    pub fn resolve_dates(&self, today: Date, week_start: Weekday) -> ResolvedQuery {
        Query {
            filter: self
                .filter
                .as_ref()
                .map(|e| e.map_dates(&|s| s.resolve(today, week_start))),
            sort: self.sort.clone(),
            group: self.group,
        }
    }
}

impl<D> Query<D> {
    /// Whether the filter has an `is:` term anywhere (under `-` and `or` too). If not, the
    /// default status filter `is:open` applies (R-3.2.4).
    #[must_use]
    pub fn mentions_status(&self) -> bool {
        self.filter.as_ref().is_some_and(Expr::mentions_status)
    }
}

impl<D> Expr<D> {
    /// The same expression with every date term's payload mapped by `f`.
    #[must_use]
    pub fn map_dates<E>(&self, f: &impl Fn(&D) -> E) -> Expr<E> {
        match self {
            Expr::Term(t) => Expr::Term(t.map_dates(f)),
            Expr::Not(x) => Expr::Not(Box::new(x.map_dates(f))),
            Expr::And(xs) => Expr::And(xs.iter().map(|x| x.map_dates(f)).collect()),
            Expr::Or(xs) => Expr::Or(xs.iter().map(|x| x.map_dates(f)).collect()),
        }
    }

    fn mentions_status(&self) -> bool {
        match self {
            Expr::Term(t) => matches!(t, Term::Status(_)),
            Expr::Not(x) => x.mentions_status(),
            Expr::And(xs) | Expr::Or(xs) => xs.iter().any(Expr::mentions_status),
        }
    }
}

impl<D> Term<D> {
    /// The same term with a date term's payload mapped by `f`.
    #[must_use]
    pub fn map_dates<E>(&self, f: &impl Fn(&D) -> E) -> Term<E> {
        match self {
            Term::Date { field, spec } => Term::Date {
                field: *field,
                spec: f(spec),
            },
            Term::Text(s) => Term::Text(s.clone()),
            Term::Status(s) => Term::Status(*s),
            Term::Blocked => Term::Blocked,
            Term::Priority { op, value } => Term::Priority {
                op: *op,
                value: *value,
            },
            Term::StatusName(s) => Term::StatusName(s.clone()),
            Term::Tag(s) => Term::Tag(s.clone()),
            Term::In(s) => Term::In(s.clone()),
            Term::Note(s) => Term::Note(s.clone()),
            Term::Project(p) => Term::Project(p.clone()),
            Term::Links(s) => Term::Links(s.clone()),
            Term::Procedure(s) => Term::Procedure(s.clone()),
            Term::Assign(a) => Term::Assign(a.clone()),
            Term::Vault(s) => Term::Vault(s.clone()),
            Term::Has(s) => Term::Has(s.clone()),
            Term::Field { name, op, value } => Term::Field {
                name: name.clone(),
                op: *op,
                value: value.clone(),
            },
        }
    }
}

impl DateSpec {
    /// The days this spec stands for, given `today` and the week start (R-3.2.6). A bound past
    /// the calendar's end is left open; a single day past it gives [`ResolvedDate::Empty`].
    #[must_use]
    pub fn resolve(self, today: Date, week_start: Weekday) -> ResolvedDate {
        let range = |from, to| ResolvedDate::Range { from, to };
        match self {
            DateSpec::None => ResolvedDate::Absent,
            DateSpec::Overdue => {
                add_days(today, -1).map_or(ResolvedDate::Empty, |d| range(None, Some(d)))
            }
            DateSpec::Next(n) => range(Some(today), add_days(today, i64::from(n) - 1)),
            DateSpec::Last(n) => range(add_days(today, 1 - i64::from(n)), Some(today)),
            DateSpec::ThisWeek => {
                let back = i64::from(today.weekday().since(week_start));
                range(add_days(today, -back), add_days(today, 6 - back))
            }
            DateSpec::Compare { op, anchor } => {
                let Some(day) = anchor_day(anchor, today) else {
                    return ResolvedDate::Empty;
                };
                let before = || add_days(day, -1);
                let after = || add_days(day, 1);
                match op {
                    Comparison::Eq => range(Some(day), Some(day)),
                    Comparison::Le => range(None, Some(day)),
                    Comparison::Ge => range(Some(day), None),
                    Comparison::Lt => {
                        before().map_or(ResolvedDate::Empty, |d| range(None, Some(d)))
                    }
                    Comparison::Gt => after().map_or(ResolvedDate::Empty, |d| range(Some(d), None)),
                }
            }
        }
    }
}

impl ResolvedDate {
    /// Whether a task's date (or its absence) falls in this resolved spec.
    #[must_use]
    pub fn contains(self, date: Option<Date>) -> bool {
        match (self, date) {
            (ResolvedDate::Absent, None) => true,
            (ResolvedDate::Range { from, to }, Some(d)) => {
                from.is_none_or(|f| f <= d) && to.is_none_or(|t| d <= t)
            }
            _ => false,
        }
    }
}

fn anchor_day(anchor: DateAnchor, today: Date) -> Option<Date> {
    match anchor {
        DateAnchor::Today => Some(today),
        DateAnchor::Tomorrow => add_days(today, 1),
        DateAnchor::Yesterday => add_days(today, -1),
        DateAnchor::Date(d) => Some(d),
    }
}

/// `date + days`, or `None` past the calendar's ends.
fn add_days(date: Date, days: i64) -> Option<Date> {
    let span = Span::new().try_days(days).ok()?;
    date.checked_add(span).ok()
}
