// SPDX-License-Identifier: AGPL-3.0-or-later
//! Undoing many changes at once (R-3.10.42; docs/proposals/version-history.md step 3, §Q-a 4 (a)
//! and 6 (a)): an actor's changes since a time, or a list of changes, newest first, each through
//! the one-change undo (R-3.10.7). What is clean is undone; the rest is reported and left as it
//! is, never written with a conflict callout. A dry run reports the same without writing.
//!
//! An agent undoes only its own changes: the session refuses anything else before writing.

use std::collections::{HashMap, HashSet};

use jiff::Timestamp;

use super::Session;
use super::access::{SessionError, clean_undo};
use super::api::{BulkUndo, SkipReason, SkippedChange, UndoSince, UndoneChange};
use super::error::ApiError;
use crate::history::{Actor, ChangeFilter, ChangeId, ChangeOp, ChangeRecord};
use crate::merge::SideInfo;
use crate::model::fold::eq_folded;
use crate::paths::VaultPath;
use crate::vault::{ContentHash, UndoOutcome, VaultError};

/// What undoing one change would do, worked out on the texts as they are (or, in a dry run, as
/// the earlier undos of the run left them).
enum Plan {
    /// Leave it, for this reason.
    Skip(SkipReason, Option<String>),
    /// Undo it: the files' texts after (`None`: removed), and whether it merges onto newer text.
    Write {
        texts: Vec<(VaultPath, Option<Vec<u8>>)>,
        merged: bool,
    },
}

/// The files' texts as a run sees them: read once, then as its undos leave them; and, in a dry
/// run, the files its undos would have written (their last writer is then the run's actor).
#[derive(Default)]
struct Texts(HashMap<VaultPath, Option<Vec<u8>>>, HashSet<VaultPath>);

impl Texts {
    fn get(&mut self, s: &Session, path: &VaultPath) -> Result<Option<Vec<u8>>, VaultError> {
        if let Some(t) = self.0.get(path) {
            return Ok(t.clone());
        }
        let t = s.vault.fs().read(path)?;
        self.0.insert(path.clone(), t.clone());
        Ok(t)
    }
}

/// Whether `actor` made `record`: an agent in any letter case of its name (R-3.3.88), by the
/// same rule the History panel groups a sitting with ([`crate::history::same_author`]).
fn made_by(actor: &Actor, record: &ChangeRecord) -> bool {
    crate::history::same_author(actor, &record.actor)
}

/// An agent may take back only its own changes (§Q-a 6 (a)): the first of `records` someone
/// else made is refused. Anyone else may take back any.
pub(super) fn check_own<'a>(
    actor: &Actor,
    records: impl IntoIterator<Item = &'a ChangeRecord>,
) -> Result<(), ApiError> {
    if !matches!(actor, Actor::Agent(_)) {
        return Ok(());
    }
    match records.into_iter().find(|r| !made_by(actor, r)) {
        Some(r) => Err(ApiError::not_own_change(&r.id, &r.actor)),
        None => Ok(()),
    }
}

fn time(s: &str, field: &'static str) -> Result<Timestamp, ApiError> {
    s.parse::<Timestamp>().map_err(|e| {
        ApiError::invalid(format!("`{s}` is not an RFC 3339 time: {e}")).with_field(field)
    })
}

/// Whether an undo of `id` stands: some change undid it and was not undone in turn.
fn is_undone(undos: &HashMap<String, Vec<String>>, id: &str) -> bool {
    undos
        .get(id)
        .is_some_and(|us| us.iter().any(|u| !is_undone(undos, u)))
}

impl Session {
    /// Whether `actor` may undo the change `id` (R-3.10.42): an agent only its own, anyone else
    /// any. A change history doesn't have is left to the undo to report.
    ///
    /// # Errors
    /// `invalid` with [`super::Refusal::NotOwnChange`] for an agent and another's change;
    /// storage errors.
    pub fn may_undo(&self, id: &ChangeId, actor: &Actor) -> Result<(), ApiError> {
        if !matches!(actor, Actor::Agent(_)) {
            return Ok(());
        }
        let record = self.vault.history().get(id).map_err(VaultError::Fs)?;
        check_own(actor, record.iter())
    }

    /// Undoes `request`'s changes as `actor`, newest first (R-3.10.42): each the way
    /// [`Session::undo`] does, onto newer text only where the 3-way merge is clean; a change
    /// that can't be undone cleanly, is undone already, or whose text history no longer has is
    /// reported and left. With `dry_run` nothing is written and the report says what a run now
    /// would do. An agent may undo only its own changes: naming any other actor or a kind is
    /// refused, nothing written.
    ///
    /// # Errors
    /// `invalid` for a bad time, an unknown kind, neither an actor nor a kind, or an agent
    /// naming another; storage errors reading history.
    pub fn undo_since(
        &mut self,
        request: &UndoSince,
        actor: &Actor,
        dry_run: bool,
    ) -> Result<BulkUndo, ApiError> {
        let since = time(&request.since, "since")?;
        let until = match request.until.as_deref() {
            Some(u) => time(u, "until")?,
            None => self.vault.clock().now(),
        };
        if request.actor.is_none() && request.actor_kind.is_none() {
            return Err(ApiError::invalid(
                "name an actor or a kind of actor whose changes to undo",
            )
            .with_field("actor"));
        }
        let kind = super::actor_kind_filter(request.actor_kind.as_deref())?;
        if let Actor::Agent(me) = actor {
            let own = request.actor_kind.is_none()
                && matches!(&request.actor, Some(Actor::Agent(a)) if eq_folded(a, me));
            if !own {
                let named = request.actor.as_ref().map_or_else(
                    || request.actor_kind.clone().unwrap_or_default(),
                    ToString::to_string,
                );
                return Err(ApiError::invalid(format!(
                    "`{actor}` may undo only its own changes: pass `actor` `{actor}` and no kind"
                ))
                .with_field("actor")
                .with_refusal(super::Refusal::NotOwnActor { actor: named }));
            }
        }
        let history = self.vault.history();
        history.refresh().map_err(VaultError::Fs)?;
        let targets: Vec<ChangeRecord> = history
            .list(&ChangeFilter {
                since: Some(since),
                actor: request.actor.clone(),
                path: None,
            })
            .map_err(VaultError::Fs)?
            .into_iter()
            .filter(|r| r.time <= until && kind.is_none_or(|k| k(&r.actor)))
            .collect();
        self.undo_records(targets, actor, dry_run, until)
    }

    /// Undoes the changes `changes` as `actor`, newest first, as [`Session::undo_since`] does
    /// (R-3.10.42): what "Undo" after a bulk undo takes back with the undo's own changes.
    ///
    /// # Errors
    /// `invalid` for an id of another form or another actor's change asked by an agent;
    /// `notFound` for a change history doesn't have; nothing is written then.
    pub fn undo_changes(
        &mut self,
        changes: &[String],
        actor: &Actor,
        dry_run: bool,
    ) -> Result<BulkUndo, ApiError> {
        let history = self.vault.history();
        history.refresh().map_err(VaultError::Fs)?;
        let mut targets = Vec::with_capacity(changes.len());
        for c in changes {
            let id = ChangeId::parse(c).map_err(|e| ApiError::invalid(e.to_string()))?;
            let record = history
                .get(&id)
                .map_err(VaultError::Fs)?
                .ok_or_else(|| ApiError::not_found(format!("history has no change `{id}`")))?;
            targets.push(record);
        }
        let now = self.vault.clock().now();
        let until = targets.iter().map(|r| r.time).max().unwrap_or(now);
        self.undo_records(targets, actor, dry_run, until)
    }

    /// The run: `targets` newest first (in history's order), each planned against the texts as
    /// the run has left them, then undone (or, in a dry run, only noted).
    fn undo_records(
        &mut self,
        mut targets: Vec<ChangeRecord>,
        actor: &Actor,
        dry_run: bool,
        until: Timestamp,
    ) -> Result<BulkUndo, ApiError> {
        check_own(actor, &targets)?;
        let all = self.vault.history().records().map_err(VaultError::Fs)?;
        let order: HashMap<&ChangeId, usize> =
            all.iter().enumerate().map(|(i, r)| (&r.id, i)).collect();
        targets.sort_by_key(|r| std::cmp::Reverse(order.get(&r.id).copied()));
        targets.dedup_by(|a, b| a.id == b.id);
        let mut undos: HashMap<String, Vec<String>> = HashMap::new();
        for r in &all {
            if let Some(u) = &r.undoes {
                undos
                    .entry(u.to_string())
                    .or_default()
                    .push(r.id.to_string());
            }
        }
        drop(order);
        let mut texts = Texts::default();
        let mut report = BulkUndo {
            vault: self.id.clone(),
            dry_run,
            until: until.to_string(),
            undone: Vec::new(),
            skipped: Vec::new(),
        };
        let skip = |r: &ChangeRecord, reason, message| SkippedChange {
            change: r.id.clone(),
            actor: r.actor.clone(),
            at: r.time.to_string(),
            op: r.op,
            path: r.path.clone(),
            reason,
            message,
        };
        for (n, r) in targets.iter().enumerate() {
            if is_undone(&undos, r.id.as_str()) {
                report
                    .skipped
                    .push(skip(r, SkipReason::AlreadyUndone, None));
                continue;
            }
            let plan = match self.plan(r, actor, &mut texts) {
                Ok(p) => p,
                Err(e) => Plan::Skip(SkipReason::Failed, Some(e.to_string())),
            };
            let (texts_after, merged) = match plan {
                Plan::Skip(reason, message) => {
                    report.skipped.push(skip(r, reason, message));
                    continue;
                }
                Plan::Write { texts, merged } => (texts, merged),
            };
            let undo = if dry_run {
                for (p, t) in texts_after {
                    texts.1.insert(p.clone());
                    texts.0.insert(p, t);
                }
                undos
                    .entry(r.id.to_string())
                    .or_default()
                    .push(format!("dry-run-{n}"));
                None
            } else {
                // The files are read again from now on: what the write left is what counts.
                for (p, _) in &texts_after {
                    texts.0.remove(p);
                }
                match self.undo_written(r, actor) {
                    Ok(u) => {
                        undos
                            .entry(r.id.to_string())
                            .or_default()
                            .push(u.to_string());
                        Some(u)
                    }
                    Err((reason, message)) => {
                        report.skipped.push(skip(r, reason, message));
                        continue;
                    }
                }
            };
            report.undone.push(UndoneChange {
                change: r.id.clone(),
                actor: r.actor.clone(),
                at: r.time.to_string(),
                op: r.op,
                path: r.path.clone(),
                from: r.from.clone(),
                undo,
                merged,
            });
        }
        Ok(report)
    }

    /// Undoes `r` as planned: the undo's change, or why it was left after all (the file
    /// changed between the plan and the write, its text gone, a failed write).
    fn undo_written(
        &mut self,
        r: &ChangeRecord,
        actor: &Actor,
    ) -> Result<ChangeId, (SkipReason, Option<String>)> {
        match self.undo_change(&r.id, actor) {
            Ok(UndoOutcome::Undone(u) | UndoOutcome::Merged(u)) => Ok(u.id),
            Ok(UndoOutcome::MovedOn { .. }) => Err((SkipReason::MovedOn, None)),
            Err(SessionError::Vault(VaultError::MissingBlob(_))) => {
                Err((SkipReason::Unavailable, None))
            }
            Err(e) => Err((SkipReason::Failed, Some(e.to_string()))),
        }
    }

    /// What undoing `r` would do to the texts as `texts` has them: the same checks
    /// [`crate::vault::Vault::undo_with`] makes, so a dry run says what the run does. A file
    /// removed since a change that left it is not brought back by a merge (it would come back
    /// as a fragment): that is `moved_on`.
    fn plan(&self, r: &ChangeRecord, actor: &Actor, texts: &mut Texts) -> Result<Plan, ApiError> {
        let history = self.vault.history();
        let blob = |h: Option<&ContentHash>| -> Result<Option<Option<Vec<u8>>>, ApiError> {
            match h {
                None => Ok(Some(None)),
                Some(h) => Ok(history.blob(h).map_err(VaultError::Fs)?.map(Some)),
            }
        };
        let current = texts.get(self, &r.path)?;
        let current_hash = current.as_deref().map(ContentHash::of);
        if r.op == ChangeOp::Rename {
            let Some(from) = &r.from else {
                return Ok(Plan::Skip(SkipReason::Unavailable, None));
            };
            let case_only = from.case_key() == r.path.case_key();
            let free = case_only || texts.get(self, from)?.is_none();
            return Ok(
                if current_hash.is_some() && current_hash == r.after && free {
                    Plan::Write {
                        texts: vec![(r.path.clone(), None), (from.clone(), current)],
                        merged: false,
                    }
                } else {
                    Plan::Skip(SkipReason::MovedOn, None)
                },
            );
        }
        if r.before == r.after {
            return Ok(Plan::Skip(SkipReason::AlreadyUndone, None));
        }
        let (Some(before), Some(after)) = (blob(r.before.as_ref())?, blob(r.after.as_ref())?)
        else {
            return Ok(Plan::Skip(SkipReason::Unavailable, None));
        };
        if current_hash == r.after {
            return Ok(Plan::Write {
                texts: vec![(r.path.clone(), before)],
                merged: false,
            });
        }
        let Some(current) = current else {
            return Ok(Plan::Skip(SkipReason::MovedOn, None));
        };
        let text = |b: Option<&[u8]>| String::from_utf8_lossy(b.unwrap_or_default()).into_owned();
        let mut ctx = self.merge_context(&r.path, actor, false);
        if texts.1.contains(&r.path) {
            // A dry run's earlier undo of this file: the run would be its last writer.
            ctx.local = SideInfo {
                actor: actor.to_string(),
                at: self.vault.clock().now(),
            };
        }
        let merged = clean_undo(
            &text(before.as_deref()),
            &text(after.as_deref()),
            &text(Some(&current)),
            &ctx,
        );
        Ok(match merged {
            // Already as the undo would leave it: someone took the change back by hand.
            Some(m) if m.as_bytes() == current.as_slice() => {
                Plan::Skip(SkipReason::AlreadyUndone, None)
            }
            Some(m) => Plan::Write {
                texts: vec![(r.path.clone(), Some(m.into_bytes()))],
                merged: true,
            },
            None => Plan::Skip(SkipReason::MovedOn, None),
        })
    }
}
