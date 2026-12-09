// SPDX-License-Identifier: AGPL-3.0-or-later
//! The browser vault's storage bridge (R-3.12.1 to R-3.12.4; decision
//! `docs/decisions/2026-11-25-web-client-storage-bridge-in-memory-mirror-flushed-through-j.md`).
//!
//! `vault-core`'s [`Fs`] is synchronous; browser storage (a picked folder or OPFS) is only
//! reachable through asynchronous JavaScript. [`MirrorFs`] keeps the whole vault in memory,
//! loaded once at open, so the core runs unchanged against it, and journals every change. The
//! journal is then flushed through JavaScript ([`Flush`]): each note write is checked against the
//! content the folder had when the mirror last saw it, so an edit made outside the browser tab
//! (another tab, an agent, a sync client writing the folder) is never overwritten (E13).

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use vault_core::paths::{VaultPath, is_attachment};
use vault_core::session::api::NoteIntent;
use vault_core::vault::{ContentHash, Fs, FsError, Listing, MemoryFs, SwapOutcome, is_local};

/// One change waiting to be written to the browser storage, in the order it was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pending {
    /// Replace (or create) a file.
    Write {
        /// The file.
        path: VaultPath,
        /// Its new content.
        data: Vec<u8>,
    },
    /// Append to a file (history's log).
    Append {
        /// The file.
        path: VaultPath,
        /// The bytes to add.
        data: Vec<u8>,
    },
    /// Rename a file.
    Rename {
        /// The old path.
        from: VaultPath,
        /// The new path.
        to: VaultPath,
    },
    /// Remove a file.
    Remove {
        /// The file.
        path: VaultPath,
    },
    /// Make an empty folder (R-3.10.15).
    CreateFolder {
        /// The folder.
        path: VaultPath,
    },
    /// Remove a folder if it holds nothing (the storage leaves one that holds anything).
    RemoveFolder {
        /// The folder.
        path: VaultPath,
    },
}

impl Pending {
    /// The file whose stored content the change replaces, if it must be checked first:
    /// notes are checked, files under `.allmend/local/` (history, caches) are not (R-3.12.2).
    #[must_use]
    pub fn checked_path(&self) -> Option<&VaultPath> {
        let path = match self {
            Self::Write { path, .. } | Self::Remove { path } => path,
            Self::Rename { from, .. } => from,
            Self::Append { .. } | Self::CreateFolder { .. } | Self::RemoveFolder { .. } => {
                return None;
            }
        };
        (!is_local(path.as_str())).then_some(path)
    }
}

/// A file as one walk of the browser storage lists it: its name there, its size and its
/// modification time.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct Listed {
    /// The file's path as the storage names it.
    pub path: String,
    /// Its size in bytes.
    pub size: f64,
    /// Its modification time, in milliseconds since the epoch.
    pub modified: f64,
}

/// What the walks so far saw of a file: its size and time, and its vault path.
#[derive(Debug, Clone, PartialEq)]
pub struct Known {
    /// Its size in bytes.
    pub size: f64,
    /// Its modification time.
    pub modified: f64,
    /// The vault path its name is.
    pub path: VaultPath,
}

/// What a refresh does ([`MirrorFs::plan_refresh`]).
#[derive(Debug, Clone, PartialEq)]
pub struct RefreshPlan {
    /// The files to read again, in the walk's order, each with its vault path.
    pub read: Vec<(Listed, VaultPath)>,
    /// The files the mirror holds that the walk didn't find, in path order.
    pub gone: Vec<VaultPath>,
}

#[derive(Debug, Default)]
struct State {
    journal: Vec<Pending>,
    /// What the browser storage holds, as last seen by this mirror: per path, the content hash
    /// (`None`: no file). Paths not in the map have not been seen since load (load fills it).
    stored: BTreeMap<VaultPath, Option<ContentHash>>,
    /// Each note changed since the last completed flush, with its content before the first of
    /// those changes (`None`: it did not exist): the write-ahead intents (R-3.12.6).
    bases: BTreeMap<VaultPath, Option<Vec<u8>>>,
}

/// The vault in memory, with a journal of changes to write through JavaScript.
#[derive(Debug, Default)]
pub struct MirrorFs {
    mem: MemoryFs,
    state: Mutex<State>,
}

impl MirrorFs {
    /// A mirror of the files read from the browser storage at open (every file, `.allmend/local/`
    /// included) and its empty folders. Nothing is journaled.
    ///
    /// # Errors
    /// A path that is a folder of another loaded file.
    pub fn load(
        files: impl IntoIterator<Item = (VaultPath, Vec<u8>)>,
        empty_folders: impl IntoIterator<Item = VaultPath>,
    ) -> Result<Self, FsError> {
        let mirror = Self::default();
        {
            let mut state = mirror.state();
            for (path, data) in files {
                mirror.mem.write_atomic(&path, &data)?;
                state.stored.insert(path, Some(ContentHash::of(&data)));
            }
        }
        mirror.observe_folders(empty_folders)?;
        Ok(mirror)
    }

    /// Takes in the empty folders the browser storage holds now, for a refresh (R-3.12.3):
    /// folders made in another tab appear, empty ones removed there go. Call it only with an
    /// empty journal. Whether anything changed.
    ///
    /// # Errors
    /// A folder where the mirror holds a file.
    pub fn observe_folders(
        &self,
        empty_folders: impl IntoIterator<Item = VaultPath>,
    ) -> Result<bool, FsError> {
        // The storage's own folders are left out as the mirror leaves them out, or each refresh
        // would find them new (`.allmend/local/` in any letter case, temporary names).
        let stored: std::collections::BTreeSet<VaultPath> = empty_folders
            .into_iter()
            .filter(|f| !vault_core::vault::is_unlisted(f.as_str()))
            .collect();
        let known = self.mem.empty_folders()?;
        let mut changed = false;
        // In reverse path order, so a folder's children go before it.
        for gone in known.iter().rev().filter(|f| !stored.contains(*f)) {
            changed |= self.mem.remove_folder(gone).is_ok();
        }
        for folder in stored.iter().filter(|f| !known.contains(*f)) {
            self.mem.create_folder(folder)?;
            changed = true;
        }
        Ok(changed)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn journal(&self, change: Pending) {
        self.state().journal.push(change);
    }

    /// Remembers a note's content before this tab first changes it (no-op for local files, for
    /// attachments, which are not notes and may not be text, and for notes already changed since
    /// the last flush). An attachment is safe once its flush is done: its add resolves only then.
    fn note_base(&self, path: &VaultPath) -> Result<(), FsError> {
        let attachment = is_attachment(path);
        if attachment || is_local(path.as_str()) || self.state().bases.contains_key(path) {
            return Ok(());
        }
        let before = self.mem.read(path)?;
        self.state().bases.insert(path.clone(), before);
        Ok(())
    }

    /// The notes changed since the last completed flush: for each, its content before and now,
    /// in path order (R-3.12.6). The client stores them durably before flushing, so a flush cut
    /// short (a crash, a closed tab) can be replayed at the next open.
    #[must_use]
    pub fn intents(&self) -> Vec<NoteIntent> {
        let bases = self.state().bases.clone();
        bases
            .into_iter()
            .map(|(path, base)| NoteIntent {
                text: self
                    .mem
                    .read(&path)
                    .ok()
                    .flatten()
                    .map(|b| String::from_utf8_lossy(&b).into_owned()),
                base: base.map(|b| String::from_utf8_lossy(&b).into_owned()),
                path,
            })
            .filter(|i| i.base != i.text)
            .collect()
    }

    /// Puts back the steps a failed flush did not complete, ahead of anything journaled since,
    /// with their notes' earlier contents (R-3.12.6).
    pub fn requeue(&self, flush: Flush) {
        let mut state = self.state();
        let mut steps: Vec<Pending> = flush.steps.into_iter().skip(flush.next).collect();
        steps.append(&mut state.journal);
        state.journal = steps;
        for (path, base) in flush.bases {
            state.bases.insert(path, base);
        }
    }

    /// Whether changes are waiting to be flushed.
    #[must_use]
    pub fn has_pending(&self) -> bool {
        !self.state().journal.is_empty()
    }

    /// Takes the journal for flushing. Changes made meanwhile start a new journal.
    #[must_use]
    pub fn begin_flush(&self) -> Flush {
        let mut state = self.state();
        Flush {
            steps: std::mem::take(&mut state.journal),
            bases: std::mem::take(&mut state.bases),
            next: 0,
            conflicts: Vec::new(),
            follow_ups: Vec::new(),
        }
    }

    /// Puts content found in the browser storage into the mirror without journaling it
    /// (`None`: the file is gone there). Used for conflicts and refreshes.
    ///
    /// # Errors
    /// A path that is a folder of another file.
    pub fn adopt(&self, path: &VaultPath, data: Option<&[u8]>) -> Result<(), FsError> {
        match data {
            Some(bytes) => self.mem.write_atomic(path, bytes)?,
            None => {
                if self.mem.read(path)?.is_some() {
                    self.mem.remove(path)?;
                }
            }
        }
        self.state()
            .stored
            .insert(path.clone(), data.map(ContentHash::of));
        Ok(())
    }

    /// The content hash this mirror last saw in the browser storage for `path`, if it has seen
    /// the path (`Some(None)`: no file there).
    #[must_use]
    pub fn stored(&self, path: &VaultPath) -> Option<Option<ContentHash>> {
        self.state().stored.get(path).copied()
    }

    fn mark_stored(&self, path: &VaultPath, hash: Option<ContentHash>) {
        self.state().stored.insert(path.clone(), hash);
    }

    /// Takes in what the browser storage holds now for `path` (`None`: no file), for a refresh:
    /// if it differs from what the mirror last saw there, the mirror adopts it and this returns
    /// `true`. Call it only with an empty journal, so no change of this tab is overwritten.
    ///
    /// # Errors
    /// The content cannot be put in the mirror.
    pub fn observe(&self, path: &VaultPath, data: Option<&[u8]>) -> Result<bool, FsError> {
        let now = data.map(ContentHash::of);
        if self.stored(path).flatten() == now && self.mem.read(path)?.is_some() == now.is_some() {
            return Ok(false);
        }
        self.adopt(path, data)?;
        Ok(true)
    }

    /// What a refresh does with one walk of the browser storage (R-3.12.3), given what the
    /// walks before saw (`known`, by each file's name as the storage gives it): the files to read
    /// again (new to the walks, or of another size or time) and the files the mirror holds that
    /// the walk didn't find. A file a walk saw before at the same size and time is passed over
    /// without working out its path again (the owner, 2026-12-09: with several large vaults
    /// open, the refresh every few seconds spent most of its time normalising unchanged names).
    /// A name that is no vault path is left out, as at the open.
    #[must_use]
    pub fn plan_refresh(
        &self,
        listed: Vec<Listed>,
        known: &BTreeMap<String, Known>,
    ) -> RefreshPlan {
        let mut seen: std::collections::BTreeSet<&VaultPath> = std::collections::BTreeSet::new();
        let mut read = Vec::new();
        for file in listed {
            let path = match known.get(&file.path) {
                // Exact: both are whole numbers the storage gives (bytes, milliseconds).
                Some(k) if (k.size, k.modified) == (file.size, file.modified) => {
                    seen.insert(&k.path);
                    continue;
                }
                Some(k) => {
                    seen.insert(&k.path);
                    k.path.clone()
                }
                None => match VaultPath::new(&file.path) {
                    Ok(p) => p,
                    Err(_) => continue,
                },
            };
            read.push((file, path));
        }
        let new: std::collections::BTreeSet<&VaultPath> = read.iter().map(|(_, p)| p).collect();
        let gone = self
            .stored_paths()
            .into_iter()
            .filter(|p| !seen.contains(p) && !new.contains(p))
            .collect();
        RefreshPlan { read, gone }
    }

    /// Every path the mirror has seen holding a file in the browser storage, in path order.
    #[must_use]
    pub fn stored_paths(&self) -> Vec<VaultPath> {
        self.state()
            .stored
            .iter()
            .filter(|(_, h)| h.is_some())
            .map(|(p, _)| p.clone())
            .collect()
    }
}

impl Fs for MirrorFs {
    fn read(&self, path: &VaultPath) -> Result<Option<Vec<u8>>, FsError> {
        self.mem.read(path)
    }

    fn len(&self, path: &VaultPath) -> Result<Option<u64>, FsError> {
        self.mem.len(path)
    }

    fn read_from(&self, path: &VaultPath, offset: u64) -> Result<Option<Vec<u8>>, FsError> {
        self.mem.read_from(path, offset)
    }

    fn write_atomic(&self, path: &VaultPath, data: &[u8]) -> Result<(), FsError> {
        self.note_base(path)?;
        self.mem.write_atomic(path, data)?;
        self.journal(Pending::Write {
            path: path.clone(),
            data: data.to_vec(),
        });
        Ok(())
    }

    fn append(&self, path: &VaultPath, data: &[u8]) -> Result<(), FsError> {
        self.note_base(path)?;
        self.mem.append(path, data)?;
        // Appends stay appends only under `.allmend/local/` (history's log, which several tabs
        // append to). A note's append is journaled as a write of its whole new content, so the
        // flush checks it like any other note write (R-3.12.2).
        if is_local(path.as_str()) {
            self.journal(Pending::Append {
                path: path.clone(),
                data: data.to_vec(),
            });
        } else if let Some(all) = self.mem.read(path)? {
            self.journal(Pending::Write {
                path: path.clone(),
                data: all,
            });
        }
        Ok(())
    }

    fn rename(&self, from: &VaultPath, to: &VaultPath) -> Result<(), FsError> {
        self.note_base(from)?;
        self.note_base(to)?;
        self.mem.rename(from, to)?;
        if is_local(from.as_str()) && !is_local(to.as_str()) {
            // What a local file holds in the storage is not tracked, so a note made from one is
            // journaled as a checked write of its content and a removal (R-3.12.2).
            if let Some(data) = self.mem.read(to)? {
                self.journal(Pending::Write {
                    path: to.clone(),
                    data,
                });
            }
            self.journal(Pending::Remove { path: from.clone() });
        } else {
            self.journal(Pending::Rename {
                from: from.clone(),
                to: to.clone(),
            });
        }
        Ok(())
    }

    fn remove(&self, path: &VaultPath) -> Result<(), FsError> {
        self.note_base(path)?;
        self.mem.remove(path)?;
        self.journal(Pending::Remove { path: path.clone() });
        Ok(())
    }

    fn list(&self) -> Result<Listing, FsError> {
        self.mem.list()
    }

    fn create_folder(&self, path: &VaultPath) -> Result<(), FsError> {
        self.mem.create_folder(path)?;
        self.journal(Pending::CreateFolder { path: path.clone() });
        Ok(())
    }

    fn remove_folder(&self, path: &VaultPath) -> Result<(), FsError> {
        self.mem.remove_folder(path)?;
        self.journal(Pending::RemoveFolder { path: path.clone() });
        Ok(())
    }

    fn empty_folders(&self) -> Result<Vec<VaultPath>, FsError> {
        self.mem.empty_folders()
    }

    fn swap(
        &self,
        path: &VaultPath,
        expected: Option<&ContentHash>,
        new: Option<&[u8]>,
    ) -> Result<SwapOutcome, FsError> {
        self.note_base(path)?;
        let outcome = self.mem.swap(path, expected, new)?;
        if let SwapOutcome::Swapped { replaced } = &outcome {
            match new {
                Some(data) => self.journal(Pending::Write {
                    path: path.clone(),
                    data: data.to_vec(),
                }),
                None if replaced.is_some() => self.journal(Pending::Remove { path: path.clone() }),
                None => {}
            }
        }
        Ok(outcome)
    }

    fn with_lock(&self, f: &mut dyn FnMut() -> Result<(), FsError>) -> Result<(), FsError> {
        self.mem.with_lock(f)
    }
}

/// One flush of the journal to the browser storage, driven by the caller one step at a time
/// (the JavaScript calls are asynchronous; this type holds no JavaScript, so it is tested
/// natively).
///
/// For each step the caller reads from the storage the files [`Step::check`] and
/// [`Step::check_target`] name (if any) and passes their contents to [`Flush::check`]; if that
/// says go ahead, the caller performs the change and calls [`Flush::done`].
#[derive(Debug)]
pub struct Flush {
    steps: Vec<Pending>,
    /// The notes' contents before the flushed changes, for [`MirrorFs::requeue`].
    bases: BTreeMap<VaultPath, Option<Vec<u8>>>,
    next: usize,
    conflicts: Vec<VaultPath>,
    /// Targets of renames that were not written: the mirror must take the storage's version.
    follow_ups: Vec<VaultPath>,
}

/// A step of a flush.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// The change to write.
    pub change: Pending,
    /// The note to read and check first, if any.
    pub check: Option<VaultPath>,
    /// A rename's target, also read and checked first: the storage must hold what the mirror
    /// last saw there (normally nothing), else the rename would fail on a file another tab or
    /// program created, and block every later flush.
    pub check_target: Option<VaultPath>,
}

/// What [`Flush::check`] decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// The storage holds what the mirror expected: write the change.
    Write,
    /// The storage changed outside this tab: skip the change; the stored content has been
    /// adopted into the mirror and the path reported as a conflict.
    Conflict,
    /// An earlier step of this flush conflicted on this path: skip the change.
    Skip,
}

impl Flush {
    /// The next step, or `None` when the flush is complete.
    #[must_use]
    pub fn next_step(&self) -> Option<Step> {
        self.steps.get(self.next).map(|change| Step {
            check: change.checked_path().cloned(),
            check_target: match change {
                Pending::Rename { to, .. } if change.checked_path().is_some() => Some(to.clone()),
                _ => None,
            },
            change: change.clone(),
        })
    }

    /// Decides the current step given what the storage holds at its checked path now
    /// (`None`: no file) and, for a rename, at its target ([`Step::check_target`]; ignored
    /// otherwise). On a conflict the stored content replaces the mirror's. A rename whose target
    /// the storage holds unexpectedly is a conflict on both paths: the mirror takes the stored
    /// source and target, and the rename is skipped, so it never blocks the flush (E13).
    ///
    /// # Errors
    /// The stored content cannot be put in the mirror.
    pub fn check(
        &mut self,
        mirror: &MirrorFs,
        stored_now: Option<&[u8]>,
        target_now: Option<&[u8]>,
    ) -> Result<Verdict, FsError> {
        let Some(step) = self.next_step() else {
            return Ok(Verdict::Skip);
        };
        let renamed = match &step.change {
            Pending::Rename { from, to } => Some((from.clone(), to.clone())),
            _ => None,
        };
        let renamed_to = renamed.as_ref().map(|(_, to)| to.clone());
        let blocked = |p: &VaultPath| self.conflicts.contains(p) || self.follow_ups.contains(p);
        let Some(path) = step.check else {
            // An unchecked step (a local file) that removes or moves a file an earlier step of
            // this flush did not write is skipped: the file is not where it would be, and the
            // storage would refuse the step on every later flush.
            let source = match &step.change {
                Pending::Remove { path } | Pending::Rename { from: path, .. } => Some(path),
                Pending::Write { .. }
                | Pending::Append { .. }
                | Pending::CreateFolder { .. }
                | Pending::RemoveFolder { .. } => None,
            };
            if source.is_some_and(blocked) {
                self.skip_rename(renamed.clone());
                return Ok(Verdict::Skip);
            }
            return Ok(Verdict::Write);
        };
        if blocked(&path) || renamed_to.as_ref().is_some_and(blocked) {
            self.skip_rename(renamed.clone());
            return Ok(Verdict::Skip);
        }
        let now = stored_now.map(ContentHash::of);
        let expected = mirror.stored(&path).flatten();
        if now == expected {
            let Some(to) = renamed_to else {
                return Ok(Verdict::Write);
            };
            if target_now.map(ContentHash::of) == mirror.stored(&to).flatten() {
                return Ok(Verdict::Write);
            }
            mirror.adopt(&path, stored_now)?;
            mirror.adopt(&to, target_now)?;
            self.conflicts.push(path);
            self.conflicts.push(to);
            self.next += 1;
            return Ok(Verdict::Conflict);
        }
        mirror.adopt(&path, stored_now)?;
        self.conflicts.push(path);
        self.skip_rename(renamed.clone());
        Ok(Verdict::Conflict)
    }

    /// Moves past the current step without writing it; a rename's source and target then
    /// follow the storage too, as the rename did not happen there.
    fn skip_rename(&mut self, renamed: Option<(VaultPath, VaultPath)>) {
        if let Some((from, to)) = renamed {
            for p in [from, to] {
                if !self.conflicts.contains(&p) && !self.follow_ups.contains(&p) {
                    self.follow_ups.push(p);
                }
            }
        }
        self.next += 1;
    }

    /// Paths whose storage version the mirror must take once the steps are done (the targets
    /// of renames that were not written). The driver reads each and calls [`MirrorFs::adopt`];
    /// they belong with [`Flush::conflicts`] when reporting.
    #[must_use]
    pub fn follow_ups(&self) -> &[VaultPath] {
        &self.follow_ups
    }

    /// Records that the current step was written to the storage.
    pub fn done(&mut self, mirror: &MirrorFs) {
        if let Some(change) = self.steps.get(self.next) {
            match change {
                Pending::Write { path, data } => {
                    mirror.mark_stored(path, Some(ContentHash::of(data)));
                }
                // The storage now holds what the mirror holds, unless another tab appended
                // too; a refresh then sees the difference and takes the stored file in.
                Pending::Append { path, .. } => {
                    let now = mirror.mem.read(path).ok().flatten();
                    mirror.mark_stored(path, now.as_deref().map(ContentHash::of));
                }
                Pending::Rename { from, to } => {
                    let moved = mirror.stored(from).flatten();
                    mirror.mark_stored(from, None);
                    mirror.mark_stored(to, moved);
                }
                Pending::Remove { path } => mirror.mark_stored(path, None),
                // Folders hold no content to track.
                Pending::CreateFolder { .. } | Pending::RemoveFolder { .. } => {}
            }
        }
        self.next += 1;
    }

    /// The paths that changed outside this tab during the flush, in order.
    #[must_use]
    pub fn conflicts(&self) -> &[VaultPath] {
        &self.conflicts
    }
}

/// The TypeScript shapes of [`FlushReport`], [`RefreshReport`] and
/// [`vault_core::session::api::NoteIntent`], emitted into the generated `vault_wasm.d.ts` so the
/// JavaScript client and the write-ahead copy use them instead of copies of their own; a test
/// checks them against the serde shapes, so a rename in Rust fails the gate (E2).
pub const REPORTS_TS: &str = r"
/** What a flush did (R-3.12.2): `FlushReport` in crates/vault-wasm/src/mirror.rs. */
export interface FlushReport {
  written: number;
  conflicts: string[];
}
/** What a refresh found (R-3.12.3): `RefreshReport` in crates/vault-wasm/src/mirror.rs. */
export interface RefreshReport {
  changed: string[];
  folders_changed: boolean;
}
/** A note change that may not have reached the storage (R-3.12.6): `NoteIntent` in vault-core. */
export interface NoteIntent {
  path: string;
  base: string | null;
  text: string | null;
}
";

/// What a flush did (R-3.12.2).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FlushReport {
    /// Changes written to the browser storage.
    pub written: usize,
    /// Notes that had changed outside this tab, so this tab's change to them was not written
    /// (it stays in history) and the stored version was taken instead.
    pub conflicts: Vec<VaultPath>,
}

/// What a refresh found (R-3.12.3).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RefreshReport {
    /// Notes changed, added or removed outside this tab.
    pub changed: Vec<VaultPath>,
    /// Whether empty folders were made or removed outside this tab, so the notes tree is
    /// listed again (R-3.10.14).
    #[serde(default)]
    pub folders_changed: bool,
}
