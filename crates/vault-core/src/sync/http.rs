// SPDX-License-Identifier: AGPL-3.0-or-later
//! The HTTP transport to `allmend-server`'s sync API (R-3.4.28; endpoints in `docs/SPEC.md` 3.9):
//! blocking `reqwest` with rustls, a device or agent token as `Authorization: Bearer`.

use std::io::{BufRead, BufReader};
use std::time::Duration;

use reqwest::StatusCode;
use reqwest::blocking::{Client, RequestBuilder, Response};
use serde::Deserialize;

use super::state::MemberRole;
use super::transport::{
    ChangesPage, EventStream, PushOutcome, ServerEvent, SyncTransport, TransportError,
};
use super::wire::{BlobHash, Change, Manifest, Op, OpConflict, Rev, VaultId, VaultPath};

/// How long one request may take (the event stream has no limit).
const TIMEOUT: Duration = Duration::from_secs(60);

/// `allmend-server`'s sync API for one vault and one token.
#[derive(Clone)]
pub struct HttpTransport {
    client: Client,
    stream_client: Client,
    base: String,
    token: String,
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
        let build = |timeout: Option<Duration>| {
            let builder = Client::builder().connect_timeout(Duration::from_secs(15));
            match timeout {
                Some(t) => builder.timeout(t),
                None => builder.timeout(None::<Duration>),
            }
            .build()
            .map_err(|e| TransportError::Protocol(e.to_string()))
        };
        Ok(Self {
            client: build(Some(TIMEOUT))?,
            stream_client: build(None)?,
            base: format!("{}/vaults/{vault}", server_url.trim_end_matches('/')),
            token: token.to_owned(),
        })
    }

    fn auth(&self, request: RequestBuilder) -> RequestBuilder {
        request.bearer_auth(&self.token)
    }

    fn send(&self, request: RequestBuilder) -> Result<Response, TransportError> {
        let response = self.auth(request).send().map_err(|e| offline(&e))?;
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        Err(error_of(status, response))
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

fn error_of(status: StatusCode, response: Response) -> TransportError {
    match status {
        StatusCode::UNAUTHORIZED => TransportError::Unauthorized,
        StatusCode::FORBIDDEN | StatusCode::NOT_FOUND => TransportError::Forbidden,
        _ => {
            let body: ErrorBody = response.json().unwrap_or_default();
            TransportError::Server {
                status: status.as_u16(),
                code: body.code,
            }
        }
    }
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

    fn push(&self, ops: &[Op], change_id: &str) -> Result<PushOutcome, TransportError> {
        // A retry of the same change carries the same id; the server answers it with the
        // revision it already committed (200, `replayed`) instead of committing it twice.
        let body = serde_json::json!({ "ops": ops, "client_change_id": change_id });
        let response = self
            .auth(
                self.client
                    .post(format!("{}/changes", self.base))
                    .json(&body),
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
        let response = self.send(
            self.stream_client
                .get(format!("{}/events", self.base))
                .header("accept", "text/event-stream"),
        )?;
        Ok(Box::new(SseEvents {
            lines: BufReader::new(response).lines(),
        }))
    }

    fn role(&self) -> Result<Option<MemberRole>, TransportError> {
        let body: VaultBody = self.json(self.client.get(&self.base))?;
        Ok(MemberRole::parse(&body.vault.role))
    }
}

/// Server-sent events: `event:` and `data:` lines, an empty line ends an event. A comment line
/// (`: keep-alive`) between events is yielded as [`ServerEvent::KeepAlive`].
struct SseEvents<R: BufRead> {
    lines: std::io::Lines<R>,
}

impl<R: BufRead> Iterator for SseEvents<R> {
    type Item = Result<ServerEvent, TransportError>;

    fn next(&mut self) -> Option<Self::Item> {
        let mut name = String::new();
        let mut data = String::new();
        loop {
            let line = match self.lines.next()? {
                Ok(line) => line,
                Err(e) => return Some(Err(TransportError::Offline(e.to_string()))),
            };
            if line.is_empty() {
                if name.is_empty() && data.is_empty() {
                    continue;
                }
                return Some(parse_event(&name, &data));
            }
            if line.starts_with(':') {
                if name.is_empty() && data.is_empty() {
                    return Some(Ok(ServerEvent::KeepAlive));
                }
                continue;
            }
            if let Some(v) = line.strip_prefix("event:") {
                v.trim().clone_into(&mut name);
            } else if let Some(v) = line.strip_prefix("data:") {
                data.push_str(v.trim());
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

    #[test]
    fn r_3_4_28_parses_server_sent_events() {
        // R-3.4.28
        let text = ": keep-alive\n\nevent: head\ndata: {\"rev\":3}\n\nevent: rev\ndata: {\"rev\":4}\n\nevent: resync\ndata: {}\n\nevent: rev\ndata: nope\n\n";
        let all: Vec<_> = SseEvents {
            lines: BufReader::new(text.as_bytes()).lines(),
        }
        .collect();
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
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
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
        url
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

    #[test]
    fn a_keep_alive_is_yielded_so_a_listener_can_stop() {
        let text = ": keep-alive\n\n: keep-alive\n\nevent: rev\ndata: {\"rev\":4}\n\n";
        let events: Vec<_> = SseEvents {
            lines: BufReader::new(text.as_bytes()).lines(),
        }
        .collect();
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
