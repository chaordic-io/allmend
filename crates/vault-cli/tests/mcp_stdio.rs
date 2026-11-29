//! `mimirbase mcp` as a real child process, driven over stdio by an rmcp client through every tool,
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

const BIN: &str = env!("CARGO_BIN_EXE_mimirbase");

type Client = RunningService<RoleClient, ClientConfig>;

/// How many writes each concurrent writer makes.
const N: usize = 12;

fn init(dir: &Path) {
    let o = StdCommand::new(BIN)
        .arg("init")
        .arg(dir)
        .args(["--name", "Stdio"])
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}

/// Fails the test instead of hanging when the server stops answering (a regression test for
/// the stdout lock `mimirbase mcp` once held, which deadlocked its first response).
async fn within<F: std::future::Future<Output = ()>>(f: F) {
    tokio::time::timeout(std::time::Duration::from_secs(120), f)
        .await
        .expect("the MCP session hung");
}

async fn connect(dir: &Path, extra: &[&str], name: &str) -> Client {
    let mut cmd = Command::new(BIN);
    cmd.arg("--vault")
        .arg(dir)
        .arg("mcp")
        .args(extra)
        .env("MIMIRBASE_LOG", "error");
    serve(cmd, name).await
}

/// An MCP client named `name` over `cmd`, a `mimirbase mcp` process.
async fn serve(cmd: Command, name: &str) -> Client {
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
    call(&c, "complete_task", json!({"id": beta})).await;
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

/// `mimirbase mcp` on `dir` with `extra` arguments, no keyring and `home` as the user's
/// config folder (so no login is found but the vault's own).
async fn connect_in(dir: &Path, home: &Path, extra: &[&str]) -> Client {
    let mut cmd = Command::new(BIN);
    cmd.arg("--vault")
        .arg(dir)
        .arg("mcp")
        .args(extra)
        .env("MIMIRBASE_LOG", "error")
        .env("MIMIRBASE_KEYRING", "off")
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
        let log = std::fs::read_to_string(dir.join(".mimirbase/local/history/log.jsonl")).unwrap();
        assert!(log.contains("\"instance\":\"one\""), "{log}");
        // A remote without a login: refused, the file as it was.
        let other = tempfile::tempdir().unwrap();
        let dir = other.path();
        init(dir);
        std::fs::write(dir.join("Inbox.md"), tasks).unwrap();
        std::fs::write(
            dir.join(".mimirbase/local/remote.json"),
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
