// SPDX-License-Identifier: AGPL-3.0-or-later
//! PDF text in search, the session's side (R-3.2.48): which PDFs the vault has, the content hash
//! of each (by its stamp, so an unchanged file is not read again), what the cache holds of each,
//! and their pages in the search index. The reading itself happens outside the session's lock:
//! [`run_pdf_pass`] (native) takes a plan, reads the files, runs the helper, and hands each
//! result back.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::paths::VaultPath;
use crate::pdf::cache::{CacheEntry, CacheStore, MemoryStore, PageText, PathStamp, PathStamps};
use crate::pdf::{PdfState, scan};
use crate::search::searchable;
use crate::vault::{Fs, Stamp};

use super::api::{FileKind, PdfNotRead, PdfStatus};
use super::files::file_kind;
use super::{ApiError, Session};

/// The session's view of its PDFs.
pub(crate) struct PdfIndex {
    store: Arc<dyn CacheStore>,
    #[cfg(not(target_arch = "wasm32"))]
    dir: Option<crate::pdf::cache::DirStore>,
    /// Every PDF path a pass hashed, with its content hash.
    known: BTreeMap<VaultPath, String>,
    /// The stamps the hashes were taken at (`paths.json`).
    stamps: PathStamps,
    /// What the cache holds per content hash, as far as the session has looked.
    entries: HashMap<String, Summary>,
    scanning: bool,
    /// When the index last committed what a pass took in.
    #[cfg(not(target_arch = "wasm32"))]
    committed: Option<std::time::Instant>,
    /// Set, and replaced by a fresh flag, when what a running pass reads must not be kept ("Read
    /// PDFs again"). A pass holds the flag of its plan.
    cancel: Arc<AtomicBool>,
    /// The pages read, for the web build's matching (no index there) and its tests: each page
    /// with its words and its path's words, made once when taken in.
    #[cfg(any(test, target_arch = "wasm32"))]
    pages: HashMap<VaultPath, Vec<TakenPage>>,
    /// Run once by the next [`Session::pdf_keep`] between its cache write and its index write,
    /// so a test can land "Read PDFs again" in that gap.
    #[cfg(test)]
    keep_hook: Option<KeepHook>,
}

#[cfg(test)]
pub(crate) type KeepHook = Box<dyn FnOnce(&Session) + Send>;

/// A page taken in for the web build's matching.
#[cfg(any(test, target_arch = "wasm32"))]
pub(crate) struct TakenPage {
    /// The page, 1-based.
    pub page: u32,
    /// Its text.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    // read by the web build's snippets
    pub text: String,
    /// The words of its text and of its PDF's path, normalised.
    pub words: Vec<crate::search::words::Word>,
}

#[derive(Debug, Clone)]
struct Summary {
    state: PdfState,
    pages: u32,
    read_to: u32,
    /// The pages read (with text or without): with the hash, the version the index holds.
    read: usize,
    skipped: Vec<crate::pdf::cache::SkippedPage>,
}

impl Summary {
    fn of(entry: &CacheEntry) -> Self {
        Self {
            state: entry.state,
            pages: entry.pages,
            read_to: entry.next.saturating_sub(1).min(entry.pages),
            read: entry.read.len(),
            skipped: entry.skipped.clone(),
        }
    }
}

/// What became of a file's result handed back by a pass ([`Session::pdf_keep`]).
#[derive(Debug)]
pub enum Kept {
    /// Kept in the cache and taken in.
    Stored,
    /// Taken in, but the cache could not be written.
    NotStored(std::io::Error),
    /// Dropped: the cache was emptied since the pass began.
    Stale,
}

/// A PDF of the vault as a pass sees it before reading.
#[derive(Debug, Clone, serde::Serialize)]
pub struct PlanItem {
    /// The file.
    pub path: VaultPath,
    /// Its size in bytes.
    pub len: u64,
    /// Its content hash, when its stamp is the one it was hashed at.
    pub hash: Option<String>,
    /// Its stamp now, if the storage gives one it trusts.
    #[serde(skip)]
    pub stamp: Option<Stamp>,
}

/// What a pass needs, taken from the session in one short lock.
#[derive(Clone)]
pub struct PdfPlan {
    /// The vault's storage, to read the files outside the lock.
    pub fs: Arc<dyn Fs>,
    /// The cache.
    pub store: Arc<dyn CacheStore>,
    /// Every PDF.
    pub items: Vec<PlanItem>,
    /// Set when what this pass reads must no longer be kept ("Read PDFs again"): the pass ends,
    /// and its result is dropped.
    pub cancel: Arc<AtomicBool>,
}

impl std::fmt::Debug for PdfPlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PdfPlan")
            .field("items", &self.items)
            .finish_non_exhaustive()
    }
}

/// A PDF to read in a pass.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PdfJob {
    /// The file (the first of several with the same content).
    pub path: VaultPath,
    /// Its size.
    pub len: u64,
    /// Its content hash, hex.
    pub hash: String,
}

/// A PDF hashed by a pass: its path, content hash, stamp and size.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct Hashed {
    /// The file.
    pub path: VaultPath,
    /// Its content hash, hex.
    pub hash: String,
    /// The stamp it was hashed at (none from the web build, which keeps no stamps).
    #[serde(skip)]
    pub stamp: Option<Stamp>,
    /// Its size.
    pub len: u64,
}

/// The parts of a stamp other than its size, as `paths.json` keeps them: the modification and
/// status-change times and the file's identity, so a rewrite that keeps the modification time
/// is still seen.
fn stamp_text(stamp: &Stamp) -> String {
    format!(
        "{}:{}:{}:{}",
        stamp.modified_nanos, stamp.changed_nanos, stamp.file_id.0, stamp.file_id.1
    )
}

impl PdfIndex {
    pub(crate) fn new(fs: &Arc<dyn Fs>) -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        let dir = fs.local_dir().and_then(|local| {
            let v = format!("v{}", crate::pdf::CACHE_VERSION);
            crate::vault::real_folder(&local, ["extract", v.as_str()])
                .map(crate::pdf::cache::DirStore::new)
        });
        #[cfg(not(target_arch = "wasm32"))]
        let (store, stamps): (Arc<dyn CacheStore>, PathStamps) = match &dir {
            Some(d) => (Arc::new(d.clone()), d.stamps()),
            None => (Arc::new(MemoryStore::default()), PathStamps::new()),
        };
        #[cfg(target_arch = "wasm32")]
        let (store, stamps): (Arc<dyn CacheStore>, PathStamps) = {
            let _ = fs;
            (Arc::new(MemoryStore::default()), PathStamps::new())
        };
        Self {
            store,
            #[cfg(not(target_arch = "wasm32"))]
            dir,
            known: BTreeMap::new(),
            stamps,
            entries: HashMap::new(),
            scanning: false,
            #[cfg(not(target_arch = "wasm32"))]
            committed: None,
            cancel: Arc::new(AtomicBool::new(false)),
            #[cfg(any(test, target_arch = "wasm32"))]
            pages: HashMap::new(),
            #[cfg(test)]
            keep_hook: None,
        }
    }

    /// The content hash `path` was hashed at, when `stamp` is still the stamp it had then.
    fn settled_hash(&self, path: &VaultPath, stamp: &Stamp) -> Option<String> {
        self.stamps
            .get(path.as_str())
            .filter(|k| k.len == stamp.len && k.modified == stamp_text(stamp))
            .map(|k| k.hash.clone())
    }

    /// Ends what a running pass reads: its result is not kept.
    fn cancel_pass(&mut self) {
        self.cancel.store(true, Ordering::SeqCst);
        self.cancel = Arc::new(AtomicBool::new(false));
    }

    /// Takes in what was read of the PDF with content hash `hash`: its summary, and every path
    /// with that content, with the pages for the index.
    fn take_in(
        &mut self,
        hash: &str,
        entry: &CacheEntry,
    ) -> Vec<(VaultPath, String, Vec<PageText>)> {
        self.entries.insert(hash.to_owned(), Summary::of(entry));
        self.known
            .iter()
            .filter(|(_, k)| k.as_str() == hash)
            .map(|(p, _)| (p.clone(), hash.to_owned(), entry.read.clone()))
            .collect()
    }

    #[cfg(any(test, target_arch = "wasm32"))]
    fn forget_pages(&mut self) {
        self.pages.clear();
    }

    #[cfg(not(any(test, target_arch = "wasm32")))]
    #[allow(clippy::unused_self)] // the web build's and the tests' twin keeps pages
    fn forget_pages(&mut self) {}

    fn summary(&mut self, hash: &str) -> Option<&Summary> {
        if !self.entries.contains_key(hash) {
            let entry = self.store.get(hash)?;
            self.entries.insert(hash.to_owned(), Summary::of(&entry));
        }
        self.entries.get(hash)
    }
}

impl Session {
    fn pdf_state(&self) -> Result<std::sync::MutexGuard<'_, PdfIndex>, ApiError> {
        self.pdf
            .lock()
            .map_err(|_| ApiError::io("the PDF state is unusable after a failure"))
    }

    /// The PDFs of the vault outside `.allmend/`, in path order.
    fn pdf_paths(&self) -> Vec<VaultPath> {
        self.files
            .paths()
            .filter(|p| file_kind(p) == FileKind::Pdf && searchable(p))
            .cloned()
            .collect()
    }

    /// What a pass needs: every PDF with its size, and its hash when its stamp is the one it
    /// was hashed at.
    ///
    /// # Errors
    /// `io` when the PDF state is unusable.
    pub fn pdf_plan(&self) -> Result<PdfPlan, ApiError> {
        let st = self.pdf_state()?;
        let fs = Arc::clone(self.vault.fs());
        let items = self
            .pdf_paths()
            .into_iter()
            .filter_map(|path| {
                let stamp = fs.stamp(&path).ok().flatten();
                let len = match stamp {
                    Some(s) => s.len,
                    None => fs.len(&path).ok().flatten()?,
                };
                let hash = stamp.and_then(|s| st.settled_hash(&path, &s));
                Some(PlanItem {
                    path,
                    len,
                    hash,
                    stamp,
                })
            })
            .collect();
        Ok(PdfPlan {
            fs,
            store: Arc::clone(&st.store),
            items,
            cancel: Arc::clone(&st.cancel),
        })
    }

    /// Takes in a pass's hashes: every PDF's content hash, the stamps kept for next time, the
    /// PDFs gone dropped from the index, cache entries no PDF refers to removed, and what the
    /// cache already holds of each PDF indexed. Returns the PDFs still to read, smallest first
    /// (ties by path), one per content hash; with `retry`, those too large to open as well.
    ///
    /// # Errors
    /// `io` when the PDF state or the search index is unusable.
    pub fn pdf_record(&self, hashed: &[Hashed], retry: bool) -> Result<Vec<PdfJob>, ApiError> {
        let mut st = self.pdf_state()?;
        let now: HashSet<&VaultPath> = hashed.iter().map(|h| &h.path).collect();
        let gone: Vec<VaultPath> = st
            .known
            .keys()
            .filter(|p| !now.contains(p))
            .cloned()
            .collect();
        for p in &gone {
            st.known.remove(p);
            #[cfg(any(test, target_arch = "wasm32"))]
            st.pages.remove(p);
        }
        let mut stamps = PathStamps::new();
        for h in hashed {
            st.known.insert(h.path.clone(), h.hash.clone());
            if let Some(s) = &h.stamp {
                stamps.insert(
                    h.path.as_str().to_owned(),
                    PathStamp {
                        len: s.len,
                        modified: stamp_text(s),
                        hash: h.hash.clone(),
                    },
                );
            }
        }
        if stamps != st.stamps {
            st.stamps = stamps;
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(d) = &st.dir
                && let Err(e) = d.put_stamps(&st.stamps)
            {
                // The stamps only save hashing next time; the scan goes on.
                tracing::debug!(error = %e, "the PDF stamps could not be kept");
            }
        }
        // An entry no PDF refers to any more is removed (R-3.2.48 *(convention)*).
        let wanted: HashSet<String> = hashed.iter().map(|h| h.hash.clone()).collect();
        for key in st.store.keys() {
            if !wanted.contains(&key) {
                st.store.remove(&key);
                st.entries.remove(&key);
            }
        }
        if retry {
            let too_large: Vec<String> = wanted
                .iter()
                .filter(|h| st.summary(h).is_some_and(|s| s.state == PdfState::TooLarge))
                .cloned()
                .collect();
            for h in too_large {
                st.store.remove(&h);
                st.entries.remove(&h);
            }
        }
        // The PDFs whose cache holds pages, with the version (hash and pages) it holds.
        let mut held: Vec<(VaultPath, String, String)> = Vec::new();
        let mut jobs: Vec<PdfJob> = Vec::new();
        let mut seen = HashSet::new();
        for h in hashed {
            let summary = st.summary(&h.hash).map(|s| (s.state, s.read));
            if let Some((_, read)) = summary {
                held.push((h.path.clone(), h.hash.clone(), format!("{}:{read}", h.hash)));
            }
            let state = summary.map(|(state, _)| state);
            if state.is_none_or(|s| !s.is_final()) && seen.insert(h.hash.clone()) {
                jobs.push(PdfJob {
                    path: h.path.clone(),
                    len: h.len,
                    hash: h.hash.clone(),
                });
            }
        }
        let store = Arc::clone(&st.store);
        drop(st);
        // Only what the index doesn't hold at that version is read from the cache: an idle pass
        // over PDFs read long ago reads no entry.
        let mut ready: Vec<(VaultPath, String, Vec<PageText>)> = Vec::new();
        #[cfg(not(target_arch = "wasm32"))]
        let indexed = self.pdf_indexed_versions(&held);
        // The web build's cache is the browser's: its pages are handed in, never read here.
        #[cfg(target_arch = "wasm32")]
        let indexed: HashSet<(VaultPath, String)> = HashSet::new();
        for (path, hash, version) in held {
            if indexed.contains(&(path.clone(), version)) {
                continue;
            }
            if let Some(entry) = store.get(&hash) {
                ready.push((path, hash, entry.read));
            }
        }
        self.pdf_index_files(&gone, &ready, None)?;
        let mut order: Vec<(u64, VaultPath)> =
            jobs.iter().map(|j| (j.len, j.path.clone())).collect();
        scan::order(&mut order);
        let rank: HashMap<VaultPath, usize> = order
            .into_iter()
            .enumerate()
            .map(|(i, (_, p))| (p, i))
            .collect();
        jobs.sort_by_key(|j| rank.get(&j.path).copied().unwrap_or(usize::MAX));
        Ok(jobs)
    }

    /// Of `held` (path, hash, version), those the search index holds at that version.
    #[cfg(not(target_arch = "wasm32"))]
    fn pdf_indexed_versions(
        &self,
        held: &[(VaultPath, String, String)],
    ) -> HashSet<(VaultPath, String)> {
        let Ok(search) = self.search.lock() else {
            return HashSet::new();
        };
        let Some(engine) = search.engine_ref() else {
            return HashSet::new();
        };
        held.iter()
            .filter(|(path, _, version)| engine.file_version(path) == Some(version.as_str()))
            .map(|(path, _, version)| (path.clone(), version.clone()))
            .collect()
    }

    /// Takes in what was read of the PDF with content hash `hash`: the cache's summary, and its
    /// pages in the index under every path with that content.
    ///
    /// # Errors
    /// `io` when the PDF state or the search index is unusable.
    pub fn pdf_take_in(&self, hash: &str, entry: &CacheEntry) -> Result<(), ApiError> {
        let mut st = self.pdf_state()?;
        let paths = st.take_in(hash, entry);
        drop(st);
        self.pdf_index_files(&[], &paths, None)
    }

    /// Keeps what a pass read of the PDF with content hash `hash` (its plan's `cancel` flag):
    /// writes it to the cache and takes it in, unless the cache was emptied since the pass
    /// began, when it is dropped (R-3.2.48: "Read PDFs again" reads
    /// every PDF anew, the one being read too).
    ///
    /// # Errors
    /// `io` when the PDF state or the search index is unusable.
    pub fn pdf_keep(
        &self,
        cancel: &AtomicBool,
        hash: &str,
        entry: &CacheEntry,
    ) -> Result<Kept, ApiError> {
        let (stored, paths) = {
            let mut st = self.pdf_state()?;
            if cancel.load(Ordering::SeqCst) {
                return Ok(Kept::Stale);
            }
            let stored = st.store.put(hash, entry);
            (stored, st.take_in(hash, entry))
        };
        #[cfg(test)]
        {
            let hook = self.pdf_state()?.keep_hook.take();
            if let Some(hook) = hook {
                hook(self);
            }
        }
        // Cancelled since the cache write: the index write checks again, under the lock that
        // "Read PDFs again" takes, so its removal is never undone.
        self.pdf_index_files(&[], &paths, Some(cancel))?;
        Ok(match stored {
            Ok(()) => Kept::Stored,
            Err(e) => Kept::NotStored(e),
        })
    }

    /// Runs `hook` once in the next [`Session::pdf_keep`], between its cache write and its
    /// index write.
    #[cfg(test)]
    pub(crate) fn set_pdf_keep_hook(&self, hook: KeepHook) {
        if let Ok(mut st) = self.pdf.lock() {
            st.keep_hook = Some(hook);
        }
    }

    /// The index's side: PDFs `gone` dropped, `ready` taken in. `ready` is taken in only while
    /// `cancel` (a pass's flag) is not set, checked under the PDF state's
    /// lock held across the write: the index's lock first, then the PDF state's, the order a
    /// rebuild takes them in.
    fn pdf_index_files(
        &self,
        gone: &[VaultPath],
        ready: &[(VaultPath, String, Vec<PageText>)],
        cancel: Option<&AtomicBool>,
    ) -> Result<(), ApiError> {
        // Nothing to change: the index is not opened for it (a vault without PDFs never has its
        // index opened by the scan).
        if gone.is_empty() && ready.is_empty() {
            return Ok(());
        }
        #[cfg(not(target_arch = "wasm32"))]
        let mut search = {
            let lang = self.search_lang(None);
            let mut search = self.search_state()?;
            self.ensure_engine(&mut search, lang)?;
            search
        };
        let mut st = self.pdf_state()?;
        let wanted = !cancel.is_some_and(|c| c.load(Ordering::SeqCst));
        let ready = if wanted { ready } else { &[] };
        #[cfg(any(test, target_arch = "wasm32"))]
        {
            use crate::search::words::words;
            for (path, _, pages) in ready {
                let taken = pages
                    .iter()
                    .filter(|p| !p.text.is_empty())
                    .map(|p| {
                        let mut w = words(&p.text);
                        w.extend(words(path.as_str()));
                        TakenPage {
                            page: p.page,
                            text: p.text.clone(),
                            words: w,
                        }
                    })
                    .collect();
                st.pages.insert(path.clone(), taken);
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(engine) = search.engine_mut() {
            let io = |e: tantivy::TantivyError| ApiError::io(format!("search index: {e}"));
            for p in gone {
                engine.remove_file(p);
            }
            for (path, hash, pages) in ready {
                engine.upsert_file(path, hash, pages).map_err(io)?;
            }
            // Hits appear while the scan runs: commit at most once a second.
            let due = st
                .committed
                .is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(1));
            if due {
                engine.commit(self.vault.clock().now()).map_err(io)?;
                st.committed = Some(std::time::Instant::now());
            }
        }
        #[cfg(target_arch = "wasm32")]
        let _ = gone;
        Ok(())
    }

    /// Makes every PDF page taken in searchable.
    ///
    /// # Errors
    /// `io` when the search index fails.
    pub fn pdf_commit(&self) -> Result<(), ApiError> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut search = self.search_state()?;
            if let Some(engine) = search.engine_mut() {
                engine
                    .commit(self.vault.clock().now())
                    .map_err(|e| ApiError::io(format!("search index: {e}")))?;
            }
            drop(search);
            self.pdf_state()?.committed = Some(std::time::Instant::now());
        }
        Ok(())
    }

    /// The PDFs' pages the cache holds, taken into a newly opened index (R-3.2.48: a rebuild
    /// reads no PDF again): each PDF whose stamp is the one it was hashed at.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pdf_reindex(
        &self,
        engine: &mut crate::search::engine::Engine,
    ) -> tantivy::Result<()> {
        let Ok(mut st) = self.pdf.lock() else {
            return Ok(());
        };
        let paths = self.pdf_paths();
        let present: HashSet<&VaultPath> = paths.iter().collect();
        let stale: Vec<VaultPath> = engine
            .file_paths()
            .filter(|p| !present.contains(p))
            .cloned()
            .collect();
        for p in &stale {
            engine.remove_file(p);
        }
        let fs = Arc::clone(self.vault.fs());
        for path in paths {
            let Some(stamp) = fs.stamp(&path).ok().flatten() else {
                continue;
            };
            let Some(hash) = st.settled_hash(&path, &stamp) else {
                continue;
            };
            st.known.entry(path.clone()).or_insert_with(|| hash.clone());
            // A disk index read back holds this version's pages already: its entry is not read.
            if engine.file_hash(&path) == Some(hash.as_str()) {
                continue;
            }
            if let Some(entry) = st.store.get(&hash) {
                st.entries.insert(hash.clone(), Summary::of(&entry));
                engine.upsert_file(&path, &hash, &entry.read)?;
            }
        }
        Ok(())
    }

    /// How far the vault's PDFs have been read (R-3.2.48). `indexed` gives the content hash of
    /// the version the index holds of a PDF, for one whose stamp was not settled when hashed.
    /// No file is read here (the app asks every two seconds while PDFs are read): a PDF no pass
    /// has hashed yet is pending, which it is.
    pub(crate) fn pdf_status(
        &self,
        indexed: &dyn Fn(&VaultPath) -> Option<String>,
    ) -> (PdfStatus, bool) {
        let Ok(mut st) = self.pdf.lock() else {
            return (PdfStatus::default(), false);
        };
        let paths = self.pdf_paths();
        let mut status = PdfStatus {
            total: paths.len(),
            ..PdfStatus::default()
        };
        for path in paths {
            let hash = st
                .known
                .get(&path)
                .cloned()
                .or_else(|| st.stamps.get(path.as_str()).map(|k| k.hash.clone()))
                .or_else(|| indexed(&path));
            let Some(s) = hash.and_then(|h| st.summary(&h).cloned()) else {
                status.pending += 1;
                continue;
            };
            status.skipped_pages += s.skipped.len();
            if s.state.is_final() {
                status.read += 1;
            }
            match s.state {
                PdfState::Done => status.done += 1,
                PdfState::Partial if s.read_to == 0 && s.pages == 0 => status.pending += 1,
                PdfState::Partial => status.partial += 1,
                PdfState::Encrypted | PdfState::Unreadable | PdfState::TooLarge => {}
            }
            let fully = s.state == PdfState::Done && s.skipped.is_empty();
            let untouched = s.state == PdfState::Partial && s.pages == 0;
            if !fully && !untouched {
                status.not_read.push(PdfNotRead {
                    path,
                    state: s.state,
                    pages: s.pages,
                    read_to: s.read_to,
                    skipped: s.skipped,
                });
            }
        }
        (status, st.scanning)
    }

    /// Hashes every PDF whose content hash the session doesn't know (no pass of this session
    /// hashed it, its stamp was not settled when kept, the index holds no version of it), so a
    /// one-shot command's status counts it exactly; the hashes are kept with their stamps, as a
    /// pass keeps them, so the next command doesn't hash them again. Reads those files: never on
    /// a status the app polls.
    ///
    /// # Errors
    /// `io` when the PDF state is unusable.
    pub fn pdf_hash_unknown(&self) -> Result<(), ApiError> {
        let unknown: Vec<VaultPath> = {
            let st = self.pdf_state()?;
            self.pdf_paths()
                .into_iter()
                .filter(|p| !st.known.contains_key(p) && !st.stamps.contains_key(p.as_str()))
                .collect()
        };
        #[cfg(not(target_arch = "wasm32"))]
        let unknown: Vec<VaultPath> = {
            let search = self.search_state()?;
            let engine = search.engine_ref();
            unknown
                .into_iter()
                .filter(|p| engine.and_then(|e| e.file_hash(p)).is_none())
                .collect()
        };
        let fs = self.vault.fs();
        let hashed: Vec<(VaultPath, String, Option<Stamp>)> = unknown
            .into_iter()
            .filter_map(|p| {
                // The stamp before the bytes, as a pass takes it: a write in between is seen.
                let stamp = fs.stamp(&p).ok().flatten();
                let bytes = fs.read(&p).ok().flatten()?;
                Some((p, crate::vault::ContentHash::of(&bytes).to_hex(), stamp))
            })
            .collect();
        let mut st = self.pdf_state()?;
        let mut stamped = false;
        for (p, h, stamp) in hashed {
            if let Some(s) = stamp {
                st.stamps.insert(
                    p.as_str().to_owned(),
                    PathStamp {
                        len: s.len,
                        modified: stamp_text(&s),
                        hash: h.clone(),
                    },
                );
                stamped = true;
            }
            st.known.entry(p).or_insert(h);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if stamped
            && let Some(d) = &st.dir
            && let Err(e) = d.put_stamps(&st.stamps)
        {
            // The stamps only save hashing next time.
            tracing::debug!(error = %e, "the PDF stamps could not be kept");
        }
        #[cfg(target_arch = "wasm32")]
        let _ = stamped;
        Ok(())
    }

    /// Marks whether a pass is running, for the status.
    pub fn set_pdf_scanning(&self, scanning: bool) {
        if let Ok(mut st) = self.pdf.lock() {
            st.scanning = scanning;
        }
    }

    /// Empties the cache of this vault's PDFs, so every one is read again ("Read PDFs again",
    /// R-3.2.48; `allmend index rebuild --pdfs`); their pages leave the index until read.
    /// Returns how many PDFs the vault has.
    ///
    /// # Errors
    /// `io` when the PDF state or the index is unusable.
    pub fn read_pdfs_again(&self) -> Result<usize, ApiError> {
        let paths = self.pdf_paths();
        {
            let mut st = self.pdf_state()?;
            // The file being read now is read anew too: its pass drops what it read.
            st.cancel_pass();
            for key in st.store.keys() {
                st.store.remove(&key);
            }
            st.entries.clear();
            st.forget_pages();
        }
        self.pdf_index_files(&paths, &[], None)?;
        self.pdf_commit()?;
        Ok(paths.len())
    }

    /// The text of page `page` of the PDF at `path`, as indexed.
    pub(crate) fn pdf_page_text(&self, path: &VaultPath, page: u32) -> Option<String> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let st = self.search.lock().ok()?;
            st.engine_ref()?.page_text(path, page)
        }
        #[cfg(target_arch = "wasm32")]
        {
            let st = self.pdf.lock().ok()?;
            st.pages
                .get(path)?
                .iter()
                .find(|p| p.page == page)
                .map(|p| p.text.clone())
        }
    }

    /// The PDF pages (with text) whose words `matches` accepts, for the web build's matching,
    /// in path and page order; the pages are looked at in place, not copied.
    #[cfg(any(test, target_arch = "wasm32"))]
    pub(crate) fn pdf_pages_matching(
        &self,
        matches: &dyn Fn(&VaultPath, &[crate::search::words::Word]) -> bool,
    ) -> Vec<(VaultPath, u32)> {
        let Ok(st) = self.pdf.lock() else {
            return Vec::new();
        };
        let mut out: Vec<(VaultPath, u32)> = st
            .pages
            .iter()
            .flat_map(|(path, pages)| {
                pages
                    .iter()
                    .filter(|p| matches(path, &p.words))
                    .map(|p| (path.clone(), p.page))
            })
            .collect();
        out.sort();
        out
    }

    /// How many PDF pages with text the web build holds.
    #[cfg(any(test, target_arch = "wasm32"))]
    pub(crate) fn pdf_page_count(&self) -> usize {
        self.pdf
            .lock()
            .map_or(0, |st| st.pages.values().map(Vec::len).sum())
    }
}

/// The failures a scan reports once (E9: logged once, where handled), whatever the passes.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Reported {
    /// The cache could not be written.
    pub cache: bool,
    /// The helper could not be started.
    pub helper: bool,
}

/// How a pass ended.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub enum PassEnd {
    /// Nothing was left to read.
    Idle,
    /// Every PDF still to read had its turn.
    Worked,
    /// The scan was told to stop.
    Stopped,
    /// The helper could not be started (a missing sidecar): logged once per [`Reported`].
    NoHelper(std::io::Error),
}

/// Runs `f` with the session: the caller's lock (the app's `Mutex<Session>`, MCP's), shared
/// with a scan's thread.
pub type WithSession = dyn Fn(&mut dyn FnMut(&Session)) + Send + Sync;

/// [`WithSession`] borrowed for one call (a closure over a local lock will do).
pub type WithSessionRef<'a> = dyn Fn(&mut dyn FnMut(&Session)) + 'a;

/// Runs `f` with the session through `with`, returning its result.
pub fn with_session<R>(with: &WithSessionRef<'_>, f: impl FnOnce(&Session) -> R) -> Option<R> {
    let mut f = Some(f);
    let mut out = None;
    with(&mut |s| {
        if let Some(f) = f.take() {
            out = Some(f(s));
        }
    });
    out
}

/// One pass over the vault's PDFs (R-3.2.48): hashes those whose stamp changed (outside the
/// session's lock), indexes what the cache holds, then reads each PDF with unread pages,
/// smallest first, with the helper, each within the file's time; a file that runs out keeps
/// its pages and resumes on the next pass. Search never waits: the session is locked only to
/// take a plan and to hand each file's result back.
///
/// # Errors
/// `io` when the session's PDF state or search index is unusable.
#[cfg(not(target_arch = "wasm32"))]
pub fn run_pdf_pass(
    with: &WithSessionRef<'_>,
    helper: &crate::pdf::runner::Helper,
    limits: &crate::pdf::Limits,
    stop: &std::sync::atomic::AtomicBool,
    retry: bool,
    reported: &mut Reported,
) -> Result<PassEnd, ApiError> {
    use std::sync::atomic::Ordering;

    use crate::pdf::runner::{RunEnd, read};
    use crate::vault::ContentHash;

    // No session: the vault was closed under the pass, an expected end (E9: no error).
    let Some(plan) = with_session(with, Session::pdf_plan) else {
        return Ok(PassEnd::Stopped);
    };
    let plan = plan?;
    let mut hashed = Vec::with_capacity(plan.items.len());
    for item in &plan.items {
        if stop.load(Ordering::SeqCst) {
            return Ok(PassEnd::Stopped);
        }
        let hash = match &item.hash {
            Some(h) => h.clone(),
            None => match plan.fs.read(&item.path) {
                Ok(Some(bytes)) => ContentHash::of(&bytes).to_hex(),
                // Gone or unreadable now: the next pass sees it again.
                _ => continue,
            },
        };
        hashed.push(Hashed {
            path: item.path.clone(),
            hash,
            stamp: item.stamp,
            len: item.len,
        });
    }
    let Some(jobs) = with_session(with, |s| s.pdf_record(&hashed, retry)) else {
        return Ok(PassEnd::Stopped);
    };
    let jobs = jobs?;
    if jobs.is_empty() {
        with_session(with, Session::pdf_commit).transpose()?;
        return Ok(PassEnd::Idle);
    }
    with_session(with, |s| s.set_pdf_scanning(true));
    let span = tracing::debug_span!("pdf pass", files = jobs.len());
    let _enter = span.enter();
    let mut end = PassEnd::Worked;
    // The scan stops, or what this pass reads is no longer wanted ("Read PDFs again"): the
    // helper is killed within a poll.
    let halted = || stop.load(Ordering::SeqCst) || plan.cancel.load(Ordering::SeqCst);
    for job in jobs {
        if stop.load(Ordering::SeqCst) {
            end = PassEnd::Stopped;
            break;
        }
        // Ended by a reset: the next pass starts from what is wanted now.
        if plan.cancel.load(Ordering::SeqCst) {
            break;
        }
        let mut entry = plan.store.get(&job.hash).unwrap_or_default();
        if entry.state.is_final() {
            with_session(with, |s| s.pdf_take_in(&job.hash, &entry)).transpose()?;
            continue;
        }
        let Ok(Some(bytes)) = plan.fs.read(&job.path) else {
            continue;
        };
        // Changed since it was hashed: the next pass takes the new version.
        if ContentHash::of(&bytes).to_hex() != job.hash {
            continue;
        }
        let bytes: Arc<[u8]> = bytes.into();
        let name = crate::pdf::log_name(&job.hash);
        let file_span = tracing::debug_span!("pdf file", pdf = name, from = entry.next);
        let ran = file_span.in_scope(|| read(helper, &bytes, &mut entry, limits, &halted, name));
        match with_session(with, |s| s.pdf_keep(&plan.cancel, &job.hash, &entry)).transpose()? {
            None => return Ok(PassEnd::Stopped),
            Some(Kept::Stale) => break,
            Some(Kept::NotStored(e)) if !reported.cache => {
                reported.cache = true;
                tracing::error!(error = %e, "the PDF text cache could not be written");
            }
            Some(Kept::Stored | Kept::NotStored(_)) => {}
        }
        match ran {
            RunEnd::NoHelper(e) => {
                if !reported.helper {
                    reported.helper = true;
                    tracing::error!(error = %e, "the PDF helper could not be started");
                }
                end = PassEnd::NoHelper(e);
                break;
            }
            // Stopped by the scan, or by the cancel flag (then the next pass starts at once).
            RunEnd::Stopped => {
                if stop.load(Ordering::SeqCst) {
                    end = PassEnd::Stopped;
                }
                break;
            }
            RunEnd::Finished | RunEnd::OutOfTime => {}
        }
    }
    with_session(with, |s| {
        s.set_pdf_scanning(false);
        s.pdf_commit()
    })
    .transpose()?;
    Ok(end)
}

/// The background scan of one vault's PDFs (R-3.2.48): a thread that runs passes until nothing
/// is left to read, then waits to be woken (a change seen) or for its period, and stops when
/// dropped. The desktop app and stdio MCP run one per open vault.
#[cfg(not(target_arch = "wasm32"))]
pub struct PdfScanner {
    stop: Arc<std::sync::atomic::AtomicBool>,
    wake: Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>,
    thread: Option<std::thread::JoinHandle<()>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl std::fmt::Debug for PdfScanner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PdfScanner").finish_non_exhaustive()
    }
}

/// How long an idle scan waits before it looks at the vault's PDFs again unwoken.
#[cfg(not(target_arch = "wasm32"))]
const IDLE_RECHECK: std::time::Duration = std::time::Duration::from_secs(30);

#[cfg(not(target_arch = "wasm32"))]
impl PdfScanner {
    /// Starts the scan of the session `with` reaches, reading with `helper` within `limits`.
    #[must_use]
    pub fn start(
        with: Arc<WithSession>,
        helper: crate::pdf::runner::Helper,
        limits: crate::pdf::Limits,
    ) -> Self {
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let wake = Arc::new((std::sync::Mutex::new(false), std::sync::Condvar::new()));
        let thread = {
            let (stop, wake) = (Arc::clone(&stop), Arc::clone(&wake));
            std::thread::Builder::new()
                .name("pdf-scan".into())
                .spawn(move || scan_loop(&*with, &helper, &limits, &stop, &wake))
                .ok()
        };
        Self { stop, wake, thread }
    }

    /// Asks for a pass soon: files changed.
    pub fn wake(&self) {
        let (flag, cv) = &*self.wake;
        if let Ok(mut f) = flag.lock() {
            *f = true;
            cv.notify_all();
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for PdfScanner {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        self.wake();
        if let Some(t) = self.thread.take()
            // Dropped on its own thread (the last owner of what holds it let go there): it ends
            // by itself at the stop flag.
            && t.thread().id() != std::thread::current().id()
        {
            // The helper is killed within one poll; the pass then ends.
            let _ = t.join();
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn scan_loop(
    with: &WithSession,
    helper: &crate::pdf::runner::Helper,
    limits: &crate::pdf::Limits,
    stop: &std::sync::atomic::AtomicBool,
    wake: &(std::sync::Mutex<bool>, std::sync::Condvar),
) {
    use std::sync::atomic::Ordering;
    let mut reported = Reported::default();
    let mut index_failed = false;
    while !stop.load(Ordering::SeqCst) {
        let wait = match run_pdf_pass(with, helper, limits, stop, false, &mut reported) {
            Ok(PassEnd::Worked) => continue,
            Ok(PassEnd::Stopped) => break,
            // A missing helper was logged by the pass; nothing is read until a later pass.
            Ok(PassEnd::Idle | PassEnd::NoHelper(_)) => IDLE_RECHECK,
            Err(e) => {
                if !index_failed {
                    index_failed = true;
                    tracing::error!(error = %e, "the PDF scan could not update the search index");
                }
                IDLE_RECHECK
            }
        };
        let (flag, cv) = wake;
        let Ok(mut woken) = flag.lock() else {
            break;
        };
        if !*woken && !stop.load(Ordering::SeqCst) {
            woken = match cv.wait_timeout(woken, wait) {
                Ok((g, _)) => g,
                Err(_) => break,
            };
        }
        *woken = false;
    }
}
