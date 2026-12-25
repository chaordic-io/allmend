// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local agents on a synced vault (R-3.9.14; docs/proposals/app-sync.md §3.17, §Q22 (a)): a
//! device vouches for its agents. A push states its actor; the server records an agent a device
//! vouches for as that agent, with the device (whose user vouched), refuses any other person or
//! device, and keeps it inside the vaults the caller may write. The real sync client pushes a
//! local agent's work as the agent, and another device records it as the agent's.

use std::sync::Arc;

use allmend_server::ids::VaultId;
use serde_json::{Value, json};
use vault_core::history::{Actor, ChangeFilter, ChangeRecord, Coauthorship};
use vault_core::paths::VaultPath;
use vault_core::sync::account::{AccountStore, AgentTokens, ConnectAgent, KeptAgent};
use vault_core::sync::{
    ActorRefusal, CoauthorRefusal, HttpTransport, SyncClient, SyncOptions, SyncTransport,
};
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
/// `path`'s history on `device`, oldest first.
fn history_of(device: &SyncClient, path: &str) -> Vec<ChangeRecord> {
    device
        .vault()
        .history()
        .list(&ChangeFilter {
            path: Some(VaultPath::new(path).unwrap()),
            ..ChangeFilter::default()
        })
        .unwrap()
}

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
    write_credited(client, path, text, actor, &Coauthorship::default());
}

/// [`write_as`] of a live session's text, naming `credit` (R-3.6.177).
fn write_credited(
    client: &SyncClient,
    path: &str,
    text: &str,
    actor: &Actor,
    credit: &Coauthorship,
) {
    let path = VaultPath::new(path).unwrap();
    let current = client.vault().read(&path).unwrap().map(|v| v.hash);
    client
        .vault()
        .write_credited(
            &path,
            current.as_ref(),
            &NewContent::Text(text.into()),
            actor,
            credit,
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
        history_of(&b, "Inbox.md")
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

/// Pushes `content` to `path` (a new file) as `token`'s own, with `coauthors` and `session`.
async fn push_live(
    app: &App,
    token: &str,
    vault: &VaultId,
    path: &str,
    coauthors: &[String],
    session: Option<&str>,
) -> crate::support::Resp {
    app.upload(token, vault, path).await;
    let mut body = json!({ "ops": [put(path, path, None)], "coauthors": coauthors });
    if let Some(session) = session {
        body["session"] = json!(session);
    }
    app.post(&format!("/vaults/{vault}/changes"), Some(token), body)
        .await
}

// R-3.6.177 R-3.9.14: a live session's push names everyone else who typed in it, members of
// the vault in any role, sorted, each once and never the writer; the others pull them.
pub async fn a_session_s_push_names_members_as_its_coauthors(ctx: Ctx) {
    let app = ctx.app("").await;
    let (owner, vault, editor, viewer) = app.team().await;
    let (ed, _) = me_and_device(&app, &editor).await;
    let (own, _) = me_and_device(&app, &owner).await;
    let (view, _) = me_and_device(&app, &viewer).await;
    let named = [
        format!("user:{view}"),
        format!("user:{own}"),
        format!("user:{ed}"),
        format!("user:{own}"),
    ];
    push_live(&app, &editor, &vault, "live.md", &named, Some("s-1"))
        .await
        .expect(201);
    let change = change_of(&app, &viewer, &vault, "live.md").await;
    assert_eq!(change["actor"], format!("user:{ed}"));
    let mut expected = vec![format!("user:{own}"), format!("user:{view}")];
    expected.sort();
    assert_eq!(change["coauthors"], json!(expected));
    assert_eq!(change["session"], "s-1");
    // A change outside any session names neither.
    push_as(&app, &editor, &vault, "plain.md", "plain", None)
        .await
        .expect(201);
    let plain = change_of(&app, &viewer, &vault, "plain.md").await;
    assert_eq!(plain.get("coauthors"), None);
    assert_eq!(plain.get("session"), None);
}

// R-3.6.177 R-3.9.14 R-2.1: co-authors are people of this vault: a member of another vault, an
// unknown account, an agent or a device is refused, as are co-authors without their session,
// a session id of another form and an agent token's co-authors; nothing is committed.
pub async fn coauthors_never_cross_vaults(ctx: Ctx) {
    let app = ctx.app("").await;
    let (owner, vault, editor, viewer) = app.team().await;
    let (stranger, stranger_token) = app.user("stranger@example.com").await;
    app.vault(&stranger_token, "Theirs").await;
    let (own, _) = me_and_device(&app, &owner).await;
    let head = app
        .get(&format!("/vaults/{vault}/head"), &viewer)
        .await
        .body
        .clone();
    let refusals: [(Vec<String>, Option<&str>, CoauthorRefusal); 6] = [
        (
            vec![format!("user:{stranger}")],
            Some("s-1"),
            CoauthorRefusal::NotAMember,
        ),
        (
            vec![format!("user:{own}"), "user:u_nobody".into()],
            Some("s-1"),
            CoauthorRefusal::NotAMember,
        ),
        // A device's push may name an agent whose text it merged (product owner 2026-12-25,
        // R-3.9.14), but only by a name an agent can have.
        (
            vec!["agent:a b".into()],
            Some("s-1"),
            CoauthorRefusal::NotCoauthors,
        ),
        (
            vec!["device:laptop".into()],
            Some("s-1"),
            CoauthorRefusal::NotCoauthors,
        ),
        (
            vec![format!("user:{own}")],
            None,
            CoauthorRefusal::NotCoauthors,
        ),
        (Vec::new(), Some("a b"), CoauthorRefusal::BadSession),
    ];
    for (coauthors, session, why) in refusals {
        let r = push_live(&app, &editor, &vault, "refused.md", &coauthors, session).await;
        let r = r.expect_err(422, "validation_failed");
        assert_eq!(r.body["field"], why.field(), "{coauthors:?}");
        assert_eq!(r.body["detail"], why.detail(), "{coauthors:?}");
    }
    // An agent token never takes part in a session.
    let token = app
        .agent_token(&owner, "claude", "editor", &[&vault])
        .await
        .expect(201);
    let token = token.body["token"].as_str().unwrap().to_owned();
    push_live(
        &app,
        &token,
        &vault,
        "agent.md",
        &[format!("user:{own}")],
        Some("s-1"),
    )
    .await
    .expect_err(422, "validation_failed");
    assert_eq!(
        app.get(&format!("/vaults/{vault}/head"), &viewer)
            .await
            .body,
        head
    );
}

// R-3.6.177 R-3.4.27: a round of the real client pushes a session's write with its co-authors
// and session, and another device's history names them, so its Changes feed does too.
pub async fn a_round_pushes_a_session_s_write_with_its_coauthors(ctx: Ctx) {
    let app = ctx.app("").await;
    let (owner, vault, editor, viewer) = app.team().await;
    let (_, laptop) = me_and_device(&app, &editor).await;
    let (own, desk) = me_and_device(&app, &owner).await;
    let url = format!("http://{}", app.addr);
    let (id, device) = (vault.clone(), laptop.clone());
    let coauthor = Actor::User(own.clone());
    let on_b = tokio::task::spawn_blocking(move || {
        let a = device_vault(&url, &id, &editor, &device, true);
        a.sync().unwrap();
        let credit = Coauthorship::new(None, vec![coauthor], Some("s-9".into())).unwrap();
        write_credited(&a, "live.md", "typed by two\n", &Actor::App, &credit);
        a.sync().unwrap();
        let b = device_vault(&url, &id, &owner, &desk, false);
        b.sync().unwrap();
        history_of(&b, "live.md")
    })
    .await
    .unwrap();
    let change = change_of(&app, &viewer, &vault, "live.md").await;
    assert_eq!(change["coauthors"], json!([format!("user:{own}")]));
    assert_eq!(change["session"], "s-9");
    let last = on_b.last().unwrap();
    assert_eq!(last.coauthors, vec![Actor::User(own)]);
    assert_eq!(last.session.as_deref(), Some("s-9"));
}

// R-3.6.177 R-3.9.14: a session's write naming someone who is no member (left the vault before
// the device synced) is refused once; the real client pushes it again naming only the members
// the server lists, so they keep the credit (assumed 2026-12-23, not confirmed).
pub async fn a_round_leaves_out_a_coauthor_who_is_no_member(ctx: Ctx) {
    let app = ctx.app("").await;
    let (owner, vault, editor, viewer) = app.team().await;
    let (_, laptop) = me_and_device(&app, &editor).await;
    let (own, _) = me_and_device(&app, &owner).await;
    let (stranger, _) = app.user("left@example.com").await;
    let url = format!("http://{}", app.addr);
    let (id, device) = (vault.clone(), laptop.clone());
    let named = vec![Actor::User(own.clone()), Actor::User(stranger.to_string())];
    let uncredited = tokio::task::spawn_blocking(move || {
        let a = device_vault(&url, &id, &editor, &device, true);
        a.sync().unwrap();
        let credit = Coauthorship::new(None, named, Some("s-10".into())).unwrap();
        write_credited(&a, "live.md", "typed by three\n", &Actor::App, &credit);
        a.sync().unwrap().uncredited
    })
    .await
    .unwrap();
    assert!(uncredited.is_empty(), "{uncredited:?}");
    let change = change_of(&app, &viewer, &vault, "live.md").await;
    assert_eq!(change["coauthors"], json!([format!("user:{own}")]));
    assert_eq!(change["session"], "s-10");
}

/// Asserts the newest change of `path` is the person `ed`'s on the device `laptop`, naming
/// `agent:claude` as its co-author outside any session (R-3.9.14, R-3.4.36).
async fn names_claude_beside(
    app: &App,
    viewer: &str,
    vault: &VaultId,
    path: &str,
    (ed, laptop): (&str, &str),
) {
    let change = change_of(app, viewer, vault, path).await;
    assert_eq!(change["actor"], format!("user:{ed}"));
    assert_eq!(change["device"], laptop);
    assert_eq!(change["coauthors"], json!(["agent:claude"]));
    assert_eq!(change.get("session"), None);
}

// R-3.9.14 R-3.4.36 (product owner 2026-12-25): a device's change that carries a held agent's
// text merged under it names the agent as a co-author, with no session, beside any session's
// people, sorted; the agent needs no token of its own. An agent token's change names no agent.
pub async fn a_device_s_merge_names_the_agent_it_carries(ctx: Ctx) {
    let app = ctx.app("").await;
    let (owner, vault, editor, viewer) = app.team().await;
    let (ed, laptop) = me_and_device(&app, &editor).await;
    let (own, _) = me_and_device(&app, &owner).await;
    push_live(
        &app,
        &editor,
        &vault,
        "merged.md",
        &["agent:claude".into()],
        None,
    )
    .await
    .expect(201);
    names_claude_beside(&app, &viewer, &vault, "merged.md", (&ed, &laptop)).await;
    let named = [format!("user:{own}"), "agent:claude".into()];
    push_live(&app, &editor, &vault, "both.md", &named, Some("s-2"))
        .await
        .expect(201);
    let both = change_of(&app, &viewer, &vault, "both.md").await;
    assert_eq!(
        both["coauthors"],
        json!(["agent:claude", format!("user:{own}")])
    );
    assert_eq!(both["session"], "s-2");
    // An agent token's own change names no agent: nothing is committed.
    let token = app
        .agent_token(&owner, "codex", "editor", &[&vault])
        .await
        .expect(201);
    let token = token.body["token"].as_str().unwrap().to_owned();
    let head = app
        .get(&format!("/vaults/{vault}/head"), &viewer)
        .await
        .body
        .clone();
    let r = push_live(
        &app,
        &token,
        &vault,
        "agent.md",
        &["agent:claude".into()],
        None,
    )
    .await;
    let r = r.expect_err(422, "validation_failed");
    assert_eq!(r.body["field"], "coauthors");
    assert_eq!(
        app.get(&format!("/vaults/{vault}/head"), &viewer)
            .await
            .body,
        head
    );
}

/// A device's client whose local agent `agent` has its own token `secret` kept on this computer
/// (R-3.4.36), each push of the agent's work going with that token.
fn with_agent_token(
    url: &str,
    vault: &VaultId,
    device_token: &str,
    device: &str,
    (agent, token_id, secret): (&str, &str, &str),
    config: &std::path::Path,
) -> SyncClient {
    let store = AccountStore::new(None, Some(config.to_path_buf()));
    let kept = KeptAgent {
        name: agent.to_owned(),
        token_id: token_id.to_owned(),
        role: "viewer".to_owned(),
        vault_ids: vec![vault.to_string()],
        refused: false,
        other: std::collections::BTreeMap::new(),
    };
    store.keep_agent(url, &kept, secret).unwrap();
    let id: vault_core::sync::wire::VaultId = vault.to_string().parse().unwrap();
    let (own_url, own_id) = (url.to_owned(), id.clone());
    let connect: ConnectAgent = Arc::new(move |secret: &str| {
        let own = HttpTransport::new(&own_url, &own_id, secret)?;
        Ok(Arc::new(own) as Arc<dyn SyncTransport>)
    });
    let device_transport = HttpTransport::new(url, &id, device_token).unwrap();
    let transport = AgentTokens::new(
        Arc::new(device_transport),
        store,
        url,
        &vault.to_string(),
        connect,
    );
    let plain = device_vault(url, vault, device_token, device, true);
    SyncClient::new(
        plain.vault().clone(),
        Arc::new(transport),
        SyncOptions::new(device.parse().unwrap(), "Ed's laptop"),
    )
}

// R-3.4.36 R-3.9.14 (product owner 2026-12-25, task app-sync/38): the real client holds back a
// local agent whose own token may not write; another device edits the same file meanwhile, and
// the next round merges the two and pushes the merge as this device's change naming the agent
// as its co-author, which the other device's history keeps.
pub async fn a_round_names_a_held_agent_beside_the_device_s_merge(ctx: Ctx) {
    let app = ctx.app("").await;
    let (owner, vault, editor, viewer) = app.team().await;
    // Claude's own token may not write: its pushes are refused, and its changes wait.
    let issued = app
        .agent_token(&owner, "claude", "viewer", &[&vault])
        .await
        .expect(201);
    let (_, desk) = me_and_device(&app, &owner).await;
    let (ed, laptop) = me_and_device(&app, &editor).await;
    let secret = issued.body["token"].as_str().unwrap().to_owned();
    let token_id = issued.body["agent_token"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let url = format!("http://{}", app.addr);
    let (id, device) = (vault.clone(), laptop.clone());
    let (merged, on_b) = tokio::task::spawn_blocking(move || {
        let config = tempfile::tempdir().unwrap();
        let agent = ("claude", token_id.as_str(), secret.as_str());
        let a = with_agent_token(&url, &id, &editor, &device, agent, config.path());
        write_as(&a, "a.md", "one\n", &Actor::Cli);
        a.sync().unwrap();
        let b = device_vault(&url, &id, &owner, &desk, false);
        b.sync().unwrap();
        write_as(&a, "a.md", "one\nby the agent\n", &Actor::Agent("claude".into()));
        let held = a.sync().unwrap_err();
        assert!(
            matches!(&held, vault_core::sync::SyncError::Transport(e) if e.is_agent_token_refused()),
            "{held:?}"
        );
        write_as(&b, "a.md", "from b\none\n", &Actor::Cli);
        b.sync().unwrap();
        a.sync().unwrap();
        b.sync().unwrap();
        let text = b.vault().read(&VaultPath::new("a.md").unwrap()).unwrap();
        (text.map(|v| v.content), history_of(&b, "a.md"))
    })
    .await
    .unwrap();
    assert_eq!(merged.as_deref(), Some("from b\none\nby the agent\n"));
    names_claude_beside(&app, &viewer, &vault, "a.md", (&ed, &laptop)).await;
    assert_eq!(
        on_b.last().map(|r| r.coauthors.clone()),
        Some(vec![Actor::Agent("claude".into())])
    );
}
