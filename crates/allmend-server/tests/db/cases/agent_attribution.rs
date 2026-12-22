// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local agents on a synced vault (R-3.9.14; docs/proposals/app-sync.md §3.17, §Q22 (a)): a
//! device vouches for its agents. A push states its actor; the server records an agent a device
//! vouches for as that agent, with the device (whose user vouched), refuses any other person or
//! device, and keeps it inside the vaults the caller may write. The real sync client pushes a
//! local agent's work as the agent, and another device records it as the agent's.

use std::sync::Arc;

use allmend_server::ids::VaultId;
use serde_json::{Value, json};
use vault_core::history::{Actor, ChangeFilter};
use vault_core::paths::VaultPath;
use vault_core::sync::{ActorRefusal, HttpTransport, SyncClient, SyncOptions};
use vault_core::vault::{Fs as _, MemoryFs, NewContent, Vault, VaultConfig, VaultEnv};

use crate::support::{App, Ctx, put, sha};

/// Pushes `content` to `path` (a new file) stating `actor` (`None`: states none).
async fn push_as(
    app: &App,
    token: &str,
    vault: &VaultId,
    path: &str,
    content: &str,
    actor: Option<&str>,
) -> crate::support::Resp {
    app.upload(token, vault, content).await;
    let mut body = json!({ "ops": [put(path, content, None)] });
    if let Some(actor) = actor {
        body["actor"] = json!(actor);
    }
    app.post(&format!("/vaults/{vault}/changes"), Some(token), body)
        .await
}

/// The newest change of `vault` that touched `path`, as a member pulls it.
async fn change_of(app: &App, token: &str, vault: &VaultId, path: &str) -> Value {
    let changes = app
        .get(
            &format!("/vaults/{vault}/changes?since=0&limit=1000"),
            token,
        )
        .await
        .expect(200);
    changes.body["changes"]
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|c| {
            c["ops"]
                .as_array()
                .unwrap()
                .iter()
                .any(|op| op["path"] == path || op["to"] == path)
        })
        .cloned()
        .unwrap_or(Value::Null)
}

/// The user id behind a device token, and the id of that token's device.
async fn me_and_device(app: &App, token: &str) -> (String, String) {
    let me = app.get("/me", token).await.expect(200).body["user"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let devices = app.get("/me/devices", token).await.expect(200);
    let device = devices.body["devices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["current"] == true)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    (me, device)
}

// R-3.9.14 R-3.9.8: a device vouches for its agents; its own user and device are its own;
// nobody else's.
pub async fn a_device_vouches_for_its_agents(ctx: Ctx) {
    let app = ctx.app("").await;
    let (owner, vault, editor, viewer) = app.team().await;
    let (ed, laptop) = me_and_device(&app, &editor).await;
    let (owner_id, _) = me_and_device(&app, &owner).await;
    push_as(
        &app,
        &editor,
        &vault,
        "agent.md",
        "by claude",
        Some("agent:claude"),
    )
    .await
    .expect(201);
    let change = change_of(&app, &viewer, &vault, "agent.md").await;
    assert_eq!(change["actor"], "agent:claude");
    // Who vouched: the device, and through it its user.
    assert_eq!(change["device"], laptop.as_str());
    // Its own user and device are the person's own push, as with no actor.
    for (path, own) in [
        ("me.md", format!("user:{ed}")),
        ("device.md", format!("device:{laptop}")),
    ] {
        push_as(&app, &editor, &vault, path, path, Some(&own))
            .await
            .expect(201);
        let change = change_of(&app, &viewer, &vault, path).await;
        assert_eq!(change["actor"], format!("user:{ed}"), "{own}");
        assert_eq!(change["device"], laptop.as_str());
    }
    // Another person, another device, a name no agent has: refused, nothing committed.
    let head = app
        .get(&format!("/vaults/{vault}/head"), &viewer)
        .await
        .body
        .clone();
    // The refusal's words are vault-core's, one text per rule.
    for (stated, why) in [
        (format!("user:{owner_id}"), ActorRefusal::NotYours),
        ("device:someone-elses".to_owned(), ActorRefusal::NotYours),
        ("agent:two words".to_owned(), ActorRefusal::NotAnAgentName),
        (
            format!("agent:{}", "x".repeat(129)),
            ActorRefusal::NotAnAgentName,
        ),
    ] {
        let r = push_as(&app, &editor, &vault, "refused.md", "no", Some(&stated)).await;
        let r = r.expect_err(422, "validation_failed");
        assert_eq!(r.body["field"], "actor", "{stated}");
        assert_eq!(r.body["detail"], why.detail(), "{stated}");
    }
    // Not an actor at all: the body is refused.
    let r = push_as(&app, &editor, &vault, "refused.md", "no", Some("claude")).await;
    assert!(r.status == 400 || r.status == 422, "{}", r.status);
    assert_eq!(
        app.get(&format!("/vaults/{vault}/head"), &viewer)
            .await
            .body,
        head
    );
}

// R-3.9.14 R-3.9.8 R-2.2: vouching writes nothing a caller could not write: a viewer's device
// stays read-only, and an agent token is recorded only as itself.
pub async fn vouching_grants_no_more_than_the_caller_has(ctx: Ctx) {
    let app = ctx.app("").await;
    let (owner, vault, _, viewer) = app.team().await;
    app.upload(&owner, &vault, "x").await;
    app.post(
        &format!("/vaults/{vault}/changes"),
        Some(&viewer),
        json!({ "ops": [put("x.md", "x", None)], "actor": "agent:claude" }),
    )
    .await
    .expect_err(403, "forbidden");
    let token = app
        .agent_token(&owner, "Claude", "editor", &[&vault])
        .await
        .expect(201);
    let token = token.body["token"].as_str().unwrap().to_owned();
    // Its own name, in any letter case (R-3.3.88): recorded under the token's name, no device.
    push_as(&app, &token, &vault, "own.md", "own", Some("agent:claude"))
        .await
        .expect(201);
    let change = change_of(&app, &owner, &vault, "own.md").await;
    assert_eq!(change["actor"], "agent:Claude");
    assert_eq!(change["device"], Value::Null);
    for other in ["agent:codex", "user:someone", "device:laptop"] {
        push_as(&app, &token, &vault, "other.md", "other", Some(other))
            .await
            .expect_err(422, "validation_failed");
    }
    // A viewer agent token cannot push, whatever it states.
    let reader = app
        .agent_token(&owner, "reader", "viewer", &[&vault])
        .await
        .expect(201);
    let reader = reader.body["token"].as_str().unwrap().to_owned();
    app.post(
        &format!("/vaults/{vault}/changes"),
        Some(&reader),
        json!({ "ops": [put("x.md", "x", None)], "actor": "agent:reader" }),
    )
    .await
    .expect_err(403, "forbidden");
}

// R-3.9.14 R-3.9.13: a retried push is a replay only with the same actor; the same id stating
// another actor is refused.
pub async fn a_retry_is_the_same_push_only_as_the_same_actor(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_, vault, editor, _) = app.team().await;
    app.upload(&editor, &vault, "retried").await;
    let body = |actor: Option<&str>| {
        let mut b = json!({ "ops": [put("r.md", "retried", None)], "client_change_id": "dev-1" });
        if let Some(actor) = actor {
            b["actor"] = json!(actor);
        }
        b
    };
    let path = format!("/vaults/{vault}/changes");
    let first = app
        .post(&path, Some(&editor), body(Some("agent:claude")))
        .await
        .expect(201);
    let again = app
        .post(&path, Some(&editor), body(Some("agent:claude")))
        .await
        .expect(200);
    assert_eq!(again.body["rev"], first.body["rev"]);
    assert_eq!(again.body["replayed"], true);
    app.post(&path, Some(&editor), body(None))
        .await
        .expect_err(422, "validation_failed");
}

// R-3.9.14 R-3.9.12 R-2.1: vouching never reaches a vault the device's user is not a member of,
// and an agent's change in one vault is in no other.
pub async fn vouching_never_crosses_vaults(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_, vault, editor, _) = app.team().await;
    let (_, stranger) = app.user("stranger@example.com").await;
    let theirs = app.vault(&stranger, "Theirs").await;
    // The editor of one vault, vouching for an agent in another: not found, as any write there.
    let r = app
        .post(
            &format!("/vaults/{theirs}/changes"),
            Some(&editor),
            json!({ "ops": [put("x.md", "x", None)], "actor": "agent:claude" }),
        )
        .await;
    r.expect_err(404, "not_found");
    push_as(
        &app,
        &editor,
        &vault,
        "mine.md",
        "mine",
        Some("agent:claude"),
    )
    .await
    .expect(201);
    let there = app
        .get(&format!("/vaults/{theirs}/changes?since=0"), &stranger)
        .await
        .expect(200);
    assert_eq!(there.body["changes"], json!([]));
    app.get(&format!("/vaults/{vault}/changes?since=0"), &stranger)
        .await
        .expect_err(404, "not_found");
    app.get(
        &format!("/vaults/{theirs}/blobs/{}", sha("mine")),
        &stranger,
    )
    .await
    .expect_err(404, "not_found");
}

/// A vault on its own in memory, syncing with `vault` on the server at `url` through the real HTTP client as
/// the device of `token`.
fn device_vault(url: &str, vault: &VaultId, token: &str, device: &str, init: bool) -> SyncClient {
    let fs = Arc::new(MemoryFs::new());
    let env = VaultEnv::system().unwrap();
    let config = VaultConfig::new("Team", "UTC");
    let local = if init {
        Vault::init(fs, config, &Actor::System, env).unwrap()
    } else {
        // A clone starts with only the config, the same text the server then brings.
        fs.write_atomic(
            &VaultPath::new(vault_core::vault::CONFIG_PATH).unwrap(),
            config.to_toml().as_bytes(),
        )
        .unwrap();
        Vault::open(fs, env).unwrap()
    };
    let transport = HttpTransport::new(url, &vault.to_string().parse().unwrap(), token).unwrap();
    SyncClient::new(
        local,
        Arc::new(transport),
        SyncOptions::new(device.parse().unwrap(), "Ed's laptop"),
    )
}

/// Writes `text` to `path` in `client`'s vault as `actor`.
fn write_as(client: &SyncClient, path: &str, text: &str, actor: &Actor) {
    let path = VaultPath::new(path).unwrap();
    let current = client.vault().read(&path).unwrap().map(|v| v.hash);
    client
        .vault()
        .write(
            &path,
            current.as_ref(),
            &NewContent::Text(text.into()),
            actor,
        )
        .unwrap();
}

// R-3.9.14 R-3.4.27: a round of the real client pushes a local agent's work as the agent and the
// person's as the person; another device records the agent's change as the agent's, so it
// shows, undoes and counts as the agent's there too (R-3.10.42).
pub async fn a_round_pushes_a_local_agent_s_work_as_the_agent(ctx: Ctx) {
    let app = ctx.app("").await;
    let (owner, vault, editor, viewer) = app.team().await;
    let (ed, laptop) = me_and_device(&app, &editor).await;
    let (_, desk) = me_and_device(&app, &owner).await;
    let url = format!("http://{}", app.addr);
    let (id, device) = (vault.clone(), laptop.clone());
    // The blocking HTTP client is made, used and dropped off the async runtime.
    let on_b = tokio::task::spawn_blocking(move || {
        let a = device_vault(&url, &id, &editor, &device, true);
        // The new vault's files are the person's; then the agent and the person each write.
        a.sync().unwrap();
        let agent = Actor::Agent("claude".into());
        write_as(&a, "Inbox.md", "# Inbox\n- [ ] by the agent\n", &agent);
        write_as(&a, "person.md", "by the person\n", &Actor::Cli);
        a.sync().unwrap();
        let b = device_vault(&url, &id, &owner, &desk, false);
        b.sync().unwrap();
        b.vault()
            .history()
            .list(&ChangeFilter {
                path: Some(VaultPath::new("Inbox.md").unwrap()),
                ..ChangeFilter::default()
            })
            .unwrap()
    })
    .await
    .unwrap();
    let by_agent = change_of(&app, &viewer, &vault, "Inbox.md").await;
    assert_eq!(by_agent["actor"], "agent:claude");
    assert_eq!(by_agent["device"], laptop.as_str());
    let by_person = change_of(&app, &viewer, &vault, "person.md").await;
    assert_eq!(by_person["actor"], format!("user:{ed}"));
    assert_eq!(
        on_b.last().map(|r| r.actor.clone()),
        Some(Actor::Agent("claude".into()))
    );
}
