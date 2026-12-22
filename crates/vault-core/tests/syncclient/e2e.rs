// SPDX-License-Identifier: AGPL-3.0-or-later
//! End to end (E5): two client vaults on real folders sync through a real `allmend-server` (built from
//! this workspace, SQLite accounts) on a real S3 store (`SeaweedFS` in Docker), over the HTTP
//! transport. Docker or Podman is required (`test-support`); this test never skips.

use std::fs;
use std::sync::Arc;

use serde_json::json;
use test_support::{Method, Seaweed, Server, api};
use vault_core::history::Actor;
use vault_core::paths::VaultPath;
use vault_core::session::Session;
use vault_core::session::api::{ConflictKeep, Op as ApiOp};
use vault_core::sync::wire::{BlobHash, Op, VaultId};
use vault_core::sync::{
    HttpTransport, PushOutcome, ServerEvent, SyncClient, SyncError, SyncOptions, SyncStatus,
    SyncTransport, TransportError, is_synced,
};
use vault_core::vault::{
    CONFIG_PATH, Fs, NativeFs, NewContent, Vault, VaultConfig, VaultEnv, WriteOutcome,
};

struct Client {
    dir: tempfile::TempDir,
    vault: Vault,
    sync: SyncClient,
    transport: Arc<HttpTransport>,
}

fn client(server: &Server, vault_id: &VaultId, token: &str, device: &str, init: bool) -> Client {
    let dir = tempfile::tempdir().unwrap();
    let fs_impl: Arc<dyn Fs> = Arc::new(NativeFs::new(dir.path()));
    // A clone's config is the text `init` wrote, `statuses` included (R-3.1.65).
    let mut config = VaultConfig::new("Shared", "Europe/London");
    config.statuses = Some(vault_core::vault::default_statuses());
    let vault = if init {
        Vault::init(fs_impl, config, &Actor::System, VaultEnv::system().unwrap()).unwrap()
    } else {
        fs_impl
            .write_atomic(
                &VaultPath::new(CONFIG_PATH).unwrap(),
                config.to_toml().as_bytes(),
            )
            .unwrap();
        Vault::open(fs_impl, VaultEnv::system().unwrap()).unwrap()
    };
    let transport = Arc::new(HttpTransport::new(&server.url, vault_id, token).unwrap());
    let sync = SyncClient::new(
        vault.clone(),
        transport.clone(),
        SyncOptions::new(device.parse().unwrap(), format!("{device} (e2e)")),
    );
    Client {
        dir,
        vault,
        sync,
        transport,
    }
}

impl Client {
    fn put(&self, path: &str, text: &str) {
        let path = VaultPath::new(path).unwrap();
        let current = self.vault.read(&path).unwrap().map(|v| v.hash);
        let out = self
            .vault
            .write(
                &path,
                current.as_ref(),
                &NewContent::Text(text.into()),
                &Actor::Cli,
            )
            .unwrap();
        assert!(matches!(out, WriteOutcome::Written(_)));
    }

    fn text(&self, path: &str) -> String {
        fs::read_to_string(self.dir.path().join(path)).unwrap()
    }

    fn files(&self) -> Vec<(String, Vec<u8>)> {
        let fs_impl = NativeFs::new(self.dir.path());
        fs_impl
            .list()
            .unwrap()
            .files
            .into_iter()
            .filter(|p| is_synced(p.as_str()))
            .map(|p| (p.to_string(), fs_impl.read(&p).unwrap().unwrap()))
            .collect()
    }
}

/// An owner signed up on `server` with two devices logged in (the laptop's and the phone's
/// tokens) and a vault "Shared" the laptop created.
fn owner_with_vault(server: &Server) -> (String, String, VaultId) {
    let url = &server.url;
    let (email, password) = ("owner@example.com", "correct horse battery");
    let (token_a, vault_id) = test_support::owner_with_vault(url, email, password, "Shared");
    let token_b = api(
        Method::POST,
        &format!("{url}/auth/login"),
        None,
        &json!({"email": email, "password": password, "device_name": "phone"}),
    )["token"]
        .as_str()
        .unwrap()
        .to_owned();
    (token_a, token_b, vault_id.parse().unwrap())
}

#[test]
#[allow(clippy::too_many_lines)] // one scenario against one server, checked step by step
fn r_3_4_28_two_devices_sync_through_a_real_allmend_server() {
    // R-3.4.21 to R-3.4.28
    let store = Seaweed::start(false);
    let server = Server::start(&store, &format!("e2e-{}", std::process::id()));
    let url = &server.url;
    let (token_a, token_b, vault_id) = owner_with_vault(&server);
    let (token_a, token_b) = (token_a.as_str(), token_b.as_str());
    let a = client(&server, &vault_id, token_a, "laptop", true);
    let b = client(&server, &vault_id, token_b, "phone", false);

    // First push and clone.
    a.put("notes/plan.md", "one\ntwo\nthree\n");
    let first = a.sync.sync().unwrap();
    assert_eq!(first.pushed.len(), 1);
    b.sync.sync().unwrap();
    assert_eq!(a.files(), b.files());

    // B listens for announcements.
    let mut events = b.transport.events().unwrap();
    assert!(matches!(
        events.next().unwrap().unwrap(),
        ServerEvent::Head(_)
    ));

    // Offline edits on both sides (nothing synced meanwhile), one of them a clash.
    a.put("Inbox.md", "# Inbox\n- [ ] from the laptop\n");
    a.put("notes/plan.md", "one\nTWO from laptop\nthree\n");
    b.put("Inbox.md", "# Inbox\n\n- [ ] from the phone\n");
    b.put("notes/plan.md", "one\nTwo from phone\nthree\n");
    b.put("notes/phone.md", "only on the phone\n");
    // An unreachable server: offline, with the pending changes counted.
    let dead = HttpTransport::new("http://127.0.0.1:9", &vault_id, token_b).unwrap();
    let offline = SyncClient::new(
        b.vault.clone(),
        Arc::new(dead),
        SyncOptions::new("phone".parse().unwrap(), "phone"),
    );
    assert!(matches!(
        offline.sync(),
        Err(SyncError::Transport(TransportError::Offline(_)))
    ));
    assert_eq!(offline.status(), SyncStatus::Offline { pending: 3 });

    // Back online: A pushes, B gets the announcement, pulls, merges, pushes; A pulls.
    let pushed = a.sync.sync().unwrap().pushed;
    assert_eq!(events.next().unwrap().unwrap(), ServerEvent::Rev(pushed[0]));
    let report = b.sync.sync().unwrap();
    assert_eq!(report.merged.len(), 2, "{report:?}");
    assert_eq!(report.pushed.len(), 1);
    a.sync.sync().unwrap();
    assert_eq!(a.files(), b.files(), "the devices converge");
    let inbox = a.text("Inbox.md");
    assert!(
        inbox.contains("from the laptop") && inbox.contains("from the phone"),
        "{inbox}"
    );
    let plan = a.text("notes/plan.md");
    assert!(
        plan.contains("TWO from laptop") && plan.contains("Two from phone"),
        "{plan}"
    );
    assert!(
        plan.contains("[!conflict]"),
        "the clash is a callout: {plan}"
    );
    assert_eq!(a.text("notes/phone.md"), "only on the phone\n");
    // R-3.4.24, R-3.6.24: B's merge record keeps the callout's local text, so B's app offers
    // Keep theirs, and the resolution syncs like any edit.
    let plan_path = VaultPath::new("notes/plan.md").unwrap();
    let records = b.vault.history().records().unwrap();
    let merge = records
        .iter()
        .rev()
        .find(|r| r.path == plan_path && !r.conflicts.is_empty())
        .unwrap();
    assert_eq!(
        (
            merge.conflicts[0].local.as_str(),
            merge.conflicts[0].remote.as_str()
        ),
        ("Two from phone\n", "TWO from laptop\n")
    );
    let mut session = Session::open(
        "b",
        Arc::new(NativeFs::new(b.dir.path())),
        VaultEnv::system().unwrap(),
    )
    .unwrap();
    let open = session.conflicts().unwrap();
    assert_eq!(open.len(), 1, "{open:#?}");
    assert!(open[0].keep_theirs);
    session
        .apply_ops(
            &[ApiOp::ResolveConflict {
                vault: "b".into(),
                path: plan_path,
                conflict: open[0].id.clone(),
                keep: ConflictKeep::Theirs,
            }],
            &Actor::App,
        )
        .unwrap();
    b.sync.sync().unwrap();
    a.sync.sync().unwrap();
    // The blank line the merge added after the callout goes with it (R-3.6.24; assumed
    // 2026-12-22, not confirmed).
    assert_eq!(a.text("notes/plan.md"), "one\nTWO from laptop\nthree\n");

    // A lost answer: the same change pushed again with the same id is replayed, not doubled.
    let content = b"retried\n";
    let hash = BlobHash::of(content);
    a.transport.put_blob(&hash, content).unwrap();
    let ops = vec![Op::Put {
        path: "notes/retry.md".parse().unwrap(),
        hash,
        base_hash: None,
    }];
    let first = a.transport.push(&ops, "laptop-retry-1").unwrap();
    let again = a.transport.push(&ops, "laptop-retry-1").unwrap();
    assert!(matches!(first, PushOutcome::Committed(_)));
    assert_eq!(first, again);
    let head = a.transport.head().unwrap();
    let PushOutcome::Committed(rev) = first else {
        unreachable!()
    };
    assert_eq!(head, rev, "nothing was committed twice");
    // The same id with other ops is refused.
    let other = vec![Op::Put {
        path: "notes/other.md".parse().unwrap(),
        hash,
        base_hash: None,
    }];
    assert!(matches!(
        a.transport.push(&other, "laptop-retry-1"),
        Err(TransportError::Server { status: 422, .. })
    ));
    a.sync.sync().unwrap();
    b.sync.sync().unwrap();
    assert_eq!(b.text("notes/retry.md"), "retried\n");
    assert_eq!(a.files(), b.files());

    // A stale CAS from the wire is a conflict listing the path.
    let stale = vec![Op::Put {
        path: "notes/retry.md".parse().unwrap(),
        hash,
        base_hash: Some(BlobHash::of(b"something else")),
    }];
    match a.transport.push(&stale, "laptop-stale").unwrap() {
        PushOutcome::Conflict(conflicts) => {
            assert_eq!(conflicts[0].path.as_str(), "notes/retry.md");
        }
        other => panic!("{other:?}"),
    }
    // A push before its blobs are uploaded names the missing ones (R-3.4.28: 422
    // `blobs_missing`).
    let unsent = BlobHash::of(b"not uploaded\n");
    let early = vec![Op::Put {
        path: "notes/early.md".parse().unwrap(),
        hash: unsent,
        base_hash: None,
    }];
    assert_eq!(
        a.transport.push(&early, "laptop-early").unwrap(),
        PushOutcome::BlobsMissing(vec![unsent])
    );
    // A path the server cannot hold (R-3.9.5): 422 `invalid_path`.
    let under = vec![Op::Put {
        path: "notes/retry.md/inside.md".parse().unwrap(),
        hash,
        base_hash: None,
    }];
    assert_eq!(
        a.transport.push(&under, "laptop-under"),
        Err(TransportError::Server {
            status: 422,
            code: "invalid_path".into()
        })
    );
    // E13, R-3.9.5: A's file `proj` reaches the server first; B leaves its `proj/a.md` out,
    // reports both, and its other edits still sync.
    a.put("proj", "a file\n");
    a.sync.sync().unwrap();
    b.put("proj/a.md", "# In a folder\n");
    b.put("notes/after.md", "after the clash\n");
    let report = b.sync.sync().unwrap();
    assert_eq!(report.skipped, ["proj", "proj/a.md"]);
    assert_eq!(b.sync.status(), SyncStatus::Synced { rev: report.rev });
    a.sync.sync().unwrap();
    assert_eq!(a.text("notes/after.md"), "after the clash\n");
    // A vault the token has no access to (R-3.4.28: 403 and 404 are forbidden).
    let elsewhere: VaultId = "no-such-vault".parse().unwrap();
    let other_vault = HttpTransport::new(url, &elsewhere, token_a).unwrap();
    assert_eq!(other_vault.head(), Err(TransportError::Forbidden));
    // A wrong token.
    let bad = HttpTransport::new(url, &vault_id, "vd_dev_wrong").unwrap();
    assert_eq!(bad.head(), Err(TransportError::Unauthorized));
    let (rev, files) = a.transport.manifest(None).unwrap();
    assert_eq!(rev, a.transport.head().unwrap());
    assert_eq!(files, a.sync.state().unwrap().bases);
    assert!(format!("{:?}", a.transport).contains("HttpTransport"));
    assert!(
        !format!("{:?}", a.transport).contains(token_a),
        "the token stays out of Debug"
    );

    assert_eq!(
        server.error_lines(),
        Vec::<String>::new(),
        "allmend-server logged errors"
    );
    drop(server);
    drop(store);
}

/// A second account on `url`, invited to `vault_id` as a viewer by the owner (`owner_token`) and
/// logged in on a tablet: its device token.
fn viewer_of(url: &str, vault_id: &VaultId, owner_token: &str) -> String {
    let invite = api(
        Method::POST,
        &format!("{url}/vaults/{vault_id}/invites"),
        Some(owner_token),
        &json!({"email": "viewer@example.com", "role": "viewer"}),
    )["token"]
        .as_str()
        .unwrap()
        .to_owned();
    api(
        Method::POST,
        &format!("{url}/auth/signup"),
        None,
        &json!({"email": "viewer@example.com", "password": "correct horse battery"}),
    );
    let token_v = api(
        Method::POST,
        &format!("{url}/auth/login"),
        None,
        &json!({"email": "viewer@example.com", "password": "correct horse battery", "device_name": "tablet"}),
    )["token"]
        .as_str()
        .unwrap()
        .to_owned();
    api(
        Method::POST,
        &format!("{url}/invites/accept"),
        Some(&token_v),
        &json!({"token": invite}),
    );
    token_v
}

#[test]
fn r_3_3_72_a_viewer_learns_its_role_and_leaves_the_guide_refresh_to_an_editor() {
    // R-3.3.72 (review question vault-core-vault-history#1): a sync learns the caller's role
    // from allmend-server and keeps it in the local sync state; a viewer's device, opened again,
    // leaves an older `AGENTS.md` block as it is (no history, no warning, nothing to push), and
    // the owner's device refreshes it as before.
    use vault_core::history::ChangeFilter;
    use vault_core::sync::MemberRole;
    use vault_core::vault::{GUIDE_END, GUIDE_START};
    let store = Seaweed::start(false);
    // Open sign-up: the viewer is a second account on this server.
    let storage = store.server_storage(&format!("e2e-role-{}", std::process::id()));
    let server = Server::start_with(&|dir: &std::path::Path| {
        format!(
            "[signup]\nmode = \"open\"\n{storage}[storage.accounts]\nkind = \"sqlite\"\npath = \"{}\"\n",
            dir.join("accounts.db").display()
        )
    });
    let url = &server.url;
    let (token_a, _, vault_id) = owner_with_vault(&server);
    let token_v = viewer_of(url, &vault_id, &token_a);

    // The owner's vault has an older block, as an older app wrote it.
    let a = client(&server, &vault_id, &token_a, "laptop", true);
    let older = format!(
        "Ours.\n\n{GUIDE_START}\n<!-- allmend:guide-version 0 -->\n# Old guide\n{GUIDE_END}\n"
    );
    a.put("AGENTS.md", &older);
    a.sync.sync().unwrap();
    assert_eq!(a.sync.state().unwrap().role, Some(MemberRole::Owner));
    let v = client(&server, &vault_id, &token_v, "tablet", false);
    v.sync.sync().unwrap();
    assert_eq!(v.sync.state().unwrap().role, Some(MemberRole::Viewer));
    assert_eq!(v.text("AGENTS.md"), older);

    let open = |c: &Client| {
        Vault::open(
            Arc::new(NativeFs::new(c.dir.path())),
            VaultEnv::system().unwrap(),
        )
        .unwrap()
    };
    let guide_history = |vault: &Vault| {
        vault
            .history()
            .list(&ChangeFilter {
                path: Some(VaultPath::new("AGENTS.md").unwrap()),
                ..Default::default()
            })
            .unwrap()
            .len()
    };
    let before = guide_history(&v.vault);
    let viewer = open(&v);
    assert_eq!(v.text("AGENTS.md"), older);
    assert_eq!(guide_history(&viewer), before);
    assert_eq!(viewer.open_warnings(), Vec::<String>::new());
    assert_eq!(
        v.sync
            .local_changes(&v.sync.state().unwrap().bases)
            .unwrap()
            .ops,
        Vec::<Op>::new(),
        "nothing to push"
    );

    let owner = open(&a);
    assert_ne!(
        a.text("AGENTS.md"),
        older,
        "the owner's device refreshes the block"
    );
    assert!(a.text("AGENTS.md").starts_with("Ours.\n\n"));
    drop(owner);
    a.sync.sync().unwrap();
    v.sync.sync().unwrap();
    assert_eq!(v.text("AGENTS.md"), a.text("AGENTS.md"));

    // A viewer's local edit (R-3.4.26; assumed 2026-12-21, not confirmed; review question
    // vault-core-sync#2): allmend-server refuses its write after the pull succeeded, so the
    // round fails as read-only, an error status, not access lost; the pull still brings the
    // owner's change.
    a.put("from-owner.md", "new\n");
    a.sync.sync().unwrap();
    v.put("viewer-edit.md", "mine\n");
    assert_eq!(v.sync.sync(), Err(SyncError::ReadOnly));
    assert_eq!(
        v.sync.status(),
        SyncStatus::Error {
            message: SyncError::ReadOnly.to_string()
        }
    );
    assert_eq!(v.text("from-owner.md"), "new\n");

    assert_eq!(
        server.error_lines(),
        Vec::<String>::new(),
        "allmend-server logged errors"
    );
    drop(server);
    drop(store);
}

#[test]
fn r_3_4_21_an_agent_token_syncs_though_the_server_refuses_it_the_role() {
    // R-3.4.21: allmend-server answers an agent token's role request with a refusal (the route takes
    // user and device tokens only); the round goes on and keeps the role last stored.
    use vault_core::sync::{MemberRole, SyncState};
    let store = Seaweed::start(false);
    let server = Server::start(&store, &format!("e2e-agent-{}", std::process::id()));
    let url = &server.url;
    let (token_a, _, vault_id) = owner_with_vault(&server);
    let a = client(&server, &vault_id, &token_a, "laptop", true);
    a.put("notes/plan.md", "one\n");
    a.sync.sync().unwrap();
    let agent = api(
        Method::POST,
        &format!("{url}/agent-tokens"),
        Some(&token_a),
        &json!({"name": "watcher", "role": "editor", "vault_ids": [vault_id.to_string()]}),
    )["token"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        HttpTransport::new(url, &vault_id, &agent).unwrap().role(),
        Err(TransportError::Forbidden),
        "the role route refuses an agent token"
    );
    let g = client(&server, &vault_id, &agent, "agent", false);
    g.sync.sync().unwrap();
    assert_eq!(g.text("notes/plan.md"), "one\n");
    assert_eq!(g.sync.state().unwrap().role, None);
    // A role stored before (the device's, say) stays as it was, and the agent's edit goes up.
    let fs_impl = NativeFs::new(g.dir.path());
    let mut state = SyncState::load(&fs_impl).unwrap();
    state.role = Some(MemberRole::Editor);
    state.save(&fs_impl).unwrap();
    g.put("notes/plan.md", "one\ntwo\n");
    assert_eq!(g.sync.sync().unwrap().pushed.len(), 1);
    assert_eq!(g.sync.state().unwrap().role, Some(MemberRole::Editor));
    a.sync.sync().unwrap();
    assert_eq!(a.text("notes/plan.md"), "one\ntwo\n");
    assert_eq!(
        server.error_lines(),
        Vec::<String>::new(),
        "allmend-server logged errors"
    );
    drop(server);
    drop(store);
}

#[test]
fn r_3_10_10_a_20_mib_attachment_syncs_unchanged_and_a_larger_one_never_leaves() {
    // R-3.10.10, R-3.1.59 (proposal attachments §5, §Q7(a)): a 20 MiB file added on device A
    // reaches device B byte for byte through a real allmend-server; one over 32 MiB is refused when it
    // is added, so nothing is uploaded.
    use vault_core::session::{MAX_ATTACHMENT_BYTES, Session};
    let store = Seaweed::start(false);
    let server = Server::start(&store, &format!("e2e-att-{}", std::process::id()));
    let (token_a, token_b, vault_id) = owner_with_vault(&server);
    let a = client(&server, &vault_id, &token_a, "laptop", true);
    let b = client(&server, &vault_id, &token_b, "phone", false);
    a.sync.sync().unwrap();
    b.sync.sync().unwrap();

    let mut session = Session::from_vault("a", a.vault.clone());
    // 20 MiB that do not compress: a simple generator, so a byte that changes is found.
    let mut x: u32 = 0x1234_5678;
    let bytes: Vec<u8> = (0..20 * 1024 * 1024)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x.to_le_bytes()[0]
        })
        .collect();
    let added = session
        .attach_to_note(
            &VaultPath::new("Inbox.md").unwrap(),
            "scan.tiff",
            &bytes,
            None,
            &Actor::App,
        )
        .unwrap()
        .0;
    assert_eq!(added.path.as_str(), "attachments/scan.tiff");
    let pushed = a.sync.sync().unwrap();
    assert_eq!(pushed.pushed.len(), 1, "{pushed:?}");
    assert!(
        pushed.too_large.is_empty() && pushed.skipped.is_empty(),
        "{pushed:?}"
    );
    let pulled = b.sync.sync().unwrap();
    assert!(pulled.updated.contains(&added.path), "{pulled:?}");
    let on_b = fs::read(b.dir.path().join("attachments/scan.tiff")).unwrap();
    assert!(on_b == bytes, "the file changed on its way");
    assert!(b.text("Inbox.md").contains("![[attachments/scan.tiff]]"));

    // Over the limit: refused before anything is written, so the next sync pushes nothing.
    let big = vec![7u8; MAX_ATTACHMENT_BYTES + 1];
    let e = session
        .add_attachment(
            &VaultPath::new("Inbox.md").unwrap(),
            "big.bin",
            &big,
            &Actor::App,
        )
        .unwrap_err();
    assert_eq!((e.code, e.field), ("invalid", Some("bytes")));
    assert!(!a.dir.path().join("attachments/big.bin").exists());
    assert_eq!(a.sync.sync().unwrap().pushed, []);
    b.sync.sync().unwrap();
    assert!(!b.dir.path().join("attachments/big.bin").exists());
}
