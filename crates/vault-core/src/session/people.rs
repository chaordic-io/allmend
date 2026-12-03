// SPDX-License-Identifier: AGPL-3.0-or-later
//! The people list (R-3.10.45, R-3.10.46; docs/proposals/people-and-agents-list.md §3.2, §3.5):
//! whom a task in the vault can be assigned to, from the vault's collaborators (local-only) or
//! its members (on a sync server), its agents and the handles in use; and the writes of the
//! local collaborators file, `.allmend/members.json`, and of an agent's `[agents.<name>]` table
//! when it is connected.

use std::collections::BTreeMap;

use super::Session;
use super::agents::agent_of;
use super::api::{Collaborator, PeopleFile, Person, PersonKind, PersonSource};
use super::error::{ApiError, Refusal};
use crate::history::Actor;
use crate::lint::{Code, Diagnostic};
use crate::model::TaskStatus;
use crate::model::fold::fold;
use crate::paths::VaultPath;
use crate::query::TaskView;
use crate::vault::members::{
    MEMBERS_CACHE_PATH, MEMBERS_PATH, MembersEditError, MembersFile, MembersRead, REMOTE_PATH,
    read_members,
};
use crate::vault::{
    AgentChange, AgentColor, ClaimMode, KeyChange, RetryError, VaultConfig, VaultError,
    WriteOutcome, edit_agent,
};

fn path(p: &str) -> VaultPath {
    VaultPath::new(p).unwrap_or_else(|_| unreachable!("a constant path"))
}

impl From<MembersEditError> for ApiError {
    fn from(e: MembersEditError) -> Self {
        let field = e.field();
        let err = match e {
            MembersEditError::Missing(_) => Self::not_found(e.to_string()),
            MembersEditError::Damaged(_) => {
                Self::invalid(e.to_string()).with_refusal(Refusal::DamagedMembersFile)
            }
            _ => Self::invalid(e.to_string()),
        };
        match field {
            Some(f) => err.with_field(f),
            None => err,
        }
    }
}

impl Session {
    /// Whether the vault is on a sync server (R-3.1.82): it has a remote (R-3.3.62). A remote
    /// file that can't be read is an error, never taken as "local-only".
    ///
    /// # Errors
    /// Storage errors.
    fn has_remote(&self) -> Result<bool, ApiError> {
        Ok(self.vault.fs().read(&path(REMOTE_PATH))?.is_some())
    }

    /// The members file at `p` as read, forgivingly (R-3.1.82). A file that is no UTF-8 is a
    /// damaged one.
    fn read_members_at(&self, p: &str) -> Result<MembersRead, ApiError> {
        let bytes = self.vault.fs().read(&path(p))?;
        Ok(match bytes.map(String::from_utf8) {
            None => read_members(None),
            Some(Ok(text)) => read_members(Some(&text)),
            Some(Err(_)) => MembersRead {
                damaged: Some("not UTF-8 text".to_owned()),
                exists: true,
                ..MembersRead::default()
            },
        })
    }

    /// How many open tasks each folded handle is assigned to, and every handle in use (on any
    /// task) by its folded form, spelled as first seen in path order.
    fn assignee_counts(&self) -> (BTreeMap<String, usize>, BTreeMap<String, String>) {
        let mut open: BTreeMap<String, usize> = BTreeMap::new();
        let mut in_use: BTreeMap<String, String> = BTreeMap::new();
        for t in self.index.tasks() {
            let is_open = t.status() == TaskStatus::Open;
            for a in t.assignees() {
                let key = fold(a);
                if is_open {
                    *open.entry(key.clone()).or_default() += 1;
                }
                in_use.entry(key).or_insert_with(|| a.to_owned());
            }
        }
        (open, in_use)
    }

    /// Whom a task in this vault can be assigned to (R-3.10.45): the people (the collaborators
    /// in `.allmend/members.json` in a local-only vault; the members in the device's member
    /// cache in a vault on a sync server, a collaborator a member has merged into that member),
    /// the agents [`Session::list_agents`] knows, and every handle in use on no list, as
    /// written (in a synced vault a person handle among them is `former`, only against a member
    /// cache this device has and can read). Handles match with
    /// their case folded, as `assign:` does (R-3.2.13). People come first by display name (else
    /// handle), then agents, then the handles in use only; the app orders each group by the
    /// locale's collation.
    ///
    /// # Errors
    /// Storage errors; history can't be read.
    pub fn people(&self) -> Result<Vec<Person>, ApiError> {
        let synced = self.has_remote()?;
        let config = self.config();
        let (open, in_use) = self.assignee_counts();
        let count = |handle: &str| open.get(&fold(handle)).copied().unwrap_or(0);
        let mut people: BTreeMap<String, Person> = BTreeMap::new();
        let new = |handle: &str, kind, source| Person {
            vault: self.id.clone(),
            handle: handle.to_owned(),
            name: None,
            kind,
            sources: vec![source],
            role: None,
            former: false,
            color: None,
            open_tasks: count(handle),
        };
        let collaborators = self.read_members_at(MEMBERS_PATH)?.members;
        // "Former member" is said only against a member list this device has and can read: with
        // none fetched yet, or a damaged one, nobody is called former (R-3.10.45; review question
        // vault-core-session#2, recommended answer).
        let cache = if synced {
            Some(self.read_members_at(MEMBERS_CACHE_PATH)?)
        } else {
            None
        };
        let known_members = cache
            .as_ref()
            .is_some_and(|c| c.exists && c.damaged.is_none());
        if let Some(cache) = cache {
            for m in cache.members {
                let mut e = new(&m.handle, PersonKind::Person, PersonSource::Member);
                e.name = m.name;
                e.role = m.role;
                people.insert(fold(&m.handle), e);
            }
            // A leftover collaborator a member has is that member (R-3.1.82).
            for c in &collaborators {
                if let Some(e) = people.get_mut(&fold(&c.handle)) {
                    e.sources.push(PersonSource::Collaborator);
                }
            }
        } else {
            for c in collaborators {
                let mut e = new(&c.handle, PersonKind::Person, PersonSource::Collaborator);
                e.name = c.name;
                people.insert(fold(&c.handle), e);
            }
        }
        // The agents, as the Agents page knows them.
        let task_agents = self.task_agents();
        let on_tasks: std::collections::BTreeSet<String> =
            task_agents.iter().map(|a| fold(a)).collect();
        let known = self.known_agents(task_agents.into_iter())?;
        let mut agents: BTreeMap<String, Person> = BTreeMap::new();
        for (key, name) in &known.names {
            let handle = format!("agent:{name}");
            let mut sources = Vec::new();
            if config.agent_names().any(|n| fold(n) == *key) {
                sources.push(PersonSource::AgentConfig);
            }
            if on_tasks.contains(key) || in_use.contains_key(&fold(&handle)) {
                sources.push(PersonSource::InUse);
            }
            if known.last_changes.contains_key(key) {
                sources.push(PersonSource::History);
            }
            if known.seen.contains_key(key) {
                sources.push(PersonSource::Presence);
            }
            let mut e = new(&handle, PersonKind::Agent, PersonSource::InUse);
            e.sources = sources;
            e.name = config.agent_label(name).map(str::to_owned);
            e.color = Some(config.agent_color(name));
            agents.insert(fold(&handle), e);
        }
        // The handles in use on no list.
        let mut others: BTreeMap<String, Person> = BTreeMap::new();
        for (key, handle) in &in_use {
            if people.contains_key(key) || agents.contains_key(key) {
                continue;
            }
            let agent = agent_of(handle).filter(|n| Actor::agent(n).is_ok());
            let mut e = new(
                handle,
                if agent.is_some() {
                    PersonKind::Agent
                } else {
                    PersonKind::Person
                },
                PersonSource::InUse,
            );
            match agent {
                Some(name) => e.color = Some(AgentColor::generated(name)),
                None => e.former = known_members,
            }
            others.insert(key.clone(), e);
        }
        let mut out = ordered(people);
        out.extend(ordered(agents));
        out.extend(ordered(others));
        Ok(out)
    }

    /// The local collaborators file as Settings → People shows it (R-3.10.45): its
    /// collaborators, why it can't be read, its skipped entries, whether the vault is on a sync
    /// server (its collaborators then are leftovers) and when the member cache was replaced.
    ///
    /// # Errors
    /// Storage errors.
    pub fn people_file(&self) -> Result<PeopleFile, ApiError> {
        let synced = self.has_remote()?;
        let read = self.read_members_at(MEMBERS_PATH)?;
        let (open, _) = self.assignee_counts();
        let mut collaborators: Vec<Collaborator> = read
            .members
            .into_iter()
            .map(|m| Collaborator {
                open_tasks: open.get(&fold(&m.handle)).copied().unwrap_or(0),
                handle: m.handle,
                name: m.name,
            })
            .collect();
        collaborators.sort_by(|a, b| a.handle.cmp(&b.handle));
        let members_as_of = if synced {
            self.read_members_at(MEMBERS_CACHE_PATH)?.as_of
        } else {
            None
        };
        Ok(PeopleFile {
            vault: self.id.clone(),
            synced,
            collaborators,
            damaged: read.damaged,
            skipped: read
                .skipped
                .into_iter()
                .map(|s| format!("entry {}: {}", s.index + 1, s.problem))
                .collect(),
            members_as_of,
        })
    }

    /// The handle [`Session::add_person`] would give a collaborator named `name` now (R-3.10.45,
    /// R-3.1.83), for the app to show before saving. A file that can't be read takes nothing.
    ///
    /// # Errors
    /// Storage errors.
    pub fn default_person_handle(&self, name: &str) -> Result<String, ApiError> {
        let bytes = self.vault.fs().read(&path(MEMBERS_PATH))?;
        let text = bytes.and_then(|b| String::from_utf8(b).ok());
        let file = MembersFile::parse(text.as_deref()).unwrap_or_default();
        let (members, _) = file.members();
        let handle =
            crate::vault::members::default_handle(name, |h| members.iter().any(|m| m.handle == h));
        Ok(handle.as_str().to_owned())
    }

    /// The members file's problems for lint (R-3.1.84): a file that can't be read
    /// (`invalid-members-file`), each entry skipped (`invalid-member-entry`), and a
    /// collaborators file in a vault on a sync server (`members-file-on-server`).
    ///
    /// # Errors
    /// Storage errors.
    pub fn members_diagnostics(&self) -> Result<Vec<Diagnostic>, ApiError> {
        let read = self.read_members_at(MEMBERS_PATH)?;
        let mut out = Vec::new();
        let diag = |code: Code, message: String| Diagnostic {
            code,
            severity: code.severity(),
            path: MEMBERS_PATH.to_owned(),
            line: None,
            span: None,
            message,
        };
        if let Some(why) = read.damaged {
            out.push(diag(
                Code::InvalidMembersFile,
                format!("the collaborators file can't be read: {why}"),
            ));
        }
        for s in read.skipped {
            out.push(diag(
                Code::InvalidMemberEntry,
                format!("entry {} is skipped: {}", s.index + 1, s.problem),
            ));
        }
        if read.exists && self.has_remote()? {
            out.push(diag(
                Code::MembersFileOnServer,
                "collaborators file in a synced vault: remove it or invite them in Settings"
                    .to_owned(),
            ));
        }
        Ok(out)
    }

    /// Writes `edit` of the collaborators file as `actor` (R-3.10.46): a compare-and-swap
    /// write retried on the text another program wrote, recorded in history; a damaged file is
    /// never saved over. `allow_synced` lets a removal through in a vault on a sync server (a
    /// leftover's, R-3.1.82), which removes the file once it is empty.
    fn edit_members<T: Clone>(
        &mut self,
        actor: &Actor,
        allow_synced: bool,
        edit: &dyn Fn(&mut MembersFile) -> Result<T, MembersEditError>,
    ) -> Result<T, ApiError> {
        let synced = self.has_remote()?;
        if synced && !allow_synced {
            return Err(ApiError::invalid(
                "This vault is on a sync server: its people are its members.",
            )
            .with_refusal(Refusal::SyncedVault));
        }
        let out = std::cell::RefCell::new(None);
        let written = self.vault.write_with_retry(
            &path(MEMBERS_PATH),
            actor,
            crate::vault::DEFAULT_RETRIES,
            |text| {
                let mut file = MembersFile::parse(text).map_err(MembersEditError::from)?;
                let value = edit(&mut file)?;
                *out.borrow_mut() = Some(value);
                Ok::<_, MembersEditError>(if synced && file.is_empty() {
                    None
                } else {
                    Some(file.to_text())
                })
            },
        );
        match written {
            Ok(WriteOutcome::Written(_) | WriteOutcome::Unchanged { .. }) => {}
            Ok(WriteOutcome::Conflict { .. }) | Err(RetryError::Conflict { .. }) => {
                return Err(ApiError::conflict(
                    "the collaborators file kept changing while it was written",
                ));
            }
            Err(RetryError::Op(e)) => return Err(e.into()),
            // A file that is no UTF-8 is a damaged one (R-3.1.82), never saved over.
            Err(RetryError::Vault(VaultError::NotUtf8(_))) => {
                return Err(ApiError::invalid(
                    "the collaborators file can't be read: not UTF-8 text",
                )
                .with_refusal(Refusal::DamagedMembersFile));
            }
            Err(RetryError::Vault(e)) => return Err(e.into()),
        }
        out.into_inner()
            .ok_or_else(|| ApiError::internal("the edit ran without a result"))
    }

    /// Adds a collaborator to the local-only vault's `.allmend/members.json` as `actor`
    /// (R-3.10.46): `handle`, else the default from `name` (R-3.1.83). Returns the handle
    /// written.
    ///
    /// # Errors
    /// `invalid` with `field` `handle` or `name` for what the rules refuse or a handle the file
    /// has; `invalid` (refusal `syncedVault`) in a vault on a sync server; `invalid` (refusal
    /// `damagedMembersFile`) for a file that can't be read; `conflict`; storage errors.
    pub fn add_person(
        &mut self,
        name: &str,
        handle: Option<&str>,
        actor: &Actor,
    ) -> Result<String, ApiError> {
        self.edit_members(actor, false, &|file| file.add(handle, name))
    }

    /// Changes a collaborator's display name as `actor` (R-3.10.46); the handle never changes,
    /// so tasks are untouched.
    ///
    /// # Errors
    /// As [`Session::add_person`]; `notFound` (`field` `handle`) for a handle not in the file.
    pub fn set_person(&mut self, handle: &str, name: &str, actor: &Actor) -> Result<(), ApiError> {
        self.edit_members(actor, false, &|file| file.rename(handle, name))
    }

    /// Removes a collaborator as `actor` (R-3.10.46); tasks keep their `@assign(handle)`. In a
    /// vault on a sync server it removes a leftover, and the file with the last one.
    ///
    /// # Errors
    /// As [`Session::set_person`], except `syncedVault`.
    pub fn remove_person(&mut self, handle: &str, actor: &Actor) -> Result<(), ApiError> {
        self.edit_members(actor, true, &|file| file.remove(handle))
    }

    /// "Start a new list" (R-3.10.46): moves a collaborators file that can't be read aside as
    /// `.allmend/members.json.damaged-<UTC time>`, recorded in history, so the next write starts
    /// an empty list. A file that can be read is left as it is.
    ///
    /// # Errors
    /// `invalid` when the file can be read; `conflict`; storage errors.
    pub fn set_aside_members_file(&mut self, actor: &Actor) -> Result<String, ApiError> {
        let from = path(MEMBERS_PATH);
        let Some(bytes) = self.vault.fs().read(&from)? else {
            return Err(ApiError::not_found("there is no collaborators file"));
        };
        if self.read_members_at(MEMBERS_PATH)?.damaged.is_none() {
            return Err(ApiError::invalid("the collaborators file can be read"));
        }
        let stamp = self
            .vault
            .clock()
            .now()
            .strftime("%Y%m%dT%H%M%SZ")
            .to_string();
        let to = VaultPath::new(&format!("{MEMBERS_PATH}.damaged-{stamp}"))
            .map_err(|e| ApiError::internal(e.to_string()))?;
        let hash = crate::vault::ContentHash::of(&bytes);
        match self.vault.rename(&from, &to, &hash, actor)? {
            WriteOutcome::Written(_) | WriteOutcome::Unchanged { .. } => Ok(to.as_str().to_owned()),
            WriteOutcome::Conflict { .. } => Err(ApiError::conflict(
                "the collaborators file changed while it was moved aside",
            )),
        }
    }

    /// Records agent `name` in `config.toml` as `actor` when it is connected (R-3.10.46,
    /// R-3.6.124): an `[agents.<name>]` table with `label` when given, else with `claim =
    /// "assigned"` (the default written out, so the table isn't empty and removed). An agent
    /// that already has a table (in any letter case, R-3.3.88) is left as it is. Returns whether
    /// anything was written.
    ///
    /// # Errors
    /// `invalid` (`field` `name`) for a name that is no agent name, (`field` `label`) a label
    /// that is no display name; as [`Session::set_agent`].
    pub fn register_agent(
        &mut self,
        name: &str,
        label: Option<&str>,
        actor: &Actor,
    ) -> Result<bool, ApiError> {
        if Actor::agent(name).is_err() {
            return Err(
                ApiError::invalid(format!("`{name}` is not an agent name")).with_field("name")
            );
        }
        if label.is_some_and(|l| !crate::vault::valid_agent_label(l)) {
            return Err(
                ApiError::invalid("an agent's label is one line of 1 to 64 characters")
                    .with_field("label"),
            );
        }
        let change = match label {
            Some(l) => AgentChange {
                label: KeyChange::Set(l.to_owned()),
                ..AgentChange::default()
            },
            None => AgentChange {
                claim: Some(ClaimMode::Assigned),
                ..AgentChange::default()
            },
        };
        // The condition is checked on exactly the text swapped, so a table another program
        // adds meanwhile is left as it is.
        let written = self
            .vault
            .edit_config(actor, &|text| register_edit(text, name, &change));
        self.sync_index_config();
        Ok(written?.is_some())
    }
}

/// `config.toml`'s text with agent `name`'s table added by `change` (R-3.10.46), or `text` as
/// it is when it has a table for `name` in any letter case (R-3.3.88).
///
/// # Errors
/// Text that is no valid config; a change the file can't take ([`edit_agent`]).
pub(super) fn register_edit(
    text: &str,
    name: &str,
    change: &AgentChange,
) -> Result<String, crate::vault::ConfigError> {
    let known = VaultConfig::parse(text)?
        .agent_names()
        .any(|n| crate::model::fold::eq_folded(n, name));
    if known {
        Ok(text.to_owned())
    } else {
        edit_agent(text, name, change)
    }
}

/// One group of [`Session::people`]'s list, by display name (else handle), then handle.
fn ordered(group: BTreeMap<String, Person>) -> Vec<Person> {
    let mut list: Vec<Person> = group.into_values().collect();
    list.sort_by(|a, b| {
        let shown = |p: &Person| fold(p.name.as_deref().unwrap_or(&p.handle));
        shown(a)
            .cmp(&shown(b))
            .then_with(|| a.handle.cmp(&b.handle))
    });
    list
}
