// SPDX-License-Identifier: AGPL-3.0-or-later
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

    let vault_id = allmend_server::ids::VaultId::parse(&vault).unwrap();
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

/// An open invite for late@example.com by `owner` and an agent token of `editor`, both for
/// `vault`: the credentials a deletion ends (R-3.8.12).
async fn invite_and_agent(
    app: &crate::support::App,
    owner: &str,
    editor: &str,
    vault: &allmend_server::ids::VaultId,
) -> (crate::support::Resp, crate::support::Resp) {
    let pending = app
        .post(
            &format!("/vaults/{vault}/invites"),
            Some(owner),
            json!({ "email": "late@example.com", "role": "viewer" }),
        )
        .await
        .expect(201);
    let agent = app
        .agent_token(editor, "bot", "editor", &[vault])
        .await
        .expect(201);
    (pending, agent)
}

// R-3.8.12
pub async fn deleted_vaults_disappear_for_everyone(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_, owner) = app.user("owner@example.com").await;
    let vault = app.vault(&owner, "Shared").await;
    let (_, editor) = app.member(&owner, &vault, "ed@example.com", "editor").await;
    let (pending, agent) = invite_and_agent(&app, &owner, &editor, &vault).await;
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
    let (_, hash) = allmend_server::token::parse(agent.body["token"].as_str().unwrap()).unwrap();
    let principal = app
        .db
        .authenticate_agent(&hash, app.clock.now())
        .await
        .unwrap()
        .unwrap();
    let subject = app.db.agent_subject(&principal, &vault).await.unwrap();
    assert_eq!(
        allmend_server::authz::decide(&subject, &allmend_server::authz::Action::Read),
        allmend_server::authz::Decision::Deny(allmend_server::authz::Denied::NotFound)
    );
    // The row is kept for the purge (soft delete).
    let (count,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM vaults WHERE deleted_at IS NOT NULL")
            .fetch_one(app.db.pool())
            .await
            .unwrap();
    assert_eq!(count, 1);
}

const DAY: i64 = 24 * 60 * 60;

/// A meter provider whose metrics are read back from memory.
fn metered() -> (
    opentelemetry_sdk::metrics::SdkMeterProvider,
    opentelemetry_sdk::metrics::InMemoryMetricExporter,
) {
    let exporter = opentelemetry_sdk::metrics::InMemoryMetricExporter::default();
    let provider = opentelemetry_sdk::metrics::SdkMeterProvider::builder()
        .with_reader(opentelemetry_sdk::metrics::PeriodicReader::builder(exporter.clone()).build())
        .build();
    (provider, exporter)
}

/// The count so far of `allmend_server.gc.purged_vaults` with this `outcome` (R-3.8.12, E9).
fn purged_vaults(
    provider: &opentelemetry_sdk::metrics::SdkMeterProvider,
    exporter: &opentelemetry_sdk::metrics::InMemoryMetricExporter,
    outcome: &str,
) -> u64 {
    use opentelemetry_sdk::metrics::data::{AggregatedMetrics, MetricData};
    provider.force_flush().unwrap();
    let mut count = 0;
    for resource in exporter.get_finished_metrics().unwrap() {
        for scope in resource.scope_metrics() {
            for metric in scope.metrics() {
                if let AggregatedMetrics::U64(MetricData::Sum(sum)) = metric.data()
                    && metric.name() == allmend_server::telemetry::GC_PURGED_VAULTS
                {
                    for p in sum.data_points() {
                        let o = p.attributes().find(|kv| kv.key.as_str() == "outcome");
                        if o.is_some_and(|kv| kv.value.as_str() == outcome) {
                            count = count.max(p.value());
                        }
                    }
                }
            }
        }
    }
    count
}

/// Vaults A and B of `owner`, both deleted.
async fn two_deleted_vaults(
    app: &crate::support::App,
    owner: &str,
) -> (allmend_server::ids::VaultId, allmend_server::ids::VaultId) {
    let a = app.vault(owner, "A").await;
    let b = app.vault(owner, "B").await;
    for v in [&a, &b] {
        app.delete(&format!("/vaults/{v}"), owner).await.expect(204);
    }
    (a, b)
}

/// The number of rows of `table` (`vaults`, `memberships`, `invites`, `agent_token_vaults`)
/// that belong to `vault`.
async fn rows_of(
    app: &crate::support::App,
    table: &str,
    vault: &allmend_server::ids::VaultId,
) -> i64 {
    let sql = match table {
        "vaults" => "SELECT COUNT(*) FROM vaults WHERE id = $1",
        "memberships" => "SELECT COUNT(*) FROM memberships WHERE vault_id = $1",
        "invites" => "SELECT COUNT(*) FROM invites WHERE vault_id = $1",
        "agent_token_vaults" => "SELECT COUNT(*) FROM agent_token_vaults WHERE vault_id = $1",
        other => panic!("no table {other}"),
    };
    let (n,): (i64,) = sqlx::query_as(sql)
        .bind(vault.as_str())
        .fetch_one(app.db.pool())
        .await
        .unwrap();
    n
}

/// The keys of every object of `vault` in the store, read behind allmend-server's back.
async fn store_keys(
    app: &crate::support::App,
    vault: &allmend_server::ids::VaultId,
) -> Vec<String> {
    use futures_util::TryStreamExt as _;
    use object_store::ObjectStore as _;
    let (s3, meta) = app.raw_object(vault, "vault.json");
    let root = object_store::path::Path::from(meta.as_ref().trim_end_matches("/vault.json"));
    s3.list(Some(&root))
        .map_ok(|m| m.location.to_string())
        .try_collect()
        .await
        .unwrap()
}

// R-3.8.12: until the purge, the account owner restores a deleted vault, and no one else can;
// its members are back with their roles and its files as they were; its invites and agent
// tokens stay ended (assumed 2026-11-28, not confirmed).
pub async fn the_account_owner_restores_a_deleted_vault_until_its_purge(ctx: Ctx) {
    let app = ctx.app("[gc]\ndeleted_vault_days = 2").await;
    let (owner_id, owner) = app.user("owner@example.com").await;
    let vault = app.vault(&owner, "Shared").await;
    let (_, editor) = app.member(&owner, &vault, "ed@example.com", "editor").await;
    let (co_id, co_owner) = app.member(&owner, &vault, "co@example.com", "editor").await;
    app.patch(
        &format!("/vaults/{vault}/members/{co_id}"),
        &owner,
        json!({ "role": "owner" }),
    )
    .await
    .expect(200);
    app.write(&owner, &vault, "a.md", "kept\n", None)
        .await
        .expect(201);
    let (pending, agent) = invite_and_agent(&app, &owner, &editor, &vault).await;
    let restore = format!("/vaults/{vault}/restore");
    // A vault that is not deleted is not restored.
    app.post(&restore, Some(&owner), json!({}))
        .await
        .expect_err(404, "not_found");
    app.delete(&format!("/vaults/{vault}"), &co_owner)
        .await
        .expect(204);
    // Not by a member, not by another owner of it, not with an agent token.
    for token in [&editor, &co_owner] {
        app.post(&restore, Some(token), json!({}))
            .await
            .expect_err(404, "not_found");
    }
    let agent_token = agent.body["token"].as_str().unwrap();
    let refused = app.post(&restore, Some(agent_token), json!({})).await;
    assert_eq!(refused.code(), "user_token_required", "{}", refused.body);
    // A day and a half later the account owner brings it back.
    app.clock.advance(DAY + DAY / 2);
    let restored = app
        .post(&restore, Some(&owner), json!({}))
        .await
        .expect(200);
    assert_eq!(restored.body["vault"]["id"], vault.to_string());
    assert_eq!(restored.body["vault"]["role"], "owner");
    assert_eq!(
        restored.body["vault"]["account_owner_id"],
        owner_id.to_string()
    );
    for (token, role) in [(&owner, "owner"), (&editor, "editor"), (&co_owner, "owner")] {
        let shown = app
            .get(&format!("/vaults/{vault}"), token)
            .await
            .expect(200);
        assert_eq!(shown.body["vault"]["role"], role);
    }
    let head = app
        .get(&format!("/vaults/{vault}/head"), &editor)
        .await
        .expect(200);
    assert_eq!(head.body["rev"], 1, "{}", head.body);
    // A second restore finds nothing deleted.
    app.post(&restore, Some(&owner), json!({}))
        .await
        .expect_err(404, "not_found");
    // The invite and the agent token handed out before the deletion stay ended.
    let (_, late) = app.user("late@example.com").await;
    app.post(
        "/invites/accept",
        Some(&late),
        json!({ "token": pending.body["token"] }),
    )
    .await
    .expect_err(404, "invite_not_found");
    app.get(&format!("/vaults/{vault}/head"), agent_token)
        .await
        .expect_err(404, "not_found");
}

// R-3.8.12: a deleted vault can be restored only until `[gc] deleted_vault_days` have passed,
// even before a GC pass has purged it; an id that names no deleted vault restores nothing.
pub async fn a_vault_is_restorable_only_within_its_window(ctx: Ctx) {
    let app = ctx.app("[gc]\ndeleted_vault_days = 2").await;
    let (_, owner) = app.user("owner@example.com").await;
    let vault = app.vault(&owner, "Shared").await;
    let restore = format!("/vaults/{vault}/restore");
    app.delete(&format!("/vaults/{vault}"), &owner)
        .await
        .expect(204);
    app.clock.advance(2 * DAY);
    app.post(&restore, Some(&owner), json!({}))
        .await
        .expect_err(404, "not_found");
    app.get(&format!("/vaults/{vault}"), &owner)
        .await
        .expect_err(404, "not_found");
    let unknown = allmend_server::ids::VaultId::random();
    for path in [
        format!("/vaults/{unknown}/restore"),
        "/vaults/not-an-id/restore".to_owned(),
    ] {
        app.post(&path, Some(&owner), json!({}))
            .await
            .expect_err(404, "not_found");
    }
}

// R-3.8.12: a GC pass purges a vault deleted 30 days ago or longer: its data leaves the store
// and its record and rows the account database; a vault deleted more recently, and the vaults
// still in use, are left as they are. The purge is counted (E9).
pub async fn deleted_vaults_are_purged_after_30_days(ctx: Ctx) {
    use opentelemetry::metrics::MeterProvider as _;
    let (provider, exporter) = metered();
    let app = ctx.app_with_meter("", &provider.meter("test")).await;
    let (_, owner) = app.user("owner@example.com").await;
    let old = app.vault(&owner, "Old").await;
    let recent = app.vault(&owner, "Recent").await;
    let live = app.vault(&owner, "Live").await;
    app.member(&owner, &old, "ed@example.com", "editor").await;
    app.post(
        &format!("/vaults/{old}/invites"),
        Some(&owner),
        json!({ "email": "late@example.com", "role": "viewer" }),
    )
    .await
    .expect(201);
    app.agent_token(&owner, "bot", "editor", &[&old, &live])
        .await
        .expect(201);
    for v in [&old, &recent, &live] {
        app.write(&owner, v, "a.md", "content\n", None)
            .await
            .expect(201);
    }
    let live_keys = store_keys(&app, &live).await;
    app.delete(&format!("/vaults/{old}"), &owner)
        .await
        .expect(204);
    let gc = allmend_server::config::GcConfig::default();
    // One second short of 30 days, nothing is purged.
    app.clock.advance(30 * DAY - 1);
    app.delete(&format!("/vaults/{recent}"), &owner)
        .await
        .expect(204);
    allmend_server::server::gc_once(&app.state, &gc).await;
    assert_eq!(rows_of(&app, "vaults", &old).await, 1);
    assert_ne!(store_keys(&app, &old).await, Vec::<String>::new());
    app.clock.advance(1);
    allmend_server::server::gc_once(&app.state, &gc).await;
    for table in ["vaults", "memberships", "invites", "agent_token_vaults"] {
        assert_eq!(rows_of(&app, table, &old).await, 0, "{table}");
    }
    assert_eq!(store_keys(&app, &old).await, Vec::<String>::new());
    // Gone for good: nothing to restore.
    app.post(&format!("/vaults/{old}/restore"), Some(&owner), json!({}))
        .await
        .expect_err(404, "not_found");
    // The one deleted later still waits for its own 30 days, restorable.
    assert_eq!(rows_of(&app, "vaults", &recent).await, 1);
    assert_ne!(store_keys(&app, &recent).await, Vec::<String>::new());
    // The vault in use is untouched, its agent token too.
    assert_eq!(rows_of(&app, "agent_token_vaults", &live).await, 1);
    // (GC collected it meanwhile, which leaves its lease epochs.)
    let kept: Vec<String> = store_keys(&app, &live)
        .await
        .into_iter()
        .filter(|k| !k.contains("/gc/lease/"))
        .collect();
    assert_eq!(kept, live_keys);
    app.get(&format!("/vaults/{live}/head"), &owner)
        .await
        .expect(200);
    app.post(
        &format!("/vaults/{recent}/restore"),
        Some(&owner),
        json!({}),
    )
    .await
    .expect(200);
    assert_eq!(purged_vaults(&provider, &exporter, "purged"), 1);
}

// R-3.8.12: a vault whose purge has begun can no longer be restored, and a vault restored
// before its purge begins is not purged.
pub async fn a_restore_never_races_a_purge(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_, owner) = app.user("owner@example.com").await;
    let (a, b) = two_deleted_vaults(&app, &owner).await;
    let now = app.clock.now();
    // The purge of A has begun (as a GC pass on another replica does it).
    assert!(app.db.begin_vault_purge(&a, now, now).await.unwrap());
    app.post(&format!("/vaults/{a}/restore"), Some(&owner), json!({}))
        .await
        .expect_err(404, "not_found");
    // B is restored first: its purge does not begin, and finishing it deletes nothing.
    app.post(&format!("/vaults/{b}/restore"), Some(&owner), json!({}))
        .await
        .expect(200);
    assert!(!app.db.begin_vault_purge(&b, now, now).await.unwrap());
    app.db.finish_vault_purge(&b).await.unwrap();
    assert_eq!(rows_of(&app, "vaults", &b).await, 1);
    app.get(&format!("/vaults/{b}"), &owner).await.expect(200);
}

// R-3.8.12, E9: when the store fails, the purge keeps the vault's record (so nothing is lost
// track of), logs one error for the pass, and the next pass finishes it.
pub async fn a_failed_purge_is_finished_by_the_next_pass(ctx: Ctx) {
    use opentelemetry::metrics::MeterProvider as _;
    let fault = test_support::Proxy::start(&ctx.seaweed.endpoint, &[]).await;
    let (provider, exporter) = metered();
    let app = ctx
        .app_with_meter_via(&provider.meter("test"), &fault.endpoint)
        .await;
    let (_, owner) = app.user("owner@example.com").await;
    let mut gone = Vec::new();
    for name in ["A", "B"] {
        let v = app.vault(&owner, name).await;
        app.write(&owner, &v, "a.md", "content\n", None)
            .await
            .expect(201);
        app.delete(&format!("/vaults/{v}"), &owner)
            .await
            .expect(204);
        gone.push(v);
    }
    app.clock.advance(30 * DAY);
    let gc = allmend_server::config::GcConfig::default();
    fault.set_failing(true);
    // GC logs under its own trace id, so the errors are this case's by their vault ids: the
    // same case on the other backend runs beside it and fails the same way (gate 2026-12-30).
    // The decoy stands for it.
    tracing::error!(
        vault_id = "decoy",
        failed = 2,
        "gc: purging deleted vaults failed; the next pass tries again"
    );
    allmend_server::server::gc_once(&app.state, &gc).await;
    fault.set_failing(false);
    let errors = crate::support::logs::take_where(|c| {
        c.text.contains("purging deleted vaults")
            && gone
                .iter()
                .any(|v| c.text.contains(&format!("vault_id={v}")))
    });
    assert_eq!(errors.len(), 1, "{errors:#?}");
    // Logged in this case's span: its own by its trace id.
    let decoy = crate::support::logs::take_where(|c| {
        c.text.contains("vault_id=\"decoy\"")
            && c.trace_id
                .as_deref()
                .is_some_and(|t| t.starts_with(&app.prefix))
    });
    assert_eq!(decoy.len(), 1, "{decoy:#?}");
    assert!(errors[0].text.contains("failed=2"), "{errors:#?}");
    // Counted as failed, not purged (E9).
    assert_eq!(purged_vaults(&provider, &exporter, "failed"), 2);
    assert_eq!(purged_vaults(&provider, &exporter, "purged"), 0);
    for v in &gone {
        assert_eq!(rows_of(&app, "vaults", v).await, 1);
        // Begun, so no longer restorable.
        app.post(&format!("/vaults/{v}/restore"), Some(&owner), json!({}))
            .await
            .expect_err(404, "not_found");
    }
    allmend_server::server::gc_once(&app.state, &gc).await;
    for v in &gone {
        assert_eq!(rows_of(&app, "vaults", v).await, 0);
        assert_eq!(store_keys(&app, v).await, Vec::<String>::new());
    }
    assert_eq!(purged_vaults(&provider, &exporter, "purged"), 2);
    assert_eq!(purged_vaults(&provider, &exporter, "failed"), 2);
}

// R-3.8.12: the restore itself checks again that the purge has not begun and the window has not
// passed, so a grant decided before a purge began (on another replica) or before the window
// closed restores nothing.
pub async fn a_restore_granted_before_a_purge_restores_nothing(ctx: Ctx) {
    let app = ctx.app("").await;
    let (user, owner) = app.user("owner@example.com").await;
    let (a, b) = two_deleted_vaults(&app, &owner).await;
    let keep = 30 * DAY;
    let grant = |deleted: &allmend_server::db::DeletedVault, now: i64| {
        allmend_server::authz::authorize_restore(
            &allmend_server::authz::DeletedVaultFacts {
                vault_id: &deleted.vault.id,
                account_owner: &deleted.vault.owner_id,
                deleted_at: deleted.deleted_at,
                purge_started: deleted.purge_started,
            },
            &user,
            now,
            keep,
        )
        .unwrap()
    };
    let now = app.clock.now();
    // A: granted, then its purge begins, then the restore runs.
    let deleted_a = app.db.deleted_vault(&a).await.unwrap().unwrap();
    let grant_a = grant(&deleted_a, now);
    assert!(app.db.begin_vault_purge(&a, now, now).await.unwrap());
    assert!(matches!(
        app.db
            .restore_vault(
                &grant_a,
                keep,
                allmend_server::config::HostedConfig::default(),
                now
            )
            .await,
        Err(allmend_server::db::StoreError::NotFound)
    ));
    let still = app.db.deleted_vault(&a).await.unwrap().unwrap();
    assert!(still.purge_started);
    // B: granted just inside its window, restored once the window has passed.
    let deleted_b = app.db.deleted_vault(&b).await.unwrap().unwrap();
    let closes = deleted_b.deleted_at + keep;
    let grant_b = grant(&deleted_b, closes - 1);
    assert!(matches!(
        app.db
            .restore_vault(
                &grant_b,
                keep,
                allmend_server::config::HostedConfig::default(),
                closes
            )
            .await,
        Err(allmend_server::db::StoreError::NotFound)
    ));
    let still = app.db.deleted_vault(&b).await.unwrap().unwrap();
    assert!(!still.purge_started);
    // Inside the window the same grant restores B.
    let restored = app
        .db
        .restore_vault(
            &grant_b,
            keep,
            allmend_server::config::HostedConfig::default(),
            closes - 1,
        )
        .await
        .unwrap();
    assert_eq!(restored.id, b);
}
