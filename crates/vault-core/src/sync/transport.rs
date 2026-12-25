// SPDX-License-Identifier: AGPL-3.0-or-later
//! How the sync client reaches the server (R-3.4.28): the [`SyncTransport`] trait, and
//! [`MemoryServer`], an in-process server with the same per-file compare-and-swap, for tests and
//! for running the app without a server. The HTTP transport for `allmend-server` is
//! [`super::HttpTransport`] (feature `http`); the browser's comes with the web client.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use jiff::Timestamp;

use super::state::MemberRole;
use super::wire::{Actor, BlobHash, Change, DeviceId, Manifest, Op, OpConflict, PushedBy, Rev};

/// One page of `GET /vaults/{id}/changes?since=`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangesPage {
    /// The changes after `since`, in order.
    pub changes: Vec<Change>,
    /// The head when the page was read.
    pub head: Rev,
}

/// What a push did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PushOutcome {
    /// Committed as this revision.
    Committed(Rev),
    /// Some base hashes did not match the head; nothing was committed (409 `cas_conflict`).
    Conflict(Vec<OpConflict>),
    /// The change writes blobs the server does not have (422 `blobs_missing`).
    BlobsMissing(Vec<BlobHash>),
}

/// An announcement on the event stream (R-3.9.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerEvent {
    /// The head when the stream opened.
    Head(Rev),
    /// A new revision was committed.
    Rev(Rev),
    /// Some announcements were missed: pull.
    Resync,
    /// A keep-alive: nothing happened, the stream is still open. Yielded so a listener that
    /// should stop gets the chance to, within one keep-alive interval (allmend-server: 15 s).
    KeepAlive,
}

/// A member of the vault as the server lists them (`GET /vaults/{id}/members`, R-3.8.9): what
/// the device's member cache keeps of them (R-3.1.82). Never their account id or email: the cache
/// is a file under `.allmend/local/`, where agents read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedMember {
    /// The member's handle, as `@assign(…)` holds it.
    pub handle: String,
    /// The member's role; `None` for a role this version doesn't know.
    pub role: Option<MemberRole>,
}

/// `GET /vaults/{id}/members`'s answer as the member cache reads it: `{members: [{handle, role,
/// …}]}`; the account ids and emails in it are not read (R-3.8.9). Shared by the transports.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct MembersAnswer {
    members: Vec<MemberAnswer>,
}

#[derive(Debug, Clone, serde::Deserialize)]
struct MemberAnswer {
    handle: String,
    role: String,
    /// The member's account id: read only for [`MembersAnswer::people`], never for the cache.
    #[serde(default)]
    user_id: Option<String>,
}

impl MembersAnswer {
    /// The members listed, in the server's order.
    #[must_use]
    pub fn listed(self) -> Vec<ListedMember> {
        self.members
            .into_iter()
            .map(|m| ListedMember {
                role: MemberRole::parse(&m.role),
                handle: m.handle,
            })
            .collect()
    }

    /// The members as the people a push may name as co-authors (`user:<user_id>`, R-3.6.177),
    /// in the server's order; a member listed without a usable account id is left out. Asked
    /// only when a push naming co-authors is refused, and never written anywhere (R-3.1.82).
    #[must_use]
    pub fn people(self) -> Vec<Actor> {
        self.members
            .into_iter()
            .filter_map(|m| Actor::new(super::wire::ActorKind::User, &m.user_id?).ok())
            .collect()
    }
}

/// Why a transport call failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TransportError {
    /// The server cannot be reached (no network, refused, timed out). Retried later.
    #[error("the server cannot be reached: {0}")]
    Offline(String),
    /// The token is missing, wrong, expired or revoked (401).
    #[error("the server did not accept the token")]
    Unauthorized,
    /// The token may not do this (403), or the vault is not there for it (404).
    #[error("the server refused access to this vault")]
    Forbidden,
    /// Any other refusal, with the server's status and error code.
    #[error("the server answered {status} `{code}`")]
    Server {
        /// The HTTP status.
        status: u16,
        /// The error code from the body (`invalid_path`, `store_unavailable`, …).
        code: String,
    },
    /// The answer could not be understood.
    #[error("unexpected answer from the server: {0}")]
    Protocol(String),
}

/// The code of the refusal of a local agent's push for its own token (R-3.4.36): a
/// [`TransportError::Server`] with the server's status (401 or 403) that the agent-token
/// transport (`account::AgentTokens`) answers when the server refused the agent's token, or it
/// could not be read here. A round holds back only that agent's changes on it.
pub const AGENT_TOKEN_REFUSED: &str = "agent_token_refused";

/// The code of the server's refusal of a write past a quota of the account (403, R-3.8.21): a
/// blob upload that would take the account past its `storage_per_account`. A
/// [`TransportError::Server`] with status 403, not [`TransportError::Forbidden`]: the caller
/// keeps its access and its role, and is told the account's limit (R-3.6.169).
pub const QUOTA_EXCEEDED: &str = "quota_exceeded";

impl TransportError {
    /// The answer to a `status` that is not a success, as the sync client tells them apart, with
    /// `code` from its problem body: 401 is the token, 404 and a 403 are access lost, but a 403
    /// `quota_exceeded` (R-3.8.21) is a quota of the vault owner's account, which keeps the
    /// caller's access and role (R-3.6.169), so it stays the server's refusal with its code; any
    /// other status is the server's with its code (R-3.8.11). The one rule for the native and the
    /// web transports.
    #[must_use]
    pub fn of_status(status: u16, code: String) -> Self {
        match status {
            401 => Self::Unauthorized,
            404 => Self::Forbidden,
            403 if code != QUOTA_EXCEEDED => Self::Forbidden,
            _ => Self::Server { status, code },
        }
    }

    /// Whether waiting and trying again may help (offline, or the server is busy or down).
    #[must_use]
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Offline(_) => true,
            Self::Server { status, .. } => *status >= 500 || *status == 429,
            _ => false,
        }
    }

    /// Whether this is the refusal of a local agent's push for its own token
    /// ([`AGENT_TOKEN_REFUSED`], R-3.4.36).
    #[must_use]
    pub fn is_agent_token_refused(&self) -> bool {
        matches!(self, Self::Server { code, .. } if code == AGENT_TOKEN_REFUSED)
    }

    /// Whether this is the server's refusal of a write past a quota of the account
    /// ([`QUOTA_EXCEEDED`], R-3.8.21).
    #[must_use]
    pub fn is_quota_exceeded(&self) -> bool {
        matches!(self, Self::Server { status: 403, code } if code == QUOTA_EXCEEDED)
    }
}

/// The events of one subscription; ends when the connection closes.
pub type EventStream = Box<dyn Iterator<Item = Result<ServerEvent, TransportError>> + Send>;

/// The sync API of one vault, as one caller (a device or agent token). Blocking: call it from
/// a thread that may block, never from an async executor's thread.
pub trait SyncTransport: Send + Sync {
    /// The head revision.
    ///
    /// # Errors
    /// Transport errors.
    fn head(&self) -> Result<Rev, TransportError>;

    /// Up to `limit` changes after `since`, and the head.
    ///
    /// # Errors
    /// Transport errors.
    fn changes(&self, since: Rev, limit: usize) -> Result<ChangesPage, TransportError>;

    /// The files at `rev` (the head when `None`), and that revision.
    ///
    /// # Errors
    /// Transport errors.
    fn manifest(&self, rev: Option<Rev>) -> Result<(Rev, Manifest), TransportError>;

    /// A blob's content.
    ///
    /// # Errors
    /// Transport errors.
    fn get_blob(&self, hash: &BlobHash) -> Result<Vec<u8>, TransportError>;

    /// Which of `hashes` the server does not have yet.
    ///
    /// # Errors
    /// Transport errors.
    fn missing_blobs(&self, hashes: &[BlobHash]) -> Result<Vec<BlobHash>, TransportError>;

    /// Uploads a blob (idempotent).
    ///
    /// # Errors
    /// Transport errors.
    fn put_blob(&self, hash: &BlobHash, content: &[u8]) -> Result<(), TransportError>;

    /// Pushes one change as the caller's own ([`SyncTransport::push_as`] with no actor).
    ///
    /// # Errors
    /// Transport errors.
    fn push(&self, ops: &[Op], change_id: &str) -> Result<PushOutcome, TransportError> {
        self.push_as(ops, change_id, None)
    }

    /// Pushes one change stating `actor` alone ([`SyncTransport::push_by`]): the agent the
    /// device vouches for when the change is that agent's work, `None` for the caller's own
    /// (R-3.9.14).
    ///
    /// # Errors
    /// Transport errors.
    fn push_as(
        &self,
        ops: &[Op],
        change_id: &str,
        actor: Option<&Actor>,
    ) -> Result<PushOutcome, TransportError> {
        self.push_by(ops, change_id, &PushedBy::actor(actor.cloned()))
    }

    /// Pushes one change. `change_id` is the client's id for it, the same on every retry of
    /// the same change, so a server that knows it can recognise a retry (R-3.4.25). `by` says
    /// whom the push states: the agent the device vouches for when the change is that agent's
    /// work (R-3.9.14), and a live session's co-authors and session (R-3.6.177).
    ///
    /// # Errors
    /// Transport errors.
    fn push_by(
        &self,
        ops: &[Op],
        change_id: &str,
        by: &PushedBy,
    ) -> Result<PushOutcome, TransportError>;

    /// Subscribes to the event stream.
    ///
    /// # Errors
    /// Transport errors.
    fn events(&self) -> Result<EventStream, TransportError>;

    /// The caller's role in the vault, as the server reports it (`GET /vaults/{id}`); `None`
    /// when the server doesn't say (an agent token, which that route doesn't take, or a role
    /// this version doesn't know). The default is a transport that can't ask.
    ///
    /// # Errors
    /// Transport errors.
    fn role(&self) -> Result<Option<MemberRole>, TransportError> {
        Ok(None)
    }

    /// The vault's members, as the server lists them (`GET /vaults/{id}/members`), for the
    /// device's member cache (R-3.1.82); `None` when the transport can't ask. The default is a
    /// transport that can't ask.
    ///
    /// # Errors
    /// Transport errors.
    fn members(&self) -> Result<Option<Vec<ListedMember>>, TransportError> {
        Ok(None)
    }

    /// The vault's members as people (`user:<id>`, from `GET /vaults/{id}/members`), for
    /// leaving out the co-authors of a refused push who are no members any more (R-3.6.177,
    /// R-3.9.14); kept in memory only, never in the member cache (R-3.1.82). `None` when the
    /// transport can't ask, the default.
    ///
    /// # Errors
    /// Transport errors.
    fn member_people(&self) -> Result<Option<Vec<Actor>>, TransportError> {
        Ok(None)
    }

    /// A round (or a confirmed write) starts: the calls up to the next one belong to it. The HTTP
    /// transport starts a new trace for it, sent as `traceparent` with each request, so the
    /// server's spans and logs of one round share one trace id (R-3.4.28). The default does
    /// nothing.
    fn round_starts(&self) {}
}

/// What an [`AsyncTransport`] call answers: a future that may wait for the network. Not `Send`:
/// in the browser the futures of `fetch` are not, and natively [`super::block_on`] polls them on
/// the calling thread.
pub type TransportFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, TransportError>> + 'a>>;

/// `Send + Sync` where there are threads (a client is shared between the runner's threads and
/// the callers'); nothing in the browser, where `fetch` and its futures are bound to their thread.
#[cfg(not(target_arch = "wasm32"))]
pub trait MaybeSendSync: Send + Sync {}
#[cfg(not(target_arch = "wasm32"))]
impl<T: Send + Sync + ?Sized> MaybeSendSync for T {}
/// `Send + Sync` where there are threads; nothing in the browser.
#[cfg(target_arch = "wasm32")]
pub trait MaybeSendSync {}
#[cfg(target_arch = "wasm32")]
impl<T: ?Sized> MaybeSendSync for T {}

/// The sync API of one vault as [`SyncTransport`] has it, each call a future (R-3.4.28): what
/// [`super::SyncClient`]'s one implementation of a round runs on (docs/proposals/app-sync.md
/// §3.13, §4.3). The browser's transport waits for `fetch`; a blocking transport takes part
/// through [`Blocking`], whose futures are ready when they are made. The event stream is not
/// here: the native runner reads it from the blocking transport.
pub trait AsyncTransport: MaybeSendSync {
    /// [`SyncTransport::head`].
    fn head(&self) -> TransportFuture<'_, Rev>;
    /// [`SyncTransport::changes`].
    fn changes(&self, since: Rev, limit: usize) -> TransportFuture<'_, ChangesPage>;
    /// [`SyncTransport::manifest`].
    fn manifest(&self, rev: Option<Rev>) -> TransportFuture<'_, (Rev, Manifest)>;
    /// [`SyncTransport::get_blob`].
    fn get_blob<'a>(&'a self, hash: &'a BlobHash) -> TransportFuture<'a, Vec<u8>>;
    /// [`SyncTransport::missing_blobs`].
    fn missing_blobs<'a>(&'a self, hashes: &'a [BlobHash]) -> TransportFuture<'a, Vec<BlobHash>>;
    /// [`SyncTransport::put_blob`].
    fn put_blob<'a>(&'a self, hash: &'a BlobHash, content: &'a [u8]) -> TransportFuture<'a, ()>;
    /// [`SyncTransport::push`].
    fn push<'a>(&'a self, ops: &'a [Op], change_id: &'a str) -> TransportFuture<'a, PushOutcome> {
        self.push_as(ops, change_id, None)
    }
    /// [`SyncTransport::push_as`].
    fn push_as<'a>(
        &'a self,
        ops: &'a [Op],
        change_id: &'a str,
        actor: Option<&'a Actor>,
    ) -> TransportFuture<'a, PushOutcome> {
        let by = PushedBy::actor(actor.cloned());
        Box::pin(async move { self.push_by(ops, change_id, &by).await })
    }
    /// [`SyncTransport::push_by`].
    fn push_by<'a>(
        &'a self,
        ops: &'a [Op],
        change_id: &'a str,
        by: &'a PushedBy,
    ) -> TransportFuture<'a, PushOutcome>;
    /// [`SyncTransport::role`].
    fn role(&self) -> TransportFuture<'_, Option<MemberRole>>;
    /// [`SyncTransport::members`]; the default is a transport that can't ask.
    fn members(&self) -> TransportFuture<'_, Option<Vec<ListedMember>>> {
        ready(Ok(None))
    }
    /// [`SyncTransport::member_people`]; the default is a transport that can't ask.
    fn member_people(&self) -> TransportFuture<'_, Option<Vec<Actor>>> {
        ready(Ok(None))
    }
    /// [`SyncTransport::round_starts`]; the default does nothing.
    fn round_starts(&self) {}
}

/// A blocking [`SyncTransport`] as an [`AsyncTransport`]: each call runs when its future is made,
/// and the future is ready at once. So a round over it runs exactly as it did when the client
/// called the blocking transport itself.
#[derive(Clone)]
pub struct Blocking(pub Arc<dyn SyncTransport>);

impl std::fmt::Debug for Blocking {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Blocking")
    }
}

fn ready<'a, T: 'a>(answer: Result<T, TransportError>) -> TransportFuture<'a, T> {
    Box::pin(std::future::ready(answer))
}

impl AsyncTransport for Blocking {
    fn head(&self) -> TransportFuture<'_, Rev> {
        ready(self.0.head())
    }
    fn changes(&self, since: Rev, limit: usize) -> TransportFuture<'_, ChangesPage> {
        ready(self.0.changes(since, limit))
    }
    fn manifest(&self, rev: Option<Rev>) -> TransportFuture<'_, (Rev, Manifest)> {
        ready(self.0.manifest(rev))
    }
    fn get_blob<'a>(&'a self, hash: &'a BlobHash) -> TransportFuture<'a, Vec<u8>> {
        ready(self.0.get_blob(hash))
    }
    fn missing_blobs<'a>(&'a self, hashes: &'a [BlobHash]) -> TransportFuture<'a, Vec<BlobHash>> {
        ready(self.0.missing_blobs(hashes))
    }
    fn put_blob<'a>(&'a self, hash: &'a BlobHash, content: &'a [u8]) -> TransportFuture<'a, ()> {
        ready(self.0.put_blob(hash, content))
    }
    fn push_by<'a>(
        &'a self,
        ops: &'a [Op],
        change_id: &'a str,
        by: &'a PushedBy,
    ) -> TransportFuture<'a, PushOutcome> {
        ready(self.0.push_by(ops, change_id, by))
    }
    fn role(&self) -> TransportFuture<'_, Option<MemberRole>> {
        ready(self.0.role())
    }
    fn members(&self) -> TransportFuture<'_, Option<Vec<ListedMember>>> {
        ready(self.0.members())
    }
    fn member_people(&self) -> TransportFuture<'_, Option<Vec<Actor>>> {
        ready(self.0.member_people())
    }
    fn round_starts(&self) {
        self.0.round_starts();
    }
}

#[derive(Debug, Default)]
struct ServerState {
    log: Vec<Change>,
    manifest: Manifest,
    blobs: HashMap<BlobHash, Vec<u8>>,
    subscribers: Vec<Sender<Result<ServerEvent, TransportError>>>,
    seen_change_ids: HashMap<String, (Rev, Vec<Op>, Actor)>,
    /// The largest blob accepted (allmend-server's `max_blob_bytes`, R-3.9.2); `None`: no limit.
    max_blob_bytes: Option<usize>,
    /// The members the server lists; `None`: it doesn't list them (a transport that can't ask).
    members: Option<Vec<ListedMember>>,
    /// How many times the members were asked for.
    members_asked: usize,
    /// The members the server lists as people (`user:<id>`); `None`: it doesn't list them.
    member_people: Option<Vec<Actor>>,
    /// People who are not members of the vault (any more): a push naming one as a co-author is
    /// refused, as allmend-server refuses it ([`super::CoauthorRefusal::NotAMember`]).
    non_members: Vec<Actor>,
}

/// An in-process sync server with the API's semantics (R-3.9.3: all-or-nothing per-file
/// compare-and-swap, blobs before changes; R-3.9.5 path checks, as allmend-server makes them; R-3.9.7
/// events). Clone it to share it.
#[derive(Debug, Clone, Default)]
pub struct MemoryServer {
    state: Arc<Mutex<ServerState>>,
    clock: Arc<Mutex<Option<Timestamp>>>,
}

impl MemoryServer {
    /// An empty vault at revision 0.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> MutexGuard<'_, ServerState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Commits get this timestamp (default: the Unix epoch plus the revision in seconds, so
    /// tests are deterministic).
    pub fn set_time(&self, at: Timestamp) {
        *self.clock.lock().unwrap_or_else(PoisonError::into_inner) = Some(at);
    }

    /// Refuses blobs larger than `limit` bytes with 413 `payload_too_large`, as allmend-server does
    /// past its `max_blob_bytes` (R-3.9.2); `None` (the default) accepts any size.
    pub fn set_max_blob_bytes(&self, limit: Option<usize>) {
        self.state().max_blob_bytes = limit;
    }

    /// Lists `members` as the vault's from now on (`None`, the default: doesn't list them).
    pub fn set_members(&self, members: Option<Vec<ListedMember>>) {
        self.state().members = members;
    }

    /// Treats `people` as no members of the vault from now on: a push naming one of them as a
    /// co-author is refused with 422 `validation_failed`, as allmend-server refuses it
    /// (R-3.6.177, R-3.9.14).
    pub fn set_non_members(&self, people: Vec<Actor>) {
        self.state().non_members = people;
    }

    /// Lists `people` as the vault's members' accounts from now on (`None`, the default: doesn't
    /// list them), as `GET /vaults/{id}/members` names them by `user_id`.
    pub fn set_member_people(&self, people: Option<Vec<Actor>>) {
        self.state().member_people = people;
    }

    /// How many times a connection asked for the members.
    #[must_use]
    pub fn members_asked(&self) -> usize {
        self.state().members_asked
    }

    /// A connection as `actor` from `device`.
    #[must_use]
    pub fn connect(&self, actor: Actor, device: Option<DeviceId>) -> MemoryTransport {
        MemoryTransport {
            server: self.clone(),
            actor,
            device,
            online: Arc::new(Mutex::new(true)),
            role: Arc::new(Mutex::new(None)),
        }
    }

    /// The head revision and its files.
    #[must_use]
    pub fn snapshot(&self) -> (Rev, Manifest) {
        let state = self.state();
        (
            Rev::new(state.log.len() as u64).unwrap_or(Rev::MAX),
            state.manifest.clone(),
        )
    }

    /// A blob's content, if the server has it.
    #[must_use]
    pub fn blob(&self, hash: &BlobHash) -> Option<Vec<u8>> {
        self.state().blobs.get(hash).cloned()
    }

    /// Every change, in order.
    #[must_use]
    pub fn log(&self) -> Vec<Change> {
        self.state().log.clone()
    }

    /// Goes back to revision `head`, as a server restored from a backup taken then: the later
    /// changes are gone (for tests of R-3.4.23).
    #[cfg(test)]
    pub(crate) fn restore(&self, head: Rev) {
        let mut state = self.state();
        state.log.retain(|c| c.rev <= head);
        let mut manifest = Manifest::new();
        for change in &state.log {
            // The log was applied once already, so it applies again.
            let _ = manifest.apply(&change.ops);
        }
        state.manifest = manifest;
        state.seen_change_ids.retain(|_, (rev, _, _)| *rev <= head);
    }
}

/// One caller's connection to a [`MemoryServer`]; it can be switched offline.
#[derive(Debug, Clone)]
pub struct MemoryTransport {
    server: MemoryServer,
    actor: Actor,
    device: Option<DeviceId>,
    online: Arc<Mutex<bool>>,
    role: Arc<Mutex<Option<MemberRole>>>,
}

impl MemoryTransport {
    /// Reports `role` as the caller's role from now on (`None`, the default: not reported).
    /// A viewer's writes (a push, a blob upload, the question which blobs are missing) are
    /// refused as forbidden from then on, as `allmend-server` refuses them.
    pub fn set_role(&self, role: Option<MemberRole>) {
        *self.role.lock().unwrap_or_else(PoisonError::into_inner) = role;
    }

    /// Refuses a write of a caller whose role is viewer, as `allmend-server` does (403); offline
    /// first, as a request that never reaches the server.
    fn writable(&self) -> Result<(), TransportError> {
        drop(self.check()?);
        if *self.role.lock().unwrap_or_else(PoisonError::into_inner) == Some(MemberRole::Viewer) {
            return Err(TransportError::Forbidden);
        }
        Ok(())
    }

    /// Switches the connection on or off; while off every call fails as
    /// [`TransportError::Offline`] and open event streams end.
    pub fn set_online(&self, online: bool) {
        *self.online.lock().unwrap_or_else(PoisonError::into_inner) = online;
        if !online {
            self.server.state().subscribers.clear();
        }
    }

    /// Pushes `ops` as a server that skips R-3.9.5's path checks would commit them (an older
    /// or a compromised one): for tests of what a client does with a log `allmend-server` refuses.
    #[cfg(test)]
    pub(crate) fn push_unchecked(
        &self,
        ops: &[Op],
        change_id: &str,
    ) -> Result<PushOutcome, TransportError> {
        self.commit(ops, change_id, &PushedBy::default(), false)
    }

    fn commit(
        &self,
        ops: &[Op],
        change_id: &str,
        stated: &PushedBy,
        check_paths: bool,
    ) -> Result<PushOutcome, TransportError> {
        let mut state = self.check()?;
        // allmend-server's body limit (decision 2026-11-25-vaultd-sync-api-in-memory-head-cache-…).
        if super::wire::push_body(ops, change_id, stated).len() > super::wire::MAX_PUSH_BODY_BYTES {
            return Err(TransportError::Server {
                status: 413,
                code: "payload_too_large".into(),
            });
        }
        // The actor it is recorded under, and its co-authors, as allmend-server decides them
        // (R-3.9.14, R-3.6.177; the server also checks each co-author is a member).
        let actor = super::attribution::pushed_actor(
            &self.actor,
            self.device.as_ref(),
            stated.actor.as_ref(),
        )
        .map_err(refused)?;
        let (coauthors, session) = super::attribution::pushed_coauthors(
            &actor,
            &stated.coauthors,
            stated.session.as_deref(),
            self.device.is_some(),
        )
        .map_err(refused)?;
        if coauthors.iter().any(|c| state.non_members.contains(c)) {
            return Err(refused(super::CoauthorRefusal::NotAMember));
        }
        // A retry of a committed change (same id, same actor and ops) is answered with its
        // revision; the same id with other ops is refused, as allmend-server does (R-3.9.13).
        if let Some((rev, seen, by)) = state.seen_change_ids.get(change_id) {
            if seen == ops && *by == actor {
                return Ok(PushOutcome::Committed(*rev));
            }
            return Err(TransportError::Server {
                status: 422,
                code: "validation_failed".into(),
            });
        }
        let missing: HashSet<BlobHash> = ops
            .iter()
            .filter_map(|op| match op {
                Op::Put { hash, .. } if !state.blobs.contains_key(hash) => Some(*hash),
                _ => None,
            })
            .collect();
        if !missing.is_empty() {
            let mut missing: Vec<BlobHash> = missing.into_iter().collect();
            missing.sort();
            return Ok(PushOutcome::BlobsMissing(missing));
        }
        if ops.is_empty() {
            return Err(TransportError::Server {
                status: 422,
                code: "validation".into(),
            });
        }
        let mut next = state.manifest.clone();
        if let Err(e) = next.apply(ops) {
            return Ok(PushOutcome::Conflict(e.conflicts));
        }
        // The paths the change creates, checked as allmend-server checks them (R-3.9.5).
        if check_paths && !super::wire::invalid_new_paths(&next, ops).is_empty() {
            return Err(TransportError::Server {
                status: 422,
                code: "invalid_path".into(),
            });
        }
        let parent = head_of(&state);
        let rev = parent
            .next()
            .ok_or(TransportError::Protocol("log full".into()))?;
        let timestamp = self
            .server
            .clock
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .unwrap_or_else(|| {
                Timestamp::from_second(i64::try_from(rev.get()).unwrap_or(0))
                    .unwrap_or(Timestamp::UNIX_EPOCH)
            });
        state.log.push(Change {
            rev,
            parent,
            actor: actor.clone(),
            device: self.device.clone(),
            timestamp,
            ops: ops.to_vec(),
            client_change_id: Some(change_id.to_owned()),
            coauthors,
            session,
        });
        state.manifest = next;
        state
            .seen_change_ids
            .insert(change_id.to_owned(), (rev, ops.to_vec(), actor));
        state
            .subscribers
            .retain(|tx| tx.send(Ok(ServerEvent::Rev(rev))).is_ok());
        Ok(PushOutcome::Committed(rev))
    }

    fn check(&self) -> Result<MutexGuard<'_, ServerState>, TransportError> {
        if *self.online.lock().unwrap_or_else(PoisonError::into_inner) {
            Ok(self.server.state())
        } else {
            Err(TransportError::Offline("switched off".into()))
        }
    }
}

/// A push's actor, co-authors or session refused, as `allmend-server` answers it (422).
fn refused<E>(_: E) -> TransportError {
    TransportError::Server {
        status: 422,
        code: "validation_failed".into(),
    }
}

fn head_of(state: &ServerState) -> Rev {
    Rev::new(state.log.len() as u64).unwrap_or(Rev::MAX)
}

impl SyncTransport for MemoryTransport {
    fn head(&self) -> Result<Rev, TransportError> {
        let state = self.check()?;
        Ok(head_of(&state))
    }

    fn changes(&self, since: Rev, limit: usize) -> Result<ChangesPage, TransportError> {
        let state = self.check()?;
        let start = usize::try_from(since.get()).unwrap_or(usize::MAX);
        Ok(ChangesPage {
            changes: state.log.iter().skip(start).take(limit).cloned().collect(),
            head: head_of(&state),
        })
    }

    fn manifest(&self, rev: Option<Rev>) -> Result<(Rev, Manifest), TransportError> {
        let state = self.check()?;
        let head = head_of(&state);
        let at = rev.unwrap_or(head);
        if at > head {
            return Err(TransportError::Server {
                status: 404,
                code: "not_found".into(),
            });
        }
        let mut manifest = Manifest::new();
        for change in state.log.iter().take_while(|c| c.rev <= at) {
            manifest
                .apply(&change.ops)
                .map_err(|e| TransportError::Protocol(e.to_string()))?;
        }
        Ok((at, manifest))
    }

    fn get_blob(&self, hash: &BlobHash) -> Result<Vec<u8>, TransportError> {
        self.check()?
            .blobs
            .get(hash)
            .cloned()
            .ok_or(TransportError::Server {
                status: 404,
                code: "not_found".into(),
            })
    }

    fn missing_blobs(&self, hashes: &[BlobHash]) -> Result<Vec<BlobHash>, TransportError> {
        self.writable()?;
        let state = self.check()?;
        Ok(hashes
            .iter()
            .filter(|h| !state.blobs.contains_key(h))
            .copied()
            .collect())
    }

    fn put_blob(&self, hash: &BlobHash, content: &[u8]) -> Result<(), TransportError> {
        self.writable()?;
        if BlobHash::of(content) != *hash {
            return Err(TransportError::Server {
                status: 422,
                code: "blob_hash_mismatch".into(),
            });
        }
        let mut state = self.check()?;
        if state.max_blob_bytes.is_some_and(|max| content.len() > max) {
            return Err(TransportError::Server {
                status: 413,
                code: "payload_too_large".into(),
            });
        }
        state.blobs.insert(*hash, content.to_vec());
        Ok(())
    }

    fn push_by(
        &self,
        ops: &[Op],
        change_id: &str,
        by: &PushedBy,
    ) -> Result<PushOutcome, TransportError> {
        self.writable()?;
        self.commit(ops, change_id, by, true)
    }

    fn events(&self) -> Result<EventStream, TransportError> {
        let mut state = self.check()?;
        let (tx, rx): (Sender<_>, Receiver<_>) = mpsc::channel();
        let _ = tx.send(Ok(ServerEvent::Head(head_of(&state))));
        state.subscribers.push(tx);
        Ok(Box::new(rx.into_iter()))
    }

    fn role(&self) -> Result<Option<MemberRole>, TransportError> {
        drop(self.check()?);
        Ok(*self.role.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn members(&self) -> Result<Option<Vec<ListedMember>>, TransportError> {
        let mut state = self.check()?;
        state.members_asked += 1;
        Ok(state.members.clone())
    }

    fn member_people(&self) -> Result<Option<Vec<Actor>>, TransportError> {
        Ok(self.check()?.member_people.clone())
    }
}

#[cfg(test)]
mod status_tests {
    use super::{QUOTA_EXCEEDED, TransportError};
    use proptest::prelude::*;

    proptest! {
        /// R-3.4.26, R-3.4.28, R-3.6.169: 401 is always the token, 404 always access lost, a 403
        /// access lost unless it is the storage quota, and every other status keeps its code.
        #[test]
        fn of_status_tells_the_refusals_apart(status in 400u16..600, code in "[a-z_]{0,20}") {
            let quota = TransportError::of_status(403, QUOTA_EXCEEDED.into());
            prop_assert!(quota.is_quota_exceeded());
            let got = TransportError::of_status(status, code.clone());
            let want = match status {
                401 => TransportError::Unauthorized,
                404 => TransportError::Forbidden,
                403 if code != QUOTA_EXCEEDED => TransportError::Forbidden,
                _ => TransportError::Server { status, code },
            };
            prop_assert_eq!(got, want);
        }
    }
}
