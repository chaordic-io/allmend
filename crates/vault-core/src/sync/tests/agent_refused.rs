// SPDX-License-Identifier: AGPL-3.0-or-later
//! A local agent whose own token the server refuses (R-3.4.36; docs/proposals/app-sync.md
//! §3.17, §Q22 (b)): only that agent's changes wait, never pushed as the device's; everyone
//! else's are pushed in the same round, which then fails with the agent's refusal, so the app
//! says `agentSignIn` and `allmend sync` names the agent.

use std::sync::atomic::{AtomicUsize, Ordering};

use super::attribution::{claude, recorded, synced_pair, write_as};
use super::*;
use crate::sync::account::{
    AccountStore, AgentRefusal, AgentTokens, ConnectAgent, KeptAgent, is_agent_token_refused,
};

const SERVER: &str = "https://sync.example.org";
const VAULT: &str = "vault1";

fn kept(name: &str) -> KeptAgent {
    KeptAgent {
        name: name.to_owned(),
        token_id: format!("tok-{name}"),
        role: "editor".to_owned(),
        vault_ids: vec![VAULT.to_owned()],
        refused: false,
        other: std::collections::BTreeMap::new(),
    }
}

/// A device's sync with its local agents' own tokens: the agents named in `viewers` have a
/// token whose role may not write, so the server refuses their pushes (403).
struct Agents {
    _dir: tempfile::TempDir,
    store: AccountStore,
    transport: Arc<AgentTokens>,
    client: SyncClient,
    /// How many times an agent's own connection was made (asked of the server).
    connected: Arc<AtomicUsize>,
}

impl Agents {
    fn new(server: &MemoryServer, d: &Device, agents: &[&str], viewers: &[&str]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = AccountStore::new(None, Some(dir.path().join("allmend")));
        for name in agents {
            store
                .keep_agent(SERVER, &kept(name), &format!("vlt_agt_{name}"))
                .unwrap();
        }
        let connected = Arc::new(AtomicUsize::new(0));
        let (own_server, count) = (server.clone(), Arc::clone(&connected));
        let viewers: Vec<String> = viewers.iter().map(|v| (*v).to_owned()).collect();
        let connect: ConnectAgent = Arc::new(move |secret: &str| {
            count.fetch_add(1, Ordering::SeqCst);
            // The memory server knows the agent by its token: the secret names it here.
            let name = secret.strip_prefix("vlt_agt_").unwrap();
            let actor = wire::Actor::new(wire::ActorKind::Agent, name).unwrap();
            let own = own_server.connect(actor, None);
            if viewers.iter().any(|v| v == name) {
                own.set_role(Some(MemberRole::Viewer));
            }
            Ok(Arc::new(own) as Arc<dyn SyncTransport>)
        });
        let transport = Arc::new(AgentTokens::new(
            Arc::new(d.transport.clone()),
            store.clone(),
            SERVER,
            VAULT,
            connect,
        ));
        let client = SyncClient::new(
            d.vault.clone(),
            Arc::clone(&transport) as Arc<dyn SyncTransport>,
            SyncOptions::new("laptop".parse().unwrap(), "laptop's device"),
        );
        Self {
            _dir: dir,
            store,
            transport,
            client,
            connected,
        }
    }

    /// A round that fails with the agent's refusal.
    fn refused_round(&self) -> TransportError {
        match self.client.sync() {
            Err(SyncError::Transport(e)) if is_agent_token_refused(&e) => e,
            other => panic!("expected the agent's refusal, got {other:?}"),
        }
    }
}

/// A device whose agent's change waits (its token may not write) beside a file too large for
/// the server (R-3.4.36, R-3.4.22).
fn held_with_a_large_file(server: &MemoryServer, a: &Device) -> Agents {
    let agents = Agents::new(server, a, &["claude"], &["claude"]);
    write_as(a, "a.md", Some("by the agent\n"), &claude());
    server.set_max_blob_bytes(Some(64));
    a.put("big.pdf", &"x".repeat(100));
    agents
}

/// Whether the server's head has a file at `path`.
fn on_server(server: &MemoryServer, path: &str) -> bool {
    server.snapshot().1.get(&wire_path(path)).is_some()
}

fn wire_path(path: &str) -> wire::VaultPath {
    wire::VaultPath::from_portable(&p(path))
}

/// R-3.4.36 (task app-sync/24): a refused agent's changes wait, and the person's, pushed in the
/// same round, reach every other device; the round fails with the agent's refusal, so the app
/// shows `agentSignIn`. Nothing of the agent is pushed as the device's.
#[test]
fn r_3_4_36_a_refused_agent_holds_back_only_its_own_changes() {
    let (server, a, b) = synced_pair();
    let agents = Agents::new(&server, &a, &["claude"], &["claude"]);
    let base_a = server.snapshot().1.get(&wire_path("a.md"));
    write_as(&a, "a.md", Some("one, by the agent\n"), &claude());
    write_as(&a, "agent-new.md", Some("new, by the agent\n"), &claude());
    a.put("b.md", "two, by the person\n");
    a.put("person-new.md", "new, by the person\n");

    let e = agents.refused_round();
    assert!(
        matches!(e, TransportError::Server { status: 403, .. }),
        "{e:?}"
    );
    // The person's changes are on the server, as the person's.
    assert_eq!(recorded(&server, "b.md").0, "user:laptop");
    assert_eq!(recorded(&server, "person-new.md").0, "user:laptop");
    // The agent's are not, under anyone's name.
    assert!(!on_server(&server, "agent-new.md"));
    assert_eq!(server.snapshot().1.get(&wire_path("a.md")), base_a);
    assert!(
        server
            .log()
            .iter()
            .all(|c| c.actor.to_string() != "agent:claude")
    );
    // The status says why, with the refusal's code the app turns into `agentSignIn`.
    match agents.client.status() {
        SyncStatus::Error { message } => {
            assert!(message.contains("`agent_token_refused`"), "{message}");
        }
        other => panic!("{other:?}"),
    }
    assert!(
        agents
            .store
            .agent(SERVER, "claude")
            .unwrap()
            .unwrap()
            .refused
    );
    assert_eq!(
        agents.transport.last_refusal(),
        Some(("claude".to_owned(), AgentRefusal::Server))
    );
    // The agent's changes are kept here, waiting.
    assert_eq!(a.text("a.md").as_deref(), Some("one, by the agent\n"));
    assert_eq!(
        a.text("agent-new.md").as_deref(),
        Some("new, by the agent\n")
    );
    assert_eq!(agents.client.waiting().unwrap(), 2);

    // Another device gets the person's work, not the agent's.
    b.sync();
    assert_eq!(b.text("b.md").as_deref(), Some("two, by the person\n"));
    assert_eq!(
        b.text("person-new.md").as_deref(),
        Some("new, by the person\n")
    );
    assert_eq!(b.text("agent-new.md"), None);
    assert_eq!(b.text("a.md").as_deref(), Some("one\n"));
}

/// R-3.4.36: later rounds go on pushing everyone else's changes and pulling, the marked token
/// refused at once without asking the server; once the agent's sign-in is renewed, its waiting
/// changes go as the agent.
#[test]
fn r_3_4_36_later_rounds_go_on_and_a_renewed_sign_in_pushes_the_agent_s_changes() {
    let (server, a, b) = synced_pair();
    let agents = Agents::new(&server, &a, &["claude"], &["claude"]);
    write_as(&a, "a.md", Some("one, by the agent\n"), &claude());
    agents.refused_round();
    assert_eq!(agents.connected.load(Ordering::SeqCst), 1);

    // The next round: another device's change comes in, the person's goes out.
    b.put("from-b.md", "from b\n");
    b.sync();
    a.put("b.md", "two, later\n");
    let e = agents.refused_round();
    assert!(
        matches!(e, TransportError::Server { status: 401, .. }),
        "{e:?}"
    );
    assert_eq!(
        agents.connected.load(Ordering::SeqCst),
        1,
        "refused at once"
    );
    assert_eq!(a.text("from-b.md").as_deref(), Some("from b\n"));
    assert_eq!(recorded(&server, "b.md").0, "user:laptop");
    b.sync();
    assert_eq!(b.text("b.md").as_deref(), Some("two, later\n"));
    assert_eq!(b.text("a.md").as_deref(), Some("one\n"));

    // Renewed in Connect: a new token kept, not refused, with a role that writes.
    let renewed = Agents::new(&server, &a, &["claude"], &[]);
    let report = renewed.client.sync().unwrap();
    assert_eq!(report.pushed.len(), 1);
    assert_eq!(recorded(&server, "a.md"), ("agent:claude".into(), None));
    assert_eq!(renewed.client.waiting().unwrap(), 0);
}

/// R-3.4.36: one agent's refusal holds back only that agent; another agent with a working token
/// of its own, and one the device vouches for, are pushed in the same round.
#[test]
fn r_3_4_36_one_refused_agent_holds_back_no_other_agent() {
    let (server, a, _b) = synced_pair();
    let agents = Agents::new(&server, &a, &["claude", "codex"], &["claude"]);
    let codex = Actor::Agent("codex".into());
    let vouched = Actor::Agent("gemini".into());
    write_as(&a, "claude.md", Some("by claude\n"), &claude());
    write_as(&a, "codex.md", Some("by codex\n"), &codex);
    write_as(&a, "gemini.md", Some("by gemini\n"), &vouched);
    a.put("person.md", "by the person\n");

    agents.refused_round();
    assert!(!on_server(&server, "claude.md"));
    assert_eq!(recorded(&server, "codex.md"), ("agent:codex".into(), None));
    assert_eq!(
        recorded(&server, "gemini.md"),
        ("agent:gemini".into(), Some("laptop".to_owned()))
    );
    assert_eq!(recorded(&server, "person.md").0, "user:laptop");
    assert_eq!(agents.client.waiting().unwrap(), 1);
}

/// R-3.4.36: a round with nothing but the refused agent's changes fails with its refusal and
/// pushes nothing; one with no change of the agent's succeeds as before.
#[test]
fn r_3_4_36_a_round_without_the_agent_s_changes_succeeds() {
    let (server, a, _b) = synced_pair();
    let agents = Agents::new(&server, &a, &["claude"], &["claude"]);
    let before = server.log().len();
    write_as(&a, "a.md", Some("by the agent\n"), &claude());
    agents.refused_round();
    assert_eq!(server.log().len(), before);
    // The agent's change undone locally: nothing of the agent waits, the round succeeds.
    write_as(&a, "a.md", Some("one\n"), &claude());
    assert_eq!(agents.client.sync().unwrap().pushed, Vec::new());
}

/// R-3.4.36, R-3.4.22 (review vault-core-sync#1): a round that fails because an agent waits
/// still says what it did for everyone else, the files it left out as too large among it, and
/// every such round says so again; a round that ends any other way keeps no such report.
#[test]
fn r_3_4_36_a_held_round_keeps_its_report_of_files_left_out() {
    let (server, a, _b) = synced_pair();
    let agents = held_with_a_large_file(&server, &a);
    a.put("b.md", "two, by the person\n");

    agents.refused_round();
    let held = agents
        .client
        .held_report()
        .expect("the held round's report");
    assert_eq!(held.too_large, ["big.pdf"]);
    assert!(held.skipped.contains(&"big.pdf".to_owned()), "{held:?}");
    assert_eq!(held.pushed.len(), 1, "{held:?}");
    assert_eq!(held.rev, a.client.state().unwrap().rev);
    // The next round, with nothing new to push, reports it again.
    agents.refused_round();
    let again = agents
        .client
        .held_report()
        .expect("the next round's report");
    assert_eq!(again.too_large, ["big.pdf"]);
    assert!(again.pushed.is_empty(), "{again:?}");

    // The agent's change undone: the round succeeds and no held report is left.
    write_as(&a, "a.md", Some("one\n"), &claude());
    let done = agents.client.sync().unwrap();
    assert_eq!(done.too_large, ["big.pdf"]);
    assert_eq!(agents.client.held_report(), None);
}

/// R-3.4.36, R-3.4.22 (review delta1#1): the runner hands a held round's report over with the
/// round's own error, taken under the round lock, so a round that starts before the consumer
/// reads it (a queued edit or announcement) and clears the client's held report cannot take it
/// away or pass off its own.
#[test]
fn r_3_4_36_the_runner_hands_the_held_report_over_with_its_round() {
    let (server, a, _b) = synced_pair();
    let agents = held_with_a_large_file(&server, &a);
    let client = Arc::new(agents.client);
    let runner = SyncRunner::start(Arc::clone(&client), RunnerOptions::default());
    let failed = runner
        .rounds()
        .recv_timeout(Duration::from_secs(10))
        .unwrap()
        .expect_err("the agent's round is held");
    drop(runner);
    assert!(
        matches!(&failed.error, SyncError::Transport(e) if is_agent_token_refused(e)),
        "{failed:?}"
    );
    // A later round clears the client's held report; the one handed over is the round's own.
    write_as(&a, "a.md", Some("one\n"), &claude());
    client.sync().unwrap();
    assert_eq!(client.held_report(), None);
    let held = failed.held.expect("the held round's report");
    assert_eq!(held.too_large, ["big.pdf"]);

    // A round that fails any other way hands over no report.
    a.transport.set_online(false);
    let runner = SyncRunner::start(Arc::clone(&client), RunnerOptions::default());
    let offline = runner
        .rounds()
        .recv_timeout(Duration::from_secs(10))
        .unwrap()
        .expect_err("offline");
    assert_eq!(offline.held, None);
}
