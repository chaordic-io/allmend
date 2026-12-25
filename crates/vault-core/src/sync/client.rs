// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sync client (`docs/spec/04-sync.md` "Protocol"; R-3.4.21 to R-3.4.26, R-3.4.29).
//!
//! State-based: the files that differ from their bases are the local changes, so edits made
//! offline (or by any program while nothing ran) are simply pending until the next push; there
//! is no separate queue to lose. One round is [`SyncClient::sync`]: pull (apply or merge each
//! remote change), then push the local changes with their base hashes, pulling and retrying on a
//! compare-and-swap conflict.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use jiff::Timestamp;

use crate::history::{Actor, ChangeFilter, Coauthorship, MergeNote};
use crate::merge::{
    BinaryMerge, DroppedDuplicate, FieldResolution, MergeContext, Side, SideInfo, merge_binary,
    merge3,
};
use crate::paths::VaultPath;
use crate::vault::{
    ContentHash, Merged, NewContent, Stamp, Vault, VaultError, WriteOutcome, is_watch_ignored,
};

use crate::vault::members::{MEMBERS_CACHE_PATH, MembersFile, read_members};

use super::state::{MemberRole, PendingPush, StateError, SyncState, base_blob_path};
use super::transport::{
    AsyncTransport, Blocking, PushOutcome, QUOTA_EXCEEDED, SyncTransport, TransportError,
};
use super::wire::{self, BlobHash, DeviceId, Manifest, Op, Rev};

/// How long a round leaves the device's member cache as it is before it asks the server for
/// the members again (R-3.1.82): a member who joined, left or changed role is listed within
/// this and the next round (one every five minutes at least while the app runs).
pub const MEMBERS_REFRESH: jiff::SignedDuration = jiff::SignedDuration::from_secs(60);

/// How many times one file is re-read and re-decided when it changes during a pull, and how
/// many push attempts one round makes.
pub(super) const ATTEMPTS: usize = 5;

/// The most ops one push carries (the server's limit, R-3.9.3).
pub const MAX_OPS_PER_PUSH: usize = 1000;

/// How the client runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncOptions {
    /// This device's id; local-only actors become `device:<id>` (R-3.4.27).
    pub device: DeviceId,
    /// This device's name in conflict callouts (`Sam's laptop`).
    pub device_label: String,
    /// Changes per pull request (1 to 1000).
    pub page_size: usize,
}

impl SyncOptions {
    /// Options for `device`, shown as `label`.
    #[must_use]
    pub fn new(device: DeviceId, label: impl Into<String>) -> Self {
        Self {
            device,
            device_label: label.into(),
            page_size: 500,
        }
    }
}

/// What the user sees about sync (R-3.4.26).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncStatus {
    /// No round has finished yet.
    Idle,
    /// A round is running.
    Syncing,
    /// Everything local is on the server, at this revision.
    Synced {
        /// The revision.
        rev: Rev,
    },
    /// The server cannot be reached; this many local changes wait.
    Offline {
        /// The pending ops.
        pending: usize,
    },
    /// The server no longer accepts this device's token (401): sign in again. The files and
    /// their edits are kept, and sync on signing in (R-3.4.26).
    SignedOut,
    /// The server refuses this vault to the token (403), or does not have it for it (404): the
    /// vault was removed or is no longer shared. The files are kept (R-3.4.26).
    AccessLost,
    /// The last round failed for another reason.
    Error {
        /// What failed.
        message: String,
    },
}

/// A file a pull merged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergedFile {
    /// The file.
    pub path: VaultPath,
    /// How many conflict callouts the merge wrote (0: merged cleanly).
    pub conflicts: usize,
    /// For a binary clash: where the losing version was kept.
    pub conflict_copy: Option<VaultPath>,
    /// Task fields a winner rule decided, with the losing values (R-3.4.6, E13).
    pub resolutions: Vec<FieldResolution>,
    /// Recurrence duplicates that were dropped, with their text (R-3.4.12, E13).
    pub dropped_duplicates: Vec<DroppedDuplicate>,
}

/// What one round did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncReport {
    /// The revision the vault is at now.
    pub rev: Rev,
    /// Files the pulls changed locally.
    pub updated: BTreeSet<VaultPath>,
    /// Files both sides changed, merged.
    pub merged: Vec<MergedFile>,
    /// Revisions this round committed.
    pub pushed: Vec<Rev>,
    /// Files left out of sync: not portable, or only on the server under an unusable path, or
    /// too large for the server (those also in `too_large`).
    pub skipped: Vec<String>,
    /// Local files left out because the server refused their content as too large (R-3.4.22).
    pub too_large: Vec<String>,
    /// Files a live session wrote whose push was refused for its co-authors (one has left the
    /// vault since) and went through without them, as the person's own change in its session
    /// (R-3.6.177; assumed 2026-12-23, not confirmed).
    pub uncredited: Vec<String>,
}

/// A runner's failed round ([`super::SyncRunner::rounds`]): its error, and what it did for
/// everyone else when only local agents' own tokens were refused (R-3.4.36, R-3.4.22), handed
/// over with the error so it is always this round's report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoundFailure {
    /// Why the round failed.
    pub error: SyncError,
    /// The held round's report ([`SyncClient::held_report`]); `None` for any other failure.
    pub held: Option<Box<SyncReport>>,
}

/// Why a round failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SyncError {
    /// The server could not be reached or refused.
    #[error(transparent)]
    Transport(#[from] TransportError),
    /// The local vault failed.
    #[error(transparent)]
    Vault(#[from] VaultError),
    /// The sync state cannot be read or written.
    #[error(transparent)]
    State(#[from] StateError),
    /// A file kept changing, or pushes kept conflicting, for every attempt.
    #[error("`{0}` kept changing during sync; try again")]
    Busy(String),
    /// A write the server had to confirm changed nothing in the file, so nothing reached the
    /// server and it confirmed nothing (R-3.4.30).
    #[error(
        "the change to `{0}` changed nothing in the file, so the server had nothing to confirm"
    )]
    Unconfirmed(String),
    /// Another client syncs this vault right now and this one could not wait for it (R-3.4.21):
    /// in the browser, where a round cannot block its one thread.
    #[error("another client is syncing this vault; try again")]
    Locked,
    /// The server refused a write (a push or a blob upload, 403) to a vault this account or
    /// token can still read: a viewer's local edit. Not access lost, which a refused read
    /// says (R-3.4.26; assumed 2026-12-21, not confirmed; review question vault-core-sync#2).
    #[error(
        "this vault is read-only for this account or token; its local changes cannot be pushed"
    )]
    ReadOnly,
    /// The server refused a blob upload as past a quota of the account (403 `quota_exceeded`,
    /// R-3.8.21; the storage the vaults it owns take): the round stopped with nothing of it
    /// stored, the local changes wait, and the vault keeps its access and role. Said as the
    /// account's limit, never as read-only or access lost (R-3.6.169); the next round after
    /// space is freed goes on. Not retried with backoff: only freeing space helps.
    #[error(
        "the server refused the upload: it would pass a quota of the account that owns the vault (`{QUOTA_EXCEEDED}`); the local changes wait"
    )]
    Quota,
    /// A link's round (R-3.4.34) found files on both sides with different content and no base:
    /// merging them would keep both texts twice (R-3.4.10), so the pull wrote nothing. The
    /// files, in path order.
    #[error("{} file(s) differ between the folder and the server vault: {}", .0.len(), .0.join(", "))]
    Differ(Vec<String>),
}

/// Why a folder with files was not linked to a server vault that has files (§3.2a row 7 of
/// docs/proposals/app-sync.md; decision 2026-12-19-app-sync-sign-in-shared-with-the-cli-…).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LinkError {
    /// These files are on both sides with different content: with no common version, merging
    /// them would keep both texts twice (R-3.4.10), so nothing was linked and nothing written.
    #[error("{} file(s) differ between the folder and the server vault: {}", .0.len(), .0.join(", "))]
    Differ(Vec<String>),
    /// The check could not be made (the server, the lock or the storage failed); nothing was
    /// linked.
    #[error(transparent)]
    Unchecked(SyncError),
    /// The folder is linked, but its first round failed: a later round finishes it, with the
    /// same check for files that differ until one does.
    #[error("linked, but the first sync failed: {error}")]
    Round {
        /// Why the round failed.
        error: SyncError,
        /// Whether the round reached the server: a pull got the server's files, so the folder's
        /// bases are the server vault's (R-3.4.34 writes `remote.json` only then).
        reached: bool,
    },
}

/// Whether the server refused a push for what it states (422 `validation_failed`: its actor,
/// co-authors or session, R-3.9.14), committing nothing.
fn refused_as_stated(outcome: &Result<PushOutcome, TransportError>) -> bool {
    matches!(
        outcome,
        Err(TransportError::Server { status: 422, code }) if code == "validation_failed"
    )
}

/// The error of a refused write request (a push, a blob upload or the question which blobs it
/// needs): a refusal is [`SyncError::ReadOnly`], as the round's reads before it succeeded, and
/// one past a quota of the account [`SyncError::Quota`] (R-3.8.21, R-3.6.169).
pub(super) fn refused_write(e: TransportError) -> SyncError {
    match e {
        TransportError::Forbidden => SyncError::ReadOnly,
        e if e.is_quota_exceeded() => SyncError::Quota,
        e => SyncError::Transport(e),
    }
}

impl SyncError {
    /// Whether a round that failed this way is retried with backoff (R-3.4.26): the server
    /// could not be reached or answered 5xx or 429, a file or the pushes kept changing (busy),
    /// or the local storage failed. A refused token, missing access, a protocol error or any
    /// other refusal is not: retrying would only repeat it.
    #[must_use]
    pub fn is_retried(&self) -> bool {
        use crate::vault::FsError;
        match self {
            Self::Transport(e) => e.is_transient(),
            Self::Busy(_)
            | Self::Locked
            | Self::Vault(VaultError::Fs(FsError::Io { .. }))
            | Self::State(StateError::Fs(FsError::Io { .. })) => true,
            Self::Vault(_)
            | Self::State(_)
            | Self::Unconfirmed(_)
            | Self::ReadOnly
            | Self::Quota
            | Self::Differ(_) => false,
        }
    }
}

/// Whether `e` says the local filesystem cannot hold the path: a file where a folder is needed
/// or a folder where a file is (a file/folder clash between devices, E13), or a symbolic link
/// on the path, which the vault never follows (R-3.3.1).
fn is_clash(e: &SyncError) -> bool {
    matches!(
        e,
        SyncError::Vault(VaultError::Fs(crate::vault::FsError::Io { kind, .. }))
            if matches!(kind, std::io::ErrorKind::NotADirectory | std::io::ErrorKind::IsADirectory)
    ) || matches!(
        e,
        SyncError::Vault(VaultError::Fs(crate::vault::FsError::Symlink(_)))
    )
}

impl From<crate::vault::FsError> for SyncError {
    fn from(e: crate::vault::FsError) -> Self {
        Self::Vault(e.into())
    }
}

/// The local changes: ops against the bases and the content each put uploads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocalChanges {
    /// The ops, renames first, then deletes, then puts, each group in path order.
    pub ops: Vec<Op>,
    /// The content of every put, by hash: exactly what was hashed.
    pub contents: HashMap<BlobHash, Vec<u8>>,
    /// Files left out (not portable, ignored by name, or too large; those also in
    /// `too_large`).
    pub skipped: Vec<String>,
    /// Files left out because the server refused their content as too large.
    pub too_large: Vec<String>,
}

/// The remote side of a pull.
struct Remote {
    rev: Rev,
    manifest: Manifest,
    infos: HashMap<wire::VaultPath, RemoteInfo>,
    renames: Vec<(wire::VaultPath, wire::VaultPath)>,
    /// The head's files as the server lists them, not the log replayed on our bases: nothing
    /// recorded from a clash stands in for them.
    from_head: bool,
}

/// Who wrote a remote change, as the pull applies it.
#[derive(Debug, Clone)]
struct RemoteInfo {
    actor: Actor,
    label: String,
    at: Timestamp,
    /// The change's co-authors and live session (R-3.6.177), recorded with what it brings.
    credit: Coauthorship,
}

/// What a pulled change's writes record of its co-authors and live session (R-3.6.177): its
/// co-authors as people, and agents a merge took in (R-3.9.14), (a wire id history cannot hold
/// made into one it can, [`Actor::from_wire`]), and its session when it has the form of one. Nothing when the change
/// names neither, or names something no push could (an older or a compromised server).
fn received_credit(change: &wire::Change) -> Coauthorship {
    let coauthors = change.coauthors.iter().map(Actor::from_wire).collect();
    let session = change
        .session
        .clone()
        .filter(|s| crate::history::valid_session_id(s));
    Coauthorship::with_agents(Some(&Actor::from_wire(&change.actor)), coauthors, session)
        .unwrap_or_default()
}

/// Whether a file takes part in sync (R-3.4.22): the files the watcher records
/// (`is_watch_ignored`: not `.allmend/local/`, not hidden outside `.allmend/`, no backups).
#[must_use]
pub fn is_synced(path: &str) -> bool {
    !is_watch_ignored(path)
}

/// [`SyncClient::waiting`] for a vault no client syncs now (its server signed out, or no sign-in
/// on this device): the local changes against the saved bases; no server is asked. Each call
/// reads every synced file; a count that follows changes keeps a [`WaitingCount`] instead.
///
/// # Errors
/// The state or the files cannot be read.
pub fn waiting_changes(vault: &Vault) -> Result<usize, SyncError> {
    WaitingCount::new(vault.clone()).count()
}

/// The waiting count of a vault no client syncs now, counted again and again (each local change
/// while signed out): like a round, it keeps each file's stamp and hash, so a file whose stamp
/// is unchanged since the last count is not read and hashed again (R-3.4.22).
#[derive(Debug)]
pub struct WaitingCount {
    client: SyncClient,
}

impl WaitingCount {
    /// A count for `vault`.
    #[must_use]
    pub fn new(vault: Vault) -> Self {
        let device: DeviceId = "local"
            .parse()
            .unwrap_or_else(|_| unreachable!("a constant valid id"));
        let actor: wire::Actor = "device:local"
            .parse()
            .unwrap_or_else(|_| unreachable!("a constant valid actor"));
        // A transport that is never called: counting asks no server.
        let transport = super::MemoryServer::new().connect(actor, Some(device.clone()));
        Self {
            client: SyncClient::new(
                vault,
                Arc::new(transport),
                SyncOptions::new(device, "this device"),
            ),
        }
    }

    /// How many local changes wait now.
    ///
    /// # Errors
    /// The state or the files cannot be read.
    pub fn count(&self) -> Result<usize, SyncError> {
        self.client.waiting()
    }
}

/// What a round tells of its push as its batches go (R-3.4.34): the files pushed so far in the
/// round, and the files to push (those pushed plus those still waiting).
type PushProgress = Arc<dyn Fn(usize, usize) + Send + Sync>;

/// A round's push progress as it is told ([`SyncClient::with_push_progress`]): each count once,
/// and only when it changed.
struct ProgressTold<'a> {
    tell: Option<&'a (dyn Fn(usize, usize) + Send + Sync)>,
    /// The files pushed so far in the round.
    pushed: usize,
    /// The last counts told.
    last: Option<(usize, usize)>,
}

impl<'a> ProgressTold<'a> {
    fn new(tell: Option<&'a (dyn Fn(usize, usize) + Send + Sync)>) -> Self {
        Self {
            tell,
            pushed: 0,
            last: None,
        }
    }

    /// `waiting` files still to push after those pushed so far.
    fn waiting(&mut self, waiting: usize) {
        let counts = (self.pushed, self.pushed + waiting);
        if self.last == Some(counts) {
            return;
        }
        if let Some(tell) = self.tell {
            tell(counts.0, counts.1);
            self.last = Some(counts);
        }
    }

    /// A batch of `files` was committed, with `waiting` files behind it.
    fn committed(&mut self, files: usize, waiting: usize) {
        self.pushed += files;
        self.waiting(waiting);
    }

    /// The round pushed everything: once anything was told, it ends with all of it pushed (the
    /// files to push being fewer than told when some were left out on the way).
    fn finished(&mut self) {
        if self.last.is_some() {
            self.waiting(0);
        }
    }
}

/// The sync client of one vault.
pub struct SyncClient {
    vault: Vault,
    /// What the round runs on (R-3.4.28).
    pub(super) transport: Arc<dyn AsyncTransport>,
    /// The blocking transport the client was made with, for the runner's event stream; `None`
    /// for a client made on an async transport.
    blocking: Option<Arc<dyn SyncTransport>>,
    options: SyncOptions,
    /// Held for a whole round or confirmed write, across its awaits, so they never overlap.
    round: futures_util::lock::Mutex<()>,
    status: Mutex<SyncStatus>,
    /// Each synced file's hash as of the last scan, with the stamp it had then: a file whose
    /// settled stamp is unchanged is not read and hashed again (R-3.4.22).
    hashes: Mutex<HashMap<VaultPath, (Stamp, BlobHash)>>,
    /// Base contents written since the last saved pull: those that do not end up as bases are
    /// removed after the next one (R-3.4.21), also when the round that wrote them failed.
    written_bases: Mutex<BTreeSet<BlobHash>>,
    /// Contents the server refused as too large (R-3.4.22): puts of them are left out.
    too_large: Mutex<BTreeSet<BlobHash>>,
    /// Set by each pull that got the server's files: whether a link's round reached the server.
    pulled: std::sync::atomic::AtomicBool,
    /// What the last round did when it failed only because local agents' own tokens were refused
    /// (R-3.4.36): everyone else's changes went, so its files left out and merged are reported
    /// all the same (R-3.4.22). `None` after any other round.
    held_report: Mutex<Option<SyncReport>>,
    /// The files the current pull merged a local agent's own unpushed work into, with that
    /// agent, until the pull saves them into the sync state's `merged_agents` (R-3.4.36,
    /// R-3.9.14). Kept when a pull fails before it saves, for the next one to save.
    pub(super) merged_agents: Mutex<BTreeMap<wire::VaultPath, Vec<wire::Actor>>>,
    /// Told the push's progress in every round ([`SyncClient::with_push_progress`]).
    push_progress: Option<PushProgress>,
}

impl std::fmt::Debug for SyncClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncClient")
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl SyncClient {
    /// A client for `vault` over a blocking `transport` (native: the CLI, the desktop app, MCP).
    #[must_use]
    pub fn new(vault: Vault, transport: Arc<dyn SyncTransport>, options: SyncOptions) -> Self {
        let mut client =
            Self::new_async(vault, Arc::new(Blocking(Arc::clone(&transport))), options);
        client.blocking = Some(transport);
        client
    }

    /// A client for `vault` over an async `transport` (the browser's `fetch`); its rounds run
    /// with [`SyncClient::sync_async`].
    #[must_use]
    pub fn new_async(
        vault: Vault,
        transport: Arc<dyn AsyncTransport>,
        options: SyncOptions,
    ) -> Self {
        Self {
            vault,
            transport,
            blocking: None,
            options,
            round: futures_util::lock::Mutex::new(()),
            status: Mutex::new(SyncStatus::Idle),
            hashes: Mutex::new(HashMap::new()),
            written_bases: Mutex::new(BTreeSet::new()),
            too_large: Mutex::new(BTreeSet::new()),
            pulled: std::sync::atomic::AtomicBool::new(false),
            held_report: Mutex::new(None),
            merged_agents: Mutex::new(BTreeMap::new()),
            push_progress: None,
        }
    }

    /// The client, telling `progress` how each round's push goes (R-3.4.34: Upload's "Uploading
    /// N of M files"): `progress(pushed, to_push)` once the round has listed its changes, and
    /// again after each batch the server committed, the files pushed so far in the round and the
    /// files to push (pushed plus still waiting). The files to push can grow (a file edited
    /// during the round) or shrink (a file the server refused as too large), the files pushed
    /// never go back, and a round that pushed everything ends with the two equal. A round with
    /// nothing to push tells nothing. Called on the round's own thread, between its requests.
    #[must_use]
    pub fn with_push_progress(
        mut self,
        progress: impl Fn(usize, usize) + Send + Sync + 'static,
    ) -> Self {
        self.push_progress = Some(Arc::new(progress));
        self
    }

    /// The vault.
    #[must_use]
    pub fn vault(&self) -> &Vault {
        &self.vault
    }

    /// The blocking transport the client was made with ([`SyncClient::new`]); `None` for one
    /// made on an async transport.
    #[must_use]
    pub fn blocking_transport(&self) -> Option<&Arc<dyn SyncTransport>> {
        self.blocking.as_ref()
    }

    /// The current status (R-3.4.26).
    #[must_use]
    pub fn status(&self) -> SyncStatus {
        lock(&self.status).clone()
    }

    /// What the last round did if it failed only because a local agent's own token was refused
    /// (R-3.4.36): it pushed everyone else's changes and pulled, and its files left out as too
    /// large or unusable and its merges are reported from this (R-3.4.22), while the round's
    /// error says which agent waits. `None` when the last round ended any other way.
    #[must_use]
    pub fn held_report(&self) -> Option<SyncReport> {
        lock(&self.held_report).clone()
    }

    /// Holds the round lock, waiting for it: the client's own, so its rounds and confirmed
    /// writes never overlap, then the vault folder's sync lock, so no other client of the folder,
    /// in this process or another, syncs meanwhile (R-3.4.21). Released when the guard drops.
    ///
    /// # Errors
    /// The folder's lock cannot be taken ([`SyncError::Locked`] where it cannot be waited for).
    pub(super) async fn lock_round(&self) -> Result<impl Sized + '_, SyncError> {
        self.lock_round_if(true).await?.ok_or(SyncError::Locked)
    }

    /// [`SyncClient::lock_round`] without waiting for the folder's sync lock: `None` when
    /// another client holds it.
    async fn lock_round_if(&self, wait: bool) -> Result<Option<impl Sized + '_>, SyncError> {
        let own = self.round.lock().await;
        let Some(folder) = self.vault.fs().sync_lock(wait)? else {
            return Ok(None);
        };
        // What follows is one round or confirmed write: one trace on the server (R-3.4.28).
        self.transport.round_starts();
        Ok(Some((own, folder)))
    }

    fn set_status(&self, status: SyncStatus) {
        *lock(&self.status) = status;
    }

    /// The saved sync state.
    ///
    /// # Errors
    /// The state cannot be read.
    pub fn state(&self) -> Result<SyncState, SyncError> {
        Ok(SyncState::load(self.vault.fs().as_ref())?)
    }

    /// One round (R-3.4.23 to R-3.4.26): pull, then push the local changes. Rounds of one
    /// client never overlap. A transport failure leaves files and state as they were and sets
    /// the status to offline (with the pending count) or error.
    ///
    /// # Errors
    /// The round failed; the status says how.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn sync(&self) -> Result<SyncReport, SyncError> {
        super::block_on(self.sync_async())
    }

    /// [`SyncClient::sync`] as a future: the one implementation of a round, which `sync` runs
    /// on the calling thread and the browser awaits (docs/proposals/app-sync.md §4.3).
    ///
    /// # Errors
    /// The round failed; the status says how.
    pub async fn sync_async(&self) -> Result<SyncReport, SyncError> {
        let round = self.lock_round().await;
        let round = match round {
            Ok(round) => round,
            Err(e) => {
                // Another client syncing is no failure of this one: its status stays.
                if e != SyncError::Locked {
                    self.set_status(SyncStatus::Error {
                        message: e.to_string(),
                    });
                }
                return Err(e);
            }
        };
        let result = self.locked_round().await;
        drop(round);
        result
    }

    /// Links the folder to the client's server vault, the first time this device meets it with
    /// files on both sides (§3.2a row 7, R-3.4.34): when no file is on both sides with different
    /// content, the files equal on both sides become synced with that content as their base, and
    /// the files on one side only go to the other, in one round. Any sync state the folder still
    /// has (from a remote it no longer has, readable or not) is dropped first, and plays no part
    /// in the check: the server's files are the bases from now on. The state then says the link
    /// is unfinished until a round finishes, and every pull until then makes the same check
    /// again, so a file that came to differ meanwhile (another device's push, an edit while the
    /// first round failed) is refused, never merged against an empty base.
    ///
    /// # Errors
    /// [`LinkError::Differ`] with the files that differ, no vault file written on either side;
    /// [`LinkError::Unchecked`] when the check could not be made, nothing written;
    /// [`LinkError::Round`] when the folder is linked but the round failed, and whether it
    /// reached the server.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn link(&self) -> Result<SyncReport, LinkError> {
        super::block_on(self.link_async())
    }

    /// [`SyncClient::link`] as a future.
    ///
    /// # Errors
    /// As [`SyncClient::link`].
    pub async fn link_async(&self) -> Result<SyncReport, LinkError> {
        let round = self.lock_round().await.map_err(LinkError::Unchecked)?;
        let differ = self.differing().await.map_err(LinkError::Unchecked)?;
        if !differ.is_empty() {
            return Err(LinkError::Differ(differ));
        }
        let fs = self.vault.fs();
        super::remote::clear_state(fs.as_ref()).map_err(|e| LinkError::Unchecked(e.into()))?;
        let linking = SyncState {
            linking: true,
            ..SyncState::load(fs.as_ref()).map_err(|e| LinkError::Unchecked(e.into()))?
        };
        linking
            .save(fs.as_ref())
            .map_err(|e| LinkError::Unchecked(e.into()))?;
        lock(&self.hashes).clear();
        self.pulled
            .store(false, std::sync::atomic::Ordering::SeqCst);
        let result = self.locked_round().await;
        drop(round);
        // A Differ is the link's refusal only when no pull of the round got through: after one,
        // the round wrote the server's files and bases here (and may have pushed), so the folder
        // is linked and the Differ is that round's error.
        let reached = self.pulled.load(std::sync::atomic::Ordering::SeqCst);
        result.map_err(|e| match e {
            SyncError::Differ(paths) if !reached => LinkError::Differ(paths),
            error => LinkError::Round { error, reached },
        })
    }

    /// The synced files on both sides whose content differs, in path order: what a pull with no
    /// common version would merge against an empty base.
    async fn differing(&self) -> Result<Vec<String>, SyncError> {
        let (_, theirs) = self.transport.manifest(None).await?;
        // Against no bases and no clashes: the folder's old state, if any, is not this server's
        // and is dropped once the check passes, so it plays no part (and one that cannot be
        // read does not stop the link).
        let mine = self.scan(&Manifest::new(), Some(&BTreeMap::new()), false)?;
        let mut differ: Vec<String> = mine
            .ops
            .iter()
            .filter_map(|op| match op {
                Op::Put { path, hash, .. } => theirs
                    .get(path)
                    .filter(|h| h != hash)
                    .map(|_| path.to_string()),
                _ => None,
            })
            .collect();
        differ.sort();
        Ok(differ)
    }

    /// How many local changes wait to be pushed (R-3.4.22): the status's pending count, also
    /// for a vault that is signed out or has lost its access, which no round counts.
    ///
    /// # Errors
    /// The state or the files cannot be read.
    pub fn waiting(&self) -> Result<usize, SyncError> {
        let state = self.state()?;
        Ok(self.list_changes(&state.bases, false)?.ops.len())
    }

    /// One round unless another client of the vault folder is syncing (R-3.4.21): then
    /// `Ok(None)` at once, with the status as it was, as that client pushes this folder's edits
    /// too. The runner's rounds; [`SyncClient::sync`] waits instead.
    ///
    /// # Errors
    /// The round failed; the status says how.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn try_sync(&self) -> Result<Option<SyncReport>, SyncError> {
        super::block_on(self.try_sync_async())
    }

    /// [`SyncClient::try_sync`] as a future.
    ///
    /// # Errors
    /// The round failed; the status says how.
    pub async fn try_sync_async(&self) -> Result<Option<SyncReport>, SyncError> {
        self.try_round_async().await.map_err(|failed| failed.error)
    }

    /// [`SyncClient::try_sync`] with a failed round's held report ([`SyncClient::held_report`])
    /// taken under the round lock, so it is the report of this round and never of a later one
    /// that has already cleared it (the runner's rounds, R-3.4.36).
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn try_round(&self) -> Result<Option<SyncReport>, RoundFailure> {
        super::block_on(self.try_round_async())
    }

    async fn try_round_async(&self) -> Result<Option<SyncReport>, RoundFailure> {
        let round = self.lock_round_if(false).await;
        let round = match round {
            Ok(Some(round)) => round,
            Ok(None) => return Ok(None),
            Err(error) => {
                self.set_status(SyncStatus::Error {
                    message: error.to_string(),
                });
                return Err(RoundFailure { error, held: None });
            }
        };
        let result = self.locked_round().await;
        let held = result
            .is_err()
            .then(|| self.held_report().map(Box::new))
            .flatten();
        drop(round);
        result
            .map(Some)
            .map_err(|error| RoundFailure { error, held })
    }

    /// A round under the round lock, with its status (R-3.4.26).
    async fn locked_round(&self) -> Result<SyncReport, SyncError> {
        self.set_status(SyncStatus::Syncing);
        let result = match self.round().await {
            // The server refused this member's writes (a viewer, R-2.2), so no round of a link
            // can ever finish: it ends with the pull that came before the refusal, which brought
            // the server's files (R-3.4.34). Otherwise a file of the folder's own that the server
            // gains later would refuse every pull for good (review open#1).
            Err(SyncError::ReadOnly) => self.end_link().and(Err(SyncError::ReadOnly)),
            result => result,
        };
        let status = match &result {
            Ok(report) => SyncStatus::Synced { rev: report.rev },
            Err(SyncError::Transport(e)) if e.is_transient() => {
                let pending = self
                    .state()
                    .and_then(|s| self.list_changes(&s.bases, false))
                    .map_or(0, |c| c.ops.len());
                SyncStatus::Offline { pending }
            }
            Err(SyncError::Transport(TransportError::Unauthorized)) => SyncStatus::SignedOut,
            Err(SyncError::Transport(TransportError::Forbidden)) => SyncStatus::AccessLost,
            Err(e) => SyncStatus::Error {
                message: e.to_string(),
            },
        };
        self.set_status(status);
        result
    }

    /// Ends a link's check (R-3.4.34), if one is on; the revision the state is at.
    fn end_link(&self) -> Result<Rev, SyncError> {
        let mut state = self.state()?;
        if state.linking {
            state.linking = false;
            state.save(self.vault.fs().as_ref())?;
        }
        Ok(state.rev)
    }

    async fn round(&self) -> Result<SyncReport, SyncError> {
        *lock(&self.held_report) = None;
        let mut report = SyncReport::default();
        self.learn_role().await?;
        self.pull(&mut report).await?;
        self.learn_members().await?;
        // Conflicts, missing blobs and refused paths use up attempts; a committed batch does
        // not while more ops wait behind it (a first sync of a large vault), nor does leaving
        // out a file the server refused as too large the first time it is refused in the round
        // (R-3.4.25, R-3.4.22).
        let mut attempts = 0;
        // The changes listed and not pushed yet. They are listed again only when the files or
        // the bases may have moved on (a conflict, a refusal, a pull that brought another
        // change, or the last batch pushed), so a round reads each changed file about twice
        // (to hash it, then to upload it with its batch), whatever the number of batches.
        let mut listed: Option<Vec<Op>> = None;
        // The paths the server refused as too large in this round: refused again (a file that
        // keeps changing while it is too large), it uses up an attempt.
        let mut refused_paths: BTreeSet<String> = BTreeSet::new();
        // The actors whose push this round refused for a local agent's own token (R-3.4.36),
        // and the last refusal: their changes wait, everyone else's are pushed, and the round
        // then fails with that refusal. Never pushed as the device's instead.
        let mut held: Vec<wire::PushedBy> = Vec::new();
        let mut held_refusal: Option<TransportError> = None;
        let mut progress = ProgressTold::new(self.push_progress.as_deref());
        while attempts < ATTEMPTS {
            let state = self.state()?;
            let (ops, actors) = self.next_changes(&state, listed.take(), &held, &mut report)?;
            if ops.is_empty() {
                self.clear_change_id()?;
                if let Some(refusal) = held_refusal {
                    return Err(self.hold(report, state.rev, refusal));
                }
                // A link's round has finished: from now on every file has its base.
                report.rev = self.end_link()?;
                progress.finished();
                return Ok(report);
            }
            progress.waiting(ops.len());
            let (mut batch, actors) = super::attribution::group_by_actor(ops, actors);
            // One push states one actor, and for a live session's writes one set of co-authors
            // and one session (R-3.9.14, R-3.6.177).
            let by = actors.first().cloned().unwrap_or_default();
            let rest = batch.split_off(
                fitting_ops(&batch, &by).min(super::attribution::same_actor_run(&actors)),
            );
            let more = !rest.is_empty();
            // A put whose file changed since it was listed is left out; the listing after the
            // last batch finds it again.
            let contents = self.read_contents(&mut batch)?;
            if batch.is_empty() {
                attempts += 1;
                continue;
            }
            let mut rest = rest;
            if !self.upload(&batch, &contents).await?.is_empty() {
                batch.append(&mut rest);
                let (left, again) = self.leave_out_refused(batch, &mut refused_paths, &mut report);
                if again {
                    attempts += 1;
                }
                // Listed again once nothing else waits, to see each file as it is now.
                listed = (!left.is_empty()).then_some(left);
                continue;
            }
            // The state as the listing left it (a merged file's note moved or forgotten,
            // R-3.4.36), so saving the change id never puts back what it changed.
            let change_id = self.change_id_for(&self.state()?, &batch)?;
            let pushed = self.push_credited(&batch, &change_id, &by, &mut report.uncredited);
            let outcome = match pushed.await {
                // A path the server cannot hold, because of a change since our pull (R-3.9.5):
                // the pull brings that change, and the next listing leaves the path out. With
                // nothing new, the refusal stands.
                Err(TransportError::Server { status: 422, code }) if code == "invalid_path" => {
                    attempts += 1;
                    self.clear_change_id()?;
                    let before = self.state()?.rev;
                    self.pull(&mut report).await?;
                    if self.state()?.rev == before {
                        return Err(SyncError::Transport(TransportError::Server {
                            status: 422,
                            code,
                        }));
                    }
                    continue;
                }
                // The server refused this agent's own token, or it could not be read here
                // (R-3.4.36): nothing was committed. Its changes wait, marked by the refusal;
                // the rest of the listing goes on, and the next listing leaves the agent out.
                Err(refusal) if refusal.is_agent_token_refused() => {
                    self.clear_change_id()?;
                    held.push(by);
                    held_refusal = Some(refusal);
                    listed = (!rest.is_empty()).then_some(rest);
                    continue;
                }
                outcome => outcome.map_err(refused_write)?,
            };
            match outcome {
                PushOutcome::Committed(rev) => {
                    // A batch with more behind it is progress; a push of everything that still
                    // leaves changes (a file edited during the round) is an attempt.
                    if !more {
                        attempts += 1;
                    }
                    report.pushed.push(rev);
                    progress.committed(batch.len(), rest.len());
                    self.committed(&batch)?;
                    self.pull(&mut report).await?;
                    // Only our own change came: the rest of the listing still holds.
                    if more && self.state()?.rev == rev {
                        listed = Some(rest);
                    }
                }
                PushOutcome::Conflict(_) => {
                    attempts += 1;
                    self.after_conflict(&mut report).await?;
                }
                PushOutcome::BlobsMissing(missing) => {
                    attempts += 1;
                    // A blob refused as too large here is left out by the next listing.
                    for hash in missing {
                        if let Some(content) = contents.get(&hash) {
                            self.put_blob(&hash, content).await?;
                        }
                    }
                }
            }
        }
        Err(SyncError::Busy("push".into()))
    }

    /// A round whose only changes left wait for local agents whose own token the server refused
    /// (R-3.4.36): a link's check stays on for them, and what the round did for everyone else, at
    /// `rev`, is kept for the caller to report. The round's error.
    fn hold(&self, mut report: SyncReport, rev: Rev, refusal: TransportError) -> SyncError {
        report.rev = rev;
        *lock(&self.held_report) = Some(report);
        SyncError::Transport(refusal)
    }

    /// [`AsyncTransport::push_by`] of `ops` stated `by`; when the server refuses the push for
    /// what it states (422 `validation_failed`) and it names co-authors, once more with only
    /// those the server still lists as members, and if that is refused too (or nobody is left,
    /// or the list can't be had), once more without them: a co-author who has left the vault
    /// since the session would otherwise block this device's changes for good, as every round
    /// states the same (R-3.6.177; assumed 2026-12-23, not confirmed). The member cache can't
    /// tell, as it never holds an account id (R-3.1.82), so the list is asked only then and
    /// kept nowhere. The paths of a push committed without its co-authors are added to
    /// `uncredited`.
    pub(super) async fn push_credited(
        &self,
        ops: &[Op],
        change_id: &str,
        by: &wire::PushedBy,
        uncredited: &mut Vec<String>,
    ) -> Result<PushOutcome, TransportError> {
        let outcome = self.transport.push_by(ops, change_id, by).await;
        if !refused_as_stated(&outcome) || by.coauthors.is_empty() {
            return outcome;
        }
        if let Ok(Some(people)) = self.transport.member_people().await {
            // An agent co-author (a merge's, R-3.4.36) is no member and stays.
            let members: Vec<wire::Actor> = by
                .coauthors
                .iter()
                .filter(|c| c.kind() == wire::ActorKind::Agent || people.contains(c))
                .cloned()
                .collect();
            if !members.is_empty() && members.len() < by.coauthors.len() {
                let fewer = wire::PushedBy {
                    coauthors: members,
                    ..by.clone()
                };
                let outcome = self.transport.push_by(ops, change_id, &fewer).await;
                if !refused_as_stated(&outcome) {
                    return outcome;
                }
            }
        }
        let alone = wire::PushedBy {
            coauthors: Vec::new(),
            ..by.clone()
        };
        let outcome = self.transport.push_by(ops, change_id, &alone).await;
        if matches!(outcome, Ok(PushOutcome::Committed(_))) {
            uncredited.extend(ops.iter().map(|op| op_path(op).to_string()));
        }
        outcome
    }

    /// The changes a round's next push takes them from: those `listed` and not pushed yet, else
    /// the local changes listed anew; each with the actor it is pushed as, an agent's own work
    /// as that agent and the rest as the caller (R-3.9.14), without the changes of the `held`
    /// actors, whose own token the round's push refused (R-3.4.36).
    fn next_changes(
        &self,
        state: &SyncState,
        listed: Option<Vec<Op>>,
        held: &[wire::PushedBy],
        report: &mut SyncReport,
    ) -> Result<(Vec<Op>, Vec<wire::PushedBy>), SyncError> {
        let mut merged = state.merged_agents.clone();
        let ops = if let Some(ops) = listed {
            ops
        } else {
            let changes = self.list_changes(&state.bases, false)?;
            note_left_out(report, &changes);
            // A merged file with no local change left carries nothing of its agent any more.
            let left_out: Vec<String> = changes
                .skipped
                .iter()
                .chain(&changes.too_large)
                .cloned()
                .collect();
            // A merged file renamed since keeps its note at its new path (R-3.4.36).
            let moved = self.follow_renames(&merged, &changes.ops)?;
            let still = super::attribution::still_merged(&moved, &changes.ops, &left_out);
            if still != merged {
                let mut saved = state.clone();
                saved.merged_agents = still.clone();
                saved.save(self.vault.fs().as_ref())?;
                merged = still;
            }
            changes.ops
        };
        let actors = self.pushed_by(&ops, &merged)?;
        Ok(super::attribution::hold_back(ops, actors, held))
    }

    /// After a push refused as out of date: someone else changed those files, so their versions
    /// are pulled and merged, and the push is tried again. If the log has nothing new, our bases
    /// are wrong: the pull starts from the head's files (R-3.4.23).
    async fn after_conflict(&self, report: &mut SyncReport) -> Result<(), SyncError> {
        self.clear_change_id()?;
        let before = self.state()?.rev;
        self.pull(report).await?;
        if self.state()?.rev == before {
            self.pull_from_head(report).await?;
        }
        Ok(())
    }

    /// `ops` without the puts the server refused as too large, which are reported; and whether
    /// one of their paths was refused before in this round (`refused_paths`): a file that keeps
    /// changing while it is too large, which uses up an attempt (R-3.4.22, R-3.4.25).
    fn leave_out_refused(
        &self,
        ops: Vec<Op>,
        refused_paths: &mut BTreeSet<String>,
        report: &mut SyncReport,
    ) -> (Vec<Op>, bool) {
        let mut kept = LocalChanges {
            ops,
            ..LocalChanges::default()
        };
        self.leave_out_too_large(&mut kept);
        note_left_out(report, &kept);
        let mut again = false;
        for path in kept.too_large {
            again |= !refused_paths.insert(path);
        }
        (kept.ops, again)
    }

    /// The client change id to push `ops` with: the saved one if it was saved for exactly these
    /// ops (a push whose answer was lost), else a new one, saved first (R-3.4.25).
    pub(super) fn change_id_for(&self, state: &SyncState, ops: &[Op]) -> Result<String, SyncError> {
        let ops_hash = BlobHash::of(&serde_json::to_vec(ops).unwrap_or_default());
        if let Some(p) = &state.pending_push
            && p.ops_hash == ops_hash
        {
            return Ok(p.change_id.clone());
        }
        let id = self.new_change_id();
        let mut saved = state.clone();
        saved.pending_push = Some(PendingPush {
            change_id: id.clone(),
            ops_hash,
        });
        saved.save(self.vault.fs().as_ref())?;
        Ok(id)
    }

    pub(super) fn clear_change_id(&self) -> Result<(), SyncError> {
        let mut state = self.state()?;
        if state.pending_push.take().is_some() {
            state.save(self.vault.fs().as_ref())?;
        }
        Ok(())
    }

    /// A new client change id: up to 64 characters of the device id (characters outside
    /// `A-Z a-z 0-9 . _ : -` replaced by `-`), then 32 random hex digits (R-3.4.25).
    fn new_change_id(&self) -> String {
        let a = self.vault.id_gen().next_u64();
        let b = self.vault.id_gen().next_u64();
        let device: String = self
            .options
            .device
            .as_str()
            .chars()
            .take(64)
            .map(|c| {
                if c.is_ascii_alphanumeric() || ".:_-".contains(c) {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        format!("{device}-{a:016x}{b:016x}")
    }

    /// Uploads the blobs of the puts in `ops` the server does not have (R-3.4.25), from
    /// `contents`; the hashes the server refused as too large ([`SyncClient::put_blob`]).
    pub(super) async fn upload(
        &self,
        ops: &[Op],
        contents: &HashMap<BlobHash, Vec<u8>>,
    ) -> Result<Vec<BlobHash>, SyncError> {
        let mut hashes: Vec<BlobHash> = ops
            .iter()
            .filter_map(|op| match op {
                Op::Put { hash, .. } => Some(*hash),
                _ => None,
            })
            .collect();
        hashes.sort();
        hashes.dedup();
        let mut refused = Vec::new();
        for chunk in hashes.chunks(1000) {
            for hash in self
                .transport
                .missing_blobs(chunk)
                .await
                .map_err(refused_write)?
            {
                if let Some(content) = contents.get(&hash)
                    && !self.put_blob(&hash, content).await?
                {
                    refused.push(hash);
                }
            }
        }
        Ok(refused)
    }

    /// The content of each put in `ops`, read again now that its batch is pushed; a put whose
    /// file no longer has the listed content (edited or removed since) is left out of `ops`.
    pub(super) fn read_contents(
        &self,
        ops: &mut Vec<Op>,
    ) -> Result<HashMap<BlobHash, Vec<u8>>, SyncError> {
        let fs = self.vault.fs();
        let mut contents = HashMap::new();
        let mut kept = Vec::with_capacity(ops.len());
        for op in ops.drain(..) {
            if let Op::Put { path, hash, .. } = &op {
                let bytes = match path.to_portable() {
                    Some(local) => fs.read(&local)?,
                    None => None,
                };
                match bytes {
                    Some(bytes) if BlobHash::of(&bytes) == *hash => {
                        contents.insert(*hash, bytes);
                    }
                    _ => continue,
                }
            }
            kept.push(op);
        }
        *ops = kept;
        Ok(contents)
    }

    /// Uploads one blob; `false` when the server refused it as too large (413, R-3.9.2): its
    /// content is then left out of every later push of this client and reported, so one file
    /// never stops the rest from syncing (R-3.4.22).
    pub(super) async fn put_blob(
        &self,
        hash: &BlobHash,
        content: &[u8],
    ) -> Result<bool, SyncError> {
        match self.transport.put_blob(hash, content).await {
            Ok(()) => Ok(true),
            Err(TransportError::Server { status: 413, .. }) => {
                lock(&self.too_large).insert(*hash);
                Ok(false)
            }
            Err(e) => Err(refused_write(e)),
        }
    }

    /// The local changes against `bases` (R-3.4.22): new files are puts with no base, changed
    /// files puts with their base, missing files deletes; a delete and a new file with the same
    /// content are a rename.
    ///
    /// # Errors
    /// Storage errors.
    pub fn local_changes(&self, bases: &Manifest) -> Result<LocalChanges, SyncError> {
        self.list_changes(bases, true)
    }

    /// [`SyncClient::local_changes`], with the puts' contents only when `keep_contents`: a
    /// round reads them batch by batch instead, so it never holds every changed file at once.
    pub(super) fn list_changes(
        &self,
        bases: &Manifest,
        keep_contents: bool,
    ) -> Result<LocalChanges, SyncError> {
        self.scan(bases, None, keep_contents)
    }

    /// [`SyncClient::list_changes`] with the paths skipped for a clash `clashed`, or the saved
    /// state's when `None` (read only when a change creates a path).
    fn scan(
        &self,
        bases: &Manifest,
        clashed: Option<&BTreeMap<wire::VaultPath, Option<BlobHash>>>,
        keep_contents: bool,
    ) -> Result<LocalChanges, SyncError> {
        let fs = self.vault.fs();
        let listing = fs.list()?;
        let mut out = LocalChanges {
            skipped: listing.skipped.iter().map(|s| s.path.clone()).collect(),
            ..LocalChanges::default()
        };
        let synced: Vec<&VaultPath> = listing
            .files
            .iter()
            .filter(|p| is_synced(p.as_str()))
            .collect();
        // Files that differ only in letter case cannot all be on the server (R-3.1.3): the one
        // already synced keeps syncing, the new ones are reported and left out (R-3.4.22), so
        // they never block the rest of the push.
        let mut colliding: BTreeSet<&VaultPath> = BTreeSet::new();
        for group in crate::paths::find_case_collisions(synced.iter().copied()) {
            for path in group {
                if bases.get(&wire::VaultPath::from_portable(&path)).is_none()
                    && let Some(p) = synced.iter().copied().find(|p| **p == path)
                {
                    colliding.insert(p);
                }
            }
        }
        let local = self.hash_local(&synced, &colliding, bases, keep_contents, &mut out)?;
        let mut deleted: Vec<(wire::VaultPath, BlobHash)> = Vec::new();
        for (path, base) in bases.iter() {
            if !local.contains_key(path)
                && path.to_portable().is_some_and(|p| is_synced(p.as_str()))
            {
                deleted.push((path.clone(), *base));
            }
        }
        let mut created: Vec<(wire::VaultPath, BlobHash)> = Vec::new();
        let mut puts = Vec::new();
        for (path, hash) in local {
            match bases.get(&path) {
                Some(base) if base == hash => {}
                Some(base) => {
                    puts.push(Op::Put {
                        path,
                        hash,
                        base_hash: Some(base),
                    });
                }
                None => created.push((path, hash)),
            }
        }
        let mut renames = Vec::new();
        let mut removals = Vec::new();
        for (from, base) in deleted {
            if let Some(i) = created.iter().position(|(_, h)| *h == base) {
                let (to, _) = created.remove(i);
                renames.push(Op::Rename {
                    from,
                    to,
                    base_hash: base,
                });
            } else {
                removals.push(Op::Delete {
                    path: from,
                    base_hash: base,
                });
            }
        }
        for (path, hash) in created {
            puts.push(Op::Put {
                path,
                hash,
                base_hash: None,
            });
        }
        puts.sort_by(|a, b| op_path(a).cmp(op_path(b)));
        out.ops = renames.into_iter().chain(removals).chain(puts).collect();
        self.leave_out_too_large(&mut out);
        self.leave_out_unholdable(bases, clashed, &mut out)?;
        // Contents only for what is pushed.
        let wanted: BTreeSet<BlobHash> = out
            .ops
            .iter()
            .filter_map(|op| match op {
                Op::Put { hash, .. } => Some(*hash),
                _ => None,
            })
            .collect();
        out.contents.retain(|h, _| wanted.contains(h));
        Ok(out)
    }

    /// Leaves out, and reports, the puts of contents the server refused as too large
    /// (R-3.4.22). The file keeps its base, so it is never pushed as a delete.
    fn leave_out_too_large(&self, out: &mut LocalChanges) {
        let refused = lock(&self.too_large);
        if refused.is_empty() {
            return;
        }
        out.ops.retain(|op| match op {
            Op::Put { path, hash, .. } if refused.contains(hash) => {
                let path = path.to_string();
                if !out.skipped.contains(&path) {
                    out.skipped.push(path.clone());
                }
                out.too_large.push(path);
                false
            }
            _ => true,
        });
    }

    /// Leaves out, and reports, the new paths the server would refuse (R-3.9.5, R-3.4.22): a
    /// file where the server has a folder or under a path that is a file there, checked
    /// against the bases with the server's version of each path skipped for a clash, so one
    /// such file never blocks the rest of the push (E13).
    fn leave_out_unholdable(
        &self,
        bases: &Manifest,
        clashed: Option<&BTreeMap<wire::VaultPath, Option<BlobHash>>>,
        out: &mut LocalChanges,
    ) -> Result<(), SyncError> {
        let creates = |op: &Op| {
            matches!(
                op,
                Op::Put {
                    base_hash: None,
                    ..
                } | Op::Rename { .. }
            )
        };
        if !out.ops.iter().any(creates) {
            return Ok(());
        }
        let clashed = match clashed {
            Some(clashed) => clashed.clone(),
            None => self.state()?.clashed,
        };
        let mut result = bases.clone();
        if result.apply(&out.ops).is_err() {
            return Ok(());
        }
        let touched: BTreeSet<&wire::VaultPath> = out
            .ops
            .iter()
            .flat_map(|op| match op {
                Op::Rename { from, to, .. } => [Some(from), Some(to)],
                Op::Put { path, .. } | Op::Delete { path, .. } => [Some(path), None],
            })
            .flatten()
            .collect();
        for (path, theirs) in &clashed {
            if !touched.contains(path) {
                result.set(path, *theirs);
            }
        }
        let refused: BTreeSet<String> = wire::invalid_new_paths(&result, &out.ops)
            .into_iter()
            .map(|bad| bad.path)
            .collect();
        if refused.is_empty() {
            return Ok(());
        }
        out.ops
            .retain(|op| !creates(op) || !refused.contains(op_path(op).as_str()));
        for path in refused {
            if !out.skipped.contains(&path) {
                out.skipped.push(path);
            }
        }
        Ok(())
    }

    /// The synced files' hashes, read file by file; with `keep_contents`, the content of what
    /// changed is kept (in `out`). Case twins are reported in `out` and left out.
    fn hash_local(
        &self,
        synced: &[&VaultPath],
        colliding: &BTreeSet<&VaultPath>,
        bases: &Manifest,
        keep_contents: bool,
        out: &mut LocalChanges,
    ) -> Result<BTreeMap<wire::VaultPath, BlobHash>, SyncError> {
        let fs = self.vault.fs();
        // Hashed file by file; only the content of what changed is kept, if any. A file whose
        // settled stamp is the one it had when it last hashed to its base is not read again.
        let known = std::mem::take(&mut *lock(&self.hashes));
        let mut seen: HashMap<VaultPath, (Stamp, BlobHash)> = HashMap::new();
        let mut local: BTreeMap<wire::VaultPath, BlobHash> = BTreeMap::new();
        for path in synced.iter().copied() {
            if colliding.contains(path) {
                out.skipped.push(path.to_string());
                continue;
            }
            let wire_path = wire::VaultPath::from_portable(path);
            // A stamp that could not be taken only means the file is read, and so does one
            // without a status-change time or file identity, which a same-size rewrite under the
            // old modification time would keep.
            let stamp = fs.stamp(path).ok().flatten().filter(Stamp::shows_rewrites);
            let cached = stamp
                .zip(known.get(path))
                .filter(|(now, (then, hash))| now == then && bases.get(&wire_path) == Some(*hash))
                .map(|(now, (_, hash))| (now, *hash));
            if let Some((now, hash)) = cached {
                seen.insert(path.clone(), (now, hash));
                local.insert(wire_path, hash);
                continue;
            }
            if let Some(bytes) = fs.read(path)? {
                let hash = BlobHash::of(&bytes);
                if keep_contents && bases.get(&wire_path) != Some(hash) {
                    out.contents.insert(hash, bytes);
                }
                if let Some(now) = stamp {
                    seen.insert(path.clone(), (now, hash));
                }
                local.insert(wire_path, hash);
            }
        }
        *lock(&self.hashes) = seen;
        Ok(local)
    }

    /// Reads the changes after `state.rev` up to the head and replays them on the bases; when
    /// the log does not continue the bases, takes the head's files instead (no renames then).
    async fn fetch_remote(&self, state: &SyncState) -> Result<Remote, SyncError> {
        let mut remote = Remote {
            rev: state.rev,
            manifest: state.bases.clone(),
            infos: HashMap::new(),
            renames: Vec::new(),
            from_head: false,
        };
        loop {
            let page = self
                .transport
                .changes(remote.rev, self.options.page_size.clamp(1, 1000))
                .await?;
            // A head behind the last revision pulled: the server was restored from a backup,
            // and the revisions after its head will be other changes than ours (R-3.4.23).
            if page.head < remote.rev {
                return self.take_head(remote).await;
            }
            for change in &page.changes {
                if Some(change.rev) != remote.rev.next()
                    || remote.manifest.apply(&change.ops).is_err()
                {
                    // The log does not continue our bases (the server was restored, or our
                    // state is stale): take the head's files as they are.
                    return self.take_head(remote).await;
                }
                remote.rev = change.rev;
                let info = RemoteInfo {
                    actor: Actor::from_wire(&change.actor),
                    label: change.actor.to_string(),
                    at: change.timestamp,
                    credit: received_credit(change),
                };
                for op in &change.ops {
                    match op {
                        Op::Put { path, .. } | Op::Delete { path, .. } => {
                            remote.infos.insert(path.clone(), info.clone());
                        }
                        Op::Rename { from, to, .. } => {
                            remote.infos.insert(from.clone(), info.clone());
                            remote.infos.insert(to.clone(), info.clone());
                            remote.renames.push((from.clone(), to.clone()));
                        }
                    }
                }
            }
            if page.changes.is_empty() || remote.rev >= page.head {
                return Ok(remote);
            }
        }
    }

    /// `remote` with the head's files as they are, in place of the log (R-3.4.23).
    async fn take_head(&self, mut remote: Remote) -> Result<Remote, SyncError> {
        let (head, files) = self.transport.manifest(None).await?;
        remote.rev = head;
        remote.manifest = files;
        remote.renames.clear();
        remote.from_head = true;
        Ok(remote)
    }

    /// Asks the server for the caller's role and keeps it in the sync state, for the open's
    /// `AGENTS.md` refresh to skip a write a viewer's device would make (R-3.3.72). A server
    /// that can't be reached fails the round, as the pull would; any other refusal (an agent
    /// token, which the route doesn't take) or an answer without a known role leaves the stored
    /// role as the server last reported it: the role only saves the device a refused write,
    /// and the pull reports a real refusal itself.
    async fn learn_role(&self) -> Result<(), SyncError> {
        let role = match self.transport.role().await {
            Ok(Some(role)) => role,
            Err(e) if e.is_transient() => return Err(e.into()),
            Ok(None) | Err(_) => return Ok(()),
        };
        let mut state = self.state()?;
        if state.role != Some(role) {
            state.role = Some(role);
            state.save(self.vault.fs().as_ref())?;
        }
        Ok(())
    }

    /// Replaces the device's member cache from the server's list (R-3.1.82) when it is missing,
    /// can't be read or was replaced [`MEMBERS_REFRESH`] ago or longer, in a vault with a remote
    /// (a link's first round writes its remote only after it got through). Asked after the pull,
    /// so a server out of reach fails the round there first. The cache only names the people
    /// tasks can be assigned to: a server that refuses the list (an agent token) or can't give it
    /// leaves the cache as it is, and the round goes on.
    async fn learn_members(&self) -> Result<(), SyncError> {
        let fs = self.vault.fs().as_ref();
        if !matches!(super::Remote::load(fs), Ok(Some(_))) {
            return Ok(());
        }
        let path = VaultPath::new(MEMBERS_CACHE_PATH)
            .unwrap_or_else(|_| unreachable!("a constant valid path"));
        let now = self.vault.clock().now();
        let text = fs.read(&path)?.and_then(|b| String::from_utf8(b).ok());
        let fresh = read_members(text.as_deref())
            .as_of
            .and_then(|at| at.parse::<Timestamp>().ok())
            .is_some_and(|at| at <= now && now.duration_since(at) < MEMBERS_REFRESH);
        if fresh {
            return Ok(());
        }
        let Ok(Some(listed)) = self.transport.members().await else {
            return Ok(());
        };
        let file = MembersFile::from_server(
            listed
                .iter()
                .map(|m| (m.handle.as_str(), m.role.map(MemberRole::as_str))),
            &now.to_string(),
        );
        fs.write_atomic(&path, file.to_text().as_bytes())?;
        Ok(())
    }

    /// Pulls up to the head and brings the local files to it (R-3.4.23, R-3.4.24).
    pub(super) async fn pull(&self, report: &mut SyncReport) -> Result<(), SyncError> {
        let state = self.state()?;
        let remote = self.fetch_remote(&state).await?;
        self.apply_remote(state, remote, report).await?;
        self.pulled.store(true, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }

    /// Takes the head's files as the remote side, whatever the log says (R-3.4.23).
    pub(super) async fn pull_from_head(&self, report: &mut SyncReport) -> Result<(), SyncError> {
        let state = self.state()?;
        let remote = self
            .take_head(Remote {
                rev: state.rev,
                manifest: Manifest::new(),
                infos: HashMap::new(),
                renames: Vec::new(),
                from_head: true,
            })
            .await?;
        self.apply_remote(state, remote, report).await?;
        self.pulled.store(true, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }

    async fn apply_remote(
        &self,
        state: SyncState,
        remote: Remote,
        report: &mut SyncReport,
    ) -> Result<(), SyncError> {
        let old = state.bases.clone();
        let Remote {
            rev,
            manifest,
            infos: remote,
            renames,
            from_head,
        } = remote;
        // A path skipped for a clash before is tried again with the server's version of it,
        // unless a change since has touched it (R-3.4.22), or the head's files are taken as
        // they are.
        let mut manifest = manifest;
        for (path, theirs) in state.clashed.iter().filter(|_| !from_head) {
            if !remote.contains_key(path) && manifest.get(path) == old.get(path) {
                manifest.set(path, *theirs);
            }
        }
        if state.linking {
            let differ = self.differing_unbased(&old, &manifest)?;
            if !differ.is_empty() {
                return Err(SyncError::Differ(differ));
            }
        }
        if rev == state.rev && manifest == old {
            self.sweep_bases(&old, &manifest)?;
            report.rev = rev;
            return Ok(());
        }
        let mut clashes: Vec<(wire::VaultPath, Option<BlobHash>, Option<BlobHash>)> = Vec::new();
        let mut view = old.clone();
        for (from, to) in &renames {
            self.rename_locally(&mut view, from, to, &remote, report)?;
        }
        let paths: BTreeSet<wire::VaultPath> = view
            .iter()
            .map(|(p, _)| p.clone())
            .chain(manifest.iter().map(|(p, _)| p.clone()))
            .collect();
        for path in paths {
            let (base, theirs) = (view.get(&path), manifest.get(&path));
            if base == theirs {
                continue;
            }
            let Some(local_path) = path.to_portable().filter(|p| is_synced(p.as_str())) else {
                report.skipped.push(path.to_string());
                continue;
            };
            let info = remote.get(&path).cloned().unwrap_or_else(|| RemoteInfo {
                actor: Actor::System,
                label: "server".into(),
                at: self.vault.clock().now(),
                credit: Coauthorship::default(),
            });
            match self
                .reconcile(&local_path, base, theirs, &info, report)
                .await
            {
                Ok(()) => {}
                // A path this filesystem cannot hold (a file where the remote has a folder, or
                // the reverse) is reported and left out, like an unusable name, so the rest of
                // the round goes on; its base stays as it was, so it is never pushed as a delete.
                // Deleted there, and a folder stands here: the file is gone on both sides.
                Err(e) if theirs.is_none() && is_clash(&e) => {}
                Err(e) if is_clash(&e) => {
                    if !report.skipped.contains(&path.to_string()) {
                        report.skipped.push(path.to_string());
                    }
                    clashes.push((path, base, theirs));
                }
                Err(e) => return Err(e),
            }
        }
        for (path, base, _) in &clashes {
            manifest.set(path, *base);
        }
        let mut saved = state;
        saved.clashed = clashes
            .into_iter()
            .map(|(path, _, theirs)| (path, theirs))
            .collect();
        // Base contents for the new bases; old ones nobody refers to are removed. The old bases
        // have theirs already (R-3.4.21), so only new hashes are checked, without reading them.
        let had: BTreeSet<BlobHash> = old.iter().map(|(_, h)| *h).collect();
        for (path, hash) in manifest.iter() {
            if !had.contains(hash) && !self.vault.fs().exists(&base_blob_path(hash))? {
                self.store_base(hash, path).await?;
            }
        }
        self.sweep_bases(&old, &manifest)?;
        saved.rev = rev;
        saved.bases = manifest;
        for (path, agents) in lock(&self.merged_agents).iter() {
            let named = saved.merged_agents.entry(path.clone()).or_default();
            for agent in agents {
                if !named.contains(agent) {
                    named.push(agent.clone());
                }
            }
        }
        saved.save(self.vault.fs().as_ref())?;
        lock(&self.merged_agents).clear();
        report.rev = rev;
        Ok(())
    }

    /// The synced paths the server has (`theirs`) with no base (`bases`) whose local file differs
    /// from the server's version, in path order: what an unfinished link's pull refuses to merge
    /// against an empty base (R-3.4.34). Nothing is written.
    fn differing_unbased(
        &self,
        bases: &Manifest,
        theirs: &Manifest,
    ) -> Result<Vec<String>, SyncError> {
        let fs = self.vault.fs();
        let mut differ = Vec::new();
        for (path, hash) in theirs.iter() {
            if bases.get(path).is_some() {
                continue;
            }
            let Some(local) = path.to_portable().filter(|p| is_synced(p.as_str())) else {
                continue;
            };
            // A path this filesystem cannot hold is the pull's to report as a clash.
            let bytes = match fs.read(&local) {
                Ok(bytes) => bytes,
                Err(e) if is_clash(&e.clone().into()) => None,
                Err(e) => return Err(e.into()),
            };
            if bytes.is_some_and(|b| BlobHash::of(&b) != *hash) {
                differ.push(path.to_string());
            }
        }
        differ.sort();
        Ok(differ)
    }

    /// Follows a remote rename locally when the old path is there and the new one is free.
    /// Only between synced paths (R-3.4.22): a rename out of a path never synced would move this
    /// device's own file (`.git/config`) into the vault, and one into such a path would write
    /// content where sync never writes. Those are left to the per-path pass, which skips the
    /// path that is not synced.
    fn rename_locally(
        &self,
        view: &mut Manifest,
        from: &wire::VaultPath,
        to: &wire::VaultPath,
        remote: &HashMap<wire::VaultPath, RemoteInfo>,
        report: &mut SyncReport,
    ) -> Result<(), SyncError> {
        let synced = |p: &wire::VaultPath| p.to_portable().filter(|p| is_synced(p.as_str()));
        let (Some(local_from), Some(local_to)) = (synced(from), synced(to)) else {
            return Ok(());
        };
        let Some(base) = view.get(from) else {
            return Ok(());
        };
        let Some(current) = self.vault.read_bytes(&local_from)? else {
            return Ok(());
        };
        if self.vault.fs().read(&local_to)?.is_some() {
            return Ok(());
        }
        let (actor, credit) = remote.get(to).map_or_else(
            || (Actor::System, Coauthorship::default()),
            |info| (info.actor.clone(), info.credit.clone()),
        );
        let hash = ContentHash::of(&current);
        if let WriteOutcome::Written(_) =
            self.vault
                .rename_received(&local_from, &local_to, &hash, &actor, &credit)?
        {
            // In the view, the base moves with the file.
            let _ = view.apply(&[Op::Rename {
                from: from.clone(),
                to: to.clone(),
                base_hash: base,
            }]);
            report.updated.insert(local_from);
            report.updated.insert(local_to);
        }
        Ok(())
    }

    /// Brings one file from `base` to the remote version `theirs`, merging local edits
    /// (R-3.4.23, R-3.4.24, R-3.4.29). Re-decides when the file changes meanwhile.
    async fn reconcile(
        &self,
        path: &VaultPath,
        base: Option<BlobHash>,
        theirs: Option<BlobHash>,
        info: &RemoteInfo,
        report: &mut SyncReport,
    ) -> Result<(), SyncError> {
        for _ in 0..ATTEMPTS {
            let local = self.vault.read_bytes(path)?;
            let mine = local.as_deref().map(BlobHash::of);
            let expected = mine;
            if mine == theirs {
                return Ok(());
            }
            let remote_bytes = match theirs {
                Some(h) => Some(self.base_or_fetch(&h).await?),
                None => None,
            };
            let outcome = if mine == base || local.is_none() {
                // Unchanged here (take theirs), or deleted here but edited there (keep theirs).
                if mine.is_none() && theirs.is_none() {
                    return Ok(());
                }
                let change = match &remote_bytes {
                    Some(bytes) => NewContent::Bytes(bytes.clone()),
                    None => NewContent::Delete,
                };
                let outcome = self.vault.write_received(
                    path,
                    expected.as_ref(),
                    &change,
                    &info.actor,
                    &info.credit,
                )?;
                if let WriteOutcome::Written(_) = outcome {
                    report.updated.insert(path.clone());
                }
                outcome
            } else if let (Some(local), Some(remote_bytes)) = (&local, &remote_bytes) {
                let base_bytes = match base {
                    Some(h) => Some(self.base_or_fetch(&h).await?),
                    None => None,
                };
                match self.merge(
                    path,
                    base_bytes.as_deref(),
                    local,
                    remote_bytes,
                    info,
                    report,
                )? {
                    Some(outcome) => outcome,
                    None => return Ok(()),
                }
            } else {
                // Deleted there, edited here: the edited file stays and is pushed again.
                return Ok(());
            };
            if !matches!(outcome, WriteOutcome::Conflict { .. }) {
                return Ok(());
            }
        }
        Err(SyncError::Busy(path.to_string()))
    }

    /// Merges a file both sides changed and writes the result; `None` when the local version
    /// already is the result.
    fn merge(
        &self,
        path: &VaultPath,
        base: Option<&[u8]>,
        local: &[u8],
        remote: &[u8],
        info: &RemoteInfo,
        report: &mut SyncReport,
    ) -> Result<Option<WriteOutcome>, SyncError> {
        let ctx = self.merge_context(path, info);
        let expected = ContentHash::of(local);
        let me = Actor::Device(self.options.device.to_string());
        let texts = (
            path.is_markdown(),
            std::str::from_utf8(local),
            std::str::from_utf8(remote),
            base.map(std::str::from_utf8).transpose(),
        );
        // A local agent's work it took in is named in this device's history and when the merge
        // is pushed (R-3.4.36).
        let agent = self.merged_agent(path, base, expected)?;
        if let (true, Ok(l), Ok(r), Ok(b)) = texts {
            let merged = merge3(b.unwrap_or_default(), l, r, &ctx);
            return self.write_text_merge(path, &expected, merged, agent, report);
        }
        let fs = self.vault.fs();
        // A path whose check fails counts as free: writing the copy there then fails with the
        // storage's own error, which ends the round, rather than being silently skipped.
        let exists = |p: &VaultPath| fs.exists(p).unwrap_or(false);
        let decided = merge_binary(base, local, remote, &ctx, &exists)
            .map_err(|e| SyncError::Vault(VaultError::Path(e)))?;
        match decided {
            BinaryMerge::Take { side: Side::Local } => self.note_merged(agent, path).map(|()| None),
            BinaryMerge::Take { side: Side::Remote } => {
                let outcome = self.vault.write_received(
                    path,
                    Some(&expected),
                    &NewContent::Bytes(remote.to_vec()),
                    &info.actor,
                    &info.credit,
                )?;
                report.updated.insert(path.clone());
                Ok(Some(outcome))
            }
            BinaryMerge::Conflict { winner, copy } => {
                // The local version, the agent's, is named in history where it is kept: the
                // path's write keeps it unchanged, the copy's carries it (R-3.4.36).
                let copy_credit = match winner {
                    Side::Local => Coauthorship::default(),
                    Side::Remote => super::attribution::merge_credit(&me, agent.as_ref()),
                };
                let (keep, lose) = match winner {
                    Side::Local => (local, remote),
                    Side::Remote => (remote, local),
                };
                let outcome = self.vault.write(
                    path,
                    Some(&expected),
                    &NewContent::Bytes(keep.to_vec()),
                    &me,
                )?;
                if let WriteOutcome::Conflict { .. } = outcome {
                    return Ok(Some(outcome));
                }
                // The copy must be a new file: if another program took its name meanwhile, the
                // next free name is used, so the losing version is always kept (R-3.4.29).
                let mut copy = copy;
                let mut taken: Vec<VaultPath> = Vec::new();
                while let WriteOutcome::Conflict { .. } = self.vault.write_credited(
                    &copy,
                    None,
                    &NewContent::Bytes(lose.to_vec()),
                    &me,
                    &copy_credit,
                )? {
                    taken.push(copy.clone());
                    if taken.len() >= ATTEMPTS {
                        return Err(SyncError::Busy(copy.to_string()));
                    }
                    let exists = |p: &VaultPath| taken.contains(p) || exists(p);
                    copy = match merge_binary(base, local, remote, &ctx, &exists)
                        .map_err(|e| SyncError::Vault(VaultError::Path(e)))?
                    {
                        BinaryMerge::Conflict { copy, .. } => copy,
                        BinaryMerge::Take { .. } => return Err(SyncError::Busy(copy.to_string())),
                    };
                }
                self.note_merged(agent, kept_at(winner, path, &copy))?;
                report.updated.insert(path.clone());
                report.updated.insert(copy.clone());
                report.merged.push(MergedFile {
                    path: path.clone(),
                    conflicts: 1,
                    conflict_copy: Some(copy),
                    resolutions: Vec::new(),
                    dropped_duplicates: Vec::new(),
                });
                Ok(Some(outcome))
            }
        }
    }

    /// Writes a 3-way merge's result `merged` over the local version `expected` of `path`
    /// ([`SyncClient::merge`]), its record naming `agent`, the local agent whose own work it
    /// took in, as its co-author, and notes the agent for the push (R-3.4.36).
    fn write_text_merge(
        &self,
        path: &VaultPath,
        expected: &ContentHash,
        merged: crate::merge::MergeResult,
        agent: Option<wire::Actor>,
        report: &mut SyncReport,
    ) -> Result<Option<WriteOutcome>, SyncError> {
        let me = Actor::Device(self.options.device.to_string());
        // The losing values, dropped duplicates and conflict callouts with their local
        // text go into the merge's history record (R-3.4.6, R-3.4.12, R-3.4.24, E13).
        let note = MergeNote::of(&merged);
        let outcome = self.vault.write_merge_credited(
            path,
            Some(expected),
            &merged.text,
            &me,
            &Merged {
                merge: &note,
                conflicts: &merged.conflicts,
            },
            &super::attribution::merge_credit(&me, agent.as_ref()),
        )?;
        if !matches!(outcome, WriteOutcome::Conflict { .. }) {
            self.note_merged(agent, path)?;
            report.updated.insert(path.clone());
            report.merged.push(MergedFile {
                path: path.clone(),
                conflicts: merged.conflicts.len(),
                conflict_copy: None,
                resolutions: merged.resolutions,
                dropped_duplicates: merged.dropped_duplicates,
            });
        }
        Ok(Some(outcome))
    }

    fn merge_context(&self, path: &VaultPath, info: &RemoteInfo) -> MergeContext {
        let local_at = self
            .vault
            .history()
            .list(&ChangeFilter {
                path: Some(path.clone()),
                ..ChangeFilter::default()
            })
            .ok()
            .and_then(|records| records.last().map(|r| r.time))
            .unwrap_or_else(|| self.vault.clock().now());
        MergeContext {
            path: path.clone(),
            local: SideInfo {
                actor: self.options.device_label.clone(),
                at: local_at,
            },
            remote: SideInfo {
                actor: info.label.clone(),
                at: info.at,
            },
            time_zone: self.vault.merge_zone(),
        }
    }

    /// A base content from `.allmend/local/sync/blobs/`, else from the server.
    /// Removes the base contents of `old` and those written since the last pull that `new`
    /// does not refer to (R-3.4.21).
    fn sweep_bases(&self, old: &Manifest, new: &Manifest) -> Result<(), SyncError> {
        let keep: BTreeSet<BlobHash> = new.iter().map(|(_, h)| *h).collect();
        let written = std::mem::take(&mut *lock(&self.written_bases));
        let dropped: BTreeSet<BlobHash> = old
            .iter()
            .map(|(_, h)| *h)
            .chain(written)
            .filter(|h| !keep.contains(h))
            .collect();
        for hash in &dropped {
            match self.vault.fs().remove(&base_blob_path(hash)) {
                Ok(()) | Err(crate::vault::FsError::NotFound(_)) => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }

    /// Stores the base content of `hash`: the local file at `path` when it has that content,
    /// else the server's blob (checked).
    async fn store_base(&self, hash: &BlobHash, path: &wire::VaultPath) -> Result<(), SyncError> {
        let local = path
            .to_portable()
            .map(|p| self.vault.fs().read(&p))
            .transpose()?
            .flatten()
            .filter(|b| BlobHash::of(b) == *hash);
        match local {
            Some(bytes) => self.write_base(hash, &bytes),
            None => self.base_or_fetch(hash).await.map(drop),
        }
    }

    fn write_base(&self, hash: &BlobHash, bytes: &[u8]) -> Result<(), SyncError> {
        lock(&self.written_bases).insert(*hash);
        self.vault.fs().write_atomic(&base_blob_path(hash), bytes)?;
        Ok(())
    }

    async fn base_or_fetch(&self, hash: &BlobHash) -> Result<Vec<u8>, SyncError> {
        if let Some(bytes) = self.vault.fs().read(&base_blob_path(hash))?
            && BlobHash::of(&bytes) == *hash
        {
            return Ok(bytes);
        }
        let bytes = self.transport.get_blob(hash).await?;
        if BlobHash::of(&bytes) != *hash {
            return Err(TransportError::Protocol(format!("blob {hash} has other content")).into());
        }
        self.write_base(hash, &bytes)?;
        Ok(bytes)
    }
}

/// Where a binary clash kept this side's version: at the path when it won, else as the copy.
fn kept_at<'a>(winner: Side, path: &'a VaultPath, copy: &'a VaultPath) -> &'a VaultPath {
    match winner {
        Side::Local => path,
        Side::Remote => copy,
    }
}

/// Adds the files `changes` left out to `report`'s, each once.
fn note_left_out(report: &mut SyncReport, changes: &LocalChanges) {
    for skipped in &changes.skipped {
        if !report.skipped.contains(skipped) {
            report.skipped.push(skipped.clone());
        }
    }
    for path in &changes.too_large {
        if !report.too_large.contains(path) {
            report.too_large.push(path.clone());
        }
    }
}

/// How many of the first ops one push carries: at most [`MAX_OPS_PER_PUSH`], and only as many
/// as keep the push body within the server's limit ([`wire::MAX_PUSH_BODY_BYTES`]); the rest
/// follow in the next push (R-3.4.25). At least one op, when there is any.
fn fitting_ops(ops: &[Op], by: &wire::PushedBy) -> usize {
    // The longest client change id: 64 characters of the device id, `-`, 32 hex digits; the
    // longest actor an agent's push states, each character escaped; and the push's own
    // co-authors and session.
    let longest_id = "x".repeat(97);
    let longest = wire::PushedBy {
        actor: wire::Actor::new(wire::ActorKind::Agent, &"\"".repeat(128)).ok(),
        ..by.clone()
    };
    let overhead = wire::push_body(&[], &longest_id, &longest).len();
    let mut size = overhead;
    let mut fits = 0;
    for op in ops.iter().take(MAX_OPS_PER_PUSH) {
        let len = serde_json::to_vec(op).map_or(usize::MAX, |b| b.len());
        // Each op after the first adds a comma.
        size = size.saturating_add(len + usize::from(fits > 0));
        if size > wire::MAX_PUSH_BODY_BYTES {
            break;
        }
        fits += 1;
    }
    fits.max(1).min(ops.len())
}

fn op_path(op: &Op) -> &wire::VaultPath {
    match op {
        Op::Put { path, .. } | Op::Delete { path, .. } => path,
        Op::Rename { to, .. } => to,
    }
}

#[cfg(test)]
mod push_progress_tests {
    #![allow(clippy::unwrap_used)] // tests: a panic is the failure report

    use std::sync::{Arc, Mutex};

    use proptest::prelude::*;

    use super::{MAX_OPS_PER_PUSH, ProgressTold, SyncClient, SyncOptions};
    use crate::history::Actor;
    use crate::ids::SeededIdGen;
    use crate::paths::VaultPath;
    use crate::sync::MemoryServer;
    use crate::vault::{Fs, ManualClock, MemoryFs, Vault, VaultConfig, VaultEnv};

    /// The counts a client told: (files pushed, files to push).
    type Told = Arc<Mutex<Vec<(usize, usize)>>>;

    /// A new vault (the six files `init` writes) on a fresh server, its client telling the
    /// push's progress to the returned list.
    fn uploading() -> (Arc<MemoryFs>, SyncClient, Told) {
        let fs = Arc::new(MemoryFs::new());
        let env = VaultEnv {
            clock: Arc::new(ManualClock::new("2026-12-25T10:00:00Z".parse().unwrap())),
            id_gen: Box::new(SeededIdGen::new(7)),
        };
        let vault = Vault::init(
            fs.clone(),
            VaultConfig::new("Notes", "UTC"),
            &Actor::System,
            env,
        )
        .unwrap();
        let server = MemoryServer::new();
        let transport = server.connect("user:sam".parse().unwrap(), Some("desk".parse().unwrap()));
        let told: Told = Arc::default();
        let heard = Arc::clone(&told);
        let client = SyncClient::new(
            vault,
            Arc::new(transport),
            SyncOptions::new("desk".parse().unwrap(), "Sam's desk"),
        )
        .with_push_progress(move |pushed, total| heard.lock().unwrap().push((pushed, total)));
        (fs, client, told)
    }

    fn write(fs: &MemoryFs, path: &str, text: &str) {
        fs.write_atomic(&VaultPath::new(path).unwrap(), text.as_bytes())
            .unwrap();
    }

    /// R-3.4.34: an Upload of more files than one push carries tells the files pushed after
    /// each committed batch, of all the files to push, and ends with all of them pushed.
    #[test]
    fn r_3_4_34_an_upload_tells_its_progress_batch_by_batch() {
        let (fs, client, told) = uploading();
        for i in 0..MAX_OPS_PER_PUSH {
            write(&fs, &format!("bulk/{i}.md"), &format!("{i}\n"));
        }
        let report = client.link().unwrap();
        assert_eq!(report.pushed.len(), 2);
        let total = MAX_OPS_PER_PUSH + 6;
        assert_eq!(
            *told.lock().unwrap(),
            vec![(0, total), (MAX_OPS_PER_PUSH, total), (total, total)]
        );

        // A round with nothing to push tells nothing; one with an edit tells that file.
        told.lock().unwrap().clear();
        client.sync().unwrap();
        assert_eq!(*told.lock().unwrap(), Vec::<(usize, usize)>::new());
        write(&fs, "bulk/0.md", "changed\n");
        client.sync().unwrap();
        assert_eq!(*told.lock().unwrap(), vec![(0, 1), (1, 1)]);
    }

    /// A client made without a progress callback rounds as before (the runner's, the CLI's).
    #[test]
    fn r_3_4_34_progress_is_told_only_to_who_asked() {
        let mut progress = ProgressTold::new(None);
        progress.waiting(3);
        progress.committed(3, 0);
        progress.finished();
        assert_eq!(progress.last, None);
    }

    /// What a round can do between two listings: list `n` waiting files, commit `n` of them with
    /// some waiting behind, or end.
    #[derive(Debug, Clone)]
    enum Step {
        Listed(usize),
        Committed(usize, usize),
    }

    fn step() -> impl Strategy<Value = Step> {
        prop_oneof![
            (0usize..3000).prop_map(Step::Listed),
            (1usize..1001, 0usize..3000).prop_map(|(n, w)| Step::Committed(n, w)),
        ]
    }

    proptest! {
        /// Whatever the round does, the files pushed never go back nor pass the files to push,
        /// no count is told twice in a row, and a round that finishes ends with all of it pushed.
        #[test]
        fn r_3_4_34_progress_never_goes_back(steps in prop::collection::vec(step(), 1..40)) {
            let told: Mutex<Vec<(usize, usize)>> = Mutex::default();
            let tell = |pushed: usize, total: usize| told.lock().unwrap().push((pushed, total));
            let mut progress = ProgressTold::new(Some(&tell));
            for step in &steps {
                match *step {
                    Step::Listed(n) => progress.waiting(n),
                    Step::Committed(n, w) => progress.committed(n, w),
                }
            }
            progress.finished();
            let told = told.into_inner().unwrap();
            prop_assert!(!told.is_empty());
            for (pushed, total) in &told {
                prop_assert!(pushed <= total);
            }
            for pair in told.windows(2) {
                prop_assert!(pair[0].0 <= pair[1].0, "{told:?}");
                prop_assert_ne!(pair[0], pair[1]);
            }
            let (pushed, total) = *told.last().unwrap();
            prop_assert_eq!(pushed, total);
        }
    }
}
