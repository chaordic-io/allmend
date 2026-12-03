// SPDX-License-Identifier: AGPL-3.0-or-later
//! Task metadata tokens `@key(value)` and `@key` (R-3.1.13 to R-3.1.18).

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use super::Span;

/// A token on a task line, as written. Unknown keys are kept like known ones (R-3.1.16).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Token {
    /// The key, without `@` (`due`). Case-sensitive: `@Due` is an unknown key.
    pub key: String,
    /// The text between the parentheses, exactly as written; `None` for a flag (`@waiting`).
    pub value: Option<String>,
    /// The bytes of the whole token (`@due(2026-11-28)`) in the note, or in the line when the
    /// token came from [`crate::format::parse_task_line`].
    pub span: Span,
}

impl Token {
    /// The token's text in canonical form (`@key(value)` or `@key`).
    #[must_use]
    pub fn text(&self) -> String {
        match &self.value {
            Some(v) => format!("@{}({v})", self.key),
            None => format!("@{}", self.key),
        }
    }

    /// The known key this token has, if any.
    #[must_use]
    pub fn known(&self) -> Option<KnownKey> {
        self.key.parse().ok()
    }

    /// The token's position in the canonical order: its key's [`KnownKey::rank`], or after
    /// every known key for an unknown one (R-3.1.16).
    #[must_use]
    pub fn rank(&self) -> usize {
        self.known().map_or(KnownKey::ALL.len(), KnownKey::rank)
    }
}

/// The keys with a meaning in 01's token table, in canonical order (R-3.1.16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KnownKey {
    /// `@status(name)`: an open task's in-between status (R-3.1.65).
    Status,
    /// `@start(date)`.
    Start,
    /// `@due(date)`.
    Due,
    /// `@remind(datetime)`, repeatable.
    Remind,
    /// `@every(rule)`.
    Every,
    /// `@p(high|medium|low)`.
    P,
    /// `@est(duration)`.
    Est,
    /// `@assign(handle)`, repeatable.
    Assign,
    /// `@blocked-by(id)`, repeatable: a task this one waits on (R-3.1.70).
    #[serde(rename = "blocked-by")]
    BlockedBy,
    /// `@project(key)`.
    Project,
    /// `@done(date)`.
    Done,
    /// `@cancelled(date)`.
    Cancelled,
    /// `@prev(id)`.
    Prev,
    /// `@id(id)`.
    Id,
}

impl KnownKey {
    /// Every known key, in canonical order.
    pub const ALL: [KnownKey; 14] = [
        Self::Status,
        Self::Start,
        Self::Due,
        Self::Remind,
        Self::Every,
        Self::P,
        Self::Est,
        Self::Assign,
        Self::BlockedBy,
        Self::Project,
        Self::Done,
        Self::Cancelled,
        Self::Prev,
        Self::Id,
    ];

    /// The key as written (`due`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Status => "status",
            Self::Start => "start",
            Self::Due => "due",
            Self::Remind => "remind",
            Self::Every => "every",
            Self::P => "p",
            Self::Est => "est",
            Self::Assign => "assign",
            Self::BlockedBy => "blocked-by",
            Self::Project => "project",
            Self::Done => "done",
            Self::Cancelled => "cancelled",
            Self::Prev => "prev",
            Self::Id => "id",
        }
    }

    /// Position in the canonical order, from 0.
    #[must_use]
    pub const fn rank(self) -> usize {
        self as usize
    }

    /// Whether a task may carry this token more than once (`@remind`, `@assign`,
    /// `@blocked-by`).
    #[must_use]
    pub const fn repeatable(self) -> bool {
        matches!(self, Self::Remind | Self::Assign | Self::BlockedBy)
    }

    /// Whether this token's time is a caller's local time stored in UTC (R-3.1.62): `@start`,
    /// `@due`, `@remind`. `@done` and `@cancelled` are dates only.
    #[must_use]
    pub const fn takes_times(self) -> bool {
        matches!(self, Self::Start | Self::Due | Self::Remind)
    }

    /// Whether the key `key` as written is one that [`KnownKey::takes_times`].
    #[must_use]
    pub fn key_takes_times(key: &str) -> bool {
        key.parse::<Self>().is_ok_and(Self::takes_times)
    }
}

impl FromStr for KnownKey {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL.into_iter().find(|k| k.as_str() == s).ok_or(())
    }
}

impl fmt::Display for KnownKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Why a token's value is not valid for its key.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{value}` is not a valid value for @{key}")]
pub struct TokenValueError {
    /// The token key.
    pub key: String,
    /// The offending value.
    pub value: String,
}

/// A priority (R-3.1.18): `@p(high)`, `@p(medium)` or `@p(low)`; serialised as the name. The
/// order is by importance, highest first, so sorting ascending puts high first (R-3.2.25)
/// (docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    /// `@p(high)`.
    High,
    /// `@p(medium)`.
    Medium,
    /// `@p(low)`.
    Low,
}

impl Priority {
    /// Every level, highest first.
    pub const ALL: [Priority; 3] = [Self::High, Self::Medium, Self::Low];

    /// The value as written (`high`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
        }
    }

    /// How important it is: 3 for high, 2 for medium, 1 for low, so a greater number is a higher
    /// priority (`p:>=medium`, R-3.2.7).
    #[must_use]
    pub const fn importance(self) -> u8 {
        match self {
            Self::High => 3,
            Self::Medium => 2,
            Self::Low => 1,
        }
    }
}

impl FromStr for Priority {
    type Err = ();
    /// Exactly `high`, `medium` or `low`, in lower case.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL.into_iter().find(|p| p.as_str() == s).ok_or(())
    }
}

impl fmt::Display for Priority {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// An estimate in whole minutes, written `30m`, `2h` or `1h30m` (R-3.1.18). Serialised as the
/// number of minutes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Estimate {
    /// Total minutes.
    pub minutes: u32,
}

impl FromStr for Estimate {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        fn number(s: &str) -> Option<u32> {
            (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
                .then(|| s.parse().ok())
                .flatten()
        }
        let (hours, rest) = match s.split_once('h') {
            Some((h, rest)) => (Some(number(h).ok_or(())?), rest),
            None => (None, s),
        };
        let minutes = if rest.is_empty() {
            None
        } else {
            Some(number(rest.strip_suffix('m').ok_or(())?).ok_or(())?)
        };
        if hours.is_none() && minutes.is_none() {
            return Err(());
        }
        let total = hours
            .unwrap_or(0)
            .checked_mul(60)
            .and_then(|h| h.checked_add(minutes.unwrap_or(0)))
            .ok_or(())?;
        Ok(Self { minutes: total })
    }
}

impl fmt::Display for Estimate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (h, m) = (self.minutes / 60, self.minutes % 60);
        match (h, m) {
            (0, m) => write!(f, "{m}m"),
            (h, 0) => write!(f, "{h}h"),
            (h, m) => write!(f, "{h}h{m}m"),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn r_3_1_16_canonical_order_of_known_keys() {
        // R-3.1.16 (`status` first, R-3.1.65; `blocked-by` after `assign`, R-3.1.70, which
        // added it to this list)
        let names: Vec<_> = KnownKey::ALL.iter().map(|k| k.as_str()).collect();
        assert_eq!(
            names,
            [
                "status",
                "start",
                "due",
                "remind",
                "every",
                "p",
                "est",
                "assign",
                "blocked-by",
                "project",
                "done",
                "cancelled",
                "prev",
                "id"
            ]
        );
        for (i, k) in KnownKey::ALL.iter().enumerate() {
            assert_eq!(k.rank(), i);
            assert_eq!(k.as_str().parse::<KnownKey>(), Ok(*k));
            assert_eq!(k.to_string(), k.as_str());
        }
        assert!("Due".parse::<KnownKey>().is_err());
        assert!(KnownKey::Remind.repeatable() && KnownKey::Assign.repeatable());
        assert!(KnownKey::BlockedBy.repeatable());
        assert_eq!(
            serde_json::to_string(&KnownKey::BlockedBy).unwrap(),
            "\"blocked-by\""
        );
        assert!(!KnownKey::Due.repeatable());
        let timed: Vec<&str> = KnownKey::ALL
            .into_iter()
            .filter(|k| KnownKey::key_takes_times(k.as_str()))
            .map(KnownKey::as_str)
            .collect();
        assert_eq!(timed, ["start", "due", "remind"]);
        assert!(!KnownKey::key_takes_times("done") && !KnownKey::key_takes_times("x"));
        let unknown = Token {
            key: "energy".into(),
            value: Some("low".into()),
            span: Span::default(),
        };
        // 14 known keys since `blocked-by` (R-3.1.70); it was 13 before.
        assert_eq!(unknown.rank(), 14);
        assert_eq!(unknown.known(), None);
        assert_eq!(unknown.text(), "@energy(low)");
        let flag = Token {
            key: "waiting".into(),
            value: None,
            span: Span::default(),
        };
        assert_eq!(flag.text(), "@waiting");
    }

    #[test]
    fn r_3_1_18_priority() {
        // R-3.1.18: three named levels (docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md;
        // this test read the digits 1 to 4 before it).
        for (s, p) in [
            ("high", Priority::High),
            ("medium", Priority::Medium),
            ("low", Priority::Low),
        ] {
            assert_eq!(s.parse::<Priority>(), Ok(p));
            assert_eq!(p.to_string(), s);
            assert_eq!(serde_json::to_string(&p).unwrap(), format!("\"{s}\""));
        }
        for bad in ["1", "4", "High", "HIGH", "", " high", "urgent", "med"] {
            assert!(bad.parse::<Priority>().is_err(), "{bad}");
        }
        assert!(serde_json::from_str::<Priority>("1").is_err());
        assert!(Priority::High < Priority::Medium && Priority::Medium < Priority::Low);
        assert!(Priority::High.importance() > Priority::Low.importance());
    }

    #[test]
    fn r_3_1_18_estimate() {
        // R-3.1.18
        for (s, m) in [
            ("30m", 30),
            ("2h", 120),
            ("1h30m", 90),
            ("0m", 0),
            ("90m", 90),
        ] {
            assert_eq!(s.parse::<Estimate>().unwrap().minutes, m, "{s}");
        }
        for bad in [
            "",
            "h",
            "m",
            "30",
            "1h30",
            "1d",
            "1.5h",
            "-1m",
            "1h 30m",
            "99999999999h",
            "h30m",
        ] {
            assert!(bad.parse::<Estimate>().is_err(), "{bad}");
        }
        for (m, s) in [(30, "30m"), (120, "2h"), (90, "1h30m")] {
            assert_eq!(Estimate { minutes: m }.to_string(), s);
        }
        assert_eq!(
            serde_json::to_string(&Estimate { minutes: 5 }).unwrap(),
            "5"
        );
        let e = TokenValueError {
            key: "p".into(),
            value: "9".into(),
        };
        assert!(e.to_string().contains("@p"));
    }
}
