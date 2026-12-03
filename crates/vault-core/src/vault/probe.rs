// SPDX-License-Identifier: AGPL-3.0-or-later
//! "Check connection" for a sandbox (R-3.3.93; docs/spikes/2026-11-30-sandbox-mounts.md): does
//! a sandbox that mounts the vault reach the same folder as the app, are its writes reported to
//! the app, does the vault's write lock reach across the mount, and do the files it makes belong
//! to the person?
//!
//! The two sides talk through two files in `.allmend/local/probe/` (never listed, synced,
//! watched or in history, R-3.3.1), each written only by its own side: `<code>.app.json` by the
//! app ([`host`]) and `<code>.sandbox.json` by `allmend check` in the sandbox ([`sandbox`]).
//! Each moves through its phases as it sees the other's:
//!
//! 1. The app writes its file (`waiting`) and shows the code.
//! 2. The sandbox reads it (the same vault), checks it may open `write.lock` for writing,
//!    notes the file system and whether the atomic exchange works, creates and removes
//!    `.allmend-tmp-probe-<code>` in the vault's root (a temporary name: never listed or
//!    recorded, but the app's watcher reports it as a probe event) and says `ready`.
//! 3. The app takes the write lock and says `holding`; the sandbox tries the lock without
//!    waiting ([`NativeFs::try_lock_once`]) and says `tried`; the app lets go (`released`).
//! 4. The sandbox takes the lock and says `holding`; the app tries it and says `tried`; the
//!    sandbox lets go and says `done`.
//! 5. The app writes the result: the four lines, which both sides show.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use super::presence::{Mount, mount_of};
use super::{Fs, FsError, LockTry, NativeFs};
use crate::paths::VaultPath;

/// The folder of the check's files, under `.allmend/local/`.
pub const PROBE_DIR: &str = concat!(vault_dir!(), "/local/probe");

/// The start of the name of the file the sandbox creates and removes in the vault's root so
/// the app's watcher sees an event; it holds [`TEMP_MARKER`], so nothing lists or records it.
pub const EVENT_PREFIX: &str = concat!(vault_dir!(), "-tmp-probe-");

/// How long a code is good for (R-3.3.93).
pub const CODE_LIFETIME: SignedDuration = SignedDuration::from_secs(600);

/// The letters of a code: no 0/O or 1/I to mix up.
const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

/// How long a code is.
pub const CODE_LEN: usize = 6;

/// The waits of the check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timings {
    /// How often a side looks at the other's file.
    pub poll: Duration,
    /// How long a side waits for the other's next step once the check runs.
    pub answer: Duration,
    /// How long after the sandbox's event the app still waits to see it.
    pub event: Duration,
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            poll: Duration::from_millis(50),
            answer: Duration::from_secs(10),
            event: Duration::from_secs(2),
        }
    }
}

/// One line of the result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Line {
    /// ✓
    Pass,
    /// ✗, with its fix.
    Fail,
    /// The check didn't get that far.
    NotChecked,
}

impl Line {
    /// Every value, for the shells that list them (the UI decodes these names).
    pub const ALL: [Self; 3] = [Self::Pass, Self::Fail, Self::NotChecked];

    fn of(pass: bool) -> Self {
        if pass { Self::Pass } else { Self::Fail }
    }
}

/// What the check found (R-3.3.93).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckResult {
    /// The sandbox found the app's code in its vault folder.
    pub same_vault: Line,
    /// The app's watcher saw the sandbox's event in time.
    pub writes_reach_app: Line,
    /// The write lock reached across the mount both ways (the lock folder, which every
    /// writer takes; R-3.3.7).
    pub locks_shared: Line,
    /// The sandbox may write the lock file, and the files it makes belong to the app's user.
    pub owned_by_you: Line,
    /// How the sandbox reaches the folder.
    pub mount: Option<Mount>,
    /// Whether the atomic exchange works on the sandbox's mount.
    pub exchange: Option<bool>,
    /// Whether the kernel lock (`flock`) also reached across, both ways; informational: the
    /// lock folder is what makes the lock hold.
    pub kernel_locks_shared: Option<bool>,
}

impl CheckResult {
    /// Every line passed.
    #[must_use]
    pub fn all_pass(&self) -> bool {
        [
            self.same_vault,
            self.writes_reach_app,
            self.locks_shared,
            self.owned_by_you,
        ]
        .iter()
        .all(|l| *l == Line::Pass)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AppPhase {
    Waiting,
    Holding,
    Released,
    Tried,
    Result,
    Expired,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct AppFile {
    code: String,
    expires: Timestamp,
    phase: AppPhase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tried: Option<LockTry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    result: Option<CheckResult>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SandboxPhase {
    Ready,
    Tried,
    Holding,
    Done,
}

/// What the sandbox found on its side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Facts {
    mount: Mount,
    writable: bool,
    exchange: bool,
    event: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SandboxFile {
    phase: SandboxPhase,
    facts: Facts,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tried: Option<LockTry>,
}

fn app_path(code: &str) -> VaultPath {
    file(code, "app")
}

fn sandbox_path(code: &str) -> VaultPath {
    file(code, "sandbox")
}

fn file(code: &str, side: &str) -> VaultPath {
    #[allow(clippy::expect_used)] // a normalised code is ASCII letters and digits
    VaultPath::new(&format!("{PROBE_DIR}/{code}.{side}.json")).expect("a portable probe path")
}

/// A code as typed, made canonical: upper case, without spaces or dashes; `None` when it
/// isn't one.
#[must_use]
pub fn normalise(code: &str) -> Option<String> {
    let code: String = code
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    (code.len() == CODE_LEN && code.bytes().all(|b| ALPHABET.contains(&b))).then_some(code)
}

fn new_code() -> String {
    // Without OS randomness, the clock and the process tell codes apart well enough: a code
    // only has to differ from the other checks of the same vault.
    let fallback = || {
        let ns = Timestamp::now().as_nanosecond().unsigned_abs();
        u64::from(std::process::id()).rotate_left(32)
            ^ u64::try_from(ns % u128::from(u64::MAX)).unwrap_or(0)
    };
    let mut bits = getrandom::u64().unwrap_or_else(|_| fallback());
    let base = ALPHABET.len() as u64;
    (0..CODE_LEN)
        .map(|_| {
            let at = usize::try_from(bits % base).unwrap_or(0);
            bits /= base;
            char::from(ALPHABET[at])
        })
        .collect()
}

fn read<T: for<'de> Deserialize<'de>>(fs: &dyn Fs, path: &VaultPath) -> Option<T> {
    fs.read(path)
        .ok()
        .flatten()
        .and_then(|b| serde_json::from_slice(&b).ok())
}

fn write<T: Serialize>(fs: &dyn Fs, path: &VaultPath, value: &T) -> Result<(), FsError> {
    // Plain data with string keys: serialising cannot fail.
    fs.write_atomic(path, &serde_json::to_vec(value).unwrap_or_default())
}

/// Removes the check's files whose code expired; best effort. The probe folder sits in the
/// vault, which a sandbox may write: a probe folder (or `.allmend/local`) that is a link is not
/// swept, only names of the check's own files are considered, and each is removed through
/// [`NativeFs`], which refuses a path through a link (R-3.3.1;
/// docs/decisions/2026-11-27-paths-through-a-symlink-are-refused.md), so nothing outside the
/// vault is ever removed and no stray name stops a check.
fn sweep(fs: &NativeFs, now: Timestamp) {
    #[allow(clippy::expect_used)] // a fixed, portable path
    let dir = VaultPath::new(PROBE_DIR).expect("a portable probe folder");
    if fs.refuse_symlink(&dir).is_err() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(probe_dir(fs)) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let Some((code, side)) = check_file(&name) else {
            continue;
        };
        let expired = read::<AppFile>(fs, &app_path(code)).is_none_or(|a| a.expires < now);
        if expired {
            let _ = fs.remove(&file(code, side));
        }
    }
}

/// The code and side of a check's file name, `<code>.<app|sandbox>.json` with a canonical
/// code; `None` for any other name.
fn check_file(name: &str) -> Option<(&str, &str)> {
    let (code, rest) = name.split_once('.')?;
    let side = rest.strip_suffix(".json")?;
    let canonical = normalise(code).is_some_and(|c| c == code);
    (canonical && matches!(side, "app" | "sandbox")).then_some((code, side))
}

fn probe_dir(fs: &NativeFs) -> PathBuf {
    fs.root().join(PROBE_DIR)
}

/// Starts a check: a new code, its file written (`waiting`), the files of expired codes
/// removed. Run [`host`] with the code next.
///
/// # Errors
/// Storage errors.
pub fn start(fs: &NativeFs, now: Timestamp) -> Result<String, FsError> {
    sweep(fs, now);
    let code = new_code();
    write(
        fs,
        &app_path(&code),
        &AppFile {
            code: code.clone(),
            expires: now + CODE_LIFETIME,
            phase: AppPhase::Waiting,
            tried: None,
            result: None,
        },
    )?;
    Ok(code)
}

/// Where a check stands, for the app to show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Status {
    /// Waiting for the sandbox to run the command.
    Waiting,
    /// The sandbox answered; the check runs.
    Running,
    /// The result.
    Done {
        /// What it found.
        result: CheckResult,
    },
    /// The code expired before the sandbox answered.
    Expired,
    /// No check with that code (cancelled, or swept).
    Gone,
}

impl Status {
    /// The name of every state, as `state` carries it (the UI decodes these names).
    pub const STATES: [&'static str; 5] = ["waiting", "running", "done", "expired", "gone"];
}

/// Where the check `code` stands.
#[must_use]
pub fn status(fs: &dyn Fs, code: &str) -> Status {
    match read::<AppFile>(fs, &app_path(code)) {
        None => Status::Gone,
        Some(AppFile {
            phase: AppPhase::Result,
            result: Some(result),
            ..
        }) => Status::Done { result },
        Some(AppFile {
            phase: AppPhase::Expired,
            ..
        }) => Status::Expired,
        Some(AppFile {
            phase: AppPhase::Waiting,
            ..
        }) => Status::Waiting,
        Some(_) => Status::Running,
    }
}

/// Ends the check `code`: its files are removed, so [`host`] and [`sandbox`] stop.
pub fn cancel(fs: &NativeFs, code: &str) {
    let _ = fs.remove(&app_path(code));
    let _ = fs.remove(&sandbox_path(code));
}

/// Waits until `pick` finds what it wants in the other side's file, `cancelled` says stop, or
/// `until` passes.
fn wait_for<T>(
    timings: Timings,
    until: Instant,
    cancelled: &dyn Fn() -> bool,
    mut pick: impl FnMut() -> Option<T>,
) -> Option<T> {
    loop {
        if let Some(found) = pick() {
            return Some(found);
        }
        if cancelled() || Instant::now() >= until {
            return None;
        }
        std::thread::sleep(timings.poll);
    }
}

fn sandbox_at(fs: &dyn Fs, code: &str, phase: SandboxPhase) -> Option<SandboxFile> {
    read::<SandboxFile>(fs, &sandbox_path(code)).filter(|s| s.phase == phase)
}

/// The app's side of the check `code` ([`start`] first): waits for the sandbox until the code
/// expires (or `cancelled`), runs the lock steps, and writes the result. `event_seen` says
/// whether the app's watcher saw the sandbox's event ([`EVENT_PREFIX`]). Blocking: run it on
/// a thread of its own. Holds the vault's write lock for up to [`Timings::answer`] while the
/// sandbox tries it.
///
/// # Errors
/// Storage errors writing its file.
pub fn host(
    fs: &NativeFs,
    code: &str,
    event_seen: &dyn Fn() -> bool,
    timings: Timings,
) -> Result<Option<CheckResult>, FsError> {
    let Some(mut mine) = read::<AppFile>(fs, &app_path(code)) else {
        return Ok(None);
    };
    let gone = || !fs.exists(&app_path(code)).unwrap_or(false);
    let left = mine.expires.duration_since(Timestamp::now());
    let until = Instant::now() + Duration::try_from(left).unwrap_or(Duration::ZERO);
    let Some(ready) = wait_for(timings, until, &gone, || {
        sandbox_at(fs, code, SandboxPhase::Ready)
    }) else {
        if !gone() {
            mine.phase = AppPhase::Expired;
            write(fs, &app_path(code), &mine)?;
        }
        return Ok(None);
    };
    let seen_ready = Instant::now();
    let facts = ready.facts;
    let mut result = CheckResult {
        same_vault: Line::Pass,
        writes_reach_app: Line::NotChecked,
        locks_shared: Line::NotChecked,
        owned_by_you: Line::of(facts.writable && same_owner(fs, code)),
        mount: Some(facts.mount),
        exchange: Some(facts.exchange),
        kernel_locks_shared: None,
    };
    // Step 3: the app holds, the sandbox tries.
    let mut theirs: Option<LockTry> = None;
    fs.with_lock(&mut || {
        mine.phase = AppPhase::Holding;
        write(fs, &app_path(code), &mine)?;
        let until = Instant::now() + timings.answer;
        theirs = wait_for(timings, until, &gone, || {
            sandbox_at(fs, code, SandboxPhase::Tried).and_then(|s| s.tried)
        });
        Ok(())
    })?;
    if gone() {
        return Ok(None);
    }
    mine.phase = AppPhase::Released;
    write(fs, &app_path(code), &mine)?;
    // Step 4: the sandbox holds, the app tries.
    let mut ours: Option<LockTry> = None;
    if theirs.is_some() {
        let until = Instant::now() + timings.answer;
        if wait_for(timings, until, &gone, || {
            sandbox_at(fs, code, SandboxPhase::Holding)
        })
        .is_some()
        {
            ours = Some(fs.try_lock_once()?);
            mine.phase = AppPhase::Tried;
            mine.tried = ours;
            write(fs, &app_path(code), &mine)?;
            let until = Instant::now() + timings.answer;
            wait_for(timings, until, &gone, || {
                sandbox_at(fs, code, SandboxPhase::Done)
            });
        }
    }
    if let (Some(theirs), Some(ours)) = (theirs, ours) {
        result.locks_shared = Line::of(!theirs.folder_free && !ours.folder_free);
        result.kernel_locks_shared = Some(!theirs.kernel_free && !ours.kernel_free);
    }
    // Step 5: the event, given its time.
    let until = seen_ready + timings.event;
    let seen = if facts.event {
        wait_for(timings, until, &|| false, || event_seen().then_some(())).is_some()
    } else {
        false
    };
    result.writes_reach_app = Line::of(seen);
    if gone() {
        return Ok(None);
    }
    mine.phase = AppPhase::Result;
    mine.result = Some(result.clone());
    write(fs, &app_path(code), &mine)?;
    Ok(Some(result))
}

/// Whether the sandbox's file belongs to the user the app runs as (Unix): the owner of the
/// app's own file of the check. Elsewhere `true`.
fn same_owner(fs: &NativeFs, code: &str) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let owner = |p: &VaultPath| std::fs::metadata(fs.absolute(p)).map(|m| m.uid());
        match (owner(&app_path(code)), owner(&sandbox_path(code))) {
            (Ok(app), Ok(sandbox)) => app == sandbox,
            _ => true,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (fs, code);
        true
    }
}

/// What `allmend check` found in the sandbox.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum SandboxOutcome {
    /// No check with that code in this folder: another folder is mounted, or the code is
    /// wrong.
    NotFound,
    /// The check's code expired.
    Expired,
    /// The sandbox may not write the vault's files, so it can't answer (the person sees the
    /// fix in the sandbox; the app keeps waiting).
    NotWritable {
        /// How the sandbox reaches the folder.
        mount: Mount,
    },
    /// The app stopped answering (closed, or the vault closed in it) before the result.
    NoAnswer {
        /// What the sandbox can tell alone.
        result: CheckResult,
    },
    /// The app's result.
    Checked {
        /// What it found.
        result: CheckResult,
    },
}

/// The sandbox's side of the check `code` (`allmend check`). Blocking, at most a few times
/// [`Timings::answer`].
///
/// # Errors
/// Storage errors other than being refused for want of permission.
pub fn sandbox(fs: &NativeFs, code: &str, timings: Timings) -> Result<SandboxOutcome, FsError> {
    let Some(app) = read::<AppFile>(fs, &app_path(code)) else {
        return Ok(SandboxOutcome::NotFound);
    };
    if app.phase == AppPhase::Expired {
        return Ok(SandboxOutcome::Expired);
    }
    let mount = mount_of(fs.root());
    if !fs.lock_file_writable()? {
        return Ok(SandboxOutcome::NotWritable { mount });
    }
    let exchange = NativeFs::exchange_works(&probe_dir(fs)).unwrap_or(false);
    let event = make_event(fs.root(), code);
    let facts = Facts {
        mount,
        writable: true,
        exchange,
        event,
    };
    let alone = CheckResult {
        same_vault: Line::Pass,
        writes_reach_app: Line::NotChecked,
        locks_shared: Line::NotChecked,
        // Writable, but whose the files it creates are only the app's side can compare
        // ([`same_owner`]), so alone the line is not checked (R-3.3.93).
        owned_by_you: Line::NotChecked,
        mount: Some(mount),
        exchange: Some(exchange),
        kernel_locks_shared: None,
    };
    let mut mine = SandboxFile {
        phase: SandboxPhase::Ready,
        facts,
        tried: None,
    };
    let result = run_sandbox(fs, code, timings, &mut mine);
    let _ = fs.remove(&sandbox_path(code)); // the app has read it, or stopped
    Ok(match result? {
        Some(result) => SandboxOutcome::Checked { result },
        None => SandboxOutcome::NoAnswer { result: alone },
    })
}

fn app_at(fs: &dyn Fs, code: &str, phases: &[AppPhase]) -> Option<AppFile> {
    read::<AppFile>(fs, &app_path(code)).filter(|a| phases.contains(&a.phase))
}

fn run_sandbox(
    fs: &NativeFs,
    code: &str,
    timings: Timings,
    mine: &mut SandboxFile,
) -> Result<Option<CheckResult>, FsError> {
    use AppPhase::{Holding, Released, Result as Done, Tried};
    let path = sandbox_path(code);
    let never = || false;
    write(fs, &path, mine)?;
    let later = || Instant::now() + timings.answer;
    if app_at_wait(
        fs,
        code,
        timings,
        later(),
        &[Holding, Released, Tried, Done],
    )
    .is_none()
    {
        return Ok(None);
    }
    mine.tried = Some(fs.try_lock_once()?);
    mine.phase = SandboxPhase::Tried;
    write(fs, &path, mine)?;
    if app_at_wait(fs, code, timings, later(), &[Released, Tried, Done]).is_none() {
        return Ok(None);
    }
    fs.with_lock(&mut || {
        mine.phase = SandboxPhase::Holding;
        write(fs, &path, mine)?;
        wait_for(timings, later(), &never, || {
            app_at(fs, code, &[Tried, Done])
        });
        Ok(())
    })?;
    mine.phase = SandboxPhase::Done;
    write(fs, &path, mine)?;
    // The app gives the event its time before it writes the result.
    let until = Instant::now() + timings.answer + timings.event;
    Ok(wait_for(timings, until, &never, || {
        app_at(fs, code, &[Done]).and_then(|a| a.result)
    }))
}

fn app_at_wait(
    fs: &NativeFs,
    code: &str,
    timings: Timings,
    until: Instant,
    phases: &[AppPhase],
) -> Option<AppFile> {
    wait_for(timings, until, &|| false, || app_at(fs, code, phases))
}

/// Creates and removes the event file in the vault's root; whether it could.
fn make_event(root: &Path, code: &str) -> bool {
    let path = root.join(format!("{EVENT_PREFIX}{code}"));
    let made = std::fs::write(&path, code.as_bytes()).is_ok();
    let _ = std::fs::remove_file(&path);
    made
}

/// The code an event file of the vault's root names, for the watcher: the file name after
/// [`EVENT_PREFIX`], when the path is one in the root.
#[must_use]
pub fn event_code(rel: &str) -> Option<&str> {
    let code = rel.strip_prefix(EVENT_PREFIX)?;
    (!code.contains('/') && normalise(code).as_deref() == Some(code)).then_some(code)
}

#[cfg(test)]
mod tests;
