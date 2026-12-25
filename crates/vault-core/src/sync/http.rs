// SPDX-License-Identifier: AGPL-3.0-or-later
//! The HTTP transport to `allmend-server`'s sync API (R-3.4.28; endpoints in `docs/SPEC.md` 3.9):
//! blocking `reqwest` with rustls, a device or agent token as `Authorization: Bearer`, and a W3C
//! `traceparent` on every request: one trace per round, so the server's spans and logs of a round
//! share its trace id (R-3.4.28; docs/proposals/app-sync.md §3.12).

use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use reqwest::StatusCode;
use reqwest::blocking::{Client, RequestBuilder, Response};
use serde::Deserialize;

use super::sse::{SseLine, SseReader};
use super::state::MemberRole;
use super::transport::{
    ChangesPage, EventStream, ListedMember, MembersAnswer, PushOutcome, ServerEvent, SyncTransport,
    TransportError,
};
use super::wire::{Actor, BlobHash, Change, Manifest, Op, OpConflict, Rev, VaultId, VaultPath};

/// How long one request may wait for its answer, and then for each read of its body.
const TIMEOUT: Duration = Duration::from_secs(60);

/// How long the event stream may stay silent: twice the server's keep-alive interval (15 s).
/// A stream that hears neither an event nor a keep-alive for this long has stalled unnoticed
/// (a proxy, a network change) and ends, so the runner opens it again (R-3.4.26).
pub const EVENT_SILENCE: Duration = Duration::from_secs(30);

/// `allmend-server`'s sync API for one vault and one token.
#[derive(Clone)]
pub struct HttpTransport {
    client: Client,
    stream_client: Client,
    base: String,
    token: String,
    /// The trace of the round in progress (32 lowercase hex digits), shared by the clones.
    trace: Arc<Mutex<String>>,
}

/// `bytes` random bytes as lowercase hex, never all zeros (W3C Trace Context forbids an all-zero
/// trace or parent id). Without the OS's randomness, a counter and the clock stand in: the ids
/// only have to tell rounds apart.
fn random_id(bytes: usize) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let mut raw = vec![0u8; bytes];
    if getrandom::fill(&mut raw).is_err() || raw.iter().all(|b| *b == 0) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let seed = (now ^ u128::from(COUNTER.fetch_add(1, Ordering::Relaxed))) | 1;
        for (i, b) in raw.iter_mut().enumerate() {
            *b = seed.to_le_bytes()[i % 16];
        }
    }
    hex::encode(raw)
}

/// A new trace id: 32 lowercase hex digits, not all zeros.
#[must_use]
pub fn new_trace_id() -> String {
    random_id(16)
}

/// The `traceparent` header of a request in trace `trace`: version 00, a new parent (span) id,
/// sampled (W3C Trace Context).
#[must_use]
pub fn traceparent(trace: &str) -> String {
    format!("00-{trace}-{}-01", random_id(8))
}

impl std::fmt::Debug for HttpTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The token stays out of logs (E7).
        f.debug_struct("HttpTransport")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

#[derive(Deserialize)]
struct RevBody {
    rev: u64,
}

#[derive(Deserialize)]
struct ChangesBody {
    changes: Vec<Change>,
    head: u64,
}

#[derive(Deserialize)]
struct ManifestBody {
    rev: u64,
    files: Manifest,
}

/// `GET /vaults/{id}`: `{vault: {role, …}}`; only the role is read.
#[derive(Deserialize)]
struct VaultBody {
    vault: VaultRole,
}

#[derive(Deserialize)]
struct VaultRole {
    role: String,
}

#[derive(Deserialize)]
struct MissingBody {
    missing: Vec<BlobHash>,
}

#[derive(Deserialize)]
struct ConflictEntry {
    path: VaultPath,
    expected: Option<BlobHash>,
    found: Option<BlobHash>,
}

#[derive(Deserialize, Default)]
struct ErrorBody {
    #[serde(default)]
    code: String,
    #[serde(default)]
    conflicts: Vec<ConflictEntry>,
    #[serde(default)]
    missing: Vec<BlobHash>,
}

/// A blocking client whose `timeout` bounds each wait on its own: for the answer's headers,
/// then for each read of the body. In reqwest's blocking client the client's timeout is that,
/// not a deadline for the whole request, which a request's own `timeout` would be (it ends a
/// healthy event stream after that long, R-3.4.26).
fn client(timeout: Duration) -> Result<Client, TransportError> {
    Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(timeout)
        .build()
        .map_err(|e| TransportError::Protocol(e.to_string()))
}

fn offline(e: &reqwest::Error) -> TransportError {
    TransportError::Offline(e.to_string())
}

fn rev(n: u64) -> Result<Rev, TransportError> {
    Rev::new(n).map_err(|e| TransportError::Protocol(e.to_string()))
}

impl HttpTransport {
    /// The sync API of vault `vault` on the server at `server_url` (`https://vault.example.com`),
    /// with a device or agent `token`.
    ///
    /// # Errors
    /// The HTTP client cannot be built (no TLS roots).
    pub fn new(server_url: &str, vault: &VaultId, token: &str) -> Result<Self, TransportError> {
        Ok(Self::with_clients(
            server_url,
            vault,
            token,
            client(TIMEOUT)?,
            client(EVENT_SILENCE)?,
        ))
    }

    /// [`HttpTransport::new`] through clients the caller built: the desktop app's check the
    /// server's certificate its own way (R-3.4.33). `client`'s timeout should bound each wait of
    /// a request ([`TIMEOUT`]: 60 s), `stream_client`'s each read of the event stream
    /// ([`EVENT_SILENCE`]).
    #[must_use]
    pub fn with_clients(
        server_url: &str,
        vault: &VaultId,
        token: &str,
        client: Client,
        stream_client: Client,
    ) -> Self {
        Self {
            client,
            stream_client,
            base: format!("{}/vaults/{vault}", server_url.trim_end_matches('/')),
            token: token.to_owned(),
            trace: Arc::new(Mutex::new(new_trace_id())),
        }
    }

    /// The same server vault with another `token` (a local agent's own, R-3.4.36): its requests
    /// go through the same clients (no new connection pool or TLS setup per push) and in the same
    /// round's trace, so a round is one trace whoever's token a request carries (R-3.4.28) and
    /// the trace id logged with a failed round finds the agent's requests too.
    #[must_use]
    pub fn with_token(&self, token: &str) -> Self {
        Self {
            token: token.to_owned(),
            ..self.clone()
        }
    }

    /// The trace id of the round in progress, or of the last one: what the shell logs with a
    /// round that failed (docs/proposals/app-sync.md §3.12).
    #[must_use]
    pub fn trace_id(&self) -> String {
        self.trace
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The same transport with a stream that ends after `silence` without a byte.
    #[cfg(test)]
    fn with_event_silence(mut self, silence: Duration) -> Self {
        self.stream_client = client(silence).unwrap_or(self.stream_client);
        self
    }

    /// The request with the token and a `traceparent` in the round's trace.
    fn auth(&self, request: RequestBuilder) -> RequestBuilder {
        self.auth_in(request, &self.trace_id())
    }

    fn auth_in(&self, request: RequestBuilder, trace: &str) -> RequestBuilder {
        request
            .bearer_auth(&self.token)
            .header("traceparent", traceparent(trace))
    }

    fn send(&self, request: RequestBuilder) -> Result<Response, TransportError> {
        send_authed(self.auth(request))
    }

    fn json<T: for<'de> Deserialize<'de>>(
        &self,
        request: RequestBuilder,
    ) -> Result<T, TransportError> {
        self.send(request)?
            .json()
            .map_err(|e| TransportError::Protocol(e.to_string()))
    }
}

/// Sends a request that carries its token and trace already.
fn send_authed(request: RequestBuilder) -> Result<Response, TransportError> {
    let response = request.send().map_err(|e| offline(&e))?;
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    Err(error_of(status, response))
}

/// A refusal as the client tells them apart ([`TransportError::of_status`]); the body is read
/// only where its code can matter.
fn error_of(status: StatusCode, response: Response) -> TransportError {
    let code = match status {
        StatusCode::UNAUTHORIZED | StatusCode::NOT_FOUND => String::new(),
        _ => response.json::<ErrorBody>().unwrap_or_default().code,
    };
    TransportError::of_status(status.as_u16(), code)
}

impl SyncTransport for HttpTransport {
    fn head(&self) -> Result<Rev, TransportError> {
        let body: RevBody = self.json(self.client.get(format!("{}/head", self.base)))?;
        rev(body.rev)
    }

    fn changes(&self, since: Rev, limit: usize) -> Result<ChangesPage, TransportError> {
        let url = format!("{}/changes?since={since}&limit={limit}", self.base);
        let body: ChangesBody = self.json(self.client.get(url))?;
        Ok(ChangesPage {
            changes: body.changes,
            head: rev(body.head)?,
        })
    }

    fn manifest(&self, at: Option<Rev>) -> Result<(Rev, Manifest), TransportError> {
        let url = match at {
            Some(r) => format!("{}/manifest?rev={r}", self.base),
            None => format!("{}/manifest", self.base),
        };
        let body: ManifestBody = self.json(self.client.get(url))?;
        Ok((rev(body.rev)?, body.files))
    }

    fn get_blob(&self, hash: &BlobHash) -> Result<Vec<u8>, TransportError> {
        let response = self.send(self.client.get(format!("{}/blobs/{hash}", self.base)))?;
        Ok(response.bytes().map_err(|e| offline(&e))?.to_vec())
    }

    fn missing_blobs(&self, hashes: &[BlobHash]) -> Result<Vec<BlobHash>, TransportError> {
        let request = self
            .client
            .post(format!("{}/blobs/missing", self.base))
            .json(&serde_json::json!({ "hashes": hashes }));
        let body: MissingBody = self.json(request)?;
        Ok(body.missing)
    }

    fn put_blob(&self, hash: &BlobHash, content: &[u8]) -> Result<(), TransportError> {
        let request = self
            .client
            .put(format!("{}/blobs/{hash}", self.base))
            .header("content-type", "application/octet-stream")
            .body(content.to_vec());
        self.send(request).map(drop)
    }

    fn push_by(
        &self,
        ops: &[Op],
        change_id: &str,
        by: &super::wire::PushedBy,
    ) -> Result<PushOutcome, TransportError> {
        // A retry of the same change carries the same id; the server answers it with the
        // revision it already committed (200, `replayed`) instead of committing it twice. An
        // agent's change states the agent, which the device vouches for (R-3.9.14); a live
        // session's write its co-authors and session (R-3.6.177).
        let body = super::wire::push_body(ops, change_id, by);
        let response = self
            .auth(
                self.client
                    .post(format!("{}/changes", self.base))
                    .header("content-type", "application/json")
                    .body(body),
            )
            .send()
            .map_err(|e| offline(&e))?;
        let status = response.status();
        if status.is_success() {
            let body: RevBody = response
                .json()
                .map_err(|e| TransportError::Protocol(e.to_string()))?;
            return Ok(PushOutcome::Committed(rev(body.rev)?));
        }
        if status == StatusCode::CONFLICT || status == StatusCode::UNPROCESSABLE_ENTITY {
            let body: ErrorBody = response
                .json()
                .map_err(|e| TransportError::Protocol(e.to_string()))?;
            return match body.code.as_str() {
                "cas_conflict" => Ok(PushOutcome::Conflict(
                    body.conflicts
                        .into_iter()
                        .map(|c| OpConflict {
                            path: c.path,
                            expected: c.expected,
                            found: c.found,
                        })
                        .collect(),
                )),
                "blobs_missing" => Ok(PushOutcome::BlobsMissing(body.missing)),
                _ => Err(TransportError::Server {
                    status: status.as_u16(),
                    code: body.code,
                }),
            };
        }
        Err(error_of(status, response))
    }

    fn events(&self) -> Result<EventStream, TransportError> {
        // The stream client's timeout bounds the answer's headers and then each read of the
        // stream, not the stream as a whole: a stream silent for longer ends with an error,
        // one that keeps hearing keep-alives stays open (R-3.4.26).
        // The stream is no part of a round: it has a trace of its own.
        let response = send_authed(
            self.auth_in(
                self.stream_client
                    .get(format!("{}/events", self.base))
                    .header("accept", "text/event-stream"),
                &new_trace_id(),
            ),
        )?;
        Ok(Box::new(SseEvents::new(BufReader::new(response))))
    }

    fn role(&self) -> Result<Option<MemberRole>, TransportError> {
        let body: VaultBody = self.json(self.client.get(&self.base))?;
        Ok(MemberRole::parse(&body.vault.role))
    }

    fn members(&self) -> Result<Option<Vec<ListedMember>>, TransportError> {
        let body: MembersAnswer = self.json(self.client.get(format!("{}/members", self.base)))?;
        Ok(Some(body.listed()))
    }

    fn member_people(&self) -> Result<Option<Vec<Actor>>, TransportError> {
        let body: MembersAnswer = self.json(self.client.get(format!("{}/members", self.base)))?;
        Ok(Some(body.people()))
    }

    fn round_starts(&self) {
        *self.trace.lock().unwrap_or_else(PoisonError::into_inner) = new_trace_id();
    }
}

/// Server-sent events ([`SseReader`]): a comment line (`: keep-alive`) between events is
/// yielded as [`ServerEvent::KeepAlive`].
struct SseEvents<R: BufRead> {
    lines: std::io::Lines<R>,
    reader: SseReader,
}

impl<R: BufRead> SseEvents<R> {
    fn new(body: R) -> Self {
        Self {
            lines: body.lines(),
            reader: SseReader::default(),
        }
    }
}

impl<R: BufRead> Iterator for SseEvents<R> {
    type Item = Result<ServerEvent, TransportError>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let line = match self.lines.next()? {
                Ok(line) => line,
                Err(e) => return Some(Err(TransportError::Offline(e.to_string()))),
            };
            match self.reader.line(&line) {
                Some(SseLine::KeepAlive) => return Some(Ok(ServerEvent::KeepAlive)),
                Some(SseLine::Event(event)) => return Some(parse_event(&event.event, &event.data)),
                None => {}
            }
        }
    }
}

fn parse_event(name: &str, data: &str) -> Result<ServerEvent, TransportError> {
    let rev_of = || -> Result<Rev, TransportError> {
        let body: RevBody =
            serde_json::from_str(data).map_err(|e| TransportError::Protocol(e.to_string()))?;
        rev(body.rev)
    };
    match name {
        "head" => Ok(ServerEvent::Head(rev_of()?)),
        "rev" => Ok(ServerEvent::Rev(rev_of()?)),
        _ => Ok(ServerEvent::Resync),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use crate::sync::transport::QUOTA_EXCEEDED;

    #[test]
    fn r_3_4_28_parses_server_sent_events() {
        // R-3.4.28
        let text = ": keep-alive\n\nevent: head\ndata: {\"rev\":3}\n\nevent: rev\ndata: {\"rev\":4}\n\nevent: resync\ndata: {}\n\nevent: rev\ndata: nope\n\n";
        let all: Vec<_> = SseEvents::new(BufReader::new(text.as_bytes())).collect();
        // The leading comment is a keep-alive (the test-only mode that swallowed it is gone,
        // E1); the events after it are as before.
        assert_eq!(all[0], Ok(ServerEvent::KeepAlive));
        let events = &all[1..];
        assert_eq!(events[0], Ok(ServerEvent::Head(Rev::new(3).unwrap())));
        assert_eq!(events[1], Ok(ServerEvent::Rev(Rev::new(4).unwrap())));
        assert_eq!(events[2], Ok(ServerEvent::Resync));
        assert!(matches!(events[3], Err(TransportError::Protocol(_))));
        assert_eq!(events.len(), 4);
    }

    /// A local HTTP server that answers each connection with the next of `responses` (status
    /// line and body): for the answers a real allmend-server cannot be made to give on purpose (a 5xx,
    /// a body that is not JSON). Everything allmend-server can answer is tested against it (e2e).
    fn stub(responses: Vec<(&'static str, String)>) -> String {
        stub_recording(responses).0
    }

    /// [`stub`], and the head of every request it answered (lowercased), in order.
    fn stub_recording(responses: Vec<(&'static str, String)>) -> (String, Arc<Mutex<Vec<String>>>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let heads = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&heads);
        std::thread::spawn(move || {
            for (status, body) in responses {
                let (mut stream, _) = listener.accept().unwrap();
                // The request: headers, then a body of content-length bytes.
                let mut request = Vec::new();
                let mut byte = [0u8; 1];
                while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap() == 1 {
                    request.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&request).to_lowercase();
                seen.lock().unwrap().push(head.clone());
                let length = head
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length:"))
                    .map_or(0, |v| v.trim().parse::<usize>().unwrap());
                let mut body_in = vec![0u8; length];
                stream.read_exact(&mut body_in).unwrap();
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        (url, heads)
    }

    /// The `traceparent` of a request head, split into its trace and parent ids.
    fn trace_of(head: &str) -> (String, String) {
        let value = head
            .lines()
            .find_map(|l| l.strip_prefix("traceparent:"))
            .unwrap()
            .trim()
            .to_owned();
        let parts: Vec<&str> = value.split('-').collect();
        assert_eq!(parts.len(), 4, "{value}");
        assert_eq!((parts[0], parts[3]), ("00", "01"), "{value}");
        (parts[1].to_owned(), parts[2].to_owned())
    }

    fn is_id(id: &str, digits: usize) -> bool {
        id.len() == digits
            && id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            && id.bytes().any(|b| b != b'0')
    }

    #[test]
    fn r_3_4_28_each_round_is_one_trace_sent_as_traceparent() {
        // R-3.4.28, app-sync §3.12: every request of a round carries a `traceparent` in that
        // round's trace, each with its own parent id; the next round has a new trace, which the
        // transport tells for the shell's log.
        let ok = || ("200 OK", "{\"rev\":1}".to_owned());
        let (url, heads) = stub_recording(vec![ok(), ok(), ok()]);
        let t = HttpTransport::new(&url, &"v1".parse().unwrap(), "token").unwrap();
        t.round_starts();
        let first = t.trace_id();
        t.head().unwrap();
        t.head().unwrap();
        t.round_starts();
        let second = t.trace_id();
        t.head().unwrap();
        let heads = heads.lock().unwrap().clone();
        let traces: Vec<(String, String)> = heads.iter().map(|h| trace_of(h)).collect();
        assert_eq!(traces[0].0, first);
        assert_eq!(traces[1].0, first);
        assert_eq!(traces[2].0, second);
        assert_ne!(first, second);
        assert_ne!(traces[0].1, traces[1].1);
        for (trace, parent) in &traces {
            assert!(is_id(trace, 32) && is_id(parent, 16), "{trace} {parent}");
        }
        // The token is sent as before.
        assert!(heads[0].contains("authorization: bearer token"));
    }

    #[test]
    fn r_3_4_28_an_agent_s_requests_are_in_the_round_s_trace() {
        // R-3.4.28, R-3.4.36: a local agent's push with its own token is part of the round's
        // trace, also in the next round, with the agent's token.
        let ok = || ("200 OK", "{\"rev\":1}".to_owned());
        let (url, heads) = stub_recording(vec![ok(), ok(), ok(), ok()]);
        let t = HttpTransport::new(&url, &"v1".parse().unwrap(), "device").unwrap();
        let agent = t.with_token("agent");
        t.round_starts();
        let first = t.trace_id();
        t.head().unwrap();
        agent.head().unwrap();
        t.round_starts();
        let second = t.trace_id();
        agent.head().unwrap();
        t.head().unwrap();
        let heads = heads.lock().unwrap().clone();
        let traces: Vec<String> = heads.iter().map(|h| trace_of(h).0).collect();
        assert_eq!(
            traces,
            [&first, &first, &second, &second].map(String::clone)
        );
        assert_eq!(agent.trace_id(), second);
        assert!(heads[0].contains("authorization: bearer device"));
        assert!(heads[1].contains("authorization: bearer agent"));
        assert!(heads[2].contains("authorization: bearer agent"));
    }

    proptest::proptest! {
        /// W3C Trace Context: version 00, the trace id as given, a parent id of 16 lowercase hex
        /// digits that is not all zeros, sampled; a new trace id is 32 such digits.
        #[test]
        fn r_3_4_28_a_traceparent_is_well_formed(_round in 0u8..=255) {
            let trace = new_trace_id();
            proptest::prop_assert!(is_id(&trace, 32), "{}", trace);
            let header = traceparent(&trace);
            let parts: Vec<&str> = header.split('-').collect();
            proptest::prop_assert_eq!(parts.len(), 4);
            proptest::prop_assert_eq!(parts[0], "00");
            proptest::prop_assert_eq!(parts[1], trace.as_str());
            proptest::prop_assert!(is_id(parts[2], 16), "{}", header);
            proptest::prop_assert_eq!(parts[3], "01");
        }
    }

    #[test]
    fn r_3_4_28_maps_statuses_and_error_bodies() {
        // R-3.4.28, R-3.4.26: 403 and 404 are forbidden; 5xx and 429 are server errors that
        // count as transient (offline status, backoff); a push answered 409 or 422 with a body
        // that is not JSON is a protocol error; 422 `blobs_missing` names the hashes.
        let hash = BlobHash::of(b"x");
        let missing = format!("{{\"code\":\"blobs_missing\",\"missing\":[\"{hash}\"]}}");
        let url = stub(vec![
            ("403 Forbidden", "{}".into()),
            ("404 Not Found", "{}".into()),
            (
                "503 Service Unavailable",
                "{\"code\":\"store_unavailable\"}".into(),
            ),
            ("429 Too Many Requests", "not json".into()),
            ("409 Conflict", "<html>proxy</html>".into()),
            ("422 Unprocessable Entity", missing),
        ]);
        let t = HttpTransport::new(&url, &"v1".parse().unwrap(), "token").unwrap();
        assert_eq!(t.head(), Err(TransportError::Forbidden));
        assert_eq!(t.head(), Err(TransportError::Forbidden));
        let unavailable = t.head().unwrap_err();
        assert_eq!(
            unavailable,
            TransportError::Server {
                status: 503,
                code: "store_unavailable".into()
            }
        );
        assert!(unavailable.is_transient());
        let limited = t.head().unwrap_err();
        assert_eq!(
            limited,
            TransportError::Server {
                status: 429,
                code: String::new()
            }
        );
        assert!(limited.is_transient());
        let ops = [Op::Put {
            path: "a.md".parse().unwrap(),
            hash,
            base_hash: None,
        }];
        assert!(matches!(
            t.push(&ops, "id-1"),
            Err(TransportError::Protocol(_))
        ));
        assert_eq!(
            t.push(&ops, "id-2").unwrap(),
            PushOutcome::BlobsMissing(vec![hash])
        );
    }

    #[test]
    fn r_3_8_21_a_blob_upload_past_the_storage_quota_is_the_quota_not_access_lost() {
        // R-3.8.21, R-3.6.169 (regression, task app-sync/42: every 403 was access lost, so a
        // round past the storage quota said the vault was read-only): 403 `quota_exceeded` keeps
        // its code; any other 403 is still access lost.
        let quota = r#"{"code":"quota_exceeded","title":"This would pass a quota of this server.","quota":"storage_per_account","limit":100}"#;
        let url = stub(vec![
            ("403 Forbidden", quota.into()),
            ("403 Forbidden", r#"{"code":"forbidden"}"#.into()),
        ]);
        let t = HttpTransport::new(&url, &"v1".parse().unwrap(), "token").unwrap();
        let refused = t.put_blob(&BlobHash::of(b"x"), b"x").unwrap_err();
        assert_eq!(
            refused,
            TransportError::Server {
                status: 403,
                code: QUOTA_EXCEEDED.into()
            }
        );
        assert!(refused.is_quota_exceeded() && !refused.is_transient());
        assert_eq!(
            t.put_blob(&BlobHash::of(b"y"), b"y"),
            Err(TransportError::Forbidden)
        );
    }

    #[test]
    fn r_3_1_82_lists_the_members_by_handle_and_role_and_reads_no_id_or_email() {
        // R-3.1.82: the member cache is filled from `GET /vaults/{id}/members`; a role this
        // version doesn't know is no role.
        let (url, heads) = stub_recording(vec![(
            "200 OK",
            r#"{"members":[{"user_id":"u1","handle":"ana","role":"owner","joined_at":"2026-12-22T10:00:00Z","email":"ana@example.org"},{"user_id":"u2","handle":"lee","role":"auditor","joined_at":"2026-12-22T10:00:00Z"}]}"#.into(),
        )]);
        let t = HttpTransport::new(&url, &"v1".parse().unwrap(), "token").unwrap();
        assert_eq!(
            t.members(),
            Ok(Some(vec![
                ListedMember {
                    handle: "ana".into(),
                    role: Some(MemberRole::Owner)
                },
                ListedMember {
                    handle: "lee".into(),
                    role: None
                },
            ]))
        );
        assert!(heads.lock().unwrap()[0].starts_with("get /vaults/v1/members "));
    }

    #[test]
    fn r_3_6_177_lists_the_members_as_people_by_their_account_id() {
        // R-3.6.177: a refused push's co-authors are checked against the members' accounts;
        // a member listed without an account id is left out.
        let (url, heads) = stub_recording(vec![(
            "200 OK",
            r#"{"members":[{"user_id":"u1","handle":"ana","role":"owner"},{"handle":"lee","role":"editor"},{"user_id":"","handle":"kim","role":"editor"}]}"#.into(),
        )]);
        let t = HttpTransport::new(&url, &"v1".parse().unwrap(), "token").unwrap();
        assert_eq!(
            t.member_people(),
            Ok(Some(vec!["user:u1".parse().unwrap()]))
        );
        assert!(heads.lock().unwrap()[0].starts_with("get /vaults/v1/members "));
    }

    #[test]
    fn r_3_3_72_a_role_this_version_does_not_know_is_no_role() {
        // R-3.3.72: a role name a newer server might send is read as no role (the refresh then
        // runs as on a local vault); the roles allmend-server sends are tested against it (e2e).
        let url = stub(vec![(
            "200 OK",
            r#"{"vault":{"id":"v1","name":"S","role":"auditor"}}"#.into(),
        )]);
        let t = HttpTransport::new(&url, &"v1".parse().unwrap(), "token").unwrap();
        assert_eq!(t.role(), Ok(None));
    }

    /// A transport whose event stream ends after 300 ms without a byte, to a local server that
    /// answers the one stream request with the stream's headers and then runs `then` on the
    /// open connection.
    fn event_server(then: impl FnOnce(&mut std::net::TcpStream) + Send + 'static) -> HttpTransport {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut byte = [0u8; 1];
            while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap() == 1 {
                request.push(byte[0]);
            }
            write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n"
            )
            .unwrap();
            stream.flush().unwrap();
            then(&mut stream);
        });
        HttpTransport::new(&url, &"v1".parse().unwrap(), "token")
            .unwrap()
            .with_event_silence(Duration::from_millis(300))
    }

    #[test]
    fn r_3_4_26_an_event_stream_silent_for_too_long_ends() {
        // R-3.4.26: a stream that hears neither an event nor a keep-alive for twice the
        // server's keep-alive interval has stalled and ends, so the runner reopens it. Without
        // the timeout the read waits for as long as the connection stays open.
        use std::io::Write;
        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        // One keep-alive, then silence on an open connection until the test ends.
        let t = event_server(move |stream| {
            stream.write_all(b": keep-alive\n\n").unwrap();
            stream.flush().unwrap();
            let _ = done_rx.recv_timeout(Duration::from_secs(30));
        });
        let started = std::time::Instant::now();
        let mut events = t.events().unwrap();
        assert_eq!(events.next(), Some(Ok(ServerEvent::KeepAlive)));
        assert!(matches!(
            events.next(),
            Some(Err(TransportError::Offline(_)))
        ));
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the silent stream ended only after {:?}",
            started.elapsed()
        );
        drop(done_tx);
        assert_eq!(EVENT_SILENCE, Duration::from_secs(2 * 15));
    }

    #[test]
    fn r_3_4_26_an_event_stream_that_hears_keep_alives_stays_open() {
        // R-3.4.26: the silence limit bounds each wait for the stream, not the stream as a
        // whole. Regression: it was a deadline for the whole request, so every healthy stream
        // ended after 30 s and the runner ran a full round each time it reopened it.
        use std::io::Write;
        // A keep-alive every 100 ms until the client goes away.
        let t = event_server(|stream| {
            while stream
                .write_all(b": keep-alive\n\n")
                .and_then(|()| stream.flush())
                .is_ok()
            {
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        let started = std::time::Instant::now();
        let mut events = t.events().unwrap();
        while started.elapsed() < Duration::from_millis(1200) {
            assert_eq!(
                events.next(),
                Some(Ok(ServerEvent::KeepAlive)),
                "the stream ended after {:?}",
                started.elapsed()
            );
        }
    }

    #[test]
    fn a_keep_alive_is_yielded_so_a_listener_can_stop() {
        let text = ": keep-alive\n\n: keep-alive\n\nevent: rev\ndata: {\"rev\":4}\n\n";
        let events: Vec<_> = SseEvents::new(BufReader::new(text.as_bytes())).collect();
        assert_eq!(
            events,
            [
                Ok(ServerEvent::KeepAlive),
                Ok(ServerEvent::KeepAlive),
                Ok(ServerEvent::Rev(Rev::new(4).unwrap()))
            ]
        );
    }
}
