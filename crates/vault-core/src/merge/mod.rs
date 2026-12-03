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
mod doc;
mod engine;
mod task;
#[cfg(test)]
mod tests;

pub use binary::{
    BinaryMerge, MAX_COPY_ATTEMPTS, conflict_copy_path, merge_binary, tagged_copy_path,
};
pub use doc::{NoteVersion, SIMILARITY_THRESHOLD, match_versions};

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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictKind {
    /// Both sides changed the same lines (R-3.4.10).
    Text,
    /// Both sides changed a task's title in ways that do not merge (R-3.4.8).
    Title,
    /// Both sides changed the same frontmatter entry, or the frontmatter's lines (R-3.4.11).
    Frontmatter,
}

/// A conflict callout written into the merged text (R-3.4.13).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConflictInfo {
    /// What it is about.
    pub kind: ConflictKind,
    /// 1-based line of the callout's `> [!conflict]` line in the merged text.
    pub line: u32,
    /// The local text that stayed in place.
    pub local: String,
    /// The remote text that the callout quotes.
    pub remote: String,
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

/// Reverts the change `before → after` on top of `head` (R-3.4.16): the inverse change merged
/// onto the head with [`merge3`], so edits made since are kept. `ctx.remote` is the undoing
/// actor; `ctx.local` the head's last writer.
#[must_use]
pub fn undo3(before: &str, after: &str, head: &str, ctx: &MergeContext) -> MergeResult {
    merge3(after, head, before, ctx)
}
