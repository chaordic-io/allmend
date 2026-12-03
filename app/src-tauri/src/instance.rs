// SPDX-License-Identifier: AGPL-3.0-or-later
//! Quick capture from outside the app (R-3.6.73): `allmend add --gui` runs `allmend-app
//! --capture`. When the app is already running, that second process hands the request to it and
//! exits; otherwise it starts as the app and opens quick capture once the UI listens.
//!
//! The running app listens on a loopback TCP port (the one channel every desktop OS has without
//! another dependency) and writes the port and a random token to `instance.json` in its config
//! folder, readable by the user only. A request is one line, `<token> capture` (or `<token>
//! ping`, to see whether the app still runs), answered `ok`; a request without the token is
//! ignored, so only someone who can read the user's config folder can open the window.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use vault_core::ids::IdGen;

/// The argument that asks for quick capture.
pub const CAPTURE_ARG: &str = "--capture";

/// The file, in the app's config folder, that tells another process how to reach the app.
pub const ENDPOINT_FILE: &str = "instance.json";

/// How long a forwarding process waits for the running app, per step.
const WAIT: Duration = Duration::from_secs(2);

/// The longest request line read.
const MAX_LINE: u64 = 256;

/// The most connections answered at once. Any local process can connect (the token only gates
/// the answer), so a flood beyond this is dropped unanswered rather than given a thread each;
/// a held slot frees within [`WAIT`] to read plus [`WAIT`] to write.
const MAX_ANSWERING: usize = 16;

/// How to reach the running app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Endpoint {
    /// The loopback port.
    pub port: u16,
    /// The secret a request starts with.
    pub token: String,
}

/// Whether the command line asks for quick capture.
#[must_use]
pub fn wants_capture(args: &[OsString]) -> bool {
    args.iter().skip(1).any(|a| a == CAPTURE_ARG)
}

/// A fresh random token: 128 bits as 32 hex digits.
///
/// # Errors
/// The OS has no randomness to offer.
pub fn new_token() -> std::io::Result<String> {
    let mut ids = vault_core::vault::OsIdGen::new().map_err(std::io::Error::other)?;
    Ok(format!("{:016x}{:016x}", ids.next_u64(), ids.next_u64()))
}

/// Asks the app whose endpoint is in `dir` to open quick capture. True when it answered `ok`
/// (after it opened the capture); false when there is no endpoint file, or nothing answers at
/// its port (the app is not running, or quit without removing the file).
#[must_use]
pub fn forward(dir: &Path) -> bool {
    ask(dir, Request::Capture)
}

/// Whether the app whose endpoint is in `dir` still answers, without opening anything.
#[must_use]
pub fn answers(dir: &Path) -> bool {
    ask(dir, Request::Ping)
}

/// What a request asks for: `<token> capture` or `<token> ping`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Request {
    Capture,
    Ping,
}

impl Request {
    const fn verb(self) -> &'static str {
        match self {
            Self::Capture => "capture",
            Self::Ping => "ping",
        }
    }
}

/// Sends `request` to the endpoint in `dir`; true when it answered `ok`.
fn ask(dir: &Path, request: Request) -> bool {
    let Some(endpoint) = std::fs::read(dir.join(ENDPOINT_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Endpoint>(&bytes).ok())
    else {
        return false;
    };
    let send = || -> std::io::Result<bool> {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, endpoint.port));
        let mut stream = TcpStream::connect_timeout(&address, WAIT)?;
        stream.set_read_timeout(Some(WAIT))?;
        stream.set_write_timeout(Some(WAIT))?;
        stream.write_all(format!("{} {}\n", endpoint.token, request.verb()).as_bytes())?;
        let mut answer = String::new();
        BufReader::new(stream.take(MAX_LINE)).read_line(&mut answer)?;
        Ok(answer.trim_end() == "ok")
    };
    send().unwrap_or(false)
}

/// Listens for requests on a loopback port and calls `on_capture` for each capture request with
/// the right token, each connection on a short-lived thread of its own, so a slow one holds up
/// no other. Writes the endpoint into `dir` (created if missing), unless the endpoint already
/// there still answers: another app that is running stays the one `allmend add --gui` reaches,
/// rather than one that may quit first and leave the file naming a dead port. Returns the file
/// when written. Blocks for the check, up to twice [`WAIT`]; call it off the main thread.
///
/// # Errors
/// The port can't be bound or the endpoint file can't be written.
pub fn listen(
    dir: &Path,
    token: String,
    on_capture: impl Fn() + Send + Sync + 'static,
) -> std::io::Result<Option<PathBuf>> {
    // Checked before binding: a stale file can't then name this app's own port.
    let other_running = answers(dir);
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let endpoint = Endpoint {
        port: listener.local_addr()?.port(),
        token,
    };
    let file = if other_running {
        None
    } else {
        Some(write_endpoint(dir, &endpoint)?)
    };
    let token = Arc::new(endpoint.token);
    let on_capture = Arc::new(on_capture);
    let busy = Arc::new(AtomicUsize::new(0));
    std::thread::Builder::new()
        .name("capture-listener".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                // Over the cap, or no thread to be had: the stream is dropped unanswered, and
                // the loop goes on listening.
                let Some(slot) = Slot::take(&busy) else {
                    continue;
                };
                let token = Arc::clone(&token);
                let on_capture = Arc::clone(&on_capture);
                let _ = std::thread::Builder::new().spawn(move || {
                    let _slot = slot;
                    answer(stream, &token, &*on_capture);
                });
            }
        })?;
    Ok(file)
}

/// One of the [`MAX_ANSWERING`] connections answered at once, given back when dropped (also
/// when the thread that would have held it can't be started).
struct Slot(Arc<AtomicUsize>);

impl Slot {
    /// A free slot, or `None` when all are held.
    fn take(busy: &Arc<AtomicUsize>) -> Option<Self> {
        busy.try_update(Ordering::AcqRel, Ordering::Acquire, |held| {
            (held < MAX_ANSWERING).then_some(held + 1)
        })
        .ok()?;
        Some(Self(Arc::clone(busy)))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Reads one request from `stream` within [`WAIT`] in all; a capture with the right token calls
/// `on_capture` and then answers `ok`, a ping with it just answers `ok`, anything else gets no
/// answer.
fn answer(mut stream: TcpStream, token: &str, on_capture: &dyn Fn()) {
    let _ = stream.set_write_timeout(Some(WAIT));
    let Some(line) = read_line(&mut stream, Instant::now() + WAIT) else {
        return;
    };
    let Some((given, verb)) = line.trim_end().rsplit_once(' ') else {
        return;
    };
    if !same(given.as_bytes(), token.as_bytes()) {
        return;
    }
    if verb == Request::Capture.verb() {
        on_capture();
    } else if verb != Request::Ping.verb() {
        return;
    }
    // Answered once the capture is under way; the asker may have given up waiting meanwhile.
    let _ = stream.write_all(b"ok\n");
}

/// The first line of `stream`, up to [`MAX_LINE`] bytes, read before `deadline` (the whole line,
/// not each read); `None` when it doesn't come in time.
fn read_line(stream: &mut TcpStream, deadline: Instant) -> Option<String> {
    let mut line = Vec::new();
    let mut byte = [0u8; 64];
    while line.len() < usize::try_from(MAX_LINE).unwrap_or(usize::MAX) {
        let left = deadline.checked_duration_since(Instant::now())?;
        if left.is_zero() {
            return None;
        }
        stream.set_read_timeout(Some(left)).ok()?;
        match stream.read(&mut byte) {
            Ok(0) => break,
            Err(_) => return None,
            Ok(n) => {
                let got = byte.get(..n)?;
                if let Some(end) = got.iter().position(|b| *b == b'\n') {
                    line.extend_from_slice(got.get(..end)?);
                    return String::from_utf8(line).ok();
                }
                line.extend_from_slice(got);
            }
        }
    }
    String::from_utf8(line).ok()
}

/// Compares in time independent of where the first difference is.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Writes the endpoint file atomically, readable by the user only.
fn write_endpoint(dir: &Path, endpoint: &Endpoint) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let file = dir.join(ENDPOINT_FILE);
    let temp = dir.join(format!("{ENDPOINT_FILE}.{}.tmp", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut out = options.open(&temp)?;
    out.write_all(&serde_json::to_vec(endpoint).unwrap_or_default())?;
    out.sync_all()?;
    drop(out);
    std::fs::rename(&temp, &file)?;
    Ok(file)
}

/// A capture asked for before the UI listened (the app was started with `--capture`, or a
/// request came while it was still loading): the UI takes it once, through
/// `take_capture_request`, as soon as it listens for the hotkey's event. From then on requests go
/// to the UI's event ([`PendingCapture::deliver`]).
#[derive(Debug, Default)]
pub struct PendingCapture(Mutex<CaptureState>);

/// [`PendingCapture`]'s state, behind one lock so a request can't fall between the UI taking the
/// pending one and starting to listen.
#[derive(Debug, Default)]
struct CaptureState {
    pending: bool,
    ui_listens: bool,
}

impl PendingCapture {
    /// A pending capture when `pending`.
    #[must_use]
    pub fn new(pending: bool) -> Self {
        Self(Mutex::new(CaptureState {
            pending,
            ui_listens: false,
        }))
    }

    fn state(&self) -> std::sync::MutexGuard<'_, CaptureState> {
        // The state is two flags, valid whatever a panicking holder left.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Marks a capture as pending.
    pub fn ask(&self) {
        self.state().pending = true;
    }

    /// A capture request from outside: true when the UI already listens, so the caller opens
    /// capture through its event; otherwise it is kept pending for the UI to take.
    #[must_use]
    pub fn deliver(&self) -> bool {
        let mut state = self.state();
        if !state.ui_listens {
            state.pending = true;
        }
        state.ui_listens
    }

    /// Whether a capture was pending; it is not any more, and the UI listens from now on.
    #[must_use]
    pub fn take(&self) -> bool {
        let mut state = self.state();
        state.ui_listens = true;
        std::mem::take(&mut state.pending)
    }
}

/// Whether the app was started to open quick capture; true only once (R-3.6.73).
#[tauri::command]
#[must_use]
#[allow(clippy::needless_pass_by_value)] // Tauri passes managed state by value.
pub fn take_capture_request(pending: tauri::State<'_, PendingCapture>) -> bool {
    pending.take()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // tests: a panic is the failure report

    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn r_3_6_73_reads_the_capture_argument() {
        assert!(wants_capture(&args(&["allmend-app", "--capture"])));
        assert!(wants_capture(&args(&["allmend-app", "/v", "--capture"])));
        assert!(!wants_capture(&args(&["allmend-app"])));
        assert!(
            !wants_capture(&args(&["--capture"])),
            "the program's own name"
        );
        assert!(!wants_capture(&args(&["allmend-app", "--captured"])));
        // The folder argument (R-3.6.28) never takes it for a folder.
        assert_eq!(
            crate::folder_argument(args(&["allmend-app", "--capture"])),
            None
        );
    }

    #[test]
    fn r_3_6_73_a_running_app_takes_the_request_with_its_token_only() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!forward(dir.path()), "no app running");
        let count = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&count);
        let token = new_token().unwrap();
        assert_eq!(token.len(), 32);
        let file = listen(dir.path(), token.clone(), move || {
            seen.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap()
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "readable by the user only");
        }
        assert!(forward(dir.path()));
        assert!(forward(dir.path()));
        assert_eq!(count.load(Ordering::SeqCst), 2);
        // Without the token: no answer, no capture.
        let endpoint: Endpoint = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        let mut wrong = TcpStream::connect((Ipv4Addr::LOCALHOST, endpoint.port)).unwrap();
        wrong.write_all(b"guess capture\n").unwrap();
        let mut answer = String::new();
        let _ = wrong.read_to_string(&mut answer);
        assert_eq!(answer, "");
        assert_eq!(count.load(Ordering::SeqCst), 2);
        // A stale file (the app quit): nothing answers, so the caller starts the app.
        let stale = tempfile::tempdir().unwrap();
        let unused = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = unused.local_addr().unwrap().port();
        drop(unused);
        write_endpoint(stale.path(), &Endpoint { port, token }).unwrap();
        assert!(!forward(stale.path()));
        std::fs::write(stale.path().join(ENDPOINT_FILE), b"{not json").unwrap();
        assert!(!forward(stale.path()));
    }

    #[test]
    fn r_3_6_73_a_pending_capture_is_taken_once() {
        let pending = PendingCapture::new(true);
        assert!(pending.take());
        assert!(!pending.take());
        assert!(!PendingCapture::default().take());
        pending.ask();
        assert!(pending.take());
    }

    #[test]
    fn r_3_6_73_a_request_before_the_ui_listens_waits_for_it() {
        let pending = PendingCapture::default();
        // The app was started without `--capture` and is still loading.
        assert!(
            !pending.deliver(),
            "kept, not sent to an event nobody hears"
        );
        assert!(pending.take(), "the UI takes it when it listens");
        assert!(pending.deliver(), "then requests go to the UI's event");
        assert!(!pending.take());
    }

    fn counting() -> (Arc<AtomicUsize>, impl Fn() + Send + Sync + 'static) {
        let count = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&count);
        (count, move || {
            seen.fetch_add(1, Ordering::SeqCst);
        })
    }

    #[test]
    fn r_3_6_73_a_second_app_leaves_the_running_apps_endpoint_alone() {
        let dir = tempfile::tempdir().unwrap();
        let (first, on_first) = counting();
        let file = listen(dir.path(), new_token().unwrap(), on_first).unwrap();
        assert!(file.is_some());
        let written = std::fs::read(dir.path().join(ENDPOINT_FILE)).unwrap();
        assert!(answers(dir.path()));
        assert_eq!(first.load(Ordering::SeqCst), 0, "a ping opens nothing");
        // A second app (launched again, or with a folder) keeps the first one reachable.
        let (second, on_second) = counting();
        assert_eq!(
            listen(dir.path(), new_token().unwrap(), on_second).unwrap(),
            None
        );
        assert_eq!(
            std::fs::read(dir.path().join(ENDPOINT_FILE)).unwrap(),
            written
        );
        assert!(forward(dir.path()));
        assert_eq!(first.load(Ordering::SeqCst), 1);
        assert_eq!(second.load(Ordering::SeqCst), 0);
    }

    /// An app listening in `dir`, with its capture count and endpoint.
    fn listening(dir: &Path) -> (Arc<AtomicUsize>, Endpoint) {
        let (count, on_capture) = counting();
        let endpoint_file = listen(dir, new_token().unwrap(), on_capture)
            .unwrap()
            .unwrap();
        let endpoint = serde_json::from_slice(&std::fs::read(endpoint_file).unwrap()).unwrap();
        (count, endpoint)
    }

    #[test]
    fn r_3_6_73_a_silent_connection_holds_up_no_request() {
        let dir = tempfile::tempdir().unwrap();
        let (count, endpoint) = listening(dir.path());
        // Connected without the token, sending nothing (or a byte now and then).
        let _silent = TcpStream::connect((Ipv4Addr::LOCALHOST, endpoint.port)).unwrap();
        let mut trickle = TcpStream::connect((Ipv4Addr::LOCALHOST, endpoint.port)).unwrap();
        trickle.write_all(b"g").unwrap();
        let started = Instant::now();
        assert!(forward(dir.path()));
        assert!(started.elapsed() < WAIT, "answered while the others hang");
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn r_3_6_73_answers_a_bounded_number_of_connections_at_once() {
        let busy = Arc::new(AtomicUsize::new(0));
        let mut held: Vec<Slot> = (0..MAX_ANSWERING)
            .map(|_| Slot::take(&busy).unwrap())
            .collect();
        assert!(Slot::take(&busy).is_none(), "all slots held");
        drop(held.pop());
        let again = Slot::take(&busy);
        assert!(again.is_some(), "a dropped slot is given back");
        drop(again);
        drop(held);
        assert_eq!(busy.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn r_3_6_73_a_connection_flood_leaves_the_listener_answering() {
        let dir = tempfile::tempdir().unwrap();
        let (count, endpoint) = listening(dir.path());
        // More silent connections than are answered at once, all kept open.
        let _flood: Vec<TcpStream> = (0..MAX_ANSWERING * 4)
            .map(|_| TcpStream::connect((Ipv4Addr::LOCALHOST, endpoint.port)).unwrap())
            .collect();
        // Once their read deadline has passed, their slots are free and the listener still runs.
        std::thread::sleep(WAIT + Duration::from_millis(500));
        assert!(forward(dir.path()));
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn r_3_6_73_a_request_line_has_one_deadline_in_all() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut server, _) = listener.accept().unwrap();
        let writer = std::thread::spawn(move || {
            // A byte every 50 ms: each read is in time, the whole line is not.
            for _ in 0..20 {
                if client.write_all(b"x").is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            client
        });
        let started = Instant::now();
        let line = read_line(&mut server, started + Duration::from_millis(300));
        assert_eq!(line, None);
        assert!(started.elapsed() < Duration::from_millis(900));
        drop(writer.join().unwrap());
        // A whole line in time is read up to its newline.
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut server, _) = listener.accept().unwrap();
        client.write_all(b"abc capture\nrest").unwrap();
        assert_eq!(
            read_line(&mut server, Instant::now() + WAIT).as_deref(),
            Some("abc capture")
        );
    }

    #[test]
    fn compares_tokens_whole() {
        assert!(same(b"abc", b"abc"));
        assert!(!same(b"abc", b"abd"));
        assert!(!same(b"abc", b"ab"));
        assert!(!same(b"", b"a"));
    }
}
