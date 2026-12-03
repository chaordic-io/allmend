// SPDX-License-Identifier: AGPL-3.0-or-later
//! Undo of one change (docs/spec/06-ux.md "Changes feed"; R-3.3.11).
//!
//! If the file still has the change's after-version, undo restores the before-version as a new
//! change by the undoing actor. Otherwise the file has moved on: [`Vault::undo`] returns
//! [`UndoOutcome::MovedOn`] with a diff of what changed since. [`Vault::undo_with`] takes a
//! 3-way merge for that case: the hook for the merge module's `undo3`
//! (docs/proposals/local-core.md §3.5), which reverts the change on top of the current text.

use crate::history::{Actor, ChangeId, ChangeOp, ChangeRecord};
use crate::paths::VaultPath;

use super::{ContentHash, Notes, Vault, VaultError, WriteOutcome, hash_of, lossy};

/// The texts a merge-based undo works with (all empty for a missing file).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UndoMerge<'a> {
    /// The change's after-version: the common base.
    pub base: &'a str,
    /// The change's before-version: what undo wants back.
    pub target: &'a str,
    /// The file now.
    pub current: &'a str,
}

/// What an undo did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UndoOutcome {
    /// The before-version is back; this is the new change.
    Undone(ChangeRecord),
    /// The file moved on; a 3-way merge reverted the change on top of the current text.
    Merged(ChangeRecord),
    /// The file moved on and nothing was written.
    MovedOn {
        /// The change that was to be undone.
        change: ChangeRecord,
        /// The file's hash now (`None`: it does not exist).
        current_hash: Option<ContentHash>,
        /// A unified diff from the change's after-version to the current content.
        diff: String,
    },
}

impl Vault {
    /// Undoes one change (R-3.3.11) without merging.
    ///
    /// # Errors
    /// [`VaultError::UnknownChange`], [`VaultError::MissingBlob`], storage errors.
    pub fn undo(&self, id: &ChangeId, actor: &Actor) -> Result<UndoOutcome, VaultError> {
        self.undo_with(id, actor, &|_| None)
    }

    /// Undoes one change (R-3.3.11). When the file has moved on, `merge` gets the three texts
    /// and may return the merged result, which is written if the file has not changed again
    /// meanwhile; returning `None` gives [`UndoOutcome::MovedOn`].
    ///
    /// # Errors
    /// [`VaultError::UnknownChange`], [`VaultError::MissingBlob`], storage errors.
    pub fn undo_with(
        &self,
        id: &ChangeId,
        actor: &Actor,
        merge: &dyn Fn(UndoMerge<'_>) -> Option<String>,
    ) -> Result<UndoOutcome, VaultError> {
        let change = self
            .history()
            .get(id)?
            .ok_or_else(|| VaultError::UnknownChange(id.clone()))?;
        if change.op == ChangeOp::Rename {
            return self.undo_rename(&change, actor);
        }
        let before = self.blob(change.before.as_ref())?;
        let after = self.blob(change.after.as_ref())?;
        match self.write_undo(
            &change.path,
            change.after.as_ref(),
            before.as_deref(),
            actor,
            id,
        )? {
            WriteOutcome::Written(record) => Ok(UndoOutcome::Undone(record)),
            // Only a change from a version to itself: nothing to undo.
            WriteOutcome::Unchanged { hash } => Ok(UndoOutcome::MovedOn {
                change,
                current_hash: hash,
                diff: String::new(),
            }),
            WriteOutcome::Conflict {
                current_hash,
                current_content,
            } => {
                let after = lossy(after.as_deref());
                let before = lossy(before.as_deref());
                let merged = merge(UndoMerge {
                    base: after.as_deref().unwrap_or_default(),
                    target: before.as_deref().unwrap_or_default(),
                    current: current_content.as_deref().unwrap_or_default(),
                });
                if let Some(text) = merged {
                    let new = Some(text.as_bytes());
                    if let WriteOutcome::Written(record) =
                        self.write_undo(&change.path, current_hash.as_ref(), new, actor, id)?
                    {
                        return Ok(UndoOutcome::Merged(record));
                    }
                }
                let diff = diff(after.as_deref(), current_content.as_deref());
                Ok(UndoOutcome::MovedOn {
                    change,
                    current_hash,
                    diff,
                })
            }
        }
    }

    fn undo_rename(&self, change: &ChangeRecord, actor: &Actor) -> Result<UndoOutcome, VaultError> {
        let (Some(from), Some(hash)) = (change.from.as_ref(), change.after) else {
            return Err(VaultError::UnknownChange(change.id.clone()));
        };
        if let WriteOutcome::Written(record) = self.rename_inner(
            &change.path,
            from,
            &hash,
            actor,
            Notes {
                undoes: Some(&change.id),
                ..Notes::default()
            },
        )? {
            return Ok(UndoOutcome::Undone(record));
        }
        let current = self.fs().read(&change.path)?;
        let after = lossy(self.blob(Some(&hash))?.as_deref());
        Ok(UndoOutcome::MovedOn {
            current_hash: hash_of(current.as_deref()),
            diff: diff(after.as_deref(), lossy(current.as_deref()).as_deref()),
            change: change.clone(),
        })
    }

    /// A compare-and-swap write recorded as the undo of `undoes`.
    fn write_undo(
        &self,
        path: &VaultPath,
        expected: Option<&ContentHash>,
        new: Option<&[u8]>,
        actor: &Actor,
        undoes: &ChangeId,
    ) -> Result<WriteOutcome, VaultError> {
        self.locked_write(path, || {
            let current = self.fs().read(path)?;
            if hash_of(current.as_deref()).as_ref() != expected {
                return self.conflict(path, current.as_deref());
            }
            self.swap_and_record(
                path,
                current.as_deref(),
                new,
                actor,
                super::Notes {
                    undoes: Some(undoes),
                    ..super::Notes::default()
                },
            )
        })
    }

    fn blob(&self, hash: Option<&ContentHash>) -> Result<Option<Vec<u8>>, VaultError> {
        let Some(hash) = hash else {
            return Ok(None);
        };
        self.history()
            .blob(hash)?
            .map(Some)
            .ok_or(VaultError::MissingBlob(*hash))
    }
}

fn diff(from: Option<&str>, to: Option<&str>) -> String {
    diffy::create_patch(from.unwrap_or_default(), to.unwrap_or_default()).to_string()
}
