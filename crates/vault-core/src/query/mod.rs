// SPDX-License-Identifier: AGPL-3.0-or-later
//! The filter language (`docs/SPEC.md` 3.2, design in `docs/spec/02-queries.md`): the parser, the
//! canonical printer, date resolution and matching against one task.
//!
//! The flow: [`parse`] turns text into a [`Query`]; [`Query::resolve_dates`] turns relative dates
//! (`today`, `next7d`, `this-week`) into concrete days for a given "today" and week start, giving a
//! [`ResolvedQuery`]; [`ResolvedQuery::matches`] tests one task through the [`TaskView`] trait,
//! which the index implements for its records. `query.to_string()` prints the canonical text.
//!
//! Everything here is pure: no clock, no IO.

pub(crate) mod ast;
mod error;
pub(crate) mod eval;
mod parse;
mod print;
mod resolve;

#[cfg(test)]
pub(crate) mod tests;

pub use crate::model::TaskStatus;
pub use ast::{
    Assignee, Comparison, DateAnchor, DateField, DateSpec, Expr, FieldValue, Group, ProjectSpec,
    Query, ResolvedDate, ResolvedQuery, SortKey, StatusSpec, Term,
};
pub use error::{ErrorKind, ParseError};
pub use eval::{ProjectRef, TaskView};
pub(crate) use parse::parse_marking_bare;
pub use parse::{MAX_DEPTH, parse};
