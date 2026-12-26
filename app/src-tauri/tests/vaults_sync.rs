// SPDX-License-Identifier: AGPL-3.0-or-later
//! Vaults on a sync server through Tauri's IPC layer against a real `allmend-server` on a real S3
//! store (`test-support`, E5; R-3.4.34, R-3.4.35; docs/proposals/app-sync.md §3.2, §3.2a, §3.3,
//! §3.8, §3.9, §3.12, §5): Upload, Open from server, a link refused because files differ and one
//! made because none does, the runner of each vault syncing both ways with its `syncStatus`
//! events, edits waiting while signed out and pushed after signing in again, Disconnect keeping
//! every file, a vault removed on the server shown as access lost with the round's trace id in the
//! log, a revoked device signed out, and an internal error reported to the server. Docker or
//! Podman is required; never skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tauri::Manager;
use test_support::{Method, Proxy, Seaweed, Server, api};
use vault_app::core::Vaults;
use vault_core::sync::account::LOCK_FILE;

#[path = "support/desk.rs"]
mod desk;
use desk::{Desk, EXPECTED_ERRORS, shell_log};

use test_support::{TlsProxy, fingerprint_of};

const EMAIL: &str = "owner@example.org";
const PASSWORD: &str = "correct horse battery";

impl Desk {
    fn sign_in(&self, url: &str) {
        self.ok(
            "accounts_sign_in",
            json!({"server": url, "email": EMAIL, "password": PASSWORD, "deviceName": "desk"}),
        );
    }

    /// Waits for a `syncStatus` event of `vault` whose status `wanted` accepts.
    fn heard(&self, vault: &str, wanted: impl Fn(&Value) -> bool) -> Value {
        let mut found = None;
        wait_until(&format!("a sync event of {vault}"), || {
            found = self
                .events
                .lock()
                .unwrap()
                .iter()
                .rev()
                .find(|e| e["kind"] == "syncStatus" && e["vault"] == vault && wanted(&e["status"]))
                .cloned();
            found.is_some()
        });
        found.unwrap()
    }

    /// This vault's entry in `core_sync_status`.
    fn status_of(&self, vault: &str) -> Value {
        let summary = self.ok("core_sync_status", json!({}));
        summary["vaults"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["vault"] == vault)
            .cloned()
            .unwrap_or_else(|| panic!("{vault} not in {summary}"))
    }
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A token of another device of the account, to look at the server with.
fn other_device(url: &str) -> String {
    let login = api(
        Method::POST,
        &format!("{url}/auth/login"),
        None,
        &json!({"email": EMAIL, "password": PASSWORD, "device_name": "checker"}),
    );
    login["token"].as_str().unwrap().to_owned()
}

/// The paths of the server vault's files.
fn server_files(url: &str, token: &str, vault: &str) -> Vec<String> {
    let manifest = api(
        Method::GET,
        &format!("{url}/vaults/{vault}/manifest"),
        Some(token),
        &Value::Null,
    );
    let mut files: Vec<String> = manifest["files"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    files.sort();
    files
}

fn remote_file(root: &Path) -> PathBuf {
    root.join(".allmend").join("local").join("remote.json")
}

/// The server vault `root` syncs with, from its `remote.json`.
fn remote_of(root: &Path) -> (String, String) {
    let remote: Value =
        serde_json::from_str(&std::fs::read_to_string(remote_file(root)).unwrap()).unwrap();
    (
        remote["server"].as_str().unwrap().to_owned(),
        remote["vault_id"].as_str().unwrap().to_owned(),
    )
}

fn write(root: &Path, name: &str, text: &str) {
    std::fs::write(root.join(name), text).unwrap();
}

fn read(root: &Path, name: &str) -> Option<String> {
    std::fs::read_to_string(root.join(name)).ok()
}

/// Copies the folder `from` to `to`, without what is this device's own (`.allmend/local`).
fn copy_vault(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_name() == "local" && from.ends_with(".allmend") {
            continue;
        }
        if entry.file_type().unwrap().is_dir() {
            copy_vault(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn is_hex_id(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// R-3.4.34, R-3.4.35: every way a vault meets a server, and its sync after.
#[test]
#[allow(clippy::too_many_lines)] // One journey on one server: each step stands on the one before.
fn r_3_4_34_upload_open_link_and_disconnect_against_a_real_server() {
    let store = Seaweed::start(false);
    let server = Server::start(&store, "vaults-sync");
    let url = server.url.clone();
    let home = tempfile::tempdir().unwrap();
    let desk = Desk::new(&home.path().join("allmend"));
    let work = tempfile::tempdir().unwrap();

    // A vault on this computer only; uploading it needs a sign-in, and nothing is written.
    let a = work.path().join("Desk");
    let a_id = desk.open(&a);
    write(&a, "Plan.md", "# Plan\n- [ ] ship app sync\n");
    assert_eq!(desk.status_of(&a_id)["state"], "local");
    let refused = desk.refused("sync_upload", json!({"vault": a_id, "server": url}));
    assert_eq!(refused["code"], "notSignedIn");
    assert!(!remote_file(&a).exists());

    // Upload (§3.2 entry 1, §3.2a row 1): a new server vault with every file.
    desk.ok(
        "accounts_sign_up",
        json!({"server": url, "email": EMAIL, "password": PASSWORD, "deviceName": "desk"}),
    );
    let token = other_device(&url);
    let up = desk.ok("sync_upload", json!({"vault": a_id, "server": url}));
    assert_eq!(
        (
            up["vault"].as_str(),
            up["state"].as_str(),
            up["server"].as_str()
        ),
        (Some(a_id.as_str()), Some("synced"), Some(url.as_str()))
    );
    // R-3.4.34, R-3.6.170 (review app-shell#1): the Upload told the page "Uploading N of M
    // files" under the open vault's id (not the server vault's), with its server, from none
    // to all of them.
    let uploading = |done_is_total: bool| {
        desk.heard(&a_id, |s| {
            let (done, total) = (&s["progress"]["done"], &s["progress"]["total"]);
            s["state"] == "syncing"
                && s["server"] == url.as_str()
                && total.as_u64().is_some_and(|t| t >= 1)
                && if done_is_total {
                    done == total
                } else {
                    done == 0
                }
        })
    };
    let (first, last) = (uploading(false), uploading(true));
    assert_eq!(
        first["status"]["progress"]["total"],
        last["status"]["progress"]["total"]
    );
    let (remote_server, vault_id) = remote_of(&a);
    assert_eq!(remote_server, url);
    let listed = desk.ok("sync_server_vaults", json!({"server": url}));
    // With the open vault that syncs with it (R-3.6.170; the product owner, 2026-12-26: Open
    // from server knows a server vault already open here).
    assert_eq!(
        listed,
        json!([{"id": vault_id, "name": "Desk", "role": "owner", "open": a_id}])
    );
    assert!(server_files(&url, &token, &vault_id).contains(&"Plan.md".to_owned()));
    // Uploading again is refused: the vault has its server.
    let again = desk.refused("sync_upload", json!({"vault": a_id, "server": url}));
    assert_eq!(again["code"], "connected");

    // The vault's runner pushes an edit made on disk (the watcher, the debounce), and tells the UI.
    write(&a, "Later.md", "later\n");
    wait_until("Later.md on the server", || {
        server_files(&url, &token, &vault_id).contains(&"Later.md".to_owned())
    });
    desk.heard(&a_id, |s| s["state"] == "synced");

    // Open from server (§3.2 entry 2, §3.2a row 2): only into an empty folder the user picked.
    let full = work.path().join("Full");
    std::fs::create_dir_all(&full).unwrap();
    write(&full, "x.md", "x\n");
    desk.app.state::<Vaults>().grant(&full);
    let not_empty = desk.refused(
        "sync_open",
        json!({"server": url, "vaultId": vault_id, "folder": full.display().to_string()}),
    );
    assert_eq!(
        (not_empty["code"].as_str(), not_empty["field"].as_str()),
        (Some("notEmpty"), Some("folder"))
    );
    let b = work.path().join("Phone");
    std::fs::create_dir_all(&b).unwrap();
    let not_picked = desk.refused(
        "sync_open",
        json!({"server": url, "vaultId": vault_id, "folder": b.display().to_string()}),
    );
    assert_eq!(not_picked["code"], "invalid");
    desk.app.state::<Vaults>().grant(&b);
    // A server vault the account does not have is access lost, and the folder stays empty.
    let unknown = desk.refused(
        "sync_open",
        json!({"server": url, "vaultId": "no-such-vault", "folder": b.display().to_string()}),
    );
    assert_eq!(unknown["code"], "accessLost");
    assert!(is_empty(&b));
    // An empty folder inside an open vault never becomes a second vault in it (R-3.6.28):
    // refused, nothing written (regression: review app-shell#1).
    let inside = a.join("Phone");
    std::fs::create_dir_all(&inside).unwrap();
    desk.app.state::<Vaults>().grant(&inside);
    let nested = desk.refused(
        "sync_open",
        json!({"server": url, "vaultId": vault_id, "folder": inside.display().to_string()}),
    );
    assert_eq!(
        (nested["code"].as_str(), nested["field"].as_str()),
        (Some("invalid"), Some("folder"))
    );
    assert!(is_empty(&inside));
    std::fs::remove_dir(&inside).unwrap();
    let opened = desk.ok(
        "sync_open",
        json!({"server": url, "vaultId": vault_id, "folder": b.display().to_string()}),
    );
    assert_eq!(opened["state"], "synced");
    let b_id = opened["vault"].as_str().unwrap().to_owned();
    assert_eq!(read(&b, "Plan.md"), read(&a, "Plan.md"));
    assert_eq!(read(&b, "Later.md").as_deref(), Some("later\n"));
    assert_eq!(remote_of(&b), (url.clone(), vault_id.clone()));
    let vaults = desk.ok("core_list_vaults", json!({}));
    assert!(vaults.as_array().unwrap().iter().any(|v| v["id"] == b_id));

    // Both open vaults sync, each with its own runner (§3.3, §3.8).
    write(&b, "From phone.md", "from the phone\n");
    wait_until("the phone's note on the desk", || {
        read(&a, "From phone.md").is_some()
    });

    // A folder whose files differ from the server's is not linked (§3.2a row 7): the files are
    // listed, nothing is written on either side.
    let c = work.path().join("Copy");
    std::fs::create_dir_all(&c).unwrap();
    write(&c, "Plan.md", "# Plan\n- [ ] something else\n");
    let c_id = desk.open(&c);
    let before = server_files(&url, &token, &vault_id);
    let differ = desk.refused(
        "sync_link",
        json!({"vault": c_id, "server": url, "vaultId": vault_id}),
    );
    assert_eq!(differ["code"], "filesDiffer");
    let paths: Vec<&str> = differ["paths"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(paths.contains(&"Plan.md"), "{differ}");
    assert!(!remote_file(&c).exists());
    assert_eq!(server_files(&url, &token, &vault_id), before);
    assert_eq!(
        read(&c, "Plan.md").as_deref(),
        Some("# Plan\n- [ ] something else\n")
    );
    assert_eq!(desk.status_of(&c_id)["state"], "local");

    // A copy of the vault (a backup, a file-sync tool's) with a file of its own links: equal files
    // become synced, the rest goes both ways.
    let d = work.path().join("Restored");
    copy_vault(&a, &d);
    write(&d, "Mine.md", "only in the backup\n");
    let d_id = desk.open(&d);
    let linked = desk.ok(
        "sync_link",
        json!({"vault": d_id, "server": url, "vaultId": vault_id}),
    );
    assert_eq!(linked["state"], "synced");
    assert!(server_files(&url, &token, &vault_id).contains(&"Mine.md".to_owned()));
    wait_until("the backup's note on the phone", || {
        read(&b, "Mine.md").is_some()
    });
    assert_eq!(read(&d, "Plan.md"), read(&a, "Plan.md"));

    // The sidebar's one state, and each vault's (§3.4).
    let summary = desk.ok("core_sync_status", json!({}));
    assert_eq!(summary["vaults"].as_array().unwrap().len(), 4, "{summary}");
    assert_eq!(desk.status_of(&c_id)["state"], "local");

    // Signed out, the vaults keep their files and edits (§Q6, §3.2a row 4); the count of waiting
    // edits follows; signing in again pushes them.
    let out = desk.ok("accounts_sign_out", json!({"server": url}));
    assert_eq!(out["serverTold"], true);
    desk.heard(&b_id, |s| {
        s["state"] == "offline" && s["reason"] == "signedOut"
    });
    write(&b, "Offline.md", "written while signed out\n");
    desk.heard(&b_id, |s| s["reason"] == "signedOut" && s["pending"] == 1);
    assert!(!server_files(&url, &token, &vault_id).contains(&"Offline.md".to_owned()));
    let summary = desk.ok("core_sync_status", json!({}));
    assert_eq!(
        (summary["state"].as_str(), summary["reason"].as_str()),
        (Some("offline"), Some("signedOut")),
        "{summary}"
    );
    desk.sign_in(&url);
    wait_until("the edit made while signed out on the server", || {
        server_files(&url, &token, &vault_id).contains(&"Offline.md".to_owned())
    });
    desk.heard(&b_id, |s| s["state"] == "synced");

    // Disconnect (§3.2): the remote and the sync state go, every file stays, the server vault is
    // untouched, and the vault is on this device only.
    desk.ok("sync_disconnect", json!({"vault": a_id}));
    assert!(!remote_file(&a).exists());
    assert!(!a.join(".allmend/local/sync/state.json").exists());
    assert!(read(&a, "Plan.md").is_some() && read(&a, "From phone.md").is_some());
    desk.heard(&a_id, |s| s["state"] == "local");
    assert_eq!(desk.status_of(&a_id)["state"], "local");
    let twice = desk.refused("sync_disconnect", json!({"vault": a_id}));
    assert_eq!(twice["code"], "notConnected");
    write(&a, "After.md", "not pushed\n");
    write(&b, "Still.md", "still syncing\n");
    wait_until("the phone's edit on the server", || {
        server_files(&url, &token, &vault_id).contains(&"Still.md".to_owned())
    });
    assert!(!server_files(&url, &token, &vault_id).contains(&"After.md".to_owned()));

    // Expected codes are never reported: one comes first, so it would be on the server before
    // the internal error below.
    desk.ok(
        "report_client_error",
        json!({"code": "notFound", "operation": "readNote", "detail": "gone"}),
    );
    // An internal error the UI reports goes to the server of the first vault on a signed-in
    // server (R-3.8.18), where it is the one error logged. The command returns at once, also
    // while the CLI holds the credentials file's lock (regression: review app-shell#5).
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(home.path().join("allmend").join(LOCK_FILE))
        .unwrap();
    lock.lock().unwrap();
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(5));
        drop(lock);
    });
    let started = Instant::now();
    desk.ok(
        "report_client_error",
        json!({"code": "internal", "operation": "queryTasks", "detail": "index broken"}),
    );
    let took = started.elapsed();
    release.join().unwrap();
    assert!(took < Duration::from_secs(2), "the report waited {took:?}");
    wait_until("the client error in the server's log", || {
        !server.error_lines().is_empty()
    });
    let errors = server.error_lines();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("client error reported"), "{errors:?}");
    assert!(errors[0].contains("queryTasks"), "{errors:?}");
}

fn is_empty(folder: &Path) -> bool {
    std::fs::read_dir(folder).unwrap().next().is_none()
}

/// R-3.4.34: an Upload whose first round fails before it reached the server leaves the vault
/// linked to the server vault it made, and its runner finishes the upload (assumed 2026-12-22,
/// not confirmed; review question app-shell#12); an Open from server whose first sync fails
/// leaves the folder as it was; an internal error the server cannot take goes to the shell's log
/// (R-3.8.18). The server is behind a proxy that refuses chosen requests.
#[test]
fn r_3_4_34_first_rounds_that_fail_and_a_report_the_server_cannot_take() {
    let store = Seaweed::start(false);
    let server = Server::start(&store, "vaults-fail");
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let proxy = runtime.block_on(Proxy::start(&server.url, &[]));
    let url = proxy.endpoint.clone();
    let home = tempfile::tempdir().unwrap();
    let desk = Desk::new(&home.path().join("allmend"));
    let work = tempfile::tempdir().unwrap();
    desk.ok(
        "accounts_sign_up",
        json!({"server": url, "email": EMAIL, "password": PASSWORD, "deviceName": "desk"}),
    );
    let token = other_device(&url);

    // The server vault is made, then the first round's pull is refused: the vault is linked all
    // the same, no second server vault is needed, and the runner pushes once it can.
    let a = work.path().join("Desk");
    let a_id = desk.open(&a);
    write(&a, "Plan.md", "# Plan\n");
    proxy.fail_requests_to(Some("/changes"));
    let up = desk.ok("sync_upload", json!({"vault": a_id, "server": url}));
    assert_eq!(up["state"], "offline", "{up}");
    let (_, vault_id) = remote_of(&a);
    let listed = desk.ok("sync_server_vaults", json!({"server": url}));
    assert_eq!(listed.as_array().map(Vec::len), Some(1), "{listed}");
    proxy.fail_requests_to(None);
    write(&a, "Later.md", "later\n");
    wait_until("the upload finished by the runner", || {
        let files = server_files(&url, &token, &vault_id);
        files.contains(&"Plan.md".to_owned()) && files.contains(&"Later.md".to_owned())
    });
    desk.heard(&a_id, |s| s["state"] == "synced");

    // Open from server: the config is written, then the first sync fails; the folder is left as
    // empty as it was, and nothing opened.
    let b = work.path().join("Phone");
    std::fs::create_dir_all(&b).unwrap();
    desk.app.state::<Vaults>().grant(&b);
    proxy.fail_requests_to(Some("/changes"));
    let failed = desk.refused(
        "sync_open",
        json!({"server": url, "vaultId": vault_id, "folder": b.display().to_string()}),
    );
    assert_eq!(failed["code"], "accessLost", "{failed}");
    assert!(is_empty(&b));
    assert_eq!(
        desk.ok("core_list_vaults", json!({}))
            .as_array()
            .map(Vec::len),
        Some(1)
    );
    proxy.fail_requests_to(None);

    // A report the server refuses goes to the shell's log, as the one error line it expects.
    let detail = "report-the-server-refused";
    EXPECTED_ERRORS.lock().unwrap().push(detail.to_owned());
    proxy.set_failing(true);
    desk.ok(
        "report_client_error",
        json!({"code": "internal", "operation": "queryTasks", "detail": detail}),
    );
    let logged = || {
        let log = shell_log().text();
        test_support::error_log_lines(&log)
            .into_iter()
            .filter(|l| l.contains(detail))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    wait_until("the report in the shell's log", || !logged().is_empty());
    let lines = logged();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].contains("the UI hit an internal error"),
        "{lines:?}"
    );
    proxy.set_failing(false);
    server.assert_no_error_lines();
}

/// R-3.4.35, R-3.4.33: a vault whose server shows a certificate the app does not trust is in
/// error with code `certificate`; accepting the new certificate, or forgetting the accepted one,
/// starts the vaults of that server again.
#[test]
fn r_3_4_35_a_certificate_changed_accepted_and_forgotten() {
    let store = Seaweed::start(false);
    let server = Server::start(&store, "vaults-tls");
    let proxy = TlsProxy::start(&server.url, "self-signed");
    let url = format!("https://127.0.0.1:{}", proxy.port);
    let home = tempfile::tempdir().unwrap();
    let desk = Desk::new(&home.path().join("allmend"));
    let work = tempfile::tempdir().unwrap();
    desk.ok(
        "accounts_accept_certificate",
        json!({"server": url, "fingerprint": fingerprint_of("self-signed")}),
    );
    desk.ok(
        "accounts_sign_up",
        json!({"server": url, "email": EMAIL, "password": PASSWORD, "deviceName": "desk"}),
    );
    let a = work.path().join("Work");
    let a_id = desk.open(&a);
    desk.ok("sync_upload", json!({"vault": a_id, "server": url}));
    desk.heard(&a_id, |s| s["state"] == "synced");

    // Another certificate: the vault's rounds are refused before anything is sent.
    proxy.present("renewed");
    write(&a, "Renewed.md", "after the renewal\n");
    desk.heard(&a_id, |s| {
        s["state"] == "error" && s["code"] == "certificate"
    });

    // Accepted, the vault syncs again and pushes what waited.
    desk.ok(
        "accounts_accept_certificate",
        json!({"server": url, "fingerprint": fingerprint_of("renewed")}),
    );
    let token = {
        // The server's files are read straight from the server, past the proxy.
        let login = api(
            Method::POST,
            &format!("{}/auth/login", server.url),
            None,
            &json!({"email": EMAIL, "password": PASSWORD, "device_name": "checker"}),
        );
        login["token"].as_str().unwrap().to_owned()
    };
    let (_, vault_id) = remote_of(&a);
    wait_until("the waiting edit on the server", || {
        server_files(&server.url, &token, &vault_id).contains(&"Renewed.md".to_owned())
    });

    // Forgotten, the certificate is one the app does not trust again, and the vault says so.
    desk.events.lock().unwrap().clear();
    desk.ok("accounts_forget_certificate", json!({"server": url}));
    desk.heard(&a_id, |s| {
        s["state"] == "error" && s["code"] == "certificate"
    });
    server.assert_no_error_lines();
}

/// R-3.4.35, R-3.4.26: a vault removed on the server is access lost, not an error, with the
/// round's trace id in the shell's log; a device revoked on the server is signed out.
#[test]
fn r_3_4_35_access_lost_and_signed_out_on_the_server() {
    let store = Seaweed::start(false);
    let server = Server::start(&store, "vaults-lost");
    let url = server.url.clone();
    let home = tempfile::tempdir().unwrap();
    let desk = Desk::new(&home.path().join("allmend"));
    let work = tempfile::tempdir().unwrap();
    desk.ok(
        "accounts_sign_up",
        json!({"server": url, "email": EMAIL, "password": PASSWORD, "deviceName": "desk"}),
    );
    let token = other_device(&url);
    let a = work.path().join("Work");
    let a_id = desk.open(&a);
    desk.ok("sync_upload", json!({"vault": a_id, "server": url}));
    let (_, vault_id) = remote_of(&a);
    let second = work.path().join("Home");
    let second_id = desk.open(&second);
    desk.ok("sync_upload", json!({"vault": second_id, "server": url}));

    // The vault goes on the server: its files and edits stay here, shown as access lost.
    api(
        Method::DELETE,
        &format!("{url}/vaults/{vault_id}"),
        Some(&token),
        &Value::Null,
    );
    write(&a, "Kept.md", "kept\n");
    let lost = desk.heard(&a_id, |s| s["reason"] == "accessLost");
    assert_eq!(lost["status"]["state"], "offline");
    assert!(lost["status"]["pending"].as_u64().unwrap() >= 1, "{lost}");
    assert_eq!(read(&a, "Kept.md").as_deref(), Some("kept\n"));
    // The failed round is logged with its trace id, not as an error (E9).
    let log = shell_log().text();
    let line = log
        .lines()
        .find(|l| l.contains("sync round failed") && l.contains(&a_id))
        .unwrap_or_else(|| panic!("no failed round in {log}"));
    assert!(line.contains(" INFO "), "{line}");
    let trace = line
        .split("trace_id=")
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next())
        .unwrap_or_default()
        .trim_matches('"');
    assert!(is_hex_id(trace), "{line}");

    // The app's device revoked from another: signed out, the sign-in forgotten here.
    let device = desk.ok("accounts_list", json!({}))[0]["deviceId"].clone();
    api(
        Method::DELETE,
        &format!("{url}/me/devices/{}", device.as_str().unwrap()),
        Some(&token),
        &Value::Null,
    );
    write(&second, "After revoke.md", "waits\n");
    desk.heard(&second_id, |s| s["reason"] == "signedOut");
    wait_until("the sign-in forgotten", || {
        desk.ok("accounts_list", json!({}))
            .as_array()
            .is_some_and(|a| a.iter().all(|s| s["signedIn"] == false))
    });
    server.assert_no_error_lines();
}

/// The other person of the claims journey.
const SAM: &str = "sam@example.org";

/// `claim_task` (or `release_claim`) of the task on `line` of `Inbox.md` in the open vault `id`.
fn claim_op(kind: &str, id: &str, line: u32) -> Value {
    json!({"vault": id, "ops": [{"kind": kind, "task": {"vault": id, "path": "Inbox.md", "line": line, "id": null}}]})
}

/// R-3.4.30, R-3.6.70 (app-sync §3.6, §3.7, §Q7): "Take this" in a vault on a server counts only
/// once the server committed it, assigns the account's member handle, is refused naming the
/// holder when another device's claim came first, and offline or signed out writes nothing; the
/// people of the vault name the actors of its Changes feed.
#[test]
#[allow(clippy::too_many_lines)] // One journey on one server: each step stands on the one before.
fn r_3_4_30_claims_in_the_app_are_confirmed_by_the_server() {
    let store = Seaweed::start(false);
    // Open sign-up: a second person has an account of their own (R-3.8.2).
    let storage = store.server_storage("vaults-claims");
    let server = Server::start_with(&|dir: &Path| {
        format!(
            "[signup]\nmode = \"open\"\n{storage}[storage.accounts]\nkind = \"sqlite\"\npath = \"{}\"\n",
            dir.join("accounts.db").display()
        )
    });
    let url = server.url.clone();
    let home = tempfile::tempdir().unwrap();
    let desk = Desk::new(&home.path().join("allmend"));
    let work = tempfile::tempdir().unwrap();
    desk.ok(
        "accounts_sign_up",
        json!({"server": url, "email": EMAIL, "password": PASSWORD, "deviceName": "desk"}),
    );
    let a = work.path().join("Team");
    let a_id = desk.open(&a);
    write(
        &a,
        "Inbox.md",
        "# Inbox\n\n- [ ] Write the release notes\n- [ ] Book the venue\n- [ ] Order the cake\n",
    );
    desk.ok("sync_upload", json!({"vault": a_id, "server": url}));
    let (_, vault_id) = remote_of(&a);

    // Sam, another person, a member of the vault on a computer of their own.
    api(
        Method::POST,
        &format!("{url}/auth/signup"),
        None,
        &json!({"email": SAM, "password": PASSWORD}),
    );
    let owner = other_device(&url);
    let invite = api(
        Method::POST,
        &format!("{url}/vaults/{vault_id}/invites"),
        Some(&owner),
        &json!({"email": SAM, "role": "editor"}),
    );
    let sam_token = api(
        Method::POST,
        &format!("{url}/auth/login"),
        None,
        &json!({"email": SAM, "password": PASSWORD, "device_name": "checker"}),
    )["token"]
        .as_str()
        .unwrap()
        .to_owned();
    api(
        Method::POST,
        &format!("{url}/invites/accept"),
        Some(&sam_token),
        &json!({"token": invite["token"]}),
    );
    let sam_home = tempfile::tempdir().unwrap();
    let laptop = Desk::new(&sam_home.path().join("allmend"));
    laptop.ok(
        "accounts_sign_in",
        json!({"server": url, "email": SAM, "password": PASSWORD, "deviceName": "laptop"}),
    );
    let b = work.path().join("Sam");
    std::fs::create_dir_all(&b).unwrap();
    laptop.app.state::<Vaults>().grant(&b);
    let b_id = laptop.ok(
        "sync_open",
        json!({"server": url, "vaultId": vault_id, "folder": b.display().to_string()}),
    )["vault"]
        .as_str()
        .unwrap()
        .to_owned();

    // The app's person is the account's member handle (§Q7), and the vault's people name the
    // other person's changes (§3.7): kept beside the accounts, never in the vault.
    let people = desk.ok("sync_people", json!({"vault": a_id}));
    assert_eq!(people["me"], "owner", "{people}");
    let Some((sam_actor, _)) = people["names"]
        .as_object()
        .unwrap()
        .iter()
        .find(|(_, name)| *name == "sam")
    else {
        panic!("sam not named in {people}");
    };
    let sam_actor = sam_actor.clone();
    assert!(sam_actor.starts_with("user:"), "{sam_actor}");
    assert!(
        people["names"]
            .as_object()
            .unwrap()
            .values()
            .any(|n| n == "desk"),
        "{people}"
    );
    assert!(home.path().join("allmend").join("people").is_dir());
    assert!(!a.join(".allmend").join("local").join("people").exists());

    // Committed: the claim counts and assigns the handle, on the server too.
    let taken = desk.ok("core_apply_ops", claim_op("claim_task", &a_id, 3));
    assert!(taken["change"].is_string(), "{taken}");
    let inbox = read(&a, "Inbox.md").unwrap();
    assert!(
        inbox.contains("Write the release notes") && inbox.contains("@assign(owner)"),
        "{inbox}"
    );
    wait_until("the claim on Sam's computer", || {
        read(&b, "Inbox.md").is_some_and(|t| t.contains("@assign(owner)"))
    });

    // Another device's claim committed first: refused, naming who holds the task.
    let sams = laptop.ok("core_apply_ops", claim_op("claim_task", &b_id, 4));
    assert!(sams["change"].is_string(), "{sams}");
    let refused = desk.refused("core_apply_ops", claim_op("claim_task", &a_id, 4));
    assert_eq!(refused["code"], "conflict", "{refused}");
    assert_eq!(refused["refusal"]["kind"], "claimRefused", "{refused}");
    assert_eq!(refused["refusal"]["reason"], "held", "{refused}");
    assert_eq!(
        refused["refusal"]["hold"]["by"],
        json!(["sam"]),
        "{refused}"
    );
    assert!(
        read(&a, "Inbox.md")
            .unwrap()
            .lines()
            .any(|l| l.contains("Book the venue") && l.contains("@assign(sam)")),
        "the desk has Sam's version"
    );

    // A release is confirmed the same way.
    desk.ok("core_apply_ops", claim_op("release_claim", &a_id, 3));
    wait_until("the release on Sam's computer", || {
        read(&b, "Inbox.md").is_some_and(|t| !t.contains("@assign(owner)"))
    });

    // A claim sent together with other ops is refused whole: a claim is confirmed alone, so
    // nothing of the batch is written (R-3.4.30).
    let before = read(&a, "Inbox.md");
    let task = json!({"vault": a_id, "path": "Inbox.md", "line": 5, "id": null});
    let mixed = desk.refused(
        "core_apply_ops",
        json!({"vault": a_id, "ops": [
            {"kind": "claim_task", "task": task},
            {"kind": "set_priority", "task": task, "priority": "high"},
        ]}),
    );
    assert_eq!(mixed["code"], "invalid", "{mixed}");
    assert_eq!(read(&a, "Inbox.md"), before);

    // Signed out: nothing is written, worded as offline.
    desk.ok("accounts_sign_out", json!({"server": url}));
    desk.heard(&a_id, |s| s["reason"] == "signedOut");
    let out = desk.refused("core_apply_ops", claim_op("claim_task", &a_id, 5));
    assert_eq!(
        (out["code"].as_str(), out["field"].as_str()),
        (Some("unavailable"), Some("server")),
        "{out}"
    );
    assert_eq!(read(&a, "Inbox.md"), before);
    // The kept names still answer while the server can't (§3.7).
    assert_eq!(
        desk.ok("sync_people", json!({"vault": a_id}))["me"],
        "owner"
    );

    // The server out of reach: nothing is written either.
    let laptop_before = read(&b, "Inbox.md");
    drop(server);
    let offline = laptop.refused("core_apply_ops", claim_op("claim_task", &b_id, 5));
    assert_eq!(
        (offline["code"].as_str(), offline["field"].as_str()),
        (Some("unavailable"), Some("server")),
        "{offline}"
    );
    assert_eq!(read(&b, "Inbox.md"), laptop_before);
}

/// Writes `name` in the vault at `root` as the local agent `agent`, from a process of its own
/// (as `allmend --as agent:<name>` or its MCP would), so history records the agent's write.
fn write_as_agent(root: &Path, agent: &str, name: &str, text: &str) {
    let vault = vault_core::vault::Vault::open(
        std::sync::Arc::new(vault_core::vault::NativeFs::new(root)),
        vault_core::vault::VaultEnv::system().unwrap(),
    )
    .unwrap();
    let outcome = vault
        .write(
            &name.parse().unwrap(),
            None,
            &vault_core::vault::NewContent::Text(text.to_owned()),
            &vault_core::history::Actor::Agent(agent.into()),
        )
        .unwrap();
    assert!(
        matches!(outcome, vault_core::vault::WriteOutcome::Written(_)),
        "{outcome:?}"
    );
}

/// Who the server recorded the newest change of `vault` as, and its device (`None`: none).
fn newest_change(url: &str, token: &str, vault: &str) -> (String, Option<String>) {
    let page = api(
        Method::GET,
        &format!("{url}/vaults/{vault}/changes?since=0&limit=1000"),
        Some(token),
        &Value::Null,
    );
    let last = page["changes"].as_array().unwrap().last().unwrap().clone();
    (
        last["actor"].as_str().unwrap().to_owned(),
        last["device"].as_str().map(str::to_owned),
    )
}

/// R-3.4.36 (§Q22 (b)) in the desktop app, against the real server at `direct` reached as `url`
/// (itself, or the self-signed TLS proxy whose certificate was accepted, R-3.4.33): Connect's
/// `accounts_issue_agent_token` refuses a vault that is not open, one that does not sync and a
/// name a token cannot have; it issues the role the access asks for and keeps the token; the
/// vault's rounds push the agent's work with it, so the server records the agent with no
/// device; revoked, the agent's work waits and the vault's status is `agentSignIn`, logged as
/// an expected outcome.
fn agent_sign_in_journey(desk: &Desk, url: &str, direct: &str, work: &Path, config: &Path) {
    let token = other_device(direct);
    let a = work.join("Work");
    let a_id = desk.open(&a);
    desk.ok("sync_upload", json!({"vault": a_id, "server": url}));
    desk.heard(&a_id, |s| s["state"] == "synced");
    let (_, vault_id) = remote_of(&a);
    let issue = |vault: &str, agent: &str, read_only: bool| {
        desk.invoke(
            "accounts_issue_agent_token",
            json!({"vault": vault, "agent": agent, "readOnly": read_only}),
        )
    };

    // Refusals before the server is asked.
    let local = desk.open(&work.join("Local"));
    assert_eq!(
        issue(&local, "claude", false).unwrap_err()["code"],
        "notConnected"
    );
    let bad = issue(&a_id, "clöde", false).unwrap_err();
    assert_eq!(
        (&bad["code"], &bad["field"]),
        (&json!("invalid"), &json!("agent"))
    );
    assert_eq!(
        issue("not-open", "claude", false).unwrap_err()["code"],
        "notFound"
    );

    // The access chosen is the token's role, and the token is kept for the agent.
    let store = vault_core::sync::account::AccountStore::new(None, Some(config.to_path_buf()));
    for (agent, read_only, role) in [("reader", true, "viewer"), ("claude", false, "editor")] {
        let view = issue(&a_id, agent, read_only).unwrap();
        assert_eq!(view["name"], agent);
        assert_eq!(view["role"], role);
        assert_eq!(view["keptHere"], true);
        assert_eq!(view["refused"], false);
        assert_eq!(view["vaultIds"], json!([vault_id]));
        let kept = store.agent(url, agent).unwrap().unwrap();
        assert_eq!(
            (kept.role.as_str(), kept.token_id.as_str()),
            (role, view["id"].as_str().unwrap())
        );
        assert!(store.agent_secret(url, agent).is_some());
    }

    // The vault's round pushes claude's work with claude's own token.
    write_as_agent(&a, "claude", "Claude.md", "by claude\n");
    wait_until("claude's work on the server", || {
        server_files(direct, &token, &vault_id).contains(&"Claude.md".to_owned())
    });
    assert_eq!(
        newest_change(direct, &token, &vault_id),
        ("agent:claude".to_owned(), None)
    );

    // Revoked on the server: claude's work waits, and the vault says its sign-in needs renewing.
    let claude = store.agent(url, "claude").unwrap().unwrap();
    api(
        Method::DELETE,
        &format!("{direct}/agent-tokens/{}", claude.token_id),
        Some(&token),
        &Value::Null,
    );
    desk.events.lock().unwrap().clear();
    write_as_agent(&a, "claude", "Waits.md", "waits\n");
    desk.heard(&a_id, |s| {
        s["state"] == "error" && s["code"] == "agentSignIn"
    });
    assert!(!server_files(direct, &token, &vault_id).contains(&"Waits.md".to_owned()));
    assert!(store.agent(url, "claude").unwrap().unwrap().refused);
    // An expected outcome: the failed round is logged at info, never as a warning (E9).
    let log = shell_log().text();
    let lines: Vec<&str> = log
        .lines()
        .filter(|l| l.contains("sync round failed") && l.contains(&a_id))
        .collect();
    assert!(!lines.is_empty(), "no failed round in {log}");
    assert!(lines.iter().all(|l| l.contains(" INFO ")), "{lines:?}");

    // Renewed in Connect: a new token, and the waiting work goes as claude.
    let renewed = issue(&a_id, "claude", false).unwrap();
    assert_ne!(renewed["id"].as_str().unwrap(), claude.token_id);
    wait_until("the waiting work on the server", || {
        server_files(direct, &token, &vault_id).contains(&"Waits.md".to_owned())
    });
    assert_eq!(
        newest_change(direct, &token, &vault_id),
        ("agent:claude".to_owned(), None)
    );
}

/// R-3.4.36 against the server itself (review app-shell#3, app-shell#4).
#[test]
fn r_3_4_36_a_local_agent_s_own_sign_in_in_the_app() {
    let store = Seaweed::start(false);
    let server = Server::start(&store, "vaults-agents");
    let url = server.url.clone();
    let home = tempfile::tempdir().unwrap();
    let config = home.path().join("allmend");
    let desk = Desk::new(&config);
    let work = tempfile::tempdir().unwrap();
    desk.ok(
        "accounts_sign_up",
        json!({"server": url, "email": EMAIL, "password": PASSWORD, "deviceName": "desk"}),
    );
    agent_sign_in_journey(&desk, &url, &url, work.path(), &config);
    server.assert_no_error_lines();
}

/// R-3.4.36, R-3.4.33: the agent's own pushes go over the certificate accepted for a
/// self-signed server, as the device's do (review app-shell#3).
#[test]
fn r_3_4_36_a_local_agent_s_own_sign_in_over_an_accepted_certificate() {
    let store = Seaweed::start(false);
    let server = Server::start(&store, "vaults-agents-tls");
    let proxy = TlsProxy::start(&server.url, "self-signed");
    let url = format!("https://127.0.0.1:{}", proxy.port);
    let home = tempfile::tempdir().unwrap();
    let config = home.path().join("allmend");
    let desk = Desk::new(&config);
    let work = tempfile::tempdir().unwrap();
    desk.ok(
        "accounts_accept_certificate",
        json!({"server": url, "fingerprint": fingerprint_of("self-signed")}),
    );
    desk.ok(
        "accounts_sign_up",
        json!({"server": url, "email": EMAIL, "password": PASSWORD, "deviceName": "desk"}),
    );
    agent_sign_in_journey(&desk, &url, &server.url, work.path(), &config);
    server.assert_no_error_lines();
}

/// New vault (docs/proposals/open-vaults-and-unknown-projects.md §3): the page asks whether a
/// picked folder can take it before making the vault there, refused as Open from server refuses
/// its folder, and nothing is written either way.
#[test]
fn a_new_vault_goes_only_into_an_empty_folder_the_user_picked() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let desk = Desk::new(&home.path().join("allmend"));
    let check = |folder: &Path| {
        desk.invoke(
            "sync_check_new_folder",
            json!({"folder": folder.display().to_string()}),
        )
    };

    let empty = work.path().join("Garden");
    std::fs::create_dir_all(&empty).unwrap();
    // Not picked: refused, as every folder the shell did not get from the user (R-3.6.34).
    assert_eq!(check(&empty).unwrap_err()["code"], "invalid");
    desk.app.state::<Vaults>().grant(&empty);
    assert_eq!(check(&empty), Ok(Value::Null));
    assert!(is_empty(&empty));

    let full = work.path().join("Full");
    std::fs::create_dir_all(&full).unwrap();
    write(&full, "x.md", "x\n");
    desk.app.state::<Vaults>().grant(&full);
    let refused = check(&full).unwrap_err();
    assert_eq!(
        (refused["code"].as_str(), refused["field"].as_str()),
        (Some("notEmpty"), Some("folder"))
    );

    // A vault, or an empty folder inside one, never takes a second vault (R-3.6.28).
    let vault = work.path().join("Vault");
    desk.open(&vault);
    let inside = vault.join("Sub");
    std::fs::create_dir_all(&inside).unwrap();
    desk.app.state::<Vaults>().grant(&inside);
    for folder in [&vault, &inside] {
        let refused = check(folder).unwrap_err();
        assert_eq!(
            (refused["code"].as_str(), refused["field"].as_str()),
            (Some("invalid"), Some("folder"))
        );
    }
    assert!(is_empty(&inside));
}

/// The product owner, 2026-12-26: a vault uploaded under another name than its own showed its
/// own once opened from the server, and Open from server didn't know it was open already. An
/// Upload under a name typed names the vault so at once; opened from the server, a vault is named
/// as the server lists it (R-3.12.12, R-3.4.34); and the server's list names the open vault that
/// syncs with each server vault (R-3.6.170).
#[test]
fn r_3_12_12_a_vault_opened_from_the_server_is_named_as_listed_and_known_as_open() {
    let store = Seaweed::start(false);
    let server = Server::start(&store, "vaults-sync-named");
    let url = server.url.clone();
    let home = tempfile::tempdir().unwrap();
    let desk = Desk::new(&home.path().join("allmend"));
    let work = tempfile::tempdir().unwrap();
    desk.ok(
        "accounts_sign_up",
        json!({"server": url, "email": EMAIL, "password": PASSWORD, "deviceName": "desk"}),
    );

    let a = work.path().join("Vault");
    let a_id = desk.open(&a);
    write(&a, "Plan.md", "# Plan\n- [ ] ship app sync\n");
    desk.ok(
        "sync_upload",
        json!({"vault": a_id, "server": url, "name": "Garden"}),
    );
    // The product owner, 2026-12-26 (Q1 "rename at once"): the vault uploaded under a name typed
    // is named so at once, a minimal edit of `name` alone.
    let config = read(&a, ".allmend/config.toml").unwrap();
    assert!(config.contains("name = \"Garden\""), "{config}");
    let listed_now = desk.ok("core_list_vaults", json!({}));
    assert!(
        listed_now
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["id"] == a_id && v["name"] == "Garden"),
        "{listed_now}"
    );
    let (_, vault_id) = remote_of(&a);
    let b = work.path().join("Phone");
    std::fs::create_dir_all(&b).unwrap();
    desk.app.state::<Vaults>().grant(&b);
    let opened = desk.ok(
        "sync_open",
        json!({"server": url, "vaultId": vault_id, "folder": b.display().to_string()}),
    );
    let b_id = opened["vault"].as_str().unwrap().to_owned();
    let vaults = desk.ok("core_list_vaults", json!({}));
    let named = |id: &str| {
        vaults
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["id"] == id)
            .map(|v| v["name"].clone())
    };
    assert_eq!(named(&b_id), Some(json!("Garden")), "{vaults}");
    assert!(
        read(&b, ".allmend/config.toml").is_some_and(|c| c.contains("name = \"Garden\"")),
        "{:?}",
        read(&b, ".allmend/config.toml")
    );

    let listed = desk.ok("sync_server_vaults", json!({"server": url}));
    let open = &listed[0]["open"];
    assert!(open == &json!(a_id) || open == &json!(b_id), "{listed}");
    // Closed, it is no longer open here.
    desk.ok("core_close_vault", json!({"vault": a_id}));
    desk.ok("core_close_vault", json!({"vault": b_id}));
    let closed = desk.ok("sync_server_vaults", json!({"server": url}));
    assert_eq!(closed[0].get("open"), None, "{closed}");
    server.assert_no_error_lines();
}
