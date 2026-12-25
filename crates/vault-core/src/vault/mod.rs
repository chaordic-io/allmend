// SPDX-License-Identifier: AGPL-3.0-or-later
//! Opening a vault: config, `AGENTS.md`, compare-and-swap writes, history, undo and the file
//! watcher (`docs/SPEC.md` 3.3.1, R-3.3.1 to R-3.3.14).
//!
//! Every write goes through [`Vault::write`] or [`Vault::write_with_retry`]: under the vault's
//! write lock it checks the file's current hash, swaps the content in atomically and appends a
//! history record with the actor. A file someone else changed in the meantime is a
//! [`WriteOutcome::Conflict`], never overwritten.

mod case_rename;
mod config;
pub mod device;
mod env;
mod fs;
mod guide;
mod hash;
pub mod members;
pub mod presence;
#[cfg(not(target_arch = "wasm32"))]
pub mod probe;
pub mod procedure_example;
pub mod reads;
#[cfg(not(target_arch = "wasm32"))]
pub mod scan;
pub mod starter;
mod templates;
mod undo;
#[cfg(all(feature = "watch", not(target_arch = "wasm32")))]
mod watch;

pub use case_rename::{CASE_RENAME_RECORD, FolderCaseRename};
pub use config::{
    AgentChange, AgentColor, CONFIG_PATH, ClaimMode, ConfigError, DAILY_NOTE_TOKENS,
    DEFAULT_BOOKMARKS, DEFAULT_CLAIM_STALE_MINUTES, DEFAULT_DAILY_NOTE, DEFAULT_HISTORY_DAYS,
    DEFAULT_INBOX, DEFAULT_NAME, DEFAULT_STATUSES, DEFAULT_TEMPLATES, DEFAULT_TIMEZONE,
    DailyNotePatternError, KNOWN_KEYS, KeyChange, MAX_AGENT_LABEL_CHARS, MAX_HISTORY_DAYS,
    MIN_HISTORY_DAYS, VaultConfig, checked_statuses, daily_note_path, default_statuses, edit_agent,
    edit_int_key, edit_key, valid_agent_label, weekday_name,
};
pub use device::{DEVICE_STAMP, DeviceId, Foreign};
#[cfg(not(target_arch = "wasm32"))]
pub use env::SystemClock;
pub use env::{Clock, ManualClock, OsIdGen};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use fs::real_folder;
#[cfg(test)]
pub(crate) use fs::testing::{FoldingFs, TestFs};
pub use fs::{
    Fs, FsError, LOCAL_DIR, Listing, MemoryFs, SkipReason, SkippedPath, Stamp, SwapOutcome,
    TEMP_MARKER, is_local, is_temp_name, is_unlisted,
};
#[cfg(not(target_arch = "wasm32"))]
pub use fs::{LockTry, NOT_OWNER_HINT, NativeFs};
pub use guide::{
    AGENTS_MD, GUIDE_BODY, GUIDE_END, GUIDE_ESSENTIALS, GUIDE_REFERENCE, GUIDE_RULES, GUIDE_START,
    GUIDE_VERSION, GuideBlock, guide_block, refreshed_agents_md, work_on_task_prompt,
};
pub use hash::{ContentHash, HashParseError};
pub use templates::{BY_PROJECT_MD, INBOX_MD, TODAY_MD, UPCOMING_MD};
pub use undo::{UndoMerge, UndoOutcome};
#[cfg(all(feature = "watch", not(target_arch = "wasm32")))]
pub use watch::{WatchEvent, WatchOptions, Watcher};

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::format::{Edit, EditError, apply_edits};
use crate::history::{
    Actor, AgentDetails, ChangeId, ChangeOp, ChangeRecord, ClaimNote, Coauthorship, CompactReport,
    History, MergeNote,
};
use crate::ids::IdGen;
use crate::merge::ConflictInfo;
use crate::paths::{PathError, VaultPath};

pub use crate::paths::VAULT_DIR;

/// The default number of retries of [`Vault::write_with_retry`] (R-3.3.6).
pub const DEFAULT_RETRIES: usize = 3;

/// Why a vault operation failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VaultError {
    /// The storage failed.
    #[error(transparent)]
    Fs(#[from] FsError),
    /// The config cannot be read.
    #[error(transparent)]
    Config(#[from] ConfigError),
    /// A path is not portable.
    #[error(transparent)]
    Path(#[from] PathError),
    /// `init` found an existing `.allmend/config.toml`.
    #[error("this folder is already a vault (`{path}` exists)", path = CONFIG_PATH)]
    AlreadyInitialised,
    /// `open` found no `.allmend/config.toml`.
    #[error("this folder is not a vault (no `{path}`); run `allmend init`", path = CONFIG_PATH)]
    NotInitialised,
    /// A note is not valid UTF-8.
    #[error("`{0}` is not valid UTF-8 text")]
    NotUtf8(VaultPath),
    /// Span edits do not fit the file's current content.
    #[error(transparent)]
    Edit(#[from] EditError),
    /// Span edits were given for a file that does not exist.
    #[error("cannot apply edits to `{0}`, which does not exist")]
    EditMissing(VaultPath),
    /// No history record has this id.
    #[error("no change `{0}` in history")]
    UnknownChange(ChangeId),
    /// A blob a record refers to is missing (removed by hand, or the log was edited).
    #[error("history has no content for `{0}`")]
    MissingBlob(ContentHash),
    /// Writes under `.allmend/local/` go through history and caches, not the vault write path.
    #[error("`{0}` is under `{local}/`, which the vault does not write through this path", local = LOCAL_DIR)]
    LocalPath(VaultPath),
    /// A move into another letter-case spelling of a folder, on storage that folds case
    /// (R-3.10.16), where the folder keeps its spelling while it holds a file.
    #[error(
        "`{from}` and `{to}` differ only in letter case, and this storage keeps a folder's \
         spelling while anything is in it; rename the folder itself, with all it holds"
    )]
    FolderCaseOnly {
        /// The folder as it is.
        from: VaultPath,
        /// The spelling asked for.
        to: VaultPath,
    },
    /// A folder renamed only in letter case, on storage that folds case (R-3.10.16), that kept
    /// its old spelling after every file it lists moved: something the listing leaves out (a
    /// temporary file, a file with an unusable name) still holds it. Every file was moved back.
    #[error(
        "`{from}` kept its spelling because it holds something the vault does not list (such as \
         a temporary or unreadable file); remove that, then rename it to `{to}` again"
    )]
    FolderCaseKept {
        /// The folder as it is.
        from: VaultPath,
        /// The spelling asked for.
        to: VaultPath,
    },
    /// The OS offered no randomness for ids.
    #[error("the operating system offered no randomness: {0}")]
    Random(String),
    /// Another program kept changing the file while this one tried to write it.
    #[error("`{0}` kept changing while it was being written; try again")]
    Busy(VaultPath),
}

/// A file's text and the hash to pass back as `expected` when writing it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileVersion {
    /// The content.
    pub content: String,
    /// Its hash.
    pub hash: ContentHash,
}

/// What [`Vault::write`] should make of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewContent {
    /// Replace the whole content.
    Text(String),
    /// Replace the whole content with bytes (attachments, sync).
    Bytes(Vec<u8>),
    /// Apply span edits to the current content (the version with the expected hash).
    Edits(Vec<Edit>),
    /// Remove the file.
    Delete,
}

/// The result of a compare-and-swap write (R-3.3.5).
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)] // returned once per write and matched at once, never stored in bulk: boxing the record would only add an allocation per write
pub enum WriteOutcome {
    /// The file was written and history has the change.
    Written(ChangeRecord),
    /// The new content equals the current one; nothing was written or recorded.
    Unchanged {
        /// The file's hash (`None`: it does not exist and was not to be created).
        hash: Option<ContentHash>,
    },
    /// The file's hash was not the expected one; nothing was written.
    Conflict {
        /// The file's hash now (`None`: it does not exist).
        current_hash: Option<ContentHash>,
        /// The file's content now (invalid UTF-8 replaced by U+FFFD).
        current_content: Option<String>,
    },
}

impl WriteOutcome {
    /// The change, if the write happened.
    #[must_use]
    pub fn change(&self) -> Option<&ChangeRecord> {
        match self {
            Self::Written(change) => Some(change),
            _ => None,
        }
    }
}

/// Why [`Vault::write_with_retry`] gave up.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RetryError<E> {
    /// The operation itself failed.
    #[error("the operation failed: {0}")]
    Op(E),
    /// The vault failed.
    #[error(transparent)]
    Vault(VaultError),
    /// The file kept changing underneath; the last conflict.
    #[error("`{path}` kept changing while it was written ({attempts} attempts)")]
    Conflict {
        /// The file.
        path: VaultPath,
        /// How many times the operation was applied.
        attempts: usize,
        /// The file's hash at the last attempt.
        current_hash: Option<ContentHash>,
        /// The file's content at the last attempt.
        current_content: Option<String>,
    },
}

/// The environment a vault runs in: its clock and its source of randomness (R-3.3.14).
pub struct VaultEnv {
    /// The clock history records use.
    pub clock: Arc<dyn Clock>,
    /// Randomness for change ids and for the ids ops generate.
    pub id_gen: Box<dyn IdGen + Send>,
}

impl fmt::Debug for VaultEnv {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VaultEnv").finish_non_exhaustive()
    }
}

impl VaultEnv {
    /// The system clock and OS randomness.
    ///
    /// # Errors
    /// The OS offered no randomness.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn system() -> Result<Self, VaultError> {
        Ok(Self {
            clock: Arc::new(SystemClock),
            id_gen: Box::new(OsIdGen::new().map_err(|e| VaultError::Random(e.to_string()))?),
        })
    }
}

struct Inner {
    fs: Arc<dyn Fs>,
    /// The settings as last read: at the open, after [`Vault::edit_agent`], and when
    /// [`Vault::refresh_config`] found the file changed (R-3.3.88).
    config: std::sync::RwLock<Arc<VaultConfig>>,
    history: History,
    clock: Arc<dyn Clock>,
    id_gen: Mutex<Box<dyn IdGen + Send>>,
    /// Why the history compaction the open ran failed ([`Vault::compaction_error`]).
    compaction_error: std::sync::OnceLock<VaultError>,
    /// Why putting back what a stopped case-only rename left at the open failed
    /// ([`Vault::case_rename_error`]).
    case_rename_error: std::sync::OnceLock<VaultError>,
    /// Why refreshing the managed block of `AGENTS.md` at the open failed
    /// ([`Vault::guide_error`]).
    guide_error: std::sync::OnceLock<VaultError>,
    /// Per-computer state from another device that the open found (R-3.3.116).
    foreign: std::sync::OnceLock<Foreign>,
    /// Whether this open told Dropbox to leave the `.allmend/local` it made alone (R-3.3.118).
    dropbox_excluded_now: std::sync::OnceLock<bool>,
    /// The sync tools the vault's folder is in, found on first use (R-3.3.118).
    sync_tools: std::sync::OnceLock<Vec<crate::sync_tools::SyncTool>>,
    /// The computer names known to share the vault, read on first use and again by
    /// [`Vault::refresh_computer_names`] (R-3.1.86).
    computer_names: std::sync::Mutex<Option<Vec<String>>>,
    /// Why checking the device stamp or writing `.allmend/.gitignore` at the open failed
    /// ([`Vault::device_error`]).
    device_error: std::sync::OnceLock<VaultError>,
    /// What an agent's writes record beside its actor (R-3.3.111): set by the CLI for its run
    /// and by the MCP server for each call ([`Vault::agent_details_scope`]).
    agent_details: Mutex<Option<AgentDetails>>,
}

/// An open vault. Cheap to clone; clones share the storage, history and environment.
#[derive(Clone)]
pub struct Vault {
    inner: Arc<Inner>,
}

impl fmt::Debug for Vault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Vault")
            .field("config", &self.config())
            .finish_non_exhaustive()
    }
}

/// Puts back the agent details that were set before [`Vault::agent_details_scope`].
#[derive(Debug)]
pub struct AgentDetailsScope {
    vault: Vault,
    previous: Option<AgentDetails>,
}

impl Drop for AgentDetailsScope {
    fn drop(&mut self) {
        self.vault.set_agent_details(self.previous.take());
    }
}

fn to_text(path: &VaultPath, bytes: Option<Vec<u8>>) -> Result<Option<String>, VaultError> {
    bytes
        .map(|b| String::from_utf8(b).map_err(|_| VaultError::NotUtf8(path.clone())))
        .transpose()
}

fn lossy(bytes: Option<&[u8]>) -> Option<String> {
    bytes.map(|b| String::from_utf8_lossy(b).into_owned())
}

fn hash_of(bytes: Option<&[u8]>) -> Option<ContentHash> {
    bytes.map(ContentHash::of)
}

fn config_path() -> VaultPath {
    VaultPath::new(CONFIG_PATH).unwrap_or_else(|_| unreachable!())
}

/// `.allmend/.gitignore` (R-3.3.117).
pub const GITIGNORE_PATH: &str = concat!(vault_dir!(), "/.gitignore");

fn gitignore_path() -> VaultPath {
    VaultPath::new(GITIGNORE_PATH).unwrap_or_else(|_| unreachable!())
}

impl Vault {
    /// Creates a vault (R-3.3.3): `.allmend/config.toml`, `AGENTS.md`, the inbox and the default
    /// views, without the starter templates ([`Vault::init_choosing_starters`] with `Some(set)`
    /// adds them). Files that already exist are left as they are; each new file is a change by
    /// `actor` in history.
    ///
    /// The config always gets `statuses` written (R-3.1.65): the names in `config.statuses`,
    /// which the caller gives in its user's language (the app's catalogue defaults), else
    /// [`DEFAULT_STATUSES`] (the CLI's English).
    ///
    /// # Errors
    /// [`VaultError::AlreadyInitialised`] if the config exists; [`VaultError::Config`] for
    /// status names a config could not hold; storage errors.
    pub fn init(
        fs: Arc<dyn Fs>,
        config: VaultConfig,
        actor: &Actor,
        env: VaultEnv,
    ) -> Result<Self, VaultError> {
        Self::init_with(fs, config, None, actor, env)
    }

    /// [`Vault::init`] plus, with `Some(set)`, that set's starter templates in the templates
    /// folder (R-3.3.3, R-3.1.88), each a change by `actor`: what `allmend init` and the apps
    /// create. With `None`, no starter templates and no templates folder at all (R-3.3.56,
    /// R-3.6.149: the user chose not to add them), as [`Vault::init`].
    ///
    /// # Errors
    /// As [`Vault::init`].
    pub fn init_choosing_starters(
        fs: Arc<dyn Fs>,
        config: VaultConfig,
        starters: Option<&starter::StarterSet>,
        actor: &Actor,
        env: VaultEnv,
    ) -> Result<Self, VaultError> {
        Self::init_with(fs, config, starters, actor, env)
    }

    fn init_with(
        fs: Arc<dyn Fs>,
        mut config: VaultConfig,
        starters: Option<&starter::StarterSet>,
        actor: &Actor,
        env: VaultEnv,
    ) -> Result<Self, VaultError> {
        if fs.read(&config_path())?.is_some() {
            return Err(VaultError::AlreadyInitialised);
        }
        config.statuses = Some(match &config.statuses {
            Some(names) => checked_statuses(names)?,
            None => default_statuses(),
        });
        let vault = Self::from_parts(fs, config, env);
        vault.settle_device();
        let config_text = vault.config().to_toml();
        let mut files: Vec<(VaultPath, &str)> = vec![
            (config_path(), config_text.as_str()),
            (vault.config().inbox.clone(), templates::INBOX_MD),
            (gitignore_path(), templates::GITIGNORE),
        ];
        for (path, text) in templates::INIT_FILES {
            files.push((VaultPath::new(path)?, text));
        }
        if let Some(set) = starters {
            files.extend(vault.starters_lacking(set)?);
        }
        for (path, text) in files {
            match vault.write(&path, None, &NewContent::Text(text.to_owned()), actor)? {
                WriteOutcome::Conflict { .. } if path == config_path() => {
                    return Err(VaultError::AlreadyInitialised);
                }
                _ => {} // an existing file is kept as it is
            }
        }
        Ok(vault)
    }

    /// The starters of `set` a folder being made a vault lacks, at their paths (R-3.3.3), chosen
    /// as `add_starter_templates` chooses them (R-3.10.50): in the templates folder as an
    /// existing file or empty folder spells it, and none whose file name a template note at any
    /// depth already has, letter case ignored (R-3.1.88).
    fn starters_lacking(
        &self,
        set: &starter::StarterSet,
    ) -> Result<Vec<(VaultPath, &'static str)>, VaultError> {
        let fs = self.fs();
        let listed = fs.list()?.files;
        let empties = fs.shown_empty_folders()?;
        let folder =
            starter::templates_folder_as_spelt(&self.config().templates(), &listed, &empties);
        let dir = folder.as_str().to_owned();
        let templates = listed
            .iter()
            .filter(|p| p.is_markdown() && crate::index::is_template_in(&dir, p));
        Ok(starter::missing_starters(
            &starter::starter_paths(set, &folder)?,
            templates,
        ))
    }

    /// Opens an existing vault: reads `.allmend/config.toml` (R-3.3.4).
    ///
    /// # Errors
    /// [`VaultError::NotInitialised`], an unreadable config, storage errors.
    pub fn open(fs: Arc<dyn Fs>, env: VaultEnv) -> Result<Self, VaultError> {
        let vault = Self::open_without_compaction(fs, env)?;
        // History retention runs here, at most once a day (R-3.3.12). It rewrites the log
        // atomically, so a failure (read-only storage, a full disk) leaves history as it was;
        // it never stops the vault opening, and the next open tries again. The failure is kept
        // for the caller to report ([`Vault::compaction_error`], E9).
        if let Err(e) = vault.compact_history_if_due() {
            let _ = vault.inner.compaction_error.set(e);
        }
        // A newer version refreshes the managed block of `AGENTS.md` (R-3.3.72). A failure
        // never stops the open either; the next open tries again.
        if let Err(e) = vault.refresh_agents_guide() {
            let _ = vault.inner.guide_error.set(e);
        }
        // A vault folder on this computer keeps git away from its per-computer state
        // (R-3.3.117); a failure is a warning, as above.
        if let Err(e) = vault.ensure_gitignore() {
            let _ = vault.inner.device_error.set(e);
        }
        Ok(vault)
    }

    /// Tells Dropbox to leave `.allmend/local` alone when the vault is in a Dropbox folder and
    /// this open is about to make that folder, so nothing in it was ever synced (R-3.3.118), then
    /// checks the device stamp (R-3.3.115, R-3.3.116). A failure is kept for
    /// [`Vault::open_warnings`] and never stops the open.
    fn settle_device(&self) {
        #[cfg(not(target_arch = "wasm32"))]
        self.exclude_new_local_from_dropbox();
        match device::settle(self.inner.fs.as_ref()) {
            Ok(Some(foreign)) => {
                let _ = self.inner.foreign.set(foreign);
            }
            Ok(None) => {}
            Err(e) => {
                let _ = self.inner.device_error.set(VaultError::Fs(e));
            }
        }
    }

    /// Makes `.allmend/local` with Dropbox's ignore attribute when the vault is in a Dropbox
    /// folder and has none yet (R-3.3.118). An existing folder is left to the person (the
    /// notice): Dropbox removes a folder it is told to ignore from the other computers, where
    /// it may be in use (docs/spikes/2026-12-03-bring-your-own-sync.md §3).
    #[cfg(not(target_arch = "wasm32"))]
    fn exclude_new_local_from_dropbox(&self) {
        use crate::sync_tools::SyncTool;
        // None when a part of it is a symbolic link or a file: nothing is made where it points.
        let Some(local) = self.inner.fs.local_dir() else {
            return;
        };
        if std::fs::symlink_metadata(&local).is_ok()
            || !self.sync_tools().contains(&SyncTool::Dropbox)
        {
            return;
        }
        let done = std::fs::create_dir_all(&local)
            .and_then(|()| crate::sync_tools::exclude_from_dropbox(&local));
        match done {
            Ok(()) => {
                let _ = self.inner.dropbox_excluded_now.set(true);
            }
            Err(e) => {
                let _ = self.inner.device_error.set(VaultError::Fs(FsError::io(
                    "exclude from Dropbox",
                    &local.display(),
                    &e,
                )));
            }
        }
    }

    /// Per-computer state from another device that this open found, if any (R-3.3.116): the
    /// app tells the person once (R-3.6.141).
    #[must_use]
    pub fn foreign(&self) -> Option<&Foreign> {
        self.inner.foreign.get()
    }

    /// Whether this open made `.allmend/local` and told Dropbox to leave it alone (R-3.3.118).
    #[must_use]
    pub fn dropbox_excluded_now(&self) -> bool {
        self.inner
            .dropbox_excluded_now
            .get()
            .copied()
            .unwrap_or(false)
    }

    /// The sync tools the vault's folder on this computer is in (R-3.3.118), in
    /// [`crate::sync_tools::TOOLS`] order: none for storage that is no local folder. The
    /// conflict-copy names of an uncertain tool count only in its folder (R-3.1.86).
    #[must_use]
    pub fn sync_tools(&self) -> &[crate::sync_tools::SyncTool] {
        self.inner.sync_tools.get_or_init(|| {
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(root) = self.inner.fs.root_dir() {
                return crate::sync_tools::detect(&root, &|name| std::env::var_os(name))
                    .into_iter()
                    .map(|d| d.tool)
                    .collect();
            }
            Vec::new()
        })
    }

    /// The names of the computers known to share this vault (R-3.1.86): this computer's and
    /// those its device stamp recorded (R-3.3.116), read on first use and again by
    /// [`Vault::refresh_computer_names`]. A `OneDrive` copy is one for certain only when its
    /// computer name is one of them.
    #[must_use]
    pub fn computer_names(&self) -> Vec<String> {
        let mut names = self
            .inner
            .computer_names
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        names
            .get_or_insert_with(|| device::known_names(self.inner.fs.as_ref()))
            .clone()
    }

    /// Reads the computer names from the device stamp again: `OneDrive` brings another
    /// computer's name into it while the vault is open (R-3.1.86). Whether they changed since
    /// they were last read; `false` when they were never read. A stamp that cannot be read or
    /// parsed just now keeps the names known until then, so a passing read failure never turns
    /// hidden copies back into notes.
    pub fn refresh_computer_names(&self) -> bool {
        let Some(fresh) = device::read_known_names(self.inner.fs.as_ref()) else {
            return false;
        };
        let mut names = self
            .inner
            .computer_names
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let changed = names.as_ref().is_some_and(|n| *n != fresh);
        *names = Some(fresh);
        changed
    }

    /// Where a file's name is judged a sync tool's conflict copy (R-3.1.86): the tools the
    /// vault's folder is in and `hosts`, the computer names known to share it
    /// ([`Vault::computer_names`]).
    #[must_use]
    pub fn copy_context<'a>(&'a self, hosts: &'a [String]) -> crate::sync_tools::CopyContext<'a> {
        crate::sync_tools::CopyContext {
            active: self.sync_tools(),
            hosts,
        }
    }

    /// Why checking the device stamp or writing `.allmend/.gitignore` failed at the open, if it
    /// did (R-3.3.116, R-3.3.117). The vault opened anyway.
    #[must_use]
    pub fn device_error(&self) -> Option<&VaultError> {
        self.inner.device_error.get()
    }

    /// Writes `.allmend/.gitignore` (`local/` and the set-aside folders) as `system` when the
    /// vault is a folder on this computer and the file is missing (R-3.3.117); an existing file
    /// is left as it is, whatever it says. `None` when nothing was written. Storage that is no
    /// local folder (the server's store, the browser) and a synced vault whose member can't
    /// write are left alone, as for the guide (R-3.3.72).
    ///
    /// # Errors
    /// Storage errors.
    pub fn ensure_gitignore(&self) -> Result<Option<ChangeRecord>, VaultError> {
        if self.inner.fs.local_dir().is_none() {
            return Ok(None);
        }
        if self.member_cannot_write() {
            return Ok(None);
        }
        let path = gitignore_path();
        if self.inner.fs.exists(&path)? {
            return Ok(None);
        }
        let outcome = self.write(
            &path,
            None,
            &NewContent::Text(templates::GITIGNORE.to_owned()),
            &Actor::System,
        )?;
        Ok(outcome.change().cloned())
    }

    /// Replaces the managed block of the root `AGENTS.md` with this version's, as the actor
    /// `system`, when the file has one of an older version (R-3.3.72,
    /// [`refreshed_agents_md`]); `None` when nothing was written. A file that changed meanwhile
    /// is left for the next open. On a synced vault whose member, as the server last reported
    /// it, can't write (a viewer), nothing is written: the server would refuse the change, so
    /// the refresh is left to an owner's or editor's device. No stored role (a local vault, one
    /// never synced, or a sync state that can't be read) refreshes as on a local vault.
    ///
    /// # Errors
    /// Storage errors.
    pub fn refresh_agents_guide(&self) -> Result<Option<ChangeRecord>, VaultError> {
        if self.member_cannot_write() {
            return Ok(None);
        }
        let path = VaultPath::new("AGENTS.md")?;
        let Some(bytes) = self.inner.fs.read(&path)? else {
            return Ok(None);
        };
        let Ok(text) = std::str::from_utf8(&bytes) else {
            return Ok(None);
        };
        let Some(new) = refreshed_agents_md(text) else {
            return Ok(None);
        };
        let outcome = self.write(
            &path,
            Some(&ContentHash::of(&bytes)),
            &NewContent::Text(new),
            &Actor::System,
        )?;
        Ok(outcome.change().cloned())
    }

    /// Whether this is a synced vault whose member, as the server last reported it, can't write
    /// (a viewer): the server would refuse what an open writes by itself (R-3.3.72, R-3.3.117).
    /// No stored role (a local vault, one never synced, a sync state that can't be read) can.
    fn member_cannot_write(&self) -> bool {
        crate::sync::SyncState::load(self.inner.fs.as_ref())
            .ok()
            .and_then(|state| state.role)
            .is_some_and(|role| !role.can_write())
    }

    /// Why refreshing the managed block of `AGENTS.md` failed at the open, if it did
    /// (R-3.3.72). The vault opened anyway; the caller reports it as a warning.
    #[must_use]
    pub fn guide_error(&self) -> Option<&VaultError> {
        self.inner.guide_error.get()
    }

    /// [`Vault::open`] without the history compaction it runs when due: for a caller that
    /// compacts at once itself and reports what it did (`allmend history compact`, R-3.3.60).
    ///
    /// # Errors
    /// As [`Vault::open`].
    pub fn open_without_compaction(fs: Arc<dyn Fs>, env: VaultEnv) -> Result<Self, VaultError> {
        let path = config_path();
        let text = to_text(&path, fs.read(&path)?)?.ok_or(VaultError::NotInitialised)?;
        let config = VaultConfig::parse(&text)?;
        let vault = Self::from_parts(fs, config, env);
        // Per-computer state from another device goes aside before anything reads it: its
        // case-rename record, search index and lock folder are another computer's (R-3.3.116).
        vault.settle_device();
        // A case-only rename that stopped between its two steps left files under temporary
        // names; they are put back before anything reads the vault (R-3.3.5). A failure
        // (read-only storage, a permission problem) never stops the vault opening: the files
        // stay under their temporary names, the record stays for the next open to try again,
        // and the failure is kept for the caller to report ([`Vault::case_rename_error`], E9).
        if let Err(e) = vault.recover_case_rename() {
            let _ = vault.inner.case_rename_error.set(e);
        }
        Ok(vault)
    }

    /// Why putting back the files a stopped case-only rename left under temporary names failed
    /// at the open, if it did (R-3.3.5). The vault opened anyway and the next open tries again;
    /// the caller reports it (a warning in its log, E9), as nothing else does.
    #[must_use]
    pub fn case_rename_error(&self) -> Option<&VaultError> {
        self.inner.case_rename_error.get()
    }

    /// Why the history compaction [`Vault::open`] ran failed, if it did (R-3.3.12). The vault
    /// opened anyway; the caller reports it (a warning in its log, E9), as nothing else does.
    #[must_use]
    pub fn compaction_error(&self) -> Option<&VaultError> {
        self.inner.compaction_error.get()
    }

    /// What went wrong while the vault opened without stopping the open: a failed history
    /// compaction (R-3.3.12) and a failed case-rename recovery (R-3.3.5), each as the one warning
    /// every shell (CLI, desktop, server) logs for it (E9). The one place these messages are
    /// worded, so the shells' logs agree and a new open-time failure reaches all of them.
    #[must_use]
    pub fn open_warnings(&self) -> Vec<String> {
        let compaction = self
            .compaction_error()
            .map(|e| format!("history compaction failed, history was left as it was: {e}"));
        let case_rename = self.case_rename_error().map(|e| {
            format!(
                "case-only rename recovery failed; files keep temporary names until the next open: {e}"
            )
        });
        let guide = self.guide_error().map(|e| {
            format!("refreshing the guide in AGENTS.md failed, it was left as it was: {e}")
        });
        let device = self.device_error().map(|e| {
            format!(
                "checking which computer `.allmend/local` belongs to, or writing `.allmend/.gitignore`, failed; the next open tries again: {e}"
            )
        });
        compaction
            .into_iter()
            .chain(case_rename)
            .chain(guide)
            .chain(device)
            .collect()
    }

    /// Compacts history if it is due ([`History::compact_if_due`] with the vault's retention,
    /// `history_days`, R-3.3.12, R-3.3.100); `None` when it was not.
    ///
    /// # Errors
    /// Storage errors.
    pub fn compact_history_if_due(&self) -> Result<Option<CompactReport>, VaultError> {
        let now = self.inner.clock.now();
        // The read log keeps the same 30 days (R-3.3.97). Device state: a day file that can't be
        // removed now is removed at the next open, and never stops this one.
        let _ = reads::prune(self.inner.fs.as_ref(), now);
        Ok(self
            .inner
            .history
            .compact_if_due(now, &self.config().retention())?)
    }

    fn from_parts(fs: Arc<dyn Fs>, config: VaultConfig, env: VaultEnv) -> Self {
        Self {
            inner: Arc::new(Inner {
                history: History::new(Arc::clone(&fs)),
                fs,
                config: std::sync::RwLock::new(Arc::new(config)),
                clock: env.clock,
                id_gen: Mutex::new(env.id_gen),
                compaction_error: std::sync::OnceLock::new(),
                case_rename_error: std::sync::OnceLock::new(),
                guide_error: std::sync::OnceLock::new(),
                foreign: std::sync::OnceLock::new(),
                dropbox_excluded_now: std::sync::OnceLock::new(),
                sync_tools: std::sync::OnceLock::new(),
                computer_names: std::sync::Mutex::new(None),
                device_error: std::sync::OnceLock::new(),
                agent_details: Mutex::new(None),
            }),
        }
    }

    /// What an agent's writes record beside its actor now (R-3.3.111).
    #[must_use]
    pub fn agent_details(&self) -> Option<AgentDetails> {
        self.inner
            .agent_details
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Sets what an agent's writes record beside its actor (R-3.3.111): the CLI's stated model
    /// for its run. `None` or empty details record nothing.
    pub fn set_agent_details(&self, details: Option<AgentDetails>) {
        *self
            .inner
            .agent_details
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = details.and_then(AgentDetails::non_empty);
    }

    /// Sets `details` until the returned guard is dropped, then puts back what was set before:
    /// one MCP call's client and model on a session other callers share (R-3.3.112). `None`
    /// keeps what is set.
    #[must_use = "the details hold only while the guard lives"]
    pub fn agent_details_scope(&self, details: Option<AgentDetails>) -> AgentDetailsScope {
        let previous = self.agent_details();
        if details.is_some() {
            self.set_agent_details(details);
        }
        AgentDetailsScope {
            vault: self.clone(),
            previous,
        }
    }

    /// The settings, as read at the open or last re-read (R-3.3.88).
    #[must_use]
    pub fn config(&self) -> Arc<VaultConfig> {
        // A writer never panics while it holds the lock (it only swaps an `Arc`), so a poisoned
        // lock still holds a whole config.
        Arc::clone(
            &self
                .inner
                .config
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }

    /// The zone a merge writes a conflict callout's times in, and the conflict list reads them
    /// back in (R-3.4.24): the vault's `timezone`, UTC when it is not a known zone. One zone for
    /// every writer and reader, so a callout's time means the same on every device.
    #[must_use]
    pub fn merge_zone(&self) -> jiff::tz::TimeZone {
        jiff::tz::TimeZone::get(&self.config().timezone).unwrap_or(jiff::tz::TimeZone::UTC)
    }

    fn set_config(&self, config: VaultConfig) {
        *self
            .inner
            .config
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Arc::new(config);
    }

    /// Reads `config.toml` again and takes it in when it changed (R-3.3.88): another program
    /// (the app, `allmend`, an editor) may have changed an agent's claim mode, name or colour.
    /// Returns whether it changed. A file that can't be read or isn't valid leaves the settings
    /// as they were, and the error is returned for the caller to report or ignore.
    ///
    /// # Errors
    /// Storage errors; [`VaultError::NotInitialised`] when the file is gone;
    /// [`VaultError::Config`] when it is invalid.
    pub fn refresh_config(&self) -> Result<bool, VaultError> {
        let path = config_path();
        let text = to_text(&path, self.inner.fs.read(&path)?)?.ok_or(VaultError::NotInitialised)?;
        let config = VaultConfig::parse(&text)?;
        if *self.config() == config {
            return Ok(false);
        }
        self.set_config(config);
        Ok(true)
    }

    /// Changes agent `name`'s `[agents.<name>]` keys in `config.toml` as `actor` (R-3.3.88): a
    /// minimal edit ([`edit_agent`]) written with compare-and-swap and recorded in history as any
    /// write is, then taken in as the vault's settings. An edit that changes nothing writes
    /// nothing. Returns the change, if one was written.
    ///
    /// # Errors
    /// [`VaultError::Config`] for a change the file can't take ([`edit_agent`]); a conflict
    /// that outlasted the retries ([`VaultError::Busy`]); storage errors.
    pub fn edit_agent(
        &self,
        name: &str,
        change: &AgentChange,
        actor: &Actor,
    ) -> Result<Option<ChangeRecord>, VaultError> {
        self.edit_config(actor, &|text| edit_agent(text, name, change))
    }

    /// Sets or removes one top-level key of `config.toml` as `actor` (`daily_template`,
    /// R-3.3.98): a minimal edit ([`edit_key`]) written and taken in as [`Vault::edit_agent`]
    /// does.
    ///
    /// # Errors
    /// As [`Vault::edit_agent`].
    pub fn edit_config_key(
        &self,
        key: &'static str,
        value: Option<&str>,
        actor: &Actor,
    ) -> Result<Option<ChangeRecord>, VaultError> {
        self.edit_config(actor, &|text| edit_key(text, key, value))
    }

    /// [`Vault::edit_config_key`] for a whole number (`history_days`, R-3.3.100).
    ///
    /// # Errors
    /// As [`Vault::edit_agent`].
    pub fn edit_config_int_key(
        &self,
        key: &'static str,
        value: Option<i64>,
        actor: &Actor,
    ) -> Result<Option<ChangeRecord>, VaultError> {
        self.edit_config(actor, &|text| config::edit_int_key(text, key, value))
    }

    /// Writes `edit` of `config.toml`'s text with compare-and-swap as `actor`, retried on the
    /// text another program wrote, and takes the result in as the vault's settings. `edit` runs
    /// on exactly the text swapped, so a condition it checks holds for the write.
    ///
    /// # Errors
    /// As [`Vault::edit_agent`].
    pub(crate) fn edit_config(
        &self,
        actor: &Actor,
        edit: &dyn Fn(&str) -> Result<String, config::ConfigError>,
    ) -> Result<Option<ChangeRecord>, VaultError> {
        let path = config_path();
        // Another program writing the file between the read and the write is retried on the
        // text it wrote, a few times.
        for _ in 0..5 {
            let bytes = self.inner.fs.read(&path)?;
            let hash = hash_of(bytes.as_deref());
            let text = to_text(&path, bytes)?.ok_or(VaultError::NotInitialised)?;
            let edited = edit(&text)?;
            let config = VaultConfig::parse(&edited)?;
            if edited == text {
                self.set_config(config);
                return Ok(None);
            }
            match self.write(&path, hash.as_ref(), &NewContent::Text(edited), actor)? {
                WriteOutcome::Written(record) => {
                    self.set_config(config);
                    return Ok(Some(record));
                }
                WriteOutcome::Unchanged { .. } => {
                    self.set_config(config);
                    return Ok(None);
                }
                WriteOutcome::Conflict { .. } => {}
            }
        }
        Err(VaultError::Busy(path))
    }

    /// The storage.
    #[must_use]
    pub fn fs(&self) -> &Arc<dyn Fs> {
        &self.inner.fs
    }

    /// The change history.
    #[must_use]
    pub fn history(&self) -> &History {
        &self.inner.history
    }

    /// The clock.
    #[must_use]
    pub fn clock(&self) -> &Arc<dyn Clock> {
        &self.inner.clock
    }

    /// The vault's source of randomness, for ops that generate task or note ids.
    pub fn id_gen(&self) -> MutexGuard<'_, Box<dyn IdGen + Send>> {
        self.inner
            .id_gen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// A note's text and hash, or `None` if it does not exist.
    ///
    /// # Errors
    /// [`VaultError::NotUtf8`], storage errors.
    pub fn read(&self, path: &VaultPath) -> Result<Option<FileVersion>, VaultError> {
        Ok(
            to_text(path, self.inner.fs.read(path)?)?.map(|content| FileVersion {
                hash: ContentHash::of(content.as_bytes()),
                content,
            }),
        )
    }

    /// A file's bytes, or `None` if it does not exist (attachments, sync).
    ///
    /// # Errors
    /// Storage errors.
    pub fn read_bytes(&self, path: &VaultPath) -> Result<Option<Vec<u8>>, VaultError> {
        Ok(self.inner.fs.read(path)?)
    }

    /// Runs `f` under the vault's write lock (R-3.3.7).
    fn locked<T>(&self, mut f: impl FnMut() -> Result<T, VaultError>) -> Result<T, VaultError> {
        let mut out = None;
        let mut failure = None;
        self.inner.fs.with_lock(&mut || {
            match f() {
                Ok(value) => out = Some(value),
                Err(e) => failure = Some(e),
            }
            Ok(())
        })?;
        match (out, failure) {
            (Some(value), _) => Ok(value),
            (None, Some(e)) => Err(e),
            (None, None) => unreachable!("the locked closure always sets one"),
        }
    }

    /// [`Vault::locked`] for a compare-and-swap write on `path`: one the lock was lost for
    /// ([`FsError::LockLost`]) wrote nothing and is a conflict, which callers retry as any
    /// other (R-3.3.7).
    fn locked_write(
        &self,
        path: &VaultPath,
        f: impl FnMut() -> Result<WriteOutcome, VaultError>,
    ) -> Result<WriteOutcome, VaultError> {
        match self.locked(f) {
            Err(VaultError::Fs(FsError::LockLost)) => self.lost_lock(path),
            other => other,
        }
    }

    /// The conflict a write whose lock was lost reports: the file as it is now, read outside
    /// the lock and recorded by whoever writes it next.
    fn lost_lock(&self, path: &VaultPath) -> Result<WriteOutcome, VaultError> {
        let current = self.inner.fs.read(path)?;
        Ok(WriteOutcome::Conflict {
            current_hash: hash_of(current.as_deref()),
            current_content: lossy(current.as_deref()),
        })
    }

    /// Compare-and-swap write (R-3.3.5): if the file's hash is `expected` (`None`: it must not
    /// exist), writes `change` atomically and records it in history as `actor`'s; otherwise
    /// returns [`WriteOutcome::Conflict`] with the current content and writes nothing.
    ///
    /// # Errors
    /// Edits that do not fit, a path under `.allmend/local/`, storage errors.
    pub fn write(
        &self,
        path: &VaultPath,
        expected: Option<&ContentHash>,
        change: &NewContent,
        actor: &Actor,
    ) -> Result<WriteOutcome, VaultError> {
        self.write_noted(path, expected, change, actor, Notes::default())
    }

    /// [`Vault::write`] of a live session's text (R-3.6.177): its record names `credit`'s
    /// co-authors and session when `actor` is a person's (a user, a device, the app or the
    /// CLI); another program's, the core's own and an agent's writes never carry them. The
    /// credit travels with this one write, so no other write, from another thread on the same
    /// vault included, ever picks it up.
    ///
    /// # Errors
    /// As [`Vault::write`].
    pub fn write_credited(
        &self,
        path: &VaultPath,
        expected: Option<&ContentHash>,
        change: &NewContent,
        actor: &Actor,
        credit: &Coauthorship,
    ) -> Result<WriteOutcome, VaultError> {
        let notes = Notes {
            credit: Some(credit),
            ..Notes::default()
        };
        self.write_noted(path, expected, change, actor, notes)
    }

    /// [`Vault::write`] of a change made elsewhere and received here (a sync pull):
    /// recorded as `actor`'s with the co-authors and session it was pushed with (R-3.6.177),
    /// but without the agent details or co-authorship set on this vault, which describe only
    /// this vault's own caller's writes (R-3.3.111).
    ///
    /// # Errors
    /// As [`Vault::write`].
    pub fn write_received(
        &self,
        path: &VaultPath,
        expected: Option<&ContentHash>,
        change: &NewContent,
        actor: &Actor,
        credit: &Coauthorship,
    ) -> Result<WriteOutcome, VaultError> {
        let notes = Notes {
            received: true,
            credit: Some(credit),
            ..Notes::default()
        };
        self.write_noted(path, expected, change, actor, notes)
    }

    /// [`Vault::write`] whose history record carries `notes`.
    fn write_noted(
        &self,
        path: &VaultPath,
        expected: Option<&ContentHash>,
        change: &NewContent,
        actor: &Actor,
        notes: Notes<'_>,
    ) -> Result<WriteOutcome, VaultError> {
        if is_local(path.as_str()) {
            return Err(VaultError::LocalPath(path.clone()));
        }
        self.locked_write(path, || {
            let current = self.inner.fs.read(path)?;
            if hash_of(current.as_deref()).as_ref() != expected {
                return self.conflict(path, current.as_deref());
            }
            let new = match change {
                NewContent::Text(text) => Some(text.clone().into_bytes()),
                NewContent::Bytes(bytes) => Some(bytes.clone()),
                NewContent::Edits(edits) => {
                    let Some(text) = to_text(path, current.clone())? else {
                        return Err(VaultError::EditMissing(path.clone()));
                    };
                    Some(apply_edits(&text, edits)?.into_bytes())
                }
                NewContent::Delete => None,
            };
            self.swap_and_record(path, current.as_deref(), new.as_deref(), actor, notes)
        })
    }

    /// [`Vault::write`] for a sync merge: the history record also carries `merge`, what the
    /// merge decided that the file no longer shows, and `conflicts`, the conflict callouts it
    /// wrote with their local text (R-3.4.24). When the merged text is the file's current text
    /// and either is not empty, a record with the same before and after carries them, so the
    /// losing values are never lost.
    ///
    /// # Errors
    /// As [`Vault::write`].
    pub fn write_merge(
        &self,
        path: &VaultPath,
        expected: Option<&ContentHash>,
        text: &str,
        actor: &Actor,
        merge: &MergeNote,
        conflicts: &[ConflictInfo],
    ) -> Result<WriteOutcome, VaultError> {
        let decided = Merged { merge, conflicts };
        self.write_merge_credited(
            path,
            expected,
            text,
            actor,
            &decided,
            &Coauthorship::default(),
        )
    }

    /// [`Vault::write_merge`] whose record also names `credit`'s co-authors, as a pushed change
    /// does (R-3.6.177, R-3.9.14): a sync pull's merge that took in a local agent's own unpushed
    /// work names that agent, `agent:<name>`, so this device's own history credits it as the
    /// server and every other device do (R-3.4.36). Only a person's or a device's merge names
    /// them, as [`Vault::write_credited`] has it; the record with the same before and after
    /// (this side won everything) names them too.
    ///
    /// # Errors
    /// As [`Vault::write`].
    pub fn write_merge_credited(
        &self,
        path: &VaultPath,
        expected: Option<&ContentHash>,
        text: &str,
        actor: &Actor,
        decided: &Merged<'_>,
        credit: &Coauthorship,
    ) -> Result<WriteOutcome, VaultError> {
        if is_local(path.as_str()) {
            return Err(VaultError::LocalPath(path.clone()));
        }
        let Merged { merge, conflicts } = *decided;
        let merge = (!merge.is_empty()).then_some(merge);
        self.locked_write(path, || {
            let current = self.inner.fs.read(path)?;
            if hash_of(current.as_deref()).as_ref() != expected {
                return self.conflict(path, current.as_deref());
            }
            // This side won everything: the file stays as it is, but what the merge decided
            // against the other side is still recorded, in a record whose before and after
            // are the same (R-3.4.24, E13).
            if let Some(bytes) = current.as_deref()
                && (merge.is_some() || !conflicts.is_empty())
                && bytes == text.as_bytes()
            {
                self.record_version(path, Some(bytes), &Actor::External)?;
                let hash = Some(ContentHash::of(bytes));
                let mut record =
                    self.new_record(ChangeOp::Modify, path, None, hash, hash, actor, None);
                record.merge = merge.cloned().map(Box::new);
                record.conflicts = conflicts.to_vec();
                Notes {
                    credit: Some(credit),
                    ..Notes::default()
                }
                .credit_to(&mut record);
                self.inner.history.append(&record)?;
                return Ok(WriteOutcome::Written(record));
            }
            self.swap_and_record(
                path,
                current.as_deref(),
                Some(text.as_bytes()),
                actor,
                Notes {
                    merge,
                    conflicts,
                    credit: Some(credit),
                    ..Notes::default()
                },
            )
        })
    }

    /// Writes `text` as the restore of the version `restores`
    /// (R-3.10.41): a compare-and-swap write like [`Vault::write`] whose record names that
    /// version, so the feed can say what it brought back and undo takes it back as any change.
    ///
    /// # Errors
    /// As [`Vault::write`].
    pub fn write_restore(
        &self,
        path: &VaultPath,
        expected: Option<&ContentHash>,
        text: &str,
        actor: &Actor,
        restores: &ChangeId,
    ) -> Result<WriteOutcome, VaultError> {
        let notes = Notes {
            restores: Some(restores),
            ..Notes::default()
        };
        self.write_noted(
            path,
            expected,
            &NewContent::Text(text.to_owned()),
            actor,
            notes,
        )
    }

    /// Re-reads the file and re-runs `op` on its current content when the file changed
    /// underneath, up to `max_retries` times ([`DEFAULT_RETRIES`]) (R-3.3.6). `op` gets the
    /// current text (`None`: no file) and returns the new text (`None`: remove the file). Runs
    /// under the write lock, so `op` must be quick and free of side effects.
    ///
    /// # Errors
    /// [`RetryError::Op`] when `op` fails, [`RetryError::Conflict`] when every attempt met a
    /// changed file, [`RetryError::Vault`] otherwise.
    pub fn write_with_retry<E>(
        &self,
        path: &VaultPath,
        actor: &Actor,
        max_retries: usize,
        op: impl Fn(Option<&str>) -> Result<Option<String>, E>,
    ) -> Result<WriteOutcome, RetryError<E>> {
        self.retrying(path, max_retries, || {
            let current = self.inner.fs.read(path)?;
            let text = to_text(path, current.clone())?;
            Ok(match op(text.as_deref()) {
                Ok(new) => Ok(self.swap_and_record(
                    path,
                    current.as_deref(),
                    new.as_deref().map(str::as_bytes),
                    actor,
                    Notes::default(),
                )?),
                Err(e) => Err(e),
            })
        })
    }

    /// A claim's or a release's write (R-3.3.79, R-3.10.30): under the write lock, `op` gets
    /// the note's current text and decides, its condition checked on exactly that text, what to
    /// write: `None` writes nothing; `Some((text, note))` writes `text` with `note` in its
    /// history record, and when `text` is the current text, appends a record whose before and
    /// after are the same so the note is still kept (as [`Vault::write_merge`] keeps a merge's
    /// decisions). A file another program changes between the read and the swap is read again
    /// and `op` runs again, so its condition is checked again, up to `max_retries` times
    /// (R-3.3.6): a retry never re-applies an earlier decision.
    ///
    /// # Errors
    /// As [`Vault::write_with_retry`]; a missing file is [`VaultError::EditMissing`].
    pub fn write_claim<E>(
        &self,
        path: &VaultPath,
        actor: &Actor,
        max_retries: usize,
        op: impl Fn(&str) -> Result<Option<(String, ClaimNote)>, E>,
    ) -> Result<WriteOutcome, RetryError<E>> {
        self.retrying(path, max_retries, || {
            let current = self.inner.fs.read(path)?;
            let Some(text) = to_text(path, current.clone())? else {
                return Err(VaultError::EditMissing(path.clone()));
            };
            let (new, note) = match op(&text) {
                Ok(Some(decided)) => decided,
                Ok(None) => {
                    return Ok(Ok(WriteOutcome::Unchanged {
                        hash: hash_of(current.as_deref()),
                    }));
                }
                Err(e) => return Ok(Err(e)),
            };
            if new != text {
                let notes = Notes {
                    claim: Some(&note),
                    ..Notes::default()
                };
                let bytes = Some(new.as_bytes());
                return Ok(Ok(self.swap_and_record(
                    path,
                    current.as_deref(),
                    bytes,
                    actor,
                    notes,
                )?));
            }
            // Nothing in the file changes (the task was already as the claim leaves it): the
            // record keeps the note alone.
            let bytes = current.as_deref().unwrap_or_default();
            self.record_version(path, Some(bytes), &Actor::External)?;
            let hash = Some(ContentHash::of(bytes));
            let mut record = self.new_record(ChangeOp::Modify, path, None, hash, hash, actor, None);
            record.claim = Some(Box::new(note));
            self.inner.history.append(&record)?;
            Ok(Ok(WriteOutcome::Written(record)))
        })
    }

    /// Runs `attempt` under the write lock until it does not meet a file changed underneath,
    /// at most `max_retries` more times (R-3.3.6). `attempt` answers `Err` for its operation's
    /// own failure, which ends the retries.
    fn retrying<E>(
        &self,
        path: &VaultPath,
        max_retries: usize,
        attempt: impl Fn() -> Result<Result<WriteOutcome, E>, VaultError>,
    ) -> Result<WriteOutcome, RetryError<E>> {
        if is_local(path.as_str()) {
            return Err(RetryError::Vault(VaultError::LocalPath(path.clone())));
        }
        let mut last = (None, None);
        for _ in 0..=max_retries {
            let outcome = match self.locked(&attempt) {
                // Nothing was written (R-3.3.7): another attempt, under the lock again.
                Err(VaultError::Fs(FsError::LockLost)) => {
                    Ok(self.lost_lock(path).map_err(RetryError::Vault)?)
                }
                other => other.map_err(RetryError::Vault)?,
            };
            match outcome {
                Err(e) => return Err(RetryError::Op(e)),
                Ok(WriteOutcome::Conflict {
                    current_hash,
                    current_content,
                }) => last = (current_hash, current_content),
                Ok(done) => return Ok(done),
            }
        }
        Err(RetryError::Conflict {
            path: path.clone(),
            attempts: max_retries + 1,
            current_hash: last.0,
            current_content: last.1,
        })
    }

    /// Renames a file (R-3.3.5): `from` must have the hash `expected` and `to` must not exist.
    ///
    /// # Errors
    /// Storage errors other than the two conflicts.
    pub fn rename(
        &self,
        from: &VaultPath,
        to: &VaultPath,
        expected: &ContentHash,
        actor: &Actor,
    ) -> Result<WriteOutcome, VaultError> {
        self.rename_inner(from, to, expected, actor, Notes::default())
    }

    /// [`Vault::rename`] of a rename made elsewhere and received here (a sync pull): like
    /// [`Vault::write_received`], it records no local agent details (R-3.3.111).
    ///
    /// # Errors
    /// As [`Vault::rename`].
    pub fn rename_received(
        &self,
        from: &VaultPath,
        to: &VaultPath,
        expected: &ContentHash,
        actor: &Actor,
        credit: &Coauthorship,
    ) -> Result<WriteOutcome, VaultError> {
        let notes = Notes {
            received: true,
            credit: Some(credit),
            ..Notes::default()
        };
        self.rename_inner(from, to, expected, actor, notes)
    }

    fn rename_inner(
        &self,
        from: &VaultPath,
        to: &VaultPath,
        expected: &ContentHash,
        actor: &Actor,
        notes: Notes<'_>,
    ) -> Result<WriteOutcome, VaultError> {
        for path in [from, to] {
            if is_local(path.as_str()) {
                return Err(VaultError::LocalPath(path.clone()));
            }
        }
        self.locked_write(from, || {
            let current = self.inner.fs.read(from)?;
            if hash_of(current.as_deref()).as_ref() != Some(expected) {
                return self.conflict(from, current.as_deref());
            }
            // A rename that changes only letter case (R-3.1.3) names the same file on a
            // case-insensitive filesystem, so `to` reads as `from` there and is not a clash.
            let case_only = from.case_key() == to.case_key();
            if case_only {
                self.check_case_rename(from, to)?;
            }
            // On case-sensitive storage `to` may be another file (a letter-case twin, R-3.1.3):
            // it reads differently from `from`, and the rename fails as a conflict on it
            // (R-3.3.5). On folding storage it reads as `from` itself.
            if let Some(existing) = self.inner.fs.read(to)?
                && (!case_only || current.as_deref() != Some(existing.as_slice()))
            {
                return self.conflict(to, Some(&existing));
            }
            // A version another program wrote and nobody recorded yet goes into history (and
            // its blob into the store) before the rename, as for a write (R-3.3.7).
            self.record_version(from, current.as_deref(), &Actor::External)?;
            let moved = if case_only {
                self.rename_case_only(from, to)
            } else {
                self.inner.fs.rename(from, to)
            };
            match moved {
                Ok(()) => {}
                // A twin with the same bytes, found only when the second step fails.
                Err(FsError::AlreadyExists(clash)) if case_only && clash == *to => {
                    return self.conflict(to, self.inner.fs.read(to)?.as_deref());
                }
                Err(FsError::AlreadyExists(_) | FsError::NotFound(_)) => {
                    return self.conflict(from, self.inner.fs.read(from)?.as_deref());
                }
                Err(e) => return Err(e.into()),
            }
            let mut record = self.new_record(
                ChangeOp::Rename,
                to,
                Some(from.clone()),
                Some(*expected),
                Some(*expected),
                actor,
                notes.undoes.cloned(),
            );
            notes.credit_to(&mut record);
            self.inner.history.append(&record)?;
            Ok(WriteOutcome::Written(record))
        })
    }

    /// Swaps `new` in for `current` and records the change. Caller holds the lock.
    fn swap_and_record(
        &self,
        path: &VaultPath,
        current: Option<&[u8]>,
        new: Option<&[u8]>,
        actor: &Actor,
        notes: Notes<'_>,
    ) -> Result<WriteOutcome, VaultError> {
        if new == current {
            return Ok(WriteOutcome::Unchanged {
                hash: hash_of(current),
            });
        }
        // A version another program wrote and nobody recorded yet goes into history first, so
        // the feed attributes it and each record's `before` is the previous record's `after`.
        self.record_version(path, current, &Actor::External)?;
        let expected = hash_of(current);
        match self.inner.fs.swap(path, expected.as_ref(), new)? {
            SwapOutcome::Swapped { replaced } => {
                let record = self.commit(path, replaced.as_deref(), new, actor, notes)?;
                Ok(WriteOutcome::Written(record))
            }
            SwapOutcome::Mismatch {
                current,
                superseded,
            } => {
                for content in &superseded {
                    self.record_version(path, Some(content), &Actor::External)?;
                }
                self.conflict(path, current.as_deref())
            }
        }
    }

    /// A conflict outcome; an unrecorded current version is recorded as `external` first, so
    /// history keeps every version the vault has seen (R-3.3.7). Caller holds the lock.
    fn conflict(
        &self,
        path: &VaultPath,
        current: Option<&[u8]>,
    ) -> Result<WriteOutcome, VaultError> {
        self.record_version(path, current, &Actor::External)?;
        Ok(WriteOutcome::Conflict {
            current_hash: hash_of(current),
            current_content: lossy(current),
        })
    }

    /// Stores the blobs and appends the record of a content change. Caller holds the lock.
    fn commit(
        &self,
        path: &VaultPath,
        before: Option<&[u8]>,
        after: Option<&[u8]>,
        actor: &Actor,
        notes: Notes<'_>,
    ) -> Result<ChangeRecord, VaultError> {
        let history = &self.inner.history;
        let before = before.map(|b| history.store_blob(b)).transpose()?;
        let after = after.map(|a| history.store_blob(a)).transpose()?;
        let op = ChangeOp::between(before.as_ref(), after.as_ref());
        let mut record =
            self.new_record(op, path, None, before, after, actor, notes.undoes.cloned());
        record.restores = notes.restores.cloned();
        record.merge = notes.merge.cloned().map(Box::new);
        record.conflicts = notes.conflicts.to_vec();
        record.claim = notes.claim.cloned().map(Box::new);
        notes.credit_to(&mut record);
        history.append(&record)?;
        Ok(record)
    }

    #[allow(clippy::too_many_arguments)] // one field each; a builder would only move them
    fn new_record(
        &self,
        op: ChangeOp,
        path: &VaultPath,
        from: Option<VaultPath>,
        before: Option<ContentHash>,
        after: Option<ContentHash>,
        actor: &Actor,
        undoes: Option<ChangeId>,
    ) -> ChangeRecord {
        let random = self.id_gen().next_u64();
        let time = self.inner.clock.now();
        ChangeRecord {
            id: ChangeId::new(time, random),
            time,
            actor: actor.clone(),
            op,
            path: path.clone(),
            from,
            before,
            after,
            undoes,
            restores: None,
            merged: 0,
            merge: None,
            conflicts: Vec::new(),
            claim: None,
            // Only an agent's writes say which client and model made them (R-3.3.111).
            agent: match actor {
                Actor::Agent(_) => self.agent_details().map(Box::new),
                _ => None,
            },
            coauthors: Vec::new(),
            session: None,
            extra: std::collections::BTreeMap::new(),
        }
    }

    /// Records `content` as the file's current version if history's newest record of the
    /// file says otherwise. Caller holds the lock.
    fn record_version(
        &self,
        path: &VaultPath,
        content: Option<&[u8]>,
        actor: &Actor,
    ) -> Result<Option<ChangeRecord>, VaultError> {
        let history = &self.inner.history;
        history.refresh()?;
        let known = history.latest(path);
        let now = hash_of(content);
        if known.unwrap_or(None) == now {
            return Ok(None);
        }
        let before = known.flatten();
        let after = content.map(|c| history.store_blob(c)).transpose()?;
        let op = ChangeOp::between(before.as_ref(), after.as_ref());
        let mut record = self.new_record(op, path, None, before, after, actor, None);
        // A version found on disk, not written through this path: nothing says which client or
        // model typed it (R-3.3.111, assumed 2026-12-02, not confirmed).
        record.agent = None;
        history.append(&record)?;
        Ok(Some(record))
    }

    /// Records a change made outside the vault (R-3.3.13): if the file's content differs from
    /// history's newest record of it, appends a change by `actor` (normally
    /// [`Actor::External`]; `allmend watch --as …` passes its own). Writes made through any
    /// vault, in any process, are in history already and are not recorded again.
    ///
    /// # Errors
    /// Storage errors.
    pub fn record_external(
        &self,
        path: &VaultPath,
        actor: &Actor,
    ) -> Result<Option<ChangeRecord>, VaultError> {
        Ok(self.observe(path, actor)?.and_then(|o| o.change))
    }

    /// [`Vault::record_external`], and what the file holds now (R-3.3.13, R-3.10.1): the
    /// watcher reports every file whose content may have changed, whoever recorded the change
    /// (this call, another Allmend process, or this vault's own write). `None` when there is
    /// nothing to report: a path under `.allmend/local/` or through a symbolic link, or a file
    /// neither on disk nor known to history (a temporary file already renamed away).
    ///
    /// # Errors
    /// Storage errors.
    pub fn observe(&self, path: &VaultPath, actor: &Actor) -> Result<Option<Observed>, VaultError> {
        if is_local(path.as_str()) {
            return Ok(None);
        }
        self.locked(|| {
            // A path through a symbolic link is never followed (R-3.3.1): nothing to record.
            let current = match self.inner.fs.read(path) {
                Err(FsError::Symlink(_)) => return Ok(None),
                // A folder stands there now (a watcher reported the path as gone, and something
                // made a folder of that name since, as history's own appends do for `.allmend/`
                // after the vault folder was removed): no file, so a file history knew there is
                // recorded as removed; the folder's files are recorded by their own paths.
                Err(FsError::Io {
                    kind: std::io::ErrorKind::IsADirectory,
                    ..
                }) => None,
                r => r?,
            };
            let change = self.record_version(path, current.as_deref(), actor)?;
            let hash = hash_of(current.as_deref());
            if hash.is_none() && change.is_none() && self.inner.history.latest(path).is_none() {
                return Ok(None);
            }
            Ok(Some(Observed {
                path: path.clone(),
                hash,
                change,
            }))
        })
    }

    /// Records every file whose content differs from history (R-3.3.13): after a watcher
    /// overflow, or at start-up for changes made while nothing watched. Files the watcher
    /// ignores ([`is_watch_ignored`]) are skipped.
    ///
    /// # Errors
    /// Storage errors.
    pub fn reconcile(&self, actor: &Actor) -> Result<Vec<ChangeRecord>, VaultError> {
        Ok(self
            .observe_all(actor)?
            .into_iter()
            .filter_map(|o| o.change)
            .collect())
    }

    /// [`Vault::reconcile`], reporting every file it looked at ([`Vault::observe`]): what the
    /// watcher reports after an overflow, when any file may have changed.
    ///
    /// # Errors
    /// Storage errors.
    pub fn observe_all(&self, actor: &Actor) -> Result<Vec<Observed>, VaultError> {
        self.inner.history.refresh()?;
        let mut paths = self.inner.fs.list()?.files;
        // Removed ones too: another process may have removed a file and recorded it (R-3.10.1).
        paths.extend(self.inner.history.recorded_paths());
        paths.sort();
        paths.dedup();
        let mut out = Vec::new();
        for path in paths.iter().filter(|p| !is_watch_ignored(p.as_str())) {
            out.extend(self.observe(path, actor)?);
        }
        Ok(out)
    }
}

/// A file [`Vault::observe`] looked at: what it holds now, and the history record of an outside
/// change when this call recorded one (`None` when history had the content already: a write
/// through a vault, in this process or another).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observed {
    /// The file.
    pub path: VaultPath,
    /// Its content's hash (`None`: it is gone).
    pub hash: Option<ContentHash>,
    /// The record this call appended.
    pub change: Option<ChangeRecord>,
}

/// What a sync merge decided ([`Vault::write_merge_credited`]): `merge`, what the file no
/// longer shows of the other side, and `conflicts`, the conflict callouts it wrote with their
/// local text (R-3.4.24).
#[derive(Debug, Clone, Copy)]
pub struct Merged<'a> {
    /// The merge's decisions.
    pub merge: &'a MergeNote,
    /// The conflict callouts it wrote.
    pub conflicts: &'a [ConflictInfo],
}

/// What a change's history record carries besides the change itself.
#[derive(Debug, Clone, Copy, Default)]
struct Notes<'a> {
    /// The change it undoes.
    undoes: Option<&'a ChangeId>,
    /// The version it restores (R-3.3.9, R-3.10.41).
    restores: Option<&'a ChangeId>,
    /// A sync merge's decisions (R-3.4.24).
    merge: Option<&'a MergeNote>,
    /// The conflict callouts a sync merge wrote (R-3.4.24).
    conflicts: &'a [ConflictInfo],
    /// A claim's or a release's note (R-3.3.79).
    claim: Option<&'a ClaimNote>,
    /// A change made elsewhere and received here: it records no local agent details
    /// ([`Vault::write_received`]).
    received: bool,
    /// The co-authors and session the change names (R-3.6.177): for a received change, those
    /// it was pushed with; for a live session's write ([`Vault::write_credited`]), the
    /// session's.
    credit: Option<&'a Coauthorship>,
}

impl Notes<'_> {
    /// What the record carries of who else wrote it: a received change's record has none of
    /// the local caller's client or model (R-3.3.111) and the co-authors and session it came
    /// with (R-3.6.177); a local write names its credit only when a person made it, never
    /// another program, the core or an agent (only a person's writes are a live session's).
    fn credit_to(&self, record: &mut ChangeRecord) {
        if self.received {
            record.agent = None;
        } else if !matches!(
            record.actor,
            Actor::User(_) | Actor::Device(_) | Actor::App | Actor::Cli
        ) {
            return;
        }
        let credit = self.credit.cloned().unwrap_or_default();
        record.coauthors = credit.coauthors;
        record.session = credit.session;
    }
}

/// Whether the watcher and [`Vault::reconcile`] leave a path out of history (R-3.3.13):
/// `.allmend/local/`, temporary files, names ending in `~` (editor backups) and anything inside a
/// hidden folder or named with a leading dot (`.git/`, `.DS_Store`, editor swap files), except
/// under `.allmend/`.
#[must_use]
pub fn is_watch_ignored(path: &str) -> bool {
    if is_unlisted(path) || path.ends_with('~') {
        return true;
    }
    let mut segments = path.split('/');
    let first = segments.next().unwrap_or_default();
    if first == crate::paths::VAULT_DIR {
        return segments.any(|s| s.starts_with('.'));
    }
    first.starts_with('.') || segments.any(|s| s.starts_with('.'))
}

#[cfg(test)]
mod tests;
