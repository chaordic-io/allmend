// SPDX-License-Identifier: AGPL-3.0-or-later
//! Test harnesses shared by the crates' integration tests (dev-dependency only, never in a shipped
//! binary): containers under Docker or Podman ([`Container`]), `SeaweedFS` ([`Seaweed`]) and
//! Postgres ([`Postgres`]) in them, an `allmend-server` process ([`Server`]), a JSON request helper
//! ([`api`]), a fault-injecting proxy in front of a store ([`Proxy`]), a TLS server whose certificate a
//! test changes (`TlsProxy`, feature `tls`), and PDFs ([`pdf`]). Everything but the
//! proxy is blocking; async tests call it through `spawn_blocking`. [`bench`] times the
//! release-build benchmarks.
//!
//! These tests never skip: without a working container engine they fail (E5).

pub mod bench;
mod engine;
pub mod pdf;
mod postgres;
mod proxy;
mod seaweed;
mod server;
#[cfg(feature = "tls")]
mod tls;

pub use engine::{
    Container, ContainerSpec, Engine, accepts, answers_http, answers_http_from, engine,
    speaks_postgres,
};
pub use postgres::{PASSWORD as POSTGRES_PASSWORD, POSTGRES_IMAGE, Postgres};
pub use proxy::Proxy;
pub use seaweed::{ACCESS_KEY, BUCKET, S3_PORT, SEAWEEDFS_IMAGE, SECRET_KEY, Seaweed};
pub use server::{Server, is_error_line, server_binary};
#[cfg(feature = "tls")]
pub use tls::{TlsProxy, fingerprint_of};

pub use reqwest::Method;
use serde_json::Value;

/// The sorted field names `v` serializes to: tests compare them with the TypeScript shapes
/// the clients declare.
///
/// # Panics
/// When `v` does not serialize to a JSON object.
#[must_use]
pub fn json_fields(v: &impl serde::Serialize) -> Vec<String> {
    let value = serde_json::to_value(v).unwrap_or_else(|e| panic!("does not serialize: {e}"));
    let Value::Object(fields) = value else {
        panic!("not a JSON object: {value}");
    };
    let mut keys: Vec<String> = fields.keys().cloned().collect();
    keys.sort();
    keys
}

/// Sends a JSON request (with a bearer token if given) and returns the JSON answer; fails the
/// test on a non-success status, showing the body.
///
/// # Panics
/// When the request fails or the server answers with an error status.
#[allow(clippy::must_use_candidate)] // Many calls are made only for their effect (a sign-up).
pub fn api(method: Method, url: &str, token: Option<&str>, body: &Value) -> Value {
    let mut request = reqwest::blocking::Client::new()
        .request(method, url)
        .json(body);
    if let Some(t) = token {
        request = request.bearer_auth(t);
    }
    let response = request.send().unwrap_or_else(|e| panic!("{url}: {e}"));
    let status = response.status();
    let body: Value = response.json().unwrap_or(Value::Null);
    assert!(status.is_success(), "{url}: {status} {body}");
    body
}

/// Signs up `email` on the server at `url`, logs in, and creates a vault named `name`: the
/// account's device token and the vault's id.
///
/// # Panics
/// When a request fails, or when the login answer has no `token` or the created vault's answer
/// no `vault.id` (so contract drift fails here, not later in a clone or sync).
#[must_use]
pub fn owner_with_vault(url: &str, email: &str, password: &str, name: &str) -> (String, String) {
    api(
        Method::POST,
        &format!("{url}/auth/signup"),
        None,
        &serde_json::json!({"email": email, "password": password}),
    );
    let login = api(
        Method::POST,
        &format!("{url}/auth/login"),
        None,
        &serde_json::json!({"email": email, "password": password, "device_name": "setup"}),
    );
    let token = login["token"]
        .as_str()
        .unwrap_or_else(|| panic!("login answer has no token: {login}"))
        .to_owned();
    let created = api(
        Method::POST,
        &format!("{url}/vaults"),
        Some(&token),
        &serde_json::json!({ "name": name }),
    );
    let vault = created["vault"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("created vault's answer has no vault.id: {created}"))
        .to_owned();
    (token, vault)
}

/// The environment that keeps a spawned `allmend` from the host account's own data: `HOME`,
/// `XDG_DATA_HOME` and `LOCALAPPDATA` all pointing at a folder that does not exist, so it reads
/// no device the desktop app made on this computer (R-3.3.115) and no credentials from the
/// home folder. Give it right after `Command::new`, so a test's own variables win.
#[must_use]
pub fn no_user_data() -> [(&'static str, std::path::PathBuf); 3] {
    let none = std::env::temp_dir().join("allmend-tests-no-user-data");
    [
        ("HOME", none.clone()),
        ("XDG_DATA_HOME", none.clone()),
        ("LOCALAPPDATA", none),
    ]
}

/// The lines of a `tracing` text log (the `fmt` layer's default format: time, level, target,
/// message; ANSI colours allowed) that are at error level, for tests that fail on error logs
/// they did not expect (E9). A message that merely contains `ERROR` does not count.
#[must_use]
pub fn error_log_lines(log: &str) -> Vec<&str> {
    log_lines_at(log, "ERROR")
}

/// The lines of a `tracing` text log, as [`error_log_lines`] reads it, at warning level.
#[must_use]
pub fn warn_log_lines(log: &str) -> Vec<&str> {
    log_lines_at(log, "WARN")
}

/// Asserts that `log` (as [`error_log_lines`] reads it) holds one warning, which contains
/// `text`, and no error (E9).
///
/// # Panics
/// When it does not.
pub fn assert_one_warning(log: &str, text: &str) {
    let warnings = warn_log_lines(log);
    assert!(
        warnings.len() == 1 && warnings[0].contains(text),
        "expected one warning with `{text}`: {log}"
    );
    assert_eq!(error_log_lines(log), Vec::<&str>::new(), "{log}");
}

fn log_lines_at<'a>(log: &'a str, level: &str) -> Vec<&'a str> {
    log.lines()
        .filter(|line| {
            let plain = strip_ansi(line);
            let mut words = plain.split_whitespace();
            // The level is the first or (after the timestamp) the second word.
            let first = words.next();
            first == Some(level) || words.next() == Some(level)
        })
        .collect()
}

/// A log writer into a shared buffer, for tests that read back what was logged: hand clones
/// of it to a `tracing` subscriber (`move || buffer.clone()` is a `MakeWriter`).
#[derive(Clone, Default, Debug)]
pub struct LogBuffer(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

impl LogBuffer {
    /// Everything written so far, without terminal colours, so fields can be matched as text.
    #[must_use]
    pub fn text(&self) -> String {
        let bytes = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        strip_ansi(&String::from_utf8_lossy(&bytes))
    }
}

impl std::io::Write for LogBuffer {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// `text` without ANSI escape sequences (`ESC [ … letter`).
fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for d in chars.by_ref() {
                if d.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// `git` in `cwd` with `home` as its home, no system or global config of the person's and no
/// inherited `GIT_*` variable, so the person's git config is never read, no other repository
/// (an inherited `GIT_DIR`, `GIT_WORK_TREE` or `GIT_INDEX_FILE`) is touched, and commits need no
/// identity of theirs (the git tests of R-3.3.119 to R-3.3.122).
#[must_use]
pub fn git_command(home: &std::path::Path, cwd: &std::path::Path) -> std::process::Command {
    let mut cmd = std::process::Command::new("git");
    isolate_git(&mut cmd, home, cwd, std::env::vars_os().map(|(key, _)| key));
    cmd
}

/// Removes every `inherited` variable whose name starts with `GIT_` from `cmd`, then sets the
/// home, config and identity `git_command` documents.
fn isolate_git(
    cmd: &mut std::process::Command,
    home: &std::path::Path,
    cwd: &std::path::Path,
    inherited: impl IntoIterator<Item = std::ffi::OsString>,
) {
    for key in inherited {
        if key.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(key);
        }
    }
    cmd.current_dir(cwd)
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("GIT_CONFIG_GLOBAL", home.join(".gitconfig"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com");
}

#[cfg(test)]
mod tests {
    use super::{
        LogBuffer, assert_one_warning, error_log_lines, isolate_git, json_fields, warn_log_lines,
    };

    // The git tests of R-3.3.119 to R-3.3.122: an inherited `GIT_DIR` would point `git init` at
    // another repository, an inherited `GIT_CONFIG_GLOBAL` would read the person's config.
    #[test]
    fn git_ignores_inherited_git_variables() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let home = dir.path().join("home");
        let repo = dir.path().join("repo");
        let elsewhere = dir.path().join("elsewhere");
        for d in [&home, &repo, &elsewhere] {
            std::fs::create_dir_all(d).unwrap_or_else(|e| panic!("{e}"));
        }
        let leaked = dir.path().join("leaked.gitconfig");
        std::fs::write(&leaked, "[user]\n\tname = Leaked\n").unwrap_or_else(|e| panic!("{e}"));
        let inherited = [
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_INDEX_FILE",
            "GIT_CONFIG_GLOBAL",
        ];
        let git = |args: &[&str]| {
            let mut cmd = std::process::Command::new("git");
            cmd.env("GIT_DIR", elsewhere.join(".git"))
                .env("GIT_WORK_TREE", &elsewhere)
                .env("GIT_INDEX_FILE", elsewhere.join("index"))
                .env("GIT_CONFIG_GLOBAL", &leaked);
            isolate_git(&mut cmd, &home, &repo, inherited.map(Into::into));
            cmd.args(args).output().unwrap_or_else(|e| panic!("{e}"))
        };
        assert!(git(&["init", "--quiet"]).status.success());
        assert!(repo.join(".git").is_dir());
        assert!(!elsewhere.join(".git").exists());
        let name = git(&["config", "--global", "user.name"]);
        assert!(!name.status.success(), "{name:?}");
    }

    #[test]
    fn a_log_buffer_shares_what_its_clones_write_without_colours() {
        use std::io::Write as _;
        let buffer = LogBuffer::default();
        let mut writer = buffer.clone();
        writer
            .write_all(b"\x1b[31mERROR\x1b[0m boom\n")
            .unwrap_or_else(|e| panic!("{e}"));
        writer.flush().unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(buffer.text(), "ERROR boom\n");
    }

    #[test]
    fn error_log_lines_finds_error_levels_only() {
        let log = "2026-11-26T10:00:00Z ERROR vault: history append failed\n\
                   2026-11-26T10:00:00Z  WARN vault: an ERROR in a message\n\
                   \u{1b}[2m2026-11-26T10:00:00Z\u{1b}[0m \u{1b}[31mERROR\u{1b}[0m x: boom\n\
                   warning: no OS keychain\n";
        assert_eq!(error_log_lines(log).len(), 2);
        assert_eq!(error_log_lines("error: not found\n"), Vec::<&str>::new());
        assert_eq!(warn_log_lines(log).len(), 1);
    }

    #[test]
    fn assert_one_warning_accepts_one_warning_with_the_text() {
        assert_one_warning(
            "2026-11-26T10:00:00Z  WARN x: compaction failed\n",
            "compaction",
        );
    }

    #[test]
    #[should_panic(expected = "expected one warning")]
    fn assert_one_warning_rejects_a_missing_warning() {
        assert_one_warning(
            "2026-11-26T10:00:00Z  INFO x: compaction failed\n",
            "compaction",
        );
    }

    #[test]
    #[should_panic(expected = "ERROR")]
    fn assert_one_warning_rejects_an_error_besides() {
        assert_one_warning(
            "2026-11-26T10:00:00Z  WARN x: compaction failed\n2026-11-26T10:00:00Z ERROR x: boom\n",
            "compaction",
        );
    }

    #[derive(serde::Serialize)]
    struct Shape {
        zeta: u8,
        #[serde(rename = "alphaBeta")]
        alpha: bool,
    }

    #[test]
    fn json_fields_lists_the_serialized_names_sorted() {
        let shape = Shape {
            zeta: 1,
            alpha: true,
        };
        assert_eq!(json_fields(&shape), ["alphaBeta", "zeta"]);
    }

    #[test]
    #[should_panic(expected = "not a JSON object")]
    fn json_fields_rejects_a_value_that_is_not_an_object() {
        let _ = json_fields(&[1, 2]);
    }
}
