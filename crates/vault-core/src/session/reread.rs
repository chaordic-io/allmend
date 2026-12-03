// SPDX-License-Identifier: AGPL-3.0-or-later
//! Re-reading files into the session's parsed notes and index (R-3.10.1), and keeping what sync
//! tools and git left up to date on the way (R-3.1.86, R-3.1.87): which files are conflict
//! copies, hidden from the notes, and which notes hold git's markers. A copy is one only while
//! its original exists, so when a note appears or goes, the names that may be its copies are
//! looked at again too.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ops::Bound;

use super::{Session, Stamps};
use crate::format::ParsedNote;
use crate::index::Index;
use crate::paths::VaultPath;
use crate::sync_tools::CopyOf;
use crate::sync_tools::markers::has_markers;
use crate::vault::{Stamp, Vault, VaultError};

/// What sync tools and git left in the vault, as the session last read it.
#[derive(Debug, Default)]
pub(crate) struct SyncLeft {
    /// The conflict copies among the markdown files, hidden from the notes (R-3.1.86): each
    /// copy and what it is a copy of.
    pub(crate) copies: BTreeMap<VaultPath, CopyOf>,
    /// The notes with a whole block of git's conflict markers (R-3.1.87).
    pub(crate) marked: BTreeSet<VaultPath>,
}

/// One re-read of some paths into the session's state.
pub(super) struct Reread<'a> {
    pub(super) vault: &'a Vault,
    pub(super) notes: &'a mut BTreeMap<VaultPath, ParsedNote>,
    pub(super) stamps: &'a mut BTreeMap<VaultPath, Stamp>,
    pub(super) left: &'a mut SyncLeft,
    pub(super) trust: Stamps,
    pub(super) changed: &'a mut Vec<VaultPath>,
    pub(super) first_error: Option<VaultError>,
}

impl Reread<'_> {
    /// Re-reads `paths`, then the copies whose original appeared or went among them; returns
    /// the latter, which were not asked for.
    pub(super) fn all(&mut self, index: &mut Index, paths: &[VaultPath]) -> Vec<VaultPath> {
        // `OneDrive` brings another computer's name into the device stamp while the vault is
        // open (R-3.1.86): with new names, a note may now be a copy for certain, and with a
        // name gone, a hidden copy a note again.
        let names_changed = self.vault.refresh_computer_names();
        let mut appeared_or_went = Vec::new();
        for path in paths.iter().filter(|p| p.is_markdown()) {
            let before = self.present(path);
            self.one(index, path);
            if before != self.present(path) {
                appeared_or_went.push(path.clone());
            }
        }
        // A name is a copy only while the original it names exists (R-3.1.86): when an original
        // goes, its copy is the only version and a note again; when it appears, a copy indexed
        // until now leaves the index, so its tasks are not counted twice.
        let asked: HashSet<&VaultPath> = paths.iter().collect();
        let mut again: Vec<VaultPath> = Vec::new();
        for original in &appeared_or_went {
            for candidate in copy_candidates(self.vault, self.notes, self.left, original) {
                if !asked.contains(&candidate) && !again.contains(&candidate) {
                    again.push(candidate);
                }
            }
        }
        if names_changed {
            for candidate in renamed_candidates(self.vault, self.notes, self.left) {
                if !asked.contains(&candidate) && !again.contains(&candidate) {
                    again.push(candidate);
                }
            }
        }
        for path in &again {
            self.one(index, path);
        }
        again
    }

    /// Whether the session knows `path` as a file: a note or a hidden copy.
    fn present(&self, path: &VaultPath) -> bool {
        self.notes.contains_key(path) || self.left.copies.contains_key(path)
    }

    /// Re-reads one markdown file.
    fn one(&mut self, index: &mut Index, path: &VaultPath) {
        let vault = self.vault;
        let exists = |p: &VaultPath| vault.fs().exists(p).unwrap_or(false);
        // A sync tool's conflict copy is no note (R-3.1.86): it stays out of the index,
        // lists and search, so its tasks are not counted twice; the conflict card shows it. A
        // possible one (a OneDrive name of no known computer) stays a note.
        let hosts = vault.computer_names();
        if let Some(of) = crate::sync_tools::copy_of(path, vault.copy_context(&hosts), &exists)
            && of.certain
            && exists(path)
        {
            index.remove(path);
            self.stamps.remove(path);
            self.left.marked.remove(path);
            if self.notes.remove(path).is_some() {
                self.changed.push(path.clone());
            }
            if self.left.copies.insert(path.clone(), of.clone()).as_ref() != Some(&of) {
                self.changed.push(path.clone());
            }
            return;
        }
        if self.left.copies.remove(path).is_some() {
            self.changed.push(path.clone());
        }
        // A stamp that could not be taken only means the file is read in full.
        let stamp = vault.fs().stamp(path).ok().flatten();
        if self.trust == Stamps::Trust
            && stamp.is_some()
            && self.notes.contains_key(path)
            && self.stamps.get(path) == stamp.as_ref()
        {
            return;
        }
        match vault.read(path) {
            Ok(Some(v)) => {
                match stamp {
                    Some(st) => self.stamps.insert(path.clone(), st),
                    None => self.stamps.remove(path),
                };
                if index.hash(path) == Some(&v.hash) {
                    return;
                }
                if has_markers(&v.content) {
                    self.left.marked.insert(path.clone());
                } else {
                    self.left.marked.remove(path);
                }
                let parsed = ParsedNote::parse(path.clone(), v.content.clone());
                index.upsert(path.clone(), v.content);
                if let Some(held) = self.notes.insert(path.clone(), parsed) {
                    Session::keep_held(vault, &held, &mut self.first_error);
                }
                self.changed.push(path.clone());
            }
            Ok(None) | Err(VaultError::NotUtf8(_)) => {
                index.remove(path);
                self.left.marked.remove(path);
                if let Some(held) = self.notes.remove(path) {
                    Session::keep_held(vault, &held, &mut self.first_error);
                    self.changed.push(path.clone());
                }
                self.stamps.remove(path);
            }
            Err(e) => {
                self.stamps.remove(path);
                self.first_error.get_or_insert(e);
            }
        }
    }
}

/// The files that may now be a copy of `original`, or have stopped being one: every hidden
/// copy whose name starts as `original`'s does, and every such note that names an original
/// that exists. Every tool's copy name starts with the original's (`{stem}`, R-3.1.86), so
/// a range of each map holds them all.
pub(super) fn copy_candidates(
    vault: &Vault,
    notes: &BTreeMap<VaultPath, ParsedNote>,
    left: &SyncLeft,
    original: &VaultPath,
) -> Vec<VaultPath> {
    let full = original.as_str();
    let prefix = original
        .extension()
        .map_or(full, |ext| &full[..full.len() - ext.len() - 1]);
    let mut out: Vec<VaultPath> = starting_with(&left.copies, prefix)
        .filter(|p| *p != original)
        .cloned()
        .collect();
    let hosts = vault.computer_names();
    let at = vault.copy_context(&hosts);
    let exists = |p: &VaultPath| vault.fs().exists(p).unwrap_or(false);
    out.extend(
        starting_with(notes, prefix)
            .filter(|p| *p != original)
            .filter(|p| crate::sync_tools::copy_of(p, at, &exists).is_some_and(|c| c.certain))
            .cloned(),
    );
    out
}

/// The files whose judgement may change with the computer names known to share the vault
/// (R-3.1.86): every hidden copy, and every note that is now a copy for certain.
fn renamed_candidates(
    vault: &Vault,
    notes: &BTreeMap<VaultPath, ParsedNote>,
    left: &SyncLeft,
) -> Vec<VaultPath> {
    let hosts = vault.computer_names();
    let at = vault.copy_context(&hosts);
    let exists = |p: &VaultPath| vault.fs().exists(p).unwrap_or(false);
    let mut out: Vec<VaultPath> = left.copies.keys().cloned().collect();
    out.extend(
        notes
            .keys()
            .filter(|p| crate::sync_tools::copy_of(p, at, &exists).is_some_and(|c| c.certain))
            .cloned(),
    );
    out
}

/// The keys of `map` that start with `prefix`, in order.
fn starting_with<'m, V>(
    map: &'m BTreeMap<VaultPath, V>,
    prefix: &'m str,
) -> impl Iterator<Item = &'m VaultPath> {
    map.range::<str, _>((Bound::Included(prefix), Bound::Unbounded))
        .map(|(k, _)| k)
        .take_while(move |k| k.as_str().starts_with(prefix))
}
