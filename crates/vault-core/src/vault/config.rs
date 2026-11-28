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
    "statuses",
];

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
    /// `statuses`, the in-between task statuses in order (R-3.1.65), when the file has the key;
    /// `None` means [`DEFAULT_STATUSES`] and is not written back. [`VaultConfig::statuses`] reads it.
    pub statuses: Option<Vec<String>>,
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
            statuses: None,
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

/// A folder setting, `attachments` (R-3.1.59): a portable vault path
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
    fn r_3_3_4_a_projects_key_is_an_unknown_key() {
        // R-3.3.4, R-3.1.36: there is no projects folder (docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md;
        // this test read `projects` as the projects folder before it), so an older vault's
        // `projects` key is kept and written back like any unknown key, whatever its value.
        assert!(!VaultConfig::default().to_toml().contains("projects"));
        for value in ["\"work/clients/\"", "3", "\".mimirbase\""] {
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

    proptest! {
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
