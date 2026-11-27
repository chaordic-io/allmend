//! Notes and folders as the notes tree works with them (R-3.10.14 to R-3.10.17): the folder
//! listing, and creating, renaming, moving and deleting notes and folders, each file written
//! through history as the given actor (so every change can be undone), links rewritten as a
//! note rename rewrites them (R-3.1.49).

use std::collections::{BTreeMap, BTreeSet};

use super::api::{ApplyResult, FolderEntry, NoteSummary, Op};
use super::{ApiError, Session};
use crate::history::Actor;
use crate::ops::{self, FileChange, UNTITLED, free_path, portable_stem};
use crate::paths::VaultPath;
use crate::vault::{ContentHash, NewContent, WriteOutcome};

/// A folder as a request names it: `""` (or `/`) is the vault's root (`None`). A folder under a
/// hidden one (`.vault/`, any segment starting with `.`) is refused.
pub(crate) fn folder_arg(folder: &str) -> Result<Option<VaultPath>, ApiError> {
    let trimmed = folder.trim_matches('/');
    if trimmed.is_empty() {
        return Ok(None);
    }
    let path = VaultPath::new(trimmed)
        .map_err(|e| ApiError::invalid(format!("`{folder}` is not a portable folder: {e}")))?;
    if path.segments().any(|s| s.starts_with('.')) {
        return Err(ApiError::invalid(format!(
            "`{folder}` is a hidden folder; only folders outside hidden ones can be written"
        )));
    }
    Ok(Some(path))
}

/// `name` in `folder`.
fn in_folder(folder: Option<&VaultPath>, name: &str) -> Result<VaultPath, ApiError> {
    match folder {
        Some(f) => f.join(name),
        None => VaultPath::new(name),
    }
    .map_err(|e| ApiError::invalid(format!("`{name}` cannot name a file: {e}")))
}

/// Whether `path` is inside `folder`, ignoring letter case (as every "taken" check does).
fn is_under_folded(path: &VaultPath, folder: &VaultPath) -> bool {
    path.case_key()
        .strip_prefix(&folder.case_key())
        .is_some_and(|rest| rest.starts_with('/'))
}

/// Whether `path` is inside `folder`.
fn is_under(path: &VaultPath, folder: &VaultPath) -> bool {
    path.as_str()
        .strip_prefix(folder.as_str())
        .is_some_and(|rest| rest.starts_with('/'))
}

/// A note title or folder name as typed: one trimmed line.
fn one_line(name: &str, what: &str) -> Result<String, ApiError> {
    let name = name.trim();
    if name.contains(['\n', '\r']) {
        return Err(ApiError::invalid(format!("the {what} must be one line")));
    }
    Ok(name.to_owned())
}

/// The file stem a note titled `title` gets (R-3.10.15): unportable characters, `#`, `[` and
/// `]` become `-` (so `[[stem]]` links to it), `Untitled` when nothing is left.
pub(crate) fn note_stem(title: &str) -> String {
    portable_stem(&title.replace(['#', '[', ']'], "-")).unwrap_or_else(|| UNTITLED.to_owned())
}

impl Session {
    /// The notes tree's ops (R-3.10.15 to R-3.10.17); `false` for the others.
    pub(super) fn apply_file_op(
        &mut self,
        op: &Op,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<bool, ApiError> {
        match op {
            Op::CreateNote { folder, name } => self.create_note(folder, name, actor, result)?,
            Op::CreateFolder { path } => self.create_folder(path, actor, result)?,
            Op::RenameNote { path, to } => self.rename_note(path, to, actor, result)?,
            Op::MoveNote { path, folder } => self.move_note(path, folder, actor, result)?,
            Op::RenameFolder { from, to } => self.rename_folder(from, to, actor, result)?,
            Op::RenameNoteAs { path, name } => self.rename_note_as(path, name, actor, result)?,
            Op::RenameFolderAs { from, name } => {
                self.rename_folder_as(from, name, actor, result)?;
            }
            Op::DeleteNote { path } => self.delete_note(path, actor, result)?,
            Op::DeleteFolder { path } => self.delete_folder(path, actor, result)?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// The notes tree (R-3.10.14): every folder holding a note at any depth, parents before
    /// children in path order, the root (`""`) first, each with its direct subfolders
    /// (alphabetical) and its direct notes (by title). Without `root`, the views folder, the
    /// attachments folder and the projects folder are left out (they have their own places);
    /// with `root`, only that folder and what is under it.
    ///
    /// # Errors
    /// `invalid` for a root that is not a folder path.
    pub fn list_folders(&self, root: Option<&str>) -> Result<Vec<FolderEntry>, ApiError> {
        let root = match root {
            Some(r) => folder_arg(r)?,
            None => None,
        };
        let hidden: Vec<VaultPath> = if root.is_some() {
            Vec::new()
        } else {
            let config = self.vault.config();
            [
                VaultPath::new(&self.index.config().views_dir).ok(),
                Some(config.attachments.clone()),
                Some(config.projects.clone()),
            ]
            .into_iter()
            .flatten()
            .collect()
        };
        let shown = |p: &VaultPath| {
            root.as_ref().is_none_or(|r| is_under(p, r)) && !hidden.iter().any(|h| is_under(p, h))
        };
        let key = |f: Option<&VaultPath>| f.map_or_else(String::new, |f| f.as_str().to_owned());
        let mut folders: BTreeMap<String, (BTreeSet<String>, Vec<NoteSummary>)> = BTreeMap::new();
        folders.insert(key(root.as_ref()), Default::default());
        for n in self.index.notes() {
            if !shown(&n.path) {
                continue;
            }
            let parent = n.path.parent();
            folders
                .entry(key(parent.as_ref()))
                .or_default()
                .1
                .push(NoteSummary {
                    vault: self.id.clone(),
                    path: n.path.clone(),
                    title: n.title.clone(),
                });
            // Every folder up to the root holds this note.
            let mut child = parent;
            while let Some(c) = child {
                if root.as_ref() == Some(&c) {
                    break;
                }
                let up = c.parent();
                let entry = folders.entry(key(up.as_ref())).or_default();
                entry.0.insert(c.as_str().to_owned());
                folders.entry(c.as_str().to_owned()).or_default();
                child = up;
            }
        }
        let fold = crate::model::fold::fold;
        Ok(folders
            .into_iter()
            .map(|(path, (subs, mut notes))| {
                notes.sort_by(|a, b| {
                    fold(&a.title)
                        .cmp(&fold(&b.title))
                        .then_with(|| a.path.cmp(&b.path))
                });
                let mut subs: Vec<String> = subs.into_iter().collect();
                subs.sort_by(|a, b| fold(a).cmp(&fold(b)).then_with(|| a.cmp(b)));
                let name = match path.rsplit_once('/') {
                    Some((_, last)) => last.to_owned(),
                    None if path.is_empty() => self.vault.config().name.clone(),
                    None => path.clone(),
                };
                FolderEntry {
                    vault: self.id.clone(),
                    path,
                    name,
                    folders: subs,
                    notes,
                }
            })
            .collect())
    }

    /// Creates a note titled `name` in `folder` as `actor` (R-3.10.15): `<folder>/<stem>.md`
    /// holding `# <name>`, the stem made portable ([`note_stem`]), ` 2`, ` 3`, … when taken.
    pub(crate) fn create_note(
        &mut self,
        folder: &str,
        name: &str,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let folder = folder_arg(folder)?;
        let title = one_line(name, "note's title")?;
        let title = if title.is_empty() {
            UNTITLED.to_owned()
        } else {
            title
        };
        let stem = note_stem(&title);
        let applied = self.run(
            &|set, _| {
                let path = free_path(set, folder.as_ref(), &stem)?;
                Ok(ops::OpOutcome {
                    changes: vec![FileChange::Create {
                        path,
                        content: format!("# {title}\n"),
                    }],
                    ..ops::OpOutcome::default()
                })
            },
            actor,
            result,
        )?;
        result.created = created_path(&applied);
        Ok(())
    }

    /// Creates a folder as `actor` (R-3.10.15): an empty folder cannot be stored or synced, so
    /// it gets an `index.md` titled with its name (assumed 2026-11-27, not confirmed). Each
    /// segment is made portable as note names are. A folder that already holds a file is
    /// refused (`conflict`).
    pub(crate) fn create_folder(
        &mut self,
        path: &str,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let segments: Vec<String> = path
            .split('/')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| portable_stem(s).unwrap_or_else(|| UNTITLED.to_owned()))
            .collect();
        let Some(folder) = folder_arg(&segments.join("/"))? else {
            return Err(ApiError::invalid("a folder needs a name"));
        };
        let taken = self
            .listing()?
            .files
            .iter()
            .any(|f| is_under_folded(f, &folder) || f.case_key() == folder.case_key());
        if taken {
            return Err(ApiError::conflict(format!("`{folder}` already exists")));
        }
        let index = in_folder(Some(&folder), "index.md")?;
        let title = segments.last().cloned().unwrap_or_default();
        self.run(
            &|_, _| {
                Ok(ops::OpOutcome {
                    changes: vec![FileChange::Create {
                        path: index.clone(),
                        content: format!("# {title}\n"),
                    }],
                    ..ops::OpOutcome::default()
                })
            },
            actor,
            result,
        )?;
        result.created = Some(index);
        Ok(())
    }

    /// Renames or moves a note as `actor` (R-3.10.16): a project whose key the move would change
    /// gets its key written first ([`ops::keep_project_keys`]); links to it, and its own
    /// relative links when its folder changes, are rewritten (R-3.1.49), then the file is
    /// renamed. A
    /// rename that changes only letter case is not a clash with the note itself (R-3.1.3). If
    /// the file cannot be renamed, the link rewrites are undone.
    pub(crate) fn rename_note(
        &mut self,
        from: &VaultPath,
        to: &VaultPath,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        if from == to {
            return Ok(());
        }
        if !self.notes.contains_key(from) {
            return Err(ApiError::not_found(format!("no note `{from}`")));
        }
        ops::require_note_path(to)?;
        // Where storage folds case, a note moved into another spelling of a folder that exists
        // (`Work/` to `work/`) would land in that folder as it is spelt, so it is refused
        // (R-3.10.16); the files checked are the ones the session knows.
        if let Some(folder) = to.parent() {
            let known = self.notes.keys().chain(self.files.paths());
            self.vault.check_folder_case(&folder, known, None)?;
        }
        let clash = if from.case_key() == to.case_key() {
            // Only another note spelled exactly so (a case-sensitive filesystem) is a clash.
            self.notes.contains_key(to)
        } else {
            self.vault.fs().exists(to)?
        };
        if clash {
            return Err(ApiError::conflict(format!("`{to}` already exists")));
        }
        let start = result.changes.len();
        let moves = BTreeMap::from([(from.clone(), to.clone())]);
        let done = self
            .run(
                &|set, _| ops::keep_project_keys(set, &moves, None),
                actor,
                result,
            )
            .and_then(|_| {
                self.run(
                    &|set, _| ops::rename_note_links(set, from, to),
                    actor,
                    result,
                )
            })
            .and_then(|_| self.rename_file(from, to, actor, result));
        self.undo_on_error(done, start, actor, result)
    }

    /// Renames a note in its folder to `name` as typed (R-3.6.42): the file name made portable
    /// as [`note_stem`] makes a new note's, so a `/` or `:` in it never moves or refuses it; then
    /// its first `# ` heading, when that is its title, becomes `name` ([`ops::retitle_note`]),
    /// so the tree shows what was typed. If the heading cannot be written, the rename is undone.
    pub(crate) fn rename_note_as(
        &mut self,
        path: &VaultPath,
        name: &str,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let name = one_line(name, "note's name")?;
        let to = in_folder(path.parent().as_ref(), &format!("{}.md", note_stem(&name)))?;
        let start = result.changes.len();
        self.rename_note(path, &to, actor, result)?;
        let done = self
            .run(&|set, _| ops::retitle_note(set, &to, &name), actor, result)
            .map(|_| ());
        self.undo_on_error(done, start, actor, result)?;
        result.created = Some(to);
        Ok(())
    }

    /// Renames a folder in its parent to `name` as typed (R-3.6.42), made portable as
    /// [`Session::create_folder`] makes each segment.
    pub(crate) fn rename_folder_as(
        &mut self,
        from: &str,
        name: &str,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let Some(folder) = folder_arg(from)? else {
            return Err(ApiError::invalid("the vault's root cannot be renamed"));
        };
        let name = one_line(name, "folder's name")?;
        let stem = portable_stem(&name).unwrap_or_else(|| UNTITLED.to_owned());
        let to = in_folder(folder.parent().as_ref(), &stem)?;
        self.rename_folder(folder.as_str(), to.as_str(), actor, result)?;
        result.created = Some(to);
        Ok(())
    }

    /// On an error, undoes the changes recorded in `result` from `start` on, newest first, so a
    /// rename or move that fails part-way leaves the vault as it was; then returns the error.
    fn undo_on_error(
        &mut self,
        done: Result<(), ApiError>,
        start: usize,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let Err(error) = done else {
            return Ok(());
        };
        while result.changes.len() > start {
            let Some(id) = result.changes.pop() else {
                break;
            };
            result.files.pop();
            // A change that cannot be undone (the file moved on meanwhile) stays applied, and
            // stays listed so the caller can still undo it.
            match self.undo_change(&id, actor) {
                Ok(crate::vault::UndoOutcome::Undone(_) | crate::vault::UndoOutcome::Merged(_)) => {
                    self.reload()?;
                }
                Ok(crate::vault::UndoOutcome::MovedOn { .. }) | Err(_) => {
                    result.changes.push(id);
                    break;
                }
            }
        }
        result.change = result.changes.last().cloned();
        Err(error)
    }

    /// A file's current hash, which a whole-file write through history is checked against.
    fn file_hash(&self, path: &VaultPath) -> Result<ContentHash, ApiError> {
        self.vault
            .fs()
            .hash(path)?
            .ok_or_else(|| ApiError::not_found(format!("no file `{path}`")))
    }

    /// After a whole-file write through history: rereads `paths` and records the change; a
    /// `conflict` (in the caller's words) when the file changed under the write.
    fn finish_file_write(
        &mut self,
        paths: &[VaultPath],
        outcome: &WriteOutcome,
        result: &mut ApplyResult,
        conflict: impl FnOnce() -> String,
    ) -> Result<(), ApiError> {
        self.reread_files(paths);
        self.reread_written(paths);
        match outcome {
            WriteOutcome::Written(r) => {
                result.record(r);
                Ok(())
            }
            WriteOutcome::Unchanged { .. } => Ok(()),
            WriteOutcome::Conflict { .. } => Err(ApiError::conflict(conflict())),
        }
    }

    /// Moves the file `from` to `to` through history.
    fn rename_file(
        &mut self,
        from: &VaultPath,
        to: &VaultPath,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let hash = self.file_hash(from)?;
        let outcome = self.vault.rename(from, to, &hash, actor)?;
        self.finish_file_write(&[from.clone(), to.clone()], &outcome, result, || {
            format!("`{from}` or `{to}` changed while it was renamed; try again")
        })
    }

    /// Moves a note into `folder`, keeping its file name (R-3.10.16).
    pub(crate) fn move_note(
        &mut self,
        path: &VaultPath,
        folder: &str,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let folder = folder_arg(folder)?;
        let to = in_folder(folder.as_ref(), path.file_name())?;
        self.rename_note(path, &to, actor, result)
    }

    /// Renames or moves a folder with every file in it as `actor` (R-3.10.16): each project in
    /// it whose key the move would change gets its key written first
    /// ([`ops::keep_project_keys`]); the links to
    /// every file in it, and its notes' own relative links, are rewritten in one pass
    /// (R-3.1.49, R-3.1.59), then each file is moved, one history change per file. A target
    /// that differs only in letter case is the folder itself (R-3.1.3), and `invalid` on storage
    /// that folds case, where the folder would keep its spelling. If a file cannot be moved,
    /// what was written is undone.
    pub(crate) fn rename_folder(
        &mut self,
        from: &str,
        to: &str,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let (Some(from), Some(to)) = (folder_arg(from)?, folder_arg(to)?) else {
            return Err(ApiError::invalid("the vault's root cannot be renamed"));
        };
        if from == to {
            return Ok(());
        }
        if is_under_folded(&to, &from) {
            return Err(ApiError::invalid(format!(
                "`{from}` cannot be moved into itself"
            )));
        }
        let listing = self.listing()?.files;
        let case_only = to.case_key() == from.case_key();
        // Where storage folds case, a folder renamed only in letter case keeps its spelling, so
        // it is refused before anything is written (R-3.10.16).
        if case_only {
            let files = listing.iter().filter(|f| is_under(f, &from));
            self.vault.check_folder_case(&to, files, Some(&listing))?;
        }
        let (files, others): (Vec<VaultPath>, Vec<VaultPath>) =
            listing.into_iter().partition(|f| is_under(f, &from));
        if files.is_empty() {
            return Err(ApiError::not_found(format!("no folder `{from}`")));
        }
        // Only a case-only rename may land on the folder's own files (R-3.1.3); any other target
        // that holds a file, the folder's own parent included, is taken (R-3.10.16).
        let taken = |f: &VaultPath| is_under_folded(f, &to) || f.case_key() == to.case_key();
        if others.iter().any(taken) || (!case_only && files.iter().any(taken)) {
            return Err(ApiError::conflict(format!("`{to}` already exists")));
        }
        let move_of = |file: &VaultPath| -> Result<VaultPath, ApiError> {
            in_folder(Some(&to), &file.as_str()[from.as_str().len() + 1..])
        };
        let mut moves = BTreeMap::new();
        for file in files {
            let new = move_of(&file)?;
            moves.insert(file, new);
        }
        let (start, written) = (result.changes.len(), result.files.len());
        // A project in the folder keeps its key (R-3.10.16): written into its index.md first,
        // which may create that note, so what it created in the folder is moved too.
        let mut done = self
            .run(
                &|set, _| ops::keep_project_keys(set, &moves, Some((&from, &to))),
                actor,
                result,
            )
            .map(|_| ());
        if done.is_ok() {
            let created: Vec<VaultPath> = result.files[written..]
                .iter()
                .map(|w| w.path.clone())
                .filter(|p| is_under(p, &from) && !moves.contains_key(p))
                .collect();
            for file in created {
                match move_of(&file) {
                    Ok(new) => {
                        moves.insert(file, new);
                    }
                    Err(e) => {
                        done = Err(e);
                        break;
                    }
                }
            }
        }
        let table = self.files.clone();
        if done.is_ok() {
            done = self
                .run(
                    &|set, _| Ok(ops::move_links(set, &table, &moves)),
                    actor,
                    result,
                )
                .map(|_| ());
        }
        for (file, new) in &moves {
            if done.is_err() {
                break;
            }
            done = self.rename_file(file, new, actor, result);
        }
        self.undo_on_error(done, start, actor, result)
    }

    /// Deletes a file through history as `actor`, so undo restores it (R-3.10.17).
    fn delete_file(
        &mut self,
        path: &VaultPath,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let hash = self.file_hash(path)?;
        let outcome = self
            .vault
            .write(path, Some(&hash), &NewContent::Delete, actor)?;
        self.finish_file_write(std::slice::from_ref(path), &outcome, result, || {
            format!("`{path}` changed while it was deleted; try again")
        })
    }

    /// Deletes a note through history (R-3.10.17). Links to it are left as written.
    pub(crate) fn delete_note(
        &mut self,
        path: &VaultPath,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        if !self.notes.contains_key(path) {
            return Err(ApiError::not_found(format!("no note `{path}`")));
        }
        self.delete_file(path, actor, result)
    }

    /// Deletes a folder with every file in it through history, one change per file
    /// (R-3.10.17).
    pub(crate) fn delete_folder(
        &mut self,
        folder: &str,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let Some(folder) = folder_arg(folder)? else {
            return Err(ApiError::invalid("the vault's root cannot be deleted"));
        };
        let files: Vec<VaultPath> = self
            .listing()?
            .files
            .into_iter()
            .filter(|f| is_under(f, &folder))
            .collect();
        if files.is_empty() {
            return Err(ApiError::not_found(format!("no folder `{folder}`")));
        }
        for file in &files {
            self.delete_file(file, actor, result)?;
        }
        Ok(())
    }
}

/// The note an applied op created.
fn created_path(applied: &super::Applied) -> Option<VaultPath> {
    applied.outcome.changes.iter().find_map(|c| match c {
        FileChange::Create { path, .. } => Some(path.clone()),
        FileChange::Edit { .. } => None,
    })
}
