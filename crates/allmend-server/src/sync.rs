// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sync engine on top of the vault store (docs/spec/04-sync.md "Protocol", docs/SPEC.md 3.9).
//!
//! Every function here takes an [`authz::Grant`](crate::authz::Grant) for its action and reaches
//! only the grant's vault in the store, as the account database does (R-3.8.13).
//!
//! **Write path** ([`Sync::push`]): under an in-process lock per vault, the ops are checked
//! against the head manifest (per-file CAS, `Manifest::apply`) and the vault-format path rules,
//! then committed as revision head + 1 with the store's create-only write. The push is
//! acknowledged only after that write. If another replica took the revision (`Conflict`), the
//! head is re-read from the store and the ops checked again; a push is refused with the
//! conflicting paths only when they conflict with the store's real head.
//!
//! **Head cache:** each vault's head revision and manifest are kept in memory after the first
//! push and are never trusted for a refusal: a CAS failure or a path-rule refusal against the
//! cache re-reads the store's head first, and a failed commit drops the cache. A cold load takes
//! the client change ids of the [`ID_WINDOW`] from the latest snapshot, which carries them, and
//! the changes after it, so it reads no more of the log than the manifest needs; only when that
//! snapshot was written without ids is the rest of the window read, once, when a push carries an
//! id not among them (R-3.9.13). The cache is rebuilt from the store (latest snapshot plus the
//! log) whenever it is missing, so it needs no rebuild command.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use futures_util::TryStreamExt;
use jiff::Timestamp;
use serde::Serialize;
use tokio::sync::{broadcast, watch};
use vault_store::{
    Actor, BlobHash, Change, ChangeIds, DeviceId, GcLease, GcPolicy, GcReport, Manifest, Op,
    OpConflict, Rev, Store, StoreError, VaultStore,
};

use crate::authz::{Action, Grant};
use crate::config::SyncConfig;
use crate::ids::VaultId;

/// How often a push re-reads the head and retries after losing a revision to another writer.
pub const MAX_ATTEMPTS: usize = 8;

/// How many of the latest revisions a retried push is recognised in by its client change id
/// (R-3.9.13); the vault store keeps the same window in its snapshots.
pub const ID_WINDOW: u64 = vault_store::ID_WINDOW;

/// A vault's head: its revision and manifest, and the client change ids of its latest
/// [`ID_WINDOW`] changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    /// The head revision.
    pub rev: Rev,
    /// The files at that revision.
    pub manifest: Manifest,
    recent: RecentIds,
    /// `recent` holds the client change ids of every change after this revision (and within
    /// [`ID_WINDOW`] of the head); the older ones of the window are read only when a push needs
    /// them ([`complete_ids`]).
    ids_after: Rev,
}

/// The client change ids of recent changes, with the revision each was committed as and a digest
/// of what it was (its actor and ops), to tell a retry from a reused id. The digest is unknown
/// (`None`) for ids taken from a snapshot; the change is read when a push needs it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct RecentIds {
    by_id: HashMap<String, (Rev, Option<[u8; 32]>)>,
    order: std::collections::VecDeque<(Rev, String)>,
}

impl RecentIds {
    /// The ids read with a manifest (from a snapshot and the changes after it).
    fn from_ids(ids: ChangeIds) -> Self {
        let mut recent = Self::default();
        for (rev, id) in ids.ids {
            recent.by_id.insert(id.clone(), (rev, None));
            recent.order.push_back((rev, id));
        }
        recent
    }

    /// Adds the ids of `older` changes (in order, all before every change recorded here).
    fn prepend(&mut self, older: &[Change]) {
        let mut merged = Self::default();
        for change in older {
            merged.record(change);
        }
        for (rev, id) in self.order.drain(..) {
            if let Some(entry) = self.by_id.get(&id) {
                merged.by_id.insert(id.clone(), *entry);
                merged.order.push_back((rev, id));
            }
        }
        *self = merged;
    }

    fn record(&mut self, change: &Change) {
        if let Some(id) = &change.client_change_id {
            self.by_id.insert(
                id.clone(),
                (change.rev, Some(digest(&change.actor, &change.ops))),
            );
            self.order.push_back((change.rev, id.clone()));
        }
        let floor = change.rev.get().saturating_sub(ID_WINDOW);
        while self
            .order
            .front()
            .is_some_and(|(rev, _)| rev.get() <= floor)
        {
            if let Some((_, id)) = self.order.pop_front() {
                self.by_id.remove(&id);
            }
        }
    }
}

/// What a change does, for comparing a retry with the original.
fn digest(actor: &Actor, ops: &[Op]) -> [u8; 32] {
    use sha2::Digest as _;
    let bytes = serde_json::to_vec(&(actor.to_string(), ops)).unwrap_or_default();
    sha2::Sha256::digest(bytes).into()
}

/// Who a push is committed as (R-3.9.14, R-3.6.177): the actor, the device it came from, and,
/// for a live co-editing session's write, everyone else whose typing went into it and the
/// session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Author {
    /// The actor it is recorded under.
    pub actor: Actor,
    /// The device it came from, if any.
    pub device: Option<DeviceId>,
    /// A live session's co-authors: `user:` members of the vault, checked by the caller.
    pub coauthors: Vec<Actor>,
    /// The live session it was written in.
    pub session: Option<String>,
}

/// A successful push.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pushed {
    /// The revision the change is (or was already) committed as.
    pub rev: Rev,
    /// Whether this was a retry of a push committed before (R-3.9.13).
    pub replayed: bool,
}

/// Why a push was refused or failed.
#[derive(Debug, thiserror::Error)]
pub enum PushError {
    /// Some ops' base hashes do not match the head (R-3.9.3): pull, merge, retry.
    #[error("{} op(s) conflict with the head", .0.len())]
    Conflicts(Vec<OpConflict>),
    /// The ops write blobs that are not in this vault's store: upload them first.
    #[error("{} blob(s) missing", .0.len())]
    MissingBlobs(Vec<BlobHash>),
    /// A path the change creates breaks the vault-format path rules or collides with another
    /// path by letter case (R-3.1.1 to R-3.1.3).
    #[error("invalid path {path}: {reason}")]
    InvalidPath {
        /// The path.
        path: String,
        /// The rule it breaks.
        reason: String,
    },
    /// A recent change has this client change id but other ops or another actor.
    #[error("client change id reused for another change")]
    IdReused,
    /// The change is empty or otherwise malformed.
    #[error("invalid change: {0}")]
    Invalid(String),
    /// Other writers kept taking the next revision.
    #[error("the vault is too busy, retry")]
    Busy,
    /// The store failed.
    #[error(transparent)]
    Store(StoreError),
    /// The grant is for another action (a bug).
    #[error("grant for {0:?} used to push")]
    WrongGrant(Action),
}

/// The in-process state of one vault: its lock and head cache, and its event channel.
#[derive(Debug)]
struct VaultEntry {
    head: tokio::sync::Mutex<Option<Head>>,
    events: broadcast::Sender<Announcement>,
    /// Live co-editing's presence and relay (R-3.9.15, R-3.9.16), on a channel of their own so a
    /// burst of typing never makes the revisions' streams fall behind.
    live: broadcast::Sender<Announcement>,
    /// When it was last used, for evicting idle vaults.
    used: Mutex<std::time::Instant>,
}

/// What an event stream hears (R-3.9.7; the live ones only on a live stream, R-3.9.15).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Announcement {
    /// A new revision.
    Rev(Rev),
    /// Some revisions may have gone unannounced (the relay lost its connection): pull.
    Resync,
    /// Who has which note open changed in the vault (R-3.9.15).
    Presence,
    /// A live session's message for the participants of one note (R-3.9.16).
    Relay(Arc<Relayed>),
}

/// A live session's message, passed on unread (R-3.9.16).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Relayed {
    /// The note whose participants it is for.
    pub note: String,
    /// The participant it comes from, which does not hear it back.
    pub from: String,
    /// The message (base64).
    pub data: String,
}

/// Why a presence or a relay request failed.
#[derive(Debug, thiserror::Error)]
pub enum LiveFailure {
    /// Refused (R-3.9.15, R-3.9.16).
    #[error(transparent)]
    Refused(#[from] crate::live::LiveError),
    /// The grant is for another action (a bug).
    #[error(transparent)]
    WrongGrant(#[from] WrongGrant),
}

/// How many live announcements a vault's channel holds for a stream that reads slowly: a burst
/// of typing in several notes; one that falls further behind hears `resync` (R-3.9.16).
const LIVE_CHANNEL_CAPACITY: usize = 256;

/// How many vaults the head cache keeps before it evicts idle ones. A cached head holds the
/// vault's whole manifest; an evicted one is rebuilt from the store when needed.
const HEAD_CACHE_VAULTS: usize = 1024;

/// Drops the least recently used idle vaults (no event subscriber, no request using them) until
/// at most `keep` are left, or only busy ones are.
fn evict_idle(vaults: &mut HashMap<String, Arc<VaultEntry>>, keep: usize) {
    if vaults.len() <= keep {
        return;
    }
    let mut idle: Vec<(std::time::Instant, String)> = vaults
        .iter()
        .filter(|(_, e)| {
            Arc::strong_count(e) == 1
                && e.events.receiver_count() == 0
                && e.live.receiver_count() == 0
        })
        .map(|(k, e)| {
            let used = *e
                .used
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            (used, k.clone())
        })
        .collect();
    idle.sort();
    let excess = vaults.len() - keep;
    for (_, key) in idle.into_iter().take(excess) {
        vaults.remove(&key);
    }
}

/// The sync engine.
#[derive(Debug)]
pub struct Sync {
    store: Store,
    config: SyncConfig,
    vaults: Mutex<HashMap<String, Arc<VaultEntry>>>,
    closing: watch::Sender<bool>,
    instance: String,
    /// The account database, when it is Postgres: new revisions are announced to the other
    /// replicas through it (R-3.9.7).
    relay: Option<crate::db::Db>,
    /// The account database, which keeps the size of every blob stored (R-3.8.21).
    db: crate::db::Db,
    /// Whether the relay listens (for callers that must not miss an announcement, e.g. tests).
    listening: watch::Sender<bool>,
    /// Who has which note open, per vault (R-3.9.15).
    rooms: Mutex<crate::live::Rooms>,
    /// Other replicas' cut live messages, waiting for their parts (R-3.9.18).
    parts: Mutex<crate::live::Parts>,
    /// The last `since` given, so notes opened on this replica are ordered as they were opened.
    last_since: std::sync::atomic::AtomicU64,
    /// Whether sharing live messages with the other replicas fails (logged once, E9).
    live_outage: Mutex<Outage>,
}

/// Whether a dependency is failing, so an outage is logged at error level once, where it
/// starts, and not on every retry (E9).
#[derive(Debug, Default)]
pub(crate) struct Outage {
    failing: bool,
}

impl Outage {
    /// Records a failure; true when it starts an outage (the one to log as an error).
    pub(crate) fn failed(&mut self) -> bool {
        !std::mem::replace(&mut self.failing, true)
    }

    /// Records a success; true when it ends an outage.
    pub(crate) fn recovered(&mut self) -> bool {
        std::mem::take(&mut self.failing)
    }
}

/// What [`verify`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct VerifyReport {
    /// The head revision.
    pub head: u64,
    /// The number of files at the head.
    pub files: usize,
    /// The distinct blobs GC keeps (the head's and the retention window's), all read and
    /// hash-checked.
    pub blobs_checked: usize,
    /// Everything wrong; empty when the vault is sound.
    pub problems: Vec<String>,
}

fn store_id(id: &VaultId) -> Result<vault_store::VaultId, StoreError> {
    // allmend-server's ids (32 hex characters) are always valid store ids.
    id.as_str().parse().map_err(|_| StoreError::VaultNotFound)
}

/// A grant used for an action it was not made for: a bug in the caller, not a store problem.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("grant for {0:?} used for another action")]
pub struct WrongGrant(pub Action);

/// What the sync engine's reads and blob writes fail with.
#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    /// The store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The grant is for another action (a bug).
    #[error(transparent)]
    WrongGrant(#[from] WrongGrant),
    /// The account database refused or failed: a blob past the storage quota (R-3.8.21), a
    /// vault deleted meanwhile, a database failure.
    #[error(transparent)]
    Account(#[from] crate::db::StoreError),
}

impl From<WrongGrant> for PushError {
    fn from(e: WrongGrant) -> Self {
        Self::WrongGrant(e.0)
    }
}

/// The one guard of every sync entry point: the grant must permit `action`.
fn require(grant: &Grant, action: &Action) -> Result<(), WrongGrant> {
    if grant.permits(action) {
        Ok(())
    } else {
        Err(WrongGrant(grant.action().clone()))
    }
}

impl Sync {
    /// The engine over a connected store (one that passed the probe).
    #[must_use]
    pub fn new(store: Store, config: SyncConfig, db: &crate::db::Db) -> Self {
        let (closing, _) = watch::channel(false);
        let relay = (db.backend() == crate::db::Backend::Postgres).then(|| db.clone());
        Self {
            store,
            config,
            vaults: Mutex::new(HashMap::new()),
            closing,
            instance: format!("allmend-server-{}", crate::ids::VaultId::random()),
            relay,
            db: db.clone(),
            listening: watch::channel(false).0,
            rooms: Mutex::new(crate::live::Rooms::default()),
            parts: Mutex::new(crate::live::Parts::default()),
            last_since: std::sync::atomic::AtomicU64::new(0),
            live_outage: Mutex::new(Outage::default()),
        }
    }

    /// Tells the other replicas about a new revision (Postgres `NOTIFY`). A failure is logged:
    /// the push is committed, and their clients still see it on their next pull.
    async fn announce(&self, vault: &VaultId, rev: Rev) {
        if let Some(db) = &self.relay
            && let Err(e) = db
                .announce(&format!("{vault} {} {}", rev.get(), self.instance))
                .await
        {
            tracing::error!(error = %e, "announcing a revision failed");
        }
    }

    /// Delivers one announcement from another replica to this process's event streams.
    fn deliver(&self, payload: &str) {
        let mut parts = payload.split(' ');
        let (Some(vault), Some(rev), Some(instance), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return;
        };
        if instance == self.instance {
            return;
        }
        if let (Some(vault), Some(rev)) = (
            VaultId::parse(vault),
            rev.parse().ok().and_then(|n| Rev::new(n).ok()),
        ) {
            // Only vaults with event streams here need it; no entry is created for the others,
            // so other replicas' vaults do not fill this one's cache.
            let entry = self
                .vaults
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get(vault.as_str())
                .cloned();
            if let Some(entry) = entry {
                // No receivers is fine.
                let _ = entry.events.send(Announcement::Rev(rev));
            }
        }
    }

    /// Tells every event stream here that announcements may have been missed (R-3.9.7).
    fn resync_all(&self) {
        let entries: Vec<Arc<VaultEntry>> = self
            .vaults
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .values()
            .cloned()
            .collect();
        for entry in entries {
            // No receivers is fine.
            let _ = entry.events.send(Announcement::Resync);
        }
    }

    /// Completes once the relay listens (at once without one, on SQLite).
    pub async fn relay_listening(&self) {
        if self.relay.is_none() {
            return;
        }
        let mut rx = self.listening.subscribe();
        let _ = rx.wait_for(|listening| *listening).await;
    }

    /// Relays other replicas' announcements to this process's event streams until the server
    /// shuts down (R-3.9.7). Returns at once on SQLite. A lost connection is logged once and
    /// listened again; announcements sent meanwhile are lost, so once it listens again every
    /// stream here hears `resync`.
    pub async fn relay(self: Arc<Self>) {
        let Some(db) = self.relay.clone() else { return };
        let mut closing = self.closing();
        let mut outage = Outage::default();
        let mut missed = false;
        loop {
            let mut listener = match db.listen().await {
                Ok(Some(l)) => {
                    if outage.recovered() {
                        tracing::info!("listening for other replicas' revisions again");
                    }
                    self.listening.send_replace(true);
                    l
                }
                Ok(None) => return,
                Err(e) => {
                    if outage.failed() {
                        tracing::error!(error = %e, "cannot listen for other replicas' revisions");
                    } else {
                        tracing::debug!(error = %e, "still cannot listen for other replicas' revisions");
                    }
                    tokio::select! {
                        () = tokio::time::sleep(std::time::Duration::from_secs(5)) => continue,
                        _ = closing.changed() => return,
                    }
                }
            };
            if std::mem::take(&mut missed) {
                self.resync_all();
            }
            loop {
                // `try_recv` says when the connection was lost (`Ok(None)`), which `recv` hides
                // by reconnecting and dropping what was sent meanwhile.
                let lost = tokio::select! {
                    got = listener.try_recv() => match got {
                        Ok(Some(n)) => {
                            if n.channel() == crate::db::LIVE_CHANNEL {
                                self.deliver_live(n.payload());
                            } else {
                                self.deliver(n.payload());
                            }
                            continue;
                        }
                        Ok(None) => "the connection closed".to_owned(),
                        Err(e) => e.to_string(),
                    },
                    _ = closing.changed() => return,
                };
                self.listening.send_replace(false);
                missed = true;
                if outage.failed() {
                    tracing::error!(error = %lost, "lost the listener for other replicas' revisions");
                } else {
                    tracing::debug!(error = %lost, "lost the listener for other replicas' revisions again");
                }
                break;
            }
        }
    }

    fn rooms(&self) -> std::sync::MutexGuard<'_, crate::live::Rooms> {
        self.rooms
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Tells this process's live event streams of the vault, if it has any (no entry is made).
    fn tell(&self, vault: &str, announcement: Announcement) {
        let entry = self
            .vaults
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(vault)
            .cloned();
        if let Some(entry) = entry {
            // No receivers is fine.
            let _ = entry.live.send(announcement);
        }
    }

    /// Milliseconds since the Unix epoch, after every `since` given here before.
    fn since_ms(&self) -> u64 {
        let now = jiff::Timestamp::now().as_millisecond();
        let now = u64::try_from(now).unwrap_or(0);
        let mut last = self.last_since.load(std::sync::atomic::Ordering::Relaxed);
        loop {
            let next = now.max(last + 1);
            match self.last_since.compare_exchange_weak(
                last,
                next,
                std::sync::atomic::Ordering::Relaxed,
                std::sync::atomic::Ordering::Relaxed,
            ) {
                Ok(_) => return next,
                Err(seen) => last = seen,
            }
        }
    }

    /// Shares a live message with the other replicas (Postgres `NOTIFY`, R-3.9.18). A failure is
    /// logged once per outage: the other replicas' members miss it until the next heartbeat.
    async fn share(&self, wire: &crate::live::Wire) {
        let Some(db) = &self.relay else { return };
        let Ok(message) = serde_json::to_string(wire) else {
            return;
        };
        let id = crate::ids::VaultId::random();
        let mut failed = None;
        for payload in crate::live::notify_payloads(&self.instance, id.as_str(), &message) {
            if let Err(e) = db.notify(crate::db::LIVE_CHANNEL, &payload).await {
                failed = Some(e);
                break;
            }
        }
        let mut outage = self
            .live_outage
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match failed {
            Some(e) if outage.failed() => {
                tracing::error!(error = %e, "sharing live co-editing with other replicas failed");
            }
            Some(e) => tracing::debug!(error = %e, "sharing live co-editing still fails"),
            None => {
                if outage.recovered() {
                    tracing::info!("sharing live co-editing with other replicas again");
                }
            }
        }
    }

    /// Takes in another replica's live message (R-3.9.18).
    fn deliver_live(&self, payload: &str) {
        let taken = self
            .parts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take(payload, std::time::Instant::now());
        let Some(notified) = taken else { return };
        if notified.instance == self.instance {
            return;
        }
        let Ok(wire) = serde_json::from_str::<crate::live::Wire>(&notified.message) else {
            return;
        };
        let now = std::time::Instant::now();
        match wire {
            crate::live::Wire::Presence { vault, presence } => {
                let participant = presence.participant.clone();
                if self
                    .rooms()
                    .replicate(&vault, &participant, Some(presence), now)
                {
                    self.tell(&vault, Announcement::Presence);
                }
            }
            crate::live::Wire::Left { vault, participant } => {
                let changed = {
                    let mut rooms = self.rooms();
                    // Its stale stream on another replica closed late, but it reconnected here:
                    // its open stream here keeps it (R-3.9.17: it goes with its *last* stream).
                    !rooms.has_stream(&vault, &participant)
                        && rooms.replicate(&vault, &participant, None, now)
                };
                if changed {
                    self.tell(&vault, Announcement::Presence);
                }
            }
            crate::live::Wire::Relay {
                vault,
                note,
                from,
                data,
            } => self.tell(
                &vault,
                Announcement::Relay(Arc::new(Relayed { note, from, data })),
            ),
        }
    }

    /// Sets a participant's presence in the grant's vault (R-3.9.15): the note it has open, or
    /// none. Members' live event streams hear of a change; the other replicas of every heartbeat.
    ///
    /// # Errors
    /// [`LiveFailure::Refused`]: another person's participant, or a full vault.
    pub async fn announce_presence(
        &self,
        grant: &Grant,
        request: crate::live::Announce,
    ) -> Result<(), LiveFailure> {
        require(grant, &Action::Read)?;
        let vault = grant.vault_id().as_str();
        let participant = request.participant.clone();
        let since = self.since_ms();
        let (now, changed) = {
            let mut rooms = self.rooms();
            let before = rooms.snapshot(vault);
            let now = rooms.announce(vault, request, since, std::time::Instant::now())?;
            let changed = rooms.snapshot(vault) != before;
            (now, changed)
        };
        if changed {
            self.tell(vault, Announcement::Presence);
        }
        let wire = match now {
            Some(presence) => crate::live::Wire::Presence {
                vault: vault.to_owned(),
                presence,
            },
            None => crate::live::Wire::Left {
                vault: vault.to_owned(),
                participant,
            },
        };
        self.share(&wire).await;
        Ok(())
    }

    /// Relays a live session's message from `participant` (the caller's, with `note` open) to the
    /// note's other participants (R-3.9.16), on every replica.
    ///
    /// # Errors
    /// [`LiveFailure::Refused`] with [`crate::live::LiveError::NotYours`] when the participant is
    /// another person's, and [`crate::live::LiveError::NotOpen`] when it is not an editor or does
    /// not have the note open.
    pub async fn relay_message(
        &self,
        grant: &Grant,
        actor: &str,
        relayed: Relayed,
    ) -> Result<(), LiveFailure> {
        require(grant, &Action::Write)?;
        let vault = grant.vault_id().as_str();
        {
            let rooms = self.rooms();
            if rooms
                .owner(vault, &relayed.from)
                .is_some_and(|owner| owner != actor)
            {
                return Err(crate::live::LiveError::NotYours.into());
            }
            if !rooms.in_session(vault, &relayed.from, &relayed.note, Some(actor)) {
                return Err(crate::live::LiveError::NotOpen.into());
            }
        }
        let wire = crate::live::Wire::Relay {
            vault: vault.to_owned(),
            note: relayed.note.clone(),
            from: relayed.from.clone(),
            data: relayed.data.clone(),
        };
        self.tell(vault, Announcement::Relay(Arc::new(relayed)));
        self.share(&wire).await;
        Ok(())
    }

    /// Who has which note open in the grant's vault (R-3.9.15).
    #[must_use]
    pub fn presence(&self, grant: &Grant) -> Vec<crate::live::Presence> {
        if !grant.permits(&Action::Read) {
            return Vec::new();
        }
        self.rooms().snapshot(grant.vault_id().as_str())
    }

    /// Whether a relay of `note` reaches `participant` of the vault, the stream of `actor`
    /// (R-3.9.16): only a participant that is the stream's opener's, an editor with the note open.
    #[must_use]
    pub fn hears_relay(&self, vault: &VaultId, participant: &str, actor: &str, note: &str) -> bool {
        self.rooms()
            .in_session(vault.as_str(), participant, note, Some(actor))
    }

    /// A live event stream opened for `participant` by `actor` (R-3.9.15).
    ///
    /// # Errors
    /// [`crate::live::LiveError::NotYours`] when the participant is another person's.
    pub fn live_stream_opened(
        &self,
        vault: &VaultId,
        participant: &str,
        actor: &str,
    ) -> Result<(), crate::live::LiveError> {
        self.rooms()
            .stream_opened(vault.as_str(), participant, actor)
    }

    /// A live event stream `actor` opened for `participant` closed: with the participant's last
    /// one here, its presence ends (a lost connection ends a session, R-3.9.17); another person's
    /// stream never ends it.
    pub fn live_stream_closed(self: &Arc<Self>, vault: &VaultId, participant: &str, actor: &str) {
        let removed = {
            let mut rooms = self.rooms();
            rooms.stream_closed(vault.as_str(), participant, actor)
                && rooms.remove(vault.as_str(), participant)
        };
        if !removed {
            return;
        }
        self.tell(vault.as_str(), Announcement::Presence);
        let wire = crate::live::Wire::Left {
            vault: vault.as_str().to_owned(),
            participant: participant.to_owned(),
        };
        // Closed while the runtime runs (it is not when the server has stopped).
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let sync = Arc::clone(self);
            runtime.spawn(async move { sync.share(&wire).await });
        }
    }

    /// Ends the presence not repeated within `[sync] presence_expires_secs` (45 s,
    /// [`crate::live::EXPIRES`]), every few seconds, until the server shuts down (R-3.9.15). Each
    /// replica ends what it heard of on its own.
    pub async fn live_sweep(self: Arc<Self>) {
        let expires = std::time::Duration::from_secs(self.config.presence_expires_secs);
        let every = std::time::Duration::from_secs(5).min(expires / 2);
        let mut closing = self.closing();
        loop {
            tokio::select! {
                () = tokio::time::sleep(every) => {}
                _ = closing.changed() => return,
            }
            let gone = self.rooms().expire(std::time::Instant::now(), expires);
            for (vault, _) in gone {
                self.tell(&vault, Announcement::Presence);
            }
        }
    }

    fn entry(&self, id: &VaultId) -> Arc<VaultEntry> {
        let mut vaults = self
            .vaults
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !vaults.contains_key(id.as_str()) {
            evict_idle(&mut vaults, HEAD_CACHE_VAULTS - 1);
        }
        let entry = Arc::clone(vaults.entry(id.as_str().to_owned()).or_insert_with(|| {
            Arc::new(VaultEntry {
                head: tokio::sync::Mutex::new(None),
                events: broadcast::channel(64).0,
                live: broadcast::channel(LIVE_CHANNEL_CAPACITY).0,
                used: Mutex::new(std::time::Instant::now()),
            })
        }));
        *entry
            .used
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = std::time::Instant::now();
        entry
    }

    fn vault(&self, grant: &Grant) -> Result<VaultStore, StoreError> {
        Ok(self.store.vault(store_id(grant.vault_id())?))
    }

    /// The grant's vault in the store, to read its whole history for an export (R-3.8.24).
    ///
    /// # Errors
    /// When the grant is not for reading.
    pub fn history(&self, grant: &Grant) -> Result<VaultStore, SyncError> {
        require(grant, &Action::Read)?;
        Ok(self.vault(grant)?)
    }

    /// `[sync] snapshot_every` (R-3.9.6).
    #[must_use]
    pub const fn snapshot_every(&self) -> u64 {
        self.config.snapshot_every
    }

    /// The store, for an import (R-3.8.24), which makes a vault no grant reaches until its
    /// account record is written, as a creation does (R-3.9.1).
    #[must_use]
    pub const fn store(&self) -> &Store {
        &self.store
    }

    /// Creates a new vault in the store (its `vault.json`). Called before the account record is
    /// written, so a store failure leaves no vault behind (R-3.9.1).
    ///
    /// # Errors
    /// Store failures.
    pub async fn create_vault(&self, id: &VaultId, now: i64) -> Result<(), StoreError> {
        self.store
            .vault(store_id(id)?)
            .create(timestamp(now))
            .await
            .map(|_| ())
    }

    /// Stores a blob of the grant's vault after checking its hash (editor+), and records its
    /// size first, refused when it would take the vault's account owner past
    /// `storage_per_account` (R-3.8.21). A blob the vault has already is never refused.
    ///
    /// # Errors
    /// [`StoreError::BlobHashMismatch`]; [`SyncError::Account`] with
    /// [`crate::db::StoreError::QuotaExceeded`]; store and database failures.
    pub async fn put_blob(
        &self,
        grant: &Grant,
        hash: &BlobHash,
        content: Vec<u8>,
        storage_per_account: Option<u64>,
    ) -> Result<(), SyncError> {
        require(grant, &Action::Write)?;
        let vault = self.vault(grant)?;
        // The content is checked before its size is recorded: a wrong one counts nothing.
        let actual = BlobHash::of(&content);
        if actual != *hash {
            return Err(StoreError::BlobHashMismatch {
                expected: *hash,
                actual,
            }
            .into());
        }
        let bytes = u64::try_from(content.len()).unwrap_or(u64::MAX);
        self.db
            .record_blob(grant, hash, bytes, storage_per_account)
            .await?;
        vault.put_blob(hash, content).await?;
        // GC may have taken the row out meanwhile: as it deleted a trashed copy of the blob for
        // good, or as it counted the vault from the store before the blob was there. The blob
        // is stored now, so its row is written again.
        self.db
            .keep_blob(grant, hash, bytes)
            .await
            .map_err(crate::db::StoreError::from)?;
        Ok(())
    }

    /// The hashes of `hashes` not yet in the grant's vault.
    ///
    /// # Errors
    /// Store failures.
    pub async fn missing_blobs(
        &self,
        grant: &Grant,
        hashes: &[BlobHash],
    ) -> Result<Vec<BlobHash>, SyncError> {
        require(grant, &Action::Write)?;
        Ok(self.vault(grant)?.missing_blobs(hashes).await?)
    }

    /// A blob of the grant's vault (hash-checked on read).
    ///
    /// # Errors
    /// [`StoreError::BlobNotFound`]; store failures.
    pub async fn blob(&self, grant: &Grant, hash: &BlobHash) -> Result<Vec<u8>, SyncError> {
        require(grant, &Action::Read)?;
        Ok(self.vault(grant)?.get_blob(hash).await?)
    }

    /// A blob of the grant's vault as a stream, never whole in memory (R-3.9.2): its size and
    /// its chunks, hash-checked as they pass ([`VaultStore::get_blob_stream`]).
    ///
    /// # Errors
    /// [`StoreError::BlobNotFound`]; store failures.
    pub async fn blob_stream(
        &self,
        grant: &Grant,
        hash: &BlobHash,
    ) -> Result<(u64, vault_store::BlobStream), SyncError> {
        require(grant, &Action::Read)?;
        Ok(self.vault(grant)?.get_blob_stream(hash).await?)
    }

    /// The grant's vault's head revision, read from the store.
    ///
    /// # Errors
    /// Store failures.
    pub async fn head(&self, grant: &Grant) -> Result<Rev, SyncError> {
        require(grant, &Action::Read)?;
        Ok(self.vault(grant)?.head().await?)
    }

    /// The manifest at `rev` (the head when `None`).
    ///
    /// # Errors
    /// [`StoreError::RevNotFound`] above the head; store failures.
    pub async fn manifest(
        &self,
        grant: &Grant,
        rev: Option<Rev>,
    ) -> Result<(Rev, Manifest), SyncError> {
        require(grant, &Action::Read)?;
        let vault = self.vault(grant)?;
        let rev = match rev {
            Some(r) => r,
            None => vault.head().await?,
        };
        Ok((rev, vault.manifest_at(rev).await?))
    }

    /// Up to `limit` changes after `since`, and the head.
    ///
    /// # Errors
    /// Store failures.
    pub async fn changes(
        &self,
        grant: &Grant,
        since: Rev,
        limit: usize,
    ) -> Result<(Vec<Change>, Rev), SyncError> {
        require(grant, &Action::Read)?;
        let vault = self.vault(grant)?;
        let head = vault.head().await?;
        if since >= head {
            return Ok((Vec::new(), head));
        }
        Ok((vault.changes_since(since, limit).await?, head))
    }

    /// A receiver of the revisions this process commits in the grant's vault (R-3.9.7).
    ///
    /// # Errors
    /// When the grant is not for reading.
    pub fn subscribe(&self, grant: &Grant) -> Result<broadcast::Receiver<Announcement>, SyncError> {
        require(grant, &Action::Read)?;
        Ok(self.entry(grant.vault_id()).events.subscribe())
    }

    /// Subscribes to the vault's live co-editing announcements: presence and relays (R-3.9.15,
    /// R-3.9.16).
    ///
    /// # Errors
    /// [`SyncError::WrongGrant`] for a grant that does not read.
    pub fn subscribe_live(
        &self,
        grant: &Grant,
    ) -> Result<broadcast::Receiver<Announcement>, SyncError> {
        require(grant, &Action::Read)?;
        Ok(self.entry(grant.vault_id()).live.subscribe())
    }

    /// Completes when the server shuts down (event streams end then).
    pub fn closing(&self) -> watch::Receiver<bool> {
        self.closing.subscribe()
    }

    /// Tells event streams the server is shutting down.
    pub fn close(&self) {
        self.closing.send_replace(true);
    }

    /// The cached head of a vault, if any (for tests and diagnostics).
    pub async fn cached_head(&self, id: &VaultId) -> Option<Head> {
        self.entry(id).head.lock().await.clone()
    }

    /// Commits `ops` as the next revision of the grant's vault (R-3.9.3, R-3.9.4). Returns the new
    /// revision once its log object is written.
    ///
    /// # Errors
    /// [`PushError`].
    pub async fn push(
        &self,
        grant: &Grant,
        actor: Actor,
        device: Option<DeviceId>,
        ops: Vec<Op>,
        client_change_id: Option<String>,
        now: i64,
    ) -> Result<Pushed, PushError> {
        let by = Author {
            actor,
            device,
            coauthors: Vec::new(),
            session: None,
        };
        self.push_by(grant, by, ops, client_change_id, now).await
    }

    /// [`Sync::push`] as `by`, with a live session's co-authors and session (R-3.6.177).
    ///
    /// # Errors
    /// [`PushError`].
    pub async fn push_by(
        &self,
        grant: &Grant,
        by: Author,
        ops: Vec<Op>,
        client_change_id: Option<String>,
        now: i64,
    ) -> Result<Pushed, PushError> {
        require(grant, &Action::Write)?;
        if ops.is_empty() {
            return Err(PushError::Invalid(
                "a change needs at least one op".to_owned(),
            ));
        }
        let vault = self.vault(grant).map_err(PushError::Store)?;
        let entry = self.entry(grant.vault_id());
        let mut cached = entry.head.lock().await;
        let (mut head, mut fresh) = match cached.take() {
            Some(h) => (h, false),
            None => (load_head(&vault).await.map_err(PushError::Store)?, true),
        };
        for _ in 0..MAX_ATTEMPTS {
            // An id not among the changes read so far may be in the rest of the window.
            if let Some(id) = &client_change_id
                && !head.recent.by_id.contains_key(id)
            {
                head = complete_ids(&vault, head).await.map_err(PushError::Store)?;
            }
            // A retry of a push already committed (here or by another replica) returns its rev.
            if let Some(id) = &client_change_id
                && let Some((rev, what)) = head.recent.by_id.get(id).copied()
            {
                let what = match what {
                    Some(what) => Ok(what),
                    None => vault.change(rev).await.map(|c| digest(&c.actor, &c.ops)),
                };
                *cached = Some(head);
                let what = what.map_err(PushError::Store)?;
                return if what == digest(&by.actor, &ops) {
                    Ok(Pushed {
                        rev,
                        replayed: true,
                    })
                } else {
                    Err(PushError::IdReused)
                };
            }
            let mut next = head.manifest.clone();
            let refused = match next.apply(&ops) {
                Err(e) => Some(PushError::Conflicts(e.conflicts)),
                Ok(()) => check_paths(&next, &ops).err(),
            };
            if let Some(problem) = refused {
                // Refused only against the store's real head, never a stale cache: a conflict, or
                // a case twin or folder another replica has removed since.
                if fresh || vault.head().await.map_err(PushError::Store)? == head.rev {
                    *cached = Some(head);
                    return Err(problem);
                }
                head = refresh(&vault, head).await.map_err(PushError::Store)?;
                fresh = true;
                continue;
            }
            let rev = head
                .rev
                .next()
                .ok_or_else(|| PushError::Invalid("the vault is full".to_owned()))?;
            let change = Change {
                rev,
                parent: head.rev,
                actor: by.actor.clone(),
                device: by.device.clone(),
                timestamp: timestamp(now),
                ops: ops.clone(),
                client_change_id: client_change_id.clone(),
                coauthors: by.coauthors.clone(),
                session: by.session.clone(),
            };
            match vault.commit(&change).await {
                Ok(()) => {
                    head.recent.record(&change);
                    head.rev = rev;
                    head.manifest = next;
                    *cached = Some(head);
                    drop(cached);
                    // No receivers is fine.
                    let _ = entry.events.send(Announcement::Rev(rev));
                    self.announce(grant.vault_id(), rev).await;
                    self.snapshot_if_due(&vault, rev).await;
                    tracing::debug!(rev = rev.get(), "change committed");
                    return Ok(Pushed {
                        rev,
                        replayed: false,
                    });
                }
                // Another writer took the revision: catch up with the log and try again.
                Err(e) if e.is_conflict() => {
                    head = refresh(&vault, head).await.map_err(PushError::Store)?;
                    fresh = true;
                }
                Err(StoreError::MissingBlobs { hashes }) => {
                    *cached = Some(head);
                    return Err(PushError::MissingBlobs(hashes));
                }
                // The cache stays empty: the write may or may not have happened.
                Err(e) => return Err(PushError::Store(e)),
            }
        }
        Err(PushError::Busy)
    }

    async fn snapshot_if_due(&self, vault: &VaultStore, rev: Rev) {
        snapshot_if_due(vault, rev, self.config.snapshot_every).await;
    }

    /// Runs GC on one vault (R-3.9.9). `Ok(None)` when another process holds its lease.
    /// The blobs it deleted for good no longer count towards the storage quota (R-3.8.21).
    /// A vault whose count waits to be made from the store (made before the storage accounting,
    /// or left by a pass that stopped part-way) is counted first, under the same lease, so no
    /// other replica's GC deletes a blob while it is counted.
    ///
    /// # Errors
    /// [`GcError`]: store and database failures.
    #[tracing::instrument(level = "info", name = "sync.gc_vault", skip_all, fields(vault_id = %id))]
    pub async fn gc_vault(
        &self,
        id: &VaultId,
        policy: GcPolicy,
        now: Timestamp,
    ) -> Result<Option<GcReport>, GcError> {
        let vault = self.store.vault(store_id(id)?);
        let lease = match vault
            .acquire_gc_lease(&self.instance, policy.lease_ttl, now)
            .await
        {
            Ok(lease) => lease,
            Err(StoreError::LeaseHeld { .. }) => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let result = self.gc_leased(id, &vault, &lease, policy, now).await;
        // Released also when the pass failed, so the next one need not wait for it to expire.
        let released = vault.release_gc_lease(lease, now).await;
        let report = result?;
        released?;
        Ok(Some(report))
    }

    async fn gc_leased(
        &self,
        id: &VaultId,
        vault: &VaultStore,
        lease: &GcLease,
        policy: GcPolicy,
        now: Timestamp,
    ) -> Result<GcReport, GcError> {
        if self.db.storage_uncounted(id).await? {
            self.count_from_store(id, vault, lease, now).await?;
        } else {
            // Marked before anything is deleted and unmarked once the rows match the store: a
            // pass that stops in between (the database or the store failed) leaves the vault to
            // be counted from the store again by the next one, so a blob deleted for good never
            // goes on counting.
            self.db.mark_uncounted(id).await?;
        }
        let report = vault.gc_under_lease(lease, policy, now).await?;
        // A blob uploaded again after it was trashed is in the store twice, and only its
        // trashed copy went: its row is written again.
        self.forget_unless_stored(id, vault, &report.purged).await?;
        self.db.counted(id).await?;
        Ok(report)
    }

    /// Takes out the rows of `hashes` and writes again those the store still keeps. The store is
    /// looked at after the rows went, so an upload in between keeps its row either way (it
    /// writes the row again after storing the blob, or this finds the blob).
    async fn forget_unless_stored(
        &self,
        id: &VaultId,
        vault: &VaultStore,
        hashes: &[BlobHash],
    ) -> Result<(), GcError> {
        self.db.forget_blobs(id, hashes).await?;
        let mut kept = Vec::new();
        for hash in hashes {
            match vault.get_blob_stream(hash).await {
                Ok((size, _)) => kept.push((*hash, size)),
                Err(StoreError::BlobNotFound { .. }) => {}
                Err(e) => return Err(e.into()),
            }
        }
        self.db.keep_blobs(id, &kept).await?;
        Ok(())
    }

    /// Makes a vault's rows match what the store keeps for it (R-3.8.21), under GC's lease:
    /// every blob its log wrote that the store still keeps (also in its trash) gets its row, and
    /// a row whose blob the store no longer has goes (a blob deleted for good by a pass that
    /// stopped before its row went, or an upload whose store write failed). A row of a blob
    /// stored but not yet in the log is found in the store and stays. The row of an upload
    /// under way, recorded but not yet stored, may go meanwhile; the upload writes it again once
    /// its blob is stored ([`Sync::put_blob`]).
    async fn count_from_store(
        &self,
        id: &VaultId,
        vault: &VaultStore,
        lease: &GcLease,
        now: Timestamp,
    ) -> Result<(), GcError> {
        let stored = stored_blobs(vault).await?;
        let known = self.db.recorded_blobs(id).await?;
        // Reading the log may take long: the rows are written only while the lease still holds.
        vault.check_gc_lease(lease, now).await?;
        self.db.keep_blobs(id, &stored).await?;
        let stored: std::collections::HashSet<BlobHash> =
            stored.into_iter().map(|(hash, _)| hash).collect();
        let mut gone = Vec::new();
        for hash in known.into_iter().filter(|h| !stored.contains(h)) {
            match vault.get_blob_stream(&hash).await {
                Ok(_) => {}
                Err(StoreError::BlobNotFound { .. }) => gone.push(hash),
                Err(e) => return Err(e.into()),
            }
        }
        self.forget_unless_stored(id, vault, &gone).await
    }

    /// Removes a deleted vault's data from the store and its head from the cache (R-3.8.12).
    /// A system job's call: the caller has made sure the vault can no longer be restored, and
    /// no grant reaches a deleted vault. Returns how many objects were removed.
    ///
    /// # Errors
    /// Store failures; a later purge finishes what one that failed left.
    pub async fn purge_vault(&self, id: &VaultId) -> Result<u64, StoreError> {
        self.vaults
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(id.as_str());
        self.store.vault(store_id(id)?).purge().await
    }

    /// Checks one vault in the store ([`verify`]) with GC's retention window ending `now`.
    ///
    /// # Errors
    /// Store failures that stop the check.
    pub async fn verify(
        &self,
        id: &VaultId,
        now: Timestamp,
        retention: jiff::SignedDuration,
    ) -> Result<VerifyReport, StoreError> {
        verify(&self.store.vault(store_id(id)?), now, retention).await
    }
}

/// Why GC of one vault failed.
#[derive(Debug, thiserror::Error)]
pub enum GcError {
    /// The store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The account database failed.
    #[error(transparent)]
    Db(#[from] crate::db::DbError),
}

/// The blobs a vault's log ever wrote that the store still keeps (also in its trash), each once
/// with its size: how a vault made before the storage accounting is counted (R-3.8.21). A blob
/// GC deleted already is not there to count.
async fn stored_blobs(vault: &VaultStore) -> Result<Vec<(BlobHash, u64)>, StoreError> {
    let mut seen = std::collections::HashSet::new();
    let mut blobs = Vec::new();
    let mut log = std::pin::pin!(vault.log_after(Rev::ZERO, None));
    while let Some(change) = log.try_next().await? {
        for hash in change.put_hashes() {
            if !seen.insert(hash) {
                continue;
            }
            match vault.get_blob_stream(&hash).await {
                // Only its size is read; the content is never downloaded.
                Ok((size, _)) => blobs.push((hash, size)),
                Err(StoreError::BlobNotFound { .. }) => {}
                Err(e) => return Err(e),
            }
        }
    }
    Ok(blobs)
}

fn timestamp(seconds: i64) -> Timestamp {
    Timestamp::from_second(seconds).unwrap_or(Timestamp::UNIX_EPOCH)
}

/// Reads a vault's head from the store: the manifest and the client change ids of the
/// [`ID_WINDOW`] from the latest snapshot plus the changes after it, so a cold load reads no more
/// of the log than the manifest needs. When that snapshot has no ids (written before they were
/// recorded), the rest of the window is read when a push needs it ([`complete_ids`], R-3.9.13).
async fn load_head(vault: &VaultStore) -> Result<Head, StoreError> {
    let rev = vault.head().await?;
    let (manifest, ids) = vault.manifest_and_ids_at(rev).await?;
    Ok(Head {
        rev,
        manifest,
        ids_after: ids.after,
        recent: RecentIds::from_ids(ids),
    })
}

/// The oldest revision whose client change id a push is recognised by (R-3.9.13), minus one.
fn window_floor(rev: Rev) -> Rev {
    Rev::new(rev.get().saturating_sub(ID_WINDOW)).unwrap_or(Rev::ZERO)
}

/// Reads the client change ids of the rest of the [`ID_WINDOW`] into `head`, when it doesn't
/// hold them yet.
async fn complete_ids(vault: &VaultStore, mut head: Head) -> Result<Head, StoreError> {
    let floor = window_floor(head.rev);
    if head.ids_after <= floor {
        return Ok(head);
    }
    let older: Vec<Change> = vault
        .log_after(floor, Some(head.ids_after))
        .try_collect()
        .await?;
    head.recent.prepend(&older);
    head.ids_after = floor;
    Ok(head)
}

/// Brings a cached head up to the store's by replaying the changes after it; reads it afresh if
/// they do not apply (they always should).
async fn refresh(vault: &VaultStore, mut head: Head) -> Result<Head, StoreError> {
    for change in read_log(vault, head.rev).await? {
        if head.manifest.apply(&change.ops).is_err() {
            return load_head(vault).await;
        }
        head.recent.record(&change);
        head.rev = change.rev;
    }
    Ok(head)
}

/// Every change after `after`, in order.
async fn read_log(vault: &VaultStore, after: Rev) -> Result<Vec<Change>, StoreError> {
    vault.log_after(after, None).try_collect().await
}

/// The most ops one change takes (R-3.9.3): a push's, and an imported change's (R-3.8.24).
pub const MAX_OPS: usize = 1000;

/// Writes the snapshot at `rev` when it is due (every `snapshot_every` revisions, R-3.9.6), after
/// a push's or an import's commit (R-3.8.24). The change is committed already; only the
/// snapshot (a speed-up) can be missing, so a failure is logged and not returned.
pub async fn snapshot_if_due(vault: &VaultStore, rev: Rev, snapshot_every: u64) {
    if rev.get().is_multiple_of(snapshot_every)
        && let Err(e) = vault.write_snapshot(rev).await
    {
        tracing::error!(rev = rev.get(), error = %e, "snapshot failed");
    }
}

/// Checks the paths a change creates against the vault-format rules (R-3.9.5; the one
/// definition is `vault-core`'s [`vault_core::sync::wire::invalid_new_paths`], which the
/// clients use too).
///
/// # Errors
/// [`PushError::InvalidPath`] for the first offending path.
pub fn check_paths(result: &Manifest, ops: &[Op]) -> Result<(), PushError> {
    match vault_core::sync::wire::invalid_new_paths(result, ops)
        .into_iter()
        .next()
    {
        Some(bad) => Err(PushError::InvalidPath {
            path: bad.path,
            reason: bad.reason,
        }),
        None => Ok(()),
    }
}

/// Checks a vault in the store (`allmend-server verify`, R-3.9.11): every blob GC keeps exists and
/// matches its hash (the head's files plus every blob put by a change inside the retention
/// window, `now - retention`, as [`VaultStore::gc_reachable`] computes it for GC, R-3.9.9), the
/// log has no gaps, and replaying it gives a consistent manifest. Older blobs GC was allowed to
/// remove are not checked, so a vault GC has cleaned stays sound
/// (docs/decisions/2026-11-27-vaultd-verify-checks-the-blobs-gc-keeps.md).
///
/// # Errors
/// Store failures that stop the check (problems found are in the report).
pub async fn verify(
    vault: &VaultStore,
    now: Timestamp,
    retention: jiff::SignedDuration,
) -> Result<VerifyReport, StoreError> {
    let mut report = VerifyReport::default();
    vault.meta().await?;
    let head = vault.head().await?;
    report.head = head.get();
    // The whole log, for gaps.
    let mut log = std::pin::pin!(vault.log_after(Rev::ZERO, None));
    loop {
        match log.try_next().await {
            Ok(Some(change)) if change.rev <= head => {}
            Ok(_) => break,
            Err(e) => {
                report.problems.push(e.to_string());
                return Ok(report);
            }
        }
    }
    let cutoff = now.checked_sub(retention).unwrap_or(Timestamp::MIN);
    let hashes = match vault.gc_reachable(cutoff).await {
        Ok(reachable) => reachable.hashes,
        Err(e) => {
            report.problems.push(e.to_string());
            return Ok(report);
        }
    };
    for hash in &hashes {
        if let Err(e) = vault.get_blob(hash).await {
            report.problems.push(e.to_string());
        }
    }
    report.blobs_checked = hashes.len();
    match vault.manifest_at(head).await {
        Ok(m) => report.files = m.len(),
        Err(e) => report.problems.push(e.to_string()),
    }
    Ok(report)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    fn put(path: &str, content: &str, base: Option<&str>) -> Op {
        Op::Put {
            path: path.parse().unwrap(),
            hash: BlobHash::of(content.as_bytes()),
            base_hash: base.map(|b| BlobHash::of(b.as_bytes())),
        }
    }

    fn applied(ops: &[Op]) -> Manifest {
        let mut m = Manifest::new();
        m.apply(ops).unwrap();
        m
    }

    // R-3.9.5
    #[test]
    fn an_outage_is_reported_once() {
        let mut o = Outage::default();
        assert!(!o.recovered());
        assert!(o.failed());
        assert!(!o.failed());
        assert!(!o.failed());
        assert!(o.recovered());
        assert!(!o.recovered());
        assert!(o.failed());
    }

    fn entry_at(used: std::time::Instant) -> Arc<VaultEntry> {
        Arc::new(VaultEntry {
            head: tokio::sync::Mutex::new(None),
            events: broadcast::channel(4).0,
            live: broadcast::channel(4).0,
            used: Mutex::new(used),
        })
    }

    #[test]
    fn the_head_cache_evicts_idle_vaults_oldest_first() {
        let t0 = std::time::Instant::now();
        let at = |s: u64| t0 + std::time::Duration::from_secs(s);
        let mut vaults: HashMap<String, Arc<VaultEntry>> = HashMap::new();
        for i in 0..8u64 {
            vaults.insert(format!("v{i}"), entry_at(at(i)));
        }
        // v0 has a subscriber and v1 is in use: neither is evicted, however old.
        let _rx = vaults["v0"].events.subscribe();
        let held = Arc::clone(&vaults["v1"]);
        evict_idle(&mut vaults, 4);
        let mut left: Vec<_> = vaults.keys().cloned().collect();
        left.sort();
        assert_eq!(left, ["v0", "v1", "v6", "v7"]);
        drop(held);
    }

    #[test]
    fn new_paths_follow_the_vault_format_rules() {
        let ok = [put("notes/a.md", "a", None)];
        assert!(check_paths(&applied(&ok), &ok).is_ok());
        // An edit of an existing file is not re-checked.
        let edit = [put("notes/a.md", "b", Some("a"))];
        let mut m = applied(&ok);
        m.apply(&edit).unwrap();
        assert!(check_paths(&m, &edit).is_ok());
        // Not NFC.
        let decomposed = [put("cafe\u{301}.md", "x", None)];
        let err = check_paths(&applied(&decomposed), &decomposed).unwrap_err();
        assert!(
            matches!(err, PushError::InvalidPath { ref reason, .. } if reason.contains("NFC")),
            "{err}"
        );
        // Letter-case collision with an existing file or another new one.
        let both = [put("Notes.md", "x", None), put("notes.md", "y", None)];
        assert!(matches!(
            check_paths(&applied(&both), &both),
            Err(PushError::InvalidPath { .. })
        ));
        // A rename target is a new path too.
        let mut m = applied(&ok);
        let rename = [Op::Rename {
            from: "notes/a.md".parse().unwrap(),
            to: "notes/A.md".parse().unwrap(),
            base_hash: BlobHash::of(b"a"),
        }];
        m.apply(&rename).unwrap();
        assert!(
            check_paths(&m, &rename).is_ok(),
            "renaming to another case of itself is fine"
        );
    }

    #[test]
    fn file_folder_clashes_and_local_paths_are_refused() {
        // E13: a file under a path that is a file, or a file where a folder is, in any case.
        let file = [put("proj", "f", None)];
        let mut m = applied(&file);
        let under = [put("proj/a.md", "x", None)];
        m.apply(&under).unwrap();
        let err = check_paths(&m, &under).unwrap_err();
        assert!(
            matches!(err, PushError::InvalidPath { ref reason, .. } if reason.contains("file")),
            "{err}"
        );
        let folder = [put("Notes/a.md", "x", None)];
        let mut m = applied(&folder);
        let clash = [put("notes", "f", None)];
        m.apply(&clash).unwrap();
        assert!(matches!(
            check_paths(&m, &clash),
            Err(PushError::InvalidPath { .. })
        ));
        // A sibling is fine.
        let sibling = [put("Notes/b.md", "y", None)];
        m = applied(&folder);
        m.apply(&sibling).unwrap();
        assert!(check_paths(&m, &sibling).is_ok());
        // R-3.3.1: `.allmend/local/` is never synced, whatever its letter case.
        for path in [".allmend/local/x", ".allmend/Local/history/blobs/x"] {
            let local = [put(path, "x", None)];
            assert!(
                matches!(
                    check_paths(&applied(&local), &local),
                    Err(PushError::InvalidPath { .. })
                ),
                "{path}"
            );
        }
    }

    #[test]
    fn paths_vault_core_refuses_are_refused() {
        // Not portable (R-3.1.1): a trailing space or dot in a segment, a reserved Windows name.
        for path in ["notes/a /x.md", "notes/a./x.md", "notes/CON.md"] {
            assert!(
                vault_core::paths::VaultPath::new(path).is_err(),
                "precondition: vault-core refuses {path}"
            );
            let bad = [put(path, "x", None)];
            assert!(
                matches!(
                    check_paths(&applied(&bad), &bad),
                    Err(PushError::InvalidPath { .. })
                ),
                "{path}"
            );
        }
        assert_eq!(timestamp(0), Timestamp::UNIX_EPOCH);
        assert_eq!(timestamp(i64::MAX), Timestamp::UNIX_EPOCH);
    }
}
