//! The in-memory vault index (`docs/SPEC.md` 3.2.1; decision
//! `docs/decisions/2026-11-25-clients-index-in-memory-and-keep-local-history-as-files-with.md`):
//! notes, tasks, tokens, links and backlinks, project membership, tags and full-text search,
//! updated file by file and skipped when a file's content hash is unchanged.
//!
//! The index does no IO: the caller (the vault layer, the app, the server) hands it file
//! contents and stores [`Index::to_cache`] wherever it likes. Every answer is derived from the
//! files alone (E11), so dropping the index and rebuilding it gives the same answers.

mod cache;
mod derived;
mod links;
pub(crate) mod order;
mod project;
mod record;
mod view;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::format::ParsedNote;
use crate::paths::VaultPath;
use crate::project::Projects;
use crate::vault::ContentHash;

pub use cache::{CACHE_VERSION, CacheError};
pub use links::{Backlink, BacklinkTarget, LinkRef, LinkTarget, OutgoingLink};
pub use view::{
    GroupKey, HeadingHit, NoteInfo, ProjectInfo, SearchHit, SearchKind, TaskHit, TaskRef, ViewInfo,
    ViewQuery,
};

use derived::Derived;
use record::FileEntry;

/// Settings the index needs from the vault's `config.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexConfig {
    /// The vault's name (for `vault:` terms).
    pub vault: String,
    /// The folder whose notes are views (02: "Notes under `views/` (configurable)").
    pub views_dir: String,
    /// The folder whose direct subfolders are projects (`projects` in config.toml, R-3.1.36).
    pub projects_dir: String,
}

impl Default for IndexConfig {
    fn default() -> Self {
        Self {
            vault: String::new(),
            views_dir: "views".to_owned(),
            projects_dir: crate::vault::DEFAULT_PROJECTS.to_owned(),
        }
    }
}

/// What [`Index::upsert`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Upsert {
    /// The file was new.
    Added,
    /// The file's content changed, so it was parsed again.
    Updated,
    /// The content hash was the same; nothing was parsed.
    Unchanged,
}

/// The index of one vault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Index {
    config: IndexConfig,
    files: BTreeMap<VaultPath, FileEntry>,
    derived: Derived,
    projects: Projects,
    /// How many notes each direct subfolder of the projects folder holds (R-3.1.36), so the
    /// projects are recomputed only when a folder gains its first note or loses its last.
    project_folders: BTreeMap<String, usize>,
    /// Inside [`Index::bulk`]: whether the projects must be recomputed when it ends. Always
    /// false outside it.
    projects_pending: Option<bool>,
}

impl Index {
    /// An empty index.
    #[must_use]
    pub fn new(config: IndexConfig) -> Self {
        Self {
            config,
            files: BTreeMap::new(),
            derived: Derived::default(),
            projects: Projects::default(),
            project_folders: BTreeMap::new(),
            projects_pending: None,
        }
    }

    /// An index of the given files (markdown notes only; other paths are ignored).
    #[must_use]
    pub fn build(
        config: IndexConfig,
        files: impl IntoIterator<Item = (VaultPath, String)>,
    ) -> Self {
        let mut index = Self::new(config);
        index.bulk(|ix| {
            for (path, content) in files {
                ix.upsert(path, content);
            }
        });
        index
    }

    /// Runs `f`, which adds and removes files, and recomputes the projects once at the end
    /// instead of after each file that affects them (R-3.2.28: opening a vault stays linear).
    /// The projects seen inside `f` may be out of date.
    pub fn bulk<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let outer = self.projects_pending.replace(false);
        let result = f(self);
        let pending = self.projects_pending.take().unwrap_or(false);
        match outer {
            Some(o) => self.projects_pending = Some(o || pending),
            None if pending => self.refresh_projects(),
            None => {}
        }
        result
    }

    /// Recomputes the projects now, or at the end of the current [`Index::bulk`].
    fn projects_changed(&mut self) {
        match &mut self.projects_pending {
            Some(p) => *p = true,
            None => self.refresh_projects(),
        }
    }

    /// Counts a note added (`added`) or removed in its projects subfolder. Returns whether the
    /// set of project folders changed: the folder gained its first note or lost its last.
    pub(crate) fn count_project_note(&mut self, path: &VaultPath, added: bool) -> bool {
        let Some(folder) = crate::project::projects_subfolder(path, &self.config.projects_dir)
        else {
            return false;
        };
        if added {
            let n = self.project_folders.entry(folder.to_owned()).or_insert(0);
            *n += 1;
            *n == 1
        } else {
            match self.project_folders.get_mut(folder) {
                Some(n) if *n > 1 => {
                    *n -= 1;
                    false
                }
                Some(_) => {
                    self.project_folders.remove(folder);
                    true
                }
                None => false,
            }
        }
    }

    /// The configuration.
    #[must_use]
    pub fn config(&self) -> &IndexConfig {
        &self.config
    }

    /// Adds or replaces a file. A file whose content hash is unchanged is not parsed again;
    /// a path that is not markdown (`.md`) is ignored and reported as unchanged (R-3.2.19).
    pub fn upsert(&mut self, path: VaultPath, content: impl Into<String>) -> Upsert {
        let content = content.into();
        if !path.is_markdown() {
            return Upsert::Unchanged;
        }
        let hash = ContentHash::of(content.as_bytes());
        if self.files.get(&path).is_some_and(|e| e.hash == hash) {
            return Upsert::Unchanged;
        }
        let parsed = ParsedNote::parse(path, content);
        if self.insert_parsed(&parsed, hash) {
            Upsert::Updated
        } else {
            Upsert::Added
        }
    }

    /// Adds or replaces a file the caller has already parsed, by the same rules as
    /// [`Index::upsert`] (R-3.2.19): a path that is not markdown is ignored, and an unchanged
    /// hash does nothing; both are reported as unchanged.
    pub fn upsert_parsed(&mut self, parsed: &ParsedNote) -> Upsert {
        if !parsed.path.is_markdown() {
            return Upsert::Unchanged;
        }
        let hash = ContentHash::of(parsed.source().as_bytes());
        if self.files.get(&parsed.path).is_some_and(|e| e.hash == hash) {
            return Upsert::Unchanged;
        }
        if self.insert_parsed(parsed, hash) {
            Upsert::Updated
        } else {
            Upsert::Added
        }
    }

    fn insert_parsed(&mut self, parsed: &ParsedNote, hash: ContentHash) -> bool {
        let entry = FileEntry::from_parsed(parsed, hash);
        let old = self.files.remove(&parsed.path);
        if let Some(old) = &old {
            self.derived.remove(old);
        }
        let folders_changed = old.is_none() && self.count_project_note(&entry.path, true);
        let projects_changed = folders_changed
            || Self::affects_projects(&entry)
            || old.as_ref().is_some_and(Self::affects_projects);
        self.derived.add(&entry);
        self.files.insert(entry.path.clone(), entry);
        if projects_changed {
            self.projects_changed();
        }
        old.is_some()
    }

    /// Whether a change to this file's content can change the projects (R-3.1.36): any index
    /// note (`index.md`, ignoring letter case, R-3.1.3) holds a project's title, key, status or
    /// `type: project`. Other notes matter only by coming or going in the projects folder,
    /// which [`Index::count_project_note`] tracks.
    fn affects_projects(e: &FileEntry) -> bool {
        crate::project::is_index(&e.path)
    }

    /// Removes a file. Returns whether it was indexed.
    pub fn remove(&mut self, path: &VaultPath) -> bool {
        match self.files.remove(path) {
            Some(old) => {
                self.derived.remove(&old);
                let folders_changed = self.count_project_note(&old.path, false);
                if folders_changed || Self::affects_projects(&old) {
                    self.projects_changed();
                }
                true
            }
            None => false,
        }
    }

    /// Moves a file to a new path, keeping its content (it is parsed again, because the title
    /// and locations depend on the path). Returns whether `from` was indexed.
    pub fn rename(&mut self, from: &VaultPath, to: VaultPath) -> bool {
        match self.files.get(from).map(|e| e.source.clone()) {
            Some(source) => {
                self.remove(from);
                self.upsert(to, source);
                true
            }
            None => false,
        }
    }

    /// The indexed paths, in path order.
    pub fn paths(&self) -> impl Iterator<Item = &VaultPath> {
        self.files.keys()
    }

    /// The content hash a file was indexed at, if it is indexed. The vault layer compares it
    /// with the file on disk to find what changed since a cache was written.
    #[must_use]
    pub fn hash(&self, path: &VaultPath) -> Option<&ContentHash> {
        self.files.get(path).map(|e| &e.hash)
    }

    /// The number of notes and tasks.
    #[must_use]
    pub fn len(&self) -> (usize, usize) {
        (
            self.files.len(),
            self.files.values().map(|e| e.tasks.len()).sum(),
        )
    }

    /// Whether no file is indexed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }
}
