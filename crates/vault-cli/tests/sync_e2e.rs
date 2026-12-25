// SPDX-License-Identifier: AGPL-3.0-or-later
//! End to end (E5): the `allmend` binary's server commands against a real `allmend-server` (built from
//! this workspace, SQLite accounts) on a real S3 store (`SeaweedFS`), through
//! `test-support`. Docker or Podman is required; this test never skips.

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use std::fs;
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use test_support::{Method, Seaweed, Server, TlsProxy, api, fingerprint_of};
use vault_core::sync::account::AccountStore;

const BIN: &str = env!("CARGO_BIN_EXE_allmend");
const EMAIL: &str = "owner@example.com";
const PASSWORD: &str = "correct horse battery";

/// Runs `allmend` with the keychain off and the user's config folder in `home`.
fn vault(home: &Path, args: &[&str]) -> Output {
    Command::new(BIN)
        .envs(test_support::no_user_data())
        .args(args)
        .env("ALLMEND_KEYRING", "off")
        .env("XDG_CONFIG_HOME", home)
        .env("ALLMEND_PASSWORD", PASSWORD)
        .env("ALLMEND_LOG", "error")
        .output()
        .unwrap()
}

/// Runs a command that must succeed without logging an error it did not expect (E9).
fn ok(home: &Path, args: &[&str]) -> String {
    let o = vault(home, args);
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(
        o.status.success(),
        "{args:?}: {}{stderr}",
        String::from_utf8_lossy(&o.stdout),
    );
    let errors = test_support::error_log_lines(&stderr);
    assert!(errors.is_empty(), "{args:?} logged errors: {errors:#?}");
    String::from_utf8(o.stdout).unwrap()
}

/// Starts `allmend watch` and waits until it says it is watching; returns the child, its printed
/// lines and the lines read so far.
fn start_watch(
    home: &Path,
    args: &[&str],
) -> (std::process::Child, mpsc::Receiver<String>, Vec<String>) {
    let mut watch = Command::new(BIN)
        .envs(test_support::no_user_data())
        .args(args)
        .env("ALLMEND_KEYRING", "off")
        .env("XDG_CONFIG_HOME", home)
        .env("ALLMEND_LOG", "error")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let lines = stdout_lines(&mut watch);
    let mut seen = Vec::new();
    wait_for(&lines, &mut seen, |l| l.starts_with("Watching "));
    (watch, lines, seen)
}

/// The lines a child prints on stdout, read on a thread as they come.
fn stdout_lines(child: &mut std::process::Child) -> mpsc::Receiver<String> {
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    rx
}

/// Waits, up to a deadline, for a printed line that `wanted` accepts; keeps every line read in
/// `seen`. A readiness signal instead of a fixed sleep, so a slow machine only waits longer.
fn wait_for(lines: &mpsc::Receiver<String>, seen: &mut Vec<String>, wanted: impl Fn(&str) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match lines.recv_timeout(left) {
            Ok(line) => {
                let found = wanted(&line);
                seen.push(line);
                if found {
                    return;
                }
            }
            Err(e) => panic!("the line never came ({e}); printed: {seen:#?}"),
        }
    }
}

/// The rest of what a stopped child printed.
fn rest(lines: &mpsc::Receiver<String>, seen: &mut Vec<String>) -> String {
    while let Ok(line) = lines.recv_timeout(Duration::from_secs(10)) {
        seen.push(line);
    }
    let mut all = seen.join("\n");
    all.push('\n');
    all
}

/// Runs a command that must succeed and returns what it printed on stderr.
fn ok_stderr(home: &Path, args: &[&str]) -> String {
    let o = vault(home, args);
    let stderr = String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(o.status.success(), "{args:?}: {stderr}");
    stderr
}

/// Asserts the `note:` line of a login deleted from the vault's `old` file (R-3.3.61).
fn assert_removed(stderr: &str, old: &Path) {
    assert!(
        stderr.contains(&format!(
            "note: removed an old sync login from the vault folder ({}) for safety: agents \
             working there can read and replace it; logins are kept outside the vault folder",
            old.display()
        )),
        "{stderr}"
    );
}

fn code(home: &Path, args: &[&str]) -> i32 {
    vault(home, args).status.code().unwrap_or(-1)
}

#[test]
#[allow(clippy::too_many_lines)] // one scenario against one server, step by step
fn r_3_3_61_login_clone_sync_watch_and_tokens_against_allmend_server() {
    // R-3.3.61 R-3.3.62 R-3.3.63 R-3.3.64 R-3.3.65 R-3.3.66 R-3.3.53
    let store = Seaweed::start(false);
    let server = Server::start(&store, &format!("cli-{}", std::process::id()));
    let url = server.url.clone();
    let (admin_token, vault_id) = test_support::owner_with_vault(&url, EMAIL, PASSWORD, "Shared");

    let home = tempfile::tempdir().unwrap();
    let home_dir = home.path();
    let laptop = tempfile::tempdir().unwrap();
    let a = laptop.path().to_str().unwrap().to_owned();

    // Errors before anything is set up.
    assert_eq!(code(home_dir, &["--vault", &a, "sync"]), 3);
    ok(home_dir, &["init", &a, "--name", "Shared"]);
    assert_eq!(code(home_dir, &["--vault", &a, "sync"]), 1);
    assert_eq!(
        code(home_dir, &["--vault", &a, "remote", "add", "not-a-url/x"]),
        1
    );
    let wrong = Command::new(BIN)
        .envs(test_support::no_user_data())
        .args(["--vault", &a, "login", &url, "--email", EMAIL])
        .env("ALLMEND_KEYRING", "off")
        .env("XDG_CONFIG_HOME", home_dir)
        .env("ALLMEND_PASSWORD", "wrong")
        .output()
        .unwrap();
    assert_eq!(wrong.status.code(), Some(1));
    // The refusal carries the server's own words (its problem+json title).
    let said = String::from_utf8_lossy(&wrong.stderr);
    assert!(said.contains("Wrong email or password."), "{said}");
    assert!(!said.trim_end().ends_with("answered 401:"), "{said}");
    assert_eq!(
        code(
            home_dir,
            &[
                "--vault",
                &a,
                "login",
                "http://127.0.0.1:9",
                "--email",
                EMAIL
            ]
        ),
        6
    );

    // Login inside the vault: no keychain here, so the user's credentials file, mode 0600, and
    // nothing in the vault folder, where agents work (R-3.3.61; until decision
    // 2026-11-29-wayland-gets-allmend-add-gui-and-the-cli-token-leaves-the-va the token went to the
    // vault's `.allmend/local/credentials`).
    let o = vault(
        home_dir,
        &[
            "--vault",
            &a,
            "login",
            &format!("{url}/"),
            "--email",
            EMAIL,
            "--device-name",
            "laptop",
        ],
    );
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(String::from_utf8_lossy(&o.stderr).starts_with("warning: no OS keychain"));
    assert!(!laptop.path().join(".allmend/local/credentials").exists());
    let creds = home_dir.join("allmend/credentials");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&creds).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    let stored: Value = serde_json::from_str(&fs::read_to_string(&creds).unwrap()).unwrap();
    assert_eq!(stored[&url]["device_name"], "laptop");
    // The account is listed in `accounts.json` beside it, without the token, so the desktop app
    // shows this sign-in (R-3.3.61, R-3.4.32).
    let listed: Value =
        serde_json::from_str(&fs::read_to_string(home_dir.join("allmend/accounts.json")).unwrap())
            .unwrap();
    assert_eq!(
        listed["servers"][&url]["account"],
        json!({
            "email": EMAIL,
            "device_id": stored[&url]["device_id"],
            "device_name": "laptop",
        })
    );
    assert!(!listed.to_string().contains("token"), "{listed}");
    let laptop_token = stored[&url]["token"].as_str().unwrap().to_owned();

    // Attach, write, sync.
    let remote = format!("{url}/{vault_id}");
    assert_eq!(
        ok(home_dir, &["--vault", &a, "remote", "add", &remote]),
        format!("Remote set to {remote}\n")
    );
    assert_eq!(
        code(home_dir, &["--vault", &a, "remote", "add", &remote]),
        1
    );
    ok(home_dir, &["--vault", &a, "add", "Hello from the laptop"]);
    let out = ok(home_dir, &["--vault", &a, "sync"]);
    assert!(out.starts_with("Synced at rev "), "{out}");
    let v: Value = serde_json::from_str(&ok(home_dir, &["--vault", &a, "--json", "sync"])).unwrap();
    assert_eq!(v["pushed"], 0);

    // Clone on a second device: login without a vault keeps the token in the user's file.
    ok(
        home_dir,
        &["login", &url, "--email", EMAIL, "--device-name", "desk"],
    );
    assert!(home_dir.join("allmend/credentials").is_file());
    // Logging in again replaces this computer's sign-in and revokes the earlier token
    // (R-3.4.32; the app's sign-in does the same).
    let earlier = reqwest::blocking::Client::new()
        .get(format!("{url}/me"))
        .bearer_auth(&laptop_token)
        .send()
        .unwrap();
    assert_eq!(earlier.status().as_u16(), 401);
    let desk = tempfile::tempdir().unwrap();
    let b = desk.path().join("shared");
    let bs = b.to_str().unwrap().to_owned();
    let out = ok(home_dir, &["clone", &remote, &bs]);
    assert!(
        out.starts_with(&format!("Cloned into {bs}\nSynced at rev ")),
        "{out}"
    );
    assert!(
        fs::read_to_string(b.join("Inbox.md"))
            .unwrap()
            .contains("Hello from the laptop")
    );
    assert_eq!(
        fs::read(b.join(".allmend/config.toml")).unwrap(),
        fs::read(laptop.path().join(".allmend/config.toml")).unwrap()
    );
    // R-3.3.63: the clone holds no copy of the login (decision 2026-11-29-wayland-gets-…).
    assert!(!b.join(".allmend/local/credentials").exists());
    assert_eq!(code(home_dir, &["clone", &remote, &bs]), 1);
    assert_eq!(
        code(
            home_dir,
            &[
                "clone",
                "http://127.0.0.1:1/zzz",
                &desk.path().join("x").display().to_string()
            ]
        ),
        1
    );

    // A clone whose first sync fails is left set up, and says how to finish it (R-3.3.63): here
    // the stored device id is broken, which only the sync notices.
    let user_file = home_dir.join("allmend/credentials");
    let good = fs::read_to_string(&user_file).unwrap();
    let mut broken: Value = serde_json::from_str(&good).unwrap();
    broken[&url]["device_id"] = json!("");
    fs::write(&user_file, broken.to_string()).unwrap();
    let half = desk.path().join("half");
    let o = vault(home_dir, &["clone", &remote, half.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(
        stderr.contains(&format!(
            "the vault is set up; run `allmend sync` in {} to finish",
            half.display()
        )),
        "{stderr}"
    );
    assert!(half.join(".allmend/local/remote.json").is_file());
    fs::write(&user_file, &good).unwrap();
    let out = ok(home_dir, &["--vault", half.to_str().unwrap(), "sync"]);
    assert!(out.starts_with("Synced at rev "), "{out}");

    // R-3.3.61: a login an earlier version kept in the vault (`.allmend/local/credentials`) is
    // deleted unread on first use, never imported. Until decision
    // 2026-12-02-the-cli-s-device-token-never-lives-in-a-vault-folder-an-old- was changed it was
    // moved to the user's file: an agent in the vault could plant a token for an account it
    // controls there and have it installed user-wide. Regression: a planted file, here a valid
    // login, with no login stored outside, is deleted and not stored; the command asks for a login.
    let old_file = half.join(".allmend/local/credentials");
    let good_json: Value = serde_json::from_str(&good).unwrap();
    fs::write(&old_file, &good).unwrap();
    fs::remove_file(&user_file).unwrap();
    let o = vault(home_dir, &["--vault", half.to_str().unwrap(), "sync"]);
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(1), "{stderr}");
    assert_removed(&stderr, &old_file);
    assert!(
        stderr.contains(&format!(
            "not logged in to {url}: the old sync login in the vault folder was removed for \
             safety and is not used; run `allmend login {url}` once"
        )),
        "{stderr}"
    );
    assert!(!old_file.exists());
    assert!(
        !user_file.exists(),
        "the vault's login was stored user-wide"
    );
    fs::write(&user_file, &good).unwrap();
    // With a login stored outside: the vault's file (here another account's token) is deleted,
    // the stored login is kept and used.
    let mut planted: Value = good_json.clone();
    planted[&url]["token"] = json!("planted");
    fs::write(&old_file, planted.to_string()).unwrap();
    let stderr = ok_stderr(home_dir, &["--vault", half.to_str().unwrap(), "sync"]);
    assert_removed(&stderr, &old_file);
    assert!(!old_file.exists());
    let kept: Value = serde_json::from_str(&fs::read_to_string(&user_file).unwrap()).unwrap();
    assert_eq!(kept[&url], good_json[&url]);
    // A file that cannot be parsed is deleted the same way: it is never read.
    fs::write(&old_file, "{ not json").unwrap();
    let stderr = ok_stderr(home_dir, &["--vault", half.to_str().unwrap(), "sync"]);
    assert_removed(&stderr, &old_file);
    assert!(!old_file.exists());
    assert!(
        fs::read_to_string(half.join("Inbox.md"))
            .unwrap()
            .contains("Hello from the laptop")
    );

    // An agent token for this vault.
    let v: Value = serde_json::from_str(&ok(
        home_dir,
        &[
            "--vault",
            &bs,
            "--json",
            "token",
            "create",
            "--name",
            "claude-laptop",
            "--role",
            "viewer",
        ],
    ))
    .unwrap();
    assert!(v["token"].as_str().is_some_and(|t| !t.is_empty()), "{v}");
    let text = ok(
        home_dir,
        &["--vault", &bs, "token", "create", "--name", "claude-desk"],
    );
    assert!(text.starts_with("Created agent token claude-desk (editor). It is shown only once:\n"));
    assert_eq!(
        code(
            home_dir,
            &[
                "--vault", &bs, "token", "create", "--name", "x", "--role", "owner"
            ]
        ),
        1
    );
    assert_eq!(
        code(
            home_dir,
            &["--vault", &bs, "token", "create", "--name", "bad name!"]
        ),
        1
    );
    let tokens = api(
        Method::GET,
        &format!("{url}/agent-tokens"),
        Some(&admin_token),
        &json!({}),
    );
    assert_eq!(
        tokens.as_array().map_or_else(
            || tokens["agent_tokens"].as_array().map_or(0, Vec::len),
            Vec::len
        ),
        2,
        "{tokens}"
    );
    // R-3.3.61: an old vault file that cannot be deleted (here its folder is read-only) is a
    // warning, and the command still runs with the login stored outside; the vault's login is
    // never used or stored (decision 2026-12-02-the-cli-s-device-token-never-lives-in-a-vault-folder-an-old-).
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let local = half.join(".allmend/local");
        fs::write(&old_file, planted.to_string()).unwrap();
        fs::set_permissions(&local, fs::Permissions::from_mode(0o500)).unwrap();
        let o = vault(
            home_dir,
            &[
                "--vault",
                half.to_str().unwrap(),
                "token",
                "create",
                "--name",
                "half",
            ],
        );
        // Restored before any assertion, so the temporary folder can be removed on a failure.
        fs::set_permissions(&local, fs::Permissions::from_mode(0o700)).unwrap();
        let stderr = String::from_utf8_lossy(&o.stderr);
        assert!(o.status.success(), "{stderr}");
        assert!(
            stderr.contains(&format!(
                "warning: cannot remove an old sync login from the vault folder ({}): ",
                old_file.display()
            )) && stderr.contains("; it is not used; delete the file"),
            "{stderr}"
        );
        let kept: Value = serde_json::from_str(&fs::read_to_string(&user_file).unwrap()).unwrap();
        assert_eq!(kept[&url], good_json[&url]);
        fs::remove_file(&old_file).unwrap();
    }

    // Watch: an outside edit on the laptop is recorded as the watcher's actor and synced.
    let (mut watch, lines, mut seen) =
        start_watch(home_dir, &["--vault", &a, "watch", "--as", "agent:sandbox"]);
    fs::create_dir_all(laptop.path().join("notes")).unwrap();
    fs::write(
        laptop.path().join("notes/w.md"),
        "# Written while watching\n",
    )
    .unwrap();
    // The watcher reports the edit (after its debounce); a sync round may push it before that.
    wait_for(&lines, &mut seen, |l| l.contains("changed notes/w.md"));
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        ok(home_dir, &["--vault", &bs, "sync"]);
        if b.join("notes/w.md").is_file() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the watched edit never reached the server"
        );
        std::thread::sleep(Duration::from_millis(500));
    }
    let status = Command::new("kill")
        .args(["-INT", &watch.id().to_string()])
        .status()
        .unwrap();
    assert!(status.success());
    let waited = Instant::now();
    let exit = loop {
        if let Some(s) = watch.try_wait().unwrap() {
            break s;
        }
        assert!(
            waited.elapsed() < Duration::from_secs(20),
            "watch did not stop on Ctrl-C"
        );
        std::thread::sleep(Duration::from_millis(100));
    };
    assert!(exit.success());
    let printed = rest(&lines, &mut seen);
    assert!(
        printed.starts_with(&format!("Watching {a} and syncing\n"))
            && printed.contains("changed notes/w.md (agent:sandbox)")
            && printed.ends_with("Stopped\n"),
        "{printed}"
    );
    let history: Value = serde_json::from_str(&ok(
        home_dir,
        &["--vault", &a, "--json", "history", "--path", "notes/w.md"],
    ))
    .unwrap();
    assert_eq!(history["changes"][0]["actor"], "agent:sandbox");

    // A second, empty vault on the server: clone writes a default config and pushes it.
    let empty = api(
        Method::POST,
        &format!("{url}/vaults"),
        Some(&admin_token),
        &json!({"name": "Empty"}),
    );
    let empty_id = empty["vault"]["id"].as_str().unwrap().to_owned();
    let fresh = desk.path().join("fresh");
    let v: Value = serde_json::from_str(&ok(
        home_dir,
        &[
            "--json",
            "clone",
            &format!("{url}/{empty_id}"),
            fresh.to_str().unwrap(),
        ],
    ))
    .unwrap();
    assert_eq!(v["pushed"], 1, "{v}");
    assert!(
        fs::read_to_string(fresh.join(".allmend/config.toml"))
            .unwrap()
            .contains(&format!("name = \"{empty_id}\""))
    );
    // A token for named vaults.
    let v: Value = serde_json::from_str(&ok(
        home_dir,
        &[
            "--vault",
            &bs,
            "--json",
            "token",
            "create",
            "--name",
            "both",
            "--vault-id",
            &vault_id,
            "--vault-id",
            &empty_id,
        ],
    ))
    .unwrap();
    assert!(v["token"].is_string());

    // Login: the password from stdin; no email is a usage error.
    let mut child = Command::new(BIN)
        .envs(test_support::no_user_data())
        .args(["login", &url, "--email", EMAIL])
        .env("ALLMEND_KEYRING", "off")
        .env("XDG_CONFIG_HOME", home_dir)
        .env_remove("ALLMEND_PASSWORD")
        .env_remove("HOSTNAME")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "{PASSWORD}").unwrap();
    assert!(child.wait().unwrap().success());
    // R-3.3.61: without --device-name the device is named after the host, even where the
    // shell does not export HOSTNAME.
    #[cfg(target_os = "linux")]
    {
        let stored: Value = serde_json::from_str(
            &fs::read_to_string(home_dir.join("allmend/credentials")).unwrap(),
        )
        .unwrap();
        let host = fs::read_to_string("/proc/sys/kernel/hostname").unwrap();
        assert_eq!(stored[&url]["device_name"], host.trim());
    }
    assert_eq!(code(home_dir, &["login", &url]), 2);
    // With the keychain on but no Secret Service reachable, the token still lands in the file.
    #[cfg(target_os = "linux")]
    {
        let o = Command::new(BIN)
            .envs(test_support::no_user_data())
            .args(["--vault", &bs, "login", &url, "--email", EMAIL])
            .env("XDG_CONFIG_HOME", home_dir)
            .env("ALLMEND_PASSWORD", PASSWORD)
            .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent/bus")
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        assert!(String::from_utf8_lossy(&o.stderr).contains("no OS keychain"));
    }
    // R-3.3.61: a login inside a vault deletes an old vault file too, unread: its entry for
    // another server is not stored (before decision
    // 2026-12-02-the-cli-s-device-token-never-lives-in-a-vault-folder-an-old- was changed it
    // joined this login in the user's file).
    let other = "http://other.example";
    fs::write(
        &old_file,
        json!({ other: { "token": "t-other", "device_id": "d-other", "device_name": "old" } })
            .to_string(),
    )
    .unwrap();
    let stderr = ok_stderr(
        home_dir,
        &[
            "--vault",
            half.to_str().unwrap(),
            "login",
            &url,
            "--email",
            EMAIL,
        ],
    );
    assert_removed(&stderr, &old_file);
    assert!(!old_file.exists());
    let stored: Value = serde_json::from_str(&fs::read_to_string(&user_file).unwrap()).unwrap();
    assert!(stored.get(other).is_none(), "{stored}");
    assert!(stored[&url]["token"].is_string());

    // R-3.3.53: a device the owner revoked is refused, which is exit 1 (not 6), with a hint.
    // The device is the latest login's: one login per server and user, kept outside the vault
    // (decision 2026-11-29-wayland-gets-allmend-add-gui-and-the-cli-token-leaves-the-va; before it,
    // the laptop's vault held its own "laptop" login).
    let stored: Value =
        serde_json::from_str(&fs::read_to_string(home_dir.join("allmend/credentials")).unwrap())
            .unwrap();
    let laptop_device = stored[&url]["device_id"].as_str().unwrap().to_owned();
    let revoked = reqwest::blocking::Client::new()
        .delete(format!("{url}/me/devices/{laptop_device}"))
        .bearer_auth(&admin_token)
        .send()
        .unwrap();
    assert!(revoked.status().is_success(), "{}", revoked.status());
    let refused = vault(home_dir, &["--vault", &a, "sync"]);
    assert_eq!(refused.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("allmend login"));

    server.assert_no_error_lines();

    // The server gone: sync cannot reach it.
    drop(server);
    assert_eq!(code(home_dir, &["--vault", &a, "sync"]), 6);
}

#[test]
fn r_3_3_65_watch_without_a_remote_only_watches() {
    // R-3.3.65
    let (home, dir, printed) = watched_until_an_outside_edit(|_, _| {});
    let d = dir.path().to_str().unwrap().to_owned();
    assert!(
        printed.starts_with(&format!("Watching {d}\n"))
            && printed.contains("changed x.md (external)"),
        "{printed}"
    );
    assert_eq!(
        code(home.path(), &["--vault", &d, "watch", "--as", "robot"]),
        1
    );
    assert_eq!(
        code(
            home.path(),
            &["--vault", &d, "token", "create", "--name", "x"]
        ),
        1
    );
    // A remote file that cannot be read.
    fs::write(dir.path().join(".allmend/local/remote.json"), "not json").unwrap();
    assert_eq!(code(home.path(), &["--vault", &d, "sync"]), 3);
    // `watch` does not quietly stop syncing over it either.
    assert_eq!(code(home.path(), &["--vault", &d, "watch"]), 3);
}

#[test]
fn r_3_3_65_watch_is_silent_on_another_allmend_process_s_write() {
    // R-3.3.65, R-3.3.13: a write another Allmend process recorded itself is no outside edit:
    // no line (the arm that prints it is the one that schedules a push). Decision
    // 2026-11-30-the-watcher-reports-what-changed-on-disk.
    let (_home, _dir, printed) = watched_until_an_outside_edit(|home, d| {
        ok(home, &["--vault", d, "add", "From the CLI"]);
    });
    let changed: Vec<&str> = printed
        .lines()
        .filter(|l| l.starts_with("changed "))
        .collect();
    assert_eq!(changed, ["changed x.md (external)"], "{printed}");
}

/// Runs `allmend watch` on a new vault: `meanwhile` acts on it (home, vault), then an outside
/// edit writes `x.md`; once the watch reports it, the watch is stopped. Returns what it printed.
fn watched_until_an_outside_edit(
    meanwhile: impl FnOnce(&Path, &str),
) -> (tempfile::TempDir, tempfile::TempDir, String) {
    let home = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path().to_str().unwrap().to_owned();
    ok(home.path(), &["init", &d]);
    let (mut watch, lines, mut seen) = start_watch(home.path(), &["--vault", &d, "watch"]);
    meanwhile(home.path(), &d);
    // Written after anything `meanwhile` wrote, so its line comes after what the watch reports
    // for that.
    fs::write(dir.path().join("x.md"), "x\n").unwrap();
    wait_for(&lines, &mut seen, |l| l.contains("changed x.md"));
    Command::new("kill")
        .args(["-TERM", &watch.id().to_string()])
        .status()
        .unwrap();
    assert!(watch.wait().unwrap().success());
    let printed = rest(&lines, &mut seen);
    (home, dir, printed)
}

// R-3.3.62, R-3.4.33 (owner 2026-12-25, docs/assumptions/app-sync.md#a10): the CLI reaches a
// server whose self-signed certificate the desktop app accepted (its fingerprint in
// `accounts.json`) as the app does: trusted only once accepted, then the only certificate that
// server is trusted with, still checked for its dates; any other refused as changed with both
// fingerprints. The real server behind the app's TLS server (`test_support::TlsProxy`).

/// Runs a command that must fail with exit 6 (the server cannot be reached, R-3.3.53) saying
/// `says`, without an error log (a refused certificate is an expected outcome, E9).
fn refused(home: &Path, args: &[&str], says: &[&str]) -> String {
    let o = vault(home, args);
    let stderr = String::from_utf8_lossy(&o.stderr).into_owned();
    assert_eq!(o.status.code(), Some(6), "{args:?}: {stderr}");
    for part in says {
        assert!(
            stderr.contains(part),
            "{args:?} does not say {part:?}: {stderr}"
        );
    }
    let errors = test_support::error_log_lines(&stderr);
    assert!(errors.is_empty(), "{args:?} logged errors: {errors:#?}");
    stderr
}

/// Runs `allmend login` (`args`) with no `ALLMEND_PASSWORD` and a stdin that stays open and
/// says nothing: it must fail with exit 6 saying `says` without waiting for a password
/// (R-3.8.20, R-3.3.62; review vault-cli#1). One that read the password would wait for good.
fn refused_before_password(home: &Path, args: &[&str], says: &[&str]) {
    let mut child = Command::new(BIN)
        .envs(test_support::no_user_data())
        .args(args)
        .env("ALLMEND_KEYRING", "off")
        .env("XDG_CONFIG_HOME", home)
        .env_remove("ALLMEND_PASSWORD")
        .env("ALLMEND_LOG", "error")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdin = child.stdin.take();
    let deadline = Instant::now() + Duration::from_secs(30);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            child.kill().unwrap();
            panic!("{args:?} waited for a password from a server it refused");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    drop(stdin);
    let o = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(6), "{args:?}: {stderr}");
    for part in says {
        assert!(
            stderr.contains(part),
            "{args:?} does not say {part:?}: {stderr}"
        );
    }
    assert!(
        !stderr.contains("Password"),
        "{args:?} asked for a password: {stderr}"
    );
    let errors = test_support::error_log_lines(&stderr);
    assert!(errors.is_empty(), "{args:?} logged errors: {errors:#?}");
}

/// Accepts `fingerprint` for `server` as the desktop app does: in `accounts.json` in the user's
/// config folder `home/allmend` (R-3.4.33).
fn accept(home: &Path, server: &str, fingerprint: &str) {
    AccountStore::new(None, Some(home.join("allmend")))
        .update_server(server, |e| e.certificate = Some(fingerprint.to_owned()))
        .unwrap();
}

/// Claims the task `id` in the vault `dir` through `allmend mcp` as the agent `claimer`, spoken
/// to over stdio as an MCP client does (JSON-RPC lines); the tool call's result, after checking
/// the process logged no error (E9).
fn mcp_claim(home: &Path, dir: &str, id: &str) -> Value {
    let mut child = Command::new(BIN)
        .envs(test_support::no_user_data())
        .args(["--vault", dir, "mcp"])
        .env("ALLMEND_KEYRING", "off")
        .env("XDG_CONFIG_HOME", home)
        .env("ALLMEND_LOG", "error")
        .env_remove("ALLMEND_MODEL")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-03-26", "capabilities": {},
        "clientInfo": {"name": "claimer", "version": "1.0"}}});
    let ready = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    let claim = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": {"name": "claim_task", "arguments": {"id": id}}});
    for message in [hello, ready, claim] {
        writeln!(stdin, "{message}").unwrap();
    }
    let lines = stdout_lines(&mut child);
    let result = loop {
        let line = lines.recv_timeout(Duration::from_secs(60)).unwrap();
        let v: Value = serde_json::from_str(&line).unwrap();
        if v["id"] == 2 {
            break v["result"].clone();
        }
    };
    drop(stdin);
    let o = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&o.stderr);
    let errors = test_support::error_log_lines(&stderr);
    assert!(
        errors.is_empty(),
        "`allmend mcp` logged errors: {errors:#?}"
    );
    result
}

#[test]
#[allow(clippy::too_many_lines)] // one scenario against one server, step by step
fn r_3_3_62_the_cli_trusts_the_certificate_the_app_accepted_and_only_it() {
    let store = Seaweed::start(false);
    let server = Server::start(&store, &format!("cli-tls-{}", std::process::id()));
    let (_, vault_id) = test_support::owner_with_vault(&server.url, EMAIL, PASSWORD, "Shared");
    let proxy = TlsProxy::start(&server.url, "self-signed");
    let url = format!("https://localhost:{}", proxy.port);
    let self_signed = fingerprint_of("self-signed");

    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let laptop = tempfile::tempdir().unwrap();
    let a = laptop.path().to_str().unwrap().to_owned();
    ok(home, &["init", &a, "--name", "Shared"]);

    // Not accepted in the app: refused, with its fingerprint, and never accepted by the CLI.
    let login = ["--vault", &a, "login", &url, "--email", EMAIL];
    refused(
        home,
        &login,
        &[
            "self-signed",
            &self_signed,
            "the CLI accepts no certificate itself",
        ],
    );
    refused_before_password(home, &login, &["self-signed", &self_signed]);
    let accounts = home.join("allmend/accounts.json");
    assert!(
        !accounts.exists()
            || !std::fs::read_to_string(&accounts)
                .unwrap()
                .contains(&self_signed),
        "the CLI kept a certificate"
    );

    // Accepted in the app: the CLI logs in, syncs and creates a token through it.
    accept(home, &url, &self_signed);
    ok(home, &login);
    let remote = format!("{url}/{vault_id}");
    ok(home, &["--vault", &a, "remote", "add", &remote]);
    std::fs::write(laptop.path().join("hello.md"), "# Hello\n").unwrap();
    ok(home, &["--vault", &a, "sync"]);
    let token = ok(
        home,
        &[
            "--vault", &a, "token", "create", "--name", "bot", "--role", "viewer",
        ],
    );
    assert!(token.contains("It is shown only once"), "{token}");
    let copy = tempfile::tempdir().unwrap();
    let b = copy.path().join("b");
    let b = b.to_str().unwrap();
    ok(home, &["clone", &remote, b]);
    assert_eq!(
        std::fs::read_to_string(Path::new(b).join("hello.md")).unwrap(),
        "# Hello\n"
    );

    // Another certificate, though for the name and in date: refused as changed, naming both,
    // in every command that reaches the server; the sign-in stays.
    proxy.present("renewed");
    let renewed = fingerprint_of("renewed");
    let changed = [
        "certificate changed",
        self_signed.as_str(),
        renewed.as_str(),
    ];
    refused(home, &["--vault", &a, "sync"], &changed);
    refused(
        home,
        &[
            "--vault", &a, "token", "create", "--name", "bot2", "--role", "viewer",
        ],
        &changed,
    );
    let again = tempfile::tempdir().unwrap();
    let c = again.path().join("c");
    refused(home, &["clone", &remote, c.to_str().unwrap()], &changed);
    refused(home, &login, &changed);
    // A claim, which only counts once the server confirmed it (R-3.4.30), is refused saying
    // the same, in `allmend claim` and in the MCP's `claim_task`; the task stays unclaimed.
    let tasks = "# Inbox\n- [ ] Fix bug @assign(agent:claimer) @id(t-bugs)\n";
    std::fs::write(laptop.path().join("Inbox.md"), tasks).unwrap();
    let claim = ["--vault", &a, "claim", "t-bugs", "--as", "agent:claimer"];
    refused(
        home,
        &claim,
        &[changed.as_slice(), &["desktop app"]].concat(),
    );
    let result = mcp_claim(home, &a, "t-bugs");
    assert_eq!(result["isError"], true, "{result}");
    let error = &result["structuredContent"]["error"];
    assert_eq!(error["code"], "sync_error", "{error}");
    let message = error["message"].as_str().unwrap();
    for part in changed.iter().chain(&[
        "the CLI accepts no certificate itself",
        "nothing was claimed",
    ]) {
        assert!(
            message.contains(part),
            "the MCP does not say {part:?}: {message}"
        );
    }
    assert_eq!(
        std::fs::read_to_string(laptop.path().join("Inbox.md")).unwrap(),
        tasks
    );

    // The renewed one accepted in the app: trusted from then on.
    accept(home, &url, &renewed);
    ok(home, &["--vault", &a, "sync"]);

    // An accepted certificate is still checked for its dates: an expired one is refused as
    // expired even when it is the one accepted, and the CLI says it cannot be accepted.
    proxy.present("expired");
    accept(home, &url, &fingerprint_of("expired"));
    let stderr = refused(home, &["--vault", &a, "sync"], &["expired"]);
    assert!(!stderr.contains("accepts no certificate"), "{stderr}");
}
