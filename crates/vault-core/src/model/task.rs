// SPDX-License-Identifier: AGPL-3.0-or-later
//! Tasks: checkbox list items with tokens, structure and location (R-3.1.11 to R-3.1.20).

use serde::{Deserialize, Serialize};

use super::{DateValue, Estimate, KnownKey, Link, Priority, Span, Tag, Token, TokenValueError};
use crate::ids::TaskId;
use crate::paths::VaultPath;

/// A task's status, from its checkbox (R-3.1.12).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    /// `[ ]`.
    Open,
    /// `[x]` or `[X]`.
    Done,
    /// `[-]`.
    Cancelled,
}

impl TaskStatus {
    /// The status for a checkbox character, if it is one.
    #[must_use]
    pub const fn from_marker(c: char) -> Option<Self> {
        match c {
            ' ' => Some(Self::Open),
            'x' | 'X' => Some(Self::Done),
            '-' => Some(Self::Cancelled),
            _ => None,
        }
    }

    /// The canonical checkbox character (`x` for done).
    #[must_use]
    pub const fn marker(self) -> char {
        match self {
            Self::Open => ' ',
            Self::Done => 'x',
            Self::Cancelled => '-',
        }
    }
}

/// Where a task is: a line in a note (its *location*, R-3.1.19).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Location {
    /// The note.
    pub path: VaultPath,
    /// The task's own line, 1-based.
    pub line: u32,
    /// The last line of the task's subtree (subtasks and description), 1-based, inclusive.
    pub last_line: u32,
    /// The task line's bytes, without its line terminator.
    pub line_span: Span,
    /// The whole subtree: from the start of the task line to the end of its last line,
    /// including that line's terminator.
    pub span: Span,
    /// The texts of the headings the task is under, outermost first.
    pub heading_path: Vec<String>,
}

/// A line of a task's description: an indented line under it that is not part of a subtask
/// (R-3.1.20).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DescriptionLine {
    /// 1-based line number.
    pub line: u32,
    /// The line's bytes, without terminator.
    pub span: Span,
    /// The line with the task's content indentation removed.
    pub text: String,
}

/// A task parsed from a note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    /// From the checkbox.
    pub status: TaskStatus,
    /// The line text after the checkbox with tokens removed (R-3.1.15). Tags and links stay.
    pub title: String,
    /// Tags written in the title, in order.
    pub tags: Vec<Tag>,
    /// Links written in the title, in order.
    pub links: Vec<Link>,
    /// Every token on the line in written order, known and unknown (R-3.1.13).
    pub tokens: Vec<Token>,
    /// The index of the parent task in the note's task list, if this is a subtask.
    pub parent: Option<usize>,
    /// Indices of the direct subtasks in the note's task list, in order.
    pub subtasks: Vec<usize>,
    /// The description lines, in order.
    pub description: Vec<DescriptionLine>,
    /// Where the task is.
    pub location: Location,
}

impl Task {
    /// The first token with `key`, if any (R-3.1.18: the first occurrence wins).
    #[must_use]
    pub fn token(&self, key: &str) -> Option<&Token> {
        self.tokens.iter().find(|t| t.key == key)
    }

    /// Every token with `key`, in order.
    pub fn tokens_with<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a Token> + 'a {
        self.tokens.iter().filter(move |t| t.key == key)
    }

    fn value(&self, key: KnownKey) -> Option<&str> {
        self.token(key.as_str()).and_then(|t| t.value.as_deref())
    }

    fn date(&self, key: KnownKey) -> Option<DateValue> {
        self.value(key).and_then(|v| v.parse().ok())
    }

    /// The `@status` name as written, trimmed: the first `@status` with a non-empty value
    /// (R-3.1.65, R-3.1.18), whatever the checkbox says. [`Task::shown_status`] is what an open
    /// task shows.
    #[must_use]
    pub fn status_token(&self) -> Option<&str> {
        self.tokens_with(KnownKey::Status.as_str())
            .filter_map(|t| t.value.as_deref().map(str::trim))
            .find(|v| !v.is_empty())
    }

    /// The status an open task shows (R-3.1.65): its `@status` as the vault's `statuses` spell it
    /// when one equals it ignoring case, else as written; `None` without one and on a done or
    /// cancelled task, whose `@status` is ignored.
    #[must_use]
    pub fn shown_status<'a>(&'a self, statuses: &'a [String]) -> Option<&'a str> {
        if self.status != TaskStatus::Open {
            return None;
        }
        self.status_token().map(|v| status_spelling(statuses, v))
    }

    /// `@start`, if present and valid.
    #[must_use]
    pub fn start(&self) -> Option<DateValue> {
        self.date(KnownKey::Start)
    }

    /// `@due`, if present and valid.
    #[must_use]
    pub fn due(&self) -> Option<DateValue> {
        self.date(KnownKey::Due)
    }

    /// Every valid `@remind`, in order.
    #[must_use]
    pub fn reminders(&self) -> Vec<DateValue> {
        self.tokens_with(KnownKey::Remind.as_str())
            .filter_map(|t| t.value.as_deref()?.parse().ok())
            .collect()
    }

    /// The `@every` rule text, if present (parsed by `recurrence`).
    #[must_use]
    pub fn every(&self) -> Option<&str> {
        self.value(KnownKey::Every)
    }

    /// `@p`, if present and valid.
    #[must_use]
    pub fn priority(&self) -> Option<Priority> {
        self.value(KnownKey::P).and_then(|v| v.parse().ok())
    }

    /// `@est`, if present and valid.
    #[must_use]
    pub fn estimate(&self) -> Option<Estimate> {
        self.value(KnownKey::Est).and_then(|v| v.parse().ok())
    }

    /// Every `@assign` handle, in order.
    #[must_use]
    pub fn assignees(&self) -> Vec<&str> {
        self.tokens_with(KnownKey::Assign.as_str())
            .filter_map(|t| t.value.as_deref())
            .filter(|v| !v.is_empty())
            .collect()
    }

    /// Every `@blocked-by` value as written, trimmed, each once in written order, empty values
    /// left out (R-3.1.70): a set, so a repeat carries no meaning. Values that are no valid task
    /// id are kept: they are missing blockers, which lint reports.
    #[must_use]
    pub fn blocked_by(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for v in self
            .tokens_with(KnownKey::BlockedBy.as_str())
            .filter_map(|t| t.value.as_deref().map(str::trim))
        {
            if !v.is_empty() && !out.contains(&v) {
                out.push(v);
            }
        }
        out
    }

    /// The `@project` key: the first `@project` token with a non-empty value, trimmed
    /// (R-3.1.39).
    #[must_use]
    pub fn project(&self) -> Option<&str> {
        self.project_token().map(|(_, key)| key)
    }

    /// The `@project` token that names the task's project and its trimmed key (R-3.1.39).
    #[must_use]
    pub fn project_token(&self) -> Option<(&Token, &str)> {
        self.tokens_with(KnownKey::Project.as_str()).find_map(|t| {
            Some((
                t,
                t.value
                    .as_deref()
                    .map(str::trim)
                    .filter(|v| !v.is_empty())?,
            ))
        })
    }

    /// `@done`, if present and valid.
    #[must_use]
    pub fn done(&self) -> Option<DateValue> {
        self.date(KnownKey::Done)
    }

    /// `@cancelled`, if present and valid.
    #[must_use]
    pub fn cancelled(&self) -> Option<DateValue> {
        self.date(KnownKey::Cancelled)
    }

    /// `@prev`, if present and valid.
    #[must_use]
    pub fn prev(&self) -> Option<TaskId> {
        self.value(KnownKey::Prev)
            .and_then(|v| TaskId::parse(v).ok())
    }

    /// `@id`, if present and valid.
    #[must_use]
    pub fn id(&self) -> Option<TaskId> {
        self.value(KnownKey::Id).and_then(|v| TaskId::parse(v).ok())
    }

    /// Known tokens whose value is missing or invalid for their key (R-3.1.17, R-3.1.18), in
    /// order. Unknown tokens are never invalid. `@every` is only checked for being non-empty;
    /// its rule grammar belongs to `recurrence`.
    #[must_use]
    pub fn invalid_tokens(&self) -> Vec<TokenValueError> {
        self.tokens
            .iter()
            .filter_map(|t| {
                let key = t.known()?;
                let ok = t.value.as_deref().is_some_and(|v| value_is_valid(key, v));
                (!ok).then(|| TokenValueError {
                    key: t.key.clone(),
                    value: t.value.clone().unwrap_or_default(),
                })
            })
            .collect()
    }
}

/// The vault's spelling of status `name` (R-3.1.65): the status in `statuses` it equals ignoring
/// case (NFC, Unicode lower case), else `name` as written.
#[must_use]
pub fn status_spelling<'a>(statuses: &'a [String], name: &'a str) -> &'a str {
    defined_status(statuses, name).unwrap_or(name)
}

/// The status in `statuses` that `name` equals ignoring case (R-3.1.65), if any.
#[must_use]
pub fn defined_status<'a>(statuses: &'a [String], name: &str) -> Option<&'a str> {
    let name = name.trim();
    statuses
        .iter()
        .find(|s| super::fold::eq_folded(s, name))
        .map(String::as_str)
}

fn value_is_valid(key: KnownKey, v: &str) -> bool {
    match key {
        KnownKey::Start
        | KnownKey::Due
        | KnownKey::Remind
        | KnownKey::Done
        | KnownKey::Cancelled => v.parse::<DateValue>().is_ok(),
        KnownKey::P => v.parse::<Priority>().is_ok(),
        KnownKey::Est => v.parse::<Estimate>().is_ok(),
        KnownKey::Prev | KnownKey::Id => TaskId::parse(v).is_ok(),
        // Read trimmed, as [`Task::blocked_by`] reads it (R-3.1.70).
        KnownKey::BlockedBy => TaskId::parse(v.trim()).is_ok(),
        KnownKey::Every | KnownKey::Assign | KnownKey::Project | KnownKey::Status => {
            !v.trim().is_empty()
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    fn tok(key: &str, value: Option<&str>) -> Token {
        Token {
            key: key.into(),
            value: value.map(Into::into),
            span: Span::default(),
        }
    }

    fn task(tokens: Vec<Token>) -> Task {
        Task {
            status: TaskStatus::Open,
            title: "T".into(),
            tags: vec![],
            links: vec![],
            tokens,
            parent: None,
            subtasks: vec![],
            description: vec![],
            location: Location {
                path: VaultPath::new("a.md").unwrap(),
                line: 1,
                last_line: 1,
                line_span: Span::default(),
                span: Span::default(),
                heading_path: vec![],
            },
        }
    }

    #[test]
    fn r_3_1_12_status_markers() {
        // R-3.1.12
        assert_eq!(TaskStatus::from_marker(' '), Some(TaskStatus::Open));
        assert_eq!(TaskStatus::from_marker('x'), Some(TaskStatus::Done));
        assert_eq!(TaskStatus::from_marker('X'), Some(TaskStatus::Done));
        assert_eq!(TaskStatus::from_marker('-'), Some(TaskStatus::Cancelled));
        assert_eq!(TaskStatus::from_marker('/'), None);
        assert_eq!(TaskStatus::Done.marker(), 'x');
        assert_eq!(TaskStatus::Open.marker(), ' ');
        assert_eq!(TaskStatus::Cancelled.marker(), '-');
        assert_eq!(
            serde_json::to_string(&TaskStatus::Cancelled).unwrap(),
            "\"cancelled\""
        );
    }

    #[test]
    fn r_3_1_70_blocked_by_is_a_set_of_trimmed_values() {
        // R-3.1.70, R-3.1.18
        let t = task(vec![
            tok("blocked-by", Some("t-2b2b")),
            tok("blocked-by", Some(" t-1a1a ")),
            tok("blocked-by", Some("t-2b2b")),
            tok("blocked-by", Some("")),
            tok("blocked-by", None),
            tok("blocked-by", Some("nope")),
        ]);
        assert_eq!(t.blocked_by(), ["t-2b2b", "t-1a1a", "nope"]);
        let invalid: Vec<_> = t.invalid_tokens().into_iter().map(|e| e.value).collect();
        assert_eq!(invalid, ["", "", "nope"]);
        assert_eq!(task(vec![]).blocked_by(), [""; 0]);
    }

    #[test]
    fn r_3_1_18_typed_accessors_first_occurrence_wins() {
        // R-3.1.18
        let t = task(vec![
            tok("start", Some("2026-12-01")),
            tok("due", Some("2026-11-28T15:00")),
            tok("due", Some("2027-01-01")),
            tok("remind", Some("2026-11-28T09:00")),
            tok("remind", Some("bad")),
            tok("remind", Some("2026-11-28T10:00")),
            tok("every", Some("2w!")),
            tok("p", Some("high")),
            tok("est", Some("1h30m")),
            tok("assign", Some("sam")),
            tok("assign", Some("kim")),
            tok("project", Some("website")),
            tok("done", Some("2026-11-25")),
            tok("cancelled", Some("2026-11-26")),
            tok("prev", Some("t-3m9a")),
            tok("id", Some("t-8f2k")),
            tok("energy", Some("low")),
        ]);
        assert_eq!(t.start().unwrap().to_string(), "2026-12-01");
        assert_eq!(t.due().unwrap().to_string(), "2026-11-28T15:00");
        assert_eq!(t.reminders().len(), 2);
        assert_eq!(t.every(), Some("2w!"));
        assert_eq!(t.priority(), Some(Priority::High));
        assert_eq!(t.estimate().unwrap().minutes, 90);
        assert_eq!(t.assignees(), ["sam", "kim"]);
        assert_eq!(t.project(), Some("website"));
        assert_eq!(t.done().unwrap().to_string(), "2026-11-25");
        assert_eq!(t.cancelled().unwrap().to_string(), "2026-11-26");
        assert_eq!(t.prev().unwrap().as_str(), "t-3m9a");
        assert_eq!(t.id().unwrap().as_str(), "t-8f2k");
        assert_eq!(t.token("energy").unwrap().value.as_deref(), Some("low"));
        assert_eq!(t.tokens_with("due").count(), 2);
        let invalid = t.invalid_tokens();
        assert_eq!(invalid.len(), 1);
        assert_eq!(invalid[0].value, "bad");
    }

    #[test]
    fn r_3_1_65_status_shown_on_open_tasks_as_the_config_spells_it() {
        // R-3.1.65
        let statuses = vec!["In progress".to_owned(), "Blocked".to_owned()];
        let mut t = task(vec![
            tok("status", Some(" ")),
            tok("status", Some(" in PROGRESS ")),
            tok("status", Some("Blocked")),
        ]);
        assert_eq!(t.status_token(), Some("in PROGRESS"));
        assert_eq!(t.shown_status(&statuses), Some("In progress"));
        t.tokens = vec![tok("status", Some("Someday"))];
        assert_eq!(t.shown_status(&statuses), Some("Someday"));
        assert_eq!(defined_status(&statuses, "someday"), None);
        assert_eq!(defined_status(&statuses, "BLOCKED"), Some("Blocked"));
        for closed in [TaskStatus::Done, TaskStatus::Cancelled] {
            t.status = closed;
            assert_eq!(t.status_token(), Some("Someday"));
            assert_eq!(t.shown_status(&statuses), None);
        }
        t.tokens = vec![tok("status", None)];
        assert_eq!(t.status_token(), None);
        assert_eq!(t.invalid_tokens().len(), 1);
    }

    #[test]
    fn r_3_1_17_invalid_values_read_as_absent() {
        // R-3.1.17
        let t = task(vec![
            tok("due", Some("tomorrow")),
            // The numeric `@p(1)` of earlier drafts is no longer valid; the levels are `high`, `medium`
            // and `low` (R-3.1.18, docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md).
            tok("p", Some("1")),
            tok("est", None),
            tok("id", Some("x")),
            tok("prev", Some("t-")),
            tok("project", Some(" ")),
            tok("every", None),
            tok("done", None),
            tok("waiting", None),
        ]);
        assert_eq!(t.due(), None);
        assert_eq!(t.priority(), None);
        assert_eq!(t.estimate(), None);
        assert_eq!(t.id(), None);
        assert_eq!(t.prev(), None);
        assert_eq!(t.every(), None);
        assert_eq!(t.done(), None);
        let keys: Vec<_> = t.invalid_tokens().into_iter().map(|e| e.key).collect();
        assert_eq!(
            keys,
            ["due", "p", "est", "id", "prev", "project", "every", "done"]
        );
    }
}
