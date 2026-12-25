// SPDX-License-Identifier: AGPL-3.0-or-later
//! Writes the server must commit before they count (R-3.4.30): a claim in a vault with a sync
//! server succeeds only once the server has committed it, so two devices can never both win a
//! claim offline and leave the merge to keep both (docs/proposals/agent-collaboration.md
//! "Summary" 3; docs/decisions/2026-11-29-a-claim-is-one-compare-and-swap-re-checked-under-the-lock-an.md).

use crate::history::{ChangeRecord, ClaimAction, ClaimNote};
use crate::vault::{ContentHash, NewContent, VaultError};

use super::client::{ATTEMPTS, SyncClient, SyncError, SyncReport};
use super::transport::PushOutcome;
use super::wire::Op;

/// What pushing one write's file did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pushed {
    /// The server committed it.
    Committed,
    /// The server refused it as out of date (a compare-and-swap conflict).
    Conflict,
    /// The file is what the server has already: the write changed nothing in it (a record
    /// with only a claim note), so nothing was pushed and the server confirmed nothing.
    Nothing,
}

/// Why a confirmed write did not count.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfirmError<E> {
    /// The local write failed (or refused, as the caller words it).
    #[error("{0}")]
    Write(E),
    /// The server could not be reached or refused; nothing stays written.
    #[error(transparent)]
    Sync(SyncError),
}

impl SyncClient {
    /// Runs `write`, a local compare-and-swap that returns the change it wrote (or none, when
    /// it refused or had nothing to do), so that it counts only once the server has committed
    /// it (R-3.4.30): a pull first, so `write` checks its condition against the server's
    /// version; then the one file `write` changed is pushed at once, alone. A push the server
    /// refuses because the file moved on there (another device's write committed first, a
    /// compare-and-swap conflict) puts the local change back, pulls the other version and runs
    /// `write` again, which checks its condition again: it never re-applies its first decision.
    /// When the server cannot be reached, before or after the write, nothing stays written
    /// (the change is put back) and the error is the transport's offline one; once the
    /// server has committed the change, it counts, whatever the pull after it does.
    ///
    /// # Errors
    /// [`ConfirmError::Write`] for `write`'s own error; [`ConfirmError::Sync`] when the server
    /// cannot be reached, refuses, or the file kept moving for every attempt.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn confirmed<T, E>(
        &self,
        write: &mut dyn FnMut() -> Result<(T, Option<ChangeRecord>), E>,
    ) -> Result<T, ConfirmError<E>> {
        super::block_on(self.confirmed_async(write))
    }

    /// [`SyncClient::confirmed`] as a future, its one implementation (docs/proposals/app-sync.md
    /// §4.3).
    ///
    /// # Errors
    /// As [`SyncClient::confirmed`].
    pub async fn confirmed_async<T, E>(
        &self,
        write: &mut dyn FnMut() -> Result<(T, Option<ChangeRecord>), E>,
    ) -> Result<T, ConfirmError<E>> {
        let _round = self.lock_round().await.map_err(ConfirmError::Sync)?;
        let mut report = SyncReport::default();
        self.pull(&mut report).await.map_err(ConfirmError::Sync)?;
        for _ in 0..ATTEMPTS {
            let (value, record) = write().map_err(ConfirmError::Write)?;
            let Some(record) = record else {
                return Ok(value);
            };
            match self.push_one(&record).await {
                Ok(Pushed::Committed) => {
                    // Committed: it counts (R-3.4.30). The pull only catches up, which the next
                    // round does too, so a failure of it does not undo the answer.
                    let _ = self.pull(&mut report).await;
                    return Ok(value);
                }
                Ok(Pushed::Nothing) if is_release(&record) => {
                    // A release whose file has nothing to push ends a claim that never reached
                    // the server either (it changed nothing in the file: made before a server
                    // was set, or before such claims were refused): it counts locally, its
                    // release note kept, as ending a local-only claim cannot let two devices
                    // both win (R-3.4.30; owner 2026-12-21, Q12 of
                    // docs/proposals/review-answers-2026-12-21.md).
                    return Ok(value);
                }
                Ok(Pushed::Nothing) => {
                    // Nothing reached the server, so nothing is confirmed (R-3.4.30): a claim
                    // that changes nothing in the file is refused before it writes
                    // ([`crate::session::Session::claim_for_server`]); anything else is put
                    // back and does not count.
                    self.put_back(&record).map_err(ConfirmError::Sync)?;
                    return Err(ConfirmError::Sync(SyncError::Unconfirmed(
                        record.path.to_string(),
                    )));
                }
                Ok(Pushed::Conflict) => {
                    // Someone else's version came first: ours does not count. Put it back,
                    // take theirs, decide again. If the log has nothing new, our bases are
                    // wrong: start from the head's files, as a round does (R-3.4.23).
                    self.put_back(&record).map_err(ConfirmError::Sync)?;
                    let before = self.state().map_err(ConfirmError::Sync)?.rev;
                    self.pull(&mut report).await.map_err(ConfirmError::Sync)?;
                    if self.state().map_err(ConfirmError::Sync)?.rev == before {
                        self.pull_from_head(&mut report)
                            .await
                            .map_err(ConfirmError::Sync)?;
                    }
                }
                Err(e) => {
                    self.put_back(&record).map_err(ConfirmError::Sync)?;
                    return Err(ConfirmError::Sync(e));
                }
            }
        }
        Err(ConfirmError::Sync(SyncError::Busy("claim".into())))
    }

    /// Pushes the local change of `record`'s file alone: [`Pushed::Committed`] when the server
    /// committed it, [`Pushed::Conflict`] when it refused it as out of date (a compare-and-swap
    /// conflict), [`Pushed::Nothing`] when the file has no change to push. A push that
    /// cannot reach the server is tried once more with the same saved change id, so a push
    /// the server committed but whose answer was lost is answered as committed (R-3.4.25).
    async fn push_one(&self, record: &ChangeRecord) -> Result<Pushed, SyncError> {
        let state = self.state()?;
        let path = record.path.as_str();
        // Without the contents: only this file's are read, below.
        let listed = self.list_changes(&state.bases, false)?.ops;
        // A merged file renamed since keeps its note at its new path (R-3.4.36).
        let moved = self.follow_renames(&state.merged_agents, &listed)?;
        if moved != state.merged_agents {
            let mut saved = state.clone();
            saved.merged_agents = moved;
            saved.save(self.vault().fs().as_ref())?;
        }
        let mut ops: Vec<Op> = listed
            .into_iter()
            .filter(|op| match op {
                Op::Put { path: p, .. } | Op::Delete { path: p, .. } => p.as_str() == path,
                Op::Rename { from, to, .. } => from.as_str() == path || to.as_str() == path,
            })
            .collect();
        if ops.is_empty() {
            // The file already is what the server has: nothing to push, nothing committed.
            return Ok(Pushed::Nothing);
        }
        let mut retried = false;
        for _ in 0..ATTEMPTS {
            let contents = self.read_contents(&mut ops)?;
            if ops.is_empty() {
                // The file changed again since it was listed: not the version decided on.
                return Ok(Pushed::Conflict);
            }
            if !self.upload(&ops, &contents).await?.is_empty() {
                // Too large for the server (R-3.4.22): it can never be committed.
                return Err(SyncError::Busy(path.to_owned()));
            }
            // The state as now, with the change id a lost answer left saved.
            let state = self.state()?;
            let change_id = self.change_id_for(&state, &ops)?;
            // An agent's claim is pushed as that agent (R-3.9.14); a file a pull merged an
            // agent's waiting work into names it as a co-author (R-3.4.36).
            let by = super::attribution::common_actor(&self.pushed_by(&ops, &state.merged_agents)?);
            let outcome = match self
                .push_credited(&ops, &change_id, &by, &mut Vec::new())
                .await
            {
                Err(e) if e.is_transient() && !retried => {
                    retried = true;
                    continue;
                }
                outcome => outcome.map_err(super::client::refused_write)?,
            };
            match outcome {
                PushOutcome::Committed(_) => {
                    self.committed(&ops)?;
                    return Ok(Pushed::Committed);
                }
                PushOutcome::Conflict(_) => {
                    self.clear_change_id()?;
                    return Ok(Pushed::Conflict);
                }
                PushOutcome::BlobsMissing(missing) => {
                    for hash in missing {
                        if let Some(content) = contents.get(&hash) {
                            self.put_blob(&hash, content).await?;
                        }
                    }
                }
            }
        }
        Err(SyncError::Busy(path.to_owned()))
    }

    /// Puts the version `record` replaced back, when the file still has the version it wrote
    /// (else another write came since, which stays): as the same actor, a claim's note turned
    /// into a release so history no longer shows it standing (R-3.3.79); a release's note
    /// turned back into the claim note before it, so the claim stands again as it did.
    fn put_back(&self, record: &ChangeRecord) -> Result<(), SyncError> {
        let vault = self.vault();
        let before = match &record.before {
            Some(hash) => Some(
                vault
                    .history()
                    .blob(hash)
                    .map_err(VaultError::Fs)?
                    .ok_or_else(|| SyncError::Busy(record.path.to_string()))?,
            ),
            None => None,
        };
        let after = record.after;
        let note = record
            .claim
            .as_deref()
            .and_then(|claim| match claim.action {
                ClaimAction::Claim => Some(ClaimNote {
                    action: ClaimAction::Release,
                    ..claim.clone()
                }),
                ClaimAction::Release => self.claim_before(record, claim),
            });
        match (note, before) {
            (Some(note), Some(bytes)) => {
                let text = String::from_utf8_lossy(&bytes).into_owned();
                match vault.write_claim(&record.path, &record.actor, 0, |current| {
                    if Some(ContentHash::of(current.as_bytes())) == after {
                        Ok(Some((text.clone(), note.clone())))
                    } else {
                        Err(())
                    }
                }) {
                    Err(crate::vault::RetryError::Vault(e)) => Err(e.into()),
                    // Written, or moved on since: then the later write stays.
                    Ok(_) | Err(_) => Ok(()),
                }
            }
            (_, before) => {
                // A conflict means a later write came since: it stays.
                vault.write(
                    &record.path,
                    after.as_ref(),
                    &before.map_or(NewContent::Delete, NewContent::Bytes),
                    &record.actor,
                )?;
                Ok(())
            }
        }
    }

    /// The claim note of `release`'s task that history had last before `record`, the release,
    /// when it is a claim: the claim the release ended.
    fn claim_before(&self, record: &ChangeRecord, release: &ClaimNote) -> Option<ClaimNote> {
        let records = self
            .vault()
            .history()
            .note_lineage(&record.path, Some(&record.id))
            .ok()?;
        records
            .iter()
            .rev()
            .find_map(|r| r.claim.as_deref().filter(|c| c.task == release.task))
            .filter(|c| c.action == ClaimAction::Claim)
            .cloned()
    }
}

/// Whether `record` is a release: its claim note ends a claim.
fn is_release(record: &ChangeRecord) -> bool {
    record
        .claim
        .as_deref()
        .is_some_and(|c| c.action == ClaimAction::Release)
}

/// Whether `e` means the server could not be reached (R-3.4.26's offline): a claim is then
/// refused, "can't claim while offline" (R-3.4.30).
#[must_use]
pub fn is_offline(e: &SyncError) -> bool {
    matches!(e, SyncError::Transport(t) if t.is_transient())
}
