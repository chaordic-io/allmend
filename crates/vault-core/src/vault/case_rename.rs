// SPDX-License-Identifier: AGPL-3.0-or-later
//! Renames that change only letter case (R-3.1.3, R-3.3.5, R-3.10.16): a file renamed in two
//! steps through a temporary name, and a folder's files moved out to temporary names and back
//! under its new spelling where the storage folds case, recorded in `.allmend/local/` while they
//! are under those names so that the next open puts them back if the rename stopped between
//! its steps.

use serde::{Deserialize, Serialize};

use super::{
    ContentHash, FsError, TEMP_MARKER, Vault, VaultError, hash_of, is_local, is_temp_name,
};
use crate::history::{Actor, ChangeOp, ChangeRecord};
use crate::paths::{VaultPath, numbered, numbered_path};

/// Where a case-only rename records the files it has under temporary names (R-3.3.5).
pub const CASE_RENAME_RECORD: &str = concat!(vault_dir!(), "/local/case-rename.json");

/// A file a case-only rename has under a temporary name: where it was, and that name.
#[derive(Serialize, Deserialize)]
struct InFlight {
    from: String,
    temp: String,
}

/// The record: every file under a temporary name (a folder's files), or the one file an
/// earlier version recorded alone.
#[derive(Deserialize)]
#[serde(untagged)]
enum Record {
    Files(Vec<InFlight>),
    File(InFlight),
}

/// What [`Vault::rename_folder_case_only`] did.
#[derive(Debug)]
pub enum FolderCaseRename {
    /// Every file was renamed; one history record per file, in the order given.
    Renamed(Vec<ChangeRecord>),
    /// This file no longer has the hash given; nothing was renamed.
    Conflict(VaultPath),
}

/// A folder file's move: where it is, its temporary name, and where it goes.
struct Move {
    from: VaultPath,
    temp: VaultPath,
    to: VaultPath,
}

/// Whose step a put-back undoes: this writer's own, in this hold, which a lost lock never
/// stops (R-3.3.7: the file goes back to where this writer found it), or one read from
/// [`CASE_RENAME_RECORD`], which may be another writer's in-flight rename and so is refused
/// once the lock is lost.
#[derive(Clone, Copy)]
enum Steps {
    Own,
    Recorded,
}

fn record_path() -> VaultPath {
    VaultPath::new(CASE_RENAME_RECORD).unwrap_or_else(|_| unreachable!())
}

fn io_error(op: &'static str, path: &VaultPath, e: impl std::fmt::Display) -> FsError {
    FsError::io(op, path, &std::io::Error::other(e.to_string()))
}

impl Vault {
    /// Refuses a rename that changes the letter case of a folder (`Work/a.md` to `work/a.md`)
    /// on storage that folds case (macOS, Windows; R-3.1.3): there the file stays in the folder
    /// as it is spelt, so the rename would report a name the disk does not have.
    ///
    /// # Errors
    /// [`VaultError::FolderCaseOnly`]; storage errors.
    pub fn check_case_rename(&self, from: &VaultPath, to: &VaultPath) -> Result<(), VaultError> {
        match to.parent() {
            Some(folder) => self.check_folder_case(&folder, [from], None),
            None => Ok(()),
        }
    }

    /// Refuses writing into `folder` (`work`) when one of the `known` files is in a folder
    /// that differs from it only in letter case (`Work/a.md`) and the storage folds case
    /// (macOS, Windows; R-3.10.16): there what is written lands in `Work/`, so the caller would
    /// track a name the disk does not have. See [`Vault::folds_folder_case`].
    ///
    /// # Errors
    /// [`VaultError::FolderCaseOnly`]; storage errors.
    pub fn check_folder_case<'a>(
        &self,
        folder: &VaultPath,
        known: impl IntoIterator<Item = &'a VaultPath>,
        listed: Option<&[VaultPath]>,
    ) -> Result<(), VaultError> {
        match self.folder_spelt_otherwise(folder, known, listed)? {
            Some(from) => Err(VaultError::FolderCaseOnly {
                from,
                to: folder.clone(),
            }),
            None => Ok(()),
        }
    }

    /// Whether one of the `known` files is in a folder that differs from `folder` only in
    /// letter case (`Work/a.md` for `work`) and the storage folds case (macOS, Windows), so
    /// that `folder` names that folder there as it is spelt. The storage folds case when that
    /// file, spelt in `folder`, reads as a file while no file is listed under that spelling;
    /// `listed` is the listing the caller already has, or `None` to list the storage, which
    /// happens only then.
    ///
    /// # Errors
    /// Storage errors.
    pub fn folds_folder_case<'a>(
        &self,
        folder: &VaultPath,
        known: impl IntoIterator<Item = &'a VaultPath>,
        listed: Option<&[VaultPath]>,
    ) -> Result<bool, VaultError> {
        Ok(self
            .folder_spelt_otherwise(folder, known, listed)?
            .is_some())
    }

    /// `folder` as the storage spells it: where the storage folds case (macOS, Windows) and
    /// one of the `known` files is in another spelling of it or of a folder above it
    /// (`attachments/Work/a.png` for `attachments/WORK`), that spelling, which is where a file
    /// written into `folder` lands there (R-3.10.16); else `folder` as given.
    ///
    /// # Errors
    /// Storage errors.
    pub fn folder_as_spelt(
        &self,
        folder: &VaultPath,
        known: &[&VaultPath],
    ) -> Result<VaultPath, VaultError> {
        let depths = folder.segments().count();
        let mut spelt = folder.clone();
        for depth in 1..=depths {
            let segments: Vec<String> = spelt.segments().map(str::to_owned).collect();
            let path = |s: &[String]| {
                VaultPath::new(&s.join("/")).map_err(|e| io_error("write", folder, e))
            };
            let at = path(&segments[..depth])?;
            if let Some(theirs) = self.folder_spelt_otherwise(&at, known.iter().copied(), None)? {
                let mut respelt: Vec<String> = theirs.segments().map(str::to_owned).collect();
                respelt.extend_from_slice(&segments[depth..]);
                spelt = path(&respelt)?;
            }
        }
        Ok(spelt)
    }

    /// The other spelling of `folder` the storage keeps, when [`Vault::folds_folder_case`].
    fn folder_spelt_otherwise<'a>(
        &self,
        folder: &VaultPath,
        known: impl IntoIterator<Item = &'a VaultPath>,
        listed: Option<&[VaultPath]>,
    ) -> Result<Option<VaultPath>, VaultError> {
        let depth = folder.segments().count();
        let key = folder.case_key();
        let spelt_otherwise = known.into_iter().find_map(|f| {
            let segments: Vec<&str> = f.segments().collect();
            if segments.len() <= depth {
                return None;
            }
            let theirs = segments[..depth].join("/");
            let other = theirs != folder.as_str()
                && VaultPath::new(&theirs).is_ok_and(|p| p.case_key() == key);
            other.then(|| (theirs, segments[depth..].join("/")))
        });
        let Some((theirs, rest)) = spelt_otherwise else {
            return Ok(None);
        };
        let respelt = folder
            .join(&rest)
            .map_err(|e| io_error("rename", folder, e))?;
        let fs = &self.inner.fs;
        if !fs.exists(&respelt)? {
            return Ok(None);
        }
        let is_listed = match listed {
            Some(files) => files.contains(&respelt),
            None => fs.list()?.files.contains(&respelt),
        };
        if is_listed {
            return Ok(None);
        }
        let from = VaultPath::new(&theirs).map_err(|e| io_error("rename", folder, e))?;
        Ok(Some(from))
    }

    /// Renames the folder `from` to `to`, which differ only in letter case, where the storage
    /// folds case (macOS, Windows; R-3.10.16), by renaming its files: each of `files` (its path,
    /// its path under `to`, the hash it must have) is moved out to a temporary name beside the
    /// folder, which empties the folder so the storage drops its old spelling, then each is
    /// moved to its new path. While they are under those names, [`CASE_RENAME_RECORD`] lists
    /// them, so that [`Vault::open`] puts them back if the rename stopped there. History gets
    /// one rename per file, once all are moved. If a step fails, or the folder kept its old
    /// spelling (something the listing leaves out still holds it), every file is moved back and
    /// nothing is recorded.
    ///
    /// # Errors
    /// [`VaultError::FolderCaseKept`] when the folder kept its spelling; storage errors.
    pub fn rename_folder_case_only(
        &self,
        from: &VaultPath,
        to: &VaultPath,
        files: &[(VaultPath, VaultPath, ContentHash)],
        actor: &Actor,
    ) -> Result<FolderCaseRename, VaultError> {
        for path in files.iter().flat_map(|(a, b, _)| [a, b]) {
            if is_local(path.as_str()) {
                return Err(VaultError::LocalPath(path.clone()));
            }
        }
        let done = self.locked(|| {
            self.put_back_pending()?;
            let fs = &self.inner.fs;
            let mut currents = Vec::with_capacity(files.len());
            for (file, _, expected) in files {
                let current = fs.read(file)?;
                if hash_of(current.as_deref()).as_ref() != Some(expected) {
                    return Ok(FolderCaseRename::Conflict(file.clone()));
                }
                currents.push(current);
            }
            // Versions another program wrote and nobody recorded yet go into history first, as
            // for any rename (R-3.3.7).
            for ((file, _, _), current) in files.iter().zip(&currents) {
                self.record_version(file, current.as_deref(), &Actor::External)?;
            }
            let parent = from.parent();
            let mut moves = Vec::with_capacity(files.len());
            for (k, (file, new, _)) in files.iter().enumerate() {
                let name = format!("{TEMP_MARKER}rename-{k}-{}", file.file_name());
                let temp = match &parent {
                    Some(dir) => dir.join(&name),
                    None => VaultPath::new(&name),
                }
                .map_err(|e| io_error("rename", file, e))?;
                moves.push(Move {
                    from: file.clone(),
                    temp,
                    to: new.clone(),
                });
            }
            self.write_record(moves.iter().map(|m| (&m.from, &m.temp)))?;
            self.move_folder_files(from, to, &moves)?;
            self.forget_case_rename();
            let mut records = Vec::with_capacity(files.len());
            for (file, new, hash) in files {
                let record = self.new_record(
                    ChangeOp::Rename,
                    new,
                    Some(file.clone()),
                    Some(*hash),
                    Some(*hash),
                    actor,
                    None,
                );
                self.inner.history.append(&record)?;
                records.push(record);
            }
            Ok(FolderCaseRename::Renamed(records))
        });
        // A lost lock is a conflict to retry, as for any write (R-3.3.7): the files were moved
        // back, and nothing was recorded.
        match (done, files.first()) {
            (Err(VaultError::Fs(FsError::LockLost)), Some((file, _, _))) => {
                Ok(FolderCaseRename::Conflict(file.clone()))
            }
            (done, _) => done,
        }
    }

    /// The two steps of [`Vault::rename_folder_case_only`], and the check that the storage now
    /// lists every file under its new path; when a step or the check fails, moves every file
    /// back. Caller holds the lock and has written the record.
    fn move_folder_files(
        &self,
        from: &VaultPath,
        to: &VaultPath,
        moves: &[Move],
    ) -> Result<(), VaultError> {
        let fs = &self.inner.fs;
        for (k, m) in moves.iter().enumerate() {
            if let Err(e) = fs.rename(&m.from, &m.temp) {
                self.move_back(moves, 0, k);
                return Err(e.into());
            }
        }
        for (k, m) in moves.iter().enumerate() {
            if let Err(e) = fs.rename(&m.temp, &m.to) {
                self.move_back(moves, k, moves.len());
                return Err(e.into());
            }
        }
        // A set, so the check is not a scan of the whole vault per moved file.
        let listed: std::collections::BTreeSet<VaultPath> = match fs.list() {
            Ok(listing) => listing.files.into_iter().collect(),
            Err(e) => {
                self.move_back(moves, moves.len(), moves.len());
                return Err(e.into());
            }
        };
        if moves.iter().all(|m| listed.contains(&m.to)) {
            return Ok(());
        }
        self.move_back(moves, moves.len(), moves.len());
        Err(VaultError::FolderCaseKept {
            from: from.clone(),
            to: to.clone(),
        })
    }

    /// Moves the first `arrived` files of a folder case rename from their new paths back to
    /// their temporary names, then the first `out` from those back to where they were, and
    /// drops the record. Best effort: if a step fails, the record stays, and the next open puts
    /// back whatever is still under a temporary name, so no file is lost.
    fn move_back(&self, moves: &[Move], arrived: usize, out: usize) {
        let fs = &self.inner.fs;
        let back = || -> Result<(), FsError> {
            // Back along this writer's own steps: never refused for a lost lock (R-3.3.7).
            for m in moves[..arrived].iter().rev() {
                fs.rename_back(&m.to, &m.temp)?;
            }
            for m in moves[..out].iter().rev() {
                self.put_back(&m.temp, &m.from, Steps::Own)?;
            }
            Ok(())
        };
        if back().is_ok() {
            self.forget_case_rename();
        }
    }

    /// Writes [`CASE_RENAME_RECORD`]: each file's old path and temporary name.
    fn write_record<'a>(
        &self,
        files: impl Iterator<Item = (&'a VaultPath, &'a VaultPath)>,
    ) -> Result<(), FsError> {
        let entries: Vec<InFlight> = files
            .map(|(from, temp)| InFlight {
                from: from.as_str().to_owned(),
                temp: temp.as_str().to_owned(),
            })
            .collect();
        let bytes =
            serde_json::to_vec(&entries).map_err(|e| io_error("rename", &record_path(), e))?;
        self.inner.fs.write_atomic(&record_path(), &bytes)
    }

    /// Renames `from` to `to`, which differ only in letter case, in two steps through a
    /// temporary name in the same folder, so that it works where the filesystem folds case (a
    /// no-replace rename to the other spelling of the same file fails there). While the file is
    /// under the temporary name, [`CASE_RENAME_RECORD`] says where it was, so that
    /// [`Vault::open`] puts it back if the rename stopped there. If the second step fails (`to`
    /// is another file on a case-sensitive filesystem), the file is moved back. A file an
    /// earlier case-only rename left under its temporary name is put back first, so its record
    /// is never overwritten or dropped; if that fails, this rename is refused. Caller holds the
    /// lock.
    pub(super) fn rename_case_only(&self, from: &VaultPath, to: &VaultPath) -> Result<(), FsError> {
        self.put_back_pending()?;
        let fs = &self.inner.fs;
        let name = format!("{TEMP_MARKER}rename-{}", from.file_name());
        let temp = match to.parent() {
            Some(dir) => dir.join(&name),
            None => VaultPath::new(&name),
        }
        .map_err(|e| io_error("rename", from, e))?;
        self.write_record(std::iter::once((from, &temp)))?;
        if let Err(e) = fs.rename(from, &temp) {
            self.forget_case_rename();
            return Err(e);
        }
        match fs.rename(&temp, to) {
            Ok(()) => {}
            Err(e) => {
                // Back to where it was, even with the lock lost (R-3.3.7: nothing is written);
                // if this fails too, the record stays and the next open puts the file back.
                fs.rename_back(&temp, from)?;
                self.forget_case_rename();
                return Err(e);
            }
        }
        self.forget_case_rename();
        Ok(())
    }

    /// Drops the record of a case-only rename once its file has a listed name again. A record
    /// that cannot be removed is harmless: the next open finds no temporary file and drops it.
    fn forget_case_rename(&self) {
        let _ = self.inner.fs.remove(&record_path()); // see above
    }

    /// Puts back the files a case-only rename left under temporary names when it stopped
    /// between its steps (a crash, power loss, both later renames failing; R-3.3.5): each under
    /// its old name, which history still records, or, if another file has taken that name
    /// since, as `<stem> 2.<ext>`, `<stem> 3.<ext>`, …, so neither is lost. Runs at open.
    ///
    /// # Errors
    /// Storage errors; the record then stays for the next open.
    pub(super) fn recover_case_rename(&self) -> Result<(), VaultError> {
        if !self.inner.fs.exists(&record_path())? {
            return Ok(());
        }
        self.locked(|| Ok(self.put_back_pending()?))
    }

    /// The body of [`Vault::recover_case_rename`]: puts back each file [`CASE_RENAME_RECORD`]
    /// names that is still under its temporary name, then drops the record. Caller holds the
    /// lock.
    ///
    /// # Errors
    /// Storage errors; the record then stays.
    fn put_back_pending(&self) -> Result<(), FsError> {
        let fs = &self.inner.fs;
        let record = record_path();
        let Some(bytes) = fs.read(&record)? else {
            return Ok(());
        };
        let entries = match serde_json::from_slice::<Record>(&bytes) {
            Ok(Record::Files(entries)) => entries,
            Ok(Record::File(entry)) => vec![entry],
            Err(_) => Vec::new(),
        };
        for entry in entries {
            let (Ok(from), Ok(temp)) = (VaultPath::new(&entry.from), VaultPath::new(&entry.temp))
            else {
                continue;
            };
            // Only ever a temporary file, back into the vault.
            if is_temp_name(temp.file_name()) && !is_local(from.as_str()) && fs.exists(&temp)? {
                // Another writer's record maybe (this one's lock lost in a long hold, a
                // new holder's rename in flight): checked, so it is refused (R-3.3.7).
                self.put_back(&temp, &from, Steps::Recorded)?;
            }
        }
        match fs.remove(&record) {
            Ok(()) | Err(FsError::NotFound(_)) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Renames `temp` to `from`, or to the first free `<stem> k.<ext>` beside it (R-3.1.59's
    /// numbering, [`numbered`]). [`Steps::Own`] moves are never refused for a lost lock
    /// ([`super::Fs::rename_back`]); [`Steps::Recorded`] ones are ([`super::Fs::rename`]).
    fn put_back(&self, temp: &VaultPath, from: &VaultPath, steps: Steps) -> Result<(), FsError> {
        let fs = &self.inner.fs;
        let mut to = from.clone();
        for k in 2..=1000 {
            let moved = match steps {
                Steps::Own => fs.rename_back(temp, &to),
                Steps::Recorded => fs.rename(temp, &to),
            };
            match moved {
                Err(FsError::AlreadyExists(_)) => {}
                done => return done,
            }
            to = match from.parent() {
                Some(dir) => numbered_path(&dir, from.file_name(), k),
                None => VaultPath::new(&numbered(from.file_name(), k)),
            }
            .map_err(|e| io_error("rename", from, e))?;
        }
        Err(FsError::AlreadyExists(to))
    }
}
