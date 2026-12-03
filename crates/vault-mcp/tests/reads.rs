// SPDX-License-Identifier: AGPL-3.0-or-later
//! The read log over stdio (R-3.3.97), through an rmcp client in process, against a vault in a
//! temporary folder: an agent's successful reads are noted with the task its instance holds, a
//! person's and a failed or writing call's are not, the switch turns it off, and a folder that
//! can't be written costs one warning per run.

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

mod common;
mod stdio;

use std::path::Path;

use rmcp::model::CallToolRequestParams;
use serde_json::{Value, json};
use vault_core::history::Actor;
use vault_core::vault::reads::{self, ReadKind};
use vault_core::vault::{NativeFs, Vault};
use vault_mcp::{McpServer, VaultService};

/// A vault in `dir` holding a plan with two tasks and a note.
fn vault(dir: &Path) -> Vault {
    let plan = "# Plan\n\n- [ ] Book the venue @assign(agent:helper) @id(t-book)\n- [ ] Other @id(t-othr)\n\nSee [[Venues]].\n";
    stdio::vault_in(
        dir,
        "UTC",
        &[("Plan.md", plan), ("Venues.md", "# Venues\n\nThe barn.\n")],
    )
    .0
}

async fn call(client: &common::Client, name: &str, args: Value) -> bool {
    let Value::Object(map) = args else {
        panic!("arguments must be an object")
    };
    let r = client
        .call_tool(CallToolRequestParams::new(name.to_owned()).with_arguments(map))
        .await
        .unwrap();
    r.is_error != Some(true)
}

/// A logged read as `(kind, path, id, task)`.
type Logged = (ReadKind, Option<String>, Option<String>, Option<String>);

fn logged(dir: &Path) -> Vec<Logged> {
    reads::recent(&NativeFs::new(dir), stdio::NOW.parse().unwrap())
        .into_iter()
        .map(|r| (r.kind, r.path, r.id, r.task))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_97_an_agents_reads_are_noted_with_the_task_it_holds() {
    stdio::logs();
    let dir = tempfile::tempdir().unwrap();
    let client =
        stdio::helper_client(VaultService::new(vault(dir.path())).with_instance("one")).await;
    // Before any claim: no task.
    assert!(call(&client, "get_task", json!({ "id": "t-othr" })).await);
    assert!(call(&client, "claim_task", json!({ "id": "t-book" })).await);
    assert!(call(&client, "get_task_context", json!({ "id": "t-book" })).await);
    assert!(call(&client, "read_note", json!({ "path": "Venues.md" })).await);
    assert!(call(&client, "get_backlinks", json!({ "path": "Venues.md" })).await);
    // Not reads, or not answered: not noted.
    assert!(!call(&client, "read_note", json!({ "path": "Missing.md" })).await);
    assert!(call(&client, "search", json!({ "query": "barn" })).await);
    assert!(
        call(
            &client,
            "append_to_note",
            json!({ "path": "Venues.md", "content": "Booked.\n" })
        )
        .await
    );
    let t = |s: &str| Some(s.to_owned());
    assert_eq!(
        logged(dir.path()),
        [
            (ReadKind::Task, None, t("t-othr"), None),
            (ReadKind::Context, None, t("t-book"), t("t-book")),
            (ReadKind::Note, t("Venues.md"), None, t("t-book")),
            (ReadKind::Backlinks, t("Venues.md"), None, t("t-book")),
        ]
    );
    // Only paths and ids: no note's text in the file.
    let text =
        std::fs::read_to_string(dir.path().join(".allmend/local/reads/2026-11-25.jsonl")).unwrap();
    assert!(!text.contains("barn"), "{text}");
    assert!(text.contains("\"actor\":\"agent:helper\""), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_97_a_read_is_noted_by_what_the_tool_resolved_not_as_asked() {
    // R-3.3.97: the task's id and the note's path, however the agent named them.
    stdio::logs();
    let dir = tempfile::tempdir().unwrap();
    let v = vault(dir.path());
    std::fs::write(
        dir.path().join("Barns.md"),
        "---\nid: n-barn\n---\n# Barns\n",
    )
    .unwrap();
    let client = stdio::helper_client(VaultService::new(v)).await;
    assert!(call(&client, "get_task", json!({ "id": "@t-othr" })).await);
    assert!(call(&client, "get_task_context", json!({ "id": " t-book " })).await);
    assert!(call(&client, "get_backlinks", json!({ "id": "n-barn" })).await);
    assert!(call(&client, "get_backlinks", json!({ "id": "@t-book" })).await);
    // A path in another Unicode form (decomposed, as macOS gives it) is noted in its normal one.
    std::fs::write(dir.path().join("Caf\u{e9}.md"), "# Caf\u{e9}\n").unwrap();
    assert!(
        call(
            &client,
            "get_backlinks",
            json!({ "path": "Cafe\u{301}.md" })
        )
        .await
    );
    // Read while holding no task.
    let of_task = |kind, id: &str| (kind, None, Some(id.to_owned()), None);
    let of_note = |path: &str| (ReadKind::Backlinks, Some(path.to_owned()), None, None);
    assert_eq!(
        logged(dir.path()),
        [
            of_task(ReadKind::Task, "t-othr"),
            of_task(ReadKind::Context, "t-book"),
            of_note("Barns.md"),
            of_task(ReadKind::Backlinks, "t-book"),
            of_note("Caf\u{e9}.md"),
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_97_a_persons_reads_and_reads_while_off_are_not_noted() {
    stdio::logs();
    let dir = tempfile::tempdir().unwrap();
    let server = McpServer::stdio(
        VaultService::new(vault(dir.path())),
        false,
        Some(Actor::User("sam".into())),
    );
    let client = common::connect_to(server, "some client").await;
    assert!(call(&client, "read_note", json!({ "path": "Venues.md" })).await);
    assert_eq!(logged(dir.path()), []);

    let dir = tempfile::tempdir().unwrap();
    let v = vault(dir.path());
    reads::set_enabled(&NativeFs::new(dir.path()), false).unwrap();
    let client = stdio::helper_client(VaultService::new(v)).await;
    assert!(call(&client, "read_note", json!({ "path": "Venues.md" })).await);
    assert_eq!(logged(dir.path()), []);
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_97_a_folder_that_cannot_be_written_costs_one_warning_per_run() {
    let logs = stdio::logs();
    let dir = tempfile::tempdir().unwrap();
    let v = vault(dir.path());
    // The day file can't be written: a folder stands where it would be.
    std::fs::create_dir_all(dir.path().join(".allmend/local/reads/2026-11-25.jsonl")).unwrap();
    let client = stdio::helper_client(VaultService::new(v)).await;
    for _ in 0..3 {
        assert!(
            call(&client, "read_note", json!({ "path": "Venues.md" })).await,
            "the read itself works"
        );
    }
    test_support::assert_one_warning(&logs.text(), "could not note what the agent read");
}
