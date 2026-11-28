//! The MCP server through an rmcp client, in process, against a vault in a temporary folder on
//! the real filesystem. Each test names the `docs/SPEC.md` 3.3 rules it pins.

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

mod common;

use std::path::Path;
use std::sync::Arc;

use jiff::Timestamp;
use rmcp::RoleClient;
use rmcp::model::{
    CallToolRequestParams, ClientConfig, GetPromptRequestParams, ReadResourceRequestParams,
    ResourceContents,
};
use rmcp::service::RunningService;
use serde_json::{Value, json};
use vault_core::history::Actor;
use vault_core::ids::SeededIdGen;
use vault_core::vault::{ManualClock, NativeFs, Vault, VaultConfig, VaultEnv};
use vault_mcp::{McpServer, TOOLS, VaultService};

type Client = RunningService<RoleClient, ClientConfig>;

const PROJECT: &str = "---\ntype: project\nkey: web\n---\n# Website relaunch\n\n## Tasks\n- [ ] Pick a CMS @due(2026-11-26) @id(t-1a2b)\n  Compare two options.\n";
const DAILY: &str = "# Daily\n- [ ] Call Sam about [[Website relaunch]] @p(high) @zz(keep) @id(t-0001)\n- [ ] Weekly sync @every(monday) @due(2026-11-23) @id(t-0002)\n\nSee [[@t-1a2b]].\n";

/// The tests' "now".
const NOW: &str = "2026-11-25T10:00:00Z";

/// A fixed clock and seeded ids.
fn env(seed: u64) -> VaultEnv {
    let clock = ManualClock::new(NOW.parse::<Timestamp>().unwrap());
    let id_gen = SeededIdGen::new(seed);
    VaultEnv {
        clock: Arc::new(clock),
        id_gen: Box::new(id_gen),
    }
}

fn vault(dir: &Path) -> Vault {
    let v = Vault::init(
        Arc::new(NativeFs::new(dir)),
        VaultConfig::new("Test vault", "Europe/London"),
        &Actor::System,
        env(7),
    )
    .unwrap();
    // A folder project (R-3.1.36): single-note projects are gone
    // (docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md).
    std::fs::create_dir_all(dir.join("projects/Website relaunch")).unwrap();
    std::fs::write(dir.join("projects/Website relaunch/index.md"), PROJECT).unwrap();
    std::fs::create_dir_all(dir.join("daily")).unwrap();
    std::fs::write(dir.join("daily/2026-11-25.md"), DAILY).unwrap();
    v
}

async fn connect(dir: &Path, read_only: bool) -> Client {
    common::connect_to(
        McpServer::new(VaultService::new(vault_open(dir)), read_only),
        "test agent",
    )
    .await
}

fn vault_open(dir: &Path) -> Vault {
    Vault::open(Arc::new(NativeFs::new(dir)), env(11)).unwrap()
}

/// Calls a tool; returns whether it failed and its structured result.
async fn call(client: &Client, name: &str, args: Value) -> (bool, Value) {
    let Value::Object(map) = args else {
        panic!("arguments must be an object")
    };
    let r = client
        .call_tool(CallToolRequestParams::new(name.to_owned()).with_arguments(map))
        .await
        .unwrap();
    (
        r.is_error == Some(true),
        r.structured_content.unwrap_or(Value::Null),
    )
}

async fn ok(client: &Client, name: &str, args: Value) -> Value {
    let (failed, v) = call(client, name, args).await;
    assert!(!failed, "{name} failed: {v}");
    v
}

async fn err(client: &Client, name: &str, args: Value) -> Value {
    let (failed, v) = call(client, name, args).await;
    assert!(failed, "{name} should fail: {v}");
    v["error"].clone()
}

fn read(dir: &Path, path: &str) -> String {
    std::fs::read_to_string(dir.join(path)).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // One scenario: every tool in turn on one vault, each step using the last.
async fn r_3_3_40_every_tool_through_mcp() {
    // R-3.3.40 R-3.3.41 R-3.3.43 R-3.3.44 R-3.3.45
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    let client = connect(dir, false).await;
    let tools = client.list_all_tools().await.unwrap();
    assert_eq!(tools.len(), TOOLS.len());
    let create = tools.iter().find(|t| t.name == "create_task").unwrap();
    assert!(
        create
            .input_schema
            .get("properties")
            .unwrap()
            .get("text")
            .is_some()
    );

    let v = ok(&client, "list_vaults", json!({})).await;
    assert_eq!(v["vaults"][0]["name"], "Test vault");

    let v = ok(
        &client,
        "query_tasks",
        json!({"query": "is:open", "sort": "due", "limit": 2}),
    )
    .await;
    assert_eq!(v["total"], 3);
    assert_eq!(v["tasks"].as_array().unwrap().len(), 2);
    assert_eq!(v["tasks"][0]["id"], "t-0002");
    let v = err(&client, "query_tasks", json!({"query": "due:<<"})).await;
    assert_eq!(v["code"], "invalid_query");

    let v = ok(&client, "get_task", json!({"id": "t-1a2b"})).await;
    assert_eq!(v["task"]["title"], "Pick a CMS");
    assert_eq!(v["task"]["description"][0]["text"], "Compare two options.");
    assert_eq!(v["project"]["key"], "web");
    assert_eq!(v["backlinks"].as_array().unwrap().len(), 1);
    let project_rev = v["rev"].as_str().unwrap().to_owned();
    assert_eq!(
        err(&client, "get_task", json!({"id": "t-zzzz"})).await["code"],
        "not_found"
    );
    assert_eq!(
        err(&client, "get_task", json!({"id": "nope"})).await["code"],
        "invalid_input"
    );

    // create_task: tokens in the text, fields, targets.
    let v = ok(&client, "create_task", json!({"text": "Draft copy #writing @due(2026-11-28)", "fields": {"p": "medium", "waiting": true, "est": 30}})).await;
    let new_id = v["task_id"].as_str().unwrap().to_owned();
    assert_eq!(
        read(dir, "Inbox.md"),
        format!(
            "# Inbox\n- [ ] Draft copy #writing @due(2026-11-28) @p(medium) @est(30) @id({new_id}) @waiting\n"
        )
    );
    let v = ok(
        &client,
        "create_task",
        json!({"text": "Host", "project": "web"}),
    )
    .await;
    assert!(
        read(dir, "projects/Website relaunch/index.md").contains(&format!(
            "  Compare two options.\n- [ ] Host @id({})\n",
            v["task_id"].as_str().unwrap()
        ))
    );
    ok(
        &client,
        "create_task",
        json!({"text": "Sub", "under": "t-1a2b"}),
    )
    .await;
    assert!(read(dir, "projects/Website relaunch/index.md").contains("\n  - [ ] Sub @id("));
    // R-3.3.45: `project` also names a project by its folder name or title, ignoring case and
    // accents.
    for name in ["website RELAUNCH", "Wébsite Relaunch"] {
        let v = ok(
            &client,
            "create_task",
            json!({"text": format!("By {name}"), "project": name}),
        )
        .await;
        assert!(
            read(dir, "projects/Website relaunch/index.md").contains(&format!(
                "- [ ] By {name} @id({})\n",
                v["task_id"].as_str().unwrap()
            )),
            "{name}"
        );
    }
    ok(
        &client,
        "create_task",
        json!({"text": "Noted", "note": "notes/new.md", "heading": "Todo"}),
    )
    .await;
    assert!(read(dir, "notes/new.md").starts_with("## Todo\n- [ ] Noted @id("));
    ok(
        &client,
        "create_task",
        json!({"text": "In inbox section", "heading": "Later"}),
    )
    .await;
    assert!(read(dir, "Inbox.md").contains("## Later\n- [ ] In inbox section"));
    assert_eq!(
        err(&client, "create_task", json!({"text": "a\nb"})).await["code"],
        "invalid_input"
    );
    assert_eq!(
        err(
            &client,
            "create_task",
            json!({"text": "x", "project": "nope"})
        )
        .await["code"],
        "not_found"
    );
    assert_eq!(
        err(
            &client,
            "create_task",
            json!({"text": "x", "fields": {"p": [1]}})
        )
        .await["code"],
        "invalid_input"
    );
    assert_eq!(
        err(&client, "create_task", json!({"text": "x", "bogus": 1})).await["code"],
        "invalid_input"
    );

    // capture: natural language.
    let v = ok(
        &client,
        "capture",
        json!({"text": "Call Bob tomorrow 3pm p1 every friday #work"}),
    )
    .await;
    // R-3.7.15 (docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md):
    // `#work` names a project; a new one is created with the task in its index.md, marked, at
    // the vault's root (in `projects/` before
    // docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md).
    assert_eq!(v["title"], "Call Bob");
    assert_eq!(v["created_project"], "work");
    // Both writes are listed, the project's creation first: each can be undone.
    let changes = v["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 2, "{changes:?}");
    assert!(
        changes.iter().all(
            |c| c["path"] == "work/index.md" && c["change"].as_str().unwrap().starts_with("c-")
        )
    );
    assert_ne!(changes[0]["change"], changes[1]["change"]);
    // 3pm in the vault's zone (Europe/London, UTC in November), stored in UTC (R-3.1.62,
    // docs/decisions/2026-11-27-task-times-are-stored-in-utc-and-shown-in-the-viewer-s-zone.md).
    assert_eq!(
        read(dir, "work/index.md"),
        format!(
            "---\ntype: project\n---\n# work\n- [ ] Call Bob @due(2026-11-26T15:00Z) @every(friday) @p(high) @id({})\n",
            v["task_id"].as_str().unwrap()
        )
    );
    // An existing project by its folder name, ignoring case and accents: no new project.
    let v = ok(
        &client,
        "capture",
        json!({"text": "Fix footer #\"website RELAUNCH\""}),
    )
    .await;
    assert_eq!(v["created_project"], Value::Null);
    assert!(read(dir, "projects/Website relaunch/index.md").contains("- [ ] Fix footer @id("));
    assert_eq!(v["changes"].as_array().unwrap().len(), 1);
    ok(
        &client,
        "capture",
        json!({"text": "Moodboard >web", "locale": "en-GB"}),
    )
    .await;
    assert!(read(dir, "projects/Website relaunch/index.md").contains("- [ ] Moodboard @id("));
    ok(&client, "capture", json!({"text": "Log it >\"Daily\""})).await;
    assert!(read(dir, "daily/2026-11-25.md").contains("- [ ] Log it @id("));
    assert_eq!(
        err(&client, "capture", json!({"text": "x >Nowhere"})).await["code"],
        "not_found"
    );
    assert_eq!(
        err(&client, "capture", json!({"text": "x", "locale": "de-DE"})).await["code"],
        "invalid_input"
    );

    // update_task: only the line changes; unknown tokens stay; expected_rev.
    let before = read(dir, "daily/2026-11-25.md");
    let v = ok(
        &client,
        "update_task",
        json!({"id": "t-0001", "title": "Call Sam", "fields": {"p": null, "due": "2026-11-27"}}),
    )
    .await;
    assert_eq!(v["changes"][0]["path"], "daily/2026-11-25.md");
    let after = read(dir, "daily/2026-11-25.md");
    assert_eq!(
        after,
        before.replace(
            "- [ ] Call Sam about [[Website relaunch]] @p(high) @zz(keep) @id(t-0001)",
            "- [ ] Call Sam @due(2026-11-27) @zz(keep) @id(t-0001)"
        )
    );
    let v = err(
        &client,
        "update_task",
        json!({"id": "t-1a2b", "fields": {"p": "high"}, "expected_rev": project_rev}),
    )
    .await;
    assert_eq!(v["code"], "rev_mismatch");
    assert_eq!(
        v["data"]["content"],
        read(dir, "projects/Website relaunch/index.md")
    );
    let rev = v["data"]["rev"].as_str().unwrap().to_owned();
    ok(
        &client,
        "update_task",
        json!({"id": "t-1a2b", "fields": {"p": "high"}, "expected_rev": rev}),
    )
    .await;
    assert!(
        read(dir, "projects/Website relaunch/index.md")
            .contains("- [ ] Pick a CMS @due(2026-11-26) @p(high) @id(t-1a2b)")
    );

    // complete_task with recurrence: stamped with the moment of the call in UTC (R-3.1.46 as
    // decided 2026-11-27, docs/decisions/2026-11-27-review-answers-remote-images-load-on-request-link-text-after.md).
    let v = ok(&client, "complete_task", json!({"id": "t-0002"})).await;
    let next = v["created_id"].as_str().unwrap();
    assert!(read(dir, "daily/2026-11-25.md").contains(&format!("- [ ] Weekly sync @due(2026-11-30) @every(monday) @prev(t-0002) @id({next})\n- [x] Weekly sync @every(monday) @due(2026-11-23) @done(2026-11-25T10:00Z) @id(t-0002)\n")));
    ok(
        &client,
        "complete_task",
        json!({"id": "t-0001", "date": "2026-11-24"}),
    )
    .await;
    assert!(
        read(dir, "daily/2026-11-25.md")
            .contains("@due(2026-11-27) @done(2026-11-24) @zz(keep) @id(t-0001)")
    );
    assert_eq!(
        err(
            &client,
            "complete_task",
            json!({"id": "t-0001", "date": "soon"})
        )
        .await["code"],
        "invalid_input"
    );

    // move_task.
    ok(
        &client,
        "move_task",
        json!({"id": new_id, "note": "projects/Website relaunch/index.md", "heading": "Tasks"}),
    )
    .await;
    assert!(!read(dir, "Inbox.md").contains("Draft copy"));
    assert!(read(dir, "projects/Website relaunch/index.md").contains("- [ ] Draft copy #writing"));
    ok(
        &client,
        "move_task",
        json!({"id": new_id, "under": "t-1a2b"}),
    )
    .await;
    assert!(
        read(dir, "projects/Website relaunch/index.md").contains("  - [ ] Draft copy #writing")
    );
    assert_eq!(
        err(&client, "move_task", json!({"id": new_id})).await["code"],
        "invalid_input"
    );

    // search, notes, backlinks, agenda, history.
    let v = ok(
        &client,
        "search",
        json!({"query": "moodboard", "kind": "tasks"}),
    )
    .await;
    assert_eq!(v["total"], 1);
    // R-3.3.76: ranked hits, best first, with snippets, highlights and scores; the limit cuts
    // the hits, not the total.
    let v = ok(
        &client,
        "search",
        json!({"query": "relaunch", "kind": "notes", "limit": 1}),
    )
    .await;
    assert_eq!(v["hits"].as_array().unwrap().len(), 1);
    assert!(v["total"].as_u64().unwrap() >= 1);
    // Over notes and tasks the word has three hits; a limit of one cuts the hits to one and
    // still reports all three in the total.
    let all = ok(&client, "search", json!({"query": "relaunch"})).await;
    assert_eq!(all["total"], 3);
    assert_eq!(all["hits"].as_array().unwrap().len(), 3);
    let cut = ok(&client, "search", json!({"query": "relaunch", "limit": 1})).await;
    assert_eq!(cut["hits"].as_array().unwrap().len(), 1);
    assert_eq!(cut["total"], 3);
    let hit = &v["hits"][0];
    assert_eq!(hit["kind"], "note");
    assert!(hit["score"].as_f64().unwrap() > 0.0);
    let (start, end) = (
        usize::try_from(hit["highlights"][0]["start"].as_u64().unwrap()).unwrap(),
        usize::try_from(hit["highlights"][0]["end"].as_u64().unwrap()).unwrap(),
    );
    assert_eq!(
        hit["snippet"].as_str().unwrap()[start..end].to_lowercase(),
        "relaunch"
    );
    // R-3.3.76: the query's filter terms filter the hits; the answer gives the full-text words
    // and the filter's canonical text.
    let v = ok(
        &client,
        "search",
        json!({"query": "draft #writing", "kind": "tasks"}),
    )
    .await;
    assert_eq!(v["words"], json!(["draft"]));
    assert_eq!(v["filter"], "#writing");
    let hits = v["hits"].as_array().unwrap();
    assert_ne!(hits.len(), 0);
    for hit in hits {
        assert_eq!(hit["kind"], "task");
        assert_eq!(hit["title"], "Draft copy #writing", "{hit}");
    }
    assert_eq!(
        err(&client, "search", json!({"query": "x", "kind": "files"})).await["code"],
        "invalid_input"
    );

    let v = ok(&client, "read_note", json!({"path": "daily/2026-11-25.md"})).await;
    let daily_rev = v["rev"].as_str().unwrap().to_owned();
    assert_eq!(v["content"], read(dir, "daily/2026-11-25.md"));
    assert_eq!(
        err(&client, "read_note", json!({"path": "missing.md"})).await["code"],
        "not_found"
    );
    assert_eq!(
        err(&client, "read_note", json!({})).await["code"],
        "invalid_input"
    );

    let v = ok(&client, "edit_note", json!({"path": "daily/2026-11-25.md", "edits": [{"find": "# Daily", "replace": "# Daily log"}], "expected_rev": daily_rev})).await;
    let new_rev = v["rev"].as_str().unwrap().to_owned();
    assert!(read(dir, "daily/2026-11-25.md").starts_with("# Daily log\n"));
    assert_eq!(err(&client, "edit_note", json!({"path": "daily/2026-11-25.md", "edits": [{"find": "log", "replace": "x"}], "expected_rev": daily_rev})).await["code"], "rev_mismatch");
    assert_eq!(
        err(
            &client,
            "edit_note",
            json!({"path": "daily/2026-11-25.md", "edits": [{"find": "absent", "replace": "x"}]})
        )
        .await["code"],
        "not_found"
    );
    assert_eq!(
        err(
            &client,
            "edit_note",
            json!({"path": "daily/2026-11-25.md", "edits": [{"find": "- [", "replace": "x"}]})
        )
        .await["code"],
        "invalid_input"
    );
    assert_eq!(
        err(
            &client,
            "edit_note",
            json!({"path": "daily/2026-11-25.md", "edits": [{"find": "", "replace": "x"}]})
        )
        .await["code"],
        "invalid_input"
    );
    assert_eq!(
        err(
            &client,
            "edit_note",
            json!({"path": "daily/2026-11-25.md", "edits": []})
        )
        .await["code"],
        "invalid_input"
    );
    assert_eq!(err(&client, "edit_note", json!({"path": "daily/2026-11-25.md", "edits": [{"find": "Daily log", "replace": "a"}, {"find": "log\n", "replace": "b"}]})).await["code"], "invalid_input");

    let v = ok(
        &client,
        "write_note",
        json!({"path": "notes/fresh.md", "content": "# Fresh\n"}),
    )
    .await;
    let fresh_rev = v["rev"].as_str().unwrap().to_owned();
    let v = err(
        &client,
        "write_note",
        json!({"path": "notes/fresh.md", "content": "# Clobber\n"}),
    )
    .await;
    assert_eq!(
        (v["code"].as_str(), v["data"]["content"].as_str()),
        (Some("rev_mismatch"), Some("# Fresh\n"))
    );
    ok(
        &client,
        "write_note",
        json!({"path": "notes/fresh.md", "content": "# Fresh 2\n", "expected_rev": fresh_rev}),
    )
    .await;
    let v = ok(&client, "write_note", json!({"path": "notes/fresh.md", "content": "# Fresh 2\n", "expected_rev": ContentHashHex::of("# Fresh 2\n")})).await;
    assert_eq!(v["changes"], json!([]));
    assert_eq!(
        err(
            &client,
            "write_note",
            json!({"path": "../x.md", "content": ""})
        )
        .await["code"],
        "invalid_input"
    );
    assert_eq!(
        err(
            &client,
            "write_note",
            json!({"path": "x.md", "content": "", "expected_rev": "zz"})
        )
        .await["code"],
        "invalid_input"
    );

    ok(
        &client,
        "append_to_note",
        json!({"path": "daily/2026-11-25.md", "content": "Met Sam.", "heading": "Log"}),
    )
    .await;
    assert!(read(dir, "daily/2026-11-25.md").ends_with("## Log\nMet Sam.\n"));
    assert_eq!(new_rev.len(), 64);

    let v = ok(
        &client,
        "get_backlinks",
        json!({"path": "projects/Website relaunch/index.md"}),
    )
    .await;
    // The only link to the project was in the title update_task replaced.
    assert_eq!(v["backlinks"], json!([]));
    let v = ok(&client, "get_backlinks", json!({"id": "t-1a2b"})).await;
    assert_eq!(v["backlinks"][0]["source"], "daily/2026-11-25.md");
    let fm = "---\nid: n-abcd\n---\n# Noted\n[[Fresh 2]]\n";
    ok(
        &client,
        "write_note",
        json!({"path": "notes/id.md", "content": fm}),
    )
    .await;
    let v = ok(&client, "read_note", json!({"id": "n-abcd"})).await;
    assert_eq!(v["path"], "notes/id.md");
    assert_eq!(
        err(&client, "read_note", json!({"id": "n-zzzz"})).await["code"],
        "not_found"
    );
    assert_eq!(
        err(&client, "read_note", json!({"id": "bad"})).await["code"],
        "invalid_input"
    );

    let v = ok(
        &client,
        "agenda",
        json!({"from": "2026-11-25", "to": "2026-12-01"}),
    )
    .await;
    assert!(v["days"]["2026-11-26"].as_array().is_some());
    ok(&client, "agenda", json!({})).await;
    assert_eq!(
        err(
            &client,
            "agenda",
            json!({"from": "2026-11-25", "to": "2026-11-01"})
        )
        .await["code"],
        "invalid_input"
    );

    let v = ok(
        &client,
        "recent_changes",
        json!({"actor": "agent:test-agent", "limit": 3}),
    )
    .await;
    assert_eq!(v["changes"].as_array().unwrap().len(), 3);
    assert!(v["total"].as_u64().unwrap() > 10);
    assert!(
        v["changes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["actor"] == "agent:test-agent")
    );
    let v = ok(
        &client,
        "recent_changes",
        json!({"since": "2026-11-25T00:00:00Z", "path": "Inbox.md"}),
    )
    .await;
    assert!(v["total"].as_u64().unwrap() >= 3);
    assert_eq!(
        err(&client, "recent_changes", json!({"since": "yesterday"})).await["code"],
        "invalid_input"
    );
    assert_eq!(
        err(&client, "recent_changes", json!({"actor": "robot"})).await["code"],
        "invalid_input"
    );

    let r = client
        .call_tool(CallToolRequestParams::new("no_such_tool"))
        .await
        .unwrap();
    assert_eq!(
        r.structured_content.unwrap()["error"]["code"],
        "unknown_tool"
    );
    client.cancel().await.unwrap();
}

/// The hex rev of a text, as the vault computes it.
struct ContentHashHex;
impl ContentHashHex {
    fn of(text: &str) -> String {
        vault_core::vault::ContentHash::of(text.as_bytes()).to_hex()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_40_only_write_note_and_edit_note_are_destructive() {
    // R-3.3.40: before the fix every tool said `destructiveHint: false`, so a client could
    // auto-approve a call that replaces a whole note.
    let tmp = tempfile::tempdir().unwrap();
    vault(tmp.path());
    let client = connect(tmp.path(), false).await;
    let tools = client.list_all_tools().await.unwrap();
    assert_eq!(tools.len(), TOOLS.len());
    for t in &tools {
        let a = t.annotations.as_ref().unwrap();
        let destructive = matches!(t.name.as_ref(), "write_note" | "edit_note");
        assert_eq!(a.destructive_hint, Some(destructive), "{}", t.name);
        let read_only = TOOLS.iter().find(|s| s.name == t.name).unwrap().read_only;
        assert_eq!(a.read_only_hint, Some(read_only), "{}", t.name);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_42_read_only_server_offers_read_tools_only() {
    // R-3.3.42
    let tmp = tempfile::tempdir().unwrap();
    vault(tmp.path());
    let client = connect(tmp.path(), true).await;
    let names: Vec<String> = client
        .list_all_tools()
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.name.into_owned())
        .collect();
    let expected: Vec<&str> = TOOLS
        .iter()
        .filter(|t| t.read_only)
        .map(|t| t.name)
        .collect();
    assert_eq!(names, expected);
    assert_eq!(
        err(&client, "create_task", json!({"text": "x"})).await["code"],
        "read_only"
    );
    assert_eq!(
        ok(&client, "list_vaults", json!({})).await["vaults"][0]["read_only"],
        true
    );
    assert_eq!(read(tmp.path(), "Inbox.md"), "# Inbox\n");
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_46_resources_and_r_3_3_47_prompts() {
    // R-3.3.46 R-3.3.47
    let tmp = tempfile::tempdir().unwrap();
    vault(tmp.path());
    let client = connect(tmp.path(), false).await;
    let resources = client.list_resources(None).await.unwrap().resources;
    let uris: Vec<&str> = resources.iter().map(|r| r.uri.as_str()).collect();
    assert!(uris.contains(&"vault://Test%20vault/AGENTS.md"));
    assert!(uris.contains(&"vault://Test%20vault/projects/Website%20relaunch/index.md"));
    let r = client
        .read_resource(ReadResourceRequestParams::new(
            "vault://Test%20vault/projects/Website%20relaunch/index.md",
        ))
        .await
        .unwrap();
    let ResourceContents::TextResourceContents {
        text, mime_type, ..
    } = &r.contents[0]
    else {
        panic!("text")
    };
    assert_eq!(text, PROJECT);
    assert_eq!(mime_type.as_deref(), Some("text/markdown"));
    let agents = client
        .read_resource(ReadResourceRequestParams::new(
            "vault://Test%20vault/AGENTS.md",
        ))
        .await
        .unwrap();
    assert!(
        matches!(&agents.contents[0], ResourceContents::TextResourceContents { text, .. } if text.contains("@id"))
    );
    assert!(
        client
            .read_resource(ReadResourceRequestParams::new("vault://Other/AGENTS.md"))
            .await
            .is_err()
    );
    assert!(
        client
            .read_resource(ReadResourceRequestParams::new(
                "vault://Test%20vault/missing.md"
            ))
            .await
            .is_err()
    );
    assert!(
        client
            .read_resource(ReadResourceRequestParams::new(
                "vault://Test%20vault/%ZZ.md"
            ))
            .await
            .is_err()
    );

    let prompts = client.list_prompts(None).await.unwrap().prompts;
    let names: Vec<&str> = prompts.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["daily-review", "weekly-review", "triage-inbox"]);
    let mut args = serde_json::Map::new();
    args.insert("focus".into(), json!("web"));
    let p = client
        .get_prompt(GetPromptRequestParams::new("triage-inbox").with_arguments(args))
        .await
        .unwrap();
    let text = serde_json::to_string(&p.messages[0].content).unwrap();
    assert!(text.contains("project:none") && text.contains("Focus on `web`"));
    assert!(
        client
            .get_prompt(GetPromptRequestParams::new("nope"))
            .await
            .is_err()
    );
    let info = client.peer_info().unwrap();
    // The product name (docs/decisions/2026-11-27-the-product-is-named-mimirbase.md).
    let server = info.server_info.as_ref().unwrap();
    assert_eq!(server.name, "mimirbase");
    assert_eq!(server.title.as_deref(), Some("Mimirbase"));
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_74_instructions_and_the_guide_resource() {
    // R-3.3.74: the instructions are the guide's essentials; the full guide is the resource
    // `mimirbase://guide`, listed first, read as markdown, the same text `mimirbase help agents`
    // prints.
    let tmp = tempfile::tempdir().unwrap();
    vault(tmp.path());
    let client = connect(tmp.path(), true).await;
    let info = client.peer_info().unwrap();
    assert_eq!(
        info.instructions.as_deref(),
        Some(vault_core::vault::GUIDE_ESSENTIALS)
    );
    let resources = client.list_resources(None).await.unwrap().resources;
    assert_eq!(resources[0].uri, vault_mcp::GUIDE_URI);
    assert_eq!(resources[0].mime_type.as_deref(), Some("text/markdown"));
    let r = client
        .read_resource(ReadResourceRequestParams::new(vault_mcp::GUIDE_URI))
        .await
        .unwrap();
    let ResourceContents::TextResourceContents {
        text, mime_type, ..
    } = &r.contents[0]
    else {
        panic!("text")
    };
    assert_eq!(text, &vault_mcp::full_guide());
    assert_eq!(mime_type.as_deref(), Some("text/markdown"));
    client.cancel().await.unwrap();
}

#[test]
fn r_3_3_41_actor_is_the_client_name() {
    // R-3.3.41
    assert_eq!(
        vault_mcp::actor_for(Some("Claude Desktop")).to_string(),
        "agent:Claude-Desktop"
    );
    assert_eq!(vault_mcp::actor_for(None).to_string(), "agent:unknown");
    assert_eq!(vault_mcp::actor_for(Some("")).to_string(), "agent:unknown");
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_40_strict_arguments_and_r_3_3_41_assign_me() {
    let dir = tempfile::tempdir().unwrap();
    let v = vault(dir.path());
    drop(v);
    std::fs::write(
        dir.path().join("mine.md"),
        "# Mine\n- [ ] For the agent @assign(test-agent)\n- [ ] For Sam @assign(sam)\n",
    )
    .unwrap();
    let client = connect(dir.path(), false).await;
    // R-3.3.40: unknown arguments are rejected, list_vaults included.
    let e = err(&client, "list_vaults", json!({ "bogus": 1 })).await;
    assert_eq!(e["code"], "invalid_input");
    let listed = ok(&client, "list_vaults", json!({})).await;
    assert_eq!(listed["vaults"][0]["id"], "Test vault");
    // R-3.3.45: a new task's fields are a string, a number or true; null is refused.
    let e = err(
        &client,
        "create_task",
        json!({ "text": "x", "fields": { "due": null } }),
    )
    .await;
    assert_eq!(e["code"], "invalid_input");
    // R-3.3.41: assign:me is the client's name.
    let v = ok(&client, "query_tasks", json!({ "query": "assign:me" })).await;
    assert_eq!(v["total"], 1);
    assert_eq!(v["tasks"][0]["title"], "For the agent");
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_46_a_vault_named_with_a_slash_reads_back_its_resources() {
    let dir = tempfile::tempdir().unwrap();
    let v = Vault::init(
        Arc::new(NativeFs::new(dir.path())),
        VaultConfig::new("Work/Home", "UTC"),
        &Actor::System,
        env(7),
    )
    .unwrap();
    let client = common::connect_to(McpServer::new(VaultService::new(v), false), "a").await;
    let listed = client.list_resources(None).await.unwrap().resources;
    let inbox = listed
        .iter()
        .find(|r| r.name == "Inbox.md")
        .expect("Inbox.md is listed");
    assert!(
        inbox.uri.starts_with("vault://Work%2FHome/"),
        "{}",
        inbox.uri
    );
    let read = client
        .read_resource(ReadResourceRequestParams::new(inbox.uri.clone()))
        .await
        .unwrap();
    assert!(matches!(
        &read.contents[0],
        ResourceContents::TextResourceContents { .. }
    ));
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_10_10_a_file_named_as_a_note_is_refused() {
    // R-3.10.10 (docs/decisions/2026-11-27-review-answers-attachments-named-as-notes-pasting-text-neste.md):
    // an attachment is never a note; nothing is written.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    let client = connect(dir, false).await;
    let inbox = std::fs::read_to_string(dir.join("Inbox.md")).unwrap();
    for name in ["x.md", "x.MD"] {
        let e = err(
            &client,
            "add_attachment",
            json!({"note": "Inbox.md", "file_name": name, "content_base64": "AA=="}),
        )
        .await;
        assert_eq!(e["code"], "invalid_input", "{e}");
        assert!(!dir.join("attachments").join(name).exists());
    }
    assert_eq!(
        std::fs::read_to_string(dir.join("Inbox.md")).unwrap(),
        inbox
    );
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_49_a_configured_attachments_folder_is_where_files_go() {
    // R-3.3.49, R-3.1.59: in a vault whose config names another attachments folder, the tool
    // adds the file there and links that path, as its description says.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    let config = dir.join(".mimirbase/config.toml");
    let text = std::fs::read_to_string(&config).unwrap();
    let text: String = text
        .lines()
        .map(|l| {
            if l.starts_with("attachments") {
                "attachments = \"files\"\n".to_owned()
            } else {
                format!("{l}\n")
            }
        })
        .collect();
    assert!(text.contains("attachments = \"files\""), "{text}");
    std::fs::write(&config, text).unwrap();
    let client = connect(dir, false).await;
    let v = ok(
        &client,
        "add_attachment",
        json!({"note": "Inbox.md", "file_name": "chart.png", "content_base64": "AAE="}),
    )
    .await;
    assert_eq!(v["path"], "files/chart.png");
    assert_eq!(v["link"], "![[files/chart.png]]");
    assert_eq!(std::fs::read(dir.join("files/chart.png")).unwrap(), [0, 1]);
    assert!(read(dir, "Inbox.md").contains("![[files/chart.png]]\n"));
    let listed = ok(&client, "list_attachments", json!({})).await;
    assert_eq!(listed["attachments"][0]["path"], "files/chart.png");
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_49_an_oversized_argument_is_refused_before_decoding() {
    // R-3.3.49: the 5 MiB limit is checked before decoding.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    let client = connect(dir, false).await;
    // Too long to be within the limit, and not base64 either: the size is what is refused,
    // so the text was never decoded.
    let long = "!".repeat(8 * 1024 * 1024);
    let e = err(
        &client,
        "add_attachment",
        json!({"note": "Inbox.md", "file_name": "long.bin", "content_base64": long}),
    )
    .await;
    assert_eq!(e["code"], "invalid_input");
    assert!(e["message"].as_str().unwrap().contains("5 MiB"), "{e}");
    assert!(!dir.join("attachments/long.bin").exists());
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_49_attachments_are_added_and_listed_without_bytes() {
    // R-3.3.49 (proposal attachments §Q10(a)): base64 in, at most 5 MiB; the link is appended to
    // the note as the agent; the list names paths, sizes and linking notes, never content.
    use base64::Engine as _;
    let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    let client = connect(dir, false).await;
    let bytes: Vec<u8> = (0..=255u8).collect();
    let v = ok(
        &client,
        "add_attachment",
        json!({"note": "Inbox.md", "file_name": "chart.png", "content_base64": b64(&bytes)}),
    )
    .await;
    assert_eq!(v["path"], "attachments/chart.png");
    assert_eq!(v["link"], "![[attachments/chart.png]]");
    assert_eq!(
        std::fs::read(dir.join("attachments/chart.png")).unwrap(),
        bytes
    );
    assert_eq!(
        read(dir, "Inbox.md"),
        "# Inbox\n![[attachments/chart.png]]\n"
    );
    // Under a heading, to a new note.
    ok(
        &client,
        "add_attachment",
        json!({"note": "Notes/Trip.md", "file_name": "ticket.pdf", "content_base64": b64(b"%PDF"), "heading": "Files"}),
    )
    .await;
    assert!(read(dir, "Notes/Trip.md").contains("## Files\n![[attachments/ticket.pdf]]\n"));
    let history = ok(
        &client,
        "recent_changes",
        json!({"path": "attachments/chart.png"}),
    )
    .await;
    assert_eq!(history["changes"][0]["actor"], "agent:test-agent");
    let all = ok(&client, "list_attachments", json!({})).await;
    assert_eq!(
        all,
        json!({"attachments": [
            {"path": "attachments/chart.png", "size": 256, "linked_from": ["Inbox.md"]},
            {"path": "attachments/ticket.pdf", "size": 4, "linked_from": ["Notes/Trip.md"]},
        ]})
    );
    let one = ok(
        &client,
        "list_attachments",
        json!({"note": "Notes/Trip.md"}),
    )
    .await;
    assert_eq!(one["attachments"].as_array().unwrap().len(), 1);
    // Limits and bad input write nothing.
    let big = vec![0u8; 5 * 1024 * 1024 + 1];
    let e = err(
        &client,
        "add_attachment",
        json!({"note": "Inbox.md", "file_name": "big.bin", "content_base64": b64(&big)}),
    )
    .await;
    assert_eq!(e["code"], "invalid_input");
    assert!(e["message"].as_str().unwrap().contains("5 MiB"));
    let exactly = vec![1u8; 5 * 1024 * 1024];
    ok(
        &client,
        "add_attachment",
        json!({"note": "Inbox.md", "file_name": "max.bin", "content_base64": b64(&exactly)}),
    )
    .await;
    for args in [
        json!({"note": "Inbox.md", "file_name": "x.png", "content_base64": "not base64!"}),
        json!({"note": "x.png", "file_name": "x.png", "content_base64": "AA=="}),
        json!({"note": ".mimirbase/x.md", "file_name": "x.png", "content_base64": "AA=="}),
    ] {
        assert_eq!(
            err(&client, "add_attachment", args).await["code"],
            "invalid_input"
        );
    }
    assert!(!dir.join("attachments/big.bin").exists());
    assert!(!dir.join("attachments/x.png").exists());
    assert_eq!(
        err(&client, "list_attachments", json!({"note": "Nope.md"})).await["code"],
        "not_found"
    );
    client.cancel().await.unwrap();

    // A read-only server lists them but refuses to add one.
    let ro = connect(dir, true).await;
    ok(&ro, "list_attachments", json!({})).await;
    assert_eq!(
        err(
            &ro,
            "add_attachment",
            json!({"note": "Inbox.md", "file_name": "y.png", "content_base64": "AA=="})
        )
        .await["code"],
        "read_only"
    );
    assert!(!dir.join("attachments/y.png").exists());
    ro.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_1_62_mcp_times_are_local_in_the_vaults_zone_and_stored_in_utc() {
    // R-3.1.62: the vault's zone is Europe/London (UTC+1 in July, UTC in December).
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    let client = connect(dir, false).await;
    let v = ok(
        &client,
        "create_task",
        json!({"text": "Ship @due(2026-07-01T09:00)", "fields": {"remind": "2026-07-01T08:00+02:00"}}),
    )
    .await;
    let id = v["task_id"].as_str().unwrap().to_owned();
    assert!(
        read(dir, "Inbox.md").contains("Ship @due(2026-07-01T08:00Z) @remind(2026-07-01T06:00Z)"),
        "{}",
        read(dir, "Inbox.md")
    );
    ok(
        &client,
        "update_task",
        json!({"id": id, "fields": {"start": "2026-12-01T09:00"}}),
    )
    .await;
    assert!(read(dir, "Inbox.md").contains("@start(2026-12-01T09:00Z)"));
    // In July London is UTC+1, so the conversion is in the vault's zone, not UTC.
    ok(
        &client,
        "update_task",
        json!({"id": id, "fields": {"start": "2026-07-02T09:00"}}),
    )
    .await;
    assert!(read(dir, "Inbox.md").contains("@start(2026-07-02T08:00Z)"));
    // Results give the stored value and its reading in the vault's zone.
    let v = ok(&client, "get_task", json!({"id": id})).await;
    assert_eq!(v["timezone"], "Europe/London");
    assert_eq!(v["local"]["due"], "2026-07-01T09:00");
    assert_eq!(v["local"]["remind"], json!(["2026-07-01T07:00"]));
    let v = ok(&client, "query_tasks", json!({"query": "Ship"})).await;
    let hit = &v["tasks"][0];
    assert_eq!(hit["due"], "2026-07-01");
    assert_eq!(hit["due_value"], "2026-07-01T08:00Z");
    assert_eq!(hit["due_local"], "2026-07-01T09:00");
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_1_62_update_task_keeps_a_value_the_task_already_has_as_written() {
    // R-3.1.62: a value re-sent that the task already has is not converted, so a floating time
    // written by hand stays floating.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    std::fs::write(
        dir.join("Inbox.md"),
        "# Inbox\n- [ ] Float @remind(2026-07-03T07:00) @id(t-f10a)\n",
    )
    .unwrap();
    let client = connect(dir, false).await;
    ok(
        &client,
        "update_task",
        json!({"id": "t-f10a", "fields": {"remind": "2026-07-03T07:00", "p": "high"}}),
    )
    .await;
    assert_eq!(
        read(dir, "Inbox.md"),
        "# Inbox\n- [ ] Float @remind(2026-07-03T07:00) @p(high) @id(t-f10a)\n"
    );
    client.cancel().await.unwrap();
}

#[test]
fn r_3_3_45_get_task_reports_the_zone_its_local_times_are_in() {
    // R-3.3.45: `local` gives each instant in the reported `timezone`; a session showing times
    // in another zone than the vault's (the CLI uses the system's) reports that zone.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    std::fs::write(
        dir.join("Inbox.md"),
        "# Inbox\n- [ ] Ship @due(2026-07-01T08:00Z) @id(t-5a1e)\n",
    )
    .unwrap();
    let berlin = jiff::tz::TimeZone::get("Europe/Berlin").unwrap();
    let session =
        vault_core::session::Session::from_vault("Test vault", vault_open(dir)).with_zone(berlin);
    let service = VaultService::from_session(session);
    let v = service
        .call("get_task", json!({"id": "t-5a1e"}), &Actor::Cli, true)
        .unwrap();
    assert_eq!(v["timezone"], "Europe/Berlin");
    assert_eq!(v["local"]["due"], "2026-07-01T10:00");
}

#[test]
fn r_3_3_45_get_task_names_the_zone_it_used_when_the_session_zone_has_no_name() {
    // R-3.3.45: `local` is in the reported `timezone`. A session zone with no IANA name (a fixed
    // offset or a POSIX `TZ` string, as the CLI's system zone can be) cannot be reported by name,
    // so `local` uses the vault's zone (Europe/London here) and `timezone` names it.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    std::fs::write(
        dir.join("Inbox.md"),
        "# Inbox\n- [ ] Ship @due(2026-07-01T08:00Z) @id(t-5a1f)\n",
    )
    .unwrap();
    let fixed = jiff::tz::TimeZone::fixed(jiff::tz::offset(3));
    let posix = jiff::tz::TimeZone::posix("EST5EDT,M3.2.0,M11.1.0").unwrap();
    for zone in [fixed, posix] {
        assert!(zone.iana_name().is_none());
        let session =
            vault_core::session::Session::from_vault("Test vault", vault_open(dir)).with_zone(zone);
        let service = VaultService::from_session(session);
        let v = service
            .call("get_task", json!({"id": "t-5a1f"}), &Actor::Cli, true)
            .unwrap();
        assert_eq!(v["timezone"], "Europe/London");
        assert_eq!(v["local"]["due"], "2026-07-01T09:00");
    }
}

#[test]
fn r_3_1_46_complete_task_stamps_utc_and_counts_the_next_day_in_the_session_zone() {
    // R-3.1.46, R-3.1.47, R-3.1.62: at 23:30Z on Monday 23 November it is already Tuesday in
    // Berlin (the session's zone; the vault's is Europe/London). The stamp is the UTC instant;
    // `@every(day)` counts from the local Tuesday, so the next one is due Wednesday 25th.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    std::fs::write(
        dir.join("Inbox.md"),
        "# Inbox\n- [ ] Water @every(day) @id(t-7a1e)\n",
    )
    .unwrap();
    let late = VaultEnv {
        clock: Arc::new(ManualClock::new(
            "2026-11-23T23:30:00Z".parse::<Timestamp>().unwrap(),
        )),
        id_gen: Box::new(SeededIdGen::new(11)),
    };
    let opened = Vault::open(Arc::new(NativeFs::new(dir)), late).unwrap();
    let berlin = jiff::tz::TimeZone::get("Europe/Berlin").unwrap();
    let session = vault_core::session::Session::from_vault("Test vault", opened).with_zone(berlin);
    let service = VaultService::from_session(session);
    let v = service
        .call("complete_task", json!({"id": "t-7a1e"}), &Actor::Cli, false)
        .unwrap();
    let next = v["created_id"].as_str().unwrap();
    assert_eq!(
        read(dir, "Inbox.md"),
        format!(
            "# Inbox\n- [ ] Water @due(2026-11-25) @every(day) @prev(t-7a1e) @id({next})\n- [x] Water @every(day) @done(2026-11-23T23:30Z) @id(t-7a1e)\n"
        )
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_45_statuses_and_priorities_through_mcp() {
    // R-3.3.45, R-3.1.66, R-3.10.24: `query_tasks` hits carry `status_name` and `priority`;
    // `update_task`'s `status` is one of the vault's and reopens a closed task; a `p` or
    // `status` the vault does not take is `invalid_input`, in `create_task` too; a done or
    // archived project's open tasks are listed only when the query names it (R-3.2.31).
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    std::fs::write(
        dir.join("Inbox.md"),
        "# Inbox\n- [ ] Draft @status(in progress) @p(high) @id(t-d1a1)\n- [x] Sent @done(2026-07-01) @id(t-5e17)\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("Party")).unwrap();
    std::fs::write(
        dir.join("Party/index.md"),
        "---\ntype: project\nkey: party\nstatus: archived\n---\n# Party\n- [ ] Balloons @id(t-ba11)\n",
    )
    .unwrap();
    let client = connect(dir, false).await;
    let v = ok(&client, "query_tasks", json!({"query": "in:Inbox.md"})).await;
    assert_eq!(v["total"], 1, "{v}");
    assert_eq!(v["tasks"][0]["status_name"], "In progress");
    assert_eq!(v["tasks"][0]["priority"], "high");
    let v = ok(&client, "query_tasks", json!({"query": "Balloons"})).await;
    assert_eq!(v["total"], 0, "{v}");
    let v = ok(&client, "query_tasks", json!({"query": "project:party"})).await;
    assert_eq!(v["tasks"][0]["title"], "Balloons", "{v}");
    ok(
        &client,
        "update_task",
        json!({"id": "t-5e17", "fields": {"status": "waiting"}}),
    )
    .await;
    assert!(
        read(dir, "Inbox.md").contains("\n- [ ] Sent @status(Waiting) @id(t-5e17)\n"),
        "{}",
        read(dir, "Inbox.md")
    );
    for (tool, args) in [
        (
            "update_task",
            json!({"id": "t-d1a1", "fields": {"status": "Someday"}}),
        ),
        ("update_task", json!({"id": "t-d1a1", "fields": {"p": "1"}})),
        (
            "create_task",
            json!({"text": "x", "fields": {"p": "urgent"}}),
        ),
    ] {
        assert_eq!(
            err(&client, tool, args).await["code"],
            "invalid_input",
            "{tool}"
        );
    }
    // The schema both tools advertise says so, so an agent learns it before trying.
    for t in client.list_all_tools().await.unwrap() {
        if matches!(t.name.as_ref(), "create_task" | "update_task") {
            let doc = t.input_schema["properties"]["fields"]["description"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            for word in ["`high`", "`In progress`", "`invalid_input`"] {
                assert!(doc.contains(word), "{}: {doc}", t.name);
            }
        }
    }
    client.cancel().await.unwrap();
}
