// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sync API (docs/spec/04-sync.md "Protocol", docs/SPEC.md 3.9). Device and agent tokens;
//! viewers (and viewer agent tokens) read, editors write.

use std::convert::Infallible;
use std::future::Future;
use std::time::Duration;

use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::{Stream, StreamExt as _};
use serde::Deserialize;
use tracing::Instrument as _;
use tracing_opentelemetry::OpenTelemetrySpanExt as _;
use vault_store::{BlobHash, Op, Rev};

use super::extract::{Json, Path, Query, RawBody, SyncCaller};
use super::{ApiError, AppState};
use crate::authz::Action;
use crate::telemetry::TraceId;

/// The most hashes one missing-blobs query takes.
pub const MAX_HASHES: usize = 1000;
/// The largest push or missing-blobs body (1000 hashes fit; clients keep pushes within it).
pub const PUSH_BODY_LIMIT: usize = vault_core::sync::wire::MAX_PUSH_BODY_BYTES;
/// The most ops one change takes.
pub use crate::sync::MAX_OPS;
/// The most changes one pull returns.
pub const MAX_LIMIT: usize = 1000;
/// Changes returned when no limit is given.
pub const DEFAULT_LIMIT: usize = 100;

fn parse_hash(raw: &str) -> Result<BlobHash, ApiError> {
    raw.parse().map_err(|_| ApiError::Validation {
        field: "hash",
        detail: "64 lowercase hex characters (SHA-256)",
    })
}

/// `PUT /vaults/{vault_id}/blobs/{hash}` (body: the content) → 204. Idempotent; the content
/// must hash to `hash` (editor+).
pub(super) async fn put_blob(
    State(state): State<AppState>,
    caller: SyncCaller,
    Path((_, hash)): Path<(String, String)>,
    RawBody(body): RawBody,
) -> Result<StatusCode, ApiError> {
    let grant = caller.authorize(Action::Write)?;
    let hash = parse_hash(&hash)?;
    // Uniquely owned after extraction, so this takes the buffer without copying it.
    state
        .sync()
        .put_blob(
            &grant,
            &hash,
            Vec::from(body),
            state.quotas().storage_per_account,
        )
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct HashesRequest {
    hashes: Vec<String>,
}

/// `POST /vaults/{vault_id}/blobs/missing` `{hashes}` → `{missing}`: which of them still need
/// uploading (editor+).
pub(super) async fn missing_blobs(
    State(state): State<AppState>,
    caller: SyncCaller,
    Json(body): Json<HashesRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let grant = caller.authorize(Action::Write)?;
    if body.hashes.len() > MAX_HASHES {
        return Err(ApiError::Validation {
            field: "hashes",
            detail: "at most 1000 hashes",
        });
    }
    let hashes = body
        .hashes
        .iter()
        .map(|h| parse_hash(h))
        .collect::<Result<Vec<_>, _>>()?;
    let missing = state.sync().missing_blobs(&grant, &hashes).await?;
    let missing: Vec<String> = missing.iter().map(ToString::to_string).collect();
    Ok(axum::Json(serde_json::json!({ "missing": missing })))
}

/// `GET /vaults/{vault_id}/blobs/{hash}` → the content (`application/octet-stream`), streamed
/// through `allmend-server` (viewer+).
pub(super) async fn get_blob(
    State(state): State<AppState>,
    caller: SyncCaller,
    Path((_, hash)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let grant = caller.authorize(Action::Read)?;
    let hash = parse_hash(&hash)?;
    // On read a mismatch is corruption in the store, not the caller's mistake.
    let failed = |e: crate::sync::SyncError| match e {
        crate::sync::SyncError::Store(vault_store::StoreError::BlobHashMismatch { .. }) => {
            ApiError::Internal(e.to_string())
        }
        e => e.into(),
    };
    let (size, mut chunks) = state
        .sync()
        .blob_stream(&grant, &hash)
        .await
        .map_err(failed)?;
    // The first chunk is read before answering, so a blob that fails at once (corrupted small
    // content, a store failure) still gets an error status. A failure later in the stream can
    // only cut the response short; it is logged here, once (E9).
    let first = match chunks.next().await {
        Some(Err(e)) => return Err(failed(e.into())),
        first => first,
    };
    let span = tracing::Span::current();
    let rest = chunks.map(move |chunk| {
        chunk.map_err(|e| {
            span.in_scope(|| tracing::error!(error = %e, "streaming a blob failed"));
            std::io::Error::other(e)
        })
    });
    let body =
        futures_util::stream::iter(first.map(|c| c.map_err(std::io::Error::other))).chain(rest);
    let mut response = axum::body::Body::from_stream(body).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(size));
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=31536000, immutable"),
    );
    if let Ok(etag) = HeaderValue::from_str(&format!("\"{hash}\"")) {
        headers.insert(header::ETAG, etag);
    }
    Ok(response)
}

/// `GET /vaults/{vault_id}/head` → `{rev}` (viewer+).
pub(super) async fn head(
    State(state): State<AppState>,
    caller: SyncCaller,
) -> Result<impl IntoResponse, ApiError> {
    let rev = state.sync().head(&caller.authorize(Action::Read)?).await?;
    Ok(axum::Json(serde_json::json!({ "rev": rev.get() })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RevQuery {
    #[serde(default)]
    rev: Option<u64>,
}

fn rev(n: u64, field: &'static str) -> Result<Rev, ApiError> {
    Rev::new(n).map_err(|_| ApiError::Validation {
        field,
        detail: "a revision number",
    })
}

/// `GET /vaults/{vault_id}/manifest?rev=` → `{rev, files: {path: hash}}` at `rev` or the head
/// (viewer+).
pub(super) async fn manifest(
    State(state): State<AppState>,
    caller: SyncCaller,
    Query(query): Query<RevQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let grant = caller.authorize(Action::Read)?;
    let at = query.rev.map(|n| rev(n, "rev")).transpose()?;
    let (at, manifest) = state.sync().manifest(&grant, at).await?;
    Ok(axum::Json(
        serde_json::json!({ "rev": at.get(), "files": manifest }),
    ))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ChangesQuery {
    #[serde(default)]
    since: u64,
    #[serde(default)]
    limit: Option<usize>,
}

/// `GET /vaults/{vault_id}/changes?since=&limit=` → `{changes, head}`: up to `limit` (default
/// 100, at most 1000) changes after `since` (viewer+).
pub(super) async fn changes(
    State(state): State<AppState>,
    caller: SyncCaller,
    Query(query): Query<ChangesQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let grant = caller.authorize(Action::Read)?;
    let limit = query.limit.unwrap_or(DEFAULT_LIMIT);
    if !(1..=MAX_LIMIT).contains(&limit) {
        return Err(ApiError::Validation {
            field: "limit",
            detail: "1 to 1000",
        });
    }
    let (changes, head) = state
        .sync()
        .changes(&grant, rev(query.since, "since")?, limit)
        .await?;
    Ok(axum::Json(
        serde_json::json!({ "changes": changes, "head": head.get() }),
    ))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PushRequest {
    /// Read strictly: an op field the server does not know is refused (decision
    /// 2026-11-27-sync-ops-tolerate-unknown-fields-when-read-pushes-stay-stric).
    #[serde(deserialize_with = "vault_core::sync::wire::strict_ops")]
    ops: Vec<Op>,
    /// The client's id for this change, kept across its retries (R-3.9.13).
    #[serde(default)]
    client_change_id: Option<String>,
    /// The actor the change is recorded under, when not the caller's own: an agent the device
    /// vouches for (R-3.9.14).
    #[serde(default)]
    actor: Option<vault_store::Actor>,
    /// For a live co-editing session's write: everyone else whose typing went into it,
    /// members of the vault (R-3.6.177); for a device's merge, the held agent whose text it
    /// carries (R-3.9.14).
    #[serde(default)]
    coauthors: Vec<vault_store::Actor>,
    /// For a live co-editing session's write: the session's id (R-3.6.177).
    #[serde(default)]
    session: Option<String>,
}

/// The longest client change id.
pub const CLIENT_CHANGE_ID_MAX: usize = 128;

/// Whether a client change id is acceptable: 1 to 128 of `A-Z a-z 0-9 . _ : -`.
#[must_use]
pub fn valid_client_change_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= CLIENT_CHANGE_ID_MAX
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".:_-".contains(&b))
}

/// `POST /vaults/{vault_id}/changes` `{ops, client_change_id?, actor?, coauthors?, session?}` →
/// 201 `{rev, replayed: false}` once the revision's log object is written; 409 `cas_conflict`
/// with `conflicts` when base hashes do not match the head; 422 `blobs_missing` with `missing`
/// (editor+); 422 `validation_failed` on `actor` for an actor the caller may not state
/// (R-3.9.14), and on `coauthors` or `session` for co-authors who are not people and members
/// of the vault, on an agent's change, or without a session of the allowed form (R-3.6.177);
/// a device's push may also name an agent whose text it merged (R-3.9.14, R-3.4.36).
pub(super) async fn push(
    State(state): State<AppState>,
    caller: SyncCaller,
    Json(body): Json<PushRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let grant = caller.authorize(Action::Write)?;
    // One limit, one refusal at both ends (R-3.9.3,
    // docs/decisions/2026-11-27-push-op-count-refusal.md).
    if !(1..=MAX_OPS).contains(&body.ops.len()) {
        return Err(ApiError::Validation {
            field: "ops",
            detail: "1 to 1000 ops",
        });
    }
    if body
        .client_change_id
        .as_deref()
        .is_some_and(|id| !valid_client_change_id(id))
    {
        return Err(ApiError::Validation {
            field: "client_change_id",
            detail: "1 to 128 of A-Z, a-z, 0-9, '.', '_', ':' and '-'",
        });
    }
    // A device vouches for its agents; nobody writes as another person or device (R-3.9.14).
    let actor =
        vault_core::sync::pushed_actor(&caller.actor, caller.device.as_ref(), body.actor.as_ref())
            .map_err(|e| ApiError::Validation {
                field: "actor",
                detail: e.detail(),
            })?;
    // A live session's co-authors are people of this vault, never of another (R-3.6.177); a
    // held agent named beside a device's merge is accepted as a vouched-for actor is, only
    // from a caller on a device (R-3.9.14, R-3.4.36).
    let (coauthors, session) = vault_core::sync::pushed_coauthors(
        &actor,
        &body.coauthors,
        body.session.as_deref(),
        caller.device.is_some(),
    )
    .map_err(coauthor_refusal)?;
    let users: Vec<crate::ids::UserId> = coauthors
        .iter()
        .filter(|c| c.kind() != vault_store::ActorKind::Agent)
        .map(|c| crate::ids::UserId::parse(c.id()))
        .collect::<Option<_>>()
        .ok_or(vault_core::sync::CoauthorRefusal::NotAMember)
        .map_err(coauthor_refusal)?;
    if !state.db().all_members(&grant, &users).await? {
        return Err(coauthor_refusal(
            vault_core::sync::CoauthorRefusal::NotAMember,
        ));
    }
    let by = crate::sync::Author {
        actor,
        device: caller.device.clone(),
        coauthors,
        session,
    };
    let pushed = state
        .sync()
        .push_by(&grant, by, body.ops, body.client_change_id, state.now())
        .await?;
    // A retry of a push committed before answers 200 with the original revision.
    let status = if pushed.replayed {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    Ok((
        status,
        axum::Json(serde_json::json!({ "rev": pushed.rev.get(), "replayed": pushed.replayed })),
    ))
}

/// A push's co-authors or session refused (422 `validation_failed`, R-3.6.177).
fn coauthor_refusal(refusal: vault_core::sync::CoauthorRefusal) -> ApiError {
    ApiError::Validation {
        field: refusal.field(),
        detail: refusal.detail(),
    }
}

/// When a stream first re-checks its caller's access: somewhere in the second half of the
/// interval (`jitter` in `[0, 1)` picks where), so streams opened in the same moment (every
/// client reconnecting after a restart) don't all ask the database in the same instant, every
/// interval. Never later than `recheck`, so a stream is still re-checked at least that often.
fn first_recheck(recheck: Duration, jitter: f64) -> Duration {
    recheck
        .mul_f64(0.5 + 0.5 * jitter.clamp(0.0, 1.0))
        .min(recheck)
}

/// A live event stream's participant (R-3.9.15): the stream also hears who has which note open
/// and the relay of the notes this participant has open; when it closes, the participant's
/// presence ends with it (R-3.9.17).
pub(super) struct LiveStream {
    sync: std::sync::Arc<crate::sync::Sync>,
    grant: crate::authz::Grant,
    participant: String,
    /// The person who opened it (`user:<id>`): it hears only the relay of its own participant.
    actor: String,
}

/// What a live stream says of the vault's live announcements.
trait LiveRender {
    /// The data of a `presence` event: every presence in the vault.
    fn presence(&self) -> String;
    /// What it says of a live announcement, if anything.
    fn render(&self, announcement: &crate::sync::Announcement) -> Option<Event>;
}

impl LiveRender for LiveStream {
    fn presence(&self) -> String {
        let open = self.sync.presence(&self.grant);
        serde_json::json!({ "open": open }).to_string()
    }

    /// Nothing for a relay of another note or from itself; presence is [`event_stream`]'s.
    fn render(&self, announcement: &crate::sync::Announcement) -> Option<Event> {
        match announcement {
            crate::sync::Announcement::Relay(relayed) => (relayed.from != self.participant
                && self.sync.hears_relay(
                    self.grant.vault_id(),
                    &self.participant,
                    &self.actor,
                    &relayed.note,
                ))
            .then(|| {
                Event::default()
                    .event("relay")
                    .data(serde_json::json!(relayed.as_ref()).to_string())
            }),
            _ => None,
        }
    }
}

impl Drop for LiveStream {
    fn drop(&mut self) {
        self.sync
            .live_stream_closed(self.grant.vault_id(), &self.participant, &self.actor);
    }
}

/// A live stream's side of [`event_stream`]: what it says, and the vault's live channel.
type Live<L> = (
    L,
    tokio::sync::broadcast::Receiver<crate::sync::Announcement>,
);

/// [`Live`] with the data of the last `presence` the stream said.
type Said<L> = (
    L,
    tokio::sync::broadcast::Receiver<crate::sync::Announcement>,
    String,
);

/// The next live announcement, or never on a stream that is not live.
async fn next_live<L>(
    live: &mut Option<Said<L>>,
) -> Result<crate::sync::Announcement, tokio::sync::broadcast::error::RecvError> {
    match live {
        Some((_, rx, _)) => rx.recv().await,
        None => std::future::pending().await,
    }
}

/// A `presence` event with `data`.
fn presence_event(data: &str) -> Event {
    Event::default().event("presence").data(data)
}

/// The `presence` a live stream says now, remembered as the last it said.
fn say_presence<L: LiveRender>(live: &mut Option<Said<L>>) -> Option<Event> {
    let (l, _, said) = live.as_mut()?;
    *said = l.presence();
    Some(presence_event(said))
}

/// The events after `first`: `rev` for each revision, `resync` when some were missed (the
/// channel overflowed), ending when the server shuts down or when `still_allowed`, asked first
/// after `first_check` and then every `recheck`, says the caller lost access (R-3.9.7). A live
/// stream (`live`) also says who is there (`presence`) after `first`, again whenever that
/// changes, never twice the same in a row (a stream that fell behind handles several changes'
/// signals after all of them landed), and `relay` from the vault's live channel (R-3.9.15,
/// R-3.9.16); after any `resync` (relays may have been lost too) a fresh `presence`. Others
/// never do.
fn event_stream<R, F, L>(
    first: Vec<Event>,
    receiver: tokio::sync::broadcast::Receiver<crate::sync::Announcement>,
    closing: tokio::sync::watch::Receiver<bool>,
    (first_check, recheck): (Duration, Duration),
    still_allowed: R,
    live: Option<Live<L>>,
) -> impl Stream<Item = Result<Event, Infallible>>
where
    R: FnMut() -> F,
    F: Future<Output = bool>,
    L: LiveRender,
{
    use tokio::sync::broadcast::error::RecvError;
    let mut ticker = tokio::time::interval_at(tokio::time::Instant::now() + first_check, recheck);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut first: std::collections::VecDeque<Event> = first.into();
    let mut live: Option<Said<L>> = live.map(|(l, rx)| (l, rx, String::new()));
    first.extend(say_presence(&mut live));
    futures_util::stream::unfold(
        (first, receiver, closing, ticker, still_allowed, live),
        |(mut first, mut rx, mut closing, mut ticker, mut still_allowed, mut live)| async move {
            if let Some(event) = first.pop_front() {
                return Some((Ok(event), (first, rx, closing, ticker, still_allowed, live)));
            }
            loop {
                if *closing.borrow() {
                    return None;
                }
                let resync = || Event::default().event("resync").data("{}");
                let event = tokio::select! {
                    got = rx.recv() => match got {
                        Ok(crate::sync::Announcement::Rev(rev)) => Event::default().event("rev").data(format!("{{\"rev\":{}}}", rev.get())),
                        // Missed some (this stream fell behind, or the relay lost other replicas'
                        // announcements): the client pulls anyway; announce a resync.
                        Ok(crate::sync::Announcement::Resync) | Err(RecvError::Lagged(_)) => {
                            first.extend(say_presence(&mut live));
                            resync()
                        }
                        Ok(_) => continue,
                        Err(RecvError::Closed) => return None,
                    },
                    got = next_live(&mut live) => match got {
                        Ok(crate::sync::Announcement::Presence) => {
                            let Some((l, _, said)) = live.as_mut() else { continue };
                            let now = l.presence();
                            if now == *said {
                                continue;
                            }
                            *said = now;
                            presence_event(said)
                        }
                        Ok(announcement) => match live.as_ref().and_then(|(l, _, _)| l.render(&announcement)) {
                            Some(event) => event,
                            None => continue,
                        },
                        // Relays or presence missed: the client restarts its session's sync
                        // (R-3.9.16), and hears who is there now.
                        Err(RecvError::Lagged(_)) => {
                            first.extend(say_presence(&mut live));
                            resync()
                        }
                        Err(RecvError::Closed) => return None,
                    },
                    _ = closing.changed() => return None,
                    _ = ticker.tick() => {
                        if still_allowed().await {
                            continue;
                        }
                        return None;
                    }
                };
                return Some((Ok(event), (first, rx, closing, ticker, still_allowed, live)));
            }
        },
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct EventsQuery {
    /// The participant a live stream is for (R-3.9.15).
    #[serde(default)]
    live: Option<String>,
}

/// `GET /vaults/{vault_id}/events` → a server-sent event stream: `head` with the current head on
/// connect, then `rev` for every revision this server commits (viewer+). Clients pull on each.
/// The caller's access is checked again every `[sync] events_recheck_secs`; the stream ends once
/// it is gone (R-3.9.7).
pub(super) async fn events(
    State(state): State<AppState>,
    caller: SyncCaller,
    Query(query): Query<EventsQuery>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    let grant = caller.authorize(Action::Read)?;
    // A live stream is a person's (R-3.9.15): agents never join a session.
    let asked = match query.live {
        Some(participant) => {
            let actor = super::live::person(&caller)?;
            super::live::participant_in("live", &participant)?;
            Some((participant, actor, state.sync().subscribe_live(&grant)?))
        }
        None => None,
    };
    let receiver = state.sync().subscribe(&grant)?;
    let head = state.sync().head(&grant).await?;
    let closing = state.sync().closing();
    let first = vec![
        Event::default()
            .event("head")
            .data(format!("{{\"rev\":{}}}", head.get())),
    ];
    let live = match asked {
        Some((participant, actor, live_receiver)) => {
            // Only the participant's own person hears its relay and keeps its presence (R-3.9.16,
            // R-3.9.17).
            state
                .sync()
                .live_stream_opened(grant.vault_id(), &participant, &actor)
                .map_err(|_| ApiError::Validation {
                    field: "live",
                    detail: "another person's participant",
                })?;
            let stream = LiveStream {
                sync: std::sync::Arc::clone(&state.inner.sync),
                grant,
                participant,
                actor,
            };
            Some((stream, live_receiver))
        }
        None => None,
    };
    let recheck = state.inner.events_recheck;
    // The stream is polled after this handler returns, outside the request's span. Each
    // re-check runs in a short span of its own that carries the request's trace id (so its log
    // lines do, E9) and follows from the request, which closes when this handler returns: a
    // stream that lives for hours never holds the request span (and its duration) open.
    let trace_id = crate::telemetry::current_trace_id().unwrap_or_else(TraceId::random);
    let request = tracing::Span::current();
    let (request_id, request_cx) = (request.id(), request.context());
    drop(request);
    let still_allowed = move || {
        let (state, caller) = (state.clone(), caller.clone());
        let span = tracing::info_span!(
            parent: None,
            "events_recheck",
            trace_id = %trace_id,
        );
        let _ = span.set_parent(request_cx.clone());
        span.follows_from(request_id.clone());
        async move {
            match caller.still_allowed(&state, Action::Read).await {
                Ok(allowed) => allowed,
                Err(e) => {
                    // Without the database the access cannot be confirmed: end the stream; the
                    // client reconnects and is checked afresh.
                    tracing::error!(error = %e, "event stream: access re-check failed");
                    false
                }
            }
        }
        .instrument(span)
    };
    let jitter: f64 = rand::RngExt::random_range(&mut rand::rng(), 0.0..1.0);
    let checks = (first_recheck(recheck, jitter), recheck);
    let stream = event_stream(first, receiver, closing, checks, still_allowed, live);
    Ok(Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod event_tests {
    use super::*;

    fn rev(n: u64) -> vault_store::Rev {
        vault_store::Rev::new(n).unwrap()
    }

    const HOUR: Duration = Duration::from_secs(3600);

    async fn allowed() -> bool {
        true
    }

    /// A stream that is not live, opening with `head`, never re-checking within the test.
    fn plain_stream(
        rx: tokio::sync::broadcast::Receiver<crate::sync::Announcement>,
        closing: tokio::sync::watch::Receiver<bool>,
    ) -> impl Stream<Item = Result<Event, Infallible>> {
        event_stream(
            vec![Event::default().event("head")],
            rx,
            closing,
            (HOUR, HOUR),
            allowed,
            None::<Live<FakeLive>>,
        )
    }

    /// Every relay, as `relay` with its data; nothing else.
    fn relay_data(announcement: &crate::sync::Announcement) -> Option<Event> {
        match announcement {
            crate::sync::Announcement::Relay(r) => {
                Some(Event::default().event("relay").data(r.data.clone()))
            }
            _ => None,
        }
    }

    /// A live stream's renderer that says `presence` with a count of how often it was asked, and
    /// every relay.
    struct FakeLive(std::sync::Arc<std::sync::atomic::AtomicU32>);

    impl LiveRender for FakeLive {
        fn presence(&self) -> String {
            let n = self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            format!("{n}")
        }
        fn render(&self, announcement: &crate::sync::Announcement) -> Option<Event> {
            relay_data(announcement)
        }
    }

    fn relayed(data: &str) -> crate::sync::Announcement {
        crate::sync::Announcement::Relay(std::sync::Arc::new(crate::sync::Relayed {
            note: "a.md".to_owned(),
            from: "participant-one-1".to_owned(),
            data: data.to_owned(),
        }))
    }

    // R-3.9.16 (resync on a live stream, assumed 2026-12-22): a live stream whose reader fell
    // behind its live channel hears `resync`, so its client restarts its session's sync, then
    // who is there now; the revisions' channel is not touched by live traffic.
    #[tokio::test]
    async fn a_live_stream_that_falls_behind_hears_resync_then_presence() {
        let (_tx, rx) = tokio::sync::broadcast::channel(64);
        let (live_tx, live_rx) = tokio::sync::broadcast::channel(4);
        let (_close, closing) = tokio::sync::watch::channel(false);
        for n in 0..10 {
            live_tx.send(relayed(&format!("r{n}"))).unwrap();
        }
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let mut stream = std::pin::pin!(event_stream(
            vec![Event::default().event("head")],
            rx,
            closing,
            (HOUR, HOUR),
            allowed,
            Some((FakeLive(std::sync::Arc::clone(&asked)), live_rx)),
        ));
        // The stream's own presence on connect (the handler's before it moved here), then the
        // resync and a fresh presence.
        assert!(text(stream.next().await.unwrap()).contains("head"));
        assert!(text(stream.next().await.unwrap()).contains("presence"));
        assert!(text(stream.next().await.unwrap()).contains("resync"));
        let presence = text(stream.next().await.unwrap());
        assert!(presence.contains("presence"), "{presence}");
        // Then the relays still in the channel, in order.
        let next = text(stream.next().await.unwrap());
        assert!(next.contains("relay") && next.contains("r6"), "{next}");
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    // The same after a `resync` on the revisions' channel (another replica's announcements
    // lost, R-3.9.7): a live stream hears who is there now after it; a plain one never does.
    #[tokio::test]
    async fn a_live_stream_hears_presence_after_any_resync() {
        let (tx, rx) = tokio::sync::broadcast::channel(64);
        let (_live_tx, live_rx) = tokio::sync::broadcast::channel(4);
        let (_close, closing) = tokio::sync::watch::channel(false);
        tx.send(crate::sync::Announcement::Resync).unwrap();
        tx.send(crate::sync::Announcement::Rev(rev(3))).unwrap();
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let mut stream = std::pin::pin!(event_stream(
            Vec::new(),
            rx,
            closing,
            (HOUR, HOUR),
            allowed,
            Some((FakeLive(asked), live_rx)),
        ));
        // The presence on connect, then the resync and who is there now.
        assert!(text(stream.next().await.unwrap()).contains("presence"));
        assert!(text(stream.next().await.unwrap()).contains("resync"));
        assert!(text(stream.next().await.unwrap()).contains("presence"));
        assert!(text(stream.next().await.unwrap()).contains("rev"));
    }

    /// A live stream whose vault's presence is always `open`.
    struct SameLive;

    impl LiveRender for SameLive {
        fn presence(&self) -> String {
            "open".to_owned()
        }
        fn render(&self, announcement: &crate::sync::Announcement) -> Option<Event> {
            relay_data(announcement)
        }
    }

    // R-3.9.15: a stream hears of a change in who is there, never the same twice in a row. A
    // stream that fell behind handles several changes' signals after they all landed: it says
    // the presence once (seen 2026-12-23 as a stray event under load).
    #[tokio::test]
    async fn r_3_9_15_a_stream_never_says_the_same_presence_twice() {
        let (_tx, rx) = tokio::sync::broadcast::channel(64);
        let (live_tx, live_rx) = tokio::sync::broadcast::channel(64);
        let (_close, closing) = tokio::sync::watch::channel(false);
        for _ in 0..3 {
            live_tx.send(crate::sync::Announcement::Presence).unwrap();
        }
        live_tx.send(relayed("after")).unwrap();
        let mut stream = std::pin::pin!(event_stream(
            Vec::new(),
            rx,
            closing,
            (HOUR, HOUR),
            allowed,
            Some((SameLive, live_rx)),
        ));
        assert!(text(stream.next().await.unwrap()).contains("presence"));
        let next = text(stream.next().await.unwrap());
        assert!(next.contains("relay") && next.contains("after"), "{next}");
    }

    /// What the client reads of an event.
    fn text(e: Result<Event, Infallible>) -> String {
        let Ok(e) = e;
        format!("{e:?}")
    }

    #[tokio::test]
    async fn r_3_9_7_a_listener_that_falls_behind_hears_resync() {
        let (tx, rx) = tokio::sync::broadcast::channel(64);
        let (_close, closing) = tokio::sync::watch::channel(false);
        for n in 1..=100 {
            tx.send(crate::sync::Announcement::Rev(rev(n))).unwrap();
        }
        let mut stream = std::pin::pin!(plain_stream(rx, closing));
        assert!(text(stream.next().await.unwrap()).contains("head"));
        assert!(text(stream.next().await.unwrap()).contains("resync"));
        // Then the revisions still in the channel, in order.
        assert!(text(stream.next().await.unwrap()).contains("rev"));
    }

    // R-3.9.15: a stream that is not live never hears presence or relays, which clients before
    // live co-editing would take for a resync.
    #[tokio::test]
    async fn r_3_9_15_only_live_streams_hear_live_announcements() {
        let (tx, rx) = tokio::sync::broadcast::channel(64);
        let (_close, closing) = tokio::sync::watch::channel(false);
        tx.send(crate::sync::Announcement::Presence).unwrap();
        tx.send(crate::sync::Announcement::Relay(std::sync::Arc::new(
            crate::sync::Relayed {
                note: "a.md".to_owned(),
                from: "participant-one-1".to_owned(),
                data: "AA==".to_owned(),
            },
        )))
        .unwrap();
        tx.send(crate::sync::Announcement::Rev(rev(7))).unwrap();
        let mut stream = std::pin::pin!(plain_stream(rx, closing));
        assert!(text(stream.next().await.unwrap()).contains("head"));
        let next = text(stream.next().await.unwrap());
        assert!(next.contains("rev"), "{next}");
        assert!(
            !next.contains("presence") && !next.contains("relay"),
            "{next}"
        );
    }

    #[tokio::test]
    async fn r_3_9_7_streams_end_when_the_server_shuts_down() {
        let (_tx, rx) = tokio::sync::broadcast::channel::<crate::sync::Announcement>(64);
        let (close, closing) = tokio::sync::watch::channel(false);
        let mut stream = Box::pin(event_stream(
            vec![Event::default().event("head")],
            rx,
            closing,
            (HOUR, HOUR),
            allowed,
            None::<Live<FakeLive>>,
        ));
        assert!(text(stream.next().await.unwrap()).contains("head"));
        let waiting = tokio::spawn(async move { stream.next().await.is_none() });
        tokio::task::yield_now().await;
        close.send_replace(true);
        let ended = tokio::time::timeout(Duration::from_secs(5), waiting)
            .await
            .unwrap()
            .unwrap();
        assert!(
            ended,
            "the stream ends instead of waiting for the next revision"
        );
    }

    proptest::proptest! {
        /// R-3.9.7: the first re-check falls in the second half of the interval, never later
        /// than the interval, and spreads with the jitter.
        #[test]
        fn the_first_recheck_is_spread_within_the_interval(
            secs in 1u64..100_000,
            jitter in 0.0f64..1.0,
            other in 0.0f64..1.0,
        ) {
            let recheck = Duration::from_secs(secs);
            let first = first_recheck(recheck, jitter);
            proptest::prop_assert!(first <= recheck);
            proptest::prop_assert!(first >= recheck / 2);
            if jitter < other {
                proptest::prop_assert!(first <= first_recheck(recheck, other));
            }
        }
    }

    #[test]
    fn the_first_recheck_covers_the_second_half() {
        let recheck = Duration::from_secs(60);
        assert_eq!(first_recheck(recheck, 0.0), Duration::from_secs(30));
        assert_eq!(first_recheck(recheck, 0.5), Duration::from_secs(45));
        assert_eq!(first_recheck(recheck, 1.0), recheck);
        assert_eq!(first_recheck(recheck, 7.0), recheck);
    }

    // R-3.9.7: the stream asks again every interval whether the caller may still read, keeps
    // going while it may, and ends once it may not, even with no revision to announce.
    #[tokio::test]
    async fn r_3_9_7_streams_end_once_the_caller_loses_access() {
        let (tx, rx) = tokio::sync::broadcast::channel::<crate::sync::Announcement>(64);
        let (_close, closing) = tokio::sync::watch::channel(false);
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let counter = std::sync::Arc::clone(&asked);
        // Allowed at the first two checks, refused from the third.
        let still_allowed = move || {
            let n = counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            async move { n < 2 }
        };
        let mut stream = Box::pin(event_stream(
            vec![Event::default().event("head")],
            rx,
            closing,
            (Duration::from_millis(50), Duration::from_millis(50)),
            still_allowed,
            None::<Live<FakeLive>>,
        ));
        assert!(text(stream.next().await.unwrap()).contains("head"));
        tx.send(crate::sync::Announcement::Rev(rev(1))).unwrap();
        assert!(text(stream.next().await.unwrap()).contains("rev"));
        let started = tokio::time::Instant::now();
        assert!(stream.next().await.is_none(), "the stream ends");
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 3);
        assert!(started.elapsed() >= Duration::from_millis(100));
    }
}
