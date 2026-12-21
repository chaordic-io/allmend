// SPDX-License-Identifier: AGPL-3.0-or-later
//! Keeps a [`SyncClient`] going (native; R-3.4.26): pulls on every server announcement, pushes
//! local edits after a short debounce, and retries with backoff after a round failed in a way a
//! retry can mend ([`SyncError::is_retried`]). Plain threads, no async runtime.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::client::{SyncClient, SyncError, SyncReport};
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
}

impl Default for RunnerOptions {
    fn default() -> Self {
        Self {
            debounce: Duration::from_secs(1),
            min_backoff: Duration::from_secs(1),
            max_backoff: Duration::from_secs(60),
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
    rounds: Receiver<Result<SyncReport, SyncError>>,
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

    /// Asks for a round now.
    pub fn sync_now(&self) {
        let _ = self.tx.send(Signal::Now);
    }

    /// The outcome of every round, in order.
    #[must_use]
    pub fn rounds(&self) -> &Receiver<Result<SyncReport, SyncError>> {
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
    rounds: &Sender<Result<SyncReport, SyncError>>,
    options: RunnerOptions,
) {
    let mut due: Option<Instant> = None;
    let mut backoff = options.min_backoff;
    loop {
        let wait = due.map_or(Duration::from_secs(3600), |d| {
            d.saturating_duration_since(Instant::now())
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
        if due.is_some_and(|d| d <= Instant::now()) {
            let result = client.sync();
            due = match &result {
                Err(e) if e.is_retried() => {
                    let retry = Instant::now() + backoff;
                    backoff = (backoff * 2).min(options.max_backoff);
                    Some(retry)
                }
                _ => {
                    backoff = options.min_backoff;
                    None
                }
            };
            if rounds.send(result).is_err() {
                return;
            }
        }
    }
}
