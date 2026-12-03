// SPDX-License-Identifier: AGPL-3.0-or-later
//! The vault store on S3: connecting with the conditional-write probe, vaults, blobs, commits,
//! reading the log, manifests and snapshots (`docs/SPEC.md` 3.5).

use std::sync::Arc;

use futures_util::{StreamExt, TryStreamExt};
use jiff::Timestamp;
use object_store::aws::{AmazonS3, AmazonS3Builder, S3ConditionalPut};
use object_store::path::Path;
use object_store::{ObjectMeta, ObjectStore, ObjectStoreExt, PutMode, PutOptions, PutPayload};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tracing::{debug, instrument};

use crate::config::S3Config;
use crate::error::StoreError;
use crate::keys::{self, VaultKeys};
use crate::model::{
    BlobHash, Change, ChangeIds, FORMAT_VERSION, Manifest, Rev, Snapshot, VaultId, VaultMeta,
};

/// How many requests one operation keeps in flight (blob checks, log reads).
const CONCURRENCY: usize = 16;

/// How many log objects one page of [`VaultStore::log_after`] reads.
const LOG_PAGE: usize = 1000;

/// A connected S3 store that passed the conditional-write probe. Cheap to clone.
#[derive(Debug, Clone)]
pub struct Store {
    s3: Arc<AmazonS3>,
    prefix: String,
}

impl Store {
    /// Builds the client and runs the conditional-write probe ([`Store::probe`]): a `Store`
    /// exists only for a store that orders commits (R-3.5.8).
    ///
    /// # Errors
    /// [`StoreError::Config`] for an unusable configuration,
    /// [`StoreError::ConditionalWritesUnsupported`] when the probe fails, and
    /// [`StoreError::Backend`] when the store cannot be reached.
    #[instrument(level = "info", name = "vault_store.connect", skip_all,
        fields(bucket = %cfg.bucket, endpoint = %cfg.endpoint))]
    pub async fn connect(cfg: &S3Config) -> Result<Self, StoreError> {
        let prefix = cfg.validate()?;
        let mut builder = AmazonS3Builder::new()
            .with_endpoint(&cfg.endpoint)
            .with_bucket_name(&cfg.bucket)
            .with_region(&cfg.region)
            .with_allow_http(cfg.allow_http)
            .with_virtual_hosted_style_request(!cfg.path_style)
            // The default, set explicitly: PutMode::Create sends `If-None-Match: *`.
            .with_conditional_put(S3ConditionalPut::ETagMatch);
        if let Some(c) = &cfg.credentials {
            builder = builder
                .with_access_key_id(&c.access_key_id)
                .with_secret_access_key(c.secret_access_key.expose());
            if let Some(token) = &c.session_token {
                builder = builder.with_token(token.expose());
            }
        }
        let store = Self {
            s3: Arc::new(builder.build()?),
            prefix,
        };
        store.probe().await?;
        Ok(store)
    }

    /// The conditional-write probe: writes a fresh probe key twice with a create-only write
    /// and requires the second write to be refused, then removes the key (R-3.5.8).
    ///
    /// # Errors
    /// [`StoreError::ConditionalWritesUnsupported`] when the store accepts the second write or
    /// does not support create-only writes; [`StoreError::Backend`] otherwise.
    #[instrument(level = "info", name = "vault_store.probe", skip_all)]
    pub async fn probe(&self) -> Result<(), StoreError> {
        let key = keys::probe(&self.prefix, rand::random());
        let first = create_only(&self.s3, &key, b"probe".to_vec()).await?;
        let second = create_only(&self.s3, &key, b"probe".to_vec()).await;
        self.s3.delete(&key).await?;
        match (first, second?) {
            (Created::New, Created::Existed) => Ok(()),
            _ => Err(StoreError::ConditionalWritesUnsupported),
        }
    }

    /// The store of one vault.
    #[must_use]
    pub fn vault(&self, id: VaultId) -> VaultStore {
        VaultStore {
            s3: Arc::clone(&self.s3),
            keys: VaultKeys::new(&self.prefix, &id),
            id,
        }
    }
}

/// Whether a create-only write made the object or found it there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Created {
    New,
    Existed,
}

pub(crate) async fn create_only(
    s3: &AmazonS3,
    key: &Path,
    bytes: Vec<u8>,
) -> Result<Created, StoreError> {
    let opts = PutOptions {
        mode: PutMode::Create,
        ..PutOptions::default()
    };
    match s3.put_opts(key, PutPayload::from(bytes), opts).await {
        Ok(_) => Ok(Created::New),
        Err(object_store::Error::AlreadyExists { .. }) => Ok(Created::Existed),
        Err(object_store::Error::NotImplemented { .. }) => {
            Err(StoreError::ConditionalWritesUnsupported)
        }
        Err(e) => Err(e.into()),
    }
}

/// Whether [`VaultStore::write_snapshot`] wrote the snapshot or found the same one there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotOutcome {
    /// The snapshot was written.
    Created,
    /// An identical snapshot existed already.
    AlreadyExisted,
}

#[derive(Serialize)]
struct LogFileOut<'a> {
    format: u32,
    #[serde(flatten)]
    change: &'a Change,
}

#[derive(Deserialize)]
struct LogFileIn {
    format: u32,
    #[serde(flatten)]
    change: Change,
}

/// One vault in the store. Cheap to clone.
#[derive(Debug, Clone)]
pub struct VaultStore {
    pub(crate) s3: Arc<AmazonS3>,
    pub(crate) keys: VaultKeys,
    pub(crate) id: VaultId,
}

impl VaultStore {
    /// The vault's id.
    #[must_use]
    pub const fn id(&self) -> &VaultId {
        &self.id
    }

    /// Creates the vault: writes `vault.json` once with a create-only write (R-3.5.1).
    ///
    /// # Errors
    /// [`StoreError::VaultExists`] when it exists already.
    #[instrument(level = "debug", name = "vault_store.create", skip_all, fields(vault = %self.id))]
    pub async fn create(&self, created: Timestamp) -> Result<VaultMeta, StoreError> {
        let meta = VaultMeta {
            format: FORMAT_VERSION,
            vault_id: self.id.clone(),
            created,
        };
        match create_only(&self.s3, &self.keys.meta(), to_json(&meta)?).await? {
            Created::New => Ok(meta),
            Created::Existed => Err(StoreError::VaultExists),
        }
    }

    /// Reads `vault.json`.
    ///
    /// # Errors
    /// [`StoreError::VaultNotFound`]; [`StoreError::Corrupt`] when it is malformed, of an
    /// unknown format, or names another vault.
    #[instrument(level = "debug", name = "vault_store.meta", skip_all, fields(vault = %self.id))]
    pub async fn meta(&self) -> Result<VaultMeta, StoreError> {
        let key = self.keys.meta();
        let bytes = get(&self.s3, &key)
            .await?
            .ok_or(StoreError::VaultNotFound)?;
        let meta: VaultMeta = decode(&key, &bytes)?;
        check_format(&key, meta.format)?;
        if meta.vault_id != self.id {
            return Err(StoreError::corrupt(&key, &"names another vault"));
        }
        Ok(meta)
    }

    /// Removes every object of the vault from the store (R-3.8.12: a deleted vault's data is
    /// purged): blobs, trash, log, snapshots, GC leases, and `vault.json` last, so a purge that
    /// fails part-way leaves a vault that a later purge finishes. Purging a vault that is not
    /// there removes nothing. Returns how many objects it removed. The caller makes sure
    /// nothing writes to the vault any more (its account record is deleted).
    ///
    /// # Errors
    /// [`StoreError::Backend`] when the store fails; what was removed stays removed.
    #[instrument(level = "info", name = "vault_store.purge", skip_all, fields(vault = %self.id))]
    pub async fn purge(&self) -> Result<u64, StoreError> {
        let meta = self.keys.meta();
        let skip = meta.clone();
        // Streamed straight from the listing into the bulk delete (S3 `DeleteObjects`, up to
        // 1000 keys a request), so the key list is never held in memory.
        let locations = self
            .s3
            .list(Some(&self.keys.root_dir()))
            .map_ok(|m| m.location)
            .try_filter(move |k| futures_util::future::ready(*k != skip))
            .boxed();
        let mut deletes = self.s3.delete_stream(locations);
        let mut removed = 0_u64;
        while let Some(done) = deletes.next().await {
            match done {
                Ok(_) => removed += 1,
                // Removed by someone else in the meantime: already gone.
                Err(object_store::Error::NotFound { .. }) => {}
                Err(e) => return Err(e.into()),
            }
        }
        if exists(&self.s3, &meta).await? {
            delete(&self.s3, &meta).await?;
            removed += 1;
        }
        debug!(removed, "vault purged");
        Ok(removed)
    }

    /// Stores a blob under its hash after checking the content hashes to it (R-3.5.2).
    /// Idempotent: storing an existing blob again succeeds.
    ///
    /// # Errors
    /// [`StoreError::BlobHashMismatch`] when `content` does not hash to `hash`.
    #[instrument(level = "debug", name = "vault_store.put_blob", skip_all,
        fields(vault = %self.id, blob = %hash, bytes = content.len()))]
    pub async fn put_blob(&self, hash: &BlobHash, content: Vec<u8>) -> Result<(), StoreError> {
        verify(hash, &content)?;
        create_only(&self.s3, &self.keys.blob(hash), content).await?;
        Ok(())
    }

    /// Reads a blob and checks its content hashes to its address (R-3.5.2). A blob GC moved to
    /// the trash is still served from there (R-3.5.9).
    ///
    /// # Errors
    /// [`StoreError::BlobNotFound`]; [`StoreError::BlobHashMismatch`] for corrupted content.
    #[instrument(level = "debug", name = "vault_store.get_blob", skip_all,
        fields(vault = %self.id, blob = %hash))]
    pub async fn get_blob(&self, hash: &BlobHash) -> Result<Vec<u8>, StoreError> {
        // One read path: the stream, collected.
        let (size, chunks) = self.get_blob_stream(hash).await?;
        let mut content = Vec::with_capacity(usize::try_from(size).unwrap_or(0));
        chunks
            .try_for_each(|chunk| {
                content.extend_from_slice(&chunk);
                std::future::ready(Ok(()))
            })
            .await?;
        Ok(content)
    }

    /// Reads a blob as a stream of chunks, so it is never held in memory whole (R-3.9.2), and
    /// checks its content against its address as it goes (R-3.5.2): the last chunk is held back
    /// until the whole content has hashed, so corrupted content never reaches the caller whole;
    /// the stream ends with [`StoreError::BlobHashMismatch`] instead. Also serves a blob GC moved
    /// to the trash (R-3.5.9). Returns the size and the chunks.
    ///
    /// # Errors
    /// [`StoreError::BlobNotFound`]; [`StoreError::Backend`], also as an item of the stream.
    #[instrument(level = "debug", name = "vault_store.get_blob_stream", skip_all,
        fields(vault = %self.id, blob = %hash))]
    pub async fn get_blob_stream(&self, hash: &BlobHash) -> Result<(u64, BlobStream), StoreError> {
        let found = match self.s3.get(&self.keys.blob(hash)).await {
            Err(object_store::Error::NotFound { .. }) => self.s3.get(&self.keys.trash(hash)).await,
            other => other,
        };
        let result = match found {
            Ok(result) => result,
            Err(object_store::Error::NotFound { .. }) => {
                return Err(StoreError::BlobNotFound { hash: *hash });
            }
            Err(e) => return Err(e.into()),
        };
        Ok((result.meta.size, verified(result.into_stream(), *hash)))
    }

    /// Whether the blob is in the store (not counting the trash).
    ///
    /// # Errors
    /// [`StoreError::Backend`].
    pub async fn has_blob(&self, hash: &BlobHash) -> Result<bool, StoreError> {
        exists(&self.s3, &self.keys.blob(hash)).await
    }

    /// The subset of `hashes` that is not in the store, in the given order.
    ///
    /// # Errors
    /// [`StoreError::Backend`].
    pub async fn missing_blobs(&self, hashes: &[BlobHash]) -> Result<Vec<BlobHash>, StoreError> {
        // Collected first: a closure over `&BlobHash` inside the stream would make the future
        // not `Send` (a higher-ranked lifetime), and callers spawn it.
        let checks: Vec<_> = hashes.iter().map(|h| self.has_blob(h)).collect();
        let present: Vec<bool> = futures_util::stream::iter(checks)
            .buffered(CONCURRENCY)
            .try_collect()
            .await?;
        Ok(hashes
            .iter()
            .zip(present)
            .filter(|(_, p)| !p)
            .map(|(h, _)| *h)
            .collect())
    }

    /// Commits `change` as revision `change.rev` by creating `log/<rev>.json` with a create-only
    /// write (R-3.5.3). Before that it checks the change is well formed, every blob its puts
    /// write is in the store, and its parent revision exists (R-3.5.4). The caller checks the
    /// ops against the head manifest first ([`Manifest::apply`]).
    ///
    /// If the revision exists with exactly this change, the commit succeeds: that is a retry
    /// of a write whose response was lost (R-3.5.11).
    ///
    /// # Errors
    /// [`StoreError::Conflict`] when another writer committed the revision first (re-read the
    /// head and retry); [`StoreError::MissingBlobs`]; [`StoreError::ParentMissing`];
    /// [`StoreError::VaultNotFound`] for revision 1 of a vault that was never created;
    /// [`StoreError::InvalidChange`].
    #[instrument(level = "debug", name = "vault_store.commit", skip_all,
        fields(vault = %self.id, rev = %change.rev, ops = change.ops.len()))]
    pub async fn commit(&self, change: &Change) -> Result<(), StoreError> {
        change.validate()?;
        let missing = self.missing_blobs(&change.put_hashes()).await?;
        if !missing.is_empty() {
            return Err(StoreError::MissingBlobs { hashes: missing });
        }
        if change.parent == Rev::ZERO {
            if !exists(&self.s3, &self.keys.meta()).await? {
                return Err(StoreError::VaultNotFound);
            }
        } else if !exists(&self.s3, &self.keys.log(change.parent)).await? {
            return Err(StoreError::ParentMissing { rev: change.rev });
        }
        let bytes = to_json(&LogFileOut {
            format: FORMAT_VERSION,
            change,
        })?;
        match create_only(&self.s3, &self.keys.log(change.rev), bytes).await? {
            Created::New => Ok(()),
            Created::Existed => {
                if self.change(change.rev).await? == *change {
                    debug!("the revision holds this change already: a retried commit");
                    Ok(())
                } else {
                    debug!("revision taken by another writer");
                    Err(StoreError::Conflict { rev: change.rev })
                }
            }
        }
    }

    /// Reads the change at `rev`.
    ///
    /// # Errors
    /// [`StoreError::RevNotFound`]; [`StoreError::Corrupt`] for a malformed log object.
    #[instrument(level = "debug", name = "vault_store.change", skip_all,
        fields(vault = %self.id, rev = %rev))]
    pub async fn change(&self, rev: Rev) -> Result<Change, StoreError> {
        let key = self.keys.log(rev);
        let bytes = get(&self.s3, &key)
            .await?
            .ok_or(StoreError::RevNotFound { rev })?;
        let file: LogFileIn = decode(&key, &bytes)?;
        check_format(&key, file.format)?;
        file.change
            .validate()
            .map_err(|e| StoreError::corrupt(&key, &e))?;
        if file.change.rev != rev {
            return Err(StoreError::corrupt(&key, &"holds another revision"));
        }
        Ok(file.change)
    }

    /// The head revision: the highest revision in the log (0 for an empty or missing vault).
    /// Lists the log after the latest snapshot with `start-after` (R-3.5.5).
    ///
    /// # Errors
    /// [`StoreError::Corrupt`] for a key in `log/` that is not a revision.
    #[instrument(level = "debug", name = "vault_store.head", skip_all, fields(vault = %self.id))]
    pub async fn head(&self) -> Result<Rev, StoreError> {
        let floor = self
            .snapshot_revs()
            .await?
            .last()
            .copied()
            .unwrap_or(Rev::ZERO);
        let mut revs = list_revs(&self.s3, &self.keys.log_dir(), Some(&self.keys.log(floor)));
        let mut head = floor;
        while let Some(rev) = revs.try_next().await? {
            head = head.max(rev);
        }
        Ok(head)
    }

    /// Up to `limit` changes after `after`, in order. They are contiguous: a gap in the log is
    /// reported as corruption (R-3.5.4, R-3.5.5).
    ///
    /// # Errors
    /// [`StoreError::Corrupt`] for a gap or a malformed log object.
    #[instrument(level = "debug", name = "vault_store.changes_since", skip_all,
        fields(vault = %self.id, after = %after, limit))]
    pub async fn changes_since(&self, after: Rev, limit: usize) -> Result<Vec<Change>, StoreError> {
        let revs: Vec<Rev> = list_revs(&self.s3, &self.keys.log_dir(), Some(&self.keys.log(after)))
            .take(limit)
            .try_collect()
            .await?;
        let mut expected = after;
        for rev in &revs {
            expected = expected.next().filter(|e| e == rev).ok_or_else(|| {
                StoreError::corrupt(
                    &self.keys.log(*rev),
                    &format!("gap in the log after {expected}"),
                )
            })?;
        }
        futures_util::stream::iter(revs.into_iter().map(|rev| self.change(rev)))
            .buffered(CONCURRENCY)
            .try_collect()
            .await
    }

    /// The manifest at `rev`: the latest snapshot at or before it, plus the changes after the
    /// snapshot replayed with their base hashes checked (R-3.5.6).
    ///
    /// # Errors
    /// [`StoreError::RevNotFound`] above the head; [`StoreError::Corrupt`] when a change does
    /// not apply to the manifest before it.
    #[instrument(level = "debug", name = "vault_store.manifest_at", skip_all,
        fields(vault = %self.id, rev = %rev))]
    pub async fn manifest_at(&self, rev: Rev) -> Result<Manifest, StoreError> {
        let (from, manifest) = match self.snapshot_revs().await?.into_iter().rfind(|s| *s <= rev) {
            Some(s) => (s, self.snapshot(s).await?.manifest),
            None => (Rev::ZERO, Manifest::new()),
        };
        self.replay(from, manifest, rev).await
    }

    /// The manifest at `rev` and the client change ids of the changes up to it within
    /// [`crate::ID_WINDOW`] (R-3.9.13), from the latest snapshot at or before it plus the changes
    /// after it: no more of the log than [`VaultStore::manifest_at`] reads. The ids are
    /// complete only after [`ChangeIds::after`], which is below the window when an older
    /// snapshot without ids was the starting point.
    ///
    /// # Errors
    /// As [`VaultStore::manifest_at`].
    #[instrument(level = "debug", name = "vault_store.manifest_and_ids_at", skip_all,
        fields(vault = %self.id, rev = %rev))]
    pub async fn manifest_and_ids_at(&self, rev: Rev) -> Result<(Manifest, ChangeIds), StoreError> {
        let base = self.snapshot_revs().await?.into_iter().rfind(|s| *s <= rev);
        self.state_from(base, rev).await
    }

    /// The manifest and ids at `rev`, from the snapshot at `base` (or revision 0) plus replay.
    async fn state_from(
        &self,
        base: Option<Rev>,
        rev: Rev,
    ) -> Result<(Manifest, ChangeIds), StoreError> {
        let (from, mut manifest, mut ids) = match base {
            Some(s) => {
                let snapshot = self.snapshot(s).await?;
                let ids = snapshot.ids.unwrap_or_else(|| ChangeIds::after(s));
                (s, snapshot.manifest, ids)
            }
            None => (Rev::ZERO, Manifest::new(), ChangeIds::after(Rev::ZERO)),
        };
        let mut log = std::pin::pin!(self.log_after(from, Some(rev)));
        while let Some(change) = log.try_next().await? {
            apply(&self.keys, &mut manifest, &change)?;
            if let Some(id) = change.client_change_id {
                ids.ids.push((change.rev, id));
            }
        }
        ids.trim(rev);
        Ok((manifest, ids))
    }

    /// Applies the changes after `from` up to and including `to` to `manifest`.
    pub(crate) async fn replay(
        &self,
        from: Rev,
        mut manifest: Manifest,
        to: Rev,
    ) -> Result<Manifest, StoreError> {
        let mut log = std::pin::pin!(self.log_after(from, Some(to)));
        while let Some(change) = log.try_next().await? {
            apply(&self.keys, &mut manifest, &change)?;
        }
        Ok(manifest)
    }

    /// The changes after `after`, in order, read a page at a time: up to and including `to`
    /// when given, else to the end of the log. The one way to walk the log, for replay, GC
    /// and the server's log reads and checks.
    ///
    /// # Errors
    /// Each item: as [`VaultStore::changes_since`], and [`StoreError::RevNotFound`] when the
    /// log ends before `to`.
    pub fn log_after(
        &self,
        after: Rev,
        to: Option<Rev>,
    ) -> impl futures_util::Stream<Item = Result<Change, StoreError>> + '_ {
        futures_util::stream::try_unfold(Some(after), move |at| async move {
            let Some(at) = at else {
                return Ok(None);
            };
            if to.is_some_and(|t| at >= t) {
                return Ok(None);
            }
            let want = to.map_or(LOG_PAGE, |t| {
                usize::try_from(t.get() - at.get()).map_or(LOG_PAGE, |n| n.min(LOG_PAGE))
            });
            let page = self.changes_since(at, want).await?;
            match (page.last(), to) {
                (Some(last), _) => {
                    let next = last.rev;
                    Ok(Some((page, Some(next))))
                }
                (None, Some(rev)) => Err(StoreError::RevNotFound { rev }),
                (None, None) => Ok(None),
            }
        })
        .map_ok(|page| futures_util::stream::iter(page.into_iter().map(Ok)))
        .try_flatten()
    }

    /// Writes the snapshot of revision `rev` with a create-only write (R-3.5.7). Writing it
    /// again finds the identical snapshot and succeeds.
    ///
    /// # Errors
    /// [`StoreError::RevNotFound`] for revision 0 or above the head; [`StoreError::Corrupt`]
    /// when a different snapshot exists for `rev`.
    #[instrument(level = "debug", name = "vault_store.write_snapshot", skip_all,
        fields(vault = %self.id, rev = %rev))]
    pub async fn write_snapshot(&self, rev: Rev) -> Result<SnapshotOutcome, StoreError> {
        if rev == Rev::ZERO {
            return Err(StoreError::RevNotFound { rev });
        }
        let change = self.change(rev).await?;
        // Computed without a snapshot at `rev` itself: an existing one is what this checks
        // against the log (R-3.5.6, R-3.5.7), so it must not be its own reference.
        let before = self.snapshot_revs().await?.into_iter().rfind(|s| *s < rev);
        let (manifest, ids) = self.state_from(before, rev).await?;
        let snapshot = Snapshot {
            format: FORMAT_VERSION,
            rev,
            timestamp: change.timestamp,
            manifest,
            ids: Some(ids),
        };
        let key = self.keys.snapshot(rev);
        match create_only(&self.s3, &key, to_json(&snapshot)?).await? {
            Created::New => Ok(SnapshotOutcome::Created),
            Created::Existed if self.snapshot(rev).await?.same_state(&snapshot) => {
                Ok(SnapshotOutcome::AlreadyExisted)
            }
            Created::Existed => Err(StoreError::corrupt(&key, &"differs from the log")),
        }
    }

    /// The revisions that have a snapshot, ascending.
    ///
    /// # Errors
    /// [`StoreError::Corrupt`] for a key in `snapshots/` that is not a revision.
    pub async fn snapshot_revs(&self) -> Result<Vec<Rev>, StoreError> {
        let mut revs: Vec<Rev> = list_revs(&self.s3, &self.keys.snapshots_dir(), None)
            .try_collect()
            .await?;
        revs.sort_unstable();
        Ok(revs)
    }

    /// Reads the snapshot at `rev`.
    ///
    /// # Errors
    /// [`StoreError::RevNotFound`] when there is none; [`StoreError::Corrupt`].
    pub async fn snapshot(&self, rev: Rev) -> Result<Snapshot, StoreError> {
        let key = self.keys.snapshot(rev);
        let bytes = get(&self.s3, &key)
            .await?
            .ok_or(StoreError::RevNotFound { rev })?;
        let snapshot: Snapshot = decode(&key, &bytes)?;
        check_format(&key, snapshot.format)?;
        if snapshot.rev != rev {
            return Err(StoreError::corrupt(&key, &"holds another revision"));
        }
        if snapshot.ids.as_ref().is_some_and(|ids| !ids.fits(rev)) {
            return Err(StoreError::corrupt(&key, &"ids outside its revisions"));
        }
        Ok(snapshot)
    }
}

/// Applies one logged change during replay; a change that does not apply means the log is
/// corrupt, since every committed change was checked against the head first.
pub(crate) fn apply(
    keys: &VaultKeys,
    manifest: &mut Manifest,
    change: &Change,
) -> Result<(), StoreError> {
    manifest
        .apply(&change.ops)
        .map_err(|e| StoreError::corrupt(&keys.log(change.rev), &e))
}

/// A blob's content, chunk by chunk, checked against its hash ([`VaultStore::get_blob_stream`]).
pub type BlobStream = futures_util::stream::BoxStream<'static, Result<Vec<u8>, StoreError>>;

/// `chunks`, hashed as they pass, with the last one held back until the hash is checked.
fn verified<B, E>(
    chunks: futures_util::stream::BoxStream<'static, Result<B, E>>,
    hash: BlobHash,
) -> BlobStream
where
    B: AsRef<[u8]> + Send + 'static,
    E: Into<StoreError> + Send + 'static,
{
    use sha2::Digest as _;
    struct State<B, E> {
        chunks: futures_util::stream::BoxStream<'static, Result<B, E>>,
        hasher: sha2::Sha256,
        held: Option<Vec<u8>>,
        done: bool,
    }
    let state = State {
        chunks,
        hasher: sha2::Sha256::new(),
        held: None,
        done: false,
    };
    futures_util::stream::unfold(state, move |mut s| async move {
        if s.done {
            return None;
        }
        loop {
            match s.chunks.next().await {
                // An empty chunk adds nothing, and must not be the one held back.
                Some(Ok(chunk)) if chunk.as_ref().is_empty() => {}
                Some(Ok(chunk)) => {
                    s.hasher.update(chunk.as_ref());
                    if let Some(previous) = s.held.replace(chunk.as_ref().to_vec()) {
                        return Some((Ok(previous), s));
                    }
                }
                Some(Err(e)) => {
                    s.done = true;
                    return Some((Err(e.into()), s));
                }
                None => {
                    s.done = true;
                    let actual =
                        BlobHash::from_bytes(std::mem::take(&mut s.hasher).finalize().into());
                    if actual != hash {
                        return Some((
                            Err(StoreError::BlobHashMismatch {
                                expected: hash,
                                actual,
                            }),
                            s,
                        ));
                    }
                    return s.held.take().map(|last| (Ok(last), s));
                }
            }
        }
    })
    .boxed()
}

pub(crate) fn verify(hash: &BlobHash, content: &[u8]) -> Result<(), StoreError> {
    let actual = BlobHash::of(content);
    if actual == *hash {
        Ok(())
    } else {
        Err(StoreError::BlobHashMismatch {
            expected: *hash,
            actual,
        })
    }
}

pub(crate) async fn get(s3: &AmazonS3, key: &Path) -> Result<Option<Vec<u8>>, StoreError> {
    match s3.get(key).await {
        Ok(result) => Ok(Some(result.bytes().await?.to_vec())),
        Err(object_store::Error::NotFound { .. }) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Deletes `key`; one deleted meanwhile is not an error.
async fn delete(s3: &AmazonS3, key: &Path) -> Result<(), StoreError> {
    match s3.delete(key).await {
        Ok(()) | Err(object_store::Error::NotFound { .. }) => Ok(()),
        Err(e) => Err(e.into()),
    }
}

pub(crate) async fn exists(s3: &AmazonS3, key: &Path) -> Result<bool, StoreError> {
    match s3.head(key).await {
        Ok(_) => Ok(true),
        Err(object_store::Error::NotFound { .. }) => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// The objects under `dir`, after `offset` when given (`ListObjectsV2` `start-after`).
pub(crate) fn list(
    s3: &AmazonS3,
    dir: &Path,
    offset: Option<&Path>,
) -> impl futures_util::Stream<Item = Result<ObjectMeta, StoreError>> + use<> {
    match offset {
        Some(offset) => s3.list_with_offset(Some(dir), offset),
        None => s3.list(Some(dir)),
    }
    .map_err(StoreError::from)
}

/// The revisions named by the `<12 digits>.json` objects under `dir`, in key order.
pub(crate) fn list_revs(
    s3: &AmazonS3,
    dir: &Path,
    offset: Option<&Path>,
) -> impl futures_util::Stream<Item = Result<Rev, StoreError>> + use<> {
    list(s3, dir, offset).and_then(|meta| {
        futures_util::future::ready(
            meta.location
                .filename()
                .and_then(keys::parse_rev_file)
                .ok_or_else(|| StoreError::corrupt(&meta.location, &"not a <12 digits>.json key")),
        )
    })
}

pub(crate) fn to_json<T: Serialize>(value: &T) -> Result<Vec<u8>, StoreError> {
    // Serialising these types cannot fail (string keys, no non-finite floats); map it anyway
    // rather than panic.
    serde_json::to_vec_pretty(value).map_err(|e| StoreError::corrupt(&"<encode>", &e))
}

pub(crate) fn decode<T: DeserializeOwned>(key: &Path, bytes: &[u8]) -> Result<T, StoreError> {
    serde_json::from_slice(bytes).map_err(|e| StoreError::corrupt(key, &e))
}

pub(crate) fn check_format(key: &Path, format: u32) -> Result<(), StoreError> {
    if format == FORMAT_VERSION {
        Ok(())
    } else {
        Err(StoreError::corrupt(
            key,
            &format!("unsupported format {format}"),
        ))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn run(chunks: Vec<Vec<u8>>, hash: BlobHash) -> Vec<Result<Vec<u8>, String>> {
        let source =
            futures_util::stream::iter(chunks.into_iter().map(Ok::<_, StoreError>)).boxed();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let out: Vec<_> = runtime.block_on(verified(source, hash).collect());
        out.into_iter()
            .map(|r| r.map_err(|e| e.to_string()))
            .collect()
    }

    proptest! {
        // R-3.5.2, R-3.9.2: a streamed blob is its content, however it is chunked; corrupted
        // content ends in a mismatch before its last chunk, so it never arrives whole.
        #[test]
        fn streamed_blobs_are_checked(chunks in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..64), 0..8)) {
            let content: Vec<u8> = chunks.concat();
            let out = run(chunks.clone(), BlobHash::of(&content));
            let joined: Vec<u8> = out.iter().map(|r| r.clone().unwrap()).collect::<Vec<_>>().concat();
            prop_assert_eq!(joined, content.clone());
            let wrong = run(chunks, BlobHash::of(b"something else"));
            prop_assert!(wrong.last().unwrap().is_err());
            let got: usize = wrong.iter().filter_map(|r| r.as_ref().ok()).map(Vec::len).sum();
            prop_assert!(got < content.len() || content.is_empty());
        }
    }
}
