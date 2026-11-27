//! Vaults: create, list, show, rename, delete.

use serde_json::json;

use crate::support::Ctx;

// R-2.1 R-2.5
pub async fn create_list_rename_delete(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_, owner) = app.user("owner@example.com").await;
    let r = app
        .post("/vaults", Some(&owner), json!({ "name": "  Work  " }))
        .await
        .expect(201);
    assert_eq!(r.body["vault"]["name"], "Work");
    assert_eq!(r.body["vault"]["role"], "owner");
    let vault = r.body["vault"]["id"].as_str().unwrap().to_owned();
    app.vault(&owner, "Home").await;
    let list = app.get("/vaults", &owner).await.expect(200);
    let names: Vec<_> = list.body["vaults"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["name"].clone())
        .collect();
    assert_eq!(names, [json!("Home"), json!("Work")]);
    // The owner's handle comes from their email.
    let members = app
        .get(&format!("/vaults/{vault}/members"), &owner)
        .await
        .expect(200);
    assert_eq!(members.body["members"][0]["handle"], "owner");

    let vault_id = mimirbased::ids::VaultId::parse(&vault).unwrap();
    let (_, editor) = app
        .member(&owner, &vault_id, "ed@example.com", "editor")
        .await;
    let (_, viewer) = app
        .member(&owner, &vault_id, "vi@example.com", "viewer")
        .await;
    // Everyone reads (R-2.1).
    for token in [&owner, &editor, &viewer] {
        app.get(&format!("/vaults/{vault}"), token)
            .await
            .expect(200);
    }
    assert_eq!(
        app.get(&format!("/vaults/{vault}"), &viewer).await.body["vault"]["role"],
        "viewer"
    );
    // Only the owner renames and deletes (R-2.5).
    for token in [&editor, &viewer] {
        app.patch(
            &format!("/vaults/{vault}"),
            token,
            json!({ "name": "Mine" }),
        )
        .await
        .expect_err(403, "forbidden");
        app.delete(&format!("/vaults/{vault}"), token)
            .await
            .expect_err(403, "forbidden");
    }
    let r = app
        .patch(
            &format!("/vaults/{vault}"),
            &owner,
            json!({ "name": "Office" }),
        )
        .await
        .expect(200);
    assert_eq!(r.body["vault"]["name"], "Office");
    let r = app
        .patch(&format!("/vaults/{vault}"), &owner, json!({ "name": "  " }))
        .await;
    assert_eq!(r.expect_err(422, "validation_failed").body["field"], "name");
    let r = app
        .post("/vaults", Some(&owner), json!({ "name": "x".repeat(101) }))
        .await;
    r.expect_err(422, "validation_failed");
    let r = app
        .post("/vaults", Some(&owner), json!({ "name": "tab\tname" }))
        .await;
    r.expect_err(422, "validation_failed");
    app.delete(&format!("/vaults/{vault}"), &owner)
        .await
        .expect(204);
}

// R-3.8.12
pub async fn deleted_vaults_disappear_for_everyone(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_, owner) = app.user("owner@example.com").await;
    let vault = app.vault(&owner, "Shared").await;
    let (_, editor) = app.member(&owner, &vault, "ed@example.com", "editor").await;
    let pending = app
        .post(
            &format!("/vaults/{vault}/invites"),
            Some(&owner),
            json!({ "email": "late@example.com", "role": "viewer" }),
        )
        .await
        .expect(201);
    let agent = app
        .agent_token(&editor, "bot", "editor", &[&vault])
        .await
        .expect(201);
    app.delete(&format!("/vaults/{vault}"), &owner)
        .await
        .expect(204);
    for token in [&owner, &editor] {
        app.get(&format!("/vaults/{vault}"), token)
            .await
            .expect_err(404, "not_found");
        assert_eq!(app.get("/vaults", token).await.body["vaults"], json!([]));
    }
    app.delete(&format!("/vaults/{vault}"), &owner)
        .await
        .expect_err(404, "not_found");
    // Its invites can no longer be accepted, and its agent tokens reach nothing.
    let (_, late) = app.user("late@example.com").await;
    app.post(
        "/invites/accept",
        Some(&late),
        json!({ "token": pending.body["token"] }),
    )
    .await
    .expect_err(404, "invite_not_found");
    let (_, hash) = mimirbased::token::parse(agent.body["token"].as_str().unwrap()).unwrap();
    let principal = app
        .db
        .authenticate_agent(&hash, app.clock.now())
        .await
        .unwrap()
        .unwrap();
    let subject = app.db.agent_subject(&principal, &vault).await.unwrap();
    assert_eq!(
        mimirbased::authz::decide(&subject, &mimirbased::authz::Action::Read),
        mimirbased::authz::Decision::Deny(mimirbased::authz::Denied::NotFound)
    );
    // The row is kept for the purge (soft delete).
    let (count,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM vaults WHERE deleted_at IS NOT NULL")
            .fetch_one(app.db.pool())
            .await
            .unwrap();
    assert_eq!(count, 1);
}
