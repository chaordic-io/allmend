// SPDX-License-Identifier: AGPL-3.0-or-later
//! What file sync tools and git leave in a vault, as the app's conflict card and notice show it
//! (docs/proposals/bring-your-own-sync.md; R-3.1.86, R-3.1.87, R-3.3.118, R-3.6.141, R-3.6.142):
//! conflict copies and notes with git's markers, resolved by Merge, Keep this or Keep the
//! other; the one-time notice about the tools the vault is in; and `lint`, which reports them
//! for the CLI and MCP.

use serde::{Deserialize, Serialize};

use super::api::{
    ApplyResult, ResolveSyncConflict, SyncConflict, SyncConflictChoice, SyncConflictSource,
    SyncNotice,
};
use super::{ApiError, Session};
use crate::format::ParsedNote;
use crate::history::Actor;
use crate::lint::{self, Diagnostic};
use crate::merge::{MergeContext, MergeResult, SideInfo, merge_without_base, merge3};
use crate::ops::NoteSet;
use crate::paths::VaultPath;
use crate::sync_tools::markers::{MarkerConflict, read_markers};
use crate::sync_tools::{CopyOf, SyncTool, conflict_copies, copy_of, signs};
use crate::vault::{ContentHash, NewContent, WriteOutcome};

/// What each device has dismissed of the notice, in `.allmend/local/` (R-3.6.141). Keyed by
/// device: where a tool syncs `.allmend/local` itself, every computer reads this file.
const NOTICE_SEEN: &str = concat!(vault_dir!(), "/local/sync-notice.json");

/// What one device dismissed: the tools it was told about, and whether it was told that
/// another computer's state is in the folder.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct Seen {
    #[serde(default)]
    tools: Vec<SyncTool>,
    #[serde(default)]
    foreign: bool,
    /// Whether it was told that git tracks `.allmend/local` (R-3.3.122); false again once a
    /// dismissal finds git no longer does, so a later tracking is told anew.
    #[serde(default)]
    git_tracked: bool,
}

/// The device a notice is dismissed for when the storage has none (it never shows then).
const NO_DEVICE: &str = "-";

fn seen_path() -> VaultPath {
    VaultPath::new(NOTICE_SEEN).unwrap_or_else(|_| unreachable!())
}

impl SyncConflict {
    /// What differs between the two versions, line by line, as "Compare with current" compares
    /// (R-3.10.41): `removed` is only in this note, `added` only in the other version. For the
    /// app's conflict card (R-3.6.142).
    #[must_use]
    pub fn differences(&self) -> Vec<super::api::DiffLine> {
        super::versions::line_diff(&self.this_text, &self.other_text)
    }
}

/// The outcome of deleting a conflict copy after the side chosen was written (`wrote`: this
/// resolution recorded a change). When the copy changed in between (the sync tool or a sync
/// round rewrote it), the write stands and can be undone (R-3.6.142, R-3.6.24): the copy stays,
/// and is listed again against what the file now holds.
pub(super) fn copy_removed(removed: Result<(), ApiError>, wrote: bool) -> Result<(), ApiError> {
    match removed {
        Err(e) if e.code == "conflict" && wrote => Ok(()),
        other => other,
    }
}

impl Session {
    /// What `copy` is a conflict copy of for certain, as the storage holds it now ([`copy_of`]
    /// with the tools the vault is in and the computers known to share it): a possible copy is
    /// a note, which the card does not offer to remove (R-3.1.86).
    fn copy_now(&self, copy: &VaultPath) -> Option<CopyOf> {
        let exists = |p: &VaultPath| self.vault.fs().exists(p).unwrap_or(false);
        let hosts = self.vault.computer_names();
        copy_of(copy, self.vault.copy_context(&hosts), &exists)
            .filter(|c| c.certain && exists(copy))
    }

    /// The text of a file, with its hash; `None` when it is gone or not text.
    fn text_of(&self, path: &VaultPath) -> Result<Option<(String, ContentHash)>, ApiError> {
        Ok(match self.vault.read(path) {
            Ok(v) => v.map(|v| (v.content, v.hash)),
            Err(crate::vault::VaultError::NotUtf8(_)) => None,
            Err(e) => return Err(e.into()),
        })
    }

    fn sync_merge_context(&self, path: &VaultPath, other: String) -> MergeContext {
        let now = self.vault.clock().now();
        MergeContext {
            path: path.clone(),
            local: SideInfo {
                actor: "this version".to_owned(),
                at: now,
            },
            remote: SideInfo {
                actor: other,
                at: now,
            },
            time_zone: self.vault.merge_zone(),
        }
    }

    /// What the conflict callout names a copy's side: `conflict copy (Dropbox)`.
    fn copy_label(tool: SyncTool) -> String {
        format!("conflict copy ({})", signs(tool).name)
    }

    fn marker_label(m: &MarkerConflict) -> String {
        if m.theirs_label.is_empty() {
            "git: the other side".to_owned()
        } else {
            format!("git: {}", m.theirs_label)
        }
    }

    fn marker_merge(&self, path: &VaultPath, m: &MarkerConflict) -> MergeResult {
        let ctx = self.sync_merge_context(path, Self::marker_label(m));
        match &m.base {
            Some(base) => merge3(base, &m.ours, &m.theirs, &ctx),
            None => merge_without_base(&m.ours, &m.theirs, &ctx),
        }
    }

    /// The conflicts sync tools and git left (R-3.6.142): each conflict copy whose original is
    /// a note, and each note with git's markers, in path order, with both versions and what
    /// Merge would write. Both sets are kept up to date as the session re-reads files, so only
    /// the files involved are read here, not the whole vault (R-3.2.28).
    ///
    /// # Errors
    /// Storage errors.
    pub fn sync_conflicts(&self) -> Result<Vec<SyncConflict>, ApiError> {
        let mut out = Vec::new();
        for (copy, of) in &self.left.copies {
            if !of.original.is_markdown() {
                continue; // an attachment's copy is listed by lint only
            }
            let (Some((this, this_hash)), Some((other, other_hash))) =
                (self.text_of(&of.original)?, self.text_of(copy)?)
            else {
                continue;
            };
            let ctx = self.sync_merge_context(&of.original, Self::copy_label(of.tool));
            let merged = merge_without_base(&this, &other, &ctx);
            out.push(SyncConflict {
                vault: self.id.clone(),
                note_title: self.title_or_name(&of.original),
                path: of.original.clone(),
                source: SyncConflictSource::Copy {
                    copy: copy.clone(),
                    tool: of.tool,
                },
                this_text: this,
                this_hash,
                other_text: other,
                other_hash,
                merged: merged.text,
                merge_conflicts: merged.conflicts.len(),
            });
        }
        for note in self.left.marked.iter().filter_map(|p| self.notes.get(p)) {
            if let Some(m) = read_markers(note.source()) {
                let merged = self.marker_merge(&note.path, &m);
                let hash = ContentHash::of(note.source().as_bytes());
                out.push(SyncConflict {
                    vault: self.id.clone(),
                    path: note.path.clone(),
                    note_title: self.title_or_name(&note.path),
                    source: SyncConflictSource::Markers {
                        ours: m.ours_label.clone(),
                        theirs: m.theirs_label.clone(),
                    },
                    this_text: m.ours,
                    this_hash: hash,
                    other_text: m.theirs,
                    other_hash: hash,
                    merged: merged.text,
                    merge_conflicts: merged.conflicts.len(),
                });
            }
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(out)
    }

    pub(super) fn title_or_name(&self, path: &VaultPath) -> String {
        self.index
            .note(path)
            .map(|n| n.title)
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| path.file_stem().to_owned())
    }

    /// Resolves a conflict a sync tool or git left (R-3.6.142) as `actor`: `merge` writes what
    /// [`Session::sync_conflicts`] showed as merged, `keep_this` keeps the note's version,
    /// `keep_other` the copy's (or git's other side). A conflict copy is removed only now,
    /// after the choice; every version not kept is in history, so the choice can be undone.
    /// Both versions must still be the ones shown (their hashes), or nothing is written.
    ///
    /// # Errors
    /// `conflict` when either file changed since it was shown, `not_found` when the copy or the
    /// markers are gone, `invalid` for a copy that is no conflict copy of `path`; storage
    /// errors.
    pub fn resolve_sync_conflict(
        &mut self,
        request: &ResolveSyncConflict,
        actor: &Actor,
    ) -> Result<ApplyResult, ApiError> {
        let path = &request.path;
        let mut result = ApplyResult::default();
        let (this, this_hash) = self
            .text_of(path)?
            .ok_or_else(|| ApiError::not_found(format!("`{path}` is gone")))?;
        if this_hash != request.this_hash {
            return Err(ApiError::conflict(format!(
                "`{path}` changed since the conflict was shown"
            )));
        }
        if let Some(copy) = &request.copy {
            let of = self
                .copy_now(copy)
                .filter(|of| &of.original == path)
                .ok_or_else(|| {
                    ApiError::invalid(format!("`{copy}` is no conflict copy of `{path}`"))
                })?;
            let (other, other_hash) = self
                .text_of(copy)?
                .ok_or_else(|| ApiError::not_found(format!("`{copy}` is gone")))?;
            if other_hash != request.other_hash {
                return Err(ApiError::conflict(format!(
                    "`{copy}` changed since the conflict was shown"
                )));
            }
            let new = match request.choice {
                SyncConflictChoice::Merge => {
                    let ctx = self.sync_merge_context(path, Self::copy_label(of.tool));
                    Some(merge_without_base(&this, &other, &ctx).text)
                }
                SyncConflictChoice::KeepThis => None,
                SyncConflictChoice::KeepOther => Some(other),
            };
            let written = match new {
                Some(new) => self.cas(path, &this_hash, &NewContent::Text(new), actor, &mut result),
                None => Ok(()),
            };
            // The copy goes last, once the note holds what was chosen.
            let removed = written.and_then(|()| {
                self.cas(copy, &other_hash, &NewContent::Delete, actor, &mut result)
            });
            self.reread_written(&[path.clone(), copy.clone()]);
            copy_removed(removed, !result.changes.is_empty())?;
        } else {
            let m = read_markers(&this)
                .ok_or_else(|| ApiError::not_found(format!("`{path}` has no git markers")))?;
            let new = match request.choice {
                SyncConflictChoice::Merge => self.marker_merge(path, &m).text,
                SyncConflictChoice::KeepThis => m.ours,
                SyncConflictChoice::KeepOther => m.theirs,
            };
            self.cas(path, &this_hash, &NewContent::Text(new), actor, &mut result)?;
            self.reread_written(std::slice::from_ref(path));
        }
        Ok(result)
    }

    /// One compare-and-swap write, recorded in `result`; a conflict is an error.
    pub(super) fn cas(
        &self,
        path: &VaultPath,
        expected: &ContentHash,
        new: &NewContent,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        match self.vault.write(path, Some(expected), new, actor)? {
            WriteOutcome::Written(r) => {
                result.record(&r);
                Ok(())
            }
            WriteOutcome::Unchanged { .. } => Ok(()),
            WriteOutcome::Conflict { .. } => Err(ApiError::conflict(format!(
                "`{path}` changed while the conflict was being resolved"
            ))),
        }
    }

    /// The notice about the sync tools this vault's folder is in (R-3.6.141), or `None` when
    /// there is nothing new to say on this device: shown once per tool this device has not been
    /// told about (git needs none: `.allmend/.gitignore` covers it, R-3.3.117), once when
    /// an open finds another computer's state in `.allmend/local` (R-3.3.116), and once when
    /// git already tracks files there, which no `.gitignore` untracks (R-3.3.122, R-3.6.153),
    /// until [`Session::dismiss_sync_notice`].
    #[must_use]
    pub fn sync_notice(&self) -> Option<SyncNotice> {
        let tools: Vec<SyncTool> = self
            .vault
            .sync_tools()
            .iter()
            .copied()
            .filter(|t| *t != SyncTool::Git)
            .collect();
        let foreign = self.vault.foreign().cloned();
        let seen = self.seen();
        let new_tool = tools.iter().any(|t| !seen.tools.contains(t));
        let new_foreign = foreign.is_some() && !seen.foreign;
        let git_tracked = self.git_tracked_local() > 0;
        let new_git_tracked = git_tracked && !seen.git_tracked;
        // Told until dismissed, like the rest (R-3.6.141); the next open has not done it.
        let dropbox_excluded_now = self.vault.dropbox_excluded_now()
            && !self
                .notice_dismissed
                .load(std::sync::atomic::Ordering::SeqCst);
        if !new_tool && !new_foreign && !dropbox_excluded_now && !new_git_tracked {
            return None;
        }
        let local = self.vault.fs().local_dir();
        Some(SyncNotice {
            vault: self.id.clone(),
            cannot_exclude: tools
                .iter()
                .copied()
                .filter(|t| !signs(*t).can_exclude)
                .collect(),
            dropbox_excluded: tools.contains(&SyncTool::Dropbox)
                && local.as_deref().is_some_and(dropbox_excluded),
            dropbox_excluded_now,
            stignore_line: self.syncthing_line(),
            tools,
            foreign,
            git_untrack: git_tracked.then(|| crate::sync_tools::UNTRACK_LOCAL.to_owned()),
        })
    }

    /// Hides the notice of [`Session::sync_notice`] on this device until the vault is in a tool
    /// it did not name (R-3.6.141). Another computer's state is told once per device
    /// (R-3.3.116), and that this open told Dropbox to skip `.allmend/local` once per open.
    ///
    /// # Errors
    /// Storage errors.
    pub fn dismiss_sync_notice(&self) -> Result<(), ApiError> {
        let mut all = self.all_seen();
        let entry = all.entry(self.device_key()).or_default();
        entry.tools = self.vault.sync_tools().to_vec();
        entry.foreign |= self.vault.foreign().is_some();
        entry.git_tracked = self.git_tracked_local() > 0;
        let mut bytes = serde_json::to_vec(&all).map_err(|e| ApiError::internal(e.to_string()))?;
        bytes.push(b'\n');
        self.vault.fs().write_atomic(&seen_path(), &bytes)?;
        self.notice_dismissed
            .store(true, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }

    /// Tells Dropbox to leave this vault's `.allmend/local` alone (R-3.3.118), at the person's
    /// word: Dropbox then removes the folder from its server and the other computers, where
    /// Allmend starts a new one.
    ///
    /// # Errors
    /// `unavailable` for storage that is no folder on this computer, or a file system without
    /// the attribute; storage errors.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn exclude_from_dropbox(&self) -> Result<(), ApiError> {
        let fs = self.vault.fs();
        if fs.root_dir().is_none() {
            return Err(ApiError::unavailable(
                "the vault is no folder on this computer",
            ));
        }
        // Never through a symbolic link: nothing is made outside the vault.
        let local = fs.local_dir().ok_or_else(|| {
            ApiError::unavailable("`.allmend/local` is a symbolic link or a file")
        })?;
        std::fs::create_dir_all(&local)
            .and_then(|()| crate::sync_tools::exclude_from_dropbox(&local))
            .map_err(|e| ApiError::unavailable(format!("Dropbox's ignore attribute: {e}")))
    }

    fn device_key(&self) -> String {
        self.vault.fs().device().unwrap_or(NO_DEVICE).to_owned()
    }

    fn all_seen(&self) -> std::collections::BTreeMap<String, Seen> {
        self.vault
            .fs()
            .read(&seen_path())
            .ok()
            .flatten()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn seen(&self) -> Seen {
        self.all_seen()
            .remove(&self.device_key())
            .unwrap_or_default()
    }

    /// What setting up git's merge for this vault writes (R-3.3.120): `*.md merge=allmend` in the
    /// vault's `.gitattributes` (as `actor`, appended to one that exists) and the driver, run as
    /// `cli merge-driver %O %A %B %P`, in the repository's config, whose `driver` line is
    /// rewritten when it names another program (`config_driver`). With `apply` false nothing
    /// is written: the app and `allmend init --git` show it first.
    ///
    /// # Errors
    /// `unavailable` when the vault is in no git repository or no folder on this computer;
    /// `conflict` when `.gitattributes` changed meanwhile; storage errors.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn git_setup(
        &mut self,
        cli: &std::path::Path,
        apply: bool,
        actor: &Actor,
    ) -> Result<super::api::GitSetup, ApiError> {
        use crate::sync_tools::git;
        let root = self
            .vault
            .fs()
            .root_dir()
            .ok_or_else(|| ApiError::unavailable("the vault is no folder on this computer"))?;
        let repo = git::repository(&root)
            .ok_or_else(|| ApiError::unavailable("the vault is in no git repository"))?;
        let attributes =
            VaultPath::new(".gitattributes").map_err(|e| ApiError::internal(e.to_string()))?;
        let current = self.text_of(&attributes)?;
        let mut plan = super::api::GitSetup::plan(
            self.id.clone(),
            &repo,
            cli,
            current.as_ref().map(|(t, _)| t.as_str()),
        );
        let (attributes_needed, config_needed) = (plan.attributes_needed, plan.config_needed);
        if !apply {
            return Ok(plan);
        }
        if attributes_needed {
            let (expected, new) = match current {
                Some((text, hash)) => {
                    let sep = if text.is_empty() || text.ends_with('\n') {
                        ""
                    } else {
                        "\n"
                    };
                    (Some(hash), format!("{text}{sep}{}\n", git::ATTRIBUTES_LINE))
                }
                None => (None, git::NEW_ATTRIBUTES.to_owned()),
            };
            match self.vault.write(
                &attributes,
                expected.as_ref(),
                &NewContent::Text(new),
                actor,
            )? {
                WriteOutcome::Conflict { .. } => {
                    return Err(ApiError::conflict("`.gitattributes` changed meanwhile"));
                }
                _ => self.reread_written(&[attributes]),
            }
        }
        if config_needed {
            git::write_config(&repo, cli).map_err(|e| {
                ApiError::io(format!("could not write `{}`: {e}", repo.config.display()))
            })?;
        }
        plan.written = attributes_needed || config_needed;
        Ok(plan)
    }

    /// The line for the `.stignore` of the Syncthing folder the vault is in, unless that file
    /// has it already (R-3.3.118).
    #[cfg(not(target_arch = "wasm32"))]
    fn syncthing_line(&self) -> Option<String> {
        let root = self.vault.fs().root_dir()?;
        let found = crate::sync_tools::detect(&root, &|n| std::env::var_os(n));
        let folder = found.iter().find(|d| d.tool == SyncTool::Syncthing)?;
        let line = crate::sync_tools::stignore_line(&folder.folder, &root);
        let present = std::fs::read_to_string(folder.folder.join(".stignore"))
            .is_ok_and(|text| text.lines().any(|l| l.trim() == line));
        (!present).then_some(line)
    }

    #[cfg(target_arch = "wasm32")]
    #[allow(clippy::unused_self)] // the native build reads the folder
    fn syncthing_line(&self) -> Option<String> {
        None
    }

    /// How many files under `.allmend/local/` the git repository the vault's folder is in
    /// tracks (R-3.3.122); 0 for storage that is no folder on this computer.
    #[cfg(not(target_arch = "wasm32"))]
    fn git_tracked_local(&self) -> usize {
        self.vault
            .fs()
            .root_dir()
            .map_or(0, |root| crate::sync_tools::git::tracked_local_files(&root))
    }

    #[cfg(target_arch = "wasm32")]
    #[allow(clippy::unused_self)] // the native build reads the repository's index
    fn git_tracked_local(&self) -> usize {
        0
    }

    /// `allmend lint` for the CLI and MCP (R-3.1.54): every note's diagnostics, the settings'
    /// and the collaborators file's, the conflicts sync tools and git left
    /// (`sync-conflict-copy`, `git-conflict-markers`, R-3.1.86, R-3.1.87), and git tracking
    /// this computer's state (`git-tracks-local-state`, R-3.3.122).
    ///
    /// # Errors
    /// Storage errors.
    pub fn lint(&self) -> Result<Vec<Diagnostic>, ApiError> {
        let listing = self.listing()?;
        let mut files: Vec<String> = listing
            .files
            .iter()
            .map(|p| p.as_str().to_owned())
            .collect();
        files.extend(listing.skipped.iter().map(|k| k.path.clone()));
        let notes: Vec<ParsedNote> = self.notes().cloned().collect();
        let set = NoteSet::new(&notes, self.config().inbox.clone());
        let config = self.config();
        let mut out = lint::lint_vault(
            &set,
            &files,
            &config.attachments,
            &config.statuses(),
            Some(&config.templates()),
        );
        let hosts = self.vault.computer_names();
        let copies = conflict_copies(&listing.files, self.vault.copy_context(&hosts));
        out.extend(lint::lint_sync_conflicts(&set, &copies));
        // The settings' own problems (R-3.1.74), after the notes'.
        out.extend(lint::lint_config(&config));
        // The collaborators file's (R-3.1.84).
        out.extend(self.members_diagnostics()?);
        #[cfg(not(target_arch = "wasm32"))]
        out.extend(lint::lint_git_tracked_local(self.git_tracked_local()));
        Ok(out)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn dropbox_excluded(local: &std::path::Path) -> bool {
    crate::sync_tools::dropbox_excluded(local)
}

#[cfg(target_arch = "wasm32")]
fn dropbox_excluded(_local: &std::path::Path) -> bool {
    false
}

#[cfg(not(target_arch = "wasm32"))]
impl super::api::GitSetup {
    /// What setting up git's merge writes (R-3.3.120), nothing written: the line when
    /// `attributes` (the vault's `.gitattributes`, `None` when there is none) lacks it, and the
    /// driver when `repo`'s config lacks it or names another program (`config_driver`). The one
    /// plan [`Session::git_setup`] and `allmend init <new folder> --git --dry-run` both show.
    #[must_use]
    pub fn plan(
        vault: String,
        repo: &crate::sync_tools::git::Repository,
        cli: &std::path::Path,
        attributes: Option<&str>,
    ) -> Self {
        use crate::sync_tools::git;
        let config_text = std::fs::read_to_string(&repo.config).unwrap_or_default();
        // A section that names another program (an allmend that moved) is said, then rewritten.
        let (config_needed, config_driver) = git::config_plan(&config_text, cli);
        Self {
            vault,
            repository: repo.work_tree.display().to_string(),
            attributes_needed: !attributes.is_some_and(git::has_attributes_line),
            attributes_line: git::ATTRIBUTES_LINE.to_owned(),
            config: repo.config.display().to_string(),
            config_needed,
            config_driver,
            config_section: git::config_section(cli),
            written: false,
        }
    }
}
