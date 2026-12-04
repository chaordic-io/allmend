// SPDX-License-Identifier: AGPL-3.0-or-later
//! git with Allmend's merge (R-3.3.119, R-3.3.120): the repository a vault folder is in, and
//! what `allmend init --git` and Settings → Vault write so `git pull` merges notes with
//! vault-core's merge: `*.md merge=allmend` in the vault's `.gitattributes` (a vault file, written
//! through the vault) and the driver in the repository's own config (`.git/config`, outside the
//! vault, appended here), which git never takes from a clone (gitattributes(5)).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub use super::UNTRACK_LOCAL;

/// The driver's name in `.gitattributes` and the config.
pub const DRIVER: &str = "allmend";

/// The `.gitattributes` line.
pub const ATTRIBUTES_LINE: &str = "*.md merge=allmend";

/// A new `.gitattributes`: the line, with what it is for.
pub const NEW_ATTRIBUTES: &str = "# Allmend merges notes without dropping text (`allmend init --git` on each clone).\n*.md merge=allmend\n";

/// The repository a vault folder is in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repository {
    /// The work tree's top folder.
    pub work_tree: PathBuf,
    /// The config file the driver goes in (the common one of a linked work tree).
    pub config: PathBuf,
    /// The work tree's own index file (a linked work tree has one of its own).
    pub index: PathBuf,
}

/// The repository whose work tree holds `root`: the nearest `.git` folder, or `.git` file
/// (`gitdir: …`, a linked work tree or submodule) at or above it; `None` outside one.
#[must_use]
pub fn repository(root: &Path) -> Option<Repository> {
    for dir in root.ancestors() {
        let dot_git = dir.join(".git");
        let Ok(meta) = std::fs::symlink_metadata(&dot_git) else {
            continue;
        };
        let git_dir = if meta.is_dir() {
            dot_git
        } else {
            let text = std::fs::read_to_string(&dot_git).ok()?;
            let target = text.trim().strip_prefix("gitdir:")?.trim();
            let target = PathBuf::from(target);
            if target.is_absolute() {
                target
            } else {
                dir.join(target)
            }
        };
        let index = git_dir.join("index");
        // A linked work tree keeps its config in the common folder `commondir` names.
        let common = std::fs::read_to_string(git_dir.join("commondir"))
            .ok()
            .map(|c| {
                let c = PathBuf::from(c.trim());
                if c.is_absolute() { c } else { git_dir.join(c) }
            })
            .unwrap_or(git_dir);
        return Some(Repository {
            work_tree: dir.to_path_buf(),
            config: common.join("config"),
            index,
        });
    }
    None
}

/// The driver's command line for git, which runs it with `sh`: the CLI's path in single quotes
/// (`/` for `\` on Windows, which git's `sh` takes), then `merge-driver %O %A %B %P`. An absolute
/// path, so the merge does not depend on `PATH`: without the program, git keeps only one side
/// in the file (spike §2).
#[must_use]
pub fn driver_command(cli: &Path) -> String {
    let path = cli.to_string_lossy().replace('\\', "/");
    let quoted = format!("'{}'", path.replace('\'', r"'\''"));
    format!("{quoted} merge-driver %O %A %B %P")
}

/// `value` as a git config value: in double quotes, `\` and `"` escaped.
fn config_value(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The config section that names the driver.
#[must_use]
pub fn config_section(cli: &Path) -> String {
    format!(
        "[merge \"{DRIVER}\"]\n\tname = {}\n\tdriver = {}\n",
        config_value("Allmend: notes merged, nothing dropped"),
        config_value(&driver_command(cli))
    )
}

/// Whether `line` is the header of the driver's section (`[merge "allmend"]`).
fn is_section_header(line: &str) -> bool {
    line.trim()
        .strip_prefix("[merge")
        .and_then(|r| r.strip_suffix(']'))
        .is_some_and(|name| name.trim().trim_matches('"') == DRIVER)
}

/// Whether `line` is any section's header.
fn is_any_header(line: &str) -> bool {
    line.trim_start().starts_with('[')
}

/// A config line's key and raw value, when it sets one (`key = value`; a bare `key` is true).
fn key_value(line: &str) -> Option<(&str, &str)> {
    let t = line.trim_start();
    if t.is_empty() || t.starts_with(['#', ';', '[']) {
        return None;
    }
    Some(match t.split_once('=') {
        Some((k, v)) => (k.trim(), v),
        None => (t.trim_end(), ""),
    })
}

/// A git config value as git reads it (git-config(1) "Syntax"): double quotes left out, the
/// escapes `\\`, `\"`, `\n`, `\t` and `\b` read, a `#` or `;` outside quotes starts a comment,
/// and the whitespace around the value outside quotes dropped.
fn read_value(raw: &str) -> String {
    let mut out = String::new();
    // The length of `out` up to its last character that is no unquoted whitespace.
    let mut kept = 0;
    let mut quoted = false;
    let mut chars = raw.trim_start().chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => quoted = !quoted,
            '\\' => {
                match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('b') => out.push('\u{8}'),
                    Some(other) => out.push(other),
                    None => {}
                }
                kept = out.len();
            }
            '#' | ';' if !quoted => break,
            c => {
                out.push(c);
                if quoted || !c.is_whitespace() {
                    kept = out.len();
                }
            }
        }
    }
    out.truncate(kept);
    out
}

/// The length of the repository's object ids its config gives (`extensions.objectFormat`):
/// 32 bytes for `sha256`, else SHA-1's 20.
#[must_use]
pub fn object_id_len(config: &str) -> usize {
    let mut inside = false;
    let mut sha256 = false;
    for line in config.lines() {
        if is_any_header(line) {
            inside = line
                .trim()
                .strip_prefix('[')
                .and_then(|r| r.strip_suffix(']'))
                .is_some_and(|name| name.trim().eq_ignore_ascii_case("extensions"));
            continue;
        }
        if inside
            && let Some((key, value)) = key_value(line)
            && key.eq_ignore_ascii_case("objectformat")
        {
            sha256 = read_value(value).eq_ignore_ascii_case("sha256");
        }
    }
    if sha256 { 32 } else { 20 }
}

/// How many files under the vault's `.allmend/local/` the index of the repository it is in
/// tracks (R-3.3.122): those `.allmend/.gitignore` (R-3.3.117) can't keep out, since git ignores
/// only what it does not track yet. Read from the index file (gitformat-index(5)), never by
/// running git; 0 outside a repository, without an index, and for an index this can't read (a
/// split index, another format), which is logged at debug level only: the notice and lint then
/// say nothing rather than something wrong.
#[must_use]
pub fn tracked_local_files(root: &Path) -> usize {
    let Some(repo) = repository(root) else {
        return 0;
    };
    let Ok(rel) = root.strip_prefix(&repo.work_tree) else {
        return 0;
    };
    let mut prefix = String::new();
    for c in rel.components() {
        if let std::path::Component::Normal(name) = c {
            let Some(name) = name.to_str() else {
                return 0; // git's paths are bytes, but a name that isn't UTF-8 here is rare enough
            };
            prefix.push_str(name);
            prefix.push('/');
        }
    }
    prefix.push_str(concat!(vault_dir!(), "/local/"));
    let Ok(bytes) = std::fs::read(&repo.index) else {
        return 0;
    };
    let id_len = std::fs::read_to_string(&repo.config).map_or(20, |c| object_id_len(&c));
    match super::git_index::count_under(&bytes, id_len, prefix.as_bytes()) {
        Ok(n) => n,
        Err(e) => {
            tracing::debug!(error = ?e, "git's index can't say what it tracks under .allmend/local");
            0
        }
    }
}

/// What the config says of the driver: `None` without the driver's section, else the command
/// its `driver` key names (the last one, as git reads it), `Some(None)` when it names none.
#[must_use]
pub fn configured_driver(config: &str) -> Option<Option<String>> {
    let mut found = None;
    let mut inside = false;
    for line in config.lines() {
        if is_any_header(line) {
            inside = is_section_header(line);
            if inside && found.is_none() {
                found = Some(None);
            }
            continue;
        }
        if inside
            && let Some((key, value)) = key_value(line)
            && key.eq_ignore_ascii_case("driver")
        {
            found = Some(Some(read_value(value)));
        }
    }
    found
}

/// What setting up the driver for `cli` does to the config text (R-3.3.120): whether it needs
/// the driver ([`config_with_driver`] has a change), and the driver its `[merge "allmend"]`
/// names now when that is rewritten (an allmend that moved): empty when the section names no
/// driver, `None` when there is no such section or it names `cli`'s already.
#[must_use]
pub fn config_plan(config: &str, cli: &Path) -> (bool, Option<String>) {
    let needed = config_with_driver(config, cli).is_some();
    let driver = configured_driver(config)
        .filter(|_| needed)
        .map(Option::unwrap_or_default);
    (needed, driver)
}

/// The config text with the driver for `cli`, as [`write_config`] writes it; `None` when it
/// has it already. Without the driver's section, the section is appended. With one that names
/// another driver (a moved allmend, R-3.3.120), only its `driver` lines are rewritten, each
/// keeping its line ending, or a `driver` line is put after the section's header when it has
/// none; every other line stays as it was.
#[must_use]
pub fn config_with_driver(config: &str, cli: &Path) -> Option<String> {
    let wanted = driver_command(cli);
    match configured_driver(config) {
        Some(Some(current)) if current == wanted => return None,
        None => {
            let mut new = config.to_owned();
            if !new.is_empty() && !new.ends_with('\n') {
                new.push('\n');
            }
            new.push_str(&config_section(cli));
            return Some(new);
        }
        Some(_) => {}
    }
    let line = format!("\tdriver = {}", config_value(&wanted));
    let has_driver_line = configured_driver(config) != Some(None);
    let mut out = String::with_capacity(config.len() + line.len());
    let mut inside = false;
    let mut continued = false;
    for raw in config.split_inclusive('\n') {
        let ending = &raw[raw.trim_end_matches(['\n', '\r']).len()..];
        let body = &raw[..raw.len() - ending.len()];
        if continued {
            // The rest of a rewritten `driver` value that went on over lines.
            continued = body.ends_with('\\');
            continue;
        }
        if is_any_header(body) {
            inside = is_section_header(body);
            out.push_str(raw);
            if inside && !has_driver_line {
                if ending.is_empty() {
                    out.push('\n');
                }
                out.push_str(&line);
                out.push_str(if ending.is_empty() { "\n" } else { ending });
            }
            continue;
        }
        if inside
            && let Some((key, _)) = key_value(body)
            && key.eq_ignore_ascii_case("driver")
        {
            out.push_str(&line);
            out.push_str(ending);
            continued = body.ends_with('\\');
            continue;
        }
        out.push_str(raw);
    }
    Some(out)
}

/// Whether `.gitattributes` text has the line.
#[must_use]
pub fn has_attributes_line(text: &str) -> bool {
    text.lines().any(|l| {
        let mut words = l.split_whitespace();
        words.next() == Some("*.md") && words.any(|w| w == "merge=allmend")
    })
}

/// Writes the driver for `cli` into the repository's config ([`config_with_driver`]): the
/// section appended when it is missing, its `driver` line rewritten when it names another
/// program. `false` when the config had it already.
///
/// # Errors
/// The config cannot be read or written.
pub fn write_config(repo: &Repository, cli: &Path) -> std::io::Result<bool> {
    let text = std::fs::read_to_string(&repo.config)?;
    let Some(new) = config_with_driver(&text, cli) else {
        return Ok(false);
    };
    // As git rewrites its config: through `config.lock`, made only if absent (git holds it
    // while it writes), then a rename over the config.
    let lock = repo.config.with_extension("lock");
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lock)
        .and_then(|mut f| {
            use std::io::Write as _;
            f.write_all(new.as_bytes())?;
            f.sync_all()
        });
    if let Err(e) = written {
        if e.kind() != std::io::ErrorKind::AlreadyExists {
            let _ = std::fs::remove_file(&lock);
        }
        return Err(e);
    }
    std::fs::rename(&lock, &repo.config).inspect_err(|_| {
        let _ = std::fs::remove_file(&lock);
    })?;
    Ok(true)
}
