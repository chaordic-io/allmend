// SPDX-License-Identifier: AGPL-3.0-or-later
//! Matching a resolved query against one task. The index implements [`TaskView`] for its task
//! records; this module only reads through it, so matching stays pure.

use std::cmp::Ordering;

use jiff::civil::Date;

use super::ast::{
    Assignee, DateField, Expr, FieldValue, ProjectSpec, ResolvedDate, ResolvedQuery, StatusSpec,
    Term,
};
use super::parse::{integer, iso_date};
use crate::model::{Estimate, Priority, TaskStatus};

/// A project a task belongs to, directly or as a sub-project's ancestor (R-3.2.11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProjectRef<'a> {
    /// The project's `key`.
    pub key: &'a str,
    /// The project note's title.
    pub title: &'a str,
    /// Whether its own status is `done` or `archived` (R-3.1.67).
    pub closed: bool,
}

impl ProjectRef<'_> {
    /// Whether `project:<name>` names this project (R-3.2.31): see [`names_project`].
    #[must_use]
    pub fn is_named(&self, name: &str) -> bool {
        names_project(self.key, self.title, name)
    }
}

/// Whether `project:<name>` names the project with this `key` and title: either one, ignoring
/// case (R-3.2.31). The one rule for `project:` terms and for which closed projects a list shows.
pub(crate) fn names_project(key: &str, title: &str, name: &str) -> bool {
    eq_ci(key, name) || eq_ci(title, name)
}

/// What a query reads from a task. Every accessor is a plain read of indexed data.
pub trait TaskView {
    /// The checkbox status.
    fn status(&self) -> TaskStatus;
    /// The date part of `@due`, if any.
    fn due(&self) -> Option<Date>;
    /// `@start`, if any.
    fn start(&self) -> Option<Date>;
    /// `@done`, if any.
    fn done(&self) -> Option<Date>;
    /// `@p`, if any and valid.
    fn priority(&self) -> Option<Priority>;
    /// The in-between status an open task shows (R-3.1.65): `None` without one and on a done or
    /// cancelled task.
    fn status_name(&self) -> Option<&str>;
    /// The task's tags, without `#` (`work/client` for `#work/client`).
    fn tags(&self) -> impl Iterator<Item = &str>;
    /// The vault-relative path of the note the task is in, with `/` separators.
    fn path(&self) -> &str;
    /// The title of the note the task is in.
    fn note_title(&self) -> &str;
    /// The task's project first, then each ancestor project up to the top; empty for no project.
    fn projects(&self) -> impl Iterator<Item = ProjectRef<'_>>;
    /// The notes the task links to, as the names that may be used for them (title, path or
    /// filename, as the index resolves them).
    fn links(&self) -> impl Iterator<Item = &str>;
    /// The `@assign` handles.
    fn assignees(&self) -> impl Iterator<Item = &str>;
    /// Whether the task is open with at least one open blocker (R-3.2.34).
    fn blocked(&self) -> bool;
    /// The name of the vault the task is in.
    fn vault(&self) -> &str;
    /// The values of every `@<name>(…)` token on the task whose key equals `name` ASCII
    /// case-insensitively, built-in and custom alike; a flag `@name` gives `""`.
    fn field_values(&self, name: &str) -> impl Iterator<Item = &str>;
    /// The title (the line without tokens).
    fn title(&self) -> &str;
    /// The description (the indented lines under the task), `""` if none.
    fn description(&self) -> &str;
}

impl ResolvedQuery {
    /// Whether `task` matches: the filter, plus `is:open` when the filter has no `is:` term
    /// (R-3.2.4). `me` is the caller's handle, for `assign:me`.
    #[must_use]
    pub fn matches(&self, task: &impl TaskView, me: &str) -> bool {
        (self.mentions_status() || task.status() == TaskStatus::Open)
            && self.filter.as_ref().is_none_or(|e| e.matches(task, me))
    }

    /// Whether a task list shows `task` (R-3.2.31): it [`ResolvedQuery::matches`], and it is not
    /// an open task of a closed project (R-3.1.67, any project of its chain) unless the filter has
    /// a `project:` term naming a project of that chain. Search does not apply this.
    #[must_use]
    pub fn lists(&self, task: &impl TaskView, me: &str) -> bool {
        self.matches(task, me) && !self.hides(task)
    }

    /// Every `project:<name>` name in the filter, anywhere in it (R-3.2.31).
    #[must_use]
    pub fn project_names(&self) -> Vec<&str> {
        let mut named = Vec::new();
        if let Some(e) = &self.filter {
            e.project_names(&mut named);
        }
        named
    }

    fn hides(&self, task: &impl TaskView) -> bool {
        if task.status() != TaskStatus::Open || !task.projects().any(|p| p.closed) {
            return false;
        }
        let named = self.project_names();
        !task.projects().any(|p| named.iter().any(|n| p.is_named(n)))
    }
}

impl<D> Expr<D> {
    /// Every `project:<name>` name in the expression, anywhere in it.
    fn project_names<'a>(&'a self, out: &mut Vec<&'a str>) {
        match self {
            Expr::Term(Term::Project(ProjectSpec::Named(n))) => out.push(n),
            Expr::Term(_) => {}
            Expr::Not(x) => x.project_names(out),
            Expr::And(xs) | Expr::Or(xs) => xs.iter().for_each(|x| x.project_names(out)),
        }
    }
}

impl Expr<ResolvedDate> {
    /// Whether `task` matches this expression alone, without the default status rule.
    #[must_use]
    pub fn matches(&self, task: &impl TaskView, me: &str) -> bool {
        match self {
            Expr::Term(t) => t.matches(task, me),
            Expr::Not(x) => !x.matches(task, me),
            Expr::And(xs) => xs.iter().all(|x| x.matches(task, me)),
            Expr::Or(xs) => xs.iter().any(|x| x.matches(task, me)),
        }
    }
}

impl Term<ResolvedDate> {
    /// Whether `task` matches this term.
    #[must_use]
    pub fn matches(&self, task: &impl TaskView, me: &str) -> bool {
        match self {
            Term::Text(s) => {
                let needle = s.to_lowercase();
                task.title().to_lowercase().contains(&needle)
                    || task.description().to_lowercase().contains(&needle)
            }
            Term::Status(s) => task.status() == *s,
            Term::Blocked => task.status() == TaskStatus::Open && task.blocked(),
            Term::Date { field, spec } => spec.contains(match field {
                DateField::Due => task.due(),
                DateField::Start => task.start(),
                DateField::Done => task.done(),
            }),
            Term::Priority { op, value } => task
                .priority()
                .is_some_and(|p| op.holds(p.importance().cmp(&value.importance()))),
            Term::StatusName(StatusSpec::None) => task.status_name().is_none(),
            Term::StatusName(StatusSpec::Named(n)) => {
                task.status_name().is_some_and(|s| eq_ci(s, n))
            }
            Term::Tag(q) => task.tags().any(|t| tag_matches(t, q)),
            Term::In(prefix) => path_has_prefix(task.path(), prefix),
            Term::Note(title) => eq_ci(task.note_title(), title),
            Term::Project(ProjectSpec::None) => task.projects().next().is_none(),
            Term::Project(ProjectSpec::Named(n)) => task.projects().any(|p| p.is_named(n)),
            Term::Links(target) => task.links().any(|l| eq_ci(l, target)),
            Term::Procedure(name) => task
                .field_values(crate::format::procedure::RUN_KEY)
                .any(|v| names_procedure(v, name)),
            Term::Assign(Assignee::Me) => task.assignees().any(|a| eq_ci(a, me)),
            Term::Assign(Assignee::None) => task.assignees().next().is_none(),
            Term::Assign(Assignee::Handle(h)) => task.assignees().any(|a| eq_ci(a, h)),
            Term::Vault(v) => eq_ci(task.vault(), v),
            Term::Has(name) => task.field_values(name).next().is_some(),
            Term::Field { name, op, value } => task
                .field_values(name)
                .any(|v| compare_field(v, value).is_some_and(|o| op.holds(o))),
        }
    }
}

/// Case-insensitive equality, NFC first: the index's own folding.
pub(crate) fn eq_ci(a: &str, b: &str) -> bool {
    crate::model::fold::eq_folded(a, b)
}

/// Whether a run's `@procedure` value names the procedure `name` (R-3.2.35): the same path, the
/// path without `.md`, or its file name with or without `.md`, letter case and Unicode form
/// aside.
pub(crate) fn names_procedure(value: &str, name: &str) -> bool {
    use crate::paths::without_md as bare;
    fn stem(s: &str) -> &str {
        bare(s.rsplit('/').next().unwrap_or(s))
    }
    let value = value.trim();
    let name = name.trim();
    !name.is_empty()
        && (eq_ci(bare(value), bare(name))
            || (!name.contains('/') && eq_ci(stem(value), bare(name))))
}

/// `#work` matches `work` and `work/client`, case-insensitively (R-3.2.8).
pub(crate) fn tag_matches(task_tag: &str, query: &str) -> bool {
    crate::model::fold::tag_within_folded(task_tag, query)
}

/// `in:projects` and `in:projects/` match `projects/a.md`; `in:a.md` matches `a.md` itself;
/// `in:proj` does not match `projects/a.md` (R-3.2.9).
pub(crate) fn path_has_prefix(path: &str, prefix: &str) -> bool {
    if prefix.ends_with('/') {
        return path.starts_with(prefix);
    }
    path.strip_prefix(prefix)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The task's raw token value compared with the query's typed value, or `None` when the task's
/// value is not of that type (R-3.2.16).
fn compare_field(raw: &str, value: &FieldValue) -> Option<Ordering> {
    match value {
        FieldValue::Number(n) => integer(raw).map(|v| v.cmp(n)),
        FieldValue::Duration(m) => raw.parse::<Estimate>().ok().map(|v| v.cmp(m)),
        FieldValue::Date(d) => {
            let day = raw
                .get(..10)
                .filter(|_| raw.len() == 10 || raw[10..].starts_with('T'))?;
            iso_date(day).map(|v| v.cmp(d))
        }
        FieldValue::Text(s) => eq_ci(raw, s).then_some(Ordering::Equal),
    }
}
