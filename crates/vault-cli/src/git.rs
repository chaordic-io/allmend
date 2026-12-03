// SPDX-License-Identifier: AGPL-3.0-or-later
//! git with Allmend's merge (R-3.3.119, R-3.3.120; docs/proposals/bring-your-own-sync.md §3.4):
//! `allmend merge-driver`, which git runs for every note both sides changed, and
//! `allmend init --git`, which sets it up for one clone.

use std::fmt::Write as _;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use vault_core::history::Actor;
use vault_core::merge::{MergeContext, SideInfo, merge3};
use vault_core::paths::VaultPath;
use vault_core::session::api::GitSetup;

use crate::commands::{Failure, fail, print};

/// `allmend merge-driver <base> <ours> <theirs> <path>` (git's `%O %A %B %P`): merges the
/// note three ways with vault-core's merge (R-3.4.1 to R-3.4.14) and writes the result into
/// `<ours>`, as git expects. Exit 0 always when the three are text, clashes included: they
/// are kept as a conflict callout (R-3.4.13), never git's markers, so `git pull` never stops on
/// a note and nothing is dropped (§Q3 (a), assumed 2026-12-03, not confirmed). A version that
/// is not UTF-8 text (or can't be read) leaves `<ours>` as it is and exits 1, which git takes
/// as a conflict, its other side kept in the index.
pub fn merge_driver(base: &Path, ours: &Path, theirs: &Path, path: &str) -> u8 {
    let read = |p: &Path| {
        std::fs::read(p)
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
    };
    let (Some(base), Some(local), Some(remote)) = (read(base), read(ours), read(theirs)) else {
        eprintln!("allmend merge-driver: `{path}` is not text on every side; left to git");
        return 1;
    };
    let note = VaultPath::new(path)
        .or_else(|_| VaultPath::new("note.md"))
        .unwrap_or_else(|_| unreachable!("a fixed path is valid"));
    let now = jiff::Timestamp::now();
    let ctx = MergeContext {
        path: note,
        local: SideInfo {
            actor: "git: this side".to_owned(),
            at: now,
        },
        remote: SideInfo {
            actor: "git: the other side".to_owned(),
            at: now,
        },
        time_zone: jiff::tz::TimeZone::system(),
    };
    let merged = merge3(&base, &local, &remote, &ctx);
    match std::fs::write(ours, merged.text.as_bytes()) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("allmend merge-driver: could not write the merge of `{path}`: {e}");
            1
        }
    }
}

/// This program's own path, for the driver's command line: the file the running `allmend`
/// is (the copy the desktop app keeps, R-3.6.74, when run from there).
pub(crate) fn this_program() -> Result<PathBuf, Failure> {
    std::env::current_exe().map_err(|e| fail(1, format!("cannot tell where allmend is: {e}")))
}

/// `allmend init --git` on a vault (R-3.3.120): what it writes, written unless `dry_run`. Its
/// errors exit as every write's do (R-3.3.53): a `.gitattributes` that kept changing 4, a vault
/// that cannot be read 3, no git repository 1.
pub(crate) fn set_up(root: &Path, dry_run: bool) -> Result<Value, Failure> {
    let mut session = crate::commands::session(Some(root))?;
    let cli = this_program()?;
    let done = session
        .git_setup(&cli, !dry_run, &Actor::Cli)
        .map_err(crate::commands::api_failure)?;
    Ok(json!(done))
}

/// What `allmend init --git --dry-run` would write for a vault not made yet at `root` (R-3.3.120,
/// R-3.3.56): the same plan as [`set_up`]'s, from the folder's own `.gitattributes` (none when
/// the folder or the file is not there) and `repo`, the repository `init` found it in. It has
/// no vault id yet, so the plan names none. Reads only.
pub(crate) fn plan_new(
    root: &Path,
    repo: &vault_core::sync_tools::git::Repository,
) -> Result<Value, Failure> {
    let cli = this_program()?;
    let attributes = std::fs::read_to_string(root.join(".gitattributes")).ok();
    let mut v = json!(GitSetup::plan(
        String::new(),
        repo,
        &cli,
        attributes.as_deref()
    ));
    if let Some(plan) = v.as_object_mut() {
        plan.remove("vault");
    }
    Ok(v)
}

/// [`set_up`]'s result as text: each file and what goes into it.
pub(crate) fn describe(v: &Value) -> String {
    let mut text = String::new();
    let done = v["written"].as_bool().unwrap_or(false);
    let verb = if done { "Wrote" } else { "Would write" };
    if v["attributes_needed"].as_bool().unwrap_or(false) {
        let _ = writeln!(
            text,
            "{verb} to .gitattributes in the vault:\n  {}",
            v["attributes_line"].as_str().unwrap_or("")
        );
    }
    if v["config_needed"].as_bool().unwrap_or(false) {
        // A driver of another allmend (one that moved) is said, then its line rewritten.
        if let Some(old) = v["config_driver"].as_str() {
            let shown = if old.is_empty() { "no program" } else { old };
            let _ = writeln!(
                text,
                "git's merge driver runs another allmend: {shown}\n{} it with this one.",
                if done { "Replaced" } else { "Would replace" }
            );
        }
        let _ = writeln!(text, "{verb} to {}:", v["config"].as_str().unwrap_or(""));
        for l in v["config_section"].as_str().unwrap_or("").lines() {
            let _ = writeln!(text, "  {l}");
        }
    }
    if text.is_empty() {
        text.push_str("git already merges this vault's notes with allmend\n");
    } else if done {
        text.push_str("Run `allmend init --git` on every clone: git keeps the driver per clone.\n");
    }
    text
}

/// `allmend init --git` on a vault that exists.
pub(crate) fn init_git(
    root: &Path,
    dry_run: bool,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let v = set_up(root, dry_run)?;
    print(out, json, &v, describe)?;
    Ok(0)
}
