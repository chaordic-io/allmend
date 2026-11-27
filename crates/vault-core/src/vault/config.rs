//! `.mimirbase/config.toml`: the synced vault settings (docs/spec/01-vault-format.md "Layout"; R-3.3.4).

use std::fmt::Write as _;

use jiff::civil::Weekday;
use toml::{Table, Value};

use crate::paths::VaultPath;

/// The config file's path in the vault.
pub const CONFIG_PATH: &str = ".mimirbase/config.toml";

/// The keys 01 defines; every other key is kept as it is (R-3.3.4).
pub const KNOWN_KEYS: [&str; 7] = [
    "name",
    "timezone",
    "inbox",
    "daily_note",
    "week_start",
    "attachments",
    "projects",
];

/// Why the config cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    /// The file is not valid TOML.
    #[error("`.mimirbase/config.toml` is not valid TOML: {0}")]
    Syntax(String),
    /// A known key has a value of the wrong type or form.
    #[error("`.mimirbase/config.toml`: `{key}` {problem}")]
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
    /// The folder whose direct subfolders are projects (R-3.1.36): `projects` by default.
    pub projects: VaultPath,
    /// Every key this build does not know, as read.
    pub extra: Table,
}

/// The default inbox path (01 "Layout").
pub const DEFAULT_INBOX: &str = "Inbox.md";

/// The default daily-note template (01 "Layout").
pub const DEFAULT_DAILY_NOTE: &str = "daily/{yyyy}-{MM}-{dd}.md";

/// The default attachments folder (R-3.1.59).
pub const DEFAULT_ATTACHMENTS: &str = "attachments";

/// The default projects folder (R-3.1.36).
pub const DEFAULT_PROJECTS: &str = "projects";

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
        if let Some(v) = take_string(&mut table, "projects")? {
            config.projects = folder_key(&v, "projects")?;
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
        known.insert("projects".into(), Value::String(self.projects.to_string()));
        let mut out = String::new();
        for key in KNOWN_KEYS {
            if let Some(value) = known.get(key) {
                let _ = writeln!(out, "{key} = {value}"); // writing to a String cannot fail
            }
        }
        if !self.extra.is_empty() {
            out.push('\n');
            out.push_str(&self.extra.to_string());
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
            projects: VaultPath::new(DEFAULT_PROJECTS).unwrap_or_else(|_| unreachable!()),
            extra: Table::new(),
        }
    }
}

/// A folder setting, `attachments` (R-3.1.59) or `projects` (R-3.1.36): a portable vault path
/// (a trailing `/` is dropped), not under `.mimirbase/` and not a note.
fn folder_key(v: &str, key: &'static str) -> Result<VaultPath, ConfigError> {
    let problem = |problem: String| ConfigError::Value { key, problem };
    let path = VaultPath::new(v.strip_suffix('/').unwrap_or(v))
        .map_err(|e| problem(format!("is not a portable vault path: {e}")))?;
    if crate::paths::is_vault_dir(&path)
        || path.as_str().eq_ignore_ascii_case(".mimirbase")
        || path.is_markdown()
    {
        return Err(problem(format!(
            "must be a folder outside `.mimirbase/`, not `{v}`"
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
             attachments = \"attachments\"\nprojects = \"projects\"\n"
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
            ("attachments = \".mimirbase/files\"", "attachments"),
            ("attachments = \"files.md\"", "attachments"),
            ("attachments = \".MIMIRBASE\"", "attachments"),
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
    fn r_3_1_36_the_projects_folder_is_configurable() {
        // R-3.1.36 (proposal projects-tasks-notes-ux §3): `projects` unless set.
        assert_eq!(VaultConfig::default().projects.as_str(), "projects");
        let config = VaultConfig::parse("projects = \"work/clients/\"").unwrap();
        assert_eq!(config.projects.as_str(), "work/clients");
        assert_eq!(VaultConfig::parse(&config.to_toml()).unwrap(), config);
        for bad in ["\".mimirbase\"", "\"a.md\"", "\"../x\"", "3"] {
            assert!(
                VaultConfig::parse(&format!("projects = {bad}")).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn strings_are_escaped() {
        let config = VaultConfig::new("A \"quoted\" \\ name", "UTC");
        assert_eq!(VaultConfig::parse(&config.to_toml()).unwrap(), config);
    }
}
