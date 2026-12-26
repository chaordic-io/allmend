// SPDX-License-Identifier: AGPL-3.0-or-later
//! Notes and folders as the notes tree works with them (R-3.10.14 to R-3.10.17): the folder
//! listing, and creating, renaming, moving and deleting notes and folders, each file written
//! through history as the given actor (so every change can be undone), links rewritten as a
//! note rename rewrites them (R-3.1.49).

use std::collections::{BTreeMap, BTreeSet};

use super::api::{ApplyResult, FileKind, FileSummary, FolderEntry, NoteSummary, Op};
use super::templates::BookmarkEdit;
use super::{ApiError, Session};
use crate::history::Actor;
use crate::ops::{self, FileChange, UNTITLED, free_path, portable_stem};
use crate::paths::VaultPath;
use crate::vault::{ContentHash, FolderCaseRename, NewContent, WriteOutcome};

/// A folder as a request names it: `""` (or `/`) is the vault's root (`None`). A folder under a
/// hidden one (`.allmend/`, any segment starting with `.`) is refused.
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

/// What [`Session::list_folders`] gathers for one folder.
#[derive(Default)]
struct Listed {
    folders: BTreeSet<String>,
    notes: Vec<NoteSummary>,
    files: Vec<FileSummary>,
}

/// The image extensions R-3.6.36 shows inline, lower case.
const IMAGE_EXTENSIONS: [&str; 11] = [
    "png", "jpg", "jpeg", "gif", "webp", "svg", "avif", "bmp", "ico", "heic", "heif",
];

/// A file's kind by its extension, ASCII case ignored (R-3.10.14).
pub(crate) fn file_kind(path: &VaultPath) -> FileKind {
    let name = path.file_name();
    let ext = match name.rfind('.') {
        Some(i) if i > 0 => name[i + 1..].to_ascii_lowercase(),
        _ => return FileKind::Other,
    };
    if ext == "pdf" {
        FileKind::Pdf
    } else if IMAGE_EXTENSIONS.contains(&ext.as_str()) {
        FileKind::Image
    } else {
        FileKind::Other
    }
}

/// `name` in `folder`.
pub(super) fn in_folder(folder: Option<&VaultPath>, name: &str) -> Result<VaultPath, ApiError> {
    match folder {
        Some(f) => f.join(name),
        None => VaultPath::new(name),
    }
    .map_err(|e| ApiError::invalid(format!("`{name}` cannot name a file: {e}")))
}

/// Whether `path` is inside `folder`, ignoring letter case (as every "taken" check does).
pub(super) fn is_under_folded(path: &VaultPath, folder: &VaultPath) -> bool {
    path.case_key()
        .strip_prefix(&folder.case_key())
        .is_some_and(|rest| rest.starts_with('/'))
}

/// Whether `path` is `folder` or inside it, ignoring letter case.
pub(super) fn is_in_folded(path: &VaultPath, folder: &VaultPath) -> bool {
    path.case_key() == folder.case_key() || is_under_folded(path, folder)
}

/// Whether `path` is inside `folder`.
pub(super) fn is_under(path: &VaultPath, folder: &VaultPath) -> bool {
    path.as_str()
        .strip_prefix(folder.as_str())
        .is_some_and(|rest| rest.starts_with('/'))
}

/// A note title or folder name as typed: one trimmed line.
pub(super) fn one_line(name: &str, what: &str) -> Result<String, ApiError> {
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
    /// The notes tree's ops (R-3.10.15 to R-3.10.17, R-3.10.25), and its projects (R-3.3.58, R-3.10.22);
    /// `false` for the others.
    pub(super) fn apply_file_op(
        &mut self,
        op: &Op,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<bool, ApiError> {
        match op {
            Op::CreateNote {
                folder,
                name,
                template,
            } => self.create_note(folder, name, template.as_ref(), actor, result)?,
            Op::AddTasksFromTemplate { template, target } => {
                self.add_tasks_from_template(template, target, actor, result)?;
            }
            Op::SetDailyTemplate { template } => {
                self.set_daily_template(template.as_ref(), actor, result)?;
            }
            Op::SetHistoryDays { days } => self.set_history_days(*days, actor, result)?,
            Op::AddStarterTemplates { locale } => {
                self.add_starter_templates(locale, actor, result)?;
            }
            Op::Bookmark { target } => self.bookmark(target, actor, result)?,
            Op::Unbookmark { line, link } => {
                self.edit_bookmark(*line, link, BookmarkEdit::Remove, actor, result)?;
            }
            Op::MoveBookmark { line, link, before } => {
                let to = BookmarkEdit::MoveBefore(*before);
                self.edit_bookmark(*line, link, to, actor, result)?;
            }
            Op::OpenDailyNote { date } => self.open_daily_note(*date, actor, result)?,
            Op::CreateView { name, query } => self.create_view(name, query, actor, result)?,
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
            Op::RenameFile { path, name } => self.rename_other_file(path, name, actor, result)?,
            Op::MoveFile { path, folder } => self.move_other_file(path, folder, actor, result)?,
            Op::DeleteFile { path } => self.delete_other_file(path, actor, result)?,
            Op::CreateProject { name, folder, key } => {
                self.create_project_named(name, folder, key.as_deref(), actor, result)?;
            }
            Op::MarkProject { folder } => self.mark_project(folder, actor, result)?,
            Op::UnmarkProject { folder } => self.unmark_project(folder, actor, result)?,
            Op::SetProjectStatus {
                folder,
                status,
                complete_open,
            } => self.set_project_status(folder, *status, *complete_open, actor, result)?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// The notes tree (R-3.10.14): every folder holding a note or another file at any depth and
    /// every empty folder (one holding no file at any depth, R-3.10.15), parents before children
    /// in path order, the root (`""`) first, each with its direct subfolders (alphabetical), its
    /// direct notes (by file name, as the tree shows them, R-3.6.41) and its direct files that are
    /// not notes (by file name, with kind and size, R-3.1.68). Without `root`, the views folder
    /// and the attachments folder are left out (they have their own places); project folders are
    /// shown like any folder, with their notes (product owner, 2026-11-27: "Project folders
    /// should be first class notes in our new notes navigation tab."). With `root`, only that
    /// folder and what is under it. Hidden folders and files (`.allmend/`, any segment
    /// starting with `.`) are never listed.
    ///
    /// # Errors
    /// `invalid` for a root that is not a folder path; `io` when the storage cannot list its
    /// folders or give a file's size.
    pub fn list_folders(&self, root: Option<&str>) -> Result<Vec<FolderEntry>, ApiError> {
        let root = match root {
            Some(r) => folder_arg(r)?,
            None => None,
        };
        let hidden: Vec<VaultPath> = if root.is_some() {
            Vec::new()
        } else {
            self.reserved_folders()
                .into_iter()
                .map(|(f, _)| f)
                .collect()
        };
        let shown = |p: &VaultPath| {
            root.as_ref().is_none_or(|r| is_under(p, r))
                && !hidden.iter().any(|h| is_in_folded(p, h))
                && !p.segments().any(|s| s.starts_with('.'))
        };
        let key = |f: Option<&VaultPath>| f.map_or_else(String::new, |f| f.as_str().to_owned());
        let mut folders: BTreeMap<String, Listed> = BTreeMap::new();
        folders.insert(key(root.as_ref()), Listed::default());
        // Every folder from `child` up to the root (or `root`) is in the tree, in its parent.
        let add_folders = |folders: &mut BTreeMap<String, Listed>, mut child: Option<VaultPath>| {
            while let Some(c) = child {
                if root.as_ref() == Some(&c) {
                    break;
                }
                let up = c.parent();
                let entry = folders.entry(key(up.as_ref())).or_default();
                entry.folders.insert(c.as_str().to_owned());
                folders.entry(c.as_str().to_owned()).or_default();
                child = up;
            }
        };
        for n in self.index.notes() {
            if !shown(&n.path) {
                continue;
            }
            let parent = n.path.parent();
            folders
                .entry(key(parent.as_ref()))
                .or_default()
                .notes
                .push(NoteSummary {
                    vault: self.id.clone(),
                    path: n.path.clone(),
                    title: n.title.clone(),
                });
            add_folders(&mut folders, parent);
        }
        for path in self.files.paths() {
            if !shown(path) {
                continue;
            }
            // Gone since it was listed: left out, as `list_attachments` leaves it out.
            let Some(size) = self.vault.fs().len(path)? else {
                continue;
            };
            let parent = path.parent();
            folders
                .entry(key(parent.as_ref()))
                .or_default()
                .files
                .push(FileSummary {
                    path: path.clone(),
                    name: path.file_name().to_owned(),
                    kind: file_kind(path),
                    size,
                });
            add_folders(&mut folders, parent);
        }
        for empty in self.vault.fs().shown_empty_folders()? {
            if shown(&empty) {
                add_folders(&mut folders, Some(empty));
            }
        }
        Ok(folders
            .into_iter()
            .map(|(path, listed)| self.folder_entry(path, listed))
            .collect())
    }

    /// One folder of [`Session::list_folders`], its contents sorted as the tree shows them.
    fn folder_entry(&self, path: String, listed: Listed) -> FolderEntry {
        let fold = crate::model::fold::fold;
        let Listed {
            folders: subs,
            mut notes,
            mut files,
        } = listed;
        // By file name without `.md`, as the tree shows them (R-3.6.41), so a name comes before
        // its longer variants ("Plan" before "Plan 2").
        notes.sort_by(|a, b| {
            fold(a.path.file_stem())
                .cmp(&fold(b.path.file_stem()))
                .then_with(|| a.path.cmp(&b.path))
        });
        files.sort_by(|a, b| {
            fold(&a.name)
                .cmp(&fold(&b.name))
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
            files,
        }
    }

    /// Creates a note titled `name` in `folder` as `actor` (R-3.10.15): `<folder>/<stem>.md`
    /// holding `# <name>`, or `template`'s expansion titled `name` (R-3.10.39), the stem made
    /// portable ([`note_stem`]), ` 2`, ` 3`, … when taken.
    pub(crate) fn create_note(
        &mut self,
        folder: &str,
        name: &str,
        template: Option<&VaultPath>,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        self.create_note_with(
            folder,
            name,
            |s, title| match template {
                Some(t) => s.note_from_template(t, title),
                None => Ok(format!("# {title}\n")),
            },
            actor,
            result,
        )
    }

    /// Creates a note titled `name` in `folder` holding `content(title)` as `actor`, named and
    /// numbered as `create_note` names a note (R-3.10.15), in one change; `created` is its path.
    pub(crate) fn create_note_with(
        &mut self,
        folder: &str,
        name: &str,
        content: impl FnOnce(&Self, &str) -> Result<String, ApiError>,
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
        if let Some(folder) = &folder {
            self.check_folder_spelling(folder)?;
        }
        let content = content(self, &title)?;
        let applied = self.run(
            &|set, _| {
                let path = free_path(set, folder.as_ref(), &stem)?;
                Ok(ops::OpOutcome {
                    changes: vec![FileChange::Create {
                        path,
                        content: content.clone(),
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

    /// Opens the daily note for `date` (today when absent) as `actor` (R-3.3.98): its path under
    /// the `daily_note` pattern (R-3.1.74) in `created`; written with
    /// [`Session::daily_note_text`] (the daily template, R-3.3.98) only when no note has that
    /// path, letter case ignored (then an existing note's own spelling is returned and nothing is
    /// written).
    pub(crate) fn open_daily_note(
        &mut self,
        date: Option<jiff::civil::Date>,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let date = date.unwrap_or_else(|| self.today());
        let path = self
            .vault
            .config()
            .daily_note_path(date)
            .map_err(|e| ApiError {
                field: Some("daily_note"),
                ..ApiError::invalid(e.to_string())
            })?;
        if let Some(found) = self.notes.keys().find(|p| p.case_key() == path.case_key()) {
            result.created = Some(found.clone());
            return Ok(());
        }
        if let Some(folder) = path.parent() {
            self.check_folder_spelling(&folder)?;
        }
        let daily_note_text = self.daily_note_text(date);
        // The day's note can arrive (sync, another tool) after the check above; the write then
        // finds it in the set it reads, after the retry's reload, and returns it (R-3.3.98).
        let existing: std::cell::RefCell<Option<VaultPath>> = std::cell::RefCell::new(None);
        self.run(
            &|set, _| {
                if let Some(found) = set
                    .notes()
                    .iter()
                    .find(|n| n.path.case_key() == path.case_key())
                {
                    *existing.borrow_mut() = Some(found.path.clone());
                    return Ok(ops::OpOutcome::default());
                }
                *existing.borrow_mut() = None;
                Ok(ops::OpOutcome {
                    changes: vec![FileChange::Create {
                        path: path.clone(),
                        content: daily_note_text.clone(),
                    }],
                    ..ops::OpOutcome::default()
                })
            },
            actor,
            result,
        )?;
        result.created = Some(existing.into_inner().unwrap_or(path));
        Ok(())
    }

    /// Refuses writing into `folder` where the storage folds case (macOS, Windows) and it, or a
    /// folder above it, is another spelling of a folder holding files (`work/x` while
    /// `Work/a.md` exists): what is written would land in `Work/`, so the session, the index
    /// and history would track a path the disk does not have (R-3.10.16).
    ///
    /// # Errors
    /// `invalid` ([`crate::vault::VaultError::FolderCaseOnly`]); storage errors.
    pub(super) fn check_folder_spelling(&self, folder: &VaultPath) -> Result<(), ApiError> {
        let mut at = Some(folder.clone());
        while let Some(f) = at {
            let known = self.notes.keys().chain(self.files.paths());
            self.vault.check_folder_case(&f, known, None)?;
            at = f.parent();
        }
        Ok(())
    }

    /// Creates an empty folder (R-3.10.15; product owner, 2026-11-27): a real folder with no
    /// file in it, which the tree shows and which syncs once it holds a file. Each segment is
    /// made portable as note names are. A folder that exists (holding a file, or empty; letter
    /// case ignored) is refused (`conflict`). No file is written, so there is no history change
    /// and nothing to undo; `created` is the folder.
    pub(crate) fn create_folder(
        &mut self,
        path: &str,
        _actor: &Actor,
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
        let taken =
            |f: &VaultPath| is_under_folded(f, &folder) || f.case_key() == folder.case_key();
        let empties = self.vault.fs().empty_folders()?;
        if self.listing()?.files.iter().any(taken) || empties.iter().any(taken) {
            return Err(ApiError::conflict(format!("`{folder}` already exists")));
        }
        // Where storage folds case, the folder would land in another spelling of a parent that
        // holds files (`Work/` for `work/x`), so that is refused as a note moved there is.
        if let Some(parent) = folder.parent() {
            self.check_folder_spelling(&parent)?;
        }
        self.create_folder_as_spelt(&folder, &empties)?;
        result.created = Some(folder);
        Ok(())
    }

    /// Makes `folder`. Where one of its parents is another spelling of one of the empty folders
    /// `empties` (`Work/` for `work/x`), storage that folds case makes it in that folder as it
    /// is spelt, which no file there shows beforehand; then what was made is removed again and
    /// refused, as a note moved there is (R-3.10.16).
    ///
    /// # Errors
    /// `invalid` ([`crate::vault::VaultError::FolderCaseOnly`]); storage errors.
    fn create_folder_as_spelt(
        &self,
        folder: &VaultPath,
        empties: &[VaultPath],
    ) -> Result<(), ApiError> {
        let fs = self.vault.fs();
        fs.create_folder(folder)?;
        let Some(spelt) = spelt_otherwise(folder, empties) else {
            return Ok(());
        };
        if fs.empty_folders()?.contains(folder) {
            return Ok(());
        }
        self.remove_made(folder, spelt)?;
        let to = folder
            .segments()
            .take(spelt.segments().count())
            .collect::<Vec<_>>()
            .join("/");
        Err(crate::vault::VaultError::FolderCaseOnly {
            from: spelt.clone(),
            to: VaultPath::new(&to).map_err(|e| ApiError::invalid(e.to_string()))?,
        }
        .into())
    }

    /// Removes `folder` and its parents below `kept`, which [`Self::create_folder_as_spelt`]
    /// made; one that holds something is left as it is.
    fn remove_made(&self, folder: &VaultPath, kept: &VaultPath) -> Result<(), ApiError> {
        let depth = kept.segments().count();
        let mut next = Some(folder.clone());
        while let Some(f) = next.filter(|f| f.segments().count() > depth) {
            if !removed(self.vault.fs().remove_folder(&f))? {
                break;
            }
            next = f.parent();
        }
        Ok(())
    }

    /// The empty folders at or under `folder` (R-3.10.15), deepest first.
    fn empty_folders_in(&self, folder: &VaultPath) -> Result<Vec<VaultPath>, ApiError> {
        Ok(self.empty_folders_split(folder)?.0)
    }

    /// Removes the empty folders `empties` (deepest first); one already gone, or one that still
    /// holds something (a file the listing skips), is left as it is.
    fn remove_folders(&self, empties: &[VaultPath]) -> Result<(), ApiError> {
        for e in empties {
            removed(self.vault.fs().remove_folder(e))?;
        }
        Ok(())
    }

    /// Removes the empty folders `empties` (deepest first), then `folder` and, with
    /// `parents`, every parent of it that holds nothing now (R-3.3.5: a folder the vault empties
    /// is removed). A folder already gone, or one that still holds something (a file the
    /// listing skips), is left as it is.
    fn remove_emptied(
        &self,
        empties: &[VaultPath],
        folder: &VaultPath,
        parents: bool,
    ) -> Result<(), ApiError> {
        let fs = self.vault.fs();
        self.remove_folders(empties)?;
        let mut next = Some(folder.clone());
        while let Some(f) = next {
            if !removed(fs.remove_folder(&f))? || !parents {
                break;
            }
            next = f.parent();
        }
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
            .and_then(|_| self.rename_path(from, to, actor, result));
        self.undo_on_error(done, start, actor, result)
    }

    /// Renames a note in its folder to `name` as typed (R-3.6.42): the file name made portable
    /// as [`note_stem`] makes a new note's, so a `/` or `:` in it never moves or refuses it. Only
    /// the file name changes; the note's heading, and so its title, stays as written
    /// (docs/decisions/2026-11-27-file-names-and-headings-change-independently.md).
    pub(crate) fn rename_note_as(
        &mut self,
        path: &VaultPath,
        name: &str,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let name = one_line(name, "note's name")?;
        let to = in_folder(path.parent().as_ref(), &format!("{}.md", note_stem(&name)))?;
        self.rename_note(path, &to, actor, result)?;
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

    /// The views and the attachments folders, each with how an error names it: folders whose
    /// notes and files have their own meaning (R-3.10.22), hidden from the notes tree, never a
    /// project, and never moved or deleted as a whole. Compared ignoring letter case
    /// ([`is_in_folded`]), as every clash is (R-3.1.3).
    pub(super) fn reserved_folders(&self) -> Vec<(VaultPath, &'static str)> {
        let views = VaultPath::new(self.index.config().views_dir.trim_end_matches('/')).ok();
        views
            .map(|v| (v, "the views folder"))
            .into_iter()
            .chain([(
                self.vault.config().attachments.clone(),
                "the attachments folder (`attachments` in the vault's config.toml)",
            )])
            .collect()
    }

    /// On an error, undoes the changes recorded in `result` from `start` on, newest first, so a
    /// rename or move that fails part-way leaves the vault as it was; then returns the error.
    pub(super) fn undo_on_error(
        &mut self,
        done: Result<(), ApiError>,
        start: usize,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let Err(error) = done else {
            return Ok(());
        };
        let mut undone = false;
        while result.changes.len() > start {
            let Some(id) = result.changes.pop() else {
                break;
            };
            result.files.pop();
            // A change that cannot be undone (the file moved on meanwhile) stays applied, and
            // stays listed so the caller can still undo it.
            match self.undo_change(&id, actor) {
                Ok(crate::vault::UndoOutcome::Undone(_) | crate::vault::UndoOutcome::Merged(_)) => {
                    undone = true;
                }
                Ok(crate::vault::UndoOutcome::MovedOn { .. }) | Err(_) => {
                    result.changes.push(id);
                    break;
                }
            }
        }
        // Each undo re-reads the files it touched; one re-read of the vault at the end, not one
        // per undone change, catches whatever else they moved (a large folder's failed delete
        // would otherwise read every note once per file put back).
        if undone {
            self.reload()?;
        }
        result.change = result.changes.last().cloned();
        Err(error)
    }

    /// A file's current hash, which a whole-file write through history is checked against.
    pub(super) fn file_hash(&self, path: &VaultPath) -> Result<ContentHash, ApiError> {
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
    pub(super) fn rename_path(
        &mut self,
        from: &VaultPath,
        to: &VaultPath,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let hash = self.file_hash(from)?;
        let outcome = self.vault.rename(from, to, &hash, actor)?;
        self.finish_rename(from, to, &outcome, result)
    }

    /// [`Session::finish_file_write`] for a rename. Once renamed, `from` is dropped rather than
    /// read again: where the storage folds case, a case-only rename's old spelling still reads
    /// as the file, which would then be known under both names.
    fn finish_rename(
        &mut self,
        from: &VaultPath,
        to: &VaultPath,
        outcome: &WriteOutcome,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let paths = if matches!(outcome, WriteOutcome::Written(_)) && from != to {
            self.index.bulk(|ix| ix.remove(from));
            self.notes.remove(from);
            self.stamps.remove(from);
            self.files.remove(from);
            self.left.marked.remove(from);
            self.left.copies.remove(from);
            // The reread below takes in only `to`; the search index lets go of `from` here.
            #[cfg(not(target_arch = "wasm32"))]
            self.search_changed(std::slice::from_ref(from));
            // `from`'s conflict copies are the only versions now (R-3.1.86).
            let mut paths = vec![to.clone()];
            if from.is_markdown() {
                paths.extend(super::reread::copy_candidates(
                    &self.vault,
                    &self.notes,
                    &self.left,
                    from,
                ));
            }
            paths
        } else {
            vec![from.clone(), to.clone()]
        };
        self.finish_file_write(&paths, outcome, result, || {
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
    /// that differs only in letter case is the folder itself (R-3.1.3); on storage that folds
    /// case, where the folder keeps its spelling while it holds a file, its files are moved out
    /// to temporary names and back under the new spelling. If a file cannot be moved, what was
    /// written is undone.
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
        // Where storage folds case, a folder renamed only in letter case keeps its spelling
        // while it holds a file, so its files are moved out and back in one step of the vault
        // (R-3.10.16).
        let folds = case_only && {
            let files = listing.iter().filter(|f| is_under(f, &from));
            self.vault.folds_folder_case(&to, files, Some(&listing))?
        };
        let (files, others): (Vec<VaultPath>, Vec<VaultPath>) =
            listing.into_iter().partition(|f| is_under(f, &from));
        // The empty folders in it move too (R-3.10.15), deepest first.
        let (empties, other_empties) = self.empty_folders_split(&from)?;
        if files.is_empty() && empties.is_empty() {
            return Err(ApiError::not_found(format!("no folder `{from}`")));
        }
        // Only a case-only rename may land on the folder's own files (R-3.1.3); any other target
        // that holds a file, or is an empty folder, the folder's own parent included, is taken
        // (R-3.10.16).
        let taken = |f: &VaultPath| is_under_folded(f, &to) || f.case_key() == to.case_key();
        let own_taken = files.iter().any(taken) || empties.iter().any(taken);
        if others.iter().any(taken) || other_empties.iter().any(taken) || (!case_only && own_taken)
        {
            return Err(ApiError::conflict(format!("`{to}` already exists")));
        }
        // A target in another spelling of an empty folder is made first, so that storage that
        // folds case refuses it before anything is written (R-3.10.16).
        let all_empties: Vec<VaultPath> = empties.iter().chain(&other_empties).cloned().collect();
        let probed = !case_only && spelt_otherwise(&to, &all_empties).is_some();
        if probed {
            self.create_folder_as_spelt(&to, &all_empties)?;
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
        if done.is_ok() && folds {
            done = self.rename_folder_case_only(&from, &to, &moves, &empties, actor, result);
        } else if done.is_ok() {
            done = self.move_folder_files(&from, &to, &moves, &empties, actor, result);
        }
        let done = self.undo_on_error(done, start, actor, result);
        if done.is_err() && probed {
            // The target made first goes again once what was moved is back; the rename's error
            // is the one reported.
            if let Some(kept) = spelt_otherwise(&to, &all_empties) {
                let _ = self.remove_made(&to, kept);
            }
        }
        done
    }

    /// Moves a folder's files (`moves`) one by one, then its empty folders `empties`, from
    /// `from` to `to` ([`Self::rename_folder`]).
    fn move_folder_files(
        &mut self,
        from: &VaultPath,
        to: &VaultPath,
        moves: &BTreeMap<VaultPath, VaultPath>,
        empties: &[VaultPath],
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        for (file, new) in moves {
            self.rename_path(file, new, actor, result)?;
        }
        if empties.is_empty() {
            return Ok(());
        }
        self.move_empty_folders(empties, from, to)
    }

    /// The empty folders at or under `folder` (deepest first), and every other empty folder.
    fn empty_folders_split(
        &self,
        folder: &VaultPath,
    ) -> Result<(Vec<VaultPath>, Vec<VaultPath>), ApiError> {
        let (mut inside, others): (Vec<VaultPath>, Vec<VaultPath>) = self
            .vault
            .fs()
            .empty_folders()?
            .into_iter()
            .partition(|f| f == folder || is_under(f, folder));
        inside.sort_by_key(|f| std::cmp::Reverse(f.segments().count()));
        Ok((inside, others))
    }

    /// Moves the empty folders `empties` of `from` (deepest first) under `to` (R-3.10.16): the
    /// old ones go first, then the new ones are made, since where storage folds case `from` and
    /// `to` may be one folder.
    fn move_empty_folders(
        &self,
        empties: &[VaultPath],
        from: &VaultPath,
        to: &VaultPath,
    ) -> Result<(), ApiError> {
        self.remove_emptied(empties, from, true)?;
        self.make_empty_folders(empties, from, to)
    }

    /// Makes the empty folders `empties` of `from` under `to` (`from` itself to put them back).
    fn make_empty_folders(
        &self,
        empties: &[VaultPath],
        from: &VaultPath,
        to: &VaultPath,
    ) -> Result<(), ApiError> {
        for e in empties {
            let new = if e == from {
                to.clone()
            } else {
                in_folder(Some(to), &e.as_str()[from.as_str().len() + 1..])?
            };
            self.vault.fs().create_folder(&new)?;
        }
        Ok(())
    }

    /// Moves a folder's files to their paths under its new spelling where the storage folds
    /// case ([`crate::vault::Vault::rename_folder_case_only`], R-3.10.16), one history change
    /// per file, and its empty folders `empties` with them. There an empty folder in it keeps
    /// the folder's spelling as a file does, so they go first and are made again under the new
    /// spelling after (under the old one where the rename failed, whose error is reported).
    fn rename_folder_case_only(
        &mut self,
        from: &VaultPath,
        to: &VaultPath,
        moves: &BTreeMap<VaultPath, VaultPath>,
        empties: &[VaultPath],
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let mut done = self.remove_folders(empties);
        if done.is_ok() {
            done = self.rename_folder_files_case_only(from, to, moves, actor, result);
        }
        let back = if done.is_ok() { to } else { from };
        let made = self.make_empty_folders(empties, from, back);
        done.and(made)
    }

    /// [`Self::rename_folder_case_only`] for the files.
    fn rename_folder_files_case_only(
        &mut self,
        from: &VaultPath,
        to: &VaultPath,
        moves: &BTreeMap<VaultPath, VaultPath>,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let mut files = Vec::with_capacity(moves.len());
        for (file, new) in moves {
            files.push((file.clone(), new.clone(), self.file_hash(file)?));
        }
        match self
            .vault
            .rename_folder_case_only(from, to, &files, actor)?
        {
            FolderCaseRename::Renamed(records) => {
                for ((file, new, _), record) in files.iter().zip(records) {
                    self.finish_rename(file, new, &WriteOutcome::Written(record), result)?;
                }
                Ok(())
            }
            FolderCaseRename::Conflict(file) => Err(ApiError::conflict(format!(
                "`{file}` changed while `{from}` was renamed; try again"
            ))),
        }
    }

    /// Deletes a file through history as `actor`, so undo restores it (R-3.10.17).
    pub(super) fn delete_path(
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
        self.delete_path(path, actor, result)
    }

    /// Deletes a folder with every file in it through history, one change per file
    /// (R-3.10.17). A delete that fails part-way (a file that changed meanwhile, a storage
    /// error) undoes the files it deleted, so it changes nothing (R-3.3.125; assumed
    /// 2026-12-08, not confirmed).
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
        let empties = self.empty_folders_in(&folder)?;
        if files.is_empty() && empties.is_empty() {
            return Err(ApiError::not_found(format!("no folder `{folder}`")));
        }
        let start = result.changes.len();
        let done = files
            .iter()
            .try_for_each(|file| self.delete_path(file, actor, result))
            .and_then(|()| self.remove_emptied(&empties, &folder, false));
        self.undo_on_error(done, start, actor, result)?;
        // Deleting a folder never takes the folder that held it away (R-3.10.17): the storage
        // removes every folder the last file's delete empties (R-3.3.5), so the parent is made
        // again where that happened. Storage that keeps files only has no empty one to keep.
        if let Some(parent) = folder.parent() {
            match self.vault.fs().create_folder(&parent) {
                Ok(()) | Err(crate::vault::FsError::NoEmptyFolders(_)) => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }
}

/// The deepest of the empty folders `empties` that is a parent of `folder` spelt otherwise
/// (`Work` for `work/x`).
fn spelt_otherwise<'a>(folder: &VaultPath, empties: &'a [VaultPath]) -> Option<&'a VaultPath> {
    let mut up = folder.parent();
    while let Some(parent) = up {
        let key = parent.case_key();
        if let Some(e) = empties
            .iter()
            .find(|e| e.case_key() == key && **e != parent)
        {
            return Some(e);
        }
        up = parent.parent();
    }
    None
}

/// Whether a folder removal left the folder gone (it was removed, or was not there); `false`
/// when it still holds something (a file the listing skips), which is left as it is.
fn removed(r: Result<(), crate::vault::FsError>) -> Result<bool, ApiError> {
    match r {
        Ok(()) | Err(crate::vault::FsError::NotFound(_)) => Ok(true),
        Err(crate::vault::FsError::Io {
            kind: std::io::ErrorKind::DirectoryNotEmpty,
            ..
        }) => Ok(false),
        Err(e) => Err(ApiError::from(e)),
    }
}

/// The note an applied op created.
pub(super) fn created_path(applied: &super::Applied) -> Option<VaultPath> {
    applied.outcome.changes.iter().find_map(|c| match c {
        FileChange::Create { path, .. } => Some(path.clone()),
        FileChange::Edit { .. } => None,
    })
}
