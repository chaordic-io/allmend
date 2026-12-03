// SPDX-License-Identifier: AGPL-3.0-or-later
//! Agent scorecards (R-3.2.42 to R-3.2.45, R-3.10.48; docs/proposals/agent-scorecards.md): each
//! agent's track record over a window, from the lifecycle table and agent day counts history's
//! buckets keep (`history::scorecard`), with the vault as it is now for what only the index
//! knows: whom a blocker is for, a task's project and tags, and whether a task counts as closed
//! with a closed task above it (R-3.2.41, the index's one rule). A task no longer in the vault
//! keeps the project and tags it was last seen with (R-3.2.45, assumed 2026-12-01, not
//! confirmed).

use std::collections::{BTreeMap, BTreeSet, HashSet};

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ToSpan};

use super::api::{
    AgentScorecard, DayCount, ScoreBy, Stats, StatsRequest, StatusChoice, WorkCounts, WorkGroup,
};
use super::{ApiError, Session, project_query};
use crate::format::ParsedNote;
use crate::history::AgentDetails;
use crate::history::scorecard::{
    AgentDay, Fate, KeyOf, Life, Lookups, REWORK_DAYS, Rate, SAME_WORK_MIN, Scorecards, Spread,
    Taking, UNDO_DAYS, agent_key, card_key, split_card_key, split_key, task_key_of,
};
use crate::ids::TaskId;
use crate::index::TaskRef;
use crate::model::agent_of;
use crate::paths::VaultPath;
use crate::project::Project;
use crate::query::eval::{names_project, tag_matches};
use crate::query::{Expr, Query, TaskView, Term};

/// A task no longer in the vault as the lifecycle last saw it (R-3.2.45, assumed 2026-12-01,
/// not confirmed): the project of the note it was last in, nearest first with the projects that
/// one rolls up into, and the tags of its title as last seen. An `@project` token it had is not
/// kept in the lifecycle, so only the note's folder gives its project.
struct LastSeen<'a> {
    projects: Vec<&'a Project>,
    tags: Vec<String>,
}

/// What one row's numbers are made from, before they are counted.
#[derive(Default)]
struct Sources<'a> {
    takings: Vec<&'a Taking>,
    days: (AgentDay, AgentDay, AgentDay),
    /// The models stated in its work.
    models: BTreeSet<String>,
    /// Whether some of its work stated none.
    unstated: bool,
}

impl Sources<'_> {
    /// Notes the model of one piece of the row's work.
    fn saw(&mut self, details: Option<&AgentDetails>) {
        match details.and_then(|d| d.model.clone()) {
            Some(m) => {
                self.models.insert(m);
            }
            None => self.unstated = true,
        }
    }
}

/// What of an agent's details a row of `by` tells apart (R-3.2.47).
fn row_details(by: ScoreBy, details: Option<&AgentDetails>) -> Option<AgentDetails> {
    match by {
        ScoreBy::Agent => None,
        ScoreBy::Model => AgentDetails {
            model: details.and_then(|d| d.model.clone()),
            ..AgentDetails::default()
        }
        .non_empty(),
        ScoreBy::Client => details.cloned().and_then(AgentDetails::non_empty),
    }
}

/// Whether work with `details` is of the model `model` asks for (none: any).
fn of_model(model: Option<&str>, details: Option<&AgentDetails>) -> bool {
    model.is_none_or(|m| details.and_then(|d| d.model.as_deref()) == Some(m))
}

impl WorkCounts {
    fn count(&mut self, t: &Taking) {
        self.taken += 1;
        self.unclaimed += u32::from(t.unclaimed);
        match t.fate {
            Fate::Finished => self.finished += 1,
            Fate::HandedBack => {
                self.handed_back += 1;
                self.released_by_others += u32::from(t.released_by_other);
                self.closed_by_others += u32::from(t.closed_by_other);
            }
            Fate::ClosedWithParent => self.closed_with_parent += 1,
            Fate::Open => self.still_open += 1,
        }
        self.went_stale += u32::from(t.went_stale);
        self.external += u32::from(t.external);
    }
}

fn count_of(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

impl Session {
    /// The task a lifecycle key names in the vault now: by `@id`, else by note and title.
    fn task_of_key(&self, key: &str) -> Option<TaskRef<'_>> {
        match split_key(key) {
            KeyOf::Place { path, title } => {
                let path = crate::paths::VaultPath::new(path).ok()?;
                let hit = self
                    .index
                    .tasks_in_note(&path)
                    .into_iter()
                    .find(|h| h.title == title)?;
                self.index.task(&hit.path, hit.task)
            }
            KeyOf::Id(id) => self.index.task_by_id(&TaskId::parse(id).ok()?),
        }
    }

    /// The lifecycle keys of the tasks a query finds, any status.
    fn keys_of(&self, filter: Expr, today: Date) -> HashSet<String> {
        let query = self.resolve(&super::lists::with_status(
            Query {
                filter: Some(filter),
                sort: vec![],
                group: None,
            },
            StatusChoice::All,
            false,
            today,
        ));
        let zone = self.now_zoned().time_zone().clone();
        self.index
            .query(&query, "", &zone)
            .into_iter()
            .map(|h| task_key_of(h.path.as_str(), &h.title, h.id.as_ref().map(TaskId::as_str)))
            .collect()
    }

    /// [`LastSeen`] of a lifecycle: its note's projects now, and its title's tags.
    fn last_seen(&self, life: &Life) -> LastSeen<'_> {
        let Ok(path) = VaultPath::new(life.path.as_str()) else {
            return LastSeen {
                projects: Vec::new(),
                tags: Vec::new(),
            };
        };
        let projects = self
            .index
            .project_chain(self.index.projects_resolved().project_at(&path));
        // The title keeps its tags (R-3.1.15); the one parser reads them back.
        let note = ParsedNote::parse(path, format!("- [ ] {}\n", life.title));
        let tags = note.tasks.first().map_or_else(Vec::new, |t| {
            t.tags.iter().map(|g| g.as_str().to_owned()).collect()
        });
        LastSeen { projects, tags }
    }

    /// The projects (`project:<key>`) and tags (`#tag`) a task is in now; for a task no longer
    /// in the vault, the ones it was last seen with ([`LastSeen`]).
    fn groups_of(&self, key: &str, cards: &Scorecards) -> Vec<String> {
        let Some(t) = self.task_of_key(key) else {
            let Some(life) = cards.tasks.get(key) else {
                return Vec::new();
            };
            let seen = self.last_seen(life);
            let mut out: Vec<String> = seen
                .projects
                .first()
                .map(|p| format!("project:{}", p.key.as_str()))
                .into_iter()
                .collect();
            out.extend(seen.tags.iter().map(|tag| format!("#{tag}")));
            return out;
        };
        let mut out: Vec<String> = t
            .project_brief()
            .map(|(k, _)| format!("project:{k}"))
            .into_iter()
            .collect();
        out.extend(t.tags().map(|tag| format!("#{tag}")));
        out
    }

    /// Whether a taking's task is in the request's project and tag: as the query language finds
    /// it (`scope`), or, no longer in the vault, as it was last seen ([`LastSeen`]).
    fn in_scope(
        &self,
        request: &StatsRequest,
        scope: Option<&HashSet<String>>,
        cards: &Scorecards,
        key: &str,
    ) -> bool {
        let Some(scope) = scope else {
            return true;
        };
        if scope.contains(key) {
            return true;
        }
        if self.task_of_key(key).is_some() {
            return false;
        }
        let Some(life) = cards.tasks.get(key) else {
            return false;
        };
        let seen = self.last_seen(life);
        let project = request.project.as_deref().is_none_or(|k| {
            seen.projects
                .iter()
                .any(|p| names_project(p.key.as_str(), &p.title, k))
        });
        let tag = request.tag.as_deref().is_none_or(|q| {
            let q = q.trim().trim_start_matches('#');
            seen.tags.iter().any(|t| tag_matches(t, q))
        });
        project && tag
    }

    /// The tasks of the request's project and tag, as the query language finds them; `None`
    /// without either.
    fn scope_of(&self, request: &StatsRequest, today: Date) -> Option<HashSet<String>> {
        let mut scope: Option<HashSet<String>> = None;
        if let Some(key) = &request.project {
            let filter = project_query(key).filter.unwrap_or(Expr::And(vec![]));
            scope = Some(self.keys_of(filter, today));
        }
        if let Some(tag) = &request.tag {
            let tag = tag.trim().trim_start_matches('#').to_owned();
            let keys = self.keys_of(Expr::Term(Term::Tag(tag)), today);
            scope = Some(match scope {
                Some(s) => s.intersection(&keys).cloned().collect(),
                None => keys,
            });
        }
        scope
    }

    /// Each agent's track record (R-3.2.42 to R-3.2.45): its takings over the window `days`
    /// ending now, narrowed by project and tag and to the same work when asked; its change
    /// counts over the same UTC days. The window starts at the UTC midnight of its first day,
    /// the answer's `from`, so the takings, the change counts and the weeks cover the same span.
    ///
    /// # Errors
    /// `notFound` for an unknown project; storage errors reading history.
    pub(super) fn agent_stats(&self, request: &StatsRequest, days: u32) -> Result<Stats, ApiError> {
        let now = self.vault.clock().now();
        let (from_day, to, from) = window(now, days);
        let today = self.now_zoned().date();
        if let Some(key) = &request.project
            && self.index.projects_resolved().by_key(key).is_none()
        {
            return Err(ApiError::not_found(format!("no project `{key}`")).with_field("project"));
        }
        let config = self.config();
        let templates = config.templates().to_string();
        let buckets = self
            .vault
            .history()
            .buckets(&templates, &|p| self.index.tasks_hidden(p))?;
        let cards: &Scorecards = &buckets.scorecards;
        let only = request
            .actor
            .as_deref()
            .map(|a| agent_key(a).unwrap_or_else(|| crate::model::fold::fold(a)));
        let scope = self.scope_of(request, today);
        let asks = |v: &str| {
            self.index
                .resolve_blocker(v)
                .map(|b| !b.assignees().any(|a| agent_of(a).is_some()))
        };
        let closed = |k: &str| self.task_of_key(k).is_some_and(|t| t.closed_by_ancestor());
        // Only the agent asked for is walked (R-3.2.46: one agent's card costs one agent's tasks).
        let takings = cards.takings_of(
            only.as_deref(),
            from,
            now,
            config.claim_stale(),
            &Lookups {
                asks: &asks,
                closed_with_parent: &closed,
            },
        );
        let model = request.model.as_deref();
        let takings: Vec<&Taking> = takings
            .iter()
            .filter(|t| self.in_scope(request, scope.as_ref(), cards, &t.key))
            .filter(|t| of_model(model, t.details.as_ref()))
            .collect();
        let sources = rows(
            cards,
            (from_day, to, now),
            only.as_deref(),
            request,
            &takings,
        );
        // Each taking's groups, looked up once.
        let groups: BTreeMap<&str, Vec<String>> = takings
            .iter()
            .map(|t| (t.key.as_str(), self.groups_of(&t.key, cards)))
            .collect();
        let same_work = request.same_work.unwrap_or(true) && only.is_none() && {
            let taking = sources.values().filter(|s| !s.takings.is_empty()).count();
            taking > 1
        };
        let common = same_work.then(|| common_groups(&sources, &groups));
        let mut agents = Vec::new();
        for (agent, s) in &sources {
            agents.push(self.scorecard(agent, s, cards, &groups, common.as_ref(), from_day, to));
        }
        agents.sort_by(|a, b| {
            (&a.agent, &a.model, &a.client, &a.client_version).cmp(&(
                &b.agent,
                &b.model,
                &b.client,
                &b.client_version,
            ))
        });
        Ok(Stats::Agents {
            from: from_day,
            to,
            project: request.project.clone(),
            tag: request.tag.clone(),
            same_work: common.map(|c| c.into_iter().collect()),
            agents,
        })
    }

    #[allow(clippy::too_many_arguments)] // one row's sources and the answer's shared parts
    fn scorecard(
        &self,
        row: &str,
        s: &Sources<'_>,
        cards: &Scorecards,
        groups: &BTreeMap<&str, Vec<String>>,
        common: Option<&BTreeSet<String>>,
        from: Date,
        to: Date,
    ) -> AgentScorecard {
        let in_common = |t: &&&Taking| {
            common.is_none_or(|c| groups[t.key.as_str()].iter().any(|g| c.contains(g)))
        };
        let compared: Vec<&Taking> = s.takings.iter().filter(in_common).copied().collect();
        let coverage =
            common.map(|_| Rate::of(count_of(compared.len()), count_of(s.takings.len())));
        let mut work = WorkCounts::default();
        let mut per_group: BTreeMap<&str, WorkCounts> = BTreeMap::new();
        for t in &compared {
            work.count(t);
            for g in &groups[t.key.as_str()] {
                per_group.entry(g.as_str()).or_default().count(t);
            }
        }
        let finished: Vec<&&Taking> = compared
            .iter()
            .filter(|t| t.fate == Fate::Finished)
            .collect();
        let claim_to_done: Vec<SignedDuration> =
            finished.iter().filter_map(|t| t.claim_to_done).collect();
        let working: Vec<SignedDuration> = finished
            .iter()
            .filter_map(|t| t.claim_to_done.map(|c| c - t.waiting))
            .collect();
        let waiting = finished
            .iter()
            .fold(SignedDuration::ZERO, |a, t| a.saturating_add(t.waiting));
        let questions: Vec<_> = compared.iter().flat_map(|t| t.questions.iter()).collect();
        let answers: Vec<SignedDuration> = questions
            .iter()
            .filter_map(|q| q.answered.map(|a| a.duration_since(q.asked)))
            .collect();
        let eligible: Vec<bool> = finished.iter().filter_map(|t| t.outcome).collect();
        let settled: Vec<bool> = finished.iter().filter_map(|t| t.reopened).collect();
        let (all, undo, rework) = &s.days;
        let (agent, details) = split_card_key(row);
        let details = details.unwrap_or_default();
        let name = cards
            .names
            .get(agent)
            .map_or_else(|| format!("agent:{agent}"), |n| format!("agent:{n}"));
        AgentScorecard {
            model: details.model,
            client: details.client,
            client_version: details.client_version,
            models: s.models.iter().cloned().collect(),
            model_unstated: s.unstated,
            claim: self
                .config()
                .claim_mode(cards.names.get(agent).map_or(agent, String::as_str)),
            agent: name,
            work,
            finish_rate: Rate::of(work.finished, work.finished + work.handed_back),
            claim_to_done: Spread::of(claim_to_done),
            working_time: Spread::of(working),
            waiting_minutes: waiting.as_secs() / 60,
            questions: count_of(questions.len()),
            answered: count_of(answers.len()),
            answer_time: Spread::of(answers),
            outcomes: Rate::of(
                count_of(eligible.iter().filter(|g| **g).count()),
                count_of(eligible.len()),
            ),
            reopened: Rate::of(
                count_of(settled.iter().filter(|r| **r).count()),
                count_of(settled.len()),
            ),
            reopened_pending: count_of(finished.len() - settled.len()),
            reopened_count: count_of(finished.iter().filter(|t| t.reopened_so_far).count()),
            changes: all.changes,
            undone: Rate::of(undo.undone, undo.changes),
            undone_pending: all.changes.saturating_sub(undo.changes),
            undone_count: all.undone,
            reworked: Rate::of(rework.lines_reworked, rework.lines_added),
            reworked_pending: all.lines_added.saturating_sub(rework.lines_added),
            reworked_count: all.lines_reworked,
            lint: Rate::of(all.lint_introduced, all.note_changes),
            lint_codes: all.lint_codes.clone(),
            finished_per_week: per_week(&finished, from, to),
            groups: per_group
                .into_iter()
                .map(|(g, counts)| WorkGroup {
                    group: g.to_owned(),
                    counts,
                })
                .collect(),
            coverage,
        }
    }
}

/// Each row's sources (R-3.2.47): the day counts from `from` to `to` (UTC days, settled by
/// `now`) of each agent, client and model the row covers, added up, and its takings; only the
/// agent `only` and the request's model.
fn rows<'a>(
    cards: &Scorecards,
    (from, to, now): (Date, Date, Timestamp),
    only: Option<&str>,
    request: &StatsRequest,
    takings: &[&'a Taking],
) -> BTreeMap<String, Sources<'a>> {
    let by = request.by.unwrap_or_default();
    let model = request.model.as_deref();
    let all_days = cards.agent_days(from, to, now, 0);
    let undo_days = cards.agent_days(from, to, now, UNDO_DAYS);
    let rework_days = cards.agent_days(from, to, now, REWORK_DAYS);
    let mut sources: BTreeMap<String, Sources<'a>> = BTreeMap::new();
    for (key, (all, _)) in &all_days {
        let (agent, details) = split_card_key(key);
        if only.is_some_and(|a| a != agent) || !of_model(model, details.as_ref()) {
            continue;
        }
        let row = card_key(agent, row_details(by, details.as_ref()).as_ref());
        let s = sources.entry(row).or_default();
        s.saw(details.as_ref());
        s.days.0.add(all);
        if let Some(d) = undo_days.get(key) {
            s.days.1.add(&d.1);
        }
        if let Some(d) = rework_days.get(key) {
            s.days.2.add(&d.1);
        }
    }
    for t in takings {
        let row = card_key(&t.agent, row_details(by, t.details.as_ref()).as_ref());
        let s = sources.entry(row).or_default();
        s.saw(t.details.as_ref());
        s.takings.push(t);
    }
    sources
}

/// The window of `days` UTC days ending `now`: its first day, its last, and the first day's
/// UTC midnight, where takings start, so they cover the days the answer names.
fn window(now: Timestamp, days: u32) -> (Date, Date, Timestamp) {
    let to = now.to_zoned_datetime(TimeZone::UTC).date();
    let from_day = to.checked_sub((i64::from(days) - 1).days()).unwrap_or(to);
    let from = from_day
        .to_datetime(jiff::civil::Time::midnight())
        .to_zoned_datetime(TimeZone::UTC)
        .map_or(Timestamp::MIN, |z| z.timestamp());
    (from_day, to, from)
}

/// The projects and tags where every agent with a taken task took at least [`SAME_WORK_MIN`]
/// (R-3.2.45).
fn common_groups(
    sources: &BTreeMap<String, Sources<'_>>,
    groups: &BTreeMap<&str, Vec<String>>,
) -> BTreeSet<String> {
    let mut per: Vec<BTreeMap<&str, u32>> = Vec::new();
    for s in sources.values().filter(|s| !s.takings.is_empty()) {
        let mut counts: BTreeMap<&str, u32> = BTreeMap::new();
        for t in &s.takings {
            for g in &groups[t.key.as_str()] {
                *counts.entry(g.as_str()).or_default() += 1;
            }
        }
        per.push(counts);
    }
    let mut names: BTreeSet<&str> = per
        .first()
        .map_or_else(BTreeSet::new, |c| c.keys().copied().collect());
    names.retain(|g| {
        per.iter()
            .all(|c| c.get(g).copied().unwrap_or(0) >= SAME_WORK_MIN)
    });
    names.into_iter().map(str::to_owned).collect()
}

/// Finished tasks per week (UTC), weeks counted back from `to`, oldest first, each named by its
/// first day (the first week may be shorter, starting at `from`).
fn per_week(finished: &[&&Taking], from: Date, to: Date) -> Vec<DayCount> {
    let mut weeks: Vec<DayCount> = Vec::new();
    let mut end = to;
    loop {
        let start = end.checked_sub(6.days()).unwrap_or(from).max(from);
        weeks.push(DayCount {
            day: start,
            count: 0,
        });
        if start <= from {
            break;
        }
        end = match start.yesterday() {
            Ok(d) => d,
            Err(_) => break,
        };
    }
    weeks.reverse();
    for t in finished {
        let Some(day) = t
            .finished
            .map(|f| f.to_zoned_datetime(TimeZone::UTC).date())
        else {
            continue;
        };
        if let Some(w) = weeks.iter_mut().rev().find(|w| w.day <= day) {
            w.count += 1;
        }
    }
    weeks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn r_3_10_48_weeks_count_back_from_today_the_first_one_shorter() {
        let w = per_week(
            &[],
            jiff::civil::date(2026, 11, 3),
            jiff::civil::date(2026, 11, 30),
        );
        let days: Vec<Date> = w.iter().map(|d| d.day).collect();
        assert_eq!(
            days,
            vec![
                jiff::civil::date(2026, 11, 3),
                jiff::civil::date(2026, 11, 10),
                jiff::civil::date(2026, 11, 17),
                jiff::civil::date(2026, 11, 24)
            ]
        );
        let w = per_week(
            &[],
            jiff::civil::date(2026, 11, 30),
            jiff::civil::date(2026, 11, 30),
        );
        assert_eq!(w.len(), 1);
    }
}
