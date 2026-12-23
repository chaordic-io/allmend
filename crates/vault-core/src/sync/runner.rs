// SPDX-License-Identifier: AGPL-3.0-or-later
//! Keeps a [`SyncClient`] going (native; R-3.4.26): pulls on every server announcement, pushes
//! local edits after a short debounce, runs a round at least every few minutes in case the
//! event stream stalled unnoticed, and retries with backoff after a round failed in a way a
//! retry can mend ([`super::SyncError::is_retried`]) or found another client of the folder syncing
//! (R-3.4.21). Plain threads, no async runtime.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::client::{RoundFailure, SyncClient, SyncReport};
use super::transport::ServerEvent;

/// How the runner paces itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunnerOptions {
    /// Quiet time after a local edit before pushing (04: about a second).
    pub debounce: Duration,
    /// The first wait after a failed round.
    pub min_backoff: Duration,
    /// The longest wait between retries.
    pub max_backoff: Duration,
    /// The longest time without a round: a round runs when this long passed since the last
    /// one, whatever the event stream said (R-3.4.26: 5 minutes).
    pub interval: Duration,
}

impl Default for RunnerOptions {
    fn default() -> Self {
        Self {
            debounce: Duration::from_secs(1),
            min_backoff: Duration::from_secs(1),
            max_backoff: Duration::from_secs(60),
            interval: Duration::from_mins(5),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Signal {
    Remote,
    Local,
    Now,
    Stop,
}

/// A running sync loop. Dropping it stops the loop (after the round in progress).
#[derive(Debug)]
pub struct SyncRunner {
    tx: Sender<Signal>,
    rounds: Receiver<Result<SyncReport, RoundFailure>>,
    stop: Arc<AtomicBool>,
    main: Option<JoinHandle<()>>,
}

impl SyncRunner {
    /// Starts the loop: a round at once, then on every announcement, local edit or retry.
    #[must_use]
    pub fn start(client: Arc<SyncClient>, options: RunnerOptions) -> Self {
        let (tx, rx) = mpsc::channel();
        let (rounds_tx, rounds) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        {
            // The event subscription: reconnects with backoff; ends with the runner.
            let client = Arc::clone(&client);
            let tx = tx.clone();
            let stop = Arc::clone(&stop);
            let _detached = std::thread::Builder::new()
                .name("vault-sync-events".into())
                .spawn(move || listen(&client, &tx, &stop, options));
        }
        let main = std::thread::Builder::new()
            .name("vault-sync".into())
            .spawn(move || run(&client, &rx, &rounds_tx, options))
            .ok();
        let _ = tx.send(Signal::Now);
        Self {
            tx,
            rounds,
            stop,
            main,
        }
    }

    /// Tells the runner a local file changed (from the watcher); it pushes after the debounce.
    pub fn local_changed(&self) {
        let _ = self.tx.send(Signal::Local);
    }

    /// Asks for a round now: what the shell calls when its window gains the focus and when the
    /// computer wakes (R-3.4.26).
    pub fn sync_now(&self) {
        let _ = self.tx.send(Signal::Now);
    }

    /// The outcome of every round, in order; a failed one carries its own held report
    /// (R-3.4.36). A round skipped because another client of the
    /// folder was syncing (R-3.4.21) has none: it is tried again after the backoff.
    #[must_use]
    pub fn rounds(&self) -> &Receiver<Result<SyncReport, RoundFailure>> {
        &self.rounds
    }
}

impl Drop for SyncRunner {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.tx.send(Signal::Stop);
        if let Some(main) = self.main.take() {
            let _ = main.join(); // a panicked loop has nothing left to report
        }
    }
}

/// Follows the server's event stream and reconnects when it ends (R-3.4.26). The wait before
/// reconnecting doubles from `min_backoff` to `max_backoff` and starts over only after a stream
/// delivered more than its opening `head` (an event or a keep-alive), so a stream that ends at
/// once (a proxy that closes or buffers it) does not drive a round every second.
fn listen(client: &SyncClient, tx: &Sender<Signal>, stop: &AtomicBool, options: RunnerOptions) {
    let mut backoff = options.min_backoff;
    while !stop.load(Ordering::SeqCst) {
        // A client made on an async transport has no stream here: it syncs when asked.
        let Some(transport) = client.blocking_transport() else {
            return;
        };
        if let Ok(stream) = transport.events() {
            let mut lively = false;
            for event in stream {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                match event {
                    Err(_) => break,
                    Ok(ServerEvent::KeepAlive) => {
                        lively = true;
                        continue;
                    }
                    // The opening `head` of each stream also starts the round after a
                    // reconnect.
                    Ok(ServerEvent::Head(_)) => {}
                    Ok(_) => lively = true,
                }
                if tx.send(Signal::Remote).is_err() {
                    return;
                }
            }
            if lively {
                backoff = options.min_backoff;
            }
        }
        if stop.load(Ordering::SeqCst) {
            break;
        }
        // The stream ended (server restart, network change) or could not be opened.
        std::thread::sleep(backoff);
        backoff = (backoff * 2).min(options.max_backoff);
    }
}

fn run(
    client: &SyncClient,
    rx: &Receiver<Signal>,
    rounds: &Sender<Result<SyncReport, RoundFailure>>,
    options: RunnerOptions,
) {
    let mut due: Option<Instant> = None;
    let mut backoff = options.min_backoff;
    let mut last = Instant::now();
    // Whether the interval's round runs: not after a failure a retry cannot mend (signed out,
    // access lost), which waits for the next edit, event or `sync_now` (R-3.4.26).
    let mut on_interval = true;
    loop {
        // The interval's round, unless another is due sooner; `None` when it is too far off to
        // be told as an instant (an interval of years), so only signals start a round.
        let periodic = last.checked_add(options.interval).filter(|_| on_interval);
        let next = match (due, periodic) {
            (Some(d), Some(p)) => Some(d.min(p)),
            (d, p) => d.or(p),
        };
        let wait = next.map_or(Duration::from_secs(3600), |n| {
            n.saturating_duration_since(Instant::now())
        });
        match rx.recv_timeout(wait) {
            Ok(Signal::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            Ok(Signal::Remote | Signal::Now) => {
                due = Some(Instant::now());
            }
            Ok(Signal::Local) => {
                let at = Instant::now() + options.debounce;
                due = Some(due.map_or(at, |d| d.max(at)));
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        let now = Instant::now();
        if due.is_none() && periodic.is_some_and(|p| p <= now) {
            due = Some(now);
        }
        if due.is_some_and(|d| d <= now) {
            let result = client.try_round();
            last = Instant::now();
            on_interval = !matches!(&result, Err(f) if !f.error.is_retried());
            due = match &result {
                // Another client of the folder is syncing (R-3.4.21): it pushes these edits
                // too; try again after the backoff, with the status as it was.
                Ok(None) => Some(retry(&mut backoff, options)),
                Err(f) if f.error.is_retried() => Some(retry(&mut backoff, options)),
                _ => {
                    backoff = options.min_backoff;
                    None
                }
            };
            let Some(result) = result.transpose() else {
                continue;
            };
            if rounds.send(result).is_err() {
                return;
            }
        }
    }
}

/// When to try again after a round that failed or was skipped, doubling the next wait.
fn retry(backoff: &mut Duration, options: RunnerOptions) -> Instant {
    let at = Instant::now() + *backoff;
    *backoff = (*backoff * 2).min(options.max_backoff);
    at
}
