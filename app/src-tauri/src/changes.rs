// SPDX-License-Identifier: AGPL-3.0-or-later
//! "Check for changes by other programs" (R-3.6.87; decision
//! 2026-11-30-the-app-also-checks-for-changes-on-a-timer): besides the file watcher, every
//! interval the app reads what other Allmend processes appended to the history log and scans
//! the vault's files by size and modification time, and takes in what changed the way the
//! watcher does. It catches writes the system doesn't report (a container on Docker Desktop,
//! WSL 2, a network drive). The interval is a setting of this device; off stops both. Where the
//! watcher is known to report every change (a disk of this computer,
//! [`vault_core::vault::scan::events_reported`]), the scan of the files runs only every
//! [`SAFETY_NET`] (the owner, 2026-12-09: idle cost with several large vaults open), the log's
//! tail at the interval as before.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use vault_core::history::Actor;
use vault_core::history::tail::LogTail;
use vault_core::paths::VaultPath;
use vault_core::session::ApiError;
use vault_core::vault::WatchEvent;
use vault_core::vault::scan::Scan;

use crate::core::OpenVault;

/// The intervals the setting offers, in seconds; 0 is off (R-3.6.87).
pub const CHOICES: [u64; 6] = [0, 1, 2, 5, 10, 30];

/// The interval until the UI says otherwise: 2 s (R-3.6.87).
pub const DEFAULT_SECS: u64 = 2;

/// The longest a slow scan stretches the interval to.
pub const MAX_BACKOFF: Duration = Duration::from_secs(60);

/// How often the files are scanned where the watcher is known to report every change: a
/// safety net for what it can still miss without saying so (a folder it could not add a watch
/// for once the system's limit of watches was reached).
pub const SAFETY_NET: Duration = Duration::from_secs(60);

/// The interval, shared by every open vault's watcher thread; 0 is off.
#[derive(Debug)]
pub struct ChangeCheck {
    secs: AtomicU64,
}

impl Default for ChangeCheck {
    fn default() -> Self {
        Self {
            secs: AtomicU64::new(DEFAULT_SECS),
        }
    }
}

impl ChangeCheck {
    /// The interval; `None` when off.
    pub fn every(&self) -> Option<Duration> {
        match self.secs.load(Ordering::Relaxed) {
            0 => None,
            s => Some(Duration::from_secs(s)),
        }
    }

    /// Sets the interval, one of [`CHOICES`].
    ///
    /// # Errors
    /// `invalid` for another value.
    pub fn set(&self, secs: u64) -> Result<(), ApiError> {
        if !CHOICES.contains(&secs) {
            return Err(ApiError::invalid(format!(
                "{secs} s is not one of the intervals offered"
            )));
        }
        self.secs.store(secs, Ordering::Relaxed);
        Ok(())
    }
}

/// One vault's checker: where it got to in the log, what the last scan saw, and how long it
/// waits now (the setting's interval, stretched while scans are slow).
#[derive(Debug)]
pub struct Poller {
    tail: Option<LogTail>,
    scan: Scan,
    stretched: Option<Duration>,
    last: Instant,
    /// How often the files are scanned: at every check (`None`), or at most every so often
    /// where the watcher is known to report every change ([`SAFETY_NET`]).
    scan_every: Option<Duration>,
    /// When the files were last scanned (`None`: not yet, the next check takes stock).
    scanned: Option<Instant>,
}

impl Poller {
    /// A checker that takes stock at its first run and scans the files at every check.
    #[must_use]
    pub fn new() -> Self {
        Self {
            tail: None,
            scan: Scan::new(),
            stretched: None,
            last: Instant::now(),
            scan_every: None,
            scanned: None,
        }
    }

    /// The checker for the vault folder `root`: where the watcher is known to report every
    /// change there ([`vault_core::vault::scan::events_reported`]), its files are scanned only
    /// every [`SAFETY_NET`]; elsewhere at every check.
    #[must_use]
    pub fn for_folder(root: &std::path::Path) -> Self {
        let reported = vault_core::vault::scan::events_reported(root);
        tracing::debug!(
            folder = %root.display(),
            reported,
            "whether the watcher is known to report every change (else the files are scanned at every check)"
        );
        Self::new().scanning_every(reported.then_some(SAFETY_NET))
    }

    /// This checker, scanning the files at most every `every` (`None`: at every check).
    #[must_use]
    pub fn scanning_every(self, every: Option<Duration>) -> Self {
        Self {
            scan_every: every,
            ..self
        }
    }

    /// How long it waits between two checks with the setting `every`.
    #[must_use]
    pub fn interval(&self, every: Duration) -> Duration {
        self.stretched.map_or(every, |s| s.max(every))
    }

    /// Whether a check is due at `now` with the setting `every` (`None`: off, never).
    #[must_use]
    pub fn due(&self, every: Option<Duration>, now: Instant) -> bool {
        every.is_some_and(|e| now.duration_since(self.last) >= self.interval(e))
    }

    /// Notes that a check that took `took` ran at `now`: a scan longer than a quarter of the
    /// interval doubles it, up to [`MAX_BACKOFF`]; a fast one halves it back toward the
    /// setting. Logged at debug: a slow disk is no failure.
    pub fn ran(&mut self, every: Duration, took: Duration, now: Instant) {
        self.last = now;
        let current = self.interval(every);
        if took * 4 > current {
            let next = (current * 2).min(MAX_BACKOFF.max(every));
            if next != current {
                tracing::debug!(?took, ?next, "checking for changes is slow: waiting longer");
            }
            self.stretched = Some(next);
        } else if took * 8 <= current {
            self.stretched = self.stretched.map(|s| s / 2).filter(|s| *s > every);
        }
    }

    /// One turn of the watcher thread at `now` with the setting `every`: the changes, when a
    /// check is due. While the check is off, the checker starts over, so the first check after
    /// it is turned on again only takes stock (R-3.6.87).
    pub fn tick(
        &mut self,
        open: &OpenVault,
        every: Option<Duration>,
        now: Instant,
    ) -> Vec<WatchEvent> {
        let Some(every) = every else {
            *self = Self::new().scanning_every(self.scan_every);
            return Vec::new();
        };
        if !self.due(Some(every), now) {
            return Vec::new();
        }
        let started = Instant::now();
        let scan = match (self.scan_every, self.scanned) {
            (Some(pace), Some(at)) => now.duration_since(at) >= pace,
            _ => true,
        };
        if scan {
            self.scanned = Some(now);
        }
        let events = self.check(open, scan);
        self.ran(every, started.elapsed(), Instant::now());
        events
    }

    /// The files another program changed since the last check: those the history log names
    /// since then, and those whose size or modification time changed. Each is checked as the
    /// watcher checks a file (`Vault::observe` as an outside change, under the vault's lock,
    /// so a change the watcher recorded already is not recorded again), and the events are
    /// what the watcher would have sent. None at the first check, which takes stock.
    pub fn changes(&mut self, open: &OpenVault) -> Vec<WatchEvent> {
        self.check(open, true)
    }

    /// [`Poller::changes`], the files scanned only when `scan` says so (the log's tail always).
    fn check(&mut self, open: &OpenVault, scan: bool) -> Vec<WatchEvent> {
        let vault = open.session().vault().clone();
        let mut paths: Vec<VaultPath> = Vec::new();
        match &mut self.tail {
            Some(tail) => match tail.poll(vault.fs().as_ref()) {
                Ok(named) => paths.extend(named),
                Err(e) => tracing::warn!(vault = %open.id, "reading the history log failed: {e}"),
            },
            None => match LogTail::at_end(vault.fs().as_ref()) {
                Ok(tail) => self.tail = Some(tail),
                Err(e) => tracing::warn!(vault = %open.id, "reading the history log failed: {e}"),
            },
        }
        if scan {
            paths.extend(self.scan.changes(open.root()));
        }
        paths.sort();
        paths.dedup();
        let mut events = Vec::new();
        for path in paths {
            match vault.observe(&path, &Actor::External) {
                Ok(Some(seen)) => events.push(WatchEvent::FileChanged {
                    path: seen.path,
                    new_hash: seen.hash,
                    change: seen.change.map(Box::new),
                }),
                // Neither on disk nor known to history: a note no Allmend process recorded,
                // removed by another program. Reported, so a session that holds it lets go.
                Ok(None) => events.push(WatchEvent::FileChanged {
                    path,
                    new_hash: None,
                    change: None,
                }),
                Err(e) => events.push(WatchEvent::Error(e.to_string())),
            }
        }
        events
    }
}

impl Default for Poller {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;
