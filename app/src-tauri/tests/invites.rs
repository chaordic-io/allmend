// SPDX-License-Identifier: AGPL-3.0-or-later
//! A vault's invites in the desktop app (R-3.8.8, R-3.8.22, R-3.8.21;
//! docs/proposals/open-vaults-and-unknown-projects.md, task 06) through Tauri's IPC layer against
//! a real `allmend-server` on a real S3 store (`test-support`, E5): the owner of an uploaded vault
//! sees its open invites, invites an address (the link carries the token, valid the server's
//! default 7 days) and withdraws one; each refusal comes back with the server's code; a member
//! who is no owner is shown no invites and may make none. Docker or Podman is required; never
//! skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use std::path::Path;

use serde_json::{Value, json};
use tauri::Manager;
use test_support::{Seaweed, Server};
use vault_app::core::Vaults;

#[path = "support/desk.rs"]
#[allow(dead_code)] // Shared with tests/vaults_sync.rs; this file uses no error lines or events.
mod desk;
use desk::Desk;

const OWNER: &str = "owner@example.org";
const ANA: &str = "ana@example.org";
const SAM: &str = "sam@example.org";
const PASSWORD: &str = "correct horse battery";

/// The seconds since the Unix epoch of an RFC 3339 time.
fn seconds(t: &Value) -> i64 {
    t.as_str()
        .unwrap()
        .parse::<jiff::Timestamp>()
        .unwrap()
        .as_second()
}

#[test]
#[allow(clippy::too_many_lines)] // One journey on one server: each step stands on the one before.
fn r_3_8_8_an_owner_invites_lists_and_revokes_from_the_desktop_app() {
    let store = Seaweed::start(false);
    let storage = store.server_storage("invites");
    let server = Server::start_with(&|dir: &Path| {
        format!(
            "{storage}[storage.accounts]\nkind = \"sqlite\"\npath = \"{}\"\n[hosted]\nmembers_per_vault = 4\n",
            dir.join("accounts.db").display()
        )
    });
    let url = server.url.clone();
    let homes = tempfile::tempdir().unwrap();
    let owner = Desk::new(&homes.path().join("owner"));
    let sam = Desk::new(&homes.path().join("sam"));
    let work = tempfile::tempdir().unwrap();

    owner.ok(
        "accounts_sign_up",
        json!({"server": url, "email": OWNER, "password": PASSWORD, "deviceName": "desk"}),
    );
    // A vault on this computer only has no invites to ask for.
    let team = work.path().join("Team");
    let team_id = owner.open(&team);
    let local = owner.refused("accounts_vault_invites", json!({ "vault": team_id }));
    assert_eq!(local["code"], "notConnected");
    let unknown = owner.refused(
        "accounts_vault_invites",
        json!({ "vault": "no-such-vault" }),
    );
    assert_eq!(unknown["code"], "notFound");

    owner.ok("sync_upload", json!({"vault": team_id, "server": url}));
    assert_eq!(
        owner.ok("accounts_vault_invites", json!({ "vault": team_id })),
        json!({"owner": true, "invites": []})
    );

    // Ana as editor: the link is the server's with the token in its fragment, valid 7 days.
    let made = owner.ok(
        "accounts_invite",
        json!({"vault": team_id, "email": ANA, "role": "editor"}),
    );
    let link = made["link"].as_str().unwrap();
    assert!(
        link.starts_with(&format!("{url}/#/settings?invite=vlt_inv_")),
        "{link}"
    );
    assert_eq!(made["invite"]["email"], ANA);
    assert_eq!(made["invite"]["role"], "editor");
    assert_eq!(
        seconds(&made["invite"]["expiresAt"]) - seconds(&made["invite"]["createdAt"]),
        7 * 24 * 60 * 60
    );
    assert!(made.get("token").is_none(), "{made}");

    // Each refusal with the server's own code, which the app words.
    let code = |v: &Value| {
        (
            v["code"].clone(),
            v["serverCode"].clone(),
            v["field"].clone(),
        )
    };
    let pending = owner.refused(
        "accounts_invite",
        json!({"vault": team_id, "email": ANA, "role": "viewer"}),
    );
    assert_eq!(
        code(&pending),
        (json!("refused"), json!("invite_pending"), Value::Null)
    );
    let member = owner.refused(
        "accounts_invite",
        json!({"vault": team_id, "email": OWNER, "role": "viewer"}),
    );
    assert_eq!(
        code(&member),
        (json!("refused"), json!("already_member"), Value::Null)
    );
    let not_an_address = owner.refused(
        "accounts_invite",
        json!({"vault": team_id, "email": "ana", "role": "viewer"}),
    );
    assert_eq!(
        code(&not_an_address),
        (json!("refused"), json!("validation_failed"), json!("email"))
    );
    let as_owner = owner.refused(
        "accounts_invite",
        json!({"vault": team_id, "email": "cy@example.org", "role": "owner"}),
    );
    assert_eq!(
        code(&as_owner),
        (json!("refused"), json!("validation_failed"), json!("role"))
    );
    let bo = owner.ok(
        "accounts_invite",
        json!({"vault": team_id, "email": "bo@example.org", "role": "viewer"}),
    );
    let for_sam = owner.ok(
        "accounts_invite",
        json!({"vault": team_id, "email": SAM, "role": "editor"}),
    )["link"]
        .as_str()
        .unwrap()
        .split("invite=")
        .nth(1)
        .unwrap()
        .to_owned();
    // The owner and three open invites fill the vault's four places (R-3.8.21).
    let full = owner.refused(
        "accounts_invite",
        json!({"vault": team_id, "email": "cy@example.org", "role": "viewer"}),
    );
    assert_eq!(
        code(&full),
        (json!("refused"), json!("quota_exceeded"), json!("quota"))
    );

    let listed = owner.ok("accounts_vault_invites", json!({ "vault": team_id }));
    let emails: Vec<&str> = listed["invites"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["email"].as_str().unwrap())
        .collect();
    assert_eq!(listed["owner"], true);
    assert_eq!(emails.len(), 3, "{listed}");
    assert!(
        emails.contains(&ANA) && emails.contains(&"bo@example.org"),
        "{listed}"
    );

    // Revoked: gone from the list, and a second revoke finds nothing.
    let bo_id = bo["invite"]["id"].clone();
    owner.ok(
        "accounts_revoke_invite",
        json!({"vault": team_id, "inviteId": bo_id}),
    );
    let after = owner.ok("accounts_vault_invites", json!({ "vault": team_id }));
    assert_eq!(after["invites"].as_array().unwrap().len(), 2, "{after}");
    assert!(
        after["invites"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["id"] != bo_id)
    );
    let again = owner.refused(
        "accounts_revoke_invite",
        json!({"vault": team_id, "inviteId": bo_id}),
    );
    assert_eq!(again["serverCode"], "not_found");

    // Sam joins as editor: shown no invites, and refused one of his own.
    sam.ok(
        "accounts_sign_up",
        // The server takes no new accounts but an invited address's (R-3.8.2).
        json!({"server": url, "email": SAM, "password": PASSWORD, "deviceName": "laptop",
            "invite": for_sam}),
    );
    let server_vault = owner.ok("sync_server_vaults", json!({ "server": url }))[0]["id"].clone();
    let joined = sam.ok(
        "accounts_accept_invite",
        json!({"server": url, "token": for_sam}),
    );
    assert_eq!(joined["joined"]["id"], server_vault);
    let folder = work.path().join("Sam");
    std::fs::create_dir_all(&folder).unwrap();
    sam.app.state::<Vaults>().grant(&folder);
    let opened = sam.ok(
        "sync_open",
        json!({"server": url, "vaultId": server_vault, "folder": folder.display().to_string()}),
    );
    let sam_vault = opened["vault"].as_str().unwrap();
    assert_eq!(
        sam.ok("accounts_vault_invites", json!({ "vault": sam_vault })),
        json!({"owner": false, "invites": []})
    );
    let not_owner = sam.refused(
        "accounts_invite",
        json!({"vault": sam_vault, "email": "cy@example.org", "role": "viewer"}),
    );
    assert_eq!(not_owner["serverCode"], "forbidden");
    server.assert_no_error_lines();
}
