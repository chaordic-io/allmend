// SPDX-License-Identifier: AGPL-3.0-or-later
//! Task lists with the "To do · Done · All" choice (R-3.10.18), the fields a task added to a list
//! takes from it (R-3.10.19), a project page's order (R-3.10.20) and the rule data of recurring
//! rows (R-3.10.21).

use jiff::civil::Date;

use super::api::{
    BuiltinView, Recurrence, RepeatData, StatusChoice, TaskDefaults, TaskQuery, TaskQueryResult,
};
use super::{ApiError, Session, project_query};
use crate::index::TreeRule;
use crate::model::{DateValue, TaskStatus};
use crate::query::{
    Assignee, Comparison, DateAnchor, DateField, DateSpec, Expr, FieldValue, Group, ProjectSpec,
    Query, SortKey, StatusSpec, Term, parse as parse_query,
};
use crate::recurrence::{MonthDay, Nth, Repeat, Rule, Unit};
use crate::vault::{TODAY_MD, UPCOMING_MD};

/// The top-level conjuncts of a filter: its operands when it is an `And`, else itself.
pub(super) fn conjuncts(filter: Option<Expr>) -> Vec<Expr> {
    match filter {
        None => Vec::new(),
        Some(Expr::And(items)) => items,
        Some(e) => vec![e],
    }
}

/// A filter from conjuncts (the `And` invariant: at least two operands).
pub(super) fn conjoin(mut items: Vec<Expr>) -> Option<Expr> {
    match items.len() {
        0 => None,
        1 => items.pop(),
        _ => Some(Expr::And(items)),
    }
}

/// Every term of an expression, at any depth.
fn terms(e: &Expr) -> Vec<&Term> {
    match e {
        Expr::Term(t) => vec![t],
        Expr::Not(inner) => terms(inner),
        Expr::And(items) | Expr::Or(items) => items.iter().flat_map(terms).collect(),
    }
}

fn is_open(e: &Expr) -> bool {
    matches!(e, Expr::Term(Term::Status(TaskStatus::Open)))
}

/// Whether the query names a status the choice cannot replace (R-3.10.18): any status term other
/// than a top-level `is:open`.
pub(super) fn status_fixed(query: &Query) -> bool {
    conjuncts(query.filter.clone())
        .iter()
        .filter(|e| !is_open(e))
        .flat_map(terms)
        .any(|t| matches!(t, Term::Status(_)))
}

fn status(s: TaskStatus) -> Expr {
    Expr::Term(Term::Status(s))
}

/// Done tasks done on `day`, and cancelled tasks cancelled on it.
fn completed_on(day: Date) -> Expr {
    Expr::Or(vec![
        Expr::And(vec![
            status(TaskStatus::Done),
            Expr::Term(Term::Date {
                field: DateField::Done,
                spec: DateSpec::Compare {
                    op: Comparison::Eq,
                    anchor: DateAnchor::Date(day),
                },
            }),
        ]),
        Expr::And(vec![
            status(TaskStatus::Cancelled),
            Expr::Term(Term::Field {
                name: "cancelled".to_owned(),
                op: Comparison::Eq,
                value: FieldValue::Date(day),
            }),
        ]),
    ])
}

/// `query` with its status term replaced by `choice` (R-3.10.18). In "Done", the list is ordered
/// by completion, newest first, and a list grouped by due date is grouped by completion day;
/// Today in "Done" is what was completed today.
pub(super) fn with_status(
    mut query: Query,
    choice: StatusChoice,
    today_view: bool,
    today: Date,
) -> Query {
    let mut items: Vec<Expr> = conjuncts(query.filter.take())
        .into_iter()
        .filter(|e| !is_open(e))
        .collect();
    match choice {
        StatusChoice::Open => items.push(status(TaskStatus::Open)),
        // R-3.2.4: a filter with no status term lists only open tasks, so "All" names them all.
        StatusChoice::All => items.push(Expr::Or(vec![
            status(TaskStatus::Open),
            status(TaskStatus::Done),
            status(TaskStatus::Cancelled),
        ])),
        StatusChoice::Done => {
            if today_view {
                items = vec![completed_on(today)];
            } else {
                items.push(Expr::Or(vec![
                    status(TaskStatus::Done),
                    status(TaskStatus::Cancelled),
                ]));
            }
            query.sort = vec![SortKey::Completed];
            if query.group == Some(Group::Due) {
                query.group = Some(Group::Done);
            }
        }
    }
    query.filter = conjoin(items);
    query
}

/// `query` with its status term asking for done and cancelled tasks, its order and groups as
/// written: what a ticked subtask must match to show in To do (R-3.2.41).
fn with_closed(mut query: Query) -> Query {
    let mut items: Vec<Expr> = conjuncts(query.filter.take())
        .into_iter()
        .filter(|e| !is_open(e))
        .collect();
    items.push(Expr::Or(vec![
        status(TaskStatus::Done),
        status(TaskStatus::Cancelled),
    ]));
    query.filter = conjoin(items);
    query
}

/// The simple fields a query fixes, when unambiguous (R-3.10.19, proposal §Q8): one `due:` day,
/// one `#tag`, one `p:`, one `project:`, each a top-level term that is the only one of its kind.
fn fixed_fields(session: &Session, query: &Query, today: Date) -> TaskDefaults {
    let top = conjuncts(query.filter.clone());
    let all: Vec<&Term> = top.iter().flat_map(terms).collect();
    let only = |pred: &dyn Fn(&Term) -> bool| -> Option<&Term> {
        let mut found = top.iter().filter_map(|e| match e {
            Expr::Term(t) if pred(t) => Some(t),
            _ => None,
        });
        let first = found.next()?;
        (all.iter().filter(|t| pred(t)).count() == 1).then_some(first)
    };
    let mut d = TaskDefaults::default();
    if let Some(Term::Date {
        spec: DateSpec::Compare {
            op: Comparison::Eq,
            anchor,
        },
        ..
    }) = only(&|t| {
        matches!(
            t,
            Term::Date {
                field: DateField::Due,
                ..
            }
        )
    }) {
        d.due = match anchor {
            DateAnchor::Today => Some(today),
            DateAnchor::Tomorrow => today.tomorrow().ok(),
            DateAnchor::Yesterday => today.yesterday().ok(),
            DateAnchor::Date(day) => Some(*day),
        };
    }
    if let Some(Term::Tag(tag)) = only(&|t| matches!(t, Term::Tag(_))) {
        d.tag = Some(tag.clone());
    }
    if let Some(Term::Priority {
        op: Comparison::Eq,
        value,
    }) = only(&|t| matches!(t, Term::Priority { .. }))
    {
        d.priority = Some(*value);
    }
    if let Some(Term::StatusName(StatusSpec::Named(name))) =
        only(&|t| matches!(t, Term::StatusName(_)))
    {
        d.status = session.defined_status(name).ok();
    }
    if let Some(Term::Project(ProjectSpec::Named(name))) = only(&|t| matches!(t, Term::Project(_)))
    {
        let projects = session.index.projects_resolved();
        d.project = projects
            .by_key(name)
            .or_else(|| projects.by_name(name))
            .map(|p| p.key.as_str().to_owned());
    }
    d
}

/// The rule data a client words (R-3.10.21).
pub(crate) fn repeat_data(repeat: &Repeat) -> RepeatData {
    match repeat {
        Repeat::Day => RepeatData::Day,
        Repeat::Weekday => RepeatData::Weekday,
        Repeat::Weekdays(days) => RepeatData::Weekdays {
            days: days.iter().map(|d| day_name(*d).to_owned()).collect(),
        },
        Repeat::Interval { n, unit } => RepeatData::Interval {
            n: *n,
            unit: match unit {
                Unit::Day => "day",
                Unit::Week => "week",
                Unit::Month => "month",
                Unit::Year => "year",
            }
            .to_owned(),
        },
        Repeat::MonthOn { every, on } => match on {
            MonthDay::Day(day) => RepeatData::MonthOn {
                every: *every,
                day: *day,
            },
            MonthDay::Last => RepeatData::MonthLast { every: *every },
            MonthDay::Weekday(nth, day) => RepeatData::MonthWeekday {
                every: *every,
                nth: nth.as_str().to_owned(),
                day: day_name(*day).to_owned(),
            },
        },
        Repeat::YearOn { month, day } => RepeatData::YearOn {
            month: *month,
            day: *day,
        },
    }
}

/// The day names of [`RepeatData::Weekdays`], Monday first.
const DAY_NAMES: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

/// A weekday's name in [`RepeatData`]: `mon` … `sun`.
fn day_name(d: jiff::civil::Weekday) -> &'static str {
    DAY_NAMES[usize::from(d.to_monday_zero_offset().unsigned_abs())]
}

/// The weekday a [`RepeatData`] day name names.
fn day_of(name: &str) -> Option<jiff::civil::Weekday> {
    let i = DAY_NAMES.iter().position(|n| *n == name)?;
    jiff::civil::Weekday::from_monday_zero_offset(i8::try_from(i).ok()?).ok()
}

/// The canonical `@every` text of a rule given by its parts (R-3.10.21): the inverse of
/// [`repeat_data`], checked by parsing the text back.
///
/// # Errors
/// `invalid` for parts no rule has (an unknown day or unit, `n` of 0, a day out of range).
pub(crate) fn rule_text(repeat: &RepeatData, from_completion: bool) -> Result<String, ApiError> {
    let bad = |what: &str| ApiError::invalid(format!("not a repeat rule: {what}"));
    let repeat = match repeat {
        RepeatData::Day => Repeat::Day,
        RepeatData::Weekday => Repeat::Weekday,
        RepeatData::Weekdays { days } => {
            let mut list = Vec::new();
            for d in days {
                let day = day_of(d).ok_or_else(|| bad(&format!("day `{d}`")))?;
                if !list.contains(&day) {
                    list.push(day);
                }
            }
            if list.is_empty() {
                return Err(bad("no days"));
            }
            list.sort_by_key(|d| d.to_monday_zero_offset());
            Repeat::Weekdays(list)
        }
        RepeatData::Interval { n, unit } => Repeat::Interval {
            n: *n,
            unit: match unit.as_str() {
                "day" => Unit::Day,
                "week" => Unit::Week,
                "month" => Unit::Month,
                "year" => Unit::Year,
                other => return Err(bad(&format!("unit `{other}`"))),
            },
        },
        RepeatData::MonthOn { every, day } => Repeat::MonthOn {
            every: *every,
            on: MonthDay::Day(*day),
        },
        RepeatData::MonthLast { every } => Repeat::MonthOn {
            every: *every,
            on: MonthDay::Last,
        },
        RepeatData::MonthWeekday { every, nth, day } => Repeat::MonthOn {
            every: *every,
            on: MonthDay::Weekday(
                Nth::from_word(nth).ok_or_else(|| bad(&format!("ordinal `{nth}`")))?,
                day_of(day).ok_or_else(|| bad(&format!("day `{day}`")))?,
            ),
        },
        RepeatData::YearOn { month, day } => Repeat::YearOn {
            month: *month,
            day: *day,
        },
    };
    let text = Rule {
        repeat,
        from_completion,
    }
    .to_string();
    // The parser is the rule's one definition: parts it would not read back are refused.
    match text.parse::<Rule>() {
        Ok(rule) if rule.to_string() == text => Ok(text),
        _ => Err(bad(&text)),
    }
}

/// A task's `@every` rule as data, with the due date completing it on `today` gives the next
/// instance (R-3.1.33), as a date in the viewer's `zone`; `None` when it has no rule that reads.
pub(crate) fn recurrence(
    every: Option<&str>,
    due: Option<&str>,
    today: Date,
    zone: &jiff::tz::TimeZone,
) -> Option<Recurrence> {
    let rule: Rule = every?.parse().ok()?;
    let base = due.and_then(|v| v.parse::<DateValue>().ok());
    let next = crate::recurrence::next_due(&rule, base, today, zone).local_date(zone);
    Some(Recurrence {
        rule: rule.to_string(),
        repeat: repeat_data(&rule.repeat),
        from_completion: rule.from_completion,
        next: Some(next),
    })
}

impl Session {
    /// The tasks of a list (R-3.10.5) with the status choice (R-3.10.18): `None` lists what the
    /// query asks for; a choice replaces its status term, unless the query names another status
    /// (`status_fixed`). The result carries the fields a task added to the list takes
    /// (R-3.10.19). A project's list shows its `index.md`'s tasks first, then the other notes'
    /// in path order (R-3.10.20).
    ///
    /// # Errors
    /// Never for now; the result carries a query's parse error.
    pub fn query_tasks_with(
        &self,
        list: &TaskQuery,
        choice: Option<StatusChoice>,
    ) -> Result<TaskQueryResult, ApiError> {
        self.query_tasks_for(list, choice, None)
    }

    /// [`Session::query_tasks_with`] with the list's "Assigned to" choice (R-3.10.28): `assign`
    /// is the `assign:` term (`assign:<handle>`, `assign:me`, `assign:none`, R-3.2.13) the
    /// list's filter is narrowed by, joined with the whole of it by `and`; `None` is everyone.
    ///
    /// # Errors
    /// Never for now; the result carries a query's parse error.
    pub fn query_tasks_for(
        &self,
        list: &TaskQuery,
        choice: Option<StatusChoice>,
        assign: Option<&Assignee>,
    ) -> Result<TaskQueryResult, ApiError> {
        let today = self.today();
        let parsed = match list {
            TaskQuery::Builtin {
                view: BuiltinView::Inbox,
            } => Ok(Query::inbox()),
            TaskQuery::Builtin {
                view: BuiltinView::Today,
            } => parse_query(&self.builtin_text("Today", TODAY_MD)),
            TaskQuery::Builtin {
                view: BuiltinView::Upcoming,
            } => parse_query(&self.builtin_text("Upcoming", UPCOMING_MD)),
            TaskQuery::Project { key } => Ok(project_query(key)),
            TaskQuery::Query { text, .. } => parse_query(text),
        };
        let query = match parsed {
            Ok(q) => q,
            Err(e) => {
                return Ok(TaskQueryResult {
                    ok: false,
                    error: Some(e),
                    ..TaskQueryResult::default()
                });
            }
        };
        let defaults = match list {
            TaskQuery::Builtin {
                view: BuiltinView::Today,
            } => TaskDefaults {
                due: Some(today),
                ..TaskDefaults::default()
            },
            TaskQuery::Project { key } => TaskDefaults {
                project: Some(key.clone()),
                ..TaskDefaults::default()
            },
            TaskQuery::Query { .. } => fixed_fields(self, &query, today),
            TaskQuery::Builtin { .. } => TaskDefaults::default(),
        };
        let fixed = status_fixed(&query);
        let today_view = matches!(
            list,
            TaskQuery::Builtin {
                view: BuiltinView::Today
            }
        );
        let mut query = query;
        if let Some(who) = assign {
            let mut items = conjuncts(query.filter.take());
            items.push(Expr::Term(Term::Assign(who.clone())));
            query.filter = conjoin(items);
        }
        // The choice applies by tree (R-3.2.41): To do also shows the ticked subtasks of an open
        // parent it lists, as far as the rest of the query matches them; Done leaves them out.
        let ticked = match choice {
            Some(StatusChoice::Open) if !fixed => Some(self.resolve(&with_closed(query.clone()))),
            _ => None,
        };
        let rule = match (choice, &ticked) {
            (_, Some(q)) => TreeRule::ToDo { ticked: q },
            (Some(StatusChoice::Done), _) if !fixed => TreeRule::Done,
            _ => TreeRule::AsWritten,
        };
        let query = match choice {
            Some(c) if !fixed => with_status(query, c, today_view, today),
            _ => query,
        };
        let resolved = self.resolve(&query);
        let limit = match list {
            TaskQuery::Query { limit, .. } => *limit,
            _ => None,
        };
        let mut tasks = self.rows(&resolved, rule, limit);
        if let TaskQuery::Project { key } = list
            && query.sort.is_empty()
            && let Some(p) = self.index.projects_resolved().by_key(key)
        {
            // Stable: the index.md's tasks keep their order, as do the others'.
            tasks.sort_by_key(|t| t.path != p.note);
        }
        let group = resolved.group.filter(|g| *g != Group::None);
        Ok(TaskQueryResult {
            ok: true,
            tasks: Some(tasks),
            group,
            statuses: if group == Some(Group::Status) {
                self.vault.config().statuses()
            } else {
                Vec::new()
            },
            sort: query.sort,
            status_fixed: fixed,
            defaults: (!defaults.is_empty()).then_some(defaults),
            ..TaskQueryResult::default()
        })
    }
}

impl Session {
    /// Moves every single-note project to its own folder as `actor` (`lint --fix`, R-3.1.56):
    /// `<projects>/<Name>/index.md`, links rewritten, with the key it had written into it first
    /// when it has none ([`crate::lint::ProjectMove`]). A note whose folder is taken, one with
    /// git's markers, or one whose move would rewrite a note with git's markers (R-3.1.87), is
    /// left for a person, and lint keeps reporting it.
    ///
    /// # Errors
    /// Storage errors; a conflict that outlasted the retries.
    pub fn fix_project_notes(
        &mut self,
        actor: &crate::history::Actor,
    ) -> Result<super::api::ApplyResult, ApiError> {
        let moves = {
            let config = self.vault.config();
            let set = crate::ops::NoteSet::from_refs(self.notes.values(), config.inbox.clone());
            // A note with git's markers is left for a person (R-3.1.56, R-3.1.87; assumed
            // 2026-12-03, not confirmed): neither the project note nor any note whose links or
            // keys the move would rewrite may be marked, so a project linked from a marked note
            // stays where it is too.
            let marked = |p: &crate::paths::VaultPath| {
                set.get(p)
                    .is_some_and(|n| crate::sync_tools::markers::has_markers(n.source()))
            };
            crate::lint::project_moves(&set)
                .into_iter()
                .filter(|m| {
                    if marked(&m.from) {
                        return false;
                    }
                    let moves = std::collections::BTreeMap::from([(m.from.clone(), m.to.clone())]);
                    let touched = [
                        crate::ops::keep_project_keys(&set, &moves, None),
                        crate::ops::rename_note_links(&set, &m.from, &m.to),
                    ];
                    // An outcome that fails here fails the move itself, which reports it.
                    !touched
                        .iter()
                        .flatten()
                        .flat_map(|o| &o.changes)
                        .any(|c| marked(c.path()))
                })
                .collect::<Vec<_>>()
        };
        let mut result = super::api::ApplyResult::default();
        for m in moves {
            if let Some(key) = &m.key {
                let from = m.from.clone();
                self.run(
                    &|set, _| {
                        let note = set.note(&from)?;
                        Ok(crate::ops::OpOutcome {
                            changes: vec![crate::ops::FileChange::Edit {
                                path: from.clone(),
                                edits: vec![note.set_frontmatter_field("key", key)?],
                            }],
                            ..crate::ops::OpOutcome::default()
                        })
                    },
                    actor,
                    &mut result,
                )?;
            }
            self.rename_note(&m.from, &m.to, actor, &mut result)?;
        }
        Ok(result)
    }
}
