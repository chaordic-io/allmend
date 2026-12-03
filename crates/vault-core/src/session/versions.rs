// SPDX-License-Identifier: AGPL-3.0-or-later
//! A note's version history (R-3.10.41; docs/proposals/version-history.md step 1): its versions
//! as far as history keeps them, one version's text, restoring a version as a new change that
//! can itself be undone, and the notes deleted within the retention period. The retention
//! setting, `history_days` (R-3.3.100), is set here too.

use std::collections::HashMap;

use jiff::Timestamp;

use super::Session;
use super::api::{
    ApplyResult, DeletedNote, DiffKind, DiffLine, NoteVersion, NoteVersions, VersionGroup,
    VersionText,
};
use super::error::ApiError;
use crate::format::ParsedNote;
use crate::history::{
    Actor, ChangeId, ChangeOp, ChangeRecord, VERSION_WINDOW, blob_path, version_runs,
};
use crate::paths::VaultPath;
use crate::vault::{ContentHash, MAX_HISTORY_DAYS, MIN_HISTORY_DAYS, VaultError, WriteOutcome};

/// A note's path, or `invalid`: version history covers notes only (R-3.10.41), so a file of
/// another kind (an image, say) is never read back or restored as text.
fn note_path(path: &VaultPath) -> Result<(), ApiError> {
    if path.is_markdown() {
        Ok(())
    } else {
        Err(ApiError::invalid(format!(
            "`{path}` is not a note: version history covers notes only"
        ))
        .with_field("path"))
    }
}

/// The content hash of the version `r` made (R-3.10.41): the text after it; for a delete, the
/// text it removed, which is what restoring it brings back.
fn version_hash(r: &ChangeRecord) -> Option<ContentHash> {
    if r.op == ChangeOp::Delete {
        r.before
    } else {
        r.after
    }
}

/// The lines from `old` to `new` (R-3.10.41): each line of either once, in order, `same` for the
/// lines a longest common subsequence keeps, `removed` for the others of `old`, `added` for the
/// others of `new`. Lines are compared without their endings.
#[must_use]
pub fn line_diff(old: &str, new: &str) -> Vec<DiffLine> {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let mut ids: HashMap<&str, u32> = HashMap::new();
    let ai = intern(&mut ids, &a);
    let bi = intern(&mut ids, &b);
    let line = |kind, text: &str| DiffLine {
        kind,
        text: text.to_owned(),
    };
    let mut out = Vec::with_capacity(a.len().max(b.len()));
    let (mut i, mut j) = (0, 0);
    for (x, y) in crate::diff::matches(&ai, &bi)
        .into_iter()
        .chain([(a.len(), b.len())])
    {
        out.extend(a[i..x].iter().map(|l| line(DiffKind::Removed, l)));
        out.extend(b[j..y].iter().map(|l| line(DiffKind::Added, l)));
        if let Some(l) = a.get(x) {
            out.push(line(DiffKind::Same, l));
        }
        (i, j) = (x + 1, y + 1);
    }
    out
}

/// Each line's id: equal lines, equal ids.
fn intern<'a>(ids: &mut HashMap<&'a str, u32>, lines: &[&'a str]) -> Vec<u32> {
    lines
        .iter()
        .map(|l| {
            let next = u32::try_from(ids.len()).unwrap_or(u32::MAX);
            *ids.entry(l).or_insert(next)
        })
        .collect()
}

impl Session {
    /// The note at `path` as the vault spells it: `path` when a note has it or history knows it
    /// (a deleted note's), else a note's own spelling when one matches letter case aside.
    fn note_spelling(&self, path: &VaultPath) -> VaultPath {
        let history = self.vault.history();
        // Other processes' records too, so a path only they wrote is known.
        let _ = history.refresh();
        if self.notes.contains_key(path) || history.latest(path).is_some() {
            return path.clone();
        }
        self.notes
            .keys()
            .find(|p| p.case_key() == path.case_key())
            .cloned()
            .unwrap_or_else(|| path.clone())
    }

    /// The records of the note now at `path`, oldest first, across its renames and moves
    /// ([`crate::history::History::note_lineage`]): another note's records never, even one at
    /// the same path in other letter case.
    fn versions_of(&self, path: &VaultPath) -> Result<Vec<ChangeRecord>, ApiError> {
        let history = self.vault.history();
        history.refresh().map_err(VaultError::Fs)?;
        Ok(history.note_lineage(path, None).map_err(VaultError::Fs)?)
    }

    /// The note's versions, newest first, as far as history keeps them (R-3.10.41, §Q-a 1 (a)
    /// and 2 (a)): one per change, a run by one author with no gap over 15 minutes grouped
    /// into one entry. At most `limit` versions; `more` says whether there are older ones.
    ///
    /// # Errors
    /// `invalid` for a path that is not a note's; `notFound` when history has no record of
    /// the note; storage errors.
    pub fn note_versions(
        &self,
        path: &VaultPath,
        limit: Option<usize>,
    ) -> Result<NoteVersions, ApiError> {
        note_path(path)?;
        let path = self.note_spelling(path);
        let lineage = self.versions_of(&path)?;
        if lineage.is_empty() {
            return Err(ApiError::not_found(format!(
                "history has no version of `{path}`"
            )));
        }
        let times: HashMap<&ChangeId, Timestamp> =
            lineage.iter().map(|r| (&r.id, r.time)).collect();
        let limit = limit.unwrap_or(usize::MAX);
        let page: Vec<ChangeRecord> = lineage.iter().rev().take(limit).cloned().collect();
        let more = lineage.len() > page.len();
        let rev = self.rev(&path);
        let fs = self.vault.fs();
        let activity = self.vault.history().activity(&page);
        let mut versions: Vec<NoteVersion> = page
            .iter()
            .zip(activity)
            .map(|(r, events)| {
                let hash = version_hash(r);
                NoteVersion {
                    change: r.id.clone(),
                    actor: r.actor.clone(),
                    at: r.time.to_string(),
                    op: r.op,
                    path: r.path.clone(),
                    from: r.from.clone(),
                    hash,
                    merged: r.merged,
                    undoes: r.undoes.clone(),
                    restores: r.restores.clone(),
                    restores_at: r
                        .restores
                        .as_ref()
                        .and_then(|id| times.get(id))
                        .map(ToString::to_string),
                    available: hash.is_some_and(|h| fs.exists(&blob_path(&h)).unwrap_or(false)),
                    current: r.op != ChangeOp::Delete && hash.is_some() && hash == rev,
                    events: events.into_iter().map(|e| self.activity_event(e)).collect(),
                }
            })
            .collect();
        let mut groups = Vec::new();
        let runs = version_runs(&page, VERSION_WINDOW);
        // Taken from the back, so each run's versions move out without a copy.
        for run in runs.into_iter().rev() {
            let group: Vec<NoteVersion> = versions.drain(run).collect();
            let (Some(newest), Some(oldest)) = (group.first(), group.last()) else {
                continue;
            };
            groups.push(VersionGroup {
                actor: newest.actor.clone(),
                start: oldest.at.clone(),
                end: newest.at.clone(),
                versions: group,
            });
        }
        groups.reverse();
        Ok(NoteVersions {
            vault: self.id.clone(),
            path,
            groups,
            more,
        })
    }

    /// The version `change` of the note now at `path` and its text (R-3.10.41).
    fn version(
        &self,
        path: &VaultPath,
        change: &str,
    ) -> Result<(VaultPath, ChangeRecord, ContentHash, String), ApiError> {
        note_path(path)?;
        let id = ChangeId::parse(change).map_err(|e| ApiError::invalid(e.to_string()))?;
        let path = self.note_spelling(path);
        let record = self
            .versions_of(&path)?
            .into_iter()
            .find(|r| r.id == id)
            .ok_or_else(|| ApiError::not_found(format!("`{id}` is no version of `{path}`")))?;
        let hash = version_hash(&record)
            .ok_or_else(|| ApiError::not_found(format!("`{id}` left no version of `{path}`")))?;
        let bytes = self
            .vault
            .history()
            .blob(&hash)
            .map_err(VaultError::Fs)?
            .ok_or_else(|| {
                ApiError::unavailable(format!(
                    "history no longer has the text of `{id}` (compacted or removed)"
                ))
            })?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        Ok((path, record, hash, text))
    }

    /// The text of the version `change` of the note at `path` (R-3.10.41), with the core's
    /// parse of it, so the app shows it read-only without parsing markdown.
    ///
    /// # Errors
    /// `invalid` for a path that is not a note's or a change id of another form; `notFound` for a change that is no version
    /// of this note (another note's never is); `unavailable` when history no longer has its
    /// text; storage errors.
    pub fn read_version(&self, path: &VaultPath, change: &str) -> Result<VersionText, ApiError> {
        let (now, record, hash, text) = self.version(path, change)?;
        let parsed = ParsedNote::parse(record.path.clone(), text.clone());
        let current = self
            .vault
            .read(&now)?
            .map_or_else(String::new, |c| c.content);
        let compare = line_diff(&text, &current);
        Ok(VersionText {
            change: record.id,
            path: record.path,
            text,
            hash,
            parsed,
            compare,
        })
    }

    /// Restores the version `change` of the note at `path` as `actor` (R-3.10.41, §Q-a 3 (a)):
    /// its text is written as a new change whose record names the version (`restores`), so the
    /// restore shows in the feed and undo takes it back. It asks nothing itself: the app asks
    /// first. `expected` is the note's hash as the caller last read it (`None`: the note is
    /// deleted); a note changed since is `conflict` and nothing is written. A deleted note comes
    /// back at its path; when another note or file has that path by then (letter case aside),
    /// as `<name> (restored YYYY-MM-DD).md`, dated today (R-3.4.15's naming). A version the note
    /// already has writes nothing.
    ///
    /// An agent restores only where every change since the version is its own (and, for a
    /// deleted note, the delete too, R-3.10.42); otherwise it is refused and nothing is written.
    ///
    /// # Errors
    /// As [`Session::read_version`]; `conflict` when the note is not at `expected`; `invalid`
    /// for an agent over another actor's change; storage errors.
    pub fn restore_version(
        &mut self,
        path: &VaultPath,
        change: &str,
        expected: Option<ContentHash>,
        actor: &Actor,
    ) -> Result<ApplyResult, ApiError> {
        let (path, record, _, text) = self.version(path, change)?;
        if matches!(actor, Actor::Agent(_)) {
            // An agent restores only over its own changes (R-3.10.42): every change since the
            // version, and a delete it brings back, must be the agent's.
            let lineage = self.versions_of(&path)?;
            let after = lineage
                .iter()
                .position(|r| r.id == record.id)
                .map_or(lineage.len(), |i| {
                    if record.op == ChangeOp::Delete {
                        i
                    } else {
                        i + 1
                    }
                });
            super::bulk_undo::check_own(actor, &lineage[after..])?;
        }
        let current = self.vault.read(&path)?;
        let target = match (&current, expected) {
            (Some(now), Some(hash)) if now.hash == hash => path.clone(),
            (None, None) => self.free_path_for(&path)?,
            _ => {
                return Err(ApiError::conflict(format!(
                    "`{path}` changed since it was read; read it again"
                )));
            }
        };
        let expected = current.filter(|_| target == path).map(|c| c.hash);
        let outcome =
            self.vault
                .write_restore(&target, expected.as_ref(), &text, actor, &record.id)?;
        self.reread_written(std::slice::from_ref(&target));
        let mut result = ApplyResult::default();
        match outcome {
            WriteOutcome::Written(r) => {
                result.record(&r);
                if r.op == ChangeOp::Create {
                    result.created = Some(target);
                }
                Ok(result)
            }
            WriteOutcome::Unchanged { .. } => Ok(result),
            WriteOutcome::Conflict { .. } => Err(ApiError::conflict(format!(
                "`{target}` changed while it was restored; read it again"
            ))),
        }
    }

    /// Where a deleted note at `path` comes back: `path`, unless a note or file has it (letter
    /// case aside), then `<name> (restored YYYY-MM-DD).md` in the same folder.
    ///
    /// # Errors
    /// The storage's error when it cannot tell whether a name is free (a folder now a symlink
    /// or a file, or one it may not read): the restore fails rather than trying names forever.
    fn free_path_for(&self, path: &VaultPath) -> Result<VaultPath, ApiError> {
        let fs = self.vault.fs();
        let failed: std::cell::RefCell<Option<crate::vault::FsError>> =
            std::cell::RefCell::default();
        let taken = |p: &VaultPath| {
            if failed.borrow().is_some() {
                return true;
            }
            self.files
                .paths()
                .chain(self.notes.keys())
                .any(|q| q.case_key() == p.case_key())
                || fs.exists(p).unwrap_or_else(|e| {
                    *failed.borrow_mut() = Some(e);
                    true
                })
        };
        let in_use = taken(path);
        if let Some(e) = failed.borrow_mut().take() {
            return Err(e.into());
        }
        if !in_use {
            return Ok(path.clone());
        }
        let copy = crate::merge::tagged_copy_path(path, "restored", self.today(), &taken);
        if let Some(e) = failed.borrow_mut().take() {
            return Err(e.into());
        }
        copy.map_err(|e| ApiError::invalid(e.to_string()))
    }

    /// The notes deleted at or after `since` (RFC 3339), by default within the retention
    /// period (`history_days`, R-3.3.100), newest first (R-3.10.41, for "Recently deleted"):
    /// each note whose last record removed it, with who and when, and the change
    /// `restore_version` takes to bring it back. A path a note has again is not listed.
    ///
    /// # Errors
    /// `invalid` for a bad `since`; storage errors.
    pub fn deleted_notes(&self, since: Option<&str>) -> Result<Vec<DeletedNote>, ApiError> {
        let since = if let Some(s) = since {
            s.parse::<Timestamp>()
                .map_err(|e| ApiError::invalid(e.to_string()))?
        } else {
            // The period compaction keeps every change for: one definition for both.
            self.vault
                .clock()
                .now()
                .checked_sub(self.config().retention().full)
                .unwrap_or(Timestamp::MIN)
        };
        let history = self.vault.history();
        let records = history.records().map_err(VaultError::Fs)?;
        // The last record per path; a rename away leaves the old path to the record that moved it.
        let mut last: HashMap<&VaultPath, &ChangeRecord> = HashMap::new();
        for r in &records {
            if let Some(from) = &r.from {
                last.insert(from, r);
            }
            last.insert(&r.path, r);
        }
        let mut deleted: Vec<(&VaultPath, &ChangeRecord)> = last
            .into_iter()
            .filter(|(p, r)| {
                r.op == ChangeOp::Delete
                    && r.path == **p
                    && r.time >= since
                    && p.is_markdown()
                    && !crate::paths::is_vault_dir(p)
                    && !self.notes.contains_key(*p)
            })
            .collect();
        // Newest first; the same moment by path.
        deleted.sort_by(|(pa, a), (pb, b)| b.time.cmp(&a.time).then_with(|| pa.cmp(pb)));
        let out = deleted
            .into_iter()
            .map(|(p, r)| DeletedNote {
                vault: self.id.clone(),
                path: p.clone(),
                title: r
                    .before
                    .and_then(|h| history.blob(&h).ok().flatten())
                    .map(|b| {
                        ParsedNote::parse(p.clone(), String::from_utf8_lossy(&b).into_owned()).title
                    }),
                deleted_at: r.time.to_string(),
                actor: r.actor.clone(),
                change: r.id.clone(),
            })
            .collect();
        Ok(out)
    }

    /// Sets or removes `history_days` in `config.toml` as `actor` (R-3.3.100): one minimal edit,
    /// recorded in history. Retention follows from the next compaction on.
    ///
    /// # Errors
    /// `invalid` for days outside 30 to 3650; storage errors.
    pub(super) fn set_history_days(
        &mut self,
        days: Option<u32>,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        if let Some(d) = days
            && !(MIN_HISTORY_DAYS..=MAX_HISTORY_DAYS).contains(&d)
        {
            return Err(ApiError::invalid(format!(
                "history keeps every change for {MIN_HISTORY_DAYS} to {MAX_HISTORY_DAYS} days, not {d}"
            ))
            .with_field("days"));
        }
        let written = self
            .vault
            .edit_config_int_key("history_days", days.map(i64::from), actor);
        self.sync_index_config();
        if let Some(r) = written? {
            result.record(&r);
        }
        Ok(())
    }
}
