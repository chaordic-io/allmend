// SPDX-License-Identifier: AGPL-3.0-or-later
//! The MCP server through an rmcp client, in process, against a vault in a temporary folder on
//! the real filesystem. Each test names the `docs/SPEC.md` 3.3 rules it pins.

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

mod common;

use common::{err, ok};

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
    // R-3.7.9 regression (docs/proposals/people-and-agents-list.md §1): `@agent:<name>` assigns
    // the agent; before the fix it stayed in the title.
    let v = ok(
        &client,
        "capture",
        json!({"text": "Draft shortlist @agent:claude @sam >\"Daily\""}),
    )
    .await;
    assert_eq!(v["title"], "Draft shortlist");
    assert!(
        read(dir, "daily/2026-11-25.md")
            .contains("- [ ] Draft shortlist @assign(agent:claude) @assign(sam) @id("),
        "{}",
        read(dir, "daily/2026-11-25.md")
    );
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
    // The agent holds no claim on it: `force`, the operator's override, since an agent
    // completes only a task it has claimed (docs/decisions/2026-12-07-an-agent-completes-only-a-task-it-has-claimed.md;
    // the call had no `force` before that rule).
    let v = ok(
        &client,
        "complete_task",
        json!({"id": "t-0002", "force": true}),
    )
    .await;
    let next = v["created_id"].as_str().unwrap();
    assert!(read(dir, "daily/2026-11-25.md").contains(&format!("- [ ] Weekly sync @due(2026-11-30) @every(monday) @prev(t-0002) @id({next})\n- [x] Weekly sync @every(monday) @due(2026-11-23) @done(2026-11-25T10:00Z) @id(t-0002)\n")));
    // Due 2026-11-27 and now 2026-11-25: an agent completes it only with `force`
    // (docs/decisions/2026-12-07-agents-claim-take-next-and-complete-a-task-only-from-its-sta.md;
    // the call had no `force` before that rule). The refusal says when, in the vault's zone.
    let e = err(
        &client,
        "complete_task",
        json!({"id": "t-0001", "date": "2026-11-24"}),
    )
    .await;
    assert_eq!(e["code"], "claim_refused");
    assert_eq!(
        e["data"],
        json!({
            "reason": "not_ready",
            "ready_at": "2026-11-27T00:00:00Z",
            "local": "2026-11-27",
            "timezone": "Europe/London",
            "from": "due",
        })
    );
    assert!(
        read(dir, "daily/2026-11-25.md").contains("- [ ] Call Sam @due(2026-11-27)"),
        "nothing written"
    );
    ok(
        &client,
        "complete_task",
        json!({"id": "t-0001", "date": "2026-11-24", "force": true}),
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
    // `files` is a kind since R-3.2.48 (R-3.3.76: notes, tasks, files or all); another word is
    // refused.
    assert_eq!(
        err(&client, "search", json!({"query": "x", "kind": "pages"})).await["code"],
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
        // R-3.10.42: `restore_version` replaces a note's text and `undo` can remove a note.
        // R-3.3.124, R-3.3.125: `move_path` and `delete_path` move and delete notes, files and
        // whole folders.
        let destructive = matches!(
            t.name.as_ref(),
            "write_note" | "edit_note" | "restore_version" | "undo" | "move_path" | "delete_path"
        );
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
    assert_eq!(
        names,
        [
            "daily-review",
            "weekly-review",
            "triage-inbox",
            "work-on-task"
        ]
    );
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
    // The product name (docs/decisions/2026-11-29-the-product-is-renamed-to-allmend.md).
    let server = info.server_info.as_ref().unwrap();
    assert_eq!(server.name, "allmend");
    assert_eq!(server.title.as_deref(), Some("Allmend"));
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_74_instructions_and_the_guide_resource() {
    // R-3.3.74: the instructions are the guide's essentials; the full guide is the resource
    // `allmend://guide`, listed first, read as markdown, the same text `allmend help agents`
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
    let config = dir.join(".allmend/config.toml");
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
async fn r_3_3_49_add_attachment_with_a_task_attaches_the_file_as_the_app_does() {
    // R-3.3.49, R-3.6.39 (decision 2026-12-13-a-task-s-files-and-notes-are-attached-in-its-
    // context-list): with `task`, the file's link goes into the task's `Context:` list, as the
    // app's "Attach file" writes it, and `get_task` lists it with the notes attached the same
    // way; `note` and `task` together, or neither, or `heading` with `task`, are refused before
    // anything is written.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    std::fs::write(dir.join("Plan.md"), "# Plan\n").unwrap();
    let client = connect(dir, false).await;
    let v = ok(
        &client,
        "add_attachment",
        json!({"task": "t-1a2b", "file_name": "quote.pdf", "content_base64": "AAE="}),
    )
    .await;
    assert_eq!(v["path"], "attachments/projects/Website relaunch/quote.pdf");
    let link = v["link"].as_str().unwrap().to_owned();
    assert_eq!(link, format!("[[{}]]", v["path"].as_str().unwrap()));
    assert_eq!(v["changes"].as_array().unwrap().len(), 1);
    assert!(
        read(dir, "projects/Website relaunch/index.md")
            .contains(&format!("  Context:\n    - {link}\n"))
    );
    // `context` is the whole list (R-3.3.90): the one `get_task` gave, with the note added.
    let listed = ok(&client, "get_task", json!({"id": "t-1a2b"})).await;
    let mut context = listed["context"].as_array().unwrap().clone();
    context.push(json!("[[Plan]]"));
    ok(
        &client,
        "update_task",
        json!({"id": "t-1a2b", "context": context}),
    )
    .await;
    let task = ok(&client, "get_task", json!({"id": "t-1a2b"})).await;
    assert_eq!(task["attachments"], json!([v["path"]]));
    assert_eq!(
        task["attached_notes"],
        json!([{"path": "Plan.md", "title": "Plan"}])
    );
    // Each refusal with its own code (vault-mcp#5), and no `x.pdf` anywhere under the
    // attachments folder, the task's note's folder in it included.
    for (args, code) in [
        (
            json!({"task": "t-1a2b", "note": "Inbox.md", "file_name": "x.pdf", "content_base64": "AAE="}),
            "invalid_input",
        ),
        (
            json!({"file_name": "x.pdf", "content_base64": "AAE="}),
            "invalid_input",
        ),
        (
            json!({"task": "t-1a2b", "heading": "Files", "file_name": "x.pdf", "content_base64": "AAE="}),
            "invalid_input",
        ),
        (
            json!({"task": "t-zzzz", "file_name": "x.pdf", "content_base64": "AAE="}),
            "not_found",
        ),
    ] {
        let e = err(&client, "add_attachment", args).await;
        assert_eq!(e["code"], code, "{e}");
    }
    assert!(!holds_file_named(&dir.join("attachments"), "x.pdf"));
    client.cancel().await.unwrap();
}

/// Whether a file named `name` is anywhere under `dir`.
fn holds_file_named(dir: &std::path::Path, name: &str) -> bool {
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|e| {
            let path = e.path();
            if path.is_dir() {
                holds_file_named(&path, name)
            } else {
                e.file_name() == name
            }
        })
    })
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
    // Under a heading, to a new note; the file goes to the note's folder path inside the
    // attachments folder (R-3.1.59 as changed by
    // docs/decisions/2026-11-28-files-are-first-class-in-the-notes-tree-attachments-mirror-t.md;
    // it was `attachments/ticket.pdf` before).
    ok(
        &client,
        "add_attachment",
        json!({"note": "Notes/Trip.md", "file_name": "ticket.pdf", "content_base64": b64(b"%PDF"), "heading": "Files"}),
    )
    .await;
    assert!(read(dir, "Notes/Trip.md").contains("## Files\n![[attachments/Notes/ticket.pdf]]\n"));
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
            {"path": "attachments/Notes/ticket.pdf", "size": 4, "linked_from": ["Notes/Trip.md"]},
            {"path": "attachments/chart.png", "size": 256, "linked_from": ["Inbox.md"]},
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
        json!({"note": ".allmend/x.md", "file_name": "x.png", "content_base64": "AA=="}),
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

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_77_query_tasks_hits_carry_the_task_tree_and_assignees() {
    // R-3.3.77, R-3.2.32, R-3.2.33: each hit names its parent, subtasks, depth and progress,
    // and its assignees, people and agents alike, so an agent sees the tree in one call.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    std::fs::write(
        dir.join("Inbox.md"),
        "# Inbox\n- [ ] Launch @assign(sam) @id(t-1a1a)\n  - [x] Venue @done(2026-11-20) @id(t-2b2b)\n  - [ ] Copy @assign(agent:claude) @id(t-3c3c)\n",
    )
    .unwrap();
    let client = connect(dir, false).await;
    let v = ok(&client, "query_tasks", json!({"query": "in:Inbox.md"})).await;
    assert_eq!(v["total"], 2, "{v}");
    let launch = &v["tasks"][0];
    assert_eq!(launch["depth"], 0);
    assert_eq!(launch["parent"], Value::Null);
    assert_eq!(launch["progress"], json!({ "done": 1, "total": 2 }));
    assert_eq!(
        launch["subtasks"],
        json!([
            { "line": 3, "id": "t-2b2b", "title": "Venue", "status": "done" },
            { "line": 4, "id": "t-3c3c", "title": "Copy", "status": "open" }
        ])
    );
    assert_eq!(launch["assignees"], json!(["sam"]));
    let copy = &v["tasks"][1];
    assert_eq!(copy["depth"], 1);
    assert_eq!(
        copy["parent"],
        json!({ "line": 2, "id": "t-1a1a", "title": "Launch", "status": "open" })
    );
    let v = ok(
        &client,
        "query_tasks",
        json!({"query": "assign:agent:claude -status:blocked"}),
    )
    .await;
    assert_eq!(v["total"], 1, "{v}");
    assert_eq!(v["tasks"][0]["title"], "Copy");
    client.cancel().await.unwrap();
}

#[tokio::test]
async fn r_3_2_41_query_tasks_and_agenda_take_a_closed_task_s_subtree_as_closed() {
    // R-3.2.41: an open subtask of a done task is no open task for an agent either: not in
    // `query_tasks`' open tasks nor the agenda, and `is:done` finds it, its own status open.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    std::fs::write(
        dir.join("Inbox.md"),
        "# Inbox\n- [x] Launch @done(2026-11-20) @id(t-1a1a)\n  - [ ] Copy @due(2026-11-26) @id(t-3c3c)\n- [ ] Other @due(2026-11-26)\n",
    )
    .unwrap();
    let client = connect(dir, false).await;
    // Both are due that day; only the task no closed task is above is open.
    let open = ok(
        &client,
        "query_tasks",
        json!({"query": "due:2026-11-26 note:Inbox"}),
    )
    .await;
    assert_eq!(open["tasks"][0]["title"], "Other", "{open}");
    assert_eq!(open["total"], 1, "{open}");
    let v = ok(
        &client,
        "query_tasks",
        json!({"query": "is:done in:Inbox.md"}),
    )
    .await;
    assert_eq!(v["total"], 2, "{v}");
    assert_eq!(v["tasks"][1]["title"], "Copy");
    assert_eq!(v["tasks"][1]["status"], "open");
    let v = ok(
        &client,
        "agenda",
        json!({"from": "2026-11-26", "to": "2026-11-26"}),
    )
    .await;
    assert!(!v.to_string().contains("Copy"), "{v}");
    assert!(v.to_string().contains("Other"), "{v}");
    client.cancel().await.unwrap();
}

/// A service on the vault at `dir`, called in-process.
fn service_in(dir: &Path) -> VaultService {
    VaultService::from_session(vault_core::session::Session::from_vault(
        "Test vault",
        vault_open(dir),
    ))
}

#[test]
fn r_3_3_80_complete_task_writes_an_outcome_get_task_reads_the_answer() {
    // R-3.3.80, R-3.1.71, R-3.10.31: the person completes the question with an Outcome in one
    // change; the agent's `get_task` gives the blocker's Outcome, ticked options and the short
    // note they link to, in one call.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    std::fs::write(
        dir.join("Inbox.md"),
        "# Inbox\n- [ ] Pick a store @blocked-by(t-6a1b) @id(t-6a1a)\n- [ ] Which store? @id(t-6a1b)\n  For the sync log.\n  - [x] Postgres\n  - [ ] SQLite\n",
    )
    .unwrap();
    std::fs::write(dir.join("Stores.md"), "# Stores\nPostgres it is.\n").unwrap();
    let service = service_in(dir);
    let call = |name: &str, args: Value| service.call(name, args, &Actor::Cli, false);
    let done = call(
        "complete_task",
        json!({"id": "t-6a1b", "outcome": "Postgres, see [[Stores]]"}),
    )
    .unwrap();
    assert_eq!(done["changes"].as_array().unwrap().len(), 1);
    let text = read(dir, "Inbox.md");
    assert!(
        text.contains(
            "  For the sync log.\n  Outcome: Postgres, see [[Stores]]\n  - [x] Postgres\n"
        ),
        "{text}"
    );
    let v = call("get_task", json!({"id": "t-6a1a"})).unwrap();
    let b = &v["blocked_by"][0];
    assert_eq!(b["state"], "done");
    assert_eq!(b["outcome"], "Postgres, see [[Stores]]");
    assert_eq!(b["ticked"][0]["title"], "Postgres");
    assert_eq!(b["notes"][0]["path"], "Stores.md");
    assert_eq!(b["notes"][0]["title"], "Stores");
    assert_eq!(b["notes"][0]["text"], "# Stores\nPostgres it is.\n");
    let q = call("get_task", json!({"id": "t-6a1b"})).unwrap();
    assert_eq!(q["outcome"], "Postgres, see [[Stores]]");
    // One line only: refused, nothing written (R-3.1.71).
    let before = read(dir, "Inbox.md");
    let e = call("complete_task", json!({"id": "t-6a1a", "outcome": "a\nb"})).unwrap_err();
    assert_eq!(e.code, "invalid_input");
    assert_eq!(read(dir, "Inbox.md"), before);
}

#[test]
fn r_3_3_123_an_agent_comments_as_it_goes_and_edits_only_its_own() {
    // R-3.3.123, R-3.1.89: `add_comment` writes a bullet of the task's `Comments:` list with the
    // time and the agent as author; `get_task` gives the comments; `edit_comment` and
    // `delete_comment` take only the caller's own (`not_permitted`), and only while the text is
    // what it read (`conflict`).
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    std::fs::write(
        dir.join("Inbox.md"),
        "# Inbox\n- [ ] Draft the shortlist @id(t-6a1a)\n  Log:\n    - Read the brief\n",
    )
    .unwrap();
    let service = service_in(dir);
    let claude = Actor::Agent("claude".into());
    let other = Actor::Agent("other".into());
    let call = |name: &str, args: Value, actor: &Actor| service.call(name, args, actor, false);
    let added = call(
        "add_comment",
        json!({"id": "t-6a1a", "text": "Found 5 venues; see [[Venues]]"}),
        &claude,
    )
    .unwrap();
    assert_eq!(added["changes"].as_array().unwrap().len(), 1);
    let text = read(dir, "Inbox.md");
    let line = text.lines().nth(6).unwrap();
    let stamp = line.trim_start().strip_prefix("- ").unwrap();
    assert!(vault_core::format::is_comment_stamp(&stamp[..16]), "{text}");
    assert!(
        line.ends_with(" agent:claude: Found 5 venues; see [[Venues]]"),
        "{text}"
    );
    assert!(
        text.contains("    - Read the brief\n\n  Comments:\n"),
        "{text}"
    );
    let v = call("get_task", json!({"id": "t-6a1a"}), &claude).unwrap();
    let comments = v["comments"].as_array().unwrap();
    assert_eq!(comments.len(), 2);
    assert_eq!(comments[0]["text"], "Read the brief");
    assert_eq!(comments[0]["author"], Value::Null);
    assert_eq!(comments[1]["author"], "agent:claude");
    assert_eq!(comments[1]["line"], 7);
    // Someone else's comment, or a work log entry with no author: not permitted.
    let before = read(dir, "Inbox.md");
    let e = call(
        "edit_comment",
        json!({"id": "t-6a1a", "index": 1, "text": "mine now"}),
        &other,
    )
    .unwrap_err();
    assert_eq!(e.code, "not_permitted");
    assert_eq!(e.data.unwrap()["author"], "agent:claude");
    let e = call(
        "delete_comment",
        json!({"id": "t-6a1a", "index": 0}),
        &claude,
    )
    .unwrap_err();
    assert_eq!(e.code, "not_permitted");
    // Changed since it was read: conflict; no such comment: not found.
    let e = call(
        "edit_comment",
        json!({"id": "t-6a1a", "index": 1, "text": "x", "expected": "something else"}),
        &claude,
    )
    .unwrap_err();
    assert_eq!(e.code, "conflict");
    let e = call(
        "delete_comment",
        json!({"id": "t-6a1a", "index": 7}),
        &claude,
    )
    .unwrap_err();
    assert_eq!(e.code, "not_found");
    let e = call("add_comment", json!({"id": "t-6a1a", "text": " "}), &claude).unwrap_err();
    assert_eq!(e.code, "invalid_input");
    assert_eq!(read(dir, "Inbox.md"), before);
    // Its own: edited, then deleted; the `Comments:` line goes with the last one.
    call(
        "edit_comment",
        json!({"id": "t-6a1a", "index": 1, "text": "Found 6 venues", "expected": "Found 5 venues; see [[Venues]]"}),
        &claude,
    )
    .unwrap();
    assert!(read(dir, "Inbox.md").contains(" agent:claude: Found 6 venues\n"));
    call(
        "delete_comment",
        json!({"id": "t-6a1a", "index": 1}),
        &claude,
    )
    .unwrap();
    assert_eq!(
        read(dir, "Inbox.md"),
        "# Inbox\n- [ ] Draft the shortlist @id(t-6a1a)\n  Log:\n    - Read the brief\n"
    );
}

#[test]
fn r_3_3_123_every_comment_refusal_writes_nothing() {
    // R-3.3.123 (review finding vault-mcp#1): each refusal of `edit_comment` and
    // `delete_comment` over MCP, with its code and `data`, and the file unchanged after each.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    let inbox = "# Inbox\n- [ ] Draft the shortlist @id(t-6a1a)\n  Log:\n    - Read the brief\n\n  Comments:\n    - 2026-12-06 14:02 agent:claude: Found 5 venues\n";
    std::fs::write(dir.join("Inbox.md"), inbox).unwrap();
    let service = service_in(dir);
    let claude = Actor::Agent("claude".into());
    let refused = |name: &str, args: Value, actor: &Actor| {
        let e = service.call(name, args, actor, false).unwrap_err();
        assert_eq!(read(dir, "Inbox.md"), inbox, "{name}: {e:?}");
        e
    };
    // Another author's: `index` and `author` in `data`; a work log entry's author is null.
    let other = Actor::Agent("other".into());
    let e = refused(
        "delete_comment",
        json!({"id": "t-6a1a", "index": 1}),
        &other,
    );
    assert_eq!(e.code, "not_permitted");
    assert_eq!(
        e.data.unwrap(),
        json!({"index": 1, "author": "agent:claude"})
    );
    let e = refused(
        "edit_comment",
        json!({"id": "t-6a1a", "index": 0, "text": "x"}),
        &claude,
    );
    assert_eq!(e.code, "not_permitted");
    assert_eq!(e.data.unwrap(), json!({"index": 0, "author": null}));
    // Its own, changed since it was read: a deletion with `expected` is a conflict too.
    let e = refused(
        "delete_comment",
        json!({"id": "t-6a1a", "index": 1, "expected": "something else"}),
        &claude,
    );
    assert_eq!(e.code, "conflict");
    // No comment at the index: not found for an edit as for a deletion.
    let e = refused(
        "edit_comment",
        json!({"id": "t-6a1a", "index": 7, "text": "x"}),
        &claude,
    );
    assert_eq!(e.code, "not_found");
    // A blank text for its own comment: invalid, not a deletion.
    let e = refused(
        "edit_comment",
        json!({"id": "t-6a1a", "index": 1, "text": " "}),
        &claude,
    );
    assert_eq!(e.code, "invalid_input");
}

#[test]
fn r_3_3_80_complete_task_with_an_outcome_on_a_done_task_writes_only_the_outcome() {
    // R-3.3.80, R-3.1.71: a task already done gets only the Outcome: its line, `@done` stamp
    // included, stays byte for byte, and a recurring one gets no next instance.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    let line = "- [x] Which store? @every(week) @done(2026-11-20) @id(t-6a1b)\n";
    std::fs::write(
        dir.join("Inbox.md"),
        format!("# Inbox\n{line}- [ ] Next @id(t-6a1c)\n"),
    )
    .unwrap();
    let service = service_in(dir);
    let args = json!({"id": "t-6a1b", "outcome": "Postgres"});
    let done = service
        .call("complete_task", args, &Actor::Cli, false)
        .unwrap();
    assert_eq!(done["changes"].as_array().unwrap().len(), 1);
    assert_eq!(
        read(dir, "Inbox.md"),
        format!("# Inbox\n{line}  Outcome: Postgres\n- [ ] Next @id(t-6a1c)\n")
    );
    let q = service
        .call("get_task", json!({"id": "t-6a1b"}), &Actor::Cli, false)
        .unwrap();
    assert_eq!(q["outcome"], "Postgres");
}

#[test]
fn r_3_3_78_blockers_through_update_task_get_task_and_query_tasks() {
    // R-3.3.78, R-3.2.34: blockers added and removed by id in the task's line only; `get_task`
    // names what a task waits on (with its state) and what waits on it; `is:blocked` finds it,
    // and it is never a status.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    std::fs::write(
        dir.join("Inbox.md"),
        "# Inbox\n- [ ] Ship @id(t-5a1a)\n- [ ] Decide @id(t-5a1b)\n- [x] Old @id(t-5a1c)\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("b.md"),
        "- [ ] Waits @blocked-by(t-9999) @id(t-5a1d)\n",
    )
    .unwrap();
    let service = service_in(dir);
    let call = |name: &str, args: Value| service.call(name, args, &Actor::Cli, false);
    call(
        "update_task",
        json!({"id": "t-5a1a", "add_blocked_by": ["t-5a1b", "t-5a1c", "t-5a1b"]}),
    )
    .unwrap();
    assert_eq!(
        read(dir, "Inbox.md"),
        "# Inbox\n- [ ] Ship @blocked-by(t-5a1b) @blocked-by(t-5a1c) @id(t-5a1a)\n- [ ] Decide @id(t-5a1b)\n- [x] Old @id(t-5a1c)\n"
    );
    let v = call("get_task", json!({"id": "t-5a1a"})).unwrap();
    assert_eq!(v["blocked"], true);
    assert_eq!(v["blocked_by"][0]["state"], "open");
    assert_eq!(v["blocked_by"][0]["title"], "Decide");
    assert_eq!(v["blocked_by"][1]["state"], "done");
    assert_eq!(v["task"]["status"], "open");
    let v = call("get_task", json!({"id": "t-5a1b"})).unwrap();
    assert_eq!(v["blocks"][0]["title"], "Ship");
    assert_eq!(v["blocks"][0]["id"], "t-5a1a");
    let v = call("query_tasks", json!({"query": "is:blocked"})).unwrap();
    assert_eq!(v["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(v["tasks"][0]["blocked"], true);
    assert_eq!(v["tasks"][0]["status_name"], Value::Null);
    assert_eq!(v["tasks"][0]["blocked_by"][0]["id"], "t-5a1b");
    // Unknown and own ids are refused, and nothing is written.
    let before = read(dir, "Inbox.md");
    let e = call(
        "update_task",
        json!({"id": "t-5a1a", "add_blocked_by": ["t-zzzz"]}),
    )
    .unwrap_err();
    assert_eq!(e.code, "not_found");
    let e = call(
        "update_task",
        json!({"id": "t-5a1a", "add_blocked_by": ["t-5a1a"]}),
    )
    .unwrap_err();
    assert_eq!(e.code, "invalid_input");
    assert_eq!(read(dir, "Inbox.md"), before);
    // Completing the blocker unblocks without touching the blocked line; removing goes by id.
    call("complete_task", json!({"id": "t-5a1b"})).unwrap();
    assert_eq!(
        call("get_task", json!({"id": "t-5a1a"})).unwrap()["blocked"],
        false
    );
    call(
        "update_task",
        json!({"id": "t-5a1a", "remove_blocked_by": ["t-5a1c", "t-gone"]}),
    )
    .unwrap();
    assert!(
        read(dir, "Inbox.md").starts_with("# Inbox\n- [ ] Ship @blocked-by(t-5a1b) @id(t-5a1a)\n")
    );
    let v = call("get_task", json!({"id": "t-5a1a"})).unwrap();
    assert_eq!(v["blocked_by"].as_array().unwrap().len(), 1);
    // A missing blocker reads as missing (R-3.1.70).
    let v = call("get_task", json!({"id": "t-5a1d"})).unwrap();
    assert_eq!(
        v["blocked_by"][0],
        json!({"id": "t-9999", "state": "missing"})
    );
    assert_eq!(v["blocked"], false);
}

#[test]
fn r_3_3_78_blockers_by_id_follow_fields_and_read_ids_as_given() {
    // R-3.3.78: `add_blocked_by` and `remove_blocked_by` are applied after `fields`, and
    // `remove_blocked_by` reads `@t-…` as `add_blocked_by` and `id` do (vault-mcp#2). The
    // first call here once removed every blocker through `fields: {"blocked-by": null}` and
    // added one back (review finding vault-mcp#1); since R-3.3.78 refuses `fields` naming
    // `blocked-by` (review question vault-mcp#5, Q7 in docs/proposals/review-answers-2026-12-21.md), that call
    // is refused and nothing is written (the next test), so the same end goes by id.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    std::fs::write(
        dir.join("Inbox.md"),
        "# Inbox\n- [ ] Ship @blocked-by(t-5a1b) @blocked-by(t-5a1c) @id(t-5a1a)\n- [ ] Decide @id(t-5a1b)\n- [ ] Pick @id(t-5a1c)\n",
    )
    .unwrap();
    let service = service_in(dir);
    let call = |name: &str, args: Value| service.call(name, args, &Actor::Cli, false);
    call(
        "update_task",
        json!({"id": "t-5a1a", "fields": {"p": "high"}, "remove_blocked_by": ["t-5a1c"], "add_blocked_by": ["t-5a1b"]}),
    )
    .unwrap();
    assert!(
        read(dir, "Inbox.md")
            .starts_with("# Inbox\n- [ ] Ship @p(high) @blocked-by(t-5a1b) @id(t-5a1a)\n"),
        "{}",
        read(dir, "Inbox.md")
    );
    call(
        "update_task",
        json!({"id": "t-5a1a", "remove_blocked_by": ["@t-5a1b"]}),
    )
    .unwrap();
    assert!(read(dir, "Inbox.md").starts_with("# Inbox\n- [ ] Ship @p(high) @id(t-5a1a)\n"));
}

#[test]
fn r_3_3_78_update_task_fields_cannot_write_blocked_by() {
    // R-3.3.78 (review question vault-mcp#5, Q7; docs/decisions/2026-12-21-the-owner-answers-
    // the-21-open-review-questions.md): `fields` naming `blocked-by` would set or remove
    // blockers past the id checks (an unknown id, the task's own, a duplicate id), and a set
    // would replace the blockers there rather than add one; it is `invalid_input` naming
    // `add_blocked_by` and `remove_blocked_by`, and nothing is written, whatever the value
    // (even an id that would pass the checks) and with or without other changes in the call. Keys are case-sensitive
    // (R-3.1.13): `Blocked-By` is an unknown token, no blocker, and is written as one.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    let inbox = "# Inbox\n- [ ] Ship @blocked-by(t-5a1b) @id(t-5a1a)\n- [ ] Decide @id(t-5a1b)\n- [ ] Copy @id(t-dupe)\n- [ ] Copy again @id(t-dupe)\n";
    std::fs::write(dir.join("Inbox.md"), inbox).unwrap();
    let service = service_in(dir);
    let call = |name: &str, args: Value| service.call(name, args, &Actor::Cli, false);
    for fields in [
        json!({"blocked-by": "t-zzzz"}),
        json!({"blocked-by": "t-5a1a"}),
        json!({"blocked-by": "t-dupe"}),
        json!({"blocked-by": "t-5a1b"}),
        json!({"blocked-by": true}),
        json!({"blocked-by": null}),
        json!({"p": "high", "blocked-by": null}),
    ] {
        let e = call(
            "update_task",
            json!({"id": "t-5a1a", "title": "Ship it", "fields": fields, "add_blocked_by": ["t-5a1b"]}),
        )
        .unwrap_err();
        assert_eq!(e.code, "invalid_input", "{fields}");
        assert!(
            e.message.contains("`blocked-by`")
                && e.message.contains("add_blocked_by")
                && e.message.contains("remove_blocked_by"),
            "{fields}: {}",
            e.message
        );
        assert_eq!(read(dir, "Inbox.md"), inbox, "{fields}");
    }
    // Other fields still set, flag and remove.
    call(
        "update_task",
        json!({"id": "t-5a1a", "fields": {"client": "acme", "urgent": true, "Blocked-By": "x"}}),
    )
    .unwrap();
    call(
        "update_task",
        json!({"id": "t-5a1a", "fields": {"urgent": null}}),
    )
    .unwrap();
    assert_eq!(
        read(dir, "Inbox.md"),
        "# Inbox\n- [ ] Ship @blocked-by(t-5a1b) @id(t-5a1a) @client(acme) @Blocked-By(x)\n- [ ] Decide @id(t-5a1b)\n- [ ] Copy @id(t-dupe)\n- [ ] Copy again @id(t-dupe)\n"
    );
    let v = call("get_task", json!({"id": "t-5a1a"})).unwrap();
    assert_eq!(v["blocked_by"].as_array().unwrap().len(), 1);
}

#[test]
fn r_3_3_78_a_blocker_id_more_than_one_task_has_is_refused() {
    // R-3.3.78, R-3.10.29 (review question vault-core-session#1, Q5 in
    // docs/proposals/review-answers-2026-12-21.md): `t-dupe` is on two tasks (a copied line), so which one was meant cannot be
    // told and the link would resolve to the first; refused, naming the id and the fix, nothing
    // written. A task given its own id as a blocker stays refused, and a unique id still links.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    let inbox =
        "# Inbox\n- [ ] Ship @id(t-5a1a)\n- [ ] Decide @id(t-dupe)\n- [ ] Pick @id(t-5a1b)\n";
    let copy = "- [ ] Decide (copy) @id(t-dupe)\n";
    std::fs::write(dir.join("Inbox.md"), inbox).unwrap();
    std::fs::write(dir.join("b.md"), copy).unwrap();
    let service = service_in(dir);
    let call = |name: &str, args: Value| service.call(name, args, &Actor::Cli, false);
    let e = call(
        "update_task",
        json!({"id": "t-5a1a", "add_blocked_by": ["t-5a1b", "t-dupe"]}),
    )
    .unwrap_err();
    assert_eq!(e.code, "invalid_input");
    assert!(
        e.message.contains("`t-dupe`") && e.message.contains("allmend lint --fix"),
        "{}",
        e.message
    );
    assert_eq!(read(dir, "Inbox.md"), inbox);
    assert_eq!(read(dir, "b.md"), copy);
    call(
        "update_task",
        json!({"id": "t-5a1a", "add_blocked_by": ["t-5a1b"]}),
    )
    .unwrap();
    assert!(read(dir, "Inbox.md").contains("- [ ] Ship @blocked-by(t-5a1b) @id(t-5a1a)\n"));
}

/// A server over `dir` claiming as `instance`, through an rmcp client named `name`.
async fn connect_as(dir: &Path, name: &str, instance: &str) -> Client {
    common::connect_to(
        McpServer::new(
            VaultService::new(vault_open(dir)).with_instance(instance),
            false,
        ),
        name,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_79_claim_task_and_release_task_through_mcp() {
    // R-3.3.79: the claim is conditional and atomic; this session claiming again is a no-op;
    // another session (instance) is refused with `claim_refused`, the holder in its data; only
    // the holder releases; the vault's `[agents.<name>] claim` widens the mode on stdio.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    std::fs::write(
        dir.join("Inbox.md"),
        "# Inbox\n- [ ] Mine @assign(agent:test-agent) @id(t-mine)\n- [ ] Free @id(t-free)\n",
    )
    .unwrap();
    let one = connect_as(dir, "test agent", "one").await;
    let two = connect_as(dir, "test agent", "two").await;
    let v = ok(&one, "claim_task", json!({ "id": "t-mine" })).await;
    assert_eq!(v["claimed"], true);
    assert_eq!(v["already"], false);
    assert_eq!(v["title"], "Mine");
    // The result's place and rev are the task's now; the change is in history.
    assert_eq!(v["id"], "t-mine");
    assert_eq!(v["path"], "Inbox.md");
    assert_eq!(v["line"], 2);
    let note = ok(&one, "read_note", json!({ "path": "Inbox.md" })).await;
    assert_eq!(v["rev"], note["rev"]);
    let change = v["change"].as_str().unwrap().to_owned();
    let changes = ok(&one, "recent_changes", json!({ "path": "Inbox.md" })).await;
    assert!(
        changes["changes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["id"] == change.as_str()),
        "{changes}"
    );
    assert!(
        read(dir, "Inbox.md")
            .contains("- [ ] Mine @status(In progress) @assign(agent:test-agent) @id(t-mine)")
    );
    let v = ok(&one, "claim_task", json!({ "id": "t-mine" })).await;
    assert_eq!(v["already"], true);
    assert_eq!(v["change"], Value::Null);
    let e = err(&two, "claim_task", json!({ "id": "t-mine" })).await;
    assert_eq!(e["code"], "claim_refused");
    assert_eq!(e["data"]["reason"], "held");
    assert_eq!(e["data"]["hold"]["by"], json!(["agent:test-agent"]));
    assert_eq!(e["data"]["hold"]["instance"], "one");
    let e = err(&two, "release_task", json!({ "id": "t-mine" })).await;
    assert_eq!(e["code"], "claim_refused");
    let v = ok(&one, "release_task", json!({ "id": "t-mine" })).await;
    assert_eq!(v["released"], true);
    assert_eq!(v["held_by"], json!(["agent:test-agent"]));
    assert!(v["change"].is_string(), "{v}");
    let v = ok(&one, "release_task", json!({ "id": "t-mine" })).await;
    assert_eq!(v["released"], false);
    // `assigned` (the default) refuses a task nobody assigned to the agent, even forced.
    let e = err(&one, "claim_task", json!({ "id": "t-free", "force": true })).await;
    assert_eq!(e["data"]["reason"], "not_assigned");
    let config = dir.join(".allmend/config.toml");
    let mut text = std::fs::read_to_string(&config).unwrap();
    text.push_str("\n[agents.test-agent]\nclaim = \"unassigned\"\n");
    std::fs::write(&config, text).unwrap();
    let wide = connect_as(dir, "test agent", "three").await;
    let v = ok(&wide, "claim_task", json!({ "id": "t-free" })).await;
    assert_eq!(v["claimed"], true);
    assert!(
        read(dir, "Inbox.md")
            .contains("- [ ] Free @status(In progress) @assign(agent:test-agent) @id(t-free)")
    );
    // A server-side vault takes no mode from its file (any editor could widen it): the
    // default `assigned` stands (R-3.13.8).
    let remote = VaultService::shared(service_in(dir).handle());
    let actor = Actor::Agent("test-agent".into());
    remote
        .call_as(
            "release_task",
            json!({ "id": "t-free" }),
            &Actor::Cli,
            None,
            false,
        )
        .unwrap();
    let e = remote
        .call_as(
            "claim_task",
            json!({ "id": "t-free" }),
            &actor,
            Some("mcp-x"),
            false,
        )
        .unwrap_err();
    assert_eq!(e.code, "claim_refused");
    assert_eq!(e.data.unwrap()["reason"], "not_assigned");
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_79_an_agent_claims_and_completes_a_task_only_once_it_is_ready() {
    // R-3.3.79 (docs/decisions/2026-12-07-agents-claim-take-next-and-complete-a-task-only-from-its-sta.md):
    // from its start, else its due, in the vault's zone (Europe/London; now 2026-11-25T10:00Z);
    // `force` overrides; a person is not restricted.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    std::fs::write(
        dir.join("Inbox.md"),
        "# Inbox\n- [ ] Rent @due(2026-12-01) @every(month on 1) @assign(agent:test-agent) @id(t-rent)\n- [ ] Today @start(2026-11-25) @due(2026-12-10) @assign(agent:test-agent) @id(t-tday)\n- [ ] At noon @start(2026-11-25T12:00Z) @assign(agent:test-agent) @id(t-noon)\n",
    )
    .unwrap();
    let one = connect_as(dir, "test agent", "one").await;
    let e = err(&one, "claim_task", json!({ "id": "t-rent" })).await;
    assert_eq!(e["code"], "claim_refused");
    assert_eq!(
        e["data"],
        json!({
            "reason": "not_ready",
            "ready_at": "2026-12-01T00:00:00Z",
            "local": "2026-12-01",
            "timezone": "Europe/London",
            "from": "due",
        })
    );
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .contains("isn't ready until 2026-12-01"),
        "{e}"
    );
    // Its start is today: ready, though due later.
    let v = ok(&one, "claim_task", json!({ "id": "t-tday" })).await;
    assert_eq!(v["claimed"], true);
    // A time: from that instant.
    let e = err(&one, "claim_task", json!({ "id": "t-noon" })).await;
    assert_eq!(e["data"]["from"], "start");
    assert_eq!(e["data"]["ready_at"], "2026-11-25T12:00:00Z");
    assert_eq!(e["data"]["local"], "2026-11-25T12:00");
    let v = ok(&one, "claim_task", json!({ "id": "t-noon", "force": true })).await;
    assert_eq!(v["claimed"], true);
    // Completing without a claim is refused the same way, and writes nothing.
    let before = read(dir, "Inbox.md");
    let e = err(&one, "complete_task", json!({ "id": "t-rent" })).await;
    assert_eq!(e["code"], "claim_refused");
    assert_eq!(e["data"]["reason"], "not_ready");
    assert_eq!(read(dir, "Inbox.md"), before);
    let v = ok(
        &one,
        "complete_task",
        json!({ "id": "t-rent", "force": true }),
    )
    .await;
    let next = v["created_id"].as_str().unwrap().to_owned();
    assert!(
        read(dir, "Inbox.md").contains(&format!(
            "- [ ] Rent @due(2027-01-01) @every(month on 1) @assign(agent:test-agent) @prev(t-rent) @id({next})"
        )),
        "{}",
        read(dir, "Inbox.md")
    );
    // The next occurrence waits for its day too.
    let e = err(&one, "complete_task", json!({ "id": next })).await;
    assert_eq!(e["data"]["local"], "2027-01-01");
    // A person completes it whenever they like.
    service_in(dir)
        .call("complete_task", json!({ "id": next }), &Actor::Cli, false)
        .unwrap();
    let text = read(dir, "Inbox.md");
    let line = text
        .lines()
        .find(|l| l.contains(&format!("@id({next})")))
        .unwrap();
    assert!(line.starts_with("- [x] Rent"), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_79_an_agent_completes_only_a_task_it_has_claimed() {
    // R-3.3.79 (docs/decisions/2026-12-07-an-agent-completes-only-a-task-it-has-claimed.md):
    // "We should require claim for agents" (owner 2026-12-07). Unclaimed: `claim_refused`,
    // `not_claimed`, `hold` null; held by another agent: its hold; another instance of the
    // same agent: completes (assumed 2026-12-07, not confirmed); `force` overrides; a person
    // is not restricted; nothing is written on a refusal.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    std::fs::write(
        dir.join("Inbox.md"),
        "# Inbox\n- [ ] Write docs @assign(agent:test-agent) @id(t-docs)\n- [ ] Fix bug @assign(agent:test-agent) @id(t-bugs)\n- [ ] Plan party @assign(agent:other) @id(t-prty)\n- [ ] Tidy up @assign(agent:test-agent) @id(t-tidy)\n- [ ] Which venue? @assign(agent:test-agent) @id(t-venu)\n  - [ ] Hall\n  - [ ] Garden\n",
    )
    .unwrap();
    let one = connect_as(dir, "test agent", "one").await;
    let before = read(dir, "Inbox.md");
    let e = err(&one, "complete_task", json!({ "id": "t-docs" })).await;
    assert_eq!(e["code"], "claim_refused");
    assert_eq!(e["data"], json!({ "reason": "not_claimed", "hold": null }));
    let message = e["message"].as_str().unwrap();
    assert!(
        message.contains("nobody has claimed the task")
            && message.contains("claim it first (claim_task)"),
        "{e}"
    );
    assert_eq!(read(dir, "Inbox.md"), before);
    // Held by another agent: the refusal names it.
    let other = VaultService::shared(service_in(dir).handle());
    other
        .call_as(
            "claim_task",
            json!({ "id": "t-prty" }),
            &Actor::Agent("other".into()),
            Some("o1"),
            false,
        )
        .unwrap();
    let before = read(dir, "Inbox.md");
    let e = err(&one, "complete_task", json!({ "id": "t-prty" })).await;
    assert_eq!(e["data"]["reason"], "not_claimed");
    assert_eq!(e["data"]["hold"]["by"], json!(["agent:other"]));
    assert_eq!(e["data"]["hold"]["instance"], "o1");
    assert!(e["data"]["hold"]["since"].is_string(), "{e}");
    assert_eq!(e["data"]["hold"]["stale"], false);
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .contains("claim it once it is released"),
        "{e}"
    );
    assert_eq!(read(dir, "Inbox.md"), before);
    // Claimed by this instance, or another instance of the same agent: completes.
    ok(&one, "claim_task", json!({ "id": "t-docs" })).await;
    ok(&one, "complete_task", json!({ "id": "t-docs" })).await;
    let two = connect_as(dir, "test agent", "two").await;
    ok(&two, "claim_task", json!({ "id": "t-bugs" })).await;
    ok(&one, "complete_task", json!({ "id": "t-bugs" })).await;
    let text = read(dir, "Inbox.md");
    assert!(
        text.contains("- [x] Write docs") && text.contains("- [x] Fix bug"),
        "{text}"
    );
    // `force`: the operator's override.
    ok(
        &one,
        "complete_task",
        json!({ "id": "t-tidy", "force": true }),
    )
    .await;
    // A person: no claim needed, whoever holds it.
    service_in(dir)
        .call(
            "complete_task",
            json!({ "id": "t-prty" }),
            &Actor::Cli,
            false,
        )
        .unwrap();
    let text = read(dir, "Inbox.md");
    assert!(
        text.contains("- [x] Tidy up") && text.contains("- [x] Plan party"),
        "{text}"
    );
    // With an `option` too: a decision is claimed before it is decided (the decision's "with
    // or without `option`").
    let before = read(dir, "Inbox.md");
    let decide = json!({ "id": "t-venu", "option": "Garden" });
    let e = err(&one, "complete_task", decide.clone()).await;
    assert_eq!(e["code"], "claim_refused");
    assert_eq!(e["data"], json!({ "reason": "not_claimed", "hold": null }));
    assert_eq!(read(dir, "Inbox.md"), before);
    ok(&one, "claim_task", json!({ "id": "t-venu" })).await;
    ok(&one, "complete_task", decide).await;
    let text = read(dir, "Inbox.md");
    assert!(
        text.contains("- [x] Which venue?") && text.contains("  - [x] Garden"),
        "{text}"
    );
}

/// Calls each of `tools` on `service` for `t-mine` and asserts each fails with `sync_error`
/// naming `why` and leaves Inbox.md as it was.
fn assert_claims_refused_as_sync_error(
    dir: &Path,
    service: &VaultService,
    tools: &[&str],
    why: &str,
) {
    let before = read(dir, "Inbox.md");
    let actor = Actor::Agent("test-agent".into());
    for tool in tools {
        let e = service
            .call_as(tool, json!({ "id": "t-mine" }), &actor, Some("one"), false)
            .unwrap_err();
        assert_eq!(e.code, "sync_error", "{tool}: {e:?}");
        assert!(e.message.contains(why), "{tool}: {}", e.message);
        assert!(
            e.message.contains("nothing was claimed or released"),
            "{tool}: {}",
            e.message
        );
        assert_eq!(read(dir, "Inbox.md"), before, "{tool}");
    }
}

#[test]
fn r_3_4_30_a_server_without_a_usable_login_refuses_claims() {
    // R-3.4.30: a vault that syncs with a server whose client cannot be made (no login) never
    // claims locally: `sync_error`, and the file is unchanged.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    std::fs::write(
        dir.join("Inbox.md"),
        "# Inbox\n- [ ] Mine @status(In progress) @assign(agent:test-agent) @id(t-mine)\n",
    )
    .unwrap();
    let service = service_in(dir).with_confirm(vault_mcp::Confirm::Unavailable("no login".into()));
    assert_claims_refused_as_sync_error(dir, &service, &["claim_task", "release_task"], "no login");
}

/// A vault in `dir` with the task `t-mine` assigned to `agent:test-agent`, and a client of it
/// on a server reachable but too small to commit a file (its blobs at most 8 bytes).
fn too_small_server(dir: &Path) -> (vault_core::sync::MemoryServer, vault_core::sync::SyncClient) {
    vault(dir);
    std::fs::write(
        dir.join("Inbox.md"),
        "# Inbox\n- [ ] Mine @assign(agent:test-agent) @id(t-mine)\n",
    )
    .unwrap();
    let server = vault_core::sync::MemoryServer::new();
    server.set_max_blob_bytes(Some(8));
    let client = synced(&server, vault_open(dir), "laptop");
    (server, client)
}

#[test]
fn r_3_4_30_a_server_that_cannot_commit_the_claim_is_a_sync_error() {
    // R-3.4.30: the server is reachable but cannot commit the file (too large for it): not
    // `offline`, `sync_error`, and the claim is put back.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let (_server, client) = too_small_server(dir);
    let service = service_in(dir).with_confirm(vault_mcp::Confirm::Server(Arc::new(client), None));
    assert_claims_refused_as_sync_error(dir, &service, &["claim_task"], "did not confirm");
}

#[test]
fn r_3_3_62_a_refusal_left_from_an_earlier_round_says_nothing_of_this_one() {
    // R-3.3.62, R-3.4.30 (review vault-mcp#1): a certificate refusal recorded in an earlier
    // round (a catch-up pull whose failure was not a claim's) is forgotten when the next claim
    // starts, so that claim's own failure is said as itself, not as an untrusted server.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let (_server, client) = too_small_server(dir);
    let seen = Arc::new(std::sync::Mutex::new(Some(
        "the server's certificate changed".to_owned(),
    )));
    let slot = Arc::clone(&seen);
    let explain: vault_mcp::Explain = Arc::new(move || slot.lock().unwrap().take());
    let service =
        service_in(dir).with_confirm(vault_mcp::Confirm::Server(Arc::new(client), Some(explain)));
    assert_claims_refused_as_sync_error(dir, &service, &["claim_task"], "did not confirm");
    assert_eq!(
        *seen.lock().unwrap(),
        None,
        "the leftover refusal was forgotten"
    );
}

/// A client of `server` on the vault `vault`, as device `name`.
fn synced(
    server: &vault_core::sync::MemoryServer,
    vault: Vault,
    name: &str,
) -> vault_core::sync::SyncClient {
    let transport = server.connect("agent:test-agent".parse().unwrap(), None);
    vault_core::sync::SyncClient::new(
        vault,
        Arc::new(transport),
        vault_core::sync::SyncOptions::new(name.parse().unwrap(), name),
    )
}

/// A new in-process server with clients on the vault in `a_dir` (device `laptop`, synced
/// first) and on a clone of it in a new folder (device `desktop`, its config copied, then
/// synced).
fn two_synced(
    a_dir: &Path,
) -> (
    vault_core::sync::MemoryServer,
    tempfile::TempDir,
    vault_core::sync::SyncClient,
    vault_core::sync::SyncClient,
) {
    let server = vault_core::sync::MemoryServer::new();
    let tmp_b = tempfile::tempdir().unwrap();
    let b_dir = tmp_b.path();
    let a_client = synced(&server, vault_open(a_dir), "laptop");
    a_client.sync().unwrap();
    std::fs::create_dir_all(b_dir.join(".allmend")).unwrap();
    std::fs::copy(
        a_dir.join(vault_core::vault::CONFIG_PATH),
        b_dir.join(vault_core::vault::CONFIG_PATH),
    )
    .unwrap();
    let b_client = synced(&server, vault_open(b_dir), "desktop");
    b_client.sync().unwrap();
    (server, tmp_b, a_client, b_client)
}

#[test]
fn r_3_4_30_a_task_without_an_id_moved_by_the_pull_is_not_claimed_in_its_place() {
    // R-3.3.79, R-3.4.30 (review finding delta1#1): `next --claim` picks a task without an
    // `@id` by its place; another device then inserts a task above it, so the claim's pull
    // moves it. The claim must not take the task now at that place, and once decided again
    // on the pulled note it claims the task it chose.
    use vault_core::ops::{Claimant, TaskRef};
    use vault_core::session::ClaimResult;
    let tmp_a = tempfile::tempdir().unwrap();
    let a_dir = tmp_a.path();
    vault(a_dir);
    std::fs::write(
        a_dir.join("Inbox.md"),
        "# Inbox\n- [ ] Mine @assign(agent:test-agent)\n",
    )
    .unwrap();
    let (_server, tmp_b, a_client, b_client) = two_synced(a_dir);
    let b_dir = tmp_b.path();
    assert_eq!(read(b_dir, "Inbox.md"), read(a_dir, "Inbox.md"));

    let service =
        service_in(a_dir).with_confirm(vault_mcp::Confirm::Server(Arc::new(a_client), None));
    let mut s = service.session();
    s.refresh().unwrap();
    let claimant = Claimant {
        by: Some("agent:test-agent".into()),
        instance: Some("one".into()),
        mode: Some(vault_core::vault::ClaimMode::Assigned),
    };
    let at = s.next_task("agent:test-agent", &claimant).unwrap();
    assert_eq!(s.note(&at.path).unwrap().tasks[at.index].title, "Mine");

    // B puts another task of the agent's above it and syncs, before A's claim pulls.
    std::fs::write(
        b_dir.join("Inbox.md"),
        "# Inbox\n- [ ] Other @assign(agent:test-agent)\n- [ ] Mine @assign(agent:test-agent)\n",
    )
    .unwrap();
    b_client.sync().unwrap();

    let actor = Actor::Agent("test-agent".into());
    let confirm = service.confirm().clone();
    let r = vault_mcp::claim_at(&mut s, &at, &claimant, false, &actor, &confirm).unwrap();
    assert!(r.is_none(), "{r:?}");
    let pulled = read(a_dir, "Inbox.md");
    assert_eq!(
        pulled,
        "# Inbox\n- [ ] Other @assign(agent:test-agent)\n- [ ] Mine @assign(agent:test-agent)\n",
        "nothing claimed"
    );

    // Decided again on the pulled note, the task it chose is claimed, and only that one.
    let mine = TaskRef {
        path: at.path.clone(),
        index: 1,
    };
    let r = vault_mcp::claim_at(&mut s, &mine, &claimant, false, &actor, &confirm).unwrap();
    assert!(matches!(r, Some(ClaimResult::Claimed { .. })), "{r:?}");
    let claimed = read(a_dir, "Inbox.md");
    let lines: Vec<&str> = claimed.lines().collect();
    assert_eq!(lines[1], "- [ ] Other @assign(agent:test-agent)");
    assert!(
        lines[2].starts_with("- [ ] Mine") && lines[2].contains("@id("),
        "{claimed}"
    );

    // No task at that place at all: `not_found`, nothing written.
    let gone = TaskRef {
        path: at.path.clone(),
        index: 9,
    };
    let e = vault_mcp::claim_at(&mut s, &gone, &claimant, false, &actor, &confirm).unwrap_err();
    assert_eq!(e.code, "not_found");
    assert_eq!(read(a_dir, "Inbox.md"), claimed);
}

/// The claim notes in `dir`'s history, in order.
fn claim_notes(dir: &Path) -> Vec<vault_core::history::ClaimAction> {
    vault_open(dir)
        .history()
        .list(&vault_core::history::ChangeFilter::default())
        .unwrap()
        .iter()
        .filter_map(|r| r.claim.as_ref().map(|c| c.action))
        .collect()
}

#[test]
fn r_3_4_30_with_a_server_a_claim_that_changes_nothing_in_the_file_is_refused() {
    // R-3.4.30 (assumed 2026-11-29, not confirmed; review question vault-core-sync#4): in a
    // vault without statuses, a claim of a task already assigned to the claimant changes
    // nothing in the file, so the server, which settles claims between devices by the file,
    // cannot confirm it. Two devices claiming the same task are both refused with the reason
    // (`claim_refused`, `unconfirmable`; CLI exit 7), nothing is written and no claim note is
    // kept. Without a server the same claim still works.
    const MINE: &str = "# Inbox\n- [ ] Mine @assign(agent:test-agent) @id(t-mine)\n";
    let tmp_a = tempfile::tempdir().unwrap();
    let a_dir = tmp_a.path();
    let mut config = VaultConfig::new("Test vault", "Europe/London");
    config.statuses = Some(Vec::new());
    Vault::init(
        Arc::new(NativeFs::new(a_dir)),
        config,
        &Actor::System,
        env(7),
    )
    .unwrap();
    std::fs::write(a_dir.join("Inbox.md"), MINE).unwrap();
    let (_server, tmp_b, a_client, b_client) = two_synced(a_dir);
    let b_dir = tmp_b.path();
    assert_eq!(read(b_dir, "Inbox.md"), MINE);
    let (a_notes, b_notes) = (claim_notes(a_dir), claim_notes(b_dir));

    let actor = Actor::Agent("test-agent".into());
    for (dir, client, instance) in [(a_dir, a_client, "one"), (b_dir, b_client, "two")] {
        let service =
            service_in(dir).with_confirm(vault_mcp::Confirm::Server(Arc::new(client), None));
        let e = service
            .call_as(
                "claim_task",
                json!({ "id": "t-mine" }),
                &actor,
                Some(instance),
                false,
            )
            .unwrap_err();
        assert_eq!(e.code, "claim_refused", "{instance}: {e:?}");
        assert_eq!(
            e.data.as_ref().and_then(|d| d["reason"].as_str()),
            Some("unconfirmable"),
            "{instance}: {e:?}"
        );
        assert!(
            e.message.contains("no statuses")
                && e.message.contains("already assigned to you")
                && e.message.contains("can't confirm"),
            "{instance}: {}",
            e.message
        );
        assert_eq!(read(dir, "Inbox.md"), MINE, "{instance}");
    }
    assert_eq!(claim_notes(a_dir), a_notes);
    assert_eq!(claim_notes(b_dir), b_notes);

    // Without a server, the claim works in the one folder as before (R-3.3.79).
    let local = service_in(a_dir);
    let v = local
        .call_as(
            "claim_task",
            json!({ "id": "t-mine" }),
            &actor,
            Some("one"),
            false,
        )
        .unwrap();
    assert_eq!(v["claimed"], json!(true), "{v}");
    assert_eq!(v["already"], json!(false), "{v}");
    assert_eq!(read(a_dir, "Inbox.md"), MINE);
    assert_eq!(
        claim_notes(a_dir).last(),
        Some(&vault_core::history::ClaimAction::Claim)
    );
}

#[test]
fn r_3_4_30_with_a_server_releasing_a_claim_that_never_reached_it_succeeds() {
    // R-3.4.30 (assumed 2026-11-29, not confirmed; review question vault-core-sync#1):
    // regression, `release_task` of a claim that changed nothing in the file failed with
    // `sync_error` on every try once a server was set, so the task stayed held until stale.
    // The claim is made as before a server was set (no statuses, the agent already assigned,
    // so it assigned no one); then the server is set and the release counts locally.
    const MINE: &str = "# Inbox\n- [ ] Mine @assign(agent:test-agent) @id(t-mine)\n";
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let mut config = VaultConfig::new("Test vault", "Europe/London");
    config.statuses = Some(Vec::new());
    Vault::init(Arc::new(NativeFs::new(dir)), config, &Actor::System, env(7)).unwrap();
    std::fs::write(dir.join("Inbox.md"), MINE).unwrap();
    let actor = Actor::Agent("test-agent".into());
    let v = service_in(dir)
        .call_as(
            "claim_task",
            json!({ "id": "t-mine" }),
            &actor,
            Some("one"),
            false,
        )
        .unwrap();
    assert_eq!(v["claimed"], json!(true), "{v}");
    assert_eq!(read(dir, "Inbox.md"), MINE);

    let server = vault_core::sync::MemoryServer::new();
    let client = synced(&server, vault_open(dir), "laptop");
    client.sync().unwrap();
    let service = service_in(dir).with_confirm(vault_mcp::Confirm::Server(Arc::new(client), None));
    // Still held: another instance is refused.
    let e = service
        .call_as(
            "claim_task",
            json!({ "id": "t-mine" }),
            &actor,
            Some("two"),
            false,
        )
        .unwrap_err();
    assert_eq!(e.code, "claim_refused", "{e:?}");
    let v = service
        .call_as(
            "release_task",
            json!({ "id": "t-mine" }),
            &actor,
            Some("one"),
            false,
        )
        .unwrap();
    assert_eq!(v["released"], json!(true), "{v}");
    assert_eq!(read(dir, "Inbox.md"), MINE);
    assert_eq!(
        claim_notes(dir),
        vec![
            vault_core::history::ClaimAction::Claim,
            vault_core::history::ClaimAction::Release
        ]
    );
    // The hold has ended: releasing again finds nothing held.
    let v = service
        .call_as(
            "release_task",
            json!({ "id": "t-mine" }),
            &actor,
            Some("one"),
            false,
        )
        .unwrap();
    assert_eq!(v["released"], json!(false), "{v}");
}

/// A vault whose task `t-1a2b` has `CMS comparison` (which links to `Sanity`), a text bullet and
/// `Keys` (which holds a token) in its `Context:` list, and a client of it.
async fn context_vault(dir: &Path) -> Client {
    vault(dir);
    std::fs::write(
        dir.join("CMS comparison.md"),
        "# CMS comparison\nSanity or Contentful, see [[Sanity]].\n",
    )
    .unwrap();
    std::fs::write(dir.join("Sanity.md"), "# Sanity\nA hosted CMS.\n").unwrap();
    let token = format!("ghp_{}", "a".repeat(36));
    std::fs::write(
        dir.join("Keys.md"),
        format!("# Keys\nThe token is {token}.\n"),
    )
    .unwrap();
    let client = connect(dir, false).await;
    ok(
        &client,
        "update_task",
        json!({ "id": "t-1a2b", "context": ["CMS comparison", "Keys"] }),
    )
    .await;
    client
}

/// `get_task_context` for `t-1a2b` with `options`.
async fn context_of(client: &Client, options: Value) -> Value {
    let mut args = json!({ "id": "t-1a2b" });
    for (k, v) in options.as_object().unwrap() {
        args[k] = v.clone();
    }
    ok(client, "get_task_context", args).await
}

/// The paths of a pack's `items`.
fn pack_paths(pack: &Value) -> Vec<String> {
    pack["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["path"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_89_a_pack_is_links_and_exclude_leaves_out_found_ones() {
    // Decision 2026-11-30-a-context-pack-is-text-and-links-the-agent-follows-the-links: an
    // attached note is a link, never its content (a token in it included: there is no secret
    // check); `exclude` leaves out a found item and never an attached one.
    let tmp = tempfile::tempdir().unwrap();
    let client = context_vault(tmp.path()).await;
    let plain = context_of(&client, json!({})).await;
    assert_eq!(
        plain.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["items", "task"]
    );
    let items = plain["items"].as_array().unwrap();
    for i in &items[1..] {
        let text = i["text"].as_str().unwrap();
        assert!(
            !text.contains("ghp_") && !text.contains("Contentful"),
            "{i}"
        );
        let keys: Vec<&String> = i.as_object().unwrap().keys().collect();
        assert_eq!(
            keys,
            [
                "heading", "id", "kind", "line", "name", "path", "reason", "text", "tier", "title",
                "why"
            ],
            "{i}"
        );
    }
    let keys = items.iter().find(|i| i["path"] == "Keys.md").unwrap();
    assert_eq!(keys["tier"], "attached");
    assert_eq!(keys["kind"], "note");
    assert_eq!(keys["name"], "Keys.md");
    assert!(pack_paths(&plain).contains(&"CMS comparison.md".to_owned()));
    // An attached item stays whatever `exclude` names; a found one goes.
    let without = context_of(&client, json!({ "exclude": ["CMS comparison.md"] })).await;
    assert!(pack_paths(&without).contains(&"CMS comparison.md".to_owned()));
    let found: Vec<&Value> = items
        .iter()
        .filter(|i| !["task", "attached"].contains(&i["tier"].as_str().unwrap()))
        .collect();
    assert!(!found.is_empty(), "{plain}");
    let name = found[0]["name"].as_str().unwrap();
    let without = context_of(&client, json!({ "exclude": [name] })).await;
    assert!(
        without["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["name"] != name
                || ["task", "attached"].contains(&i["tier"].as_str().unwrap())),
        "{without}"
    );
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_89_get_task_context_refuses_the_removed_parameters() {
    // Decision 2026-11-30-a-context-pack-is-text-and-links-the-agent-follows-the-links: no
    // budget, no `expand`, no secret check; each is an unknown parameter now, and the tool's
    // schema has only `id`, `exclude` and `include` (and `vault`, as every tool).
    let tmp = tempfile::tempdir().unwrap();
    let client = context_vault(tmp.path()).await;
    for (k, v) in [
        ("budget", json!(5000)),
        ("expand", json!("CMS comparison.md")),
        ("allow_secrets", json!(["Keys.md"])),
    ] {
        let mut args = json!({ "id": "t-1a2b" });
        args[k] = v;
        assert_eq!(
            err(&client, "get_task_context", args).await["code"],
            "invalid_input",
            "{k}"
        );
    }
    let tools = client.list_all_tools().await.unwrap();
    let tool = tools.iter().find(|t| t.name == "get_task_context").unwrap();
    let props: Vec<&String> = tool.input_schema["properties"]
        .as_object()
        .unwrap()
        .keys()
        .collect();
    assert_eq!(props, ["exclude", "id", "include", "vault"]);
    let description = tool.description.as_deref().unwrap_or_default();
    assert!(
        description.contains("open the ones you need with `read_note` or `get_task`"),
        "{description}"
    );
    assert!(description.contains("not a limit"), "{description}");
    // The cap as the pack applies it (R-3.10.34, `CONTEXT_TIER_CAP`): per tier, and never on
    // what the task links to.
    assert!(
        description.contains("at most 10 per tier except what the task links to"),
        "{description}"
    );
    assert_eq!(vault_core::session::CONTEXT_TIER_CAP, 10);
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_89_get_task_context_and_update_task_context() {
    // R-3.3.89: the pack in one call, read-only; `update_task`'s `context` writes the list.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    std::fs::write(
        dir.join("CMS comparison.md"),
        "# CMS comparison\nSanity or Contentful.\n",
    )
    .unwrap();
    let client = connect(dir, false).await;
    let written = ok(
        &client,
        "update_task",
        json!({ "id": "t-1a2b", "context": ["CMS comparison", "[[@t-0001]] — the call"] }),
    )
    .await;
    assert_eq!(written["changes"].as_array().unwrap().len(), 1);
    let text = read(dir, "projects/Website relaunch/index.md");
    assert!(
        text.ends_with("  Compare two options.\n  Context:\n    - [[CMS comparison]]\n    - [[@t-0001]] — the call\n"),
        "{text}"
    );
    let pack = ok(&client, "get_task_context", json!({ "id": "t-1a2b" })).await;
    assert_eq!(pack["task"]["id"], "t-1a2b");
    let items = pack["items"].as_array().unwrap();
    assert_eq!(items[0]["tier"], "task");
    assert_eq!(items[1]["path"], "CMS comparison.md");
    assert_eq!(items[1]["reason"], "attached by agent:test-agent");
    assert_eq!(items[1]["why"]["kind"], "attached");
    assert_eq!(items[2]["id"], "t-0001");
    // An attached task is a link with its title; the words after the link are its text.
    assert_eq!(items[2]["text"], "the call");
    assert_eq!(items[2]["kind"], "task");
    // `include` reaches the pack: `attached` gives the task and its list alone; an unknown
    // tier (`expanded` is gone with the decision) is invalid_input (R-3.3.89).
    let attached = ok(
        &client,
        "get_task_context",
        json!({ "id": "t-1a2b", "include": ["attached"] }),
    )
    .await;
    let tiers: Vec<&str> = attached["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["tier"].as_str().unwrap())
        .collect();
    assert_eq!(tiers, ["task", "attached", "attached"]);
    assert!(items.len() > tiers.len(), "{items:?}");
    for tier in ["all", "expanded"] {
        assert_eq!(
            err(
                &client,
                "get_task_context",
                json!({ "id": "t-1a2b", "include": [tier] })
            )
            .await["code"],
            "invalid_input",
            "{tier}"
        );
    }
    // An unknown id is not_found.
    assert_eq!(
        err(&client, "get_task_context", json!({ "id": "t-zzzz" })).await["code"],
        "not_found"
    );
    // An entry with no link is refused, nothing written.
    assert_eq!(
        err(
            &client,
            "update_task",
            json!({ "id": "t-1a2b", "context": ["[x] no"] })
        )
        .await["code"],
        "invalid_input"
    );
    assert_eq!(read(dir, "projects/Website relaunch/index.md"), text);
    // `[]` removes the list.
    ok(
        &client,
        "update_task",
        json!({ "id": "t-1a2b", "context": [] }),
    )
    .await;
    assert_eq!(read(dir, "projects/Website relaunch/index.md"), PROJECT);
    client.cancel().await.unwrap();
    // A read-only (viewer) server offers it.
    let client = connect(dir, true).await;
    let pack = ok(&client, "get_task_context", json!({ "id": "t-1a2b" })).await;
    assert_eq!(pack["items"][0]["tier"], "task");
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_89_update_task_context_add_text_writes_text_bullets_attributed_to_the_agent() {
    // Decision 2026-11-30-a-context-pack-is-text-and-links-the-agent-follows-the-links: an
    // agent adds context as people do, text (a summary) or links. `context_add_text` writes each
    // text word for word as a bullet without a link (a link inside it kept as text, a leading
    // `- ` dropped as the bullet is one already), `get_task_context` gives it as text attributed
    // to the agent, and history records the agent. Before, only the app could write one: a plain
    // text in `context` is a note name and became `[[text]]`.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    std::fs::write(
        dir.join("CMS comparison.md"),
        "# CMS comparison
",
    )
    .unwrap();
    let path = "projects/Website relaunch/index.md";
    let client = connect(dir, false).await;
    let summary = "Sanity wins on price; the table is in [[CMS comparison]] — ask Sam";
    let written = ok(
        &client,
        "update_task",
        json!({ "id": "t-1a2b", "context_add_text": [summary, "- Check the licence", "  "] }),
    )
    .await;
    assert_eq!(written["changes"].as_array().unwrap().len(), 1);
    let want = format!("{PROJECT}  Context:\n    - {summary}\n    - Check the licence\n");
    assert_eq!(read(dir, path), want);
    let task = ok(&client, "get_task", json!({ "id": "t-1a2b" })).await;
    assert_eq!(task["context"], json!([summary, "Check the licence"]));
    let pack = ok(&client, "get_task_context", json!({ "id": "t-1a2b" })).await;
    // Each attached item's kind, text and reason.
    let attached: Vec<[&str; 3]> = pack["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["tier"] == "attached")
        .map(|i| ["kind", "text", "reason"].map(|k| i[k].as_str().unwrap()))
        .collect();
    assert_eq!(
        attached,
        [
            ["text", summary, "attached by agent:test-agent"],
            ["text", "Check the licence", "attached by agent:test-agent"],
        ]
    );
    let history = ok(&client, "recent_changes", json!({ "path": path })).await;
    let changes = history["changes"].as_array().unwrap();
    // Newest last: the write of the texts.
    assert_eq!(
        changes.last().unwrap()["actor"],
        "agent:test-agent",
        "{history}"
    );
    // A text the list has is not written again; with `context` the texts follow its list.
    let again = ok(
        &client,
        "update_task",
        json!({ "id": "t-1a2b", "context_add_text": ["Check the licence"] }),
    )
    .await;
    assert_eq!(again["changes"].as_array().unwrap().len(), 0, "{again}");
    ok(
        &client,
        "update_task",
        json!({ "id": "t-1a2b", "context": ["CMS comparison", summary], "context_add_text": ["Due Friday"] }),
    )
    .await;
    let want = format!(
        "{PROJECT}  Context:\n    - [[CMS comparison]]\n    - {summary}\n    - Due Friday\n"
    );
    assert_eq!(read(dir, path), want);
    // A text that would read back as a link, a task or a quote, or that has a line break, is
    // refused and nothing is written.
    for bad in [
        "[[CMS comparison]] has the table",
        "[ ] not a task",
        "> a quote",
        "two\nlines",
    ] {
        let e = err(
            &client,
            "update_task",
            json!({ "id": "t-1a2b", "context_add_text": [bad] }),
        )
        .await;
        assert_eq!(e["code"], "invalid_input", "{bad}: {e}");
    }
    assert_eq!(read(dir, path), want);
    let tools = client.list_all_tools().await.unwrap();
    let tool = tools.iter().find(|t| t.name == "update_task").unwrap();
    assert!(tool.input_schema["properties"]["context_add_text"].is_object());
    assert!(
        tool.description
            .as_deref()
            .unwrap_or_default()
            .contains("`context_add_text` adds text bullets")
    );
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_1_72_update_task_keeps_an_unlinked_bullet_given_back_and_links_its_name() {
    // Review question delta2#1 (assumed 2026-11-30): `get_task` gives a bullet without a link
    // as written; given back exactly, it stays as written; `[[CMS comparison]]` beside it is a
    // new link to that note, not that bullet. Before, the link was taken for the bullet and
    // nothing was written.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    let path = dir.join("projects/Website relaunch/index.md");
    std::fs::write(
        &path,
        format!("{PROJECT}  Context:\n    - CMS comparison\n"),
    )
    .unwrap();
    std::fs::write(dir.join("CMS comparison.md"), "# CMS comparison\n").unwrap();
    let client = connect(dir, false).await;
    let task = ok(&client, "get_task", json!({ "id": "t-1a2b" })).await;
    assert_eq!(task["context"], json!(["CMS comparison"]));
    let written = ok(
        &client,
        "update_task",
        json!({ "id": "t-1a2b", "context": ["CMS comparison", "[[CMS comparison]]"] }),
    )
    .await;
    assert_eq!(written["changes"].as_array().unwrap().len(), 1);
    assert_eq!(
        read(dir, "projects/Website relaunch/index.md"),
        format!("{PROJECT}  Context:\n    - CMS comparison\n    - [[CMS comparison]]\n")
    );
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_91_the_work_on_task_prompt_names_the_task() {
    let tmp = tempfile::tempdir().unwrap();
    vault(tmp.path());
    let client = connect(tmp.path(), false).await;
    let mut args = serde_json::Map::new();
    args.insert("id".into(), json!("t-1a2b"));
    let p = client
        .get_prompt(GetPromptRequestParams::new("work-on-task").with_arguments(args))
        .await
        .unwrap();
    let content = serde_json::to_value(&p.messages[0].content).unwrap();
    assert_eq!(
        content["text"].as_str().unwrap(),
        vault_core::vault::work_on_task_prompt("t-1a2b", "Pick a CMS", &[])
    );
    let mut args = serde_json::Map::new();
    args.insert("id".into(), json!("t-zzzz"));
    assert!(
        client
            .get_prompt(GetPromptRequestParams::new("work-on-task").with_arguments(args))
            .await
            .is_err()
    );
    assert!(
        client
            .get_prompt(GetPromptRequestParams::new("work-on-task"))
            .await
            .is_err()
    );
    client.cancel().await.unwrap();
}

#[test]
fn r_3_3_91_the_ready_prompt_names_only_tools_that_exist() {
    // CLAUDE.md "Claims match the code": every `snake_case` name in backticks in the prompt is
    // a tool of the server, and so is every one in the app's ready prompt in each locale
    // (R-3.6.85), whatever the language around it.
    let names: Vec<&str> = TOOLS.iter().map(|t| t.name).collect();
    let tools_in = |text: &str| -> Vec<String> {
        text.split('`')
            .skip(1)
            .step_by(2)
            .filter(|w| {
                !w.is_empty()
                    && w.chars().all(|c| c.is_ascii_lowercase() || c == '_')
                    && w.contains('_')
            })
            // Arguments of the tools, not tools.
            .filter(|w| !["add_blocked_by"].contains(w))
            .map(str::to_owned)
            .collect()
    };
    let english = vault_core::vault::work_on_task_prompt("t-1", "T", &["A.md".into()]);
    let prompt_tools = tools_in(&english);
    assert_eq!(
        prompt_tools,
        [
            "get_task_context",
            "read_note",
            "get_task",
            "claim_task",
            "create_task",
            "update_task",
            "complete_task"
        ]
    );
    for n in &prompt_tools {
        assert!(names.contains(&n.as_str()), "{n}");
    }
    let locales = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/i18n/locales");
    let mut checked = 0;
    for entry in std::fs::read_dir(&locales).unwrap() {
        let path = entry.unwrap().path();
        let catalogue: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        for key in ["readyPrompt", "readyPromptCli"] {
            let Some(text) = catalogue[format!("give.{key}")].as_str() else {
                continue;
            };
            checked += 1;
            for n in tools_in(text) {
                assert!(
                    names.contains(&n.as_str()),
                    "{}: `{n}` is no tool",
                    path.display()
                );
            }
        }
    }
    assert!(checked >= 12, "{checked}");
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_91_the_managed_block_names_only_tools_and_arguments_that_exist() {
    // CLAUDE.md "Claims match the code" (review finding vault-core-vault-history#1): every tool
    // the AGENTS.md block names after "MCP " is one the server lists, and an argument it names
    // with it ("MCP `update_task` with `context`", "`outcome` in MCP `complete_task`") is in
    // that tool's input schema.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    let client = connect(dir, false).await;
    let tools = client.list_all_tools().await.unwrap();
    let has = |tool: &str, arg: &str| {
        tools
            .iter()
            .find(|t| t.name == tool)
            .unwrap_or_else(|| panic!("`{tool}` is no tool"))
            .input_schema
            .get("properties")
            .and_then(|p| p.as_object())
            .is_some_and(|p| p.contains_key(arg))
    };
    let body: String = vault_core::vault::GUIDE_BODY
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut named = 0;
    for (i, part) in body.split("MCP `").enumerate().skip(1) {
        let (tool, rest) = part.split_once('`').unwrap();
        assert!(tools.iter().any(|t| t.name == tool), "`{tool}` is no tool");
        named += 1;
        if let Some(arg) = rest
            .strip_prefix(" with `")
            .and_then(|r| r.split_once('`'))
            .map(|(a, _)| a)
        {
            assert!(has(tool, arg), "`{tool}` takes no `{arg}`");
        }
        // "`outcome` in MCP `complete_task`": the argument named just before.
        let before = body.split("MCP `").nth(i - 1).unwrap();
        if let Some(arg) = before
            .strip_suffix(" in ")
            .and_then(|b| b.strip_suffix('`'))
            .and_then(|b| b.rsplit_once('`'))
            .map(|(_, a)| a)
        {
            assert!(has(tool, arg), "`{tool}` takes no `{arg}`");
        }
    }
    assert!(named >= 5, "{named}");
    assert!(body.contains("MCP `read_note` and `get_task`"));
    assert!(has("update_task", "context"));
}

/// The id written on the first line of `text` that holds `marker`.
fn id_on_line(text: &str, marker: &str) -> String {
    text.lines()
        .find(|l| l.contains(marker))
        .and_then(|l| l.split("@id(").nth(1))
        .and_then(|r| r.split(')').next())
        .unwrap_or_else(|| panic!("no id on `{marker}` in {text}"))
        .to_owned()
}

#[test]
fn r_3_3_103_start_procedure_places_the_run_and_complete_task_names_the_chosen_option() {
    // R-3.3.103: a run with no `note`, `heading` or `project` goes to the procedure's project's
    // note; `project` and `note` with `heading` put it where they say. R-3.1.79: `complete_task`
    // with an option not the first reports that option's id, not the cancelled first one's.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    std::fs::create_dir_all(dir.join("Shop/sops")).unwrap();
    std::fs::write(
        dir.join("Shop/index.md"),
        "---\ntype: project\nkey: shop\n---\n# Shop\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("Shop/sops/Ship.md"),
        "---\ntype: procedure\n---\n# Ship\n- [ ] Pack\n- [ ] Carrier?\n  - [ ] Post → [[#Post]]\n  - [ ] Courier → [[#Courier]]\n## Post\n- [ ] Stamp\n## Courier\n- [ ] Book a pickup\n",
    )
    .unwrap();
    std::fs::write(dir.join("Plan.md"), "# Plan\n\n## Queue\n\n## Later\n").unwrap();
    let service = service_in(dir);
    let agent = Actor::Agent("claude".into());
    let call = |name: &str, args: Value| service.call(name, args, &agent, false);
    let inbox = read(dir, "Inbox.md");
    let default = call(
        "start_procedure",
        json!({ "procedure": "Shop/sops/Ship.md" }),
    )
    .unwrap();
    let shop = read(dir, "Shop/index.md");
    let run = default["task_id"].as_str().unwrap();
    assert!(
        shop.contains(&format!("- [ ] Ship [[Ship]] @id({run})")),
        "{shop}"
    );
    assert_eq!(read(dir, "Inbox.md"), inbox);
    call(
        "start_procedure",
        json!({ "procedure": "Shop/sops/Ship.md", "project": "shop", "title": "Ship again" }),
    )
    .unwrap();
    assert!(read(dir, "Shop/index.md").contains("- [ ] Ship again [[Ship]]"));
    call(
        "start_procedure",
        json!({ "procedure": "Shop/sops/Ship.md", "note": "Plan.md", "heading": "Queue", "title": "Queued" }),
    )
    .unwrap();
    let plan = read(dir, "Plan.md");
    let (queue, later) = plan.split_once("## Later").unwrap();
    assert!(
        queue.contains("- [ ] Queued [[Ship]]") && !later.contains("Queued"),
        "{plan}"
    );
    assert_eq!(read(dir, "Inbox.md"), inbox);
    let decision = id_on_line(&plan, "Carrier?");
    // `force`: the agent holds no claim on the decision (docs/decisions/2026-12-07-an-agent-completes-only-a-task-it-has-claimed.md;
    // the call had no `force` before that rule).
    let done = call(
        "complete_task",
        json!({ "id": decision, "option": "2", "force": true }),
    )
    .unwrap();
    let plan = read(dir, "Plan.md");
    assert!(
        plan.contains("Book a pickup") && !plan.contains("Stamp"),
        "{plan}"
    );
    assert_eq!(
        done["task_id"],
        id_on_line(&plan, "Courier →").as_str(),
        "{plan}"
    );
}

#[test]
fn r_3_3_103_list_procedures_start_procedure_and_decide_with_an_option() {
    // R-3.3.103, R-3.1.78, R-3.1.79: `list_procedures` gives each procedure with its project
    // and inputs (a project's own first); `start_procedure` writes the run as the agent and
    // gives its id; `complete_task` with `option` ticks it and adds the chosen branch in one
    // change; refusals write nothing; the procedure is never written.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    let procedure = "---\ntype: procedure\ninputs: [client]\n---\n# Onboarding\n- [ ] Folder for {{client}} @due(+1d)\n- [ ] Which plan? @id(t-9z9z)\n  - [ ] Standard → [[#Standard]]\n  - [ ] Enterprise → [[#Enterprise]]\n- [ ] Kick-off\n## Standard\n- [ ] Standard setup\n## Enterprise\n- [ ] Security review\n";
    std::fs::write(dir.join("Onboarding.md"), procedure).unwrap();
    std::fs::create_dir_all(dir.join("Web/sops")).unwrap();
    std::fs::write(
        dir.join("Web/index.md"),
        "---\ntype: project\nkey: web\n---\n# Web\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("Web/sops/Release.md"),
        "---\ntype: procedure\n---\n# Release\n- [ ] Tag\n",
    )
    .unwrap();
    let service = service_in(dir);
    let agent = Actor::Agent("claude".into());
    let call = |name: &str, args: Value| service.call(name, args, &agent, false);
    let all = call("list_procedures", json!({})).unwrap();
    assert_eq!(
        all["procedures"],
        json!([
            { "path": "Onboarding.md", "title": "Onboarding", "project": null, "inputs": ["client"] },
            { "path": "Web/sops/Release.md", "title": "Release", "project": "web", "inputs": [] },
        ])
    );
    let web = call("list_procedures", json!({ "project": "Web" })).unwrap();
    assert_eq!(web["procedures"][0]["title"], "Release");
    assert_eq!(web["procedures"][1]["title"], "Onboarding");
    let started = call(
        "start_procedure",
        json!({ "procedure": "onboarding.md", "inputs": { "client": "Acme" }, "note": "Runs.md" }),
    )
    .unwrap();
    let run = started["task_id"].as_str().unwrap().to_owned();
    assert_eq!(started["changes"].as_array().unwrap().len(), 1);
    let text = read(dir, "Runs.md");
    let head = format!("- [ ] Onboarding: Acme [[Onboarding]] @id({run}) @procedure-version(");
    assert!(text.starts_with(&head), "{text}");
    assert!(text.contains(") @procedure(Onboarding.md)\n  Inputs:\n  - client: Acme\n  - [ ] Folder for Acme @due("), "{text}");
    assert!(!text.contains("t-9z9z"), "{text}");
    assert_eq!(read(dir, "Onboarding.md"), procedure);
    let v = call("get_task", json!({ "id": run })).unwrap();
    assert_eq!(v["task"]["title"], "Onboarding: Acme [[Onboarding]]", "{v}");
    let decision = id_on_line(&text, "Which plan?");
    // R-3.3.104: `get_task` gives the run: how far along, the decision it waits on.
    assert_eq!(v["run"]["progress"], json!({ "done": 0, "total": 3 }));
    assert_eq!(v["run"]["waiting"]["id"], decision.as_str());
    // `force`: the agent holds no claim on the decision (docs/decisions/2026-12-07-an-agent-completes-only-a-task-it-has-claimed.md;
    // the call had no `force` before that rule).
    let done = call(
        "complete_task",
        json!({ "id": decision, "option": "Standard", "outcome": "Small team", "force": true }),
    )
    .unwrap();
    assert_eq!(done["changes"].as_array().unwrap().len(), 1);
    let text = read(dir, "Runs.md");
    assert!(
        text.contains("Standard setup") && !text.contains("Security review"),
        "{text}"
    );
    assert!(text.contains("Outcome: Small team"), "{text}");
    // Refusals, nothing written.
    let before = read(dir, "Runs.md");
    for (args, code) in [
        (json!({ "procedure": "Gone.md" }), "not_found"),
        (json!({ "procedure": "Web/index.md" }), "invalid_input"),
        (
            json!({ "procedure": "Onboarding.md", "inputs": { "budget": "1" } }),
            "invalid_input",
        ),
        (
            json!({ "procedure": "Onboarding.md", "note": "Onboarding.md" }),
            "invalid_input",
        ),
    ] {
        assert_eq!(call("start_procedure", args).unwrap_err().code, code);
    }
    // `force`, so the option is what is refused, not the missing claim (docs/decisions/2026-12-07-an-agent-completes-only-a-task-it-has-claimed.md).
    let e = call(
        "complete_task",
        json!({ "id": run, "option": "9", "force": true }),
    )
    .unwrap_err();
    assert_eq!(e.code, "invalid_input");
    assert_eq!(read(dir, "Runs.md"), before);
    // A read-only caller has no write.
    let e = service
        .call(
            "start_procedure",
            json!({ "procedure": "Onboarding.md" }),
            &agent,
            true,
        )
        .unwrap_err();
    assert_eq!(e.code, "read_only");
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_106_list_people_names_whom_a_task_can_be_assigned_to() {
    // R-3.3.106 R-3.3.42: read-only, so a viewer's server offers it too.
    let tmp = tempfile::tempdir().unwrap();
    vault(tmp.path());
    std::fs::write(
        tmp.path().join(".allmend/members.json"),
        "{\n  \"version\": 1,\n  \"members\": [\n    {\"handle\": \"sam\", \"name\": \"Sam Meier\", \"kind\": \"person\"}\n  ]\n}\n",
    )
    .unwrap();
    std::fs::write(
        tmp.path().join("Inbox.md"),
        "# Inbox\n- [ ] Draft @assign(agent:claude) @assign(lee)\n",
    )
    .unwrap();
    for read_only in [false, true] {
        let client = connect(tmp.path(), read_only).await;
        let v = ok(&client, "list_people", json!({})).await;
        assert_eq!(
            v["people"],
            json!([
                { "handle": "sam", "name": "Sam Meier", "kind": "person", "sources": ["collaborator"], "role": null, "former": false, "open_tasks": 0 },
                { "handle": "agent:claude", "name": null, "kind": "agent", "sources": ["in_use"], "role": null, "former": false, "open_tasks": 1 },
                // The caller itself, by its presence (R-3.3.83).
                { "handle": "agent:test-agent", "name": null, "kind": "agent", "sources": ["presence"], "role": null, "former": false, "open_tasks": 0 },
                { "handle": "lee", "name": null, "kind": "person", "sources": ["in_use"], "role": null, "former": false, "open_tasks": 1 },
            ])
        );
        assert_eq!(
            err(&client, "list_people", json!({ "x": 1 })).await["code"],
            "invalid_input"
        );
        client.cancel().await.unwrap();
    }
}

#[test]
fn r_3_2_48_search_takes_kind_files_and_a_pdf_hit_carries_its_page() {
    // R-3.2.48, R-3.3.76: a PDF's pages, as a scan hands them to the session, are found through
    // the tool with `kind: files`; a hit has kind `file`, its page and its other pages.
    use vault_core::pdf::PdfState;
    use vault_core::pdf::cache::{CacheEntry, PageText};
    use vault_core::session::Hashed;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    std::fs::write(dir.join("manual.pdf"), b"%PDF stand-in").unwrap();
    let service = service_in(dir);
    let hash = "c".repeat(64);
    {
        let s = service.session();
        s.pdf_record(
            &[Hashed {
                path: vault_core::paths::VaultPath::new("manual.pdf").unwrap(),
                hash: hash.clone(),
                stamp: None,
                len: 13,
            }],
            false,
        )
        .unwrap();
        let mut e = CacheEntry::new();
        e.pages = 3;
        e.next = 4;
        e.state = PdfState::Done;
        e.read = (1..=3)
            .map(|page| PageText {
                page,
                text: format!("The gearbox manual, page {page}."),
            })
            .collect();
        s.pdf_take_in(&hash, &e).unwrap();
    }
    let call = |name: &str, args: Value| service.call(name, args, &Actor::Cli, false);
    let v = call("search", json!({"query": "gearbox", "kind": "files"})).unwrap();
    assert_eq!(v["total"], 1);
    let hit = &v["hits"][0];
    assert_eq!(hit["kind"], "file");
    assert_eq!(hit["path"], "manual.pdf");
    assert_eq!(hit["page"], 1);
    assert_eq!(hit["more_pages"], json!([2, 3]));
    assert_eq!(hit["snippet"], "The gearbox manual, page 1.");
    let notes = call("search", json!({"query": "gearbox", "kind": "notes"})).unwrap();
    assert_eq!(notes["total"], 0);
    assert!(call("search", json!({"query": "gearbox", "kind": "pages"})).is_err());
}

#[test]
fn r_3_3_76_the_search_description_says_pdfs_are_searched_only_through_local_mcp() {
    // Review question vault-mcp#1 (assumed 2026-12-02, not confirmed): allmend-server serves
    // this tool table but reads no PDF, so the description must not promise PDF hits there.
    let search = TOOLS.iter().find(|t| t.name == "search").unwrap();
    assert!(
        search
            .description
            .contains("PDF text is searched only through the local `allmend mcp`"),
        "{}",
        search.description
    );
    assert!(
        search
            .description
            .contains("a sync server (allmend-server) doesn't read PDFs yet"),
        "{}",
        search.description
    );
}

#[test]
fn r_3_1_86_lint_lists_sync_conflict_copies_and_git_markers_for_an_agent() {
    // R-3.3.40, R-3.1.86, R-3.1.87: an agent sees what a sync tool or git left, as `allmend
    // lint` shows it, and the copy's tasks are not counted twice (no duplicate id).
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    let note = "# Plan\n- [ ] Call Bob @id(t-8a1a)\n";
    std::fs::write(dir.join("Plan.md"), note).unwrap();
    std::fs::write(
        dir.join("Plan.sync-conflict-20261203-101500-ABCDEF7.md"),
        "# Plan\n- [x] Call Bob @id(t-8a1a)\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("Git.md"),
        "<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> other\n",
    )
    .unwrap();
    let service = service_in(dir);
    let v = service.call("lint", json!({}), &Actor::Cli, true).unwrap();
    let diagnostics = v["diagnostics"].as_array().unwrap();
    let with = |code: &str| -> Vec<&str> {
        diagnostics
            .iter()
            .filter(|d| d["code"] == code)
            .map(|d| d["path"].as_str().unwrap())
            .collect()
    };
    assert_eq!(
        with("sync-conflict-copy"),
        ["Plan.sync-conflict-20261203-101500-ABCDEF7.md"]
    );
    assert_eq!(with("git-conflict-markers"), ["Git.md"]);
    assert!(with("duplicate-id").is_empty(), "{v}");
    assert!(v["problems"].as_u64().unwrap() >= 2);
    // A read-only server offers it.
    assert!(service.call("lint", json!({}), &Actor::Cli, true).is_ok());
}

#[test]
fn an_unknown_project_is_refused_on_every_field_route() {
    // docs/proposals/open-vaults-and-unknown-projects.md §Q7 (owner 2026-12-26): an agent's
    // project must exist; it is refused with `not_found` naming the field, never written.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    vault(dir);
    let service = service_in(dir);
    let agent = Actor::Agent("test".into());
    let call = |tool: &str, args: Value| service.call(tool, args, &agent, false);
    let inbox = read(dir, "Inbox.md");
    for (tool, args, field) in [
        (
            "create_task",
            json!({"text": "Call", "fields": {"project": "acme"}}),
            "field `project`",
        ),
        (
            "create_task",
            json!({"text": "Call", "project": "acme"}),
            "field `project`",
        ),
        (
            "create_task",
            json!({"text": "Call @project(acme)"}),
            "text: `@project(acme)`",
        ),
        (
            "capture",
            json!({"text": "Call Bob @project(acme)"}),
            "text: `@project(acme)`",
        ),
        (
            "update_task",
            json!({"id": "t-0001", "fields": {"project": "acme"}}),
            "field `project`",
        ),
    ] {
        let e = call(tool, args).unwrap_err();
        assert_eq!(e.code, "not_found", "{tool}: {}", e.message);
        assert!(e.message.starts_with(field), "{tool}: {}", e.message);
    }
    assert_eq!(read(dir, "Inbox.md"), inbox, "nothing written");
    assert_eq!(read(dir, "daily/2026-11-25.md"), DAILY);
    // An existing project, by key or by title, is written as its key; a typed `@project(key)`
    // in capture files the task in that project (§Q5).
    call(
        "update_task",
        json!({"id": "t-0001", "fields": {"project": "Website relaunch"}}),
    )
    .unwrap();
    assert!(read(dir, "daily/2026-11-25.md").contains("@project(web)"));
    call(
        "create_task",
        json!({"text": "Host @project(Website relaunch)"}),
    )
    .unwrap();
    assert!(read(dir, "Inbox.md").contains("- [ ] Host @project(web) @id("));
    call("capture", json!({"text": "Call Bob @project(web)"})).unwrap();
    let project = read(dir, "projects/Website relaunch/index.md");
    assert!(project.contains("- [ ] Call Bob @id("), "{project}");
    assert!(!read(dir, "Inbox.md").contains("Call Bob"));
}

#[test]
fn the_triage_prompt_names_existing_projects_only() {
    // docs/proposals/open-vaults-and-unknown-projects.md §Q7: an agent proposes existing
    // projects and makes a new one only once the person agrees.
    let (_, _, text) = vault_mcp::PROMPTS
        .iter()
        .find(|(name, _, _)| *name == "triage-inbox")
        .unwrap();
    assert!(text.contains("existing projects"), "{text}");
    assert!(text.contains("`not_found`"), "{text}");
    assert!(text.contains("`type: project`"), "{text}");
}
