//! Renames that change only letter case (R-3.1.3, R-3.3.5): a file renamed in two steps through
//! a temporary name, recorded in `.vault/local/` while it is under that name so that the next
//! open puts it back if the rename stopped between its steps; and a folder's case change refused
//! where the storage folds case, as only the folder itself could be renamed there.

use serde::{Deserialize, Serialize};

use super::{FsError, TEMP_MARKER, Vault, VaultError, is_local, is_temp_name};
use crate::paths::{VaultPath, numbered, numbered_path};

/// Where a case-only rename records the file it has under a temporary name (R-3.3.5).
pub const CASE_RENAME_RECORD: &str = ".vault/local/case-rename.json";

/// The file a case-only rename has under a temporary name: where it was, and that name.
#[derive(Serialize, Deserialize)]
struct InFlight {
    from: String,
    temp: String,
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
    /// track a name the disk does not have. The storage folds case when that file, spelt in
    /// `folder`, reads as a file while no file is listed under that spelling; `listed` is the
    /// listing the caller already has, or `None` to list the storage, which happens only then.
    ///
    /// # Errors
    /// [`VaultError::FolderCaseOnly`]; storage errors.
    pub fn check_folder_case<'a>(
        &self,
        folder: &VaultPath,
        known: impl IntoIterator<Item = &'a VaultPath>,
        listed: Option<&[VaultPath]>,
    ) -> Result<(), VaultError> {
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
            return Ok(());
        };
        let respelt = folder
            .join(&rest)
            .map_err(|e| io_error("rename", folder, e))?;
        let fs = &self.inner.fs;
        if !fs.exists(&respelt)? {
            return Ok(());
        }
        let is_listed = match listed {
            Some(files) => files.contains(&respelt),
            None => fs.list()?.files.contains(&respelt),
        };
        if is_listed {
            return Ok(());
        }
        let from = VaultPath::new(&theirs).map_err(|e| io_error("rename", folder, e))?;
        Err(VaultError::FolderCaseOnly {
            from,
            to: folder.clone(),
        })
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
        let entry = InFlight {
            from: from.as_str().to_owned(),
            temp: temp.as_str().to_owned(),
        };
        let bytes = serde_json::to_vec(&entry).map_err(|e| io_error("rename", from, e))?;
        fs.write_atomic(&record_path(), &bytes)?;
        if let Err(e) = fs.rename(from, &temp) {
            self.forget_case_rename();
            return Err(e);
        }
        match fs.rename(&temp, to) {
            Ok(()) => {}
            Err(e) => {
                // If this fails too, the record stays and the next open puts the file back.
                fs.rename(&temp, from)?;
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

    /// Puts back the file a case-only rename left under its temporary name when it stopped
    /// between its two steps (a crash, power loss, both later renames failing; R-3.3.5): under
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

    /// The body of [`Vault::recover_case_rename`]: puts back the file [`CASE_RENAME_RECORD`]
    /// names, if it is still under its temporary name, then drops the record. Caller holds the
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
        let entry = serde_json::from_slice::<InFlight>(&bytes)
            .ok()
            .and_then(|e| {
                let from = VaultPath::new(&e.from).ok()?;
                let temp = VaultPath::new(&e.temp).ok()?;
                // Only ever a temporary file, back into the vault.
                (is_temp_name(temp.file_name()) && !is_local(from.as_str())).then_some((from, temp))
            });
        if let Some((from, temp)) = entry
            && fs.exists(&temp)?
        {
            self.put_back(&temp, &from)?;
        }
        match fs.remove(&record) {
            Ok(()) | Err(FsError::NotFound(_)) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Renames `temp` to `from`, or to the first free `<stem> k.<ext>` beside it (R-3.1.59's
    /// numbering, [`numbered`]).
    fn put_back(&self, temp: &VaultPath, from: &VaultPath) -> Result<(), FsError> {
        let mut to = from.clone();
        for k in 2..=1000 {
            match self.inner.fs.rename(temp, &to) {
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
