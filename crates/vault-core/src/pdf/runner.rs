// SPDX-License-Identifier: AGPL-3.0-or-later
//! The parent's side of reading a PDF (R-3.2.48): starts the helper process at the entry's next
//! page, takes in its lines, and enforces the limits by killing it. A page that takes too long,
//! runs over the memory limit or ends the helper is skipped on its own, and a new helper starts
//! at the page after it; a file that runs out of its time keeps the pages read so far. A thread
//! can't be stopped in Rust, so a stuck page needs its own process.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use super::cache::CacheEntry;
use super::protocol::{EXIT_MEMORY, Line, MAX_LINE_BYTES, parse};
use super::{Limits, SkipReason};

/// How often a wait looks at the stop flag.
const POLL: Duration = Duration::from_millis(100);

/// The helper to run: `program` with `args` before the helper's own (`allmend __extract-pdf`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Helper {
    /// The executable.
    pub program: PathBuf,
    /// The arguments that select the helper (`["__extract-pdf"]`).
    pub args: Vec<OsString>,
}

impl Helper {
    /// `allmend __extract-pdf` from the binary at `program`.
    #[must_use]
    pub fn allmend(program: PathBuf) -> Self {
        Self {
            program,
            args: vec!["__extract-pdf".into()],
        }
    }
}

/// How a file's turn ended.
#[derive(Debug)]
pub enum RunEnd {
    /// Its state is final (done, encrypted, unreadable, too large).
    Finished,
    /// It ran out of its time for this pass; it keeps its pages and goes to the back.
    OutOfTime,
    /// The scan was told to stop.
    Stopped,
    /// The helper could not be started at all.
    NoHelper(std::io::Error),
}

/// What a helper reported or how it ended.
enum Event {
    Line(Line),
    /// Its output ended (it exited, was killed, or wrote a line too long to read).
    Ended,
}

struct Running {
    child: Child,
    lines: Receiver<Event>,
    threads: Vec<std::thread::JoinHandle<()>>,
}

impl Running {
    fn start(
        helper: &Helper,
        bytes: &Arc<[u8]>,
        start: u32,
        limits: &Limits,
    ) -> std::io::Result<Self> {
        let mut child = Command::new(&helper.program)
            .args(&helper.args)
            .arg("--start")
            .arg(start.to_string())
            .arg("--memory")
            .arg(limits.memory.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut threads = Vec::new();
        if let Some(mut stdin) = child.stdin.take() {
            let bytes = Arc::clone(bytes);
            // A helper that ends early closes the pipe: the write fails, which is fine.
            threads.push(std::thread::spawn(move || drop(stdin.write_all(&bytes))));
        }
        let (tx, lines) = channel();
        if let Some(stdout) = child.stdout.take() {
            threads.push(std::thread::spawn(move || {
                let mut reader = BufReader::new(stdout);
                let mut buf = Vec::new();
                loop {
                    buf.clear();
                    let limit = u64::try_from(MAX_LINE_BYTES).unwrap_or(u64::MAX) + 1;
                    match (&mut reader).take(limit).read_until(b'\n', &mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(_) if buf.len() > MAX_LINE_BYTES => break,
                        Ok(_) => {
                            let line = buf.strip_suffix(b"\n").unwrap_or(&buf);
                            if let Some(line) = parse(line)
                                && tx.send(Event::Line(line)).is_err()
                            {
                                return;
                            }
                        }
                    }
                }
                drop(tx.send(Event::Ended));
            }));
        }
        Ok(Self {
            child,
            lines,
            threads,
        })
    }

    /// Ends the helper and waits for it; `true` when it ended by its memory watchdog.
    fn end(mut self, kill: bool) -> bool {
        if kill {
            drop(self.child.kill());
        }
        let status = self.child.wait().ok();
        for t in self.threads.drain(..) {
            drop(t.join());
        }
        status.and_then(|s| s.code()) == Some(EXIT_MEMORY)
    }
}

/// Reads `bytes` (a PDF) into `entry` from its next page with the helper, within `limits`,
/// until its state is final, its time for this pass is up, or `stop` says so (asked at least
/// every [`POLL`]; the helper is then killed). `name` names the file in logs (a short content
/// hash, never a file name).
pub fn read(
    helper: &Helper,
    bytes: &Arc<[u8]>,
    entry: &mut CacheEntry,
    limits: &Limits,
    stop: &dyn Fn() -> bool,
    name: &str,
) -> RunEnd {
    // The file's time counts from the moment its document first opened in this turn.
    let mut deadline: Option<Instant> = None;
    loop {
        if entry.state.is_final() {
            return RunEnd::Finished;
        }
        let running = match Running::start(helper, bytes, entry.next, limits) {
            Ok(r) => r,
            Err(e) => return RunEnd::NoHelper(e),
        };
        match turn(running, entry, limits, stop, &mut deadline, name) {
            Turn::Again => {}
            Turn::End(end) => return end,
        }
    }
}

enum Turn {
    /// A page was skipped and the helper ended: start a new one at the next page.
    Again,
    End(RunEnd),
}

fn turn(
    running: Running,
    entry: &mut CacheEntry,
    limits: &Limits,
    stop: &dyn Fn() -> bool,
    deadline: &mut Option<Instant>,
    name: &str,
) -> Turn {
    let started = Instant::now();
    let mut opened = false;
    // The helper said its last page went over the memory limit (and exits for it): that page is
    // skipped already, and the exit skips nothing more.
    let mut memory_reported = false;
    let mut last = Instant::now();
    loop {
        if stop() {
            running.end(true);
            return Turn::End(RunEnd::Stopped);
        }
        let now = Instant::now();
        // The limit that ends first: opening, then the page and the file's time.
        let until = if opened {
            (last + limits.page).min(deadline.unwrap_or(now + limits.file))
        } else {
            let open_by = started + limits.open;
            deadline.map_or(open_by, |d| open_by.min(d))
        };
        if now >= until {
            running.end(true);
            return over_limit(entry, opened, *deadline, now, name);
        }
        match running.lines.recv_timeout((until - now).min(POLL)) {
            Ok(Event::Line(line)) => {
                last = Instant::now();
                if let Line::Open { .. } = line {
                    opened = true;
                    deadline.get_or_insert(last + limits.file);
                }
                let last_line =
                    matches!(line, Line::Done { .. } | Line::Encrypted | Line::Unreadable);
                memory_reported = matches!(
                    line,
                    Line::Skipped {
                        reason: SkipReason::Memory,
                        ..
                    }
                );
                entry.apply(line);
                if last_line {
                    running.end(false);
                    tracing::debug!(pdf = name, state = ?entry.state, pages = entry.pages, "pdf read");
                    return Turn::End(RunEnd::Finished);
                }
            }
            Ok(Event::Ended) | Err(RecvTimeoutError::Disconnected) => {
                let memory = running.end(false);
                if memory && memory_reported {
                    return if entry.state.is_final() {
                        Turn::End(RunEnd::Finished)
                    } else {
                        Turn::Again
                    };
                }
                return ended(entry, opened, memory, name);
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

/// A limit ran out with the helper running (it was killed).
fn over_limit(
    entry: &mut CacheEntry,
    opened: bool,
    deadline: Option<Instant>,
    now: Instant,
    name: &str,
) -> Turn {
    if deadline.is_some_and(|d| now >= d) {
        tracing::debug!(
            pdf = name,
            next = entry.next,
            "pdf out of time for this pass, killed"
        );
        return Turn::End(RunEnd::OutOfTime);
    }
    if opened {
        tracing::debug!(
            pdf = name,
            page = entry.next,
            "pdf page took too long, skipped"
        );
        entry.ended(SkipReason::Time, true);
        return if entry.state.is_final() {
            Turn::End(RunEnd::Finished)
        } else {
            Turn::Again
        };
    }
    tracing::debug!(pdf = name, "pdf took too long to open");
    entry.ended(SkipReason::Time, false);
    Turn::End(RunEnd::Finished)
}

/// The helper ended without its last line.
fn ended(entry: &mut CacheEntry, opened: bool, memory: bool, name: &str) -> Turn {
    let reason = if memory {
        SkipReason::Memory
    } else {
        SkipReason::Crash
    };
    // Every page was read and the helper died before its last line: nothing to skip.
    if entry.state.is_final() {
        return Turn::End(RunEnd::Finished);
    }
    if opened {
        tracing::debug!(
            pdf = name,
            page = entry.next,
            reason = reason.name(),
            "pdf page skipped"
        );
    } else {
        tracing::debug!(pdf = name, memory, "pdf could not be opened by the helper");
    }
    entry.ended(reason, opened);
    if entry.state.is_final() {
        Turn::End(RunEnd::Finished)
    } else {
        Turn::Again
    }
}
