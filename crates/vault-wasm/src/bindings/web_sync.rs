// SPDX-License-Identifier: AGPL-3.0-or-later
//! The web app's sync, bound to `fetch` (R-3.12.8 to R-3.12.12; docs/proposals/app-sync.md
//! §3.13): the JavaScript port (`SyncHttpLike`, `js/src/http.ts`) behind [`crate::sync::Http`],
//! and the `WebVault` calls the app's runner makes. Everything they decide is in
//! [`crate::sync`], tested natively; this file only crosses the boundary.
//!
//! A round runs on the vault's mirror beside the client's queue: it borrows the session only to
//! read again what it changed, never across a wait for the server, so the app's reads and writes
//! go on meanwhile. Rounds of one vault in several tabs take turns under a Web Lock the app holds
//! around each (R-3.12.11).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use js_sys::{Object, Promise, Reflect, Uint8Array};
use serde::Serialize;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::future_to_promise;

use vault_core::session::api::Op;
use vault_core::session::{ApiError, Session};
use vault_core::sync::wire::{DeviceId, VaultId};
use vault_core::sync::{
    AsyncTransport, LinkError, Remote, ServerEvent, SyncClient, SyncError, SyncOptions, SyncReport,
    waiting_changes,
};
use vault_core::vault::{OsIdGen, is_local};

use super::{APP, JsStorage, State, WebVault, err, from_js, to_js, web_env};
use crate::mirror::MirrorFs;
use crate::sync::{
    Body, Events, FetchTransport, Http, HttpFuture, Request, Response, Streamed, confirm_claim,
    download, failure_code, signed_out_view, touched, view,
};

#[wasm_bindgen(typescript_custom_section)]
const SYNC_TS: &'static str = r#"
/** How the web app reaches the server that serves it: see js/src/http.ts (`fetchHttp`). */
export interface SyncHttpLike {
  send(method: string, path: string, headers: Record<string, string>, body: Uint8Array | null): Promise<{ status: number; body: Uint8Array }>;
  stream(method: string, path: string, headers: Record<string, string>): Promise<{ status: number; body: SyncBodyLike }>;
}
/** A body read as it arrives. */
export interface SyncBodyLike {
  read(): Promise<Uint8Array | null>;
  cancel(): void;
}
/** What `syncRound` resolves to. */
export interface SyncRound {
  /** The vault's sync as the UI reads it (`SyncStatus`). */
  status: unknown;
  /** The notes and files the round changed here, which the session has read again. */
  changed: string[];
  /** Why the round failed; null when it did not. */
  error: SyncFailure | null;
  /** The round's trace id on the server. */
  trace: string;
}
/** A failed round: `signedOut`, `accessLost`, `offline`, `readOnly`, `quota` (past a quota of the account that owns the vault), `filesDiffer` (with `paths`), `failed`. */
export interface SyncFailure {
  code: string;
  message: string;
  /** Whether waiting and trying again may help. */
  retry: boolean;
  /** A link's round: whether it reached the server, so the vault is linked. */
  reached: boolean;
  paths: string[];
}
/** An announcement on the event stream. */
export interface SyncEvent {
  kind: "head" | "rev" | "resync" | "keepAlive";
  rev: number | null;
}
"#;

#[wasm_bindgen]
extern "C" {
    /// The port to `fetch` (`SyncHttpLike`).
    #[wasm_bindgen(typescript_type = "SyncHttpLike")]
    #[derive(Clone)]
    pub type JsHttp;

    #[wasm_bindgen(method, catch, js_name = send)]
    async fn send_js(
        this: &JsHttp,
        method: &str,
        path: &str,
        headers: Object,
        body: JsValue,
    ) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(method, catch, js_name = stream)]
    async fn stream_js(
        this: &JsHttp,
        method: &str,
        path: &str,
        headers: Object,
    ) -> Result<JsValue, JsValue>;

    /// A body read as it arrives (`SyncBodyLike`).
    #[wasm_bindgen(typescript_type = "SyncBodyLike")]
    pub type JsBody;

    #[wasm_bindgen(method, catch, js_name = read)]
    async fn read_js(this: &JsBody) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(method, js_name = cancel)]
    fn cancel_js(this: &JsBody);
}

/// What went wrong with a call that got no answer, as its message.
fn message(e: &JsValue) -> String {
    e.dyn_ref::<js_sys::Error>()
        .map(|x| String::from(x.message()))
        .or_else(|| e.as_string())
        .unwrap_or_else(|| "the server could not be reached".to_owned())
}

fn headers_of(request: &Request) -> Object {
    let headers = Object::new();
    for (name, value) in &request.headers {
        // Setting a property on a plain object cannot fail.
        let _ = Reflect::set(
            &headers,
            &JsValue::from_str(name),
            &JsValue::from_str(value),
        );
    }
    headers
}

fn field(answer: &JsValue, name: &str) -> JsValue {
    Reflect::get(answer, &JsValue::from_str(name)).unwrap_or(JsValue::UNDEFINED)
}

fn status_of(answer: &JsValue) -> Result<u16, String> {
    let status = field(answer, "status")
        .as_f64()
        .ok_or_else(|| "an answer without a status".to_owned())?;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    // HTTP statuses are 100 to 599
    Ok(status as u16)
}

/// [`JsHttp`] as the transport's port.
pub struct JsPort(JsHttp);

impl Http for JsPort {
    fn send(&self, request: Request) -> HttpFuture<'_, Response> {
        Box::pin(async move {
            let body = request
                .body
                .as_deref()
                .map_or(JsValue::NULL, |b| Uint8Array::from(b).into());
            let answer = self
                .0
                .send_js(request.method, &request.path, headers_of(&request), body)
                .await
                .map_err(|e| message(&e))?;
            let body = field(&answer, "body")
                .dyn_ref::<Uint8Array>()
                .map_or_else(Vec::new, Uint8Array::to_vec);
            Ok(Response {
                status: status_of(&answer)?,
                body,
            })
        })
    }

    fn stream(&self, request: Request) -> HttpFuture<'_, Streamed> {
        Box::pin(async move {
            let answer = self
                .0
                .stream_js(request.method, &request.path, headers_of(&request))
                .await
                .map_err(|e| message(&e))?;
            Ok(Streamed {
                status: status_of(&answer)?,
                body: Box::new(JsBodyPort(field(&answer, "body").unchecked_into())),
            })
        })
    }
}

struct JsBodyPort(JsBody);

impl Body for JsBodyPort {
    fn chunk(&mut self) -> HttpFuture<'_, Option<Vec<u8>>> {
        Box::pin(async move {
            let read = self.0.read_js().await.map_err(|e| message(&e))?;
            Ok(read.dyn_ref::<Uint8Array>().map(Uint8Array::to_vec))
        })
    }

    fn cancel(&mut self) {
        self.0.cancel_js();
    }
}

/// A vault's sync while it runs: its client, the transport it runs on, and its last good round.
pub struct Syncing {
    client: SyncClient,
    transport: Arc<FetchTransport<JsPort>>,
    server: String,
    report: RefCell<Option<SyncReport>>,
    last: Cell<Option<f64>>,
}

impl Syncing {
    fn new(
        vault: vault_core::vault::Vault,
        http: JsHttp,
        remote: &Remote,
        device: &str,
        label: &str,
    ) -> Result<Self, JsValue> {
        let transport = Arc::new(transport(http, &remote.vault_id)?);
        let client = SyncClient::new_async(
            vault,
            transport.clone(),
            SyncOptions::new(device_id(device)?, label),
        );
        Ok(Self {
            client,
            transport,
            server: remote.server.clone(),
            report: RefCell::new(None),
            last: Cell::new(None),
        })
    }

    fn view(&self) -> serde_json::Value {
        view(
            &self.client.status(),
            &self.server,
            self.report.borrow().as_ref(),
            self.last.get(),
            || self.client.waiting().unwrap_or(0),
        )
    }
}

fn transport(http: JsHttp, vault_id: &str) -> Result<FetchTransport<JsPort>, JsValue> {
    let vault: VaultId = vault_id
        .parse()
        .map_err(|e: vault_core::sync::wire::ParseError| err(&ApiError::invalid(e.to_string())))?;
    let ids = OsIdGen::new().map_err(|e| err(&ApiError::internal(e.to_string())))?;
    Ok(FetchTransport::new(JsPort(http), &vault, Box::new(ids)))
}

fn device_id(device: &str) -> Result<DeviceId, JsValue> {
    device
        .parse()
        .map_err(|e: vault_core::sync::wire::ParseError| err(&ApiError::invalid(e.to_string())))
}

fn busy() -> JsValue {
    err(&ApiError::unavailable("busy"))
}

/// Why a round failed, for the app's runner (`SyncFailure`).
#[derive(Serialize)]
struct Failure {
    code: &'static str,
    message: String,
    retry: bool,
    reached: bool,
    paths: Vec<String>,
}

impl Failure {
    fn of(e: &SyncError, reached: bool) -> Self {
        let code = failure_code(e);
        let paths = match e {
            SyncError::Differ(p) => p.clone(),
            _ => Vec::new(),
        };
        Self {
            code,
            message: e.to_string(),
            retry: e.is_retried(),
            reached,
            paths,
        }
    }
}

/// What `syncRound` resolves to (`SyncRound`).
#[derive(Serialize)]
struct Round {
    status: serde_json::Value,
    changed: Vec<String>,
    error: Option<Failure>,
    trace: String,
}

fn now_ms() -> f64 {
    js_sys::Date::now()
}

/// An announcement as the app reads it (`SyncEvent`).
#[derive(Serialize)]
struct Announced {
    kind: &'static str,
    rev: Option<u64>,
}

/// The event stream of a vault (R-3.9.7) while open. Cancelled through the port
/// (`fetchHttp`'s `cancelStreams`), which ends a pending `next` with `null`.
#[wasm_bindgen]
pub struct WebEvents {
    /// Taken out while a `next` waits, so no borrow is held across the wait.
    events: Rc<RefCell<Option<Events>>>,
}

#[wasm_bindgen]
impl WebEvents {
    /// The next announcement (`SyncEvent`), `null` once the stream ended; rejects with
    /// `{code: "offline"}` when the connection broke.
    #[wasm_bindgen(unchecked_return_type = "Promise<SyncEvent | null>")]
    pub fn next(&self) -> Promise {
        let events = self.events.clone();
        future_to_promise(async move {
            // One `next` at a time: the app's runner awaits each before asking again.
            let mut stream = events.borrow_mut().take().ok_or_else(busy)?;
            let next = stream.next().await;
            *events.borrow_mut() = Some(stream);
            let announced = match next {
                None => return Ok(JsValue::NULL),
                Some(Err(e)) => {
                    return Err(err(
                        &ApiError::unavailable(e.to_string()).with_field("offline")
                    ));
                }
                Some(Ok(ServerEvent::Head(r))) => Announced {
                    kind: "head",
                    rev: Some(r.get()),
                },
                Some(Ok(ServerEvent::Rev(r))) => Announced {
                    kind: "rev",
                    rev: Some(r.get()),
                },
                Some(Ok(ServerEvent::Resync)) => Announced {
                    kind: "resync",
                    rev: None,
                },
                Some(Ok(ServerEvent::KeepAlive)) => Announced {
                    kind: "keepAlive",
                    rev: None,
                },
            };
            to_js(&announced)
        })
    }
}

/// `openFromServer`: Open from server (§3.2 entry 2, §3.2a rows 2, 3 and 6): downloads the server
/// vault `vaultId` (named `name` there) of the server `server` that serves the app into `storage`,
/// which holds nothing, through `http`, as the device `device` named `label`; then opens it as
/// `id`, its sync started and every file written to the storage. Resolves to a `WebVault`;
/// rejects with `{code, message}` when the server could not be reached or refused, nothing kept.
#[wasm_bindgen(js_name = openFromServer)]
#[allow(clippy::too_many_arguments)] // the vault, its storage, the server vault and the device
#[allow(clippy::needless_pass_by_value)] // wasm-bindgen passes strings by value
pub fn open_from_server(
    id: String,
    storage: JsStorage,
    http: JsHttp,
    server: String,
    vault_id: String,
    name: String,
    device: String,
    label: String,
) -> Promise {
    future_to_promise(async move {
        let remote = Remote {
            server,
            vault_id: vault_id.clone(),
        };
        let mirror = Arc::new(MirrorFs::default());
        let transport = Arc::new(transport(http, &vault_id)?);
        let options = SyncOptions::new(device_id(&device)?, label);
        let (client, report) = download(
            mirror.clone(),
            transport.clone() as Arc<dyn AsyncTransport>,
            &remote,
            &name,
            options,
            web_env()?,
        )
        .await
        .map_err(|e| round_error(&e))?;
        let session = Session::from_vault(&id, client.vault().clone());
        let vault = WebVault::over(mirror, session, storage, std::collections::BTreeMap::new());
        let syncing = Syncing {
            client,
            transport,
            server: remote.server,
            // Only a first round that ended well counts as the last sync (`lastSync`).
            last: Cell::new(report.as_ref().map(|_| now_ms())),
            report: RefCell::new(report),
        };
        *vault.state.sync.borrow_mut() = Some(Rc::new(syncing));
        super::flush(&vault.state).await?;
        Ok(JsValue::from(vault))
    })
}

/// A round's error as a rejection the app reads (`{code, message}`, the code a `SyncFailure`'s).
fn round_error(e: &SyncError) -> JsValue {
    let failure = Failure::of(e, false);
    let rejected = err(&ApiError::unavailable(failure.message.clone()));
    // Setting a property on a plain error object cannot fail.
    let _ = Reflect::set(
        &rejected,
        &JsValue::from_str("sync"),
        &JsValue::from_str(failure.code),
    );
    rejected
}

impl WebVault {
    fn syncing(&self) -> Result<Rc<Syncing>, JsValue> {
        self.state
            .sync
            .borrow()
            .clone()
            .ok_or_else(|| err(&ApiError::unavailable("the vault's sync is not running")))
    }
}

/// Reads again the files `report` changed here, in the session: its index and the notes the UI
/// shows follow the round (R-3.10.1). The non-local ones the session holds differently now.
fn take_in(state: &State, report: &SyncReport) -> Result<Vec<String>, JsValue> {
    let paths = touched(report);
    let mut session = state.session.try_borrow_mut().map_err(|_| busy())?;
    let (changed, read) = session.changed_files(&paths);
    read.map_err(|e| err(&e))?;
    Ok(changed
        .iter()
        .map(|p| p.as_str().to_owned())
        .filter(|p| !is_local(p))
        .collect())
}

#[wasm_bindgen]
impl WebVault {
    /// `syncRemote`: the vault's server and its id there (`{server, vault_id}`), or `null` for a
    /// vault on this device only (R-3.3.62).
    #[wasm_bindgen(js_name = syncRemote)]
    pub fn sync_remote(&self) -> Result<JsValue, JsValue> {
        let remote = Remote::load(self.state.mirror.as_ref())
            .map_err(|e| err(&ApiError::io(e.to_string())))?;
        to_js(&remote)
    }

    /// `syncSetRemote`: links the vault to the server vault `vaultId` on `server` from now on.
    /// With `fresh`, any sync state it still holds goes first (an Upload's new server vault must
    /// never be rounded with another's bases, R-3.4.34). With `name` (an Upload under a name
    /// typed), the vault is named so too (`name_vault`; the product owner, 2026-12-26). Call
    /// `flush` afterwards.
    #[wasm_bindgen(js_name = syncSetRemote)]
    pub fn sync_set_remote(
        &self,
        server: String,
        vault_id: String,
        fresh: bool,
        name: Option<String>,
    ) -> Result<(), JsValue> {
        let fs = self.state.mirror.as_ref();
        if fresh {
            vault_core::sync::disconnect(fs).map_err(|e| err(&ApiError::io(e.to_string())))?;
        }
        Remote { server, vault_id }
            .save(fs)
            .map_err(|e| err(&e.into()))?;
        if let Some(name) = name {
            let vault = self
                .state
                .session
                .try_borrow()
                .map_err(|_| busy())?
                .vault()
                .clone();
            crate::sync::name_vault(&vault, name.trim())
                .map_err(|e| err(&ApiError::io(e.to_string())))?;
        }
        Ok(())
    }

    /// `syncDisconnect`: stops the vault's sync, and removes its remote and sync state; every
    /// file stays and the server vault is untouched (§3.2). Call `flush` afterwards.
    #[wasm_bindgen(js_name = syncDisconnect)]
    pub fn sync_disconnect(&self) -> Result<(), JsValue> {
        self.state.sync.borrow_mut().take();
        vault_core::sync::disconnect(self.state.mirror.as_ref())
            .map_err(|e| err(&ApiError::io(e.to_string())))
    }

    /// `syncStart`: makes the vault's client for the server vault `vaultId` on `server` through
    /// `http`, as the device `device` (the session's device id) named `label`. Its rounds then
    /// run with `syncRound`.
    #[wasm_bindgen(js_name = syncStart)]
    #[allow(clippy::needless_pass_by_value)] // wasm-bindgen passes strings by value
    pub fn sync_start(
        &self,
        http: JsHttp,
        server: String,
        vault_id: String,
        device: &str,
        label: &str,
    ) -> Result<(), JsValue> {
        let vault = self
            .state
            .session
            .try_borrow()
            .map_err(|_| busy())?
            .vault()
            .clone();
        let remote = Remote { server, vault_id };
        let syncing = Syncing::new(vault, http, &remote, device, label)?;
        *self.state.sync.borrow_mut() = Some(Rc::new(syncing));
        Ok(())
    }

    /// `syncStop`: the vault's sync stops; its files and waiting edits stay.
    #[wasm_bindgen(js_name = syncStop)]
    pub fn sync_stop(&self) {
        self.state.sync.borrow_mut().take();
    }

    /// `syncRound`: one round (R-3.4.23 to R-3.4.26), or with `link` the first one of a link
    /// (R-3.4.34), on the mirror; then the session reads again what it changed. Resolves to a
    /// `SyncRound`, also when the round failed (its `error`); call `flush` afterwards.
    #[wasm_bindgen(js_name = syncRound, unchecked_return_type = "Promise<SyncRound>")]
    pub fn sync_round(&self, link: bool) -> Promise {
        let state = self.state.clone();
        let syncing = self.syncing();
        future_to_promise(async move {
            let syncing = syncing?;
            let outcome = if link {
                syncing.client.link_async().await.map_err(|e| match e {
                    LinkError::Differ(paths) => (SyncError::Differ(paths), false),
                    LinkError::Unchecked(e) => (e, false),
                    LinkError::Round { error, reached } => (error, reached),
                })
            } else {
                syncing.client.sync_async().await.map_err(|e| (e, false))
            };
            let (changed, error) = match outcome {
                Ok(report) => {
                    let changed = take_in(&state, &report)?;
                    syncing.last.set(Some(now_ms()));
                    *syncing.report.borrow_mut() = Some(report);
                    (changed, None)
                }
                Err((e, reached)) => (Vec::new(), Some(Failure::of(&e, reached))),
            };
            to_js(&Round {
                status: syncing.view(),
                changed,
                error,
                trace: syncing.transport.trace_id(),
            })
        })
    }

    /// `syncStatus`: the vault's sync as the UI reads it (`SyncStatus`); with no sync running,
    /// signed out on its server with the edits that wait, or `local` for a vault on this device
    /// only (R-3.4.35).
    #[wasm_bindgen(js_name = syncStatus)]
    pub fn sync_status(&self) -> Result<JsValue, JsValue> {
        if let Some(syncing) = self.state.sync.borrow().as_ref() {
            return to_js(&syncing.view());
        }
        let session = self.state.session.try_borrow().map_err(|_| busy())?;
        let shown = match Remote::load(self.state.mirror.as_ref()) {
            Ok(Some(remote)) => {
                let waiting = waiting_changes(session.vault()).unwrap_or(0);
                signed_out_view(&remote.server, waiting)
            }
            Ok(None) => serde_json::json!({ "state": "local" }),
            Err(e) => {
                serde_json::json!({ "state": "error", "message": e.to_string(), "code": "remote" })
            }
        };
        to_js(&shown)
    }

    /// `syncEvents`: the vault's event stream (R-3.9.7). Resolves to a `WebEvents`; rejects as a
    /// round's error does when it cannot be opened.
    #[wasm_bindgen(js_name = syncEvents)]
    pub fn sync_events(&self) -> Promise {
        let syncing = self.syncing();
        future_to_promise(async move {
            let syncing = syncing?;
            let events = syncing
                .transport
                .events()
                .await
                .map_err(|e| round_error(&SyncError::Transport(e)))?;
            Ok(WebEvents {
                events: Rc::new(RefCell::new(Some(events))),
            }
            .into())
        })
    }

    /// `syncClaim`: "Take this" or "Release claim" (the one op `op`) through the server, by the
    /// member `handle` (R-3.4.30, R-3.6.70): resolves to the `ApplyResult` once the server
    /// committed it; call `flush` afterwards. Rejects with the session's refusal, or `unavailable`
    /// with field `server` (offline, signed out) or `sync` (not confirmed).
    #[wasm_bindgen(js_name = syncClaim)]
    #[allow(clippy::needless_pass_by_value)] // wasm-bindgen passes an optional string by value
    pub fn sync_claim(&self, op: JsValue, handle: Option<String>) -> Promise {
        let state = self.state.clone();
        let syncing = self.syncing();
        future_to_promise(async move {
            let op: Op = from_js(op)?;
            let Ok(syncing) = syncing else {
                return Err(err(&ApiError::unavailable(
                    "can't claim while offline: this browser is not signed in to the vault's server",
                )
                .with_field(crate::sync::CLAIM_OFFLINE)));
            };
            let done = confirm_claim(
                &syncing.client,
                &state.session,
                &op,
                &APP,
                handle.as_deref(),
            )
            .await
            .map_err(|e| err(&e))?;
            to_js(&done)
        })
    }

    /// `syncWaiting`: how many local changes wait to be pushed (R-3.4.22).
    #[wasm_bindgen(js_name = syncWaiting)]
    pub fn sync_waiting(&self) -> Result<u32, JsValue> {
        let n = if let Some(syncing) = self.state.sync.borrow().as_ref() {
            syncing.client.waiting()
        } else {
            let session = self.state.session.try_borrow().map_err(|_| busy())?;
            waiting_changes(session.vault())
        }
        .map_err(|e| err(&ApiError::io(e.to_string())))?;
        Ok(u32::try_from(n).unwrap_or(u32::MAX))
    }
}
