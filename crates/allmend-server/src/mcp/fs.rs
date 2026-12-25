// SPDX-License-Identifier: AGPL-3.0-or-later
//! A `vault::Fs` over the vault store, for server-side sessions (remote MCP, docs/SPEC.md 3.13).
//!
//! [`Mirror`] keeps one vault's files at its head in memory and catches up with the log on
//! demand. [`StoreFs`] is one caller's view of a mirror: reads come from the mirror, and every
//! write to a synced path becomes a push through the sync path (per-file compare-and-swap against
//! the head, R-3.9.3), as the caller's agent token, re-authorised before each write. Files under
//! `.allmend/local/` (the sessions' history and caches) are never pushed: they live in the
//! account database (`db::local_files`), so every replica shares them (R-3.13.9), under a write
//! lock every replica takes (a Postgres advisory lock).
//!
//! The `Fs` trait is synchronous; the store is async. Writes and refreshes block on the runtime
//! through the handle captured at creation, so `StoreFs` must be used from blocking threads
//! (the MCP tools run in `spawn_blocking`).

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures_util::{StreamExt as _, TryStreamExt as _};
use tokio::runtime::Handle;
use vault_core::paths::VaultPath;
use vault_core::vault::{Fs, FsError, Listing, SwapOutcome, is_local};
use vault_store::{BlobHash, Op, Rev};

use crate::authz::{self, Action, Grant};
use crate::db::LocalRename;
use crate::http::AppState;
use crate::ids::{AgentTokenId, VaultId};
use crate::sync::PushError;

/// How often a write retries after the file changed underneath it.
pub const WRITE_ATTEMPTS: usize = 5;

/// The files of one vault at a revision, plus the paths each later revision changed.
#[derive(Debug, Default)]
struct MirrorState {
    rev: Rev,
    files: BTreeMap<VaultPath, Vec<u8>>,
    /// The paths changed at each revision since the mirror was loaded (bounded).
    changed: Vec<(Rev, Vec<VaultPath>)>,
    loaded: bool,
}

impl MirrorState {
    /// Moves to `rev`, which changed `paths`, remembering at most [`CHANGED_WINDOW`] revisions.
    fn record(&mut self, rev: Rev, paths: Vec<VaultPath>) {
        self.rev = rev;
        self.changed.push((rev, paths));
        let excess = self.changed.len().saturating_sub(CHANGED_WINDOW);
        self.changed.drain(..excess);
    }

    /// The paths changed after revision `since`, or [`Changes::Everything`] when the mirror
    /// no longer remembers every revision after it.
    fn changed_since(&self, since: Rev) -> Changes {
        if since >= self.rev {
            return Changes::Paths(Vec::new());
        }
        // Every revision after `since` is remembered when the oldest one remembered is at most
        // the one right after it.
        let remembered = self
            .changed
            .first()
            .is_some_and(|(rev, _)| rev.get() <= since.get() + 1);
        if !remembered {
            return Changes::Everything;
        }
        let mut paths: Vec<VaultPath> = self
            .changed
            .iter()
            .filter(|(rev, _)| *rev > since)
            .flat_map(|(_, p)| p.iter().cloned())
            .collect();
        paths.sort();
        paths.dedup();
        Changes::Paths(paths)
    }
}

/// How many bytes of history blobs (the before and after versions behind undo and conflict
/// records) a vault's server copy keeps. The sessions' history is never pushed; past this, the
/// oldest versions are dropped, so sessions that write all day do not grow without end. An undo
/// that needs a dropped version is refused as unavailable (R-3.13.2).
pub const HISTORY_BLOB_BYTES: u64 = 32 * 1024 * 1024;

/// How many revisions of changed paths a mirror remembers for its sessions.
const CHANGED_WINDOW: usize = 1000;

/// How many blobs a mirror fetches from the store at once.
const BLOB_FETCHES: usize = 16;

/// One vault's head, in memory.
#[derive(Debug)]
pub struct Mirror {
    vault: VaultId,
    state: Mutex<MirrorState>,
    lock: Mutex<()>,
}

/// What changed since a session last looked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Changes {
    /// These paths.
    Paths(Vec<VaultPath>),
    /// More than the mirror remembers: re-read everything.
    Everything,
}

fn io(op: &'static str, path: &str, kind: ErrorKind, message: impl Into<String>) -> FsError {
    FsError::Io {
        op,
        path: path.to_owned(),
        kind,
        message: message.into(),
    }
}

fn store_path(path: &VaultPath) -> Result<vault_store::VaultPath, FsError> {
    path.as_str().parse().map_err(|_| {
        io(
            "write",
            path.as_str(),
            ErrorKind::InvalidInput,
            "not a store path",
        )
    })
}

fn core_path(path: &vault_store::VaultPath) -> Option<VaultPath> {
    VaultPath::new(path.as_str()).ok()
}

/// Whether a local path is a history blob (a version behind undo and conflict records).
fn is_history_blob(path: &VaultPath) -> bool {
    path.as_str()
        .strip_prefix(vault_core::history::BLOBS_DIR)
        .is_some_and(|rest| rest.starts_with('/'))
}

/// How long a writer waits between tries for the vault's local write lock another replica
/// holds.
const LOCK_RETRY: std::time::Duration = std::time::Duration::from_millis(5);

/// How long a writer waits for the vault's local write lock before it gives up.
pub const LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

thread_local! {
    /// Whether the code running on this thread logs the failures it gets from a [`StoreFs`]
    /// itself ([`reported_by_caller`]).
    static REPORTED_BY_CALLER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f`, whose [`StoreFs`] failures the caller logs itself where it handles them (opening a
/// session, its catch-up): a [`StoreFs`] then logs them at debug only, so each failure is
/// logged at error once (E9). Elsewhere (a tool's read or write, which nothing above logs) the
/// [`StoreFs`] logs them at error.
pub fn reported_by_caller<T>(f: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            REPORTED_BY_CALLER.with(|c| c.set(self.0));
        }
    }
    let _restore = Restore(REPORTED_BY_CALLER.with(|c| c.replace(true)));
    f()
}

/// Whether the caller logs this thread's [`StoreFs`] failures ([`reported_by_caller`]).
fn caller_reports() -> bool {
    REPORTED_BY_CALLER.with(std::cell::Cell::get)
}

/// The advisory lock key of a vault's local files: 8 bytes of SHA-256 over a fixed label and
/// the vault id, so no other use of advisory locks collides with it.
fn lock_key(vault: &VaultId) -> i64 {
    use sha2::Digest as _;
    let mut hash = sha2::Sha256::new();
    hash.update(b"allmend:vault-local-lock:");
    hash.update(vault.as_str().as_bytes());
    let bytes: [u8; 8] = hash.finalize()[..8].try_into().unwrap_or_default();
    i64::from_be_bytes(bytes)
}

impl Mirror {
    /// An empty mirror of `vault`, loaded on first use.
    #[must_use]
    pub fn new(vault: VaultId) -> Self {
        Self {
            vault,
            state: Mutex::new(MirrorState::default()),
            lock: Mutex::new(()),
        }
    }

    fn state(&self) -> MutexGuard<'_, MirrorState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The revision the mirror is at.
    #[must_use]
    pub fn rev(&self) -> Rev {
        self.state().rev
    }

    /// The vault.
    #[must_use]
    pub fn vault(&self) -> &VaultId {
        &self.vault
    }

    /// Brings the mirror up to the store's head (loading it the first time) and returns the
    /// paths that changed. `known` holds content just written, so it is not fetched again.
    ///
    /// # Errors
    /// Store failures.
    pub async fn refresh(
        &self,
        state: &AppState,
        grant: &Grant,
        known: Option<(&BlobHash, &[u8])>,
    ) -> Result<Vec<VaultPath>, crate::sync::SyncError> {
        let (loaded, from) = {
            let s = self.state();
            (s.loaded, s.rev)
        };
        let (seed, from) = if loaded {
            (Vec::new(), from)
        } else {
            let (rev, files) = cold_load(state, grant).await?;
            match self.install(rev, files) {
                Ok(paths) => return Ok(paths),
                // Dropped; carry on from where the mirror is, reporting this load's paths too.
                Err(dropped) => dropped,
            }
        };
        let mut changed = seed;
        let mut at = from;
        loop {
            let (page, head) = state.sync().changes(grant, at, 1000).await?;
            if page.is_empty() {
                break;
            }
            // Fetch outside the lock, then apply in order.
            let mut hashes: Vec<BlobHash> = page
                .iter()
                .flat_map(|change| &change.ops)
                .filter_map(|op| match op {
                    Op::Put { hash, .. } => Some(*hash),
                    _ => None,
                })
                .collect();
            hashes.sort_unstable();
            hashes.dedup();
            let contents: BTreeMap<BlobHash, Vec<u8>> = futures_util::stream::iter(hashes)
                .map(|hash| async move {
                    let bytes = match known {
                        Some((h, b)) if *h == hash => b.to_vec(),
                        _ => state.sync().blob(grant, &hash).await?,
                    };
                    Ok::<_, crate::sync::SyncError>((hash, bytes))
                })
                .buffer_unordered(BLOB_FETCHES)
                .try_collect()
                .await?;
            let mut s = self.state();
            for change in &page {
                if change.rev <= s.rev {
                    continue;
                }
                let mut paths = Vec::new();
                for op in &change.ops {
                    match op {
                        Op::Put { path, hash, .. } => {
                            if let (Some(p), Some(bytes)) = (core_path(path), contents.get(hash)) {
                                s.files.insert(p.clone(), bytes.clone());
                                paths.push(p);
                            }
                        }
                        Op::Delete { path, .. } => {
                            if let Some(p) = core_path(path) {
                                s.files.remove(&p);
                                paths.push(p);
                            }
                        }
                        Op::Rename { from, to, .. } => {
                            if let (Some(f), Some(t)) = (core_path(from), core_path(to)) {
                                if let Some(bytes) = s.files.remove(&f) {
                                    s.files.insert(t.clone(), bytes);
                                }
                                paths.push(f);
                                paths.push(t);
                            }
                        }
                    }
                }
                changed.extend(paths.iter().cloned());
                s.record(change.rev, paths);
            }
            at = s.rev;
            if at >= head {
                break;
            }
        }
        changed.sort();
        changed.dedup();
        Ok(changed)
    }

    /// Installs a cold load and returns its paths, unless a concurrent cold load finished first:
    /// the mirror may have moved on since, and installing this one would take it back to an
    /// older revision (R-3.13.3). Then it returns `Err` with this load's paths and the revision
    /// the mirror is at, to refresh from.
    fn install(
        &self,
        rev: Rev,
        files: BTreeMap<VaultPath, Vec<u8>>,
    ) -> Result<Vec<VaultPath>, (Vec<VaultPath>, Rev)> {
        let paths: Vec<VaultPath> = files.keys().cloned().collect();
        let mut s = self.state();
        if s.loaded {
            return Err((paths, s.rev));
        }
        s.rev = rev;
        s.files = files;
        s.loaded = true;
        Ok(paths)
    }

    /// The paths changed after revision `since` (for a session that last looked then).
    #[must_use]
    pub fn changed_since(&self, since: Rev) -> Changes {
        self.state().changed_since(since)
    }

    fn content(&self, path: &VaultPath) -> Option<Vec<u8>> {
        self.with_content(path, <[u8]>::to_vec)
    }

    /// `f` of the synced file's content as held, without copying it; `None` if there is no
    /// file. Local files are not held here ([`StoreFs`] reads them from the database).
    fn with_content<T>(&self, path: &VaultPath, f: impl FnOnce(&[u8]) -> T) -> Option<T> {
        self.state().files.get(path).map(|b| f(b))
    }
}

/// The kind of a push refusal that is an expected outcome (contention, a change the vault
/// refuses), logged at debug as on `POST /vaults/{id}/changes` (E9); `None` for a real failure
/// (the store, a blob just uploaded and missing, a wrong grant), logged at error.
fn expected_refusal(e: &PushError) -> Option<ErrorKind> {
    match e {
        PushError::Busy => Some(ErrorKind::Other),
        PushError::Invalid(_) | PushError::IdReused | PushError::InvalidPath { .. } => {
            Some(ErrorKind::InvalidInput)
        }
        PushError::Conflicts(_)
        | PushError::MissingBlobs(_)
        | PushError::Store(_)
        | PushError::WrongGrant(_) => None,
    }
}

/// One caller's view of a vault: reads from the mirror, writes as pushes by its agent token.
pub struct StoreFs {
    mirror: Arc<Mirror>,
    state: AppState,
    agent: AgentTokenId,
    handle: Handle,
    /// How long a write waits for the vault's lock another replica holds.
    lock_wait: std::time::Duration,
}

impl std::fmt::Debug for StoreFs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoreFs")
            .field("vault", &self.mirror.vault)
            .field("agent", &self.agent)
            .finish_non_exhaustive()
    }
}

/// The outcome of one push attempt.
enum Committed {
    Yes,
    /// The head moved: the mirror was refreshed; try again against it.
    Conflict,
}

impl StoreFs {
    /// `agent`'s view of `mirror`. Must be created inside the runtime (it keeps its handle).
    #[must_use]
    pub fn new(mirror: Arc<Mirror>, state: AppState, agent: AgentTokenId) -> Self {
        Self {
            mirror,
            state,
            agent,
            handle: Handle::current(),
            lock_wait: LOCK_WAIT,
        }
    }

    /// The same, waiting `wait` instead of [`LOCK_WAIT`] for the vault's lock another replica
    /// holds before refusing the write.
    #[must_use]
    pub fn with_lock_wait(mut self, wait: std::time::Duration) -> Self {
        self.lock_wait = wait;
        self
    }

    /// The agent and its grant for `action`, decided now: the token may have been revoked, or its
    /// creator's role changed, since the session opened (R-2.6).
    async fn grant(&self, action: Action) -> Result<(crate::db::AgentPrincipal, Grant), FsError> {
        let (agent, mut grants) = self.grants(&[action]).await?;
        Ok((agent, grants.remove(0)))
    }

    /// [`StoreFs::grant`] for several actions, decided on one load of the agent and its
    /// creator's role (a write needs Write for the push and Read for the mirror refresh).
    async fn grants(
        &self,
        actions: &[Action],
    ) -> Result<(crate::db::AgentPrincipal, Vec<Grant>), FsError> {
        let denied = |why: &str| {
            io(
                "write",
                self.mirror.vault.as_str(),
                ErrorKind::PermissionDenied,
                why,
            )
        };
        let db = self.state.database();
        let agent = db
            .agent_by_id(&self.agent, self.state.now_secs())
            .await
            .map_err(|e| self.failed("authorise", &e.to_string()))?
            .ok_or_else(|| denied("the agent token is no longer valid"))?;
        let subject = db
            .agent_subject(&agent, &self.mirror.vault)
            .await
            .map_err(|e| self.failed("authorise", &e.to_string()))?;
        let grants = actions
            .iter()
            .map(|action| {
                authz::authorize(&subject, &self.mirror.vault, action.clone())
                    .map_err(|_| denied("this token may not do this in this vault"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok((agent, grants))
    }

    /// A failed dependency: logged once, here, where it becomes the Fs error the tools see
    /// (at debug when the caller logs it, [`reported_by_caller`]).
    fn failed(&self, op: &'static str, message: &str) -> FsError {
        if caller_reports() {
            tracing::debug!(vault_id = %self.mirror.vault, op, error = message, "vault store access failed");
        } else {
            tracing::error!(vault_id = %self.mirror.vault, op, error = message, "vault store access failed");
        }
        io(op, self.mirror.vault.as_str(), ErrorKind::Other, message)
    }

    /// A refused or failed upload: the storage quota (R-3.8.21) is the refusal it is, an
    /// expected outcome told to the agent and never logged as an error (E9); anything else is a
    /// failed dependency.
    fn upload_failed(&self, e: &crate::sync::SyncError) -> FsError {
        match e {
            crate::sync::SyncError::Account(crate::db::StoreError::QuotaExceeded {
                quota,
                limit,
            }) => {
                tracing::debug!(vault_id = %self.mirror.vault, quota = quota.as_str(), "upload refused");
                io(
                    "upload",
                    self.mirror.vault.as_str(),
                    ErrorKind::QuotaExceeded,
                    format!(
                        "this would take the vault's account past this server's storage quota \
                         ({}: {limit} bytes)",
                        quota.as_str()
                    ),
                )
            }
            e => self.failed("upload", &e.to_string()),
        }
    }

    /// Uploads `content` (if any) and pushes `ops` as the agent; refreshes the mirror after.
    fn commit(&self, ops: Vec<Op>, content: Option<&[u8]>) -> Result<Committed, FsError> {
        self.handle.block_on(async {
            let (agent, grants) = self.grants(&[Action::Write, Action::Read]).await?;
            let [grant, read] = <[Grant; 2]>::try_from(grants)
                .map_err(|_| self.failed("authorise", "two grants expected"))?;
            let hash = content.map(BlobHash::of);
            if let (Some(hash), Some(bytes)) = (&hash, content) {
                self.state
                    .sync()
                    .put_blob(
                        &grant,
                        hash,
                        bytes.to_vec(),
                        self.state.quotas().storage_per_account,
                    )
                    .await
                    .map_err(|e| self.upload_failed(&e))?;
            }
            let actor = vault_store::Actor::new(vault_store::ActorKind::Agent, &agent.name)
                .map_err(|_| self.failed("write", "the token name is not an actor"))?;
            let outcome = self
                .state
                .sync()
                .push(&grant, actor, None, ops, None, self.state.now_secs())
                .await;
            let known = hash.as_ref().zip(content);
            let refreshed = self.mirror.refresh(&self.state, &read, known).await;
            match outcome {
                Ok(_) => {
                    // The write is committed: a mirror that couldn't catch up after it is a
                    // store failure (logged once, here), not a failed write, which an agent
                    // would retry and so write twice. The next handout or write catches up.
                    if let Err(e) = refreshed {
                        tracing::error!(vault_id = %self.mirror.vault, error = %e, "refreshing the MCP mirror after a write failed");
                    }
                    Ok(Committed::Yes)
                }
                Err(PushError::Conflicts(_)) => {
                    refreshed.map_err(|e| self.failed("refresh", &e.to_string()))?;
                    Ok(Committed::Conflict)
                }
                Err(PushError::InvalidPath { path, reason }) => {
                    Err(io("write", &path, ErrorKind::InvalidInput, reason))
                }
                Err(e) => match expected_refusal(&e) {
                    Some(kind) => {
                        tracing::debug!(vault_id = %self.mirror.vault, error = %e, "write refused");
                        Err(io("write", self.mirror.vault.as_str(), kind, e.to_string()))
                    }
                    None => Err(self.failed("write", &e.to_string())),
                },
            }
        })
    }

    /// Runs a call on the vault's local files in the account database; a failure is logged
    /// once, here, where it becomes the Fs error the tools see (at debug when the caller logs
    /// it, [`reported_by_caller`]).
    fn local<T>(
        &self,
        op: &'static str,
        call: impl std::future::Future<Output = Result<T, crate::db::DbError>>,
    ) -> Result<T, FsError> {
        self.handle.block_on(call).map_err(|e| {
            if caller_reports() {
                tracing::debug!(vault_id = %self.mirror.vault, op, error = %e, "the vault's local files failed");
            } else {
                tracing::error!(vault_id = %self.mirror.vault, op, error = %e, "the vault's local files failed");
            }
            io(op, self.mirror.vault.as_str(), ErrorKind::Other, e.to_string())
        })
    }

    /// After a history blob was written: drops the oldest past [`HISTORY_BLOB_BYTES`].
    fn bound_history(&self, path: &VaultPath) -> Result<(), FsError> {
        if is_history_blob(path) {
            let blobs = format!("{}/", vault_core::history::BLOBS_DIR);
            self.local(
                "write",
                self.state
                    .database()
                    .local_bound(&self.mirror.vault, &blobs, HISTORY_BLOB_BYTES),
            )?;
        }
        Ok(())
    }

    fn put_op(path: &VaultPath, data: &[u8], base: Option<&[u8]>) -> Result<Op, FsError> {
        Ok(Op::Put {
            path: store_path(path)?,
            hash: BlobHash::of(data),
            base_hash: base.map(BlobHash::of),
        })
    }

    fn refresh_now(&self) -> Result<(), FsError> {
        self.handle.block_on(async {
            let (_, grant) = self.grant(Action::Read).await?;
            self.mirror
                .refresh(&self.state, &grant, None)
                .await
                .map(|_| ())
                .map_err(|e| self.failed("refresh", &e.to_string()))
        })
    }
}

impl Fs for StoreFs {
    fn read(&self, path: &VaultPath) -> Result<Option<Vec<u8>>, FsError> {
        if is_local(path.as_str()) {
            return self.local(
                "read",
                self.state
                    .database()
                    .local_read(&self.mirror.vault, path.as_str()),
            );
        }
        Ok(self.mirror.content(path))
    }

    fn read_from(&self, path: &VaultPath, offset: u64) -> Result<Option<Vec<u8>>, FsError> {
        if is_local(path.as_str()) {
            return self.local(
                "read",
                self.state
                    .database()
                    .local_read_from(&self.mirror.vault, path.as_str(), offset),
            );
        }
        Ok(self.mirror.with_content(path, |bytes| {
            let start = usize::try_from(offset)
                .unwrap_or(usize::MAX)
                .min(bytes.len());
            bytes[start..].to_vec()
        }))
    }

    fn len(&self, path: &VaultPath) -> Result<Option<u64>, FsError> {
        if is_local(path.as_str()) {
            return self.local(
                "read",
                self.state
                    .database()
                    .local_len(&self.mirror.vault, path.as_str()),
            );
        }
        Ok(self.mirror.with_content(path, |b| b.len() as u64))
    }

    fn write_atomic(&self, path: &VaultPath, data: &[u8]) -> Result<(), FsError> {
        if is_local(path.as_str()) {
            self.local(
                "write",
                self.state
                    .database()
                    .local_write(&self.mirror.vault, path.as_str(), data),
            )?;
            return self.bound_history(path);
        }
        for _ in 0..WRITE_ATTEMPTS {
            let base = self.mirror.content(path);
            if base.as_deref() == Some(data) {
                return Ok(());
            }
            if let Committed::Yes =
                self.commit(vec![Self::put_op(path, data, base.as_deref())?], Some(data))?
            {
                return Ok(());
            }
        }
        Err(io(
            "write",
            path.as_str(),
            ErrorKind::Other,
            "the file kept changing",
        ))
    }

    fn append(&self, path: &VaultPath, data: &[u8]) -> Result<(), FsError> {
        if is_local(path.as_str()) {
            return self.local(
                "append",
                self.state
                    .database()
                    .local_append(&self.mirror.vault, path.as_str(), data),
            );
        }
        for _ in 0..WRITE_ATTEMPTS {
            let base = self.mirror.content(path);
            let mut next = base.clone().unwrap_or_default();
            next.extend_from_slice(data);
            if let Committed::Yes = self.commit(
                vec![Self::put_op(path, &next, base.as_deref())?],
                Some(&next),
            )? {
                return Ok(());
            }
        }
        Err(io(
            "append",
            path.as_str(),
            ErrorKind::Other,
            "the file kept changing",
        ))
    }

    fn rename(&self, from: &VaultPath, to: &VaultPath) -> Result<(), FsError> {
        match (is_local(from.as_str()), is_local(to.as_str())) {
            (true, true) => {
                let moved = self.local(
                    "rename",
                    self.state.database().local_rename(
                        &self.mirror.vault,
                        from.as_str(),
                        to.as_str(),
                    ),
                )?;
                return match moved {
                    LocalRename::Done => self.bound_history(to),
                    LocalRename::NotFound => Err(FsError::NotFound(from.clone())),
                    LocalRename::Exists => Err(FsError::AlreadyExists(to.clone())),
                };
            }
            (false, false) => {}
            _ => {
                return Err(io(
                    "rename",
                    from.as_str(),
                    ErrorKind::InvalidInput,
                    "cannot move between synced and local files",
                ));
            }
        }
        for _ in 0..WRITE_ATTEMPTS {
            let base = self
                .mirror
                .content(from)
                .ok_or_else(|| FsError::NotFound(from.clone()))?;
            if self.mirror.content(to).is_some() {
                return Err(FsError::AlreadyExists(to.clone()));
            }
            let op = Op::Rename {
                from: store_path(from)?,
                to: store_path(to)?,
                base_hash: BlobHash::of(&base),
            };
            if let Committed::Yes = self.commit(vec![op], None)? {
                return Ok(());
            }
        }
        Err(io(
            "rename",
            from.as_str(),
            ErrorKind::Other,
            "the file kept changing",
        ))
    }

    fn remove(&self, path: &VaultPath) -> Result<(), FsError> {
        if is_local(path.as_str()) {
            return if self.local(
                "remove",
                self.state
                    .database()
                    .local_remove(&self.mirror.vault, path.as_str()),
            )? {
                Ok(())
            } else {
                Err(FsError::NotFound(path.clone()))
            };
        }
        for _ in 0..WRITE_ATTEMPTS {
            let base = self
                .mirror
                .content(path)
                .ok_or_else(|| FsError::NotFound(path.clone()))?;
            let op = Op::Delete {
                path: store_path(path)?,
                base_hash: BlobHash::of(&base),
            };
            if let Committed::Yes = self.commit(vec![op], None)? {
                return Ok(());
            }
        }
        Err(io(
            "remove",
            path.as_str(),
            ErrorKind::Other,
            "the file kept changing",
        ))
    }

    fn list(&self) -> Result<Listing, FsError> {
        Ok(Listing {
            files: self.mirror.state().files.keys().cloned().collect(),
            skipped: Vec::new(),
        })
    }

    fn swap(
        &self,
        path: &VaultPath,
        expected: Option<&vault_core::vault::ContentHash>,
        new: Option<&[u8]>,
    ) -> Result<SwapOutcome, FsError> {
        let matches = |current: &Option<Vec<u8>>| {
            current
                .as_ref()
                .map(|c| vault_core::vault::ContentHash::of(c))
                .as_ref()
                == expected
        };
        if is_local(path.as_str()) {
            // Compare-and-swap on the content read: another replica's change in between makes
            // the conditional write miss, and the comparison is made again on what it wrote.
            for _ in 0..WRITE_ATTEMPTS {
                let current = self.local(
                    "swap",
                    self.state
                        .database()
                        .local_read(&self.mirror.vault, path.as_str()),
                )?;
                if !matches(&current) {
                    return Ok(SwapOutcome::Mismatch {
                        current,
                        superseded: Vec::new(),
                    });
                }
                if self.local(
                    "swap",
                    self.state.database().local_swap(
                        &self.mirror.vault,
                        path.as_str(),
                        current.as_deref(),
                        new,
                    ),
                )? {
                    if new.is_some() {
                        self.bound_history(path)?;
                    }
                    return Ok(SwapOutcome::Swapped { replaced: current });
                }
            }
            return Err(io(
                "swap",
                path.as_str(),
                ErrorKind::Other,
                "the file kept changing",
            ));
        }
        let mut current = self.mirror.content(path);
        if !matches(&current) {
            // The mirror may be behind the store: catch up before refusing.
            self.refresh_now()?;
            current = self.mirror.content(path);
            if !matches(&current) {
                return Ok(SwapOutcome::Mismatch {
                    current,
                    superseded: Vec::new(),
                });
            }
        }
        let op = match (new, &current) {
            (Some(bytes), _) => Self::put_op(path, bytes, current.as_deref())?,
            (None, Some(old)) => Op::Delete {
                path: store_path(path)?,
                base_hash: BlobHash::of(old),
            },
            (None, None) => return Ok(SwapOutcome::Swapped { replaced: None }),
        };
        match self.commit(vec![op], new)? {
            Committed::Yes => Ok(SwapOutcome::Swapped { replaced: current }),
            Committed::Conflict => Ok(SwapOutcome::Mismatch {
                current: self.mirror.content(path),
                superseded: Vec::new(),
            }),
        }
    }

    /// The vault's write lock: this process's, then every replica's (on Postgres an advisory
    /// lock, waited for without holding a connection, so waiters never starve the holder of
    /// the connections it needs; held on a connection of its own pool, so holders never starve
    /// each other's writes of the account database's).
    fn with_lock(&self, f: &mut dyn FnMut() -> Result<(), FsError>) -> Result<(), FsError> {
        let _guard = self
            .mirror
            .lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let db = self.state.database();
        if db.backend() != crate::db::Backend::Postgres {
            return f();
        }
        let key = lock_key(&self.mirror.vault);
        let deadline = std::time::Instant::now() + self.lock_wait;
        let held = loop {
            if let Some(lock) = self.local("lock", db.try_local_lock(key))? {
                break lock;
            }
            if std::time::Instant::now() >= deadline {
                // Another replica holds it this long only while stuck; the write is refused,
                // and the agent may try again.
                return Err(io(
                    "lock",
                    self.mirror.vault.as_str(),
                    ErrorKind::WouldBlock,
                    "the vault is being written elsewhere; try again",
                ));
            }
            std::thread::sleep(LOCK_RETRY);
        };
        // A panic in `f` drops `held`, which closes its connection and so releases the lock.
        let outcome = f();
        self.handle.block_on(held.release());
        outcome
    }
}

/// The whole vault at the store's head: its revision and every file's content. Fetched
/// concurrently, a bounded number at a time: a cold load of a large vault is one round of store
/// reads, not one read after another (R-3.2.28).
async fn cold_load(
    state: &AppState,
    grant: &Grant,
) -> Result<(Rev, BTreeMap<VaultPath, Vec<u8>>), crate::sync::SyncError> {
    let (rev, manifest) = state.sync().manifest(grant, None).await?;
    let wanted: Vec<(VaultPath, BlobHash)> = manifest
        .iter()
        .filter_map(|(path, hash)| core_path(path).map(|p| (p, *hash)))
        .collect();
    let files = futures_util::stream::iter(wanted)
        .map(|(p, hash)| async move {
            let bytes = state.sync().blob(grant, &hash).await?;
            Ok::<_, crate::sync::SyncError>((p, bytes))
        })
        .buffer_unordered(BLOB_FETCHES)
        .try_collect()
        .await?;
    Ok((rev, files))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn contention_and_refusals_are_expected_store_failures_are_not() {
        assert_eq!(expected_refusal(&PushError::Busy), Some(ErrorKind::Other));
        assert_eq!(
            expected_refusal(&PushError::Invalid("the vault is full".into())),
            Some(ErrorKind::InvalidInput)
        );
        assert_eq!(
            expected_refusal(&PushError::IdReused),
            Some(ErrorKind::InvalidInput)
        );
        assert_eq!(expected_refusal(&PushError::MissingBlobs(Vec::new())), None);
        assert_eq!(expected_refusal(&PushError::WrongGrant(Action::Read)), None);
    }

    fn rev(n: u64) -> Rev {
        Rev::new(n).unwrap()
    }

    #[test]
    fn sizes_are_read_without_copying_content() {
        // R-3.10.11: `Fs::len` on the store answers from the held content, so listing
        // attachments never copies them (local files answer from the database, which reads
        // only their length: tests/db/cases/replicas.rs).
        let m = Mirror::new(VaultId::random());
        let a = VaultPath::new("attachments/a.png").unwrap();
        m.install(rev(1), BTreeMap::from([(a.clone(), vec![0; 42])]))
            .unwrap();
        assert_eq!(m.with_content(&a, <[u8]>::len), Some(42));
        assert_eq!(m.with_content(&path(1), <[u8]>::len), None);
        assert_eq!(m.content(&a), Some(vec![0; 42]));
    }

    fn path(n: u64) -> VaultPath {
        VaultPath::new(&format!("n{n}.md")).unwrap()
    }

    /// A mirror state cold-loaded at `loaded`, then changed at each revision up to `head`, the
    /// revision `r` changing `n<r>.md`.
    fn changed_up_to(loaded: u64, head: u64) -> MirrorState {
        let mut s = MirrorState {
            rev: rev(loaded),
            loaded: true,
            ..MirrorState::default()
        };
        for r in loaded + 1..=head {
            s.record(rev(r), vec![path(r)]);
        }
        s
    }

    // R-3.13.3: a session catches up path by path while the mirror remembers every revision
    // after it, and re-reads everything once it doesn't.
    #[test]
    fn changed_since_lists_paths_while_every_revision_is_remembered() {
        let s = changed_up_to(4, 7);
        assert_eq!(s.changed_since(rev(7)), Changes::Paths(Vec::new()));
        assert_eq!(s.changed_since(rev(6)), Changes::Paths(vec![path(7)]));
        // Exactly at the cold load: the oldest remembered revision is the one right after.
        assert_eq!(
            s.changed_since(rev(4)),
            Changes::Paths(vec![path(5), path(6), path(7)])
        );
        // One before it: revision 4 itself is not remembered.
        assert_eq!(s.changed_since(rev(3)), Changes::Everything);
        // A cold load with no change since: a session from before it re-reads everything.
        assert_eq!(
            changed_up_to(4, 4).changed_since(rev(2)),
            Changes::Everything
        );
    }

    #[test]
    fn changed_since_forgets_past_the_window() {
        let head = u64::try_from(CHANGED_WINDOW).unwrap() + 10;
        let s = changed_up_to(0, head);
        assert_eq!(s.changed.len(), CHANGED_WINDOW);
        // The oldest remembered revision is head - window + 1 = 11.
        assert_eq!(s.changed.first().map(|(r, _)| r.get()), Some(11));
        assert!(matches!(s.changed_since(rev(10)), Changes::Paths(p) if p.len() == CHANGED_WINDOW));
        assert_eq!(s.changed_since(rev(9)), Changes::Everything);
        assert_eq!(s.changed_since(Rev::ZERO), Changes::Everything);
    }

    proptest::proptest! {
        /// Whatever happened, a session never misses a change: it gets every path changed
        /// after the revision it saw, or is told to re-read everything.
        #[test]
        fn changed_since_never_misses_a_change(
            loaded in 0u64..5,
            changes in proptest::collection::vec(proptest::collection::vec(0u64..6, 0..3), 0..40),
            since in 0u64..50,
        ) {
            let mut s = MirrorState { rev: rev(loaded), loaded: true, ..MirrorState::default() };
            let mut history = Vec::new();
            for (i, touched) in changes.iter().enumerate() {
                let r = loaded + 1 + u64::try_from(i).unwrap();
                let paths: Vec<VaultPath> = touched.iter().map(|&n| path(n)).collect();
                history.push((r, paths.clone()));
                s.record(rev(r), paths);
            }
            match s.changed_since(rev(since)) {
                Changes::Everything => {}
                Changes::Paths(got) => {
                    for (r, paths) in &history {
                        if *r > since {
                            for p in paths {
                                proptest::prop_assert!(got.contains(p), "{p:?} changed at {r}");
                            }
                        }
                    }
                    // A session from before the cold load can't catch up path by path.
                    proptest::prop_assert!(since >= loaded);
                }
            }
        }
    }

    // R-3.13.3: a slow cold load that finishes after another one never takes the mirror back.
    #[test]
    fn a_late_cold_load_is_dropped() {
        let mirror = Mirror::new(VaultId::random());
        let p = VaultPath::new("a.md").unwrap();
        let at = |rev: u64, text: &str| {
            (
                Rev::new(rev).unwrap(),
                BTreeMap::from([(p.clone(), text.as_bytes().to_vec())]),
            )
        };
        let (rev, files) = at(6, "new");
        assert_eq!(mirror.install(rev, files), Ok(vec![p.clone()]));
        let (rev, files) = at(5, "old");
        assert_eq!(
            mirror.install(rev, files),
            Err((vec![p.clone()], Rev::new(6).unwrap()))
        );
        assert_eq!(mirror.rev(), Rev::new(6).unwrap());
        assert_eq!(
            mirror.state().files.get(&p).map(Vec::as_slice),
            Some(&b"new"[..])
        );
    }

    #[test]
    fn history_blobs_are_told_from_other_local_files() {
        let blob = format!("{}/{:064}", vault_core::history::BLOBS_DIR, 1);
        assert!(is_history_blob(&VaultPath::new(&blob).unwrap()));
        for other in [
            vault_core::history::LOG_PATH,
            ".allmend/local/x",
            &format!("{}x/{:064}", vault_core::history::BLOBS_DIR, 1),
        ] {
            assert!(!is_history_blob(&VaultPath::new(other).unwrap()), "{other}");
        }
    }

    // E9: inside the caller's scope a StoreFs failure is the caller's to log; outside it, and
    // after the scope ends however it ends, the StoreFs logs it itself.
    #[test]
    fn failures_are_the_caller_s_to_log_only_inside_its_scope() {
        assert!(!caller_reports());
        reported_by_caller(|| {
            assert!(caller_reports());
            reported_by_caller(|| assert!(caller_reports()));
            assert!(caller_reports(), "a nested scope keeps the outer one");
        });
        assert!(!caller_reports());
        let unwound = std::panic::catch_unwind(|| {
            reported_by_caller(|| std::panic::resume_unwind(Box::new("in the scope")));
        });
        assert!(unwound.is_err());
        assert!(!caller_reports(), "restored after a panic");
        // Per thread: another thread is not in this one's scope.
        reported_by_caller(|| {
            let other = std::thread::spawn(caller_reports).join().unwrap();
            assert!(!other);
        });
    }

    #[test]
    fn lock_keys_are_stable_and_per_vault() {
        let (a, b) = (VaultId::random(), VaultId::random());
        assert_eq!(lock_key(&a), lock_key(&a));
        assert_ne!(lock_key(&a), lock_key(&b));
    }
}
