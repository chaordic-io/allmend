// SPDX-License-Identifier: AGPL-3.0-or-later
//! Reorganising a vault as agents do it (R-3.3.124, R-3.3.125;
//! docs/proposals/reorganising-notes.md): one move for a note, another file or a folder, to a
//! full new path, and one delete for any of them, which may first point the links to a deleted
//! note at another note. Each runs the notes tree's own ops (R-3.10.16, R-3.10.17, R-3.10.25),
//! so links are rewritten, project keys kept and every change recorded in history.

use std::collections::BTreeMap;

use super::api::ApplyResult;
use super::file_ops::is_hidden as hidden;
use super::files::{is_under, is_under_folded};
use super::{ApiError, Session};
use crate::history::Actor;
use crate::index::LinkTarget;
use crate::ops;
use crate::paths::{VaultPath, is_attachment};

/// What a path names in the vault (R-3.3.124).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    /// A note (a `.md` file).
    Note,
    /// A file that is not a note.
    File,
    /// A folder holding a file at any depth, or an empty folder.
    Folder,
}

/// How [`Session::delete_item`] deletes (R-3.3.125).
#[derive(Debug, Clone, Copy, Default)]
pub struct DeleteItem<'a> {
    /// Whether a folder that holds anything (a file, or another folder) may be deleted with
    /// everything in it; without it such a folder is refused.
    pub recursive: bool,
    /// For a note: the note every link to it is pointed at before it is deleted.
    pub redirect_to: Option<&'a str>,
}

/// A path as a request gives it: trimmed, a folder's trailing `/` dropped.
fn path_arg(path: &str, what: &str) -> Result<VaultPath, ApiError> {
    let trimmed = path.trim().trim_matches('/');
    if trimmed.is_empty() {
        return Err(ApiError::invalid(format!(
            "the vault's root cannot be {what}"
        )));
    }
    VaultPath::new(trimmed)
        .map_err(|e| ApiError::invalid(format!("`{path}` is not a portable vault path: {e}")))
}

/// The path `path` names as [`Session::item_at`] matches it (R-3.3.124): trimmed, a folder's
/// trailing `/` dropped. Nothing is looked up, so a caller that has moved or deleted the item
/// can still name it.
///
/// # Errors
/// `invalid` for the root or a path that is not portable.
pub fn item_path(path: &str) -> Result<VaultPath, ApiError> {
    path_arg(path, "moved or deleted")
}

impl Session {
    /// What `path` names (R-3.3.124): a note, a file that is not a note, or a folder (one
    /// holding a file at any depth, or an empty one), matched exactly as written.
    ///
    /// # Errors
    /// `invalid` for the root or a path that is not portable; `notFound` when nothing is there.
    pub fn item_at(&self, path: &str) -> Result<(ItemKind, VaultPath), ApiError> {
        let at = item_path(path)?;
        if self.notes.contains_key(&at) {
            return Ok((ItemKind::Note, at));
        }
        if self.files.contains(&at) && is_attachment(&at) && !hidden(&at) {
            return Ok((ItemKind::File, at));
        }
        if !hidden(&at) {
            let holds = self.listing()?.files.iter().any(|f| is_under(f, &at));
            let empty = self
                .vault
                .fs()
                .empty_folders()?
                .iter()
                .any(|f| f == &at || is_under(f, &at));
            if holds || empty {
                return Ok((ItemKind::Folder, at));
            }
        }
        Err(ApiError::not_found(format!(
            "nothing at `{at}`: no note, file or folder"
        )))
    }

    /// Moves or renames a note, a file that is not a note, or a folder to the full path `to`
    /// as `actor` (R-3.3.124): a note's `to` ends in `.md`, a file's does not. It runs the notes
    /// tree's rename of a note (R-3.10.16), a file (R-3.10.25) or a folder (R-3.10.16), so
    /// links are rewritten, project keys kept and a project's `index.md` keeps its name; the
    /// folders `to` needs are made. A taken `to` is `conflict` and nothing is overwritten; a
    /// path that is not portable, or hidden, is `invalid`. The new path is in `created`, and
    /// every change made in `changes`, in order.
    ///
    /// # Errors
    /// `invalid`, `notFound` ([`Session::item_at`]), `conflict`, storage errors; what was
    /// written is undone then.
    pub fn move_item(
        &mut self,
        from: &str,
        to: &str,
        actor: &Actor,
    ) -> Result<ApplyResult, ApiError> {
        let (kind, from) = self.item_at(from)?;
        let to = path_arg(to, "a target")?;
        if hidden(&to) {
            return Err(ApiError::invalid(format!(
                "`{to}` is hidden; choose a path without a segment starting with `.`"
            ))
            .with_field("to"));
        }
        let mut result = ApplyResult::default();
        match kind {
            ItemKind::Note => {
                if !to.is_markdown() {
                    return Err(ApiError::invalid(format!(
                        "`{to}` does not end in `.md`; a note keeps its `.md` (a file never becomes a note, a note never a file)"
                    ))
                    .with_field("to"));
                }
                // A name a `[[link]]` cannot name (R-3.10.15 makes these `-` in a new note's).
                if to.file_stem().contains(['#', '[', ']']) {
                    return Err(ApiError::invalid(format!(
                        "`{to}`: a note's name can't hold `#`, `[` or `]`, which a `[[link]]` can't name"
                    ))
                    .with_field("to"));
                }
                self.rename_note(&from, &to, actor, &mut result)?;
            }
            ItemKind::File => {
                if to.is_markdown() {
                    return Err(ApiError::invalid(format!(
                        "`{to}` ends in `.md`, which would make the file a note; a file keeps a name that does not end in `.md`"
                    ))
                    .with_field("to"));
                }
                self.relocate_file(&from, &to, actor, &mut result)?;
            }
            ItemKind::Folder => {
                self.not_reserved(&from, "from")?;
                self.rename_folder(from.as_str(), to.as_str(), actor, &mut result)?;
            }
        }
        result.created = Some(to);
        Ok(result)
    }

    /// Deletes a note, a file that is not a note, or a folder through history as `actor`
    /// (R-3.3.125), so `undo` brings it back: a note as `delete_note`, a file as `delete_file`,
    /// a folder as `delete_folder` (R-3.10.17, R-3.10.25). A folder that holds anything (a
    /// file, or another folder) needs `recursive`, else it is `invalid` and nothing changes.
    /// With `redirect_to` (notes only), every link to the note is first pointed at that
    /// note, which exists ([`ops::redirect_note_links`]), and checked: every link that resolved
    /// to the deleted note resolves to `redirect_to`, every other one as before; one that
    /// doesn't makes it `invalid`, naming the note, and what was written is undone. Without it,
    /// links are left as written. Every change made is in `changes`, in order, so undoing them
    /// newest first restores the files and the links.
    ///
    /// # Errors
    /// `invalid`, `notFound` (the path, or `redirect_to`), `conflict` (a file that changed
    /// while it was deleted), storage errors.
    pub fn delete_item(
        &mut self,
        path: &str,
        how: &DeleteItem<'_>,
        actor: &Actor,
    ) -> Result<ApplyResult, ApiError> {
        let (kind, at) = self.item_at(path)?;
        if how.redirect_to.is_some() && kind != ItemKind::Note {
            return Err(ApiError::invalid(format!(
                "`{at}` is not a note: only a note's links can be pointed at another note"
            ))
            .with_field("redirect_to"));
        }
        let mut result = ApplyResult::default();
        match kind {
            ItemKind::Note => match how.redirect_to {
                Some(to) => self.delete_redirecting(&at, to, actor, &mut result)?,
                None => self.delete_note(&at, actor, &mut result)?,
            },
            ItemKind::File => self.delete_other_file(&at, actor, &mut result)?,
            ItemKind::Folder => {
                self.not_reserved(&at, "path")?;
                let files = self.listing()?.files.iter().any(|f| is_under(f, &at));
                let folders = self
                    .vault
                    .fs()
                    .empty_folders()?
                    .iter()
                    .any(|f| is_under(f, &at));
                if (files || folders) && !how.recursive {
                    return Err(ApiError::invalid(format!(
                        "`{at}` is not empty; pass `recursive` to delete it with everything in it"
                    ))
                    .with_field("recursive"));
                }
                self.delete_folder(at.as_str(), actor, &mut result)?;
            }
        }
        Ok(result)
    }

    /// Refuses a folder that is the views or the attachments folder, or holds either
    /// (R-3.3.124, R-3.3.125; assumed 2026-12-08, not confirmed), as R-3.10.22 treats them:
    /// their notes and files have their own meaning, so a move or delete of the folder itself
    /// is `invalid`, naming the setting; what is inside them can still be moved or deleted.
    fn not_reserved(&self, folder: &VaultPath, field: &'static str) -> Result<(), ApiError> {
        for (at, what) in self.reserved_folders() {
            if at.case_key() == folder.case_key() {
                return Err(ApiError::invalid(format!(
                    "`{folder}` is {what}, which can't be moved or deleted; move or delete what is in it instead"
                ))
                .with_field(field));
            }
            if is_under_folded(&at, folder) {
                return Err(ApiError::invalid(format!(
                    "`{folder}` holds `{at}`, {what}, which can't be moved or deleted; move or delete the rest of what is in it instead"
                ))
                .with_field(field));
            }
        }
        Ok(())
    }

    /// Deletes the note `old` once every link to it points at the note `to` (R-3.3.125).
    fn delete_redirecting(
        &mut self,
        old: &VaultPath,
        to: &str,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let new = VaultPath::new(to.trim()).map_err(|e| {
            ApiError::invalid(format!("`{to}` is not a vault path: {e}")).with_field("redirect_to")
        })?;
        if !self.notes.contains_key(&new) {
            return Err(
                ApiError::not_found(format!("no note `{new}` to point the links at"))
                    .with_field("redirect_to"),
            );
        }
        if new.case_key() == old.case_key() {
            return Err(ApiError::invalid(format!(
                "`{new}` is the note being deleted; point its links at another note"
            ))
            .with_field("redirect_to"));
        }
        let start = result.changes.len();
        let before = self.link_targets();
        let done = self
            .run(
                &|set, _| ops::redirect_note_links(set, old, &new),
                actor,
                result,
            )
            .and_then(|_| self.delete_path(old, actor, result))
            .and_then(|()| self.check_redirected(&before, old, &new));
        self.undo_on_error(done, start, actor, result)
    }

    /// Checks that deleting the note `old` with its links pointed at `new` kept every link
    /// (R-3.3.125): each that resolved to `old` resolves to `new`, every other one as before; a
    /// link to a task in `old` is not checked (the task went with it). `invalid` naming the
    /// note otherwise.
    fn check_redirected(
        &self,
        before: &BTreeMap<VaultPath, Vec<Option<LinkTarget>>>,
        old: &VaultPath,
        new: &VaultPath,
    ) -> Result<(), ApiError> {
        let after = self.link_targets();
        for (note, targets) in before.iter().filter(|(n, _)| *n != old) {
            let kept = after.get(note).is_some_and(|now| {
                now.len() == targets.len()
                    && targets.iter().zip(now).all(|(was, now)| match was {
                        Some(LinkTarget::Note(p)) if p == old => {
                            *now == Some(LinkTarget::Note(new.clone()))
                        }
                        Some(LinkTarget::Task(p, _)) if p == old => true,
                        other => other == now,
                    })
            });
            if !kept {
                return Err(ApiError::invalid(format!(
                    "`{note}` links to `{old}` in a way that can't be pointed at `{new}` (a reference-style link, or a destination with a title); change that link first"
                ))
                .with_field("redirect_to"));
            }
        }
        Ok(())
    }
}
