// SPDX-License-Identifier: AGPL-3.0-or-later
//! A local agent's own server token (R-3.4.36; docs/proposals/app-sync.md §3.17, §Q22 (b)),
//! end to end against a real `allmend-server` (SQLite accounts, `SeaweedFS` through
//! `test-support`; Docker or Podman is required, E5). The token is issued and kept as the desktop
//! app's Connect does (`vault_core::sync::account::issue_agent_token`), in a store of the test's
//! own; then the claims the local `allmend mcp` confirms (`claim_confirm`, its one client) and
//! `allmend sync`'s pushes of that agent's work go with it, so the server records the agent
//! itself, with no device. A refused token refuses the agent's push and is never replaced by the
//! device's; the rest of the round's changes are pushed (task app-sync/24).
//!
//! In the binary's own tests rather than `tests/`, so the commands run in this process with the
//! test's account store instead of the user's (`ALLMEND_KEYRING`, `XDG_CONFIG_HOME`). The vault
//! is opened with this user's device file, if the computer has one (`device::user_device`), as
//! the CLI always does: every open in a test reads the same one, so the vault's per-computer
//! stamp always matches and nothing here depends on which device it is; what the server records
//! comes from the sign-in's device and the agents' tokens, both the test's own.

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use std::path::{Path, PathBuf};

use clap::Parser as _;
use serde_json::{Value, json};
use test_support::{LogBuffer, Method, Proxy, Seaweed, Server};
use vault_core::history::Actor;
use vault_core::sync::account::{self, AccountApi, AccountStore, KeptAgent};
use vault_mcp::VaultService;

use super::{claim_confirm_in, remote_add, sync_in};
use crate::commands::Failure;

const OWNER: &str = "agents-owner@example.com";
const SECRET: &str = "a long enough password";
const INBOX: &str = "# Inbox\n- [ ] Draft the plan @assign(agent:claude) @id(t-plan)\n- [ ] Review it @assign(agent:claude) @id(t-review)\n";

/// One computer: its account store (no keychain: the owner-only file in a folder of its own)
/// and a vault folder.
struct Computer {
    config: tempfile::TempDir,
    vault: tempfile::TempDir,
}

impl Computer {
    fn new() -> Self {
        Self {
            config: tempfile::tempdir().unwrap(),
            vault: tempfile::tempdir().unwrap(),
        }
    }

    fn root(&self) -> PathBuf {
        self.vault.path().join("agents")
    }

    fn accounts(&self) -> AccountStore {
        AccountStore::new(None, Some(self.config.path().join("allmend")))
    }

    /// `allmend --vault <root> <args>` in this process, for a command that keeps no account.
    fn cli(&self, args: &[&str]) {
        let root = self.root();
        let mut all = vec!["allmend", "--vault", root.to_str().unwrap()];
        all.extend_from_slice(args);
        let parsed = crate::cli::Args::try_parse_from(all).unwrap();
        crate::commands::run(parsed, &mut Vec::new()).unwrap();
    }

    /// `allmend sync` with this computer's accounts.
    fn sync(&self) -> Result<u8, Failure> {
        sync_in(&self.accounts(), &self.root(), false, &mut Vec::new())
    }

    /// Claims `task` as `agent:claude` the way the local `allmend mcp` does: its service, its
    /// claims confirmed by `claim_confirm`'s client.
    fn claim(&self, task: &str) -> Result<Value, vault_mcp::ToolError> {
        let root = self.root();
        let session = crate::commands::session(Some(&root)).unwrap();
        let confirm = claim_confirm_in(&self.accounts(), &root, session.vault()).unwrap();
        let service = VaultService::from_session(session)
            .with_instance("mcp-test")
            .with_confirm(confirm);
        let claude: Actor = "agent:claude".parse().unwrap();
        service.call("claim_task", json!({ "id": task }), &claude, false)
    }

    fn inbox(&self) -> String {
        std::fs::read_to_string(self.root().join("Inbox.md")).unwrap()
    }
}

/// The server's log of `vault`, as its owner reads it with `token`.
fn log(url: &str, vault: &str, token: &str) -> Vec<Value> {
    let page = test_support::api(
        Method::GET,
        &format!("{url}/vaults/{vault}/changes?since=0&limit=1000"),
        Some(token),
        &Value::Null,
    );
    page["changes"].as_array().unwrap().clone()
}

/// Who the server recorded the newest change as, and its device (`None`: none).
fn newest(url: &str, vault: &str, token: &str) -> (String, Option<String>) {
    let changes = log(url, vault, token);
    let last = changes.last().unwrap();
    (
        last["actor"].as_str().unwrap().to_owned(),
        last["device"].as_str().map(str::to_owned),
    )
}

fn kept(store: &AccountStore, url: &str, agent: &str) -> Option<KeptAgent> {
    store.agent(url, agent).unwrap()
}

/// Whether `failure` is exit 1 naming `agent` and where its sign-in is renewed or stopped.
fn names_agent(failure: &Failure, agent: &str) -> bool {
    failure.exit == 1
        && failure.message.contains(agent)
        && failure.message.contains("Connect")
        && failure.message.contains("Settings → Agents")
}

/// Captures what the code under test logs on this thread until the guard drops (E9: tests fail
/// on error logs they did not expect).
fn capture() -> (LogBuffer, tracing::subscriber::DefaultGuard) {
    let logs = LogBuffer::default();
    let writer = logs.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::DEBUG)
        .with_writer(move || writer.clone())
        .finish();
    (logs, tracing::subscriber::set_default(subscriber))
}

#[test]
#[allow(clippy::too_many_lines)] // one scenario against one server, step by step
fn r_3_4_36_a_local_agent_pushes_with_its_own_token() {
    // R-3.4.36, R-3.9.8, R-3.9.14, R-3.8.7, R-3.4.30
    let (logs, _guard) = capture();
    let store = Seaweed::start(false);
    let server = Server::start(&store, &format!("agent-tokens-{}", std::process::id()));
    let url = server.url.clone();
    let (owner, vault_id) = test_support::owner_with_vault(&url, OWNER, SECRET, "Agents");
    let laptop = Computer::new();
    let root = laptop.root();
    laptop.cli(&[
        "init",
        root.to_str().unwrap(),
        "--name",
        "Agents",
        "--no-templates",
    ]);
    std::fs::write(root.join("Inbox.md"), INBOX).unwrap();
    // A note each for the agents that write elsewhere, so each file has one writer.
    std::fs::write(root.join("Codex.md"), "# Codex\n").unwrap();
    std::fs::write(root.join("Reader.md"), "# Reader\n").unwrap();
    let accounts = laptop.accounts();
    let api = AccountApi::new(&url, AccountApi::default_client().unwrap());
    let device = account::sign_in(&accounts, &api, OWNER, SECRET, "laptop")
        .unwrap()
        .credentials;
    remote_add(&root, &format!("{url}/{vault_id}"), false, &mut Vec::new()).unwrap();
    laptop.sync().unwrap();

    // Connect issues claude an editor token and keeps it beside the account; asked again, the
    // same token stands (one per agent and server).
    let issue = |agent: &str, role: &str| {
        account::issue_agent_token(&accounts, &api, &device.token, &vault_id, agent, role)
    };
    let claude = issue("claude", "editor").unwrap();
    assert_eq!(issue("claude", "editor").unwrap(), claude);
    assert_eq!(claude.vault_ids, std::slice::from_ref(&vault_id));
    let listed = api.agent_tokens(&device.token).unwrap();
    assert_eq!(
        listed.iter().map(|t| &t.id).collect::<Vec<_>>(),
        [&claude.token_id]
    );
    // Its secret is kept beside the device's sign-in, never in `accounts.json` or the vault.
    let secret = accounts.agent_secret(&url, "claude").unwrap();
    let listed_file =
        std::fs::read_to_string(laptop.config.path().join("allmend/accounts.json")).unwrap();
    assert!(!listed_file.contains(&secret), "{listed_file}");
    assert!(!root.join(".allmend/local/credentials").exists());

    // The local MCP's confirmed claim goes with claude's own token: the server records the
    // agent, with no device vouching for it.
    laptop.claim("t-plan").unwrap();
    assert_eq!(
        newest(&url, &vault_id, &owner),
        ("agent:claude".to_owned(), None)
    );

    // So does claude's work that `allmend sync` pushes.
    laptop.cli(&["add", "Write the summary", "--as", "agent:claude"]);
    laptop.sync().unwrap();
    assert_eq!(
        newest(&url, &vault_id, &owner),
        ("agent:claude".to_owned(), None)
    );

    // An agent without a token of its own is vouched for by the device, as before (R-3.9.14).
    laptop.cli(&["add", "A side note >Codex", "--as", "agent:codex"]);
    laptop.sync().unwrap();
    let vouched = |agent: &str| (format!("agent:{agent}"), Some(device.device_id.clone()));
    assert_eq!(newest(&url, &vault_id, &owner), vouched("codex"));

    // A viewer token holds its agent to read-only on the server: the agent's push is refused,
    // named, and not pushed as the device's (assumed 2026-12-23, not confirmed).
    issue("reader", "viewer").unwrap();
    laptop.cli(&["add", "Read only >Reader", "--as", "agent:reader"]);
    let before = log(&url, &vault_id, &owner).len();
    let refused = laptop.sync().unwrap_err();
    assert!(names_agent(&refused, "agent:reader"), "{}", refused.message);
    assert_eq!(log(&url, &vault_id, &owner).len(), before);
    assert!(kept(&accounts, &url, "reader").unwrap().refused);
    // Stopping the use of its token, the person has the device vouch for it again.
    assert!(account::forget_agent_token(&accounts, &api, &device.token, "reader").unwrap());
    laptop.sync().unwrap();
    assert_eq!(newest(&url, &vault_id, &owner), vouched("reader"));

    // The owner revokes claude's token from another device: claude's claim is refused and put
    // back, and its work waits; nothing reaches the server as the device's.
    test_support::api(
        Method::DELETE,
        &format!("{url}/agent-tokens/{}", claude.token_id),
        Some(&owner),
        &Value::Null,
    );
    let before = log(&url, &vault_id, &owner).len();
    let inbox = laptop.inbox();
    let e = laptop.claim("t-review").unwrap_err();
    // Task app-sync/24 (R-3.4.36): the refusal says to renew the agent's sign-in in Connect, no
    // longer the generic `sync_error` with the transport's code task 17 answered.
    assert_eq!(e.code, "agent_sign_in");
    assert!(e.message.contains("Connect"), "{}", e.message);
    assert!(
        !e.message.contains(account::AGENT_TOKEN_REFUSED),
        "{}",
        e.message
    );
    assert_eq!(laptop.inbox(), inbox);
    assert!(kept(&accounts, &url, "claude").unwrap().refused);
    // Only claude's work waits: the person's note, in the same round, is pushed as theirs
    // (task app-sync/24).
    laptop.cli(&["add", "Waits for its sign-in", "--as", "agent:claude"]);
    std::fs::write(laptop.root().join("Person.md"), "# The person's own note\n").unwrap();
    let refused = laptop.sync().unwrap_err();
    assert!(names_agent(&refused, "agent:claude"), "{}", refused.message);
    let changes = log(&url, &vault_id, &owner);
    assert_eq!(changes.len(), before + 1);
    let pushed = changes.last().unwrap();
    assert!(
        pushed["actor"].as_str().unwrap().starts_with("user:"),
        "{pushed}"
    );
    assert_eq!(pushed["device"].as_str(), Some(device.device_id.as_str()));
    let paths: Vec<&str> = pushed["ops"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|op| op["path"].as_str())
        .collect();
    assert_eq!(paths, ["Person.md"], "{pushed}");

    // Renewed in Connect: a new token, and the waiting work goes as claude.
    let renewed = issue("claude", "editor").unwrap();
    assert_ne!(renewed.token_id, claude.token_id);
    assert!(!renewed.refused);
    laptop.sync().unwrap();
    assert_eq!(
        newest(&url, &vault_id, &owner),
        ("agent:claude".to_owned(), None)
    );

    // Revoked from Settings → Agents, it stays kept here, refused, until its use is stopped.
    account::revoke_agent_token(&accounts, &api, &device.token, &renewed.token_id).unwrap();
    assert!(kept(&accounts, &url, "claude").unwrap().refused);
    assert_eq!(api.agent_tokens(&device.token).unwrap(), Vec::new());
    // Stopped with the token already gone: the server has nothing left to revoke.
    assert!(account::forget_agent_token(&accounts, &api, &device.token, "claude").unwrap());
    assert_eq!(kept(&accounts, &url, "claude"), None);
    server.assert_no_error_lines();
    // The refusals are expected outcomes: nothing on this side logged an error or a warning.
    let logs = logs.text();
    assert_eq!(
        test_support::error_log_lines(&logs),
        Vec::<&str>::new(),
        "{logs}"
    );
    assert_eq!(
        test_support::warn_log_lines(&logs),
        Vec::<&str>::new(),
        "{logs}"
    );
}

/// R-3.4.36 (review vault-cli#1): two agents refused in one round, one whose token the owner
/// revoked and one whose secret cannot be read here, are both named, each with its own remedy;
/// the person's change of the same round is pushed as theirs.
#[test]
fn r_3_4_36_every_agent_a_round_holds_back_is_named() {
    let (logs, _guard) = capture();
    let blobs = Seaweed::start(false);
    let server = Server::start(&blobs, &format!("agents-held-{}", std::process::id()));
    let (owner, vault_id) =
        test_support::owner_with_vault(&server.url, "held@example.com", SECRET, "Held");
    let laptop = Computer::new();
    let root = laptop.root();
    let path = root.to_str().unwrap();
    laptop.cli(&["init", path, "--name", "Held", "--no-templates"]);
    // A note of codex's own, so each file has one writer.
    std::fs::write(root.join("Codex.md"), "# Codex\n").unwrap();
    let accounts = laptop.accounts();
    let api = AccountApi::new(&server.url, AccountApi::default_client().unwrap());
    let token = account::sign_in(&accounts, &api, "held@example.com", SECRET, "laptop")
        .unwrap()
        .credentials
        .token;
    let link = format!("{}/{vault_id}", server.url);
    remote_add(&root, &link, false, &mut Vec::new()).unwrap();
    let mut tokens = Vec::new();
    for agent in ["claude", "codex"] {
        tokens.push(
            account::issue_agent_token(&accounts, &api, &token, &vault_id, agent, "editor")
                .unwrap(),
        );
    }
    laptop.sync().unwrap();

    // claude's token revoked by the owner; codex's secret gone from the credentials file.
    test_support::api(
        Method::DELETE,
        &format!("{}/agent-tokens/{}", server.url, tokens[0].token_id),
        Some(&owner),
        &Value::Null,
    );
    let file = laptop.config.path().join("allmend").join("credentials");
    let mut secrets: serde_json::Map<String, Value> =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    secrets.retain(|_, creds| creds["device_name"] != "codex");
    std::fs::write(&file, serde_json::to_string(&secrets).unwrap()).unwrap();

    laptop.cli(&["add", "By claude", "--as", "agent:claude"]);
    laptop.cli(&["add", "By codex >Codex", "--as", "agent:codex"]);
    std::fs::write(root.join("Mine.md"), "# Mine\n").unwrap();
    let before = log(&server.url, &vault_id, &owner).len();
    let mut out = Vec::new();
    let refused = sync_in(&accounts, &root, false, &mut out).unwrap_err();
    assert!(names_agent(&refused, "agent:claude"), "{}", refused.message);
    assert!(
        refused.message.contains("agent:codex"),
        "{}",
        refused.message
    );
    // What the round did for the person is said before the error (R-3.4.22).
    let said = String::from_utf8(out).unwrap();
    assert!(
        said.starts_with("Synced all but the waiting agents' changes at rev "),
        "{said}"
    );
    assert!(said.contains(", 1 push(es)"), "{said}");
    assert!(
        refused.message.contains("unlock the keychain"),
        "{}",
        refused.message
    );
    let changes = log(&server.url, &vault_id, &owner);
    assert_eq!(changes.len(), before + 1);
    let mine = changes.last().unwrap();
    assert!(
        mine["actor"].as_str().unwrap().starts_with("user:"),
        "{mine}"
    );
    let pushed: Vec<&str> = mine["ops"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|op| op["path"].as_str())
        .collect();
    assert_eq!(pushed, ["Mine.md"], "{mine}");
    server.assert_no_error_lines();
    let logs = logs.text();
    assert_eq!(
        test_support::error_log_lines(&logs),
        Vec::<&str>::new(),
        "{logs}"
    );
}

/// R-3.4.36 (assumed 2026-12-23, not confirmed), R-3.8.7: connecting an agent again for another
/// vault or with other access replaces its token by one for both vaults with the access chosen
/// last; a vault the account can no longer give an agent a token in drops out of the scope
/// rather than lock the agent out; a vault it may not give one in is refused before the working
/// token is revoked; a token that cannot be made after the old one was revoked leaves it kept
/// and refused; a token that cannot be kept is revoked again.
#[test]
#[allow(clippy::too_many_lines)] // one scenario against one server, step by step
fn r_3_4_36_an_agent_token_s_scope_and_role_follow_connect() {
    let (logs, _guard) = capture();
    let seaweed = Seaweed::start(false);
    let server = Server::start(&seaweed, &format!("agent-scopes-{}", std::process::id()));
    // Requests go through a proxy, so the token's creation can be made to fail.
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let proxy = runtime.block_on(Proxy::start(&server.url, &[]));
    let url = proxy.endpoint.clone();
    let (owner, first) =
        test_support::owner_with_vault(&server.url, "scopes@example.com", SECRET, "First");
    let laptop = Computer::new();
    let accounts = laptop.accounts();
    let api = AccountApi::new(&url, AccountApi::default_client().unwrap());
    let device = account::sign_in(&accounts, &api, "scopes@example.com", SECRET, "laptop")
        .unwrap()
        .credentials;
    let second = api.create_vault(&device.token, "Second").unwrap().id;
    let issue = |vault: &str, agent: &str, role: &str| {
        account::issue_agent_token(&accounts, &api, &device.token, vault, agent, role)
    };
    let sorted = |mut v: Vec<String>| {
        v.sort();
        v
    };
    let listed = || api.agent_tokens(&device.token).unwrap();

    // Another vault, other access: one token, both vaults, the access chosen last.
    let claude = issue(&first, "claude", "editor").unwrap();
    let both = issue(&second, "claude", "viewer").unwrap();
    assert_ne!(both.token_id, claude.token_id);
    assert_eq!(both.role, "viewer");
    assert_eq!(
        sorted(both.vault_ids.clone()),
        sorted(vec![first.clone(), second.clone()])
    );
    let tokens = listed();
    assert_eq!(tokens.len(), 1, "the old token is revoked: {tokens:?}");
    assert_eq!(tokens[0].id, both.token_id);
    assert_eq!(kept(&accounts, &url, "claude").unwrap(), both);

    // The second vault is deleted: connecting claude to the first with other access gives a
    // token for the first alone, not a scope the server refuses whole.
    test_support::api(
        Method::DELETE,
        &format!("{}/vaults/{second}", server.url),
        Some(&owner),
        &Value::Null,
    );
    let first_only = issue(&first, "claude", "editor").unwrap();
    assert_eq!(first_only.vault_ids, std::slice::from_ref(&first));
    assert_eq!(first_only.role, "editor");
    assert!(!kept(&accounts, &url, "claude").unwrap().refused);

    // A vault the account cannot give an agent a token in: refused, and the working token
    // stays as it was.
    let e = issue("no-such-vault", "claude", "editor").unwrap_err();
    assert!(
        matches!(
            e,
            account::AgentTokenError::Api(account::ApiFailure::Refused { status: 403, .. })
        ),
        "{e}"
    );
    assert_eq!(kept(&accounts, &url, "claude").unwrap(), first_only);
    assert_eq!(listed()[0].id, first_only.token_id);

    // The new token cannot be made once the old one is revoked: the old one stays kept, refused.
    proxy.fail_requests_to(Some("POST /agent-tokens"));
    issue(&first, "claude", "viewer").unwrap_err();
    proxy.fail_requests_to(None);
    let refused = kept(&accounts, &url, "claude").unwrap();
    assert!(refused.refused);
    assert_eq!(refused.token_id, first_only.token_id);
    assert_eq!(listed(), Vec::new());

    // A token that cannot be kept here is revoked again on the server.
    let credentials = laptop.config.path().join("allmend").join("credentials");
    std::fs::remove_file(&credentials).unwrap();
    std::fs::create_dir(&credentials).unwrap();
    let e = issue(&first, "writer", "editor").unwrap_err();
    assert!(matches!(e, account::AgentTokenError::Store(_)), "{e}");
    assert_eq!(kept(&accounts, &url, "writer"), None);
    assert_eq!(listed(), Vec::new());
    server.assert_no_error_lines();
    let logs = logs.text();
    assert_eq!(
        test_support::error_log_lines(&logs),
        Vec::<&str>::new(),
        "{logs}"
    );
}

/// R-3.8.7: a name the server cannot take for a token, or a role it has not, is refused before
/// anything is asked of the server.
#[test]
fn r_3_8_7_an_agent_whose_name_cannot_be_a_token_s_gets_none() {
    let laptop = Computer::new();
    // Nothing listens there: the refusal comes first.
    let api = AccountApi::new("http://127.0.0.1:9", AccountApi::default_client().unwrap());
    for (agent, role) in [("clöde", "editor"), ("claude", "owner"), ("", "viewer")] {
        let issued = account::issue_agent_token(&laptop.accounts(), &api, "t", "v", agent, role);
        let restored =
            account::restore_agent_token(&laptop.accounts(), &api, "t", agent, role, &[]);
        for e in [issued.unwrap_err(), restored.unwrap_err()] {
            assert!(
                matches!(
                    e,
                    account::AgentTokenError::Name(_) | account::AgentTokenError::Role(_)
                ),
                "{agent} {role}: {e}"
            );
        }
    }
    assert!(!Path::new(&laptop.config.path().join("allmend/accounts.json")).exists());
}

/// R-3.6.78 (assumed 2026-12-23, not confirmed): a Connect that widened an agent's token (another
/// role, another vault) and was then cancelled gives the agent back a token with the role and the
/// vaults it had before; one that already has them is kept as it is, and vaults the account may
/// no longer give an agent a token in are refused without revoking anything.
#[test]
fn r_3_6_78_a_cancelled_connect_gives_the_agent_its_earlier_access_back() {
    let (logs, _guard) = capture();
    let seaweed = Seaweed::start(false);
    let server = Server::start(&seaweed, &format!("agent-restore-{}", std::process::id()));
    let (_, first) =
        test_support::owner_with_vault(&server.url, "restore@example.com", SECRET, "First");
    let laptop = Computer::new();
    let accounts = laptop.accounts();
    let api = AccountApi::new(&server.url, AccountApi::default_client().unwrap());
    let device = account::sign_in(&accounts, &api, "restore@example.com", SECRET, "laptop")
        .unwrap()
        .credentials;
    let second = api.create_vault(&device.token, "Second").unwrap().id;
    let restore = |role: &str, vaults: &[String]| {
        account::restore_agent_token(&accounts, &api, &device.token, "claude", role, vaults)
    };
    let earlier =
        account::issue_agent_token(&accounts, &api, &device.token, &first, "claude", "viewer")
            .unwrap();
    // Connect for the second vault, able to edit: one editor token over both vaults.
    let wider =
        account::issue_agent_token(&accounts, &api, &device.token, &second, "claude", "editor")
            .unwrap();
    assert_eq!((wider.role.as_str(), wider.vault_ids.len()), ("editor", 2));
    // Cancelled: a viewer token for the first vault alone again, the only one on the server.
    let back = restore(&earlier.role, &earlier.vault_ids).unwrap();
    assert_eq!(
        (back.role.as_str(), back.vault_ids.clone()),
        ("viewer", vec![first.clone()])
    );
    let listed = api.agent_tokens(&device.token).unwrap();
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert_eq!(listed[0].id, back.token_id);
    assert_eq!(kept(&accounts, &server.url, "claude").unwrap(), back);
    // Already as it was: kept as it is.
    assert_eq!(
        restore("viewer", std::slice::from_ref(&first)).unwrap(),
        back
    );
    // Vaults the account cannot give a token in: refused, the kept token untouched.
    let e = restore("viewer", &["no-such-vault".to_owned()]).unwrap_err();
    assert!(
        matches!(
            e,
            account::AgentTokenError::Api(account::ApiFailure::Refused { status: 403, .. })
        ),
        "{e}"
    );
    assert_eq!(kept(&accounts, &server.url, "claude").unwrap(), back);
    assert_eq!(
        api.agent_tokens(&device.token).unwrap()[0].id,
        back.token_id
    );
    server.assert_no_error_lines();
    let logs = logs.text();
    assert_eq!(
        test_support::error_log_lines(&logs),
        Vec::<&str>::new(),
        "{logs}"
    );
}

/// R-3.4.36, R-3.4.32 (owner 2026-12-25, A130): signing out of a server revokes the agent tokens
/// this computer keeps for it, with the device's token before that is revoked, and forgets them
/// here; a server that cannot revoke one is reported as not told, and the token is forgotten
/// here all the same, left listed in Settings → Agents to revoke from another device.
#[test]
fn r_3_4_36_sign_out_revokes_and_forgets_the_agent_tokens() {
    let (logs, _guard) = capture();
    let seaweed = Seaweed::start(false);
    let server = Server::start(&seaweed, &format!("agent-signout-{}", std::process::id()));
    // Requests go through a proxy, so an agent token's revocation can be made to fail.
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let proxy = runtime.block_on(Proxy::start(&server.url, &[]));
    let url = proxy.endpoint.clone();
    let email = "signout@example.com";
    let (owner, vault_id) = test_support::owner_with_vault(&server.url, email, SECRET, "Out");
    let laptop = Computer::new();
    let accounts = laptop.accounts();
    let api = AccountApi::new(&url, AccountApi::default_client().unwrap());
    let sign_in_with_agents = || {
        let device = account::sign_in(&accounts, &api, email, SECRET, "laptop")
            .unwrap()
            .credentials;
        for agent in ["claude", "codex"] {
            account::issue_agent_token(&accounts, &api, &device.token, &vault_id, agent, "editor")
                .unwrap();
        }
        assert_eq!(api.agent_tokens(&owner).unwrap().len(), 2);
    };
    let secrets = || {
        std::fs::read_to_string(laptop.config.path().join("allmend").join("credentials"))
            .unwrap_or_default()
    };

    sign_in_with_agents();
    assert!(account::sign_out(&accounts, &api).unwrap());
    assert_eq!(api.agent_tokens(&owner).unwrap(), Vec::new());
    assert!(accounts.agents(&url).unwrap().is_empty());
    assert!(!secrets().contains("vlt_"), "{}", secrets());
    assert_eq!(accounts.load(&url), None);

    // The server does not revoke them: not told, forgotten here, still on the server.
    sign_in_with_agents();
    proxy.fail_requests_to(Some("DELETE /agent-tokens"));
    assert!(!account::sign_out(&accounts, &api).unwrap());
    proxy.fail_requests_to(None);
    assert!(accounts.agents(&url).unwrap().is_empty());
    assert!(!secrets().contains("vlt_"), "{}", secrets());
    assert_eq!(api.agent_tokens(&owner).unwrap().len(), 2);
    server.assert_no_error_lines();
    let logs = logs.text();
    assert_eq!(
        test_support::error_log_lines(&logs),
        Vec::<&str>::new(),
        "{logs}"
    );
}
