// SPDX-License-Identifier: AGPL-3.0-or-later
//! The read log (R-3.3.97, R-3.10.36): which notes and tasks agents read through `allmend mcp` on
//! this device, one JSON line per read in `.allmend/local/reads/<YYYY-MM-DD>.jsonl`.
//!
//! Like presence (R-3.3.83) it is device state under `.allmend/local/`, which no listing,
//! watcher, history or sync ever sees (R-3.3.1). It holds paths and ids, never a note's text. A
//! line that can't be read is skipped; losing the log loses only suggestions and the timeline's
//! reads. It is off on this device while `.allmend/local/reads/off` exists.

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use super::{Fs, FsError};
use crate::paths::VaultPath;

/// The read log's folder under [`LOCAL_DIR`](super::LOCAL_DIR), the folder [`Fs::local_dir`]
/// gives: one name, so [`READS_DIR`] and the folder [`day_files`] lists never differ.
macro_rules! reads_subdir {
    () => {
        "reads"
    };
}

/// The read log's folder.
pub const READS_DIR: &str = concat!(vault_dir!(), "/local/", reads_subdir!());

/// The file whose presence turns the log off on this device (R-3.6.90).
pub const OFF_PATH: &str = concat!(vault_dir!(), "/local/", reads_subdir!(), "/off");

/// How many days of reads are kept and read: history's compaction window (R-3.3.12).
pub const KEEP_DAYS: i64 = 30;

/// What was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReadKind {
    /// `get_task`: a task, by id.
    Task,
    /// `get_task_context`: a task's context pack, by id.
    Context,
    /// `read_note`: a note, by path.
    Note,
    /// `get_backlinks`: what links to a note, by path.
    Backlinks,
}

/// One read (R-3.3.97).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Read {
    /// When.
    pub time: Timestamp,
    /// Who: `agent:<name>`.
    pub actor: String,
    /// The reading server's instance, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
    /// What was read.
    pub kind: ReadKind,
    /// The note, for `note` and `backlinks`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The task's `@id`, for `task` and `context`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The task the instance held when it read (a standing claim, R-3.3.79), if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
}

/// The UTC day of `time`, as day files are named.
#[must_use]
pub fn day_of(time: Timestamp) -> String {
    time.strftime("%Y-%m-%d").to_string()
}

/// The day file of `day` (`YYYY-MM-DD`).
fn day_path(day: &str) -> Option<VaultPath> {
    VaultPath::new(&format!("{READS_DIR}/{day}.jsonl")).ok()
}

fn off_path() -> VaultPath {
    // A constant that is a valid vault path.
    VaultPath::new(OFF_PATH).unwrap_or_else(|_| unreachable!())
}

/// Whether the log is on on this device: it is unless the off file exists. When that can't be
/// told (a storage error), off: nothing is recorded that the person may have turned off.
#[must_use]
pub fn enabled(fs: &dyn Fs) -> bool {
    fs.exists(&off_path()).is_ok_and(|off| !off)
}

/// Turns the log on or off on this device (R-3.6.90).
///
/// # Errors
/// Storage errors.
pub fn set_enabled(fs: &dyn Fs, on: bool) -> Result<(), FsError> {
    let off = off_path();
    if on {
        match fs.remove(&off) {
            Ok(()) | Err(FsError::NotFound(_)) => Ok(()),
            Err(e) => Err(e),
        }
    } else {
        fs.write_atomic(&off, b"")
    }
}

/// Appends `read` to its day's file, unless the log is off.
///
/// # Errors
/// Storage errors (the caller warns once per run and goes on, R-3.3.97).
pub fn record(fs: &dyn Fs, read: &Read) -> Result<(), FsError> {
    if !enabled(fs) {
        return Ok(());
    }
    let Some(path) = day_path(&day_of(read.time)) else {
        return Ok(());
    };
    // Serialising strings and a timestamp cannot fail.
    let mut line = serde_json::to_string(read).unwrap_or_default();
    line.push('\n');
    fs.append(&path, line.as_bytes())
}

/// The reads of the `KEEP_DAYS` UTC days up to `now`, oldest day first, each day in the order it
/// was written. Read by day name, so it works on any storage; a line that can't be read is
/// skipped, and a day that can't be read is no reads.
#[must_use]
pub fn recent(fs: &dyn Fs, now: Timestamp) -> Vec<Read> {
    let mut out = Vec::new();
    for back in (0..KEEP_DAYS).rev() {
        let Some(day) = now.checked_sub(SignedDuration::from_hours(24 * back)).ok() else {
            continue;
        };
        let Some(bytes) = day_path(&day_of(day)).and_then(|p| fs.read(&p).ok().flatten()) else {
            continue;
        };
        out.extend(
            bytes
                .split(|&b| b == b'\n')
                .filter_map(|line| serde_json::from_slice::<Read>(line).ok()),
        );
    }
    out
}

/// The day files on this device, by day, in day order: listed in the folder itself where the
/// storage is a local folder, as presence is (R-3.3.83); empty elsewhere (the web, which runs no
/// `allmend mcp` and so has no reads).
#[must_use]
pub fn day_files(fs: &dyn Fs) -> Vec<(String, VaultPath)> {
    let Some(local) = fs.local_dir() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(local.join(reads_subdir!())) else {
        return Vec::new();
    };
    let mut out: Vec<(String, VaultPath)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter_map(|name| {
            let day = name.strip_suffix(".jsonl")?;
            day.parse::<jiff::civil::Date>().ok()?;
            Some((day.to_owned(), day_path(day)?))
        })
        .collect();
    out.sort();
    out
}

/// Removes the day files older than `KEEP_DAYS` before `now` (R-3.3.97); how many it removed.
/// Every expired file is tried: one that can't be removed waits for a later open and never
/// keeps the others.
///
/// # Errors
/// The first storage error, once every file has been tried.
pub fn prune(fs: &dyn Fs, now: Timestamp) -> Result<usize, FsError> {
    let cutoff = day_of(now - SignedDuration::from_hours(24 * (KEEP_DAYS - 1)));
    let mut removed = 0;
    let mut first_error = None;
    // `YYYY-MM-DD` sorts as the date does.
    for (_, path) in day_files(fs).into_iter().filter(|(day, _)| *day < cutoff) {
        match remove_if_there(fs, &path) {
            Ok(()) => removed += 1,
            Err(e) => {
                first_error.get_or_insert(e);
            }
        }
    }
    first_error.map_or(Ok(removed), Err)
}

/// Forgets every read on this device ("Forget what agents read", R-3.6.90): removes each day
/// file, and gives how many reads they held. A file that can't be read counts no reads and is
/// removed all the same; every file is tried.
///
/// # Errors
/// The first storage error, once every file has been tried.
pub fn forget(fs: &dyn Fs) -> Result<usize, FsError> {
    let mut reads = 0;
    let mut first_error = None;
    for (_, path) in day_files(fs) {
        if let Ok(Some(bytes)) = fs.read(&path) {
            reads += bytes
                .split(|&b| b == b'\n')
                .filter(|line| serde_json::from_slice::<Read>(line).is_ok())
                .count();
        }
        if let Err(e) = remove_if_there(fs, &path) {
            first_error.get_or_insert(e);
        }
    }
    first_error.map_or(Ok(reads), Err)
}

fn remove_if_there(fs: &dyn Fs, path: &VaultPath) -> Result<(), FsError> {
    match fs.remove(path) {
        Ok(()) | Err(FsError::NotFound(_)) => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests;
