// SPDX-License-Identifier: AGPL-3.0-or-later
//! The extraction cache (R-3.2.48): what was read of each distinct PDF, keyed by the SHA-256 of
//! its bytes, in `.allmend/local/extract/v1/<hash>.json` where the vault is a folder (in memory
//! otherwise). Never synced, rebuildable: delete it and every PDF is read again.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use super::protocol::Line;
use super::{CACHE_VERSION, EXTRACTOR, PdfState, SkipReason};

/// The most text kept of one PDF, in bytes: pages past it are recorded as read, without text, and
/// as skipped for `too-much-text`.
/// Each page is bounded by the extractor ([`super::extract::MAX_PAGE_TEXT_BYTES`]); this bounds
/// the file, so a hostile PDF of many pages can't fill the parent's memory, the cache or the
/// index (R-3.2.48's limits contain hostile PDFs).
pub const MAX_FILE_TEXT_BYTES: usize = 64 << 20;

/// One page's text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageText {
    /// The page, 1-based.
    pub page: u32,
    /// Its text (empty for a page without text).
    pub text: String,
}

/// A page that was skipped, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedPage {
    /// The page, 1-based.
    pub page: u32,
    /// Why.
    pub reason: SkipReason,
}

/// What was read of one PDF.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheEntry {
    /// The cache's version ([`CACHE_VERSION`]).
    pub version: u32,
    /// The extractor that read it ([`EXTRACTOR`]).
    pub extractor: String,
    /// The document's pages, 0 until it was opened.
    pub pages: u32,
    /// The pages read, in page order.
    pub read: Vec<PageText>,
    /// The pages skipped, in page order. Not retried until the file changes. A page cut short
    /// for `too-much-text` is in `read` too, with the text kept of it.
    pub skipped: Vec<SkippedPage>,
    /// The page the next pass starts at.
    pub next: u32,
    /// Where it stands.
    pub state: PdfState,
    /// The bytes of text in `read`, kept as pages come in so each page costs the same however
    /// many came before. Not stored; equal on every entry.
    #[serde(skip)]
    kept: KeptText,
}

/// The text bytes of the first `pages` entries of [`CacheEntry::read`]. Counted again when `read`
/// was changed from outside (it is public), detected by its length.
#[derive(Debug, Clone, Copy, Default)]
struct KeptText {
    pages: usize,
    bytes: usize,
}

/// A tally derived from `read`, so it never makes two entries differ.
impl PartialEq for KeptText {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for KeptText {}

impl Default for CacheEntry {
    fn default() -> Self {
        Self::new()
    }
}

impl CacheEntry {
    /// Nothing read yet.
    #[must_use]
    pub fn new() -> Self {
        Self {
            version: CACHE_VERSION,
            extractor: EXTRACTOR.to_owned(),
            pages: 0,
            read: Vec::new(),
            skipped: Vec::new(),
            next: 1,
            state: PdfState::Partial,
            kept: KeptText::default(),
        }
    }

    /// The bytes of text kept in `read`: counted once, then kept up as pages come in.
    fn kept_bytes(&mut self) -> usize {
        if self.kept.pages != self.read.len() {
            self.kept = KeptText {
                pages: self.read.len(),
                bytes: self.read.iter().map(|p| p.text.len()).sum(),
            };
        }
        self.kept.bytes
    }

    /// Takes in one line of the helper's output. Pages before `next` (a line repeated by a
    /// restarted helper) change nothing. A page whose text was cut short at the page's cap, or
    /// left out at the file's ([`MAX_FILE_TEXT_BYTES`]), is read and also listed as skipped for
    /// `too-much-text` (R-3.2.48), so no text is dropped unreported.
    pub fn apply(&mut self, line: Line) {
        self.apply_within(line, MAX_FILE_TEXT_BYTES);
    }

    /// [`CacheEntry::apply`] with `cap` bytes of text for the file.
    pub(crate) fn apply_within(&mut self, line: Line, cap: usize) {
        match line {
            Line::Open { pages } => {
                self.pages = pages;
                self.finish_if_through();
            }
            Line::Page { page, text, cut } if page >= self.next => {
                let kept = self.kept_bytes();
                // Only a page with text can go over (the kept text is within the cap).
                let over = kept.saturating_add(text.len()) > cap;
                let text = if over { String::new() } else { text };
                self.kept = KeptText {
                    pages: self.read.len() + 1,
                    bytes: kept + text.len(),
                };
                self.read.push(PageText { page, text });
                if cut || over {
                    self.skipped.push(SkippedPage {
                        page,
                        reason: SkipReason::TooMuchText,
                    });
                }
                self.next = page.saturating_add(1);
                self.finish_if_through();
            }
            Line::Skipped { page, reason } if page >= self.next => self.skip(page, reason),
            Line::Done { pages } => {
                self.pages = pages;
                self.next = pages.saturating_add(1);
                self.state = PdfState::Done;
            }
            Line::Encrypted => self.state = PdfState::Encrypted,
            Line::Unreadable => self.state = PdfState::Unreadable,
            Line::Page { .. } | Line::Skipped { .. } => {}
        }
    }

    /// Skips `page` for `reason`; the next pass starts after it. A page already passed, or past
    /// the end of an opened document, changes nothing.
    pub fn skip(&mut self, page: u32, reason: SkipReason) {
        if page < self.next || (self.pages > 0 && page > self.pages) {
            return;
        }
        self.skipped.push(SkippedPage { page, reason });
        self.next = page.saturating_add(1);
        self.finish_if_through();
    }

    /// The extractor ended without its last line, for `reason`, on the next page: once the
    /// document was `opened`, that page is skipped; before, the document is too large to open
    /// (out of time or memory) or unreadable (a crash). One rule for the helper's runner and the
    /// web's worker. An entry whose state is final already stays as it is.
    pub fn ended(&mut self, reason: SkipReason, opened: bool) {
        if self.state.is_final() {
            return;
        }
        if opened {
            self.skip(self.next, reason);
        } else {
            self.state = match reason {
                SkipReason::Time | SkipReason::Memory => PdfState::TooLarge,
                // Text is capped only once a page is read; before, it can only be a failure.
                SkipReason::Crash | SkipReason::TooMuchText => PdfState::Unreadable,
            };
        }
    }

    fn finish_if_through(&mut self) {
        if self.pages > 0 && self.next > self.pages && self.state == PdfState::Partial {
            self.state = PdfState::Done;
        }
    }

    /// Whether it was made by this extractor and cache version (else it is read again).
    #[must_use]
    pub fn is_current(&self) -> bool {
        self.version == CACHE_VERSION && self.extractor == EXTRACTOR
    }

    /// The entry as stored.
    ///
    /// # Errors
    /// Never in practice (every field serialises).
    pub fn to_json(&self) -> serde_json::Result<String> {
        serde_json::to_string(self)
    }

    /// The entry stored as `json`, `None` when it is not one (a damaged file is read again).
    #[must_use]
    pub fn from_json(json: &[u8]) -> Option<Self> {
        serde_json::from_slice(json).ok()
    }
}

/// Where cache entries are kept.
pub trait CacheStore: Send + Sync {
    /// The entry for `key` (a content hash in hex), if there is a usable one.
    fn get(&self, key: &str) -> Option<CacheEntry>;
    /// Keeps `entry` for `key`, replacing what was there.
    ///
    /// # Errors
    /// When it can't be written.
    fn put(&self, key: &str, entry: &CacheEntry) -> std::io::Result<()>;
    /// Every key held.
    fn keys(&self) -> Vec<String>;
    /// Drops `key`'s entry.
    fn remove(&self, key: &str);
}

/// Entries in memory, for a vault that is not a local folder.
#[derive(Debug, Default)]
pub struct MemoryStore {
    entries: Mutex<HashMap<String, CacheEntry>>,
}

impl CacheStore for MemoryStore {
    fn get(&self, key: &str) -> Option<CacheEntry> {
        self.entries.lock().ok()?.get(key).cloned()
    }

    fn put(&self, key: &str, entry: &CacheEntry) -> std::io::Result<()> {
        if let Ok(mut m) = self.entries.lock() {
            m.insert(key.to_owned(), entry.clone());
        }
        Ok(())
    }

    fn keys(&self) -> Vec<String> {
        self.entries
            .lock()
            .map_or_else(|_| Vec::new(), |m| m.keys().cloned().collect())
    }

    fn remove(&self, key: &str) {
        if let Ok(mut m) = self.entries.lock() {
            m.remove(key);
        }
    }
}

/// Whether `key` is a content hash as the cache names files: 64 lowercase hex digits.
#[must_use]
pub fn is_key(key: &str) -> bool {
    key.len() == 64
        && key
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// What the cache knows of a path, so an unchanged PDF is not hashed again: its stamp (size and
/// modification time) when last hashed, and the hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathStamp {
    /// The size in bytes.
    pub len: u64,
    /// The modification time, the status-change time and the file identity, as text (JSON
    /// numbers can't hold every `i128`).
    pub modified: String,
    /// The content hash, hex.
    pub hash: String,
}

/// The stamps of every PDF path last seen, as kept in `paths.json` beside the entries.
pub type PathStamps = BTreeMap<String, PathStamp>;

#[cfg(not(target_arch = "wasm32"))]
pub use dir::DirStore;

#[cfg(not(target_arch = "wasm32"))]
mod dir {
    use std::io::Write;
    use std::path::{Path, PathBuf};

    use super::{CacheEntry, CacheStore, PathStamps, is_key};

    /// Entries as files in a folder (`.allmend/local/extract/v1/`), each written to a temporary
    /// file and renamed over the old one, so a reader never sees half an entry. Two processes
    /// writing the same key write the same text.
    #[derive(Debug, Clone)]
    pub struct DirStore {
        dir: PathBuf,
    }

    impl DirStore {
        /// The store in `dir` (created on the first write).
        #[must_use]
        pub fn new(dir: PathBuf) -> Self {
            Self { dir }
        }

        /// Its folder.
        #[must_use]
        pub fn dir(&self) -> &Path {
            &self.dir
        }

        fn write(&self, name: &str, data: &[u8]) -> std::io::Result<()> {
            write_in(&self.dir, name, data)
        }

        /// The stamps last kept (`paths.json`); empty when there are none or they can't be read.
        #[must_use]
        pub fn stamps(&self) -> PathStamps {
            std::fs::read(self.dir.join("paths.json"))
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default()
        }

        /// Keeps the stamps.
        ///
        /// # Errors
        /// When they can't be written.
        pub fn put_stamps(&self, stamps: &PathStamps) -> std::io::Result<()> {
            let json = serde_json::to_vec(stamps).map_err(std::io::Error::other)?;
            self.write("paths.json", &json)
        }
    }

    /// Writes `data` to `dir/name` through a temporary file renamed over it.
    fn write_in(dir: &Path, name: &str, data: &[u8]) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
        let result = (|| {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(data)?;
            f.sync_all()?;
            std::fs::rename(&tmp, dir.join(name))
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        result
    }

    impl CacheStore for DirStore {
        fn get(&self, key: &str) -> Option<CacheEntry> {
            if !is_key(key) {
                return None;
            }
            let bytes = std::fs::read(self.dir.join(format!("{key}.json"))).ok()?;
            CacheEntry::from_json(&bytes).filter(CacheEntry::is_current)
        }

        fn put(&self, key: &str, entry: &CacheEntry) -> std::io::Result<()> {
            if !is_key(key) {
                return Err(std::io::Error::other("not a content hash"));
            }
            let json = entry.to_json().map_err(std::io::Error::other)?;
            self.write(&format!("{key}.json"), json.as_bytes())
        }

        fn keys(&self) -> Vec<String> {
            let Ok(entries) = std::fs::read_dir(&self.dir) else {
                return Vec::new();
            };
            entries
                .flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    name.strip_suffix(".json")
                        .filter(|k| is_key(k))
                        .map(str::to_owned)
                })
                .collect()
        }

        fn remove(&self, key: &str) {
            if is_key(key) {
                // Best effort: one still there is removed on the next clean-up.
                let _ = std::fs::remove_file(self.dir.join(format!("{key}.json")));
            }
        }
    }
}
