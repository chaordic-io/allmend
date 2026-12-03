// SPDX-License-Identifier: AGPL-3.0-or-later
//! The order PDFs are read in (R-3.2.48; owner, 2026-12-01: "scan PDF's last … in order of size,
//! from small to large"): notes first (the index catches up with them before any search
//! answers), then PDFs, smallest first, ties by path. Each pass gives every PDF with unread
//! pages one turn in that order; one that runs out of its time keeps its pages and resumes on the
//! next pass, after the others had their turn.

use crate::paths::VaultPath;

/// Sorts `(size, path)` pairs into reading order: by size, then by path.
pub fn order(files: &mut [(u64, VaultPath)]) {
    files.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
}
