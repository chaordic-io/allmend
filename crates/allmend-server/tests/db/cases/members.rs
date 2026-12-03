// SPDX-License-Identifier: AGPL-3.0-or-later
//! Members, invites, handles, roles and the last-owner rule.

use std::sync::Arc;

use serde_json::json;
use sha2::{Digest as _, Sha256};

use crate::support::Ctx;

// R-3.8.8 R-3.8.9 R-3.8.5
pub async fn invite_and_accept(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_, owner) = app.user("owner@example.com").await;
    let vault = app.vault(&owner, "Team").await;
    let r = app
        .post(
            &format!("/vaults/{vault}/invites"),
            Some(&owner),
            json!({ "email": "Kim@Example.com", "role": "editor" }),
        )
        .await
        .expect(201);
    let token = r.body["token"].as_str().unwrap().to_owned();
    assert!(token.starts_with("vlt_inv_"));
    assert_eq!(r.body["invite"]["email"], "kim@example.com");
    assert_eq!(r.body["invite"]["role"], "editor");
    // Only the hash is stored.
    let (stored,): (String,) = sqlx::query_as("SELECT token_hash FROM invites")
        .fetch_one(app.db.pool())
        .await
        .unwrap();
    assert_eq!(stored, hex::encode(Sha256::digest(token.as_bytes())));
    let listed = app
        .get(&format!("/vaults/{vault}/invites"), &owner)
        .await
        .expect(200);
    assert_eq!(listed.body["invites"].as_array().unwrap().len(), 1);

    let (kim_id, kim) = app.user("kim@example.com").await;
    let r = app
        .post("/invites/accept", Some(&kim), json!({ "token": token }))
        .await
        .expect(200);
    assert_eq!(r.body["vault"]["id"], vault.to_string());
    assert_eq!(r.body["vault"]["role"], "editor");
    assert_eq!(r.body["member"]["handle"], "kim");
    assert_eq!(r.body["member"]["user_id"], kim_id.to_string());
    // A used invite is gone.
    app.post("/invites/accept", Some(&kim), json!({ "token": token }))
        .await
        .expect_err(404, "invite_not_found");
    assert_eq!(
        app.get(&format!("/vaults/{vault}/invites"), &owner)
            .await
            .body["invites"],
        json!([])
    );
    // Owners see members' emails; others see handles and roles only.
    let for_owner = app
        .get(&format!("/vaults/{vault}/members"), &owner)
        .await
        .expect(200);
    assert!(
        for_owner.body["members"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["email"].is_string())
    );
    let for_kim = app
        .get(&format!("/vaults/{vault}/members"), &kim)
        .await
        .expect(200);
    let members = for_kim.body["members"].as_array().unwrap();
    assert_eq!(members.len(), 2);
    assert!(members.iter().all(|m| m.get("email").is_none()));
    let vaults = app.get("/vaults", &kim).await.expect(200);
    assert_eq!(vaults.body["vaults"][0]["role"], "editor");
}

// R-3.8.8 R-2.3
pub async fn invite_rules(ctx: Ctx) {
    let app = ctx.app("").await;
    let (owner, vault, editor, viewer) = app.team().await;
    let invites = format!("/vaults/{vault}/invites");
    let body = json!({ "email": "new@example.com", "role": "viewer" });
    // Only owners invite and see invites.
    for token in [&editor, &viewer] {
        app.post(&invites, Some(token), body.clone())
            .await
            .expect_err(403, "forbidden");
        app.get(&invites, token).await.expect_err(403, "forbidden");
    }
    let r = app
        .post(
            &invites,
            Some(&owner),
            json!({ "email": "x@example.com", "role": "owner" }),
        )
        .await;
    assert_eq!(r.expect_err(422, "validation_failed").body["field"], "role");
    let r = app
        .post(
            &invites,
            Some(&owner),
            json!({ "email": "nope", "role": "viewer" }),
        )
        .await;
    assert_eq!(
        r.expect_err(422, "validation_failed").body["field"],
        "email"
    );
    for days in [0, 31] {
        let r = app
            .post(
                &invites,
                Some(&owner),
                json!({ "email": "x@example.com", "role": "viewer", "expires_in_days": days }),
            )
            .await;
        assert_eq!(
            r.expect_err(422, "validation_failed").body["field"],
            "expires_in_days"
        );
    }
    app.post(
        &invites,
        Some(&owner),
        json!({ "email": "ED@example.com", "role": "viewer" }),
    )
    .await
    .expect_err(409, "already_member");
    let first = app
        .post(&invites, Some(&owner), body.clone())
        .await
        .expect(201);
    app.post(&invites, Some(&owner), body.clone())
        .await
        .expect_err(409, "invite_pending");
    acceptance_rules(&app, &owner, &editor, &invites, &body, &first).await;
}

/// The second half of `invite_rules`: who can accept which invite.
async fn acceptance_rules(
    app: &crate::support::App,
    owner: &str,
    editor: &str,
    invites: &str,
    body: &serde_json::Value,
    first: &crate::support::Resp,
) {
    // The wrong account cannot accept; a malformed or unknown token is "not found".
    let (_, stranger) = app.user("stranger@example.com").await;
    app.post(
        "/invites/accept",
        Some(&stranger),
        json!({ "token": first.body["token"] }),
    )
    .await
    .expect_err(403, "invite_wrong_account");
    app.post(
        "/invites/accept",
        Some(&stranger),
        json!({ "token": "vlt_inv_x" }),
    )
    .await
    .expect_err(404, "invite_not_found");
    app.post(
        "/invites/accept",
        Some(&stranger),
        json!({ "token": format!("vlt_inv_{}", "a".repeat(64)) }),
    )
    .await
    .expect_err(404, "invite_not_found");
    app.post(
        "/invites/accept",
        Some(&stranger),
        json!({ "token": format!("vlt_dev_{}", "a".repeat(64)) }),
    )
    .await
    .expect_err(404, "invite_not_found");
    // A revoked invite cannot be accepted, and revoking twice is "not found".
    let id = first.body["invite"]["id"].as_str().unwrap();
    app.delete(&format!("{invites}/{id}"), editor)
        .await
        .expect_err(403, "forbidden");
    app.delete(&format!("{invites}/{id}"), owner)
        .await
        .expect(204);
    app.delete(&format!("{invites}/{id}"), owner)
        .await
        .expect_err(404, "not_found");
    app.delete(&format!("{invites}/garbage"), owner)
        .await
        .expect_err(404, "not_found");
    let (_, newcomer) = app.user("new@example.com").await;
    app.post(
        "/invites/accept",
        Some(&newcomer),
        json!({ "token": first.body["token"] }),
    )
    .await
    .expect_err(404, "invite_not_found");
    // After the revocation a new invite can be made and accepted; a member cannot accept twice.
    let second = app
        .post(invites, Some(owner), body.clone())
        .await
        .expect(201);
    let third_vault = app.vault(owner, "Other").await;
    app.post(
        "/invites/accept",
        Some(&newcomer),
        json!({ "token": second.body["token"] }),
    )
    .await
    .expect(200);
    let again = app
        .post(
            &format!("/vaults/{third_vault}/invites"),
            Some(owner),
            json!({ "email": "new@example.com", "role": "editor" }),
        )
        .await
        .expect(201);
    app.post(
        "/invites/accept",
        Some(&newcomer),
        json!({ "token": again.body["token"] }),
    )
    .await
    .expect(200);
}

// R-3.8.8
pub async fn invites_expire(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_, owner) = app.user("owner@example.com").await;
    let vault = app.vault(&owner, "Team").await;
    let invites = format!("/vaults/{vault}/invites");
    let body = json!({ "email": "kim@example.com", "role": "viewer", "expires_in_days": 1 });
    let r = app
        .post(&invites, Some(&owner), body.clone())
        .await
        .expect(201);
    let default = app
        .post(
            &invites,
            Some(&owner),
            json!({ "email": "lee@example.com", "role": "viewer" }),
        )
        .await
        .expect(201);
    let created =
        jiff::Timestamp::from_str_lossy(default.body["invite"]["created_at"].as_str().unwrap());
    let expires =
        jiff::Timestamp::from_str_lossy(default.body["invite"]["expires_at"].as_str().unwrap());
    assert_eq!(
        expires.as_second() - created.as_second(),
        7 * 86_400,
        "default expiry is 7 days"
    );
    let (_, kim) = app.user("kim@example.com").await;
    app.clock.advance(86_400);
    app.post(
        "/invites/accept",
        Some(&kim),
        json!({ "token": r.body["token"] }),
    )
    .await
    .expect_err(410, "invite_expired");
    let listed = app.get(&invites, &owner).await.expect(200);
    assert_eq!(
        listed.body["invites"].as_array().unwrap().len(),
        1,
        "only the unexpired invite is listed"
    );
    // An expired invite does not block a new one.
    let fresh = app.post(&invites, Some(&owner), body).await.expect(201);
    app.post(
        "/invites/accept",
        Some(&kim),
        json!({ "token": fresh.body["token"] }),
    )
    .await
    .expect(200);
}

trait LossyTimestamp {
    fn from_str_lossy(s: &str) -> jiff::Timestamp;
}

impl LossyTimestamp for jiff::Timestamp {
    fn from_str_lossy(s: &str) -> jiff::Timestamp {
        s.parse().unwrap()
    }
}

// R-3.8.9
pub async fn handles_are_unique_per_vault(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_, owner) = app.user("sam@example.com").await;
    let vault = app.vault(&owner, "Team").await;
    let invites = format!("/vaults/{vault}/invites");
    // The default handle is made unique with a suffix.
    let (_, other_sam) = app.user("sam@example.org").await;
    let inv = app
        .post(
            &invites,
            Some(&owner),
            json!({ "email": "sam@example.org", "role": "viewer" }),
        )
        .await
        .expect(201);
    let r = app
        .post(
            "/invites/accept",
            Some(&other_sam),
            json!({ "token": inv.body["token"] }),
        )
        .await
        .expect(200);
    assert_eq!(r.body["member"]["handle"], "sam-2");
    // A chosen handle must be valid and free.
    let (_, kim) = app.user("kim@example.com").await;
    let inv = app
        .post(
            &invites,
            Some(&owner),
            json!({ "email": "kim@example.com", "role": "viewer" }),
        )
        .await
        .expect(201);
    let r = app
        .post(
            "/invites/accept",
            Some(&kim),
            json!({ "token": inv.body["token"], "handle": "Kim!" }),
        )
        .await;
    assert_eq!(
        r.expect_err(422, "validation_failed").body["field"],
        "handle"
    );
    app.post(
        "/invites/accept",
        Some(&kim),
        json!({ "token": inv.body["token"], "handle": "sam" }),
    )
    .await
    .expect_err(409, "handle_taken");
    let r = app
        .post(
            "/invites/accept",
            Some(&kim),
            json!({ "token": inv.body["token"], "handle": "kimmy" }),
        )
        .await;
    assert_eq!(r.expect(200).body["member"]["handle"], "kimmy");
    // The same handle is fine in another vault.
    let other = app.vault(&other_sam, "Mine").await;
    let members = app
        .get(&format!("/vaults/{other}/members"), &other_sam)
        .await
        .expect(200);
    assert_eq!(members.body["members"][0]["handle"], "sam");
}

// R-2.3 R-2.8
pub async fn roles_and_the_last_owner(ctx: Ctx) {
    let app = ctx.app("").await;
    let (owner_id, owner) = app.user("owner@example.com").await;
    let vault = app.vault(&owner, "Team").await;
    let (ed_id, editor) = app.member(&owner, &vault, "ed@example.com", "editor").await;
    let (vi_id, viewer) = app.member(&owner, &vault, "vi@example.com", "viewer").await;
    let member = |id: &allmend_server::ids::UserId| format!("/vaults/{vault}/members/{id}");
    // Only owners change roles or remove members (R-2.3).
    for token in [&editor, &viewer] {
        app.patch(&member(&vi_id), token, json!({ "role": "editor" }))
            .await
            .expect_err(403, "forbidden");
        app.delete(&member(&vi_id), token)
            .await
            .expect_err(403, "forbidden");
    }
    // The last owner can be neither demoted nor removed (R-2.8).
    app.patch(&member(&owner_id), &owner, json!({ "role": "editor" }))
        .await
        .expect_err(409, "last_owner");
    app.delete(&member(&owner_id), &owner)
        .await
        .expect_err(409, "last_owner");
    // With a second owner, the first can step down once they have transferred the vault to
    // them (R-3.8.15; before docs/decisions/2026-11-27-the-account-owner-stays-until-a-transfer.md
    // the creator stepped down without a transfer).
    let r = app
        .patch(&member(&ed_id), &owner, json!({ "role": "owner" }))
        .await
        .expect(200);
    assert_eq!(r.body["member"]["role"], "owner");
    app.patch(&member(&owner_id), &owner, json!({ "role": "viewer" }))
        .await
        .expect_err(409, "account_owner");
    app.post(
        &format!("/vaults/{vault}/transfer"),
        Some(&owner),
        json!({ "user_id": ed_id.to_string() }),
    )
    .await
    .expect(200);
    app.patch(&member(&owner_id), &owner, json!({ "role": "viewer" }))
        .await
        .expect(200);
    app.patch(&member(&vi_id), &owner, json!({ "role": "editor" }))
        .await
        .expect_err(403, "forbidden");
    // The new owner removes the viewer, who then loses access.
    app.delete(&member(&vi_id), &editor).await.expect(204);
    app.get(&format!("/vaults/{vault}"), &viewer)
        .await
        .expect_err(404, "not_found");
    app.delete(&member(&vi_id), &editor)
        .await
        .expect_err(404, "not_found");
    app.patch(&member(&vi_id), &editor, json!({ "role": "viewer" }))
        .await
        .expect_err(404, "not_found");
    app.patch(
        &format!("/vaults/{vault}/members/bogus"),
        &editor,
        json!({ "role": "viewer" }),
    )
    .await
    .expect_err(404, "not_found");
    app.delete(&format!("/vaults/{vault}/members/bogus"), &editor)
        .await
        .expect_err(404, "not_found");
    let r = app
        .patch(&member(&owner_id), &editor, json!({ "role": "admin" }))
        .await;
    r.expect_err(400, "invalid_body");
    // The remaining owner is the last one again.
    app.delete(&member(&ed_id), &editor)
        .await
        .expect_err(409, "last_owner");
    app.delete(&member(&owner_id), &editor).await.expect(204);
}

// R-2.8
pub async fn the_last_owner_survives_concurrent_demotions(ctx: Ctx) {
    let app = Arc::new(ctx.app("").await);
    for round in 0..4 {
        let (a_id, a) = app.user(&format!("a{round}@example.com")).await;
        let vault = app.vault(&a, "Race").await;
        let (b_id, b) = app
            .member(&a, &vault, &format!("b{round}@example.com"), "editor")
            .await;
        app.patch(
            &format!("/vaults/{vault}/members/{b_id}"),
            &a,
            json!({ "role": "owner" }),
        )
        .await
        .expect(200);
        // Each owner demotes the other at the same time: at most one may succeed.
        let one = {
            let app = Arc::clone(&app);
            let path = format!("/vaults/{vault}/members/{b_id}");
            tokio::spawn(async move {
                app.patch(&path, &a, json!({ "role": "viewer" }))
                    .await
                    .status
            })
        };
        let two = {
            let app = Arc::clone(&app);
            let path = format!("/vaults/{vault}/members/{a_id}");
            tokio::spawn(async move {
                app.patch(&path, &b, json!({ "role": "viewer" }))
                    .await
                    .status
            })
        };
        let statuses = [one.await.unwrap(), two.await.unwrap()];
        // The loser either was refused by the last-owner rule (409) or, having been demoted
        // first, by the re-check of its role under the vault lock (403).
        assert_eq!(
            statuses.iter().filter(|s| **s == 200).count(),
            1,
            "{statuses:?}"
        );
        assert!(
            statuses.iter().all(|s| [200, 403, 409].contains(s)),
            "{statuses:?}"
        );
        let (owners,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM memberships WHERE vault_id = $1 AND role = 'owner'",
        )
        .bind(vault.as_str())
        .fetch_one(app.db.pool())
        .await
        .unwrap();
        assert_eq!(owners, 1);
    }
}

// R-3.8.15: the vault's account owner stays an owner until they transfer the vault to another
// owner; only they may transfer it.
pub async fn the_account_owner_stays_until_a_transfer(ctx: Ctx) {
    let app = ctx.app("").await;
    let (a_id, a) = app.user("a@example.com").await;
    let vault = app.vault(&a, "Team").await;
    let (b_id, b) = app.member(&a, &vault, "b@example.com", "editor").await;
    let (e_id, e) = app.member(&a, &vault, "e@example.com", "editor").await;
    let (stranger_id, _) = app.user("stranger@example.com").await;
    let member = |id: &allmend_server::ids::UserId| format!("/vaults/{vault}/members/{id}");
    let transfer = |to: &allmend_server::ids::UserId| {
        (
            format!("/vaults/{vault}/transfer"),
            json!({ "user_id": to.to_string() }),
        )
    };
    app.patch(&member(&b_id), &a, json!({ "role": "owner" }))
        .await
        .expect(200);
    let shown = app.get(&format!("/vaults/{vault}"), &b).await.expect(200);
    assert_eq!(shown.body["vault"]["account_owner_id"], a_id.to_string());
    // Neither another owner nor the account owner themselves can demote or remove them.
    for token in [&b, &a] {
        app.patch(&member(&a_id), token, json!({ "role": "editor" }))
            .await
            .expect_err(409, "account_owner");
        app.delete(&member(&a_id), token)
            .await
            .expect_err(409, "account_owner");
    }
    // Only the account owner transfers, and only to an owner of the vault.
    let (path, body) = transfer(&b_id);
    app.post(&path, Some(&b), body.clone())
        .await
        .expect_err(403, "forbidden");
    app.post(&path, Some(&e), body)
        .await
        .expect_err(403, "forbidden");
    let (path, body) = transfer(&e_id);
    let r = app
        .post(&path, Some(&a), body)
        .await
        .expect_err(422, "validation_failed");
    assert_eq!(r.body["field"], "user_id");
    for to in [stranger_id.to_string(), "bogus".to_owned()] {
        app.post(
            &format!("/vaults/{vault}/transfer"),
            Some(&a),
            json!({ "user_id": to }),
        )
        .await
        .expect_err(404, "not_found");
    }
    let (path, body) = transfer(&b_id);
    let r = app.post(&path, Some(&a), body).await.expect(200);
    assert_eq!(r.body["vault"]["account_owner_id"], b_id.to_string());
    let listed = app.get("/vaults", &a).await.expect(200);
    assert_eq!(
        listed.body["vaults"][0]["account_owner_id"],
        b_id.to_string()
    );
    let (owner,): (String,) = sqlx::query_as("SELECT owner_id FROM vaults WHERE id = $1")
        .bind(vault.as_str())
        .fetch_one(app.db.pool())
        .await
        .unwrap();
    assert_eq!(owner, b_id.as_str());
    // Now the former account owner can be removed, and the new one cannot.
    app.patch(&member(&b_id), &a, json!({ "role": "viewer" }))
        .await
        .expect_err(409, "account_owner");
    app.delete(&member(&a_id), &b).await.expect(204);
}

// R-3.8.8 R-2.6: an owner who is demoted or removed loses their open invites in the same step;
// other owners' invites stay.
pub async fn a_demoted_or_removed_owners_invites_are_revoked(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_, a) = app.user("a@example.com").await;
    let vault = app.vault(&a, "Team").await;
    let invite = |token: String, email: &'static str| {
        let app = &app;
        let vault = vault.clone();
        async move {
            app.post(
                &format!("/vaults/{vault}/invites"),
                Some(&token),
                json!({ "email": email, "role": "editor" }),
            )
            .await
            .expect(201)
            .body["token"]
                .as_str()
                .unwrap()
                .to_owned()
        }
    };
    for step in ["demote", "remove"] {
        let (b_id, b) = app
            .member(&a, &vault, &format!("{step}@example.com"), "editor")
            .await;
        app.patch(
            &format!("/vaults/{vault}/members/{b_id}"),
            &a,
            json!({ "role": "owner" }),
        )
        .await
        .expect(200);
        let (kim_email, own_email) = if step == "demote" {
            ("kim1@example.com", "own1@example.com")
        } else {
            ("kim2@example.com", "own2@example.com")
        };
        let by_b = invite(b.clone(), kim_email).await;
        let by_a = invite(a.clone(), own_email).await;
        let path = format!("/vaults/{vault}/members/{b_id}");
        if step == "demote" {
            app.patch(&path, &a, json!({ "role": "viewer" }))
                .await
                .expect(200);
        } else {
            app.delete(&path, &a).await.expect(204);
        }
        let (_, kim) = app.user(kim_email).await;
        app.post("/invites/accept", Some(&kim), json!({ "token": by_b }))
            .await
            .expect_err(404, "invite_not_found");
        let (_, own) = app.user(own_email).await;
        app.post("/invites/accept", Some(&own), json!({ "token": by_a }))
            .await
            .expect(200);
        let open = app
            .get(&format!("/vaults/{vault}/invites"), &a)
            .await
            .expect(200);
        assert_eq!(open.body["invites"], json!([]), "{step}");
    }
}
