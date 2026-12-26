// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local agents on a synced vault (docs/proposals/app-sync.md §3.17, §Q22 (a); R-3.4.27,
//! R-3.9.14): a device vouches for its agents.
//!
//! - [`pushed_actor`] is the one rule for the actor a push states and the actor it is recorded
//!   under, which `allmend-server` and [`super::MemoryServer`] both apply (E2).
//! - [`SyncClient::pushed_by`] decides, for each local change a round pushes, whether it is one
//!   agent's work: every local write from the file's base to the file as it is now was that
//!   agent's (history's records chain from one to the other). Anything else, a person's edit
//!   among them included, is pushed as the device's own (the caller's), never as an agent's.
//!   For the caller's own changes it adds the co-authors and the live session of the writes
//!   they hold (R-3.6.177), and the local agent whose own unpushed work a pull merged into the
//!   file ([`SyncClient::merged_agent`]; R-3.4.36, R-3.9.14).
//! - [`pushed_coauthors`] is the one rule for which co-authors a push may state, which
//!   `allmend-server` and [`super::MemoryServer`] both apply (the server also checks that each
//!   is a member of the vault).

use std::collections::{BTreeMap, HashMap};

use crate::history::{
    Actor as LocalActor, ChangeFilter, ChangeRecord, Coauthorship, CoauthorshipError, MAX_COAUTHORS,
};
use crate::vault::ContentHash;

use super::client::{SyncClient, SyncError};
use super::wire::{Actor, ActorKind, DeviceId, Op, PushedBy, VaultPath};

/// Why the actor a push states is refused (422 `validation_failed` on `actor`, R-3.9.14).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ActorRefusal {
    /// `agent:<name>` whose name is not an agent's name (R-3.3.8: 1 to 128 bytes, no whitespace
    /// or control characters).
    #[error("{}", self.detail())]
    NotAnAgentName,
    /// A `user:` or `device:` actor other than the caller's own, an agent token stating another
    /// agent, or an agent stated by a caller that is not a device.
    #[error("{}", self.detail())]
    NotYours,
}

impl ActorRefusal {
    /// The refusal in words, for its message and the API's `detail` (one text per rule).
    #[must_use]
    pub fn detail(self) -> &'static str {
        match self {
            Self::NotAnAgentName => {
                "an agent's name is 1 to 128 bytes without whitespace or control characters"
            }
            Self::NotYours => {
                "a push may state only its own actor, or an agent its device vouches for"
            }
        }
    }
}

/// The actor a push is recorded under (R-3.9.8, R-3.9.14): the caller's own (`caller`, with
/// the device its token belongs to) when the push states none or states the caller itself (its
/// user, or its own device); for a caller on a device, the `agent:<name>` it states, which the
/// device vouches for, recorded with that device. An agent token stating its own name in any
/// letter case (R-3.3.88) is recorded under the token's name.
///
/// # Errors
/// [`ActorRefusal`] for anything else.
pub fn pushed_actor(
    caller: &Actor,
    device: Option<&DeviceId>,
    stated: Option<&Actor>,
) -> Result<Actor, ActorRefusal> {
    let Some(stated) = stated else {
        return Ok(caller.clone());
    };
    if stated == caller {
        return Ok(caller.clone());
    }
    match (stated.kind(), caller.kind(), device) {
        // A device's own actor is the caller's.
        (ActorKind::Device, ActorKind::User | ActorKind::Device, Some(device))
            if stated.id() == device.as_str() =>
        {
            Ok(caller.clone())
        }
        (ActorKind::Agent, ActorKind::User | ActorKind::Device, Some(_)) => {
            if LocalActor::agent(stated.id()).is_err() {
                return Err(ActorRefusal::NotAnAgentName);
            }
            Ok(stated.clone())
        }
        (ActorKind::Agent, ActorKind::Agent, _)
            if crate::model::fold::eq_folded(stated.id(), caller.id()) =>
        {
            Ok(caller.clone())
        }
        _ => Err(ActorRefusal::NotYours),
    }
}

/// Why the co-authors or the session a push states are refused (422 `validation_failed` on
/// `coauthors` or `session`, R-3.9.14, R-3.6.177).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CoauthorRefusal {
    /// A co-author that is neither a person nor an agent the caller's device vouches for, more
    /// than [`MAX_COAUTHORS`], co-authors on an agent's change (agents never take part in a
    /// session, and an agent's change names no agent), or people without a session.
    #[error("{}", self.detail())]
    NotCoauthors,
    /// A co-author who is not a member of the vault (the server's check).
    #[error("{}", self.detail())]
    NotAMember,
    /// A session id that is not 1 to 128 of `A-Z a-z 0-9 . _ : -`.
    #[error("{}", self.detail())]
    BadSession,
}

impl CoauthorRefusal {
    /// The refusal in words, for its message and the API's `detail` (one text per rule).
    #[must_use]
    pub fn detail(self) -> &'static str {
        match self {
            Self::NotCoauthors => {
                "co-authors are at most 64 people (user:<id>) of a person's change, with its session, and agents (agent:<name>) its device vouches for"
            }
            Self::NotAMember => "every co-author is a member of the vault",
            Self::BadSession => "a session id is 1 to 128 of A-Z, a-z, 0-9, '.', '_', ':' and '-'",
        }
    }

    /// The push body's field the refusal is about.
    #[must_use]
    pub fn field(self) -> &'static str {
        match self {
            Self::NotCoauthors | Self::NotAMember => "coauthors",
            Self::BadSession => "session",
        }
    }
}

/// The co-authors and session a push is recorded with (R-3.6.177, R-3.9.14), once the actor it
/// is recorded under is known (`recorded`, from [`pushed_actor`]): the rules of
/// [`Coauthorship::new`], the one place that decides a credit's shape (the stated co-authors
/// each once, the recorded actor left out), sorted by their text, and on top of them that an
/// agent's change states neither co-authors nor a session (agents never take part in a
/// session). An agent co-author (`agent:<name>`, a name as R-3.3.8 allows: a held agent's text
/// merged into the device's change, R-3.4.36) is stated only by a caller on a device
/// (`vouching`: a device token or the web app's session), and accepted as a vouched-for actor
/// is. The vault's membership of each person is the server's check
/// ([`CoauthorRefusal::NotAMember`]).
///
/// # Errors
/// [`CoauthorRefusal`]: a co-author that is neither a person nor an agent the caller vouches
/// for, too many, any on an agent's change, people without a session, or a session id of
/// another form.
pub fn pushed_coauthors(
    recorded: &Actor,
    coauthors: &[Actor],
    session: Option<&str>,
    vouching: bool,
) -> Result<(Vec<Actor>, Option<String>), CoauthorRefusal> {
    if coauthors
        .iter()
        .filter(|c| c.kind() == ActorKind::Agent)
        .any(|c| !vouching || LocalActor::agent(c.id()).is_err())
    {
        return Err(CoauthorRefusal::NotCoauthors);
    }
    // The wire ids as they are (no sanitising: what is recorded is what was stated).
    let local = |a: &Actor| {
        let id = a.id().to_owned();
        match a.kind() {
            ActorKind::User => LocalActor::User(id),
            ActorKind::Device => LocalActor::Device(id),
            ActorKind::Agent => LocalActor::Agent(id),
        }
    };
    let credit = Coauthorship::with_agents(
        Some(&local(recorded)),
        coauthors.iter().map(local).collect(),
        session.map(str::to_owned),
    )
    .map_err(|e| match e {
        CoauthorshipError::BadSession => CoauthorRefusal::BadSession,
        CoauthorshipError::NotAPerson
        | CoauthorshipError::NotAPersonOrAgent
        | CoauthorshipError::AgentOnAgent
        | CoauthorshipError::TooMany
        | CoauthorshipError::NoSession => CoauthorRefusal::NotCoauthors,
    })?;
    if recorded.kind() == ActorKind::Agent && !credit.is_empty() {
        return Err(CoauthorRefusal::NotCoauthors);
    }
    // Every co-author is a person or an agent (Coauthorship::new), with a wire id, so each
    // maps back.
    let mut out: Vec<Actor> = credit
        .coauthors
        .iter()
        .filter_map(|c| match c {
            LocalActor::User(id) => Actor::new(ActorKind::User, id).ok(),
            LocalActor::Agent(name) => Actor::new(ActorKind::Agent, name).ok(),
            _ => None,
        })
        .collect();
    out.sort_by_key(ToString::to_string);
    Ok((out, credit.session))
}

/// Where the look back through history starts and where it must arrive: a path and its content
/// (`None`: no file there).
type Point<'a> = (&'a str, Option<ContentHash>);

impl SyncClient {
    /// Every history record, read under the vault's write lock: a write swaps its file in and
    /// appends its record under that one lock, so a file the listing already found with its new
    /// content has its record by the time the lock is ours (a write from another process
    /// included).
    fn locked_records(&self) -> Result<Vec<ChangeRecord>, SyncError> {
        let mut records = Vec::new();
        self.vault()
            .fs()
            .with_lock(&mut || {
                records = self.vault().history().list(&ChangeFilter::default())?;
                Ok(())
            })
            .map_err(crate::vault::VaultError::Fs)?;
        Ok(records)
    }

    /// For each op, whom its push states (R-3.9.14, R-3.6.177): the agent it is pushed as,
    /// `None` for the caller's own: an op is an agent's when every local write that took the
    /// file from its base to what the op pushes was that one agent's (its name's letter case
    /// folded, R-3.3.88), as history recorded them; a file a person, the app, the CLI or an
    /// outside program also changed since its base is the device's, as is any file history
    /// cannot account for. For the caller's own, the co-authors and the live session
    /// of the local writes that took the file from its base to what the op pushes (every
    /// co-author of any of them; the newest one's session). A file history cannot account for
    /// all the way back states what it found.
    ///
    /// The caller's own put of a file a pull merged a local agent's own unpushed work into
    /// (`merged`, the sync state's [`super::SyncState::merged_agents`]) also names that agent
    /// as a co-author, with or without a session (R-3.4.36, R-3.9.14), so a held agent's text
    /// is never the device's alone.
    ///
    /// # Errors
    /// History cannot be read.
    pub(super) fn pushed_by(
        &self,
        ops: &[Op],
        merged: &BTreeMap<VaultPath, Vec<Actor>>,
    ) -> Result<Vec<PushedBy>, SyncError> {
        if ops.is_empty() {
            return Ok(Vec::new());
        }
        let records = self.locked_records()?;
        let actors = agents_of(&records, ops);
        let sessions = records.iter().any(|r| r.session.is_some());
        if !sessions && merged.is_empty() {
            return Ok(actors.into_iter().map(PushedBy::actor).collect());
        }
        let by_path = by_path(&records);
        Ok(ops
            .iter()
            .zip(actors)
            .map(|(op, actor)| {
                if actor.is_some() {
                    return PushedBy::actor(actor);
                }
                let (mut coauthors, session) = if sessions {
                    session_credit(&records, &by_path, op)
                } else {
                    (Vec::new(), None)
                };
                if let Op::Put { path, .. } = op {
                    for agent in merged.get(path).into_iter().flatten() {
                        if agent.kind() == ActorKind::Agent && !coauthors.contains(agent) {
                            coauthors.push(agent.clone());
                        }
                    }
                }
                coauthors.sort_by_key(ToString::to_string);
                coauthors.truncate(MAX_COAUTHORS);
                PushedBy {
                    actor: None,
                    coauthors,
                    session,
                }
            })
            .collect())
    }

    /// The local agent whose own writes alone took `path` from its base `base` to its local
    /// content `local` (R-3.9.14: the agent it would be pushed as), for a pull about to merge
    /// another device's version into it: the merge is the device's, and names that agent as a
    /// co-author, in this device's history and when it is pushed (R-3.4.36). `None` when anyone
    /// else also wrote it, or history cannot account for it. Asked before the merge is
    /// written, whose record names it ([`crate::vault::Vault::write_merge_credited`]).
    ///
    /// # Errors
    /// History cannot be read.
    pub(super) fn merged_agent(
        &self,
        path: &crate::paths::VaultPath,
        base: Option<&[u8]>,
        local: ContentHash,
    ) -> Result<Option<Actor>, SyncError> {
        let records = self.locked_records()?;
        let found = agents_of(
            &records,
            &[Op::Put {
                path: VaultPath::from_portable(path),
                hash: local,
                base_hash: base.map(ContentHash::of),
            }],
        );
        Ok(found.into_iter().next().flatten())
    }

    /// A pull merged another device's version into a file whose local content was one local
    /// agent's own work alone (`agent`, from [`SyncClient::merged_agent`]), kept at `kept_at`
    /// (the path, or a binary clash's conflict copy): the agent is noted for `kept_at` in the
    /// sync state's [`super::SyncState::merged_agents`] at once, with the merge, so a pull that
    /// fails later, or a process that ends before the pull saves its state, still names it when
    /// the file is pushed (R-3.4.36, R-3.9.14, R-3.4.21). The pull keeps it too, for the state
    /// it saves at its end.
    ///
    /// # Errors
    /// The sync state cannot be read or written.
    pub(super) fn note_merged(
        &self,
        agent: Option<Actor>,
        kept_at: &crate::paths::VaultPath,
    ) -> Result<(), SyncError> {
        let Some(agent) = agent else {
            return Ok(());
        };
        let kept_at = VaultPath::from_portable(kept_at);
        name_agents(
            &mut self
                .merged_agents
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
            &kept_at,
            [&agent],
        );
        let mut state = self.state()?;
        if name_agents(&mut state.merged_agents, &kept_at, [&agent]) {
            state.save(self.vault().fs().as_ref())?;
        }
        Ok(())
    }

    /// The merged agents (`merged`, the sync state's [`super::SyncState::merged_agents`]) with
    /// each note of a file renamed since (R-3.4.36; as a note's records follow its renames,
    /// R-3.3.79) moved to the path the file has now: a noted path the listing `ops` renames
    /// away, or one history's records chain from, across a recorded rename made since the note
    /// ([`noted_at`]; without such a record, only from a path the listing deletes), to content
    /// now put at another path. The old path may have a put of its own (a new file written
    /// there after the rename): the note still goes with the renamed file, not with the new
    /// one. A rename from before the note (pushed long ago, the merged file being a new one at
    /// the old path) is not followed, and neither is a rename history did not record (an
    /// outside `mv` of a changed file): the old path's note goes with its delete.
    ///
    /// # Errors
    /// History cannot be read.
    pub(super) fn follow_renames(
        &self,
        merged: &BTreeMap<VaultPath, Vec<Actor>>,
        ops: &[Op],
    ) -> Result<BTreeMap<VaultPath, Vec<Actor>>, SyncError> {
        if merged.is_empty() {
            return Ok(BTreeMap::new());
        }
        let gone: Vec<&VaultPath> = ops
            .iter()
            .filter_map(|op| match op {
                Op::Delete { path, .. } => Some(path),
                Op::Rename { from, .. } => Some(from),
                Op::Put { .. } => None,
            })
            .collect();
        let mut moves: Vec<(VaultPath, VaultPath)> = ops
            .iter()
            .filter_map(|op| match op {
                Op::Rename { from, to, .. } if merged.contains_key(from) => {
                    Some((from.clone(), to.clone()))
                }
                _ => None,
            })
            .collect();
        if ops.iter().any(|op| matches!(op, Op::Put { .. })) {
            let records = self.locked_records()?;
            let by_path = by_path(&records);
            for op in ops {
                let Op::Put { path, .. } = op else { continue };
                let (start, origin) = points(op);
                let (found, _) = chain(&records, &by_path, start, origin);
                for (hop, from) in found.iter().filter_map(|&i| {
                    let from = records.get(i)?.from.as_ref()?;
                    Some((i, VaultPath::from_portable(from)))
                }) {
                    let Some(agents) = merged.get(&from).filter(|_| from != *path) else {
                        continue;
                    };
                    let since_noted = match noted_at(&records, &by_path, &from, agents) {
                        Some(noted) => hop > noted,
                        None => gone.contains(&&from),
                    };
                    if since_noted {
                        moves.push((from, path.clone()));
                    }
                }
            }
        }
        let mut out = merged.clone();
        for (from, to) in moves {
            let Some(agents) = out.remove(&from) else {
                continue;
            };
            name_agents(&mut out, &to, &agents);
        }
        Ok(out)
    }

    /// After a push of `ops` committed: its saved change id is cleared (R-3.4.25), and the
    /// merged agents of the files it touched are forgotten ([`SyncClient::forget_merged`]).
    ///
    /// # Errors
    /// The sync state cannot be read or written.
    pub(super) fn committed(&self, ops: &[Op]) -> Result<(), SyncError> {
        self.clear_change_id()?;
        self.forget_merged(ops)
    }

    /// Forgets the merged agents ([`super::SyncState::merged_agents`]) of the files `ops`
    /// touched, once a push of them committed: what the merge carried is on the server, named.
    ///
    /// # Errors
    /// The sync state cannot be read or written.
    fn forget_merged(&self, ops: &[Op]) -> Result<(), SyncError> {
        let mut state = self.state()?;
        if state.merged_agents.is_empty() {
            return Ok(());
        }
        let before = state.merged_agents.len();
        for op in ops {
            match op {
                Op::Put { path, .. } | Op::Delete { path, .. } => {
                    state.merged_agents.remove(path);
                }
                Op::Rename { from, to, .. } => {
                    state.merged_agents.remove(from);
                    state.merged_agents.remove(to);
                }
            }
        }
        if state.merged_agents.len() != before {
            state.save(self.vault().fs().as_ref())?;
        }
        Ok(())
    }
}

/// The credit a pull's merge carries in this device's history (R-3.4.36, R-3.9.14): the
/// merged agent ([`SyncClient::merged_agent`]) as the co-author of `me`'s merge, or none.
pub(super) fn merge_credit(me: &LocalActor, agent: Option<&Actor>) -> Coauthorship {
    agent
        .and_then(|a| {
            Coauthorship::with_agents(Some(me), vec![LocalActor::from_wire(a)], None).ok()
        })
        .unwrap_or_default()
}

/// The merged agents ([`super::SyncState::merged_agents`]) of the files that still have a local
/// change to push: one in `ops`, or one left out for now (`left_out`, too large or skipped). A
/// file that has none (put back to its base, or deleted on both sides) carries nothing of the
/// agent's any more.
pub(super) fn still_merged(
    merged: &BTreeMap<VaultPath, Vec<Actor>>,
    ops: &[Op],
    left_out: &[String],
) -> BTreeMap<VaultPath, Vec<Actor>> {
    merged
        .iter()
        .filter(|(path, _)| {
            left_out.iter().any(|p| p == path.as_str())
                || ops.iter().any(|op| match op {
                    Op::Put { path: p, .. } | Op::Delete { path: p, .. } => p == *path,
                    Op::Rename { from, to, .. } => from == *path || to == *path,
                })
        })
        .map(|(path, agents)| (path.clone(), agents.clone()))
        .collect()
}

/// The co-authors and live session of the local writes that took `op`'s file from its base to
/// what it pushes (every co-author of any of them who is a person; the newest one's session),
/// as far as history accounts for them. People only travel with the session they wrote in.
fn session_credit(
    records: &[ChangeRecord],
    by_path: &HashMap<&str, Vec<usize>>,
    op: &Op,
) -> (Vec<Actor>, Option<String>) {
    let (start, origin) = points(op);
    let (chain, _) = chain(records, by_path, start, origin);
    let mut coauthors: Vec<Actor> = Vec::new();
    let mut session = None;
    for record in chain.iter().filter_map(|&i| records.get(i)) {
        session = session.or_else(|| record.session.clone());
        for c in &record.coauthors {
            if let LocalActor::User(id) = c
                && let Ok(user) = Actor::new(ActorKind::User, id)
                && !coauthors.contains(&user)
            {
                coauthors.push(user);
            }
        }
    }
    if session.is_none() {
        coauthors.clear();
    }
    (coauthors, session)
}

/// Where the look back through history for `op` starts (what it pushes) and where it must
/// arrive (its base).
fn points(op: &Op) -> (Point<'_>, Point<'_>) {
    match op {
        Op::Put {
            path,
            hash,
            base_hash,
        } => ((path.as_str(), Some(*hash)), (path.as_str(), *base_hash)),
        Op::Delete { path, base_hash } => {
            ((path.as_str(), None), (path.as_str(), Some(*base_hash)))
        }
        Op::Rename {
            from,
            to,
            base_hash,
        } => (
            (to.as_str(), Some(*base_hash)),
            (from.as_str(), Some(*base_hash)),
        ),
    }
}

/// The records whose writes lead from `origin` to `start`, newest first, as far as history
/// accounts for them, and whether they arrive at `origin`: each step takes the newest record
/// (older than the last one taken) that left the path with the content looked for, and goes on
/// from what it found there (across a rename to the path it came from); it stops where no
/// record is found.
fn chain(
    records: &[ChangeRecord],
    by_path: &HashMap<&str, Vec<usize>>,
    start: Point<'_>,
    origin: Point<'_>,
) -> (Vec<usize>, bool) {
    let (mut path, mut content) = start;
    let mut older_than = records.len();
    let mut out = Vec::new();
    while (path, content) != origin {
        let Some(index) = by_path.get(path).and_then(|at| {
            at.iter()
                .rev()
                .copied()
                .find(|&i| i < older_than && records.get(i).is_some_and(|r| r.after == content))
        }) else {
            return (out, false);
        };
        let Some(record) = records.get(index) else {
            return (out, false);
        };
        out.push(index);
        content = record.before;
        if let Some(from) = &record.from {
            path = from.as_str();
        }
        older_than = index;
    }
    (out, true)
}

/// For each op, the agent it is pushed as ([`SyncClient::pushed_by`]), from `records`.
fn agents_of(records: &[ChangeRecord], ops: &[Op]) -> Vec<Option<Actor>> {
    if !records
        .iter()
        .any(|r| matches!(r.actor, LocalActor::Agent(_)))
    {
        return vec![None; ops.len()];
    }
    let by_path = by_path(records);
    ops.iter()
        .map(|op| {
            let (start, origin) = points(op);
            chain_agent(records, &by_path, start, origin)
                .and_then(|name| Actor::new(ActorKind::Agent, &name).ok())
        })
        .collect()
}

/// The newest record of `path` the note of its merged `agents` (R-3.4.36) can date from: an
/// agent's own write there, a write naming one of them as a co-author (the merge), or a rename
/// to `path` (a note follows its file's renames). `None` when history has none of them.
fn noted_at(
    records: &[ChangeRecord],
    by_path: &HashMap<&str, Vec<usize>>,
    path: &VaultPath,
    agents: &[Actor],
) -> Option<usize> {
    let agents: Vec<LocalActor> = agents.iter().map(LocalActor::from_wire).collect();
    by_path
        .get(path.as_str())?
        .iter()
        .rev()
        .copied()
        .find(|&i| {
            records.get(i).is_some_and(|r| {
                r.from.is_some()
                    || agents.contains(&r.actor)
                    || r.coauthors.iter().any(|c| agents.contains(c))
            })
        })
}

/// Adds `agents` to the merged agents of `path` in `merged` (R-3.4.36), each once; whether
/// any was new.
pub(super) fn name_agents<'a>(
    merged: &mut BTreeMap<VaultPath, Vec<Actor>>,
    path: &VaultPath,
    agents: impl IntoIterator<Item = &'a Actor>,
) -> bool {
    let named = merged.entry(path.clone()).or_default();
    let mut added = false;
    for agent in agents {
        if !named.contains(agent) {
            named.push(agent.clone());
            added = true;
        }
    }
    added
}

/// Each path's records, by their place in `records`.
fn by_path(records: &[ChangeRecord]) -> HashMap<&str, Vec<usize>> {
    let mut by_path: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, record) in records.iter().enumerate() {
        by_path.entry(record.path.as_str()).or_default().push(i);
    }
    by_path
}

/// The agent whose writes alone lead from `origin` to `start` ([`chain`]). `None` when the
/// chain stops short, a record in it is another actor's, or a record compaction merged
/// (R-3.3.12): it carries only its last writer's actor, so it cannot vouch that the agent made
/// every change it stands for.
fn chain_agent(
    records: &[ChangeRecord],
    by_path: &HashMap<&str, Vec<usize>>,
    start: Point<'_>,
    origin: Point<'_>,
) -> Option<String> {
    let (found, whole) = chain(records, by_path, start, origin);
    if !whole {
        return None;
    }
    let mut agent: Option<&str> = None;
    for record in found.iter().filter_map(|&i| records.get(i)) {
        if record.merged > 0 {
            return None;
        }
        let LocalActor::Agent(name) = &record.actor else {
            return None;
        };
        match agent {
            Some(first) if !crate::model::fold::eq_folded(first, name) => return None,
            Some(_) => {}
            None => agent = Some(name),
        }
    }
    agent.map(str::to_owned)
}

/// `ops` and their actors (from [`SyncClient::pushed_by`]) ordered so that each actor's ops
/// are together: renames, then deletes, then puts as before (a path a rename or delete frees
/// is free before a put needs it), and within each of those the actors in the order they first
/// appear, each keeping its ops' order. With one actor nothing moves.
pub(super) fn group_by_actor<T: PartialEq + Clone>(
    ops: Vec<Op>,
    actors: Vec<T>,
) -> (Vec<Op>, Vec<T>) {
    let mut order: Vec<T> = Vec::new();
    for actor in &actors {
        if !order.contains(actor) {
            order.push(actor.clone());
        }
    }
    if order.len() <= 1 {
        return (ops, actors);
    }
    let class = |op: &Op| match op {
        Op::Rename { .. } => 0,
        Op::Delete { .. } => 1,
        Op::Put { .. } => 2,
    };
    let mut paired: Vec<(Op, T)> = ops.into_iter().zip(actors).collect();
    paired.sort_by_key(|(op, actor)| {
        (
            class(op),
            order.iter().position(|a| a == actor).unwrap_or(0),
        )
    });
    paired.into_iter().unzip()
}

/// `ops` and their actors without those of the actors in `held` (R-3.4.36: a local agent whose
/// own token the round's push refused): their changes wait for a later round, never pushed as
/// anyone else's. Nothing else moves.
pub(super) fn hold_back<T: PartialEq>(
    ops: Vec<Op>,
    actors: Vec<T>,
    held: &[T],
) -> (Vec<Op>, Vec<T>) {
    if held.is_empty() {
        return (ops, actors);
    }
    ops.into_iter()
        .zip(actors)
        .filter(|(_, actor)| !held.contains(actor))
        .unzip()
}

/// How many of the first ops share the first one's actor (and, for [`PushedBy`], co-authors
/// and session: one push states one of each).
pub(super) fn same_actor_run<T: PartialEq>(actors: &[T]) -> usize {
    actors
        .first()
        .map_or(0, |first| actors.iter().take_while(|a| *a == first).count())
}

/// The one actor all of `actors` share, or the default (the caller's own, stating nothing)
/// when they differ.
pub(super) fn common_actor<T: PartialEq + Clone + Default>(actors: &[T]) -> T {
    let Some(first) = actors.first() else {
        return T::default();
    };
    if actors.iter().all(|a| a == first) {
        first.clone()
    } else {
        T::default()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn a(s: &str) -> Actor {
        s.parse().unwrap()
    }

    fn d(s: &str) -> DeviceId {
        s.parse().unwrap()
    }

    // R-3.9.14: a refusal's message is its detail, the one text the API sends too.
    #[test]
    fn a_refusal_says_its_detail() {
        for refusal in [ActorRefusal::NotAnAgentName, ActorRefusal::NotYours] {
            assert_eq!(refusal.to_string(), refusal.detail());
        }
        assert!(
            ActorRefusal::NotAnAgentName
                .detail()
                .contains("1 to 128 bytes")
        );
    }

    #[test]
    fn r_3_9_14_a_device_vouches_for_its_agents() {
        let user = a("user:u1");
        let laptop = d("laptop");
        let on = |stated: Option<&str>| pushed_actor(&user, Some(&laptop), stated.map(a).as_ref());
        assert_eq!(on(None), Ok(user.clone()));
        assert_eq!(on(Some("user:u1")), Ok(user.clone()));
        assert_eq!(on(Some("device:laptop")), Ok(user.clone()));
        assert_eq!(on(Some("agent:claude")), Ok(a("agent:claude")));
        assert_eq!(on(Some("agent:Claude.Code")), Ok(a("agent:Claude.Code")));
        // Only its own user and device; an agent's name as R-3.3.8 has it.
        assert_eq!(on(Some("user:u2")), Err(ActorRefusal::NotYours));
        assert_eq!(on(Some("device:phone")), Err(ActorRefusal::NotYours));
        assert_eq!(on(Some("agent:a b")), Err(ActorRefusal::NotAnAgentName));
        let long = format!("agent:{}", "x".repeat(129));
        assert_eq!(on(Some(&long)), Err(ActorRefusal::NotAnAgentName));
        // A caller without a device vouches for nobody.
        assert_eq!(
            pushed_actor(&user, None, Some(&a("agent:claude"))),
            Err(ActorRefusal::NotYours)
        );
    }

    #[test]
    fn r_3_9_14_an_agent_token_states_only_itself() {
        let token = a("agent:Claude");
        assert_eq!(pushed_actor(&token, None, None), Ok(token.clone()));
        assert_eq!(
            pushed_actor(&token, None, Some(&a("agent:claude"))),
            Ok(token.clone())
        );
        for other in ["agent:codex", "user:u1", "device:laptop"] {
            assert_eq!(
                pushed_actor(&token, None, Some(&a(other))),
                Err(ActorRefusal::NotYours),
                "{other}"
            );
        }
    }

    proptest! {
        // R-3.9.14: whatever a push states, it is recorded as its caller or as an agent, never
        // as another person or device.
        #[test]
        fn never_another_person_or_device(kind in 0..3u8, id in "[a-z0-9:. -]{1,12}") {
            let user = a("user:u1");
            let prefix = ["user", "device", "agent"][usize::from(kind)];
            let Ok(stated) = format!("{prefix}:{id}").parse::<Actor>() else {
                return Ok(());
            };
            if let Ok(recorded) = pushed_actor(&user, Some(&d("laptop")), Some(&stated)) {
                prop_assert!(recorded == user || recorded.kind() == ActorKind::Agent);
                if recorded.kind() == ActorKind::Agent {
                    prop_assert_eq!(recorded, stated);
                }
            }
        }

        // Grouping keeps every op with its actor, and each class's order within an actor.
        #[test]
        fn grouping_keeps_each_op_with_its_actor(mut picks in prop::collection::vec((0..3u8, 0..3u8), 0..20)) {
            // A listing's order: renames, then deletes, then puts.
            picks.sort_by_key(|(class, _)| *class);
            let hash = crate::vault::ContentHash::of(b"x");
            let ops: Vec<Op> = picks
                .iter()
                .enumerate()
                .map(|(i, (class, _))| {
                    let path = format!("f{i}.md").parse().unwrap();
                    match class {
                        0 => Op::Rename { from: format!("g{i}.md").parse().unwrap(), to: path, base_hash: hash },
                        1 => Op::Delete { path, base_hash: hash },
                        _ => Op::Put { path, hash, base_hash: None },
                    }
                })
                .collect();
            let actors: Vec<Option<Actor>> = picks
                .iter()
                .map(|(_, who)| (*who > 0).then(|| a(&format!("agent:a{who}"))))
                .collect();
            let (grouped, with) = group_by_actor(ops.clone(), actors.clone());
            let mut before: Vec<(Op, Option<Actor>)> = ops.into_iter().zip(actors).collect();
            let mut after: Vec<(Op, Option<Actor>)> = grouped.into_iter().zip(with).collect();
            let key = |(op, _): &(Op, Option<Actor>)| serde_json::to_string(op).unwrap();
            let class = |op: &Op| match op { Op::Rename { .. } => 0, Op::Delete { .. } => 1, Op::Put { .. } => 2 };
            // Renames, then deletes, then puts.
            prop_assert!(after.windows(2).all(|w| class(&w[0].0) <= class(&w[1].0)));
            // Each actor's ops of a class keep their order.
            for c in 0..3 {
                for who in 0..3u8 {
                    let pick = |v: &[(Op, Option<Actor>)]| -> Vec<String> {
                        v.iter()
                            .filter(|(op, actor)| class(op) == c && *actor == (who > 0).then(|| a(&format!("agent:a{who}"))))
                            .map(key)
                            .collect()
                    };
                    prop_assert_eq!(pick(&before), pick(&after));
                }
            }
            before.sort_by_key(key);
            after.sort_by_key(key);
            prop_assert_eq!(before, after);
        }
    }

    proptest! {
        // R-3.4.36: holding back a refused agent drops exactly its ops, keeps every other op
        // with its actor and in its order, and holds back nothing when no agent is held.
        #[test]
        fn holding_back_drops_only_the_held_actors_ops(
            picks in prop::collection::vec(0..4u8, 0..20),
            held_picks in prop::collection::vec(0..4u8, 0..3),
        ) {
            let who = |n: u8| (n > 0).then(|| a(&format!("agent:a{n}")));
            let hash = crate::vault::ContentHash::of(b"x");
            let ops: Vec<Op> = (0..picks.len())
                .map(|i| Op::Put { path: format!("f{i}.md").parse().unwrap(), hash, base_hash: None })
                .collect();
            let actors: Vec<Option<Actor>> = picks.iter().map(|n| who(*n)).collect();
            let held: Vec<Option<Actor>> = held_picks.iter().map(|n| who(*n)).collect();
            let (kept, with) = hold_back(ops.clone(), actors.clone(), &held);
            let expected: Vec<(Op, Option<Actor>)> = ops
                .into_iter()
                .zip(actors)
                .filter(|(_, actor)| !held.contains(actor))
                .collect();
            prop_assert_eq!(kept.into_iter().zip(with).collect::<Vec<_>>(), expected);
        }
    }

    #[test]
    fn nothing_is_held_back_without_a_refusal() {
        let ops = vec![Op::Delete {
            path: "a.md".parse().unwrap(),
            base_hash: crate::vault::ContentHash::of(b"x"),
        }];
        let actors = vec![Some(a("agent:claude"))];
        assert_eq!(
            hold_back(ops.clone(), actors.clone(), &[]),
            (ops.clone(), actors.clone())
        );
        assert_eq!(
            hold_back(ops, actors, &[Some(a("agent:claude"))]),
            (Vec::new(), Vec::new())
        );
    }

    // R-3.6.177: a push's co-authors are people, each once and sorted, never the actor it is
    // recorded under, only with their session and never on an agent's change.
    #[test]
    fn r_3_6_177_coauthors_a_push_may_state() {
        let ana = a("user:ana");
        let s1 = Some("s-1");
        let ok = pushed_coauthors(
            &ana,
            &[a("user:sam"), a("user:bo"), ana.clone(), a("user:sam")],
            s1,
            true,
        );
        assert_eq!(
            ok,
            Ok((vec![a("user:bo"), a("user:sam")], Some("s-1".to_owned())))
        );
        // A device's own push, a session alone, nothing at all.
        assert!(pushed_coauthors(&a("device:laptop"), &[a("user:sam")], s1, true).is_ok());
        assert_eq!(
            pushed_coauthors(&ana, &[], s1, true),
            Ok((Vec::new(), Some("s-1".to_owned())))
        );
        assert_eq!(
            pushed_coauthors(&ana, &[], None, true),
            Ok((Vec::new(), None))
        );
        let refused = |recorded: &str, coauthors: &[&str], session: Option<&str>| {
            let coauthors: Vec<Actor> = coauthors.iter().map(|c| a(c)).collect();
            pushed_coauthors(&a(recorded), &coauthors, session, true).unwrap_err()
        };
        assert_eq!(
            refused("user:ana", &["device:phone"], s1),
            CoauthorRefusal::NotCoauthors
        );
        assert_eq!(
            refused("user:ana", &["user:sam"], None),
            CoauthorRefusal::NotCoauthors
        );
        assert_eq!(
            refused("agent:claude", &["user:sam"], s1),
            CoauthorRefusal::NotCoauthors
        );
        assert_eq!(
            refused("agent:claude", &[], s1),
            CoauthorRefusal::NotCoauthors
        );
        assert_eq!(
            refused("user:ana", &[], Some("a b")),
            CoauthorRefusal::BadSession
        );
        let many: Vec<String> = (0..=MAX_COAUTHORS).map(|i| format!("user:u{i}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert_eq!(
            refused("user:ana", &many, s1),
            CoauthorRefusal::NotCoauthors
        );
        // Each refusal says its rule, about its own field.
        for r in [
            CoauthorRefusal::NotCoauthors,
            CoauthorRefusal::NotAMember,
            CoauthorRefusal::BadSession,
        ] {
            assert_eq!(r.to_string(), r.detail());
        }
        assert_eq!(CoauthorRefusal::BadSession.field(), "session");
        assert_eq!(CoauthorRefusal::NotAMember.field(), "coauthors");
    }

    proptest! {
        // R-3.6.177: whatever a push states, what is recorded are people other than its actor,
        // sorted and each once.
        #[test]
        fn recorded_coauthors_are_other_people_each_once(
            ids in prop::collection::vec((0..3u8, "[a-c]{1,2}"), 0..8),
            actor in 0..3u8,
        ) {
            let kinds = ["user", "device", "agent"];
            let stated: Vec<Actor> = ids.iter().map(|(k, id)| a(&format!("{}:{id}", kinds[usize::from(*k)]))).collect();
            let recorded = a(&format!("{}:a", kinds[usize::from(actor)]));
            if let Ok((out, _)) = pushed_coauthors(&recorded, &stated, Some("s"), true) {
                prop_assert!(out.iter().all(|c| c.kind() != ActorKind::Device && *c != recorded));
                // An agent only beside a person's or a device's change.
                prop_assert!(recorded.kind() != ActorKind::Agent || out.is_empty());
                let texts: Vec<String> = out.iter().map(ToString::to_string).collect();
                let mut sorted = texts.clone();
                sorted.sort();
                sorted.dedup();
                prop_assert_eq!(texts, sorted);
                prop_assert!(stated.iter().filter(|c| c.kind() != ActorKind::Device && **c != recorded).all(|c| out.contains(c)));
            }
        }
    }

    // R-3.9.14, R-3.4.36 (product owner 2026-12-25): a device's change names the held agent
    // whose text it merged, with or without a session, sorted with the people by their text;
    // only a caller on a device may state one, never on an agent's change, and only an agent's
    // name as R-3.3.8 allows.
    #[test]
    fn r_3_9_14_a_merge_names_its_held_agent() {
        let ana = a("user:ana");
        let claude = a("agent:claude");
        assert_eq!(
            pushed_coauthors(&ana, &[claude.clone(), claude.clone()], None, true),
            Ok((vec![claude.clone()], None))
        );
        assert_eq!(
            pushed_coauthors(&ana, &[a("user:sam"), claude.clone()], Some("s-1"), true),
            Ok((vec![claude.clone(), a("user:sam")], Some("s-1".to_owned())))
        );
        let refused = |recorded: &Actor, coauthors: &[Actor], vouching: bool| {
            pushed_coauthors(recorded, coauthors, None, vouching).unwrap_err()
        };
        // No device, nobody vouched for it.
        assert_eq!(
            refused(&ana, std::slice::from_ref(&claude), false),
            CoauthorRefusal::NotCoauthors
        );
        // An agent's change names no agent, another or itself in another case.
        for other in ["agent:codex", "agent:Claude"] {
            assert_eq!(
                refused(&claude, &[a(other)], true),
                CoauthorRefusal::NotCoauthors
            );
        }
        // A name no agent has.
        let long = a(&format!("agent:{}", "x".repeat(129)));
        assert_eq!(refused(&ana, &[long], true), CoauthorRefusal::NotCoauthors);
        assert_eq!(
            refused(&ana, &[a("agent:a b")], true),
            CoauthorRefusal::NotCoauthors
        );
        // People still need their session.
        assert_eq!(
            refused(&ana, &[claude, a("user:sam")], true),
            CoauthorRefusal::NotCoauthors
        );
    }

    #[test]
    fn a_merged_file_keeps_its_agent_while_it_has_a_change() {
        let hash = crate::vault::ContentHash::of(b"x");
        let path = |s: &str| -> VaultPath { s.parse().unwrap() };
        let merged: BTreeMap<VaultPath, Vec<Actor>> = ["a.md", "b.md", "c.md", "d.md"]
            .iter()
            .map(|p| (path(p), vec![a("agent:claude")]))
            .collect();
        let ops = vec![
            Op::Put {
                path: path("a.md"),
                hash,
                base_hash: None,
            },
            Op::Rename {
                from: path("b.md"),
                to: path("e.md"),
                base_hash: hash,
            },
        ];
        let kept = still_merged(&merged, &ops, &["c.md".to_owned()]);
        assert_eq!(
            kept.keys().map(VaultPath::as_str).collect::<Vec<_>>(),
            ["a.md", "b.md", "c.md"]
        );
        assert!(still_merged(&merged, &[], &[]).is_empty());
    }

    #[test]
    fn runs_and_the_common_actor() {
        let claude = Some(a("agent:claude"));
        assert_eq!(same_actor_run::<Option<Actor>>(&[]), 0);
        assert_eq!(same_actor_run(&[claude.clone(), claude.clone(), None]), 2);
        assert_eq!(common_actor(&[claude.clone(), claude.clone()]), claude);
        assert_eq!(common_actor(&[claude.clone(), None]), None);
        assert_eq!(common_actor::<Option<Actor>>(&[]), None);
    }
}
