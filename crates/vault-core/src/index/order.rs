// SPDX-License-Identifier: AGPL-3.0-or-later
//! The order of a task list (R-3.2.25, R-3.6.30): by its group, then its sort keys. One
//! definition for [`super::Index::query`] and for the lists of several vaults merged into one
//! (`session::merge`), so a list orders alike in either.

use std::cmp::Ordering;

use jiff::civil::{Date, Time};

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
    /// `group: status`: by [`StatusRank`] (R-3.2.25).
    Status(StatusRank),
}

/// Where a status group goes (R-3.2.25): no status (open) `(0, 0, "")`, a status of the
/// vault `(1, its place in config, "")`, a name the vault does not define `(2, 0, folded name)`,
/// done `(3, 0, "")`, cancelled `(4, 0, "")`.
pub(crate) type StatusRank = (u8, usize, String);

/// The [`StatusRank`] of a task with checkbox `status` showing `name` (R-3.1.65), in a vault
/// whose statuses are `statuses`.
pub(crate) fn status_rank(
    status: crate::model::TaskStatus,
    name: Option<&str>,
    statuses: &[String],
) -> StatusRank {
    use crate::model::TaskStatus;
    match (status, name) {
        (TaskStatus::Done, _) => (3, 0, String::new()),
        (TaskStatus::Cancelled, _) => (4, 0, String::new()),
        (TaskStatus::Open, None) => (0, 0, String::new()),
        (TaskStatus::Open, Some(n)) => statuses
            .iter()
            .position(|s| crate::model::fold::eq_folded(s, n))
            .map_or_else(
                || (2, 0, crate::model::fold::fold(n)),
                |i| (1, i, String::new()),
            ),
    }
}

/// When a task was completed, in the viewer's zone (R-3.1.62): the local date and, where the
/// value has one, the local time. A date sorts before the same date with a time (R-3.4.5), so
/// newest first puts a day's timed completions, latest first, before its date-only ones.
pub type CompletedAt = (Date, Option<Time>);

/// What a row is ordered by, computed once per row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OrderKeys<'a> {
    pub group: Option<GroupOrder<'a>>,
    pub due: Option<Date>,
    pub start: Option<Date>,
    pub done: Option<Date>,
    /// `@done`, else `@cancelled`: when the task was completed.
    pub completed: Option<CompletedAt>,
    pub priority: Option<crate::model::Priority>,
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
        (Some(GroupOrder::Status(x)), Some(GroupOrder::Status(y))) => x.cmp(y),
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
pub(crate) fn newest_first<T: Ord + Copy>(a: Option<T>, b: Option<T>) -> Ordering {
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

    proptest::proptest! {
        /// R-3.2.25, R-3.4.5, R-3.1.62: `sort: completed` puts later days first; within a day,
        /// timed completions latest first, then the day's date-only ones; for instants in one
        /// zone that is the instants' order, newest first (in a zone's repeated autumn hour,
        /// the local time's).
        #[test]
        fn r_3_2_25_completed_sorts_by_the_instant_newest_first(
            raw in proptest::collection::vec((0i64..4_000_000_000, proptest::bool::ANY), 0..30),
        ) {
            // In UTC the local time is the instant's, so the order can be checked against it.
            let zone = jiff::tz::TimeZone::UTC;
            let mut values: Vec<(jiff::Timestamp, CompletedAt)> = raw
                .iter()
                .map(|&(secs, timed)| {
                    let at = jiff::Timestamp::from_second(secs - secs.rem_euclid(60)).unwrap();
                    let local = at.to_zoned_datetime(zone.clone());
                    (at, (local.date(), timed.then(|| local.time())))
                })
                .collect();
            values.sort_by(|a, b| newest_first(Some(a.1), Some(b.1)));
            for pair in values.windows(2) {
                let ((at_a, (day_a, time_a)), (at_b, (day_b, time_b))) = (pair[0], pair[1]);
                proptest::prop_assert!(day_a >= day_b);
                if day_a == day_b {
                    match (time_a, time_b) {
                        (Some(_), Some(_)) => proptest::prop_assert!(at_a >= at_b),
                        (None, Some(_)) => proptest::prop_assert!(false, "a date-only completion before a timed one"),
                        _ => {}
                    }
                }
            }
        }
    }
}
