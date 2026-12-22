// SPDX-License-Identifier: AGPL-3.0-or-later
//! Overwrite detection (R-3.3.81; docs/proposals/agent-collaboration.md "Direct edits to the
//! markdown files"): an outside write (the watcher's `external`, an agent's attributed write)
//! that removes text another author's recent change added is flagged in the Changes feed, so
//! the person can restore it (R-3.10.32).
//!
//! Detection compares versions history already keeps (R-3.3.9): the lines the write removed
//! (its before-version's lines missing from its after-version, counted as a multiset) are
//! attributed, newest change first, to the change that added them (lines in its after-version
//! that its before-version lacks). Each step is one pass over each version's lines with a hash
//! map, so the work grows with the size of the versions, never with its square, and a big note
//! costs a few passes (docs/decisions/2026-11-29-overwrite-detection-compares-line-multisets-of-versions-hist.md).

use std::collections::HashMap;

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use super::{Actor, ChangeId, ChangeOp, ChangeRecord, History, NoteNow};
use crate::merge::{MergeContext, SideInfo, merge3, undo3};
use crate::paths::VaultPath;
use crate::vault::{ContentHash, FsError};

/// A change whose added text an outside write removed (R-3.3.81).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Overwritten {
    /// The change.
    pub id: ChangeId,
    /// Who made it.
    pub actor: Actor,
    /// When, RFC 3339 in UTC.
    #[serde(with = "super::timestamp_text")]
    pub time: Timestamp,
    /// Its before-version (`None`: it created the file): the base a restore merges from.
    pub before: Option<ContentHash>,
    /// The lines of it the write removed, each once, in the change's order.
    pub lines: Vec<String>,
}

/// The lines R-3.3.81 counts: a text's non-blank lines, line terminators and trailing
/// whitespace ignored. The scorecards count reworked lines by the same rule (R-3.2.43).
pub(crate) fn counted_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty())
}

/// A text's [`counted_lines`], counted.
fn line_counts(text: &str) -> HashMap<&str, i64> {
    let mut counts = HashMap::new();
    for line in counted_lines(text) {
        *counts.entry(line).or_insert(0) += 1;
    }
    counts
}

/// The lines `after` has more often than `before` (each with how many more), in `after`'s order.
fn added<'a>(before: &str, after: &'a str) -> Vec<(&'a str, i64)> {
    let had = line_counts(before);
    let mut now = line_counts(after);
    let mut out = Vec::new();
    for line in after.lines() {
        let line = line.trim_end();
        if let Some(n) = now.remove(line) {
            let more = n - had.get(line).copied().unwrap_or(0);
            if more > 0 {
                out.push((line, more));
            }
        }
    }
    out
}

/// Whether `actor`'s writes are outside writes, the ones detection looks at (R-3.3.81): the
/// watcher's (`external`) and agents' attributed writes.
#[must_use]
pub fn is_outside(actor: &Actor) -> bool {
    matches!(actor, Actor::External | Actor::Agent(_))
}

/// One earlier change to the same file, with its versions' texts (`None`: absent).
#[derive(Debug, Clone, Copy)]
pub struct Earlier<'a> {
    /// The change.
    pub record: &'a ChangeRecord,
    /// Its before-version's text.
    pub before: Option<&'a str>,
    /// Its after-version's text.
    pub after: Option<&'a str>,
}

/// The changes whose added lines a write by `writer` from `before` to `after` removed
/// (R-3.3.81), given the earlier changes to the file, newest first. Each removed line is put
/// down to the newest change that added it; a line `writer` added last is its own, and is never
/// flagged. `system`'s changes are the core's own (R-3.1.47 makes them again), and a change that
/// created the file has no older copy to have been written from: neither is flagged. Pure: the
/// caller picks the changes (same file, inside the window) and confirms them
/// ([`confirmed`]).
#[must_use]
pub fn overwritten(
    writer: &Actor,
    before: &str,
    after: &str,
    earlier: &[Earlier<'_>],
) -> Vec<Overwritten> {
    // What the write removed, counted.
    let mut removed: HashMap<&str, i64> = added(after, before).into_iter().collect();
    let mut out: Vec<Overwritten> = Vec::new();
    for e in earlier {
        if removed.is_empty() {
            break;
        }
        let Some(after_text) = e.after else {
            continue;
        };
        let mut lines = Vec::new();
        for (line, more) in added(e.before.unwrap_or(""), after_text) {
            let Some(left) = removed.get_mut(line) else {
                continue;
            };
            let taken = more.min(*left);
            *left -= taken;
            if *left == 0 {
                removed.remove(line);
            }
            lines.push(line.to_owned());
        }
        // A change that created the file is never overwritten: nobody can have written from
        // a copy older than the file itself.
        let flagged = !lines.is_empty()
            && e.record.actor != *writer
            && e.record.actor != Actor::System
            && e.record.op == ChangeOp::Modify;
        if flagged {
            out.push(Overwritten {
                id: e.record.id.clone(),
                actor: e.record.actor.clone(),
                time: e.record.time,
                before: e.record.before,
                lines,
            });
        }
    }
    out.reverse();
    out
}

/// Whether a write really left out the overwritten changes (R-3.3.81): merging their own edit
/// (from `from` to `to`, [`own_edit`]) onto `onto` (the write's after-version; for the feed's
/// `restored`, the note's current text) would change it. A write that kept their change in
/// another form (a task they added, edited in place; a task they ticked, given a due date too)
/// merges to itself and is not an overwrite. Runs only for a write the line count flagged, so
/// the merge's diff never runs on an unflagged write.
#[must_use]
pub fn confirmed(from: &str, to: &str, onto: &str) -> bool {
    merge3(from, to, onto, &neutral_context()).text != onto
}

/// The overwritten changes' own edit as one pair of texts (R-3.3.81, R-3.10.32), from
/// `flagged` (oldest first, never empty): the version before the earliest of them, and that
/// version with their edits, and no one else's, made in order. Changes in between that are
/// not flagged (the writer's own, above all) are left out, so neither the confirming merge nor
/// Restore replays them: a writer that removed its own text is not flagged for it, and Restore
/// never brings it back.
///
/// A run of flagged changes with nothing in between (each one's before-version the previous
/// one's after-version) is exactly its first before- and last after-version, with no merge.
/// A later run is put onto the edit so far with the 3-way merge (from its before- to its
/// after-version), which keeps both sides' text (E13); once one has been merged, every change
/// after it is merged too, contiguous or not, so no after-version brings the changes in
/// between back. Where that merge would have to choose
/// (a conflict callout, or a winner rule on a task's field, because a change in between
/// edited the same lines), `None`: the caller then falls back to the whole range, the version
/// before the earliest of them to the write's before-version with the writer's own changes in
/// between taken out ([`without_writers_own`]), which also never loses their text.
#[must_use]
pub fn own_edit(flagged: &[Earlier<'_>]) -> Option<(String, String)> {
    let (first, rest) = flagged.split_first()?;
    let mut to = first.after.unwrap_or("").to_owned();
    let mut last = first.record.after;
    // Whether `to` is still exactly the version `last` names: true until the first merge, which
    // leaves the changes in between out. From then on a contiguous change is merged too, as
    // taking its after-version would bring them back (review vault-core-vault-history#1).
    let mut exact = true;
    for e in rest {
        let after = e.after.unwrap_or("");
        if exact && e.record.before == last {
            after.clone_into(&mut to);
        } else {
            let merged = merge3(e.before.unwrap_or(""), after, &to, &neutral_context());
            if !merged.conflicts.is_empty() || !merged.resolutions.is_empty() {
                return None;
            }
            to = merged.text;
            exact = false;
        }
        last = e.record.after;
    }
    Some((first.before.unwrap_or("").to_owned(), to))
}

/// The whole range's end, `text` (the write's before-version), with the `writer`'s own changes
/// in `between` (the changes after the earliest overwritten one, newest first) taken out, each
/// undone with the 3-way merge (R-3.3.81, R-3.10.32; review question Q15,
/// docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md): the fallback
/// when [`own_edit`] cannot tell the overwritten changes' own edits apart, so a writer that
/// removed its own text is still not flagged for it, and Restore does not bring it back. A
/// change whose undoing would have to choose (a conflict callout or a winner rule: an
/// overwritten change built on its lines, a recurrence duplicate of theirs it would drop)
/// stays in, so nothing of theirs is lost (E13).
#[must_use]
pub fn without_writers_own(writer: &Actor, text: &str, between: &[Earlier<'_>]) -> String {
    let mut out = text.to_owned();
    for e in between.iter().filter(|e| e.record.actor == *writer) {
        // The same cleanliness rule as session Undo ([`crate::merge::MergeResult::is_clean_undo`], R-3.10.7), which also
        // refuses an undo that would drop a recurrence duplicate of theirs (review
        // vault-core-vault-history#2), plus no winner rule: a losing value is not kept.
        let undone = undo3(
            e.before.unwrap_or(""),
            e.after.unwrap_or(""),
            &out,
            &neutral_context(),
        );
        if undone.is_clean_undo() && undone.resolutions.is_empty() {
            out = undone.text;
        }
    }
    out
}

/// A merge context for comparing texts only: no callout it writes is ever kept.
fn neutral_context() -> MergeContext {
    let side = || SideInfo {
        actor: Actor::External.to_string(),
        at: Timestamp::UNIX_EPOCH,
    };
    MergeContext {
        path: crate::paths::VaultPath::new("overwrite.md").unwrap_or_else(|_| unreachable!()),
        local: side(),
        remote: side(),
        time_zone: jiff::tz::TimeZone::UTC,
    }
}

/// Whether every line of `lines` is in `text` (R-3.10.32): the overwritten text is back.
#[must_use]
pub fn all_present(lines: &[String], text: &str) -> bool {
    let have = line_counts(text);
    lines.iter().all(|l| have.contains_key(l.as_str()))
}

/// Whether record `r` can have overwritten anything (R-3.3.81): an outside write that
/// modified or removed a note. Detection and Restore (R-3.10.32) both start from it, so a
/// change the feed never flags is never restored either.
#[must_use]
pub fn eligible(r: &ChangeRecord) -> bool {
    is_outside(&r.actor)
        && matches!(r.op, ChangeOp::Modify | ChangeOp::Delete)
        && r.path.is_markdown()
}

/// What an outside write overwrote (R-3.3.81), with the texts Restore merges (R-3.10.32).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The changes it replaced, oldest first; never empty.
    pub changes: Vec<Overwritten>,
    /// Where their own edit starts: the version before the earliest of them ([`own_edit`]).
    pub base: String,
    /// Their own edit made on [`Self::base`] ([`own_edit`]): what Restore merges onto the
    /// note's current text.
    pub own: String,
    /// The write's before-version: the version it replaced, which Restore writes again when
    /// the write removed the note.
    pub theirs: String,
}

/// What [`OverwriteScan::of`] found for one change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scan {
    /// It replaced nobody's recent text: not an outside write to a note, no earlier change in
    /// the window, a window of zero, or nothing of theirs removed.
    Nothing,
    /// It replaced these changes.
    Found(Found),
    /// A version it needs is no longer kept (compacted away, R-3.3.12): history cannot tell.
    Missing,
}

/// Overwrite detection for several changes at once (a page of the Changes feed): the log is
/// indexed once and each version is read once, however many entries share it (R-3.3.81).
/// It reads the log as of the last [`History::refresh`].
pub struct OverwriteScan<'h> {
    history: &'h History,
    window: SignedDuration,
    /// Each record's position in the log, built on first use.
    index: Option<HashMap<ChangeId, usize>>,
    /// Versions read so far (`None`: no longer kept).
    texts: HashMap<ContentHash, Option<String>>,
}

impl History {
    /// A scan for overwrites (R-3.3.81) looking back `window` from each write. Call
    /// [`History::refresh`] first.
    #[must_use]
    pub fn overwrite_scan(&self, window: SignedDuration) -> OverwriteScan<'_> {
        OverwriteScan {
            history: self,
            window,
            index: None,
            texts: HashMap::new(),
        }
    }
}

impl OverwriteScan<'_> {
    /// Record `id`'s position in `records` (the log as of the last refresh), from the index.
    /// The index stays right while the log only grows; after a rewrite (compaction by
    /// another process) the cached position no longer holds `id`, and it is built again.
    fn position(&mut self, records: &[ChangeRecord], id: &ChangeId) -> Option<usize> {
        let indexed = self.index.as_ref().and_then(|i| i.get(id)).copied();
        if let Some(at) = indexed.filter(|&at| records.get(at).is_some_and(|r| r.id == *id)) {
            return Some(at);
        }
        let index: HashMap<ChangeId, usize> = records
            .iter()
            .enumerate()
            .map(|(i, r)| (r.id.clone(), i))
            .collect();
        let at = index.get(id).copied();
        self.index = Some(index);
        at
    }

    /// The record `id` and the earlier changes of the note at its path inside the window,
    /// newest first; `None` when there is no such record, or it is not [`eligible`]. The walk
    /// back ends where the note arrived at the path (moved or renamed onto it: like a change
    /// that created it, its arrival is never replaced, and what was at the path before is
    /// another note's), and where a file at the path was removed or moved away from it.
    fn records(&mut self, id: &ChangeId) -> Option<(ChangeRecord, Vec<ChangeRecord>)> {
        let history = self.history;
        let state = history.state();
        let records = &state.records;
        let at = self.position(records, id)?;
        let write = &records[at];
        if self.window.is_zero() || !eligible(write) {
            return None;
        }
        let since = write
            .time
            .checked_sub(self.window)
            .unwrap_or(Timestamp::MIN);
        let mut earlier = Vec::new();
        for r in records[..at].iter().rev().take_while(|r| r.time >= since) {
            if r.path == write.path {
                if r.from.is_some() || r.after.is_none() {
                    break;
                }
                earlier.push(r.clone());
            } else if r.from.as_ref() == Some(&write.path) {
                break;
            }
        }
        Some((write.clone(), earlier))
    }

    /// Where the note record `id` wrote at `path` is now, from the log this scan indexed
    /// (R-3.10.32): as [`History::note_now`], without reading the log again, so a feed read
    /// costs no storage read per flagged entry. With no record `id`, the note is at `path`.
    pub fn note_now(&mut self, path: &VaultPath, id: &ChangeId) -> NoteNow {
        let history = self.history;
        let state = history.state();
        match self.position(&state.records, id) {
            Some(at) => super::note_now_from(&state.records, at, path),
            None => NoteNow::At(path.clone()),
        }
    }

    /// Reads the version `hash` once per scan; false when it is no longer kept.
    fn load(&mut self, hash: ContentHash) -> Result<bool, FsError> {
        if !self.texts.contains_key(&hash) {
            let text = self
                .history
                .blob(&hash)?
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
            self.texts.insert(hash, text);
        }
        Ok(self.texts.get(&hash).is_some_and(Option::is_some))
    }

    /// The text of version `hash`, read once per scan; `None` when it can't be read (the
    /// Changes feed's activity reads through this, R-3.10.35).
    pub fn text(&mut self, hash: ContentHash) -> Option<String> {
        match self.load(hash) {
            Ok(true) => self.texts.get(&hash).cloned().flatten(),
            Ok(false) | Err(_) => None,
        }
    }

    /// What change `id` overwrote (R-3.3.81): the earlier changes to the same note at most
    /// the window before it whose added text it removed, confirmed by the merge.
    ///
    /// # Errors
    /// Storage errors.
    pub fn of(&mut self, id: &ChangeId) -> Result<Scan, FsError> {
        let Some((write, earlier)) = self.records(id) else {
            return Ok(Scan::Nothing);
        };
        if earlier.is_empty() {
            return Ok(Scan::Nothing);
        }
        let hashes: Vec<ContentHash> = earlier
            .iter()
            .flat_map(|r| [r.before, r.after])
            .chain([write.before, write.after])
            .flatten()
            .collect();
        for hash in hashes {
            if !self.load(hash)? {
                return Ok(Scan::Missing);
            }
        }
        let texts = &self.texts;
        let text =
            |h: Option<ContentHash>| h.and_then(|h| texts.get(&h)).and_then(Option::as_deref);
        let earlier: Vec<Earlier<'_>> = earlier
            .iter()
            .map(|r| Earlier {
                record: r,
                before: text(r.before),
                after: text(r.after),
            })
            .collect();
        let (before, after) = (
            text(write.before).unwrap_or(""),
            text(write.after).unwrap_or(""),
        );
        let changes = overwritten(&write.actor, before, after, &earlier);
        let Some(base) = changes.first().map(|o| text(o.before).unwrap_or("")) else {
            return Ok(Scan::Nothing);
        };
        // Their own edits, oldest first; where they cannot be told apart, the whole range
        // without the writer's own changes in between.
        let flagged: Vec<Earlier<'_>> = earlier
            .iter()
            .rev()
            .filter(|e| changes.iter().any(|o| o.id == e.record.id))
            .copied()
            .collect();
        let (base, own) = own_edit(&flagged).unwrap_or_else(|| {
            let earliest = earlier
                .iter()
                .position(|e| flagged.first().is_some_and(|f| f.record.id == e.record.id))
                .unwrap_or(0);
            (
                base.to_owned(),
                without_writers_own(&write.actor, before, &earlier[..earliest]),
            )
        });
        if !confirmed(&base, &own, after) {
            return Ok(Scan::Nothing);
        }
        Ok(Scan::Found(Found {
            base,
            own,
            theirs: before.to_owned(),
            changes,
        }))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use crate::paths::VaultPath;
    use proptest::prelude::*;
    use std::fmt::Write as _;

    fn record(n: u64, actor: Actor, before: &str, after: &str) -> ChangeRecord {
        ChangeRecord {
            id: ChangeId::new(Timestamp::from_second(1_800_000_000).unwrap(), n),
            time: Timestamp::from_second(1_800_000_000 + i64::try_from(n).unwrap()).unwrap(),
            actor,
            op: ChangeOp::Modify,
            path: VaultPath::new("a.md").unwrap(),
            from: None,
            before: Some(ContentHash::of(before.as_bytes())),
            after: Some(ContentHash::of(after.as_bytes())),
            undoes: None,
            restores: None,
            merged: 0,
            merge: None,
            conflicts: Vec::new(),
            claim: None,
            agent: None,
            extra: std::collections::BTreeMap::new(),
        }
    }

    fn user() -> Actor {
        Actor::User("sam".into())
    }

    #[test]
    fn r_3_3_81_a_stale_write_over_a_recent_change_is_flagged() {
        // R-3.3.81: Sam added a line; the agent wrote the file from its older copy.
        let v0 = "# Plan\n- [ ] A\n";
        let v1 = "# Plan\n- [ ] A\n- [ ] Sam's idea\n";
        let v2 = "# Plan\n- [ ] A\n- [ ] Agent's line\n";
        let sam = record(1, user(), v0, v1);
        let agent = Actor::Agent("claude".into());
        let found = overwritten(
            &agent,
            v1,
            v2,
            &[Earlier {
                record: &sam,
                before: Some(v0),
                after: Some(v1),
            }],
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].actor, user());
        assert_eq!(found[0].lines, ["- [ ] Sam's idea"]);
        // Text the write kept, moved or only re-wrapped in trailing spaces is not removed.
        let kept = "- [ ] Sam's idea  \n# Plan\n- [ ] A\n";
        let none = overwritten(
            &agent,
            v1,
            kept,
            &[Earlier {
                record: &sam,
                before: Some(v0),
                after: Some(v1),
            }],
        );
        assert_eq!(none, []);
    }

    #[test]
    fn r_3_3_81_a_write_that_kept_the_change_in_another_form_is_no_overwrite() {
        // R-3.3.81: the agent edited the task Sam had just added, or gave the task Sam had
        // just ticked a priority: Sam's change is in the result, so nothing is flagged. A stale
        // write that undid Sam's tick is.
        let v0 = "# Plan\n- [ ] A @id(t-aaa1)\n";
        let ticked = "# Plan\n- [x] A @done(2026-11-29) @id(t-aaa1)\n";
        let kept = "# Plan\n- [x] A @p(high) @done(2026-11-29) @id(t-aaa1)\n";
        let undone = "# Plan\n- [ ] A @p(high) @id(t-aaa1)\n";
        assert!(!confirmed(v0, ticked, kept));
        assert!(confirmed(v0, ticked, undone));
        let added = "# Plan\n- [ ] A @id(t-aaa1)\n- [ ] B @id(t-bbb1)\n";
        let edited = "# Plan\n- [ ] A @id(t-aaa1)\n- [ ] B @p(high) @id(t-bbb1)\n";
        assert!(!confirmed(v0, added, edited));
        assert!(confirmed(v0, added, v0));
    }

    // The question's scenario (review vault-core-vault-history#2): Sam adds task B at 14:00,
    // the agent adds a line Y at 14:02, and at 14:04 the agent gives B a priority (keeping
    // Sam's change in another form) and deletes its own Y.
    const V0: &str = "# Plan\n- [ ] A @id(t-aaa1)\n";
    const V1: &str = "# Plan\n- [ ] A @id(t-aaa1)\n- [ ] B @id(t-bbb1)\n";
    const V2: &str = "# Plan\n- [ ] A @id(t-aaa1)\n- [ ] B @id(t-bbb1)\nY\n";
    const V3: &str = "# Plan\n- [ ] A @id(t-aaa1)\n- [ ] B @p(high) @id(t-bbb1)\n";

    /// A history holding `records` (with every version in `texts`), and its log refreshed.
    fn history_of(texts: &[&str], records: &[&ChangeRecord]) -> History {
        let fs = std::sync::Arc::new(crate::vault::MemoryFs::new());
        let history = History::new(fs.clone());
        for v in texts {
            history.store_blob(v.as_bytes()).unwrap();
        }
        let log: String = records.iter().map(|r| r.to_line()).collect();
        crate::vault::Fs::write_atomic(&*fs, &super::super::log_path(), log.as_bytes()).unwrap();
        history.refresh().unwrap();
        history
    }

    #[test]
    fn r_3_3_81_a_writer_removing_its_own_text_does_not_confirm_a_flag() {
        // R-3.3.81 (review vault-core-vault-history#2): the line count puts Y down to the
        // agent's own change and B's old line to Sam's, but the confirming merge replays only
        // Sam's own edit (V0 -> V1), which the write kept in another form: nothing is flagged.
        let agent = Actor::Agent("claude".into());
        let sam = record(1, user(), V0, V1);
        let own = record(2, agent.clone(), V1, V2);
        let write = record(3, agent.clone(), V2, V3);
        let e = [
            Earlier {
                record: &own,
                before: Some(V1),
                after: Some(V2),
            },
            Earlier {
                record: &sam,
                before: Some(V0),
                after: Some(V1),
            },
        ];
        let found = overwritten(&agent, V2, V3, &e);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, sam.id);
        assert_eq!(own_edit(&[e[1]]), Some((V0.to_owned(), V1.to_owned())));
        assert!(!confirmed(V0, V1, V3));
        // The whole range (V0 -> V2) would replay the agent's own Y and confirm the flag.
        assert!(confirmed(V0, V2, V3));
        let history = history_of(&[V0, V1, V2, V3], &[&sam, &own, &write]);
        let mut scan = history.overwrite_scan(SignedDuration::from_mins(10));
        assert_eq!(scan.of(&write.id).unwrap(), Scan::Nothing);
    }

    #[test]
    fn r_3_10_32_restore_merges_only_the_flagged_changes_own_edit() {
        // R-3.10.32 (review vault-core-vault-history#2): the same, but the agent's write drops
        // B too. Sam's change is flagged, and what Restore merges is Sam's edit only: B comes
        // back, the agent's Y does not.
        let agent = Actor::Agent("claude".into());
        let sam = record(1, user(), V0, V1);
        let own = record(2, agent.clone(), V1, V2);
        let write = record(3, agent.clone(), V2, V0);
        let history = history_of(&[V0, V1, V2], &[&sam, &own, &write]);
        let mut scan = history.overwrite_scan(SignedDuration::from_mins(10));
        let Scan::Found(found) = scan.of(&write.id).unwrap() else {
            panic!("not flagged");
        };
        assert_eq!(found.changes.len(), 1);
        assert_eq!((found.base.as_str(), found.own.as_str()), (V0, V1));
        assert_eq!(found.theirs, V2);
    }

    #[test]
    fn r_3_10_32_own_edit_takes_the_changes_in_between_out() {
        // R-3.3.81, R-3.10.32: a run of flagged changes is its first before- and last
        // after-version; a later run is put onto it without the changes in between; where
        // that merge would have to choose, `None` (the caller falls back to the whole range).
        let (a, b, c) = ("x\n", "x\nsam 1\n", "x\nsam 1\nsam 2\n");
        let one = record(1, user(), a, b);
        let two = record(2, user(), b, c);
        let run = [
            Earlier {
                record: &one,
                before: Some(a),
                after: Some(b),
            },
            Earlier {
                record: &two,
                before: Some(b),
                after: Some(c),
            },
        ];
        assert_eq!(own_edit(&run), Some((a.to_owned(), c.to_owned())));
        assert_eq!(own_edit(&[]), None);
        // Sam, the agent's own line, Sam again: the agent's line is left out.
        let mine = "x\nsam 1\nagent\n";
        let later = "x\nsam 1\nagent\nsam 2\n";
        let three = record(3, user(), mine, later);
        let split = [
            Earlier {
                record: &one,
                before: Some(a),
                after: Some(b),
            },
            Earlier {
                record: &three,
                before: Some(mine),
                after: Some(later),
            },
        ];
        assert_eq!(
            own_edit(&split),
            Some((a.to_owned(), "x\nsam 1\nsam 2\n".to_owned()))
        );
        // Sam edits the very line the change in between wrote: the merge would have to choose.
        let edited = "x\nsam 1 edited\n";
        let theirs_in_between = "x\nsam 1 by agent\n";
        let four = record(4, user(), theirs_in_between, edited);
        let clash = [
            Earlier {
                record: &one,
                before: Some(a),
                after: Some(b),
            },
            Earlier {
                record: &four,
                before: Some(theirs_in_between),
                after: Some(edited),
            },
        ];
        assert_eq!(own_edit(&clash), None);
    }

    #[test]
    fn r_3_10_32_the_whole_range_leaves_the_writer_s_own_changes_out() {
        // R-3.3.81, R-3.10.32 (review question Q15): where the flagged changes' own edits
        // cannot be merged apart, the whole range is used without the writer's own changes in
        // between; one an overwritten change built on (undoing it would have to choose) stays,
        // and another actor's change in between is left alone.
        let agent = Actor::Agent("claude".into());
        let (a, b, c) = ("x\n", "x\nown\n", "x\nown\nagent line\n");
        let own = record(1, agent.clone(), a, b);
        let line = record(2, agent.clone(), b, c);
        let other = record(2, Actor::External, b, c);
        let between = |r| {
            [
                Earlier {
                    record: r,
                    before: Some(b),
                    after: Some(c),
                },
                Earlier {
                    record: &own,
                    before: Some(a),
                    after: Some(b),
                },
            ]
        };
        // Sam added a line after both: both of the agent's changes come out.
        let added = "x\nown\nagent line\nsam\n";
        assert_eq!(
            without_writers_own(&agent, added, &between(&line)),
            "x\nsam\n"
        );
        // Sam rewrote the agent's line: that change stays, the other comes out.
        let rewritten = "x\nown\nsam's line\n";
        assert_eq!(
            without_writers_own(&agent, rewritten, &between(&line)),
            "x\nsam's line\n"
        );
        // Another actor's change is not the writer's.
        assert_eq!(
            without_writers_own(&agent, added, &between(&other)),
            "x\nagent line\nsam\n"
        );
        assert_eq!(without_writers_own(&agent, added, &[]), added);
    }

    #[test]
    fn r_3_10_32_the_writer_s_own_change_stays_when_undoing_it_drops_their_duplicate() {
        // R-3.10.32, R-3.4.12 (review vault-core-vault-history#2): the agent removed its own
        // successor `t-bbbb`; Sam then completed the task again and added successor `t-zzzz`.
        // Undoing the agent's change would bring `t-bbbb` back and drop Sam's `t-zzzz` as a
        // recurrence duplicate (lowest id kept), so the agent's change stays in.
        let agent = Actor::Agent("claude".into());
        let done = "- [x] Water @every(week) @done(2026-11-25) @id(t-aaaa)\n";
        let before = format!("{done}- [ ] Water @every(week) @prev(t-aaaa) @id(t-bbbb)\n");
        let theirs = format!("{done}- [ ] Water @every(week) @prev(t-aaaa) @id(t-zzzz)\n");
        let own = record(1, agent.clone(), &before, done);
        let between = [Earlier {
            record: &own,
            before: Some(&before),
            after: Some(done),
        }];
        assert_eq!(without_writers_own(&agent, &theirs, &between), theirs);
    }

    #[test]
    fn r_3_10_32_a_run_after_a_merge_never_brings_the_changes_in_between_back() {
        // R-3.3.81, R-3.10.32 (review vault-core-vault-history#1): Sam adds B, the agent adds
        // its own Y, then Sam saves twice in a row (C, then D). The agent's write removes Y and
        // gives B, C and D a priority. Sam's second save follows the first directly, but the
        // own edit so far already left Y out, so it is merged, not taken whole: Y stays out,
        // the write kept every change of Sam's in another form, and nothing is flagged.
        let agent = Actor::Agent("claude".into());
        let v_a = "# Plan\n- [ ] A @id(t-aaa1)\n";
        let v_b = "# Plan\n- [ ] A @id(t-aaa1)\n- [ ] B @id(t-bbb1)\n";
        let v_c = "# Plan\n- [ ] A @id(t-aaa1)\n- [ ] B @id(t-bbb1)\nY\n";
        let v_d = "# Plan\n- [ ] A @id(t-aaa1)\n- [ ] B @id(t-bbb1)\nY\n- [ ] C @id(t-ccc1)\n";
        let v_e = "# Plan\n- [ ] A @id(t-aaa1)\n- [ ] B @id(t-bbb1)\nY\n- [ ] C @id(t-ccc1)\n- [ ] D @id(t-ddd1)\n";
        let v_f = "# Plan\n- [ ] A @id(t-aaa1)\n- [ ] B @p(high) @id(t-bbb1)\n- [ ] C @p(high) @id(t-ccc1)\n- [ ] D @p(high) @id(t-ddd1)\n";
        let s1 = record(1, user(), v_a, v_b);
        let own = record(2, agent.clone(), v_b, v_c);
        let s2 = record(3, user(), v_c, v_d);
        let s3 = record(4, user(), v_d, v_e);
        let write = record(5, agent.clone(), v_e, v_f);
        let flagged =
            [(&s1, v_a, v_b), (&s2, v_c, v_d), (&s3, v_d, v_e)].map(|(record, before, after)| {
                Earlier {
                    record,
                    before: Some(before),
                    after: Some(after),
                }
            });
        let (from, to) = own_edit(&flagged).unwrap();
        assert_eq!(from, v_a);
        assert_eq!(
            to,
            "# Plan\n- [ ] A @id(t-aaa1)\n- [ ] B @id(t-bbb1)\n- [ ] C @id(t-ccc1)\n- [ ] D @id(t-ddd1)\n"
        );
        assert!(!confirmed(&from, &to, v_f));
        let history = history_of(
            &[v_a, v_b, v_c, v_d, v_e, v_f],
            &[&s1, &own, &s2, &s3, &write],
        );
        let mut scan = history.overwrite_scan(SignedDuration::from_mins(10));
        assert_eq!(scan.of(&write.id).unwrap(), Scan::Nothing);
    }

    #[test]
    fn r_3_3_81_the_same_author_and_system_are_never_flagged() {
        // R-3.3.81: removing your own newest text is an edit, not an overwrite.
        let agent = Actor::Agent("claude".into());
        let v0 = "x\n";
        let v1 = "x\nmine\n";
        let own = record(1, agent.clone(), v0, v1);
        let e = [Earlier {
            record: &own,
            before: Some(v0),
            after: Some(v1),
        }];
        assert_eq!(overwritten(&agent, v1, v0, &e), []);
        let sys = record(1, Actor::System, v0, v1);
        let e = [Earlier {
            record: &sys,
            before: Some(v0),
            after: Some(v1),
        }];
        assert_eq!(overwritten(&agent, v1, v0, &e), []);
        // A line Sam added that the agent then re-added is the agent's newest.
        let v2 = "x\nmine\nmine\n";
        let sam = record(1, user(), v0, v1);
        let again = record(2, agent.clone(), v1, v2);
        let e = [
            Earlier {
                record: &again,
                before: Some(v1),
                after: Some(v2),
            },
            Earlier {
                record: &sam,
                before: Some(v0),
                after: Some(v1),
            },
        ];
        // Removing one copy is the agent's own; removing both reaches Sam's.
        assert_eq!(overwritten(&agent, v2, v1, &e), []);
        let both = overwritten(&agent, v2, v0, &e);
        assert_eq!(both.len(), 1);
        assert_eq!(both[0].actor, user());
    }

    #[test]
    fn r_3_3_81_detection_is_linear_on_a_large_note() {
        // R-3.3.81: a 50 000-line note, a person's edit in its middle, and a stale whole-file
        // write: a few passes over each version, never a quadratic diff. A quadratic diff of
        // 50 000 lines (2.5e9 steps) would take minutes; this runs in well under a second even
        // unoptimised, and the bound below leaves room for a slow machine.
        let base: String = (0..50_000).fold(String::new(), |mut text, i| {
            let _ = writeln!(text, "- [ ] task {i}");
            text
        });
        let edited = base.replace("- [ ] task 25000\n", "- [ ] task 25000\n  Sam's note\n");
        let stale = base.replace("- [ ] task 49999\n", "- [ ] task 49999 @p(high)\n");
        let sam = record(1, user(), &base, &edited);
        let started = std::time::Instant::now();
        let found = overwritten(
            &Actor::External,
            &edited,
            &stale,
            &[Earlier {
                record: &sam,
                before: Some(&base),
                after: Some(&edited),
            }],
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].lines, ["  Sam's note"]);
        // The confirming merge runs on the flagged write only, and its diff is linear in the
        // size of a note with a few changes.
        assert!(confirmed(&base, &edited, &stale));
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
    }

    fn lines() -> impl Strategy<Value = Vec<String>> {
        prop::collection::vec(
            prop_oneof![
                Just("a".to_owned()),
                Just("b".to_owned()),
                Just("c".to_owned()),
                Just(String::new()),
                "[a-e]{1,3}"
            ],
            0..8,
        )
    }

    fn join(lines: &[String]) -> String {
        lines.iter().fold(String::new(), |mut text, l| {
            let _ = writeln!(text, "{l}");
            text
        })
    }

    proptest! {
        #[test]
        fn r_3_3_81_a_write_never_flags_its_own_author(base in lines(), mine in lines(), out in lines(), writer_is_agent in any::<bool>()) {
            // R-3.3.81: whatever the versions, a writer is never flagged for removing text it
            // added itself.
            let writer = if writer_is_agent { Actor::Agent("claude".into()) } else { Actor::External };
            let (v0, v1, v2) = (join(&base), join(&mine), join(&out));
            let own = record(1, writer.clone(), &v0, &v1);
            let e = [Earlier { record: &own, before: Some(&v0), after: Some(&v1) }];
            prop_assert!(overwritten(&writer, &v1, &v2, &e).is_empty());
        }

        #[test]
        fn r_3_10_32_own_edit_keeps_the_flagged_lines_and_none_of_the_writer_s(base in lines(), sams in lines(), mine in lines(), more in lines(), at in 0usize..32, again in lines(), at2 in 0usize..32) {
            // R-3.3.81, R-3.10.32: Sam adds lines, the writer adds its own, Sam adds more
            // anywhere, then saves again right after (a contiguous change after the merge,
            // review vault-core-vault-history#1). The own edit (when the merge need not
            // choose) has every line Sam added and none the writer added.
            let tag = |ls: &[String], t: &str| ls.iter().map(|l| format!("{l} {t}")).collect::<Vec<_>>();
            let v0 = join(&base);
            let v1 = join(&[base.clone(), tag(&sams, "sam")].concat());
            let two_lines = [base, tag(&sams, "sam"), tag(&mine, "own")].concat();
            let v2 = join(&two_lines);
            let at = at % (two_lines.len() + 1);
            let v3 = join(&[&two_lines[..at], &tag(&more, "sam2")[..], &two_lines[at..]].concat());
            let three_lines: Vec<String> = v3.lines().map(str::to_owned).collect();
            let at2 = at2 % (three_lines.len() + 1);
            let v4 = join(&[&three_lines[..at2], &tag(&again, "sam3")[..], &three_lines[at2..]].concat());
            let one = record(1, user(), &v0, &v1);
            let two = record(3, user(), &v2, &v3);
            let three = record(4, user(), &v3, &v4);
            let e = [
                Earlier { record: &one, before: Some(&v0), after: Some(&v1) },
                Earlier { record: &two, before: Some(&v2), after: Some(&v3) },
                Earlier { record: &three, before: Some(&v3), after: Some(&v4) },
            ];
            if let Some((from, to)) = own_edit(&e) {
                prop_assert_eq!(from, v0);
                for l in tag(&sams, "sam").iter().chain(&tag(&more, "sam2")).chain(&tag(&again, "sam3")) {
                    prop_assert!(to.lines().any(|x| x == l), "lost {l:?}: {to:?}");
                }
                prop_assert!(!to.lines().any(|x| x.ends_with(" own")), "{to:?}");
            }
        }

        #[test]
        fn r_3_10_32_taking_the_writer_s_own_out_never_loses_another_s_line(base in lines(), mine in lines(), at in 0usize..16, sams in lines(), at2 in 0usize..32) {
            // R-3.3.81, R-3.10.32 (review question Q15), E13: the writer adds its lines, Sam then
            // adds his anywhere; taking the writer's change out keeps every line of Sam's.
            let tag = |ls: &[String], t: &str| ls.iter().map(|l| format!("{l} {t}")).collect::<Vec<_>>();
            let at = at % (base.len() + 1);
            let with_mine = [&base[..at], &tag(&mine, "own")[..], &base[at..]].concat();
            let at2 = at2 % (with_mine.len() + 1);
            let theirs = join(&[&with_mine[..at2], &tag(&sams, "sam")[..], &with_mine[at2..]].concat());
            let (v0, v1) = (join(&base), join(&with_mine));
            let writer = Actor::Agent("claude".into());
            let own = record(1, writer.clone(), &v0, &v1);
            let e = [Earlier { record: &own, before: Some(&v0), after: Some(&v1) }];
            let out = without_writers_own(&writer, &theirs, &e);
            for l in tag(&sams, "sam") {
                prop_assert!(out.lines().any(|x| x == l), "lost {l:?}: {out:?}");
            }
        }

        #[test]
        fn r_3_3_81_flagged_lines_were_added_and_removed(base in lines(), sams in lines(), out in lines()) {
            // R-3.3.81: a flagged line is one Sam's change added and the write took away.
            let (v0, v1, v2) = (join(&base), join(&sams), join(&out));
            let sam = record(1, user(), &v0, &v1);
            let e = [Earlier { record: &sam, before: Some(&v0), after: Some(&v1) }];
            for o in overwritten(&Actor::External, &v1, &v2, &e) {
                for l in &o.lines {
                    let count = |t: &str| t.lines().filter(|x| x.trim_end() == l).count();
                    prop_assert!(count(&v1) > count(&v0));
                    prop_assert!(count(&v1) > count(&v2));
                }
            }
        }
    }

    #[test]
    fn r_3_3_81_a_scan_finds_its_records_after_the_log_was_rewritten() {
        // R-3.3.81, R-3.3.12: a scan indexes the log once; when another process rewrites it
        // (compaction) the cached positions no longer hold, and the scan finds each record
        // again where it is now, or not at all.
        let fs = std::sync::Arc::new(crate::vault::MemoryFs::new());
        let history = History::new(fs.clone());
        let (v0, v1, v2) = (
            "# Plan\n- [ ] A\n",
            "# Plan\n- [ ] A\n- [ ] Sam's idea\n",
            "# Plan\n- [ ] A @p(high)\n",
        );
        for v in [v0, v1, v2, "x", "y"] {
            history.store_blob(v.as_bytes()).unwrap();
        }
        let mut other = record(1, user(), "x", "y");
        other.path = VaultPath::new("b.md").unwrap();
        let sam = record(2, user(), v0, v1);
        let write = record(3, Actor::Agent("claude".into()), v1, v2);
        let log = |records: &[&ChangeRecord]| {
            let text: String = records.iter().map(|r| r.to_line()).collect();
            crate::vault::Fs::write_atomic(&*fs, &super::super::log_path(), text.as_bytes())
                .unwrap();
            history.refresh().unwrap();
        };
        log(&[&other, &sam, &write]);
        let mut scan = history.overwrite_scan(SignedDuration::from_mins(10));
        let found = |scan: &mut OverwriteScan<'_>| match scan.of(&write.id).unwrap() {
            Scan::Found(f) => f.changes.into_iter().map(|c| c.id).collect::<Vec<_>>(),
            other => panic!("{other:?}"),
        };
        assert_eq!(found(&mut scan), vec![sam.id.clone()]);
        // Rewritten without the first record: every position moved by one.
        log(&[&sam, &write]);
        assert_eq!(found(&mut scan), vec![sam.id.clone()]);
        assert_eq!(
            scan.note_now(&write.path, &write.id),
            NoteNow::At(write.path.clone())
        );
        // Rewritten without the write: it is gone, and so is what it overwrote.
        log(&[&other, &sam]);
        assert_eq!(scan.of(&write.id).unwrap(), Scan::Nothing);
    }
}
