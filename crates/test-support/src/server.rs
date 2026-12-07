// SPDX-License-Identifier: AGPL-3.0-or-later
//! An `allmend-server` process built from this workspace.

use std::fs;
use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use crate::seaweed::Seaweed;

/// Builds `allmend-server` into its own target folder (`target/allmend-server-e2e`, so the build never waits for
/// the lock of the running test build, and without coverage instrumentation) and returns the
/// binary. Built once per test process.
///
/// # Panics
/// When the build fails.
#[must_use]
pub fn server_binary() -> PathBuf {
    static BINARY: OnceLock<PathBuf> = OnceLock::new();
    BINARY
        .get_or_init(|| {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
            let target = root.join("target/allmend-server-e2e");
            let status = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
                .args([
                    "build",
                    "-p",
                    "allmend-server",
                    "--bin",
                    "allmend-server",
                    "--locked",
                ])
                .env("CARGO_TARGET_DIR", &target)
                .env_remove("RUSTFLAGS")
                .env_remove("CARGO_ENCODED_RUSTFLAGS")
                .env_remove("LLVM_PROFILE_FILE")
                .current_dir(&root)
                .status()
                .unwrap_or_else(|e| panic!("could not run cargo: {e}"));
            assert!(status.success(), "building allmend-server failed");
            target.join("debug").join("allmend-server")
        })
        .clone()
}

/// A running `allmend-server` on a free local port; killed on drop. Its log (stderr) goes to a file
/// that [`Server::assert_no_error_lines`] checks (E9).
#[derive(Debug)]
pub struct Server {
    child: Child,
    /// `http://127.0.0.1:<port>`.
    pub url: String,
    /// The log file.
    pub log: PathBuf,
    dir: tempfile::TempDir,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// How often [`Server::start_with`] tries another port when its port was taken.
pub const PORT_ATTEMPTS: usize = 5;

/// A port free at the moment: bound to port 0 and released.
fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map_or_else(|e| panic!("free port: {e}"), |a| a.port())
}

fn ready(url: &str) -> bool {
    let addr = url.trim_start_matches("http://");
    let Ok(mut s) = TcpStream::connect(addr) else {
        return false;
    };
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    let mut buf = [0u8; 12];
    s.write_all(b"GET /readyz HTTP/1.0\r\n\r\n").is_ok()
        && s.read_exact(&mut buf).is_ok()
        && buf.ends_with(b"200")
}

/// Whether `line` of allmend-server's JSON log (the format [`Server::start_with`] sets) is at error
/// level. The line is parsed: a message or a field that merely contains `ERROR` does not count.
#[must_use]
pub fn is_error_line(line: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(line)
        .is_ok_and(|v| v.get("level").and_then(serde_json::Value::as_str) == Some("ERROR"))
}

impl Server {
    /// Starts `allmend-server` with the vaults on `store` under `prefix`, accounts in SQLite, GC off.
    ///
    /// # Panics
    /// As [`Server::start_with`].
    #[must_use]
    pub fn start(store: &Seaweed, prefix: &str) -> Self {
        let storage = store.server_storage(prefix);
        Self::start_with(&|dir: &Path| {
            format!(
                "{storage}[storage.accounts]\nkind = \"sqlite\"\npath = \"{}\"\n",
                dir.join("accounts.db").display()
            )
        })
    }

    /// Starts `allmend-server` with `listen`, `public_url`, `[log]` (info, JSON: what
    /// [`is_error_line`] reads) and `[gc]` (off) set here and the rest of the config from
    /// `rest(dir)`, `dir` being the server's own temporary folder; waits up to 60 s until it is
    /// ready: it logged that it listens and `/readyz` answers 200 while it runs.
    ///
    /// The port is chosen here (`public_url` names it), so another process can take it before
    /// the server binds it: then the server is started again on another port, up to
    /// [`PORT_ATTEMPTS`] times (regression: the case failed with "exited before it was ready").
    ///
    /// # Panics
    /// When `allmend-server` exits (at once, showing its log) or does not become ready in time.
    #[must_use]
    pub fn start_with(rest: &dyn Fn(&Path) -> String) -> Self {
        Self::start_on(rest, &mut free_port)
    }

    /// [`Server::start_with`] on the ports `port` gives, one per attempt.
    fn start_on(rest: &dyn Fn(&Path) -> String, port: &mut dyn FnMut() -> u16) -> Self {
        let mut taken = Vec::new();
        for _ in 0..PORT_ATTEMPTS {
            match Self::try_start(rest, port()) {
                Ok(server) => return server,
                Err(log) => taken.push(log),
            }
        }
        panic!("allmend-server found its port taken {PORT_ATTEMPTS} times: {taken:?}");
    }

    /// Starts `allmend-server` on `port`; `Err` with its log when the port was taken.
    fn try_start(rest: &dyn Fn(&Path) -> String, port: u16) -> Result<Self, String> {
        let binary = server_binary();
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("temp dir: {e}"));
        let url = format!("http://127.0.0.1:{port}");
        let config = format!(
            "listen = \"127.0.0.1:{port}\"\npublic_url = \"{url}\"\n[log]\nlevel = \"info\"\nformat = \"json\"\n[gc]\nenabled = false\n{}",
            rest(dir.path())
        );
        let config_path = dir.path().join("allmend-server.toml");
        let log = dir.path().join("allmend-server.log");
        let file =
            |p: &Path| fs::File::create(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        fs::write(&config_path, config).unwrap_or_else(|e| panic!("write config: {e}"));
        let child = Command::new(binary)
            .arg("--config")
            .arg(&config_path)
            .arg("serve")
            .stdout(file(&dir.path().join("stdout.log")))
            .stderr(file(&log))
            .spawn()
            .unwrap_or_else(|e| panic!("could not start allmend-server: {e}"));
        let server = Self {
            child,
            url,
            log,
            dir,
        };
        let mut server = server;
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            // Its own log line first: a free port can be taken by another test's server between
            // choosing it and binding it, and that server would answer `/readyz` too.
            let log = fs::read_to_string(&server.log).unwrap_or_default();
            if let Ok(Some(status)) = server.child.try_wait() {
                // Read again: it may have logged its last lines and exited after the read above,
                // and now that it has exited its log is complete (review finding test-support#1).
                let log = fs::read_to_string(&server.log).unwrap_or_default();
                return Err(exited(&status.to_string(), log));
            }
            if log.contains("allmend-server listening") && ready(&server.url) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "allmend-server did not become ready: {log}"
            );
            std::thread::sleep(Duration::from_millis(200));
        }
        Ok(server)
    }

    /// The server's temporary folder (config, logs, SQLite).
    #[must_use]
    pub fn dir(&self) -> &Path {
        self.dir.path()
    }

    /// Lines `allmend-server` logged at error level.
    #[must_use]
    pub fn error_lines(&self) -> Vec<String> {
        fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .filter(|l| is_error_line(l))
            .map(str::to_owned)
            .collect()
    }

    /// Fails the test when `allmend-server` logged at error level (E9: a test fails on error logs it did
    /// not expect).
    ///
    /// # Panics
    /// When there is such a line.
    pub fn assert_no_error_lines(&self) {
        let errors = self.error_lines();
        assert!(
            errors.is_empty(),
            "allmend-server logged errors: {errors:?}"
        );
    }
}

/// What `allmend-server`'s exit before it was ready means, from its complete log: `log` back when
/// its port was taken, so it is started on another one.
///
/// # Panics
/// On any other exit, showing `status` and the log.
fn exited(status: &str, log: String) -> String {
    // Binding is the only way to fail with "cannot serve on" before "listening".
    if log.contains("cannot serve on") && !log.contains("allmend-server listening") {
        return log;
    }
    panic!("allmend-server exited ({status}) before it was ready: {log}");
}

#[cfg(test)]
mod tests {
    use super::{Path, Seaweed, Server, TcpListener, exited, free_port, ready};

    // Regression: a port chosen free and taken by another process before allmend-server bound it
    // failed the case ("exited before it was ready"); it is now started on another port.
    #[test]
    fn a_taken_port_is_replaced_by_another() {
        let store = Seaweed::start(false);
        let storage = store.server_storage(&format!("port-{}", std::process::id()));
        let taken = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
        let taken_port = taken
            .local_addr()
            .map_or_else(|e| panic!("{e}"), |a| a.port());
        let mut ports = [taken_port, free_port()].into_iter();
        let mut next = || ports.next().unwrap_or_else(free_port);
        let server = Server::start_on(
            &|dir: &Path| {
                format!(
                    "{storage}[storage.accounts]\nkind = \"sqlite\"\npath = \"{}\"\n",
                    dir.join("accounts.db").display()
                )
            },
            &mut next,
        );
        assert!(
            !server.url.ends_with(&format!(":{taken_port}")),
            "{}",
            server.url
        );
        assert!(ready(&server.url));
        server.assert_no_error_lines();
        drop(taken);
    }

    // Review finding test-support#1: the exit is judged on the log read after it, which holds the
    // server's last line; a taken port is retried, anything else fails the case.
    #[test]
    fn an_exit_on_a_taken_port_is_retried() {
        let log =
            "{\"level\":\"ERROR\",\"message\":\"cannot serve on 127.0.0.1:1: Address in use\"}\n";
        assert_eq!(exited("exit status: 1", log.to_owned()), log);
    }

    #[test]
    #[should_panic(expected = "exited (exit status: 1) before it was ready: store unreachable")]
    fn any_other_exit_fails_the_case() {
        let _ = exited("exit status: 1", "store unreachable".to_owned());
    }

    #[test]
    #[should_panic(expected = "before it was ready")]
    fn an_exit_after_listening_fails_the_case() {
        let _ = exited(
            "exit status: 1",
            "allmend-server listening\ncannot serve on 127.0.0.1:1".to_owned(),
        );
    }
}
