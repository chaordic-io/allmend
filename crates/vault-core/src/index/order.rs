//! The order of a task list (R-3.2.25, R-3.6.30): by its group, then its sort keys. One
//! definition for [`super::Index::query`] and for the lists of several vaults merged into one
//! (`session::merge`), so a list orders alike in either.

use std::cmp::Ordering;

use jiff::civil::Date;

use crate::paths::VaultPath;
use crate::query::SortKey;

/// Ascending, with `None` after every value.
pub(crate) fn none_last<T: Ord>(a: Option<T>, b: Option<T>) -> Ordering {
    match (a, b) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// The group a row is ordered in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum GroupOrder<'a> {
    /// `group: due`: by the due date, no date last.
    Due(Option<Date>),
    /// `group: done`: by the completion date, newest first, no date last.
    Done(Option<Date>),
    /// `group: project`: by the project's folded title ([`OrderKeys::project_title`]), then
    /// its key; no project last.
    Project(Option<&'a str>),
}

/// What a row is ordered by, computed once per row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OrderKeys<'a> {
    pub group: Option<GroupOrder<'a>>,
    pub due: Option<Date>,
    pub start: Option<Date>,
    pub done: Option<Date>,
    /// `@done`, else `@cancelled`: when the task was completed.
    pub completed: Option<Date>,
    pub priority: Option<u8>,
    /// The folded title (may be left empty when the list does not sort by title).
    pub title: String,
    pub path: &'a VaultPath,
    /// The project's folded title.
    pub project_title: Option<String>,
}

/// The list order: the group, then each sort key in turn.
pub(crate) fn compare(sort: &[SortKey], a: &OrderKeys<'_>, b: &OrderKeys<'_>) -> Ordering {
    compare_groups(a, b).then_with(|| {
        sort.iter().fold(Ordering::Equal, |o, k| {
            o.then_with(|| compare_key(*k, a, b))
        })
    })
}

fn compare_groups(a: &OrderKeys<'_>, b: &OrderKeys<'_>) -> Ordering {
    match (&a.group, &b.group) {
        (Some(GroupOrder::Project(x)), Some(GroupOrder::Project(y))) => {
            none_last(a.project_title.as_ref(), b.project_title.as_ref())
                .then_with(|| none_last(*x, *y))
        }
        (Some(GroupOrder::Due(x)), Some(GroupOrder::Due(y))) => none_last(*x, *y),
        (Some(GroupOrder::Done(x)), Some(GroupOrder::Done(y))) => newest_first(*x, *y),
        _ => Ordering::Equal,
    }
}

fn compare_key(key: SortKey, a: &OrderKeys<'_>, b: &OrderKeys<'_>) -> Ordering {
    match key {
        SortKey::Due => none_last(a.due, b.due),
        SortKey::Start => none_last(a.start, b.start),
        SortKey::Done => none_last(a.done, b.done),
        SortKey::Priority => none_last(a.priority, b.priority),
        SortKey::Title => a.title.cmp(&b.title),
        SortKey::Path => a.path.cmp(b.path),
        SortKey::Project => none_last(a.project_title.as_ref(), b.project_title.as_ref()),
        SortKey::Completed => newest_first(a.completed, b.completed),
    }
}

/// Descending, with `None` after every value.
pub(crate) fn newest_first(a: Option<Date>, b: Option<Date>) -> Ordering {
    match (a, b) {
        (Some(x), Some(y)) => y.cmp(&x),
        _ => none_last(a, b),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    fn keys<'a>(
        path: &'a VaultPath,
        group: Option<GroupOrder<'a>>,
        title: Option<&str>,
    ) -> OrderKeys<'a> {
        OrderKeys {
            group,
            due: None,
            start: None,
            done: None,
            completed: None,
            priority: None,
            title: String::new(),
            path,
            project_title: title.map(str::to_owned),
        }
    }

    #[test]
    fn r_3_6_30_projects_of_one_title_are_ordered_by_key_and_no_project_last() {
        // R-3.6.30: the tie-break both one-vault and merged lists use.
        let p = VaultPath::new("a.md").unwrap();
        let home_b = keys(&p, Some(GroupOrder::Project(Some("home-b"))), Some("home"));
        let home_a = keys(&p, Some(GroupOrder::Project(Some("home-a"))), Some("home"));
        let none = keys(&p, Some(GroupOrder::Project(None)), None);
        assert_eq!(compare(&[], &home_a, &home_b), Ordering::Less);
        assert_eq!(compare(&[], &home_b, &none), Ordering::Less);
        let early = keys(
            &p,
            Some(GroupOrder::Due(Some(jiff::civil::date(2026, 1, 1)))),
            None,
        );
        let undated = keys(&p, Some(GroupOrder::Due(None)), None);
        assert_eq!(compare(&[SortKey::Path], &early, &undated), Ordering::Less);
        assert_eq!(none_last::<u8>(None, None), Ordering::Equal);
        // R-3.2.25: `group: done` and `sort: completed` put the newest first, none last.
        let d = |day| Some(jiff::civil::date(2026, 11, day));
        assert_eq!(newest_first(d(2), d(1)), Ordering::Less);
        assert_eq!(newest_first(d(1), None), Ordering::Less);
        assert_eq!(newest_first(None, d(1)), Ordering::Greater);
        let newer = keys(&p, Some(GroupOrder::Done(d(3))), None);
        let older = keys(&p, Some(GroupOrder::Done(d(1))), None);
        assert_eq!(compare(&[], &newer, &older), Ordering::Less);
    }
}
