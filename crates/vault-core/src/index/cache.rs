// SPDX-License-Identifier: AGPL-3.0-or-later
//! The serialised cache (R-3.2.27): the file records, never the derived tables, which are
//! rebuilt on load. A cache from another version, or one that fails any check, is rejected as a
//! whole and the caller rebuilds from the files.

use serde::{Deserialize, Serialize};

use super::record::FileEntry;
use super::{Index, IndexConfig};
use crate::vault::ContentHash;

/// The cache layout version. Bump it whenever the per-file records or what they are extracted from
/// changes.
pub const CACHE_VERSION: u32 = 7;

/// Why a cache was not loaded. Every case means: rebuild from the files.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CacheError {
    /// Written by another cache layout, vault format or build.
    #[error("the index cache is from another version")]
    Version,
    /// Not a readable cache, or its contents disagree with themselves.
    #[error("the index cache is damaged")]
    Corrupt,
}

#[derive(Serialize, Deserialize)]
struct CacheFile {
    cache_version: u32,
    format_version: u32,
    build: String,
    config: IndexConfig,
    files: Vec<FileEntry>,
}

#[derive(Deserialize)]
struct Header {
    cache_version: u32,
    format_version: u32,
    build: String,
}

const BUILD: &str = env!("CARGO_PKG_VERSION");

impl Index {
    /// The index as bytes for `.allmend/local/index.cache`.
    ///
    /// # Errors
    /// Only if serialisation fails, which the record types do not do.
    pub fn to_cache(&self) -> Result<Vec<u8>, CacheError> {
        let file = CacheFile {
            cache_version: CACHE_VERSION,
            format_version: crate::FORMAT_VERSION,
            build: BUILD.to_owned(),
            config: self.config.clone(),
            files: self.files.values().cloned().collect(),
        };
        serde_json::to_vec(&file).map_err(|_| CacheError::Corrupt)
    }

    /// An index from cache bytes, under the caller's current `config` (read from
    /// `.allmend/config.toml` now, so a renamed vault or views folder is never answered from the
    /// cache's old copy; the cached records do not depend on it). The version must match
    /// exactly, and every record must carry the hash of its own text and appear once; otherwise
    /// nothing is trusted.
    ///
    /// # Errors
    /// [`CacheError::Version`] or [`CacheError::Corrupt`]; rebuild from the files in either case.
    pub fn from_cache(bytes: &[u8], config: IndexConfig) -> Result<Self, CacheError> {
        let header: Header = serde_json::from_slice(bytes).map_err(|_| CacheError::Corrupt)?;
        if header.cache_version != CACHE_VERSION
            || header.format_version != crate::FORMAT_VERSION
            || header.build != BUILD
        {
            return Err(CacheError::Version);
        }
        let file: CacheFile = serde_json::from_slice(bytes).map_err(|_| CacheError::Corrupt)?;
        let mut index = Index::new(config);
        for entry in file.files {
            let consistent = entry.hash == ContentHash::of(entry.source.as_bytes())
                && entry.path.is_markdown()
                && entry.body_start <= entry.source.len()
                && entry
                    .tasks
                    .iter()
                    .enumerate()
                    .all(|(i, t)| t.parent.is_none_or(|p| p < i))
                && entry
                    .links
                    .iter()
                    .all(|l| l.task.is_none_or(|p| p < entry.tasks.len()));
            if !consistent || index.files.contains_key(&entry.path) {
                return Err(CacheError::Corrupt);
            }
            let hidden = index.hides_tasks(&entry);
            index.derived.add(&entry, hidden);
            index.files.insert(entry.path.clone(), entry);
        }
        index.refresh_projects();
        index.rebuild_graph();
        Ok(index)
    }
}
