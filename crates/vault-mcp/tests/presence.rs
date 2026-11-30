//! Agent presence over stdio (R-3.3.83), through an rmcp client in process, against a vault in a
//! temporary folder on the real filesystem with a clock the tests move: noted on `initialized`
//! and on each request, at most once a minute, and a folder it can't be written to costs one
//! warning per run.

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

mod common;

use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use jiff::{SignedDuration, Timestamp};
use rmcp::model::{CallToolRequestParams, ReadResourceRequestParams};
use test_support::LogBuffer;
use vault_core::history::Actor;
use vault_core::ids::SeededIdGen;
use vault_core::vault::{ManualClock, NativeFs, Vault, VaultConfig, VaultEnv, presence};
use vault_mcp::{GUIDE_URI, McpServer, VaultService, actor_for};

const NOW: &str = "2026-11-25T10:00:00Z";

/// The log of this test binary: only the failure-path test may warn.
fn logs() -> &'static LogBuffer {
    static LOGS: OnceLock<LogBuffer> = OnceLock::new();
    LOGS.get_or_init(|| {
        let buffer = LogBuffer::default();
        let writer = buffer.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::WARN)
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .finish();
        tracing::subscriber::set_global_default(subscriber).unwrap();
        buffer
    })
}

/// A vault in `dir` and the clock its server sees.
fn vault(dir: &Path) -> (Vault, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::new(NOW.parse::<Timestamp>().unwrap()));
    let env = |seed| VaultEnv {
        clock: Arc::clone(&clock) as _,
        id_gen: Box::new(SeededIdGen::new(seed)),
    };
    let fs = || Arc::new(NativeFs::new(dir));
    Vault::init(
        fs(),
        VaultConfig::new("Test vault", "Europe/London"),
        &Actor::System,
        env(7),
    )
    .unwrap();
    (Vault::open(fs(), env(11)).unwrap(), clock)
}

/// The presence `name` left, waiting for it a while: `initialized` is a notification, which
/// the server handles after the client has connected.
async fn presence_of(dir: &Path, name: &str) -> Option<presence::Presence> {
    let fs = NativeFs::new(dir);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let found = presence::read(&fs, name).unwrap();
        if found.is_some() || Instant::now() > deadline {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn seen_at(p: Option<presence::Presence>) -> Timestamp {
    p.expect("a presence").last_seen
}

async fn list_tools(client: &common::Client) {
    client.list_tools(None).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_83_initialized_alone_notes_presence_named_after_the_client() {
    logs();
    let dir = tempfile::tempdir().unwrap();
    let (v, _clock) = vault(dir.path());
    // Without `--as`, presence is the sanitised `clientInfo` name (R-3.3.41).
    let _client =
        common::connect_to(McpServer::new(VaultService::new(v), true), "Code agent\t2").await;
    let Actor::Agent(name) = actor_for(Some("Code agent\t2")) else {
        panic!("an agent")
    };
    assert_eq!(name, "Code-agent-2");
    let p = presence_of(dir.path(), &name)
        .await
        .expect("noted on `initialized`");
    assert_eq!(p.last_seen, NOW.parse::<Timestamp>().unwrap());
    assert_eq!(p.client.as_deref(), Some("Code-agent-2"));
    assert!(p.read_only);
    // How the server reached the vault's folder (R-3.3.83).
    assert_eq!(p.mount, Some(presence::mount_of(dir.path())));
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_83_requests_note_presence_at_most_once_a_minute() {
    logs();
    let dir = tempfile::tempdir().unwrap();
    let (v, clock) = vault(dir.path());
    let server = McpServer::stdio(
        VaultService::new(v),
        false,
        Some(Actor::Agent("helper".into())),
    );
    let client = common::connect_to(server, "some client").await;
    let start = NOW.parse::<Timestamp>().unwrap();
    assert_eq!(seen_at(presence_of(dir.path(), "helper").await), start);
    // Within the minute: no new write, whatever the request.
    clock.advance(SignedDuration::from_secs(30));
    list_tools(&client).await;
    client
        .call_tool(CallToolRequestParams::new("list_vaults"))
        .await
        .unwrap();
    assert_eq!(seen_at(presence_of(dir.path(), "helper").await), start);
    // A minute after the last write, each kind of request notes it again.
    let mut at = start;
    for step in 0..4 {
        clock.advance(SignedDuration::from_secs(60));
        at = clock_now(&clock);
        match step {
            0 => list_tools(&client).await,
            1 => {
                client
                    .call_tool(CallToolRequestParams::new("list_vaults"))
                    .await
                    .unwrap();
            }
            2 => {
                client.list_resources(None).await.unwrap();
            }
            _ => {
                client
                    .read_resource(ReadResourceRequestParams::new(GUIDE_URI))
                    .await
                    .unwrap();
            }
        }
        assert_eq!(
            seen_at(presence_of(dir.path(), "helper").await),
            at,
            "step {step}"
        );
    }
    assert!(at > start);
}

fn clock_now(clock: &ManualClock) -> Timestamp {
    vault_core::vault::Clock::now(clock)
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_83_a_folder_that_cannot_be_written_costs_one_warning_per_run() {
    let logs = logs();
    let dir = tempfile::tempdir().unwrap();
    let (v, clock) = vault(dir.path());
    // The presence folder can't be made: a file stands where it would be.
    let agents = dir.path().join(presence::PRESENCE_DIR);
    std::fs::write(&agents, b"not a folder").unwrap();
    let server = McpServer::stdio(
        VaultService::new(v),
        false,
        Some(Actor::Agent("helper".into())),
    );
    let client = common::connect_to(server, "some client").await;
    for _ in 0..3 {
        list_tools(&client).await;
        clock.advance(SignedDuration::from_secs(61));
        list_tools(&client).await;
    }
    test_support::assert_one_warning(&logs.text(), "could not note the agent's presence");
    assert!(agents.is_file());
    // A failed write counts as the minute's attempt: requests within it don't try again.
    std::fs::remove_file(&agents).unwrap();
    list_tools(&client).await;
    assert_eq!(
        presence::read(&NativeFs::new(dir.path()), "helper").unwrap(),
        None
    );
    clock.advance(SignedDuration::from_secs(60));
    list_tools(&client).await;
    assert_eq!(
        seen_at(presence_of(dir.path(), "helper").await),
        clock_now(&clock)
    );
}
