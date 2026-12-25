// SPDX-License-Identifier: AGPL-3.0-or-later
//! The storage quota per account (R-3.8.21): every blob the vault store keeps for the vaults an
//! account owns, once per vault, old versions included until GC deletes them for good; uploads,
//! imports, restores and transfers past it are refused, and nothing is changed.

use std::sync::Arc;

use serde_json::json;

use crate::support::{App, Ctx, put, sha};

const STORAGE: &str = "[signup]\nmode = \"open\"\n[hosted]\nstorage_per_account = 100";

/// A content of exactly `len` bytes, told apart by `tag`.
fn content(len: usize, tag: &str) -> String {
    format!("{tag}{}", "x".repeat(len - tag.len()))
}

/// Uploads `content` as a blob of `vault`, answering as the server does.
async fn upload(
    app: &App,
    token: &str,
    vault: &allmend_server::ids::VaultId,
    content: &str,
) -> crate::support::Resp {
    app.send_with(
        "PUT",
        &format!("/vaults/{vault}/blobs/{}", sha(content)),
        Some(token),
        Some(content),
        &[("Content-Type", "application/octet-stream")],
    )
    .await
}

/// Imports an archive over HTTP.
async fn import(app: &App, token: &str, archive: &str) -> crate::support::Resp {
    app.send_with(
        "POST",
        "/vaults/import",
        Some(token),
        Some(archive),
        &[("Content-Type", "application/x-ndjson")],
    )
    .await
}

/// The refusal of a passed storage quota of 100 bytes.
#[track_caller]
fn assert_storage(r: crate::support::Resp) {
    let r = r.expect_err(403, "quota_exceeded");
    assert_eq!(r.body["quota"], "storage_per_account", "{}", r.body);
    assert_eq!(r.body["limit"], 100, "{}", r.body);
}

/// GC with no retention and no grace, as if it ran `hours` from now.
async fn collect(app: &App, vault: &allmend_server::ids::VaultId, hours: i64) {
    let policy = crate::support::keep_nothing();
    let later = jiff::Timestamp::now() + jiff::SignedDuration::from_hours(hours);
    app.state
        .sync()
        .gc_vault(vault, policy, later)
        .await
        .unwrap()
        .expect("the lease was free");
}

// R-3.8.21: uploads fill an account's storage up to its quota and no further; a blob refused is
// not stored, the same blob again counts nothing, a push stores nothing new, each vault counts
// its own blobs, and one account's bytes never count towards another's.
pub async fn an_account_stores_at_most_its_storage_quota(ctx: Ctx) {
    let app = ctx.app(STORAGE).await;
    let (ana_id, ana) = app.user("ana@example.com").await;
    let (sam_id, sam) = app.user("sam@example.com").await;
    let one = app.vault(&ana, "One").await;
    let (sixty, forty, more) = (content(60, "a"), content(40, "b"), content(1, "c"));
    app.write(&ana, &one, "a.md", &sixty, None)
        .await
        .expect(201);
    upload(&app, &ana, &one, &forty).await.expect(204);
    assert_eq!(app.db.storage_used(&ana_id).await.unwrap(), 100);
    // A byte more is refused, and nothing is stored.
    assert_storage(upload(&app, &ana, &one, &more).await);
    let missing = app
        .post(
            &format!("/vaults/{one}/blobs/missing"),
            Some(&ana),
            json!({ "hashes": [sha(&more)] }),
        )
        .await
        .expect(200);
    assert_eq!(missing.body["missing"], json!([sha(&more)]));
    // The same blob again is no more bytes (a retried upload), and a push of it stores nothing.
    upload(&app, &ana, &one, &forty).await.expect(204);
    app.push(&ana, &one, json!([put("b.md", &forty, None)]))
        .await
        .expect(201);
    assert_eq!(app.db.storage_used(&ana_id).await.unwrap(), 100);
    // Each vault counts its own blobs: the same content in another of Ana's vaults is more.
    let two = app.vault(&ana, "Two").await;
    assert_storage(upload(&app, &ana, &two, &sixty).await);
    // Another account is not touched by Ana's bytes.
    let sams = app.vault(&sam, "Sam's").await;
    upload(&app, &sam, &sams, &sixty).await.expect(204);
    assert_eq!(app.db.storage_used(&sam_id).await.unwrap(), 60);
    assert_eq!(app.db.storage_used(&ana_id).await.unwrap(), 100);
}

// R-3.8.21: a deleted vault's bytes stop counting, as its place in the vault quota does;
// restoring it, or receiving a transfer, past the storage quota is refused and changes nothing.
pub async fn restores_and_transfers_bring_their_bytes(ctx: Ctx) {
    let app = ctx.app(STORAGE).await;
    let (sam_id, sam) = app.user("sam@example.com").await;
    let sams = app.vault(&sam, "Sam's").await;
    let (ana_id, ana) = app.member(&sam, &sams, "ana@example.com", "editor").await;
    let one = app.vault(&ana, "One").await;
    let two = app.vault(&ana, "Two").await;
    upload(&app, &ana, &one, &content(100, "a"))
        .await
        .expect(204);
    app.delete(&format!("/vaults/{one}"), &ana)
        .await
        .expect(204);
    assert_eq!(app.db.storage_used(&ana_id).await.unwrap(), 0);
    upload(&app, &ana, &two, &content(60, "b"))
        .await
        .expect(204);
    assert_storage(
        app.post(&format!("/vaults/{one}/restore"), Some(&ana), json!({}))
            .await,
    );
    assert_eq!(app.db.storage_used(&ana_id).await.unwrap(), 60);
    // Sam's vault holds 60 bytes: Ana, at 60, may not receive it.
    upload(&app, &sam, &sams, &content(60, "c"))
        .await
        .expect(204);
    app.patch(
        &format!("/vaults/{sams}/members/{ana_id}"),
        &sam,
        json!({ "role": "owner" }),
    )
    .await
    .expect(200);
    let transfer = json!({ "user_id": ana_id.to_string() });
    assert_storage(
        app.post(&format!("/vaults/{sams}/transfer"), Some(&sam), transfer)
            .await,
    );
    let shown = app.get(&format!("/vaults/{sams}"), &sam).await.expect(200);
    assert_eq!(shown.body["vault"]["account_owner_id"], sam_id.to_string());
    assert_eq!(app.db.storage_used(&sam_id).await.unwrap(), 60);
    // Once Ana has room, both go through.
    app.delete(&format!("/vaults/{two}"), &ana)
        .await
        .expect(204);
    app.post(&format!("/vaults/{one}/restore"), Some(&ana), json!({}))
        .await
        .expect(200);
    assert_eq!(app.db.storage_used(&ana_id).await.unwrap(), 100);
}

// R-3.8.21: racing uploads never pass the storage quota together (the sum is taken under the
// account's lock).
pub async fn racing_uploads_never_pass_the_storage_quota(ctx: Ctx) {
    let app = Arc::new(ctx.app(STORAGE).await);
    let (ana_id, ana) = app.user("ana@example.com").await;
    let vault = app.vault(&ana, "One").await;
    let ana = Arc::new(ana);
    let mut tasks = Vec::new();
    for i in 0..6 {
        let (app, ana, vault) = (Arc::clone(&app), Arc::clone(&ana), vault.clone());
        tasks.push(tokio::spawn(async move {
            let r = upload(&app, &ana, &vault, &content(30, &format!("{i}"))).await;
            (r.status, r.code().to_owned())
        }));
    }
    let mut stored = 0;
    for task in tasks {
        match task.await.unwrap() {
            (204, _) => stored += 1,
            (403, code) => assert_eq!(code, "quota_exceeded"),
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(stored, 3);
    assert_eq!(app.db.storage_used(&ana_id).await.unwrap(), 90);
}

// R-3.8.21 with R-3.9.9: a blob counts until GC deletes it for good: in the trash it still
// counts, and one uploaded again after it was trashed is still stored once its trashed copy goes.
pub async fn gc_frees_the_storage_of_what_it_deletes(ctx: Ctx) {
    let app = ctx.app(STORAGE).await;
    let (ana_id, ana) = app.user("ana@example.com").await;
    let vault = app.vault(&ana, "One").await;
    let (orphan, again) = (content(60, "a"), content(30, "b"));
    upload(&app, &ana, &vault, &orphan).await.expect(204);
    upload(&app, &ana, &vault, &again).await.expect(204);
    // Both go to the trash, and still count.
    collect(&app, &vault, 1).await;
    assert_eq!(app.db.storage_used(&ana_id).await.unwrap(), 90);
    assert_storage(upload(&app, &ana, &vault, &content(20, "c")).await);
    // One is uploaded again; the next pass deletes both trashed copies for good, and trashes
    // the new copy, which still counts.
    upload(&app, &ana, &vault, &again).await.expect(204);
    collect(&app, &vault, 2).await;
    assert_eq!(app.db.storage_used(&ana_id).await.unwrap(), 30);
    collect(&app, &vault, 3).await;
    assert_eq!(app.db.storage_used(&ana_id).await.unwrap(), 0);
    upload(&app, &ana, &vault, &content(100, "d"))
        .await
        .expect(204);
}

// R-3.8.21: a vault made before the storage accounting is counted from the store by the next GC
// pass, every version its log wrote once.
pub async fn gc_counts_a_vault_made_before_the_accounting(ctx: Ctx) {
    let app = ctx.app(STORAGE).await;
    let (ana_id, ana) = app.user("ana@example.com").await;
    let vault = app.vault(&ana, "Old").await;
    let (first, second) = (content(10, "a"), content(20, "b"));
    app.write(&ana, &vault, "a.md", &first, None)
        .await
        .expect(201);
    app.write(&ana, &vault, "a.md", &second, Some(&first))
        .await
        .expect(201);
    app.write(&ana, &vault, "copy.md", &first, None)
        .await
        .expect(201);
    // As the migration leaves a vault made before it.
    sqlx::query("DELETE FROM vault_blobs WHERE vault_id = $1")
        .bind(vault.as_str())
        .execute(app.db.pool())
        .await
        .unwrap();
    sqlx::query("INSERT INTO storage_uncounted (vault_id) VALUES ($1)")
        .bind(vault.as_str())
        .execute(app.db.pool())
        .await
        .unwrap();
    assert_eq!(app.db.storage_used(&ana_id).await.unwrap(), 0);
    allmend_server::server::gc_once(&app.state, &allmend_server::config::GcConfig::default()).await;
    assert_eq!(app.db.storage_used(&ana_id).await.unwrap(), 30);
    assert!(!app.db.storage_uncounted(&vault).await.unwrap());
}

// R-3.8.21 with R-3.8.12: a purged vault's bytes go with it.
pub async fn a_purged_vault_takes_its_bytes(ctx: Ctx) {
    let app = ctx.app(STORAGE).await;
    let (_, ana) = app.user("ana@example.com").await;
    let vault = app.vault(&ana, "One").await;
    upload(&app, &ana, &vault, &content(50, "a"))
        .await
        .expect(204);
    app.delete(&format!("/vaults/{vault}"), &ana)
        .await
        .expect(204);
    app.clock.advance(31 * 24 * 60 * 60);
    allmend_server::server::gc_once(&app.state, &allmend_server::config::GcConfig::default()).await;
    let (rows,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM vault_blobs WHERE vault_id = $1")
        .bind(vault.as_str())
        .fetch_one(app.db.pool())
        .await
        .unwrap();
    assert_eq!(rows, 0);
}

// R-3.8.21 with R-3.8.24: an import whose contents would take the owner past the storage quota
// is refused and leaves nothing; one within it counts what it stored.
pub async fn an_import_past_the_storage_quota_is_refused(ctx: Ctx) {
    let source = ctx.app("").await;
    let (_, owner) = source.user("owner@example.com").await;
    let vault = source.vault(&owner, "Src").await;
    for (path, text) in [("a.md", content(40, "a")), ("b.md", content(40, "b"))] {
        source
            .write(&owner, &vault, path, &text, None)
            .await
            .expect(201);
    }
    let archive = source
        .get(&format!("/vaults/{vault}/export"), &owner)
        .await
        .expect(200)
        .text;
    let app = ctx.app(STORAGE).await;
    let (ana_id, ana) = app.user("ana@example.com").await;
    let full = app.vault(&ana, "Full").await;
    upload(&app, &ana, &full, &content(30, "c"))
        .await
        .expect(204);
    let stores = app.store_vault_ids().await;
    assert_storage(import(&app, &ana, &archive).await);
    assert_eq!(app.store_vault_ids().await, stores);
    assert_eq!(app.db.storage_used(&ana_id).await.unwrap(), 30);
    // With room for it, the same archive goes in and counts its 80 bytes.
    app.delete(&format!("/vaults/{full}"), &ana)
        .await
        .expect(204);
    import(&app, &ana, &archive).await.expect(201);
    assert_eq!(app.db.storage_used(&ana_id).await.unwrap(), 80);
}

// R-3.8.13, R-3.8.21: a blob is recorded in the grant's vault alone and checked against that
// vault's owner alone; a token of another account cannot upload into a vault at all, and a grant
// that does not write records nothing.
pub async fn storage_never_crosses_vaults(ctx: Ctx) {
    use allmend_server::authz::{self, Action, Role, Subject};
    let app = ctx.app(STORAGE).await;
    let (alice_id, alice) = app.user("alice@example.com").await;
    let (bob_id, bob) = app.user("bob@example.com").await;
    let a = app.vault(&alice, "A").await;
    let b = app.vault(&bob, "B").await;
    upload(&app, &alice, &a, &content(90, "a"))
        .await
        .expect(204);
    let subject = Subject::User {
        id: bob_id.clone(),
        role: Some(Role::Owner),
    };
    let write = authz::authorize(&subject, &b, Action::Write).unwrap();
    let hash = vault_store::BlobHash::of(b"bob's");
    assert!(
        app.db
            .record_blob(&write, &hash, 50, Some(100))
            .await
            .unwrap()
    );
    assert_eq!(app.db.storage_used(&alice_id).await.unwrap(), 90);
    assert_eq!(app.db.storage_used(&bob_id).await.unwrap(), 50);
    let r = upload(&app, &bob, &a, "into a").await;
    assert_eq!(r.status, 404, "{}", r.body);
    let read = authz::authorize(&subject, &b, Action::Read).unwrap();
    let other = vault_store::BlobHash::of(b"read");
    assert!(app.db.record_blob(&read, &other, 1, None).await.is_err());
    assert_eq!(app.db.storage_used(&bob_id).await.unwrap(), 50);
}

// R-3.8.21, E9: an agent's write through MCP past the storage quota is refused as the quota,
// told to the agent and never logged as an error; nothing is written.
pub async fn an_agent_s_write_past_the_storage_quota_is_the_quota(ctx: Ctx) {
    use vault_core::paths::VaultPath;
    let app = ctx.app(STORAGE).await;
    // A config and a note of 29 bytes in all.
    let (vault, editor, _, agent) = super::mcp::synced(&app, "editor").await;
    let sessions = allmend_server::mcp::Sessions::new(
        app.state.clone(),
        allmend_server::config::McpConfig::default(),
    );
    let entry = sessions.session(&agent, &vault).await.unwrap();
    let refused = tokio::task::spawn_blocking(move || {
        let mut guard = entry.lock().unwrap();
        let actor = vault_core::history::Actor::agent("claude").unwrap();
        guard
            .write_note(
                &VaultPath::new("notes/big.md").unwrap(),
                None,
                &content(90, "# Big\n"),
                &actor,
                vault_core::session::WriteMode::Strict,
            )
            .unwrap_err()
            .to_string()
    })
    .await
    .unwrap();
    assert!(refused.contains("storage quota"), "{refused}");
    let manifest = app
        .get(&format!("/vaults/{vault}/manifest"), &editor)
        .await
        .expect(200);
    assert!(!manifest.text.contains("notes/big.md"), "{}", manifest.text);
}

/// The `vault_blobs` rows of `vault`.
async fn rows(app: &App, vault: &allmend_server::ids::VaultId) -> i64 {
    let (rows,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM vault_blobs WHERE vault_id = $1")
        .bind(vault.as_str())
        .fetch_one(app.db.pool())
        .await
        .unwrap();
    rows
}

/// A write grant on `vault` for its owner `user`.
fn write_grant(
    user: &allmend_server::ids::UserId,
    vault: &allmend_server::ids::VaultId,
) -> allmend_server::authz::Grant {
    use allmend_server::authz::{self, Action, Role, Subject};
    let subject = Subject::User {
        id: user.clone(),
        role: Some(Role::Owner),
    };
    authz::authorize(&subject, vault, Action::Write).unwrap()
}

/// Whether `r` refused the storage quota.
fn is_storage_refusal<T>(r: &Result<T, allmend_server::db::StoreError>) -> bool {
    matches!(
        r,
        Err(allmend_server::db::StoreError::QuotaExceeded {
            quota: allmend_server::db::Quota::StoragePerAccount,
            ..
        })
    )
}

// R-3.8.21: regression, an upload locked the owner's account but not the vault, so on Postgres
// an upload racing a transfer counted towards the account the vault left and the receiver ended
// past its quota. The upload now waits for the transfer and counts towards the new owner.
pub async fn an_upload_racing_a_transfer_counts_towards_the_receiver(ctx: Ctx) {
    let app = Arc::new(ctx.app(STORAGE).await);
    let (alice_id, alice) = app.user("alice@example.com").await;
    let vault = app.vault(&alice, "Shared").await;
    let (bob_id, bob) = app
        .member(&alice, &vault, "bob@example.com", "editor")
        .await;
    app.patch(
        &format!("/vaults/{vault}/members/{bob_id}"),
        &alice,
        json!({ "role": "owner" }),
    )
    .await
    .expect(200);
    let bobs = app.vault(&bob, "Bob's").await;
    upload(&app, &bob, &bobs, &content(90, "a"))
        .await
        .expect(204);
    // The transfer, as transfer_vault does it: the vault's lock first, then the new owner.
    let mut transfer = app.db.pool().begin().await.unwrap();
    sqlx::query("UPDATE vaults SET updated_at = updated_at WHERE id = $1")
        .bind(vault.as_str())
        .execute(&mut *transfer)
        .await
        .unwrap();
    let grant = write_grant(&alice_id, &vault);
    let hash = vault_store::BlobHash::of(b"fifty");
    let racing = {
        let app = Arc::clone(&app);
        tokio::spawn(async move { app.db.record_blob(&grant, &hash, 50, Some(100)).await })
    };
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(
        !racing.is_finished(),
        "the upload must wait for the transfer"
    );
    sqlx::query("UPDATE vaults SET owner_id = $1 WHERE id = $2")
        .bind(bob_id.as_str())
        .bind(vault.as_str())
        .execute(&mut *transfer)
        .await
        .unwrap();
    transfer.commit().await.unwrap();
    let recorded = racing.await.unwrap();
    assert!(is_storage_refusal(&recorded), "{recorded:?}");
    assert_eq!(app.db.storage_used(&bob_id).await.unwrap(), 90);
    assert_eq!(app.db.storage_used(&alice_id).await.unwrap(), 0);
    assert_eq!(rows(&app, &vault).await, 0);
}

// R-3.8.21: a grant obtained before its vault was deleted records nothing afterwards, with a
// quota or without, so a blob never counts again when the vault is restored.
pub async fn a_deleted_vault_records_no_blob(ctx: Ctx) {
    let app = ctx.app(STORAGE).await;
    let (ana_id, ana) = app.user("ana@example.com").await;
    let vault = app.vault(&ana, "Gone").await;
    upload(&app, &ana, &vault, &content(10, "a"))
        .await
        .expect(204);
    let grant = write_grant(&ana_id, &vault);
    app.delete(&format!("/vaults/{vault}"), &ana)
        .await
        .expect(204);
    let hash = vault_store::BlobHash::of(b"late");
    for limit in [None, Some(100)] {
        let r = app.db.record_blob(&grant, &hash, 5, limit).await;
        assert!(
            matches!(r, Err(allmend_server::db::StoreError::NotFound)),
            "{limit:?}: {r:?}"
        );
    }
    assert_eq!(rows(&app, &vault).await, 1);
    app.post(&format!("/vaults/{vault}/restore"), Some(&ana), json!({}))
        .await
        .expect(200);
    assert_eq!(app.db.storage_used(&ana_id).await.unwrap(), 10);
}

// R-3.8.21: content uploaded under another content's hash is refused before its size is
// recorded, so it counts nothing.
pub async fn a_blob_with_the_wrong_hash_counts_nothing(ctx: Ctx) {
    let app = ctx.app(STORAGE).await;
    let (ana_id, ana) = app.user("ana@example.com").await;
    let vault = app.vault(&ana, "One").await;
    let (claimed, sent) = (content(10, "a"), content(10, "b"));
    app.send_with(
        "PUT",
        &format!("/vaults/{vault}/blobs/{}", sha(&claimed)),
        Some(&ana),
        Some(&sent),
        &[("Content-Type", "application/octet-stream")],
    )
    .await
    .expect_err(422, "blob_hash_mismatch");
    assert_eq!(app.db.storage_used(&ana_id).await.unwrap(), 0);
    assert_eq!(rows(&app, &vault).await, 0);
}

// R-3.8.21 with R-3.8.24: an import checks the quota again as it records the vault, under the
// account's lock: bytes the owner stored after the import's first check, or another import's,
// refuse it there, and it leaves no vault and no rows, its import row left for GC.
pub async fn an_import_is_checked_again_as_it_is_recorded(ctx: Ctx) {
    let app = ctx.app(STORAGE).await;
    let (ana_id, ana) = app.user("ana@example.com").await;
    let full = app.vault(&ana, "Full").await;
    upload(&app, &ana, &full, &content(30, "a"))
        .await
        .expect(204);
    let handle = allmend_server::handle::Handle::from_email(
        &allmend_server::email::Email::parse("ana@example.com").unwrap(),
    );
    let quotas = allmend_server::config::HostedConfig {
        storage_per_account: Some(100),
        ..allmend_server::config::HostedConfig::default()
    };
    let blobs = |tag: &str, bytes: u64| vec![(vault_store::BlobHash::of(tag.as_bytes()), bytes)];
    let now = app.clock.now();
    let finish = |id: allmend_server::ids::VaultId, blobs: Vec<(vault_store::BlobHash, u64)>| {
        let (app, handle) = (&app, &handle);
        let ana_id = ana_id.clone();
        async move {
            app.db.begin_import(&id, now).await.unwrap();
            app.db
                .finish_import(&id, &ana_id, "Imported", handle, &blobs, quotas, now)
                .await
        }
    };
    let refused = |id: &allmend_server::ids::VaultId| {
        let (app, id) = (&app, id.clone());
        async move {
            assert!(!app.db.vault_recorded(&id).await.unwrap());
            assert_eq!(rows(app, &id).await, 0);
            assert!(app.db.stale_imports(i64::MAX).await.unwrap().contains(&id));
        }
    };
    // 30 stored and 80 imported pass the quota.
    let past = allmend_server::ids::VaultId::random();
    let r = finish(past.clone(), blobs("past", 80)).await;
    assert!(is_storage_refusal(&r), "{r:?}");
    refused(&past).await;
    // Two imports of 40 each fit alone, not together.
    let first = allmend_server::ids::VaultId::random();
    assert!(
        finish(first.clone(), blobs("one", 40))
            .await
            .unwrap()
            .is_some()
    );
    let second = allmend_server::ids::VaultId::random();
    let r = finish(second.clone(), blobs("two", 40)).await;
    assert!(is_storage_refusal(&r), "{r:?}");
    refused(&second).await;
    assert_eq!(app.db.storage_used(&ana_id).await.unwrap(), 70);
}

/// Runs `sql` (a table renamed away and back: the account database failing on it alone).
async fn rename(app: &App, sql: &'static str) {
    sqlx::query(sql).execute(app.db.pool()).await.unwrap();
}

// R-3.8.21 with R-3.9.9: regression, a GC pass whose account database failed after it deleted
// blobs for good left their sizes counting for ever, as nothing counted the vault again. The
// vault is now marked before anything is deleted, and the next pass counts it from the store.
pub async fn a_gc_pass_stopped_part_way_is_counted_again(ctx: Ctx) {
    let app = ctx.app(STORAGE).await;
    let (ana_id, ana) = app.user("ana@example.com").await;
    let vault = app.vault(&ana, "One").await;
    upload(&app, &ana, &vault, &content(60, "a"))
        .await
        .expect(204);
    collect(&app, &vault, 1).await;
    assert_eq!(app.db.storage_used(&ana_id).await.unwrap(), 60);
    // The next pass deletes the trashed blob for good, then cannot take out its row.
    rename(&app, "ALTER TABLE vault_blobs RENAME TO vault_blobs_away").await;
    let later = jiff::Timestamp::now() + jiff::SignedDuration::from_hours(2);
    let r = app
        .state
        .sync()
        .gc_vault(&vault, crate::support::keep_nothing(), later)
        .await;
    assert!(
        matches!(r, Err(allmend_server::sync::GcError::Db(_))),
        "{r:?}"
    );
    rename(&app, "ALTER TABLE vault_blobs_away RENAME TO vault_blobs").await;
    assert_eq!(app.db.storage_used(&ana_id).await.unwrap(), 60);
    assert!(app.db.storage_uncounted(&vault).await.unwrap());
    // The next pass counts the vault from the store, and its bytes are free again.
    collect(&app, &vault, 3).await;
    assert_eq!(app.db.storage_used(&ana_id).await.unwrap(), 0);
    assert!(!app.db.storage_uncounted(&vault).await.unwrap());
    upload(&app, &ana, &vault, &content(100, "b"))
        .await
        .expect(204);
}

// R-3.9.9, E9: regression, the account database going away after a GC pass listed its vaults
// logged an error for every vault left and never stopped the pass. It is now logged once, and
// the pass stops after three vaults in a row failed on it.
pub async fn a_database_outage_during_gc_is_logged_once(ctx: Ctx) {
    use crate::support::logs;
    let app = ctx.app("").await;
    let (_, token) = app.user("me@example.com").await;
    let mut vaults = Vec::new();
    for name in ["A", "B", "C", "D", "E"] {
        vaults.push(app.vault(&token, name).await.as_str().to_owned());
    }
    // The vaults are listed; every vault's GC then fails on the database.
    rename(
        &app,
        "ALTER TABLE storage_uncounted RENAME TO storage_uncounted_away",
    )
    .await;
    allmend_server::server::gc_once(&app.state, &allmend_server::config::GcConfig::default()).await;
    rename(
        &app,
        "ALTER TABLE storage_uncounted_away RENAME TO storage_uncounted",
    )
    .await;
    let mine = |c: &logs::Captured| vaults.iter().any(|id| c.text.contains(id.as_str()));
    let errors = logs::take_where(mine);
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert!(errors[0].text.contains("pass stopped"), "{errors:#?}");
    allmend_server::server::gc_once(&app.state, &allmend_server::config::GcConfig::default()).await;
    assert_eq!(logs::take_where(mine).len(), 0);
}
