// SPDX-License-Identifier: AGPL-3.0-or-later
//! Containers through the `docker` or `podman` command line.
//!
//! The engine may be the host's daemon reached through a socket from inside another container
//! (a rig sandbox), or rootless Podman, so a container's port is tried at several addresses, in
//! this order: the container's own address on each of its networks (the container port), then
//! with the published port each network's gateway, `host.docker.internal` and `127.0.0.1`. The
//! first that answers wins (.agents/ENVIRONMENT.md).

use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::process::{Command, Output};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The container command line in use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    /// `docker` (or a Docker-compatible CLI).
    Docker,
    /// `podman`.
    Podman,
}

impl Engine {
    /// The program to run.
    #[must_use]
    pub fn program(self) -> &'static str {
        match self {
            Self::Docker => "docker",
            Self::Podman => "podman",
        }
    }
}

fn works(program: &str) -> bool {
    Command::new(program)
        .args(["version", "--format", "{{.Server.Version}}"])
        .output()
        .is_ok_and(|o| o.status.success())
        || Command::new(program)
            .args(["info"])
            .output()
            .is_ok_and(|o| o.status.success())
}

/// The engine: `CONTAINER_ENGINE` (`docker` or `podman`) when set, else `docker` when it answers,
/// else `podman`.
///
/// # Panics
/// When neither answers: these tests need a container engine (E5).
#[must_use]
pub fn engine() -> Engine {
    static ENGINE: OnceLock<Engine> = OnceLock::new();
    *ENGINE.get_or_init(|| match std::env::var("CONTAINER_ENGINE").as_deref() {
        Ok("podman") => Engine::Podman,
        Ok("docker") => Engine::Docker,
        _ if works("docker") => Engine::Docker,
        _ if works("podman") => Engine::Podman,
        _ => panic!("Docker or Podman is required for these tests (E5); neither answers"),
    })
}

fn run(args: &[&str]) -> Output {
    Command::new(engine().program())
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("could not run {} {args:?}: {e}", engine().program()))
}

fn text(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).trim().to_owned()
}

/// A name no other container of this or another test run has.
fn unique_name(prefix: &str) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!(
        "{prefix}-{}-{nanos:x}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    )
}

/// What to start.
#[derive(Debug, Clone, Default)]
pub struct ContainerSpec {
    /// The image, pinned by digest.
    pub image: String,
    /// The container name's prefix (a unique suffix is added).
    pub name_prefix: String,
    /// The one port to publish (on a random host port).
    pub port: u16,
    /// Environment variables.
    pub env: Vec<(String, String)>,
    /// The command after the image.
    pub cmd: Vec<String>,
    /// Files to copy in before the start: (path in the container, content).
    pub files: Vec<(String, Vec<u8>)>,
}

/// A started container; removed on drop with its anonymous volumes.
#[derive(Debug)]
pub struct Container {
    /// Its name.
    pub name: String,
    /// The port given in the spec.
    pub port: u16,
}

impl Drop for Container {
    fn drop(&mut self) {
        // `-v`: the anonymous volumes an image declares (Postgres's and SeaweedFS's data) go
        // with it; left behind, every run leaked them until the engine ran out of locks
        // ("exceeded num_locks").
        let _ = run(&["rm", "-f", "-v", &self.name]);
    }
}

impl Container {
    /// Creates the container, copies the files in, and starts it. Under rootless Podman,
    /// publishing to random host ports races between containers started at the same moment
    /// ("address already in use"): on exactly that error the container is removed and started
    /// again, up to 5 times; any other error fails the test.
    ///
    /// # Panics
    /// When the container cannot be started.
    #[must_use]
    pub fn start(spec: &ContainerSpec) -> Self {
        for attempt in 1..=5 {
            let name = unique_name(&spec.name_prefix);
            let port = spec.port.to_string();
            let mut args: Vec<&str> = vec!["create", "--name", &name, "-p", &port];
            let env: Vec<String> = spec.env.iter().map(|(k, v)| format!("{k}={v}")).collect();
            for e in &env {
                args.extend(["-e", e.as_str()]);
            }
            args.push(&spec.image);
            args.extend(spec.cmd.iter().map(String::as_str));
            let created = run(&args);
            assert!(
                created.status.success(),
                "could not create {}: {}",
                spec.image,
                String::from_utf8_lossy(&created.stderr)
            );
            let container = Self {
                name: name.clone(),
                port: spec.port,
            };
            for (path, content) in &spec.files {
                container.copy_in(path, content);
            }
            let started = run(&["start", &name]);
            if started.status.success() {
                return container;
            }
            let error = String::from_utf8_lossy(&started.stderr).into_owned();
            drop(container);
            assert!(
                attempt < 5 && error.contains("address already in use"),
                "could not start {}: {error}",
                spec.image
            );
        }
        unreachable!("the last attempt returns or panics")
    }

    fn copy_in(&self, path: &str, content: &[u8]) {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("temp dir: {e}"));
        let file = dir.path().join("file");
        std::fs::write(&file, content).unwrap_or_else(|e| panic!("write {}: {e}", file.display()));
        let target = format!("{}:{path}", self.name);
        let o = run(&["cp", file.to_str().unwrap_or_default(), &target]);
        assert!(
            o.status.success(),
            "could not copy {path} into {}: {}",
            self.name,
            String::from_utf8_lossy(&o.stderr)
        );
    }

    /// Runs `sh -c script` in the container and returns its stdout (whatever the exit status).
    #[must_use]
    pub fn exec(&self, script: &str) -> String {
        text(&run(&["exec", &self.name, "sh", "-c", script]))
    }

    /// The addresses to try for the container's port, in the module's order.
    #[must_use]
    pub fn candidates(&self) -> Vec<String> {
        let format = "{{range .NetworkSettings.Networks}}{{.IPAddress}} {{.Gateway}}\n{{end}}";
        let networks = text(&run(&["inspect", "-f", format, &self.name]));
        let published = text(&run(&["port", &self.name, &format!("{}/tcp", self.port)]));
        let host_port = published
            .lines()
            .next()
            .and_then(|l| l.rsplit(':').next())
            .map(str::to_owned);
        let mut out = Vec::new();
        let mut gateways = Vec::new();
        for line in networks.lines() {
            let mut parts = line.split_whitespace();
            if let Some(ip) = parts.next().filter(|ip| !ip.is_empty()) {
                out.push(format!("{ip}:{}", self.port));
            }
            if let Some(gw) = parts.next().filter(|g| !g.is_empty()) {
                gateways.push(gw.to_owned());
            }
        }
        if let Some(p) = host_port {
            out.extend(gateways.iter().map(|g| format!("{g}:{p}")));
            out.push(format!("host.docker.internal:{p}"));
            out.push(format!("127.0.0.1:{p}"));
        }
        out
    }

    /// The first candidate address for which `ready` holds, retried for up to `within`.
    ///
    /// # Panics
    /// When none becomes ready in time.
    #[must_use]
    pub fn reachable(&self, within: Duration, ready: impl Fn(&str) -> bool) -> String {
        let deadline = Instant::now() + within;
        loop {
            let candidates = self.candidates();
            if let Some(addr) = candidates.iter().find(|a| ready(a)) {
                return addr.clone();
            }
            assert!(
                Instant::now() < deadline,
                "{} did not answer on any of {candidates:?}",
                self.name
            );
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

/// Whether `addr` answers an HTTP request (any status).
#[must_use]
pub fn answers_http(addr: &str) -> bool {
    let Some(mut s) = connect(addr) else {
        return false;
    };
    let mut buf = [0u8; 12];
    s.write_all(b"GET / HTTP/1.0\r\n\r\n").is_ok()
        && s.read_exact(&mut buf).is_ok()
        && buf.starts_with(b"HTTP/1.")
}

/// Whether `addr` answers an HTTP request with a `Server` header that starts with `server`.
///
/// A readiness check for a container must know the container answered: in a container whose
/// engine runs elsewhere (rootless Podman here, .agents/ENVIRONMENT.md), `127.0.0.1:<published
/// port>` is this machine's own port, where any other local process may listen. Taking that
/// process's answer for the container's sent a test's server to a store that wasn't there.
#[must_use]
pub fn answers_http_from(addr: &str, server: &str) -> bool {
    let Some(mut s) = connect(addr) else {
        return false;
    };
    if s.write_all(b"GET / HTTP/1.0\r\n\r\n").is_err() {
        return false;
    }
    let mut head = Vec::new();
    let mut buf = [0u8; 512];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") && head.len() < 16 * 1024 {
        match s.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => head.extend_from_slice(&buf[..n]),
        }
    }
    let head = String::from_utf8_lossy(&head);
    head.starts_with("HTTP/1.")
        && head.lines().any(|l| {
            l.split_once(':').is_some_and(|(name, value)| {
                name.eq_ignore_ascii_case("server") && value.trim().starts_with(server)
            })
        })
}

/// Whether `addr` speaks the Postgres protocol: it answers an `SSLRequest` with `S` or `N`
/// (see [`answers_http_from`] for why a readiness check must know who answered).
#[must_use]
pub fn speaks_postgres(addr: &str) -> bool {
    let Some(mut s) = connect(addr) else {
        return false;
    };
    // Length 8, then the SSLRequest code 80877103 (1234 << 16 | 5679), both big-endian.
    let mut request = 8u32.to_be_bytes().to_vec();
    request.extend_from_slice(&80_877_103u32.to_be_bytes());
    let mut answer = [0u8; 1];
    s.write_all(&request).is_ok()
        && s.read_exact(&mut answer).is_ok()
        && matches!(answer[0], b'S' | b'N')
}

fn connect(addr: &str) -> Option<TcpStream> {
    let sock = std::net::ToSocketAddrs::to_socket_addrs(addr)
        .ok()?
        .next()?;
    let s = TcpStream::connect_timeout(&sock, Duration::from_secs(1)).ok()?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(1)));
    Some(s)
}

/// Whether `addr` accepts a TCP connection.
#[must_use]
pub fn accepts(addr: &str) -> bool {
    std::net::ToSocketAddrs::to_socket_addrs(addr)
        .ok()
        .and_then(|mut a| a.next())
        .is_some_and(|sock| TcpStream::connect_timeout(&sock, Duration::from_secs(1)).is_ok())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;

    use super::{answers_http, answers_http_from, speaks_postgres};

    /// A local listener that answers the first connection with `reply` (after reading what was
    /// sent), as another process on this machine would on the published port number.
    fn local(reply: &'static [u8]) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        std::thread::spawn(move || {
            if let Ok((mut s, _)) = listener.accept() {
                let mut buf = [0u8; 64];
                let _ = s.read(&mut buf);
                let _ = s.write_all(reply);
            }
        });
        addr
    }

    #[test]
    fn another_local_http_server_is_not_taken_for_the_container() {
        // Regression (gate 2026-12-25): SeaweedFS's readiness took any HTTP answer on
        // 127.0.0.1:<published port>, a local process's included, and the server it started
        // then found no store there.
        let other = local(b"HTTP/1.1 200 OK\r\nServer: allmend-server\r\n\r\n");
        assert!(!crate::seaweed::is_seaweed(&other));
        assert!(
            answers_http(&local(b"HTTP/1.1 200 OK\r\n\r\n")),
            "what readiness took before"
        );
        let plain = local(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
        assert!(!answers_http_from(&plain, "SeaweedFS"));
        let seaweed = local(
            b"HTTP/1.1 200 OK\r\nAccept-Ranges: bytes\r\nserver: SeaweedFS 30GB 4.55\r\n\r\n",
        );
        assert!(answers_http_from(&seaweed, "SeaweedFS"));
        assert!(!answers_http_from("127.0.0.1:1", "SeaweedFS"));
    }

    #[test]
    fn only_a_postgres_answer_is_postgres() {
        let http = local(b"HTTP/1.1 200 OK\r\n\r\n");
        assert!(!speaks_postgres(&http));
        assert!(speaks_postgres(&local(b"N")));
        assert!(speaks_postgres(&local(b"S")));
        assert!(!speaks_postgres("127.0.0.1:1"));
        assert!(answers_http(&local(b"HTTP/1.0 404 Not Found\r\n\r\n")));
    }
}
