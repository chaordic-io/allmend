// SPDX-License-Identifier: AGPL-3.0-or-later
//! The people a task can be assigned to, kept as `members.json` (R-3.1.82, R-3.1.83;
//! docs/proposals/people-and-agents-list.md §3.1): a local-only vault's collaborators in
//! `.allmend/members.json`, a vault file only vault-core writes; a vault on a sync server's
//! members in the device cache `.allmend/local/sync/members.json`, never a vault file.
//!
//! This module is the file's one reader and writer: pure functions over its text. Reading is
//! forgiving (a missing file is an empty list, an entry it can't use is skipped and reported, a
//! file it can't read at all is reported and never saved over); writing is canonical (entries
//! sorted by handle, one per line), so a change touches only its own line and two devices editing
//! the file through git or Syncthing merge line by line. Unknown fields are kept.

use serde_json::{Map, Value};
use unicode_normalization::UnicodeNormalization;

use crate::model::KnownKey;

/// The local-only vault's collaborators (R-3.1.82): a vault file.
pub const MEMBERS_PATH: &str = concat!(vault_dir!(), "/members.json");

/// The member cache of a vault on a sync server (R-3.1.82): per device, never synced.
pub const MEMBERS_CACHE_PATH: &str = concat!(vault_dir!(), "/local/sync/members.json");

/// A vault's remote (R-3.3.62): per device, never synced. Its presence makes the vault one on a
/// sync server, whose people are its members (R-3.1.82).
pub const REMOTE_PATH: &str = concat!(vault_dir!(), "/local/remote.json");

/// The version of the file's shape this core reads and writes.
pub const MEMBERS_VERSION: u64 = 1;

/// The longest person handle (R-3.8.9); the server's `Handle` uses the same.
pub const MAX_HANDLE_LEN: usize = 32;

/// The longest default handle before a `-2` suffix (R-3.1.83).
const DEFAULT_HANDLE_LEN: usize = 28;

/// A person's handle (R-3.1.83): 1 to 32 of `a-z 0-9 - _`, starting with a letter or digit,
/// the rule of the server's member handles (R-3.8.9, `allmend-server`'s `Handle::parse`), so a
/// collaborator's handle can become a member's unchanged. No normalisation: capitals are
/// refused, so what is checked is exactly what `@assign(…)` holds.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PersonHandle(String);

impl PersonHandle {
    /// `raw` when it is a person handle.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        let mut bytes = raw.bytes();
        let first_ok = bytes
            .next()
            .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
        let rest_ok =
            bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
        (first_ok && rest_ok && raw.len() <= MAX_HANDLE_LEN).then(|| Self(raw.to_owned()))
    }

    /// The handle.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Why a handle can't be a collaborator's (R-3.1.83).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandleProblem {
    /// It breaks the handle rule.
    Invalid,
    /// It is one of the format's token keys (`due`, `p`, `assign`, …), which capture reads as a
    /// token, not an assignee (R-3.7.9).
    TokenKey,
}

/// Checks a handle a collaborator is to be given (R-3.1.83): the handle rule, and none of the
/// format's token keys.
///
/// # Errors
/// The [`HandleProblem`].
pub fn collaborator_handle(raw: &str) -> Result<PersonHandle, HandleProblem> {
    let handle = PersonHandle::parse(raw).ok_or(HandleProblem::Invalid)?;
    if is_token_key(raw) {
        return Err(HandleProblem::TokenKey);
    }
    Ok(handle)
}

fn is_token_key(handle: &str) -> bool {
    KnownKey::ALL
        .iter()
        .any(|k| k.as_str().eq_ignore_ascii_case(handle))
}

/// The handle a person named `name` gets by default (R-3.1.83): lower case, accents removed
/// (NFKD, then ASCII only), every run of other characters one `-`, cut at 28 characters; then
/// `-2`, `-3`, … while `taken` says it is taken or it is a token key. `person` when nothing is
/// left of the name. "Lee Chen" → `lee-chen`, "Zoë" → `zoe`.
#[must_use]
pub fn default_handle(name: &str, taken: impl Fn(&str) -> bool) -> PersonHandle {
    let mut reduced = String::new();
    let mut gap = false;
    for c in name.nfkd().filter(char::is_ascii) {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_alphanumeric() || c == '_' {
            if gap && !reduced.is_empty() {
                reduced.push('-');
            }
            gap = false;
            reduced.push(c);
        } else {
            gap = true;
        }
    }
    let mut base: String = reduced
        .trim_start_matches(['_', '-'])
        .chars()
        .take(DEFAULT_HANDLE_LEN)
        .collect();
    while base.ends_with('-') {
        base.pop();
    }
    if base.is_empty() {
        "person".clone_into(&mut base);
    }
    let free = |h: &str| !taken(h) && !is_token_key(h);
    if free(&base) {
        return PersonHandle(base);
    }
    // A file never holds four billion people: the search always ends with a free handle.
    let found = (2..=u32::MAX)
        .map(|n| PersonHandle(format!("{base}-{n}")))
        .find(|h| free(h.as_str()));
    found.unwrap_or(PersonHandle(base))
}

/// The longest display name, in characters: the agent label rule (R-3.3.88).
pub use super::config::MAX_AGENT_LABEL_CHARS as MAX_NAME_CHARS;

/// Whether `name` is a display name a person may have: the agent label rule (R-3.3.88).
#[must_use]
pub fn valid_name(name: &str) -> bool {
    super::config::valid_agent_label(name)
}

/// One usable entry of a members file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// The handle, as written in `@assign(…)`.
    pub handle: String,
    /// The display name, when the entry has a valid one.
    pub name: Option<String>,
    /// The member's role, in the cache only (`owner`, `editor`, `viewer`).
    pub role: Option<String>,
}

/// A members file as read (R-3.1.82): its entries in file order and its other top-level fields,
/// each kept as written so a write keeps what this core does not know.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MembersFile {
    entries: Vec<Value>,
    extra: Map<String, Value>,
}

/// Why a members file can't be read at all (R-3.1.82): it is reported and never saved over.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Damaged {
    /// Not JSON.
    #[error("not JSON: {0}")]
    Syntax(String),
    /// JSON of another shape.
    #[error("{0}")]
    Shape(String),
    /// Written by a newer version of Allmend.
    #[error("written by a newer version (version {0})")]
    Newer(u64),
}

/// What a write of the file can't do (R-3.10.46).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MembersEditError {
    /// The file is damaged: it is never saved over.
    #[error("the collaborators file can't be read: {0}")]
    Damaged(#[from] Damaged),
    /// A handle the rule refuses.
    #[error(
        "`{0}` is not a person's handle (1 to 32 of a-z, 0-9, - and _, starting with a letter or digit)"
    )]
    InvalidHandle(String),
    /// A handle that is a token key of the format.
    #[error("`{0}` is a token key of the format (`@{0}`), not a person's handle")]
    TokenKey(String),
    /// A display name the rule refuses.
    #[error(
        "a person's name is one line of 1 to {MAX_NAME_CHARS} characters without spaces around it"
    )]
    InvalidName,
    /// A handle the file already has.
    #[error("`{0}` is already in the list")]
    Taken(String),
    /// A handle the file doesn't have.
    #[error("`{0}` is not in the list")]
    Missing(String),
}

impl MembersEditError {
    /// The request field the error is about.
    #[must_use]
    pub fn field(&self) -> Option<&'static str> {
        match self {
            Self::InvalidHandle(_) | Self::TokenKey(_) | Self::Taken(_) | Self::Missing(_) => {
                Some("handle")
            }
            Self::InvalidName => Some("name"),
            Self::Damaged(_) => None,
        }
    }
}

/// An entry of the file this core can't use (R-3.1.82): skipped, reported, kept on write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    /// The entry's position in the file, from 0.
    pub index: usize,
    /// Why.
    pub problem: String,
}

impl MembersFile {
    /// Reads a members file's text (R-3.1.82); `None` (no file) is an empty list.
    ///
    /// # Errors
    /// [`Damaged`] when the text is not JSON of the file's shape, or a newer version's.
    pub fn parse(text: Option<&str>) -> Result<Self, Damaged> {
        let Some(text) = text else {
            return Ok(Self::default());
        };
        let value: Value =
            serde_json::from_str(text).map_err(|e| Damaged::Syntax(e.to_string()))?;
        let Value::Object(mut top) = value else {
            return Err(Damaged::Shape("must be an object".to_owned()));
        };
        match top.remove("version") {
            Some(Value::Number(n)) if n.as_u64() == Some(MEMBERS_VERSION) => {}
            Some(Value::Number(n)) if n.as_u64().is_some_and(|v| v > MEMBERS_VERSION) => {
                return Err(Damaged::Newer(n.as_u64().unwrap_or_default()));
            }
            _ => {
                return Err(Damaged::Shape(format!(
                    "`version` must be {MEMBERS_VERSION}"
                )));
            }
        }
        let entries = match top.remove("members") {
            Some(Value::Array(entries)) => entries,
            None => Vec::new(),
            Some(_) => return Err(Damaged::Shape("`members` must be a list".to_owned())),
        };
        Ok(Self {
            entries,
            extra: top,
        })
    }

    /// The usable entries in file order, and the ones skipped: not an object, no valid handle,
    /// or a handle an earlier entry has. An invalid `name` is left out (the handle shows).
    #[must_use]
    pub fn members(&self) -> (Vec<Member>, Vec<Skipped>) {
        let mut out: Vec<Member> = Vec::new();
        let mut skipped = Vec::new();
        for (index, entry) in self.entries.iter().enumerate() {
            let handle = entry.get("handle").and_then(Value::as_str);
            let Some(handle) = handle.and_then(PersonHandle::parse) else {
                let problem = match handle {
                    Some(h) => format!("`{h}` is not a person's handle"),
                    None => "an entry without a `handle`".to_owned(),
                };
                skipped.push(Skipped { index, problem });
                continue;
            };
            if out.iter().any(|m| m.handle == handle.as_str()) {
                skipped.push(Skipped {
                    index,
                    problem: format!("`{}` is listed twice", handle.as_str()),
                });
                continue;
            }
            let text = |key: &str| entry.get(key).and_then(Value::as_str);
            out.push(Member {
                handle: handle.0,
                name: text("name").filter(|n| valid_name(n)).map(str::to_owned),
                role: text("role").map(str::to_owned),
            });
        }
        (out, skipped)
    }

    /// Whether `handle` is an entry's handle, valid or not.
    fn position(&self, handle: &str) -> Option<usize> {
        self.entries
            .iter()
            .position(|e| e.get("handle").and_then(Value::as_str) == Some(handle))
    }

    /// Adds a person (R-3.10.46): `handle` (else the default from `name`, R-3.1.83) with `name`.
    /// Returns the handle written.
    ///
    /// # Errors
    /// A handle or name the rules refuse; a handle the file has.
    pub fn add(&mut self, handle: Option<&str>, name: &str) -> Result<String, MembersEditError> {
        if !valid_name(name) {
            return Err(MembersEditError::InvalidName);
        }
        let handle = match handle {
            Some(h) => {
                let handle = collaborator_handle(h).map_err(|p| match p {
                    HandleProblem::Invalid => MembersEditError::InvalidHandle(h.to_owned()),
                    HandleProblem::TokenKey => MembersEditError::TokenKey(h.to_owned()),
                })?;
                if self.position(h).is_some() {
                    return Err(MembersEditError::Taken(h.to_owned()));
                }
                handle
            }
            None => default_handle(name, |h| self.position(h).is_some()),
        };
        let mut entry = Map::new();
        entry.insert("handle".into(), Value::from(handle.as_str()));
        entry.insert("name".into(), Value::from(name));
        entry.insert("kind".into(), Value::from("person"));
        self.entries.push(Value::Object(entry));
        Ok(handle.0)
    }

    /// Changes the display name of `handle` (R-3.10.46); the handle never changes.
    ///
    /// # Errors
    /// A name the rule refuses; a handle the file doesn't have.
    pub fn rename(&mut self, handle: &str, name: &str) -> Result<(), MembersEditError> {
        if !valid_name(name) {
            return Err(MembersEditError::InvalidName);
        }
        let i = self
            .position(handle)
            .ok_or_else(|| MembersEditError::Missing(handle.to_owned()))?;
        if let Some(Value::Object(entry)) = self.entries.get_mut(i) {
            entry.insert("name".into(), Value::from(name));
        }
        Ok(())
    }

    /// Removes every entry of `handle` (R-3.10.46).
    ///
    /// # Errors
    /// A handle the file doesn't have.
    pub fn remove(&mut self, handle: &str) -> Result<(), MembersEditError> {
        let before = self.entries.len();
        self.entries
            .retain(|e| e.get("handle").and_then(Value::as_str) != Some(handle));
        if self.entries.len() == before {
            return Err(MembersEditError::Missing(handle.to_owned()));
        }
        Ok(())
    }

    /// The member cache of a vault on a sync server, replaced in full from the server's list
    /// (R-3.1.82): each member a person with their handle and, when known, their role; `as_of`
    /// (RFC 3339) when it was replaced. Nothing else of the server's answer goes in.
    #[must_use]
    pub fn from_server<'a>(
        members: impl IntoIterator<Item = (&'a str, Option<&'a str>)>,
        as_of: &str,
    ) -> Self {
        let entries = members
            .into_iter()
            .map(|(handle, role)| {
                let mut entry = Map::new();
                entry.insert("handle".into(), Value::from(handle));
                entry.insert("kind".into(), Value::from("person"));
                if let Some(role) = role {
                    entry.insert("role".into(), Value::from(role));
                }
                Value::Object(entry)
            })
            .collect();
        let mut extra = Map::new();
        extra.insert("as_of".into(), Value::from(as_of));
        Self { entries, extra }
    }

    /// Whether the file has no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The file's canonical text (R-3.1.82): `version`, then `members`, one entry per line in
    /// handle order (entries without a valid handle last, in file order), then the other top-level
    /// fields by name; in each entry `handle`, `name`, `kind`, `role`, then the others by name;
    /// two-space indent and a trailing newline.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut entries: Vec<&Value> = self.entries.iter().collect();
        entries.sort_by(|a, b| {
            // Only a valid handle sorts; every other entry goes last (R-3.1.82).
            let key = |v: &Value| {
                v.get("handle")
                    .and_then(Value::as_str)
                    .and_then(PersonHandle::parse)
            };
            match (key(a), key(b)) {
                (Some(x), Some(y)) => x.cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            }
        });
        let mut out = format!("{{\n  \"version\": {MEMBERS_VERSION},\n  \"members\": [");
        if entries.is_empty() {
            out.push(']');
        } else {
            for (i, entry) in entries.iter().enumerate() {
                out.push_str(if i == 0 { "\n    " } else { ",\n    " });
                out.push_str(&entry_line(entry));
            }
            out.push_str("\n  ]");
        }
        let mut extra: Vec<(&String, &Value)> = self.extra.iter().collect();
        extra.sort_by(|a, b| a.0.cmp(b.0));
        for (key, value) in extra {
            out.push_str(",\n  ");
            out.push_str(&json(&Value::from(key.as_str())));
            out.push_str(": ");
            out.push_str(&json(value));
        }
        out.push_str("\n}\n");
        out
    }
}

/// One entry on one line: its known fields first, in their order, then the rest by name.
fn entry_line(entry: &Value) -> String {
    const ORDER: [&str; 4] = ["handle", "name", "kind", "role"];
    let Value::Object(fields) = entry else {
        return json(entry);
    };
    let mut keys: Vec<&String> = fields.keys().collect();
    keys.sort_by_key(|k| (ORDER.iter().position(|o| o == k).unwrap_or(ORDER.len()), *k));
    let parts: Vec<String> = keys
        .into_iter()
        .map(|k| format!("{}: {}", json(&Value::from(k.as_str())), json(&fields[k])))
        .collect();
    format!("{{{}}}", parts.join(", "))
}

fn json(v: &Value) -> String {
    // A `Value` always serialises.
    serde_json::to_string(v).unwrap_or_default()
}

/// Every read of the file: its usable members, the ones skipped, or why it can't be read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MembersRead {
    /// The usable entries.
    pub members: Vec<Member>,
    /// The entries skipped.
    pub skipped: Vec<Skipped>,
    /// Why the file can't be read, when it can't.
    pub damaged: Option<String>,
    /// The cache's `as_of` (RFC 3339), when it has one.
    pub as_of: Option<String>,
    /// Whether the file exists.
    pub exists: bool,
}

/// Reads a members file's text forgivingly (R-3.1.82): a damaged file gives no members.
#[must_use]
pub fn read_members(text: Option<&str>) -> MembersRead {
    match MembersFile::parse(text) {
        Ok(file) => {
            let (members, skipped) = file.members();
            MembersRead {
                members,
                skipped,
                damaged: None,
                as_of: file
                    .extra
                    .get("as_of")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                exists: text.is_some(),
            }
        }
        Err(e) => MembersRead {
            damaged: Some(e.to_string()),
            exists: text.is_some(),
            ..MembersRead::default()
        },
    }
}

#[cfg(test)]
#[path = "members_tests.rs"]
mod tests;
