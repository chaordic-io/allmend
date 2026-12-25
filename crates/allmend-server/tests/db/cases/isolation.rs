// SPDX-License-Identifier: AGPL-3.0-or-later
//! Tenant isolation (CLAUDE.md "Tenant isolation in allmend-server"): every data-access path, tried
//! across vaults (R-3.8.13, R-2.7).

use allmend_server::authz::{self, Action, Role, Subject};
use allmend_server::config::HostedConfig;
use allmend_server::db::{DbError, NewAgentToken, StoreError};
use allmend_server::email::Email;
use serde_json::json;

use crate::support::{App, Ctx};

/// Alice owns vault A with an editor, an open invite and an agent token; Bob owns vault B.
struct World {
    alice: (allmend_server::ids::UserId, String),
    bob: (allmend_server::ids::UserId, String),
    editor: allmend_server::ids::UserId,
    a: allmend_server::ids::VaultId,
    b: allmend_server::ids::VaultId,
    invite_a: String,
    invite_a_token: String,
    agent_a: String,
}

async fn world(app: &App) -> World {
    let alice = app.user("alice@example.com").await;
    let bob = app.user("bob@example.com").await;
    let a = app.vault(&alice.1, "A").await;
    let b = app.vault(&bob.1, "B").await;
    let (editor, _) = app.member(&alice.1, &a, "ed@example.com", "editor").await;
    let invite = app
        .post(
            &format!("/vaults/{a}/invites"),
            Some(&alice.1),
            json!({ "email": "pending@example.com", "role": "viewer" }),
        )
        .await
        .expect(201);
    let agent = app
        .agent_token(&alice.1, "alice-bot", "editor", &[&a])
        .await
        .expect(201);
    World {
        alice,
        bob,
        editor,
        a,
        b,
        invite_a: invite.body["invite"]["id"].as_str().unwrap().to_owned(),
        invite_a_token: invite.body["token"].as_str().unwrap().to_owned(),
        agent_a: agent.body["agent_token"]["id"].as_str().unwrap().to_owned(),
    }
}

async fn setup(ctx: &Ctx) -> (App, World) {
    let app = ctx.app("").await;
    let w = world(&app).await;
    (app, w)
}

/// A grant for Bob, the owner of vault B, in B.
fn bob_grant(w: &World, action: Action) -> authz::Grant {
    let bob = Subject::User {
        id: w.bob.0.clone(),
        role: Some(Role::Owner),
    };
    authz::authorize(&bob, &w.b, action).unwrap()
}

/// Vault A is exactly as `world` left it.
async fn a_is_untouched(app: &App, w: &World) {
    let alice = &w.alice.1;
    let vault = app
        .get(&format!("/vaults/{}", w.a), alice)
        .await
        .expect(200);
    assert_eq!(vault.body["vault"]["name"], "A");
    assert_eq!(
        vault.body["vault"]["account_owner_id"],
        w.alice.0.to_string()
    );
    let members = app
        .get(&format!("/vaults/{}/members", w.a), alice)
        .await
        .expect(200);
    let roles: Vec<_> = members.body["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["role"].clone())
        .collect();
    assert_eq!(roles.len(), 2);
    assert!(roles.contains(&json!("owner")) && roles.contains(&json!("editor")));
    let invites = app
        .get(&format!("/vaults/{}/invites", w.a), alice)
        .await
        .expect(200);
    assert_eq!(invites.body["invites"][0]["id"], w.invite_a.as_str());
    let tokens = app
        .get(&format!("/vaults/{}/agent-tokens", w.a), alice)
        .await
        .expect(200);
    assert_eq!(tokens.body["agent_tokens"][0]["id"], w.agent_a.as_str());
}

// R-3.8.13 R-2.7: Bob reaches nothing of vault A through any endpoint, and learns nothing.
pub async fn no_vault_endpoint_reaches_another_vault(ctx: Ctx) {
    let app = ctx.app("").await;
    let w = world(&app).await;
    let bob = &w.bob.1;
    let a = &w.a;
    let alice_id = &w.alice.0;
    let attempts = [
        app.get(&format!("/vaults/{a}"), bob).await,
        app.patch(&format!("/vaults/{a}"), bob, json!({ "name": "pwned" }))
            .await,
        app.delete(&format!("/vaults/{a}"), bob).await,
        app.get(&format!("/vaults/{a}/members"), bob).await,
        app.patch(
            &format!("/vaults/{a}/members/{alice_id}"),
            bob,
            json!({ "role": "viewer" }),
        )
        .await,
        app.delete(&format!("/vaults/{a}/members/{alice_id}"), bob)
            .await,
        app.post(
            &format!("/vaults/{a}/transfer"),
            Some(bob),
            json!({ "user_id": w.bob.0.to_string() }),
        )
        .await,
        app.get(&format!("/vaults/{a}/invites"), bob).await,
        app.post(
            &format!("/vaults/{a}/invites"),
            Some(bob),
            json!({ "email": "bob2@example.com", "role": "editor" }),
        )
        .await,
        app.delete(&format!("/vaults/{a}/invites/{}", w.invite_a), bob)
            .await,
        app.get(&format!("/vaults/{a}/agent-tokens"), bob).await,
        app.agent_token(bob, "sneaky", "viewer", &[a]).await,
        app.delete(&format!("/agent-tokens/{}", w.agent_a), bob)
            .await,
        app.post(&format!("/vaults/{a}/restore"), Some(bob), json!({}))
            .await,
        // R-3.8.24: a vault's history archive.
        app.get(&format!("/vaults/{a}/export"), bob).await,
    ];
    for r in attempts {
        // Not found, exactly as for a vault that does not exist.
        r.expect_err(404, "not_found");
    }
    let missing = allmend_server::ids::VaultId::random();
    let r = app
        .get(&format!("/vaults/{missing}"), bob)
        .await
        .expect_err(404, "not_found");
    assert_eq!(r.body["title"], "Not found.");
    // Bob's own listing shows only his vault.
    let list = app.get("/vaults", bob).await.expect(200);
    assert_eq!(list.body["vaults"].as_array().unwrap().len(), 1);
    assert_eq!(list.body["vaults"][0]["id"], w.b.to_string());
    // Bob cannot use Alice's pending invite either (it is for another address).
    app.post(
        "/invites/accept",
        Some(bob),
        json!({ "token": w.invite_a_token }),
    )
    .await
    .expect_err(403, "invite_wrong_account");
    a_is_untouched(&app, &w).await;
}

// R-3.8.13: ids of vault A's rows used through vault B's paths (where Bob is the owner) match nothing.
pub async fn ids_from_another_vault_never_match(ctx: Ctx) {
    let app = ctx.app("").await;
    let w = world(&app).await;
    let bob = &w.bob.1;
    let b = &w.b;
    app.delete(&format!("/vaults/{b}/invites/{}", w.invite_a), bob)
        .await
        .expect_err(404, "not_found");
    app.patch(
        &format!("/vaults/{b}/members/{}", w.alice.0),
        bob,
        json!({ "role": "viewer" }),
    )
    .await
    .expect_err(404, "not_found");
    app.patch(
        &format!("/vaults/{b}/members/{}", w.editor),
        bob,
        json!({ "role": "owner" }),
    )
    .await
    .expect_err(404, "not_found");
    app.delete(&format!("/vaults/{b}/members/{}", w.editor), bob)
        .await
        .expect_err(404, "not_found");
    // Vault B cannot be transferred to a member of A only (R-3.8.15).
    for to in [&w.alice.0, &w.editor] {
        app.post(
            &format!("/vaults/{b}/transfer"),
            Some(bob),
            json!({ "user_id": to.to_string() }),
        )
        .await
        .expect_err(404, "not_found");
    }
    let tokens = app
        .get(&format!("/vaults/{b}/agent-tokens"), bob)
        .await
        .expect(200);
    assert_eq!(tokens.body["agent_tokens"], json!([]));
    let members = app
        .get(&format!("/vaults/{b}/members"), bob)
        .await
        .expect(200);
    assert_eq!(members.body["members"].as_array().unwrap().len(), 1);
    // Alice's agent token reaches nothing in B.
    let secret_holder = app
        .agent_token(&w.alice.1, "second", "editor", &[&w.a])
        .await
        .expect(201);
    let (_, hash) =
        allmend_server::token::parse(secret_holder.body["token"].as_str().unwrap()).unwrap();
    let agent = app
        .db
        .authenticate_agent(&hash, app.clock.now())
        .await
        .unwrap()
        .unwrap();
    let in_b = app.db.agent_subject(&agent, b).await.unwrap();
    assert_eq!(
        authz::decide(&in_b, &Action::Read),
        authz::Decision::Deny(authz::Denied::NotFound)
    );
    a_is_untouched(&app, &w).await;
}

// R-3.8.13: the repository uses only the grant's vault, whatever ids it is handed.
pub async fn repository_calls_are_scoped_by_the_grant(ctx: Ctx) {
    let (app, w) = setup(&ctx).await;
    let now = app.clock.now();
    let grant = |action| bob_grant(&w, action);
    let quotas = HostedConfig::default();
    let invite_a = allmend_server::ids::InviteId::parse(&w.invite_a).unwrap();
    let agent_a = allmend_server::ids::AgentTokenId::parse(&w.agent_a).unwrap();
    assert!(matches!(
        app.db
            .revoke_invite(&grant(Action::ManageInvites), &invite_a, now)
            .await,
        Err(StoreError::NotFound)
    ));
    assert!(matches!(
        app.db
            .change_role(&grant(Action::ChangeRole), &w.alice.0, Role::Viewer, now)
            .await,
        Err(StoreError::NotFound)
    ));
    assert!(matches!(
        app.db
            .remove_member(&grant(Action::RemoveMember), &w.editor, now)
            .await,
        Err(StoreError::NotFound)
    ));
    assert!(matches!(
        app.db
            .transfer_vault(&grant(Action::ChangeRole), &w.alice.0, quotas, now)
            .await,
        Err(StoreError::NotFound)
    ));
    let revoke = Action::RevokeAgentToken {
        created_by: w.alice.0.clone(),
    };
    assert!(matches!(
        app.db
            .revoke_agent_token(&grant(revoke), &agent_a, now)
            .await,
        Err(StoreError::NotFound)
    ));
    let members = app.db.list_members(&grant(Action::Read)).await.unwrap();
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].user_id, w.bob.0);
    assert_eq!(
        app.db
            .list_vault_agent_tokens(&grant(Action::ListAgentTokens))
            .await
            .unwrap(),
        []
    );
    assert_eq!(
        app.db
            .list_invites(&grant(Action::ManageInvites), now)
            .await
            .unwrap(),
        []
    );
    assert_eq!(app.db.vault(&grant(Action::Read)).await.unwrap().name, "B");
    let email = Email::parse("ed@example.com").unwrap();
    // Inviting A's editor into B is fine (B has no such member), and does not touch A.
    app.db
        .create_invite(
            &grant(Action::ManageInvites),
            &email,
            Role::Viewer,
            &w.bob.0,
            None,
            now,
            now + 60,
        )
        .await
        .unwrap();
    a_is_untouched(&app, &w).await;
    // accept_invite: vault A's invite with a grant decided for vault B adds no one anywhere.
    let (pending, pending_token) = app.user("pending@example.com").await;
    let (_, hash) = allmend_server::token::parse(&w.invite_a_token).unwrap();
    let invite = app.db.invite_by_token(&hash).await.unwrap().unwrap();
    let grant_b = authz::authorize_accept(
        &authz::InviteFacts {
            vault_id: &w.b,
            email: invite.email.as_str(),
            expires_at: invite.expires_at,
            closed: invite.closed,
        },
        "pending@example.com",
        None,
        now,
    )
    .unwrap();
    assert!(matches!(
        app.db
            .accept_invite(&grant_b, &invite, &pending, None, None, now)
            .await,
        Err(StoreError::NotFound)
    ));
    let theirs = app.get("/vaults", &pending_token).await.expect(200);
    assert_eq!(theirs.body["vaults"], json!([]), "{}", theirs.body);
    a_is_untouched(&app, &w).await;
}

// R-3.6.177 R-3.8.13: a push's co-authors are checked against the grant's vault alone: vault A's
// members are no members of B, and a grant to read cannot ask.
pub async fn coauthors_are_members_of_the_grant_s_vault_only(ctx: Ctx) {
    let (app, w) = setup(&ctx).await;
    let grant = |action| bob_grant(&w, action);
    for (users, all) in [
        (vec![w.bob.0.clone()], true),
        (Vec::new(), true),
        (vec![w.alice.0.clone()], false),
        (vec![w.bob.0.clone(), w.editor.clone()], false),
        // One query answers for the list: a name twice counts once, an outsider among them still
        // makes it false.
        (vec![w.bob.0.clone(), w.bob.0.clone()], true),
        (
            vec![w.bob.0.clone(), w.alice.0.clone(), w.bob.0.clone()],
            false,
        ),
    ] {
        assert_eq!(
            app.db
                .all_members(&grant(Action::Write), &users)
                .await
                .unwrap(),
            all
        );
    }
    assert!(matches!(
        app.db
            .all_members(&grant(Action::Read), std::slice::from_ref(&w.bob.0))
            .await,
        Err(DbError::WrongGrant { .. })
    ));
}

// R-3.8.13 R-2.8: a grant for another action, or one decided on a role the caller no longer
// has, is refused.
pub async fn repository_refuses_wrong_and_stale_grants(ctx: Ctx) {
    let (app, w) = setup(&ctx).await;
    let now = app.clock.now();
    let grant = |action| bob_grant(&w, action);
    let agent_a = allmend_server::ids::AgentTokenId::parse(&w.agent_a).unwrap();
    // A grant for one action is refused by a function for another (a bug guard).
    for result in [
        app.db
            .rename_vault(&grant(Action::Read), "x", now)
            .await
            .err(),
        app.db.delete_vault(&grant(Action::Read), now).await.err(),
        app.db.vault(&grant(Action::Rename)).await.err(),
        app.db
            .change_role(&grant(Action::Read), &w.bob.0, Role::Owner, now)
            .await
            .err(),
        app.db
            .revoke_agent_token(&grant(Action::Read), &agent_a, now)
            .await
            .err(),
    ] {
        assert!(
            matches!(result, Some(StoreError::Db(DbError::WrongGrant { .. }))),
            "{result:?}"
        );
    }
    assert!(matches!(
        app.db.list_members(&grant(Action::Delete)).await,
        Err(DbError::WrongGrant { .. })
    ));
    let new = NewAgentToken {
        name: "x",
        role: allmend_server::authz::AgentRole::Editor,
        created_by: &w.bob.0,
    };
    let wrong = [grant(Action::CreateAgentToken(
        allmend_server::authz::AgentRole::Viewer,
    ))];
    assert!(matches!(
        app.db.create_agent_token(&wrong, new, now).await,
        Err(StoreError::Db(DbError::WrongGrant { .. }))
    ));
    assert!(matches!(
        app.db.create_agent_token(&[], new, now).await,
        Err(StoreError::NotFound)
    ));
    // A grant decided for a role the caller has lost is refused under the vault lock.
    let stale = Subject::User {
        id: w.editor.clone(),
        role: Some(Role::Owner),
    };
    let stale_grant = authz::authorize(&stale, &w.a, Action::RemoveMember).unwrap();
    assert!(matches!(
        app.db.remove_member(&stale_grant, &w.alice.0, now).await,
        Err(StoreError::Denied(authz::Denied::Forbidden))
    ));
    let outsider = Subject::User {
        id: w.bob.0.clone(),
        role: Some(Role::Owner),
    };
    let forged = authz::authorize(&outsider, &w.a, Action::Rename).unwrap();
    assert!(matches!(
        app.db.rename_vault(&forged, "pwned", now).await,
        Err(StoreError::Denied(authz::Denied::NotFound))
    ));
    a_is_untouched(&app, &w).await;
}

/// R-3.8.13, R-2.6: demoting or removing an owner revokes the open invites they made in that
/// vault only; their open invites in a vault where they are still an owner stay usable.
pub async fn revoking_a_demoted_owner_s_invites_stays_in_its_vault(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_, alice) = app.user("alice@example.com").await;
    let a = app.vault(&alice, "A").await;
    let (bob_id, bob) = app.member(&alice, &a, "bob@example.com", "editor").await;
    let c = app.vault(&bob, "C").await;
    let member = format!("/vaults/{a}/members/{bob_id}");
    app.patch(&member, &alice, json!({ "role": "owner" }))
        .await
        .expect(200);
    let invite = |vault: allmend_server::ids::VaultId, email: &'static str| {
        let (app, bob) = (&app, bob.clone());
        async move {
            app.post(
                &format!("/vaults/{vault}/invites"),
                Some(&bob),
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
    let in_a = invite(a.clone(), "in-a@example.com").await;
    let in_c = invite(c.clone(), "in-c@example.com").await;
    let open_in_c = || {
        let (app, c, bob) = (&app, c.clone(), bob.clone());
        async move {
            let r = app
                .get(&format!("/vaults/{c}/invites"), &bob)
                .await
                .expect(200);
            r.body["invites"].as_array().unwrap().len()
        }
    };
    app.patch(&member, &alice, json!({ "role": "viewer" }))
        .await
        .expect(200);
    assert_eq!(open_in_c().await, 1, "demotion in A revoked an invite in C");
    app.delete(&member, &alice).await.expect(204);
    assert_eq!(
        open_in_c().await,
        1,
        "removal from A revoked an invite in C"
    );
    let (_, invited_to_a) = app.user("in-a@example.com").await;
    app.post(
        "/invites/accept",
        Some(&invited_to_a),
        json!({ "token": in_a }),
    )
    .await
    .expect_err(404, "invite_not_found");
    let (_, invited_to_c) = app.user("in-c@example.com").await;
    app.post(
        "/invites/accept",
        Some(&invited_to_c),
        json!({ "token": in_c }),
    )
    .await
    .expect(200);
}

// R-3.8.12 R-3.8.13 R-2.7: only a deleted vault's own account owner restores it. Bob, the
// account owner of vault B, cannot restore Alice's deleted vault A through any path, and a
// restore grant decided for B restores B only.
pub async fn restoring_a_deleted_vault_stays_in_its_account(ctx: Ctx) {
    let (app, w) = setup(&ctx).await;
    let (alice, bob) = (&w.alice.1, &w.bob.1);
    app.delete(&format!("/vaults/{}", w.a), alice)
        .await
        .expect(204);
    app.delete(&format!("/vaults/{}", w.b), bob)
        .await
        .expect(204);
    app.post(&format!("/vaults/{}/restore", w.a), Some(bob), json!({}))
        .await
        .expect_err(404, "not_found");
    // A is still deleted for Alice and her editor.
    app.get(&format!("/vaults/{}", w.a), alice)
        .await
        .expect_err(404, "not_found");
    // The repository: a restore grant is for its own vault only, whatever vault a caller has
    // in mind; Bob's grant for B restores B and leaves A deleted.
    let deleted_a = app.db.deleted_vault(&w.a).await.unwrap().unwrap();
    let facts_a = authz::DeletedVaultFacts {
        vault_id: &deleted_a.vault.id,
        account_owner: &deleted_a.vault.owner_id,
        deleted_at: deleted_a.deleted_at,
        purge_started: deleted_a.purge_started,
    };
    let keep = 30 * 24 * 60 * 60;
    assert_eq!(
        authz::authorize_restore(&facts_a, &w.bob.0, app.clock.now(), keep).err(),
        Some(authz::Denied::NotFound)
    );
    let deleted_b = app.db.deleted_vault(&w.b).await.unwrap().unwrap();
    let facts_b = authz::DeletedVaultFacts {
        vault_id: &deleted_b.vault.id,
        account_owner: &deleted_b.vault.owner_id,
        deleted_at: deleted_b.deleted_at,
        purge_started: deleted_b.purge_started,
    };
    let grant = authz::authorize_restore(&facts_b, &w.bob.0, app.clock.now(), keep).unwrap();
    let restored = app
        .db
        .restore_vault(&grant, keep, HostedConfig::default(), app.clock.now())
        .await
        .unwrap();
    assert_eq!(restored.id, w.b);
    assert!(app.db.deleted_vault(&w.a).await.unwrap().is_some());
    // A grant for another action never restores.
    assert!(matches!(
        app.db
            .restore_vault(
                &bob_grant(&w, Action::Delete),
                keep,
                HostedConfig::default(),
                app.clock.now()
            )
            .await,
        Err(StoreError::Db(DbError::WrongGrant { .. }))
    ));
    // Alice restores A, which comes back as it was for its members, and B is untouched.
    app.post(&format!("/vaults/{}/restore", w.a), Some(alice), json!({}))
        .await
        .expect(200);
    let members = app
        .get(&format!("/vaults/{}/members", w.a), alice)
        .await
        .expect(200);
    assert_eq!(members.body["members"].as_array().unwrap().len(), 2);
    let list = app.get("/vaults", bob).await.expect(200);
    assert_eq!(list.body["vaults"].as_array().unwrap().len(), 1);
    assert_eq!(list.body["vaults"][0]["id"], w.b.to_string());
}

// R-3.8.13, R-3.13.9: the server copy's local files (history, caches) stay in their vault: every
// call on vault A's, with the same paths in vault B, reads only A's bytes and leaves B's
// byte-identical.
pub async fn local_files_stay_in_their_vault(ctx: Ctx) {
    use allmend_server::db::LocalRename;
    let app = ctx.app("").await;
    let w = world(&app).await;
    let db = &app.db;
    let (a, b) = (&w.a, &w.b);
    let paths = ["p/1", "p/2", "p/3", "log", "c", "d"];
    for path in paths {
        db.local_write(b, path, format!("B {path}").as_bytes())
            .await
            .unwrap();
    }
    let snapshot = || async {
        let mut all = Vec::new();
        for path in paths.iter().chain(&["moved", "e"]) {
            all.push(db.local_read(b, path).await.unwrap());
        }
        all
    };
    let before = snapshot().await;

    // Reads of what only B has find nothing in A.
    assert_eq!(db.local_read(a, "log").await.unwrap(), None);
    assert_eq!(db.local_read_from(a, "log", 1).await.unwrap(), None);
    assert_eq!(db.local_len(a, "log").await.unwrap(), None);
    assert_eq!(
        db.local_rename(a, "log", "moved").await.unwrap(),
        LocalRename::NotFound
    );
    assert!(!db.local_remove(a, "d").await.unwrap());
    // A swap comparing against B's content misses; one against nothing makes A's own file.
    assert!(
        !db.local_swap(a, "c", Some(b"B c"), Some(b"x"))
            .await
            .unwrap()
    );
    assert!(!db.local_swap(a, "c", Some(b"B c"), None).await.unwrap());
    assert!(db.local_swap(a, "c", None, Some(b"A c")).await.unwrap());
    // Writes to A's files of the same names.
    db.local_append(a, "log", b"A log").await.unwrap();
    db.local_write(a, "d", b"A d").await.unwrap();
    for path in ["p/1", "p/2", "p/3"] {
        db.local_write(a, path, &[0; 10]).await.unwrap();
    }
    assert_eq!(
        db.local_read(a, "log").await.unwrap().as_deref(),
        Some(&b"A log"[..])
    );
    assert_eq!(
        db.local_read_from(a, "log", 2).await.unwrap().as_deref(),
        Some(&b"log"[..])
    );
    assert_eq!(db.local_len(a, "c").await.unwrap(), Some(3));
    // A rename onto a name only B has is A's own; one onto A's own name is refused.
    assert_eq!(
        db.local_rename(a, "log", "moved").await.unwrap(),
        LocalRename::Done
    );
    assert_eq!(
        db.local_rename(a, "moved", "d").await.unwrap(),
        LocalRename::Exists
    );
    assert!(db.local_swap(a, "c", Some(b"A c"), None).await.unwrap());
    assert!(db.local_remove(a, "d").await.unwrap());
    // A's bound drops only A's oldest.
    assert_eq!(db.local_bound(a, "p/", 1).await.unwrap(), 2);
    db.local_write(a, "e", b"A e").await.unwrap();

    assert_eq!(snapshot().await, before, "B's local files are untouched");
    assert_eq!(db.local_bound(b, "p/", 1_000).await.unwrap(), 0);
}
