// SPDX-License-Identifier: AGPL-3.0-or-later
//! Moving a vault between servers with its history (R-3.8.24; docs/proposals/app-sync.md §3.16,
//! §Q21 (a)), and the operator's Server page (R-3.8.23), against the real database and store.

use std::process::Command;

use allmend_server::config::Config;
use allmend_server::ids::VaultId;
use serde_json::{Value, json};

use crate::support::{App, Ctx, config_text, launch, put, sha};

const BIN: &str = env!("CARGO_BIN_EXE_allmend-server");

/// A vault "Src" of owner@example.com, with a file `<name>.md` holding `<name>\n` for each name,
/// one revision each; the owner's token and the vault.
async fn source(app: &App, names: &[&str]) -> (String, VaultId) {
    let (_, owner) = app.user("owner@example.com").await;
    let vault = app.vault(&owner, "Src").await;
    for name in names {
        app.write(
            &owner,
            &vault,
            &format!("{name}.md"),
            &format!("{name}\n"),
            None,
        )
        .await
        .expect(201);
    }
    (owner, vault)
}

/// One GC pass with the default settings.
async fn gc(app: &App) {
    allmend_server::server::gc_once(&app.state, &allmend_server::config::GcConfig::default()).await;
}

/// The vault's history archive, exported over HTTP.
async fn export(app: &App, token: &str, vault: &VaultId) -> String {
    let r = app
        .get(&format!("/vaults/{vault}/export"), token)
        .await
        .expect(200);
    assert_eq!(r.header("content-type"), Some("application/x-ndjson"));
    assert!(
        r.header("content-disposition")
            .is_some_and(|d| d.starts_with("attachment;")),
        "{:?}",
        r.headers
    );
    r.text
}

/// Imports an archive over HTTP.
async fn import(app: &App, token: &str, archive: &str, name: Option<&str>) -> crate::support::Resp {
    let path = name.map_or_else(
        || "/vaults/import".to_owned(),
        |n| format!("/vaults/import?name={n}"),
    );
    app.send_with(
        "POST",
        &path,
        Some(token),
        Some(archive),
        &[("Content-Type", "application/x-ndjson")],
    )
    .await
}

fn vault_of(r: &crate::support::Resp) -> VaultId {
    VaultId::parse(r.body["vault"]["id"].as_str().unwrap()).unwrap()
}

/// Every change of a vault (rev, actor, device, timestamp, ops, client change id).
async fn history(app: &App, token: &str, vault: &VaultId) -> Vec<Value> {
    let r = app
        .get(
            &format!("/vaults/{vault}/changes?since=0&limit=1000"),
            token,
        )
        .await
        .expect(200);
    r.body["changes"].as_array().unwrap().clone()
}

async fn files(app: &App, token: &str, vault: &VaultId) -> Value {
    app.get(&format!("/vaults/{vault}/manifest"), token)
        .await
        .expect(200)
        .body["files"]
        .clone()
}

/// The archive's lines as JSON.
fn lines(archive: &str) -> Vec<Value> {
    archive
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

async fn sound(app: &App, vault: &VaultId) {
    let now = jiff::Timestamp::from_second(app.clock.now()).unwrap();
    let report = app
        .state
        .sync()
        .verify(vault, now, jiff::SignedDuration::from_hours(24 * 30))
        .await
        .unwrap();
    assert!(report.problems.is_empty(), "{:?}", report.problems);
}

// R-3.8.24: a vault exported from one server and imported into another keeps its files and
// every change: who made it (people and devices the new server doesn't know stay as they were,
// agents by name), when, and what it did; a new device of the new server pulls it all.
pub async fn a_vault_moves_to_another_server_with_its_history(ctx: Ctx) {
    let a = ctx.app("").await;
    let (owner, vault, editor, _viewer) = a.team().await;
    a.write(&owner, &vault, "Inbox.md", "- [ ] one\n", None)
        .await
        .expect(201);
    a.write(&editor, &vault, "notes/Plan.md", "# Plan\n", None)
        .await
        .expect(201);
    a.write(
        &owner,
        &vault,
        "Inbox.md",
        "- [x] one\n",
        Some("- [ ] one\n"),
    )
    .await
    .expect(201);
    let agent = a.agent_token(&owner, "scout", "editor", &[&vault]).await;
    let agent = agent.body["token"].as_str().unwrap().to_owned();
    a.write(&agent, &vault, "agent.md", "by an agent\n", None)
        .await
        .expect(201);
    let delete = json!([{ "op": "delete", "path": "notes/Plan.md", "base_hash": sha("# Plan\n") }]);
    a.push(&editor, &vault, delete).await.expect(201);

    let archive = export(&a, &owner, &vault).await;
    let parsed = lines(&archive);
    assert_eq!(parsed[0]["kind"], "header");
    assert_eq!(parsed[0]["format"], 1);
    assert_eq!(parsed[0]["name"], "Team");
    assert_eq!(parsed[0]["head"], 5);
    assert_eq!(parsed[0]["source"], "http://localhost");
    assert_eq!(parsed.iter().filter(|l| l["kind"] == "blob").count(), 4);
    assert_eq!(parsed.iter().filter(|l| l["kind"] == "change").count(), 5);

    let b = ctx.app("").await;
    let (_, mine) = b.user("owner@example.com").await;
    let r = import(&b, &mine, &archive, None).await.expect(201);
    assert_eq!(r.body["head"], 5);
    assert_eq!(r.body["squashed"], 0);
    assert_eq!(r.body["vault"]["name"], "Team");
    assert_eq!(r.body["vault"]["role"], "owner");
    let moved = vault_of(&r);
    assert_eq!(
        files(&b, &mine, &moved).await,
        files(&a, &owner, &vault).await
    );
    // Every change as it was: none of these ids is a person or device of the new server.
    assert_eq!(
        history(&b, &mine, &moved).await,
        history(&a, &owner, &vault).await
    );
    let inbox = b
        .get(
            &format!("/vaults/{moved}/blobs/{}", sha("- [x] one\n")),
            &mine,
        )
        .await
        .expect(200);
    assert_eq!(inbox.text, "- [x] one\n");
    // The moved vault is a vault like any other: listed, sound, and it takes the next push.
    let listed = b.get("/vaults", &mine).await.expect(200);
    assert_eq!(listed.body["vaults"][0]["id"], moved.to_string());
    sound(&b, &moved).await;
    b.write(&mine, &moved, "after.md", "after the move\n", None)
        .await
        .expect(201);
    assert_eq!(
        b.get(&format!("/vaults/{moved}/head"), &mine).await.body["rev"],
        6
    );
    // Named on import.
    let r = import(&b, &mine, &archive, Some("Renamed"))
        .await
        .expect(201);
    assert_eq!(r.body["vault"]["name"], "Renamed");
}

// R-3.8.24, R-3.6.177, R-3.9.14: a live session's change moves with its co-authors and its
// session, each co-author named as the actors are: as it was on another server, and on this one
// another person's id marked moved while the importer stays themself, a person named only as a
// co-author included.
pub async fn a_session_s_coauthors_and_session_move_with_the_vault(ctx: Ctx) {
    let a = ctx.app("").await;
    let (owner, vault, editor, _viewer) = a.team().await;
    let id_of = async |token: &str| -> String {
        a.get("/me", token).await.expect(200).body["user"]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let (own, ed) = (id_of(&owner).await, id_of(&editor).await);
    let hash = a.upload(&editor, &vault, "live\n").await;
    let body = json!({
        "ops": [{ "op": "put", "path": "live.md", "hash": hash }],
        "coauthors": [format!("user:{own}")],
        "session": "s-1",
    });
    a.post(&format!("/vaults/{vault}/changes"), Some(&editor), body)
        .await
        .expect(201);
    let archive = export(&a, &owner, &vault).await;
    let session_change = |changes: Vec<Value>| -> Value {
        changes
            .into_iter()
            .find(|c| c.get("session").is_some())
            .unwrap()
    };
    // Another server knows neither person: both stay as they were.
    let b = ctx.app("").await;
    let (_, mine) = b.user("owner@example.com").await;
    let moved = vault_of(&import(&b, &mine, &archive, None).await.expect(201));
    let there = session_change(history(&b, &mine, &moved).await);
    assert_eq!(there["actor"], format!("user:{ed}"));
    assert_eq!(there["coauthors"], json!([format!("user:{own}")]));
    assert_eq!(there["session"], "s-1");
    // Back on this server, imported by the owner: the editor is marked moved, the owner is themself.
    let back = vault_of(&import(&a, &owner, &archive, None).await.expect(201));
    let here = session_change(history(&a, &owner, &back).await);
    assert_eq!(here["actor"], format!("user:moved-{ed}"));
    assert_eq!(here["coauthors"], json!([format!("user:{own}")]));
    assert_eq!(here["session"], "s-1");
    // Imported by the editor: they are themself, and the owner, a person of this server named
    // only as a co-author, is marked moved too.
    let theirs = vault_of(&import(&a, &editor, &archive, None).await.expect(201));
    let here = session_change(history(&a, &editor, &theirs).await);
    assert_eq!(here["actor"], format!("user:{ed}"));
    assert_eq!(here["coauthors"], json!([format!("user:moved-{own}")]));
    assert_eq!(here["session"], "s-1");
}

// R-3.8.24: moving a vault back keeps the importer's own changes as theirs, and never names
// another person or device of the server it comes back to: their ids are marked moved.
pub async fn moving_back_never_names_someone_else_of_this_server(ctx: Ctx) {
    let a = ctx.app("").await;
    let (o_id, owner) = a.user("o@example.com").await;
    let vault = a.vault(&owner, "Round").await;
    let (e_id, editor) = a.member(&owner, &vault, "e@example.com", "editor").await;
    a.write(&owner, &vault, "a.md", "by o\n", None)
        .await
        .expect(201);
    a.write(&editor, &vault, "b.md", "by e\n", None)
        .await
        .expect(201);
    let before = history(&a, &owner, &vault).await;
    let e_device = before[1]["device"].as_str().unwrap().to_owned();
    let o_device = before[0]["device"].as_str().unwrap().to_owned();

    let b = ctx.app("").await;
    let (b_id, there) = b.user("o@example.net").await;
    let r = import(&b, &there, &export(&a, &owner, &vault).await, None)
        .await
        .expect(201);
    let away = vault_of(&r);
    b.write(&there, &away, "c.md", "by b\n", None)
        .await
        .expect(201);
    // The editor's device is revoked meanwhile: still a device of this server, still marked
    // (device_owner takes revoked tokens too).
    a.delete(&format!("/me/devices/{e_device}"), &editor)
        .await
        .expect(204);

    let r = import(&a, &owner, &export(&b, &there, &away).await, Some("Back"))
        .await
        .expect(201);
    let back = vault_of(&r);
    let changes = history(&a, &owner, &back).await;
    assert_eq!(changes.len(), 3);
    assert_eq!(changes[0]["actor"], format!("user:{o_id}"));
    assert_eq!(changes[0]["device"], o_device.as_str());
    assert_eq!(changes[1]["actor"], format!("user:moved-{e_id}"));
    assert_eq!(changes[1]["device"], format!("moved-{e_device}"));
    assert_eq!(changes[2]["actor"], format!("user:{b_id}"));
    assert_eq!(
        files(&a, &owner, &back).await,
        files(&b, &there, &away).await
    );
    sound(&a, &back).await;
}

// R-3.8.24: versions GC removed at the source fold the history before them into opening
// revisions by the importer; an archive without a file's current content is refused, and
// leaves nothing behind.
pub async fn lost_versions_are_folded_and_a_lost_current_file_is_refused(ctx: Ctx) {
    let a = ctx.app("").await;
    let (_, owner) = a.user("owner@example.com").await;
    let vault = a.vault(&owner, "Old").await;
    a.write(&owner, &vault, "a.md", "v1\n", None)
        .await
        .expect(201);
    a.write(&owner, &vault, "a.md", "v2\n", Some("v1\n"))
        .await
        .expect(201);
    a.write(&owner, &vault, "b.md", "b\n", None)
        .await
        .expect(201);
    let old = history(&a, &owner, &vault).await;
    // GC removed v1 (R-3.9.9), as it does once its change is past the retention window.
    let (raw, key) = a.raw_object(&vault, &format!("blobs/{}", sha("v1\n")));
    object_store::ObjectStoreExt::delete(&raw, &key)
        .await
        .unwrap();
    let archive = export(&a, &owner, &vault).await;
    assert_eq!(
        lines(&archive)
            .iter()
            .filter(|l| l["kind"] == "blob")
            .count(),
        2
    );

    let b = ctx.app("").await;
    let (me, mine) = b.user("owner@example.com").await;
    let r = import(&b, &mine, &archive, None).await.expect(201);
    assert_eq!(r.body["squashed"], 2);
    assert_eq!(r.body["head"], 2);
    let moved = vault_of(&r);
    let changes = history(&b, &mine, &moved).await;
    // The opening revision is the importer's, at the folded revision's time, putting a.md as
    // it was then; revision 3 follows as it was.
    assert_eq!(changes[0]["actor"], format!("user:{me}"));
    assert_eq!(changes[0]["timestamp"], old[1]["timestamp"]);
    assert_eq!(changes[0]["ops"], json!([put("a.md", "v2\n", None)]));
    assert_eq!(changes[1]["ops"], old[2]["ops"]);
    assert_eq!(changes[1]["actor"], old[2]["actor"]);
    assert_eq!(
        files(&b, &mine, &moved).await,
        files(&a, &owner, &vault).await
    );
    sound(&b, &moved).await;

    // Without b.md's current content the move would lose it: refused, nothing made.
    let stores = b.store_vault_ids().await;
    let (raw, key) = a.raw_object(&vault, &format!("blobs/{}", sha("b\n")));
    object_store::ObjectStoreExt::delete(&raw, &key)
        .await
        .unwrap();
    let r = import(&b, &mine, &export(&a, &owner, &vault).await, None)
        .await
        .expect_err(422, "archive_incomplete");
    assert_eq!(r.body["paths"], json!(["b.md"]));
    assert_eq!(b.store_vault_ids().await, stores);
    assert_eq!(
        b.get("/vaults", &mine).await.body["vaults"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

// R-3.8.24: an archive that is cut short, tampered with or not an archive is refused, naming
// the line where it can, and leaves no vault in the store or the account database.
pub async fn a_broken_archive_is_refused_and_leaves_nothing(ctx: Ctx) {
    let a = ctx.app("").await;
    let (owner, vault) = source(&a, &["a", "b"]).await;
    let archive = export(&a, &owner, &vault).await;
    let all: Vec<&str> = archive.lines().collect();

    let b = ctx.app("").await;
    let (_, mine) = b.user("owner@example.com").await;
    let stores = b.store_vault_ids().await;
    let cut = all[..all.len() - 1].join("\n");
    let r = import(&b, &mine, &cut, None)
        .await
        .expect_err(422, "invalid_archive");
    assert!(
        r.body["detail"].as_str().unwrap().contains("cut short"),
        "{}",
        r.body
    );
    let headless = all[1..].join("\n");
    let r = import(&b, &mine, &headless, None)
        .await
        .expect_err(422, "invalid_archive");
    assert_eq!(r.body["line"], 1);
    // A content swapped for other bytes under the same hash.
    let mut tampered: Vec<String> = all.iter().map(|l| (*l).to_owned()).collect();
    let mut blob: Value = serde_json::from_str(&tampered[1]).unwrap();
    blob["content"] = json!("dGFtcGVyZWQK");
    tampered[1] = blob.to_string();
    let r = import(&b, &mine, &tampered.join("\n"), None)
        .await
        .expect_err(422, "invalid_archive");
    assert_eq!(r.body["line"], 2);
    // A change whose base isn't the file before it, as a push would refuse it.
    let mut stale: Vec<Value> = all
        .iter()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let last = stale.len() - 1;
    stale[last]["ops"][0]["base_hash"] = json!(sha("nothing"));
    let stale: Vec<String> = stale.iter().map(Value::to_string).collect();
    import(&b, &mine, &stale.join("\n"), None)
        .await
        .expect_err(422, "invalid_archive");
    // A change naming co-authors no push could state (R-3.6.177): an agent from no device (a
    // device's change may name the agent whose text it merged since the product owner's answer
    // of 2026-12-25, R-3.9.14), people without a session.
    for (coauthors, session) in [
        (json!(["agent:claude"]), json!("s-1")),
        (json!(["user:someone"]), Value::Null),
    ] {
        let mut odd: Vec<Value> = all
            .iter()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        let last = odd.len() - 1;
        odd[last]["coauthors"] = coauthors;
        odd[last]["session"] = session;
        odd[last]["device"] = Value::Null;
        let odd: Vec<String> = odd.iter().map(Value::to_string).collect();
        let r = import(&b, &mine, &odd.join("\n"), None)
            .await
            .expect_err(422, "invalid_archive");
        assert_eq!(r.body["line"], json!(last + 1), "{}", r.body);
    }
    import(&b, &mine, "not json\n", None)
        .await
        .expect_err(422, "invalid_archive");
    import(&b, &mine, "", None)
        .await
        .expect_err(422, "invalid_archive");
    assert_eq!(b.store_vault_ids().await, stores);
    assert_eq!(b.get("/vaults", &mine).await.body["vaults"], json!([]));
}

// R-3.8.24, R-3.8.21, R-2.7: any member who reads a vault exports it, nobody else; an import
// is a person's (never an agent token's) and counts against the account's vault quota.
pub async fn export_and_import_are_people_s_within_their_rights(ctx: Ctx) {
    let a = ctx.app("[hosted]\nvaults_per_account = 2").await;
    let (owner, vault, _editor, viewer) = a.team().await;
    a.write(&owner, &vault, "a.md", "a\n", None)
        .await
        .expect(201);
    let (_, stranger) = a.user("stranger@example.com").await;
    a.get(&format!("/vaults/{vault}/export"), &stranger)
        .await
        .expect_err(404, "not_found");
    let archive = export(&a, &viewer, &vault).await;
    let agent = a.agent_token(&owner, "scout", "editor", &[&vault]).await;
    let agent = agent.body["token"].as_str().unwrap().to_owned();
    a.get(&format!("/vaults/{vault}/export"), &agent)
        .await
        .expect_err(403, "user_token_required");
    import(&a, &agent, &archive, None)
        .await
        .expect_err(403, "user_token_required");
    // The owner has "Team"; one more fits, the third is refused before the store is touched.
    import(&a, &owner, &archive, Some("Copy")).await.expect(201);
    let stores = a.store_vault_ids().await;
    let r = import(&a, &owner, &archive, Some("Third"))
        .await
        .expect_err(403, "quota_exceeded");
    assert_eq!(r.body["quota"], "vaults_per_account");
    assert_eq!(a.store_vault_ids().await, stores);
    // A name is checked as any vault name.
    import(&a, &viewer, &archive, Some("%20"))
        .await
        .expect_err(422, "validation_failed");
}

// R-3.8.23: the operator is the server's first account; only they list the accounts.
pub async fn the_operator_lists_the_accounts(ctx: Ctx) {
    let a = ctx.app("").await;
    let (op_id, operator) = a.user("op@example.com").await;
    a.clock.advance(5);
    let (_, member) = a.user("member@example.com").await;
    a.vault(&member, "Mine").await;
    let me = a.get("/me", &operator).await.expect(200);
    assert_eq!(me.body["operator"], true);
    let me = a.get("/me", &member).await.expect(200);
    assert_eq!(me.body["operator"], false);
    a.get("/server/accounts", &member)
        .await
        .expect_err(404, "not_found");
    let r = a.get("/server/accounts", &operator).await.expect(200);
    let accounts = r.body["accounts"].as_array().unwrap();
    assert_eq!(accounts.len(), 2);
    assert_eq!(accounts[0]["id"], op_id.to_string());
    assert_eq!(accounts[0]["email"], "op@example.com");
    assert_eq!(accounts[0]["operator"], true);
    assert_eq!(accounts[1]["operator"], false);
    assert_eq!(accounts[0]["vaults_owned"], 0);
    assert_eq!(accounts[0]["devices"], 1);
    assert_eq!(accounts[1]["email"], "member@example.com");
    assert_eq!(accounts[1]["vaults_owned"], 1);
    assert!(accounts[1].get("password_hash").is_none());
}

// R-3.8.24: `allmend-server export` writes the files and the archive to a folder, and
// `allmend-server import` makes a vault of it for an account, on another server.
pub async fn the_command_line_exports_a_folder_and_imports_it(ctx: Ctx) {
    let start = |extra: &'static str| {
        let ctx = ctx.clone();
        async move {
            let (db, accounts, keep) = ctx.fresh_db().await;
            let text = config_text(&accounts, &ctx.vaults_toml(None), extra);
            let config = Config::parse(&text).unwrap();
            let meter = opentelemetry::global::meter("allmend-server");
            (launch(&config, db, &meter, &ctx.prefix, keep).await, text)
        }
    };
    let (a, a_text) = start("").await;
    let (_, owner) = a.user("owner@example.com").await;
    let vault = a.vault(&owner, "Cli").await;
    a.write(&owner, &vault, "notes/a.md", "a\n", None)
        .await
        .expect(201);
    a.write(&owner, &vault, "b.md", "b\n", None)
        .await
        .expect(201);
    let dir = tempfile::tempdir().unwrap();
    let a_config = dir.path().join("a.toml");
    std::fs::write(&a_config, &a_text).unwrap();
    let out_dir = dir.path().join("export");
    let out = Command::new(BIN)
        .env_remove("RUST_LOG")
        .arg("--config")
        .arg(&a_config)
        .args(["export", vault.as_str()])
        .arg(&out_dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(out_dir.join("vault/notes/a.md")).unwrap(),
        "a\n"
    );
    assert_eq!(
        std::fs::read_to_string(out_dir.join("vault/b.md")).unwrap(),
        "b\n"
    );
    let archive = std::fs::read_to_string(out_dir.join("history.jsonl")).unwrap();
    // The same archive as over HTTP, but for when it was made.
    let mut cli = lines(&archive);
    let mut http = lines(&export(&a, &owner, &vault).await);
    for header in [&mut cli[0], &mut http[0]] {
        header.as_object_mut().unwrap().remove("exported_at");
    }
    assert_eq!(cli, http);
    // Exporting into a folder that holds something is refused.
    let again = Command::new(BIN)
        .env_remove("RUST_LOG")
        .arg("--config")
        .arg(&a_config)
        .args(["export", vault.as_str()])
        .arg(&out_dir)
        .output()
        .unwrap();
    assert!(!again.status.success());

    let (b, b_text) = start("").await;
    let (_, mine) = b.user("me@example.net").await;
    let b_config = dir.path().join("b.toml");
    std::fs::write(&b_config, &b_text).unwrap();
    let out = Command::new(BIN)
        .env_remove("RUST_LOG")
        .arg("--config")
        .arg(&b_config)
        .arg("import")
        .arg(out_dir.join("history.jsonl"))
        .args(["--owner", "me@example.net", "--name", "From the CLI"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    let moved = stdout
        .lines()
        .find_map(|l| VaultId::parse(l.trim()))
        .unwrap_or_else(|| panic!("no vault id printed: {stdout}"));
    let listed = b.get("/vaults", &mine).await.expect(200);
    assert_eq!(listed.body["vaults"][0]["name"], "From the CLI");
    assert_eq!(
        files(&b, &mine, &moved).await,
        files(&a, &owner, &vault).await
    );
    assert_eq!(
        history(&b, &mine, &moved).await,
        history(&a, &owner, &vault).await
    );
}

/// An import's body fed by the test, chunk by chunk, as a client that sends part of it and then
/// waits (or goes away).
fn fed_body() -> (
    tokio::sync::mpsc::UnboundedSender<axum::body::Bytes>,
    impl futures_util::Stream<Item = Result<axum::body::Bytes, std::io::Error>> + Send + 'static,
) {
    let (tx, body, _) = counted_body();
    (tx, body)
}

/// A [`fed_body`] that also counts how often the import asked it for a chunk. It asks for the
/// next one only once it has taken the last one in (stored it and marked its progress), so a
/// count of `n + 1` means the first `n` chunks are taken and the import waits for more.
fn counted_body() -> (
    tokio::sync::mpsc::UnboundedSender<axum::body::Bytes>,
    impl futures_util::Stream<Item = Result<axum::body::Bytes, std::io::Error>> + Send + 'static,
    std::sync::Arc<std::sync::atomic::AtomicUsize>,
) {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<axum::body::Bytes>();
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = asked.clone();
    let body = futures_util::stream::unfold(rx, move |mut rx| {
        counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        async move { rx.recv().await.map(|chunk| (Ok(chunk), rx)) }
    });
    (tx, body, asked)
}

/// Waits until the import fed by a [`counted_body`] has taken `n` chunks and waits for more.
/// A case that moves the clock must wait for this, or the import could mark its progress at
/// the time moved to, after the move (seen in the gate on 2026-12-25: GC then found it fresh).
async fn taken(asked: &std::sync::atomic::AtomicUsize, n: usize) {
    for _ in 0..400 {
        if asked.load(std::sync::atomic::Ordering::SeqCst) > n {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("the import never took {n} chunks");
}

/// Starts an import of `who`'s straight through `moving::import`, in a task of its own.
fn start_import<S>(
    app: &App,
    who: &allmend_server::ids::UserId,
    body: S,
) -> tokio::task::JoinHandle<
    Result<allmend_server::moving::Imported, allmend_server::moving::ImportError>,
>
where
    S: futures_util::Stream<Item = Result<axum::body::Bytes, std::io::Error>> + Send + 'static,
{
    let state = app.state.clone();
    let clock = app.clock.clone();
    let who = allmend_server::moving::Importer {
        user: who.clone(),
        handle: allmend_server::handle::Handle::from_email(
            &allmend_server::email::Email::parse("owner@example.com").unwrap(),
        ),
        device: None,
    };
    let limits = allmend_server::moving::Limits {
        max_blob_bytes: 1024 * 1024,
        snapshot_every: 100,
        max_history_bytes: 1024 * 1024,
        quotas: allmend_server::config::HostedConfig::default(),
    };
    tokio::spawn(async move {
        allmend_server::moving::import(
            state.database(),
            state.sync().store(),
            &who,
            None,
            body,
            limits,
            &clock,
        )
        .await
    })
}

/// Waits until the store holds `n` vaults.
async fn store_vaults_reach(app: &App, n: usize) {
    for _ in 0..200 {
        if app.store_vault_ids().await.len() == n {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("the store never held {n} vaults");
}

// R-3.8.24, R-3.9.1: an import stopped part-way (its future dropped: a restart, a request gone)
// leaves its store vault only until GC finds its import untouched for an hour; a finished
// import's vault is never taken, and an import that comes back to life after GC took it stops.
pub async fn an_import_stopped_part_way_is_removed_by_gc(ctx: Ctx) {
    let a = ctx.app("").await;
    let (owner, vault) = source(&a, &["a"]).await;
    let archive = export(&a, &owner, &vault).await;
    let all: Vec<&str> = archive.lines().collect();
    // Header and blob first; the change line held back.
    let opening = format!("{}\n{}\n", all[0], all[1]);
    let (me, mine) = a.user("me@example.com").await;
    import(&a, &mine, &archive, Some("Kept")).await.expect(201);
    let stores = a.store_vault_ids().await;

    // Dropped part-way: the store vault stays for now, with its row.
    let (tx, body) = fed_body();
    let running = start_import(&a, &me, body);
    tx.send(axum::body::Bytes::from(opening.clone())).unwrap();
    store_vaults_reach(&a, stores.len() + 1).await;
    running.abort();
    assert!(running.await.unwrap_err().is_cancelled());
    gc(&a).await;
    assert_eq!(a.store_vault_ids().await.len(), stores.len() + 1);
    a.clock
        .advance(allmend_server::moving::IMPORT_STALE_SECS + 1);
    gc(&a).await;
    assert_eq!(a.store_vault_ids().await, stores);

    // Stalled past the deadline, then going on: GC took it, so it stops and leaves nothing.
    let (tx, body, asked) = counted_body();
    let running = start_import(&a, &me, body);
    tx.send(axum::body::Bytes::from(opening)).unwrap();
    store_vaults_reach(&a, stores.len() + 1).await;
    taken(&asked, 1).await;
    a.clock
        .advance(allmend_server::moving::IMPORT_STALE_SECS + 1);
    gc(&a).await;
    assert_eq!(a.store_vault_ids().await, stores);
    tx.send(axum::body::Bytes::from(format!("{}\n", all[2])))
        .unwrap();
    drop(tx);
    assert!(matches!(
        running.await.unwrap(),
        Err(allmend_server::moving::ImportError::Abandoned)
    ));
    assert_eq!(a.store_vault_ids().await, stores);
    // The vaults with an account record are all still there and sound.
    let listed = a.get("/vaults", &mine).await.expect(200);
    assert_eq!(listed.body["vaults"].as_array().unwrap().len(), 1);
    sound(&a, &vault).await;
}

/// Sends `POST /vaults/import` with `body` straight to the router, in a task of its own, so a
/// case can drop the request part-way (abort the task) as a client gone or a shutdown would;
/// the task yields the response's status.
fn routed_import<S>(
    app: &App,
    token: &str,
    body: S,
) -> tokio::task::JoinHandle<axum::http::StatusCode>
where
    S: futures_util::Stream<Item = Result<axum::body::Bytes, std::io::Error>> + Send + 'static,
{
    let trace = format!(
        "{}{}",
        app.prefix,
        &allmend_server::telemetry::TraceId::random().as_str()[8..]
    );
    let request = axum::http::Request::post("/vaults/import")
        .header("host", "test")
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/x-ndjson")
        .header("traceparent", format!("00-{trace}-00f067aa0ba902b7-01"))
        .extension(axum::extract::ConnectInfo(std::net::SocketAddr::from((
            [127, 0, 0, 1],
            1,
        ))))
        .body(axum::body::Body::from_stream(body))
        .unwrap();
    let router = allmend_server::http::router(app.state.clone());
    tokio::spawn(async move {
        tower::ServiceExt::oneshot(router, request)
            .await
            .unwrap()
            .status()
    })
}

/// The archive's opening (header and blob lines) and the rest (its change line), as chunks.
fn opening_and_rest(archive: &str) -> (axum::body::Bytes, axum::body::Bytes) {
    let all: Vec<&str> = archive.lines().collect();
    assert_eq!(all.len(), 3, "{archive}");
    (
        axum::body::Bytes::from(format!("{}\n{}\n", all[0], all[1])),
        axum::body::Bytes::from(format!("{}\n", all[2])),
    )
}

// R-3.8.24: an import whose request goes away part-way (a client gone, a shutdown's drain)
// goes on in a task of its own until its body ends, then removes what it made: no store vault
// and no import row stay behind, with no GC pass and no time passing.
pub async fn an_import_whose_request_goes_away_removes_what_it_made(ctx: Ctx) {
    let a = ctx.app("").await;
    let (owner, vault) = source(&a, &["a"]).await;
    let (opening, _) = opening_and_rest(&export(&a, &owner, &vault).await);
    let (_, mine) = a.user("me@example.com").await;
    let stores = a.store_vault_ids().await;

    let (tx, body) = fed_body();
    let request = routed_import(&a, &mine, body);
    tx.send(opening).unwrap();
    store_vaults_reach(&a, stores.len() + 1).await;
    request.abort();
    assert!(request.await.unwrap_err().is_cancelled());
    // The body then ends short: the import refuses it and removes its vault.
    drop(tx);
    store_vaults_reach(&a, stores.len()).await;
    assert_eq!(a.store_vault_ids().await, stores);
    assert_eq!(a.db.stale_imports(i64::MAX).await.unwrap(), vec![]);
    assert_eq!(a.get("/vaults", &mine).await.body["vaults"], json!([]));
    sound(&a, &vault).await;
}

// R-3.8.24: a process runs `IMPORTS_AT_ONCE` imports at once; one more waits, before it reads
// its archive or makes its vault, until one of them ends, then goes ahead.
pub async fn imports_run_a_few_at_a_time(ctx: Ctx) {
    let a = ctx.app("").await;
    let (owner, vault) = source(&a, &["a"]).await;
    let archive = export(&a, &owner, &vault).await;
    let (opening, rest) = opening_and_rest(&archive);
    let (_, mine) = a.user("me@example.com").await;
    let stores = a.store_vault_ids().await.len();

    let mut open = Vec::new();
    for _ in 0..allmend_server::http::IMPORTS_AT_ONCE {
        let (tx, body) = fed_body();
        let request = routed_import(&a, &mine, body);
        tx.send(opening.clone()).unwrap();
        open.push((tx, request));
    }
    store_vaults_reach(&a, stores + allmend_server::http::IMPORTS_AT_ONCE).await;
    // A whole archive, which would be imported at once if it did not wait.
    let whole = axum::body::Bytes::from(archive.clone());
    let waiting = routed_import(
        &a,
        &mine,
        futures_util::stream::once(async move { Ok(whole) }),
    );
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert!(!waiting.is_finished());
    assert_eq!(
        a.store_vault_ids().await.len(),
        stores + allmend_server::http::IMPORTS_AT_ONCE
    );

    // One ends: the one waiting goes ahead.
    let (tx, first) = open.remove(0);
    tx.send(rest.clone()).unwrap();
    drop(tx);
    assert_eq!(first.await.unwrap(), axum::http::StatusCode::CREATED);
    assert_eq!(waiting.await.unwrap(), axum::http::StatusCode::CREATED);
    for (tx, request) in open {
        tx.send(rest.clone()).unwrap();
        drop(tx);
        assert_eq!(request.await.unwrap(), axum::http::StatusCode::CREATED);
    }
    let listed = a.get("/vaults", &mine).await.expect(200);
    assert_eq!(
        listed.body["vaults"].as_array().unwrap().len(),
        allmend_server::http::IMPORTS_AT_ONCE + 1
    );
    assert_eq!(a.db.stale_imports(i64::MAX).await.unwrap(), vec![]);
}

// R-3.8.24, R-3.9.6: an import commits the changes with their snapshots, at every
// `snapshot_every`th revision, as pushes would have.
pub async fn an_import_writes_its_snapshots(ctx: Ctx) {
    let a = ctx.app("").await;
    let (_, owner) = a.user("owner@example.com").await;
    let vault = a.vault(&owner, "Src").await;
    let mut base: Option<String> = None;
    for i in 0..5 {
        let content = format!("v{i}\n");
        a.write(&owner, &vault, "a.md", &content, base.as_deref())
            .await
            .expect(201);
        base = Some(content);
    }
    let b = ctx.app("[sync]\nsnapshot_every = 2").await;
    let (_, mine) = b.user("owner@example.com").await;
    let r = import(&b, &mine, &export(&a, &owner, &vault).await, None)
        .await
        .expect(201);
    assert_eq!(r.body["head"], 5);
    let moved = vault_of(&r);
    let store = b
        .state
        .sync()
        .store()
        .vault(moved.as_str().parse().unwrap());
    for rev in [2, 4] {
        let snapshot = store
            .snapshot(vault_store::Rev::new(rev).unwrap())
            .await
            .unwrap_or_else(|e| panic!("no snapshot at {rev}: {e}"));
        assert_eq!(snapshot.rev.get(), rev);
    }
    for rev in [1, 3, 5] {
        assert!(
            store
                .snapshot(vault_store::Rev::new(rev).unwrap())
                .await
                .is_err(),
            "a snapshot at {rev}"
        );
    }
    sound(&b, &moved).await;
}

// R-3.8.24, R-3.9.3: what an import holds while it reads the archive is bounded: no change
// beyond the header's head, none with more ops than a push takes, and no more change lines
// than `[sync] max_import_history_bytes` (413); each refusal leaves nothing.
pub async fn an_import_holds_only_so_much(ctx: Ctx) {
    let b = ctx.app("[sync]\nmax_import_history_bytes = 600").await;
    let (_, mine) = b.user("owner@example.com").await;
    let stores = b.store_vault_ids().await;
    let header = |head: u64| {
        json!({ "kind": "header", "format": 1, "name": "X", "head": head,
            "exported_at": "2026-12-22T10:00:00Z", "source": "https://elsewhere.example" })
        .to_string()
    };
    let change = |rev: u64, ops: Vec<Value>| {
        json!({ "kind": "change", "rev": rev, "parent": rev - 1, "actor": "user:someone",
            "device": null, "timestamp": "2026-12-22T10:00:00Z", "ops": ops })
        .to_string()
    };
    let one = |rev: u64| change(rev, vec![put(&format!("n{rev}.md"), "x", None)]);
    // A change past the header's head.
    let archive = [header(1), one(1), one(2)].join("\n");
    let r = import(&b, &mine, &archive, None)
        .await
        .expect_err(422, "invalid_archive");
    assert_eq!(r.body["line"], 3);
    // More ops than a push takes.
    let many: Vec<Value> = (0..1001)
        .map(|i| put(&format!("n{i}.md"), "x", None))
        .collect();
    let big = ctx.app("").await;
    let (_, there) = big.user("owner@example.com").await;
    let big_stores = big.store_vault_ids().await;
    let r = import(&big, &there, &[header(1), change(1, many)].join("\n"), None)
        .await
        .expect_err(422, "invalid_archive");
    assert_eq!(r.body["line"], 2);
    assert_eq!(big.store_vault_ids().await, big_stores);
    // More change lines than the server holds for one import.
    let long: Vec<String> = std::iter::once(header(10))
        .chain((1..=10).map(one))
        .collect();
    import(&b, &mine, &long.join("\n"), None)
        .await
        .expect_err(413, "payload_too_large");
    assert_eq!(b.store_vault_ids().await, stores);
    assert_eq!(b.get("/vaults", &mine).await.body["vaults"], json!([]));
}

// R-3.8.24, E9: a store failure once an export has begun cuts the archive short (an importer
// then refuses it), and is logged once.
pub async fn an_export_cut_short_is_logged_once_and_refused_on_import(ctx: Ctx) {
    let a = ctx.app("").await;
    let (owner, vault) = source(&a, &["a", "b"]).await;
    // A content damaged in the store: its read fails partway through the archive.
    let (raw, key) = a.raw_object(&vault, &format!("blobs/{}", sha("b\n")));
    object_store::ObjectStoreExt::put(
        &raw,
        &key,
        axum::body::Bytes::from_static(b"not b\n").into(),
    )
    .await
    .unwrap();
    let r = a
        .get(&format!("/vaults/{vault}/export"), &owner)
        .await
        .expect(200);
    let errors = crate::support::logs::take(&ctx.prefix);
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert!(
        errors[0].text.contains("streaming an export failed"),
        "{errors:#?}"
    );
    assert!(
        !r.text.contains("\"kind\":\"change\""),
        "the archive went on: {}",
        r.text
    );
    let b = ctx.app("").await;
    let (_, mine) = b.user("owner@example.com").await;
    let stores = b.store_vault_ids().await;
    import(&b, &mine, &r.text, None)
        .await
        .expect_err(422, "invalid_archive");
    assert_eq!(b.store_vault_ids().await, stores);
}

// R-3.8.23: the list counts only vaults not deleted and devices not revoked, says when an
// account's devices were last used (null for never), keeps accounts made in the same second
// in id order, and marks the account that runs the server, wherever it sits in that order.
pub async fn the_accounts_list_counts_what_is_live(ctx: Ctx) {
    let a = ctx.app("").await;
    // The first account signed up runs the server, whatever its id: it used to be the lower id
    // of two made in the same second, which let a later account take the role over (decision
    // 2026-12-25-the-first-account-is-stored-as-operator-at-its-sign-up).
    let (op_id, operator) = a.user("one@example.com").await;
    let (busy_id, busy) = a.user("two@example.com").await;
    let kept = a.vault(&busy, "Kept").await;
    let gone = a.vault(&busy, "Gone").await;
    let deleted = a.delete(&format!("/vaults/{gone}"), &busy).await;
    assert!((200..300).contains(&deleted.status), "{}", deleted.text);
    let email = a.get("/me", &busy).await.expect(200).body["user"]["email"]
        .as_str()
        .unwrap()
        .to_owned();
    let (_, second) = a.user_token_for(&email).await;
    let devices = a.get("/me/devices", &second).await.expect(200);
    let first_device = devices.body["devices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["current"] == false)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    a.delete(&format!("/me/devices/{first_device}"), &second)
        .await
        .expect(204);
    // An account without any device: never used.
    a.clock.advance(1);
    let idle =
        a.db.sign_up(
            &allmend_server::email::Email::parse("idle@example.com").unwrap(),
            crate::support::fixture_hash().await,
            allmend_server::db::SignupPolicy::Open,
            a.clock.now(),
        )
        .await
        .unwrap();
    // The second device is used later: the newest use is the one shown.
    a.clock
        .advance(allmend_server::db::LAST_USED_GRANULARITY + 1);
    a.get("/me", &second).await.expect(200);
    assert_eq!(
        a.get("/me", &operator).await.expect(200).body["operator"],
        true
    );
    let r = a.get("/server/accounts", &operator).await.expect(200);
    let accounts = r.body["accounts"].as_array().unwrap();
    let ids: Vec<&str> = accounts.iter().map(|x| x["id"].as_str().unwrap()).collect();
    let mut same_second = [op_id.as_str(), busy_id.as_str()];
    same_second.sort_unstable();
    assert_eq!(
        ids,
        [same_second[0], same_second[1], idle.id.as_str()],
        "the same second by id, then by creation"
    );
    let row = |id: &str| &accounts[ids.iter().position(|x| *x == id).unwrap()];
    assert_eq!(row(op_id.as_str())["operator"], true);
    assert_eq!(row(busy_id.as_str())["operator"], false);
    assert_eq!(row(idle.id.as_str())["operator"], false);
    let busy_row = row(busy_id.as_str());
    assert_eq!(busy_row["vaults_owned"], 1, "{kept} only");
    assert_eq!(busy_row["devices"], 1);
    assert_eq!(
        busy_row["last_used_at"],
        allmend_server::clock::rfc3339(a.clock.now())
    );
    assert_eq!(accounts[2]["devices"], 0);
    assert_eq!(accounts[2]["last_used_at"], Value::Null);
    // An agent token gets the 404 anyone else gets, not a hint that the route exists.
    let agent = a.agent_token(&second, "scout", "editor", &[&kept]).await;
    let agent = agent.body["token"].as_str().unwrap().to_owned();
    a.get("/server/accounts", &agent)
        .await
        .expect_err(404, "not_found");
}

// R-3.8.24: `allmend-server export` bounds the archive at the revision whose files it wrote, so
// a push meanwhile is in neither the files nor the archive.
pub async fn an_export_up_to_a_revision_stops_there(ctx: Ctx) {
    use futures_util::TryStreamExt as _;
    let a = ctx.app("").await;
    let (_, vault) = source(&a, &["a", "b"]).await;
    let store = a
        .state
        .sync()
        .store()
        .vault(vault.as_str().parse().unwrap());
    let chunks: Vec<axum::body::Bytes> = allmend_server::moving::export(
        store,
        "Src",
        "http://localhost",
        jiff::Timestamp::UNIX_EPOCH,
        Some(vault_store::Rev::new(1).unwrap()),
    )
    .await
    .unwrap()
    .try_collect()
    .await
    .unwrap();
    let text: String = chunks
        .iter()
        .map(|l| String::from_utf8(l.to_vec()).unwrap())
        .collect();
    let parsed = lines(&text);
    assert_eq!(parsed[0]["head"], 1);
    let changes: Vec<&Value> = parsed.iter().filter(|l| l["kind"] == "change").collect();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0]["rev"], 1);
    // Only the contents the archive's changes put.
    assert_eq!(parsed.iter().filter(|l| l["kind"] == "blob").count(), 1);
}

/// An import of me@example.com's, on a server whose store is reached through a proxy the case
/// can make fail, fed the archive's opening and waiting for the rest: the server, the proxy, the
/// store vaults before it, the import's body sender and task, the importer, their token and the
/// archive's rest.
struct FedImport {
    app: App,
    fault: test_support::Proxy,
    stores: Vec<String>,
    tx: tokio::sync::mpsc::UnboundedSender<axum::body::Bytes>,
    running: tokio::task::JoinHandle<
        Result<allmend_server::moving::Imported, allmend_server::moving::ImportError>,
    >,
    me: allmend_server::ids::UserId,
    mine: String,
    rest: axum::body::Bytes,
}

async fn fed_import_via_proxy(ctx: &Ctx) -> FedImport {
    let b = ctx.app("").await;
    let (owner, vault) = source(&b, &["a"]).await;
    let (opening, rest) = opening_and_rest(&export(&b, &owner, &vault).await);
    let fault = test_support::Proxy::start(&ctx.seaweed.endpoint, &[]).await;
    let app = ctx.app_via("", &fault.endpoint).await;
    let (me, mine) = app.user("me@example.com").await;
    let stores = app.store_vault_ids().await;
    let (tx, body, asked) = counted_body();
    let running = start_import(&app, &me, body);
    tx.send(opening).unwrap();
    store_vaults_reach(&app, stores.len() + 1).await;
    // Before the clock moves (stale_and_failing_gc): see `taken`.
    taken(&asked, 1).await;
    FedImport {
        app,
        fault,
        stores,
        tx,
        running,
        me,
        mine,
        rest,
    }
}

/// Lets the import go stale and runs one GC pass whose purge the store fails: the store vault
/// and its claimed row stay, and the one error log is taken.
async fn stale_and_failing_gc(a: &App, fault: &test_support::Proxy, stores: &[String]) {
    a.clock
        .advance(allmend_server::moving::IMPORT_STALE_SECS + 1);
    fault.set_failing(true);
    // GC logs under its own trace id, and this error names no vault, so it is this app's by its
    // store prefix (in the failed request's URL): the cases beside it fail the same way (gate
    // 2026-12-30). The decoy stands for one of them.
    tracing::error!(
        error = "decoy",
        "gc: purging stopped imports failed; the next pass tries again"
    );
    gc(a).await;
    fault.set_failing(false);
    let store = a.store_prefix();
    let errors = crate::support::logs::take_where(|c| {
        c.text.contains("purging stopped imports failed") && c.text.contains(&store)
    });
    assert_eq!(errors.len(), 1, "{errors:#?}");
    // Logged in this case's span: its own by its trace id.
    let decoy = crate::support::logs::take_where(|c| {
        c.text.contains("error=\"decoy\"")
            && c.trace_id
                .as_deref()
                .is_some_and(|t| t.starts_with(&a.prefix))
    });
    assert_eq!(decoy.len(), 1, "{decoy:#?}");
    assert_eq!(a.store_vault_ids().await.len(), stores.len() + 1);
    assert_eq!(a.db.stale_imports(i64::MAX).await.unwrap().len(), 1);
}

// Review finding open#1 (R-3.8.24, R-3.9.1): GC deleted a stopped import's row before purging
// its store vault, so a purge the store failed was never tried again and the store vault stayed
// for good. The row now stays claimed until the purge succeeded: the next pass finishes it, and
// the failure is logged once.
pub async fn a_failed_purge_of_a_stopped_import_is_finished_by_the_next_pass(ctx: Ctx) {
    let FedImport {
        app: a,
        fault,
        stores,
        running,
        ..
    } = fed_import_via_proxy(&ctx).await;
    running.abort();
    assert!(running.await.unwrap_err().is_cancelled());
    stale_and_failing_gc(&a, &fault, &stores).await;

    gc(&a).await;
    assert_eq!(a.store_vault_ids().await, stores);
    assert_eq!(a.db.stale_imports(i64::MAX).await.unwrap(), vec![]);
}

// Review finding delta1#1 (R-3.8.24, R-3.9.1): while GC holds a stopped import's row claimed (its
// purge failed and is tried again), the import coming back to life neither touches the row (which
// would un-claim it) nor finishes it (which would give its owner a vault GC is purging): it stops
// with nothing recorded.
pub async fn an_import_coming_back_while_gc_holds_its_row_stops(ctx: Ctx) {
    let FedImport {
        app: a,
        fault,
        stores,
        tx,
        running,
        me,
        mine,
        rest,
    } = fed_import_via_proxy(&ctx).await;
    stale_and_failing_gc(&a, &fault, &stores).await;
    let id = a.db.stale_imports(i64::MAX).await.unwrap().remove(0);

    // The claimed row refuses both a touch and a finish, and stays claimed.
    let now = a.clock.now();
    assert!(!a.db.touch_import(&id, now).await.unwrap());
    let handle = allmend_server::handle::Handle::from_email(
        &allmend_server::email::Email::parse("me@example.com").unwrap(),
    );
    assert!(
        a.db.finish_import(
            &id,
            &me,
            "Late",
            &handle,
            &[],
            allmend_server::config::HostedConfig::default(),
            now
        )
        .await
        .unwrap()
        .is_none()
    );
    assert!(!a.db.vault_recorded(&id).await.unwrap());
    assert_eq!(
        a.db.stale_imports(i64::MIN + 1).await.unwrap(),
        vec![id.clone()]
    );

    // The import itself, given the rest of its archive, stops and records nothing.
    tx.send(rest).unwrap();
    drop(tx);
    assert!(matches!(
        running.await.unwrap(),
        Err(allmend_server::moving::ImportError::Abandoned)
    ));
    assert!(!a.db.vault_recorded(&id).await.unwrap());
    assert_eq!(
        a.get("/vaults", &mine).await.expect(200).body["vaults"],
        json!([])
    );

    // Whatever is left of its store vault is gone after the next pass.
    gc(&a).await;
    assert_eq!(a.store_vault_ids().await, stores);
    assert_eq!(a.db.stale_imports(i64::MAX).await.unwrap(), vec![]);
}
