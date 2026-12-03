// SPDX-License-Identifier: AGPL-3.0-or-later
//! A note's versions and undo over MCP (R-3.10.41, R-3.10.42; docs/proposals/version-history.md
//! step 5, §Q-a 6 (a)): agents read history and versions, and undo or restore only their own
//! changes.

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

mod common;

use common::{err, ok};

use std::path::Path;
use std::sync::Arc;

use jiff::Timestamp;
use serde_json::{Value, json};
use vault_core::history::Actor;
use vault_core::ids::SeededIdGen;
use vault_core::session::Session;
use vault_core::vault::{ContentHash, ManualClock, NativeFs, Vault, VaultConfig, VaultEnv};
use vault_mcp::{McpServer, TOOLS, VaultService};

use common::Client;

const NOW: &str = "2026-11-25T10:00:00Z";

fn env(seed: u64) -> VaultEnv {
    VaultEnv {
        clock: Arc::new(ManualClock::new(NOW.parse::<Timestamp>().unwrap())),
        id_gen: Box::new(SeededIdGen::new(seed)),
    }
}

fn open(dir: &Path, seed: u64) -> Vault {
    Vault::open(Arc::new(NativeFs::new(dir)), env(seed)).unwrap()
}

/// A vault with `Plan.md` and `Notes.md`, written by the user before the agent starts.
fn vault(dir: &Path) {
    Vault::init(
        Arc::new(NativeFs::new(dir)),
        VaultConfig::new("Test vault", "UTC"),
        &Actor::System,
        env(7),
    )
    .unwrap();
    let person = service(dir, 3);
    for (path, text) in [
        ("Plan.md", "# Plan\n\nOne\n"),
        ("Notes.md", "# Notes\n\nAlpha\n"),
    ] {
        person
            .call(
                "write_note",
                json!({ "path": path, "content": text }),
                &Actor::User("ana".into()),
                false,
            )
            .unwrap();
    }
}

/// Another program on the same folder (the person's CLI), called in-process.
fn service(dir: &Path, seed: u64) -> VaultService {
    VaultService::from_session(Session::from_vault("Test vault", open(dir, seed)))
}

async fn connect(dir: &Path, read_only: bool) -> Client {
    common::connect_to(
        McpServer::new(VaultService::new(open(dir, 11)), read_only),
        "claude",
    )
    .await
}

fn read(dir: &Path, path: &str) -> String {
    std::fs::read_to_string(dir.join(path)).unwrap()
}

fn rev(text: &str) -> String {
    ContentHash::of(text.as_bytes()).to_hex()
}

/// The log's line count: what was written.
fn records(dir: &Path) -> usize {
    read(dir, ".allmend/local/history/log.jsonl")
        .lines()
        .count()
}

#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // One scenario: the agent's edits, the person's, every refusal, then its own undo.
async fn r_3_10_42_an_agent_undoes_and_restores_only_its_own_changes_over_mcp() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    let client = connect(dir, false).await;
    // The agent edits Plan.md; the person then edits Notes.md and Plan.md elsewhere.
    ok(
        &client,
        "append_to_note",
        json!({ "path": "Plan.md", "content": "Two (claude)" }),
    )
    .await;
    let person = service(dir, 5);
    let ana = Actor::User("ana".into());
    let w = person
        .call(
            "write_note",
            json!({ "path": "Notes.md", "content": "# Notes\n\nAlpha\nBeta (ana)\n", "expected_rev": rev("# Notes\n\nAlpha\n") }),
            &ana,
            false,
        )
        .unwrap();
    let anas = w["changes"][0]["change"].as_str().unwrap().to_owned();

    // History and versions are readable: its own and the person's.
    let h = ok(&client, "note_history", json!({ "path": "Notes.md" })).await;
    let versions: Vec<&Value> = h["groups"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|g| g["versions"].as_array().unwrap())
        .collect();
    assert_eq!(versions.len(), 2, "{h}");
    assert_eq!(versions[0]["actor"], "user:ana");
    let first = versions[1]["change"].as_str().unwrap().to_owned();
    let v = ok(
        &client,
        "read_version",
        json!({ "path": "Notes.md", "change": first }),
    )
    .await;
    assert_eq!(v["text"], "# Notes\n\nAlpha\n");
    assert_eq!(
        v["compare"].as_array().unwrap().last().unwrap()["kind"],
        "added"
    );

    // Every route to the person's change is refused, and nothing is written.
    let before = records(dir);
    let e = err(&client, "undo", json!({ "changes": [anas] })).await;
    assert_eq!(e["code"], "not_permitted", "{e}");
    assert_eq!(e["data"]["actor"], "user:ana");
    let e = err(
        &client,
        "undo",
        json!({ "since": NOW, "actor": "user:ana", "dry_run": true }),
    )
    .await;
    assert_eq!(e["code"], "not_permitted", "{e}");
    assert_eq!(e["data"]["actor"], "user:ana", "{e}");
    let e = err(
        &client,
        "undo",
        json!({ "since": NOW, "actor_kind": "people" }),
    )
    .await;
    assert_eq!(e["code"], "not_permitted", "{e}");
    assert_eq!(e["data"]["actor"], "people", "{e}");
    let notes = read(dir, "Notes.md");
    let e = err(
        &client,
        "restore_version",
        json!({ "path": "Notes.md", "change": first, "expected_rev": rev(&notes) }),
    )
    .await;
    assert_eq!(e["code"], "not_permitted", "{e}");
    // The CLI's `allmend undo <change> --as agent:claude` takes the same path.
    let id = vault_core::history::ChangeId::parse(&anas).unwrap();
    assert_eq!(
        person
            .undo(&id, &Actor::Agent("Claude".into()))
            .unwrap_err()
            .code,
        "not_permitted"
    );
    assert_eq!(records(dir), before);
    assert_eq!(read(dir, "Notes.md"), "# Notes\n\nAlpha\nBeta (ana)\n");

    // A restore needs the rev it read while the note exists.
    let e = err(
        &client,
        "restore_version",
        json!({ "path": "Notes.md", "change": first }),
    )
    .await;
    assert_eq!(e["code"], "rev_mismatch", "{e}");

    // Its own: a dry run, then the undo since the time, the person's edits untouched.
    let dry = ok(&client, "undo", json!({ "since": NOW, "dry_run": true })).await;
    assert_eq!(dry["undone"].as_array().unwrap().len(), 1, "{dry}");
    assert_eq!(dry["undone"][0]["actor"], "agent:claude");
    assert_eq!(records(dir), before, "a dry run writes nothing");
    let run = ok(
        &client,
        "undo",
        json!({ "since": NOW, "until": dry["until"] }),
    )
    .await;
    assert_eq!(run["undone"][0]["path"], "Plan.md", "{run}");
    assert_eq!(run["skipped"], json!([]));
    assert_eq!(read(dir, "Plan.md"), "# Plan\n\nOne\n");
    assert_eq!(read(dir, "Notes.md"), "# Notes\n\nAlpha\nBeta (ana)\n");
    let undo = run["undone"][0]["undo"].as_str().unwrap().to_owned();
    // Its own undo by id: the agent's text is back.
    let again = ok(&client, "undo", json!({ "changes": [undo] })).await;
    assert_eq!(again["undone"].as_array().unwrap().len(), 1, "{again}");
    assert_eq!(read(dir, "Plan.md"), "# Plan\n\nOne\nTwo (claude)\n");
    let e = err(&client, "undo", json!({ "changes": [], "since": NOW })).await;
    assert_eq!(e["code"], "invalid_input");
    // `until`, `actor` and `actor_kind` go with `since` only.
    for extra in [
        json!({ "until": NOW }),
        json!({ "actor": "agent:claude" }),
        json!({ "actor_kind": "agents" }),
    ] {
        let mut args = json!({ "changes": [undo] });
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let e = err(&client, "undo", args).await;
        assert_eq!(e["code"], "invalid_input", "{extra}: {e}");
    }
    assert_eq!(read(dir, "Plan.md"), "# Plan\n\nOne\nTwo (claude)\n");
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_10_42_an_agent_restores_and_brings_back_its_own_deleted_note() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    let client = connect(dir, false).await;
    ok(
        &client,
        "write_note",
        json!({ "path": "Draft.md", "content": "# Draft\n\nFirst\n" }),
    )
    .await;
    let text = read(dir, "Draft.md");
    ok(
        &client,
        "write_note",
        json!({ "path": "Draft.md", "content": "# Draft\n\nSecond\n", "expected_rev": rev(&text) }),
    )
    .await;
    let one = ok(
        &client,
        "note_history",
        json!({ "path": "Draft.md", "limit": 1 }),
    )
    .await;
    assert_eq!(
        one["groups"][0]["versions"].as_array().unwrap().len(),
        1,
        "{one}"
    );
    assert_eq!(one["more"], true, "{one}");
    let h = ok(&client, "note_history", json!({ "path": "Draft.md" })).await;
    assert_eq!(h["more"], false, "{h}");
    let oldest = h["groups"][0]["versions"][1]["change"]
        .as_str()
        .unwrap()
        .to_owned();
    let now = read(dir, "Draft.md");
    let r = ok(
        &client,
        "restore_version",
        json!({ "path": "Draft.md", "change": oldest, "expected_rev": rev(&now) }),
    )
    .await;
    assert!(r["change"].is_string(), "{r}");
    assert_eq!(r["created"], Value::Null, "{r}");
    assert_eq!(read(dir, "Draft.md"), "# Draft\n\nFirst\n");
    assert_eq!(r["files"][0]["path"], "Draft.md", "{r}");
    assert_eq!(r["files"][0]["rev"], rev("# Draft\n\nFirst\n"), "{r}");
    // The agent deletes Draft.md (through its CLI) and brings it back, with no rev to give.
    let person = service(dir, 5);
    person
        .session()
        .apply_ops(
            &[vault_core::session::api::Op::DeleteNote {
                path: vault_core::paths::VaultPath::new("Draft.md").unwrap(),
            }],
            &Actor::Agent("claude".into()),
        )
        .unwrap();
    let gone = ok(&client, "deleted_notes", json!({})).await;
    assert_eq!(gone["notes"][0]["path"], "Draft.md", "{gone}");
    let delete = gone["notes"][0]["change"].as_str().unwrap().to_owned();
    let r = ok(
        &client,
        "restore_version",
        json!({ "path": "Draft.md", "change": delete }),
    )
    .await;
    assert_eq!(r["created"], "Draft.md", "{r}");
    let back = read(dir, "Draft.md");
    assert_eq!(back, "# Draft\n\nFirst\n");
    assert_eq!(r["files"][0]["path"], "Draft.md", "{r}");
    assert_eq!(r["files"][0]["rev"], rev(&back), "{r}");
    // The person deletes a note of theirs; the agent sees it but can't bring it back.
    person
        .session()
        .apply_ops(
            &[vault_core::session::api::Op::DeleteNote {
                path: vault_core::paths::VaultPath::new("Plan.md").unwrap(),
            }],
            &Actor::User("ana".into()),
        )
        .unwrap();
    let gone = ok(&client, "deleted_notes", json!({})).await;
    assert_eq!(gone["notes"][0]["path"], "Plan.md", "{gone}");
    let delete = gone["notes"][0]["change"].as_str().unwrap().to_owned();
    let e = err(
        &client,
        "restore_version",
        json!({ "path": "Plan.md", "change": delete }),
    )
    .await;
    assert_eq!(e["code"], "not_permitted", "{e}");
    assert!(!dir.join("Plan.md").exists());
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_10_42_a_read_only_server_reads_history_and_refuses_undo_and_restore() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    let client = connect(dir, true).await;
    let names: Vec<String> = client
        .list_all_tools()
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.name.into_owned())
        .collect();
    for read in ["note_history", "read_version", "deleted_notes"] {
        assert!(names.iter().any(|n| n == read), "{read}");
    }
    for write in ["undo", "restore_version"] {
        assert!(!names.iter().any(|n| n == write), "{write}");
        assert!(!TOOLS.iter().find(|t| t.name == write).unwrap().read_only);
    }
    let before = records(dir);
    assert_eq!(
        err(&client, "undo", json!({ "since": NOW })).await["code"],
        "read_only"
    );
    assert_eq!(records(dir), before);
    ok(&client, "note_history", json!({ "path": "Plan.md" })).await;
    assert_eq!(
        err(&client, "note_history", json!({ "path": "Nowhere.md" })).await["code"],
        "not_found"
    );
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_10_41_a_version_history_no_longer_holds_is_unavailable_over_mcp() {
    // R-3.3.40: `unavailable` is its own code, not `vault_error`.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    let client = connect(dir, false).await;
    let first = "# Draft\n\nFirst\n";
    let w = ok(
        &client,
        "write_note",
        json!({ "path": "Draft.md", "content": first }),
    )
    .await;
    let written = w["changes"][0]["change"].as_str().unwrap().to_owned();
    let w = ok(
        &client,
        "write_note",
        json!({ "path": "Draft.md", "content": "# Draft\n\nSecond\n", "expected_rev": rev(first) }),
    )
    .await;
    let second = w["changes"][0]["change"].as_str().unwrap().to_owned();
    // History past its bound: the first text's blob is gone.
    let blob = vault_core::history::blob_path(&ContentHash::of(first.as_bytes()));
    std::fs::remove_file(dir.join(blob.as_str())).unwrap();
    let before = records(dir);
    let e = err(
        &client,
        "read_version",
        json!({ "path": "Draft.md", "change": written }),
    )
    .await;
    assert_eq!(e["code"], "unavailable", "{e}");
    let now = read(dir, "Draft.md");
    let e = err(
        &client,
        "restore_version",
        json!({ "path": "Draft.md", "change": written, "expected_rev": rev(&now) }),
    )
    .await;
    assert_eq!(e["code"], "unavailable", "{e}");
    let u = client_undo(&client, &second).await;
    assert_eq!(u, "unavailable");
    assert_eq!(records(dir), before);
    assert_eq!(read(dir, "Draft.md"), now);
    client.cancel().await.unwrap();
}

/// `undo {changes:[change]}` of a change whose earlier text is gone: the code it is refused
/// with, as an error or as the reason it was skipped.
async fn client_undo(client: &Client, change: &str) -> String {
    let (failed, v) = common::call(client, "undo", json!({ "changes": [change] })).await;
    if failed {
        return v["error"]["code"].as_str().unwrap().to_owned();
    }
    v["skipped"][0]["reason"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}
