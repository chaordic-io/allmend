// SPDX-License-Identifier: AGPL-3.0-or-later
//! Insights (R-3.10.47; docs/proposals/insights.md): the link graph, note health and stats, as
//! every client asks for them. The numbers come from the index's incremental counters
//! (R-3.2.36 to R-3.2.38) and history's daily buckets (R-3.2.39), never from re-reading files;
//! every answer is bounded (a depth and a node bound, paged lists).

use std::collections::BTreeMap;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use super::api::{
    ActorDay, ActorStats, DayCount, GraphRequest, HealthItem, HealthKind, HealthPage,
    HealthRequest, Stats, StatsKind, StatsRequest, StatusChoice,
};
use super::{ApiError, Session, project_query};
use crate::history::DayCounts;
use crate::index::{
    BrokenRef, GRAPH_MAX_DEPTH, GRAPH_MAX_NODES, GraphCounts, Subgraph, TaskTotals,
};
use crate::model::{LinkSyntax, TaskStatus};
use crate::paths::VaultPath;
use crate::query::TaskView;

/// The entries of a note-health page when the caller names no limit.
pub const HEALTH_DEFAULT_LIMIT: usize = 50;
/// The most entries of a note-health page.
pub const HEALTH_MAX_LIMIT: usize = 500;
/// The months without a change after which a note is untouched, when the caller names none.
pub const UNTOUCHED_DEFAULT_MONTHS: u32 = 6;
/// The stats window when the caller names none, in days.
pub const STATS_DEFAULT_DAYS: u32 = 28;
/// The longest stats window, in days (ten years).
pub const STATS_MAX_DAYS: u32 = 3_660;
/// The most nodes an overview may be asked for.
pub const OVERVIEW_MAX_NODES: usize = 10_000;

/// A cursor's parts: `<a>\t<b>`.
fn split_cursor(cursor: &str) -> Result<(&str, &str), ApiError> {
    cursor
        .split_once('\t')
        .ok_or_else(|| ApiError::invalid("not a cursor of this list").with_field("cursor"))
}

fn cursor_path(text: &str) -> Result<VaultPath, ApiError> {
    VaultPath::new(text)
        .map_err(|_| ApiError::invalid("not a cursor of this list").with_field("cursor"))
}

fn cursor_number<T: std::str::FromStr>(text: &str) -> Result<T, ApiError> {
    text.parse()
        .map_err(|_| ApiError::invalid("not a cursor of this list").with_field("cursor"))
}

impl Session {
    /// The link graph (R-3.2.37): the neighbourhood of `centre` within `depth` links, or an
    /// overview of the notes `filter` covers, clustered by folder above the bound.
    ///
    /// # Errors
    /// `notFound` for a centre that is no note; `invalid` for a depth outside 1 to 3 or a
    /// bound of 0 or above the most allowed.
    pub fn graph(&self, request: &GraphRequest) -> Result<Subgraph, ApiError> {
        let depth = request.depth.unwrap_or(1);
        if !(1..=GRAPH_MAX_DEPTH).contains(&depth) {
            return Err(
                ApiError::invalid(format!("depth must be 1 to {GRAPH_MAX_DEPTH}"))
                    .with_field("depth"),
            );
        }
        let most = if request.centre.is_some() {
            GRAPH_MAX_NODES
        } else {
            OVERVIEW_MAX_NODES
        };
        let max_nodes = request.max_nodes.unwrap_or(GRAPH_MAX_NODES);
        if !(1..=most).contains(&max_nodes) {
            return Err(
                ApiError::invalid(format!("max_nodes must be 1 to {most}")).with_field("max_nodes")
            );
        }
        match &request.centre {
            Some(centre) => self
                .index
                .neighbourhood(centre, depth, max_nodes, request.tasks)
                .ok_or_else(|| ApiError::not_found(format!("no note `{centre}`"))),
            None => Ok(self.index.graph_overview(&request.filter, max_nodes)),
        }
    }

    /// Whether a broken link of the index names a file that is not a note (an attachment,
    /// R-3.1.59): no broken link, then.
    fn names_a_file(&self, b: &BrokenRef<'_>) -> bool {
        let syntax = if b.markdown {
            LinkSyntax::Markdown
        } else {
            LinkSyntax::Wiki
        };
        self.files
            .resolve_parts(b.source, b.kind, syntax, b.target)
            .is_some()
    }

    /// The index's broken links that name no file either, after `after`.
    fn broken_refs<'a>(
        &'a self,
        after: Option<&(VaultPath, usize)>,
    ) -> impl Iterator<Item = BrokenRef<'a>> + 'a {
        let files = !self.files.is_empty();
        self.index
            .broken_refs_after(after)
            .filter(move |b| !(files && self.names_a_file(b)))
    }

    fn title_of(&self, path: &VaultPath) -> String {
        self.index.note(path).map_or_else(String::new, |n| n.title)
    }

    fn item(&self, path: &VaultPath) -> HealthItem {
        HealthItem {
            path: path.clone(),
            title: self.title_of(path),
            backlinks: None,
            link: None,
            last_change: None,
        }
    }

    /// A page of a note-health list (R-3.2.36): orphans and untouched notes in path order
    /// (untouched: the longest untouched first), hubs most linked first, broken links by note
    /// and position. `next` continues it where it ended, so a change between pages neither
    /// repeats nor skips an entry that stayed.
    ///
    /// # Errors
    /// `invalid` for a limit of 0 or above [`HEALTH_MAX_LIMIT`], a cursor of another list, or
    /// `months` of 0; storage errors reading history.
    pub fn note_health(&self, request: &HealthRequest) -> Result<HealthPage, ApiError> {
        let limit = request.limit.unwrap_or(HEALTH_DEFAULT_LIMIT);
        if !(1..=HEALTH_MAX_LIMIT).contains(&limit) {
            return Err(
                ApiError::invalid(format!("limit must be 1 to {HEALTH_MAX_LIMIT}"))
                    .with_field("limit"),
            );
        }
        let cursor = request.cursor.as_deref();
        // One more than the page, to know whether there is a next one.
        let (items, next): (Vec<HealthItem>, Option<String>) = match request.kind {
            HealthKind::Orphans => {
                let after = cursor.map(cursor_path).transpose()?;
                let mut found: Vec<&VaultPath> = self
                    .index
                    .orphans_after(after.as_ref())
                    .take(limit + 1)
                    .collect();
                let more = found.len() > limit;
                found.truncate(limit);
                let next = more
                    .then(|| found.last().map(|p| p.as_str().to_owned()))
                    .flatten();
                (found.into_iter().map(|p| self.item(p)).collect(), next)
            }
            HealthKind::Hubs => {
                let after = cursor
                    .map(|c| {
                        let (n, p) = split_cursor(c)?;
                        Ok::<_, ApiError>((cursor_number::<u32>(n)?, cursor_path(p)?))
                    })
                    .transpose()?;
                let mut found: Vec<(&VaultPath, u32)> = self
                    .index
                    .hubs_after(after.as_ref().map(|(n, p)| (*n, p)))
                    .take(limit + 1)
                    .collect();
                let more = found.len() > limit;
                found.truncate(limit);
                let next = more
                    .then(|| found.last().map(|(p, n)| format!("{n}\t{p}")))
                    .flatten();
                let items = found
                    .into_iter()
                    .map(|(p, n)| HealthItem {
                        backlinks: Some(n),
                        ..self.item(p)
                    })
                    .collect();
                (items, next)
            }
            HealthKind::Broken => {
                let after = cursor
                    .map(|c| {
                        let (p, i) = split_cursor(c)?;
                        Ok::<_, ApiError>((cursor_path(p)?, cursor_number::<usize>(i)?))
                    })
                    .transpose()?;
                let mut found: Vec<BrokenRef<'_>> =
                    self.broken_refs(after.as_ref()).take(limit + 1).collect();
                let more = found.len() > limit;
                found.truncate(limit);
                let next = more
                    .then(|| found.last().map(|b| format!("{}\t{}", b.source, b.link)))
                    .flatten();
                let items = found
                    .into_iter()
                    .map(|b| HealthItem {
                        link: Some(self.index.broken_link(&b)),
                        ..self.item(b.source)
                    })
                    .collect();
                (items, next)
            }
            HealthKind::Untouched => self.untouched(request, cursor, limit)?,
        };
        Ok(HealthPage {
            kind: request.kind,
            items,
            next,
        })
    }

    /// Notes whose last change in history is older than `months` months (30 days each), or
    /// that history has no change of; never-changed first, then the longest untouched, then
    /// path order (R-3.2.36). Templates are none (R-3.2.36: no part of the graph).
    fn untouched(
        &self,
        request: &HealthRequest,
        cursor: Option<&str>,
        limit: usize,
    ) -> Result<(Vec<HealthItem>, Option<String>), ApiError> {
        let months = request.months.unwrap_or(UNTOUCHED_DEFAULT_MONTHS);
        if months == 0 {
            return Err(ApiError::invalid("months must be at least 1").with_field("months"));
        }
        let now = self.vault.clock().now();
        let cutoff = now
            .checked_sub(SignedDuration::from_hours(24 * 30 * i64::from(months)))
            .unwrap_or(Timestamp::MIN);
        let history = self.vault.history();
        history.refresh()?;
        // (last change in ms, or -1 for none; path): the order and the cursor.
        let after = cursor
            .map(|c| {
                let (ms, p) = split_cursor(c)?;
                Ok::<_, ApiError>((cursor_number::<i64>(ms)?, cursor_path(p)?))
            })
            .transpose()?;
        let mut found: Vec<(i64, &VaultPath, Option<Timestamp>)> = self
            .index
            .graph_notes()
            .filter_map(|p| {
                let last = history.last_touching_time(p);
                match last {
                    Some(t) if t >= cutoff => None,
                    _ => Some((last.map_or(-1, Timestamp::as_millisecond), p, last)),
                }
            })
            .filter(|(ms, p, _)| {
                after
                    .as_ref()
                    .is_none_or(|(ams, ap)| (*ms, *p) > (*ams, ap))
            })
            .collect();
        // Only the page and the one after it are sorted.
        if found.len() > limit + 1 {
            found.select_nth_unstable_by(limit, |a, b| (a.0, a.1).cmp(&(b.0, b.1)));
            found.truncate(limit + 1);
        }
        found.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
        let more = found.len() > limit;
        found.truncate(limit);
        let next = more
            .then(|| found.last().map(|(ms, p, _)| format!("{ms}\t{p}")))
            .flatten();
        let items = found
            .into_iter()
            .map(|(_, p, last)| HealthItem {
                last_change: last,
                ..self.item(p)
            })
            .collect();
        Ok((items, next))
    }

    /// Stats (R-3.2.36, R-3.2.38, R-3.2.39) over a window of days ending today.
    ///
    /// # Errors
    /// `invalid` for a window outside 1 to [`STATS_MAX_DAYS`]; `notFound` for a project key
    /// that names none; storage errors reading history.
    pub fn stats(&self, request: &StatsRequest) -> Result<Stats, ApiError> {
        let days = request.days.unwrap_or(STATS_DEFAULT_DAYS);
        if !(1..=STATS_MAX_DAYS).contains(&days) {
            return Err(
                ApiError::invalid(format!("days must be 1 to {STATS_MAX_DAYS}")).with_field("days"),
            );
        }
        let back = |to: Date| {
            to.checked_sub(jiff::Span::new().days(i64::from(days) - 1))
                .unwrap_or(to)
        };
        match request.kind {
            StatsKind::Notes => {
                let mut counts: GraphCounts = self.index.graph_counts();
                if !self.files.is_empty() {
                    counts.broken = self.broken_refs(None).count();
                }
                Ok(Stats::Notes { counts })
            }
            StatsKind::Tasks => {
                let now = self.now_zoned();
                let zone = now.time_zone().clone();
                let to = now.date();
                let from = back(to);
                let (totals, done) = match &request.project {
                    None => (
                        self.index.task_totals(to, &zone),
                        self.index.done_per_day(from, to, &zone),
                    ),
                    Some(key) => self.project_task_stats(key, from, to, &zone)?,
                };
                Ok(Stats::Tasks {
                    from,
                    to,
                    project: request.project.clone(),
                    totals,
                    done_per_day: done
                        .into_iter()
                        .map(|(day, count)| DayCount { day, count })
                        .collect(),
                })
            }
            StatsKind::Agents => self.agent_stats(request, days),
            StatsKind::Actors => {
                let to = self
                    .vault
                    .clock()
                    .now()
                    .to_zoned_datetime(TimeZone::UTC)
                    .date();
                let from = back(to);
                let config = self.config();
                let templates = config.templates().to_string();
                let buckets = self
                    .vault
                    .history()
                    .buckets(&templates, &|p| self.index.tasks_hidden(p))?;
                let mut actors: BTreeMap<&str, ActorStats> = BTreeMap::new();
                for (day, actor, counts) in buckets.range(from, to) {
                    if request.actor.as_deref().is_some_and(|a| a != actor) {
                        continue;
                    }
                    let entry = actors.entry(actor).or_insert_with(|| ActorStats {
                        actor: actor.to_owned(),
                        totals: DayCounts::default(),
                        days: Vec::new(),
                    });
                    entry.totals.add(counts);
                    entry.days.push(ActorDay {
                        day,
                        counts: *counts,
                    });
                }
                Ok(Stats::Actors {
                    from,
                    to,
                    actors: actors.into_values().collect(),
                })
            }
        }
    }

    /// A project's task stats (R-3.2.38): its tasks as `project:<key>` finds them (R-3.2.21).
    fn project_task_stats(
        &self,
        key: &str,
        from: Date,
        to: Date,
        zone: &TimeZone,
    ) -> Result<(TaskTotals, Vec<(Date, u32)>), ApiError> {
        if self.index.projects_resolved().by_key(key).is_none() {
            return Err(ApiError::not_found(format!("no project `{key}`")).with_field("project"));
        }
        // R-3.2.4: without a status term a query lists only open tasks.
        let query = self.resolve(&super::lists::with_status(
            project_query(key),
            StatusChoice::All,
            false,
            to,
        ));
        let mut totals = TaskTotals::default();
        let mut done: BTreeMap<Date, u32> = BTreeMap::new();
        let mut d = from;
        while d <= to {
            done.insert(d, 0);
            d = match d.tomorrow() {
                Ok(next) => next,
                Err(_) => break,
            };
        }
        for hit in self.index.query(&query, "", zone) {
            let Some(t) = self
                .index
                .task(&hit.path, hit.task)
                .map(|t| t.in_zone(zone))
            else {
                continue;
            };
            match t.status() {
                TaskStatus::Open => {
                    totals.open += 1;
                    if t.due_local().is_some_and(|(day, _)| day < to) {
                        totals.overdue += 1;
                    }
                }
                TaskStatus::Done => {
                    totals.done += 1;
                    if let Some(slot) = t.done_local().and_then(|(day, _)| done.get_mut(&day)) {
                        *slot += 1;
                    }
                }
                TaskStatus::Cancelled => totals.cancelled += 1,
            }
        }
        Ok((totals, done.into_iter().collect()))
    }
}
