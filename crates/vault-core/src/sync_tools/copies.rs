// SPDX-License-Identifier: AGPL-3.0-or-later
//! Sync tools' conflict copies (R-3.1.86): which file a name like `Note (Sam's conflicted copy
//! 2026-12-03).md` or `Note.sync-conflict-20261203-101500-ABCDEF7.md` is a copy of.
//!
//! Each tool's naming is one [`CopyPattern`] in [`COPY_PATTERNS`], written in a small pattern
//! language rather than code, so a tool or a variant is added as data. A pattern has `{stem}`
//! (the original's name without its extension), `{ext}` (the original's extension with its
//! dot, or nothing; always last) and placeholders for what the tool adds:
//!
//! | placeholder | matches |
//! |---|---|
//! | `{any}` | any text, maybe none (no `/`) |
//! | `{date}` | `YYYY-MM-DD` |
//! | `{ymd}` | 8 digits (`YYYYMMDD`) |
//! | `{hms}` | 6 digits (`HHMMSS`) |
//! | `{id7}` | 7 capital letters or digits (a Syncthing device's short id) |
//! | `{n}` | a number from 2, no leading zero (iCloud numbers its copies from 2) |
//! | `{host}` | a computer name: letters, digits and `-`, 1 to 63 |
//!
//! A pattern is `sure` when no ordinary name has its shape (`conflicted copy`,
//! `.sync-conflict-`); the others (`Note 2.md`) apply only when the vault is in that tool's
//! folder. Either way a name is a copy only when the file it names as its original exists, so a
//! copy is never the only version of something and hidden for it. A name whose `{host}` is no
//! computer name known to share the vault (`Project-ideas.md`, `Standup-2026-12-03.md`) is
//! only a *possible* copy ([`CopyOf::certain`] false): it stays a note, and lint says it may
//! be one (R-3.1.86; review question 25, product owner 2026-12-03).

use std::collections::HashSet;

use serde::Serialize;

use super::SyncTool;
use crate::paths::VaultPath;

/// How one tool names a conflict copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CopyPattern {
    /// The tool.
    pub tool: SyncTool,
    /// The copy's file name, in the pattern language of the module docs.
    pub form: &'static str,
    /// Whether no ordinary name has this shape, so it applies in every vault.
    pub sure: bool,
}

/// Every tool's conflict-copy names (sources: docs/spikes/2026-12-03-bring-your-own-sync.md §4:
/// Syncthing's run and read in its source; the others from their help pages, to be checked by
/// hand, §6).
pub const COPY_PATTERNS: &[CopyPattern] = &[
    // `Note (Sam's conflicted copy 2026-12-03).md`, `Note (conflicted copy 2026-12-03 1).md`.
    CopyPattern {
        tool: SyncTool::Dropbox,
        form: "{stem} ({any}conflicted copy{any}){ext}",
        sure: true,
    },
    // `Note.sync-conflict-20261203-101500-ABCDEF7.md`.
    CopyPattern {
        tool: SyncTool::Syncthing,
        form: "{stem}.sync-conflict-{ymd}-{hms}-{id7}{ext}",
        sure: true,
    },
    // `Note 2.md`.
    CopyPattern {
        tool: SyncTool::IcloudDrive,
        form: "{stem} {n}{ext}",
        sure: false,
    },
    // `Note-LAPTOP-7Q2.md`.
    CopyPattern {
        tool: SyncTool::Onedrive,
        form: "{stem}-{host}{ext}",
        sure: false,
    },
    // Google Drive for desktop: its documentation says only that it keeps both versions, not
    // how it names the second (spike §3), so there is no pattern until one is seen.
];

/// The pattern language's parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part<'a> {
    Lit(&'a str),
    Stem,
    Any,
    Date,
    Ymd,
    Hms,
    Id7,
    N,
    Host,
}

/// The parts of a form before its final `{ext}`; `None` for a form the language can't read
/// (every form in [`COPY_PATTERNS`] can, as a test checks).
fn parts(form: &str) -> Option<Vec<Part<'_>>> {
    let body = form.strip_suffix("{ext}")?;
    let mut out = Vec::new();
    let mut rest = body;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('{') {
            let end = after.find('}')?;
            out.push(match &after[..end] {
                "stem" => Part::Stem,
                "any" => Part::Any,
                "date" => Part::Date,
                "ymd" => Part::Ymd,
                "hms" => Part::Hms,
                "id7" => Part::Id7,
                "n" => Part::N,
                "host" => Part::Host,
                _ => return None,
            });
            rest = &after[end + 1..];
        } else {
            let end = rest.find('{').unwrap_or(rest.len());
            out.push(Part::Lit(&rest[..end]));
            rest = &rest[end..];
        }
    }
    (out.iter().filter(|p| **p == Part::Stem).count() == 1).then_some(out)
}

/// One way a name fills a pattern: the original's stem, and the `{host}` it names, if any.
type Filled<'n> = (&'n str, Option<&'n str>);

/// Every way `name` (without its extension) fills `parts`, as the stem and `{host}` each gives.
fn stems<'n>(parts: &[Part<'_>], name: &'n str) -> Vec<Filled<'n>> {
    let mut out = Vec::new();
    fill(parts, name, (None, None), &mut out);
    out
}

/// The lengths in bytes that `part` may take at the start of `rest`, longest first.
fn lengths(part: Part<'_>, rest: &str) -> Vec<usize> {
    let run = |ok: fn(char) -> bool| rest.chars().take_while(|c| ok(*c)).count();
    let digits = run(|c| c.is_ascii_digit());
    match part {
        Part::Lit(lit) => {
            if rest.starts_with(lit) {
                vec![lit.len()]
            } else {
                vec![]
            }
        }
        // Text without a path separator; byte lengths at character boundaries.
        Part::Stem | Part::Any => {
            let limit = rest.find('/').unwrap_or(rest.len());
            let min = usize::from(part == Part::Stem);
            let mut lens: Vec<usize> = rest[..limit]
                .char_indices()
                .map(|(i, _)| i)
                .chain([limit])
                .filter(|&i| i >= min)
                .collect();
            lens.reverse();
            lens
        }
        Part::Date => {
            let b = rest.as_bytes();
            let ok = b.len() >= 10
                && b[..10].iter().enumerate().all(|(i, c)| match i {
                    4 | 7 => *c == b'-',
                    _ => c.is_ascii_digit(),
                });
            if ok { vec![10] } else { vec![] }
        }
        Part::Ymd => {
            if digits >= 8 {
                vec![8]
            } else {
                vec![]
            }
        }
        Part::Hms => {
            if digits >= 6 {
                vec![6]
            } else {
                vec![]
            }
        }
        Part::Id7 => {
            if run(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) >= 7 {
                vec![7]
            } else {
                vec![]
            }
        }
        Part::N => {
            if rest.starts_with('0') {
                return vec![];
            }
            (1..=digits.min(9))
                .rev()
                .filter(|&d| rest[..d].parse::<u32>().is_ok_and(|n| n >= 2))
                .collect()
        }
        Part::Host => {
            let n = run(|c| c.is_ascii_alphanumeric() || c == '-').min(63);
            (1..=n).rev().collect()
        }
    }
}

fn fill<'n>(
    parts: &[Part<'_>],
    rest: &'n str,
    got: (Option<&'n str>, Option<&'n str>),
    out: &mut Vec<Filled<'n>>,
) {
    let Some((first, others)) = parts.split_first() else {
        if rest.is_empty()
            && let (Some(stem), host) = got
            && !out.contains(&(stem, host))
        {
            out.push((stem, host));
        }
        return;
    };
    for len in lengths(*first, rest) {
        let (taken, left) = rest.split_at(len);
        let got = match first {
            Part::Stem => (Some(taken), got.1),
            Part::Host => (got.0, Some(taken)),
            _ => got,
        };
        fill(others, left, got, out);
    }
}

/// The names `name` may be a conflict copy of under `pattern`: each way it fills the pattern,
/// as the original's name, with whether it is one for certain: a `{host}` it fills must be one
/// of `hosts` (any case).
fn originals(pattern: &CopyPattern, name: &str, hosts: &[String]) -> Vec<(String, bool)> {
    let Some(parts) = parts(pattern.form) else {
        return Vec::new();
    };
    // Most names lack the pattern's fixed text; they are passed over without a search.
    if parts
        .iter()
        .any(|p| matches!(p, Part::Lit(l) if !name.contains(l)))
    {
        return Vec::new();
    }
    // The extension is the copy's last `.xyz`, or none.
    let mut splits = vec![(name, "")];
    if let Some(dot) = name.rfind('.')
        && dot > 0
        && dot + 1 < name.len()
    {
        splits.push((&name[..dot], &name[dot..]));
    }
    let mut out: Vec<(String, bool)> = Vec::new();
    for (body, ext) in splits {
        for (stem, host) in stems(&parts, body) {
            let original = format!("{stem}{ext}");
            let certain =
                host.is_none_or(|h| hosts.iter().any(|known| known.eq_ignore_ascii_case(h)));
            if original == name {
                continue;
            }
            match out.iter_mut().find(|(o, _)| *o == original) {
                Some(seen) => seen.1 |= certain,
                None => out.push((original, certain)),
            }
        }
    }
    out
}

/// A conflict copy and the file it is a copy of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CopyOf {
    /// The original, in the same folder.
    pub original: VaultPath,
    /// The tool whose naming it has.
    pub tool: SyncTool,
    /// Whether it is a copy for certain, so it is no note: false for a name whose computer
    /// name (`OneDrive`'s `{host}`) is none known to share the vault, which stays a note and
    /// which lint reports as a possible copy (R-3.1.86).
    pub certain: bool,
}

/// How deep a copy of a copy is followed to its original.
const MAX_DEPTH: usize = 4;

/// Where a name is looked at: the tools the vault's folder is in (R-3.3.118), whose uncertain
/// patterns then count, and the names of the computers known to share it, which `OneDrive`'s
/// `{host}` must be for a copy to be one for certain (R-3.1.86).
#[derive(Debug, Clone, Copy)]
pub struct CopyContext<'a> {
    /// The tools the vault's folder is in.
    pub active: &'a [SyncTool],
    /// The computer names known to share the vault ([`crate::vault::Vault::computer_names`]).
    pub hosts: &'a [String],
}

/// Whether `path` is a sync tool's conflict copy (R-3.1.86): its name fills a pattern of
/// [`COPY_PATTERNS`] that is sure, or whose tool is in `at.active`, and the original it names
/// `exists`. A copy of a copy names the first original that is no copy for certain itself. A
/// name that is a copy for certain under one pattern is one, whatever another pattern makes of
/// it.
#[must_use]
pub fn copy_of(
    path: &VaultPath,
    at: CopyContext<'_>,
    exists: &dyn Fn(&VaultPath) -> bool,
) -> Option<CopyOf> {
    let mut found = one_step(path, at, exists)?;
    for _ in 0..MAX_DEPTH {
        // A possible copy is a note, so the first original that is no copy for certain.
        match one_step(&found.original, at, exists) {
            Some(next) if next.certain => found.original = next.original,
            _ => break,
        }
    }
    Some(found)
}

fn one_step(
    path: &VaultPath,
    at: CopyContext<'_>,
    exists: &dyn Fn(&VaultPath) -> bool,
) -> Option<CopyOf> {
    let name = path.file_name();
    let folder = path.parent();
    let mut possible = None;
    for pattern in COPY_PATTERNS
        .iter()
        .filter(|p| p.sure || at.active.contains(&p.tool))
    {
        for (original, certain) in originals(pattern, name, at.hosts) {
            let full = match &folder {
                Some(f) => format!("{}/{original}", f.as_str()),
                None => original,
            };
            if let Ok(original) = VaultPath::new(&full)
                && exists(&original)
            {
                let found = CopyOf {
                    original,
                    tool: pattern.tool,
                    certain,
                };
                if certain {
                    return Some(found);
                }
                possible.get_or_insert(found);
            }
        }
    }
    possible
}

/// Every conflict copy among `files` ([`copy_of`] with `files` as what exists), the possible
/// ones included, in path order.
#[must_use]
pub fn conflict_copies(files: &[VaultPath], at: CopyContext<'_>) -> Vec<(VaultPath, CopyOf)> {
    let set: HashSet<&VaultPath> = files.iter().collect();
    let exists = |p: &VaultPath| set.contains(p);
    let mut out: Vec<(VaultPath, CopyOf)> = files
        .iter()
        .filter_map(|f| copy_of(f, at, &exists).map(|c| (f.clone(), c)))
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
pub(super) mod pattern_testing {
    //! Writing a name from a pattern, for the property tests.
    use super::{Part, parts};

    /// The values a test fills one pattern's placeholders with.
    #[derive(Debug, Clone)]
    pub struct Fill {
        pub any: String,
        pub date: String,
        pub ymd: String,
        pub hms: String,
        pub id7: String,
        pub n: u32,
        pub host: String,
    }

    /// The copy's name the pattern `form` gives for `stem` and `ext`.
    pub fn render(form: &str, stem: &str, ext: &str, fill: &Fill) -> String {
        let mut out = String::new();
        for part in parts(form).unwrap() {
            match part {
                Part::Lit(l) => out.push_str(l),
                Part::Stem => out.push_str(stem),
                Part::Any => out.push_str(&fill.any),
                Part::Date => out.push_str(&fill.date),
                Part::Ymd => out.push_str(&fill.ymd),
                Part::Hms => out.push_str(&fill.hms),
                Part::Id7 => out.push_str(&fill.id7),
                Part::N => out.push_str(&fill.n.to_string()),
                Part::Host => out.push_str(&fill.host),
            }
        }
        out.push_str(ext);
        out
    }

    /// Whether every form can be read.
    pub fn readable(form: &str) -> bool {
        parts(form).is_some()
    }
}
