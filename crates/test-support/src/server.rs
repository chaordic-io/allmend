// SPDX-License-Identifier: AGPL-3.0-or-later
//! An `allmend-server` process built from this workspace.

use std::fs;
use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime};

use crate::seaweed::Seaweed;

/// The workspace's root folder.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Variables a test run may carry that change what rustc builds, left out of the server's build:
/// the coverage run's flags and its rustc wrapper (`cargo llvm-cov show-env` sets
/// `RUSTC_WRAPPER`, which instruments every workspace crate and which cargo does not count in its
/// fingerprint: a server built under it stayed instrumented for every later run, task app-sync/19).
/// `make e2e-programs` and `app/src/test/e2e/syncServer.ts` build into the same folder and leave
/// out the same variables; a change here is made there too.
const BUILD_VARS_LEFT_OUT: [&str; 5] = [
    "RUSTFLAGS",
    "CARGO_ENCODED_RUSTFLAGS",
    "LLVM_PROFILE_FILE",
    "RUSTC_WRAPPER",
    "RUSTC_WORKSPACE_WRAPPER",
];

/// The `cargo build` of `allmend-server` into `target`, from `root`, with nothing of the test run's
/// build settings ([`BUILD_VARS_LEFT_OUT`] and cargo-llvm-cov's own variables in `vars`).
fn server_build(
    root: &Path,
    target: &Path,
    vars: impl Iterator<Item = std::ffi::OsString>,
) -> Command {
    let mut build = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    build
        .args([
            "build",
            "-p",
            "allmend-server",
            "--bin",
            "allmend-server",
            "--locked",
        ])
        .env("CARGO_TARGET_DIR", target)
        .current_dir(root);
    for var in BUILD_VARS_LEFT_OUT {
        build.env_remove(var);
    }
    for var in vars.filter(|v| v.to_string_lossy().contains("CARGO_LLVM_COV")) {
        build.env_remove(var);
    }
    build
}

/// The binary this test process built, and its size and modification time then: an exit before
/// it was ready says whether another build has replaced it since.
#[derive(Debug)]
struct Built {
    path: PathBuf,
    stamp: Option<(u64, SystemTime)>,
}

fn stamp(path: &Path) -> Option<(u64, SystemTime)> {
    let meta = fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

fn built() -> &'static Built {
    static BUILT: OnceLock<Built> = OnceLock::new();
    BUILT.get_or_init(|| {
        let root = root();
        let target = root.join("target/allmend-server-e2e");
        let status = server_build(&root, &target, std::env::vars_os().map(|(k, _)| k))
            .status()
            .unwrap_or_else(|e| panic!("could not run cargo: {e}"));
        assert!(status.success(), "building allmend-server failed");
        let path = target.join("debug").join("allmend-server");
        Built {
            stamp: stamp(&path),
            path,
        }
    })
}

/// Builds `allmend-server` into its own target folder (`target/allmend-server-e2e`, so the build never waits for
/// the lock of the running test build, and without coverage instrumentation) and returns the
/// binary. Built once per test process.
///
/// # Panics
/// When the build fails.
#[must_use]
pub fn server_binary() -> PathBuf {
    built().path.clone()
}

/// Where [`Server::start_with`] keeps the report of an `allmend-server` that exited before it was
/// ready or never became ready: one file per failure, so the next one names itself even when the
/// test's output was not kept (task app-sync/19).
#[must_use]
pub fn failures_dir() -> PathBuf {
    root().join("target/allmend-server-failures")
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

/// Where [`free_port`] looks: below every system's ephemeral range (Linux 32768-60999, macOS and
/// Windows 49152-65535), which is where port 0 and Docker's published ports come from.
const PORTS: std::ops::Range<u16> = 20_000..32_768;

/// A port free at the moment, from [`PORTS`]. Not port 0: a port the system handed out and this
/// released could go next to a container's published port before allmend-server bound it, and
/// the server then answered the case's S3 requests (`PUT … 404 not_found` from allmend-server in
/// the failure report of 2026-12-22, test `e2e::r_3_4_28`; task app-sync/19).
fn free_port() -> u16 {
    use std::hash::{BuildHasher, Hasher};
    let span = u64::from(PORTS.end - PORTS.start);
    for _ in 0..1_000 {
        // A random start per call (std's hasher keys are random), so parallel cases spread out.
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_u32(std::process::id());
        let offset = u16::try_from(hasher.finish() % span).unwrap_or(0);
        let port = PORTS.start + offset;
        if TcpListener::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
    panic!("free port: none free in {PORTS:?} after 1000 tries");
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
                let mut status = status.to_string();
                if !port_taken(&log) {
                    let kept = server.keep_failure(&format!("exited ({status})"), &log);
                    status = format!("{status}; {kept}");
                }
                return Err(exited(&status, log));
            }
            if log.contains("allmend-server listening") && ready(&server.url) {
                break;
            }
            if Instant::now() >= deadline {
                let kept = server.keep_failure("did not become ready in 60 s", &log);
                panic!("allmend-server did not become ready ({kept}): {log}");
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        Ok(server)
    }

    /// Writes a report of this server's failure to start (`what`, its `log`) into a new file in
    /// [`failures_dir`] and says where ([`keep`]): the test that started it, the test program, whether
    /// another build replaced the binary since this process built it, the config, stdout and log.
    fn keep_failure(&self, what: &str, log: &str) -> String {
        let read = |name: &str| fs::read_to_string(self.dir().join(name)).unwrap_or_default();
        let binary = built();
        let now = stamp(&binary.path);
        let replaced = if now == binary.stamp {
            "as this test process built it"
        } else {
            "REPLACED by another build since this test process built it"
        };
        let report = format!(
            "allmend-server {what}\ntest: {}\ntest program: {}\nbinary: {} ({replaced}: {:?}, now {now:?})\n\
             --- config\n{}\n--- stdout\n{}\n--- log\n{log}\n",
            std::thread::current().name().unwrap_or("?"),
            std::env::args().next().unwrap_or_default(),
            binary.path.display(),
            binary.stamp,
            read("allmend-server.toml"),
            read("stdout.log"),
        );
        let dir = failures_dir();
        let since = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let port = self.url.rsplit(':').next().unwrap_or("0");
        keep(
            &dir.join(format!("{since}-{}-{port}.log", std::process::id())),
            &report,
        )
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

/// Writes `report` to `file` (creating its folder) and says where: `kept in <file>`, or `not kept
/// in <file>: <error>` when it cannot be written (a read-only target, a full disk). Never panics:
/// the caller's message, with the server's status and log, must still reach the test's output
/// (review finding test-support#3).
fn keep(file: &Path, report: &str) -> String {
    let written = file
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(file, report));
    match written {
        Ok(()) => format!("kept in {}", file.display()),
        Err(e) => format!("not kept in {}: {e}", file.display()),
    }
}

/// What `allmend-server`'s exit before it was ready means, from its complete log: `log` back when
/// its port was taken, so it is started on another one.
///
/// # Panics
/// On any other exit, showing `status` and the log.
fn exited(status: &str, log: String) -> String {
    if port_taken(&log) {
        return log;
    }
    panic!("allmend-server exited ({status}) before it was ready: {log}");
}

/// Whether `log`, of a server that exited before it was ready, says its port was taken.
fn port_taken(log: &str) -> bool {
    // Binding is the only way to fail with "cannot serve on" before "listening".
    log.contains("cannot serve on") && !log.contains("allmend-server listening")
}

#[cfg(test)]
mod tests {
    use super::{
        BUILD_VARS_LEFT_OUT, Path, Seaweed, Server, TcpListener, exited, failures_dir, free_port,
        keep, ready, server_build,
    };

    // Regression: a port chosen free and taken by another process before allmend-server bound it
    // failed the case ("exited before it was ready"); it is now started on another port.
    // Regression (task app-sync/19, 2026-12-22): a port from port 0 could be given to a container's
    // published port before the server bound it; the server then answered the case's S3 requests.
    // The ports come from below every system's ephemeral range, where those come from.
    #[test]
    fn ports_come_from_outside_the_ephemeral_range() {
        let ephemeral = TcpListener::bind("127.0.0.1:0")
            .and_then(|l| l.local_addr())
            .map(|a| a.port());
        let ephemeral = ephemeral.unwrap_or_else(|e| panic!("bind: {e}"));
        for _ in 0..200 {
            let port = free_port();
            assert!(super::PORTS.contains(&port), "{port}");
            assert!(
                port < ephemeral,
                "{port} is not below the ephemeral port {ephemeral}"
            );
        }
    }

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

    // Regression (task app-sync/19): the coverage run's rustc wrapper (`RUSTC_WRAPPER`, with
    // cargo-llvm-cov's own variables) reached the server's build, which then came out instrumented
    // and stayed so for every later run (cargo does not count the wrapper in its fingerprint).
    #[test]
    fn the_server_is_built_without_the_test_runs_build_settings() {
        let coverage = [
            "__CARGO_LLVM_COV_RUSTC_WRAPPER",
            "__CARGO_LLVM_COV_RUSTC_WRAPPER_RUSTFLAGS",
            "CARGO_LLVM_COV_TARGET_DIR",
        ];
        let vars = coverage
            .iter()
            .chain(&["PATH"])
            .map(std::ffi::OsString::from);
        let build = server_build(Path::new("."), Path::new("e2e"), vars);
        let removed: Vec<String> = build
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .map(|(key, _)| key.to_string_lossy().into_owned())
            .collect();
        for var in BUILD_VARS_LEFT_OUT.iter().chain(&coverage) {
            assert!(
                removed.iter().any(|r| r == var),
                "{var} reaches the build: {removed:?}"
            );
        }
        assert!(removed.contains(&"RUSTC_WRAPPER".to_owned()));
        assert!(!removed.contains(&"PATH".to_owned()));
        let target = build
            .get_envs()
            .find(|(key, _)| *key == "CARGO_TARGET_DIR")
            .and_then(|(_, value)| value);
        assert_eq!(target, Some(std::ffi::OsStr::new("e2e")));
    }

    // Task app-sync/19: an exit before it was ready failed a case once and its log was lost with
    // the test's output. The report is now kept in a file of its own, named in the panic, with
    // the test, the status, whether the binary was replaced, the config and the log.
    #[test]
    fn an_exit_before_ready_is_kept_in_a_file_that_names_it() {
        // A config without `[storage]`: allmend-server refuses it and exits at once.
        let port = free_port();
        let Err(caught) = std::panic::catch_unwind(|| Server::try_start(&|_| String::new(), port))
        else {
            panic!("a server without storage exited, and that fails the case");
        };
        let message = caught.downcast_ref::<String>().cloned().unwrap_or_default();
        assert!(message.contains("before it was ready"), "{message}");
        let kept = message
            .split_once("kept in ")
            .and_then(|(_, rest)| rest.split_once(") before"))
            .map_or_else(
                || panic!("no file named: {message}"),
                |(path, _)| std::path::PathBuf::from(path),
            );
        assert!(kept.starts_with(failures_dir()), "{}", kept.display());
        let report = std::fs::read_to_string(&kept).unwrap_or_else(|e| panic!("{e}"));
        std::fs::remove_file(&kept).unwrap_or_else(|e| panic!("{e}"));
        for part in [
            "allmend-server exited (exit status: 2)",
            "test: server::tests::an_exit_before_ready_is_kept_in_a_file_that_names_it",
            "as this test process built it",
            &format!("listen = \"127.0.0.1:{port}\""),
            "missing field `storage`",
        ] {
            assert!(report.contains(part), "{part} missing from: {report}");
        }
    }

    // Review finding test-support#3: a report that cannot be written said only that, in a panic
    // of its own, and the server's status and log never reached the test's output. It is now a
    // note in the message that carries them.
    #[test]
    fn a_report_that_cannot_be_written_is_a_note_not_a_panic() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let blocker = dir.path().join("a-file");
        std::fs::write(&blocker, "").unwrap_or_else(|e| panic!("{e}"));
        let note = keep(&blocker.join("failures/report.log"), "the log");
        assert!(note.starts_with("not kept in "), "{note}");
        let file = dir.path().join("failures/report.log");
        assert_eq!(
            keep(&file, "the log"),
            format!("kept in {}", file.display())
        );
        assert_eq!(
            std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{e}")),
            "the log"
        );
    }
}
