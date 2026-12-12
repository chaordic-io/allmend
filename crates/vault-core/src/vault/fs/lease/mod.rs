// SPDX-License-Identifier: AGPL-3.0-or-later
//! The lock folder: the part of the vault's write lock that holds across a VM's shared folder
//! (R-3.3.7; docs/decisions/2026-11-30-writers-also-take-a-lock-directory-with-a-lease-so-the-write.md).
//!
//! A writer that holds the lock file (`write.lock`, a kernel lock) also creates the folder
//! `.allmend/local/write.lock.d/` with `mkdir`, which the file server carries out on every kind of
//! mount (9P, virtiofs, gRPC FUSE), so of two writers on two kernels only one creates it. In it
//! the holder creates `owner-<token>.json` (the token random, one per hold) and then checks that
//! the folder holds nothing else, so even a folder taken by two at once has one holder. The
//! record carries a beat counter that a background thread raises while the lock is held
//! ([`BEAT`]), written through the handle the holder opened.
//!
//! A waiter judges the holder by what it can see change, on its own monotonic clock: a folder
//! whose content has not changed for [`LEASE`] is stale, whatever the two machines' clocks say.
//! On Linux a holder on the same kernel and in the same process namespace that is no longer
//! running is stale at once. A stale holder is broken by deleting its record by name, which
//! names that one hold and no later one, and only one of several breakers can do; the empty
//! folder is then removed, which is safe at any time (a writer that made a folder and finds it
//! gone before its record is in it starts again). Before every write that replaces content the
//! holder checks that its record is still there and that it raised the beat within half the
//! lease ([`check_current`]); otherwise nothing is written and the write is a conflict to retry.
//!
//! A record naming another device (R-3.3.115; a file sync tool carried it here from another
//! computer, docs/proposals/bring-your-own-sync.md §3.2) is stale at once: no writer on another
//! computer can hold this folder's lock. Only a waiter that knows its own device judges so, and
//! never a record of its own kernel, so writers of one computer (an app on the host and an agent
//! in its VM or container) keep the lease above.

use std::cell::RefCell;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// The lock folder, in `.allmend/local/`.
pub(super) const LOCK_DIR: &str = "write.lock.d";

/// A holder's record in the lock folder is `owner-<token>.json`.
const OWNER_PREFIX: &str = "owner-";
const OWNER_SUFFIX: &str = ".json";

/// How long a lock folder may go without a visible change before a waiter breaks it.
pub(super) const LEASE: Duration = Duration::from_secs(10);

/// How often the holder raises its beat while it holds the folder.
pub(super) const BEAT: Duration = Duration::from_secs(1);

/// The first and the longest pause between two looks at a held folder.
const POLL_MIN: Duration = Duration::from_millis(1);
const POLL_MAX: Duration = Duration::from_millis(50);

static TOKEN_COUNTER: AtomicU64 = AtomicU64::new(0);

/// The timings of the lock folder: the constants above, shorter in tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LeaseConfig {
    /// [`LEASE`].
    pub lease: Duration,
    /// [`BEAT`].
    pub beat: Duration,
    /// Whether a holder on this kernel that is no longer running is stale at once (Linux).
    pub liveness: bool,
}

impl Default for LeaseConfig {
    fn default() -> Self {
        Self {
            lease: LEASE,
            beat: BEAT,
            liveness: true,
        }
    }
}

/// What a holder writes into its record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct OwnerRecord {
    /// Random, one per hold: what the holder recognises its folder by.
    pub token: String,
    /// The holder's process id, meaningful only to processes in the same namespace.
    pub pid: u32,
    /// Linux: the kernel's boot id, so a waiter knows the holder runs on its own kernel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kernel: Option<String>,
    /// Linux: the holder's process namespace (`pid:[…]`), so its `pid` can be looked up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pidns: Option<String>,
    /// Linux: the holder's start time in clock ticks after boot, so a reused pid is not taken
    /// for the holder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<u64>,
    /// The holder's device (R-3.3.115), when it knows one: the random id of the computer's
    /// user account (`vault::device`), so a record carried in by a sync tool is told apart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    /// Raised by every beat; only ever grows, so a rewrite in place never leaves old bytes.
    pub beat: u64,
}

impl OwnerRecord {
    fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    fn parse(bytes: &[u8]) -> Option<Self> {
        serde_json::from_slice(bytes).ok()
    }
}

/// This process as a holder: its id, and on Linux where it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Identity {
    pub pid: u32,
    pub kernel: Option<String>,
    pub pidns: Option<String>,
    pub start: Option<u64>,
}

impl Identity {
    fn current() -> &'static Self {
        static ME: OnceLock<Identity> = OnceLock::new();
        ME.get_or_init(|| {
            let pid = std::process::id();
            let (kernel, pidns, start) = platform::identity();
            Self {
                pid,
                kernel,
                pidns,
                start,
            }
        })
    }
}

/// Whether the holder `record` names is known not to be running: it runs on this kernel, in
/// this process namespace, and no process with its id and start time is alive (R-3.3.7). Off
/// Linux, or for a holder elsewhere, nothing is known and only the lease decides.
pub(super) fn holder_gone(
    record: &OwnerRecord,
    me: &Identity,
    alive: impl Fn(u32) -> Alive,
) -> bool {
    let here = record.kernel.is_some()
        && record.kernel == me.kernel
        && record.pidns.is_some()
        && record.pidns == me.pidns;
    if !here {
        return false;
    }
    match alive(record.pid) {
        Alive::No => true,
        Alive::Started(start) => record.start.is_some_and(|s| s != start),
        Alive::Unknown => false,
    }
}

/// Whether `record` was written on another computer (R-3.3.115): it names a device and so does
/// this waiter, the two differ, and it is known not to have been written on this waiter's own
/// kernel. A waiter without a device (a sandbox that has no user data folder of the computer)
/// judges nothing. Where neither side names a kernel (macOS and Windows write none), the record
/// may be another user account's on this very computer, so it is not judged either: only a
/// kernel named on one side, or two different ones, tell the kernels apart.
pub(super) fn from_another_device(
    record: &OwnerRecord,
    me: &Identity,
    device: Option<&str>,
) -> bool {
    let (Some(theirs), Some(mine)) = (record.device.as_deref(), device) else {
        return false;
    };
    let other_kernel = record.kernel != me.kernel;
    theirs != mine && other_kernel
}

/// What the process table says about a process id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    not(any(target_os = "linux", target_os = "android")),
    allow(dead_code) // only Linux's process table tells more than `Unknown`
)]
pub(super) enum Alive {
    /// No such process, or only its zombie.
    No,
    /// A running process with this start time.
    Started(u64),
    /// It could not be read.
    Unknown,
}

/// A process's state and start time from its `/proc/<pid>/stat` line: the fields after the
/// command name, which is in parentheses and may itself hold spaces and parentheses.
#[cfg_attr(
    not(any(target_os = "linux", target_os = "android")),
    allow(dead_code) // read on Linux only; its tests run everywhere
)]
pub(super) fn parse_stat(line: &str) -> Option<(char, u64)> {
    let rest = &line[line.rfind(')')? + 1..];
    let mut fields = rest.split_whitespace();
    let state = fields.next()?.chars().next()?;
    // `state` is field 3 of the line; the start time is field 22.
    let started = fields.nth(18)?.parse().ok()?;
    Some((state, started))
}

/// Whether one waiter's looks at a held folder show it unchanged for the lease. Each look
/// passes what the folder held ([`Look::fingerprint`]) and the waiter's own monotonic time;
/// the holder's clock is never read.
#[derive(Debug, Default)]
pub(super) struct Watch {
    seen: Option<(Vec<u8>, Instant)>,
}

impl Watch {
    /// Notes a look at `now`; whether the content has been the same since a look at least
    /// `lease` ago.
    pub fn stale(&mut self, content: &[u8], now: Instant, lease: Duration) -> bool {
        match &self.seen {
            Some((seen, since)) if seen == content => {
                now.saturating_duration_since(*since) >= lease
            }
            _ => {
                self.seen = Some((content.to_vec(), now));
                false
            }
        }
    }

    /// Forgets what was seen: the next look starts the lease again.
    pub fn reset(&mut self) {
        self.seen = None;
    }
}

/// The holder's side of a lock folder: shared with the beat thread.
#[derive(Debug)]
struct Shared {
    dir: PathBuf,
    /// The record's file name.
    name: String,
    config: LeaseConfig,
    state: Mutex<State>,
}

#[derive(Debug)]
struct State {
    /// The record, open: beats are written through it. Closed on release.
    file: Option<File>,
    record: OwnerRecord,
    /// When the last beat (or the creation) was written, taken before writing it.
    changed: Instant,
    /// The folder is known not to be this holder's any more.
    lost: bool,
    released: bool,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether this holder's record is still in the lock folder: deleted, it was broken.
    fn still_mine(&self) -> bool {
        fs::symlink_metadata(self.dir.join(&self.name)).is_ok()
    }

    /// Raises the beat, if the folder is still this holder's.
    fn beat(&self) {
        let mut state = self.state();
        if state.released || state.lost {
            return;
        }
        if !self.still_mine() {
            state.lost = true;
            return;
        }
        let at = Instant::now();
        state.record.beat += 1;
        let bytes = state.record.to_bytes();
        let Some(file) = state.file.as_mut() else {
            return;
        };
        // A beat that cannot be written is not a change anyone saw: `changed` stays, and the
        // holder stops writing once half the lease has passed without one. It counts once it
        // is synced: a mount that caches writes (FUSE, virtiofs) may otherwise keep it from the
        // other kernel for longer than the lease while this holder believes it renewed.
        if file
            .seek(SeekFrom::Start(0))
            .and_then(|_| file.write_all(&bytes))
            .and_then(|()| file.sync_data())
            .is_ok()
        {
            state.changed = at;
        }
    }

    /// When the next beat is due; `None` once the folder is released or lost.
    fn due(&self) -> Option<Instant> {
        let state = self.state();
        (!state.released && !state.lost).then(|| state.changed + self.config.beat)
    }

    /// Whether this holder may still write (R-3.3.7): the folder is still its own and it
    /// raised the beat within half the lease, so no waiter can have judged it stale.
    fn check(&self) -> Result<(), Lost> {
        let mut state = self.state();
        if state.lost || state.released || state.changed.elapsed() >= self.config.lease / 2 {
            return Err(Lost);
        }
        if !self.still_mine() {
            state.lost = true;
            return Err(Lost);
        }
        Ok(())
    }
}

/// A held lock folder. Released when dropped.
#[derive(Debug)]
pub(super) struct Held {
    shared: Arc<Shared>,
}

/// Why a holder may not write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Lost;

impl Drop for Held {
    fn drop(&mut self) {
        let shared = &self.shared;
        let mut state = shared.state();
        state.released = true;
        // Closed first: Windows removes no folder while a file in it is open.
        state.file = None;
        if state.lost {
            return;
        }
        drop(state);
        // Only the record of this hold is deleted, never a later holder's.
        if fs::remove_file(shared.dir.join(&shared.name)).is_ok() {
            remove_empty(&shared.dir);
        }
    }
}

/// Removes the lock folder if it is empty. Safe whoever does it, whenever: a writer that made
/// the folder and finds it gone before its record is in it makes it again. Best effort, with a
/// few tries for Windows, which keeps a deleted file's name while a waiter still reads it; a
/// folder left empty is removed by the next writer after the lease.
fn remove_empty(dir: &Path) {
    for attempt in 0..5 {
        match fs::remove_dir(dir) {
            Err(e) if cfg!(windows) && e.kind() != ErrorKind::NotFound => {
                std::thread::sleep(Duration::from_millis(1 << attempt));
            }
            // Removed, already gone, or not empty: a new holder's.
            _ => return,
        }
    }
}

/// What a waiter saw in the lock folder: each entry's name and content, in name order. An
/// entry that cannot be read (Windows reports a file being deleted so) has no content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Look {
    pub entries: Vec<(String, Option<Vec<u8>>)>,
}

impl Look {
    /// The folder's content as one value, for [`Watch`].
    pub fn fingerprint(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for (name, content) in &self.entries {
            out.extend_from_slice(name.as_bytes());
            out.push(0);
            match content {
                Some(bytes) => {
                    out.push(1);
                    out.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
                    out.extend_from_slice(bytes);
                }
                None => out.push(0),
            }
        }
        out
    }

    /// The entries that are records written on another computer ([`from_another_device`]),
    /// as a look of their own, for [`break_stale`]; `None` when there are none.
    pub fn of_other_devices(&self, me: &Identity, device: Option<&str>) -> Option<Look> {
        device?;
        let entries: Vec<_> = self
            .entries
            .iter()
            .filter(|(name, content)| {
                is_record_name(name)
                    && content
                        .as_deref()
                        .and_then(OwnerRecord::parse)
                        .is_some_and(|r| from_another_device(&r, me, device))
            })
            .cloned()
            .collect();
        (!entries.is_empty()).then_some(Look { entries })
    }

    /// The one holder's record, when the folder holds exactly one that can be read.
    pub fn only_record(&self) -> Option<OwnerRecord> {
        match self.entries.as_slice() {
            [(name, Some(bytes))] if is_record_name(name) => OwnerRecord::parse(bytes),
            _ => None,
        }
    }
}

fn is_record_name(name: &str) -> bool {
    name.starts_with(OWNER_PREFIX) && name.ends_with(OWNER_SUFFIX)
}

/// What the lock folder holds; `None` when it is not there.
fn look(dir: &Path) -> io::Result<Option<Look>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut out = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        match fs::read(entry.path()) {
            Ok(bytes) => out.push((name, Some(bytes))),
            Err(e) if e.kind() == ErrorKind::NotFound => {} // gone meanwhile
            Err(e) if e.kind() == ErrorKind::PermissionDenied => out.push((name, None)),
            Err(e) => return Err(e),
        }
    }
    out.sort();
    Ok(Some(Look { entries: out }))
}

fn new_token() -> String {
    let a = getrandom::u64().unwrap_or_else(|_| {
        // No OS randomness: the time and the process make it unique enough for a lock.
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        #[allow(clippy::cast_possible_truncation)] // only the low bits are wanted
        let low = nanos as u64;
        low ^ (u64::from(std::process::id()) << 32)
    });
    let b = getrandom::u64().unwrap_or_else(|_| TOKEN_COUNTER.fetch_add(1, Ordering::Relaxed));
    format!("{a:016x}{b:016x}")
}

/// Takes the lock folder in `local` (`.allmend/local/`), waiting while another writer holds
/// it and breaking it when it is stale. Waits as long as the holder is alive, as the lock file
/// does. `device` is this writer's device (R-3.3.115): its record carries it, and records of
/// another device are broken at once.
///
/// # Errors
/// The folder cannot be created, read or broken (a permission problem, a file in its place).
pub(super) fn acquire(local: &Path, config: LeaseConfig, device: Option<&str>) -> io::Result<Held> {
    let dir = local.join(LOCK_DIR);
    let me = Identity::current();
    let mut watch = Watch::default();
    let mut pause = POLL_MIN;
    loop {
        let token = new_token();
        match fs::create_dir(&dir) {
            Ok(()) => {
                if let Some(held) = take_made(&dir, &token, me, device)? {
                    return Ok(held_with(dir, &token, config, held));
                }
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
        let Some(seen) = look(&dir)? else {
            continue; // released meanwhile: make it
        };
        // Records another computer wrote came with a sync tool: nobody there holds this
        // folder's lock, so they go at once, by name, and the rest is judged as before.
        if let Some(foreign) = seen.of_other_devices(me, device) {
            break_stale(&dir, &foreign)?;
            watch.reset();
            pause = POLL_MIN;
            continue;
        }
        let gone = config.liveness
            && seen
                .only_record()
                .is_some_and(|r| holder_gone(&r, me, platform::alive));
        if gone || watch.stale(&seen.fingerprint(), Instant::now(), config.lease) {
            break_stale(&dir, &seen)?;
            watch.reset();
            pause = POLL_MIN;
            continue;
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(POLL_MAX);
    }
}

/// In a lock folder this writer just made: creates its record, then checks the folder holds
/// nothing else. `None` when it does not hold the lock after all: the folder was removed
/// before the record was in it, or another writer's record is there too (two writers whose
/// folders were made and removed in turn), when it takes its own back out.
fn take_made(
    dir: &Path,
    token: &str,
    me: &Identity,
    device: Option<&str>,
) -> io::Result<Option<(File, OwnerRecord, Instant)>> {
    let record = OwnerRecord {
        token: token.to_owned(),
        pid: me.pid,
        kernel: me.kernel.clone(),
        pidns: me.pidns.clone(),
        start: me.start,
        device: device.map(str::to_owned),
        beat: 0,
    };
    let path = dir.join(record_name(token));
    let at = Instant::now();
    let Some(file) = create_record(dir, &path, |file| {
        // Synced, so a waiter on another kernel sees the record, not an empty file, within the
        // lease (a mount that caches writes would keep it back).
        file.write_all(&record.to_bytes())?;
        file.sync_data()
    })?
    else {
        return Ok(None);
    };
    // Names only: whatever else is there, this writer does not hold the lock alone.
    let mine = record_name(token);
    let alone = fs::read_dir(dir).and_then(|entries| {
        let mut alone = true;
        for entry in entries {
            alone &= entry?.file_name().to_str() == Some(mine.as_str());
        }
        Ok(alone)
    });
    if let Ok(true) = alone {
        return Ok(Some((file, record, at)));
    }
    drop(file);
    let _ = fs::remove_file(&path); // ours: the other writer decides for itself
    remove_empty(dir);
    alone.map(|_| None)
}

/// Creates the record at `path` in the lock folder `dir` and `fill`s it. `None` when the folder
/// was removed before the record could be created ([`folder_gone`], asked of the create alone).
/// A record that was created but couldn't be written or synced is taken back out and its error
/// returned: an `EINVAL` from a sync (macOS's `F_FULLFSYNC`, refused by some mounts) is no
/// removed folder, and a record of ours left behind would make this writer wait out its own lease.
fn create_record(
    dir: &Path,
    path: &Path,
    fill: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<Option<File>> {
    let mut record = match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(created) => created,
        Err(e) if folder_gone(&e) => return Ok(None),
        Err(e) => {
            remove_empty(dir);
            return Err(e);
        }
    };
    match fill(&mut record) {
        Ok(()) => Ok(Some(record)),
        Err(e) => {
            drop(record);
            let _ = fs::remove_file(path); // our partial record
            remove_empty(dir);
            Err(e)
        }
    }
}

/// Whether creating a record failed because its lock folder was removed meanwhile (another
/// writer released or broke it): `NotFound`, and on macOS also `EINVAL`, which APFS gives for a
/// file created in a folder being removed (found on the first macOS gate run, 2026-12-11: a
/// waiter failed with "Invalid argument" instead of trying again). The record's name is this
/// writer's own hexadecimal token, so `EINVAL` can't be about the name.
fn folder_gone(e: &io::Error) -> bool {
    #[cfg(target_vendor = "apple")]
    if e.raw_os_error() == Some(rustix::io::Errno::INVAL.raw_os_error()) {
        return true;
    }
    e.kind() == ErrorKind::NotFound
}

fn record_name(token: &str) -> String {
    format!("{OWNER_PREFIX}{token}{OWNER_SUFFIX}")
}

fn held_with(
    dir: PathBuf,
    token: &str,
    config: LeaseConfig,
    (file, record, changed): (File, OwnerRecord, Instant),
) -> Held {
    let shared = Arc::new(Shared {
        dir,
        name: record_name(token),
        config,
        state: Mutex::new(State {
            file: Some(file),
            record,
            changed,
            lost: false,
            released: false,
        }),
    });
    beater().register(&shared);
    Held { shared }
}

/// Breaks the stale lock folder `dir`, which held `seen`: deletes each entry it saw by name
/// (a record's name is one hold's, so a holder that came later is never touched, and of
/// several breakers only one deletes it), then removes the folder if that left it empty.
fn break_stale(dir: &Path, seen: &Look) -> io::Result<()> {
    for (name, _) in &seen.entries {
        match fs::remove_file(dir.join(name)) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            // Windows keeps the name of a file being deleted while it is open.
            Err(e) if cfg!(windows) && e.kind() == ErrorKind::PermissionDenied => {}
            Err(e) => return Err(e),
        }
    }
    remove_empty(dir);
    Ok(())
}

/// The one thread per process that raises the beat of every lock folder held.
struct Beater {
    list: Mutex<BeatList>,
    wake: Condvar,
}

#[derive(Default)]
struct BeatList {
    held: Vec<Weak<Shared>>,
    /// Raised by every registration, so the thread never sleeps through one.
    generation: u64,
}

fn beater() -> &'static Beater {
    static BEATER: OnceLock<Beater> = OnceLock::new();
    static STARTED: std::sync::Once = std::sync::Once::new();
    let beater = BEATER.get_or_init(|| Beater {
        list: Mutex::new(BeatList::default()),
        wake: Condvar::new(),
    });
    STARTED.call_once(|| {
        // Without the thread a hold still works: one longer than half the lease is refused
        // before it writes (`check_current`), never let through.
        let _ = std::thread::Builder::new()
            .name("vault-lock-beat".into())
            .spawn(|| beater.run());
    });
    beater
}

impl Beater {
    fn list(&self) -> MutexGuard<'_, BeatList> {
        self.list.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn register(&self, shared: &Arc<Shared>) {
        let mut list = self.list();
        list.held.push(Arc::downgrade(shared));
        list.generation += 1;
        drop(list);
        self.wake.notify_one();
    }

    fn run(&self) {
        loop {
            let (live, generation) = {
                let mut list = self.list();
                list.held
                    .retain(|w| w.upgrade().is_some_and(|s| s.due().is_some()));
                let live: Vec<Arc<Shared>> = list.held.iter().filter_map(Weak::upgrade).collect();
                (live, list.generation)
            };
            let now = Instant::now();
            for shared in &live {
                if shared.due().is_some_and(|at| at <= now) {
                    shared.beat();
                }
            }
            let next = live.iter().filter_map(|s| s.due()).min();
            drop(live);
            let list = self.list();
            if list.generation != generation {
                continue;
            }
            let _ = match next {
                None => self.wake.wait(list).map(drop).map_err(drop),
                // At least a moment: a beat that could not be written is due again at once.
                Some(at) => self
                    .wake
                    .wait_timeout(
                        list,
                        at.saturating_duration_since(Instant::now())
                            .max(Duration::from_millis(5)),
                    )
                    .map(drop)
                    .map_err(drop),
            }; // a poisoned list is recovered by `list()` on the next round
        }
    }
}

thread_local! {
    /// The lock folders this thread holds, by vault root, for [`check_current`].
    static HELD: RefCell<Vec<(PathBuf, Arc<Shared>)>> = const { RefCell::new(Vec::new()) };
}

/// While alive, writes this thread makes to the vault at `root` are checked against `held`.
pub(super) struct Scope;

/// Marks `held` as this thread's lock on the vault at `root` until the scope is dropped.
pub(super) fn enter(root: &Path, held: &Held) -> Scope {
    HELD.with(|h| {
        h.borrow_mut()
            .push((root.to_path_buf(), Arc::clone(&held.shared)));
    });
    Scope
}

impl Drop for Scope {
    fn drop(&mut self) {
        HELD.with(|h| {
            h.borrow_mut().pop();
        });
    }
}

/// Whether this thread may write to the vault at `root`: `Ok` when it holds no lock folder of
/// it (a write outside the lock, as before), else whether the folder is still its own and its
/// beat was raised within half the lease.
pub(super) fn check_current(root: &Path) -> Result<(), Lost> {
    let shared = HELD.with(|h| {
        h.borrow()
            .iter()
            .rev()
            .find(|(r, _)| r == root)
            .map(|(_, s)| Arc::clone(s))
    });
    shared.map_or(Ok(()), |s| s.check())
}

#[cfg(any(target_os = "linux", target_os = "android"))]
mod platform {
    use super::{Alive, parse_stat};

    /// The boot id, the process namespace and the start time of this process.
    pub fn identity() -> (Option<String>, Option<String>, Option<u64>) {
        let kernel = std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let pidns = std::fs::read_link("/proc/self/ns/pid")
            .ok()
            .and_then(|p| p.to_str().map(str::to_owned));
        let start = std::fs::read_to_string("/proc/self/stat")
            .ok()
            .and_then(|s| parse_stat(&s))
            .map(|(_, start)| start);
        (kernel, pidns, start)
    }

    /// Whether a process of this namespace runs with this id.
    pub fn alive(pid: u32) -> Alive {
        match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
            Ok(line) => match parse_stat(&line) {
                Some(('Z' | 'X', _)) => Alive::No,
                Some((_, start)) => Alive::Started(start),
                None => Alive::Unknown,
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Alive::No,
            Err(_) => Alive::Unknown,
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
mod platform {
    use super::Alive;

    /// Nothing that identifies the kernel: only the lease decides.
    pub fn identity() -> (Option<String>, Option<String>, Option<u64>) {
        (None, None, None)
    }

    pub fn alive(_pid: u32) -> Alive {
        Alive::Unknown
    }
}

#[cfg(test)]
mod tests;
