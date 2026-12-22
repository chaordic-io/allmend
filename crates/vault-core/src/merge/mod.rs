// SPDX-License-Identifier: AGPL-3.0-or-later
//! Task-aware 3-way merge (`docs/spec/04-sync.md` "Merge algorithm", binding rules
//! `docs/SPEC.md` R-3.4.1 to R-3.4.16).
//!
//! [`merge3`] merges two edited versions of a note against their common base. It never loses
//! text (E13): what it cannot reconcile stays in the note as a conflict callout. It is pure:
//! no IO, no clock; the edit times and actors come in through [`MergeContext`]. [`undo3`]
//! reverts a change with the same machinery, and [`merge_binary`] handles attachments.
//!
//! How it works: each version is cut into atoms (lines; frontmatter entries as a whole;
//! task lines keyed by the task they are, matched across versions by `@id` or title
//! similarity). A line diff3 over the atoms finds what each side changed; one-sided changes
//! are taken, identical ones taken once, and clashes resolved by the rules below or kept in a
//! callout. Task lines that both sides edited are merged field by field.
//!
//! The line diff is our own Myers implementation over interned atoms (`crate::diff`, shared
//! with the format layer's line-ending handling) rather than `diffy`,
//! whose merge only produces text with conflict markers
//! (docs/decisions/2026-11-25-merge-uses-its-own-diff-over-atoms-instead-of-diffy.md).

mod binary;
pub mod callout;
mod doc;
mod engine;
mod task;
#[cfg(test)]
mod tests;

pub use binary::{
    BinaryMerge, MAX_COPY_ATTEMPTS, conflict_copy_of, conflict_copy_path, merge_binary,
    tagged_copy_path,
};
pub use doc::{NoteVersion, SIMILARITY_THRESHOLD, match_versions};

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::paths::VaultPath;

/// One of the two edited versions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// This device's version.
    Local,
    /// The version that came from the server (or, for [`undo3`], the version being restored).
    Remote,
}

/// Who wrote one side, and when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideInfo {
    /// The actor's display name, shown in conflict callouts (`Sam's phone`).
    pub actor: String,
    /// When the side's edit was made; the later edit wins date and priority clashes (R-3.4.6).
    pub at: jiff::Timestamp,
}

/// What a merge needs to know besides the three texts.
#[derive(Debug, Clone)]
pub struct MergeContext {
    /// The note being merged.
    pub path: VaultPath,
    /// The local side's actor and edit time.
    pub local: SideInfo,
    /// The remote side's actor and edit time.
    pub remote: SideInfo,
    /// The time zone conflict callouts show times in.
    pub time_zone: jiff::tz::TimeZone,
}

/// Which rule decided a field both sides changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WinnerRule {
    /// A completed or cancelled task beats one that was reopened (R-3.4.5).
    CompletionOverReopen,
    /// Both completed it: the later `@done` date wins (R-3.4.5).
    LaterDone,
    /// The side with the later edit time wins (R-3.4.6).
    LaterEdit,
}

/// A task field both sides changed to different values, and how it was decided. The losing
/// value is here so history can record it (R-3.4.6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldResolution {
    /// The task: its `@id`, or its local title when it has none.
    pub task: String,
    /// `status` (the checkbox, R-3.4.5), `indent`, `@status` (the in-between status token, kept
    /// apart from the checkbox's `status`, R-3.4.6), or another token's key (`due`, `p`).
    pub field: String,
    /// The side whose value was kept.
    pub winner: Side,
    /// The rule that chose it.
    pub rule: WinnerRule,
    /// The kept value as written (`@due(2026-11-28)`, `[x] @done(2026-11-25)`; empty when
    /// absent).
    pub kept: String,
    /// The losing value, as written.
    pub lost: String,
}

/// What a conflict callout is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictKind {
    /// Both sides changed the same lines (R-3.4.10).
    Text,
    /// Both sides changed a task's title in ways that do not merge (R-3.4.8).
    Title,
    /// Both sides changed the same frontmatter entry, or the frontmatter's lines (R-3.4.11).
    Frontmatter,
}

/// A conflict callout written into the merged text (R-3.4.13). A sync merge's history record
/// keeps each one (R-3.4.24), so the local text it stands against is known when the conflict
/// is resolved (R-3.6.24).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConflictInfo {
    /// What it is about.
    pub kind: ConflictKind,
    /// 1-based line of the callout's `> [!conflict]` line in the merged text.
    pub line: u32,
    /// The local text that stayed in place.
    pub local: String,
    /// The remote text that the callout quotes.
    pub remote: String,
    /// Whether the merge put a blank line right after the callout to end its quote (the next
    /// line was not blank), which Keep mine and Keep theirs remove with it (R-3.6.24; assumed
    /// 2026-12-22, not confirmed).
    #[serde(default)]
    pub separated: bool,
}

/// Text one side deleted while the other edited it; the edited text was kept (R-3.4.9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KeptEdit {
    /// The side that deleted it.
    pub deleted_by: Side,
    /// The kept text.
    pub text: String,
}

/// A recurrence duplicate that was dropped (R-3.4.12).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DroppedDuplicate {
    /// The `@prev` both tasks carry.
    pub prev: String,
    /// The id kept (the lowest).
    pub kept: String,
    /// The id dropped.
    pub dropped: String,
    /// The dropped task's text (its whole subtree), for history.
    pub text: String,
}

/// Counts of what the merge did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct MergeStats {
    /// Stretches only the local side changed.
    pub local_hunks: usize,
    /// Stretches only the remote side changed.
    pub remote_hunks: usize,
    /// Stretches both sides changed identically.
    pub identical_hunks: usize,
    /// Stretches both sides changed where both versions were kept without a callout (both
    /// inserted at the same place, or one side's text contains the other's).
    pub unions: usize,
}

/// The outcome of [`merge3`] or [`undo3`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MergeResult {
    /// The merged note.
    pub text: String,
    /// The conflict callouts in [`Self::text`], in order.
    pub conflicts: Vec<ConflictInfo>,
    /// Task fields decided by a winner rule, with the losing values.
    pub resolutions: Vec<FieldResolution>,
    /// Deleted-but-edited text that was kept.
    pub kept_edits: Vec<KeptEdit>,
    /// Recurrence duplicates that were dropped.
    pub dropped_duplicates: Vec<DroppedDuplicate>,
    /// Counts.
    pub stats: MergeStats,
}

impl MergeResult {
    fn unchanged(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            conflicts: Vec::new(),
            resolutions: Vec::new(),
            kept_edits: Vec::new(),
            dropped_duplicates: Vec::new(),
            stats: MergeStats::default(),
        }
    }

    /// Whether the merge needed a conflict callout.
    #[must_use]
    pub fn has_conflicts(&self) -> bool {
        !self.conflicts.is_empty()
    }

    /// Whether this [`undo3`] result undid the change cleanly (R-3.10.7): no conflict callout,
    /// no lines kept from both sides, no edited text kept against a deletion, no recurrence
    /// duplicate dropped. The rule [`clean_undo`] applies.
    #[must_use]
    pub fn is_clean_undo(&self) -> bool {
        !self.has_conflicts()
            && self.stats.unions == 0
            && self.kept_edits.is_empty()
            && self.dropped_duplicates.is_empty()
    }
}

/// Merges `local` and `remote`, both edited from `base` (R-3.4.1 to R-3.4.14).
///
/// When only one side changed, the result is that side byte for byte; lines no side changed
/// keep their bytes, line terminators included. Never panics and never drops text: every
/// line either side added is in the result, in a conflict callout, or reported in
/// [`MergeResult::resolutions`] or [`MergeResult::dropped_duplicates`].
#[must_use]
pub fn merge3(base: &str, local: &str, remote: &str, ctx: &MergeContext) -> MergeResult {
    if local == remote || base == remote {
        return MergeResult::unchanged(local);
    }
    if base == local {
        return MergeResult::unchanged(remote);
    }
    // A leading byte order mark belongs to no line (R-3.1.4), so the line merge would drop it:
    // it is merged on its own, as one field (a side that added or removed it wins), and the
    // lines are merged without it.
    let has = |s: &str| s.starts_with(BOM);
    let bom = if has(local) == has(base) {
        has(remote)
    } else {
        has(local)
    };
    let mut r = engine::merge(strip(base), strip(local), strip(remote), ctx);
    if bom {
        r.text.insert_str(0, BOM);
    }
    r
}

/// `s` without a leading byte order mark.
fn strip(s: &str) -> &str {
    s.strip_prefix(BOM).unwrap_or(s)
}

/// The UTF-8 byte order mark a note may start with (R-3.1.4).
const BOM: &str = "\u{FEFF}";

/// Merges two versions of a note that have no known common version (R-3.4.31): a note and a
/// sync tool's conflict copy of it, or the two sides of git's conflict markers when git wrote
/// no base. The lines both have, in the same order (a longest common subsequence), stand for
/// the base; where both versions have something else between two of them, the base has a line
/// neither has, so the two count as both changed and [`merge3`]'s rules apply: what only one
/// version has is kept, and clashing text keeps `local` in place with `other` in a conflict
/// callout. Nothing either version has is dropped (R-3.4.14). Equal versions give `local`.
#[must_use]
pub fn merge_without_base(local: &str, other: &str, ctx: &MergeContext) -> MergeResult {
    if local == other {
        return MergeResult::unchanged(local);
    }
    let a = split_keep_ends(local);
    let b = split_keep_ends(other);
    // The comparison ignores how lines end: a copy written on another system (or by git with
    // `autocrlf`) may end them otherwise (R-3.4.31).
    let pairs = crate::diff::line_matches(&a, &b, ending_aside);
    // The shared lines stand for the base, so they read the same in all three versions: in
    // `other` they take `local`'s bytes, and the lines only `other` has end as `local`'s lines
    // do (R-3.1.4), so the endings alone are no change and the note keeps one line ending.
    let other = &same_endings(local, &a, &b, &pairs);
    let sentinel = gap_marker(local, other);
    let mut base = String::new();
    let (mut i, mut j) = (0, 0);
    let mut gaps = 0usize;
    let mut gap = |base: &mut String, both: bool| {
        if both {
            gaps += 1;
            let _ = writeln!(base, "{sentinel}{gaps}");
        }
    };
    for (x, y) in pairs {
        gap(&mut base, x > i && y > j);
        let line = a[x];
        base.push_str(line);
        if !line.ends_with('\n') {
            base.push('\n');
        }
        (i, j) = (x + 1, y + 1);
    }
    gap(&mut base, a.len() > i && b.len() > j);
    merge3(&base, local, other, ctx)
}

/// `other` (its lines `b`) with each line it shares with `local` (its lines `a`, matched by
/// `pairs`) spelled as in `local`, and each other line's line break as `local`'s lines end
/// ([`crate::format::dominant_ending`]). A last line without one stays without; a text with no
/// line break in `local` to go by is left as it is.
fn same_endings(local: &str, a: &[&str], b: &[&str], pairs: &[(usize, usize)]) -> String {
    let ending = crate::format::dominant_ending(local);
    let local_has_breaks = local.contains(['\n', '\r']);
    let mut shared = vec![None; b.len()];
    for &(x, y) in pairs {
        shared[y] = Some(x);
    }
    let mut out = String::with_capacity(b.iter().map(|l| l.len()).sum());
    for (y, line) in b.iter().enumerate() {
        let body = line.trim_end_matches(['\n', '\r']);
        let has_break = body.len() < line.len();
        match shared[y].map(|x| a[x]) {
            // A shared line takes local's bytes, unless only one of the two ends the text.
            Some(l) if has_break == (l.len() > body.len()) => out.push_str(l),
            _ if has_break && local_has_breaks => {
                out.push_str(body);
                out.push_str(ending);
            }
            _ => out.push_str(line),
        }
    }
    out
}

/// A line without its line break, as lines are compared ([`merge_without_base`]).
fn ending_aside<'l>(line: &&'l str) -> &'l str {
    line.trim_end_matches(['\n', '\r'])
}

/// `text`'s lines with their terminators.
fn split_keep_ends(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

/// A line start neither version has: what [`merge_without_base`]'s base puts in each gap.
fn gap_marker(local: &str, other: &str) -> String {
    let mut marker = String::from("\u{1}allmend-gap\u{1}");
    while local.contains(&marker) || other.contains(&marker) {
        marker.push('\u{1}');
    }
    marker
}

/// Reverts the change `before → after` on top of `head` (R-3.4.16): the inverse change merged
/// onto the head with [`merge3`], so edits made since are kept. `ctx.remote` is the undoing
/// actor; `ctx.local` the head's last writer.
#[must_use]
pub fn undo3(before: &str, after: &str, head: &str, ctx: &MergeContext) -> MergeResult {
    merge3(after, head, before, ctx)
}

/// The change from `before` to `after` taken back on top of `head` with [`undo3`], when that
/// merges cleanly (R-3.10.7): no conflict callout, no lines kept from both sides, no edited
/// text kept against a deletion, no recurrence duplicate dropped. `None` otherwise. Session
/// Undo and the history's overwrite detection share this rule, so they never drift apart.
#[must_use]
pub fn clean_undo(before: &str, after: &str, head: &str, ctx: &MergeContext) -> Option<String> {
    let merged = undo3(before, after, head, ctx);
    merged.is_clean_undo().then_some(merged.text)
}
