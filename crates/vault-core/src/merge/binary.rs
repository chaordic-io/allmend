// SPDX-License-Identifier: AGPL-3.0-or-later
//! Attachments and other non-markdown files: whole-file, last writer wins, and the losing
//! version kept beside it as `name (conflict YYYY-MM-DD).ext` (R-3.4.15).

use serde::Serialize;

use super::{MergeContext, Side};
use crate::paths::{PathError, VaultPath};

/// The outcome of [`merge_binary`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum BinaryMerge {
    /// Keep this side's content; nothing is lost (only it changed, or both made the same
    /// change).
    Take {
        /// The side to keep.
        side: Side,
    },
    /// Both sides changed the file differently: `winner`'s content stays at the path and the
    /// other side's content is written to `copy`.
    Conflict {
        /// The side whose content stays at the path (the later edit).
        winner: Side,
        /// Where the losing content goes.
        copy: VaultPath,
    },
}

/// Merges a non-markdown file (R-3.4.15). `base` is `None` when both sides created it.
/// `exists` tells whether a path is taken in the vault, so the copy never overwrites a file.
///
/// # Errors
/// Only if no valid name for the copy can be formed next to `path` (never for a valid path).
pub fn merge_binary(
    base: Option<&[u8]>,
    local: &[u8],
    remote: &[u8],
    ctx: &MergeContext,
    exists: &dyn Fn(&VaultPath) -> bool,
) -> Result<BinaryMerge, PathError> {
    if local == remote || base == Some(remote) {
        return Ok(BinaryMerge::Take { side: Side::Local });
    }
    if base == Some(local) {
        return Ok(BinaryMerge::Take { side: Side::Remote });
    }
    // A tie is broken by content, so both devices pick the same winner.
    let local_wins = (ctx.local.at, local) > (ctx.remote.at, remote);
    let winner = if local_wins {
        Side::Local
    } else {
        Side::Remote
    };
    let loser_at = match winner {
        Side::Local => ctx.remote.at,
        Side::Remote => ctx.local.at,
    };
    let date = loser_at.to_zoned_datetime(ctx.time_zone.clone()).date();
    let copy = conflict_copy_path(&ctx.path, date, exists)?;
    Ok(BinaryMerge::Conflict { winner, copy })
}

/// The path for a conflict copy of `path`: `photo (conflict 2026-11-25).png` in the same
/// folder, then `photo (conflict 2026-11-25 2).png` and so on while `exists` says the name is
/// taken (R-3.4.15). A stem too long for the 255-byte segment limit is shortened.
///
/// # Errors
/// Only if no valid name can be formed (never for a valid `path`).
pub fn conflict_copy_path(
    path: &VaultPath,
    date: jiff::civil::Date,
    exists: &dyn Fn(&VaultPath) -> bool,
) -> Result<VaultPath, PathError> {
    tagged_copy_path(path, "conflict", date, exists)
}

/// The file `copy` is a conflict copy of, by its name (R-3.4.15): `photo (conflict
/// 2026-11-25).png` or `photo (conflict 2026-11-25 2).png` is one of `photo.png`. A copy whose
/// stem was shortened to fit is not recognised. `None` when the name is no conflict copy's.
#[must_use]
pub fn conflict_copy_of(copy: &VaultPath) -> Option<VaultPath> {
    let name = copy.file_name();
    let at = name.rfind(" (conflict ")?;
    let (stem, rest) = (&name[..at], &name[at + " (conflict ".len()..]);
    let close = rest.find(')')?;
    let (tag, ext) = (&rest[..close], &rest[close + 1..]);
    let (date, n) = tag.split_once(' ').unwrap_or((tag, ""));
    let date_ok = date.len() == 10 && jiff::civil::Date::strptime("%Y-%m-%d", date).is_ok();
    let n_ok = n.is_empty()
        || (n.bytes().all(|b| b.is_ascii_digit()) && n.parse::<u64>().is_ok_and(|n| n >= 2));
    let ext_ok =
        ext.is_empty() || (ext.starts_with('.') && ext.len() > 1 && !ext[1..].contains('.'));
    if !(date_ok && n_ok && ext_ok) || stem.is_empty() {
        return None;
    }
    let original = format!("{stem}{ext}");
    match copy.parent() {
        Some(p) => p.join(&original).ok(),
        None => VaultPath::new(&original).ok(),
    }
}

/// How many numbered names [`tagged_copy_path`] tries before it gives up: far more copies of
/// one file on one day than a vault holds, so running out means `exists` cannot tell (a folder
/// it cannot read, say), not that every name is really taken.
pub const MAX_COPY_ATTEMPTS: u64 = 10_000;

/// [`conflict_copy_path`] with another word in the tag: `Plan (restored 2026-12-01).md` for a
/// deleted note restored where another file now is (R-3.10.41).
///
/// # Errors
/// If no valid name can be formed (never for a valid `path`), or if `exists` says every one of
/// [`MAX_COPY_ATTEMPTS`] names is taken.
pub fn tagged_copy_path(
    path: &VaultPath,
    word: &str,
    date: jiff::civil::Date,
    exists: &dyn Fn(&VaultPath) -> bool,
) -> Result<VaultPath, PathError> {
    let ext = path
        .extension()
        .map_or_else(String::new, |e| format!(".{e}"));
    let stem = path.file_stem();
    let parent = path.parent();
    let build = |name: &str| match &parent {
        Some(p) => p.join(name),
        None => VaultPath::new(name),
    };
    for n in 1..=MAX_COPY_ATTEMPTS {
        let tag = if n == 1 {
            format!("({word} {date})")
        } else {
            format!("({word} {date} {n})")
        };
        let mut stem: String = stem.to_owned();
        let candidate = loop {
            let name = if stem.is_empty() {
                format!("{tag}{ext}")
            } else {
                format!("{stem} {tag}{ext}")
            };
            match build(&name) {
                Ok(p) => break p,
                Err(e) if stem.is_empty() => {
                    // Even the bare tag does not fit with this extension: drop it.
                    break build(&tag).map_err(|_| e)?;
                }
                Err(_) => {
                    stem.pop();
                    let trimmed = stem.trim_end_matches([' ', '.']).len();
                    stem.truncate(trimmed);
                }
            }
        };
        if !exists(&candidate) {
            return Ok(candidate);
        }
    }
    Err(PathError::NoFreeName(path.to_string()))
}
