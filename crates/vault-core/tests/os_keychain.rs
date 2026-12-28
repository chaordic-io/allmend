// SPDX-License-Identifier: AGPL-3.0-or-later
//! The OS keychain against a real Secret Service (R-3.3.61; decision
//! 2026-12-28-the-keychain-moves-from-keyring-3-to-keyring-core-and-its-os): gnome-keyring on a
//! private session bus of the test's own, never the user's.
//!
//! The regression the move from keyring 3 (RUSTSEC-2026-0724) must not bring: a sign-in kept by
//! 0.1.x is still found, replaced in place and deleted, so nobody is signed out by the update.
//!
//! `OsKeychain` reaches the bus named by `DBUS_SESSION_BUS_ADDRESS`, and the workspace forbids the
//! `unsafe` that setting it in this process needs, so the test runs itself again as a child with
//! the private bus in its environment (`CHILD`).
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use secret_service::EncryptionType;
use secret_service::blocking::SecretService;
use vault_core::sync::account::{KEYCHAIN_SERVICE, Keychain, OsKeychain};

/// Set in the child run, which talks to the private bus.
const CHILD: &str = "ALLMEND_TEST_OS_KEYCHAIN_CHILD";
const SERVER: &str = "https://sync.example.com";
const OTHER_SERVER: &str = "https://other.example.com";

/// A session bus with gnome-keyring's Secret Service on it, its login collection unlocked; both
/// end with the value.
struct PrivateSecretService {
    address: String,
    processes: Vec<Child>,
    _home: tempfile::TempDir,
}

impl PrivateSecretService {
    fn start() -> Self {
        let home = tempfile::tempdir().unwrap();
        let run = home.path().join("run");
        std::fs::create_dir(&run).unwrap();
        let env = |cmd: &mut Command| {
            cmd.env_clear()
                .env("PATH", std::env::var_os("PATH").unwrap_or_default())
                .env("HOME", home.path())
                .env("XDG_DATA_HOME", home.path().join("data"))
                .env("XDG_RUNTIME_DIR", &run);
        };
        let mut bus = Command::new("dbus-daemon");
        env(&mut bus);
        let mut bus = bus
            .args(["--session", "--nofork", "--print-address=1"])
            .arg(format!("--address=unix:path={}", run.join("bus").display()))
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("dbus-daemon (package dbus; sh scripts/setup.sh installs it)");
        let mut address = String::new();
        BufReader::new(bus.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();
        let address = address.trim().to_owned();
        assert!(
            address.starts_with("unix:"),
            "dbus-daemon printed {address:?}"
        );
        let mut keyring = Command::new("gnome-keyring-daemon");
        env(&mut keyring);
        let mut keyring = keyring
            .args(["--foreground", "--unlock", "--components=secrets"])
            .env("DBUS_SESSION_BUS_ADDRESS", &address)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect(
                "gnome-keyring-daemon (package gnome-keyring; sh scripts/setup.sh installs it)",
            );
        // The login collection's password, read until end of input.
        keyring.stdin.take().unwrap().write_all(b"test").unwrap();
        let this = Self {
            address,
            processes: vec![keyring, bus],
            _home: home,
        };
        this.wait_ready(&run);
        this
    }

    /// Until gnome-keyring owns the Secret Service's name and answers with its default (login)
    /// collection. The name is asked about first: a call to it unowned would have the bus start
    /// another gnome-keyring from its service file.
    fn wait_ready(&self, run: &Path) {
        let ask = |args: &[&str]| {
            Command::new("dbus-send")
                .env("DBUS_SESSION_BUS_ADDRESS", &self.address)
                .env("XDG_RUNTIME_DIR", run)
                .args(["--session", "--print-reply"])
                .args(args)
                .output()
                .map_or_else(
                    |_| String::new(),
                    |o| String::from_utf8_lossy(&o.stdout).into_owned(),
                )
        };
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let owned = ask(&[
                "--dest=org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus.NameHasOwner",
                "string:org.freedesktop.secrets",
            ])
            .contains("boolean true");
            if owned
                && ask(&[
                    "--dest=org.freedesktop.secrets",
                    "/org/freedesktop/secrets",
                    "org.freedesktop.Secret.Service.ReadAlias",
                    "string:default",
                ])
                .contains("/collection/login")
            {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "gnome-keyring didn't come up on {}",
                self.address
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

impl Drop for PrivateSecretService {
    fn drop(&mut self) {
        for p in &mut self.processes {
            let _ = p.kill(); // best effort: the process may have ended already
            let _ = p.wait(); // reaps it; nothing to report if it was gone
        }
    }
}

#[test]
fn a_sign_in_kept_by_keyring_3_is_found_replaced_and_deleted() {
    if std::env::var_os(CHILD).is_some() {
        child();
        return;
    }
    let service = PrivateSecretService::start();
    let out = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "a_sign_in_kept_by_keyring_3_is_found_replaced_and_deleted",
        ])
        .args(["--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .env("DBUS_SESSION_BUS_ADDRESS", &service.address)
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "{text}");
    assert!(text.contains("1 passed"), "the child ran no test: {text}");
}

/// The attributes keyring 3.6 gave an entry (its `secret_service.rs`, `new_with_target` with no
/// target), and the label it wrote.
fn keyring_3_item(ss: &SecretService<'_>, server: &str, secret: &str) {
    let attributes = HashMap::from([
        ("service", KEYCHAIN_SERVICE),
        ("username", server),
        ("target", "default"),
        ("application", "rust-keyring"),
    ]);
    let label = format!(
        "keyring-rs v3.6.3 for target 'default', service '{KEYCHAIN_SERVICE}', user '{server}'"
    );
    ss.get_default_collection()
        .unwrap()
        .create_item(&label, attributes, secret.as_bytes(), false, "text/plain")
        .unwrap();
}

/// The items kept for `server`, by the attributes every version of the app sets.
fn items(ss: &SecretService<'_>, server: &str) -> Vec<String> {
    let found = ss
        .search_items(HashMap::from([
            ("service", KEYCHAIN_SERVICE),
            ("username", server),
        ]))
        .unwrap();
    assert!(found.locked.is_empty(), "the login collection is unlocked");
    found
        .unlocked
        .iter()
        .map(|i| String::from_utf8(i.get_secret().unwrap()).unwrap())
        .collect()
}

fn child() {
    let ss = SecretService::connect(EncryptionType::Dh).unwrap();
    keyring_3_item(&ss, SERVER, "token-from-0.1.6");
    let keychain = OsKeychain::new();

    // Found: a 0.1.x sign-in is read after the update.
    assert_eq!(keychain.get(SERVER).as_deref(), Some("token-from-0.1.6"));
    assert_eq!(keychain.get(OTHER_SERVER), None);

    // Replaced in place: one item, the new token (a second item would make every later lookup
    // ambiguous, and so fail).
    assert!(keychain.set(SERVER, "token-after-0.2.0"));
    assert_eq!(items(&ss, SERVER), ["token-after-0.2.0"]);
    assert_eq!(keychain.get(SERVER).as_deref(), Some("token-after-0.2.0"));

    // A new server's sign-in is kept beside it.
    assert!(keychain.set(OTHER_SERVER, "other"));
    assert_eq!(keychain.get(OTHER_SERVER).as_deref(), Some("other"));

    // Deleted, and deleting what isn't there is done too.
    assert!(keychain.delete(SERVER));
    assert_eq!(items(&ss, SERVER), Vec::<String>::new());
    assert_eq!(keychain.get(SERVER), None);
    assert!(keychain.delete(SERVER));
    assert_eq!(keychain.get(OTHER_SERVER).as_deref(), Some("other"));
}
