// SPDX-License-Identifier: AGPL-3.0-or-later
//! Hosting (docs/proposals/app-sync.md §3.16, step 12): what a server offers (`GET /info`,
//! R-3.8.20), the quotas `[hosted]` sets per account (R-3.8.21), and the invite link and
//! discovery document that let an app find its server (R-3.8.22). One code path: a server
//! without `[hosted]` runs the same checks with no limit.

use std::sync::Arc;

use allmend_server::authz;
use allmend_server::db::{Quota, StoreError};
use allmend_server::ids::VaultId;
use allmend_server::token;
use serde_json::json;

use crate::support::{App, Ctx};

const HOSTED: &str = "name = \"Example Cloud\"\n\
    [signup]\nmode = \"open\"\n\
    [hosted]\nvaults_per_account = 2\nmembers_per_vault = 3\nstorage_per_account = 100";

async fn get_public(app: &App, path: &str) -> crate::support::Resp {
    app.send("GET", path, None, None).await
}

// R-3.8.20: `GET /info` needs no sign-in and says the name, the URL, who may sign up, the ways to
// sign in and the limits; a first-user server says so until its first account.
pub async fn info_says_what_the_server_offers(ctx: Ctx) {
    let app = ctx.app("").await;
    let info = get_public(&app, "/info").await.expect(200);
    assert_eq!(
        info.body,
        json!({
            "name": "localhost",
            "url": "http://localhost",
            "signup": "first-user",
            "sign_in": ["password"],
            "limits": {
                "vaults_per_account": null,
                "members_per_vault": null,
                "storage_per_account": null,
                "file_bytes": 32 * 1024 * 1024,
            },
        })
    );
    app.user("first@example.com").await;
    let info = get_public(&app, "/info").await.expect(200);
    assert_eq!(info.body["signup"], "invite");

    let hosted = ctx.app(HOSTED).await;
    let info = get_public(&hosted, "/info").await.expect(200);
    assert_eq!(info.body["name"], "Example Cloud");
    assert_eq!(info.body["signup"], "open");
    assert_eq!(
        info.body["limits"],
        json!({
            "vaults_per_account": 2,
            "members_per_vault": 3,
            "storage_per_account": 100,
            "file_bytes": 32 * 1024 * 1024
        })
    );
    hosted.user("first@example.com").await;
    let info = get_public(&hosted, "/info").await.expect(200);
    assert_eq!(info.body["signup"], "open");
    // Only GET: it changes nothing.
    hosted
        .send("POST", "/info", None, Some(&json!({})))
        .await
        .expect_err(405, "method_not_allowed");
}

// R-3.8.22: the discovery document names the server, and an invite's link carries the server's
// URL with the token in its fragment; the token from the link is the invite.
pub async fn invite_links_and_discovery_carry_the_server(ctx: Ctx) {
    let app = ctx.app("").await;
    let well_known = get_public(&app, "/.well-known/allmend").await.expect(200);
    assert_eq!(well_known.body, json!({ "server": "http://localhost" }));
    assert_eq!(well_known.header("content-type"), Some("application/json"));

    let (_, owner) = app.user("owner@example.com").await;
    let vault = app.vault(&owner, "Team").await;
    let made = app
        .post(
            &format!("/vaults/{vault}/invites"),
            Some(&owner),
            json!({ "email": "guest@example.com", "role": "editor" }),
        )
        .await
        .expect(201);
    let token = made.body["token"].as_str().unwrap();
    let link = made.body["link"].as_str().unwrap();
    assert_eq!(link, format!("http://localhost/#/settings?invite={token}"));
    let (server, from_link) = link.split_once("/#/settings?invite=").unwrap();
    assert_eq!(server, well_known.body["server"]);
    let (_, guest) = app.user("guest@example.com").await;
    let joined = app
        .post(
            "/invites/accept",
            Some(&guest),
            json!({ "token": from_link }),
        )
        .await
        .expect(200);
    assert_eq!(joined.body["vault"]["id"], vault.to_string());
    // The invite list never shows a token or a link: they are shown once.
    let listed = app
        .get(&format!("/vaults/{vault}/invites"), &owner)
        .await
        .expect(200);
    assert!(!listed.text.contains("vlt_inv_"), "{}", listed.text);
}

/// The problem a passed quota answers, with which quota and its limit.
#[track_caller]
fn assert_quota(r: crate::support::Resp, quota: &str, limit: u32) {
    let r = r.expect_err(403, "quota_exceeded");
    assert_eq!(r.body["quota"], quota, "{}", r.body);
    assert_eq!(r.body["limit"], limit, "{}", r.body);
}

// R-3.8.21: an account owns at most `vaults_per_account` vaults: creating, restoring and
// receiving a transfer past it are refused, a deleted vault frees its place, and one account's
// vaults never count towards another's.
pub async fn an_account_owns_at_most_its_vault_quota(ctx: Ctx) {
    let app = ctx.app(HOSTED).await;
    let (ana_id, ana) = app.user("ana@example.com").await;
    let (sam_id, sam) = app.user("sam@example.com").await;
    let first = app.vault(&ana, "One").await;
    let second = app.vault(&ana, "Two").await;
    assert_quota(
        app.post("/vaults", Some(&ana), json!({ "name": "Three" }))
            .await,
        "vaults_per_account",
        2,
    );
    // Another account is not touched by Ana's vaults.
    let sams = app.vault(&sam, "Sam's").await;
    // Deleting frees a place; restoring into a full account is refused, as creating is.
    app.delete(&format!("/vaults/{first}"), &ana)
        .await
        .expect(204);
    app.vault(&ana, "Three").await;
    assert_quota(
        app.post(&format!("/vaults/{first}/restore"), Some(&ana), json!({}))
            .await,
        "vaults_per_account",
        2,
    );
    // A transfer to a full account is refused, and the vault stays in its account.
    let invite = app
        .post(
            &format!("/vaults/{sams}/invites"),
            Some(&sam),
            json!({ "email": "ana@example.com", "role": "editor" }),
        )
        .await
        .expect(201);
    app.post(
        "/invites/accept",
        Some(&ana),
        json!({ "token": invite.body["token"] }),
    )
    .await
    .expect(200);
    app.patch(
        &format!("/vaults/{sams}/members/{ana_id}"),
        &sam,
        json!({ "role": "owner" }),
    )
    .await
    .expect(200);
    assert_quota(
        app.post(
            &format!("/vaults/{sams}/transfer"),
            Some(&sam),
            json!({ "user_id": ana_id.to_string() }),
        )
        .await,
        "vaults_per_account",
        2,
    );
    let shown = app.get(&format!("/vaults/{sams}"), &sam).await.expect(200);
    assert_eq!(shown.body["vault"]["account_owner_id"], sam_id.to_string());
    // Membership is not ownership: Ana is a member of three vaults and owns two.
    let listed = app.get("/vaults", &ana).await.expect(200);
    assert_eq!(listed.body["vaults"].as_array().unwrap().len(), 3);
    assert_eq!(app.db.owned_vault_count(&ana_id).await.unwrap(), 2);
    // A transfer to oneself changes nothing, so a full account may still make it.
    app.post(
        &format!("/vaults/{second}/transfer"),
        Some(&ana),
        json!({ "user_id": ana_id.to_string() }),
    )
    .await
    .expect(200);
    assert_eq!(app.db.owned_vault_count(&ana_id).await.unwrap(), 2);
}

// R-3.8.21: racing creations never pass the quota together (the count is taken under the
// account's lock).
pub async fn racing_creations_never_pass_the_vault_quota(ctx: Ctx) {
    let app = Arc::new(ctx.app(HOSTED).await);
    let (ana_id, ana) = app.user("ana@example.com").await;
    let ana = Arc::new(ana);
    let mut tasks = Vec::new();
    for i in 0..6 {
        let (app, ana) = (Arc::clone(&app), Arc::clone(&ana));
        tasks.push(tokio::spawn(async move {
            let r = app
                .post("/vaults", Some(&ana), json!({ "name": format!("V{i}") }))
                .await;
            (r.status, r.code().to_owned())
        }));
    }
    let mut made = 0;
    for task in tasks {
        match task.await.unwrap() {
            (201, _) => made += 1,
            (403, code) => assert_eq!(code, "quota_exceeded"),
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(made, 2);
    assert_eq!(app.db.owned_vault_count(&ana_id).await.unwrap(), 2);
    // The refused creations left nothing in the store: it holds the two vaults made, no more.
    let listed = app.get("/vaults", &ana).await.expect(200);
    let mut made: Vec<String> = listed.body["vaults"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["id"].as_str().unwrap().to_owned())
        .collect();
    made.sort();
    assert_eq!(app.store_vault_ids().await, made);
}

// R-3.8.21: a vault has at most `members_per_vault` members, its open invites counted: an
// invite past it is refused until one is revoked or expires, an accept past it (the quota was
// lowered after the invite) is refused, and another vault's members never count.
pub async fn a_vault_has_at_most_its_member_quota(ctx: Ctx) {
    let app = ctx.app(HOSTED).await;
    let (_, owner) = app.user("owner@example.com").await;
    let team = app.vault(&owner, "Team").await;
    let other = app.vault(&owner, "Other").await;
    let invite = |vault: &VaultId, email: &str| {
        let path = format!("/vaults/{vault}/invites");
        let body = json!({ "email": email, "role": "viewer" });
        let (app, owner) = (&app, owner.as_str());
        async move { app.post(&path, Some(owner), body).await }
    };
    // The owner, a member and an open invite make three.
    app.member(&owner, &team, "a@example.com", "editor").await;
    let pending = invite(&team, "b@example.com").await.expect(201);
    assert_quota(invite(&team, "c@example.com").await, "members_per_vault", 3);
    // Inviting b again at the quota says b is invited already, not that the vault is full.
    invite(&team, "b@example.com")
        .await
        .expect_err(409, "invite_pending");
    // The other vault has its own count.
    invite(&other, "c@example.com").await.expect(201);
    invite(&other, "d@example.com").await.expect(201);
    // Revoking the open invite frees its place.
    let id = pending.body["invite"]["id"].as_str().unwrap();
    app.delete(&format!("/vaults/{team}/invites/{id}"), &owner)
        .await
        .expect(204);
    invite(&team, "c@example.com").await.expect(201);
    assert_quota(invite(&team, "d@example.com").await, "members_per_vault", 3);
    // An expired invite no longer counts: c's place is free again, and c is invited anew.
    app.clock.advance(8 * 24 * 60 * 60);
    let made = invite(&team, "c@example.com").await.expect(201);

    // An accept past the quota (here one lowered to the members there are) is refused, and no
    // member is added.
    let now = app.clock.now();
    let (c_id, _) = app.user("c@example.com").await;
    let (_, hash) = token::parse(made.body["token"].as_str().unwrap()).unwrap();
    let row = app.db.invite_by_token(&hash).await.unwrap().unwrap();
    let facts = authz::InviteFacts {
        vault_id: &row.vault_id,
        email: row.email.as_str(),
        expires_at: row.expires_at,
        closed: row.closed,
    };
    let grant = authz::authorize_accept(&facts, "c@example.com", None, now).unwrap();
    let refused = app
        .db
        .accept_invite(&grant, &row, &c_id, None, Some(2), now)
        .await;
    assert!(
        matches!(
            refused,
            Err(StoreError::QuotaExceeded {
                quota: Quota::MembersPerVault,
                limit: 2
            })
        ),
        "{refused:?}"
    );
    let members = app
        .get(&format!("/vaults/{team}/members"), &owner)
        .await
        .expect(200);
    assert_eq!(members.body["members"].as_array().unwrap().len(), 2);
    // Under the configured quota of three, the same accept goes through.
    app.db
        .accept_invite(&grant, &row, &c_id, None, Some(3), now)
        .await
        .unwrap();
}

// R-3.8.21: `POST /invites/accept` past the vault's member quota (an operator lowered it after
// the invite) is refused with 403 `quota_exceeded`, and no member is added.
pub async fn an_accept_past_the_member_quota_is_refused(ctx: Ctx) {
    let app = ctx.app(HOSTED).await;
    let (_, owner) = app.user("owner@example.com").await;
    let team = app.vault(&owner, "Team").await;
    app.member(&owner, &team, "a@example.com", "editor").await;
    let made = app
        .post(
            &format!("/vaults/{team}/invites"),
            Some(&owner),
            json!({ "email": "b@example.com", "role": "viewer" }),
        )
        .await
        .expect(201);
    let (_, b) = app.user("b@example.com").await;
    let lowered = app
        .replica_with(|config| config.hosted.members_per_vault = Some(2))
        .await;
    let body = json!({ "token": made.body["token"] });
    assert_quota(
        lowered
            .post("/invites/accept", Some(&b), body.clone())
            .await,
        "members_per_vault",
        2,
    );
    let members = app
        .get(&format!("/vaults/{team}/members"), &owner)
        .await
        .expect(200);
    assert_eq!(members.body["members"].as_array().unwrap().len(), 2);
    // Under the configured quota of three, the same accept goes through.
    app.post("/invites/accept", Some(&b), body)
        .await
        .expect(200);
}

// One code path: without `[hosted]`, nothing is limited.
pub async fn without_hosted_nothing_is_limited(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_, owner) = app.user("owner@example.com").await;
    let mut last = None;
    for i in 0..4 {
        last = Some(app.vault(&owner, &format!("V{i}")).await);
    }
    let vault = last.unwrap();
    for i in 0..4 {
        app.post(
            &format!("/vaults/{vault}/invites"),
            Some(&owner),
            json!({ "email": format!("m{i}@example.com"), "role": "viewer" }),
        )
        .await
        .expect(201);
    }
}
