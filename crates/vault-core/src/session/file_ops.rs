// SPDX-License-Identifier: AGPL-3.0-or-later
//! Files that are not notes as the notes tree changes them (R-3.10.25, R-3.10.26, R-3.1.68):
//! renaming, moving and deleting one through history as the given actor, every link to it
//! rewritten by the one file-rename rewrite (`ops::rename_file_links`, R-3.1.59), and adding one
//! to a folder.

use std::collections::BTreeMap;

use super::api::{AddedAttachment, ApplyResult};
use super::attach::{MAX_ATTACHMENT_BYTES, embed_link, file_name_in, is_note_name};
use super::files::{folder_arg, in_folder, one_line};
use super::{ApiError, Refusal, Session};
use crate::history::Actor;
use crate::index::{LinkRef, LinkTarget};
use crate::ops;
use crate::paths::{VaultPath, is_attachment};
use crate::vault::{NewContent, WriteOutcome};

/// Whether a segment of `path` starts with `.` (R-3.1.68: hidden, as hidden folders are):
/// such a file is never a file op's target nor in a context pack.
pub(super) fn is_hidden(path: &VaultPath) -> bool {
    path.segments().any(|s| s.starts_with('.'))
}

impl Session {
    /// Checks that `path` names a file of the vault the file ops act on (R-3.10.25): not a
    /// note, not under `.allmend/`, not hidden, and known to the session.
    ///
    /// # Errors
    /// `invalid` for a note, a path under `.allmend/` or a hidden one; `notFound`.
    pub(super) fn require_other_file(&self, path: &VaultPath) -> Result<(), ApiError> {
        if !is_attachment(path) {
            return Err(ApiError::invalid(format!(
                "`{path}` is a note or under `{}/`; only other files are changed here",
                crate::paths::VAULT_DIR
            )));
        }
        if is_hidden(path) {
            return Err(ApiError::invalid(format!("`{path}` is hidden")));
        }
        if !self.files.contains(path) {
            return Err(ApiError::not_found(format!("no file `{path}`")));
        }
        Ok(())
    }

    /// Renames a file that is not a note in its folder to `name` as typed (R-3.10.25): made
    /// portable as an added file's name is (R-3.1.59), never numbered. The new path is returned
    /// in `created`.
    pub(crate) fn rename_other_file(
        &mut self,
        path: &VaultPath,
        name: &str,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        self.require_other_file(path)?;
        let typed = one_line(name, "file's name")?;
        if typed.is_empty() {
            return Err(ApiError::invalid("a file needs a name").with_field("name"));
        }
        let folder = path.parent();
        let portable = file_name_in(folder.as_ref(), &typed);
        if is_note_name(&typed) || is_note_name(&portable) {
            return Err(ApiError::invalid(format!(
                "`{typed}` would make the file a note; a file keeps a name that does not end in `.md`"
            ))
            .with_field("name"));
        }
        if portable.starts_with('.') {
            return Err(ApiError::invalid(format!(
                "`{portable}` starts with a dot, which would hide the file"
            ))
            .with_field("name"));
        }
        let to = in_folder(folder.as_ref(), &portable)?;
        self.relocate_file(path, &to, actor, result)?;
        result.created = Some(to);
        Ok(())
    }

    /// Moves a file that is not a note into `folder`, keeping its name (R-3.10.25). The new
    /// path is returned in `created`.
    pub(crate) fn move_other_file(
        &mut self,
        path: &VaultPath,
        folder: &str,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        self.require_other_file(path)?;
        let folder = folder_arg(folder)?;
        let to = in_folder(folder.as_ref(), path.file_name())?;
        self.relocate_file(path, &to, actor, result)?;
        result.created = Some(to);
        Ok(())
    }

    /// Moves the file `from` to `to` (R-3.10.25): the links resolving to it are rewritten first
    /// (`ops::rename_file_links`), then the file is renamed through history; if it cannot be,
    /// the link rewrites are undone. A target a file or note has (letter case ignored) is
    /// refused, except `from` itself in other letter case (R-3.1.3); nothing is overwritten.
    pub(super) fn relocate_file(
        &mut self,
        from: &VaultPath,
        to: &VaultPath,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        if from == to {
            return Ok(());
        }
        // Where storage folds case, a file moved into another spelling of a folder holding files
        // would land in that folder as it is spelt (R-3.10.16).
        if let Some(folder) = to.parent() {
            self.check_folder_spelling(&folder)?;
        }
        let known = self
            .files
            .paths()
            .chain(self.notes.keys())
            .any(|p| p != from && p.case_key() == to.case_key());
        let clash = known || (from.case_key() != to.case_key() && self.vault.fs().exists(to)?);
        if clash {
            return Err(ApiError::conflict(format!("`{to}` already exists")));
        }
        let start = result.changes.len();
        let table = self.files.clone();
        let before = self.link_targets();
        let done = self
            .run(
                &|set, _| ops::rename_file_links(set, &table, from, to),
                actor,
                result,
            )
            .and_then(|_| self.rename_path(from, to, actor, result))
            .and_then(|()| self.check_links_kept(&before, from, to));
        self.undo_on_error(done, start, actor, result)
    }

    /// What every link of every note resolves to, note by note, in order.
    pub(super) fn link_targets(&self) -> BTreeMap<VaultPath, Vec<Option<LinkTarget>>> {
        self.notes
            .values()
            .map(|n| {
                let targets = n
                    .links
                    .iter()
                    .map(|l| {
                        self.resolve_link(
                            &n.path,
                            &LinkRef {
                                kind: l.kind,
                                syntax: l.syntax,
                                target: l.target.clone(),
                            },
                        )
                    })
                    .collect();
                (n.path.clone(), targets)
            })
            .collect()
    }

    /// Checks that moving the file `from` to `to` kept every link (R-3.10.25): each one that
    /// resolved to `from` resolves to `to`, each one that pointed nowhere either still does or
    /// now points at `to` (a rename that repairs a dangling link, review answer Q1 of
    /// 2026-12-21), and every other one resolves as it did. A link the rewrite could not carry
    /// over (a reference-style link, a name the parse reads otherwise next to another link)
    /// makes it `invalid`, naming the note, and the caller undoes what was written. So does a
    /// link that pointed at another file and would point at the file at `to` (review answer Q3
    /// of 2026-12-21): `invalid` with a [`Refusal::LinkTakenOver`] naming the note and the link,
    /// reported only when no link was lost.
    fn check_links_kept(
        &self,
        before: &BTreeMap<VaultPath, Vec<Option<LinkTarget>>>,
        from: &VaultPath,
        to: &VaultPath,
    ) -> Result<(), ApiError> {
        let moved = |t: &Option<LinkTarget>| match t {
            Some(LinkTarget::File(p)) if p == from => Some(LinkTarget::File(to.clone())),
            other => other.clone(),
        };
        let at_to = Some(LinkTarget::File(to.clone()));
        let after = self.link_targets();
        let mut taken = None;
        for (note, targets) in before {
            let want: Vec<Option<LinkTarget>> = targets.iter().map(moved).collect();
            let Some(now) = after.get(note).filter(|now| now.len() == want.len()) else {
                return Err(Self::link_lost(note, from, to));
            };
            for (i, (w, n)) in want.iter().zip(now).enumerate() {
                if w == n || (w.is_none() && *n == at_to) {
                    continue;
                }
                if *n != at_to {
                    return Err(Self::link_lost(note, from, to));
                }
                // A link that pointed at another file and now points at `to`, as written.
                taken = taken.or_else(|| {
                    let link = self.notes.get(note).and_then(|n| n.links.get(i));
                    Some((note, link.map_or_else(String::new, |l| l.target.clone())))
                });
            }
        }
        match taken {
            Some((note, link)) => Err(ApiError::invalid(format!(
                "`{note}` links to `{link}`, which points at another file; moving the file to `{to}` would make that link point at it instead; change that link first, or choose another name"
            ))
            .with_refusal(Refusal::LinkTakenOver {
                note: note.as_str().to_owned(),
                link,
            })),
            None => Ok(()),
        }
    }

    /// The refusal for a link the rewrite could not carry over (R-3.10.25).
    fn link_lost(note: &VaultPath, from: &VaultPath, to: &VaultPath) -> ApiError {
        ApiError::invalid(format!(
            "`{note}` links to `{from}` in a way that can't be rewritten for `{to}`; change that link first, or choose another name"
        ))
    }

    /// Deletes a file that is not a note through history (R-3.10.25), so Undo restores it. Links
    /// to it are left as written (R-3.1.68).
    pub(crate) fn delete_other_file(
        &mut self,
        path: &VaultPath,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        self.require_other_file(path)?;
        self.delete_path(path, actor, result)
    }

    /// Adds a file to `folder` (`""`: the vault's root) as `actor` (R-3.10.26): under its own
    /// name made portable as an added file's is (R-3.1.59), never numbered and never reused, so
    /// a name a file or note in the folder has (letter case ignored) is refused and nothing is
    /// overwritten. Returns its path and its embed link.
    ///
    /// # Errors
    /// `invalid` for a hidden folder, (field `file_name`) for a name ending in `.md` in any
    /// letter case or one starting with `.`, (field `bytes`) for a file over
    /// [`MAX_ATTACHMENT_BYTES`]; `conflict` for a taken name; storage errors. Nothing is written
    /// then.
    pub fn add_file(
        &mut self,
        folder: &str,
        file_name: &str,
        bytes: &[u8],
        actor: &Actor,
    ) -> Result<AddedAttachment, ApiError> {
        let folder = folder_arg(folder)?;
        let name = file_name_in(folder.as_ref(), file_name);
        if is_note_name(file_name) || is_note_name(&name) {
            return Err(ApiError::invalid(format!(
                "`{file_name}` is a note: notes are made as notes, not added as files"
            ))
            .with_field("file_name"));
        }
        if name.starts_with('.') {
            return Err(ApiError::invalid(format!(
                "`{name}` starts with a dot, which would hide the file"
            ))
            .with_field("file_name"));
        }
        if bytes.len() > MAX_ATTACHMENT_BYTES {
            return Err(ApiError::invalid(format!(
                "the file is {} bytes; a file can be at most 32 MiB ({MAX_ATTACHMENT_BYTES} bytes)",
                bytes.len()
            ))
            .with_field("bytes"));
        }
        if let Some(f) = &folder {
            self.check_folder_spelling(f)?;
        }
        let path = in_folder(folder.as_ref(), &name)?;
        let taken = || ApiError::conflict(format!("`{path}` already exists"));
        if self
            .files
            .paths()
            .chain(self.notes.keys())
            .any(|p| p.case_key() == path.case_key())
        {
            return Err(taken());
        }
        match self
            .vault
            .write(&path, None, &NewContent::Bytes(bytes.to_vec()), actor)?
        {
            WriteOutcome::Written(_) => {
                self.files.insert(path.clone());
                Ok(AddedAttachment {
                    link: embed_link(&path),
                    path,
                })
            }
            // A file the session did not know of has the name: never overwritten.
            WriteOutcome::Unchanged { .. } | WriteOutcome::Conflict { .. } => {
                self.reread_files(std::slice::from_ref(&path));
                Err(taken())
            }
        }
    }
}
