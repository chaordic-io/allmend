// SPDX-License-Identifier: AGPL-3.0-or-later
//! Agent tokens: creation, listing, revocation, scope and role.

use allmend_server::authz::{self, Action, Decision, Denied};
use serde_json::json;
use sha2::{Digest as _, Sha256};

use crate::support::{App, Ctx};

async fn principal(app: &App, token: &str) -> Option<allmend_server::db::AgentPrincipal> {
    let (_, hash) = allmend_server::token::parse(token).unwrap();
    app.db
        .authenticate_agent(&hash, app.clock.now())
        .await
        .unwrap()
}

// R-3.8.5 R-3.8.7 R-2.4
pub async fn create_list_and_revoke(ctx: Ctx) {
    let app = ctx.app("").await;
    let (owner_id, owner) = app.user("owner@example.com").await;
    let vault = app.vault(&owner, "Home").await;
    let r = app
        .agent_token(&owner, "claude-laptop", "editor", &[&vault])
        .await
        .expect(201);
    let secret = r.body["token"].as_str().unwrap().to_owned();
    assert!(secret.starts_with("vlt_agt_") && secret.len() == 72);
    let body = &r.body["agent_token"];
    assert_eq!(body["name"], "claude-laptop");
    assert_eq!(body["role"], "editor");
    assert_eq!(body["created_by"], owner_id.to_string());
    assert_eq!(body["vault_ids"], json!([vault.to_string()]));
    assert!(body.get("token").is_none());
    // Stored as its hash only.
    let (stored,): (String,) = sqlx::query_as("SELECT token_hash FROM agent_tokens")
        .fetch_one(app.db.pool())
        .await
        .unwrap();
    assert_eq!(stored, hex::encode(Sha256::digest(secret.as_bytes())));
    // It authenticates as an agent with its role and scope, and records its use.
    let agent = principal(&app, &secret).await.unwrap();
    assert_eq!(agent.name, "claude-laptop");
    assert_eq!(agent.vault_ids, vec![vault.clone()]);
    let (used,): (Option<i64>,) = sqlx::query_as("SELECT last_used_at FROM agent_tokens")
        .fetch_one(app.db.pool())
        .await
        .unwrap();
    assert!(used.is_some());
    // Listed for its creator and for the vault, never with its secret.
    let own = app.get("/agent-tokens", &owner).await.expect(200);
    assert_eq!(own.body["agent_tokens"].as_array().unwrap().len(), 1);
    let in_vault = app
        .get(&format!("/vaults/{vault}/agent-tokens"), &owner)
        .await
        .expect(200);
    assert_eq!(in_vault.body["agent_tokens"][0]["id"], body["id"]);
    assert!(!in_vault.body.to_string().contains(&secret[8..]));
    // Revoked tokens are rejected (R-3.8.6).
    let id = body["id"].as_str().unwrap();
    app.delete(&format!("/agent-tokens/{id}"), &owner)
        .await
        .expect(204);
    assert!(principal(&app, &secret).await.is_none());
    app.delete(&format!("/agent-tokens/{id}"), &owner)
        .await
        .expect_err(404, "not_found");
    app.delete("/agent-tokens/not-an-id", &owner)
        .await
        .expect_err(404, "not_found");
    assert_eq!(
        app.get("/agent-tokens", &owner).await.body["agent_tokens"],
        json!([])
    );
    // An unknown token of the right shape is no agent.
    assert!(
        principal(&app, &format!("vlt_agt_{}", "b".repeat(64)))
            .await
            .is_none()
    );
}

// R-2.4
pub async fn editors_manage_only_their_own_tokens(ctx: Ctx) {
    let app = ctx.app("").await;
    let (owner, vault, editor, viewer) = app.team().await;
    let (_, editor2) = app
        .member(&owner, &vault, "ed2@example.com", "editor")
        .await;
    let owners = app
        .agent_token(&owner, "owner-bot", "editor", &[&vault])
        .await
        .expect(201);
    let ed_bot = app
        .agent_token(&editor, "ed-bot", "editor", &[&vault])
        .await
        .expect(201);
    app.agent_token(&editor, "ed-reader", "viewer", &[&vault])
        .await
        .expect(201);
    // Viewers create and list none.
    app.agent_token(&viewer, "vi-bot", "viewer", &[&vault])
        .await
        .expect_err(403, "forbidden");
    app.get(&format!("/vaults/{vault}/agent-tokens"), &viewer)
        .await
        .expect_err(403, "forbidden");
    // The owner sees all; an editor sees their own.
    let names = |r: &crate::support::Resp| -> Vec<String> {
        r.body["agent_tokens"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_owned())
            .collect()
    };
    let all = app
        .get(&format!("/vaults/{vault}/agent-tokens"), &owner)
        .await
        .expect(200);
    assert_eq!(names(&all), ["ed-bot", "ed-reader", "owner-bot"]);
    let mine = app
        .get(&format!("/vaults/{vault}/agent-tokens"), &editor)
        .await
        .expect(200);
    assert_eq!(names(&mine), ["ed-bot", "ed-reader"]);
    let none = app
        .get(&format!("/vaults/{vault}/agent-tokens"), &editor2)
        .await
        .expect(200);
    assert_eq!(names(&none), Vec::<String>::new());
    // An editor cannot revoke someone else's token; the owner can revoke any.
    let owners_id = owners.body["agent_token"]["id"].as_str().unwrap();
    let editors_id = ed_bot.body["agent_token"]["id"].as_str().unwrap();
    app.delete(&format!("/agent-tokens/{owners_id}"), &editor)
        .await
        .expect_err(404, "not_found");
    app.delete(&format!("/agent-tokens/{editors_id}"), &editor2)
        .await
        .expect_err(404, "not_found");
    app.delete(&format!("/agent-tokens/{editors_id}"), &viewer)
        .await
        .expect_err(404, "not_found");
    app.delete(&format!("/agent-tokens/{editors_id}"), &owner)
        .await
        .expect(204);
    let ed_reader = names(
        &app.get(&format!("/vaults/{vault}/agent-tokens"), &editor)
            .await,
    );
    assert_eq!(ed_reader, ["ed-reader"]);
    let reader_id = app.get("/agent-tokens", &editor).await.body["agent_tokens"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    app.delete(&format!("/agent-tokens/{reader_id}"), &editor)
        .await
        .expect(204);
}

// R-2.6 R-3.8.7
pub async fn scope_and_creator_role_bound_an_agent(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_, owner) = app.user("owner@example.com").await;
    let (_, creator) = app.user("creator@example.com").await;
    let a = app.vault(&owner, "A").await;
    let b = app.vault(&creator, "B").await;
    let c = app.vault(&owner, "C").await;
    let creator_raw_id = {
        let invite = app
            .post(
                &format!("/vaults/{a}/invites"),
                Some(&owner),
                json!({ "email": "creator@example.com", "role": "editor" }),
            )
            .await
            .expect(201);
        app.post(
            "/invites/accept",
            Some(&creator),
            json!({ "token": invite.body["token"] }),
        )
        .await
        .expect(200);
        app.get("/me", &creator).await.body["user"]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let r = app
        .agent_token(&creator, "two-vaults", "editor", &[&a, &b])
        .await
        .expect(201);
    let mut scope: Vec<String> = vec![a.to_string(), b.to_string()];
    scope.sort();
    assert_eq!(r.body["agent_token"]["vault_ids"], json!(scope));
    let agent = principal(&app, r.body["token"].as_str().unwrap())
        .await
        .unwrap();
    let decide =
        |subject: &allmend_server::authz::Subject, action: Action| authz::decide(subject, &action);
    // In scope, with the creator an editor: read and write.
    let in_a = app.db.agent_subject(&agent, &a).await.unwrap();
    assert_eq!(decide(&in_a, Action::Write), Decision::Allow);
    assert_eq!(
        decide(&in_a, Action::ManageInvites),
        Decision::Deny(Denied::Forbidden)
    );
    let in_b = app.db.agent_subject(&agent, &b).await.unwrap();
    assert_eq!(decide(&in_b, Action::Write), Decision::Allow);
    // Not in scope: not found, although the creator could see it.
    app.post(
        &format!("/vaults/{c}/invites"),
        Some(&owner),
        json!({ "email": "creator@example.com", "role": "viewer" }),
    )
    .await
    .expect(201);
    let in_c = app.db.agent_subject(&agent, &c).await.unwrap();
    assert_eq!(
        decide(&in_c, Action::Read),
        Decision::Deny(Denied::NotFound)
    );
    // The creator demoted to viewer in A: the token can only read there.
    let creator_uid = allmend_server::ids::UserId::parse(&creator_raw_id).unwrap();
    app.patch(
        &format!("/vaults/{a}/members/{creator_uid}"),
        &owner,
        json!({ "role": "viewer" }),
    )
    .await
    .expect(200);
    let in_a = app.db.agent_subject(&agent, &a).await.unwrap();
    assert_eq!(decide(&in_a, Action::Read), Decision::Allow);
    assert_eq!(
        decide(&in_a, Action::Write),
        Decision::Deny(Denied::Forbidden)
    );
    // The creator removed from A: nothing there.
    app.delete(&format!("/vaults/{a}/members/{creator_uid}"), &owner)
        .await
        .expect(204);
    let in_a = app.db.agent_subject(&agent, &a).await.unwrap();
    assert_eq!(
        decide(&in_a, Action::Read),
        Decision::Deny(Denied::NotFound)
    );
    assert_eq!(
        app.get("/agent-tokens", &creator).await.body["agent_tokens"][0]["vault_ids"],
        json!(scope)
    );
    // The owner of A can still see and revoke the token (it is scoped to A).
    let id = r.body["agent_token"]["id"].as_str().unwrap();
    app.delete(&format!("/agent-tokens/{id}"), &owner)
        .await
        .expect(204);
}

// R-3.8.7 R-2.4
pub async fn names_and_scopes_are_validated(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_, owner) = app.user("owner@example.com").await;
    let (_, stranger) = app.user("stranger@example.com").await;
    let vault = app.vault(&owner, "Home").await;
    let theirs = app.vault(&stranger, "Theirs").await;
    for bad in ["", "has space", "ünïcode", &"x".repeat(65)] {
        let r = app.agent_token(&owner, bad, "viewer", &[&vault]).await;
        assert_eq!(
            r.expect_err(422, "validation_failed").body["field"],
            "name",
            "{bad:?}"
        );
    }
    let r = app.agent_token(&owner, "bot", "viewer", &[]).await;
    assert_eq!(
        r.expect_err(422, "validation_failed").body["field"],
        "vault_ids"
    );
    let many: Vec<&allmend_server::ids::VaultId> = std::iter::repeat_n(&vault, 51).collect();
    app.agent_token(&owner, "bot", "viewer", &many)
        .await
        .expect_err(422, "validation_failed");
    let r = app.post(
        "/agent-tokens",
        Some(&owner),
        json!({ "name": "bot", "role": "owner", "vault_ids": [vault.to_string()] }),
    );
    r.await.expect_err(400, "invalid_body");
    // A vault the caller cannot see makes the whole request "not found" (R-2.7), and nothing is created.
    app.agent_token(&owner, "bot", "viewer", &[&vault, &theirs])
        .await
        .expect_err(404, "not_found");
    let r = app.post(
        "/agent-tokens",
        Some(&owner),
        json!({ "name": "bot", "role": "viewer", "vault_ids": ["nope"] }),
    );
    r.await.expect_err(404, "not_found");
    assert_eq!(
        app.get("/agent-tokens", &owner).await.body["agent_tokens"],
        json!([])
    );
    // Duplicates in the scope collapse; active names are unique per user, and free again once revoked.
    let r = app
        .agent_token(&owner, "bot", "viewer", &[&vault, &vault])
        .await
        .expect(201);
    assert_eq!(
        r.body["agent_token"]["vault_ids"].as_array().unwrap().len(),
        1
    );
    app.agent_token(&owner, "bot", "editor", &[&vault])
        .await
        .expect_err(409, "token_name_taken");
    app.agent_token(&stranger, "bot", "editor", &[&theirs])
        .await
        .expect(201);
    let id = r.body["agent_token"]["id"].as_str().unwrap();
    app.delete(&format!("/agent-tokens/{id}"), &owner)
        .await
        .expect(204);
    app.agent_token(&owner, "bot", "editor", &[&vault])
        .await
        .expect(201);
}
