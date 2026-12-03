// SPDX-License-Identifier: AGPL-3.0-or-later
//! Insights through MCP (R-3.3.107): `get_graph` and `vault_stats` answer the session's graph,
//! stats and note health, bounded, read-only (a read-only vault answers them too), each for the
//! vault the call names and no other.

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use std::fmt::Write as _;
use std::path::Path;
use std::sync::{Arc, Mutex};

use jiff::Timestamp;
use serde_json::{Value, json};
use vault_core::{
    history::Actor,
    ids::SeededIdGen,
    session::Session,
    vault::{ManualClock, NativeFs, Vault, VaultConfig, VaultEnv},
};
use vault_mcp::{Caller, CallerVault, ToolError, dispatch};

fn env() -> VaultEnv {
    VaultEnv {
        clock: Arc::new(ManualClock::new(
            "2026-11-25T10:00:00Z".parse::<Timestamp>().unwrap(),
        )),
        id_gen: Box::new(SeededIdGen::new(3)),
    }
}

/// A vault named `name` in `dir` holding `files`, opened as a session.
fn session(dir: &Path, name: &str, files: &[(&str, &str)]) -> Arc<Mutex<Session>> {
    Vault::init(
        Arc::new(NativeFs::new(dir)),
        VaultConfig::new(name, "UTC"),
        &Actor::System,
        env(),
    )
    .unwrap();
    for (path, text) in files {
        let full = dir.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, text).unwrap();
    }
    let vault = Vault::open(Arc::new(NativeFs::new(dir)), env()).unwrap();
    Arc::new(Mutex::new(Session::from_vault(name, vault)))
}

fn caller(vaults: Vec<CallerVault>) -> Caller {
    Caller {
        actor: Actor::Agent("claude".into()),
        instance: None,
        vaults,
    }
}

fn call(c: &Caller, tool: &str, args: Value) -> Result<Value, ToolError> {
    dispatch(c, tool, args)
}

const HUB: &str = "---\nid: n-hub0\n---\n# Hub\n\n- [ ] Plan the work @id(t-plan)\n- [x] Done one @done(2026-11-24)\n";

fn work_files() -> Vec<(&'static str, &'static str)> {
    vec![
        ("Hub.md", HUB),
        ("a/One.md", "# One\n\nSee [[Hub]] and [[Nowhere]].\n"),
        ("a/Two.md", "# Two\n\nSee [[Hub]].\n"),
        ("b/Lonely.md", "# Lonely\n\nNo links.\n"),
    ]
}

/// A caller with one writable vault holding `files`.
fn work_with(dir: &Path, files: &[(&str, &str)]) -> Caller {
    caller(vec![CallerVault::open(
        "w".into(),
        "Work".into(),
        false,
        session(dir, "Work", files),
    )])
}

/// A caller with one writable vault holding [`work_files`].
fn work(dir: &Path) -> Caller {
    work_with(dir, &work_files())
}

/// A caller with one writable vault holding [`work_files`] and `extra`.
fn with_extra(dir: &Path, extra: (&'static str, &'static str)) -> Caller {
    let mut files = work_files();
    files.push(extra);
    work_with(dir, &files)
}

#[test]
fn r_3_3_107_get_graph_gives_a_neighbourhood_and_an_overview() {
    // R-3.3.107, R-3.2.37
    let dir = tempfile::tempdir().unwrap();
    let c = work(dir.path());
    let g = call(
        &c,
        "get_graph",
        json!({ "centre": "Hub.md", "tasks": true }),
    )
    .unwrap();
    let nodes = g["nodes"].as_array().unwrap();
    assert_eq!(nodes[0]["path"], "Hub.md");
    assert_eq!(nodes[0]["backlinks"], 2);
    let note_paths: Vec<&str> = nodes
        .iter()
        .filter(|n| n["kind"] == "note")
        .map(|n| n["path"].as_str().unwrap())
        .collect();
    assert_eq!(note_paths, ["Hub.md", "a/One.md", "a/Two.md"]);
    assert_eq!(nodes.iter().filter(|n| n["kind"] == "task").count(), 2);
    assert_eq!(g["truncated"], false);
    // By note id, the same answer.
    assert_eq!(
        call(
            &c,
            "get_graph",
            json!({ "centre": "n-hub0", "tasks": true })
        )
        .unwrap(),
        g
    );
    // An overview of one folder.
    let o = call(&c, "get_graph", json!({ "folder": "A" })).unwrap();
    assert_eq!(o["matched"], 2);
    assert_eq!(o["clustered"], false);
    // Clustered above its bound: one node per folder under the root, and the root's notes.
    let o = call(&c, "get_graph", json!({ "max_nodes": 4 })).unwrap();
    assert_eq!(o["clustered"], true);
    assert!(
        o["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["kind"] == "cluster" && n["path"] == "a" && n["notes"] == 2)
    );
    // Bounds and unknown centres.
    let e = call(&c, "get_graph", json!({ "centre": "Hub.md", "depth": 4 })).unwrap_err();
    assert_eq!(
        (e.code, e.data),
        ("invalid_input", Some(json!({ "field": "depth" })))
    );
    let e = call(&c, "get_graph", json!({ "max_nodes": 10_001 })).unwrap_err();
    assert_eq!(e.data, Some(json!({ "field": "max_nodes" })));
    assert_eq!(
        call(&c, "get_graph", json!({ "centre": "Gone.md" }))
            .unwrap_err()
            .code,
        "not_found"
    );
    assert_eq!(
        call(&c, "get_graph", json!({ "nodes": 1 }))
            .unwrap_err()
            .code,
        "invalid_input"
    );
}

#[test]
fn r_3_3_107_get_graph_reads_a_centre_that_starts_like_an_id_as_a_path() {
    // R-3.3.107 (regression): `centre` is a path or a note id; a path starting with `n-` is
    // still a path.
    let dir = tempfile::tempdir().unwrap();
    let c = with_extra(dir.path(), ("n-gram.md", "# N-gram\n\nSee [[Hub]].\n"));
    let g = call(&c, "get_graph", json!({ "centre": "n-gram.md" })).unwrap();
    assert_eq!(g["nodes"][0]["path"], "n-gram.md");
    assert_eq!(g["nodes"][1]["path"], "Hub.md");
}

#[test]
fn r_3_3_107_get_graph_filters_by_tag_with_or_without_its_hash() {
    // R-3.3.107: the tag's leading `#` is ignored.
    let dir = tempfile::tempdir().unwrap();
    let c = with_extra(
        dir.path(),
        ("b/Solo.md", "---\ntags: [solo]\n---\n# Solo\n"),
    );
    let bare = call(&c, "get_graph", json!({ "tag": "solo" })).unwrap();
    assert_eq!(bare["matched"], 1);
    let paths: Vec<&str> = bare["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, ["b/Solo.md"]);
    assert_eq!(
        call(&c, "get_graph", json!({ "tag": "#solo" })).unwrap(),
        bare
    );
    assert_eq!(
        call(&c, "get_graph", json!({ "tag": "none" })).unwrap()["matched"],
        0
    );
}

#[test]
fn r_3_3_107_vault_stats_gives_counts_and_health_pages() {
    // R-3.3.107, R-3.2.36, R-3.2.38, R-3.2.39
    let dir = tempfile::tempdir().unwrap();
    let c = work(dir.path());
    let notes = call(&c, "vault_stats", json!({ "kind": "notes" })).unwrap();
    assert_eq!(notes["kind"], "notes");
    assert_eq!(notes["broken"], 1);
    let tasks = call(&c, "vault_stats", json!({ "kind": "tasks", "days": 2 })).unwrap();
    assert_eq!(tasks["from"], "2026-11-24");
    assert_eq!(
        tasks["done_per_day"][0],
        json!({ "day": "2026-11-24", "count": 1 })
    );
    assert_eq!(
        call(&c, "vault_stats", json!({ "kind": "actors" })).unwrap()["kind"],
        "actors"
    );
    let broken = call(&c, "vault_stats", json!({ "kind": "broken" })).unwrap();
    assert_eq!(broken["items"][0]["path"], "a/One.md");
    assert_eq!(broken["items"][0]["link"]["target"], "Nowhere");
    let hubs = call(&c, "vault_stats", json!({ "kind": "hubs", "limit": 1 })).unwrap();
    assert_eq!(hubs["items"][0]["path"], "Hub.md");
    assert!(hubs["next"].is_null());
    // Paged: the cursor continues where a page ended, without repeats.
    let first = call(&c, "vault_stats", json!({ "kind": "orphans", "limit": 1 })).unwrap();
    let next = first["next"].as_str().unwrap().to_owned();
    let second = call(
        &c,
        "vault_stats",
        json!({ "kind": "orphans", "limit": 1, "cursor": next }),
    )
    .unwrap();
    assert_ne!(first["items"][0]["path"], second["items"][0]["path"]);
    assert_eq!(
        call(&c, "vault_stats", json!({ "kind": "untouched" })).unwrap()["kind"],
        "untouched"
    );
    // Errors name their argument.
    for (args, field) in [
        (json!({ "kind": "tasks", "days": 0 }), "days"),
        (json!({ "kind": "hubs", "limit": 501 }), "limit"),
        (json!({ "kind": "hubs", "cursor": "x" }), "cursor"),
        (json!({ "kind": "untouched", "months": 0 }), "months"),
        (json!({ "kind": "graphs" }), "kind"),
    ] {
        let e = call(&c, "vault_stats", args).unwrap_err();
        assert_eq!(e.code, "invalid_input");
        assert_eq!(e.data, Some(json!({ "field": field })));
    }
    let e = call(
        &c,
        "vault_stats",
        json!({ "kind": "tasks", "project": "nope" }),
    )
    .unwrap_err();
    assert_eq!(e.code, "not_found");
}

#[test]
fn r_3_3_107_insights_are_read_only_and_scoped_to_the_vault_named() {
    // R-3.3.107, R-3.3.42, R-3.3.48: a read-only vault answers both; each call sees only the
    // vault it names.
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let c = caller(vec![
        CallerVault::open(
            "w".into(),
            "Work".into(),
            false,
            session(a.path(), "Work", &work_files()),
        ),
        CallerVault::open(
            "s".into(),
            "Shared".into(),
            true,
            session(
                b.path(),
                "Shared",
                &[("Only.md", "# Only\n\n[[Missing]]\n")],
            ),
        ),
    ]);
    let shared = call(&c, "vault_stats", json!({ "vault": "s", "kind": "broken" })).unwrap();
    let items = shared["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["path"], "Only.md");
    assert_eq!(
        call(&c, "get_graph", json!({ "vault": "s", "centre": "Hub.md" }))
            .unwrap_err()
            .code,
        "not_found"
    );
    let g = call(
        &c,
        "get_graph",
        json!({ "vault": "s", "centre": "Only.md" }),
    )
    .unwrap();
    assert_eq!(g["nodes"].as_array().unwrap().len(), 1);
    let work = call(&c, "vault_stats", json!({ "vault": "w", "kind": "broken" })).unwrap();
    assert!(
        work["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["path"] != "Only.md")
    );
}

#[test]
fn r_3_3_109_vault_stats_agents_gives_an_agents_own_track_record() {
    // R-3.3.109, R-3.2.42, R-3.2.44: an agent reads its own record through `vault_stats`; rates
    // carry `n` and their interval bounds; an unknown agent is empty, not an error; a read-only
    // vault answers too.
    let dir = tempfile::tempdir().unwrap();
    let shared = session(
        dir.path(),
        "Work",
        &[(
            "Hub.md",
            "# Hub\n\n- [ ] Plan the work @assign(agent:claude) @id(t-plan)\n",
        )],
    );
    let reader = caller(vec![CallerVault::open(
        "w".into(),
        "Work".into(),
        true,
        shared.clone(),
    )]);
    let writable = caller(vec![CallerVault::open(
        "w".into(),
        "Work".into(),
        false,
        shared,
    )]);
    call(&writable, "claim_task", json!({ "id": "t-plan" })).unwrap();
    call(&writable, "complete_task", json!({ "id": "t-plan" })).unwrap();
    let v = call(
        &reader,
        "vault_stats",
        json!({ "kind": "agents", "actor": "claude" }),
    )
    .unwrap();
    assert_eq!(v["kind"], "agents");
    let a = &v["agents"][0];
    assert_eq!(a["agent"], "agent:claude");
    assert_eq!(a["work"]["taken"], 1);
    assert_eq!(a["work"]["finished"], 1);
    assert_eq!(a["finish_rate"]["n"], 1);
    assert_eq!(a["finish_rate"]["show"], "few");
    assert_eq!(a["finish_rate"]["high"], 1.0);
    assert!(a["finish_rate"]["low"].as_f64().unwrap() < 1.0);
    let none = call(
        &reader,
        "vault_stats",
        json!({ "kind": "agents", "actor": "agent:nobody" }),
    )
    .unwrap();
    assert_eq!(none["agents"], json!([]));
    let e = call(
        &reader,
        "vault_stats",
        json!({ "kind": "agents", "project": "nope" }),
    )
    .unwrap_err();
    assert_eq!(e.code, "not_found");
}

#[test]
fn r_3_3_109_vault_stats_agents_takes_tag_and_same_work() {
    // R-3.3.109, R-3.2.45: `tag` (with or without `#`) narrows the tasks, `same_work` (on by
    // default) compares two agents only where each took 5 or more, and `same_work: false`
    // counts every task with no groups named. Each agent reads the other's record too.
    let dir = tempfile::tempdir().unwrap();
    let mut hub = String::from("# Hub\n\n");
    for i in 0..12 {
        let who = if i % 2 == 0 { "claude" } else { "codex" };
        let tag = if i < 10 { " #ops" } else { "" };
        let _ = writeln!(
            hub,
            "- [ ] Task {i}{tag} @assign(agent:{who}) @id(t-ta{i:02})"
        );
    }
    let shared = session(dir.path(), "Work", &[("Hub.md", hub.as_str())]);
    let as_agent = |name: &str| Caller {
        actor: Actor::Agent(name.into()),
        instance: None,
        vaults: vec![CallerVault::open(
            "w".into(),
            "Work".into(),
            false,
            shared.clone(),
        )],
    };
    let (claude, codex) = (as_agent("claude"), as_agent("codex"));
    for i in 0..12 {
        let who = if i % 2 == 0 { &claude } else { &codex };
        call(who, "claim_task", json!({ "id": format!("t-ta{i:02}") })).unwrap();
    }
    let taken = |v: &Value| -> Vec<u64> {
        v["agents"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["work"]["taken"].as_u64().unwrap())
            .collect()
    };
    let compared = call(&claude, "vault_stats", json!({ "kind": "agents" })).unwrap();
    assert_eq!(compared["same_work"], json!(["#ops"]));
    assert_eq!(taken(&compared), vec![5, 5]);
    assert_eq!(compared["agents"][1]["agent"], "agent:codex");
    assert_eq!(compared["agents"][1]["coverage"]["n"], 6);
    let all = call(
        &codex,
        "vault_stats",
        json!({ "kind": "agents", "same_work": false }),
    )
    .unwrap();
    assert_eq!(all["same_work"], Value::Null);
    assert_eq!(taken(&all), vec![6, 6]);
    assert_eq!(all["agents"][0]["coverage"], Value::Null);
    for tag in ["#ops", "ops"] {
        let tagged = call(
            &claude,
            "vault_stats",
            json!({ "kind": "agents", "tag": tag, "same_work": false }),
        )
        .unwrap();
        assert_eq!(tagged["tag"], tag);
        assert_eq!(taken(&tagged), vec![5, 5], "{tag}");
    }
}
