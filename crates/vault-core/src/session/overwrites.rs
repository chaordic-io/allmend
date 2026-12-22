// SPDX-License-Identifier: AGPL-3.0-or-later
//! Overwrites in the Changes feed (R-3.3.81, R-3.10.32): an outside write that removed text
//! another author's recent change added is flagged on its feed entry, and Restore merges that
//! text back with the 3-way merge, keeping both (E13).

use super::Session;
use super::access::RETRIES;
use super::api::{ApplyResult, NoteMerge, Overwrite, OverwrittenChange};
use super::error::ApiError;
use crate::history::overwrite::{Found, OverwriteScan, Scan, all_present, confirmed, eligible};
use crate::history::{Actor, ChangeId, ChangeRecord, MergeNote, NoteNow};
use crate::merge::{MergeContext, MergeResult, merge3};
use crate::vault::{VaultError, WriteOutcome};

/// The text a restore writes (R-3.10.32): the overwritten changes' own edit, from `base` (the
/// version before the earliest of them) to `own` (that version with their edits only,
/// [`crate::history::overwrite::own_edit`], or, where those cannot be told apart, the version
/// the write replaced without the writer's own changes,
/// [`crate::history::overwrite::without_writers_own`]), merged onto `current` with the 3-way merge, so the
/// overwritten text comes back, nothing of the current text is lost, and text the writer
/// removed of its own is not brought back; what cannot be reconciled is kept both ways in a
/// conflict callout.
#[must_use]
pub fn restore_text(base: &str, own: &str, current: &str, ctx: &MergeContext) -> MergeResult {
    merge3(base, own, current, ctx)
}

impl Session {
    /// What record `r` overwrote, for its feed entry (R-3.10.32), from `scan` (one per feed
    /// read, so the log is indexed and each version read once): only an outside write to a
    /// note can have overwritten anything; `None` when it removed nobody's recent text, or
    /// history cannot tell (a version compacted away, a storage error: the entry is then
    /// shown without a flag, as before), or the note was deleted since, when there is nothing
    /// left to restore onto. The note is compared where it is now, across its renames and
    /// moves, from the log the scan indexed ([`OverwriteScan::note_now`]).
    pub(super) fn overwrite_of(
        &self,
        r: &ChangeRecord,
        scan: &mut OverwriteScan<'_>,
    ) -> Option<Overwrite> {
        if !eligible(r) {
            return None;
        }
        let Ok(Scan::Found(found)) = scan.of(&r.id) else {
            return None;
        };
        let NoteNow::At(path) = scan.note_now(&r.path, &r.id) else {
            return None;
        };
        // The note as it is on disk: the desktop's watcher records an outside write in history
        // on its own thread, so the feed can be read before this session has taken the file in,
        // and its parsed text would still hold what the write removed.
        let on_disk = self
            .vault
            .fs()
            .read(&path)
            .ok()
            .flatten()
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
        let current = on_disk
            .as_deref()
            .unwrap_or_else(|| self.notes.get(&path).map_or("", |n| n.source()));
        let lines: Vec<String> = found
            .changes
            .iter()
            .flat_map(|o| o.lines.iter().cloned())
            .collect();
        // Back when every line is in the note again (a restore, by hand, or a callout), or
        // when restoring would change nothing (a task's change merged back in another form).
        let restored = all_present(&lines, current) || !confirmed(&found.base, &found.own, current);
        Some(Overwrite {
            restored,
            changes: found
                .changes
                .into_iter()
                .map(|o| OverwrittenChange {
                    id: o.id,
                    actor: o.actor,
                    at: o.time.to_string(),
                })
                .collect(),
        })
    }

    /// Restores what the outside write `change` overwrote (R-3.10.32), as `actor`: the
    /// overwritten changes' own edit (their edits from the version before the earliest of them,
    /// without the changes in between, [`crate::history::overwrite::own_edit`]) is merged onto
    /// the note's current text with the 3-way merge, so both
    /// the overwritten text and everything written since are kept; what the merge cannot
    /// reconcile it keeps both ways in a conflict callout, which the result names. The note is
    /// followed across its renames and moves since the write, so the merge lands on it where
    /// it is now ([`crate::history::History::note_now`]). A note the write removed is written
    /// again. Restoring text that is back already writes nothing.
    ///
    /// # Errors
    /// `invalid` for a change that overwrote nothing (an inside write, a change to a file that
    /// is no note, or not a change id); `notFound` for an
    /// unknown change; `conflict` when a version it needs is no longer in history, the note
    /// was deleted since (nothing is written), or the note kept changing; storage errors.
    pub fn restore(&mut self, change: &str, actor: &Actor) -> Result<ApplyResult, ApiError> {
        let id = ChangeId::parse(change).map_err(|e| ApiError::invalid(e.to_string()))?;
        let history = self.vault.history();
        let record = history
            .get(&id)
            .map_err(VaultError::Fs)?
            .ok_or_else(|| ApiError::not_found(format!("no change `{id}`")))?;
        let found = match history
            .overwrite_scan(self.vault.config().overwrite_window())
            .of(&id)
            .map_err(VaultError::Fs)?
        {
            Scan::Found(found) => found,
            Scan::Nothing => {
                return Err(ApiError::invalid(format!(
                    "the change `{id}` replaced no other author's recent text"
                )));
            }
            Scan::Missing => {
                return Err(ApiError::conflict(
                    "the overwritten version is no longer in history",
                ));
            }
        };
        let Found {
            base, own, theirs, ..
        } = found;
        let path = match history
            .note_now(&record.path, &id)
            .map_err(VaultError::Fs)?
        {
            NoteNow::At(path) => path,
            NoteNow::Deleted => return Err(ApiError::conflict("the note was deleted since")),
        };
        let ctx = self.merge_context(&path, actor, true);
        for _ in 0..=RETRIES {
            let current = self.vault.read(&path)?;
            let (expected, merged) = match &current {
                Some(cur) => (
                    Some(cur.hash),
                    restore_text(&base, &own, &cur.content, &ctx),
                ),
                // The write removed the note: it comes back as the write found it.
                None => (None, restore_text("", &theirs, "", &ctx)),
            };
            if current.as_ref().map(|c| c.content.as_str()) == Some(merged.text.as_str()) {
                return Ok(ApplyResult::default());
            }
            // The losing values of a winner rule go into the record, as a sync merge's do
            // (R-3.4.24).
            let note = MergeNote {
                resolutions: merged.resolutions.clone(),
                dropped_duplicates: merged.dropped_duplicates.clone(),
            };
            let outcome =
                self.vault
                    .write_merge(&path, expected.as_ref(), &merged.text, actor, &note)?;
            self.reread_written(std::slice::from_ref(&path));
            match outcome {
                WriteOutcome::Written(r) => {
                    let mut result = ApplyResult::default();
                    result.record(&r);
                    if !merged.conflicts.is_empty() {
                        result.merges.push(NoteMerge {
                            path: path.clone(),
                            conflicts: merged.conflicts,
                        });
                    }
                    return Ok(result);
                }
                WriteOutcome::Unchanged { .. } => return Ok(ApplyResult::default()),
                WriteOutcome::Conflict { .. } => {}
            }
        }
        Err(ApiError::conflict(
            "the note kept changing while it was restored; try again",
        ))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use crate::merge::SideInfo;
    use crate::paths::VaultPath;
    use proptest::prelude::*;

    fn ctx() -> MergeContext {
        let at = jiff::Timestamp::from_second(1_800_000_000).unwrap();
        MergeContext {
            path: VaultPath::new("a.md").unwrap(),
            local: SideInfo {
                actor: "app".into(),
                at,
            },
            remote: SideInfo {
                actor: "agent:claude".into(),
                at,
            },
            time_zone: jiff::tz::TimeZone::UTC,
        }
    }

    fn lines() -> impl Strategy<Value = Vec<String>> {
        prop::collection::vec(
            prop_oneof![
                Just("# Plan".to_owned()),
                Just("- [ ] A".to_owned()),
                Just("- [x] B @id(t-bbb1)".to_owned()),
                Just("Some text".to_owned()),
                Just(String::new()),
                "[a-d ]{1,6}"
            ],
            0..7,
        )
    }

    fn join(lines: &[String]) -> String {
        lines.iter().fold(String::new(), |mut text, l| {
            text.push_str(l);
            text.push('\n');
            text
        })
    }

    proptest! {
        #[test]
        fn r_3_10_32_restore_never_loses_either_side(base in lines(), added in lines(), at in 0usize..8, stale in lines(), cut in 0usize..8) {
            // R-3.10.32, E13: Sam added lines to the base; an outside write, made from the
            // base, replaced the file. Restoring keeps every line of the current text and
            // every line Sam added (in the text or in a conflict callout).
            let at = at.min(base.len());
            let mut sams = base.clone();
            for (i, l) in added.iter().enumerate() {
                sams.insert(at + i, format!("{l} sam"));
            }
            let cut = cut.min(base.len());
            let mut current: Vec<String> = base[..cut].to_vec();
            current.extend(stale.iter().map(|l| format!("{l} out")));
            let (v0, v1, v2) = (join(&base), join(&sams), join(&current));
            let merged = restore_text(&v0, &v1, &v2, &ctx());
            for line in v2.lines().chain(added.iter().map(|l| format!("{l} sam")).collect::<Vec<_>>().iter().map(String::as_str)) {
                if line.trim().is_empty() {
                    continue;
                }
                prop_assert!(merged.text.contains(line.trim_end()), "lost {line:?}: {}", merged.text);
            }
        }
    }
}
