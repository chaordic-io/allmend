// SPDX-License-Identifier: AGPL-3.0-or-later
//! The session's write path (R-3.10.4): operations written through compare-and-swap with
//! retries, note writes and edits against an expected rev, merging, history and undo. The
//! typed layer under [`super::api`]'s requests; MCP and the CLI call it directly.

use std::borrow::Cow;
use std::sync::{Mutex, PoisonError};

use super::Session;
use crate::format::{Edit, EditError, ParsedNote, apply_edits, keep_line_endings};
use crate::history::{Actor, ChangeFilter, ChangeId, ChangeRecord, Coauthorship};
use crate::ids::IdGen;
use crate::merge::{ConflictInfo, MergeContext, SideInfo, clean_undo, merge3};
use crate::ops::{FileChange, NoteSet, OpError, OpOutcome};
use crate::paths::VaultPath;
use crate::vault::{ContentHash, NewContent, RetryError, UndoOutcome, VaultError, WriteOutcome};

/// How often a write is re-run when a file changed underneath (R-3.3.6).
pub const RETRIES: usize = 3;

/// An operation over the vault's notes.
pub type OpFn<'a> = dyn Fn(&NoteSet<'_>, &mut dyn IdGen) -> Result<OpOutcome, OpError> + 'a;

/// What an operation did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    /// The operation's result as computed on the version that was written.
    pub outcome: OpOutcome,
    /// The changes written, one per file.
    pub written: Vec<ChangeRecord>,
}

/// What a note write did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteWrite {
    /// The change, or `None` when the content was already that.
    pub change: Option<ChangeRecord>,
    /// The note's rev now (`None`: it does not exist).
    pub rev: Option<ContentHash>,
    /// With [`WriteMode::Merge`] and a stale rev: the conflict callouts the merge wrote.
    pub merged: Option<Vec<ConflictInfo>>,
}

/// What to do when a note no longer has the expected rev.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteMode {
    /// Refuse with [`SessionError::RevMismatch`] (MCP, the CLI: the caller re-reads).
    Strict,
    /// Merge the edit (expected rev → new text) onto the current text with the 3-way merge
    /// (the app's editor, R-3.10.6).
    Merge,
}

/// Why a write failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SessionError {
    /// The note does not have the expected rev; its current rev and content.
    #[error("`{path}` changed since that rev; its rev is now {}", rev.as_ref().map_or_else(|| "none (it is gone)".to_owned(), ContentHash::to_hex))]
    RevMismatch {
        /// The note.
        path: VaultPath,
        /// Its rev now (`None`: it does not exist).
        rev: Option<ContentHash>,
        /// Its content now.
        content: Option<String>,
    },
    /// The files kept changing; nothing was written.
    #[error("the files kept changing while the operation was written; try again")]
    Conflict,
    /// A file changed part-way through a multi-file write; these files were written.
    #[error(
        "a file changed while the operation was written; only these files were written: {}",
        written.iter().map(VaultPath::as_str).collect::<Vec<_>>().join(", ")
    )]
    PartialWrite {
        /// The files that were written.
        written: Vec<VaultPath>,
    },
    /// The operation refused.
    #[error(transparent)]
    Op(#[from] OpError),
    /// Edits that do not fit the note.
    #[error("the edits do not fit the note: {0}")]
    Edit(#[from] EditError),
    /// The vault failed.
    #[error(transparent)]
    Vault(#[from] VaultError),
}

fn hash_of(text: Option<&str>) -> Option<ContentHash> {
    text.map(|t| ContentHash::of(t.as_bytes()))
}

/// Whether a change removes text: applied last, so a failure part-way duplicates text instead
/// of losing it (R-3.10.4).
fn removes(change: &FileChange) -> bool {
    match change {
        FileChange::Edit { edits, .. } => edits
            .iter()
            .any(|e| !e.range.is_empty() && e.replacement.is_empty()),
        FileChange::Create { .. } => false,
    }
}

pub(super) fn outcome_of(
    result: Result<WriteOutcome, RetryError<SessionError>>,
) -> Result<Option<ChangeRecord>, SessionError> {
    match result {
        Ok(WriteOutcome::Written(r)) => Ok(Some(r)),
        Ok(WriteOutcome::Unchanged { .. }) => Ok(None),
        Ok(WriteOutcome::Conflict { .. }) | Err(RetryError::Conflict { .. }) => {
            Err(SessionError::Conflict)
        }
        Err(RetryError::Op(e)) => Err(e),
        Err(RetryError::Vault(e)) => Err(e.into()),
    }
}

impl Session {
    /// Runs `op` over `notes`, borrowed: an operation never copies the vault's parsed notes.
    fn compute<'n>(
        &self,
        notes: impl IntoIterator<Item = &'n ParsedNote>,
        op: &OpFn<'_>,
    ) -> Result<OpOutcome, SessionError> {
        let config = self.vault.config();
        let set = NoteSet::from_refs(notes, config.inbox.clone());
        let mut id_gen = self.vault.id_gen();
        // Lines the operation adds take each note's line ending (R-3.1.4).
        Ok(crate::ops::adopt_line_endings(
            &set,
            op(&set, &mut **id_gen)?,
        ))
    }

    /// Runs an operation and writes its result as `actor` (R-3.10.4). With `expected`, the
    /// note must still have that rev, else [`SessionError::RevMismatch`].
    ///
    /// An operation that changes one file runs again under the vault's write lock on that file's
    /// current text, so other writers through the vault never make it conflict. A multi-file
    /// operation writes each file by compare-and-swap, new files first, edits next, removals
    /// last; when the first file changed underneath it re-reads the notes and runs again, up to
    /// [`RETRIES`] times.
    ///
    /// # Errors
    /// The operation's error, a rev mismatch, a conflict that outlasted the retries, a partial
    /// write, storage errors.
    pub fn run_op(
        &mut self,
        actor: &Actor,
        expected: Option<(&VaultPath, &ContentHash)>,
        op: &OpFn<'_>,
    ) -> Result<Applied, SessionError> {
        for attempt in 0..=RETRIES {
            // A retry follows a compare-and-swap that failed: something changed, maybe under
            // an unchanged stamp, so every file is read.
            if attempt > 0 {
                self.reload_all(super::Stamps::Ignore)?;
            }
            if let Some((path, rev)) = expected {
                self.reread(std::slice::from_ref(path), super::Stamps::Ignore)?;
                let current = self.notes.get(path);
                if current
                    .map(|n| ContentHash::of(n.source().as_bytes()))
                    .as_ref()
                    != Some(rev)
                {
                    return Err(SessionError::RevMismatch {
                        path: path.clone(),
                        rev: current.map(|n| ContentHash::of(n.source().as_bytes())),
                        content: current.map(|n| n.source().to_owned()),
                    });
                }
            }
            let outcome = self.compute(self.notes.values(), op)?;
            if outcome.changes.is_empty() {
                return Ok(Applied {
                    outcome,
                    written: Vec::new(),
                });
            }
            if let [only] = outcome.changes.as_slice() {
                let path = only.path().clone();
                match self.run_single(&path, expected, actor, op) {
                    Err(SessionError::Conflict) => continue,
                    done => return done,
                }
            }
            match self.apply_changes(&outcome.changes, actor) {
                Ok(written) => return Ok(Applied { outcome, written }),
                Err(SessionError::Conflict) => {}
                Err(e) => return Err(e),
            }
        }
        Err(SessionError::Conflict)
    }

    /// Re-runs `op` on the current text of `path` under the write lock and writes it.
    fn run_single(
        &mut self,
        path: &VaultPath,
        expected: Option<(&VaultPath, &ContentHash)>,
        actor: &Actor,
        op: &OpFn<'_>,
    ) -> Result<Applied, SessionError> {
        let last: Mutex<Option<OpOutcome>> = Mutex::new(None);
        let attempt = |current: Option<&str>| -> Result<Option<String>, SessionError> {
            if let Some((p, rev)) = expected
                && p == path
                && hash_of(current).as_ref() != Some(rev)
            {
                return Err(SessionError::RevMismatch {
                    path: p.clone(),
                    rev: hash_of(current),
                    content: current.map(str::to_owned),
                });
            }
            let current_note = current.map(|t| ParsedNote::parse(path.clone(), t));
            let others = self.notes.values().filter(|n| &n.path != path);
            let outcome = self.compute(others.chain(current_note.as_ref()), op)?;
            let new = match (outcome.changes.as_slice(), current) {
                ([], _) => current.map(str::to_owned),
                ([FileChange::Edit { path: p, edits }], Some(text)) if p == path => {
                    Some(apply_edits(text, edits)?)
                }
                ([FileChange::Create { path: p, content }], None) if p == path => {
                    Some(content.clone())
                }
                // The operation now touches other files: start again from a fresh read.
                _ => return Err(SessionError::Conflict),
            };
            *last.lock().unwrap_or_else(PoisonError::into_inner) = Some(outcome);
            Ok(new)
        };
        let result = self.vault.write_with_retry(path, actor, RETRIES, attempt);
        self.reread_written(std::slice::from_ref(path));
        let written = outcome_of(result)?.into_iter().collect();
        let outcome = last
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner)
            .unwrap_or_default();
        Ok(Applied { outcome, written })
    }

    fn apply_changes(
        &mut self,
        changes: &[FileChange],
        actor: &Actor,
    ) -> Result<Vec<ChangeRecord>, SessionError> {
        let mut order: Vec<&FileChange> = changes.iter().collect();
        order.sort_by_key(|c| (removes(c), matches!(c, FileChange::Edit { .. })));
        let mut written = Vec::new();
        for change in order {
            let (path, content) = match change {
                FileChange::Create { path, content } => (path, NewContent::Text(content.clone())),
                FileChange::Edit { path, edits } => (path, NewContent::Edits(edits.clone())),
            };
            let expected = match change {
                FileChange::Create { .. } => None,
                FileChange::Edit { .. } => self.rev(path),
            };
            let outcome = self.vault.write(path, expected.as_ref(), &content, actor)?;
            self.reread_written(std::slice::from_ref(path));
            match outcome {
                WriteOutcome::Written(record) => written.push(record),
                WriteOutcome::Unchanged { .. } => {}
                WriteOutcome::Conflict { .. } if written.is_empty() => {
                    return Err(SessionError::Conflict);
                }
                WriteOutcome::Conflict { .. } => {
                    return Err(SessionError::PartialWrite {
                        written: written.iter().map(|r| r.path.clone()).collect(),
                    });
                }
            }
        }
        Ok(written)
    }

    /// Replaces a note's content (R-3.10.6). `expected` is the rev the content was made from
    /// (`None`: the note must not exist). Content with LF line endings only keeps the note's own
    /// CR or CRLF terminators on the lines it keeps or edits in place ([`keep_line_endings`]). When the note has another rev, [`WriteMode::Strict`]
    /// refuses with the current rev and content; [`WriteMode::Merge`] merges the edit onto the
    /// current text (a note removed meanwhile is written again), so no edit is lost (E13).
    ///
    /// # Errors
    /// [`SessionError::RevMismatch`]; [`SessionError::Conflict`] when the note keeps changing or
    /// its expected version is neither in history nor the one this session holds; storage errors.
    pub fn write_note(
        &mut self,
        path: &VaultPath,
        expected: Option<&ContentHash>,
        content: &str,
        actor: &Actor,
        mode: WriteMode,
    ) -> Result<NoteWrite, SessionError> {
        self.write_note_credited(
            path,
            expected,
            content,
            actor,
            mode,
            &Coauthorship::default(),
        )
    }

    /// [`Session::write_note`] of a live session's text (R-3.6.177): the write, a merge onto a
    /// newer text included, names `credit`'s co-authors and session
    /// ([`crate::vault::Vault::write_credited`]).
    ///
    /// # Errors
    /// As [`Session::write_note`].
    pub(crate) fn write_note_credited(
        &mut self,
        path: &VaultPath,
        expected: Option<&ContentHash>,
        content: &str,
        actor: &Actor,
        mode: WriteMode,
        credit: &Coauthorship,
    ) -> Result<NoteWrite, SessionError> {
        for _ in 0..=RETRIES {
            let current = self.vault.read(path)?;
            let current_rev = current.as_ref().map(|c| c.hash);
            let (expect, text, merged) =
                if current_rev.as_ref() == expected || mode == WriteMode::Strict {
                    let kept = current.as_ref().map_or(Cow::Borrowed(content), |cur| {
                        keep_line_endings(&cur.content, content)
                    });
                    (expected.copied(), kept.into_owned(), None)
                } else {
                    match (expected, &current) {
                        (Some(e), Some(cur)) => {
                            let base = self.base_of(path, e)?;
                            // The edit keeps the line endings of the version it was made from,
                            // so the merge sees only the lines it changed (R-3.1.4).
                            let m = merge3(
                                &base,
                                &keep_line_endings(&base, content),
                                &cur.content,
                                &self.merge_context(path, actor, true),
                            );
                            (Some(cur.hash), m.text, Some(m.conflicts))
                        }
                        (Some(_), None) => (None, content.to_owned(), Some(Vec::new())),
                        (None, Some(cur)) => {
                            return Err(SessionError::RevMismatch {
                                path: path.clone(),
                                rev: Some(cur.hash),
                                content: Some(cur.content.clone()),
                            });
                        }
                        (None, None) => (None, content.to_owned(), None),
                    }
                };
            let outcome = self.vault.write_credited(
                path,
                expect.as_ref(),
                &NewContent::Text(text),
                actor,
                credit,
            )?;
            self.reread_written(std::slice::from_ref(path));
            match outcome {
                WriteOutcome::Written(r) => {
                    return Ok(NoteWrite {
                        rev: r.after,
                        change: Some(r),
                        merged,
                    });
                }
                WriteOutcome::Unchanged { hash } => {
                    return Ok(NoteWrite {
                        change: None,
                        rev: hash,
                        merged,
                    });
                }
                WriteOutcome::Conflict {
                    current_hash,
                    current_content,
                } if mode == WriteMode::Strict => {
                    return Err(SessionError::RevMismatch {
                        path: path.clone(),
                        rev: current_hash,
                        content: current_content,
                    });
                }
                WriteOutcome::Conflict { .. } => {}
            }
        }
        Err(SessionError::Conflict)
    }

    /// The text a note had at `rev`, for merging an edit made from it (R-3.6.20): history's
    /// copy, else the version this session holds if it is that one (a note no Allmend process
    /// has written yet, changed by another editor while nothing noticed: the product owner,
    /// 2026-11-30, another editor "should not break anything").
    ///
    /// # Errors
    /// [`SessionError::Conflict`] for a version neither has; storage errors.
    fn base_of(&self, path: &VaultPath, rev: &ContentHash) -> Result<String, SessionError> {
        if let Some(blob) = self.vault.history().blob(rev).map_err(VaultError::Fs)? {
            return Ok(String::from_utf8_lossy(&blob).into_owned());
        }
        self.notes
            .get(path)
            .map(ParsedNote::source)
            .filter(|held| ContentHash::of(held.as_bytes()) == *rev)
            .map(str::to_owned)
            .ok_or(SessionError::Conflict)
    }

    /// Applies the edits `edits_for` computes from the note's current text, under the write
    /// lock; with `expected`, only if the note still has that rev (R-3.10.6).
    ///
    /// # Errors
    /// `edits_for`'s error; [`SessionError::RevMismatch`]; edits that do not fit; storage errors.
    pub fn edit_note<E: From<SessionError>>(
        &mut self,
        path: &VaultPath,
        expected: Option<&ContentHash>,
        actor: &Actor,
        edits_for: &dyn Fn(&str) -> Result<Vec<Edit>, E>,
    ) -> Result<NoteWrite, E> {
        let result = self.vault.write_with_retry(
            path,
            actor,
            RETRIES,
            |current: Option<&str>| -> Result<Option<String>, E> {
                let Some(text) = current else {
                    return Err(SessionError::Vault(VaultError::EditMissing(path.clone())).into());
                };
                if let Some(rev) = expected
                    && ContentHash::of(text.as_bytes()) != *rev
                {
                    return Err(SessionError::RevMismatch {
                        path: path.clone(),
                        rev: hash_of(Some(text)),
                        content: Some(text.to_owned()),
                    }
                    .into());
                }
                let edits = edits_for(text)?;
                Ok(Some(apply_edits(text, &edits).map_err(SessionError::from)?))
            },
        );
        self.reread_written(std::slice::from_ref(path));
        let change = match result {
            Ok(WriteOutcome::Written(r)) => Some(r),
            Ok(WriteOutcome::Unchanged { .. }) => None,
            Ok(WriteOutcome::Conflict { .. }) | Err(RetryError::Conflict { .. }) => {
                return Err(SessionError::Conflict.into());
            }
            Err(RetryError::Op(e)) => return Err(e),
            Err(RetryError::Vault(e)) => return Err(SessionError::Vault(e).into()),
        };
        Ok(NoteWrite {
            rev: self.rev(path),
            change,
            merged: None,
        })
    }

    /// History records matching `filter`, oldest first (R-3.3.10).
    ///
    /// # Errors
    /// Storage errors.
    pub fn changes(&self, filter: &ChangeFilter) -> Result<Vec<ChangeRecord>, SessionError> {
        self.vault.history().refresh().map_err(VaultError::Fs)?;
        Ok(self.vault.history().list(filter).map_err(VaultError::Fs)?)
    }

    /// Undoes a change as `actor` (R-3.10.7). When the file has moved on, the change is reverted
    /// on top of the current text with [`crate::merge::undo3`], if that merges cleanly (no
    /// conflict callout, no lines kept from both sides, no edited text kept against a deletion);
    /// otherwise nothing is written and the outcome is [`UndoOutcome::MovedOn`].
    ///
    /// # Errors
    /// An unknown change; storage errors.
    pub fn undo_change(
        &mut self,
        id: &ChangeId,
        actor: &Actor,
    ) -> Result<UndoOutcome, SessionError> {
        let record = self.vault.history().get(id).map_err(VaultError::Fs)?;
        let ctx = record
            .as_ref()
            .map(|r| self.merge_context(&r.path, actor, false));
        let outcome = self.vault.undo_with(id, actor, &|m| {
            clean_undo(m.target, m.base, m.current, ctx.as_ref()?)
        })?;
        if let UndoOutcome::Undone(r) | UndoOutcome::Merged(r) = &outcome {
            let paths: Vec<VaultPath> = r.from.iter().cloned().chain([r.path.clone()]).collect();
            // A file that is not a note comes back (or goes) too: the links to it resolve again
            // at once (R-3.10.25), not only after the next reload.
            self.reread_files(&paths);
            self.reread_written(&paths);
        }
        Ok(outcome)
    }

    /// The merge's sides: `actor`'s edit, and the note's last recorded writer. For a write the
    /// actor's edit is the local side; for an undo it is the remote side
    /// ([`crate::merge::undo3`]).
    pub(super) fn merge_context(
        &self,
        path: &VaultPath,
        actor: &Actor,
        actor_is_local: bool,
    ) -> MergeContext {
        let now = self.vault.clock().now();
        let history = self.vault.history();
        // Other processes' records too; a failed read leaves what was read before.
        let _ = history.refresh();
        let last = history.last_touching(path);
        let mine = SideInfo {
            actor: actor.to_string(),
            at: now,
        };
        let theirs = SideInfo {
            actor: last
                .as_ref()
                .map_or_else(|| Actor::External.to_string(), |r| r.actor.to_string()),
            at: last.map_or(now, |r| r.time),
        };
        let (local, remote) = if actor_is_local {
            (mine, theirs)
        } else {
            (theirs, mine)
        };
        MergeContext {
            path: path.clone(),
            local,
            remote,
            time_zone: self.vault.merge_zone(),
        }
    }

    /// Replays changes that may not have reached the storage (a flush cut short, R-3.10.9), as
    /// `actor`. A note that already has the intended text is left alone; one that still has the
    /// text before gets the intended text; one that changed since gets the change merged onto it
    /// with the 3-way merge, or the intended text again when it was removed meanwhile. An
    /// intended removal of a note changed since is not replayed: the edited text stays (E13).
    /// Returns the notes written, each with the conflict callouts its merge wrote (if any).
    ///
    /// A note that changes between its read and its write is read and merged again, up to
    /// [`RETRIES`] times.
    ///
    /// # Errors
    /// Storage errors; a note that kept changing: [`SessionError::Conflict`], or
    /// [`SessionError::PartialWrite`] naming the notes already replayed.
    pub fn replay(
        &mut self,
        intents: &[super::api::NoteIntent],
        actor: &Actor,
    ) -> Result<Vec<super::api::NoteMerge>, SessionError> {
        let mut out = Vec::new();
        // Only notes are replayed (R-3.12.6): an attachment in a copy an earlier version wrote
        // is not text, and replaying it would corrupt it or fail at every open.
        for intent in intents
            .iter()
            .filter(|i| !crate::paths::is_attachment(&i.path))
        {
            let mut done = false;
            for _ in 0..=RETRIES {
                match self.replay_one(intent, actor)? {
                    Some(Replayed::Written(merge)) => out.push(merge),
                    Some(Replayed::Nothing) => {}
                    None => continue,
                }
                done = true;
                break;
            }
            if !done {
                return Err(if out.is_empty() {
                    SessionError::Conflict
                } else {
                    SessionError::PartialWrite {
                        written: out.into_iter().map(|m| m.path).collect(),
                    }
                });
            }
        }
        Ok(out)
    }

    /// One attempt at replaying `intent`: `None` when the note changed between its read and
    /// its write.
    fn replay_one(
        &mut self,
        intent: &super::api::NoteIntent,
        actor: &Actor,
    ) -> Result<Option<Replayed>, SessionError> {
        let current = self.vault.read(&intent.path)?;
        let now = current.as_ref().map(|c| c.content.as_str());
        if now == intent.text.as_deref() {
            return Ok(Some(Replayed::Nothing));
        }
        let (new, merged) = match (now, intent.base.as_deref(), intent.text.as_deref()) {
            (n, b, t) if n == b => (t.map(str::to_owned), None),
            (_, _, None) => return Ok(Some(Replayed::Nothing)),
            (None, _, Some(t)) => (Some(t.to_owned()), None),
            (Some(n), b, Some(t)) => {
                let m = merge3(
                    b.unwrap_or(""),
                    t,
                    n,
                    &self.merge_context(&intent.path, actor, true),
                );
                (Some(m.text), Some(m.conflicts))
            }
        };
        // Already merged in by an earlier replay: replaying again changes nothing (R-3.10.9).
        if new.as_deref() == now {
            return Ok(Some(Replayed::Nothing));
        }
        let content = new.map_or(NewContent::Delete, NewContent::Text);
        let expected = current.map(|c| c.hash);
        let outcome = self
            .vault
            .write(&intent.path, expected.as_ref(), &content, actor)?;
        self.reread_written(std::slice::from_ref(&intent.path));
        Ok(match outcome {
            WriteOutcome::Conflict { .. } => None,
            _ => Some(Replayed::Written(super::api::NoteMerge {
                path: intent.path.clone(),
                conflicts: merged.unwrap_or_default(),
            })),
        })
    }
}

/// What one replay attempt did.
enum Replayed {
    /// The note was written.
    Written(super::api::NoteMerge),
    /// The note needed nothing.
    Nothing,
}
