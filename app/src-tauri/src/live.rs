// SPDX-License-Identifier: AGPL-3.0-or-later
//! Live co-editing in the desktop app (R-3.6.176 to R-3.6.178, R-3.9.15 to R-3.9.17;
//! docs/proposals/app-sync.md §3.15): the shell's side of `app/src/core/live.ts`, which runs the
//! same presence, relay and sessions as in the web app.
//!
//! The web view never holds the device's token (R-3.4.32): the shell opens each vault's live
//! stream (`GET /vaults/{id}/events?live=<participant>`) with the sign-in this computer holds for
//! the vault's server, through the certificate rules of R-3.4.33, and hands what the server sends
//! to the UI as [`LIVE_EVENT`] events, named by participant and stream; the UI says which note
//! it has open (`POST /vaults/{id}/presence`) and sends its session's messages
//! (`POST /vaults/{id}/relay`) through [`live_presence`] and [`live_relay`], over the same
//! sign-in as its stream.
//!
//! Nothing here is kept anywhere but in memory, and nothing reaches the vault.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use reqwest::blocking::Client;
use serde::Serialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};
use vault_core::sync::account::sent;
use vault_core::sync::wire::VaultId;
use vault_core::sync::{EVENT_SILENCE, Remote, SseReader, new_trace_id, traceparent};

use crate::accounts::{self, Accounts, AccountsError, Connection};
use crate::core::Vaults;

/// The event the shell sends the UI with what a live stream heard, a [`LiveMessage`].
pub const LIVE_EVENT: &str = "shell://live";

/// The server's live events the UI hears (R-3.9.15, R-3.9.16); the stream's `head` and `rev`
/// are the sync runner's business, which keeps a stream of its own.
const FORWARDED: [&str; 3] = ["presence", "relay", "resync"];

/// What a live stream heard, for the UI: the server's event and its data as sent, or `closed`
/// (data empty) when the stream ended without the UI closing it (the server ended it, its vault
/// was closed, or a newer stream of the participant took its place).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LiveMessage {
    /// The participant whose stream it is.
    pub participant: String,
    /// Which of the participant's streams it is: what [`live_open`] answered for it.
    pub stream: u64,
    /// `presence`, `relay`, `resync` or `closed`.
    pub event: String,
    /// The event's data (JSON), as the server sent it.
    pub data: String,
}

/// An open vault that syncs with a server this computer is signed in to: where its live side goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LiveTarget {
    /// The open vault's id.
    pub vault: String,
    /// The server, its vault and this computer's device there: a new key means a new stream.
    pub key: String,
}

/// One participant's live stream while it is open: the sign-in it was opened with, which its
/// presence and relay go through too.
struct Stream {
    /// Its number: a stream opened later has a higher one.
    id: u64,
    /// The open vault it is the live side of.
    vault: String,
    server: String,
    server_vault: String,
    token: String,
    client: Client,
    stop: AtomicBool,
}

impl Stream {
    fn url(&self, rest: &str) -> String {
        format!("{}/vaults/{}{rest}", self.server, self.server_vault)
    }
}

/// The live streams the UI opened, by participant, and how often each vault was closed, under
/// one lock: an open that began before its vault was closed is never placed.
#[derive(Default)]
struct Streams {
    by_participant: HashMap<String, Arc<Stream>>,
    /// How many times each open vault was closed (by id): an open notes it before it checks that
    /// its vault is open, and places its stream only if it is still the same.
    closes: HashMap<String, u64>,
}

/// The live streams the UI opened, by participant, and the number the next one gets.
#[derive(Default)]
pub struct Live {
    streams: Mutex<Streams>,
    next: AtomicU64,
}

impl std::fmt::Debug for Live {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Live").finish_non_exhaustive()
    }
}

/// What [`Live::place`] did with a stream.
enum Placed {
    /// It is the participant's stream now; the one it took the place of, if any, is stopped.
    Open(Option<Arc<Stream>>),
    /// A stream opened after it holds the participant: it is stopped and never placed.
    Stale,
    /// Its vault was closed while it was opened: it is stopped and never placed (R-3.6.176).
    Closed,
}

impl Live {
    fn streams(&self) -> std::sync::MutexGuard<'_, Streams> {
        self.streams.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn get(&self, participant: &str) -> Option<Arc<Stream>> {
        self.streams().by_participant.get(participant).cloned()
    }

    /// How many times the open vault `vault` was closed so far: taken before an open checks that
    /// the vault is open, and handed to [`Live::place`].
    fn closes(&self, vault: &str) -> u64 {
        self.streams().closes.get(vault).copied().unwrap_or(0)
    }

    /// The number of a stream about to be opened, taken before it is asked for, so of two opens
    /// of one participant the one asked last wins whichever the server answers first.
    fn number(&self) -> u64 {
        self.next.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Makes `stream` `participant`'s, under one lock: an older stream there is stopped and
    /// handed back, a newer one stays and `stream` is stopped instead. If its vault was closed
    /// since `closes` ([`Live::closes`] before the open checked that it is open), `stream` is
    /// stopped and never placed.
    fn place(&self, participant: &str, stream: &Arc<Stream>, closes: u64) -> Placed {
        let mut guard = self.streams();
        if guard.closes.get(&stream.vault).copied().unwrap_or(0) != closes {
            stream.stop.store(true, Ordering::SeqCst);
            return Placed::Closed;
        }
        let streams = &mut guard.by_participant;
        if streams
            .get(participant)
            .is_some_and(|now| now.id > stream.id)
        {
            stream.stop.store(true, Ordering::SeqCst);
            return Placed::Stale;
        }
        let old = streams.insert(participant.to_owned(), Arc::clone(stream));
        if let Some(old) = &old {
            old.stop.store(true, Ordering::SeqCst);
        }
        Placed::Open(old)
    }

    /// Takes `participant`'s stream out if it is stream `id`, and stops it: whether it was.
    fn stop(&self, participant: &str, id: u64) -> bool {
        let streams = &mut self.streams().by_participant;
        if streams.get(participant).is_none_or(|now| now.id != id) {
            return false;
        }
        if let Some(stream) = streams.remove(participant) {
            stream.stop.store(true, Ordering::SeqCst);
        }
        true
    }

    /// Takes out and stops the streams of the open vault `vault`: each one's participant and
    /// number. A stream of it still being opened is never placed ([`Live::place`]).
    fn stop_vault(&self, vault: &str) -> Vec<(String, u64)> {
        let mut guard = self.streams();
        *guard.closes.entry(vault.to_owned()).or_insert(0) += 1;
        let streams = &mut guard.by_participant;
        let theirs: Vec<(String, u64)> = streams
            .iter()
            .filter(|(_, stream)| stream.vault == vault)
            .map(|(participant, stream)| (participant.clone(), stream.id))
            .collect();
        for (participant, _) in &theirs {
            if let Some(stream) = streams.remove(participant) {
                stream.stop.store(true, Ordering::SeqCst);
            }
        }
        theirs
    }
}

/// Tells the UI that `participant`'s stream `stream` heard `event`.
fn tell<R: Runtime>(app: &AppHandle<R>, participant: &str, stream: u64, event: &str, data: String) {
    let message = LiveMessage {
        participant: participant.to_owned(),
        stream,
        event: event.to_owned(),
        data,
    };
    if let Err(e) = app.emit(LIVE_EVENT, message) {
        // The UI misses a presence: the next one, or its stream opened again, says it.
        tracing::warn!("telling the UI of a live event failed: {e}");
    }
}

/// The open vault `vault` was closed (R-3.6.176: presence only for the vaults open here): its
/// live streams are closed, each told to the UI as `closed`, which then asks for its targets
/// again and no longer finds the vault.
pub fn vault_closed<R: Runtime>(app: &AppHandle<R>, vault: &str) {
    for (participant, stream) in app.state::<Live>().stop_vault(vault) {
        tell(app, &participant, stream, "closed", String::new());
    }
}

/// Whether `participant` is what R-3.9.15 takes: 16 to 64 of `A-Z a-z 0-9 _ -`.
#[must_use]
pub fn participant_ok(participant: &str) -> bool {
    (16..=64).contains(&participant.len())
        && participant
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn checked(participant: &str) -> Result<(), AccountsError> {
    if participant_ok(participant) {
        Ok(())
    } else {
        Err(AccountsError::new("invalid", "not a participant id").on("participant"))
    }
}

/// The open vaults that sync with a server this computer is signed in to (R-3.6.176), each with
/// the key of where its live stream goes: the UI keeps one stream per vault, opened again when
/// the key changes (another server, another sign-in) and closed when the vault leaves the list.
///
/// # Errors
/// None: a vault whose remote can't be read is left out.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn live_targets(
    vaults: State<'_, Vaults>,
    accounts: State<'_, Accounts>,
) -> Result<Vec<LiveTarget>, AccountsError> {
    let remotes: Vec<(String, Remote)> = vaults
        .listed()
        .into_iter()
        .filter_map(|open| {
            let remote = Remote::load(open.session().vault().fs().as_ref()).ok()??;
            Some((open.id.clone(), remote))
        })
        .collect();
    let store = accounts.store();
    // The keychain is read on a thread of its own (`accounts::blocking`).
    Ok(accounts::blocking(move || {
        remotes
            .into_iter()
            .filter_map(|(vault, remote)| {
                let (server, _) = accounts::address(&store, &remote.server).ok()?;
                let (credentials, _) = store.load(&server)?;
                Some(LiveTarget {
                    vault,
                    key: format!("{server} {} {}", remote.vault_id, credentials.device_id),
                })
            })
            .collect()
    }))
}

/// Opens `vault`'s live stream as `participant` (R-3.9.15): returns its number once the server
/// took it, then sends what it hears to the UI as [`LIVE_EVENT`] events with that number until
/// the stream ends (then `closed`) or [`live_close`] closes it. An older stream open under
/// `participant` is closed (told `closed`); if a newer one was opened meanwhile, this one is
/// closed at once instead (told `closed`) and the newer one stays.
///
/// # Errors
/// `invalid` (field `participant`) for a participant R-3.9.15 doesn't take; `notFound` for a
/// vault that is not open; `notConnected` for one that syncs with no server; `vaultIo` when its remote
/// can't be read; as `accounts_devices` for the server's refusals: `notSignedIn`, `signedOut`
/// (this computer is then signed out, and its vaults on the server are connected again,
/// R-3.4.35), `certificate`, `unavailable`, `refused` (with the server's code:
/// `validation_failed` for a participant another person uses).
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn live_open<R: Runtime>(
    app: AppHandle<R>,
    vaults: State<'_, Vaults>,
    accounts: State<'_, Accounts>,
    vault: String,
    participant: String,
) -> Result<u64, AccountsError> {
    checked(&participant)?;
    let id = app.state::<Live>().number();
    // Noted before the vault is found open: if it is closed from here on, its stream is never
    // placed (R-3.6.176).
    let closes = app.state::<Live>().closes(&vault);
    let remote = crate::sync::people::remote_of(&vaults, &vault)?
        .ok_or_else(|| AccountsError::new("notConnected", "the vault syncs with no server"))?;
    let server_vault: VaultId = remote
        .vault_id
        .parse()
        .map_err(|_| AccountsError::new("vaultIo", "the vault's remote names no vault id"))?;
    let store = accounts.store();
    let address = remote.server.clone();
    // All of it on a thread of its own, the blocking client's last handle dropped there too
    // (`accounts::blocking`).
    let result = accounts::blocking(|| {
        let connection = Connection::open_waiting(store, &remote.server, EVENT_SILENCE)?;
        let server = connection.server().to_owned();
        let (stream, response) = connection.signed(|api, token| {
            let response = sent(
                api.client()
                    .get(format!(
                        "{server}/vaults/{server_vault}/events?live={participant}"
                    ))
                    .bearer_auth(token)
                    .header("accept", "text/event-stream")
                    .header("traceparent", traceparent(&new_trace_id())),
            )?;
            let stream = Stream {
                id,
                vault,
                server: server.clone(),
                server_vault: server_vault.to_string(),
                token: token.to_owned(),
                client: api.client().clone(),
                stop: AtomicBool::new(false),
            };
            Ok((Arc::new(stream), response))
        })?;
        let live = app.state::<Live>();
        match live.place(&participant, &stream, closes) {
            // The UI asks for its targets again on `closed`, and no longer finds the vault.
            Placed::Stale | Placed::Closed => {
                tell(&app, &participant, id, "closed", String::new());
                return Ok(id);
            }
            Placed::Open(Some(old)) => tell(&app, &participant, old.id, "closed", String::new()),
            Placed::Open(None) => {}
        }
        let reading = Arc::clone(&stream);
        let name = participant.clone();
        let reader = app.clone();
        std::thread::Builder::new()
            .name("live stream".to_owned())
            .spawn(move || read(&reader, &name, &reading, response))
            .map_err(|e| {
                live.stop(&participant, id);
                AccountsError::new("internal", format!("the live stream's thread: {e}"))
            })?;
        Ok(id)
    });
    // A refused sign-in reconnects the server's vaults, whose new state asks the UI for its
    // live targets again (R-3.4.35).
    accounts::then_sync(&app, &address, false, result)
}

/// Reads `participant`'s stream until it ends or is stopped, sending the UI what it hears.
fn read<R: Runtime>(app: &AppHandle<R>, participant: &str, stream: &Arc<Stream>, body: impl Read) {
    let mut reader = SseReader::default();
    // A read that fails (no keep-alive within `EVENT_SILENCE`, the connection lost) ends the
    // stream as the server closing it does: the UI's sessions end and it opens it again.
    for line in BufReader::new(body).lines() {
        if stream.stop.load(Ordering::SeqCst) {
            return;
        }
        let Ok(line) = line else { break };
        if let Some(event) = reader.event(&line)
            && FORWARDED.contains(&event.event.as_str())
        {
            tell(app, participant, stream.id, &event.event, event.data);
        }
    }
    if app.state::<Live>().stop(participant, stream.id) {
        tell(app, participant, stream.id, "closed", String::new());
    }
}

/// Closes `participant`'s live stream `stream` (what [`live_open`] answered), if it is still
/// the participant's: nothing it hears from now on reaches the UI, and a newer stream of the
/// participant stays open. The server hears it closed at its next keep-alive at the latest
/// (R-3.9.15: 15 s).
#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn live_close(live: State<'_, Live>, participant: String, stream: u64) {
    live.stop(&participant, stream);
}

/// Posts `body` to `rest` of `participant`'s vault with its stream's sign-in: whether the server
/// took it. A refusal, a server out of reach or no stream open is `false`: expected, never logged
/// (the UI ends its session and the normal sync takes over, R-3.6.177).
fn post(live: &Live, participant: &str, rest: &str, body: &Value) -> bool {
    let Some(stream) = live.get(participant) else {
        return false;
    };
    // The blocking client's handle is dropped on that thread too.
    accounts::blocking(move || {
        sent(
            stream
                .client
                .post(stream.url(rest))
                .bearer_auth(&stream.token)
                .header("traceparent", traceparent(&new_trace_id()))
                .json(body),
        )
        .is_ok()
    })
}

/// Says which note `participant` has open (`null`: none), through its open stream's vault and
/// sign-in (R-3.9.15): whether the server took it.
///
/// # Errors
/// `invalid` (field `participant`) for a participant R-3.9.15 doesn't take.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn live_presence(
    live: State<'_, Live>,
    participant: String,
    note: Option<String>,
) -> Result<bool, AccountsError> {
    checked(&participant)?;
    let body = json!({"participant": participant, "note": note});
    Ok(post(&live, &participant, "/presence", &body))
}

/// Sends `data` (base64) from `participant` to the others with `note` open (R-3.9.16): whether
/// the server took it.
///
/// # Errors
/// `invalid` (field `participant`) for a participant R-3.9.15 doesn't take.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn live_relay(
    live: State<'_, Live>,
    participant: String,
    note: String,
    data: String,
) -> Result<bool, AccountsError> {
    checked(&participant)?;
    let body = json!({"participant": participant, "note": note, "data": data});
    Ok(post(&live, &participant, "/relay", &body))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // tests: a panic is the failure report

    use super::*;

    fn stream(live: &Live, vault: &str) -> Arc<Stream> {
        Arc::new(Stream {
            id: live.number(),
            vault: vault.to_owned(),
            server: "https://s.example".to_owned(),
            server_vault: "sv".to_owned(),
            token: "t".to_owned(),
            client: Client::new(),
            stop: AtomicBool::new(false),
        })
    }

    fn stopped(stream: &Stream) -> bool {
        stream.stop.load(Ordering::SeqCst)
    }

    #[test]
    fn r_3_9_15_takes_only_participant_ids_the_server_takes() {
        assert!(participant_ok("ABCDEFGHIJKLMNOP"));
        assert!(participant_ok(&"a-_9".repeat(16)));
        assert!(!participant_ok("short"));
        assert!(!participant_ok(&"a".repeat(65)));
        assert!(!participant_ok("ABCDEFGHIJKLMNO&live=x"));
        assert!(!participant_ok("ABCDEFGHIJKLMNOPé"));
        assert_eq!(checked("x").unwrap_err().code, "invalid");
    }

    #[test]
    fn closing_a_participant_stops_only_the_stream_it_names() {
        let live = Live::default();
        let first = stream(&live, "v");
        assert_eq!(first.url("/relay"), "https://s.example/vaults/sv/relay");
        assert!(matches!(live.place("p", &first, 0), Placed::Open(None)));
        let second = stream(&live, "v");
        // A newer stream takes the place of the older one, which is stopped in the same step.
        assert!(
            matches!(live.place("p", &second, 0), Placed::Open(Some(old)) if Arc::ptr_eq(&old, &first))
        );
        assert!(stopped(&first));
        // The older stream's late close, or its end, leaves the newer one open.
        assert!(!live.stop("p", first.id));
        assert!(!stopped(&second));
        assert!(live.stop("p", second.id));
        assert!(stopped(&second));
        assert!(live.get("p").is_none());
        // No stream open: nothing is posted.
        assert!(!post(&live, "p", "/presence", &Value::Null));
    }

    #[test]
    fn an_open_answered_after_a_newer_one_never_takes_its_place() {
        let live = Live::default();
        // Asked first, answered last.
        let older = stream(&live, "v");
        let newer = stream(&live, "v");
        assert!(matches!(live.place("p", &newer, 0), Placed::Open(None)));
        assert!(matches!(live.place("p", &older, 0), Placed::Stale));
        assert!(stopped(&older));
        assert!(!stopped(&newer));
        assert!(Arc::ptr_eq(&live.get("p").unwrap(), &newer));
    }

    #[test]
    fn closing_a_vault_stops_its_streams_only() {
        let live = Live::default();
        let mine = stream(&live, "closed");
        let other = stream(&live, "open");
        live.place("p", &mine, 0);
        live.place("q", &other, 0);
        assert_eq!(live.stop_vault("closed"), [("p".to_owned(), mine.id)]);
        assert!(stopped(&mine));
        assert!(!stopped(&other));
        assert!(live.get("p").is_none());
        assert!(live.get("q").is_some());
    }

    #[test]
    fn a_vault_closed_while_its_stream_opens_never_gets_it() {
        let live = Live::default();
        // The open notes the closes, then the vault is closed before the server answers.
        let closes = live.closes("v");
        let other_closes = live.closes("w");
        assert_eq!(live.stop_vault("v"), []);
        let late = stream(&live, "v");
        assert!(matches!(live.place("p", &late, closes), Placed::Closed));
        assert!(stopped(&late));
        assert!(live.get("p").is_none());
        // Another vault's open is not affected.
        let other = stream(&live, "w");
        assert!(matches!(
            live.place("q", &other, other_closes),
            Placed::Open(None)
        ));
        assert!(!stopped(&other));
        // An open that begins after the close (the vault opened again) is placed.
        let again = stream(&live, "v");
        assert!(matches!(
            live.place("p", &again, live.closes("v")),
            Placed::Open(None)
        ));
        assert!(!stopped(&again));
    }
}
