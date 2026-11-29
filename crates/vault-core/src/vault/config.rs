//! `.allmend/config.toml`: the synced vault settings (docs/spec/01-vault-format.md "Layout"; R-3.3.4).

use std::fmt::Write as _;

use jiff::civil::Weekday;
use toml::{Table, Value};

use crate::paths::VaultPath;

/// The config file's path in the vault.
pub const CONFIG_PATH: &str = concat!(vault_dir!(), "/config.toml");

/// The keys 01 defines; every other key is kept as it is (R-3.3.4).
pub const KNOWN_KEYS: [&str; 11] = [
    "name",
    "timezone",
    "inbox",
    "daily_note",
    "week_start",
    "attachments",
    "statuses",
    "claim_status",
    "claim_stale_minutes",
    "overwrite_minutes",
    "agents",
];

/// How long a claimed task may stay unchanged before it is shown stale (R-3.3.79): 2 hours.
pub const DEFAULT_CLAIM_STALE_MINUTES: u32 = 120;

/// How recent a change must be for an outside write that removes its text to be flagged in the
/// Changes feed (R-3.3.81): 10 minutes (assumed 2026-11-29, not confirmed).
pub const DEFAULT_OVERWRITE_MINUTES: u32 = 10;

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
    /// `[agents.<name>]`: each local agent's `claim` mode (R-3.3.79), by agent name.
    pub agent_modes: std::collections::BTreeMap<String, ClaimMode>,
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

    /// The claim mode of the local agent `name` (`claude` for `agent:claude`): its
    /// `[agents.<name>] claim`, else [`ClaimMode::Assigned`] (R-3.3.79).
    #[must_use]
    pub fn claim_mode(&self, name: &str) -> ClaimMode {
        self.agent_modes.get(name).copied().unwrap_or_default()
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
        if let Some(v) = table.remove("agents") {
            let (modes, raw) = agents_key(v)?;
            config.agent_modes = modes;
            config.agents = Some(raw);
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
        known.insert(
            "week_start".into(),
            Value::String(weekday_name(self.week_start).into()),
        );
        known.insert(
            "attachments".into(),
            Value::String(self.attachments.to_string()),
        );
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
            statuses: None,
            claim_status: None,
            claim_stale_minutes: None,
            overwrite_minutes: None,
            agent_modes: std::collections::BTreeMap::new(),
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

/// `agents` (R-3.3.79): a table of agent names, each a table whose `claim` is `assigned` or
/// `unassigned`; other keys in them are kept. Returns the modes and the table as read.
fn agents_key(
    v: Value,
) -> Result<(std::collections::BTreeMap<String, ClaimMode>, Table), ConfigError> {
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
    let mut modes = std::collections::BTreeMap::new();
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
                modes.insert(name.clone(), ClaimMode::Assigned);
            }
            Some(Value::String(m)) if m == "unassigned" => {
                modes.insert(name.clone(), ClaimMode::Unassigned);
            }
            Some(other) => {
                return Err(problem(format!(
                    "`{name}`'s `claim` must be `assigned` or `unassigned`, not {other}"
                )));
            }
        }
    }
    Ok((modes, table))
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
        for minutes in [0u32, 30, 1440] {
            let text = format!("overwrite_minutes = {minutes}\n");
            let config = VaultConfig::parse(&text).unwrap();
            assert_eq!(config.overwrite_minutes, Some(minutes), "{text}");
            assert_eq!(
                config.overwrite_window(),
                jiff::SignedDuration::from_mins(i64::from(minutes))
            );
            let written = config.to_toml();
            assert!(written.contains(&text), "{written}");
            assert_eq!(VaultConfig::parse(&written).unwrap(), config);
        }
        let default = VaultConfig::default();
        assert_eq!(
            default.overwrite_window(),
            jiff::SignedDuration::from_mins(10)
        );
        assert!(!default.to_toml().contains("overwrite_minutes"));
        // Anything else is an error naming the key, never silently replaced.
        for text in [
            "overwrite_minutes = -1\n",
            "overwrite_minutes = 1441\n",
            "overwrite_minutes = \"10m\"\n",
        ] {
            match VaultConfig::parse(text) {
                Err(ConfigError::Value { key, .. }) => assert_eq!(key, "overwrite_minutes"),
                other => panic!("{text}: {other:?}"),
            }
        }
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
}
