// SPDX-License-Identifier: AGPL-3.0-or-later
//! Moving a vault between servers with its history (docs/proposals/app-sync.md §3.16, §Q21 (a);
//! docs/SPEC.md R-3.8.24): the history archive one server exports and another imports.
//!
//! **The archive** is JSON Lines (`application/x-ndjson`), one object per line with a `kind`:
//! first a `header` (`format`, `name`, `head`, `exported_at`, `source`), then a `blob` line per
//! content the old store still holds (`hash`, `content` in base64), then a `change` line per
//! revision 1 to `head`, each the store's log object as it is (`docs/spec/05-server.md` "Vault
//! store layout"). Blobs GC removed at the source (R-3.9.9) are simply absent.
//!
//! **An import** makes a new vault, reading the archive as it streams in: blobs go to the new
//! store as they come (hash-checked), changes are kept. Then [`plan`] decides what is replayed:
//! every change when every blob is there; otherwise the revisions up to the last one whose
//! versions are gone are folded into opening revisions that put the files as they were at that
//! point (`squashed`), and the rest is replayed as it was. An archive that lacks the current
//! content of a file is refused, as the move would lose it. Changes keep their actor, device and
//! time, except that a person or device of *this* server other than the importer is never named
//! by an archive: [`Identities::actor`] marks such ids as moved (`moved-<id>`), so an archive can
//! never put words in a local account's mouth.

use std::collections::{BTreeSet, HashMap, HashSet};

use axum::body::Bytes;
use base64::Engine as _;
use futures_util::{Stream, StreamExt as _, TryStreamExt as _};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use vault_core::sync::wire::{ActorKind, strict_ops};
use vault_store::{
    Actor, BlobHash, Change, DeviceId, Manifest, Op, Rev, Store, StoreError, VaultPath, VaultStore,
};

use crate::clock::Clock;
use crate::db::{Db, DbError, Vault};
use crate::handle::Handle;
use crate::ids::{DeviceTokenId, UserId, VaultId};

/// The archive format this server writes and reads.
pub const ARCHIVE_FORMAT: u32 = 1;
/// The archive's media type.
pub const ARCHIVE_MEDIA_TYPE: &str = "application/x-ndjson";
/// The most ops one opening revision puts (a push's limit, R-3.9.3).
pub const OPENING_OPS: usize = crate::sync::MAX_OPS;
/// How often, at most, an import under way marks its progress in the account database, in
/// seconds (R-3.8.24).
pub const IMPORT_TOUCH_SECS: i64 = 60;
/// An import that has not marked its progress for this long, in seconds, has stopped (a restart,
/// a dropped request): GC purges the store vault it was making (R-3.8.24).
pub const IMPORT_STALE_SECS: i64 = 3600;
/// The prefix an imported id of another person or device of this server gets.
pub const MOVED_PREFIX: &str = "moved-";
/// Room a line needs beyond its blob's base64 (the keys, the hash, the quotes).
const LINE_OVERHEAD: usize = 256;

/// The archive's first line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Header {
    /// [`ARCHIVE_FORMAT`].
    pub format: u32,
    /// The vault's name at the source.
    pub name: String,
    /// The source's head: the archive holds revisions 1 to `head`.
    pub head: Rev,
    /// When it was exported.
    pub exported_at: Timestamp,
    /// The server it came from (its public URL), for people reading the file.
    pub source: String,
}

/// A line as written.
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum LineOut<'a> {
    Header(&'a Header),
    Blob { hash: BlobHash, content: String },
    Change(&'a Change),
}

/// A change as an archive must spell it: every field known, ops strict (R-3.9.3's rules).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ChangeIn {
    rev: Rev,
    parent: Rev,
    actor: Actor,
    device: Option<DeviceId>,
    timestamp: Timestamp,
    #[serde(deserialize_with = "strict_ops")]
    ops: Vec<Op>,
    #[serde(default)]
    client_change_id: Option<String>,
    /// A live session's co-authors (R-3.6.177).
    #[serde(default)]
    coauthors: Vec<Actor>,
    /// A live session's id (R-3.6.177).
    #[serde(default)]
    session: Option<String>,
}

/// A line as read.
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum LineIn {
    Header(Header),
    Blob { hash: BlobHash, content: String },
    Change(ChangeIn),
}

/// Why an archive is not taken. Nothing is created when one is refused.
#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    /// The archive is malformed: what, and on which line (1-based) when it is about one.
    #[error("invalid archive{}: {detail}", line.map_or_default(|l| format!(" (line {l})")))]
    Invalid {
        /// The line, if the problem is in one.
        line: Option<u64>,
        /// What is wrong, in English.
        detail: String,
    },
    /// The archive lacks the current content of these files: importing it would lose them.
    #[error("the archive lacks the current content of {} file(s)", .0.len())]
    Incomplete(Vec<String>),
}

impl ArchiveError {
    fn at(line: u64, detail: impl Into<String>) -> Self {
        Self::Invalid {
            line: Some(line),
            detail: detail.into(),
        }
    }

    fn whole(detail: impl Into<String>) -> Self {
        Self::Invalid {
            line: None,
            detail: detail.into(),
        }
    }
}

/// The longest line an archive may have for blobs of at most `max_blob_bytes`.
#[must_use]
pub fn max_line_bytes(max_blob_bytes: usize) -> usize {
    max_blob_bytes.div_ceil(3).saturating_mul(4) + LINE_OVERHEAD
}

/// Splits a byte stream into lines as it arrives, never holding a line longer than its limit.
/// Empty lines (and a `\r` before a `\n`) are skipped.
#[derive(Debug)]
pub struct LineSplitter {
    buf: Vec<u8>,
    max: usize,
    number: u64,
}

impl LineSplitter {
    /// A splitter for lines of at most `max` bytes.
    #[must_use]
    pub const fn new(max: usize) -> Self {
        Self {
            buf: Vec::new(),
            max,
            number: 0,
        }
    }

    /// Takes the next chunk; returns the lines it completed with their numbers (1-based, counting
    /// empty lines too).
    ///
    /// # Errors
    /// A line longer than the limit.
    pub fn feed(&mut self, chunk: &[u8]) -> Result<Vec<(u64, Vec<u8>)>, ArchiveError> {
        let mut out = Vec::new();
        let mut rest = chunk;
        while let Some(end) = rest.iter().position(|b| *b == b'\n') {
            self.buf.extend_from_slice(&rest[..end]);
            rest = &rest[end + 1..];
            self.number += 1;
            self.check()?;
            let mut line = std::mem::take(&mut self.buf);
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            if !line.is_empty() {
                out.push((self.number, line));
            }
        }
        self.buf.extend_from_slice(rest);
        self.check()?;
        Ok(out)
    }

    /// The last line, when the stream did not end with a newline.
    ///
    /// # Errors
    /// A line longer than the limit.
    pub fn finish(mut self) -> Result<Option<(u64, Vec<u8>)>, ArchiveError> {
        if self.buf.is_empty() {
            return Ok(None);
        }
        self.number += 1;
        if self.buf.last() == Some(&b'\r') {
            self.buf.pop();
        }
        Ok((!self.buf.is_empty()).then_some((self.number, self.buf)))
    }

    fn check(&self) -> Result<(), ArchiveError> {
        if self.buf.len() > self.max {
            Err(ArchiveError::at(
                self.number + 1,
                "a line is longer than the largest file this server takes",
            ))
        } else {
            Ok(())
        }
    }
}

/// What an import replays: the opening state and the changes after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// The source revision whose files the opening revisions put (0: none, every change is
    /// replayed). The revisions up to it are folded, as some of their versions are gone.
    pub squashed: Rev,
    /// The files at `squashed`, every one of them with its content present.
    pub base: Manifest,
    /// When the revision `squashed` was made (`None` for 0): the opening revisions' time.
    pub squashed_at: Option<Timestamp>,
    /// The source's changes after `squashed`, as they were.
    pub replay: Vec<Change>,
}

/// Decides what an import replays from the archive's changes (revisions 1 to n, in order) and
/// which contents it holds: see the module docs. Every change is checked as a push would be
/// (it applies to the files before it, R-3.9.3, and the paths it creates follow R-3.9.5).
///
/// # Errors
/// [`ArchiveError::Invalid`] for a change out of order or one that does not apply;
/// [`ArchiveError::Incomplete`] when the head's content of some file is not in the archive.
pub fn plan(
    changes: Vec<Change>,
    present: &dyn Fn(&BlobHash) -> bool,
) -> Result<Plan, ArchiveError> {
    // The last revision that put a version the archive lacks: history before it can't be kept.
    let mut gone_through = 0_usize;
    let mut manifest = Manifest::new();
    for (i, change) in changes.iter().enumerate() {
        let n = i + 1;
        if change.rev.get() != n as u64 || change.validate().is_err() {
            return Err(ArchiveError::whole(format!(
                "change {n} is not revision {n} after revision {}",
                n - 1
            )));
        }
        if !(1..=crate::sync::MAX_OPS).contains(&change.ops.len()) {
            return Err(ArchiveError::whole(format!(
                "revision {n} has more ops than a push takes (1 to {})",
                crate::sync::MAX_OPS
            )));
        }
        let ops = &change.ops;
        if manifest.apply(ops).is_err() {
            return Err(ArchiveError::whole(format!(
                "revision {n} does not apply to the files before it"
            )));
        }
        if let Err(e) = crate::sync::check_paths(&manifest, ops) {
            return Err(ArchiveError::whole(format!("revision {n}: {e}")));
        }
        if change.put_hashes().iter().any(|h| !present(h)) {
            gone_through = n;
        }
    }
    let head = manifest;
    // From there, the first revision whose files are all present is the opening state.
    let mut state = Manifest::new();
    let mut missing: BTreeSet<VaultPath> = BTreeSet::new();
    let mut squashed = 0_usize;
    for (i, change) in changes.iter().enumerate() {
        let n = i + 1;
        if n > gone_through && missing.is_empty() {
            break;
        }
        // Applied above already, so this cannot fail.
        let _ = state.apply(&change.ops);
        for path in touched(&change.ops) {
            match state.get(path) {
                Some(hash) if !present(&hash) => missing.insert(path.clone()),
                _ => missing.remove(path),
            };
        }
        squashed = n;
    }
    if !missing.is_empty() {
        // Only reached when the head itself lacks contents.
        let lost: Vec<String> = head
            .iter()
            .filter(|(_, h)| !present(h))
            .map(|(p, _)| p.as_str().to_owned())
            .collect();
        return Err(ArchiveError::Incomplete(lost));
    }
    let squashed_at = squashed.checked_sub(1).map(|i| changes[i].timestamp);
    let replay = changes.into_iter().skip(squashed).collect();
    Ok(Plan {
        squashed: Rev::new(squashed as u64).unwrap_or(Rev::ZERO),
        base: state,
        squashed_at,
        replay,
    })
}

fn touched(ops: &[Op]) -> Vec<&VaultPath> {
    ops.iter()
        .flat_map(|op| match op {
            Op::Put { path, .. } | Op::Delete { path, .. } => vec![path],
            Op::Rename { from, to, .. } => vec![from, to],
        })
        .collect()
}

/// Who an archive's people and devices are on this server, for [`Identities::actor`].
#[derive(Debug, Clone, Default)]
pub struct Identities {
    /// The importer.
    pub importer: Option<UserId>,
    /// Ids of accounts of this server.
    pub users: HashSet<String>,
    /// Ids of device tokens of this server, with the account each was issued to.
    pub devices: HashMap<String, String>,
}

impl Identities {
    /// Looks up every user and device id the changes name, their co-authors included.
    ///
    /// # Errors
    /// Database failures.
    pub async fn load(db: &Db, importer: &UserId, changes: &[Change]) -> Result<Self, DbError> {
        let mut users = HashSet::new();
        let mut devices = HashMap::new();
        let mut seen = HashSet::new();
        for change in changes {
            let mut ids: Vec<(ActorKind, &str)> = vec![(change.actor.kind(), change.actor.id())];
            if let Some(device) = &change.device {
                ids.push((ActorKind::Device, device.as_str()));
            }
            // A session's co-authors are named as the actors are (R-3.8.24), so they are
            // looked up the same way.
            ids.extend(change.coauthors.iter().map(|c| (c.kind(), c.id())));
            for (kind, id) in ids {
                if !seen.insert((kind, id.to_owned())) {
                    continue;
                }
                match kind {
                    ActorKind::User => {
                        if let Some(user) = UserId::parse(id)
                            && db.user_exists(&user).await?
                        {
                            users.insert(id.to_owned());
                        }
                    }
                    ActorKind::Device => {
                        if let Some(device) = DeviceTokenId::parse(id)
                            && let Some(owner) = db.device_owner(&device).await?
                        {
                            devices.insert(id.to_owned(), owner.as_str().to_owned());
                        }
                    }
                    ActorKind::Agent => {}
                }
            }
        }
        Ok(Self {
            importer: Some(importer.clone()),
            users,
            devices,
        })
    }

    fn is_importer(&self, user: &str) -> bool {
        self.importer.as_ref().is_some_and(|i| i.as_str() == user)
    }

    /// Whether `id` names a person (`user`) or device of this server other than the importer
    /// (and the importer's own devices).
    fn is_someone_else(&self, kind: ActorKind, id: &str) -> bool {
        match kind {
            ActorKind::User => self.users.contains(id) && !self.is_importer(id),
            ActorKind::Device => self
                .devices
                .get(id)
                .is_some_and(|owner| !self.is_importer(owner)),
            ActorKind::Agent => false,
        }
    }

    /// The actor and device an imported change is recorded with: as they were, except that a
    /// person or device of this server other than the importer becomes `moved-<id>`. Agents'
    /// names stay: they are no account (R-3.9.14 lets any device vouch for one).
    #[must_use]
    pub fn actor(&self, actor: &Actor, device: Option<&DeviceId>) -> (Actor, Option<DeviceId>) {
        let moved = |id: &str| format!("{MOVED_PREFIX}{id}");
        let actor = if self.is_someone_else(actor.kind(), actor.id()) {
            Actor::new(actor.kind(), &moved(actor.id())).unwrap_or_else(|_| actor.clone())
        } else {
            actor.clone()
        };
        let device = device.map(|d| {
            if self.is_someone_else(ActorKind::Device, d.as_str()) {
                moved(d.as_str()).parse().unwrap_or_else(|_| d.clone())
            } else {
                d.clone()
            }
        });
        (actor, device)
    }
}

/// The changes an import commits: the opening revisions (the importer's, at the squashed
/// revision's time, putting the base's files in path order, at most [`OPENING_OPS`] each), then
/// the replayed changes renumbered after them, their actors as [`Identities::actor`] says.
#[must_use]
pub fn commits(
    plan: &Plan,
    importer: &Actor,
    device: Option<&DeviceId>,
    ids: &Identities,
) -> Vec<Change> {
    let at = plan.squashed_at.unwrap_or(Timestamp::UNIX_EPOCH);
    let puts: Vec<Op> = plan
        .base
        .iter()
        .map(|(path, hash)| Op::Put {
            path: path.clone(),
            hash: *hash,
            base_hash: None,
        })
        .collect();
    let mut out: Vec<Change> = Vec::new();
    let mut rev = Rev::ZERO;
    let next = |rev: &mut Rev| {
        let parent = *rev;
        *rev = rev.next().unwrap_or(Rev::MAX);
        (*rev, parent)
    };
    for chunk in puts.chunks(OPENING_OPS) {
        let (r, parent) = next(&mut rev);
        out.push(Change {
            rev: r,
            parent,
            actor: importer.clone(),
            device: device.cloned(),
            timestamp: at,
            ops: chunk.to_vec(),
            client_change_id: None,
            coauthors: Vec::new(),
            session: None,
        });
    }
    for change in &plan.replay {
        let (r, parent) = next(&mut rev);
        let (actor, device) = ids.actor(&change.actor, change.device.as_ref());
        // A live session's co-authors are named as the actors are (R-3.6.177), and kept in the
        // shape a push records: sorted by their text, each once, the writer left out (R-3.9.14).
        let mut coauthors: Vec<Actor> = change
            .coauthors
            .iter()
            .map(|c| ids.actor(c, None).0)
            .filter(|c| *c != actor)
            .collect();
        coauthors.sort_by_key(ToString::to_string);
        coauthors.dedup();
        out.push(Change {
            rev: r,
            parent,
            actor,
            device,
            timestamp: change.timestamp,
            ops: change.ops.clone(),
            client_change_id: change.client_change_id.clone(),
            coauthors,
            session: change.session.clone(),
        });
    }
    out
}

/// Why an export stream stopped.
#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    /// The vault store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// A line could not be written (a bug: every part serialises).
    #[error("an archive line could not be written: {0}")]
    Json(#[from] serde_json::Error),
}

/// One archive line, with its newline.
fn line(out: &LineOut<'_>) -> Result<Bytes, ExportError> {
    let mut bytes = serde_json::to_vec(out)?;
    bytes.push(b'\n');
    Ok(Bytes::from(bytes))
}

/// A vault's history archive as a stream of lines (R-3.8.24): the header, every content the
/// store still holds, then every change up to `upto` (the head when `None`; the command line
/// passes the revision whose files it wrote beside the archive, so both describe one state).
/// The log is read first (it is small); each content is read when its line is due, so at most
/// one is in memory.
///
/// # Errors
/// Store failures reading the log; later ones end the stream with an error.
pub async fn export(
    vault: VaultStore,
    name: &str,
    source: &str,
    now: Timestamp,
    upto: Option<Rev>,
) -> Result<impl Stream<Item = Result<Bytes, ExportError>> + Send + 'static, StoreError> {
    let changes: Vec<Change> = vault.log_after(Rev::ZERO, upto).try_collect().await?;
    let head = changes.last().map_or(Rev::ZERO, |c| c.rev);
    let mut hashes: Vec<BlobHash> = changes.iter().flat_map(Change::put_hashes).collect();
    hashes.sort_unstable();
    hashes.dedup();
    let header = Header {
        format: ARCHIVE_FORMAT,
        name: name.to_owned(),
        head,
        exported_at: now,
        source: source.to_owned(),
    };
    let first = futures_util::stream::once(std::future::ready(line(&LineOut::Header(&header))));
    let blobs = futures_util::stream::iter(hashes)
        .then(move |hash| {
            let vault = vault.clone();
            async move {
                match vault.get_blob(&hash).await {
                    Ok(content) => {
                        let content = base64::engine::general_purpose::STANDARD.encode(content);
                        line(&LineOut::Blob { hash, content }).map(Some)
                    }
                    // Removed by GC at the source (R-3.9.9): the archive simply lacks it.
                    Err(StoreError::BlobNotFound { .. }) => Ok(None),
                    Err(e) => Err(e.into()),
                }
            }
        })
        .try_filter_map(|l| std::future::ready(Ok(l)));
    let rest = futures_util::stream::iter(changes).map(|c| line(&LineOut::Change(&c)));
    Ok(first.chain(blobs).chain(rest))
}

/// A file read in chunks, as an import's body (the command line's `import`).
pub fn file_chunks(
    file: std::fs::File,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
    futures_util::stream::unfold(Some(file), |file| async move {
        let mut file = file?;
        let mut buf = vec![0_u8; 64 * 1024];
        match std::io::Read::read(&mut file, &mut buf) {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                Some((Ok(Bytes::from(buf)), Some(file)))
            }
            Err(e) => Some((Err(e), None)),
        }
    })
}

/// Makes `dir` for an export, or takes it when it exists and is empty.
///
/// # Errors
/// It exists and holds something, or cannot be made.
pub fn empty_folder(dir: &std::path::Path) -> std::io::Result<()> {
    match std::fs::read_dir(dir) {
        Ok(mut entries) => {
            if entries.next().is_some() {
                return Err(std::io::Error::other(format!(
                    "{} is not empty",
                    dir.display()
                )));
            }
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => std::fs::create_dir_all(dir),
        Err(e) => Err(e),
    }
}

/// Writes a vault file under `root`, making its folders. Only a portable path (R-3.1.1) is
/// written, so nothing lands outside `root`.
///
/// # Errors
/// A path that is not portable; IO failures.
pub fn write_file(root: &std::path::Path, path: &VaultPath, content: &[u8]) -> std::io::Result<()> {
    let portable = path
        .to_portable()
        .ok_or_else(|| std::io::Error::other(format!("{path} is not a portable path")))?;
    let mut target = root.to_path_buf();
    for part in portable.as_str().split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err(std::io::Error::other(format!(
                "{path} is not a portable path"
            )));
        }
        target.push(part);
    }
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(target, content)
}

/// Why an import failed. Nothing is left behind: the new store vault is removed again (or, when
/// the import stops part-way, by GC: [`IMPORT_STALE_SECS`]).
#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    /// The archive is refused.
    #[error(transparent)]
    Archive(#[from] ArchiveError),
    /// The body could not be read.
    #[error("the archive could not be read: {0}")]
    Body(String),
    /// A content's bytes do not hash to the hash it was given under.
    #[error("a content does not match its hash (line {0})")]
    HashMismatch(u64),
    /// The archive's changes are more than `[sync] max_import_history_bytes` lets one import
    /// hold.
    #[error("the archive's history is larger than this server takes in one import")]
    TooLarge,
    /// The import stopped making progress for so long that GC took it as stopped.
    #[error("the import was taken as stopped and its store vault removed")]
    Abandoned,
    /// The vault store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The account database refused (a quota) or failed.
    #[error(transparent)]
    Db(#[from] crate::db::StoreError),
}

impl From<DbError> for ImportError {
    fn from(e: DbError) -> Self {
        Self::Db(e.into())
    }
}

/// What an import made.
#[derive(Debug, Clone)]
pub struct Imported {
    /// The new vault's account record.
    pub vault: Vault,
    /// Its head revision.
    pub head: Rev,
    /// The source revision the opening revisions stand for (0: every change kept).
    pub squashed: Rev,
}

/// Who imports: the new vault's account owner, and the device they import from.
#[derive(Debug, Clone)]
pub struct Importer {
    /// The account the vault belongs to.
    pub user: UserId,
    /// Its handle in the new vault.
    pub handle: Handle,
    /// The device token the import came through (none from the command line).
    pub device: Option<DeviceTokenId>,
}

/// What an import needs of the server.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// `[sync] max_blob_bytes`.
    pub max_blob_bytes: usize,
    /// `[sync] snapshot_every`.
    pub snapshot_every: u64,
    /// `[sync] max_import_history_bytes`: the most bytes of change lines one import holds.
    pub max_history_bytes: usize,
    /// `[hosted]`: the vaults and the storage the owner may have (R-3.8.21).
    pub quotas: crate::config::HostedConfig,
}

/// Imports an archive as a new vault of `who` (R-3.8.24), named `name` or as the archive says.
/// The vault is made in the store first and its account record last, so a refusal at any point
/// leaves nothing: the store vault is removed again (as R-3.9.1 does for a creation). An import
/// row in the account database stands for the store vault until the record is written, and is
/// touched as the import makes progress, so one stopped part-way (a restart, a dropped future)
/// is purged by GC once [`IMPORT_STALE_SECS`] pass ([`purge_stopped_imports`]).
///
/// # Errors
/// [`ImportError`].
pub async fn import<S, E>(
    db: &Db,
    store: &Store,
    who: &Importer,
    name: Option<&str>,
    body: S,
    limits: Limits,
    clock: &Clock,
) -> Result<Imported, ImportError>
where
    S: Stream<Item = Result<Bytes, E>> + Send,
    E: std::fmt::Display,
{
    crate::db::Quota::VaultsPerAccount.check(
        limits.quotas.vaults_per_account,
        db.owned_vault_count(&who.user).await?,
    )?;
    // What the owner stores already, so an archive past the storage quota is refused as it is
    // read, before the rest of it is stored; the record checks again under the account's lock.
    let storage_used = match limits.quotas.storage_per_account {
        Some(_) => db.storage_used(&who.user).await?,
        None => 0,
    };
    let id = VaultId::random();
    let vault = store.vault(id.as_str().parse().map_err(|_| StoreError::VaultNotFound)?);
    let now = clock.now();
    db.begin_import(&id, now).await?;
    let into = Target {
        db,
        vault: &vault,
        id: &id,
        who,
        limits,
        clock,
        touched: std::sync::atomic::AtomicI64::new(now),
        storage_used,
    };
    let created = Timestamp::from_second(now).unwrap_or(Timestamp::UNIX_EPOCH);
    let outcome = match vault.create(created).await {
        Ok(_) => fill(&into, name, body).await,
        Err(e) => Err(e.into()),
    };
    if outcome.is_err() {
        match vault.purge().await {
            // Its row goes too; one left (a failure here) only makes GC purge nothing again.
            Ok(_) => {
                if let Err(e) = db.end_import(&id).await {
                    tracing::debug!(vault_id = %id, error = %e, "a refused import's row stays for GC");
                }
            }
            // Its row stays (finish_import ends it only with the account record), so GC purges it.
            Err(purge) => {
                tracing::error!(vault_id = %id, error = %purge, "a refused import left its store vault; GC removes it later");
            }
        }
    }
    outcome
}

/// Purges the store vaults of imports that stopped part-way: their rows untouched for
/// [`IMPORT_STALE_SECS`] at `now`. A row is claimed before its store vault is purged, so an
/// import that comes back to life finds it claimed and stops ([`ImportError::Abandoned`]), and
/// deleted only once the purge succeeded, so a purge that fails is tried again on the next pass;
/// a vault with an account record is never purged. Returns how many were purged.
///
/// # Errors
/// The first failure; the rest are tried again on the next pass.
pub async fn purge_stopped_imports(
    db: &Db,
    sync: &crate::sync::Sync,
    now: i64,
) -> Result<usize, ImportError> {
    let cutoff = now.saturating_sub(IMPORT_STALE_SECS);
    let mut purged = 0;
    for id in db.stale_imports(cutoff).await? {
        if !db.take_stale_import(&id, cutoff).await? {
            continue;
        }
        if !db.vault_recorded(&id).await? {
            let removed = sync.purge_vault(&id).await?;
            tracing::info!(vault_id = %id, removed, "a stopped import's store vault purged");
            purged += 1;
        }
        db.finish_stale_import(&id).await?;
    }
    Ok(purged)
}

/// Where an import goes: the store vault just made, for whom, within which limits.
struct Target<'a> {
    db: &'a Db,
    vault: &'a VaultStore,
    id: &'a VaultId,
    who: &'a Importer,
    limits: Limits,
    clock: &'a Clock,
    /// When the import's row was last touched.
    touched: std::sync::atomic::AtomicI64,
    /// The bytes the owner stored before the import.
    storage_used: i64,
}

impl Target<'_> {
    /// Marks the import as making progress, at most every [`IMPORT_TOUCH_SECS`].
    async fn progress(&self) -> Result<(), ImportError> {
        use std::sync::atomic::Ordering;
        let now = self.clock.now();
        if now.saturating_sub(self.touched.load(Ordering::Relaxed)) < IMPORT_TOUCH_SECS {
            return Ok(());
        }
        self.touched.store(now, Ordering::Relaxed);
        if self.db.touch_import(self.id, now).await? {
            Ok(())
        } else {
            Err(ImportError::Abandoned)
        }
    }
}

async fn fill<S, E>(into: &Target<'_>, name: Option<&str>, body: S) -> Result<Imported, ImportError>
where
    S: Stream<Item = Result<Bytes, E>> + Send,
    E: std::fmt::Display,
{
    let Target {
        db,
        vault,
        id,
        who,
        limits,
        ..
    } = into;
    let (header, changes, stored) = read(into, body).await?;
    let present: HashSet<BlobHash> = stored.iter().map(|(hash, _)| *hash).collect();
    let name = match name {
        Some(n) => n.to_owned(),
        None => header.name.trim().to_owned(),
    };
    if !crate::http::valid_display_name(&name) {
        return Err(ArchiveError::whole("the vault's name must be 1 to 100 characters").into());
    }
    // A replay of the whole history: off the async workers, so other requests aren't held up.
    let plan = tokio::task::spawn_blocking(move || plan(changes, &|h| present.contains(h)))
        .await
        .unwrap_or_else(|e| std::panic::resume_unwind(e.into_panic()))?;
    let ids = Identities::load(db, &who.user, &plan.replay).await?;
    let importer = Actor::new(ActorKind::User, who.user.as_str())
        .map_err(|_| ArchiveError::whole("the importer is not an actor"))?;
    let device: Option<DeviceId> = who.device.as_ref().and_then(|d| d.as_str().parse().ok());
    let commits = commits(&plan, &importer, device.as_ref(), &ids);
    let mut head = Rev::ZERO;
    for change in &commits {
        vault.commit(change).await?;
        head = change.rev;
        crate::sync::snapshot_if_due(vault, change.rev, limits.snapshot_every).await;
        into.progress().await?;
    }
    // The row goes with the account record, in one transaction: once both are in GC never takes
    // the store vault, a row GC claimed already means the store vault is being purged, and a
    // failure leaves the row for GC (review finding open#1).
    let now = into.clock.now();
    let Some(record) = db
        .finish_import(
            id,
            &who.user,
            &name,
            &who.handle,
            &stored,
            limits.quotas,
            now,
        )
        .await?
    else {
        return Err(ImportError::Abandoned);
    };
    tracing::info!(vault_id = %id, head = head.get(), squashed = plan.squashed.get(), "vault imported");
    Ok(Imported {
        vault: record,
        head,
        squashed: plan.squashed,
    })
}

/// Reads the archive: its header, its changes, and the contents it holds (each once, with its
/// size), stored as they come.
async fn read<S, E>(
    into: &Target<'_>,
    body: S,
) -> Result<(Header, Vec<Change>, Vec<(BlobHash, u64)>), ImportError>
where
    S: Stream<Item = Result<Bytes, E>> + Send,
    E: std::fmt::Display,
{
    let (vault, limits) = (into.vault, &into.limits);
    let mut splitter = LineSplitter::new(max_line_bytes(limits.max_blob_bytes));
    let mut reader = Reader {
        storage_used: into.storage_used,
        ..Reader::default()
    };
    let mut body = std::pin::pin!(body);
    while let Some(chunk) = body.next().await {
        let chunk = chunk.map_err(|e| ImportError::Body(e.to_string()))?;
        for (number, bytes) in splitter.feed(&chunk)? {
            reader.take(vault, number, &bytes, limits).await?;
        }
        into.progress().await?;
    }
    if let Some((number, bytes)) = splitter.finish()? {
        reader.take(vault, number, &bytes, limits).await?;
    }
    let header = reader
        .header
        .ok_or_else(|| ArchiveError::whole("the archive is empty"))?;
    if reader.changes.len() as u64 != header.head.get() {
        return Err(ArchiveError::whole(format!(
            "the archive holds {} of its {} revisions: it was cut short",
            reader.changes.len(),
            header.head.get()
        ))
        .into());
    }
    Ok((header, reader.changes, reader.stored))
}

#[derive(Default)]
struct Reader {
    header: Option<Header>,
    changes: Vec<Change>,
    present: HashSet<BlobHash>,
    /// The contents stored, each once, with its size (R-3.8.21).
    stored: Vec<(BlobHash, u64)>,
    /// The bytes the owner stored before the import plus the contents stored so far.
    storage_used: i64,
    /// The bytes of the change lines read so far: what the changes held take, near enough.
    history_bytes: usize,
}

impl Reader {
    async fn take(
        &mut self,
        vault: &VaultStore,
        number: u64,
        bytes: &[u8],
        limits: &Limits,
    ) -> Result<(), ImportError> {
        let max_blob_bytes = limits.max_blob_bytes;
        let parsed: LineIn = serde_json::from_slice(bytes)
            .map_err(|e| ArchiveError::at(number, format!("not an archive line: {e}")))?;
        match (parsed, &self.header) {
            (LineIn::Header(header), None) => {
                if header.format != ARCHIVE_FORMAT {
                    return Err(ArchiveError::at(
                        number,
                        format!("format {} is not one this server reads", header.format),
                    )
                    .into());
                }
                self.header = Some(header);
            }
            (_, None) => return Err(ArchiveError::at(number, "the header must come first").into()),
            (LineIn::Header(_), Some(_)) => {
                return Err(ArchiveError::at(number, "a second header").into());
            }
            (LineIn::Blob { hash, content }, Some(_)) => {
                let content = base64::engine::general_purpose::STANDARD
                    .decode(content)
                    .map_err(|_| ArchiveError::at(number, "a content that is not base64"))?;
                if content.len() > max_blob_bytes {
                    return Err(
                        ArchiveError::at(number, "a file larger than this server takes").into(),
                    );
                }
                let size = u64::try_from(content.len()).unwrap_or(u64::MAX);
                let new = !self.present.contains(&hash);
                let adding = if new {
                    i64::try_from(size).unwrap_or(i64::MAX)
                } else {
                    0
                };
                crate::db::Quota::check_storage(
                    limits.quotas.storage_per_account,
                    self.storage_used,
                    adding,
                )?;
                match vault.put_blob(&hash, content).await {
                    Ok(()) => {}
                    Err(StoreError::BlobHashMismatch { .. }) => {
                        return Err(ImportError::HashMismatch(number));
                    }
                    Err(e) => return Err(e.into()),
                }
                if new {
                    self.present.insert(hash);
                    self.stored.push((hash, size));
                    self.storage_used = self.storage_used.saturating_add(adding);
                }
            }
            (LineIn::Change(c), Some(header)) => {
                let head = header.head;
                self.take_change(number, bytes.len(), c, head, limits)?;
            }
        }
        Ok(())
    }

    /// A change line (`bytes` long, a change of a vault whose head is `head`): held, checked as
    /// a push is, its co-authors and session kept as a push records them (R-3.6.177).
    fn take_change(
        &mut self,
        number: u64,
        bytes: usize,
        c: ChangeIn,
        head: Rev,
        limits: &Limits,
    ) -> Result<(), ImportError> {
        // Held until the whole archive is in: bounded by the header's head, a push's
        // ops per change and the server's limit, before any of it is kept.
        if self.changes.len() as u64 >= head.get() {
            return Err(ArchiveError::at(number, "more changes than the header's head").into());
        }
        if !(1..=crate::sync::MAX_OPS).contains(&c.ops.len()) {
            return Err(ArchiveError::at(
                number,
                format!("a change must have 1 to {} ops", crate::sync::MAX_OPS),
            )
            .into());
        }
        self.history_bytes = self.history_bytes.saturating_add(bytes);
        if self.history_bytes > limits.max_history_bytes {
            return Err(ImportError::TooLarge);
        }
        if c.client_change_id
            .as_deref()
            .is_some_and(|id| !crate::http::valid_client_change_id(id))
        {
            return Err(ArchiveError::at(number, "a client change id that is not one").into());
        }
        // A live session's co-authors and session as a push may state them, kept as a
        // push records them: sorted, each once, the writer left out (R-3.6.177, R-3.9.14); an
        // agent co-author only on a change from a device, which vouched for it.
        let (coauthors, session) = vault_core::sync::pushed_coauthors(
            &c.actor,
            &c.coauthors,
            c.session.as_deref(),
            c.device.is_some(),
        )
        .map_err(|_| {
            ArchiveError::at(number, "co-authors or a session that no push could state")
        })?;
        self.changes.push(Change {
            rev: c.rev,
            parent: c.parent,
            actor: c.actor,
            device: c.device,
            timestamp: c.timestamp,
            ops: c.ops,
            client_change_id: c.client_change_id,
            coauthors,
            session,
        });
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests;
