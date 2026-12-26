// SPDX-License-Identifier: AGPL-3.0-or-later
//! The web app's sync (R-3.12.8 to R-3.12.12; docs/proposals/app-sync.md §3.13, §3.19): the
//! parts that are the same in the browser and natively, so they are tested here against a real
//! `allmend-server` (E5), and the browser's bindings only wire them to `fetch`.
//!
//! - [`FetchTransport`]: `vault_core`'s [`AsyncTransport`] over an [`Http`] port, which the
//!   browser fills with `fetch` (the cookie session of the server that serves the app, R-3.8.17,
//!   and `X-Allmend-Client: web` on every request) and the tests with a plain HTTP/1.0 client. A
//!   round is one trace on the server (`traceparent`, R-3.4.28).
//! - [`Events`] and [`EventParser`]: the event stream (R-3.9.7) as a streamed `GET /events`, its
//!   server-sent events parsed from chunks cut anywhere.
//! - [`download`]: Open from server into an empty storage (§3.2 entry 2): the server's config,
//!   then the first sync.
//! - [`confirm_claim`]: "Take this" and "Release claim" through the server (R-3.4.30), as the
//!   desktop shell and the CLI make them.
//! - [`view`] and [`touched`]: what the UI hears of a round (R-3.4.35), and the files the session
//!   reads again after one.
//!
//! The round itself is `vault_core`'s one implementation ([`SyncClient::sync_async`]), run on the
//! in-memory mirror (R-3.12.1), so what it writes is journaled and flushed like any write.

use std::cell::RefCell;
use std::collections::{BTreeSet, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use vault_core::history::Actor;
use vault_core::ids::IdGen;
use vault_core::paths::VaultPath;
use vault_core::session::api::{ApplyResult, Op as ApiOp};
use vault_core::session::{ApiError, Session};
use vault_core::sync::wire::{
    self, BlobHash, Change, Manifest, Op, OpConflict, PushedBy, Rev, VaultId,
};
use vault_core::sync::{
    AsyncTransport, ChangesPage, ConfirmError, LinkError, ListedMember, MaybeSendSync, MemberRole,
    MembersAnswer, PushOutcome, Remote, ServerEvent, SyncClient, SyncError, SyncOptions,
    SyncReport, SyncStatus, TransportError, TransportFuture,
};
use vault_core::vault::{CONFIG_PATH, Fs, Vault, VaultConfig, VaultEnv};

/// The header every request of the web app carries (R-3.8.17): a request the cookie signs in
/// that changes anything is refused without it, a second guard against cross-site requests.
pub const CLIENT_HEADER: &str = "x-allmend-client";

/// [`CLIENT_HEADER`]'s value.
pub const CLIENT_VALUE: &str = "web";

/// One request to the server that serves the app, by its path there (`/vaults/v1/head`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// `GET`, `POST`, `PUT` or `DELETE`.
    pub method: &'static str,
    /// The path and query, from the origin's root.
    pub path: String,
    /// Header names (lowercase) and values.
    pub headers: Vec<(&'static str, String)>,
    /// The body, if any.
    pub body: Option<Vec<u8>>,
}

/// A whole answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    /// The HTTP status.
    pub status: u16,
    /// The body.
    pub body: Vec<u8>,
}

/// What an [`Http`] call answers: a future; `Err` with what went wrong when no answer came (the
/// network, a refused connection), which the transport takes for offline.
pub type HttpFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, String>> + 'a>>;

/// A body read as it arrives.
pub trait Body {
    /// The next bytes, `None` once the body ended.
    fn chunk(&mut self) -> HttpFuture<'_, Option<Vec<u8>>>;
    /// Stops reading: the connection closes.
    fn cancel(&mut self);
}

/// An answer whose body is read as it arrives (the event stream).
pub struct Streamed {
    /// The HTTP status.
    pub status: u16,
    /// The body.
    pub body: Box<dyn Body>,
}

/// How the web app reaches the server that serves it: `fetch` with the page's cookie in the
/// browser (`js/src/http.ts`). The port is what the transport needs of it, so its decisions are
/// tested natively.
pub trait Http: MaybeSendSync {
    /// Sends `request` and reads the whole answer.
    fn send(&self, request: Request) -> HttpFuture<'_, Response>;
    /// Sends `request` and answers once the headers came, the body to be read as it arrives.
    fn stream(&self, request: Request) -> HttpFuture<'_, Streamed>;
}

/// `bits` as lowercase hex.
fn hex(bits: u64) -> String {
    format!("{bits:016x}")
}

/// The answer to `status` that is not a success, as the sync client tells them apart: the token
/// (here the cookie) not taken is signed out, a refusal or a vault not there for the caller is
/// access lost but a refusal past the storage quota is not (R-3.6.169), anything else the server's
/// status with the `code` of its problem body (R-3.8.11): [`TransportError::of_status`].
#[must_use]
pub fn error_of(status: u16, body: &[u8]) -> TransportError {
    #[derive(Deserialize, Default)]
    struct Problem {
        #[serde(default)]
        code: String,
    }
    TransportError::of_status(
        status,
        serde_json::from_slice::<Problem>(body)
            .unwrap_or_default()
            .code,
    )
}

fn decode<T: DeserializeOwned>(body: &[u8]) -> Result<T, TransportError> {
    serde_json::from_slice(body).map_err(|e| TransportError::Protocol(e.to_string()))
}

fn rev(n: u64) -> Result<Rev, TransportError> {
    Rev::new(n).map_err(|e| TransportError::Protocol(e.to_string()))
}

#[derive(Deserialize)]
struct RevAnswer {
    rev: u64,
}

/// The sync API of one vault on the server that serves the app, over [`Http`] (R-3.4.28).
pub struct FetchTransport<H> {
    http: H,
    /// `/vaults/<id>`.
    base: String,
    /// The trace of the round in progress (32 lowercase hex digits).
    trace: Mutex<String>,
    ids: Mutex<Box<dyn IdGen + Send>>,
}

impl<H> std::fmt::Debug for FetchTransport<H> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FetchTransport")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

impl<H: Http> FetchTransport<H> {
    /// The sync API of `vault` through `http`, its trace and span ids drawn from `ids`.
    pub fn new(http: H, vault: &VaultId, ids: Box<dyn IdGen + Send>) -> Self {
        let transport = Self {
            http,
            base: format!("/vaults/{vault}"),
            trace: Mutex::new(String::new()),
            ids: Mutex::new(ids),
        };
        transport.new_trace();
        transport
    }

    /// The port it sends through.
    pub fn http(&self) -> &H {
        &self.http
    }

    fn next_id(&self) -> u64 {
        // W3C Trace Context forbids an all-zero id.
        self.ids
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .next_u64()
            .max(1)
    }

    fn new_trace(&self) {
        let id = format!("{}{}", hex(self.next_id()), hex(self.next_id()));
        *self.trace.lock().unwrap_or_else(PoisonError::into_inner) = id;
    }

    /// The trace id of the round in progress, or of the last one: what the app logs with a round
    /// that failed (app-sync §3.12).
    #[must_use]
    pub fn trace_id(&self) -> String {
        self.trace
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// A request to `rest` under the vault, in the round's trace, with the web app's header.
    fn request(&self, method: &'static str, rest: &str, body: Option<(&str, Vec<u8>)>) -> Request {
        let parent = hex(self.next_id());
        let mut headers = vec![
            (CLIENT_HEADER, CLIENT_VALUE.to_owned()),
            ("traceparent", format!("00-{}-{parent}-01", self.trace_id())),
        ];
        let body = body.map(|(kind, bytes)| {
            headers.push(("content-type", kind.to_owned()));
            bytes
        });
        Request {
            method,
            path: format!("{}{rest}", self.base),
            headers,
            body,
        }
    }

    /// Sends `request`; any answer but a success is the error it stands for.
    async fn call(&self, request: Request) -> Result<Vec<u8>, TransportError> {
        let answer = self
            .http
            .send(request)
            .await
            .map_err(TransportError::Offline)?;
        if (200..300).contains(&answer.status) {
            Ok(answer.body)
        } else {
            Err(error_of(answer.status, &answer.body))
        }
    }

    async fn get<T: DeserializeOwned>(&self, rest: &str) -> Result<T, TransportError> {
        decode(&self.call(self.request("GET", rest, None)).await?)
    }

    /// The event stream (R-3.9.7): a streamed `GET /events` with the page's cookie, in a trace of
    /// its own, as it is no part of a round.
    ///
    /// # Errors
    /// The server cannot be reached or refuses the stream.
    pub async fn events(&self) -> Result<Events, TransportError> {
        let mut request = self.request("GET", "/events", None);
        let trace = format!("{}{}", hex(self.next_id()), hex(self.next_id()));
        for header in &mut request.headers {
            if header.0 == "traceparent" {
                header.1 = format!("00-{trace}-{}-01", hex(self.next_id()));
            }
        }
        request
            .headers
            .push(("accept", "text/event-stream".to_owned()));
        let mut answer = self
            .http
            .stream(request)
            .await
            .map_err(TransportError::Offline)?;
        if !(200..300).contains(&answer.status) {
            let mut body = Vec::new();
            while let Ok(Some(chunk)) = answer.body.chunk().await {
                body.extend(chunk);
            }
            return Err(error_of(answer.status, &body));
        }
        Ok(Events {
            body: answer.body,
            parser: EventParser::default(),
            ready: VecDeque::new(),
            ended: false,
        })
    }

    async fn push_inner(
        &self,
        ops: &[Op],
        change_id: &str,
        by: &PushedBy,
    ) -> Result<PushOutcome, TransportError> {
        #[derive(Deserialize)]
        struct Conflicted {
            path: wire::VaultPath,
            expected: Option<BlobHash>,
            found: Option<BlobHash>,
        }
        #[derive(Deserialize)]
        struct Refusal {
            #[serde(default)]
            code: String,
            #[serde(default)]
            conflicts: Vec<Conflicted>,
            #[serde(default)]
            missing: Vec<BlobHash>,
        }
        let body = wire::push_body(ops, change_id, by);
        let request = self.request("POST", "/changes", Some(("application/json", body)));
        let answer = self
            .http
            .send(request)
            .await
            .map_err(TransportError::Offline)?;
        match answer.status {
            200..300 => Ok(PushOutcome::Committed(rev(decode::<RevAnswer>(
                &answer.body,
            )?
            .rev)?)),
            409 | 422 => {
                let refusal: Refusal = decode(&answer.body)?;
                match refusal.code.as_str() {
                    "cas_conflict" => Ok(PushOutcome::Conflict(
                        refusal
                            .conflicts
                            .into_iter()
                            .map(|c| OpConflict {
                                path: c.path,
                                expected: c.expected,
                                found: c.found,
                            })
                            .collect(),
                    )),
                    "blobs_missing" => Ok(PushOutcome::BlobsMissing(refusal.missing)),
                    _ => Err(TransportError::Server {
                        status: answer.status,
                        code: refusal.code,
                    }),
                }
            }
            status => Err(error_of(status, &answer.body)),
        }
    }
}

impl<H: Http> AsyncTransport for FetchTransport<H> {
    fn head(&self) -> TransportFuture<'_, Rev> {
        Box::pin(async move { rev(self.get::<RevAnswer>("/head").await?.rev) })
    }

    fn changes(&self, since: Rev, limit: usize) -> TransportFuture<'_, ChangesPage> {
        #[derive(Deserialize)]
        struct Page {
            changes: Vec<Change>,
            head: u64,
        }
        Box::pin(async move {
            let page: Page = self
                .get(&format!("/changes?since={since}&limit={limit}"))
                .await?;
            Ok(ChangesPage {
                changes: page.changes,
                head: rev(page.head)?,
            })
        })
    }

    fn manifest(&self, at: Option<Rev>) -> TransportFuture<'_, (Rev, Manifest)> {
        #[derive(Deserialize)]
        struct Files {
            rev: u64,
            files: Manifest,
        }
        Box::pin(async move {
            let rest = at.map_or_else(|| "/manifest".to_owned(), |r| format!("/manifest?rev={r}"));
            let files: Files = self.get(&rest).await?;
            Ok((rev(files.rev)?, files.files))
        })
    }

    fn get_blob<'a>(&'a self, hash: &'a BlobHash) -> TransportFuture<'a, Vec<u8>> {
        Box::pin(self.call(self.request("GET", &format!("/blobs/{hash}"), None)))
    }

    fn missing_blobs<'a>(&'a self, hashes: &'a [BlobHash]) -> TransportFuture<'a, Vec<BlobHash>> {
        #[derive(Deserialize)]
        struct Missing {
            missing: Vec<BlobHash>,
        }
        Box::pin(async move {
            let body = json!({ "hashes": hashes }).to_string().into_bytes();
            let request = self.request("POST", "/blobs/missing", Some(("application/json", body)));
            Ok(decode::<Missing>(&self.call(request).await?)?.missing)
        })
    }

    fn put_blob<'a>(&'a self, hash: &'a BlobHash, content: &'a [u8]) -> TransportFuture<'a, ()> {
        Box::pin(async move {
            let body = Some(("application/octet-stream", content.to_vec()));
            self.call(self.request("PUT", &format!("/blobs/{hash}"), body))
                .await
                .map(drop)
        })
    }

    fn push_by<'a>(
        &'a self,
        ops: &'a [Op],
        change_id: &'a str,
        by: &'a PushedBy,
    ) -> TransportFuture<'a, PushOutcome> {
        Box::pin(self.push_inner(ops, change_id, by))
    }

    fn role(&self) -> TransportFuture<'_, Option<MemberRole>> {
        #[derive(Deserialize)]
        struct Described {
            vault: Role,
        }
        #[derive(Deserialize)]
        struct Role {
            role: String,
        }
        Box::pin(async move {
            let described: Described = self.get("").await?;
            Ok(MemberRole::parse(&described.vault.role))
        })
    }

    fn members(&self) -> TransportFuture<'_, Option<Vec<ListedMember>>> {
        Box::pin(async move {
            let answer: MembersAnswer = self.get("/members").await?;
            Ok(Some(answer.listed()))
        })
    }

    fn member_people(&self) -> TransportFuture<'_, Option<Vec<wire::Actor>>> {
        Box::pin(async move {
            let answer: MembersAnswer = self.get("/members").await?;
            Ok(Some(answer.people()))
        })
    }

    fn round_starts(&self) {
        self.new_trace();
    }
}

/// Server-sent events (R-3.9.7) parsed from a body read in chunks cut anywhere, a line or a
/// character split between two: `event:` and `data:` lines, an empty line ends an event, and a
/// comment line (`: keep-alive`) between events is a [`ServerEvent::KeepAlive`]. Lines end with
/// `\n` or `\r\n`.
#[derive(Debug, Default)]
pub struct EventParser {
    /// The bytes of the line not ended yet.
    line: Vec<u8>,
    name: String,
    data: String,
}

impl EventParser {
    /// The events `bytes` completes, in order.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Result<ServerEvent, TransportError>> {
        let mut out = Vec::new();
        for &b in bytes {
            if b != b'\n' {
                self.line.push(b);
                continue;
            }
            let mut line = std::mem::take(&mut self.line);
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            if let Some(event) = self.line_ended(&String::from_utf8_lossy(&line)) {
                out.push(event);
            }
        }
        out
    }

    fn line_ended(&mut self, line: &str) -> Option<Result<ServerEvent, TransportError>> {
        let between = self.name.is_empty() && self.data.is_empty();
        if line.is_empty() {
            if between {
                return None;
            }
            let name = std::mem::take(&mut self.name);
            let data = std::mem::take(&mut self.data);
            return Some(event(&name, &data));
        }
        if line.starts_with(':') {
            return between.then_some(Ok(ServerEvent::KeepAlive));
        }
        if let Some(value) = line.strip_prefix("event:") {
            value.trim().clone_into(&mut self.name);
        } else if let Some(value) = line.strip_prefix("data:") {
            self.data.push_str(value.trim());
        }
        None
    }
}

/// One event by its name and data: `head` and `rev` carry `{"rev": n}`; any other is `resync`.
fn event(name: &str, data: &str) -> Result<ServerEvent, TransportError> {
    let at = || decode::<RevAnswer>(data.as_bytes()).and_then(|r| rev(r.rev));
    Ok(match name {
        "head" => ServerEvent::Head(at()?),
        "rev" => ServerEvent::Rev(at()?),
        _ => ServerEvent::Resync,
    })
}

/// The event stream while open ([`FetchTransport::events`]).
pub struct Events {
    body: Box<dyn Body>,
    parser: EventParser,
    ready: VecDeque<Result<ServerEvent, TransportError>>,
    ended: bool,
}

impl std::fmt::Debug for Events {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Events")
            .field("ended", &self.ended)
            .finish_non_exhaustive()
    }
}

impl Events {
    /// The next event; `None` once the stream ended (the server closed it, or it was cancelled),
    /// an `Offline` error when the connection broke.
    pub async fn next(&mut self) -> Option<Result<ServerEvent, TransportError>> {
        loop {
            if let Some(event) = self.ready.pop_front() {
                return Some(event);
            }
            if self.ended {
                return None;
            }
            match self.body.chunk().await {
                Ok(Some(bytes)) => self.ready.extend(self.parser.feed(&bytes)),
                Ok(None) => self.ended = true,
                Err(e) => {
                    self.ended = true;
                    return Some(Err(TransportError::Offline(e)));
                }
            }
        }
    }

    /// Closes the stream: a stalled one is opened again by the caller (R-3.4.26).
    pub fn cancel(&mut self) {
        self.ended = true;
        self.ready.clear();
        self.body.cancel();
    }
}

/// The files a round changed here, which the session reads again (R-3.10.1): those it pulled,
/// those it merged, and the conflict copies it kept, in path order.
#[must_use]
pub fn touched(report: &SyncReport) -> Vec<VaultPath> {
    let mut paths: BTreeSet<VaultPath> = report.updated.clone();
    for merged in &report.merged {
        paths.insert(merged.path.clone());
        paths.extend(merged.conflict_copy.clone());
    }
    paths.into_iter().collect()
}

/// Why a round failed, as the app's runner reads it (`SyncFailure.code`, `app/src/core/webSync.ts`):
/// `signedOut`, `accessLost`, `offline`, `readOnly`, `quota` (past a quota of the account that
/// owns the vault, R-3.8.21: neither read-only nor access lost, R-3.6.169), `filesDiffer`, or
/// `failed` for anything else.
#[must_use]
pub fn failure_code(e: &SyncError) -> &'static str {
    match e {
        SyncError::Transport(TransportError::Unauthorized) => "signedOut",
        SyncError::Transport(TransportError::Forbidden) => "accessLost",
        SyncError::Transport(t) if t.is_transient() => "offline",
        SyncError::ReadOnly => "readOnly",
        SyncError::Quota => "quota",
        SyncError::Differ(_) => "filesDiffer",
        _ => "failed",
    }
}

/// A vault's sync as the UI reads it (`app/src/core/types.ts` `SyncStatus`, R-3.4.35): the
/// client's `status` on `server`, with what the last good round (`report`, ended at `last_sync`,
/// milliseconds since the epoch) left out, and `waiting` changes for the states the status has
/// no count for.
pub fn view(
    status: &SyncStatus,
    server: &str,
    report: Option<&SyncReport>,
    last_sync: Option<f64>,
    waiting: impl FnOnce() -> usize,
) -> Value {
    let mut shown = match status {
        SyncStatus::Idle | SyncStatus::Syncing => json!({ "state": "syncing" }),
        SyncStatus::Synced { .. } => json!({ "state": "synced" }),
        SyncStatus::Offline { pending } => json!({ "state": "offline", "pending": pending }),
        SyncStatus::SignedOut => {
            json!({ "state": "offline", "pending": waiting(), "reason": "signedOut" })
        }
        SyncStatus::AccessLost => {
            json!({ "state": "offline", "pending": waiting(), "reason": "accessLost" })
        }
        // A round past the vault owner's storage quota is worded as that limit by its code, as
        // the desktop's (R-3.6.169, R-3.8.21), never as a failure retried later.
        SyncStatus::Error { message } if *message == SyncError::Quota.to_string() => {
            json!({ "state": "error", "message": message, "code": "quota" })
        }
        SyncStatus::Error { message } => json!({ "state": "error", "message": message }),
    };
    shown["server"] = json!(server);
    if let Some(r) = report.filter(|r| !r.skipped.is_empty()) {
        shown["skipped"] = json!(r.skipped);
        if !r.too_large.is_empty() {
            shown["tooLarge"] = json!(r.too_large);
        }
    }
    if let Some(at) = last_sync {
        shown["lastSync"] = json!(at);
    }
    shown
}

/// A vault on `server` not syncing because this browser is not signed in to it (any more): its
/// edits wait for the next sign-in (app-sync §Q6, R-3.4.26).
#[must_use]
pub fn signed_out_view(server: &str, waiting: usize) -> Value {
    view(&SyncStatus::SignedOut, server, None, None, || waiting)
}

/// The config an opened server vault starts with: the server's own, else a new one named as the
/// server vault (as `allmend clone` does, R-3.3.63).
async fn server_config(
    transport: &dyn AsyncTransport,
    name: &str,
) -> Result<Vec<u8>, TransportError> {
    let config =
        VaultPath::new(CONFIG_PATH).map_err(|e| TransportError::Protocol(e.to_string()))?;
    let (_, files) = transport.manifest(None).await?;
    match files.get(&wire::VaultPath::from_portable(&config)) {
        Some(hash) => transport.get_blob(&hash).await,
        None => Ok(VaultConfig::new(name, "UTC").to_toml().into_bytes()),
    }
}

/// Opens the server vault `remote` (named `name` on the server) into the empty storage `fs`
/// (§3.2 entry 2, §3.2a rows 2, 3 and 6): its config first, then the first sync, then the remote,
/// so the vault syncs from then on. The client is returned for the runner to keep; with it the
/// report of the first round, `None` when that round failed after reaching the server (the
/// runner finishes it).
///
/// # Errors
/// The server could not be reached or refused before anything was linked; the storage failed.
pub async fn download(
    fs: Arc<dyn Fs>,
    transport: Arc<dyn AsyncTransport>,
    remote: &Remote,
    name: &str,
    options: SyncOptions,
    env: VaultEnv,
) -> Result<(SyncClient, Option<SyncReport>), SyncError> {
    let config = server_config(transport.as_ref(), name).await?;
    let path = VaultPath::new(CONFIG_PATH)
        .map_err(|e| SyncError::Transport(TransportError::Protocol(e.to_string())))?;
    fs.write_atomic(&path, &config)?;
    let vault = Vault::open(fs.clone(), env)?;
    let client = SyncClient::new_async(vault, transport, options);
    let report = match client.link_async().await {
        Ok(report) => Some(report),
        Err(LinkError::Round {
            reached: true,
            error: _,
        }) => None,
        Err(LinkError::Round { error, .. } | LinkError::Unchecked(error)) => return Err(error),
        Err(LinkError::Differ(paths)) => return Err(SyncError::Differ(paths)),
    };
    remote.save(fs.as_ref())?;
    name_as_listed(client.vault(), name)?;
    Ok((client, report))
}

/// The vault's own name as its server vault's (R-3.12.12, R-3.4.34): one implementation in
/// vault-core, shared with the desktop shell.
pub use vault_core::sync::{name_as_listed, name_vault};

/// The `field` of an `unavailable` claim error when the server could not be reached or this
/// browser is signed out of it (the desktop shell's, which the app words "Can't take this while
/// offline").
pub const CLAIM_OFFLINE: &str = "server";

/// The `field` of an `unavailable` claim error when the server did not confirm it otherwise.
pub const CLAIM_UNCONFIRMED: &str = "sync";

/// A claim or release that did not count, in the app's words (R-3.4.30): nothing was written.
fn not_confirmed(e: ConfirmError<ApiError>) -> ApiError {
    let sync = match e {
        ConfirmError::Write(own) => return own,
        ConfirmError::Sync(sync) => sync,
    };
    let reachable = !matches!(sync, SyncError::Transport(TransportError::Unauthorized))
        && !vault_core::sync::is_offline(&sync);
    if reachable {
        return ApiError::unavailable(format!(
            "the server did not confirm it ({sync}); nothing was claimed or released"
        ))
        .with_field(CLAIM_UNCONFIRMED);
    }
    ApiError::unavailable(format!(
        "can't claim while offline ({sync}); nothing was claimed or released"
    ))
    .with_field(CLAIM_OFFLINE)
}

/// Runs the one claim op `op` ("Take this" or "Release claim") of the session's vault through
/// `client` as `actor`, by the member `handle` (the app's person in a vault on a server, §Q7):
/// it counts only once the server committed it (R-3.4.30, R-3.6.70). Each decision is the
/// session's own, made on the server's version of the note; the session is borrowed only for it,
/// never across a wait for the server (app-sync §3.13).
///
/// # Errors
/// The session's refusals (`claim_refused` with who holds the task); `unavailable` with
/// [`CLAIM_OFFLINE`] or [`CLAIM_UNCONFIRMED`] when the server did not commit it.
pub async fn confirm_claim(
    client: &SyncClient,
    session: &RefCell<Session>,
    op: &ApiOp,
    actor: &Actor,
    handle: Option<&str>,
) -> Result<ApplyResult, ApiError> {
    if !matches!(op, ApiOp::ClaimTask { .. } | ApiOp::ReleaseClaim { .. }) {
        return Err(ApiError::invalid("only a claim or a release is confirmed"));
    }
    let busy = || ApiError::unavailable("busy");
    // A task named by its place alone is claimed only while that place, once the server's
    // version is pulled, still holds a task of the title the app showed.
    let place = session.try_borrow().map_err(|_| busy())?.claim_place(op)?;
    let decided = client
        .confirmed_async(&mut || {
            let mut s = session.try_borrow_mut().map_err(|_| busy())?;
            s.refresh()?;
            s.decide_claim_for_server(op, actor, handle, place.as_deref())
        })
        .await
        .map_err(not_confirmed)?;
    decided.map_err(ApiError::claim_refused)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use std::io::{Read as _, Write as _};
    use std::net::TcpStream;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use proptest::prelude::*;
    use test_support::{Seaweed, Server};
    use vault_core::ids::SeededIdGen;
    use vault_core::session::api::TaskAddress;
    use vault_core::sync::{MemoryServer, block_on};
    use vault_core::vault::NewContent;

    use super::*;
    use crate::mirror::MirrorFs;
    use crate::tests::{Storage, drive, seeded_env};

    fn p(s: &str) -> VaultPath {
        VaultPath::new(s).unwrap()
    }

    /// Writes `text` as the vault's Inbox.md, as the app.
    fn put_inbox(vault: &Vault, text: &str) {
        let inbox = p("Inbox.md");
        let current = vault.read(&inbox).unwrap().map(|v| v.hash);
        let text = NewContent::Text(text.into());
        vault
            .write(&inbox, current.as_ref(), &text, &Actor::App)
            .unwrap();
    }

    fn ids(seed: u64) -> Box<dyn IdGen + Send> {
        Box::new(SeededIdGen::new(seed))
    }

    /// A port answering each request with the next of its canned answers, and keeping every
    /// request it was sent.
    #[derive(Default)]
    struct Canned {
        answers: Mutex<VecDeque<Response>>,
        sent: Mutex<Vec<Request>>,
    }

    impl Canned {
        fn with(answers: &[(u16, &str)]) -> Self {
            let canned = Self::default();
            for (status, body) in answers {
                canned.answers.lock().unwrap().push_back(Response {
                    status: *status,
                    body: body.as_bytes().to_vec(),
                });
            }
            canned
        }
    }

    impl Http for Canned {
        fn send(&self, request: Request) -> HttpFuture<'_, Response> {
            self.sent.lock().unwrap().push(request);
            let next = self.answers.lock().unwrap().pop_front();
            Box::pin(std::future::ready(next.ok_or_else(|| "offline".to_owned())))
        }

        fn stream(&self, request: Request) -> HttpFuture<'_, Streamed> {
            let answer = self.answers.lock().unwrap().pop_front();
            self.sent.lock().unwrap().push(request);
            Box::pin(std::future::ready(answer.map_or_else(
                || Err("offline".to_owned()),
                |a| {
                    Ok(Streamed {
                        status: a.status,
                        body: Box::new(Chunks(a.body.chunks(3).map(<[u8]>::to_vec).collect())),
                    })
                },
            )))
        }
    }

    /// A body of the given chunks.
    struct Chunks(VecDeque<Vec<u8>>);

    impl Body for Chunks {
        fn chunk(&mut self) -> HttpFuture<'_, Option<Vec<u8>>> {
            Box::pin(std::future::ready(Ok(self.0.pop_front())))
        }
        fn cancel(&mut self) {
            self.0.clear();
        }
    }

    fn header<'a>(r: &'a Request, name: &str) -> Option<&'a str> {
        r.headers
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.as_str())
    }

    fn trace_of(r: &Request) -> (String, String) {
        let parts: Vec<String> = header(r, "traceparent")
            .unwrap()
            .split('-')
            .map(str::to_owned)
            .collect();
        assert_eq!(
            (parts.len(), parts[0].as_str(), parts[3].as_str()),
            (4, "00", "01")
        );
        (parts[1].clone(), parts[2].clone())
    }

    #[test]
    fn r_3_12_8_every_request_names_the_web_app_and_a_round_is_one_trace() {
        // R-3.8.17, R-3.4.28: every request carries `X-Allmend-Client: web` (a change the cookie
        // signs in is refused without it) and a `traceparent` in the round's trace, each with
        // its own span; the next round is a new trace.
        let http = Canned::with(&[
            (200, r#"{"rev":1}"#),
            (200, r#"{"rev":1}"#),
            (200, r#"{"missing":[]}"#),
        ]);
        let t = FetchTransport::new(http, &"v1".parse().unwrap(), ids(7));
        t.round_starts();
        let first = t.trace_id();
        block_on(t.head()).unwrap();
        block_on(t.head()).unwrap();
        t.round_starts();
        assert_eq!(
            block_on(t.missing_blobs(&[BlobHash::of(b"x")])).unwrap(),
            []
        );
        let sent = t.http().sent.lock().unwrap().clone();
        assert_eq!(
            sent.iter()
                .map(|r| (r.method, r.path.as_str()))
                .collect::<Vec<_>>(),
            [
                ("GET", "/vaults/v1/head"),
                ("GET", "/vaults/v1/head"),
                ("POST", "/vaults/v1/blobs/missing")
            ]
        );
        for r in &sent {
            assert_eq!(header(r, CLIENT_HEADER), Some(CLIENT_VALUE), "{r:?}");
        }
        let traces: Vec<_> = sent.iter().map(trace_of).collect();
        assert_eq!(
            (traces[0].0.as_str(), traces[1].0.as_str()),
            (first.as_str(), first.as_str())
        );
        assert_ne!(traces[0].1, traces[1].1);
        assert_ne!(traces[2].0, first);
        assert_eq!(traces[2].0.len(), 32);
        assert_eq!(header(&sent[2], "content-type"), Some("application/json"));
        assert_eq!(
            sent[2].body.as_deref(),
            Some(format!(r#"{{"hashes":["{}"]}}"#, BlobHash::of(b"x")).as_bytes())
        );
    }

    #[test]
    fn r_3_12_8_answers_map_as_natively() {
        // R-3.4.28, R-3.4.26: 401 is signed out, 403 and 404 access lost, others the server's
        // status and code; a push's 409 and 422 are its outcomes; no answer is offline.
        assert_eq!(error_of(401, b""), TransportError::Unauthorized);
        assert_eq!(error_of(403, b"{}"), TransportError::Forbidden);
        assert_eq!(error_of(404, b""), TransportError::Forbidden);
        // R-3.6.169, R-3.8.21 (regression: the web app said access lost past the storage quota):
        // a 403 `quota_exceeded` keeps its code, as natively.
        assert_eq!(
            error_of(
                403,
                br#"{"code":"quota_exceeded","quota":"storage_per_account"}"#
            ),
            TransportError::Server {
                status: 403,
                code: "quota_exceeded".into()
            }
        );
        assert_eq!(
            error_of(503, br#"{"code":"store_unavailable"}"#),
            TransportError::Server {
                status: 503,
                code: "store_unavailable".into()
            }
        );
        assert_eq!(
            error_of(429, b"not json"),
            TransportError::Server {
                status: 429,
                code: String::new()
            }
        );
        let hash = BlobHash::of(b"x");
        let conflict = format!(
            r#"{{"code":"cas_conflict","conflicts":[{{"path":"a.md","expected":null,"found":"{hash}"}}]}}"#
        );
        let missing = format!(r#"{{"code":"blobs_missing","missing":["{hash}"]}}"#);
        let http = Canned::with(&[
            (201, r#"{"rev":4}"#),
            (409, &conflict),
            (422, &missing),
            (422, r#"{"code":"validation_failed"}"#),
            (409, "<html>proxy</html>"),
            (401, ""),
        ]);
        let t = FetchTransport::new(http, &"v1".parse().unwrap(), ids(1));
        let ops = [Op::Put {
            path: "a.md".parse().unwrap(),
            hash,
            base_hash: None,
        }];
        assert_eq!(
            block_on(t.push(&ops, "c1")).unwrap(),
            PushOutcome::Committed(Rev::new(4).unwrap())
        );
        assert_eq!(
            block_on(t.push(&ops, "c1")).unwrap(),
            PushOutcome::Conflict(vec![OpConflict {
                path: "a.md".parse().unwrap(),
                expected: None,
                found: Some(hash)
            }])
        );
        assert_eq!(
            block_on(t.push(&ops, "c1")).unwrap(),
            PushOutcome::BlobsMissing(vec![hash])
        );
        assert_eq!(
            block_on(t.push(&ops, "c1")),
            Err(TransportError::Server {
                status: 422,
                code: "validation_failed".into()
            })
        );
        assert!(matches!(
            block_on(t.push(&ops, "c1")),
            Err(TransportError::Protocol(_))
        ));
        assert_eq!(
            block_on(t.push(&ops, "c1")),
            Err(TransportError::Unauthorized)
        );
        assert!(matches!(
            block_on(t.head()),
            Err(TransportError::Offline(_))
        ));
        let push = &t.http().sent.lock().unwrap()[0];
        assert_eq!(push.path, "/vaults/v1/changes");
        assert_eq!(
            push.body.as_deref(),
            Some(&wire::push_body(&ops, "c1", &PushedBy::default())[..])
        );
    }

    #[test]
    fn r_3_6_177_a_live_session_s_actor_coauthors_and_session_reach_the_push_body() {
        // R-3.6.177, R-3.9.14: a push stating who wrote it carries the actor, the co-authors and
        // the session in its body, so the server credits a browser session's writes as one.
        let http = Canned::with(&[(201, r#"{"rev":5}"#)]);
        let t = FetchTransport::new(http, &"v1".parse().unwrap(), ids(4));
        let ops = [Op::Put {
            path: "a.md".parse().unwrap(),
            hash: BlobHash::of(b"x"),
            base_hash: None,
        }];
        let by = PushedBy {
            actor: Some("user:ana".parse().unwrap()),
            coauthors: vec!["user:bo".parse().unwrap(), "user:cy".parse().unwrap()],
            session: Some("s-1".into()),
        };
        assert_eq!(
            block_on(t.push_by(&ops, "c1", &by)).unwrap(),
            PushOutcome::Committed(Rev::new(5).unwrap())
        );
        let push = &t.http().sent.lock().unwrap()[0];
        assert_eq!(push.path, "/vaults/v1/changes");
        let body = push.body.as_deref().unwrap();
        assert_eq!(body, &wire::push_body(&ops, "c1", &by)[..]);
        let sent: Value = serde_json::from_slice(body).unwrap();
        assert_eq!(sent["actor"], "user:ana");
        assert_eq!(sent["coauthors"], json!(["user:bo", "user:cy"]));
        assert_eq!(sent["session"], "s-1");
    }

    #[test]
    fn r_3_12_9_the_event_stream_is_read_from_chunks_and_a_refusal_is_its_error() {
        // R-3.9.7: the stream's events from a body read three bytes at a time; a refused stream
        // is its status's error, and no answer is offline.
        let body = ": keep-alive\n\nevent: head\ndata: {\"rev\":3}\n\nevent: rev\r\ndata: {\"rev\":4}\r\n\r\n";
        let http = Canned::with(&[(200, body), (401, "")]);
        let t = FetchTransport::new(http, &"v1".parse().unwrap(), ids(2));
        let mut events = block_on(t.events()).unwrap();
        let mut got = Vec::new();
        while let Some(e) = block_on(events.next()) {
            got.push(e.unwrap());
        }
        assert_eq!(
            got,
            [
                ServerEvent::KeepAlive,
                ServerEvent::Head(Rev::new(3).unwrap()),
                ServerEvent::Rev(Rev::new(4).unwrap())
            ]
        );
        assert_eq!(
            block_on(t.events()).unwrap_err(),
            TransportError::Unauthorized
        );
        assert!(matches!(
            block_on(t.events()),
            Err(TransportError::Offline(_))
        ));
        let sent = t.http().sent.lock().unwrap().clone();
        assert_eq!(sent[0].path, "/vaults/v1/events");
        assert_eq!(header(&sent[0], "accept"), Some("text/event-stream"));
        // The stream is no part of a round: a trace of its own.
        assert_ne!(trace_of(&sent[0]).0, t.trace_id());
        let mut cancelled = block_on(
            FetchTransport::new(Canned::with(&[(200, body)]), &"v1".parse().unwrap(), ids(3))
                .events(),
        )
        .unwrap();
        cancelled.cancel();
        assert_eq!(block_on(cancelled.next()), None);
    }

    /// An event as the server writes it, with `\r\n` line ends when `crlf`.
    fn written(e: &ServerEvent, crlf: bool) -> String {
        let text = match e {
            ServerEvent::Head(r) => format!("event: head\ndata: {{\"rev\":{r}}}\n\n"),
            ServerEvent::Rev(r) => format!("event: rev\ndata: {{\"rev\":{r}}}\n\n"),
            ServerEvent::Resync => "event: resync\ndata: {}\n\n".to_owned(),
            ServerEvent::KeepAlive => ": keep-alive\n\n".to_owned(),
        };
        if crlf {
            text.replace('\n', "\r\n")
        } else {
            text
        }
    }

    fn arb_event() -> impl Strategy<Value = ServerEvent> {
        prop_oneof![
            (1u64..1_000_000).prop_map(|n| ServerEvent::Head(Rev::new(n).unwrap())),
            (1u64..1_000_000).prop_map(|n| ServerEvent::Rev(Rev::new(n).unwrap())),
            Just(ServerEvent::Resync),
            Just(ServerEvent::KeepAlive),
        ]
    }

    proptest! {
        /// R-3.9.7, R-3.12.9: however the body is cut into chunks (inside a line, between `\r`
        /// and `\n`), the parser yields exactly the events written, in order.
        #[test]
        fn r_3_12_9_events_parse_the_same_however_the_body_is_cut(
            events in proptest::collection::vec((arb_event(), any::<bool>()), 0..12),
            cuts in proptest::collection::vec(any::<prop::sample::Index>(), 0..12),
        ) {
            let text: String = events.iter().map(|(e, crlf)| written(e, *crlf)).collect();
            let bytes = text.as_bytes();
            let mut at: Vec<usize> = cuts.iter().map(|i| i.index(bytes.len() + 1)).collect();
            at.push(0);
            at.push(bytes.len());
            at.sort_unstable();
            let mut parser = EventParser::default();
            let mut got = Vec::new();
            for w in at.windows(2) {
                got.extend(parser.feed(&bytes[w[0]..w[1]]).into_iter().map(Result::unwrap));
            }
            let expected: Vec<ServerEvent> = events.iter().map(|(e, _)| *e).collect();
            prop_assert_eq!(got, expected);
        }
    }

    #[test]
    fn r_3_12_9_a_rev_event_with_no_number_is_a_protocol_error() {
        let mut parser = EventParser::default();
        let got = parser.feed(b"event: rev\ndata: nope\n\nevent: resync\n\n");
        assert!(
            matches!(got[0], Err(TransportError::Protocol(_))),
            "{got:?}"
        );
        assert_eq!(got[1], Ok(ServerEvent::Resync));
    }

    #[test]
    fn r_3_6_169_a_round_past_the_quota_fails_with_the_quota_code() {
        // R-3.6.169, R-3.8.21 (regression, task app-sync/43: the binding gave the quota the
        // generic `failed`): a round past the account's storage quota is `quota`, never
        // read-only or access lost, and is not retried; the other refusals keep their codes.
        let forbidden = SyncError::Transport(TransportError::Forbidden);
        let past = SyncError::Transport(TransportError::of_status(403, "quota_exceeded".into()));
        let cases = [
            (
                SyncError::Transport(TransportError::Unauthorized),
                "signedOut",
            ),
            (forbidden, "accessLost"),
            (
                SyncError::Transport(TransportError::Offline("down".into())),
                "offline",
            ),
            (SyncError::ReadOnly, "readOnly"),
            (SyncError::Quota, "quota"),
            (SyncError::Differ(vec!["a.md".into()]), "filesDiffer"),
            (SyncError::Locked, "failed"),
        ];
        for (e, code) in &cases {
            assert_eq!(failure_code(e), *code, "{e:?}");
        }
        assert!(!SyncError::Quota.is_retried());
        // A blob upload's 403 `quota_exceeded`, as the web transport reads it, is the quota: the
        // client's write refusal turns it into [`SyncError::Quota`] (vault-core's tests), and it
        // is not access lost on its way there.
        assert_ne!(failure_code(&past), "accessLost");
        assert!(
            error_of(403, br#"{"code":"quota_exceeded"}"#).is_quota_exceeded(),
            "the web transport keeps the quota's code"
        );
    }

    #[test]
    fn r_3_4_35_the_ui_reads_each_status_as_the_desktop_s() {
        // R-3.4.35, app/src/core/types.ts `SyncStatus`: the same states and fields as the
        // desktop shell's, so one indicator and one popover serve both.
        let server = "https://vault.example.com";
        let report = SyncReport {
            skipped: vec!["big.pdf".into(), "a:b.md".into()],
            too_large: vec!["big.pdf".into()],
            ..SyncReport::default()
        };
        let v = |s: &SyncStatus| view(s, server, Some(&report), Some(1_700_000_000_000.0), || 3);
        assert_eq!(
            v(&SyncStatus::Synced {
                rev: Rev::new(2).unwrap()
            }),
            json!({"state": "synced", "server": server, "skipped": ["big.pdf", "a:b.md"], "tooLarge": ["big.pdf"], "lastSync": 1_700_000_000_000.0})
        );
        assert_eq!(v(&SyncStatus::Idle)["state"], "syncing");
        assert_eq!(v(&SyncStatus::Syncing)["state"], "syncing");
        assert_eq!(v(&SyncStatus::Offline { pending: 5 })["pending"], 5);
        assert_eq!(v(&SyncStatus::Offline { pending: 5 }).get("reason"), None);
        let out = v(&SyncStatus::SignedOut);
        assert_eq!(
            (
                out["state"].clone(),
                out["pending"].clone(),
                out["reason"].clone()
            ),
            (json!("offline"), json!(3), json!("signedOut"))
        );
        assert_eq!(v(&SyncStatus::AccessLost)["reason"], "accessLost");
        let failed = v(&SyncStatus::Error {
            message: "broken".into(),
        });
        assert_eq!(
            (failed["state"].clone(), failed["message"].clone()),
            (json!("error"), json!("broken"))
        );
        assert_eq!(failed.get("code"), None);
        let quota = v(&SyncStatus::Error {
            message: SyncError::Quota.to_string(),
        });
        assert_eq!(
            (quota["state"].clone(), quota["code"].clone()),
            (json!("error"), json!("quota"))
        );
        assert_eq!(
            signed_out_view(server, 2),
            json!({"state": "offline", "pending": 2, "reason": "signedOut", "server": server})
        );
        let none = view(
            &SyncStatus::Synced {
                rev: Rev::new(2).unwrap(),
            },
            server,
            Some(&SyncReport::default()),
            None,
            || 0,
        );
        assert_eq!(none, json!({"state": "synced", "server": server}));
    }

    /// R-3.12.10: what a round changed, its conflict copies included, is read again by the session.
    #[test]
    fn r_3_12_10_the_session_reads_again_what_a_round_changed() {
        let mut report = SyncReport::default();
        report.updated.insert(p("b.md"));
        report.merged.push(vault_core::sync::MergedFile {
            path: p("a.png"),
            conflicts: 0,
            conflict_copy: Some(p("a (conflict 2026-12-22).png")),
            resolutions: Vec::new(),
            dropped_duplicates: Vec::new(),
        });
        assert_eq!(
            touched(&report),
            [p("a (conflict 2026-12-22).png"), p("a.png"), p("b.md")]
        );
    }

    /// A browser vault's sync over the in-memory server: its session in a cell, as the bindings
    /// keep it, and its client on the same vault.
    struct Device {
        session: RefCell<Session>,
        client: SyncClient,
        transport: Arc<vault_core::sync::MemoryTransport>,
    }

    fn device(server: &MemoryServer, name: &str, init: bool, seed: u64) -> Device {
        let fs: Arc<dyn Fs> = Arc::new(MirrorFs::default());
        let config = VaultConfig::new("Shared", "UTC");
        let vault = if init {
            Vault::init(fs, config, &Actor::System, seeded_env(seed)).unwrap()
        } else {
            fs.write_atomic(&p(CONFIG_PATH), config.to_toml().as_bytes())
                .unwrap();
            Vault::open(fs, seeded_env(seed)).unwrap()
        };
        let transport = Arc::new(server.connect(
            format!("user:{name}").parse().unwrap(),
            Some(name.parse().unwrap()),
        ));
        let client = SyncClient::new(
            vault.clone(),
            transport.clone(),
            SyncOptions::new(name.parse().unwrap(), name),
        );
        Device {
            session: RefCell::new(Session::from_vault("v1", vault)),
            client,
            transport,
        }
    }

    fn claim() -> ApiOp {
        ApiOp::ClaimTask {
            task: TaskAddress {
                vault: "v1".into(),
                path: p("Inbox.md"),
                line: 2,
                id: None,
            },
            force: false,
        }
    }

    #[test]
    fn r_3_4_34_an_upload_under_a_name_typed_names_the_vault_so_at_once() {
        // The product owner, 2026-12-26 (Q1 "rename at once"): the vault uploaded from the
        // browser's own storage under "Notes" is named "Notes" on the device that uploaded it,
        // a minimal edit of `name` alone, and its first round takes the name to the server.
        let server = MemoryServer::new();
        let a = device(&server, "a", true, 1);
        let before = a
            .client
            .vault()
            .read(&p(CONFIG_PATH))
            .unwrap()
            .unwrap()
            .content;
        name_vault(a.client.vault(), "Notes").unwrap();
        assert_eq!(a.client.vault().config().name, "Notes");
        let after = a
            .client
            .vault()
            .read(&p(CONFIG_PATH))
            .unwrap()
            .unwrap()
            .content;
        assert_eq!(
            after,
            before.replace("name = \"Shared\"", "name = \"Notes\"")
        );
        // The same name again writes nothing.
        name_vault(a.client.vault(), "Notes").unwrap();
        assert_eq!(
            a.client
                .vault()
                .read(&p(CONFIG_PATH))
                .unwrap()
                .unwrap()
                .content,
            after
        );
        a.client.sync().unwrap();
        // The server's copy carries it: a viewer's download (which renames nothing) reads it.
        let viewer = server.connect("user:v".parse().unwrap(), Some("v".parse().unwrap()));
        viewer.set_role(Some(MemberRole::Viewer));
        let remote = Remote {
            server: "https://sync.example.com".into(),
            vault_id: "v1".into(),
        };
        let opened = download(
            Arc::new(MirrorFs::default()),
            Arc::new(vault_core::sync::Blocking(Arc::new(viewer))),
            &remote,
            "Listed",
            SyncOptions::new("v".parse().unwrap(), "v"),
            seeded_env(2),
        );
        assert_eq!(block_on(opened).unwrap().0.vault().config().name, "Notes");
    }

    #[test]
    fn r_3_12_12_a_vault_opened_from_the_server_is_named_as_the_server_lists_it() {
        // The product owner, 2026-12-26: a vault uploaded from the browser's own storage (its
        // config named "Shared" here, "Vault" there) under another name showed the config's name
        // once opened from the server, not the server's. The download names it as listed, a
        // change synced back to the first device; a viewer, whose change the server refuses,
        // keeps the config as it is.
        let server = MemoryServer::new();
        let a = device(&server, "a", true, 1);
        put_inbox(a.client.vault(), "# Inbox\n- [ ] Book the venue\n");
        a.client.sync().unwrap();
        let remote = Remote {
            server: "https://sync.example.com".into(),
            vault_id: "v1".into(),
        };
        let open = |name: &str, role: Option<MemberRole>, seed: u64| {
            let mirror = Arc::new(MirrorFs::default());
            let transport = server.connect(
                format!("user:{name}").parse().unwrap(),
                Some(name.parse().unwrap()),
            );
            transport.set_role(role);
            let transport = Arc::new(vault_core::sync::Blocking(Arc::new(transport)));
            let options = SyncOptions::new(name.parse().unwrap(), name);
            let opened = download(
                mirror,
                transport,
                &remote,
                "Garden",
                options,
                seeded_env(seed),
            );
            block_on(opened).unwrap().0
        };

        let viewer = open("v", Some(MemberRole::Viewer), 5);
        assert_eq!(viewer.vault().config().name, "Shared");
        let b = open("b", Some(MemberRole::Editor), 6);
        assert_eq!(b.vault().config().name, "Garden");
        let text = b.vault().read(&p(CONFIG_PATH)).unwrap().unwrap().content;
        assert!(text.contains("name = \"Garden\""), "{text}");
        block_on(b.sync_async()).unwrap();
        a.client.sync().unwrap();
        a.client.vault().refresh_config().unwrap();
        assert_eq!(a.client.vault().config().name, "Garden");
    }

    #[test]
    fn r_3_4_30_a_claim_in_the_browser_counts_once_the_server_committed_it() {
        // R-3.4.30, R-3.6.70, app-sync §3.6: the web app's "Take this" is confirmed by the
        // server as the desktop's is: the first device's claim is committed, the second, which
        // pulls it first, is refused with who holds the task; offline, nothing is claimed and
        // the error carries the field the app words "Can't take this while offline".
        let server = MemoryServer::new();
        let a = device(&server, "a", true, 1);
        let inbox = p("Inbox.md");
        let vault = a.session.borrow().vault().clone();
        put_inbox(&vault, "# Inbox\n- [ ] Book the venue\n");
        a.client.sync().unwrap();
        a.session.borrow_mut().refresh().unwrap();
        let b = device(&server, "b", false, 2);
        b.client.sync().unwrap();
        b.session.borrow_mut().refresh().unwrap();

        block_on(confirm_claim(
            &a.client,
            &a.session,
            &claim(),
            &Actor::App,
            Some("ana"),
        ))
        .unwrap();
        let text = vault.read(&inbox).unwrap().unwrap().content;
        assert!(text.contains("ana"), "{text}");
        let lost = block_on(confirm_claim(
            &b.client,
            &b.session,
            &claim(),
            &Actor::App,
            Some("bo"),
        ))
        .unwrap_err();
        assert_eq!(lost.code, "conflict", "{lost:?}");
        assert!(lost.refusal.is_some(), "{lost:?}");

        b.transport.set_online(false);
        let release = ApiOp::ReleaseClaim {
            task: TaskAddress {
                vault: "v1".into(),
                path: inbox.clone(),
                line: 2,
                id: None,
            },
        };
        let off = block_on(confirm_claim(
            &b.client,
            &b.session,
            &release,
            &Actor::App,
            Some("bo"),
        ))
        .unwrap_err();
        assert_eq!((off.code, off.field), ("unavailable", Some(CLAIM_OFFLINE)));
        let other = ApiOp::EnsureId {
            task: TaskAddress {
                vault: "v1".into(),
                path: inbox,
                line: 2,
                id: None,
            },
        };
        let refused = block_on(confirm_claim(
            &a.client,
            &a.session,
            &other,
            &Actor::App,
            None,
        ))
        .unwrap_err();
        assert_eq!(refused.code, "invalid");
    }

    #[test]
    fn r_3_4_30_a_claim_the_server_did_not_confirm_is_worded_apart_from_offline() {
        let busy = not_confirmed(ConfirmError::Sync(SyncError::Busy("Inbox.md".into())));
        assert_eq!(
            (busy.code, busy.field),
            ("unavailable", Some(CLAIM_UNCONFIRMED))
        );
        let out = not_confirmed(ConfirmError::Sync(SyncError::Transport(
            TransportError::Unauthorized,
        )));
        assert_eq!((out.code, out.field), ("unavailable", Some(CLAIM_OFFLINE)));
        let own = not_confirmed(ConfirmError::Write(ApiError::not_found("no task")));
        assert_eq!(own.code, "notFound");
    }

    /// The browser's `fetch` as a test can make it: HTTP/1.0 over a socket to the server, with a
    /// cookie jar of one cookie, as the page keeps the session cookie (R-3.8.17).
    struct Socket {
        addr: String,
        cookie: Mutex<Option<String>>,
        /// Leaves `X-Allmend-Client` out, as a cross-site request would.
        no_client_header: AtomicBool,
    }

    impl Socket {
        fn new(url: &str) -> Self {
            Self {
                addr: url.trim_start_matches("http://").to_owned(),
                cookie: Mutex::new(None),
                no_client_header: AtomicBool::new(false),
            }
        }

        fn open(&self, request: &Request) -> Result<(u16, TcpStream), String> {
            let e = |e: std::io::Error| e.to_string();
            let mut stream = TcpStream::connect(&self.addr).map_err(e)?;
            stream
                .set_read_timeout(Some(Duration::from_secs(60)))
                .map_err(e)?;
            let skip = self.no_client_header.load(Ordering::SeqCst);
            let body = request.body.clone().unwrap_or_default();
            let cookie = self.cookie.lock().unwrap().clone();
            let lines: Vec<String> = request
                .headers
                .iter()
                .filter(|(name, _)| !(skip && *name == CLIENT_HEADER))
                .map(|(name, value)| format!("{name}: {value}"))
                .chain(cookie.map(|c| format!("cookie: {c}")))
                .chain([format!("content-length: {}", body.len())])
                .collect();
            let head = format!(
                "{} {} HTTP/1.0\r\nhost: {}\r\n{}\r\n\r\n",
                request.method,
                request.path,
                self.addr,
                lines.join("\r\n")
            );
            stream.write_all(head.as_bytes()).map_err(e)?;
            stream.write_all(&body).map_err(e)?;
            let mut raw = Vec::new();
            let mut byte = [0u8; 1];
            while !raw.ends_with(b"\r\n\r\n") && stream.read(&mut byte).map_err(e)? == 1 {
                raw.push(byte[0]);
            }
            let text = String::from_utf8_lossy(&raw).into_owned();
            let status = text
                .split_whitespace()
                .nth(1)
                .and_then(|s| s.parse().ok())
                .ok_or(text.clone())?;
            for line in text.lines() {
                let lower = line.to_ascii_lowercase();
                if lower.starts_with("set-cookie:") {
                    let pair = line["set-cookie:".len()..]
                        .trim()
                        .split(';')
                        .next()
                        .unwrap_or("");
                    let kept = pair
                        .split_once('=')
                        .filter(|(_, v)| !v.is_empty())
                        .map(|_| pair.to_owned());
                    *self.cookie.lock().unwrap() = kept;
                }
            }
            Ok((status, stream))
        }

        fn json(&self, method: &'static str, path: &str, body: &Value) -> (u16, Value) {
            let request = Request {
                method,
                path: path.to_owned(),
                headers: vec![
                    (CLIENT_HEADER, CLIENT_VALUE.to_owned()),
                    ("content-type", "application/json".to_owned()),
                ],
                body: Some(body.to_string().into_bytes()),
            };
            let answer = block_on(self.send(request)).unwrap();
            (
                answer.status,
                serde_json::from_slice(&answer.body).unwrap_or(Value::Null),
            )
        }
    }

    impl Http for Socket {
        fn send(&self, request: Request) -> HttpFuture<'_, Response> {
            let answer = self.open(&request).and_then(|(status, mut stream)| {
                let mut body = Vec::new();
                stream.read_to_end(&mut body).map_err(|e| e.to_string())?;
                Ok(Response { status, body })
            });
            Box::pin(std::future::ready(answer))
        }

        fn stream(&self, request: Request) -> HttpFuture<'_, Streamed> {
            let answer = self.open(&request).map(|(status, stream)| Streamed {
                status,
                body: Box::new(SocketBody(Some(stream))) as Box<dyn Body>,
            });
            Box::pin(std::future::ready(answer))
        }
    }

    struct SocketBody(Option<TcpStream>);

    impl Body for SocketBody {
        fn chunk(&mut self) -> HttpFuture<'_, Option<Vec<u8>>> {
            let mut buf = vec![0u8; 4096];
            let read = match &mut self.0 {
                None => Ok(None),
                Some(s) => s
                    .read(&mut buf)
                    .map(|n| (n > 0).then(|| buf[..n].to_vec()))
                    .map_err(|e| e.to_string()),
            };
            Box::pin(std::future::ready(read))
        }
        fn cancel(&mut self) {
            if let Some(s) = self.0.take() {
                let _ = s.shutdown(std::net::Shutdown::Both);
            }
        }
    }

    /// A page signed up and signed in by cookie on the server at `url` (R-3.8.17): no token in
    /// the answer, the session in the cookie; its device, and the login to sign in again with.
    fn signed_in(url: &str) -> (Socket, vault_core::sync::wire::DeviceId, Value) {
        let page = Socket::new(url);
        let account = json!({"email": "ana@example.com", "password": "correct horse battery"});
        assert_eq!(page.json("POST", "/auth/signup", &account).0, 201);
        let mut login = account;
        login["device_name"] = json!("Phone");
        login["session"] = json!("cookie");
        let (status, answer) = page.json("POST", "/auth/login", &login);
        assert_eq!(status, 200, "{answer}");
        assert_eq!(answer.get("token"), None, "{answer}");
        let cookie = page.cookie.lock().unwrap().clone();
        assert!(cookie.is_some_and(|c| c.starts_with("allmend_session=")));
        let device = answer["device"]["id"].as_str().unwrap().parse().unwrap();
        (page, device, login)
    }

    /// R-3.1.82: a round filled the device's member cache from the server's list: the account,
    /// the vault's one member, as its owner, and nothing of the account but that.
    fn assert_members_cached(mirror: &MirrorFs) {
        let cache = mirror
            .read(&p(vault_core::vault::members::MEMBERS_CACHE_PATH))
            .unwrap()
            .unwrap();
        let cache = String::from_utf8(cache).unwrap();
        let read = vault_core::vault::members::read_members(Some(&cache));
        assert!(read.as_of.is_some(), "{cache}");
        let roles: Vec<_> = read.members.iter().map(|m| m.role.as_deref()).collect();
        assert_eq!(roles, [Some("owner")], "{cache}");
        assert!(
            !cache.contains('@') && !cache.contains("user_id"),
            "{cache}"
        );
    }

    #[test]
    fn r_3_12_8_the_web_app_syncs_with_its_server_by_cookie() {
        // E5, R-3.8.17, R-3.12.8 to R-3.12.11: against a real allmend-server on a real store. The
        // page signs in by cookie (no token in the answer), makes a server vault (Upload) and
        // pushes its files from the in-memory mirror; another browser opens the server vault
        // into an empty mirror, whose journal holds every file to flush; the event stream tells
        // the first of the second's push; a change without the web app's header is refused;
        // after logout the cookie no longer signs in.
        let store = Seaweed::start(false);
        let server = Server::start(&store, &format!("web-{}", std::process::id()));
        let (page, device, mut login) = signed_in(&server.url);
        let (status, created) = page.json("POST", "/vaults", &json!({"name": "Shared"}));
        assert_eq!(status, 201, "{created}");
        let vault_id: VaultId = created["vault"]["id"].as_str().unwrap().parse().unwrap();

        // Upload: a vault in a mirror, its first round.
        let transport = Arc::new(FetchTransport::new(page, &vault_id, ids(11)));
        let fs: Arc<dyn Fs> = Arc::new(MirrorFs::default());
        let config = VaultConfig::new("Shared", "UTC");
        let vault = Vault::init(fs, config, &Actor::App, seeded_env(3)).unwrap();
        let inbox = p("Inbox.md");
        put_inbox(&vault, "# Inbox\n- [ ] Book the venue\n");
        let options = SyncOptions::new(device, "Phone");
        let a = SyncClient::new_async(vault.clone(), transport.clone(), options);
        let first = block_on(a.link_async()).unwrap();
        assert!(!first.pushed.is_empty(), "{first:?}");
        assert_eq!(block_on(transport.role()).unwrap(), Some(MemberRole::Owner));

        // Open from server, in another browser signed in as the same account.
        let other = Socket::new(&server.url);
        login["device_name"] = json!("Laptop");
        assert_eq!(other.json("POST", "/auth/login", &login).0, 200);
        let mirror = Arc::new(MirrorFs::default());
        let remote = Remote {
            server: server.url.clone(),
            vault_id: vault_id.to_string(),
        };
        let second = Arc::new(FetchTransport::new(other, &vault_id, ids(12)));
        let laptop = SyncOptions::new("laptop".parse().unwrap(), "Laptop");
        let opened = download(
            mirror.clone(),
            second,
            &remote,
            "Shared",
            laptop,
            seeded_env(4),
        );
        let (b, report) = block_on(opened).unwrap();
        assert!(report.is_some());
        let mut storage = Storage::new();
        drive(&mirror, &mut storage);
        assert_eq!(storage[&inbox], b"# Inbox\n- [ ] Book the venue\n");
        assert!(storage.contains_key(&p(CONFIG_PATH)));
        assert_eq!(Remote::load(mirror.as_ref()).unwrap(), Some(remote));

        // The event stream: the head, then the other browser's push.
        let mut events = block_on(transport.events()).unwrap();
        let head = block_on(events.next()).unwrap().unwrap();
        assert!(matches!(head, ServerEvent::Head(_)), "{head:?}");
        put_inbox(
            b.vault(),
            "# Inbox\n- [ ] Book the venue\n- [ ] Send invites\n",
        );
        let pushed = block_on(b.sync_async()).unwrap();
        let rev = *pushed.pushed.last().unwrap();
        assert_members_cached(&mirror);
        loop {
            match block_on(events.next()).unwrap().unwrap() {
                ServerEvent::KeepAlive => {}
                got => {
                    assert_eq!(got, ServerEvent::Rev(rev));
                    break;
                }
            }
        }
        events.cancel();
        block_on(a.sync_async()).unwrap();
        let now = vault.read(&inbox).unwrap().unwrap().content;
        assert!(now.contains("Send invites"), "{now}");

        // Without the header a change is refused before anything happens.
        let page = transport.http();
        page.no_client_header.store(true, Ordering::SeqCst);
        let missing = format!("/vaults/{vault_id}/blobs/missing");
        let (status, refused) = page.json("POST", &missing, &json!({"hashes": []}));
        assert_eq!(
            (status, refused["code"].as_str()),
            (403, Some("client_header_required")),
            "{refused}"
        );
        page.no_client_header.store(false, Ordering::SeqCst);

        // Logout ends the session: the next round is signed out.
        assert_eq!(page.json("POST", "/auth/logout", &json!({})).0, 204);
        assert_eq!(
            block_on(transport.head()),
            Err(TransportError::Unauthorized)
        );
        assert_eq!(
            block_on(a.sync_async()).unwrap_err(),
            SyncError::Transport(TransportError::Unauthorized)
        );
        assert_eq!(a.status(), SyncStatus::SignedOut);
        server.assert_no_error_lines();
    }
}
