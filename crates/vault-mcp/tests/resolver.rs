// SPDX-License-Identifier: AGPL-3.0-or-later
//! The per-request resolver path allmend-server uses (R-3.3.48): a fake resolver with two vaults, one
//! read-only, driven through an in-process rmcp client.

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

mod common;

use std::path::Path;
use std::sync::{Arc, Mutex};

use jiff::Timestamp;
use rmcp::model::{CallToolRequestParams, ClientConfig, ReadResourceRequestParams};
use rmcp::service::{RequestContext, RunningService};
use rmcp::{RoleClient, RoleServer};
use serde_json::{Value, json};
use vault_core::history::Actor;
use vault_core::ids::SeededIdGen;
use vault_core::session::Session;
use vault_core::vault::{ManualClock, NativeFs, Vault, VaultConfig, VaultEnv};
use vault_mcp::{Caller, CallerVault, McpServer, Resolver, TOOLS, ToolError};

fn session(dir: &Path, name: &str) -> Arc<Mutex<Session>> {
    let env = VaultEnv {
        clock: Arc::new(ManualClock::new(
            "2026-11-25T10:00:00Z".parse::<Timestamp>().unwrap(),
        )),
        id_gen: Box::new(SeededIdGen::new(3)),
    };
    let vault = Vault::init(
        Arc::new(NativeFs::new(dir)),
        VaultConfig::new(name, "UTC"),
        &Actor::System,
        env,
    )
    .unwrap();
    Arc::new(Mutex::new(Session::from_vault(name, vault)))
}

struct Fake {
    vaults: Vec<CallerVault>,
    fail: bool,
}

impl Resolver for Fake {
    fn caller(&self, _ctx: &RequestContext<RoleServer>) -> Result<Caller, ToolError> {
        if self.fail {
            return Err(ToolError::new(
                "vault_not_initialised",
                "this vault has no .allmend/config.toml yet",
            ));
        }
        Ok(Caller {
            actor: Actor::User("alice".into()),
            instance: None,
            vaults: self.vaults.clone(),
        })
    }
}

async fn connect(resolver: Fake) -> RunningService<RoleClient, ClientConfig> {
    common::connect_to(McpServer::with_resolver(Arc::new(resolver)), "ignored name").await
}

async fn call(
    c: &RunningService<RoleClient, ClientConfig>,
    name: &str,
    args: Value,
) -> (bool, Value) {
    let Value::Object(map) = args else {
        panic!("object")
    };
    let r = c
        .call_tool(CallToolRequestParams::new(name.to_owned()).with_arguments(map))
        .await
        .unwrap();
    (r.is_error == Some(true), r.structured_content.unwrap())
}

fn vault(id: &str, read_only: bool, session: Arc<Mutex<Session>>) -> CallerVault {
    CallerVault::open(id.into(), format!("Vault {id}"), read_only, session)
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_48_caller_scope_per_request() {
    // R-3.3.48 R-3.3.41 R-3.3.42 R-3.3.46
    let (work_dir, shared_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let rw = session(work_dir.path(), "Work");
    let ro = session(shared_dir.path(), "Shared");
    let c = connect(Fake {
        vaults: vec![
            vault("rw", false, Arc::clone(&rw)),
            vault("ro", true, Arc::clone(&ro)),
        ],
        fail: false,
    })
    .await;

    let tools = c.list_all_tools().await.unwrap();
    assert_eq!(tools.len(), TOOLS.len());
    let create = tools.iter().find(|t| t.name == "create_task").unwrap();
    assert!(create.input_schema["properties"].get("vault").is_some());
    let list = tools.iter().find(|t| t.name == "list_vaults").unwrap();
    assert!(
        list.input_schema
            .get("properties")
            .is_none_or(|p| p.get("vault").is_none())
    );

    let (_, v) = call(&c, "list_vaults", json!({})).await;
    assert_eq!(
        v["vaults"][0],
        json!({"id": "rw", "name": "Vault rw", "read_only": false, "inbox": "Inbox.md", "timezone": "UTC"})
    );
    assert_eq!(v["vaults"][1]["read_only"], true);

    let (failed, v) = call(&c, "create_task", json!({"vault": "rw", "text": "Hello"})).await;
    assert!(!failed, "{v}");
    assert!(
        std::fs::read_to_string(work_dir.path().join("Inbox.md"))
            .unwrap()
            .contains("- [ ] Hello @id(")
    );
    let (_, v) = call(
        &c,
        "recent_changes",
        json!({"vault": "rw", "actor": "user:alice"}),
    )
    .await;
    assert_eq!(v["total"], 1);

    let (_, v) = call(&c, "create_task", json!({"vault": "ro", "text": "No"})).await;
    assert_eq!(v["error"]["code"], "read_only");
    let (_, v) = call(&c, "create_task", json!({"text": "Which?"})).await;
    assert_eq!(v["error"]["code"], "invalid_input");
    let (_, v) = call(&c, "query_tasks", json!({"vault": "other"})).await;
    assert_eq!(v["error"]["code"], "not_found");
    let (_, v) = call(&c, "query_tasks", json!({"vault": 7})).await;
    assert_eq!(v["error"]["code"], "invalid_input");
    let (failed, v) = call(&c, "query_tasks", json!({"vault": "ro"})).await;
    assert!(!failed && v["total"] == 0);
    let (_, v) = call(&c, "nope", json!({})).await;
    assert_eq!(v["error"]["code"], "unknown_tool");

    let uris: Vec<String> = c
        .list_resources(None)
        .await
        .unwrap()
        .resources
        .into_iter()
        .map(|r| r.uri)
        .collect();
    assert!(
        uris.contains(&"vault://rw/Inbox.md".to_owned())
            && uris.contains(&"vault://ro/AGENTS.md".to_owned())
    );
    let r = c
        .read_resource(ReadResourceRequestParams::new("vault://rw/Inbox.md"))
        .await
        .unwrap();
    assert_eq!(r.contents.len(), 1);
    assert!(
        c.read_resource(ReadResourceRequestParams::new("vault://zz/Inbox.md"))
            .await
            .is_err()
    );
    c.cancel().await.unwrap();

    // A caller whose only vault is read-only sees the read tools only, and needs no `vault`.
    let viewer = connect(Fake {
        vaults: vec![vault("ro", true, ro)],
        fail: false,
    })
    .await;
    let names: Vec<String> = viewer
        .list_all_tools()
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.name.into_owned())
        .collect();
    assert_eq!(
        names,
        TOOLS
            .iter()
            .filter(|t| t.read_only)
            .map(|t| t.name)
            .collect::<Vec<_>>()
    );
    let (failed, _) = call(&viewer, "search", json!({"query": "x"})).await;
    assert!(!failed);
    viewer.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_48_resolver_errors_and_uninitialised_vaults() {
    // R-3.3.48
    let c = connect(Fake {
        vaults: vec![],
        fail: true,
    })
    .await;
    let (failed, v) = call(&c, "query_tasks", json!({})).await;
    assert!(failed);
    assert_eq!(v["error"]["code"], "vault_not_initialised");
    assert!(c.list_all_tools().await.is_err());
    assert!(c.list_resources(None).await.is_err());
    c.cancel().await.unwrap();

    let empty = connect(Fake {
        vaults: vec![],
        fail: false,
    })
    .await;
    assert_eq!(
        call(&empty, "query_tasks", json!({})).await.1["error"]["code"],
        "not_found"
    );
    empty.cancel().await.unwrap();

    // Opening a folder with no vault maps to the same code.
    let dir = tempfile::tempdir().unwrap();
    let env = VaultEnv {
        clock: Arc::new(ManualClock::new(Timestamp::UNIX_EPOCH)),
        id_gen: Box::new(SeededIdGen::new(1)),
    };
    let err = Session::open("x", Arc::new(NativeFs::new(dir.path())), env).unwrap_err();
    assert_eq!(ToolError::from(err).code, "vault_not_initialised");
}

/// A vault that counts how often its session is opened and its settings are read.
fn counted(
    id: &str,
    session: Arc<Mutex<Session>>,
    opens: &Arc<std::sync::atomic::AtomicUsize>,
    reads: &Arc<std::sync::atomic::AtomicUsize>,
) -> CallerVault {
    use std::sync::atomic::Ordering;
    let (opens, reads) = (Arc::clone(opens), Arc::clone(reads));
    let config = session.lock().unwrap().config().clone();
    CallerVault::lazy(
        id.into(),
        format!("Vault {id}"),
        false,
        move || {
            opens.fetch_add(1, Ordering::SeqCst);
            Ok(Arc::clone(&session))
        },
        move || {
            reads.fetch_add(1, Ordering::SeqCst);
            Ok(config.as_ref().clone())
        },
    )
}

// R-3.3.48 (docs/decisions/2026-11-27-mcp-opens-only-the-vault-a-call-uses.md): a call opens
// only the vault it uses, once per request; `list_vaults` reads each vault's settings without
// opening any session, and gives what the open sessions would.
#[test]
fn r_3_3_48_a_call_opens_only_the_vault_it_uses() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let (a_dir, b_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (a_session, b_session) = (session(a_dir.path(), "A"), session(b_dir.path(), "B"));
    let counters = || (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let ((a_opens, a_reads), (b_opens, b_reads)) = (counters(), counters());
    let caller = Caller {
        actor: Actor::User("alice".into()),
        instance: None,
        vaults: vec![
            counted("a", Arc::clone(&a_session), &a_opens, &a_reads),
            counted("b", Arc::clone(&b_session), &b_opens, &b_reads),
        ],
    };
    let listed = vault_mcp::dispatch(&caller, "list_vaults", json!({})).unwrap();
    let eager = Caller {
        actor: caller.actor.clone(),
        instance: None,
        vaults: vec![vault("a", false, a_session), vault("b", false, b_session)],
    };
    assert_eq!(
        listed,
        vault_mcp::dispatch(&eager, "list_vaults", json!({})).unwrap()
    );
    assert_eq!(
        a_opens.load(Ordering::SeqCst) + b_opens.load(Ordering::SeqCst),
        0
    );
    assert_eq!(a_reads.load(Ordering::SeqCst), 1);
    assert!(!caller.vaults[0].is_opened() && !caller.vaults[1].is_opened());

    for _ in 0..2 {
        vault_mcp::dispatch(&caller, "query_tasks", json!({"vault": "a"})).unwrap();
    }
    assert_eq!(a_opens.load(Ordering::SeqCst), 1, "opened once per request");
    assert_eq!(
        b_opens.load(Ordering::SeqCst),
        0,
        "the other vault stays closed"
    );
    // Once open, the settings come from the session.
    vault_mcp::dispatch(&caller, "list_vaults", json!({})).unwrap();
    assert_eq!(a_reads.load(Ordering::SeqCst), 1);
    assert_eq!(b_reads.load(Ordering::SeqCst), 2);

    // A failed open is the tool's error, and is not retried within the request.
    let fails = Arc::new(AtomicUsize::new(0));
    let failing = {
        let fails = Arc::clone(&fails);
        CallerVault::lazy(
            "x".into(),
            "X".into(),
            false,
            move || {
                fails.fetch_add(1, Ordering::SeqCst);
                Err(ToolError::new("vault_not_initialised", "not synced"))
            },
            || Err(ToolError::new("vault_error", "unused")),
        )
    };
    let caller = Caller {
        actor: Actor::User("alice".into()),
        instance: None,
        vaults: vec![failing],
    };
    for _ in 0..2 {
        let err = vault_mcp::dispatch(&caller, "search", json!({"query": "x"})).unwrap_err();
        assert_eq!(err.code, "vault_not_initialised");
    }
    assert_eq!(fails.load(Ordering::SeqCst), 1);
    assert_eq!(
        vault_mcp::dispatch(&caller, "list_vaults", json!({}))
            .unwrap_err()
            .code,
        "vault_not_initialised",
        "an open that failed answers for the settings too"
    );
}

/// A resolver whose callers get vaults `a` and `b` afresh on each request, counting how often
/// each session is opened.
struct Counting {
    sessions: [Arc<Mutex<Session>>; 2],
    opens: [Arc<std::sync::atomic::AtomicUsize>; 2],
    reads: Arc<std::sync::atomic::AtomicUsize>,
}

impl Resolver for Counting {
    fn caller(&self, _ctx: &RequestContext<RoleServer>) -> Result<Caller, ToolError> {
        Ok(Caller {
            actor: Actor::User("alice".into()),
            instance: None,
            vaults: ["a", "b"]
                .iter()
                .zip(self.sessions.iter().zip(&self.opens))
                .map(|(id, (session, opens))| counted(id, Arc::clone(session), opens, &self.reads))
                .collect(),
        })
    }
}

// R-3.3.48 (docs/decisions/2026-11-27-mcp-opens-only-the-vault-a-call-uses.md): reading a
// resource opens only the vault its URI names; listing them opens each vault once.
#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_48_resources_open_only_the_vaults_they_use() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let (a_dir, b_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let opens = [Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0))];
    let resolver = Counting {
        sessions: [session(a_dir.path(), "A"), session(b_dir.path(), "B")],
        opens: opens.clone(),
        reads: Arc::new(AtomicUsize::new(0)),
    };
    let c = common::connect_to(McpServer::with_resolver(Arc::new(resolver)), "ignored").await;
    let count = |i: usize| opens[i].load(Ordering::SeqCst);
    let r = c
        .read_resource(ReadResourceRequestParams::new("vault://a/Inbox.md"))
        .await
        .unwrap();
    assert_eq!(r.contents.len(), 1);
    assert_eq!((count(0), count(1)), (1, 0), "only the vault the URI names");
    let listed = c.list_resources(None).await.unwrap().resources;
    assert!(listed.iter().any(|r| r.uri == "vault://b/Inbox.md"));
    assert_eq!((count(0), count(1)), (2, 1), "each vault once");
    c.cancel().await.unwrap();
}

/// A resolver whose full caller fails as if re-reading the vault did, and whose listing caller
/// answers as `listing` says.
struct ListingOnly {
    listing: Result<(), &'static str>,
}

impl Resolver for ListingOnly {
    fn caller(&self, _ctx: &RequestContext<RoleServer>) -> Result<Caller, ToolError> {
        Err(ToolError::new("vault_error", "the vault was re-read"))
    }

    fn listing_caller(&self, _ctx: &RequestContext<RoleServer>) -> Result<Caller, ToolError> {
        self.listing
            .map(|()| Caller {
                actor: Actor::User("alice".into()),
                instance: None,
                vaults: Vec::new(),
            })
            .map_err(|code| ToolError::new(code, "no access"))
    }
}

// R-3.3.73: reading the guide resolves only the listing caller, so stdio does not re-read the
// vault for a constant text; a caller the listing refuses is still refused.
#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_73_reading_the_guide_does_not_re_read_the_vault() {
    let c = common::connect_to(
        McpServer::with_resolver(Arc::new(ListingOnly { listing: Ok(()) })),
        "ignored",
    )
    .await;
    let r = c
        .read_resource(ReadResourceRequestParams::new(vault_mcp::GUIDE_URI))
        .await
        .unwrap();
    let rmcp::model::ResourceContents::TextResourceContents { text, .. } = &r.contents[0] else {
        panic!("not text: {r:?}");
    };
    assert_eq!(*text, vault_mcp::full_guide());
    c.cancel().await.unwrap();
    let c = common::connect_to(
        McpServer::with_resolver(Arc::new(ListingOnly {
            listing: Err("unauthorized"),
        })),
        "ignored",
    )
    .await;
    assert!(
        c.read_resource(ReadResourceRequestParams::new(vault_mcp::GUIDE_URI))
            .await
            .is_err()
    );
    c.cancel().await.unwrap();
}
