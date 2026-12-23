// SPDX-License-Identifier: AGPL-3.0-or-later
//! Combining the answers of several open vaults into one (the app's "All vaults" scope), the
//! same in every client: the desktop shell calls these over its sessions, the web client
//! through vault-wasm, so desktop and web list the same things in the same order.

use super::ApiError;
use super::api::{ChangeEntry, SearchResult, TaskQueryResult, TaskRow, VaultQueryError};
use crate::index::order::{self, CompletedAt, GroupOrder, OrderKeys, status_rank};
use crate::model::fold::fold;
use crate::query::Group;

/// The tasks of every vault as one list, in the order one vault's query gives
/// (`Index::query`, the same comparison): by the list's group (R-3.6.30: every overdue task
/// under one heading first), then its sort keys. Rows that compare equal keep the order of the
/// vaults given and each vault's own order (path and line).
///
/// `results` are each vault's answer with its id, in the order the vaults were mounted. The
/// vaults' view definitions can differ (built-in views are each vault's own `views/*.md`), so
/// the first vault whose query parsed decides for all, whether or not it has rows: its `group`
/// and its `sort:` keys order the whole list, and every row is given that `group`, so the list
/// has one grouping that does not depend on which vaults hold matching tasks (R-3.6.30,
/// docs/decisions/2026-11-27-all-vaults-lists-merge-by-the-first-vault-s-view-and-keep-ot.md).
///
/// A vault whose query did not parse is listed in `failed` with its error, and the other
/// vaults' tasks are still listed (R-3.6.31). When no vault's query parsed, the first vault's
/// answer is the answer, as for one vault.
///
/// # Errors
/// The first error a vault returned (a failure of the session, not of the query).
pub fn task_results(
    results: impl IntoIterator<Item = (String, Result<TaskQueryResult, ApiError>)>,
) -> Result<TaskQueryResult, ApiError> {
    let mut tasks: Vec<TaskRow> = Vec::new();
    // The first parsed list's sort, group, status flag and defaults define the merged list.
    let mut definition: Option<TaskQueryResult> = None;
    let mut failed: Vec<VaultQueryError> = Vec::new();
    let mut first_failure: Option<TaskQueryResult> = None;
    for (vault, result) in results {
        let mut result = result?;
        if !result.ok {
            failed.push(VaultQueryError {
                vault,
                error: result.error.clone(),
            });
            first_failure.get_or_insert(result);
            continue;
        }
        tasks.extend(result.tasks.take().unwrap_or_default());
        if definition.is_none() {
            definition = Some(result);
        }
    }
    let Some(TaskQueryResult {
        sort,
        group,
        statuses,
        status_fixed,
        defaults,
        ..
    }) = definition
    else {
        return Ok(first_failure.unwrap_or_else(|| TaskQueryResult {
            ok: true,
            tasks: Some(Vec::new()),
            ..TaskQueryResult::default()
        }));
    };
    for t in &mut tasks {
        t.group = group;
    }
    // Each row's keys once, not in every comparison; a stable sort of the positions, so equal
    // rows keep their vault's order. Status groups follow the first vault's statuses, as its
    // group does (R-3.2.25).
    let keys: Vec<OrderKeys<'_>> = tasks
        .iter()
        .map(|t| order_keys(t, group, &statuses))
        .collect();
    let mut positions: Vec<usize> = (0..tasks.len()).collect();
    positions.sort_by(|&a, &b| order::compare(&sort, &keys[a], &keys[b]));
    drop(keys);
    let mut slots: Vec<Option<TaskRow>> = tasks.into_iter().map(Some).collect();
    let ordered = positions
        .into_iter()
        .filter_map(|i| slots[i].take())
        .collect();
    Ok(TaskQueryResult {
        ok: true,
        tasks: Some(ordered),
        error: None,
        sort,
        group,
        statuses,
        status_fixed,
        defaults,
        failed,
    })
}

/// When a row's task was completed, as `Index::query` orders it: `@done`, else `@cancelled`,
/// with its local time when it has one (R-3.1.62).
fn completed_at(t: &TaskRow) -> Option<CompletedAt> {
    let time = |hm: &Option<String>| {
        hm.as_deref()
            .and_then(|s| s.parse::<jiff::civil::Time>().ok())
    };
    match (t.done, t.cancelled) {
        (Some(d), _) => Some((d, time(&t.done_time))),
        (None, Some(c)) => Some((c, time(&t.cancelled_time))),
        (None, None) => None,
    }
}

/// A row's order keys, as `Index::query` computes them for its own rows.
///
/// `statuses` orders `group: status` groups (R-3.2.25): the statuses of the vault whose view
/// defines the merged list, in its config order; names it does not define come after them by
/// folded name, as in one vault's list.
fn order_keys<'a>(t: &'a TaskRow, group: Option<Group>, statuses: &[String]) -> OrderKeys<'a> {
    OrderKeys {
        group: match group {
            Some(Group::Due) => Some(GroupOrder::Due(t.due)),
            Some(Group::Done) => Some(GroupOrder::Done(t.done.or(t.cancelled))),
            Some(Group::Project) => Some(GroupOrder::Project(
                t.project.as_ref().map(|p| p.key.as_str()),
            )),
            Some(Group::Status) => Some(GroupOrder::Status(status_rank(
                t.status,
                t.status_name.as_deref(),
                statuses,
            ))),
            Some(Group::None) | None => None,
        },
        due: t.due,
        start: t.start,
        done: t.done,
        completed: completed_at(t),
        priority: t.priority,
        title: fold(&t.title),
        path: &t.path,
        project_title: t.project.as_ref().map(|p| fold(&p.title)),
    }
}

/// Assignee handles of every vault, sorted, each once.
#[must_use]
pub fn assignees(lists: impl IntoIterator<Item = Vec<String>>) -> Vec<String> {
    let mut all: Vec<String> = lists.into_iter().flatten().collect();
    all.sort();
    all.dedup();
    all
}

/// The Changes feed of every vault, newest first by time (not by the text of `at`: RFC 3339
/// times with fractions of different lengths do not sort as text, R-3.10.7), at most `limit`.
/// Entries whose `at` does not parse go last, in their order.
#[must_use]
pub fn history(
    lists: impl IntoIterator<Item = Vec<ChangeEntry>>,
    limit: Option<usize>,
) -> Vec<ChangeEntry> {
    let mut entries: Vec<(Option<jiff::Timestamp>, ChangeEntry)> = lists
        .into_iter()
        .flatten()
        .map(|e| (e.at.parse().ok(), e))
        .collect();
    // Stable, so entries at the same time keep their vault's order.
    entries.sort_by(|(a, _), (b, _)| b.cmp(a));
    let mut out: Vec<ChangeEntry> = entries.into_iter().map(|(_, e)| e).collect();
    if let Some(limit) = limit {
        out.truncate(limit);
    }
    out
}

/// Every open vault's ranked search answer as one (R-3.2.29): the hits by score, best first
/// (stable, so equal scores keep the vaults' order and each vault's own), at most `limit` (20
/// when `None`); `total` adds up; the words and filter are the first answer's (every vault read
/// the same text).
#[must_use]
pub fn search_results(
    results: impl IntoIterator<Item = SearchResult>,
    limit: Option<usize>,
) -> SearchResult {
    let mut merged = SearchResult::default();
    for (i, r) in results.into_iter().enumerate() {
        if i == 0 {
            merged.words = r.words;
            merged.filter = r.filter;
        }
        merged.total += r.total;
        merged.hits.extend(r.hits);
    }
    merged.hits.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    merged
        .hits
        .truncate(limit.unwrap_or(super::search::DEFAULT_LIMIT));
    merged
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use crate::query::SortKey;

    fn entry(at: &str) -> ChangeEntry {
        ChangeEntry {
            id: crate::history::ChangeId::new(jiff::Timestamp::UNIX_EPOCH, 1),
            vault: "v".into(),
            actor: crate::history::Actor::App,
            at: at.into(),
            op: crate::history::ChangeOp::Modify,
            paths: Vec::new(),
            undoable: true,
            reviewed: true,
            overwrote: None,
            events: Vec::new(),
            coauthors: Vec::new(),
            session: None,
        }
    }

    #[test]
    fn r_3_10_7_history_is_newest_first_by_time_not_by_text() {
        let a = vec![
            entry("2026-11-25T10:00:05.12Z"),
            entry("2026-11-25T10:00:05Z"),
        ];
        let b = vec![
            entry("2026-11-25T10:00:05.1234Z"),
            entry("2026-11-25T10:00:05.5Z"),
        ];
        let at: Vec<String> = history([a.clone(), b.clone()], None)
            .into_iter()
            .map(|e| e.at)
            .collect();
        assert_eq!(
            at,
            [
                "2026-11-25T10:00:05.5Z",
                "2026-11-25T10:00:05.1234Z",
                "2026-11-25T10:00:05.12Z",
                "2026-11-25T10:00:05Z"
            ]
        );
        // The limit keeps the newest.
        let top: Vec<String> = history([a, b], Some(1)).into_iter().map(|e| e.at).collect();
        assert_eq!(top, ["2026-11-25T10:00:05.5Z"]);
    }

    #[test]
    fn assignees_are_sorted_once_each() {
        assert_eq!(
            assignees([vec!["sam".into(), "ann".into()], vec!["sam".into()]]),
            ["ann", "sam"]
        );
    }

    fn row(vault: &str, line: u32, due: Option<u8>, project: Option<u8>) -> TaskRow {
        TaskRow {
            vault: vault.into(),
            path: crate::paths::VaultPath::new("Inbox.md").unwrap(),
            line,
            id: None,
            status: crate::model::TaskStatus::Open,
            title: format!("{vault}{line}"),
            title_marks: Vec::new(),
            tags: Vec::new(),
            due: due.map(|d| jiff::civil::date(2026, 11, 1 + i8::try_from(d % 28).unwrap())),
            due_time: None,
            done_time: None,
            cancelled_time: None,
            due_value: None,
            start: None,
            done: None,
            cancelled: None,
            priority: None,
            status_name: None,
            assignees: Vec::new(),
            project: project.map(|p| super::super::api::ProjectBrief {
                key: format!("p{p}"),
                title: format!("P{p}"),
            }),
            note_title: "Inbox".into(),
            heading_path: Vec::new(),
            recurrence: None,
            recurring: false,
            group: None,
            parent: None,
            depth: 0,
            progress: None,
            blocked: false,
            blocked_by: Vec::new(),
            hold: None,
            blocking: false,
            description: Vec::new(),
            attachments: 0,
        }
    }

    /// The default statuses (R-3.1.65).
    fn default_statuses() -> Vec<String> {
        ["In progress", "Blocked", "Waiting"]
            .map(str::to_owned)
            .to_vec()
    }

    /// A row with checkbox `checkbox` (0 open, 1 done, 2 cancelled) showing status `name` when
    /// open (R-3.10.24: none on a closed task).
    fn with_status(r: TaskRow, checkbox: u8, name: Option<&str>) -> TaskRow {
        use crate::model::TaskStatus;
        let status = match checkbox {
            0 => TaskStatus::Open,
            1 => TaskStatus::Done,
            _ => TaskStatus::Cancelled,
        };
        TaskRow {
            status,
            status_name: (status == TaskStatus::Open)
                .then(|| name.map(str::to_owned))
                .flatten(),
            ..r
        }
    }

    proptest::proptest! {
        /// R-3.6.30, R-3.2.25: whatever the vaults hold, the merged list keeps every row once and
        /// is in the list's group and sort order (status groups in the defining vault's config
        /// order), so each group is one run (one heading).
        #[test]
        fn merged_rows_are_every_row_once_in_group_order(
            vaults in proptest::collection::vec(
                proptest::collection::vec(
                    (
                        proptest::option::of(0u8..10),
                        proptest::option::of(0u8..3),
                        0u8..3,
                        proptest::option::of(0usize..5),
                    ),
                    0..8,
                ),
                0..4,
            ),
            which in 0u8..3,
        ) {
            let group = match which {
                0 => Group::Project,
                1 => Group::Due,
                _ => Group::Status,
            };
            let statuses = if group == Group::Status { default_statuses() } else { Vec::new() };
            let names = ["In progress", "Blocked", "Waiting", "Someday", "aardvark"];
            let results: Vec<(String, Result<TaskQueryResult, ApiError>)> = vaults
                .iter()
                .enumerate()
                .map(|(v, rows)| {
                    let mut rows: Vec<TaskRow> = rows
                        .iter()
                        .enumerate()
                        .map(|(i, (due, project, checkbox, name))| TaskRow {
                            group: Some(group),
                            ..with_status(
                                row(&format!("v{v}-"), u32::try_from(i).unwrap(), *due, *project),
                                *checkbox,
                                name.map(|n| names[n]),
                            )
                        })
                        .collect();
                    // Each vault's own list is already in order, as Index::query gives it.
                    rows.sort_by(|a, b| {
                        order::compare(&[SortKey::Due], &order_keys(a, Some(group), &statuses), &order_keys(b, Some(group), &statuses))
                    });
                    let mut result = listed(rows, vec![SortKey::Due], Some(group));
                    result.statuses.clone_from(&statuses);
                    (format!("v{v}"), Ok(result))
                })
                .collect();
            let merged = task_results(results).unwrap();
            if !vaults.is_empty() {
                proptest::prop_assert_eq!(&merged.statuses, &statuses);
            }
            let merged = merged.tasks.unwrap();
            let mut want: Vec<String> = vaults
                .iter()
                .enumerate()
                .flat_map(|(v, rows)| (0..rows.len()).map(move |i| format!("v{v}-{i}")))
                .collect();
            let mut got: Vec<String> = merged.iter().map(|t| t.title.clone()).collect();
            want.sort();
            got.sort();
            proptest::prop_assert_eq!(got, want);
            for pair in merged.windows(2) {
                let (a, b) = (&pair[0], &pair[1]);
                let order = order::compare(&[SortKey::Due], &order_keys(a, Some(group), &statuses), &order_keys(b, Some(group), &statuses));
                proptest::prop_assert_ne!(order, std::cmp::Ordering::Greater);
            }
            if group == Group::Status {
                // One run per status group, the runs in config order (R-3.2.25).
                let ranks: Vec<order::StatusRank> = merged
                    .iter()
                    .map(|t| status_rank(t.status, t.status_name.as_deref(), &statuses))
                    .collect();
                let mut runs = ranks;
                runs.dedup();
                let mut sorted = runs.clone();
                sorted.sort();
                sorted.dedup();
                proptest::prop_assert_eq!(runs, sorted);
            }
        }
    }

    #[test]
    fn r_3_2_25_merged_status_groups_follow_the_first_vault_s_config_order() {
        // R-3.2.25, docs/decisions/2026-11-27-all-vaults-lists-merge-by-the-first-vault-s-view-and-keep-ot.md:
        // regression, the groups were ranked by where a name first appeared in the rows of all
        // vaults, so a first vault holding only a Blocked task put Blocked above In progress,
        // and its undefined `Someday` above the second vault's defined `Waiting`.
        let status = |r: TaskRow, name: &str| with_status(r, 0, Some(name));
        let mut one = listed(
            vec![
                status(row("a", 1, None, None), "Blocked"),
                status(row("a", 2, None, None), "Someday"),
            ],
            Vec::new(),
            Some(Group::Status),
        );
        one.statuses = default_statuses();
        let mut two = listed(
            vec![
                status(row("b", 1, None, None), "In progress"),
                status(row("b", 2, None, None), "Blocked"),
                status(row("b", 3, None, None), "Waiting"),
            ],
            Vec::new(),
            Some(Group::Status),
        );
        two.statuses = default_statuses();
        let merged = task_results(named([one, two])).unwrap();
        let titles: Vec<&str> = merged
            .tasks
            .iter()
            .flatten()
            .map(|r| r.title.as_str())
            .collect();
        assert_eq!(titles, ["b1", "a1", "b2", "b3", "a2"]);
        assert_eq!(merged.statuses, default_statuses());
    }

    /// One vault's parsed list.
    fn listed(tasks: Vec<TaskRow>, sort: Vec<SortKey>, group: Option<Group>) -> TaskQueryResult {
        let tasks = tasks.into_iter().map(|r| TaskRow { group, ..r }).collect();
        TaskQueryResult {
            ok: true,
            tasks: Some(tasks),
            sort,
            group,
            ..TaskQueryResult::default()
        }
    }

    /// One vault's query that did not parse.
    fn unparsed() -> TaskQueryResult {
        TaskQueryResult {
            ok: false,
            error: Some(crate::query::parse("due:<<").unwrap_err()),
            ..TaskQueryResult::default()
        }
    }

    fn named(
        results: impl IntoIterator<Item = TaskQueryResult>,
    ) -> Vec<(String, Result<TaskQueryResult, ApiError>)> {
        results
            .into_iter()
            .enumerate()
            .map(|(i, r)| (format!("v{i}"), Ok(r)))
            .collect()
    }

    #[test]
    fn vaults_whose_views_group_differently_merge_by_the_first_one() {
        // R-3.6.30: regression, rows of a vault whose Upcoming has no `group:` line compared
        // equal to every row of a vault grouped by due date, so the order was not total (sort
        // may panic) and overdue rows were not all first; the last vault's sort keys won.
        let a = listed(
            vec![row("a", 1, Some(5), None), row("a", 2, Some(20), None)],
            vec![SortKey::Due],
            Some(Group::Due),
        );
        let b = listed(
            vec![
                row("b", 1, None, Some(1)),
                row("b", 2, Some(1), None),
                row("b", 3, Some(10), None),
            ],
            vec![SortKey::Title],
            None,
        );
        for (first, second) in [(a.clone(), b.clone()), (b, a)] {
            let merged = task_results(named([first.clone(), second])).unwrap();
            let rows = merged.tasks.unwrap();
            assert!(rows.iter().all(|r| r.group == first.group), "one grouping");
            assert_eq!(merged.group, first.group);
            assert_eq!(merged.sort, first.sort, "the first vault's sort keys");
            if first.group == Some(Group::Due) {
                let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
                assert_eq!(titles, ["b2", "a1", "b3", "a2", "b1"]);
            }
        }
        // No rows anywhere: the first vault's keys.
        assert_eq!(
            task_results(named([
                listed(Vec::new(), vec![SortKey::Due], None),
                listed(Vec::new(), vec![SortKey::Title], None)
            ]))
            .unwrap()
            .sort,
            [SortKey::Due]
        );
    }

    #[test]
    fn the_first_vault_s_view_decides_also_without_rows() {
        // R-3.6.30, docs/decisions/2026-11-27-all-vaults-lists-merge-by-the-first-vault-s-view-and-keep-ot.md:
        // regression, the first vault that returned rows decided the grouping, so the headings
        // of a personal vault's Upcoming (group: due) disappeared whenever it had no matching
        // task and a shared vault without a `group:` line answered.
        let personal = listed(Vec::new(), vec![SortKey::Due], Some(Group::Due));
        let team = listed(
            vec![row("t", 1, Some(9), None), row("t", 2, Some(3), None)],
            vec![SortKey::Title],
            None,
        );
        let merged = task_results(named([personal, team])).unwrap();
        assert_eq!(merged.group, Some(Group::Due));
        assert_eq!(merged.sort, [SortKey::Due]);
        let rows = merged.tasks.unwrap();
        assert!(rows.iter().all(|r| r.group == Some(Group::Due)));
        let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(
            titles,
            ["t2", "t1"],
            "by the first vault's sort, not the second's"
        );
    }

    #[test]
    fn a_vault_whose_query_fails_is_listed_beside_the_others_tasks() {
        // R-3.6.31: regression, the first vault whose query did not parse answered for all, so
        // one vault's broken views/Today.md hid every other vault's tasks.
        let merged = task_results(named([
            unparsed(),
            listed(vec![row("b", 1, Some(2), None)], vec![SortKey::Due], None),
            unparsed(),
        ]))
        .unwrap();
        assert!(merged.ok);
        let titles: Vec<&str> = merged
            .tasks
            .iter()
            .flatten()
            .map(|r| r.title.as_str())
            .collect();
        assert_eq!(titles, ["b1"]);
        let failed: Vec<&str> = merged.failed.iter().map(|f| f.vault.as_str()).collect();
        assert_eq!(failed, ["v0", "v2"]);
        assert_eq!(merged.failed[0].error, unparsed().error);
        // The first vault's query failed, so the first that parsed decides the grouping.
        assert_eq!(merged.sort, [SortKey::Due]);
    }

    #[test]
    fn task_results_without_a_parsed_query_answer_as_the_first_vault() {
        assert!(
            task_results(named([listed(Vec::new(), Vec::new(), None)]))
                .unwrap()
                .ok
        );
        assert_eq!(
            task_results(Vec::new()).unwrap(),
            TaskQueryResult {
                ok: true,
                tasks: Some(Vec::new()),
                ..TaskQueryResult::default()
            }
        );
        // Every vault failed: the first one's answer, as one vault's own list.
        let all_failed = task_results(named([unparsed(), unparsed()])).unwrap();
        assert_eq!(all_failed, unparsed());
        // A failure of the session itself still fails the whole list.
        assert_eq!(
            task_results(vec![
                ("a".to_owned(), Ok(unparsed())),
                ("b".to_owned(), Err(ApiError::io("x")))
            ])
            .unwrap_err()
            .code,
            "io"
        );
    }
}
