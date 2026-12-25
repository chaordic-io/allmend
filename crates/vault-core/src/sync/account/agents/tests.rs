// SPDX-License-Identifier: AGPL-3.0-or-later
//! Agent tokens kept for local agents and the transport that pushes with them (R-3.4.36;
//! docs/proposals/app-sync.md §3.17, §Q22 (b)).

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use proptest::prelude::*;

use super::*;
use crate::sync::account::tests::MemoryKeychain;
use crate::sync::transport::{MemoryServer, MemoryTransport};
use crate::sync::wire::Actor;
use crate::sync::wire::{DeviceId, VaultPath};

const SERVER: &str = "https://sync.example.org";
const VAULT: &str = "vault1";

fn kept(name: &str, vaults: &[&str]) -> KeptAgent {
    KeptAgent {
        name: name.to_owned(),
        token_id: format!("tok-{name}"),
        role: "editor".to_owned(),
        vault_ids: vaults.iter().map(|v| (*v).to_owned()).collect(),
        refused: false,
        other: BTreeMap::new(),
    }
}

/// A store over a keychain in memory (or none) in a folder of its own.
fn store(keychain: Option<Arc<MemoryKeychain>>) -> (tempfile::TempDir, AccountStore) {
    let dir = tempfile::tempdir().unwrap();
    let keychain = keychain.map(|k| k as Arc<dyn super::super::Keychain>);
    let store = AccountStore::new(keychain, Some(dir.path().join("allmend")));
    (dir, store)
}

/// R-3.4.36, R-3.3.61: an agent's token is kept like a device's, in the keychain or else the
/// owner-only file, never in `accounts.json`, which lists the rest under the name folded.
#[test]
fn r_3_4_36_an_agent_token_is_kept_beside_the_account_and_never_in_accounts_json() {
    for keychain in [None, Some(Arc::new(MemoryKeychain::default()))] {
        let in_keychain = keychain.is_some();
        let (dir, store) = store(keychain);
        let stored = store
            .keep_agent(SERVER, &kept("Claude", &[VAULT]), "vlt_agt_secret")
            .unwrap();
        assert_eq!(stored == Stored::Keychain, in_keychain);
        // Any letter case finds it (R-3.3.88).
        assert_eq!(
            store.agent(SERVER, "claude").unwrap().unwrap().name,
            "Claude"
        );
        assert_eq!(
            store.agent_secret(SERVER, "CLAUDE").as_deref(),
            Some("vlt_agt_secret")
        );
        let listed =
            std::fs::read_to_string(dir.path().join("allmend").join(super::super::ACCOUNTS_FILE))
                .unwrap();
        assert!(!listed.contains("vlt_agt_secret"), "{listed}");
        assert!(listed.contains("tok-Claude"), "{listed}");
        // The device's own sign-in is another entry, untouched.
        assert!(store.load(SERVER).is_none());

        assert!(store.mark_agent_refused(SERVER, "claude").unwrap());
        assert!(store.agent(SERVER, "claude").unwrap().unwrap().refused);
        assert!(!store.mark_agent_refused(SERVER, "other").unwrap());

        store.forget_agent(SERVER, "claude").unwrap();
        assert_eq!(store.agent(SERVER, "claude").unwrap(), None);
        assert_eq!(store.agent_secret(SERVER, "claude"), None);
        // Nothing is left of the server's entry once its only agent is forgotten.
        assert!(store.servers().unwrap().servers.is_empty());
    }
}

/// R-3.4.36: what a newer version keeps with a kept agent survives a mark.
#[test]
fn r_3_4_36_a_kept_agent_keeps_fields_a_newer_version_wrote() {
    let (_dir, store) = store(None);
    let mut agent = kept("claude", &[VAULT]);
    agent.other.insert("later".to_owned(), serde_json::json!(1));
    store.keep_agent(SERVER, &agent, "s").unwrap();
    store.mark_agent_refused(SERVER, "claude").unwrap();
    let back = store.agent(SERVER, "claude").unwrap().unwrap();
    assert_eq!(back.other.get("later"), Some(&serde_json::json!(1)));
}

/// This computer's sign-in to `SERVER` with `token`, listed in `accounts.json`.
fn signed_in(store: &AccountStore, token: &str) {
    let creds = Credentials {
        token: token.to_owned(),
        device_id: "dev1".to_owned(),
        device_name: "laptop".to_owned(),
    };
    store.store(SERVER, &creds).unwrap();
    store
        .update_server(SERVER, |e| {
            e.account = Some(super::super::Account {
                email: "me@example.org".to_owned(),
                device_id: "dev1".to_owned(),
                device_name: "laptop".to_owned(),
            });
        })
        .unwrap();
}

/// R-3.4.36, R-3.4.32 (owner 2026-12-25, A130): signing out of a server also forgets the agent
/// tokens this computer keeps for it, their secrets and their entries, after the server was
/// given the device token to revoke them with; another server's agents stay.
#[test]
fn r_3_4_36_sign_out_forgets_the_agent_tokens_kept_for_the_server() {
    const OTHER: &str = "https://other.example.org";
    for keychain in [None, Some(Arc::new(MemoryKeychain::default()))] {
        let (_dir, store) = store(keychain);
        signed_in(&store, "vlt_dev");
        for name in ["claude", "codex"] {
            store
                .keep_agent(SERVER, &kept(name, &[VAULT]), &format!("vlt_agt_{name}"))
                .unwrap();
        }
        store
            .keep_agent(OTHER, &kept("claude", &[VAULT]), "vlt_agt_other")
            .unwrap();
        let mut sent = None;
        let told = store
            .sign_out(SERVER, |token| {
                // The agents are still kept while the server is told, to revoke them by id.
                assert_eq!(store.agents(SERVER).unwrap().len(), 2);
                sent = Some(token.to_owned());
                true
            })
            .unwrap();
        assert!(told);
        assert_eq!(sent.as_deref(), Some("vlt_dev"));
        assert!(store.agents(SERVER).unwrap().is_empty());
        for name in ["claude", "codex"] {
            assert_eq!(store.agent_secret(SERVER, name), None);
        }
        assert_eq!(store.load(SERVER), None);
        assert!(!store.servers().unwrap().servers.contains_key(SERVER));
        assert_eq!(
            store.agent_secret(OTHER, "claude").as_deref(),
            Some("vlt_agt_other")
        );
    }
}

/// R-3.4.36: agent tokens kept for a server this computer is no longer signed in to are
/// forgotten at sign-out without telling it (no device token is left to revoke them with), so
/// the sign-out says the server was not told; a sign-out with nothing kept has nothing to tell.
#[test]
fn r_3_4_36_agent_tokens_left_without_a_sign_in_are_forgotten_untold() {
    let (_dir, store) = store(None);
    store
        .keep_agent(SERVER, &kept("claude", &[VAULT]), "vlt_agt_claude")
        .unwrap();
    assert!(!store.sign_out(SERVER, |_| unreachable!()).unwrap());
    assert_eq!(store.agent(SERVER, "claude").unwrap(), None);
    assert_eq!(store.agent_secret(SERVER, "claude"), None);
    assert!(store.sign_out(SERVER, |_| unreachable!()).unwrap());
}

/// R-3.4.36, R-3.4.32: an agent token the keychain cannot forget at sign-out is reported
/// (`KeychainUnavailable`) and stays kept rather than listed as gone while its secret remains;
/// the others are forgotten all the same, and it is forgotten once the keychain answers.
#[test]
fn r_3_4_36_a_locked_keychain_keeps_an_agent_token_at_sign_out() {
    let keychain = Arc::new(MemoryKeychain::default());
    let (_dir, store) = store(Some(keychain.clone()));
    store
        .keep_agent(SERVER, &kept("claude", &[VAULT]), "vlt_agt_claude")
        .unwrap();
    keychain.broken.store(true, Ordering::SeqCst);
    let err = store.sign_out(SERVER, |_| unreachable!()).unwrap_err();
    assert!(matches!(err, AccountError::KeychainUnavailable(_)), "{err}");
    assert!(store.agent(SERVER, "claude").unwrap().is_some());
    keychain.broken.store(false, Ordering::SeqCst);
    assert!(!store.sign_out(SERVER, |_| unreachable!()).unwrap());
    assert_eq!(store.agent(SERVER, "claude").unwrap(), None);
    assert!(keychain.secrets.lock().unwrap().is_empty());
}

/// R-3.4.32, R-3.4.36 (regression, review vault-core-sync#4: a sign-out that told the server
/// failed when an agent token's secret could not be forgotten afterwards, and the retry, with no
/// sign-in left, said the server was not told): once the server was told and the sign-in is
/// forgotten, the sign-out says so; the agent left is forgotten at the next sign-out.
#[test]
fn r_3_4_36_a_told_sign_out_stays_told_when_an_agent_token_cannot_be_forgotten() {
    let keychain = Arc::new(MemoryKeychain::default());
    let (_dir, store) = store(Some(keychain.clone()));
    signed_in(&store, "vlt_dev");
    store
        .keep_agent(SERVER, &kept("claude", &[VAULT]), "vlt_agt_claude")
        .unwrap();
    let told = store
        .sign_out(SERVER, |_| {
            keychain.agent_deletes_broken.store(true, Ordering::SeqCst);
            true
        })
        .unwrap();
    assert!(told);
    assert_eq!(store.load(SERVER), None);
    assert!(store.agent(SERVER, "claude").unwrap().is_some());
    keychain.agent_deletes_broken.store(false, Ordering::SeqCst);
    store.sign_out(SERVER, |_| unreachable!()).unwrap();
    assert_eq!(store.agent(SERVER, "claude").unwrap(), None);
    assert!(keychain.secrets.lock().unwrap().is_empty());
}

/// The device's side of a memory server, and the connections the transport made for agents.
struct Rig {
    server: MemoryServer,
    device: DeviceId,
    connected: Arc<AtomicUsize>,
    /// What the agent's own connection answers instead of pushing, when set.
    refuse: Arc<Mutex<Option<TransportError>>>,
    /// The agent's own connection's role.
    viewer: Arc<Mutex<bool>>,
}

impl Rig {
    fn new() -> Self {
        Self {
            server: MemoryServer::new(),
            device: "dev1".parse().unwrap(),
            connected: Arc::new(AtomicUsize::new(0)),
            refuse: Arc::new(Mutex::new(None)),
            viewer: Arc::new(Mutex::new(false)),
        }
    }

    fn transport(&self, store: &AccountStore) -> AgentTokens {
        let device = self.server.connect(
            Actor::new(ActorKind::User, "u1").unwrap(),
            Some(self.device.clone()),
        );
        let server = self.server.clone();
        let connected = Arc::clone(&self.connected);
        let refuse = Arc::clone(&self.refuse);
        let viewer = Arc::clone(&self.viewer);
        let connect: ConnectAgent = Arc::new(move |secret: &str| {
            connected.fetch_add(1, Ordering::SeqCst);
            // The memory server knows the agent by its token: the secret names it here.
            let name = secret.strip_prefix("vlt_agt_").unwrap();
            let own = server.connect(Actor::new(ActorKind::Agent, name).unwrap(), None);
            if *viewer.lock().unwrap() {
                own.set_role(Some(MemberRole::Viewer));
            }
            let refusal = refuse.lock().unwrap().clone();
            Ok(Arc::new(Refusing(own, refusal)) as Arc<dyn SyncTransport>)
        });
        AgentTokens::new(Arc::new(device), store.clone(), SERVER, VAULT, connect)
    }

    /// Pushes a new file `path` as `actor`.
    fn push(
        t: &AgentTokens,
        path: &str,
        actor: Option<&str>,
    ) -> Result<PushOutcome, TransportError> {
        let content = path.as_bytes();
        let hash = BlobHash::of(content);
        t.put_blob(&hash, content).unwrap();
        let op = Op::Put {
            path: path.parse::<VaultPath>().unwrap(),
            hash,
            base_hash: None,
        };
        let actor = actor.map(|a| a.parse::<Actor>().unwrap());
        t.push_as(&[op], &format!("c-{path}"), actor.as_ref())
    }

    /// Who the server recorded the last change as, and with which device.
    fn last(&self) -> (String, Option<String>) {
        let change = self.server.log().pop().unwrap();
        (
            change.actor.to_string(),
            change.device.map(|d| d.to_string()),
        )
    }
}

/// A memory connection that answers `.1` to every push instead, as a server that no longer
/// takes the token does.
struct Refusing(MemoryTransport, Option<TransportError>);

impl SyncTransport for Refusing {
    fn head(&self) -> Result<Rev, TransportError> {
        self.0.head()
    }
    fn changes(&self, since: Rev, limit: usize) -> Result<ChangesPage, TransportError> {
        self.0.changes(since, limit)
    }
    fn manifest(&self, rev: Option<Rev>) -> Result<(Rev, Manifest), TransportError> {
        self.0.manifest(rev)
    }
    fn get_blob(&self, hash: &BlobHash) -> Result<Vec<u8>, TransportError> {
        self.0.get_blob(hash)
    }
    fn missing_blobs(&self, hashes: &[BlobHash]) -> Result<Vec<BlobHash>, TransportError> {
        self.0.missing_blobs(hashes)
    }
    fn put_blob(&self, hash: &BlobHash, content: &[u8]) -> Result<(), TransportError> {
        self.0.put_blob(hash, content)
    }
    fn push_by(
        &self,
        ops: &[Op],
        change_id: &str,
        by: &PushedBy,
    ) -> Result<PushOutcome, TransportError> {
        match &self.1 {
            Some(e) => Err(e.clone()),
            None => self.0.push_by(ops, change_id, by),
        }
    }
    fn events(&self) -> Result<EventStream, TransportError> {
        self.0.events()
    }
}

/// R-3.4.36, R-3.9.14, R-3.9.8: an agent with a token kept for the vault pushes with it and is
/// recorded as itself with no device; one without, or with one for another vault, or a name no
/// token can have, is vouched for by the device; the device's own push stays the device's.
#[test]
fn r_3_4_36_an_agent_with_a_kept_token_pushes_with_it() {
    let (_dir, store) = store(None);
    store
        .keep_agent(SERVER, &kept("claude", &[VAULT]), "vlt_agt_claude")
        .unwrap();
    store
        .keep_agent(SERVER, &kept("elsewhere", &["vault2"]), "vlt_agt_elsewhere")
        .unwrap();
    let rig = Rig::new();
    let t = rig.transport(&store);

    Rig::push(&t, "a.md", None).unwrap();
    assert_eq!(rig.last(), ("user:u1".to_owned(), Some("dev1".to_owned())));

    // The stated name in another letter case is recorded under the token's (R-3.3.88).
    Rig::push(&t, "b.md", Some("agent:Claude")).unwrap();
    assert_eq!(rig.last(), ("agent:claude".to_owned(), None));
    assert_eq!(rig.connected.load(Ordering::SeqCst), 1);

    for (path, agent) in [
        ("c.md", "agent:codex"),
        ("d.md", "agent:elsewhere"),
        ("e.md", "agent:clöde"),
    ] {
        Rig::push(&t, path, Some(agent)).unwrap();
        assert_eq!(
            rig.last(),
            (agent.to_owned(), Some("dev1".to_owned())),
            "{agent}"
        );
    }
    assert_eq!(rig.connected.load(Ordering::SeqCst), 1);
}

/// R-3.4.36 (assumed 2026-12-23, not confirmed): a token the server refuses (revoked, 401; a role
/// that may not write, 403) refuses the agent's push, marks the token refused, and is never
/// pushed with the device's token instead; later pushes of the agent are refused without asking
/// the server, other actors' go on.
#[test]
fn r_3_4_36_a_refused_agent_token_is_never_replaced_by_the_device_s() {
    for (refusal, status) in [
        (Some(TransportError::Unauthorized), 401),
        (Some(TransportError::Forbidden), 403),
        (None, 403),
    ] {
        let (_dir, store) = store(None);
        store
            .keep_agent(SERVER, &kept("claude", &[VAULT]), "vlt_agt_claude")
            .unwrap();
        let rig = Rig::new();
        // Without a refusal of its own, the memory server refuses a viewer's push (403).
        *rig.viewer.lock().unwrap() = refusal.is_none();
        *rig.refuse.lock().unwrap() = refusal;
        let t = rig.transport(&store);

        let e = Rig::push(&t, "a.md", Some("agent:claude")).unwrap_err();
        assert!(is_agent_token_refused(&e), "{e:?}");
        assert!(matches!(e, TransportError::Server { status: s, .. } if s == status));
        assert_eq!(rig.server.log(), Vec::new(), "nothing was committed");
        assert!(store.agent(SERVER, "claude").unwrap().unwrap().refused);

        let e = Rig::push(&t, "b.md", Some("agent:claude")).unwrap_err();
        assert!(is_agent_token_refused(&e));
        assert_eq!(rig.connected.load(Ordering::SeqCst), 1);
        assert_eq!(rig.server.log(), Vec::new());

        Rig::push(&t, "c.md", None).unwrap();
        assert_eq!(rig.last().0, "user:u1");
    }
}

/// R-3.4.36: a kept token whose secret cannot be read (a keychain that does not answer) refuses
/// the agent's push without marking it, so an unlocked keychain lets it through again.
#[test]
fn r_3_4_36_an_unreadable_agent_token_refuses_without_marking() {
    let keychain = Arc::new(MemoryKeychain::default());
    let (_dir, store) = store(Some(Arc::clone(&keychain)));
    store
        .keep_agent(SERVER, &kept("claude", &[VAULT]), "vlt_agt_claude")
        .unwrap();
    let rig = Rig::new();
    let t = rig.transport(&store);
    keychain.broken.store(true, Ordering::SeqCst);
    let e = Rig::push(&t, "a.md", Some("agent:claude")).unwrap_err();
    assert!(is_agent_token_refused(&e));
    assert!(!store.agent(SERVER, "claude").unwrap().unwrap().refused);
    assert_eq!(rig.server.log(), Vec::new());
    keychain.broken.store(false, Ordering::SeqCst);
    Rig::push(&t, "a.md", Some("agent:claude")).unwrap();
    assert_eq!(rig.last(), ("agent:claude".to_owned(), None));
}

/// A store with a keychain of the test's own keeping tokens for claude and codex, a rig and
/// its transport over that store.
fn claude_and_codex() -> (Arc<MemoryKeychain>, tempfile::TempDir, Rig, AgentTokens) {
    let keychain = Arc::new(MemoryKeychain::default());
    let (dir, store) = store(Some(Arc::clone(&keychain)));
    for name in ["claude", "codex"] {
        store
            .keep_agent(SERVER, &kept(name, &[VAULT]), &format!("vlt_agt_{name}"))
            .unwrap();
    }
    let rig = Rig::new();
    let t = rig.transport(&store);
    (keychain, dir, rig, t)
}

/// R-3.4.36: the transport tells which agent the round refused, and why (the server refused its
/// token, or it could not be read here), so `allmend sync` names that agent with the right
/// advice; a new round forgets it.
#[test]
fn r_3_4_36_the_round_s_refused_agent_is_told_with_why() {
    let (keychain, _dir, rig, t) = claude_and_codex();
    assert_eq!(t.last_refusal(), None);

    keychain.broken.store(true, Ordering::SeqCst);
    Rig::push(&t, "a.md", Some("agent:codex")).unwrap_err();
    assert_eq!(
        t.last_refusal(),
        Some(("codex".to_owned(), AgentRefusal::Unreadable))
    );
    keychain.broken.store(false, Ordering::SeqCst);

    t.round_starts();
    assert_eq!(t.last_refusal(), None);
    *rig.refuse.lock().unwrap() = Some(TransportError::Unauthorized);
    Rig::push(&t, "b.md", Some("agent:claude")).unwrap_err();
    assert_eq!(
        t.last_refusal(),
        Some(("claude".to_owned(), AgentRefusal::Server))
    );
    // Marked now: refused again at once, for the same reason.
    t.round_starts();
    Rig::push(&t, "c.md", Some("agent:claude")).unwrap_err();
    assert_eq!(
        t.last_refusal(),
        Some(("claude".to_owned(), AgentRefusal::Server))
    );
}

/// R-3.4.36 (review vault-cli#1): a round holds back each refused agent and goes on, so the
/// transport keeps every agent it refused in the round, each once with its latest reason, not
/// only the last; a new round forgets them.
#[test]
fn r_3_4_36_every_agent_refused_in_a_round_is_told() {
    let (keychain, _dir, rig, t) = claude_and_codex();
    assert_eq!(t.refusals(), Vec::new());
    *rig.refuse.lock().unwrap() = Some(TransportError::Unauthorized);
    Rig::push(&t, "a.md", Some("agent:claude")).unwrap_err();
    *rig.refuse.lock().unwrap() = None;
    keychain.broken.store(true, Ordering::SeqCst);
    Rig::push(&t, "b.md", Some("agent:codex")).unwrap_err();
    // claude again, refused at once as marked: named once.
    Rig::push(&t, "c.md", Some("agent:claude")).unwrap_err();
    assert_eq!(
        t.refusals(),
        [
            ("codex".to_owned(), AgentRefusal::Unreadable),
            ("claude".to_owned(), AgentRefusal::Server),
        ]
    );
    assert_eq!(
        t.last_refusal(),
        Some(("claude".to_owned(), AgentRefusal::Server))
    );
    t.round_starts();
    assert_eq!(t.refusals(), Vec::new());
}

/// R-3.4.36, R-3.3.61: a token renewed while the keychain refused it goes to the credentials
/// file; once the keychain answers again, the revoked one it still holds never wins over it.
#[test]
fn r_3_4_36_a_renewed_token_in_the_file_wins_over_a_stale_keychain_one() {
    let keychain = Arc::new(MemoryKeychain::default());
    let (_dir, store) = store(Some(Arc::clone(&keychain)));
    let old = kept("claude", &[VAULT]);
    assert_eq!(
        store.keep_agent(SERVER, &old, "vlt_agt_old").unwrap(),
        Stored::Keychain
    );
    keychain.broken.store(true, Ordering::SeqCst);
    let renewed = KeptAgent {
        token_id: "tok-claude-2".to_owned(),
        ..old
    };
    let stored = store.keep_agent(SERVER, &renewed, "vlt_agt_new").unwrap();
    assert!(matches!(stored, Stored::File(_)));
    keychain.broken.store(false, Ordering::SeqCst);
    assert_eq!(
        store.agent_secret(SERVER, "claude").as_deref(),
        Some("vlt_agt_new")
    );
}

/// R-3.4.36: an `accounts.json` that cannot be read refuses an agent's push (whether it has a
/// token is unknown), and only an agent's.
#[test]
fn r_3_4_36_unreadable_accounts_refuse_only_agents_pushes() {
    let (dir, store) = store(None);
    std::fs::create_dir_all(dir.path().join("allmend")).unwrap();
    std::fs::write(
        dir.path().join("allmend").join(super::super::ACCOUNTS_FILE),
        "not json",
    )
    .unwrap();
    let rig = Rig::new();
    let t = rig.transport(&store);
    let e = Rig::push(&t, "a.md", Some("agent:claude")).unwrap_err();
    assert!(is_agent_token_refused(&e));
    Rig::push(&t, "b.md", None).unwrap();
}

proptest! {
    /// R-3.8.7: the names an agent token can have are exactly the server's: 1 to 64 of
    /// `A-Z a-z 0-9 . - _`.
    #[test]
    fn r_3_8_7_agent_token_names_are_the_server_s(name in "\\PC{0,70}") {
        let expected = !name.is_empty()
            && name.len() <= 64
            && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
        prop_assert_eq!(agent_token_name_ok(&name), expected);
    }

    /// R-3.4.36: an agent's secret is never kept under a server's own key, whatever its name:
    /// the key has a space after the server's URL, which a URL never has; and it is one key for
    /// every letter case of the name (R-3.3.88).
    #[test]
    fn r_3_4_36_an_agent_s_key_is_never_a_server_s(name in "[A-Za-z0-9._-]{1,64}") {
        let key = secret_key(SERVER, &name);
        let prefix = SERVER.to_owned() + " agent:";
        prop_assert!(key.starts_with(&prefix));
        prop_assert!(key != SERVER);
        prop_assert_eq!(key, secret_key(SERVER, &name.to_uppercase()));
    }

    /// R-3.8.7: valid names also pass the generated ASCII strings, so the property above sees
    /// both sides.
    #[test]
    fn r_3_8_7_every_server_name_is_accepted(name in "[A-Za-z0-9._-]{1,64}") {
        prop_assert!(agent_token_name_ok(&name));
    }
}
