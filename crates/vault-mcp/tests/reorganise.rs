// SPDX-License-Identifier: AGPL-3.0-or-later
//! Reorganising a vault over MCP (R-3.3.124, R-3.3.125; docs/proposals/reorganising-notes.md):
//! `move_path` and `delete_path` for notes, other files and folders, `delete_path` with
//! `redirect_to` for merging notes, through an rmcp client against a vault on the real
//! filesystem.

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

mod common;

use common::{err, ok};

use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use vault_core::history::Actor;
use vault_core::vault::{ContentHash, NativeFs, Vault, VaultConfig, VaultEnv};
use vault_mcp::{McpServer, TOOLS, VaultService};

fn env(seed: u64) -> VaultEnv {
    common::env_at("2026-12-08T10:00:00Z", seed)
}

/// A vault with a few notes, a folder and a file, written before the agent starts.
fn vault(dir: &Path) {
    Vault::init(
        Arc::new(NativeFs::new(dir)),
        VaultConfig::new("Reorg", "UTC"),
        &Actor::System,
        env(1),
    )
    .unwrap();
    for (path, text) in [
        ("Inbox/Draft.md", "# Draft\n\nIdeas.\n"),
        ("Plans/Roadmap.md", "# Roadmap\n"),
        (
            "Home.md",
            "# Home\n\n[[Draft]] [[Inbox/Draft#Ideas]] ![[scan.pdf]] [[Old/a]]\n",
        ),
        ("Old/a.md", "# A\n"),
        ("Old/deep/b.md", "# B\n"),
    ] {
        let p = dir.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    std::fs::write(dir.join("Inbox/scan.pdf"), b"%PDF").unwrap();
}

fn server(dir: &Path, read_only: bool) -> McpServer {
    let v = Vault::open(Arc::new(NativeFs::new(dir)), env(2)).unwrap();
    McpServer::new(VaultService::new(v), read_only)
}

fn read(dir: &Path, path: &str) -> String {
    std::fs::read_to_string(dir.join(path)).unwrap()
}

/// The actor and stated model of the history record `id`.
fn recorded(dir: &Path, id: &Value) -> Value {
    std::fs::read_to_string(dir.join(".allmend/local/history/log.jsonl"))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .find(|r| r["id"] == *id)
        .map_or_else(
            || panic!("no record {id}"),
            |r| json!([r["actor"], r["agent"]["model"]]),
        )
}

/// The change ids of a tool's result, newest first, as `undo` takes them.
fn changes_newest_first(v: &Value) -> Vec<Value> {
    let mut ids: Vec<Value> = v["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["change"].clone())
        .collect();
    ids.reverse();
    ids
}

#[test]
fn r_3_3_124_both_tools_are_write_tools_marked_destructive() {
    for name in ["move_path", "delete_path"] {
        let spec = TOOLS.iter().find(|t| t.name == name).unwrap();
        assert!(!spec.read_only && spec.destructive, "{name}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_124_move_path_moves_notes_files_and_folders_with_their_links() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    let client = common::connect_to(server(dir, false), "claude-code").await;
    ok(&client, "set_model", json!({ "model": "claude-opus-4-5" })).await;
    // A note: moved and renamed in one call, into folders that don't exist yet.
    let v = ok(
        &client,
        "move_path",
        json!({ "from": "Inbox/Draft.md", "to": "Areas/2027/Ideas.md" }),
    )
    .await;
    assert_eq!(v["from"], "Inbox/Draft.md");
    assert_eq!(v["path"], "Areas/2027/Ideas.md");
    let mut ids = changes_newest_first(&v);
    let changes = v["changes"].as_array().unwrap();
    assert!(changes.len() >= 2, "{v}");
    assert!(changes.iter().all(|c| c["change"].is_string()), "{v}");
    assert_eq!(
        read(dir, "Home.md"),
        "# Home\n\n[[Ideas]] [[Areas/2027/Ideas#Ideas]] ![[scan.pdf]] [[Old/a]]\n"
    );
    assert!(!dir.join("Inbox/Draft.md").exists());
    // A file: its embed follows.
    let v = ok(
        &client,
        "move_path",
        json!({ "from": "Inbox/scan.pdf", "to": "Files/receipt.pdf" }),
    )
    .await;
    assert_eq!(v["path"], "Files/receipt.pdf");
    ids.extend(changes_newest_first(&v));
    assert!(read(dir, "Home.md").contains("![[receipt.pdf]]"));
    // A folder, with everything in it.
    let v = ok(
        &client,
        "move_path",
        json!({ "from": "Old", "to": "Archive/Old" }),
    )
    .await;
    assert_eq!(v["changes"].as_array().unwrap().len(), 3, "{v}");
    assert_eq!(read(dir, "Archive/Old/deep/b.md"), "# B\n");
    assert!(read(dir, "Home.md").contains("[[Archive/Old/a]]"));
    // Every change is the agent's, with the model it stated (R-3.3.111, R-3.3.112).
    ids.extend(changes_newest_first(&v));
    for id in &ids {
        assert_eq!(
            recorded(dir, id),
            json!(["agent:claude-code", "claude-opus-4-5"]),
            "{id}"
        );
    }
    // Undoing the folder move's changes newest first puts it back.
    ok(
        &client,
        "undo",
        json!({ "changes": changes_newest_first(&v) }),
    )
    .await;
    assert_eq!(read(dir, "Old/deep/b.md"), "# B\n");
    assert!(read(dir, "Home.md").contains("[[Old/a]]"));
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_124_move_path_refuses_without_writing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    let client = common::connect_to(server(dir, false), "claude-code").await;
    let home = read(dir, "Home.md");
    for (args, code) in [
        (
            json!({ "from": "Inbox/Draft.md", "to": "Plans/Roadmap.md" }),
            "conflict",
        ),
        (
            json!({ "from": "Inbox/Draft.md", "to": "Inbox/Draft.txt" }),
            "invalid_input",
        ),
        (
            json!({ "from": "Inbox/scan.pdf", "to": "scan.md" }),
            "invalid_input",
        ),
        (
            json!({ "from": "Inbox/Draft.md", "to": "a:b.md" }),
            "invalid_input",
        ),
        (
            json!({ "from": "Inbox/Draft.md", "to": ".hidden/x.md" }),
            "invalid_input",
        ),
        (
            json!({ "from": "Old", "to": "Old/inside" }),
            "invalid_input",
        ),
        (json!({ "from": "Nothing.md", "to": "x.md" }), "not_found"),
        (
            json!({ "from": "Inbox/Draft.md", "to": "x.md", "extra": 1 }),
            "invalid_input",
        ),
        (
            json!({ "from": "Inbox/Draft.md", "to": "x.md", "expected_rev": ContentHash::of(b"other").to_hex() }),
            "rev_mismatch",
        ),
        (
            json!({ "from": "Old", "to": "New", "expected_rev": ContentHash::of(b"x").to_hex() }),
            "invalid_input",
        ),
    ] {
        let e = err(&client, "move_path", args.clone()).await;
        assert_eq!(e["code"], code, "{args}: {e}");
    }
    assert_eq!(read(dir, "Home.md"), home);
    assert!(dir.join("Inbox/Draft.md").exists() && dir.join("Old/a.md").exists());
    // With the rev it read, the move goes ahead.
    let rev = ok(&client, "read_note", json!({ "path": "Inbox/Draft.md" })).await["rev"].clone();
    ok(
        &client,
        "move_path",
        json!({ "from": "Inbox/Draft.md", "to": "Draft.md", "expected_rev": rev }),
    )
    .await;
    assert!(dir.join("Draft.md").exists());
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_125_delete_path_deletes_through_history_and_folders_need_recursive() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    let client = common::connect_to(server(dir, false), "claude-code").await;
    let e = err(&client, "delete_path", json!({ "path": "Old" })).await;
    assert_eq!(e["code"], "invalid_input", "{e}");
    assert!(dir.join("Old/a.md").exists());
    let v = ok(
        &client,
        "delete_path",
        json!({ "path": "Old", "recursive": true }),
    )
    .await;
    assert_eq!(v["path"], "Old");
    assert_eq!(v["changes"].as_array().unwrap().len(), 2, "{v}");
    assert!(!dir.join("Old/a.md").exists() && !dir.join("Old/deep/b.md").exists());
    ok(
        &client,
        "undo",
        json!({ "changes": changes_newest_first(&v) }),
    )
    .await;
    assert_eq!(read(dir, "Old/deep/b.md"), "# B\n");
    // `expected_rev`: a stale one is `rev_mismatch`, one on a folder `invalid_input`, and
    // nothing is deleted.
    for (args, code) in [
        (
            json!({ "path": "Inbox/Draft.md", "expected_rev": ContentHash::of(b"other").to_hex() }),
            "rev_mismatch",
        ),
        (
            json!({ "path": "Old", "recursive": true, "expected_rev": ContentHash::of(b"x").to_hex() }),
            "invalid_input",
        ),
    ] {
        let e = err(&client, "delete_path", args.clone()).await;
        assert_eq!(e["code"], code, "{args}: {e}");
    }
    assert!(dir.join("Inbox/Draft.md").exists() && dir.join("Old/a.md").exists());
    // A note, with the rev it read: its links are left as written; `deleted_notes` lists it.
    let rev = ok(&client, "read_note", json!({ "path": "Inbox/Draft.md" })).await["rev"].clone();
    let v = ok(
        &client,
        "delete_path",
        json!({ "path": "Inbox/Draft.md", "expected_rev": rev }),
    )
    .await;
    assert!(!dir.join("Inbox/Draft.md").exists());
    assert!(read(dir, "Home.md").contains("[[Draft]]"));
    let listed = ok(&client, "deleted_notes", json!({})).await;
    assert!(listed.to_string().contains("Inbox/Draft.md"), "{listed}");
    ok(
        &client,
        "undo",
        json!({ "changes": changes_newest_first(&v) }),
    )
    .await;
    assert_eq!(read(dir, "Inbox/Draft.md"), "# Draft\n\nIdeas.\n");
    // A file.
    ok(&client, "delete_path", json!({ "path": "Inbox/scan.pdf" })).await;
    assert!(!dir.join("Inbox/scan.pdf").exists());
    assert_eq!(
        err(&client, "delete_path", json!({ "path": "Inbox/scan.pdf" })).await["code"],
        "not_found"
    );
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_125_merging_notes_points_every_link_at_the_kept_note() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    let client = common::connect_to(server(dir, false), "claude-code").await;
    // The agent moves the text it keeps, then deletes the other note pointing its links on.
    ok(
        &client,
        "append_to_note",
        json!({ "path": "Plans/Roadmap.md", "content": "Ideas.", "heading": "Ideas" }),
    )
    .await;
    let e = err(
        &client,
        "delete_path",
        json!({ "path": "Inbox/Draft.md", "redirect_to": "Missing.md" }),
    )
    .await;
    assert_eq!(e["code"], "not_found", "{e}");
    let e = err(
        &client,
        "delete_path",
        json!({ "path": "Old", "recursive": true, "redirect_to": "Plans/Roadmap.md" }),
    )
    .await;
    assert_eq!(e["code"], "invalid_input", "{e}");
    let v = ok(
        &client,
        "delete_path",
        json!({ "path": "Inbox/Draft.md", "redirect_to": "Plans/Roadmap.md" }),
    )
    .await;
    assert!(!dir.join("Inbox/Draft.md").exists());
    assert_eq!(
        read(dir, "Home.md"),
        "# Home\n\n[[Roadmap]] [[Roadmap#Ideas]] ![[scan.pdf]] [[Old/a]]\n"
    );
    ok(
        &client,
        "undo",
        json!({ "changes": changes_newest_first(&v) }),
    )
    .await;
    assert_eq!(
        read(dir, "Home.md"),
        "# Home\n\n[[Draft]] [[Inbox/Draft#Ideas]] ![[scan.pdf]] [[Old/a]]\n"
    );
    assert_eq!(read(dir, "Inbox/Draft.md"), "# Draft\n\nIdeas.\n");
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_124_a_read_only_server_refuses_both_without_writing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    let client = common::connect_to(server(dir, true), "viewer").await;
    let names: Vec<String> = client
        .list_all_tools()
        .await
        .unwrap()
        .iter()
        .map(|t| t.name.to_string())
        .collect();
    assert!(!names.iter().any(|n| n == "move_path" || n == "delete_path"));
    let e = err(
        &client,
        "move_path",
        json!({ "from": "Inbox/Draft.md", "to": "x.md" }),
    )
    .await;
    assert_eq!(e["code"], "read_only");
    let e = err(&client, "delete_path", json!({ "path": "Inbox/Draft.md" })).await;
    assert_eq!(e["code"], "read_only");
    assert!(dir.join("Inbox/Draft.md").exists());
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_124_write_note_into_a_new_folder_makes_the_folder() {
    // No folder tool is needed: a note written to a new path makes its folders.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    let client = common::connect_to(server(dir, false), "claude-code").await;
    ok(
        &client,
        "write_note",
        json!({ "path": "New/Folder/x.md", "content": "# X\n" }),
    )
    .await;
    assert_eq!(read(dir, "New/Folder/x.md"), "# X\n");
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_124_the_views_and_attachments_folders_are_refused_what_is_in_them_is_not() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    std::fs::create_dir_all(dir.join("views")).unwrap();
    std::fs::write(dir.join("views/Mine.md"), "# Mine\n").unwrap();
    std::fs::create_dir_all(dir.join("attachments")).unwrap();
    std::fs::write(dir.join("attachments/photo.png"), b"png").unwrap();
    let client = common::connect_to(server(dir, false), "claude-code").await;
    for (folder, names) in [("views", "views folder"), ("attachments", "`attachments`")] {
        let e = err(
            &client,
            "move_path",
            json!({ "from": folder, "to": "Elsewhere" }),
        )
        .await;
        assert_eq!(e["code"], "invalid_input", "{e}");
        assert!(e["message"].as_str().unwrap().contains(names), "{e}");
        let e = err(
            &client,
            "delete_path",
            json!({ "path": folder, "recursive": true }),
        )
        .await;
        assert_eq!(e["code"], "invalid_input", "{e}");
        assert!(e["message"].as_str().unwrap().contains(names), "{e}");
    }
    assert!(dir.join("views/Mine.md").exists() && dir.join("attachments/photo.png").exists());
    ok(
        &client,
        "move_path",
        json!({ "from": "views/Mine.md", "to": "views/Ours.md" }),
    )
    .await;
    ok(
        &client,
        "delete_path",
        json!({ "path": "attachments/photo.png" }),
    )
    .await;
    assert!(dir.join("views/Ours.md").exists() && !dir.join("attachments/photo.png").exists());
    client.cancel().await.unwrap();
}
