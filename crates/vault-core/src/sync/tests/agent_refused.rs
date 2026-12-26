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
        Self::over(server, d, agents, viewers, Arc::new(d.transport.clone()))
    }

    /// [`Agents::new`] whose device's own connection is `device`.
    fn over(
        server: &MemoryServer,
        d: &Device,
        agents: &[&str],
        viewers: &[&str],
        device: Arc<dyn SyncTransport>,
    ) -> Self {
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
            device,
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

/// The co-authors the server recorded for the newest change of `path`, as text.
fn coauthors_of(server: &MemoryServer, path: &str) -> Vec<String> {
    super::attribution::newest_change(server, path)
        .coauthors
        .iter()
        .map(ToString::to_string)
        .collect()
}

/// R-3.4.36, R-3.9.14 (product owner 2026-12-25, task app-sync/38; was
/// docs/assumptions/app-sync.md#a145): while a refused agent's change waits, another device
/// edits the same file; the next pull merges the two, and the merge goes out as this device's
/// change naming the agent as its co-author, so the agent's text is never the device's alone.
/// Every device's history names it; once pushed, the credit is spent.
#[test]
fn r_3_4_36_a_merge_of_a_held_agent_s_file_names_the_agent() {
    let (server, a, b) = synced_pair();
    let agents = Agents::new(&server, &a, &["claude"], &["claude"]);
    write_as(&a, "a.md", Some("one\nby the agent\n"), &claude());
    agents.refused_round();
    b.put("a.md", "from b\none\n");
    b.sync();

    agents.client.sync().unwrap();
    assert_eq!(
        a.text("a.md").as_deref(),
        Some("from b\none\nby the agent\n")
    );
    assert_eq!(
        recorded(&server, "a.md"),
        ("user:laptop".into(), Some("laptop".to_owned()))
    );
    assert_eq!(coauthors_of(&server, "a.md"), ["agent:claude"]);
    assert_eq!(
        super::attribution::newest_change(&server, "a.md").session,
        None
    );
    assert!(agents.client.state().unwrap().merged_agents.is_empty());
    assert_eq!(agents.client.waiting().unwrap(), 0);
    // Another device's history names the agent beside the device.
    b.sync();
    assert_eq!(
        b.text("a.md").as_deref(),
        Some("from b\none\nby the agent\n")
    );
    assert_eq!(
        super::attribution::newest_record(&b, "a.md").coauthors,
        [claude()]
    );
    // The person's next edit of the file is the person's alone.
    a.put("a.md", "from b\none\nby the agent\nby the person\n");
    agents.client.sync().unwrap();
    assert_eq!(coauthors_of(&server, "a.md"), Vec::<String>::new());
}

/// R-3.4.36, R-3.4.29: a binary file a held agent changed and another device changed too keeps
/// both versions; the one that is the agent's (at the path, or as the conflict copy) goes out
/// as this device's naming the agent, the other device's version never does.
#[test]
fn r_3_4_36_a_held_agent_s_version_of_a_binary_clash_names_the_agent() {
    let (server, a, b) = synced_pair();
    a.put("pic.png", "base bytes");
    a.sync();
    b.sync();
    let agents = Agents::new(&server, &a, &["claude"], &["claude"]);
    write_as(&a, "pic.png", Some("the agent's bytes"), &claude());
    agents.refused_round();
    b.put("pic.png", "b's bytes");
    b.sync();

    let report = agents.client.sync().unwrap();
    let [merged] = &report.merged[..] else {
        panic!("{report:?}");
    };
    let copy = merged.conflict_copy.clone().unwrap();
    let (agents_file, theirs) = if a.text("pic.png").as_deref() == Some("the agent's bytes") {
        ("pic.png".to_owned(), copy.to_string())
    } else {
        (copy.to_string(), "pic.png".to_owned())
    };
    assert_eq!(a.text(&agents_file).as_deref(), Some("the agent's bytes"));
    assert_eq!(coauthors_of(&server, &agents_file), ["agent:claude"]);
    assert_eq!(recorded(&server, &agents_file).0, "user:laptop");
    // The other device's version is at the path, or the copy this device pushed without it.
    assert_eq!(a.text(&theirs).as_deref(), Some("b's bytes"));
    if theirs != "pic.png" {
        assert_eq!(coauthors_of(&server, &theirs), Vec::<String>::new());
    }
    // This device's own history credits the same way (R-3.9.14): the conflict copy holding
    // the agent's bytes is the device's with the agent as co-author; at the path, the agent's
    // own write stands. The file holding the other device's bytes names no co-author.
    let agents_record = super::attribution::newest_record(&a, &agents_file);
    if agents_file == "pic.png" {
        assert_eq!(agents_record.actor, claude());
    } else {
        assert_eq!(agents_record.actor, Actor::Device("laptop".into()));
        assert_eq!(agents_record.coauthors, [claude()]);
    }
    assert_eq!(
        super::attribution::newest_record(&a, &theirs).coauthors,
        Vec::<Actor>::new()
    );
}

/// A device whose refused agent's `a.md` waits, while another device put its own line on top
/// of it: the next pull merges the two (R-3.4.36).
fn held_and_changed_elsewhere(server: &MemoryServer, a: &Device, b: &Device, agents: &Agents) {
    write_as(a, "a.md", Some("one\nby the agent\n"), &claude());
    agents.refused_round();
    b.put("a.md", "from b\none\n");
    b.sync();
    assert!(on_server(server, "a.md"));
}

/// A confirmed write (R-3.4.30) on `d`'s `path`, as `Actor::Cli`, to `text`.
fn confirmed_write(agents: &Agents, d: &Device, path: &str, text: &str) {
    agents
        .client
        .confirmed(&mut || {
            write_as(d, path, Some(text), &Actor::Cli);
            Ok::<_, std::convert::Infallible>((
                (),
                Some(super::attribution::newest_record(d, path)),
            ))
        })
        .unwrap();
}

/// R-3.4.36, R-3.4.30, R-3.9.14: a confirmed write on a file a pull merged a held agent's
/// work into is pushed naming the agent, and the note is spent once it is committed.
#[test]
fn r_3_4_36_a_confirmed_write_on_a_merged_file_names_the_agent() {
    let (server, a, b) = synced_pair();
    let agents = Agents::new(&server, &a, &["claude"], &["claude"]);
    held_and_changed_elsewhere(&server, &a, &b, &agents);
    confirmed_write(
        &agents,
        &a,
        "a.md",
        "from b\none\nby the agent\nconfirmed\n",
    );
    pushed_naming_the_agent(&server, "a.md", "from b\none\nby the agent\nconfirmed\n");
    assert!(agents.client.state().unwrap().merged_agents.is_empty());
}

/// R-3.4.36: a merged file put back to its base before the next round carries nothing of the
/// agent any more: that round's listing forgets it in the saved state.
#[test]
fn r_3_4_36_a_merged_file_put_back_to_its_base_is_forgotten() {
    let (server, a, b) = synced_pair();
    let agents = merged_not_pushed(&server, &a, &b);
    let noted = agents.client.state().unwrap().merged_agents;
    assert_eq!(
        noted
            .keys()
            .map(wire::VaultPath::as_str)
            .collect::<Vec<_>>(),
        ["a.md"]
    );
    a.put("a.md", "from b\none\n");
    agents.client.sync().unwrap();
    assert!(agents.client.state().unwrap().merged_agents.is_empty());
}

/// A device whose refused agent's `a.md` another device changed too, and whose next pull
/// merges a.md and then fails on z.md's content, before it saves its state (R-3.4.21); the
/// failure is lifted again before this returns.
fn merged_then_failed(server: &MemoryServer, a: &Device, b: &Device) -> Agents {
    let hooked = super::Hooked::new(a.transport.clone());
    let agents = Agents::over(
        server,
        a,
        &["claude"],
        &["claude"],
        Arc::clone(&hooked) as Arc<dyn SyncTransport>,
    );
    b.put("z.md", "z\n");
    held_and_changed_elsewhere(server, a, b, &agents);
    *hooked.fail_blob.lock().unwrap() = Some(wire::BlobHash::of(b"z\n"));
    assert!(agents.client.sync().is_err());
    *hooked.fail_blob.lock().unwrap() = None;
    agents
}

/// The merge of a.md went out as this device's, naming the agent, and the note is spent.
fn merge_named_the_agent(server: &MemoryServer, a: &Device, agents: &Agents) {
    assert_eq!(
        a.text("a.md").as_deref(),
        Some("from b\none\nby the agent\n")
    );
    assert_eq!(recorded(server, "a.md").0, "user:laptop");
    assert_eq!(coauthors_of(server, "a.md"), ["agent:claude"]);
    assert!(agents.client.state().unwrap().merged_agents.is_empty());
}

/// R-3.4.36, R-3.4.21: a pull that merged a held agent's file and then failed before it saved
/// its state has saved the note with the merge (task app-sync/46: the note is written with the
/// merge, R-3.4.21; it was kept in memory until the pull saved), so the next pull's push still
/// names the agent.
#[test]
fn r_3_4_36_a_failed_pull_keeps_the_merged_agent_for_the_next() {
    let (server, a, b) = synced_pair();
    let agents = merged_then_failed(&server, &a, &b);
    let noted = agents.client.state().unwrap().merged_agents;
    assert_eq!(noted.get(&wire_path("a.md")), Some(&vec![claude_wire()]));
    agents.client.sync().unwrap();
    merge_named_the_agent(&server, &a, &agents);
}

/// R-3.4.36, R-3.4.21 (task app-sync/46), regression: a pull that merged a held agent's file
/// and failed, in a process that then ended, left the note only in that process's memory, so
/// the next process pushed the merge as the device's alone. Saved with the merge, it is kept.
#[test]
fn r_3_4_36_a_process_ending_after_a_failed_pull_keeps_the_merged_agent() {
    let (server, a, b) = synced_pair();
    drop(merged_then_failed(&server, &a, &b));
    // A new process: a new client on the same folder.
    let agents = Agents::new(&server, &a, &["claude"], &["claude"]);
    agents.client.sync().unwrap();
    merge_named_the_agent(&server, &a, &agents);
}

/// R-3.4.36, R-3.9.14 (task app-sync/46), regression: this device's own history records the
/// merge of a held agent's file as the device's with the agent as its co-author, as the server
/// and every other device do; it recorded the device alone.
#[test]
fn r_3_4_36_this_device_s_history_names_the_agent_of_its_merge() {
    let (server, a, b) = synced_pair();
    let agents = Agents::new(&server, &a, &["claude"], &["claude"]);
    held_and_changed_elsewhere(&server, &a, &b, &agents);
    agents.client.sync().unwrap();
    let merge = a
        .vault
        .history()
        .records()
        .unwrap()
        .into_iter()
        .rev()
        .find(|r| r.path.as_str() == "a.md" && r.actor == Actor::Device("laptop".into()))
        .unwrap();
    assert_eq!(merge.coauthors, [claude()]);
    assert_eq!(merge.session, None);
    // The person's next edit is the person's alone, here too.
    a.put("a.md", "from b\none\nby the agent\nby the person\n");
    assert_eq!(
        super::attribution::newest_record(&a, "a.md").coauthors,
        Vec::<Actor>::new()
    );
}

/// R-3.4.36, R-3.3.79 (task app-sync/46), regression: a merged file renamed before its push
/// keeps the credit: the note follows the rename, so the file goes out at its new path as this
/// device's naming the agent; it went out as the device's alone.
#[test]
fn r_3_4_36_a_merged_file_renamed_before_its_push_names_the_agent() {
    let (server, a, b) = synced_pair();
    let agents = merged_not_pushed(&server, &a, &b);
    rename_a_to_c(&a);
    agents.client.sync().unwrap();
    assert!(!on_server(&server, "a.md"));
    pushed_naming_the_agent(&server, "c.md", "from b\none\nby the agent\n");
    assert!(agents.client.state().unwrap().merged_agents.is_empty());
}

/// R-3.4.36, R-3.3.79, regression: a merged file renamed away, with a new file written at its
/// old path before the push (an inbox or daily note), keeps the credit at its new path; the
/// new file at the old path is the device's alone. The note stayed at the old path, so the new
/// file went out naming the agent and the renamed one did not.
#[test]
fn r_3_4_36_a_merged_file_renamed_and_replaced_names_the_agent_at_its_new_path() {
    let (server, a, b) = synced_pair();
    let agents = merged_not_pushed(&server, &a, &b);
    rename_a_to_c(&a);
    a.put("a.md", "a new note\n");
    agents.client.sync().unwrap();
    pushed_naming_the_agent(&server, "c.md", "from b\none\nby the agent\n");
    assert_eq!(
        server.blob(&newest_put(&server, "a.md")).as_deref(),
        Some(b"a new note\n".as_slice())
    );
    assert_eq!(coauthors_of(&server, "a.md"), Vec::<String>::new());
    assert!(agents.client.state().unwrap().merged_agents.is_empty());
}

/// R-3.4.36, R-3.3.79, regression: a rename pushed long ago does not take the note of a new
/// file at its old path. `a.md` was renamed to `c.md` and pushed, and a new `a.md` synced; a
/// pull merged a held agent's work into the new `a.md`; then `c.md` was edited and renamed
/// again before the push. History chains `d.md` back across the old rename to `a.md`, which
/// moved the note to `d.md`: `d.md` went out naming the agent and the merged `a.md` did not.
#[test]
fn r_3_4_36_an_old_rename_does_not_take_the_note_of_a_new_file_at_its_old_path() {
    let (server, a, b) = synced_pair();
    rename_a_to_c(&a);
    a.put("a.md", "one\n");
    a.sync();
    b.sync();
    let agents = merged_not_pushed(&server, &a, &b);
    a.put("c.md", "one\nedited\n");
    let current = a.vault.read(&p("c.md")).unwrap().unwrap().hash;
    let out = a
        .vault
        .rename(&p("c.md"), &p("d.md"), &current, &Actor::App)
        .unwrap();
    assert!(matches!(out, WriteOutcome::Written(_)), "{out:?}");
    agents.client.sync().unwrap();
    pushed_naming_the_agent(&server, "a.md", "from b\none\nby the agent\n");
    assert_eq!(
        server.blob(&newest_put(&server, "d.md")).as_deref(),
        Some(b"one\nedited\n".as_slice())
    );
    assert_eq!(coauthors_of(&server, "d.md"), Vec::<String>::new());
    assert!(agents.client.state().unwrap().merged_agents.is_empty());
}

/// R-3.4.36, R-3.4.30 (task app-sync/46): a confirmed write on a merged file renamed before
/// it was pushed names the agent too, at the file's new path.
#[test]
fn r_3_4_36_a_confirmed_write_on_a_renamed_merged_file_names_the_agent() {
    let (server, a, b) = synced_pair();
    let agents = merged_not_pushed(&server, &a, &b);
    rename_a_to_c(&a);
    let text = "from b\none\nby the agent\nconfirmed\n";
    confirmed_write(&agents, &a, "c.md", text);
    pushed_naming_the_agent(&server, "c.md", text);
}

/// A device whose refused agent's `a.md` was merged with another device's change by a pull
/// (noted) that pushed only another file (a confirmed write elsewhere, R-3.4.30), so the merge
/// waits to be pushed.
fn merged_not_pushed(server: &MemoryServer, a: &Device, b: &Device) -> Agents {
    let agents = Agents::new(server, a, &["claude"], &["claude"]);
    held_and_changed_elsewhere(server, a, b, &agents);
    confirmed_write(&agents, a, "other.md", "other\n");
    agents
}

/// Renames `a.md` to `c.md` through the vault, which history records as a rename.
fn rename_a_to_c(a: &Device) {
    let current = a.vault.read(&p("a.md")).unwrap().unwrap().hash;
    let out = a
        .vault
        .rename(&p("a.md"), &p("c.md"), &current, &Actor::App)
        .unwrap();
    assert!(matches!(out, WriteOutcome::Written(_)), "{out:?}");
}

/// The server's newest change of `path` put `text`, as this device's, naming the agent.
fn pushed_naming_the_agent(server: &MemoryServer, path: &str, text: &str) {
    assert_eq!(
        server.blob(&newest_put(server, path)).as_deref(),
        Some(text.as_bytes())
    );
    assert_eq!(recorded(server, path).0, "user:laptop");
    assert_eq!(coauthors_of(server, path), ["agent:claude"]);
}

/// The agent `claude` as the sync state names it.
fn claude_wire() -> wire::Actor {
    wire::Actor::new(wire::ActorKind::Agent, "claude").unwrap()
}

/// The content hash the newest change of `path` on the server put.
fn newest_put(server: &MemoryServer, path: &str) -> wire::BlobHash {
    super::attribution::newest_change(server, path)
        .ops
        .iter()
        .find_map(|op| match op {
            wire::Op::Put { path: q, hash, .. } if q.as_str() == path => Some(*hash),
            _ => None,
        })
        .unwrap()
}
