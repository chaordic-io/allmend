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
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tauri::http::HeaderMap;
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder};
use tauri::webview::{InvokeRequest, WebviewWindowBuilder};
use tauri::{App, Listener, Manager, WebviewUrl, WebviewWindow};
use test_support::{LogBuffer, Method, Seaweed, Server, api};
use vault_app::accounts::Accounts;
use vault_app::core::{CORE_EVENT, Vaults};
use vault_app::quick_capture::Registration;
use vault_core::sync::account::AccountStore;

const EMAIL: &str = "owner@example.org";
const PASSWORD: &str = "correct horse battery";

/// The shell's log, from every thread, at info: the rounds that failed are logged there with
/// their trace id, and no test here expects an error line in it (E9).
fn shell_log() -> &'static LogBuffer {
    static LOG: OnceLock<LogBuffer> = OnceLock::new();
    LOG.get_or_init(|| {
        let buffer = LogBuffer::default();
        let writer = buffer.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::new("info"))
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .finish();
        tracing::subscriber::set_global_default(subscriber).unwrap();
        buffer
    })
}

/// The app with its accounts in a config folder of its own (no keychain), and every core event
/// it sends.
struct Desk {
    app: App<MockRuntime>,
    webview: WebviewWindow<MockRuntime>,
    events: Arc<Mutex<Vec<Value>>>,
}

impl Drop for Desk {
    fn drop(&mut self) {
        // The vaults' watchers and sync threads stop before their folders are deleted.
        let vaults = self.app.state::<Vaults>();
        for open in vaults.listed() {
            let _ = vaults.close(&open.id);
        }
        if std::thread::panicking() {
            return;
        }
        let log = shell_log().text();
        let errors = test_support::error_log_lines(&log);
        assert!(
            errors.is_empty(),
            "unexpected error logs:\n{}",
            errors.join("\n")
        );
    }
}

impl Desk {
    fn new(config: &Path) -> Self {
        shell_log();
        let app = vault_app::with_commands(mock_builder())
            .build(tauri::generate_context!(test = true))
            .unwrap();
        app.manage(Registration { registered: true });
        app.state::<Accounts>()
            .use_store(AccountStore::new(None, Some(config.to_path_buf())));
        let events = Arc::new(Mutex::new(Vec::new()));
        let heard = Arc::clone(&events);
        app.listen(CORE_EVENT, move |event| {
            let value: Value = serde_json::from_str(event.payload()).unwrap();
            heard.lock().unwrap().push(value);
        });
        let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .unwrap();
        Self {
            app,
            webview,
            events,
        }
    }

    fn invoke(&self, cmd: &str, args: Value) -> Result<Value, Value> {
        let request = InvokeRequest {
            cmd: cmd.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().unwrap(),
            body: InvokeBody::Json(args),
            headers: HeaderMap::default(),
            invoke_key: INVOKE_KEY.to_owned(),
        };
        get_ipc_response(&self.webview, request)
            .map(|body| body.deserialize::<Value>().unwrap_or(Value::Null))
    }

    fn ok(&self, cmd: &str, args: Value) -> Value {
        self.invoke(cmd, args)
            .unwrap_or_else(|e| panic!("{cmd}: {e}"))
    }

    fn refused(&self, cmd: &str, args: Value) -> Value {
        self.invoke(cmd, args)
            .err()
            .unwrap_or_else(|| panic!("{cmd} succeeded"))
    }

    /// The folder, given to the shell as the folder dialog would, opened as a vault: its id.
    fn open(&self, folder: &Path) -> String {
        std::fs::create_dir_all(folder).unwrap();
        self.app.state::<Vaults>().grant(folder);
        let opened = self.ok(
            "core_open_vault",
            json!({"folder": folder.display().to_string()}),
        );
        opened["id"].as_str().unwrap().to_owned()
    }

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
    let (remote_server, vault_id) = remote_of(&a);
    assert_eq!(remote_server, url);
    let listed = desk.ok("sync_server_vaults", json!({"server": url}));
    assert_eq!(
        listed,
        json!([{"id": vault_id, "name": "Desk", "role": "owner"}])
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

    // An internal error the UI reports goes to the server of the first vault on a signed-in
    // server (R-3.8.18), where it is the one error logged.
    desk.ok(
        "report_client_error",
        json!({"code": "internal", "operation": "queryTasks", "detail": "index broken"}),
    );
    wait_until("the client error in the server's log", || {
        !server.error_lines().is_empty()
    });
    let errors = server.error_lines();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("client error reported"), "{errors:?}");
    assert!(errors[0].contains("queryTasks"), "{errors:?}");
    // Expected codes are never reported.
    desk.ok(
        "report_client_error",
        json!({"code": "notFound", "operation": "readNote", "detail": "gone"}),
    );
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(server.error_lines().len(), 1);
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
