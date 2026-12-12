// SPDX-License-Identifier: AGPL-3.0-or-later
//! The app's updates (R-3.6.168) against a real HTTP server on 127.0.0.1 serving `latest.json`
//! and the update, as GitHub's release downloads do, through Tauri's updater as the app sets it
//! up (tauri.conf.json's `plugins.updater`, `requireSignedVersion` among it), with a test key:
//! its public half and signatures of fixed payloads are in tests/fixtures/update; its private
//! half is in no file of the repository.
#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tauri::test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder};
use tauri::webview::{InvokeRequest, WebviewWindowBuilder};
use tauri::{App, Manager, WebviewUrl};
use tauri_plugin_updater::{UpdaterBuilder, UpdaterExt};
use vault_app::update::{
    Checked, Installs, Progress, Updates, check_with, download, install, plain_target,
};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/update")
        .join(name)
}

fn read(name: &str) -> Vec<u8> {
    std::fs::read(fixture(name)).unwrap()
}

fn text(name: &str) -> String {
    String::from_utf8(read(name)).unwrap().trim().to_owned()
}

/// A tiny HTTP/1.1 server ([`release`]): each path answers its body, anything else 404; it
/// records the paths asked for.
struct Server {
    base: String,
    requests: Arc<Mutex<Vec<String>>>,
}

impl Server {
    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

fn answer(mut stream: TcpStream, routes: &[(&'static str, Vec<u8>)], seen: &Mutex<Vec<String>>) {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if stream.read(&mut byte).unwrap_or(0) == 0 {
            return;
        }
        head.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&head);
    let path = head.split_whitespace().nth(1).unwrap_or("").to_owned();
    seen.lock().unwrap().push(path.clone());
    let (status, body): (&str, &[u8]) = routes
        .iter()
        .find(|(p, _)| *p == path)
        .map_or(("404 Not Found", b"".as_slice()), |(_, b)| {
            ("200 OK", b.as_slice())
        });
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(body);
}

/// `latest.json` announcing `version`, its update at `/payload` with `signature`, for this
/// platform's plain target (and the `AppImage`'s own entry on Linux).
fn manifest(server_base: &str, version: &str, signature: &str) -> Vec<u8> {
    let entry = json!({ "url": format!("{server_base}/payload"), "signature": signature });
    let mut platforms = serde_json::Map::new();
    platforms.insert(plain_target(), entry.clone());
    platforms.insert(format!("{}-appimage", plain_target()), entry);
    serde_json::to_vec(&json!({
        "version": version,
        "notes": "What changed in this version.",
        "pub_date": "2026-12-12T10:00:00Z",
        "platforms": platforms,
    }))
    .unwrap()
}

/// Serves `latest.json` for `version` with the update signed by `signature`.
fn release(version: &str, signature: &str, payload: Vec<u8>) -> Server {
    // The manifest names the server's own address, known once it listens: bind, then serve.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let routes = vec![
        ("/latest.json", manifest(&base, version, signature)),
        ("/payload", payload),
    ];
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = requests.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            answer(stream, &routes, &seen);
        }
    });
    Server { base, requests }
}

fn app() -> App<MockRuntime> {
    vault_app::with_commands(mock_builder())
        .build(tauri::generate_context!(test = true))
        .unwrap()
}

/// The app's updater, pointed at `server` and the test key.
fn updater(app: &App<MockRuntime>, server: &Server) -> UpdaterBuilder {
    app.updater_builder()
        .endpoints(vec![server.url("/latest.json").parse().unwrap()])
        .unwrap()
        .pubkey(text("test-key.pub"))
}

fn block_on<T>(f: impl std::future::Future<Output = T>) -> T {
    tauri::async_runtime::block_on(f)
}

/// `f` with its own thread's log captured.
fn logged<T>(f: impl FnOnce() -> T) -> (T, String) {
    let buffer = test_support::LogBuffer::default();
    let writer = buffer.clone();
    let out =
        tracing::subscriber::with_default(vault_app::log_subscriber(move || writer.clone()), f);
    (out, buffer.text())
}

#[test]
fn r_3_6_168_a_newer_published_version_is_offered_with_its_notes() {
    let app = app();
    let server = release("0.2.0", &text("payload-0.2.0.sig"), read("payload"));
    let (checked, update) = block_on(check_with(
        updater(&app, &server),
        Installs::InPlace,
        "0.1.0",
    ))
    .unwrap();
    assert_eq!(
        checked,
        Checked::Available {
            version: "0.2.0".into(),
            current: "0.1.0".into(),
            notes: Some("What changed in this version.".into()),
            date: Some("2026-12-12T10:00:00Z".into()),
            in_place: true,
            page: "https://github.com/chaordic-io/allmend/releases/tag/v0.2.0".into(),
        }
    );
    assert!(update.is_some());
    // The check fetched the manifest only: nothing is downloaded before the user asks.
    assert_eq!(server.requests(), ["/latest.json"]);
}

#[test]
fn r_3_6_168_the_check_compares_with_the_running_version_it_is_given() {
    // Whatever version the app's own manifest says: the comparison and the version reported are
    // the one passed in, so a version bump of the app never changes what these tests see.
    let app = app();
    let server = release("0.2.0", &text("payload-0.2.0.sig"), read("payload"));
    let (checked, _) = block_on(check_with(
        updater(&app, &server),
        Installs::InPlace,
        "0.1.7",
    ))
    .unwrap();
    assert!(
        matches!(&checked, Checked::Available { current, .. } if current == "0.1.7"),
        "{checked:?}"
    );
    for running in ["0.2.0", "1.0.0"] {
        let (checked, update) = block_on(check_with(
            updater(&app, &server),
            Installs::InPlace,
            running,
        ))
        .unwrap();
        assert_eq!(
            checked,
            Checked::UpToDate {
                version: running.into()
            }
        );
        assert!(update.is_none());
    }
    let refused = block_on(check_with(
        updater(&app, &server),
        Installs::InPlace,
        "not a version",
    ));
    assert_eq!(refused.err().map(|e| e.code), Some("internal"));
}

#[test]
fn r_3_6_168_the_same_or_an_older_version_is_not_offered() {
    let app = app();
    let running = app.package_info().version.to_string();
    for version in [running.as_str(), "0.0.9"] {
        let server = release(version, &text("payload-0.2.0.sig"), read("payload"));
        let (checked, update) = block_on(check_with(
            updater(&app, &server),
            Installs::InPlace,
            &running,
        ))
        .unwrap();
        assert_eq!(
            checked,
            Checked::UpToDate {
                version: running.clone()
            },
            "{version}"
        );
        assert!(update.is_none());
    }
}

#[test]
fn r_3_6_168_a_deb_or_rpm_is_offered_the_release_page_and_nothing_to_install() {
    let app = app();
    let server = release("0.2.0", &text("payload-0.2.0.sig"), read("payload"));
    let (checked, update) = block_on(check_with(
        updater(&app, &server),
        Installs::ReleasePage,
        "0.1.0",
    ))
    .unwrap();
    assert!(
        matches!(&checked, Checked::Available { in_place: false, version, .. } if version == "0.2.0"),
        "{checked:?}"
    );
    assert!(update.is_none());
}

#[test]
fn r_3_6_168_an_unreachable_github_is_unavailable_and_no_error_log() {
    let app = app();
    // A port that was free a moment ago: nothing answers there.
    let closed = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/latest.json", closed.local_addr().unwrap());
    drop(closed);
    let builder = app
        .updater_builder()
        .endpoints(vec![url.parse().unwrap()])
        .unwrap()
        .pubkey(text("test-key.pub"));
    let (result, log) = logged(|| block_on(check_with(builder, Installs::InPlace, "0.1.0")));
    assert_eq!(result.err().map(|e| e.code), Some("unavailable"));
    assert!(test_support::error_log_lines(&log).is_empty(), "{log}");
}

#[test]
fn r_3_6_168_the_download_is_verified_and_reports_its_progress() {
    let app = app();
    let server = release("0.2.0", &text("payload-0.2.0.sig"), read("payload"));
    let (_, update) = block_on(check_with(
        updater(&app, &server),
        Installs::InPlace,
        "0.1.0",
    ))
    .unwrap();
    let mut reports = Vec::new();
    let bytes = block_on(download(&update.unwrap(), |p| reports.push(p))).unwrap();
    assert_eq!(bytes, read("payload"));
    let size = read("payload").len() as u64;
    assert_eq!(
        reports.last(),
        Some(&Progress {
            downloaded: size,
            total: Some(size)
        })
    );
}

#[test]
fn r_3_6_168_an_update_whose_signature_is_wrong_is_refused_with_one_error_log() {
    let app = app();
    // The signature of another file: what a tampered download would carry.
    let server = release("0.2.0", &text("other-0.2.0.sig"), read("payload"));
    let (_, update) = block_on(check_with(
        updater(&app, &server),
        Installs::InPlace,
        "0.1.0",
    ))
    .unwrap();
    let update = update.unwrap();
    let (result, log) = logged(|| block_on(download(&update, |_| {})));
    assert_eq!(result.err().map(|e| e.code), Some("invalid"));
    assert_eq!(test_support::error_log_lines(&log).len(), 1, "{log}");
}

#[test]
fn r_3_6_168_a_signature_not_bound_to_the_version_is_refused() {
    // `requireSignedVersion` (tauri.conf.json): an older release's genuine signature can't be
    // announced as a newer version.
    let app = app();
    let server = release("0.2.0", &text("payload-unversioned.sig"), read("payload"));
    let (_, update) = block_on(check_with(
        updater(&app, &server),
        Installs::InPlace,
        "0.1.0",
    ))
    .unwrap();
    let update = update.unwrap();
    let (result, log) = logged(|| block_on(download(&update, |_| {})));
    assert_eq!(result.err().map(|e| e.code), Some("invalid"));
    assert_eq!(test_support::error_log_lines(&log).len(), 1, "{log}");
}

#[test]
fn r_3_6_168_a_version_signed_for_another_is_refused() {
    // The 0.2.0 update announced as 0.3.0.
    let app = app();
    let server = release("0.3.0", &text("payload-0.2.0.sig"), read("payload"));
    let (_, update) = block_on(check_with(
        updater(&app, &server),
        Installs::InPlace,
        "0.1.0",
    ))
    .unwrap();
    let update = update.unwrap();
    let (result, log) = logged(|| block_on(download(&update, |_| {})));
    assert_eq!(result.err().map(|e| e.code), Some("invalid"));
    assert_eq!(test_support::error_log_lines(&log).len(), 1, "{log}");
}

#[cfg(target_os = "linux")]
#[test]
fn r_3_6_168_an_appimage_is_replaced_in_place_keeping_its_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let app = app();
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("Allmend.AppImage");
    std::fs::write(&program, b"\x7fELF the running version").unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let server = release("0.2.0", &text("payload-0.2.0.sig"), read("payload"));
    let builder = updater(&app, &server).executable_path(&program);
    let (_, update) = block_on(check_with(builder, Installs::InPlace, "0.1.0")).unwrap();
    let update = update.unwrap();
    let bytes = block_on(download(&update, |_| {})).unwrap();
    install(&update, &bytes).unwrap();
    assert_eq!(std::fs::read(&program).unwrap(), read("payload"));
    let mode = std::fs::metadata(&program).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o755);
}

#[cfg(target_os = "linux")]
#[test]
fn r_3_6_168_a_payload_that_is_no_appimage_leaves_the_program_as_it_was() {
    // Signed, but not an AppImage (what a mix-up of files in a release would be).
    let app = app();
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("Allmend.AppImage");
    std::fs::write(&program, b"\x7fELF the running version").unwrap();
    let server = release("0.2.0", &text("payload-0.2.0.sig"), read("payload"));
    let builder = updater(&app, &server).executable_path(&program);
    let (_, update) = block_on(check_with(builder, Installs::InPlace, "0.1.0")).unwrap();
    let update = update.unwrap();
    let (result, _) = logged(|| install(&update, b"not a program"));
    // The signature no longer matches the bytes: refused before anything is touched.
    assert_eq!(result.err().map(|e| e.code), Some("io"));
    assert_eq!(
        std::fs::read(&program).unwrap(),
        b"\x7fELF the running version"
    );
}

/// A command as the webview `main` calls it.
fn invoke(
    webview: &tauri::WebviewWindow<MockRuntime>,
    cmd: &str,
    args: Value,
) -> Result<Value, Value> {
    let request = InvokeRequest {
        cmd: cmd.into(),
        callback: tauri::ipc::CallbackFn(0),
        error: tauri::ipc::CallbackFn(1),
        url: "tauri://localhost".parse().unwrap(),
        body: tauri::ipc::InvokeBody::Json(args),
        headers: tauri::http::HeaderMap::default(),
        invoke_key: INVOKE_KEY.to_owned(),
    };
    get_ipc_response(webview, request).map(|b| b.deserialize::<Value>().unwrap_or(Value::Null))
}

#[test]
fn r_3_6_168_a_build_that_isnt_bundled_offers_nothing_and_installs_nothing() {
    let app = app();
    let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
        .build()
        .unwrap();
    // A test binary is no bundle: the check asks nothing of the network.
    assert_eq!(
        invoke(&webview, "update_check", json!({})),
        Ok(json!({ "kind": "notBundled" }))
    );
    // Nothing offered or downloaded: the install refuses, the app goes on.
    let refused = invoke(&webview, "update_install", json!({ "version": "0.2.0" })).unwrap_err();
    assert_eq!(refused["code"], "conflict");
}

#[test]
fn r_3_6_168_only_the_version_offered_or_downloaded_is_taken() {
    let app = app();
    let server = release("0.2.0", &text("payload-0.2.0.sig"), read("payload"));
    let (_, update) = block_on(check_with(
        updater(&app, &server),
        Installs::InPlace,
        "0.1.0",
    ))
    .unwrap();
    let update = update.unwrap();
    let updates = Updates::default();
    assert_eq!(
        updates.offered("0.2.0").err().map(|e| e.code),
        Some("conflict")
    );
    updates.offer(Some(update.clone()));
    assert_eq!(
        updates.offered("0.3.0").err().map(|e| e.code),
        Some("conflict")
    );
    assert_eq!(updates.offered("0.2.0").unwrap().version, "0.2.0");
    // A download of another version is refused and kept: asking for the right one still gets it.
    updates.keep_downloaded(update, read("payload"));
    assert_eq!(
        updates.take_downloaded("0.3.0").err().map(|e| e.code),
        Some("conflict")
    );
    let (taken, bytes) = updates.take_downloaded("0.2.0").unwrap();
    assert_eq!((taken.version.as_str(), bytes), ("0.2.0", read("payload")));
    // Taken once: it is gone.
    assert_eq!(
        updates.take_downloaded("0.2.0").err().map(|e| e.code),
        Some("conflict")
    );
}

#[test]
fn r_3_6_168_the_download_command_takes_the_version_and_a_progress_channel() {
    let app = app();
    let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
        .build()
        .unwrap();
    // The arguments as the UI sends them (app/src/platform/tauri.ts `createTauriUpdates`): a
    // channel crosses the bridge as its callback id.
    let args = json!({ "version": "0.2.0", "progress": "__CHANNEL__:7" });
    // Nothing offered: refused, nothing downloaded.
    let refused = invoke(&webview, "update_download", args.clone()).unwrap_err();
    assert_eq!(refused["code"], "conflict", "{refused}");
    // Offered: downloaded, verified and kept for the install; the install refuses another version
    // and keeps it.
    let server = release("0.2.0", &text("payload-0.2.0.sig"), read("payload"));
    let (_, update) = block_on(check_with(
        updater(&app, &server),
        Installs::InPlace,
        "0.1.0",
    ))
    .unwrap();
    app.state::<Updates>().offer(update);
    assert_eq!(invoke(&webview, "update_download", args), Ok(Value::Null));
    assert_eq!(server.requests(), ["/latest.json", "/payload"]);
    let refused = invoke(&webview, "update_install", json!({ "version": "0.3.0" })).unwrap_err();
    assert_eq!(refused["code"], "conflict");
    let (_, bytes) = app.state::<Updates>().take_downloaded("0.2.0").unwrap();
    assert_eq!(bytes, read("payload"));
}
