// SPDX-License-Identifier: AGPL-3.0-or-later
//! A TCP proxy in front of an S3 endpoint for injecting faults: it can drop request headers
//! (a store that ignores conditional writes) and be switched to failing, when it answers every
//! request with `403 Forbidden` at once (an error the S3 client does not retry), so a test can
//! make the store fail at an exact point without waiting for retries. Unlike the rest of this
//! crate it is async: it runs on the test's Tokio runtime.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};

/// A running proxy and its switch.
#[derive(Clone)]
pub struct Proxy {
    failing: Arc<AtomicBool>,
    /// While set, requests whose request line contains it fail as if failing.
    failing_paths: Arc<std::sync::Mutex<Option<String>>>,
    /// The request line of every request since the last [`Proxy::take_requests`].
    seen: Arc<std::sync::Mutex<Vec<String>>>,
    /// `http://127.0.0.1:port`.
    pub endpoint: String,
}

impl Proxy {
    /// Starts a proxy to `upstream` (`http://host:port`) that passes requests through without
    /// the headers named in `drop_headers` (lower case).
    ///
    /// # Panics
    /// When it cannot listen on a local port.
    pub async fn start(upstream: &str, drop_headers: &'static [&'static str]) -> Self {
        let upstream = upstream.trim_start_matches("http://").to_owned();
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap_or_else(|e| panic!("bind proxy: {e}"));
        let endpoint = format!(
            "http://{}",
            listener
                .local_addr()
                .unwrap_or_else(|e| panic!("proxy address: {e}"))
        );
        let failing = Arc::new(AtomicBool::new(false));
        let failing_paths = Arc::new(std::sync::Mutex::new(None));
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let flag = Arc::clone(&failing);
        let paths = Arc::clone(&failing_paths);
        let log = Arc::clone(&seen);
        tokio::spawn(async move {
            while let Ok((client, _)) = listener.accept().await {
                let upstream = upstream.clone();
                let flag = Arc::clone(&flag);
                let paths = Arc::clone(&paths);
                let log = Arc::clone(&log);
                tokio::spawn(async move {
                    let _ = forward(client, &upstream, drop_headers, &flag, &paths, &log).await;
                });
            }
        });
        Self {
            failing,
            failing_paths,
            seen,
            endpoint,
        }
    }

    /// The request lines (`GET /bucket/key HTTP/1.1`) of the requests since the last call, in
    /// the order they arrived, so a test can count what an operation read.
    pub fn take_requests(&self) -> Vec<String> {
        std::mem::take(
            &mut *self
                .seen
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }

    /// How many of `requests` match `pattern` (as [`Proxy::fail_requests_to`]'s, `*` for any
    /// text).
    #[must_use]
    pub fn count(requests: &[String], pattern: &str) -> usize {
        requests
            .iter()
            .filter(|line| matches(line, pattern))
            .count()
    }

    /// Makes only the requests whose request line (`PUT /bucket/key HTTP/1.1`) contains `part`
    /// fail, such as `/snapshots/`; `None` stops that. A `*` in `part` stands for any text, so
    /// `GET *000000000005.json` fails only the reads of that object.
    pub fn fail_requests_to(&self, part: Option<&str>) {
        *self
            .failing_paths
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = part.map(str::to_owned);
    }

    /// Makes the store fail (or work again).
    pub fn set_failing(&self, failing: bool) {
        self.failing.store(failing, Ordering::SeqCst);
    }
}

/// Whether `line` contains the pieces of `pattern` between its `*`s, in order.
fn matches(line: &str, pattern: &str) -> bool {
    let mut rest = line;
    for piece in pattern.split('*') {
        match rest.find(piece) {
            Some(at) => rest = &rest[at + piece.len()..],
            None => return false,
        }
    }
    true
}

/// Whether the header line `line` is one of `names` (lower case), case-insensitively.
fn is_header(line: &str, names: &[&str]) -> bool {
    let lower = line.to_ascii_lowercase();
    names.iter().any(|name| {
        lower
            .strip_prefix(name)
            .is_some_and(|rest| rest.starts_with(':'))
    })
}

/// Forwards one request (forcing `Connection: close`, so there is exactly one per connection)
/// without the `drop_headers`, then pipes the rest both ways; or refuses it while failing.
async fn forward(
    mut client: TcpStream,
    upstream: &str,
    drop_headers: &[&str],
    failing: &AtomicBool,
    failing_paths: &std::sync::Mutex<Option<String>>,
    seen: &std::sync::Mutex<Vec<String>>,
) -> std::io::Result<()> {
    let mut buf = Vec::new();
    let mut chunk = [0_u8; 4096];
    let head_end = loop {
        let n = client.read(&mut chunk).await?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
    };
    let request_line = String::from_utf8_lossy(&buf[..head_end])
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned();
    seen.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(request_line.clone());
    let path_fails = failing_paths
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_deref()
        .is_some_and(|part| matches(&request_line, part));
    if failing.load(Ordering::SeqCst) || path_fails {
        client
            .write_all(b"HTTP/1.1 403 Forbidden\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
            .await?;
        return Ok(());
    }
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines: Vec<&str> = head
        .split("\r\n")
        .filter(|line| !is_header(line, &["connection"]) && !is_header(line, drop_headers))
        .collect();
    lines.push("Connection: close");
    let mut server = TcpStream::connect(upstream).await?;
    server.write_all(lines.join("\r\n").as_bytes()).await?;
    server.write_all(b"\r\n\r\n").await?;
    server.write_all(&buf[head_end + 4..]).await?;
    tokio::io::copy_bidirectional(&mut client, &mut server).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Proxy, is_header, matches};

    #[test]
    fn requests_are_counted_by_pattern() {
        let lines = [
            "GET /b/v/log/000000000001.json HTTP/1.1",
            "GET /b/v/snapshots/000000000002.json HTTP/1.1",
            "PUT /b/v/log/000000000003.json HTTP/1.1",
        ]
        .map(str::to_owned);
        assert_eq!(Proxy::count(&lines, "GET */log/"), 1);
        assert_eq!(Proxy::count(&lines, "/log/"), 2);
        assert_eq!(Proxy::count(&lines, "DELETE "), 0);
    }

    /// Every request through the proxy is recorded once, also one it refuses, and taking them
    /// clears the record.
    #[test]
    fn requests_through_the_proxy_are_recorded() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap_or_else(|e| panic!("runtime: {e}"));
        runtime.block_on(async {
            use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
            let upstream = tokio::net::TcpListener::bind("127.0.0.1:0")
                .await
                .unwrap_or_else(|e| panic!("bind: {e}"));
            let address = upstream
                .local_addr()
                .unwrap_or_else(|e| panic!("address: {e}"));
            tokio::spawn(async move {
                while let Ok((mut s, _)) = upstream.accept().await {
                    let mut buf = [0_u8; 1024];
                    let _ = s.read(&mut buf).await;
                    let _ = s
                        .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n")
                        .await;
                }
            });
            let proxy = Proxy::start(&format!("http://{address}"), &[]).await;
            let send = |line: &'static str| {
                let at = proxy.endpoint.trim_start_matches("http://").to_owned();
                async move {
                    let mut s = tokio::net::TcpStream::connect(at)
                        .await
                        .unwrap_or_else(|e| panic!("connect: {e}"));
                    s.write_all(format!("{line}\r\nHost: x\r\n\r\n").as_bytes())
                        .await
                        .unwrap_or_else(|e| panic!("write: {e}"));
                    let mut out = Vec::new();
                    let _ = s.read_to_end(&mut out).await;
                    String::from_utf8_lossy(&out).into_owned()
                }
            };
            assert!(send("GET /a HTTP/1.1").await.contains("200 OK"));
            proxy.set_failing(true);
            assert!(send("GET /b HTTP/1.1").await.contains("403"));
            assert_eq!(
                proxy.take_requests(),
                ["GET /a HTTP/1.1", "GET /b HTTP/1.1"]
            );
            assert_eq!(proxy.take_requests(), Vec::<String>::new());
        });
    }

    #[test]
    fn patterns_match_their_pieces_in_order() {
        let line = "GET /vaults/t1/v/log/000000000005.json HTTP/1.1";
        assert!(matches(line, "/log/"));
        assert!(matches(line, "GET *000000000005.json"));
        assert!(!matches(
            "PUT /vaults/t1/v/log/000000000005.json HTTP/1.1",
            "GET *000000000005.json"
        ));
        assert!(!matches(line, "000000000005.json*GET "));
    }

    #[test]
    fn header_names_match_case_insensitively_and_whole() {
        assert!(is_header("If-None-Match: *", &["if-none-match"]));
        assert!(is_header("CONNECTION:keep-alive", &["connection"]));
        assert!(!is_header("If-None-Match-Extra: 1", &["if-none-match"]));
        assert!(!is_header("Host: x", &["connection", "if-none-match"]));
        assert!(!is_header("Host: x", &[]));
    }
}
