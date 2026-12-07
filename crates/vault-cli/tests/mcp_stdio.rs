// SPDX-License-Identifier: AGPL-3.0-or-later
//! `allmend mcp` as a real child process, driven over stdio by an rmcp client through every tool,
//! and a concurrency test with CLI processes, an MCP agent and direct file edits on one vault.
//! Each test names the `docs/SPEC.md` 3.3 rules it pins.

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use std::io::Write as _;
use std::path::Path;
use std::process::Command as StdCommand;

use rmcp::model::{
    CallToolRequestParams, ClientCapabilities, ClientConfig, Implementation,
    ReadResourceRequestParams,
};
use rmcp::service::RunningService;
use rmcp::transport::TokioChildProcess;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{Value, json};
use tokio::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_allmend");

type Client = RunningService<RoleClient, ClientConfig>;

/// How many writes each concurrent writer makes.
const N: usize = 12;

fn init(dir: &Path) {
    let o = StdCommand::new(BIN)
        .envs(test_support::no_user_data())
        .arg("init")
        .arg(dir)
        .args(["--name", "Stdio"])
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}

/// Fails the test instead of hanging when the server stops answering (a regression test for
/// the stdout lock `allmend mcp` once held, which deadlocked its first response).
async fn within<F: std::future::Future<Output = ()>>(f: F) {
    tokio::time::timeout(std::time::Duration::from_secs(120), f)
        .await
        .expect("the MCP session hung");
}

async fn connect(dir: &Path, extra: &[&str], name: &str) -> Client {
    let mut cmd = Command::new(BIN);
    cmd.envs(test_support::no_user_data());
    cmd.arg("--vault")
        .arg(dir)
        .arg("mcp")
        .args(extra)
        .env("ALLMEND_LOG", "error");
    serve(cmd, name).await
}

/// An MCP client named `name` over `cmd`, an `allmend mcp` process. The host's
/// `ALLMEND_MODEL` never reaches it (R-3.3.113): a test that wants one sets it on `cmd`.
async fn serve(mut cmd: Command, name: &str) -> Client {
    if cmd.as_std().get_envs().all(|(k, _)| k != "ALLMEND_MODEL") {
        cmd.env_remove("ALLMEND_MODEL");
    }
    let transport = TokioChildProcess::new(cmd).unwrap();
    ClientConfig::new(
        ClientCapabilities::default(),
        Implementation::new(name, "1.0"),
    )
    .serve(transport)
    .await
    .unwrap()
}

/// Calls a tool; its whole result, failed or not.
async fn call_tool(client: &Client, name: &str, args: Value) -> rmcp::model::CallToolResult {
    let Value::Object(map) = args else {
        panic!("object")
    };
    client
        .call_tool(CallToolRequestParams::new(name.to_owned()).with_arguments(map))
        .await
        .unwrap()
}

async fn call(client: &Client, name: &str, args: Value) -> Value {
    let r = call_tool(client, name, args).await;
    let v = r.structured_content.unwrap();
    assert_ne!(r.is_error, Some(true), "{name}: {v}");
    v
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_40_every_tool_over_stdio() {
    // R-3.3.40 R-3.3.41 R-3.3.42 R-3.3.46
    within(every_tool()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_76_allmend_mcp_reads_the_vault_s_pdfs_in_the_background() {
    // R-3.3.76: while `allmend mcp` runs, the vault's PDFs are read, so a PDF's page becomes a
    // search hit without any other command (review finding vault-cli#3).
    within(async {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        init(dir);
        std::fs::write(
            dir.join("contract.pdf"),
            test_support::pdf::corpus("simple.pdf"),
        )
        .unwrap();
        let c = connect(dir, &[], "pdf-agent").await;
        let start = std::time::Instant::now();
        loop {
            let v = call(&c, "search", json!({"query": "zebra", "kind": "files"})).await;
            if v["total"] == 1 {
                assert_eq!(v["hits"][0]["path"], "contract.pdf");
                assert_eq!(v["hits"][0]["page"], 3);
                break;
            }
            assert!(
                start.elapsed() < std::time::Duration::from_secs(60),
                "the PDF was never read: {v}"
            );
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        c.cancel().await.unwrap();
    })
    .await;
}

/// A folder project (R-3.1.36) whose `index.md` has a tasks heading.
fn write_plan(dir: &std::path::Path) {
    std::fs::create_dir(dir.join("Plan")).unwrap();
    std::fs::write(
        dir.join("Plan/index.md"),
        "---\ntype: project\nkey: plan\n---\n# Plan\n\n## Tasks\n",
    )
    .unwrap();
}

async fn every_tool() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    init(dir);
    write_plan(dir);
    let c = connect(dir, &[], "stdio test").await;
    assert_eq!(
        c.list_all_tools().await.unwrap().len(),
        vault_mcp::TOOLS.len()
    );
    assert_eq!(
        call(&c, "list_vaults", json!({})).await["vaults"][0]["name"],
        "Stdio"
    );
    let alpha = call(
        &c,
        "create_task",
        // R-3.3.45: a project by its title (or folder name) as well as by its key.
        json!({"text": "Alpha @p(high)", "project": "PLAN"}),
    )
    .await["task_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let beta = call(&c, "capture", json!({"text": "Beta tomorrow"})).await["task_id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        call(&c, "query_tasks", json!({"query": "is:open"})).await["total"],
        2
    );
    let task = call(&c, "get_task", json!({"id": alpha})).await;
    assert_eq!(task["project"]["key"], "plan");
    call(
        &c,
        "update_task",
        json!({"id": alpha, "fields": {"due": "2026-12-01"}, "expected_rev": task["rev"]}),
    )
    .await;
    // Due tomorrow: the agent completes it early only with `force`
    // (docs/decisions/2026-12-07-agents-claim-take-next-and-complete-a-task-only-from-its-sta.md;
    // the call had no `force` before that rule).
    call(&c, "complete_task", json!({"id": beta, "force": true})).await;
    call(
        &c,
        "move_task",
        json!({"id": beta, "note": "Plan/index.md", "heading": "Done"}),
    )
    .await;
    assert_eq!(
        call(&c, "search", json!({"query": "alpha", "kind": "tasks"})).await["total"],
        1
    );
    let note = call(&c, "read_note", json!({"path": "Plan/index.md"})).await;
    call(&c, "edit_note", json!({"path": "Plan/index.md", "edits": [{"find": "# Plan", "replace": "# The plan"}], "expected_rev": note["rev"]})).await;
    call(
        &c,
        "write_note",
        json!({"path": "notes/x.md", "content": "[[Plan/index]]\n"}),
    )
    .await;
    call(
        &c,
        "append_to_note",
        json!({"path": "notes/x.md", "content": "more"}),
    )
    .await;
    assert_eq!(
        call(&c, "get_backlinks", json!({"path": "Plan/index.md"})).await["backlinks"][0]["source"],
        "notes/x.md"
    );
    call(
        &c,
        "agenda",
        json!({"from": "2026-11-01", "to": "2026-12-31"}),
    )
    .await;
    let history = call(&c, "recent_changes", json!({"actor": "agent:stdio-test"})).await;
    // Eight writing calls; move_task wrote two files.
    assert_eq!(history["total"], 9);
    let res = c
        .read_resource(ReadResourceRequestParams::new(
            "vault://Stdio/Plan/index.md",
        ))
        .await
        .unwrap();
    assert_eq!(res.contents.len(), 1);
    c.cancel().await.unwrap();
    let text = std::fs::read_to_string(dir.join("Plan/index.md")).unwrap();
    assert!(text.starts_with("---\ntype: project\nkey: plan\n---\n# The plan\n\n## Tasks\n- [ ] Alpha @due(2026-12-01) @p(high) @id("), "{text}");
    assert!(text.contains("## Done\n- [x] Beta"));

    let ro = connect(dir, &["--read-only"], "viewer").await;
    let names: Vec<String> = ro
        .list_all_tools()
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.name.into_owned())
        .collect();
    assert!(!names.iter().any(|n| n == "write_note") && names.iter().any(|n| n == "read_note"));
    ro.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_44_concurrent_cli_mcp_and_direct_edits_lose_nothing() {
    // R-3.3.44 R-3.3.7
    within(concurrent()).await;
}

async fn concurrent() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    init(&dir);
    std::fs::write(dir.join("direct.md"), "# Direct\n").unwrap();

    // Direct edits: another program appends lines to its own note, as an editor or agent would.
    let d = dir.clone();
    let direct = std::thread::spawn(move || {
        for i in 0..N {
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .open(d.join("direct.md"))
                .unwrap();
            writeln!(f, "- [ ] direct {i}").unwrap();
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
    });
    // CLI processes adding to the inbox at the same time.
    let clis: Vec<_> = (0..N)
        .map(|i| {
            StdCommand::new(BIN)
                .envs(test_support::no_user_data())
                .arg("--vault")
                .arg(&dir)
                .args(["add", &format!("cli {i}")])
                .spawn()
                .unwrap()
        })
        .collect();
    // An MCP agent adding to the inbox and appending to the direct note's neighbour.
    let c = connect(&dir, &[], "racer").await;
    for i in 0..N {
        call(&c, "create_task", json!({"text": format!("mcp {i}")})).await;
        call(
            &c,
            "append_to_note",
            json!({"path": "log.md", "content": format!("- [ ] log {i}")}),
        )
        .await;
    }
    c.cancel().await.unwrap();
    for mut p in clis {
        assert!(p.wait().unwrap().success());
    }
    direct.join().unwrap();

    let inbox = std::fs::read_to_string(dir.join("Inbox.md")).unwrap();
    let log = std::fs::read_to_string(dir.join("log.md")).unwrap();
    let direct = std::fs::read_to_string(dir.join("direct.md")).unwrap();
    for i in 0..N {
        assert_eq!(
            inbox.matches(&format!("] cli {i} @id(")).count(),
            1,
            "cli {i}:\n{inbox}"
        );
        assert_eq!(
            inbox.matches(&format!("] mcp {i} @id(")).count(),
            1,
            "mcp {i}:\n{inbox}"
        );
        assert_eq!(
            log.matches(&format!("- [ ] log {i}\n")).count(),
            1,
            "log {i}:\n{log}"
        );
        assert_eq!(
            direct.matches(&format!("- [ ] direct {i}\n")).count(),
            1,
            "direct {i}:\n{direct}"
        );
    }
    assert_eq!(inbox.lines().count(), 1 + 2 * N);
}

/// `allmend mcp` on `dir` with `extra` arguments, no keyring and `home` as the user's
/// config folder (so no login is found but the vault's own).
async fn connect_in(dir: &Path, home: &Path, extra: &[&str]) -> Client {
    let mut cmd = Command::new(BIN);
    cmd.envs(test_support::no_user_data());
    cmd.arg("--vault")
        .arg(dir)
        .arg("mcp")
        .args(extra)
        .env("ALLMEND_LOG", "error")
        .env("ALLMEND_KEYRING", "off")
        .env("XDG_CONFIG_HOME", home);
    serve(cmd, "claimer").await
}

/// Calls a tool that must fail; its error.
async fn call_err(client: &Client, name: &str, args: Value) -> Value {
    let r = call_tool(client, name, args).await;
    assert_eq!(r.is_error, Some(true), "{name} should fail");
    r.structured_content.unwrap()["error"].clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_79_claims_over_stdio_are_the_run_s_instance_and_confirmed_by_the_remote() {
    // R-3.3.79, R-3.4.30: `mcp --instance one` claims as instance `one`, so claiming again is a
    // no-op; with a remote set but no login, a claim is refused (`sync_error`), never local.
    within(async {
        let tmp = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        init(dir);
        let tasks = "# Inbox\n- [ ] Fix bug @assign(agent:claimer) @id(t-bugs)\n";
        std::fs::write(dir.join("Inbox.md"), tasks).unwrap();
        let client = connect_in(dir, home.path(), &["--instance", "one"]).await;
        let v = call(&client, "claim_task", json!({ "id": "t-bugs" })).await;
        assert_eq!(v["claimed"], true);
        assert_eq!(v["already"], false);
        let v = call(&client, "claim_task", json!({ "id": "t-bugs" })).await;
        assert_eq!(v["already"], true);
        client.cancel().await.unwrap();
        let log = std::fs::read_to_string(dir.join(".allmend/local/history/log.jsonl")).unwrap();
        assert!(log.contains("\"instance\":\"one\""), "{log}");
        // A remote without a login: refused, the file as it was.
        let other = tempfile::tempdir().unwrap();
        let dir = other.path();
        init(dir);
        std::fs::write(dir.join("Inbox.md"), tasks).unwrap();
        std::fs::write(
            dir.join(".allmend/local/remote.json"),
            json!({ "server": "http://127.0.0.1:9", "vault_id": "v-none" }).to_string(),
        )
        .unwrap();
        let client = connect_in(dir, home.path(), &["--instance", "one"]).await;
        let e = call_err(&client, "claim_task", json!({ "id": "t-bugs" })).await;
        assert_eq!(e["code"], "sync_error", "{e}");
        assert!(
            e["message"].as_str().unwrap().contains("not logged in"),
            "{e}"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("Inbox.md")).unwrap(),
            tasks
        );
        client.cancel().await.unwrap();
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_82_mcp_as_attributes_every_write_and_r_3_3_83_notes_presence() {
    // R-3.3.82: `mcp --as agent:<name>` names every write after that agent, whatever the client
    // calls itself, with the run's instance; the claim mode is that agent's.
    // R-3.3.83: presence is noted under `.allmend/local/agents/`, never in history or a listing.
    within(async {
        let tmp = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        init(dir);
        let tasks = "# Inbox\n- [ ] Fix bug @assign(agent:helper) @id(t-bugs)\n";
        std::fs::write(dir.join("Inbox.md"), tasks).unwrap();
        let mut cmd = Command::new(BIN);
        cmd.envs(test_support::no_user_data());
        cmd.arg("--vault")
            .arg(dir)
            .args(["mcp", "--as", "agent:helper", "--instance", "one"])
            // R-3.3.112: the server's model until the agent states one.
            .env("ALLMEND_MODEL", "configured-model")
            .env("ALLMEND_LOG", "error")
            .env("ALLMEND_KEYRING", "off")
            .env("XDG_CONFIG_HOME", home.path());
        let client = serve(cmd, "Claude Code").await;
        // Noted on `initialized` or, at the latest, on the first request.
        let mine = call(
            &client,
            "query_tasks",
            json!({ "query": "assign:agent:helper" }),
        )
        .await;
        assert_eq!(mine["tasks"].as_array().unwrap().len(), 1, "{mine}");
        let presence = dir.join(".allmend/local/agents/helper.json");
        let seen: Value =
            serde_json::from_str(&std::fs::read_to_string(&presence).unwrap()).unwrap();
        assert_eq!(seen["name"], "helper");
        assert_eq!(seen["client"], "Claude-Code");
        assert_eq!(seen["instance"], "one");
        assert_eq!(seen["read_only"], false);
        assert_eq!(
            seen["mount"],
            vault_core::vault::presence::mount_of(dir).as_str()
        );
        assert!(seen["last_seen"].as_str().unwrap().ends_with('Z'), "{seen}");
        let v = call(&client, "claim_task", json!({ "id": "t-bugs" })).await;
        assert_eq!(v["claimed"], true, "{v}");
        call(
            &client,
            "create_task",
            json!({ "text": "Write the report" }),
        )
        .await;
        let changes = call(
            &client,
            "recent_changes",
            json!({ "actor": "agent:helper" }),
        )
        .await;
        assert_eq!(changes["total"], 2, "{changes}");
        client.cancel().await.unwrap();
        let log = std::fs::read_to_string(dir.join(".allmend/local/history/log.jsonl")).unwrap();
        // The actor is the name `--as` gave, never the client's own name; the client is
        // recorded beside it (R-3.3.111; decision 2026-12-02-an-agent-s-identity-is-who-client-
        // and-version-and-the-model-, which changed this test's old "no `Claude` at all").
        assert!(
            !log.contains("agent:Claude"),
            "the client's own name: {log}"
        );
        assert!(log.contains("\"client\":\"Claude Code\""), "{log}");
        assert!(log.contains("\"model\":\"configured-model\""), "{log}");
        assert!(log.contains("\"instance\":\"one\""), "{log}");
        assert!(!log.contains("local/agents"), "presence in history: {log}");
        // The CLI's history shows the agent (R-3.3.8).
        let o = StdCommand::new(BIN)
            .envs(test_support::no_user_data())
            .arg("--vault")
            .arg(dir)
            .args(["history", "--actor", "agent:helper", "--json"])
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let history: Value = serde_json::from_slice(&o.stdout).unwrap();
        assert_eq!(history["changes"].as_array().unwrap().len(), 2, "{history}");
        // A read-only server notes that it is one.
        let mut cmd = Command::new(BIN);
        cmd.envs(test_support::no_user_data());
        cmd.arg("--vault")
            .arg(dir)
            .args(["mcp", "--read-only", "--as", "agent:viewer"])
            .env("ALLMEND_LOG", "error");
        let client = serve(cmd, "Other").await;
        call(&client, "query_tasks", json!({})).await;
        client.cancel().await.unwrap();
        let seen: Value = serde_json::from_str(
            &std::fs::read_to_string(dir.join(".allmend/local/agents/viewer.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(seen["read_only"], true);
        assert!(
            seen["instance"].as_str().unwrap().starts_with("mcp-"),
            "{seen}"
        );
    })
    .await;
}

#[test]
fn r_3_3_82_mcp_as_takes_only_an_agent() {
    let tmp = tempfile::tempdir().unwrap();
    init(tmp.path());
    for (given, says) in [
        ("user:alice", "--as takes an agent"),
        ("cli", "--as takes an agent"),
        ("agent:", "agent"),
        ("claude", "claude"),
    ] {
        let o = StdCommand::new(BIN)
            .envs(test_support::no_user_data())
            .arg("--vault")
            .arg(tmp.path())
            .args(["mcp", "--as", given])
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(1), "{given}");
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(err.contains(says), "{given}: {err}");
    }
    assert!(!tmp.path().join(".allmend/local/agents").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_89_get_task_context_over_stdio_is_what_allmend_context_gives() {
    // R-3.3.89, R-3.3.90: one pack, through MCP and through the CLI's `--json`.
    within(async {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        init(dir);
        std::fs::write(
            dir.join("Plan.md"),
            "# Plan\n- [ ] Draft it @id(t-plan)\n  See [[Notes]].\n  Context:\n    - [[Venue]]\n",
        )
        .unwrap();
        std::fs::write(dir.join("Notes.md"), "# Notes\nSome.\n").unwrap();
        std::fs::write(dir.join("Venue.md"), "# Venue\nBig.\n").unwrap();
        let c = connect(dir, &["--read-only"], "stdio test").await;
        let mcp = call(&c, "get_task_context", json!({ "id": "t-plan" })).await;
        c.cancel().await.unwrap();
        let o = StdCommand::new(BIN)
            .envs(test_support::no_user_data())
            .args(["--json", "--vault"])
            .arg(dir)
            .args(["context", "t-plan"])
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let cli: Value = serde_json::from_slice(&o.stdout).unwrap();
        assert_eq!(cli, mcp);
        let paths: Vec<&str> = mcp["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["path"].as_str().unwrap())
            .collect();
        assert_eq!(&paths[..3], ["Plan.md", "Venue.md", "Notes.md"]);
    })
    .await;
}
