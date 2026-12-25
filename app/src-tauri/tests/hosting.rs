// SPDX-License-Identifier: AGPL-3.0-or-later
//! The desktop app's side of hosting (docs/proposals/app-sync.md §3.16; task app-sync/20) through
//! Tauri's IPC layer against a real `allmend-server` on a real S3 store (`test-support`, E5):
//! finding the server from an email address or a domain (R-3.8.22), directly or through a
//! redirect, and refused where nothing is published; what the server offers (R-3.8.20); an
//! invited address creating its account on a closed server and accepting the invite, with its
//! refusals (R-3.8.2, R-3.8.8); the Server page for the operator and for a member (R-3.6.175,
//! R-3.8.23); a vault exported to a file and imported as a new vault, a broken archive refused
//! (R-3.8.24); and a vault quota said as the quota on Upload and on import (R-3.8.21). Docker or
//! Podman is required; never skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tauri::Manager;
use test_support::{Method, Seaweed, Server, api};
use vault_app::accounts::server::ArchiveFiles;

#[path = "support/desk.rs"]
#[allow(dead_code)] // Shared with tests/vaults_sync.rs; this file uses no error lines or events.
mod desk;
use desk::Desk;

const OWNER: &str = "owner@example.org";
const SAM: &str = "sam@example.org";
const PASSWORD: &str = "correct horse battery";

impl Desk {
    /// The archive dialogs answer `path` from now on (`None`: cancelled).
    fn archive_dialog(&self, path: Option<PathBuf>) {
        self.app.state::<ArchiveFiles>().answer_with(path);
    }
}

/// A web server on this computer that answers every request with `answer` (status line,
/// headers and body), for a domain that publishes its document elsewhere or not at all. Its
/// address (`127.0.0.1:<port>`).
fn domain(answer: String) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                line.clear();
            }
            let _ = stream.write_all(answer.as_bytes());
        }
    });
    address
}

fn answer(status: &str, headers: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// R-3.8.22: the desktop app finds a server from an email address or a domain, through the
/// domain's own document or a redirect to the server's; a domain that publishes nothing, one
/// that names no server, and one out of reach are each refused as such.
#[test]
fn r_3_8_22_the_desktop_finds_its_server_by_email_or_domain() {
    let store = Seaweed::start(false);
    let server = Server::start(&store, "hosting-find");
    let url = server.url.clone();
    let port = url.rsplit(':').next().unwrap().to_owned();
    let home = tempfile::tempdir().unwrap();
    let desk = Desk::new(&home.path().join("allmend"));
    let find = |text: &str| desk.invoke("accounts_find_server", json!({ "text": text }));

    // A server's address needs no lookup; the server publishes its own document.
    assert_eq!(find(&format!("{url}/")).unwrap(), json!(url));
    assert_eq!(find(&format!("ann@127.0.0.1:{port}")).unwrap(), json!(url));
    assert_eq!(find(&format!(" localhost:{port} ")).unwrap(), json!(url));

    // A domain may publish it as a redirect to the server's own.
    let redirect = domain(answer(
        "302 Found",
        &format!("location: {url}/.well-known/allmend\r\n"),
        "",
    ));
    assert_eq!(find(&format!("ann@{redirect}")).unwrap(), json!(url));
    // Or as a copy naming it.
    let copy = domain(answer(
        "200 OK",
        "content-type: application/json\r\n",
        &json!({ "server": format!("{url}/") }).to_string(),
    ));
    assert_eq!(find(&copy).unwrap(), json!(url));

    // Nothing published, or no server in it: not an address the app can use.
    for nothing in [
        domain(answer("404 Not Found", "", "")),
        domain(answer("200 OK", "", "<html>Welcome</html>")),
        domain(answer("200 OK", "", "{\"server\": \"ftp://x\"}")),
    ] {
        let refused = find(&format!("ann@{nothing}")).unwrap_err();
        assert_eq!(
            (refused["code"].as_str(), refused["field"].as_str()),
            (Some("invalidAddress"), Some("server")),
            "{refused}"
        );
    }
    // A server named over plain http on another computer is refused as the address would be.
    let elsewhere = domain(answer(
        "200 OK",
        "",
        "{\"server\": \"http://sync.example.org\"}",
    ));
    assert_eq!(find(&elsewhere).unwrap_err()["code"], "plainHttp");
    // A domain out of reach.
    let closed = TcpListener::bind("127.0.0.1:0").unwrap();
    let gone = closed.local_addr().unwrap().to_string();
    drop(closed);
    assert_eq!(find(&gone).unwrap_err()["code"], "unavailable");
    // Text that is none of these asks nothing.
    assert_eq!(
        find("not an address").unwrap_err()["code"],
        "invalidAddress"
    );

    // What the server offers, with no sign-in (R-3.8.20).
    let info = desk.ok("accounts_info", json!({ "server": url }));
    assert_eq!(info["url"], url.as_str());
    assert_eq!(info["signup"], "first-user");
    assert_eq!(info["sign_in"], json!(["password"]));
    assert_eq!(info["limits"]["vaults_per_account"], Value::Null);
    server.assert_no_error_lines();
}

/// The first line of the archive at `path`: its header (R-3.8.24).
fn header(path: &Path) -> Value {
    let text = std::fs::read_to_string(path).unwrap();
    serde_json::from_str(text.lines().next().unwrap()).unwrap()
}

/// R-3.8.2, R-3.8.8, R-3.6.175, R-3.8.23, R-3.8.24, R-3.8.21: an invite accepted in the desktop
/// app, the Server page for the operator and a member, a vault moved out and back in with its
/// history, and the server's vault quota said as the quota it is.
#[test]
#[allow(clippy::too_many_lines)] // One journey on one server: each step stands on the one before.
fn r_3_6_175_invites_the_server_page_and_a_vault_s_history_in_the_desktop_app() {
    let store = Seaweed::start(false);
    let storage = store.server_storage("hosting-page");
    let server = Server::start_with(&|dir: &Path| {
        format!(
            "{storage}[storage.accounts]\nkind = \"sqlite\"\npath = \"{}\"\n[hosted]\nvaults_per_account = 2\n",
            dir.join("accounts.db").display()
        )
    });
    let url = server.url.clone();
    let homes = tempfile::tempdir().unwrap();
    let owner = Desk::new(&homes.path().join("owner"));
    let sam = Desk::new(&homes.path().join("sam"));
    let work = tempfile::tempdir().unwrap();

    // The operator: the first account, with a vault uploaded from the desktop.
    owner.ok(
        "accounts_sign_up",
        json!({"server": url, "email": OWNER, "password": PASSWORD, "deviceName": "desk"}),
    );
    let team = work.path().join("Team");
    let team_id = owner.open(&team);
    std::fs::write(team.join("Plan.md"), "# Plan\n\n- [ ] Book the venue\n").unwrap();
    owner.ok("sync_upload", json!({"vault": team_id, "server": url}));
    let page = owner.ok("accounts_server_page", json!({ "server": url }));
    assert_eq!(page["operator"], true);
    assert_eq!(page["ownVaults"].as_array().unwrap().len(), 1, "{page}");
    assert_eq!(page["ownVaults"][0]["name"], "Team");
    let vault_id = page["ownVaults"][0]["id"].as_str().unwrap().to_owned();
    let accounts = page["accounts"].as_array().unwrap();
    assert_eq!(accounts.len(), 1, "{page}");
    assert_eq!(accounts[0]["email"], OWNER);
    assert_eq!(accounts[0]["vaultsOwned"], 1);
    assert_eq!(accounts[0]["devices"], 1);
    assert!(accounts[0].get("password_hash").is_none());

    // Sam is invited; the server takes no new accounts, but the invited address may make one.
    let token = |email: &str| {
        let login = api(
            Method::POST,
            &format!("{url}/auth/login"),
            None,
            &json!({"email": OWNER, "password": PASSWORD, "device_name": "inviter"}),
        );
        let invite = api(
            Method::POST,
            &format!("{url}/vaults/{vault_id}/invites"),
            login["token"].as_str(),
            &json!({"email": email, "role": "editor"}),
        );
        invite["token"].as_str().unwrap().to_owned()
    };
    let for_sam = token(SAM);
    let closed = sam.refused(
        "accounts_sign_up",
        json!({"server": url, "email": SAM, "password": PASSWORD}),
    );
    assert_eq!(closed["code"], "signupClosed");
    let joining = sam.ok(
        "accounts_sign_up",
        json!({"server": url, "email": SAM, "password": PASSWORD, "invite": for_sam}),
    );
    assert_eq!(joining["email"], SAM);
    // An invite for another address is refused as such, and accepting one joins its vault once.
    let for_someone = token("someone@example.org");
    assert_eq!(
        sam.ok(
            "accounts_accept_invite",
            json!({"server": url, "token": for_someone})
        ),
        json!({"refused": "wrongAccount"})
    );
    let joined = sam.ok(
        "accounts_accept_invite",
        json!({"server": url, "token": for_sam}),
    );
    assert_eq!(joined["joined"]["id"], vault_id.as_str());
    assert_eq!(joined["joined"]["role"], "editor");
    assert_eq!(
        sam.ok(
            "accounts_accept_invite",
            json!({"server": url, "token": for_sam})
        ),
        json!({"refused": "notFound"})
    );
    let listed = sam.ok("sync_server_vaults", json!({ "server": url }));
    assert_eq!(listed[0]["id"], vault_id.as_str());

    // A member's Server page: no accounts list, and a vault it doesn't own is not its own.
    // (The page names the account's own id too, since task app-sync/41: R-3.6.175.)
    let mut page = sam.ok("accounts_server_page", json!({ "server": url }));
    assert!(
        page["userId"].as_str().is_some_and(|id| !id.is_empty()),
        "{page}"
    );
    page.as_object_mut().unwrap().remove("userId");
    assert_eq!(
        page,
        json!({"operator": false, "accounts": [], "ownVaults": []})
    );
    let page = owner.ok("accounts_server_page", json!({ "server": url }));
    assert_eq!(page["accounts"].as_array().unwrap().len(), 2, "{page}");

    // Export with history: cancelled, nothing is written; saved, the archive is the vault's.
    let archive = work.path().join("Team.allmend-history.jsonl");
    let export =
        json!({"server": url, "vaultId": vault_id, "fileName": "Team.allmend-history.jsonl"});
    owner.archive_dialog(None);
    assert_eq!(owner.ok("accounts_export_vault", export.clone()), false);
    assert!(!archive.exists());
    owner.archive_dialog(Some(archive.clone()));
    assert_eq!(owner.ok("accounts_export_vault", export), true);
    let head = header(&archive);
    assert_eq!(
        (head["kind"].as_str(), head["name"].as_str()),
        (Some("header"), Some("Team")),
        "{head}"
    );
    assert!(head["head"].as_u64().unwrap() >= 1, "{head}");
    // A vault the account can't read is refused before any dialog.
    let missing = owner.refused(
        "accounts_export_vault",
        json!({"server": url, "vaultId": "no_such_vault", "fileName": "x.jsonl"}),
    );
    assert_eq!(missing["code"], "refused");

    // Import: cancelled asks nothing; a file that isn't an archive is said as such, nothing made.
    owner.archive_dialog(None);
    assert_eq!(
        owner.ok("accounts_import_vault", json!({ "server": url })),
        Value::Null
    );
    let junk = work.path().join("notes.jsonl");
    std::fs::write(&junk, "not an archive\n").unwrap();
    owner.archive_dialog(Some(junk));
    let broken = owner.refused("accounts_import_vault", json!({ "server": url }));
    assert_eq!(
        (broken["code"].as_str(), broken["serverCode"].as_str()),
        (Some("refused"), Some("invalid_archive")),
        "{broken}"
    );
    owner.archive_dialog(Some(archive.clone()));
    let imported = owner.ok("accounts_import_vault", json!({ "server": url }));
    assert_eq!(imported["vault"]["name"], "Team", "{imported}");
    assert_eq!(imported["vault"]["role"], "owner");
    assert_eq!(imported["squashed"], 0);
    assert_eq!(imported["head"], head["head"]);
    let page = owner.ok("accounts_server_page", json!({ "server": url }));
    assert_eq!(page["ownVaults"].as_array().unwrap().len(), 2, "{page}");

    // The account owns as many vaults as the server allows: Upload and import are refused as the
    // quota they are, never as access lost (regression: Upload said "try again in a moment").
    let more = work.path().join("More");
    let more_id = owner.open(&more);
    let quota = owner.refused("sync_upload", json!({"vault": more_id, "server": url}));
    assert_eq!(
        (
            quota["code"].as_str(),
            quota["field"].as_str(),
            quota["serverCode"].as_str()
        ),
        (Some("refused"), Some("quota"), Some("quota_exceeded")),
        "{quota}"
    );
    let quota = owner.refused("accounts_import_vault", json!({ "server": url }));
    assert_eq!(quota["field"], "quota", "{quota}");
    let info = owner.ok("accounts_info", json!({ "server": url }));
    assert_eq!(info["signup"], "invite");
    assert_eq!(info["limits"]["vaults_per_account"], 2);
    server.assert_no_error_lines();
}

/// The account with this address on a Server page. The server lists accounts oldest first, and
/// two made in the same second in the order of their random ids, so a test finds them by address.
fn account<'a>(page: &'a Value, email: &str) -> &'a Value {
    page["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["email"] == email)
        .unwrap_or_else(|| panic!("no {email} in {page}"))
}

/// The refusal's `(code, serverCode)`, as the page reads it.
fn codes(refused: &Value) -> (Option<&str>, Option<&str>) {
    (refused["code"].as_str(), refused["serverCode"].as_str())
}

/// R-3.6.175, R-3.8.23, R-3.8.20: the operator's controls in the desktop app, each through the
/// shell with the device's sign-in: who may sign up, set and set back; the accounts with whether
/// each is an operator or disabled; the last operator refused stepping down; an account disabled
/// (signed out on its desktop) and enabled again; an account owner of a vault refused removal;
/// the role shared and given up; and an account removed. The storage limit comes with `/info`.
#[test]
#[allow(clippy::too_many_lines)] // One journey on one server: each step stands on the one before.
fn r_3_6_175_the_desktop_server_page_offers_the_operator_s_controls() {
    let store = Seaweed::start(false);
    let storage = store.server_storage("hosting-operator");
    let server = Server::start_with(&|dir: &Path| {
        format!(
            "{storage}[storage.accounts]\nkind = \"sqlite\"\npath = \"{}\"\n[hosted]\nstorage_per_account = 1048576\n",
            dir.join("accounts.db").display()
        )
    });
    let url = server.url.clone();
    let homes = tempfile::tempdir().unwrap();
    let owner = Desk::new(&homes.path().join("owner"));
    let sam = Desk::new(&homes.path().join("sam"));
    let work = tempfile::tempdir().unwrap();
    let at = |more: Value| {
        let mut args = json!({ "server": url });
        args.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        args
    };
    let sign = |desk: &Desk, cmd: &str, email: &str| {
        desk.ok(
            cmd,
            json!({"server": url, "email": email, "password": PASSWORD, "deviceName": "desk"}),
        )
    };

    sign(&owner, "accounts_sign_up", OWNER);
    let info = owner.ok("accounts_info", at(json!({})));
    assert_eq!(info["limits"]["storage_per_account"], 1_048_576, "{info}");
    assert_eq!(info["signup"], "invite");

    // Who may sign up: anyone, then only with an invite again, as `/info` says each time.
    owner.ok("accounts_set_signup", at(json!({"mode": "open"})));
    assert_eq!(owner.ok("accounts_info", at(json!({})))["signup"], "open");
    sign(&sam, "accounts_sign_up", SAM);
    owner.ok("accounts_set_signup", at(json!({"mode": "invite"})));
    assert_eq!(owner.ok("accounts_info", at(json!({})))["signup"], "invite");
    let bad = owner.refused("accounts_set_signup", at(json!({"mode": "first-user"})));
    // Only the two choices cross the bridge (the page never sends another).
    assert!(bad.as_str().is_some_and(|e| e.contains("mode")), "{bad}");

    // The accounts, with this account's own id, and whether each is an operator or disabled.
    let page = owner.ok("accounts_server_page", at(json!({})));
    let me = page["userId"].as_str().unwrap().to_owned();
    assert_eq!(page["accounts"].as_array().unwrap().len(), 2, "{page}");
    let mine = account(&page, OWNER);
    assert_eq!(mine["id"], me.as_str());
    assert_eq!(
        (&mine["operator"], &mine["disabled"]),
        (&json!(true), &json!(false))
    );
    let sams = account(&page, SAM);
    assert_eq!(
        (&sams["operator"], &sams["disabled"]),
        (&json!(false), &json!(false))
    );
    let sam_id = sams["id"].as_str().unwrap().to_owned();

    // The last operator can't give the role up; a member can't change anything.
    let last = owner.refused(
        "accounts_set_operator",
        at(json!({"userId": me, "operator": false})),
    );
    assert_eq!(codes(&last), (Some("refused"), Some("last_operator")));
    let member = sam.refused(
        "accounts_set_account_disabled",
        at(json!({"userId": me, "disabled": true})),
    );
    assert_eq!(codes(&member), (Some("refused"), Some("not_found")));

    // Disabled, Sam's desktop is signed out; enabled again, Sam signs in.
    owner.ok(
        "accounts_set_account_disabled",
        at(json!({"userId": sam_id, "disabled": true})),
    );
    let page = owner.ok("accounts_server_page", at(json!({})));
    assert_eq!(account(&page, SAM)["disabled"], true, "{page}");
    let out = sam.refused("accounts_server_page", at(json!({})));
    assert_eq!(out["code"], "signedOut", "{out}");
    owner.ok(
        "accounts_set_account_disabled",
        at(json!({"userId": sam_id, "disabled": false})),
    );
    sign(&sam, "accounts_sign_in", SAM);

    // An account owner of a vault is refused removal; the operator's own account too.
    let vault = work.path().join("Sam's");
    let vault_id = sam.open(&vault);
    sam.ok("sync_upload", json!({"vault": vault_id, "server": url}));
    let owns = owner.refused("accounts_remove_account", at(json!({"userId": sam_id})));
    assert_eq!(codes(&owns), (Some("refused"), Some("account_owner")));
    let own = owner.refused("accounts_remove_account", at(json!({"userId": me})));
    assert_eq!(codes(&own), (Some("refused"), Some("forbidden")));
    let nobody = owner.refused("accounts_remove_account", at(json!({"userId": "../me"})));
    assert_eq!(codes(&nobody), (Some("refused"), Some("not_found")));

    // The role shared, then given up: Sam runs the server, the owner no longer sees its accounts.
    owner.ok(
        "accounts_set_operator",
        at(json!({"userId": sam_id, "operator": true})),
    );
    owner.ok(
        "accounts_set_operator",
        at(json!({"userId": me, "operator": false})),
    );
    let page = owner.ok("accounts_server_page", at(json!({})));
    assert_eq!(
        (&page["operator"], &page["accounts"]),
        (&json!(false), &json!([]))
    );
    let page = sam.ok("accounts_server_page", at(json!({})));
    assert_eq!(page["operator"], true, "{page}");
    assert_eq!(account(&page, OWNER)["operator"], false, "{page}");

    // Sam removes the owner's account, which owns no vault: its desktop is signed out.
    sam.ok("accounts_remove_account", at(json!({"userId": me})));
    let page = sam.ok("accounts_server_page", at(json!({})));
    assert_eq!(page["accounts"].as_array().unwrap().len(), 1, "{page}");
    let gone = owner.refused("accounts_server_page", at(json!({})));
    assert_eq!(gone["code"], "signedOut", "{gone}");
    server.assert_no_error_lines();
}
