// SPDX-License-Identifier: AGPL-3.0-or-later
//! PDF text for search (R-3.2.48, docs/proposals/pdf-search.md): every PDF in the vault is read
//! page by page in the background, its text kept in a cache keyed by the file's content hash
//! (`.allmend/local/extract/v1/`), and its pages indexed as their own search documents.
//!
//! - [`extract`]: the text of one page, on lopdf's objects with our own walk of the content
//!   stream (every platform, the web's worker too).
//! - [`protocol`]: the line protocol of the helper process (`allmend __extract-pdf`).
//! - `helper` (native): the helper's page loop, each page's panic caught, and its memory
//!   watchdog.
//! - `runner` (native): the parent's side: starts the helper, enforces the time limits, kills it,
//!   resumes at the next page.
//! - [`cache`]: the cache entry, its JSON, and where it is kept.
//! - [`scan`]: the order PDFs are read in and the passes.
//!
//! Every outcome a malformed PDF can have (encrypted, unreadable, a page that took too long,
//! ran out of memory or crashed the extractor) is an expected end, logged at `debug` with a
//! short content hash, never a file name (E9).

pub mod cache;
pub mod extract;
#[cfg(not(target_arch = "wasm32"))]
pub mod helper;
pub mod protocol;
#[cfg(not(target_arch = "wasm32"))]
pub mod runner;
pub mod scan;

#[cfg(test)]
pub(crate) mod tests;

use serde::{Deserialize, Serialize};

/// The extractor's name and version as a cache entry records it. A change that makes other
/// text for the same PDF raises [`CACHE_VERSION`], so every PDF is read again (R-3.2.48).
pub const EXTRACTOR: &str = "lopdf 0.47.0 + allmend walk 3";

/// The cache's version: the `v1` folder under `.allmend/local/extract/`.
pub const CACHE_VERSION: u32 = 1;

/// Where a PDF's reading stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PdfState {
    /// Pages are still to read (`next` is the first).
    Partial,
    /// Every page was read or skipped.
    Done,
    /// The file is encrypted (with or without a password to open it): not read.
    Encrypted,
    /// The document can't be opened (not a PDF, or damaged beyond repair).
    Unreadable,
    /// The document couldn't be opened within the open limit's time or the memory limit.
    TooLarge,
}

impl PdfState {
    /// Whether nothing more is read until the file changes (or a retry, for `too-large`).
    #[must_use]
    pub fn is_final(self) -> bool {
        self != Self::Partial
    }
}

/// Why a page was skipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SkipReason {
    /// No text came for the page limit's time.
    Time,
    /// The extractor went over the memory limit on it.
    Memory,
    /// The extractor panicked on it, or the helper died.
    Crash,
    /// Its text went over a cap (R-3.2.48: 1 MiB a page, 64 MiB a file): cut short at the page's
    /// cap, or left out past the file's (assumed 2026-12-02, not confirmed).
    TooMuchText,
}

impl SkipReason {
    /// The reason's name, as the cache and the helper's lines spell it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Time => "time",
            Self::Memory => "memory",
            Self::Crash => "crash",
            Self::TooMuchText => "too-much-text",
        }
    }

    /// The reason named `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "time" => Some(Self::Time),
            "memory" => Some(Self::Memory),
            "crash" => Some(Self::Crash),
            "too-much-text" => Some(Self::TooMuchText),
            _ => None,
        }
    }
}

/// The limits on reading one PDF (R-3.2.48; §Q2 of the proposal).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The time one file gets per pass, counted from the moment its document is open.
    pub file: std::time::Duration,
    /// The time one page may take with no text arriving.
    pub page: std::time::Duration,
    /// The time opening the document may take.
    pub open: std::time::Duration,
    /// The extractor's memory, in bytes.
    pub memory: u64,
}

impl Default for Limits {
    /// 30 s per file per pass, 10 s per page, 60 s to open, 512 MB.
    fn default() -> Self {
        Self {
            file: std::time::Duration::from_secs(30),
            page: std::time::Duration::from_secs(10),
            open: std::time::Duration::from_secs(60),
            memory: 512 * 1024 * 1024,
        }
    }
}

/// A short, non-identifying name of a PDF for logs: the first 12 hex digits of its content hash
/// (E9: file names are the user's).
#[must_use]
pub fn log_name(hash: &str) -> &str {
    hash.get(..12).unwrap_or(hash)
}
