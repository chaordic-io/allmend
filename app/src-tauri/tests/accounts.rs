// SPDX-License-Identifier: AGPL-3.0-or-later
//! Settings → Accounts through Tauri's IPC layer against a real `allmend-server` on a real S3 store
//! (`test-support`, E5; docs/proposals/app-sync.md §3.1, §3.11, §5): signing up, in and out, the
//! devices and revoking them, a token revoked on the server signing this computer out, the
//! token kept in the owner-only file in the user's config folder (no keychain here), and the
//! certificate rules: plain `http` only to this computer, a self-signed certificate only after
//! its fingerprint was accepted, warned again when it changes, and refused when it is expired,
//! for another name or from an unknown authority (`support/tls_proxy.rs`). Docker or Podman is
//! required; never skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tauri::http::HeaderMap;
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder};
use tauri::webview::{InvokeRequest, WebviewWindowBuilder};
use tauri::{App, Manager, WebviewUrl, WebviewWindow};
use test_support::{Method, Seaweed, Server, api};
use vault_app::accounts::Accounts;
use vault_app::quick_capture::Registration;
use vault_core::sync::account::{Account, AccountStore, Credentials};

#[path = "support/tls_proxy.rs"]
mod tls_proxy;
use tls_proxy::{TlsProxy, fingerprint_of};

const EMAIL: &str = "owner@example.org";
const PASSWORD: &str = "correct horse battery";

/// The app with its accounts in `config` and no keychain.
struct Shell {
    _app: App<MockRuntime>,
    webview: WebviewWindow<MockRuntime>,
    config: PathBuf,
}

impl Shell {
    fn new(config: &Path) -> Self {
        let app = vault_app::with_commands(mock_builder())
            .build(tauri::generate_context!(test = true))
            .unwrap();
        app.manage(Registration { registered: true });
        app.state::<Accounts>()
            .use_store(AccountStore::new(None, Some(config.to_path_buf())));
        let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .unwrap();
        Self {
            _app: app,
            webview,
            config: config.to_path_buf(),
        }
    }

    fn call(&self, cmd: &str, args: Value) -> Result<Value, Value> {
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
        self.call(cmd, args)
            .unwrap_or_else(|e| panic!("{cmd}: {e}"))
    }

    fn err(&self, cmd: &str, args: Value) -> Value {
        match self.call(cmd, args) {
            Ok(v) => panic!("{cmd} succeeded: {v}"),
            Err(e) => e,
        }
    }

    fn sign_in(&self, server: &str, name: &str) -> Value {
        self.ok(
            "accounts_sign_in",
            json!({"server": server, "email": EMAIL, "password": PASSWORD, "deviceName": name}),
        )
    }

    fn files(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.config).map_or_else(
            |_| Vec::new(),
            |d| {
                d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                    .collect()
            },
        );
        names.sort();
        names
    }

    fn credentials_text(&self) -> String {
        std::fs::read_to_string(self.config.join("credentials")).unwrap_or_default()
    }
}

/// The status of a bearer request to the server, for a token the app no longer holds.
fn status(url: &str, token: &str) -> u16 {
    reqwest::blocking::Client::new()
        .get(format!("{url}/me"))
        .bearer_auth(token)
        .send()
        .unwrap()
        .status()
        .as_u16()
}

fn login(url: &str, name: &str) -> Value {
    api(
        Method::POST,
        &format!("{url}/auth/login"),
        None,
        &json!({"email": EMAIL, "password": PASSWORD, "device_name": name}),
    )
}

/// R-3.4.32: the whole account journey on one server.
#[test]
#[allow(clippy::too_many_lines)] // One journey on one server: each step stands on the one before.
fn r_3_4_32_sign_up_in_and_out_and_the_devices_against_a_real_server() {
    let store = Seaweed::start(false);
    let server = Server::start(&store, "accounts");
    let url = server.url.clone();
    let home = tempfile::tempdir().unwrap();
    let shell = Shell::new(&home.path().join("allmend"));
    assert_eq!(shell.ok("accounts_list", json!({})), json!([]));

    // Plain http only to this computer; nothing is sent elsewhere.
    let refused = shell.err(
        "accounts_sign_in",
        json!({"server": "http://sync.example.org", "email": EMAIL, "password": PASSWORD}),
    );
    assert_eq!(
        (refused["code"].as_str(), refused["field"].as_str()),
        (Some("plainHttp"), Some("server"))
    );

    // A password the server does not take names its field; the first account signs up.
    let short = shell.err(
        "accounts_sign_up",
        json!({"server": url, "email": EMAIL, "password": "short"}),
    );
    assert_eq!(
        (short["code"].as_str(), short["field"].as_str()),
        (Some("refused"), Some("password"))
    );
    let signed = shell.ok(
        "accounts_sign_up",
        json!({"server": format!("{url}/"), "email": EMAIL, "password": PASSWORD, "deviceName": "laptop"}),
    );
    assert_eq!(signed["server"], url.as_str());
    assert_eq!(signed["email"], EMAIL);
    assert_eq!(signed["deviceName"], "laptop");
    assert_eq!(signed["signedIn"], true);
    assert_eq!(signed["storedIn"], "file");
    assert_eq!(shell.ok("accounts_list", json!({})), json!([signed]));

    // The token is in the owner-only file in the user's config folder, and nowhere else: the
    // accounts file beside it holds no token.
    // With the lock file the account files change under (decision
    // 2026-12-21-account-files-change-under-a-lock-file: was these two files before it).
    assert_eq!(
        shell.files(),
        ["accounts.json", "accounts.lock", "credentials"]
    );
    let creds: Value = serde_json::from_str(&shell.credentials_text()).unwrap();
    let token = creds[&url]["token"].as_str().unwrap().to_owned();
    assert!(token.starts_with("vlt_dev_"));
    let listed = std::fs::read_to_string(shell.config.join("accounts.json")).unwrap();
    assert!(!listed.contains("vlt_dev_"), "{listed}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(shell.config.join("credentials"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    // The server takes no second account; a wrong password is refused as such.
    let closed = shell.err(
        "accounts_sign_up",
        json!({"server": url, "email": "other@example.org", "password": PASSWORD}),
    );
    assert_eq!(closed["code"], "signupClosed");
    let wrong = shell.err(
        "accounts_sign_in",
        json!({"server": url, "email": EMAIL, "password": "wrong password!!"}),
    );
    assert_eq!(wrong["code"], "invalidCredentials");

    // Signing in again keeps one device: the earlier token is revoked.
    let again = shell.sign_in(&url, "laptop 2");
    assert_eq!(status(&url, &token), 401);
    let devices = shell.ok("accounts_devices", json!({"server": url}));
    assert_eq!(devices.as_array().unwrap().len(), 1, "{devices}");
    assert_eq!(devices[0]["name"], "laptop 2");
    assert_eq!(devices[0]["current"], true);
    assert_eq!(devices[0]["id"], again["deviceId"]);

    // Another device appears in the list, and the app revokes it.
    let phone = login(&url, "phone");
    let devices = shell.ok("accounts_devices", json!({"server": url}));
    assert_eq!(devices.as_array().unwrap().len(), 2, "{devices}");
    let revoked = shell.ok(
        "accounts_revoke_device",
        json!({"server": url, "deviceId": phone["device"]["id"]}),
    );
    assert_eq!(revoked, false);
    assert_eq!(status(&url, phone["token"].as_str().unwrap()), 401);

    // A token revoked on the server signs this computer out (R-3.8.6, §3.9).
    let phone = login(&url, "phone");
    api(
        Method::DELETE,
        &format!("{url}/me/devices/{}", again["deviceId"].as_str().unwrap()),
        phone["token"].as_str(),
        &json!(null),
    );
    let out = shell.err("accounts_devices", json!({"server": url}));
    assert_eq!(out["code"], "signedOut");
    assert_eq!(shell.ok("accounts_list", json!({})), json!([]));
    assert!(!shell.credentials_text().contains(&url));

    // Sign out: the server revokes the token and this computer forgets it.
    shell.sign_in(&url, "laptop");
    let creds: Value = serde_json::from_str(&shell.credentials_text()).unwrap();
    let token = creds[&url]["token"].as_str().unwrap().to_owned();
    assert_eq!(
        shell.ok("accounts_sign_out", json!({"server": url})),
        json!({"serverTold": true})
    );
    assert_eq!(status(&url, &token), 401);
    assert_eq!(shell.ok("accounts_list", json!({})), json!([]));
    assert_eq!(
        shell.err("accounts_devices", json!({"server": url}))["code"],
        "notSignedIn"
    );

    // Revoking this computer's own device signs it out.
    let me = shell.sign_in(&url, "laptop");
    assert_eq!(
        shell.ok(
            "accounts_revoke_device",
            json!({"server": url, "deviceId": me["deviceId"]}),
        ),
        true
    );
    assert_eq!(shell.ok("accounts_list", json!({})), json!([]));

    // Signing out of a server that can't be reached forgets the token all the same.
    shell.sign_in(&url, "laptop");
    server.assert_no_error_lines();
    drop(server);
    assert_eq!(
        shell.ok("accounts_sign_out", json!({"server": url})),
        json!({"serverTold": false})
    );
    assert_eq!(shell.ok("accounts_list", json!({})), json!([]));
    assert_eq!(
        shell.err(
            "accounts_sign_in",
            json!({"server": url, "email": EMAIL, "password": PASSWORD})
        )["code"],
        "unavailable"
    );
}

/// R-3.4.36, R-3.8.7 (§Q11 (a), §Q22 (b)): Settings → Agents lists the account's agent tokens
/// on a server, marked where this computer keeps one for a local agent; revoking one kept here
/// leaves it kept but refused, so that agent's work waits; stopping its use forgets it; a
/// vault that is not open gets no token.
#[test]
fn r_3_4_36_agent_tokens_listed_revoked_and_stopped_against_a_real_server() {
    let store = Seaweed::start(false);
    let server = Server::start(&store, "agent-tokens");
    let url = server.url.clone();
    let (_, vault_id) = test_support::owner_with_vault(&url, EMAIL, PASSWORD, "Shared");
    let home = tempfile::tempdir().unwrap();
    let shell = Shell::new(&home.path().join("allmend"));
    shell.sign_in(&url, "laptop");
    assert_eq!(
        shell.ok("accounts_agent_tokens", json!({"server": url})),
        json!([])
    );

    // One token from the CLI (`allmend token create`), one Connect keeps for claude.
    let accounts = AccountStore::new(None, Some(home.path().join("allmend")));
    let device = accounts.load(&url).unwrap().0;
    let api = vault_core::sync::account::AccountApi::new(
        &url,
        vault_core::sync::account::AccountApi::default_client().unwrap(),
    );
    api.create_agent_token(
        &device.token,
        "ci",
        "viewer",
        std::slice::from_ref(&vault_id),
    )
    .unwrap();
    let claude = vault_core::sync::account::issue_agent_token(
        &accounts,
        &api,
        &device.token,
        &vault_id,
        "claude",
        "editor",
    )
    .unwrap();
    let listed = shell.ok("accounts_agent_tokens", json!({"server": url}));
    let rows: Vec<(&str, &str, bool, bool)> = listed
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            (
                t["name"].as_str().unwrap(),
                t["role"].as_str().unwrap(),
                t["keptHere"].as_bool().unwrap(),
                t["refused"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("ci", "viewer", false, false),
            ("claude", "editor", true, false)
        ]
    );
    assert_eq!(listed[1]["vaultIds"], json!([vault_id]));

    // Revoked here: gone from the server, kept here as refused.
    shell.ok(
        "accounts_revoke_agent_token",
        json!({"server": url, "id": claude.token_id}),
    );
    let listed = shell.ok("accounts_agent_tokens", json!({"server": url}));
    assert_eq!(listed[1]["name"], "claude");
    assert_eq!(listed[1]["refused"], true);
    assert_eq!(listed[1]["createdAt"], Value::Null);
    // Stopping its use forgets it; the server had nothing left to revoke.
    assert_eq!(
        shell.ok(
            "accounts_forget_agent_token",
            json!({"server": url, "agent": "Claude"}),
        ),
        true
    );
    assert_eq!(
        shell
            .ok("accounts_agent_tokens", json!({"server": url}))
            .as_array()
            .unwrap()
            .len(),
        1
    );
    restores_an_agent_s_access(&shell, &url, &vault_id);
    let refused = shell.err(
        "accounts_issue_agent_token",
        json!({"vault": "not-open", "agent": "claude", "readOnly": false}),
    );
    assert_eq!(refused["code"], "notFound");
    server.assert_no_error_lines();
}

/// A cancelled Connect gives an agent back the access it had (R-3.6.78, assumed 2026-12-23, not
/// confirmed): its role and vaults, kept here for its pushes; a role no token has is refused.
fn restores_an_agent_s_access(shell: &Shell, url: &str, vault_id: &str) {
    let restored = shell.ok(
        "accounts_restore_agent_token",
        json!({"server": url, "agent": "claude", "role": "viewer", "vaultIds": [vault_id]}),
    );
    assert_eq!(
        (&restored["name"], &restored["role"], &restored["vaultIds"]),
        (&json!("claude"), &json!("viewer"), &json!([vault_id]))
    );
    assert_eq!(restored["keptHere"], true);
    let wrong = shell.err(
        "accounts_restore_agent_token",
        json!({"server": url, "agent": "claude", "role": "owner", "vaultIds": [vault_id]}),
    );
    assert_eq!(
        (&wrong["code"], &wrong["field"]),
        (&json!("invalid"), &json!("role"))
    );
}

/// R-3.4.32, R-3.4.33: a sign-in `allmend login` made to a plain `http://` server on another
/// computer, which the app may not talk to, is signed out here all the same (the server is not
/// told), from Sign out and from revoking this computer's own device.
#[test]
fn r_3_4_32_a_cli_sign_in_over_plain_http_is_signed_out_without_the_server() {
    let config = tempfile::tempdir().unwrap();
    let shell = Shell::new(config.path());
    let store = AccountStore::new(None, Some(config.path().to_path_buf()));
    let server = "http://sync.example.org";
    let keep = |device_id: &str| {
        store
            .store(
                server,
                &Credentials {
                    token: "vlt_dev_cli".to_owned(),
                    device_id: device_id.to_owned(),
                    device_name: "cli".to_owned(),
                },
            )
            .unwrap();
        store
            .update_server(server, |e| {
                e.account = Some(Account {
                    email: EMAIL.to_owned(),
                    device_id: device_id.to_owned(),
                    device_name: "cli".to_owned(),
                });
            })
            .unwrap();
    };
    keep("dev1");
    let listed = shell.ok("accounts_list", json!({}));
    assert_eq!(listed[0]["signedIn"], true, "{listed}");
    assert_eq!(
        shell.ok("accounts_sign_out", json!({"server": format!("{server}/")})),
        json!({"serverTold": false})
    );
    assert_eq!(shell.ok("accounts_list", json!({})), json!([]));
    assert!(!shell.credentials_text().contains(server));

    keep("dev2");
    assert_eq!(
        shell.ok(
            "accounts_revoke_device",
            json!({"server": server, "deviceId": "dev2"})
        ),
        true
    );
    assert_eq!(shell.ok("accounts_list", json!({})), json!([]));
    // Anything else on such a server is still refused.
    assert_eq!(
        shell.err("accounts_devices", json!({"server": server}))["code"],
        "plainHttp"
    );
}

/// R-3.4.33: a self-signed certificate is trusted only after its fingerprint was accepted, warned
/// again when it changes, and refused when it is expired, for another name or from an unknown
/// authority.
#[test]
#[allow(clippy::too_many_lines)] // One journey on one server: each step stands on the one before.
fn r_3_4_33_a_self_signed_certificate_only_after_the_user_accepted_it() {
    let store = Seaweed::start(false);
    let server = Server::start(&store, "tls");
    let proxy = TlsProxy::start(&server.url, "self-signed");
    let url = format!("https://127.0.0.1:{}", proxy.port);
    let home = tempfile::tempdir().unwrap();
    let shell = Shell::new(&home.path().join("allmend"));
    let first = fingerprint_of("self-signed");

    // The warning: the fingerprint to compare with the server's; nothing is sent before it
    // is accepted, so nothing is kept.
    assert_eq!(
        shell.ok("accounts_check_certificate", json!({"server": url})),
        json!({"kind": "selfSigned", "fingerprint": first})
    );
    let warned = shell.err(
        "accounts_sign_up",
        json!({"server": url, "email": EMAIL, "password": PASSWORD}),
    );
    assert_eq!(warned["code"], "certificate");
    assert_eq!(
        warned["certificate"],
        json!({"kind": "selfSigned", "fingerprint": first})
    );
    assert_eq!(shell.files(), Vec::<String>::new());

    // Only the fingerprint shown is accepted.
    let mismatch = shell.err(
        "accounts_accept_certificate",
        json!({"server": url, "fingerprint": "00".repeat(32)}),
    );
    assert_eq!(
        (mismatch["code"].as_str(), mismatch["field"].as_str()),
        (Some("certificate"), Some("fingerprint"))
    );
    assert_eq!(
        shell.ok(
            "accounts_accept_certificate",
            json!({"server": url, "fingerprint": first.to_uppercase()}),
        ),
        json!(first)
    );
    assert_eq!(
        shell.ok("accounts_check_certificate", json!({"server": url})),
        Value::Null
    );
    let signed = shell.ok(
        "accounts_sign_up",
        json!({"server": url, "email": EMAIL, "password": PASSWORD, "deviceName": "laptop"}),
    );
    assert_eq!(signed["certificate"], first.as_str());
    assert_eq!(
        shell
            .ok("accounts_devices", json!({"server": url}))
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // Another certificate (a renewal, or someone in between) warns with both fingerprints, and
    // nothing reaches the server until it is accepted; the sign-in stays.
    let second = fingerprint_of("renewed");
    proxy.present("renewed");
    let changed = shell.err("accounts_devices", json!({"server": url}));
    assert_eq!(changed["code"], "certificate");
    assert_eq!(
        changed["certificate"],
        json!({"kind": "changed", "pinned": first, "presented": second})
    );
    assert_eq!(shell.ok("accounts_list", json!({}))[0]["signedIn"], true);
    shell.ok(
        "accounts_accept_certificate",
        json!({"server": url, "fingerprint": second}),
    );
    assert_eq!(
        shell
            .ok("accounts_devices", json!({"server": url}))
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // Forgotten, it warns again.
    shell.ok("accounts_forget_certificate", json!({"server": url}));
    assert_eq!(
        shell.ok("accounts_list", json!({}))[0]["certificate"],
        Value::Null
    );
    assert_eq!(
        shell.ok("accounts_check_certificate", json!({"server": url})),
        json!({"kind": "selfSigned", "fingerprint": second})
    );

    // Refused, and never acceptable: expired, another name, an unknown authority.
    for (cert, kind) in [
        ("expired", "expired"),
        ("other-name", "wrongName"),
        ("issued", "unknownIssuer"),
    ] {
        proxy.present(cert);
        let problem = shell.ok("accounts_check_certificate", json!({"server": url}));
        assert_eq!(
            problem,
            json!({"kind": kind, "fingerprint": fingerprint_of(cert)}),
            "{cert}"
        );
        let refused = shell.err(
            "accounts_accept_certificate",
            json!({"server": url, "fingerprint": fingerprint_of(cert)}),
        );
        assert_eq!(
            (refused["code"].as_str(), refused["field"].as_str()),
            (Some("certificate"), Some("server")),
            "{cert}"
        );
        assert_eq!(
            shell.ok("accounts_list", json!({}))[0]["certificate"],
            Value::Null,
            "{cert}"
        );
    }

    // An accepted certificate that has since expired is refused too.
    proxy.present("expired");
    shell.ok("accounts_forget_certificate", json!({"server": url}));
    let store = AccountStore::new(None, Some(shell.config.clone()));
    store
        .update_server(&url, |e| e.certificate = Some(fingerprint_of("expired")))
        .unwrap();
    assert_eq!(
        shell.err("accounts_devices", json!({"server": url}))["certificate"]["kind"],
        "expired"
    );
    server.assert_no_error_lines();
}
