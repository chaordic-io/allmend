// SPDX-License-Identifier: AGPL-3.0-or-later
//! `.allmend/config.toml`: the synced vault settings (docs/spec/01-vault-format.md "Layout"; R-3.3.4).

use std::fmt::Write as _;

use jiff::civil::Weekday;
use toml::{Table, Value};

use crate::paths::VaultPath;

/// The config file's path in the vault.
pub const CONFIG_PATH: &str = concat!(vault_dir!(), "/config.toml");

/// The keys 01 defines; every other key is kept as it is (R-3.3.4).
pub const KNOWN_KEYS: [&str; 15] = [
    "name",
    "timezone",
    "inbox",
    "daily_note",
    "daily_template",
    "week_start",
    "attachments",
    "templates",
    "bookmarks",
    "statuses",
    "claim_status",
    "claim_stale_minutes",
    "overwrite_minutes",
    "history_days",
    "agents",
];

/// How long a claimed task may stay unchanged before it is shown stale (R-3.3.79): 2 hours.
pub const DEFAULT_CLAIM_STALE_MINUTES: u32 = 120;

/// How recent a change must be for an outside write that removes its text to be flagged in the
/// Changes feed (R-3.3.81): 10 minutes (assumed 2026-11-29, not confirmed).
pub const DEFAULT_OVERWRITE_MINUTES: u32 = 10;

/// How many days history keeps every change before compaction merges them per day (R-3.3.12,
/// R-3.3.100): 30 (docs/decisions/2026-11-25-merge-winner-rules-and-history-retention.md).
pub const DEFAULT_HISTORY_DAYS: u32 = 30;

/// The fewest days `history_days` may say (R-3.3.100): the default, so the setting only ever
/// keeps more (assumed 2026-12-01, not confirmed).
pub const MIN_HISTORY_DAYS: u32 = DEFAULT_HISTORY_DAYS;

/// The most days `history_days` may say (R-3.3.100): ten years (assumed 2026-12-01, not
/// confirmed).
pub const MAX_HISTORY_DAYS: u32 = 3650;

/// Which tasks an agent may claim (R-3.3.79; docs/decisions/2026-11-28-agents-claim-in-one-of-two-modes-and-only-one-instance-can-h.md).
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum ClaimMode {
    /// Only tasks a person assigned to the agent (the default).
    #[default]
    Assigned,
    /// Those, and any open task nobody is assigned to.
    Unassigned,
}

impl ClaimMode {
    /// The mode as `config.toml` writes it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Assigned => "assigned",
            Self::Unassigned => "unassigned",
        }
    }
}

/// An agent's colour (R-3.3.88): one of twelve named tokens, which every client draws from its
/// own palette, chosen to keep the agent mark legible in light and dark (R-3.6.82).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum AgentColor {
    /// `red`.
    Red,
    /// `orange`.
    Orange,
    /// `amber`.
    Amber,
    /// `lime`.
    Lime,
    /// `green`.
    Green,
    /// `teal`.
    Teal,
    /// `cyan`.
    Cyan,
    /// `blue`.
    Blue,
    /// `indigo`.
    Indigo,
    /// `violet`.
    Violet,
    /// `purple`.
    Purple,
    /// `pink`.
    Pink,
}

impl AgentColor {
    /// Every colour, in the palette's order.
    pub const ALL: [Self; 12] = [
        Self::Red,
        Self::Orange,
        Self::Amber,
        Self::Lime,
        Self::Green,
        Self::Teal,
        Self::Cyan,
        Self::Blue,
        Self::Indigo,
        Self::Violet,
        Self::Purple,
        Self::Pink,
    ];

    /// The colour as `config.toml` writes it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Red => "red",
            Self::Orange => "orange",
            Self::Amber => "amber",
            Self::Lime => "lime",
            Self::Green => "green",
            Self::Teal => "teal",
            Self::Cyan => "cyan",
            Self::Blue => "blue",
            Self::Indigo => "indigo",
            Self::Violet => "violet",
            Self::Purple => "purple",
            Self::Pink => "pink",
        }
    }

    /// The colour a `config.toml` value names; `None` for any other text.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.as_str() == text)
    }

    /// The colour of an agent whose config sets none (R-3.3.88): the first four bytes of the
    /// SHA-256 of its name, as a big-endian number, modulo twelve. The same name gets the same
    /// colour on every device and in every client.
    #[must_use]
    pub fn generated(name: &str) -> Self {
        let hash = super::ContentHash::of(name.as_bytes()).to_hex();
        // 8 hex digits always parse; a hash is 64 of them.
        let n = u32::from_str_radix(hash.get(..8).unwrap_or("0"), 16).unwrap_or(0);
        Self::ALL[(n % 12) as usize]
    }
}

/// The longest display name (`label`) an agent may have, in characters (R-3.3.88).
pub const MAX_AGENT_LABEL_CHARS: usize = 64;

/// Whether `label` is a display name an agent may have: trimmed, not empty, one line without
/// control characters, at most [`MAX_AGENT_LABEL_CHARS`] characters (R-3.3.88).
#[must_use]
pub fn valid_agent_label(label: &str) -> bool {
    !label.is_empty()
        && label.trim() == label
        && label.chars().count() <= MAX_AGENT_LABEL_CHARS
        && !label.chars().any(char::is_control)
}

/// One key of an [`AgentChange`]: left as it is, removed, or set. In JSON: absent, `null`, or
/// the value.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum KeyChange<T> {
    /// Leave the key as it is.
    #[default]
    Keep,
    /// Remove the key.
    Remove,
    /// Set the key to this value.
    Set(T),
}

impl<T> KeyChange<T> {
    /// Whether the key is left as it is.
    #[must_use]
    pub fn is_keep(&self) -> bool {
        matches!(self, Self::Keep)
    }

    /// The change with the value borrowed.
    #[must_use]
    pub fn as_ref(&self) -> KeyChange<&T> {
        match self {
            Self::Keep => KeyChange::Keep,
            Self::Remove => KeyChange::Remove,
            Self::Set(v) => KeyChange::Set(v),
        }
    }

    /// The change with the value mapped.
    #[must_use]
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> KeyChange<U> {
        match self {
            Self::Keep => KeyChange::Keep,
            Self::Remove => KeyChange::Remove,
            Self::Set(v) => KeyChange::Set(f(v)),
        }
    }
}

impl<T: serde::Serialize> serde::Serialize for KeyChange<T> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Set(v) => v.serialize(s),
            Self::Keep | Self::Remove => s.serialize_none(),
        }
    }
}

impl<'de, T: serde::Deserialize<'de>> serde::Deserialize<'de> for KeyChange<T> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        // An absent key is `Keep` through `#[serde(default)]`; a present one is `null` or a value.
        Ok(Option::<T>::deserialize(d)?.map_or(Self::Remove, Self::Set))
    }
}

/// A change to one agent's `[agents.<name>]` table (R-3.3.88).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AgentChange {
    /// `label`, the display name.
    #[serde(default, skip_serializing_if = "KeyChange::is_keep")]
    pub label: KeyChange<String>,
    /// `color`.
    #[serde(default, skip_serializing_if = "KeyChange::is_keep")]
    pub color: KeyChange<AgentColor>,
    /// `claim`, the claim mode (R-3.3.79); `null` is refused, as the mode has a default only.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "claim_not_null"
    )]
    pub claim: Option<ClaimMode>,
}

/// [`AgentChange::claim`] when the key is present: a claim mode, never `null` (an absent key is
/// `None` through `#[serde(default)]`).
fn claim_not_null<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<ClaimMode>, D::Error> {
    <Option<ClaimMode> as serde::Deserialize>::deserialize(d)?
        .map(Some)
        .ok_or_else(|| {
            serde::de::Error::custom(
                "`claim` can't be null: the claim mode has a default only, so set it instead",
            )
        })
}

/// The in-between statuses of a vault whose config has no `statuses` (R-3.1.65).
pub const DEFAULT_STATUSES: [&str; 3] = ["In progress", "Blocked", "Waiting"];

/// [`DEFAULT_STATUSES`] as owned names.
#[must_use]
pub fn default_statuses() -> Vec<String> {
    DEFAULT_STATUSES.iter().map(|s| (*s).to_owned()).collect()
}

/// Why the config cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    /// The file is not valid TOML.
    #[error("`{path}` is not valid TOML: {0}", path = CONFIG_PATH)]
    Syntax(String),
    /// A known key has a value of the wrong type or form.
    #[error("`{path}`: `{key}` {problem}", path = CONFIG_PATH)]
    Value {
        /// The key.
        key: &'static str,
        /// What is wrong with it.
        problem: String,
    },
}

/// The vault settings. Missing keys take their defaults; unknown keys are kept in [`extra`]
/// and written back unchanged (R-3.3.4).
///
/// [`extra`]: VaultConfig::extra
#[derive(Debug, Clone, PartialEq)]
pub struct VaultConfig {
    /// The vault's display name ("Personal").
    pub name: String,
    /// The IANA timezone for floating dates when no viewer timezone applies.
    pub timezone: String,
    /// The default capture target.
    pub inbox: VaultPath,
    /// The daily-note path template (`daily/{yyyy}-{MM}-{dd}.md`).
    pub daily_note: String,
    /// The first day of the week.
    pub week_start: Weekday,
    /// The folder added files go into (R-3.1.59): `attachments` by default.
    pub attachments: VaultPath,
    /// `templates`: the folder whose notes are templates (R-3.1.75), when the file has the key;
    /// `None` means [`DEFAULT_TEMPLATES`] and is not written back. [`VaultConfig::templates`]
    /// reads it.
    pub templates: Option<VaultPath>,
    /// `daily_template`: the template a new daily note is made from (R-3.3.98), when set.
    pub daily_template: Option<VaultPath>,
    /// `bookmarks`: the note holding the bookmarks (R-3.3.99), when the file has the key; `None`
    /// means [`DEFAULT_BOOKMARKS`] and is not written back. [`VaultConfig::bookmarks`] reads it.
    pub bookmarks: Option<VaultPath>,
    /// `statuses`, the in-between task statuses in order (R-3.1.65), when the file has the key;
    /// `None` means [`DEFAULT_STATUSES`] and is not written back. [`VaultConfig::statuses`] reads it.
    pub statuses: Option<Vec<String>>,
    /// `claim_status`: the status a claim sets (R-3.3.79), as written; `None` means the first of
    /// [`VaultConfig::statuses`]. [`VaultConfig::claim_status`] reads it.
    pub claim_status: Option<String>,
    /// `claim_stale_minutes`: how long a claimed task may stay unchanged before it is shown
    /// stale (R-3.3.79); `None` is [`DEFAULT_CLAIM_STALE_MINUTES`] and is not written back.
    pub claim_stale_minutes: Option<u32>,
    /// `overwrite_minutes`: how recent a change must be for an outside write that removes its
    /// text to be flagged (R-3.3.81); `None` is [`DEFAULT_OVERWRITE_MINUTES`] and is not written
    /// back; 0 flags nothing.
    pub overwrite_minutes: Option<u32>,
    /// `history_days`: how many days history keeps every change (R-3.3.12, R-3.3.100); `None`
    /// is [`DEFAULT_HISTORY_DAYS`] and is not written back.
    pub history_days: Option<u32>,
    /// `[agents.<name>]`: each local agent's `claim` mode (R-3.3.79), by agent name.
    pub agent_modes: std::collections::BTreeMap<String, ClaimMode>,
    /// `[agents.<name>] label`: each agent's display name, where it has a valid one (R-3.3.88).
    pub agent_labels: std::collections::BTreeMap<String, String>,
    /// `[agents.<name>] color`: each agent's colour, where it names one (R-3.3.88).
    pub agent_colors: std::collections::BTreeMap<String, AgentColor>,
    /// The `agents` table as read (other keys in it kept), written back unchanged.
    pub agents: Option<Table>,
    /// Every key this build does not know, as read.
    pub extra: Table,
}

/// The default inbox path (01 "Layout").
pub const DEFAULT_INBOX: &str = "Inbox.md";

/// The default daily-note template (01 "Layout").
pub const DEFAULT_DAILY_NOTE: &str = "daily/{yyyy}-{MM}-{dd}.md";

/// The default attachments folder (R-3.1.59).
pub const DEFAULT_ATTACHMENTS: &str = "attachments";

/// The default templates folder (R-3.1.75).
pub const DEFAULT_TEMPLATES: &str = "templates";

/// The default bookmarks note (R-3.3.99).
pub const DEFAULT_BOOKMARKS: &str = "Bookmarks.md";

/// The name used when the config has none.
pub const DEFAULT_NAME: &str = "Vault";

/// The timezone used when the config has none, and the one every new vault records (R-3.3.4).
pub const DEFAULT_TIMEZONE: &str = "UTC";

const WEEKDAYS: [(&str, Weekday); 7] = [
    ("monday", Weekday::Monday),
    ("tuesday", Weekday::Tuesday),
    ("wednesday", Weekday::Wednesday),
    ("thursday", Weekday::Thursday),
    ("friday", Weekday::Friday),
    ("saturday", Weekday::Saturday),
    ("sunday", Weekday::Sunday),
];

/// The `week_start` name config.toml writes for `day` (`monday` … `sunday`).
#[must_use]
pub fn weekday_name(day: Weekday) -> &'static str {
    WEEKDAYS
        .iter()
        .find(|(_, d)| *d == day)
        .map_or("monday", |(name, _)| name)
}

impl VaultConfig {
    /// The folder whose notes are templates (R-3.1.75): `templates`, else [`DEFAULT_TEMPLATES`].
    #[must_use]
    pub fn templates(&self) -> VaultPath {
        self.templates
            .clone()
            .unwrap_or_else(|| VaultPath::new(DEFAULT_TEMPLATES).unwrap_or_else(|_| unreachable!()))
    }

    /// The note holding the bookmarks (R-3.3.99): `bookmarks`, else [`DEFAULT_BOOKMARKS`].
    #[must_use]
    pub fn bookmarks(&self) -> VaultPath {
        self.bookmarks
            .clone()
            .unwrap_or_else(|| VaultPath::new(DEFAULT_BOOKMARKS).unwrap_or_else(|_| unreachable!()))
    }

    /// The in-between statuses, in order (R-3.1.65): `statuses`, else [`DEFAULT_STATUSES`].
    #[must_use]
    pub fn statuses(&self) -> Vec<String> {
        self.statuses.clone().unwrap_or_else(default_statuses)
    }

    /// The status a claim sets and a held task shows (R-3.3.79), as the vault's statuses spell
    /// it: `claim_status` when set, else the first status; `None` when the vault has no statuses
    /// (`statuses = []`), where a claim only assigns.
    #[must_use]
    pub fn claim_status(&self) -> Option<String> {
        let statuses = self.statuses();
        match &self.claim_status {
            Some(name) => crate::model::defined_status(&statuses, name).map(str::to_owned),
            None => statuses.first().cloned(),
        }
    }

    /// How long a claimed task may stay unchanged before it is shown stale (R-3.3.79).
    #[must_use]
    pub fn claim_stale(&self) -> jiff::SignedDuration {
        let minutes = self
            .claim_stale_minutes
            .unwrap_or(DEFAULT_CLAIM_STALE_MINUTES);
        jiff::SignedDuration::from_mins(i64::from(minutes))
    }

    /// How recent a change must be for an outside write removing its text to be flagged
    /// (R-3.3.81).
    #[must_use]
    pub fn overwrite_window(&self) -> jiff::SignedDuration {
        let minutes = self.overwrite_minutes.unwrap_or(DEFAULT_OVERWRITE_MINUTES);
        jiff::SignedDuration::from_mins(i64::from(minutes))
    }

    /// How many days history keeps every change (R-3.3.12, R-3.3.100): `history_days`, else
    /// [`DEFAULT_HISTORY_DAYS`].
    #[must_use]
    pub fn history_days(&self) -> u32 {
        self.history_days.unwrap_or(DEFAULT_HISTORY_DAYS)
    }

    /// The retention compaction applies (R-3.3.12): every change for [`Self::history_days`].
    #[must_use]
    pub fn retention(&self) -> crate::history::Retention {
        crate::history::Retention {
            full: jiff::SignedDuration::from_hours(i64::from(self.history_days()) * 24),
        }
    }

    /// The name of agent `name`'s `[agents.<name>]` table (R-3.3.88, R-3.10.33): the table of
    /// exactly that name, else the first whose name is `name` with its case folded as claims
    /// fold it (`agent:Claude` is `agent:claude`); `name` itself when there is none. Review
    /// question vault-core-session#2 (assumed 2026-11-30, not confirmed).
    #[must_use]
    pub fn agent_key<'a>(&'a self, name: &'a str) -> &'a str {
        agent_table(|| self.agent_names(), name).unwrap_or(name)
    }

    /// The claim mode of the local agent `name` (`claude` for `agent:claude`): its
    /// `[agents.<name>] claim` ([`Self::agent_key`]), else [`ClaimMode::Assigned`] (R-3.3.79).
    #[must_use]
    pub fn claim_mode(&self, name: &str) -> ClaimMode {
        self.agent_modes
            .get(self.agent_key(name))
            .copied()
            .unwrap_or_default()
    }

    /// The display name of agent `name`: its `[agents.<name>] label` ([`Self::agent_key`]), if
    /// valid (R-3.3.88).
    #[must_use]
    pub fn agent_label(&self, name: &str) -> Option<&str> {
        self.agent_labels
            .get(self.agent_key(name))
            .map(String::as_str)
    }

    /// The colour of agent `name`: its `[agents.<name>] color` ([`Self::agent_key`]), else the
    /// one generated from that table's name, or its own without one (R-3.3.88).
    #[must_use]
    pub fn agent_color(&self, name: &str) -> AgentColor {
        let key = self.agent_key(name);
        self.agent_colors
            .get(key)
            .copied()
            .unwrap_or_else(|| AgentColor::generated(key))
    }

    /// Whether agent `name` has a `color` set ([`Self::agent_key`], R-3.3.88).
    #[must_use]
    pub fn agent_color_set(&self, name: &str) -> bool {
        self.agent_colors.contains_key(self.agent_key(name))
    }

    /// The agents `config.toml` has a table for, by name.
    pub fn agent_names(&self) -> impl Iterator<Item = &str> {
        self.agents
            .iter()
            .flat_map(|t| t.keys().map(String::as_str))
    }

    /// A config with the given name and timezone and 01's defaults for the rest.
    #[must_use]
    pub fn new(name: impl Into<String>, timezone: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            timezone: timezone.into(),
            ..Self::default()
        }
    }

    /// Reads the config file's text (R-3.3.4).
    ///
    /// # Errors
    /// Invalid TOML, or a known key with a value of the wrong type or form.
    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let mut table: Table = text
            .parse()
            .map_err(|e: toml::de::Error| ConfigError::Syntax(e.message().to_owned()))?;
        let mut config = Self::default();
        if let Some(v) = take_string(&mut table, "name")? {
            config.name = v;
        }
        if let Some(v) = take_string(&mut table, "timezone")? {
            config.timezone = v;
        }
        if let Some(v) = take_string(&mut table, "inbox")? {
            config.inbox = VaultPath::new(&v).map_err(|e| ConfigError::Value {
                key: "inbox",
                problem: format!("is not a portable vault path: {e}"),
            })?;
        }
        if let Some(v) = take_string(&mut table, "daily_note")? {
            config.daily_note = v;
        }
        if let Some(v) = take_string(&mut table, "daily_template")? {
            config.daily_template = Some(note_key(&v, "daily_template")?);
        }
        if let Some(v) = take_string(&mut table, "week_start")? {
            config.week_start = WEEKDAYS
                .iter()
                .find(|(name, _)| *name == v)
                .map(|(_, d)| *d)
                .ok_or_else(|| ConfigError::Value {
                    key: "week_start",
                    problem: format!("must be a weekday in lower case (`monday`), not `{v}`"),
                })?;
        }
        if let Some(v) = take_string(&mut table, "attachments")? {
            config.attachments = folder_key(&v, "attachments")?;
        }
        if let Some(v) = take_string(&mut table, "templates")? {
            config.templates = Some(folder_key(&v, "templates")?);
        }
        if let Some(v) = take_string(&mut table, "bookmarks")? {
            config.bookmarks = Some(note_key(&v, "bookmarks")?);
        }
        if let Some(v) = table.remove("statuses") {
            config.statuses = Some(statuses_key(v)?);
        }
        if let Some(v) = take_string(&mut table, "claim_status")? {
            let statuses = config.statuses();
            if crate::model::defined_status(&statuses, &v).is_none() {
                return Err(ConfigError::Value {
                    key: "claim_status",
                    problem: format!(
                        "must name one of the vault's statuses ({}), not `{v}`",
                        statuses.join(", ")
                    ),
                });
            }
            config.claim_status = Some(v);
        }
        if let Some(v) = table.remove("claim_stale_minutes") {
            config.claim_stale_minutes = Some(stale_key(&v)?);
        }
        if let Some(v) = table.remove("overwrite_minutes") {
            config.overwrite_minutes = Some(overwrite_key(&v)?);
        }
        if let Some(v) = table.remove("history_days") {
            config.history_days = Some(history_days_key(&v)?);
        }
        if let Some(v) = table.remove("agents") {
            let agents = agents_key(v)?;
            config.agent_modes = agents.modes;
            config.agent_labels = agents.labels;
            config.agent_colors = agents.colors;
            config.agents = Some(agents.raw);
        }
        config.extra = table;
        Ok(config)
    }

    /// The config file's text: the known keys in 01's order, then the unknown keys.
    #[must_use]
    pub fn to_toml(&self) -> String {
        let mut known = Table::new();
        known.insert("name".into(), Value::String(self.name.clone()));
        known.insert("timezone".into(), Value::String(self.timezone.clone()));
        known.insert("inbox".into(), Value::String(self.inbox.to_string()));
        known.insert("daily_note".into(), Value::String(self.daily_note.clone()));
        if let Some(path) = &self.daily_template {
            known.insert("daily_template".into(), Value::String(path.to_string()));
        }
        known.insert(
            "week_start".into(),
            Value::String(weekday_name(self.week_start).into()),
        );
        known.insert(
            "attachments".into(),
            Value::String(self.attachments.to_string()),
        );
        if let Some(path) = &self.templates {
            known.insert("templates".into(), Value::String(path.to_string()));
        }
        if let Some(path) = &self.bookmarks {
            known.insert("bookmarks".into(), Value::String(path.to_string()));
        }
        if let Some(statuses) = &self.statuses {
            known.insert(
                "statuses".into(),
                Value::Array(statuses.iter().cloned().map(Value::String).collect()),
            );
        }
        if let Some(name) = &self.claim_status {
            known.insert("claim_status".into(), Value::String(name.clone()));
        }
        if let Some(minutes) = self.claim_stale_minutes {
            known.insert("claim_stale_minutes".into(), Value::Integer(minutes.into()));
        }
        if let Some(minutes) = self.overwrite_minutes {
            known.insert("overwrite_minutes".into(), Value::Integer(minutes.into()));
        }
        if let Some(days) = self.history_days {
            known.insert("history_days".into(), Value::Integer(days.into()));
        }
        let mut out = String::new();
        for key in KNOWN_KEYS {
            if let Some(value) = known.get(key) {
                let _ = writeln!(out, "{key} = {value}"); // writing to a String cannot fail
            }
        }
        // The unknown keys and `[agents.<name>]` as one table, which writes every plain key
        // before any table: a plain key after a table header would be read as that table's.
        let mut tail = self.extra.clone();
        if let Some(agents) = &self.agents {
            tail.insert("agents".into(), Value::Table(agents.clone()));
        }
        if !tail.is_empty() {
            out.push('\n');
            out.push_str(&tail.to_string());
        }
        out
    }
}

impl Default for VaultConfig {
    fn default() -> Self {
        Self {
            name: DEFAULT_NAME.into(),
            timezone: DEFAULT_TIMEZONE.into(),
            inbox: VaultPath::new(DEFAULT_INBOX).unwrap_or_else(|_| unreachable!()),
            daily_note: DEFAULT_DAILY_NOTE.into(),
            week_start: Weekday::Monday,
            attachments: VaultPath::new(DEFAULT_ATTACHMENTS).unwrap_or_else(|_| unreachable!()),
            templates: None,
            daily_template: None,
            bookmarks: None,
            statuses: None,
            claim_status: None,
            claim_stale_minutes: None,
            overwrite_minutes: None,
            history_days: None,
            agent_modes: std::collections::BTreeMap::new(),
            agent_labels: std::collections::BTreeMap::new(),
            agent_colors: std::collections::BTreeMap::new(),
            agents: None,
            extra: Table::new(),
        }
    }
}

/// Checks the names a caller gives a new vault's `statuses` (R-3.1.65) as the config file's
/// key is checked: each trimmed, non-empty, a valid token value and different from the others
/// ignoring case. Returns them trimmed.
///
/// # Errors
/// [`ConfigError::Value`] for `statuses` when a name breaks this.
pub fn checked_statuses(names: &[String]) -> Result<Vec<String>, ConfigError> {
    statuses_key(Value::Array(
        names.iter().cloned().map(Value::String).collect(),
    ))
}

/// `statuses` (R-3.1.65): an array of names, each trimmed, non-empty, a valid token value and
/// different from the others ignoring case.
fn statuses_key(v: Value) -> Result<Vec<String>, ConfigError> {
    let problem = |problem: String| ConfigError::Value {
        key: "statuses",
        problem,
    };
    let Value::Array(items) = v else {
        return Err(problem(format!(
            "must be an array of names, not {}",
            v.type_str()
        )));
    };
    let mut out: Vec<String> = Vec::with_capacity(items.len());
    for item in items {
        let Value::String(name) = item else {
            return Err(problem(format!(
                "must hold names (strings), not {}",
                item.type_str()
            )));
        };
        let name = name.trim().to_owned();
        if name.is_empty() || !crate::format::token_value_writable(&name) {
            return Err(problem(format!(
                "`{name}` is not a status name: it must be one non-empty line without a backtick, `]]` or unbalanced parentheses"
            )));
        }
        if out.iter().any(|s| crate::model::fold::eq_folded(s, &name)) {
            return Err(problem(format!("names `{name}` twice")));
        }
        out.push(name);
    }
    Ok(out)
}

/// `claim_stale_minutes` (R-3.3.79): a whole number of minutes, 1 or more.
fn stale_key(v: &Value) -> Result<u32, ConfigError> {
    match v {
        Value::Integer(n) if *n >= 1 => u32::try_from(*n).map_err(|_| ConfigError::Value {
            key: "claim_stale_minutes",
            problem: format!("is too large: {n}"),
        }),
        other => Err(ConfigError::Value {
            key: "claim_stale_minutes",
            problem: format!("must be a whole number of minutes, 1 or more, not {other}"),
        }),
    }
}

/// `overwrite_minutes` (R-3.3.81): a whole number of minutes, 0 (flag nothing) or more, at
/// most a day.
fn overwrite_key(v: &Value) -> Result<u32, ConfigError> {
    match v {
        Value::Integer(n) if (0..=1440).contains(n) => {
            u32::try_from(*n).map_err(|_| ConfigError::Value {
                key: "overwrite_minutes",
                problem: format!("is too large: {n}"),
            })
        }
        other => Err(ConfigError::Value {
            key: "overwrite_minutes",
            problem: format!("must be a whole number of minutes from 0 to 1440, not {other}"),
        }),
    }
}

/// `history_days` (R-3.3.100): a whole number of days from [`MIN_HISTORY_DAYS`] to
/// [`MAX_HISTORY_DAYS`].
fn history_days_key(v: &Value) -> Result<u32, ConfigError> {
    match v {
        Value::Integer(n)
            if (i64::from(MIN_HISTORY_DAYS)..=i64::from(MAX_HISTORY_DAYS)).contains(n) =>
        {
            u32::try_from(*n).map_err(|_| ConfigError::Value {
                key: "history_days",
                problem: format!("is too large: {n}"),
            })
        }
        other => Err(ConfigError::Value {
            key: "history_days",
            problem: format!(
                "must be a whole number of days from {MIN_HISTORY_DAYS} to {MAX_HISTORY_DAYS}, not {other}"
            ),
        }),
    }
}

/// What `[agents.<name>]` gives: the modes, labels and colours, and the table as read.
struct AgentsKey {
    modes: std::collections::BTreeMap<String, ClaimMode>,
    labels: std::collections::BTreeMap<String, String>,
    colors: std::collections::BTreeMap<String, AgentColor>,
    raw: Table,
}

/// `agents` (R-3.3.79, R-3.3.88): a table of agent names, each a table whose `claim` is
/// `assigned` or `unassigned`; a `label` that is not a valid display name and a `color` that
/// names no colour are ignored (and kept), as cosmetic keys never stop a vault opening; other
/// keys are kept.
fn agents_key(v: Value) -> Result<AgentsKey, ConfigError> {
    let problem = |problem: String| ConfigError::Value {
        key: "agents",
        problem,
    };
    let Value::Table(table) = v else {
        return Err(problem(format!(
            "must be a table (`[agents.claude]`), not {}",
            v.type_str()
        )));
    };
    let mut out = AgentsKey {
        modes: std::collections::BTreeMap::new(),
        labels: std::collections::BTreeMap::new(),
        colors: std::collections::BTreeMap::new(),
        raw: Table::new(),
    };
    for (name, entry) in &table {
        if crate::history::Actor::agent(name).is_err() {
            return Err(problem(format!("`{name}` is not an agent name")));
        }
        let Value::Table(entry) = entry else {
            return Err(problem(format!(
                "`{name}` must be a table (`[agents.{name}]`), not {}",
                entry.type_str()
            )));
        };
        match entry.get("claim") {
            None => {}
            Some(Value::String(m)) if m == "assigned" => {
                out.modes.insert(name.clone(), ClaimMode::Assigned);
            }
            Some(Value::String(m)) if m == "unassigned" => {
                out.modes.insert(name.clone(), ClaimMode::Unassigned);
            }
            Some(other) => {
                return Err(problem(format!(
                    "`{name}`'s `claim` must be `assigned` or `unassigned`, not {other}"
                )));
            }
        }
        if let Some(Value::String(label)) = entry.get("label")
            && valid_agent_label(label)
        {
            out.labels.insert(name.clone(), label.clone());
        }
        if let Some(color) = entry
            .get("color")
            .and_then(Value::as_str)
            .and_then(AgentColor::parse)
        {
            out.colors.insert(name.clone(), color);
        }
    }
    out.raw = table;
    Ok(out)
}

/// Which of `names` is agent `name`'s table, one rule for reading ([`VaultConfig::agent_key`])
/// and writing ([`edit_agent`]): exactly `name`, else the first in sorted order whose name is
/// `name` with its case folded (R-3.3.88; review question vault-core-session#2, assumed
/// 2026-11-30, not confirmed). Sorted order, not file order, so both sides pick the same table.
fn agent_table<'a, I: Iterator<Item = &'a str>>(
    names: impl Fn() -> I,
    name: &str,
) -> Option<&'a str> {
    names().find(|n| *n == name).or_else(|| {
        names()
            .filter(|n| crate::model::fold::eq_folded(n, name))
            .min()
    })
}

/// `text` (a `config.toml`) with agent `name`'s table changed as `change` says (R-3.3.88), as a
/// minimal edit: only those keys of `[agents.<name>]` change, every other byte stays as written
/// (comments, order, layout). A table the edit leaves empty is removed. The result reads back
/// with [`VaultConfig::parse`].
///
/// # Errors
/// [`ConfigError::Syntax`] for text that is not TOML; [`ConfigError::Value`] for `agents` when
/// `name` is no agent name, the label is not a valid one, `agents` is not a table, or the result
/// would not read back (another key of the file is invalid).
pub fn edit_agent(text: &str, name: &str, change: &AgentChange) -> Result<String, ConfigError> {
    use toml_edit::{DocumentMut, Item, TableLike};
    let problem = |problem: String| ConfigError::Value {
        key: "agents",
        problem,
    };
    if crate::history::Actor::agent(name).is_err() {
        return Err(problem(format!("`{name}` is not an agent name")));
    }
    if let KeyChange::Set(label) = &change.label
        && !valid_agent_label(label)
    {
        return Err(problem(format!(
            "`{name}`'s `label` must be one line of 1 to {MAX_AGENT_LABEL_CHARS} characters without spaces around it"
        )));
    }
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| ConfigError::Syntax(e.message().to_owned()))?;
    let root = doc.as_table_mut();
    if !root.contains_key("agents") {
        let mut agents = toml_edit::Table::new();
        agents.set_implicit(true);
        root.insert("agents", Item::Table(agents));
    }
    let inline = matches!(root.get("agents"), Some(Item::Value(_)));
    let not_table = || problem("must be a table (`[agents.claude]`)".to_owned());
    let agents = root
        .get_mut("agents")
        .and_then(Item::as_table_like_mut)
        .ok_or_else(not_table)?;
    // The table the reading side reads (`[agents.Claude]` for `claude`), so a save in
    // another case changes it instead of adding a second table for the same agent.
    let key = {
        let names: Vec<&str> = agents.iter().map(|(k, _)| k).collect();
        agent_table(|| names.iter().copied(), name)
            .unwrap_or(name)
            .to_owned()
    };
    let name = key.as_str();
    if agents.get(name).is_none() {
        // A new agent's table: a `[agents.<name>]` section beside the others, or an inline
        // table inside an inline `agents`.
        let item = if inline {
            Item::Value(toml_edit::Value::InlineTable(toml_edit::InlineTable::new()))
        } else {
            Item::Table(toml_edit::Table::new())
        };
        agents.insert(name, item);
    }
    let entry = agents
        .get_mut(name)
        .and_then(Item::as_table_like_mut)
        .ok_or_else(|| problem(format!("`{name}` must be a table (`[agents.{name}]`)")))?;
    let set = |entry: &mut dyn TableLike, key: &str, value: KeyChange<&str>| match value {
        KeyChange::Keep => {}
        KeyChange::Remove => {
            entry.remove(key);
        }
        KeyChange::Set(v) => set_string(entry, key, v),
    };
    set(entry, "label", change.label.as_ref().map(String::as_str));
    set(entry, "color", change.color.map(AgentColor::as_str));
    set(
        entry,
        "claim",
        change
            .claim
            .map_or(KeyChange::Keep, |m| KeyChange::Set(m.as_str())),
    );
    if entry.is_empty() {
        agents.remove(name);
    }
    if agents.is_empty() {
        root.remove("agents");
    }
    let out = doc.to_string();
    VaultConfig::parse(&out)?;
    Ok(out)
}

/// Sets `key` of `table` to the string `value`; replacing a value keeps the comments and spacing
/// around it.
fn set_string(table: &mut dyn toml_edit::TableLike, key: &str, value: &str) {
    set_value(table, key, toml_edit::Value::from(value));
}

/// Sets `key` of `table` to `value`, keeping the comments and spacing around an old value.
fn set_value(table: &mut dyn toml_edit::TableLike, key: &str, value: toml_edit::Value) {
    match table.get_mut(key).and_then(toml_edit::Item::as_value_mut) {
        Some(old) => {
            let decor = old.decor().clone();
            *old = value;
            *old.decor_mut() = decor;
        }
        None => {
            table.insert(key, toml_edit::Item::Value(value));
        }
    }
}

/// `text` with the top-level key `key` set to the string `value`, or removed (`None`): a
/// minimal edit that keeps every other line, comment and key as written. A new key is added
/// among the plain keys, before any table.
///
/// # Errors
/// [`ConfigError::Syntax`] for text that is not TOML; any error reading the result gives
/// (a value the key can't take).
pub fn edit_key(text: &str, key: &'static str, value: Option<&str>) -> Result<String, ConfigError> {
    edit_value(text, key, value.map(toml_edit::Value::from))
}

/// [`edit_key`] for a whole number (`history_days`, R-3.3.100).
///
/// # Errors
/// As [`edit_key`].
pub fn edit_int_key(
    text: &str,
    key: &'static str,
    value: Option<i64>,
) -> Result<String, ConfigError> {
    edit_value(text, key, value.map(toml_edit::Value::from))
}

/// [`edit_key`] with any value: replacing one keeps the comments and spacing around it.
fn edit_value(
    text: &str,
    key: &'static str,
    value: Option<toml_edit::Value>,
) -> Result<String, ConfigError> {
    use toml_edit::DocumentMut;
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| ConfigError::Syntax(e.message().to_owned()))?;
    let root = doc.as_table_mut();
    match value {
        None => {
            root.remove(key);
        }
        Some(v) => set_value(root, key, v),
    }
    let out = doc.to_string();
    VaultConfig::parse(&out)?;
    Ok(out)
}

/// The tokens a `daily_note` pattern may hold (R-3.1.74): the year (4 digits), month and day
/// (2 digits each). The pattern keeps single braces, unlike a template's `{{…}}` variables.
pub const DAILY_NOTE_TOKENS: [&str; 3] = ["{yyyy}", "{MM}", "{dd}"];

/// Why a `daily_note` pattern can't name a note (R-3.1.74); the message is English, for logs,
/// `allmend lint` and the CLI.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`daily_note = \"{pattern}\"` {problem}")]
pub struct DailyNotePatternError {
    /// The pattern as written.
    pub pattern: String,
    /// What is wrong with it.
    pub problem: String,
}

/// The note for `date` under the `daily_note` pattern (R-3.1.74): `{yyyy}`, `{MM}` and `{dd}`
/// replaced by the date's year, month and day, every other character kept. The result must be a
/// portable vault path ending in `.md`, outside `.allmend/`; any other `{…}` is refused. The
/// pattern is checked here, not when the config is read, so a vault with a bad one still opens
/// (`allmend lint` reports it as `daily-note-pattern`).
///
/// # Errors
/// [`DailyNotePatternError`] for a pattern that names no note.
pub fn daily_note_path(
    pattern: &str,
    date: jiff::civil::Date,
) -> Result<VaultPath, DailyNotePatternError> {
    let problem = |problem: String| DailyNotePatternError {
        pattern: pattern.to_owned(),
        problem,
    };
    let mut out = String::with_capacity(pattern.len() + 8);
    let mut rest = pattern;
    while let Some(at) = rest.find(['{', '}']) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let token = DAILY_NOTE_TOKENS.iter().find(|t| rest.starts_with(**t));
        let value = match token {
            Some(&"{yyyy}") => format!("{:04}", date.year()),
            Some(&"{MM}") => format!("{:02}", date.month()),
            Some(&"{dd}") => format!("{:02}", date.day()),
            _ => {
                let end = rest.find('}').map_or(rest.len(), |e| e + 1);
                return Err(problem(format!(
                    "has `{}`, which is none of {}",
                    &rest[..end],
                    DAILY_NOTE_TOKENS.join(", ")
                )));
            }
        };
        out.push_str(&value);
        rest = &rest[token.map_or(0, |t| t.len())..];
    }
    out.push_str(rest);
    let path = VaultPath::new(&out).map_err(|e| {
        problem(format!(
            "makes `{out}`, which is not a portable vault path: {e}"
        ))
    })?;
    if !path.is_markdown() {
        return Err(problem(format!(
            "makes `{out}`, which is not a note (`.md`)"
        )));
    }
    if crate::paths::is_vault_dir(&path) {
        return Err(problem(format!(
            "makes `{out}`, inside `{}/`",
            crate::paths::VAULT_DIR
        )));
    }
    // The vault's one note-path rule (R-3.1.57, R-3.3.13): a name or folder with a leading dot
    // is never a note, so the day's note would be written once and then never found.
    if crate::ops::require_note_path(&path).is_err() {
        return Err(problem(format!(
            "makes `{out}`, inside a hidden folder, which holds no notes"
        )));
    }
    Ok(path)
}

impl VaultConfig {
    /// The daily note for `date` under this vault's `daily_note` ([`daily_note_path`], R-3.1.74).
    ///
    /// # Errors
    /// As [`daily_note_path`].
    pub fn daily_note_path(
        &self,
        date: jiff::civil::Date,
    ) -> Result<VaultPath, DailyNotePatternError> {
        daily_note_path(&self.daily_note, date)
    }
}

/// A folder setting, `attachments` (R-3.1.59): a portable vault path
/// (a trailing `/` is dropped), not under `.allmend/` and not a note.
fn folder_key(v: &str, key: &'static str) -> Result<VaultPath, ConfigError> {
    let problem = |problem: String| ConfigError::Value { key, problem };
    let path = VaultPath::new(v.strip_suffix('/').unwrap_or(v))
        .map_err(|e| problem(format!("is not a portable vault path: {e}")))?;
    if crate::paths::is_vault_dir(&path)
        || path.as_str().eq_ignore_ascii_case(crate::paths::VAULT_DIR)
        || path.is_markdown()
    {
        return Err(problem(format!(
            "must be a folder outside `{}/`, not `{v}`",
            crate::paths::VAULT_DIR
        )));
    }
    Ok(path)
}

/// A note setting, `daily_template` (R-3.3.98) or `bookmarks` (R-3.3.99): a portable vault
/// path ending in `.md`, not under `.allmend/` nor any hidden folder (the vault's one note-path
/// rule, `ops::require_note_path`).
fn note_key(v: &str, key: &'static str) -> Result<VaultPath, ConfigError> {
    let problem = |problem: String| ConfigError::Value { key, problem };
    let path =
        VaultPath::new(v).map_err(|e| problem(format!("is not a portable vault path: {e}")))?;
    if crate::paths::is_vault_dir(&path) || crate::ops::require_note_path(&path).is_err() {
        return Err(problem(format!(
            "must be a note (`.md`) outside `{}/` and hidden folders, not `{v}`",
            crate::paths::VAULT_DIR
        )));
    }
    Ok(path)
}

fn take_string(table: &mut Table, key: &'static str) -> Result<Option<String>, ConfigError> {
    match table.remove(key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(other) => Err(ConfigError::Value {
            key,
            problem: format!("must be a string, not {}", other.type_str()),
        }),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn r_3_3_4_reads_known_keys_and_keeps_unknown_ones() {
        // R-3.3.4
        let text = "name = \"Personal\"\ntimezone = \"Europe/London\"\ninbox = \"Capture.md\"\n\
                    daily_note = \"journal/{yyyy}.md\"\nweek_start = \"sunday\"\n\
                    future_key = 3\n[plugins]\nx = true\n";
        let config = VaultConfig::parse(text).unwrap();
        assert_eq!(config.name, "Personal");
        assert_eq!(config.timezone, "Europe/London");
        assert_eq!(config.inbox.as_str(), "Capture.md");
        assert_eq!(config.daily_note, "journal/{yyyy}.md");
        assert_eq!(config.week_start, Weekday::Sunday);
        assert_eq!(config.extra.len(), 2);
        let again = VaultConfig::parse(&config.to_toml()).unwrap();
        assert_eq!(again, config);
        assert!(config.to_toml().starts_with("name = \"Personal\"\n"));
    }

    #[test]
    fn r_3_3_4_missing_keys_take_defaults() {
        // R-3.3.4
        let config = VaultConfig::parse("").unwrap();
        assert_eq!(config, VaultConfig::default());
        assert_eq!(config.inbox.as_str(), DEFAULT_INBOX);
        assert_eq!(config.daily_note, DEFAULT_DAILY_NOTE);
        assert_eq!(config.week_start, Weekday::Monday);
        let named = VaultConfig::new("Acme", "Europe/Zurich");
        assert_eq!(named.name, "Acme");
        assert_eq!(named.timezone, "Europe/Zurich");
        let text = named.to_toml();
        assert_eq!(
            text,
            "name = \"Acme\"\ntimezone = \"Europe/Zurich\"\ninbox = \"Inbox.md\"\n\
             daily_note = \"daily/{yyyy}-{MM}-{dd}.md\"\nweek_start = \"monday\"\n\
             attachments = \"attachments\"\n"
        );
        for (name, day) in WEEKDAYS {
            assert_eq!(weekday_name(day), name);
        }
    }

    #[test]
    fn r_3_3_4_rejects_invalid_known_values() {
        // R-3.3.4
        for (text, key) in [
            ("name = 3", "name"),
            ("inbox = \"../x.md\"", "inbox"),
            ("week_start = \"Monday\"", "week_start"),
            ("attachments = \"../files\"", "attachments"),
            ("attachments = \".allmend/files\"", "attachments"),
            ("attachments = \"files.md\"", "attachments"),
            ("attachments = \".ALLMEND\"", "attachments"),
            ("attachments = 3", "attachments"),
        ] {
            match VaultConfig::parse(text) {
                Err(ConfigError::Value { key: k, problem }) => {
                    assert_eq!(k, key);
                    assert_ne!(problem, "");
                }
                other => panic!("{text}: {other:?}"),
            }
        }
        let err = VaultConfig::parse("name = ").unwrap_err();
        assert!(matches!(err, ConfigError::Syntax(_)));
        assert!(err.to_string().contains("not valid TOML"));
    }

    fn day(y: i16, m: i8, d: i8) -> jiff::civil::Date {
        jiff::civil::date(y, m, d)
    }

    #[test]
    fn r_3_1_74_the_daily_note_pattern_names_the_day_s_note() {
        // R-3.1.74
        let d = day(2026, 3, 7);
        assert_eq!(
            daily_note_path(DEFAULT_DAILY_NOTE, d).unwrap().as_str(),
            "daily/2026-03-07.md"
        );
        assert_eq!(
            VaultConfig::default().daily_note_path(d).unwrap().as_str(),
            "daily/2026-03-07.md"
        );
        for (pattern, want) in [
            ("journal/{yyyy}.md", "journal/2026.md"),
            (
                "Journal/{yyyy}/{MM}/{dd} notes.md",
                "Journal/2026/03/07 notes.md",
            ),
            ("{dd}.{MM}.{yyyy}.md", "07.03.2026.md"),
            ("day.MD", "day.MD"),
            ("logs/{yyyy}-{MM}-{dd}-{dd}.md", "logs/2026-03-07-07.md"),
        ] {
            assert_eq!(
                daily_note_path(pattern, d).unwrap().as_str(),
                want,
                "{pattern}"
            );
        }
        // A year below 1000 keeps four digits.
        assert_eq!(
            daily_note_path("{yyyy}.md", day(987, 1, 2))
                .unwrap()
                .as_str(),
            "0987.md"
        );
    }

    #[test]
    fn r_3_1_74_an_invalid_daily_note_pattern_says_why() {
        // R-3.1.74
        let d = day(2026, 11, 30);
        for (pattern, says) in [
            (
                "daily/{YYYY}.md",
                "`{YYYY}`, which is none of {yyyy}, {MM}, {dd}",
            ),
            ("daily/{date}.md", "`{date}`"),
            ("daily/{{date}}.md", "`{{date}`"),
            ("daily/{yyyy.md", "`{yyyy.md`"),
            ("daily/}x.md", "`}`"),
            ("daily/{yyyy}", "not a note"),
            ("daily/{yyyy}.txt", "not a note"),
            ("../{yyyy}.md", "not a portable vault path"),
            ("daily/a:{dd}.md", "not a portable vault path"),
            ("", "not a portable vault path"),
            (".allmend/{dd}.md", "inside `.allmend/`"),
            ("daily/{yyyy}/.md", "not a note"),
            (".journal/{dd}.md", "inside a hidden folder"),
            ("daily/.{dd}.md", "inside a hidden folder"),
        ] {
            let err = daily_note_path(pattern, d).unwrap_err();
            assert_eq!(err.pattern, pattern);
            assert!(err.to_string().contains(says), "{pattern}: {err}");
        }
        // The config still reads: the pattern is checked where it is used.
        let config = VaultConfig::parse("daily_note = \"daily/{date}.md\"").unwrap();
        assert!(config.daily_note_path(d).is_err());
    }

    mod daily_props {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            /// R-3.1.74: any date gives a portable note path under the default pattern, which
            /// reads back as that date.
            #[test]
            fn r_3_1_74_every_day_has_its_own_portable_note(days in 0i32..3_000_000) {
                // R-3.1.74
                let date = day(1, 1, 1).checked_add(jiff::Span::new().days(days)).unwrap();
                let path = daily_note_path(DEFAULT_DAILY_NOTE, date).unwrap();
                prop_assert!(VaultPath::new(path.as_str()).is_ok());
                prop_assert!(path.is_markdown());
                let stem = path.as_str().strip_prefix("daily/").unwrap().strip_suffix(".md").unwrap();
                prop_assert_eq!(stem.parse::<jiff::civil::Date>().unwrap(), date);
            }
        }
    }

    #[test]
    fn r_3_3_4_templates_daily_template_and_bookmarks_are_read_and_written_back() {
        // R-3.3.4, R-3.1.75, R-3.3.98, R-3.3.99: optional keys, written back only when set.
        let config = VaultConfig::parse(
            "templates = \"Blueprints/\"\ndaily_template = \"Blueprints/Day.md\"\nbookmarks = \"Pins.md\"\n",
        )
        .unwrap();
        assert_eq!(config.templates().as_str(), "Blueprints");
        assert_eq!(
            config.daily_template.as_ref().map(VaultPath::as_str),
            Some("Blueprints/Day.md")
        );
        assert_eq!(config.bookmarks().as_str(), "Pins.md");
        assert_eq!(VaultConfig::parse(&config.to_toml()).unwrap(), config);
        let plain = VaultConfig::default();
        assert_eq!(plain.templates().as_str(), DEFAULT_TEMPLATES);
        assert_eq!(plain.bookmarks().as_str(), DEFAULT_BOOKMARKS);
        assert_eq!(plain.daily_template, None);
        let written = plain.to_toml();
        for key in ["templates", "daily_template", "bookmarks"] {
            assert!(!written.contains(key), "{key}");
        }
        for (text, key) in [
            ("templates = \".allmend/t\"", "templates"),
            ("templates = \"t.md\"", "templates"),
            ("daily_template = \"Day.txt\"", "daily_template"),
            ("daily_template = \"../Day.md\"", "daily_template"),
            ("bookmarks = \".allmend/b.md\"", "bookmarks"),
            ("bookmarks = \".pins/B.md\"", "bookmarks"),
            ("daily_template = \"t/.Day.md\"", "daily_template"),
            ("bookmarks = 3", "bookmarks"),
        ] {
            match VaultConfig::parse(text) {
                Err(ConfigError::Value { key: k, .. }) => assert_eq!(k, key, "{text}"),
                other => panic!("{text}: {other:?}"),
            }
        }
    }

    #[test]
    fn r_3_3_98_edit_key_sets_and_removes_one_key_minimally() {
        // R-3.3.98: "Use as daily template" changes one line and keeps the rest as written.
        let text =
            "# My vault\nname = \"Personal\" # mine\n\n[agents.claude]\nclaim = \"assigned\"\n";
        let set = edit_key(text, "daily_template", Some("templates/Day.md")).unwrap();
        assert_eq!(
            set,
            "# My vault\nname = \"Personal\" # mine\ndaily_template = \"templates/Day.md\"\n\n[agents.claude]\nclaim = \"assigned\"\n"
        );
        let changed = edit_key(&set, "daily_template", Some("t/Other.md")).unwrap();
        assert!(changed.contains("daily_template = \"t/Other.md\"\n"));
        assert_eq!(edit_key(&set, "daily_template", None).unwrap(), text);
        assert!(edit_key(text, "daily_template", Some("x.txt")).is_err());
        assert!(edit_key("not = = toml", "daily_template", None).is_err());
    }

    #[test]
    fn r_3_1_59_the_attachments_folder_is_configurable() {
        // R-3.1.59 (proposal attachments §Q1(a)): one folder, `attachments` unless set.
        assert_eq!(VaultConfig::default().attachments.as_str(), "attachments");
        let config = VaultConfig::parse("attachments = \"files/in/\"").unwrap();
        assert_eq!(config.attachments.as_str(), "files/in");
        assert!(config.extra.is_empty());
        assert_eq!(VaultConfig::parse(&config.to_toml()).unwrap(), config);
    }

    #[test]
    fn r_3_3_4_a_projects_key_is_an_unknown_key() {
        // R-3.3.4, R-3.1.36: there is no projects folder (docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md;
        // this test read `projects` as the projects folder before it), so an older vault's
        // `projects` key is kept and written back like any unknown key, whatever its value.
        assert!(!VaultConfig::default().to_toml().contains("projects"));
        for value in ["\"work/clients/\"", "3", "\".allmend\""] {
            let config = VaultConfig::parse(&format!("projects = {value}")).unwrap();
            assert_eq!(config.extra.get("projects").unwrap().to_string(), value);
            assert_eq!(VaultConfig::parse(&config.to_toml()).unwrap(), config);
        }
    }

    #[test]
    fn r_3_1_65_statuses_default_and_are_written_back_only_when_set() {
        // R-3.1.65, R-3.3.4
        let config = VaultConfig::parse("").unwrap();
        assert_eq!(config.statuses, None);
        assert_eq!(config.statuses(), ["In progress", "Blocked", "Waiting"]);
        assert!(!config.to_toml().contains("statuses"));
        let config =
            VaultConfig::parse("statuses = [\" Doing \", \"On hold (client)\"]\n").unwrap();
        assert_eq!(config.statuses(), ["Doing", "On hold (client)"]);
        assert!(config.extra.is_empty());
        assert!(
            config
                .to_toml()
                .ends_with("statuses = [\"Doing\", \"On hold (client)\"]\n")
        );
        assert_eq!(VaultConfig::parse(&config.to_toml()).unwrap(), config);
        let none = VaultConfig::parse("statuses = []").unwrap();
        assert_eq!(none.statuses(), Vec::<String>::new());
        assert_eq!(VaultConfig::parse(&none.to_toml()).unwrap(), none);
    }

    #[test]
    fn r_3_1_65_invalid_statuses_are_an_error() {
        // R-3.1.65: a name must be a token value, non-empty and unique ignoring case.
        for text in [
            "statuses = \"Blocked\"",
            "statuses = [1]",
            "statuses = [\"\"]",
            "statuses = [\"  \"]",
            "statuses = [\"a)\"]",
            "statuses = [\"`x`\"]",
            "statuses = [\"a]]\"]",
            "statuses = [\"Blocked\", \"blocked\"]",
        ] {
            match VaultConfig::parse(text) {
                Err(ConfigError::Value { key, .. }) => assert_eq!(key, "statuses", "{text}"),
                other => panic!("{text}: {other:?}"),
            }
        }
    }

    #[test]
    fn strings_are_escaped() {
        let config = VaultConfig::new("A \"quoted\" \\ name", "UTC");
        assert_eq!(VaultConfig::parse(&config.to_toml()).unwrap(), config);
    }

    /// A status name a config may hold: quotes, backslashes, spaces, non-ASCII letters (some
    /// written decomposed, NFD), balanced parentheses.
    fn arb_status_name() -> impl proptest::strategy::Strategy<Value = String> {
        proptest::string::string_regex("[a-zA-Z\"\\\\ éÉßüÜ\u{0301}0-9]{0,6}(\\([a-zé]{0,3}\\))?")
            .unwrap_or_else(|_| unreachable!())
            .prop_filter("a status name", |n| {
                let n = n.trim();
                !n.is_empty() && crate::format::token_value_writable(n)
            })
    }

    /// The `statuses` line for `names`, each padded with `pad` spaces, written by the TOML
    /// library so quotes and backslashes are escaped as TOML says.
    fn statuses_line(names: &[String], pad: usize) -> String {
        let pad = " ".repeat(pad);
        let items = names
            .iter()
            .map(|n| Value::String(format!("{pad}{n}{pad}")))
            .collect();
        format!("statuses = {}\n", Value::Array(items))
    }

    use proptest::prelude::*;

    #[test]
    fn r_3_3_79_claim_keys_are_read_checked_and_written_back() {
        // R-3.3.79: `claim_status` names a status (as the config spells it, case aside),
        // `claim_stale_minutes` is minutes, `[agents.<name>] claim` a mode; other keys in an
        // agent's table are kept, and the file round-trips.
        let text = "statuses = [\"Next\", \"Doing\"]\nclaim_status = \"doing\"\nclaim_stale_minutes = 30\n\n[agents.claude]\nclaim = \"unassigned\"\nnote = \"kept\"\n\n[agents.bot]\n";
        let config = VaultConfig::parse(text).unwrap();
        assert_eq!(config.claim_status().as_deref(), Some("Doing"));
        assert_eq!(config.claim_stale(), jiff::SignedDuration::from_mins(30));
        assert_eq!(config.claim_mode("claude"), ClaimMode::Unassigned);
        assert_eq!(config.claim_mode("bot"), ClaimMode::Assigned);
        assert_eq!(config.claim_mode("other"), ClaimMode::Assigned);
        let written = config.to_toml();
        assert!(written.contains("note = \"kept\""), "{written}");
        assert_eq!(VaultConfig::parse(&written).unwrap(), config);
        // The defaults: the first status, 2 hours, `assigned`; nothing written back.
        let plain = VaultConfig::default();
        assert_eq!(plain.claim_status().as_deref(), Some("In progress"));
        assert_eq!(plain.claim_stale(), jiff::SignedDuration::from_hours(2));
        assert!(!plain.to_toml().contains("claim"));
        // No statuses: a claim only assigns.
        let none = VaultConfig::parse("statuses = []\n").unwrap();
        assert_eq!(none.claim_status(), None);
    }

    #[test]
    fn r_3_3_79_bad_claim_keys_make_the_config_invalid() {
        // R-3.3.79, R-3.3.4: each is an error, never silently replaced.
        for (text, key) in [
            ("claim_status = \"Someday\"\n", "claim_status"),
            (
                "statuses = []\nclaim_status = \"In progress\"\n",
                "claim_status",
            ),
            ("claim_status = 3\n", "claim_status"),
            ("claim_stale_minutes = 0\n", "claim_stale_minutes"),
            ("claim_stale_minutes = \"2h\"\n", "claim_stale_minutes"),
            ("agents = 1\n", "agents"),
            ("[agents]\nclaude = \"unassigned\"\n", "agents"),
            ("[agents.claude]\nclaim = \"any\"\n", "agents"),
            ("[agents.\"two words\"]\nclaim = \"assigned\"\n", "agents"),
        ] {
            match VaultConfig::parse(text) {
                Err(ConfigError::Value { key: k, .. }) => assert_eq!(k, key, "{text}"),
                other => panic!("{text}: {other:?}"),
            }
        }
    }

    #[test]
    fn r_3_3_81_overwrite_minutes_parses_its_range_and_round_trips() {
        // R-3.3.81, R-3.3.4: 0 to 1440 minutes, written back as read; 10 when missing, and a
        // missing key is never written back.
        whole_number_key_round_trips("overwrite_minutes", &[0, 30, 1440], &|config, minutes| {
            assert_eq!(config.overwrite_minutes, Some(minutes));
            assert_eq!(
                config.overwrite_window(),
                jiff::SignedDuration::from_mins(i64::from(minutes))
            );
        });
        let default = VaultConfig::default();
        assert_eq!(
            default.overwrite_window(),
            jiff::SignedDuration::from_mins(10)
        );
        // Anything else is an error naming the key, never silently replaced.
        key_refuses(
            "overwrite_minutes",
            &[
                "overwrite_minutes = -1\n",
                "overwrite_minutes = 1441\n",
                "overwrite_minutes = \"10m\"\n",
            ],
        );
    }

    /// Each of `values` for the whole-number `key` reads (`check` says what it gives), is
    /// written back as read and reads back the same; the default config doesn't write the key.
    fn whole_number_key_round_trips(key: &str, values: &[u32], check: &dyn Fn(&VaultConfig, u32)) {
        for &value in values {
            let text = format!("{key} = {value}\n");
            let config = VaultConfig::parse(&text).unwrap();
            check(&config, value);
            let written = config.to_toml();
            assert!(written.contains(&text), "{written}");
            assert_eq!(VaultConfig::parse(&written).unwrap(), config);
        }
        assert!(!VaultConfig::default().to_toml().contains(key));
    }

    /// Each of `texts` is an error naming `key`.
    fn key_refuses(key: &str, texts: &[&str]) {
        for text in texts {
            match VaultConfig::parse(text) {
                Err(ConfigError::Value { key: named, .. }) => assert_eq!(named, key),
                other => panic!("{text}: {other:?}"),
            }
        }
    }

    #[test]
    fn r_3_3_100_history_days_parses_its_range_and_round_trips() {
        // R-3.3.100, R-3.3.12: 30 to 3650 days (assumed 2026-12-01, not confirmed), written back
        // as read; 30 when missing, and a missing key is never written back.
        whole_number_key_round_trips("history_days", &[30, 90, 3650], &|config, days| {
            assert_eq!(config.history_days(), days);
            assert_eq!(
                config.retention().full,
                jiff::SignedDuration::from_hours(i64::from(days) * 24)
            );
        });
        let default = VaultConfig::default();
        assert_eq!(default.history_days(), DEFAULT_HISTORY_DAYS);
        assert_eq!(default.retention(), crate::history::Retention::default());
        // Below the default (compaction would drop versions sooner), above ten years, or not a
        // whole number: an error naming the key.
        key_refuses(
            "history_days",
            &[
                "history_days = 29\n",
                "history_days = 0\n",
                "history_days = 3651\n",
                "history_days = \"30d\"\n",
            ],
        );
    }

    #[test]
    fn r_3_3_100_history_days_is_a_minimal_one_key_edit() {
        // R-3.3.100: the key is set, changed and removed in place; every other byte stays.
        let text = "# my vault\nname = \"P\" # mine\n\n[agents.claude]\nclaim = \"assigned\"\n";
        let set = edit_int_key(text, "history_days", Some(90)).unwrap();
        assert_eq!(
            set,
            "# my vault\nname = \"P\" # mine\nhistory_days = 90\n\n[agents.claude]\nclaim = \"assigned\"\n"
        );
        let changed = edit_int_key(&set, "history_days", Some(365)).unwrap();
        assert_eq!(changed, set.replace("= 90", "= 365"));
        assert_eq!(edit_int_key(&set, "history_days", None).unwrap(), text);
        // A value the key can't take is refused, nothing written.
        assert!(edit_int_key(text, "history_days", Some(7)).is_err());
    }

    #[test]
    fn r_3_3_4_unknown_plain_keys_next_to_agents_are_written_back_unchanged() {
        // R-3.3.4, R-3.3.79: regression, `[agents.<name>]` was written before the unknown plain
        // keys, so reading the text back moved them into the last agent's table.
        let text =
            "future_key = 1\n\n[agents.claude]\nclaim = \"unassigned\"\n\n[plugins]\nx = true\n";
        let config = VaultConfig::parse(text).unwrap();
        let written = config.to_toml();
        let again = VaultConfig::parse(&written).unwrap();
        assert_eq!(again, config, "{written}");
        assert_eq!(again.extra.get("future_key"), Some(&Value::Integer(1)));
    }

    /// Unknown top-level keys: plain values and tables, never a known key's name.
    fn arb_extra() -> impl Strategy<Value = Table> {
        proptest::collection::btree_map(
            "x_[a-z]{1,6}",
            prop_oneof![
                any::<i32>().prop_map(|n| Value::Integer(n.into())),
                "[a-z ]{0,8}".prop_map(Value::String),
                any::<bool>().prop_map(Value::Boolean),
                ("[a-z]{1,4}", any::<bool>()).prop_map(|(k, b)| {
                    let mut t = Table::new();
                    t.insert(k, Value::Boolean(b));
                    Value::Table(t)
                }),
            ],
            0..4,
        )
        .prop_map(|m| m.into_iter().collect())
    }

    /// `[agents.<name>]` tables: a mode, and sometimes a key of their own.
    fn arb_agents() -> impl Strategy<Value = String> {
        proptest::collection::btree_map(
            "[a-z]{1,6}",
            (any::<bool>(), proptest::option::of("[a-z]{1,5}")),
            0..3,
        )
        .prop_map(|agents| {
            let mut text = String::new();
            for (name, (unassigned, note)) in agents {
                let mode = if unassigned { "unassigned" } else { "assigned" };
                let _ = writeln!(text, "[agents.{name}]\nclaim = \"{mode}\"");
                if let Some(note) = note {
                    let _ = writeln!(text, "note = \"{note}\"");
                }
            }
            text
        })
    }

    proptest! {
        /// R-3.3.4, R-3.3.79: a config with unknown keys (plain and tables) and agents' tables
        /// writes back to the same config.
        #[test]
        fn r_3_3_4_unknown_keys_and_agents_round_trip(extra in arb_extra(), agents in arb_agents()) {
            let text = format!("{extra}\n{agents}");
            let config = VaultConfig::parse(&text).unwrap();
            prop_assert_eq!(&config.extra, &extra);
            let written = config.to_toml();
            prop_assert_eq!(VaultConfig::parse(&written).unwrap(), config, "{}", written);
        }

        /// R-3.1.65: names are trimmed and kept in order when they differ ignoring case (NFC,
        /// Unicode lower case), rejected as `statuses` when two do not, and what is accepted
        /// writes back to the same config.
        #[test]
        fn r_3_1_65_statuses_round_trip_and_are_unique(
            names in proptest::collection::vec(arb_status_name(), 0..5),
            pad in 0usize..3,
        ) {
            let trimmed: Vec<String> = names.iter().map(|n| n.trim().to_owned()).collect();
            let distinct = trimmed.iter().enumerate().all(|(i, a)| {
                trimmed[..i].iter().all(|b| !crate::model::fold::eq_folded(a, b))
            });
            match VaultConfig::parse(&statuses_line(&names, pad)) {
                Ok(config) => {
                    prop_assert!(distinct);
                    prop_assert_eq!(config.statuses.as_deref(), Some(&trimmed[..]));
                    prop_assert_eq!(VaultConfig::parse(&config.to_toml()).unwrap(), config);
                }
                Err(ConfigError::Value { key, .. }) => {
                    prop_assert!(!distinct);
                    prop_assert_eq!(key, "statuses");
                }
                Err(e) => prop_assert!(false, "{e:?}"),
            }
        }

        /// R-3.1.65: a name and its upper-case or decomposed (NFD) spelling are the same status.
        #[test]
        fn r_3_1_65_a_case_or_nfd_variant_is_a_duplicate(name in arb_status_name(), upper in any::<bool>()) {
            use unicode_normalization::UnicodeNormalization;
            let name = name.trim().to_owned();
            let variant: String = if upper { name.to_uppercase() } else { name.nfd().collect() };
            prop_assume!(crate::format::token_value_writable(&variant));
            prop_assume!(crate::model::fold::eq_folded(&name, &variant));
            match VaultConfig::parse(&statuses_line(&[name.clone(), variant], 0)) {
                Err(ConfigError::Value { key, .. }) => prop_assert_eq!(key, "statuses"),
                other => prop_assert!(false, "{name:?}: {other:?}"),
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // R-3.3.88 agent identity

    #[test]
    fn r_3_3_88_label_and_color_are_read_and_bad_ones_ignored() {
        // R-3.3.88: `label` and `color` beside `claim`; a label that isn't a display name and a
        // colour that names none are ignored (the vault still opens) and kept in the file.
        let text = "[agents.claude]\nclaim = \"unassigned\"\nlabel = \"Claude\"\ncolor = \"teal\"\n\n[agents.bot]\nlabel = \" padded \"\ncolor = \"chartreuse\"\n\n[agents.other]\nlabel = 3\ncolor = 4\n";
        let config = VaultConfig::parse(text).unwrap();
        assert_eq!(config.agent_label("claude"), Some("Claude"));
        assert_eq!(config.agent_color("claude"), AgentColor::Teal);
        assert_eq!(config.claim_mode("claude"), ClaimMode::Unassigned);
        assert_eq!(config.agent_label("bot"), None);
        assert_eq!(config.agent_color("bot"), AgentColor::generated("bot"));
        assert_eq!(config.agent_label("other"), None);
        assert_eq!(
            config.agent_names().collect::<Vec<_>>(),
            ["bot", "claude", "other"]
        );
        let written = config.to_toml();
        assert!(written.contains("chartreuse"), "{written}");
        assert_eq!(VaultConfig::parse(&written).unwrap(), config);
        for (label, ok) in [
            ("Claude", true),
            ("Claude Code · laptop", true),
            ("", false),
            (" x", false),
            ("x ", false),
            ("a\nb", false),
            ("a\tb", false),
        ] {
            assert_eq!(valid_agent_label(label), ok, "{label:?}");
        }
        assert!(valid_agent_label(&"é".repeat(MAX_AGENT_LABEL_CHARS)));
        assert!(!valid_agent_label(&"é".repeat(MAX_AGENT_LABEL_CHARS + 1)));
    }

    #[test]
    fn r_3_3_88_the_generated_colour_is_stable_and_spread() {
        // R-3.3.88: the first four bytes of the name's SHA-256, modulo 12; pinned for a few names
        // so a change of the rule (which would recolour every agent) shows here.
        assert_eq!(
            AgentColor::generated("claude"),
            AgentColor::generated("claude")
        );
        let pinned: Vec<&str> = ["claude", "copilot", "codex", "gemini", "cursor"]
            .iter()
            .map(|n| AgentColor::generated(n).as_str())
            .collect();
        assert_eq!(pinned, ["orange", "red", "indigo", "cyan", "orange"]);
        // Over many names every colour is used.
        let used: std::collections::BTreeSet<AgentColor> = (0..200)
            .map(|i| AgentColor::generated(&format!("agent-{i}")))
            .collect();
        assert_eq!(used.len(), 12);
        for c in AgentColor::ALL {
            assert_eq!(AgentColor::parse(c.as_str()), Some(c));
            assert_eq!(
                serde_json::to_string(&c).unwrap(),
                format!("\"{}\"", c.as_str())
            );
        }
        assert_eq!(AgentColor::parse("Teal"), None);
    }

    #[test]
    fn r_3_10_33_an_agent_change_reads_from_json() {
        // R-3.10.33: a key absent leaves it, `null` removes it; `claim` has a default only, so
        // its `null` is refused, not read as "leave it".
        let read = |json: &str| serde_json::from_str::<AgentChange>(json);
        assert_eq!(read("{}").unwrap(), AgentChange::default());
        assert_eq!(
            read(r#"{"label":null,"color":"teal","claim":"unassigned"}"#).unwrap(),
            AgentChange {
                label: KeyChange::Remove,
                color: KeyChange::Set(AgentColor::Teal),
                claim: Some(ClaimMode::Unassigned),
            }
        );
        let refused = read(r#"{"claim":null}"#).unwrap_err().to_string();
        assert!(refused.contains("`claim` can't be null"), "{refused}");
    }

    const COMMENTED: &str = "# My vault\nname = \"Personal\"   # shown in the sidebar\ntimezone = \"UTC\"\n\n# Agents\n[agents.claude]\nclaim = \"unassigned\" # may take any task\nnote = \"kept\"\n\n[other]\nx = 1\n";

    use KeyChange::{Keep, Remove, Set};

    fn change(
        label: KeyChange<&str>,
        color: KeyChange<AgentColor>,
        claim: Option<ClaimMode>,
    ) -> AgentChange {
        AgentChange {
            label: label.map(str::to_owned),
            color,
            claim,
        }
    }

    #[test]
    fn r_3_3_88_edit_agent_changes_only_its_keys() {
        // R-3.3.88: a minimal edit; comments, order and other keys stay as written.
        let out = edit_agent(
            COMMENTED,
            "claude",
            &change(Set("Claude"), Set(AgentColor::Blue), None),
        )
        .unwrap();
        assert_eq!(
            out,
            "# My vault\nname = \"Personal\"   # shown in the sidebar\ntimezone = \"UTC\"\n\n# Agents\n[agents.claude]\nclaim = \"unassigned\" # may take any task\nnote = \"kept\"\nlabel = \"Claude\"\ncolor = \"blue\"\n\n[other]\nx = 1\n"
        );
        // Changing a value keeps its comment.
        let out = edit_agent(
            COMMENTED,
            "claude",
            &change(Keep, Keep, Some(ClaimMode::Assigned)),
        )
        .unwrap();
        assert!(
            out.contains("claim = \"assigned\" # may take any task\n"),
            "{out}"
        );
        // Removing a key; nothing else moves.
        let out = edit_agent(COMMENTED, "claude", &change(Keep, Keep, None)).unwrap();
        assert_eq!(out, COMMENTED);
        // A new agent gets a table of its own; a table left empty goes, and so does `agents`.
        let out = edit_agent(
            "name = \"V\"\n",
            "bot",
            &change(Keep, Set(AgentColor::Pink), None),
        )
        .unwrap();
        assert_eq!(out, "name = \"V\"\n\n[agents.bot]\ncolor = \"pink\"\n");
        let back = edit_agent(&out, "bot", &change(Keep, Remove, None)).unwrap();
        assert_eq!(back, "name = \"V\"\n");
        // Names TOML must quote are quoted.
        let out = edit_agent("", "claude.code", &change(Set("CC"), Keep, None)).unwrap();
        let config = VaultConfig::parse(&out).unwrap();
        assert_eq!(config.agent_label("claude.code"), Some("CC"));
        // An inline `agents` stays inline.
        let out = edit_agent(
            "agents = { claude = { claim = \"unassigned\" } }\n",
            "bot",
            &change(Set("Bot"), Keep, None),
        )
        .unwrap();
        let config = VaultConfig::parse(&out).unwrap();
        assert_eq!(config.agent_label("bot"), Some("Bot"));
        assert_eq!(config.claim_mode("claude"), ClaimMode::Unassigned);
        assert!(!out.contains('['), "{out}");
        // Dotted keys at the top level.
        let out = edit_agent(
            "agents.claude.claim = \"unassigned\"\n",
            "claude",
            &change(Set("C"), Keep, None),
        )
        .unwrap();
        let config = VaultConfig::parse(&out).unwrap();
        assert_eq!(config.agent_label("claude"), Some("C"));
        assert_eq!(config.claim_mode("claude"), ClaimMode::Unassigned);
    }

    #[test]
    fn r_3_3_88_edit_agent_refuses_what_it_cannot_write() {
        // R-3.3.88: a bad name or label, a file that isn't TOML, `agents` that isn't a table,
        // and a file whose other keys are invalid: nothing to write.
        assert!(matches!(
            edit_agent("", "two words", &AgentChange::default()),
            Err(ConfigError::Value { key: "agents", .. })
        ));
        assert!(matches!(
            edit_agent("", "c", &change(Set(" x"), Keep, None)),
            Err(ConfigError::Value { key: "agents", .. })
        ));
        assert!(matches!(
            edit_agent("name = ", "c", &AgentChange::default()),
            Err(ConfigError::Syntax(_))
        ));
        assert!(matches!(
            edit_agent("agents = 1\n", "c", &AgentChange::default()),
            Err(ConfigError::Value { key: "agents", .. })
        ));
        assert!(matches!(
            edit_agent("[agents]\nc = 1\n", "c", &change(Set("C"), Keep, None)),
            Err(ConfigError::Value { key: "agents", .. })
        ));
        assert!(matches!(
            edit_agent(
                "week_start = \"someday\"\n",
                "c",
                &change(Set("C"), Keep, None)
            ),
            Err(ConfigError::Value {
                key: "week_start",
                ..
            })
        ));
    }

    #[test]
    fn r_3_3_88_edit_agent_writes_the_table_read_in_another_case() {
        // R-3.3.88 (review question vault-core-session#2, assumed 2026-11-30, not confirmed):
        // a save under another spelling changes the table the agent is read from instead of
        // adding a second one that would shadow its claim mode. Regression: `[agents.claude]`
        // was added next to `[agents.Claude]`.
        let text = "[agents.Claude]\nclaim = \"unassigned\"\n";
        let out = edit_agent(text, "claude", &change(Keep, Set(AgentColor::Teal), None)).unwrap();
        assert_eq!(
            out,
            "[agents.Claude]\nclaim = \"unassigned\"\ncolor = \"teal\"\n"
        );
        let config = VaultConfig::parse(&out).unwrap();
        assert_eq!(config.agent_names().collect::<Vec<_>>(), ["Claude"]);
        assert_eq!(config.claim_mode("claude"), ClaimMode::Unassigned);
        assert_eq!(config.agent_color("claude"), AgentColor::Teal);
        // The exact spelling first, then the first in sorted order: what `agent_key` reads.
        let two = "[agents.claude]\nnote = \"b\"\n\n[agents.CLAUDE]\nnote = \"a\"\n";
        let out = edit_agent(two, "Claude", &change(Set("C"), Keep, None)).unwrap();
        let config = VaultConfig::parse(&out).unwrap();
        assert_eq!(config.agent_key("Claude"), "CLAUDE");
        assert_eq!(config.agent_label("Claude"), Some("C"));
        assert_eq!(config.agent_label("claude"), None);
        assert_eq!(config.agent_names().count(), 2);
        // Removing the last key of a table in another case removes that table.
        let back = edit_agent(
            "[agents.Bot]\ncolor = \"pink\"\n",
            "bot",
            &change(Keep, Remove, None),
        )
        .unwrap();
        assert_eq!(back, "");
    }

    proptest! {
        /// R-3.3.88: an edit under any case spelling of an agent that has a table changes the
        /// table `agent_key` reads, adds none, and reads back through every spelling.
        #[test]
        fn r_3_3_88_an_edit_in_another_case_adds_no_table(
            agents in arb_agents(),
            pick in any::<prop::sample::Index>(),
            color in prop::sample::select(vec![AgentColor::Teal, AgentColor::Pink, AgentColor::Blue]),
        ) {
            let before = VaultConfig::parse(&agents).unwrap();
            let names: Vec<String> = before.agent_names().map(str::to_owned).collect();
            prop_assume!(!names.is_empty());
            let name = &names[pick.index(names.len())];
            let variant = name.to_uppercase();
            let out = edit_agent(&agents, &variant, &change(Keep, Set(color), None)).unwrap();
            let after = VaultConfig::parse(&out).unwrap();
            prop_assert_eq!(after.agent_names().count(), names.len());
            prop_assert_eq!(after.agent_key(&variant), before.agent_key(&variant));
            prop_assert_eq!(after.agent_color(&variant), color);
            prop_assert_eq!(after.claim_mode(&variant), before.claim_mode(&variant));
        }
    }

    fn arb_change() -> impl Strategy<Value = AgentChange> {
        fn key<T: std::fmt::Debug + Clone + 'static>(
            value: impl Strategy<Value = T> + 'static,
        ) -> impl Strategy<Value = KeyChange<T>> {
            prop_oneof![
                Just(KeyChange::Keep),
                Just(KeyChange::Remove),
                value.prop_map(KeyChange::Set),
            ]
        }
        let label = key("[A-Za-zé·][A-Za-z é·0-9]{0,10}[A-Za-z0-9]");
        let color = key(prop::sample::select(AgentColor::ALL.to_vec()));
        let claim = prop::option::of(prop::sample::select(vec![
            ClaimMode::Assigned,
            ClaimMode::Unassigned,
        ]));
        (label, color, claim).prop_map(|(label, color, claim)| AgentChange {
            label,
            color,
            claim,
        })
    }

    proptest! {
        #[test]
        fn r_3_3_88_edits_apply_exactly_and_keep_the_rest(
            name in prop::sample::select(vec!["claude", "bot", "x.y", "copilot"]),
            changes in prop::collection::vec(arb_change(), 1..5),
        ) {
            // R-3.3.88: after any edits the file reads back with exactly those values for that
            // agent, every other agent and key as before, and the lines before `# Agents` kept.
            let mut text = COMMENTED.to_owned();
            let before = VaultConfig::parse(COMMENTED).unwrap();
            let (mut label, mut color, mut claim) = (None::<String>, None::<AgentColor>, before.agent_modes.get(name).copied());
            for c in &changes {
                text = edit_agent(&text, name, c).unwrap();
                match &c.label { Keep => {} Remove => label = None, Set(l) => label = Some(l.clone()) }
                match c.color { Keep => {} Remove => color = None, Set(k) => color = Some(k) }
                if let Some(m) = c.claim { claim = Some(m); }
                // Idempotent: the same edit again changes nothing.
                prop_assert_eq!(edit_agent(&text, name, c).unwrap(), text.clone());
            }
            let after = VaultConfig::parse(&text).unwrap();
            prop_assert_eq!(after.agent_label(name), label.as_deref());
            prop_assert_eq!(after.agent_colors.get(name).copied(), color);
            prop_assert_eq!(after.agent_modes.get(name).copied(), claim);
            prop_assert!(text.starts_with("# My vault\nname = \"Personal\"   # shown in the sidebar\ntimezone = \"UTC\"\n"));
            prop_assert_eq!(&after.name, &before.name);
            prop_assert_eq!(&after.extra, &before.extra);
            for other in before.agent_names().filter(|n| *n != name) {
                prop_assert_eq!(after.agents.as_ref().and_then(|t| t.get(other)), before.agents.as_ref().and_then(|t| t.get(other)));
            }
        }
    }
}
