// SPDX-License-Identifier: AGPL-3.0-or-later
//! The first sync of a folder that has files with a server vault that has files (R-3.4.34;
//! docs/proposals/app-sync.md §3.2a row 7, decision 2026-12-19-app-sync-sign-in-shared-with-the-
//! cli-…): linked when no file differs, refused with the files that do, nothing written then;
//! disconnecting keeps every file (§3.2); a round is one trace (R-3.4.28); the waiting count.

use std::sync::atomic::Ordering;

use super::*;
use crate::vault::members::REMOTE_PATH;

/// A device whose folder holds `files` (beside the config every clone starts with) and has never
/// synced.
fn folder_with(server: &MemoryServer, name: &str, files: &[(&str, &str)]) -> Device {
    let d = device(server, name, false);
    for (path, text) in files {
        d.put(path, text);
    }
    d
}

fn server_text(server: &MemoryServer, d: &Device, path: &str) -> Option<String> {
    let (_, files) = server.snapshot();
    let hash = files.get(&wire::VaultPath::from_portable(&p(path)))?;
    let bytes = d.transport.get_blob(&hash).unwrap();
    Some(String::from_utf8(bytes).unwrap())
}

#[test]
fn r_3_4_34_a_folder_links_when_no_file_differs() {
    // §3.2a row 7: equal files become synced with that content as their base, the files on one
    // side only go to the other, and no conflict callout is written anywhere.
    let server = MemoryServer::new();
    let a = device(&server, "laptop", true);
    a.put("Shared.md", "# Shared\n- [ ] the same task\n");
    a.put("Only there.md", "server only\n");
    a.sync();
    let agents = a.text("AGENTS.md").unwrap();
    let b = folder_with(
        &server,
        "backup",
        &[
            ("Shared.md", "# Shared\n- [ ] the same task\n"),
            ("AGENTS.md", &agents),
            ("Only here.md", "local only\n"),
        ],
    );
    let report = b.client.link().unwrap();
    assert_eq!(b.text("Only there.md").as_deref(), Some("server only\n"));
    assert_eq!(
        b.text("Shared.md").as_deref(),
        Some("# Shared\n- [ ] the same task\n")
    );
    assert_eq!(
        server_text(&server, &b, "Only here.md").as_deref(),
        Some("local only\n")
    );
    assert_eq!(report.merged, Vec::new());
    assert_eq!(report.pushed.len(), 1);
    // The bases are the server's files, each content kept for later merges.
    let state = b.client.state().unwrap();
    assert_eq!(state.bases, server.snapshot().1);
    for (_, hash) in state.bases.iter() {
        assert!(b.fs.read(&base_blob_path(hash)).unwrap().is_some());
    }
    a.sync();
    assert_eq!(a.synced_files(), b.synced_files());
    for (path, bytes) in b.synced_files() {
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains("[!conflict]"), "{path}: {text}");
    }
    assert_eq!(b.client.status(), SyncStatus::Synced { rev: report.rev });
}

#[test]
fn r_3_4_34_a_file_that_differs_refuses_the_link_and_writes_nothing() {
    // §3.2a row 7: with no common version, merging would keep both texts twice (R-3.4.10); the
    // files that differ are listed and neither side changes.
    let server = MemoryServer::new();
    let a = device(&server, "laptop", true);
    a.put("Shared.md", "# Shared\n- [ ] on the server\n");
    a.put("Notes/Plan.md", "server plan\n");
    a.sync();
    let before = server.snapshot();
    let b = folder_with(
        &server,
        "copy",
        &[
            ("Shared.md", "# Shared\n- [ ] changed here\n"),
            ("Notes/Plan.md", "local plan\n"),
            ("Only here.md", "local only\n"),
        ],
    );
    let files = b.synced_files();
    let refused = b.client.link().unwrap_err();
    assert_eq!(
        refused,
        LinkError::Differ(vec!["Notes/Plan.md".into(), "Shared.md".into()])
    );
    assert!(refused.to_string().contains("Notes/Plan.md, Shared.md"));
    assert_eq!(b.synced_files(), files);
    assert_eq!(server.snapshot(), before);
    assert_eq!(b.fs.read(&p(STATE_PATH)).unwrap(), None);
    assert_eq!(b.client.status(), SyncStatus::Idle);
}

#[test]
fn r_3_4_34_a_server_that_cannot_be_reached_links_nothing() {
    // The check needs the server's files: offline, nothing is linked or written.
    let server = MemoryServer::new();
    let a = device(&server, "laptop", true);
    a.sync();
    let b = folder_with(&server, "copy", &[("Mine.md", "mine\n")]);
    b.transport.set_online(false);
    assert!(matches!(
        b.client.link(),
        Err(LinkError::Unchecked(SyncError::Transport(
            TransportError::Offline(_)
        )))
    ));
    assert_eq!(b.fs.read(&p(STATE_PATH)).unwrap(), None);
}

#[test]
fn r_3_4_34_an_upload_and_an_open_are_links_with_one_side_empty() {
    // §3.2 entries 1 and 2: a new server vault takes every file; an empty folder (only the
    // config) gets every file of the server vault.
    let server = MemoryServer::new();
    let a = device(&server, "laptop", true);
    a.put("Plan.md", "plan\n");
    a.client.link().unwrap();
    assert_eq!(server.snapshot().1.len(), a.synced_files().len());
    let b = device(&server, "phone", false);
    b.client.link().unwrap();
    assert_eq!(b.synced_files(), a.synced_files());
}

/// A client of `vault` on `server`, as the device `laptop`.
fn laptop_on(vault: &Vault, server: &MemoryServer) -> SyncClient {
    let transport = server.connect(
        "user:laptop".parse().unwrap(),
        Some("laptop".parse().unwrap()),
    );
    SyncClient::new(
        vault.clone(),
        Arc::new(transport),
        SyncOptions::new("laptop".parse().unwrap(), "laptop's device"),
    )
}

#[test]
fn r_3_4_34_a_stale_sync_state_is_dropped_before_linking() {
    // A folder that synced with another server vault once: its old bases would turn the files
    // it no longer has on that server into deletes here. Linking starts from the new server.
    let old = MemoryServer::new();
    let first = device(&old, "laptop", true);
    first.put("Old only.md", "old\n");
    first.sync();
    let server = MemoryServer::new();
    let a = device(&server, "desk", true);
    a.put("Old only.md", "another text\n");
    a.sync();
    // The same folder, now linked to the other server vault.
    let client = laptop_on(&first.vault, &server);
    // A file differs: refused, and the old state is still there, untouched.
    assert_eq!(
        client.link().unwrap_err(),
        LinkError::Differ(vec!["Old only.md".into()])
    );
    assert!(first.fs.read(&p(STATE_PATH)).unwrap().is_some());
    // Against a server vault holding exactly the folder's files it links, and pushes no delete.
    let empty = MemoryServer::new();
    let client = laptop_on(&first.vault, &empty);
    client.link().unwrap();
    assert_eq!(empty.snapshot().1, old.snapshot().1);
    assert_eq!(client.state().unwrap().bases, empty.snapshot().1);
}

#[test]
fn r_3_4_34_disconnecting_keeps_every_file() {
    // §3.2: the remote and the sync state go, every file stays, and the server is untouched.
    let (server, a, _b) = pair();
    a.put("Kept.md", "kept\n");
    a.sync();
    let remote = Remote {
        server: "https://sync.example.org".into(),
        vault_id: "v1".into(),
    };
    remote.save(a.fs.as_ref()).unwrap();
    assert_eq!(Remote::load(a.fs.as_ref()).unwrap(), Some(remote));
    let files = a.synced_files();
    let bases = a.client.state().unwrap().bases;
    let before = server.snapshot();
    disconnect(a.fs.as_ref()).unwrap();
    assert_eq!(Remote::load(a.fs.as_ref()).unwrap(), None);
    assert_eq!(a.fs.read(&p(STATE_PATH)).unwrap(), None);
    for (_, hash) in bases.iter() {
        assert_eq!(a.fs.read(&base_blob_path(hash)).unwrap(), None);
    }
    assert_eq!(a.synced_files(), files);
    assert_eq!(server.snapshot(), before);
    // Twice is no failure.
    disconnect(a.fs.as_ref()).unwrap();
}

#[test]
fn r_3_3_62_the_remote_file_is_the_cli_s() {
    // R-3.3.62: `{"server", "vault_id"}`, as `allmend remote add` writes it; a file that is not
    // a remote is reported, never taken as none.
    let fs = MemoryFs::new();
    fs.write_atomic(
        &p(REMOTE_PATH),
        br#"{"server": "https://s.example", "vault_id": "abc"}"#,
    )
    .unwrap();
    assert_eq!(
        Remote::load(&fs).unwrap(),
        Some(Remote {
            server: "https://s.example".into(),
            vault_id: "abc".into()
        })
    );
    fs.write_atomic(&p(REMOTE_PATH), b"not json").unwrap();
    assert!(matches!(Remote::load(&fs), Err(RemoteError::Corrupt(_))));
}

proptest::proptest! {
    /// R-3.3.62: a remote reads back as it was written.
    #[test]
    fn r_3_3_62_a_remote_round_trips(server in "\\PC{0,40}", vault_id in "\\PC{0,40}") {
        let fs = MemoryFs::new();
        let remote = Remote { server, vault_id };
        remote.save(&fs).unwrap();
        proptest::prop_assert_eq!(Remote::load(&fs).unwrap(), Some(remote));
    }
}

#[test]
fn r_3_4_22_the_waiting_count_needs_no_server() {
    // The status of a signed-out vault still says how many edits wait (§3.4).
    let (_server, a, _b) = pair();
    assert_eq!(waiting_changes(&a.vault).unwrap(), 0);
    a.put("One.md", "1\n");
    a.put("Two.md", "2\n");
    a.remove("Inbox.md");
    assert_eq!(waiting_changes(&a.vault).unwrap(), 3);
    assert_eq!(a.client.waiting().unwrap(), 3);
}

#[test]
fn r_3_4_28_each_round_starts_one_trace() {
    // R-3.4.28: the transport hears of every round (and link) once, at its start, through the
    // async form the round runs on.
    let server = MemoryServer::new();
    let a = device(&server, "laptop", true);
    let hooked = Hooked::new(a.transport.clone());
    let client = SyncClient::new(
        a.vault.clone(),
        hooked.clone(),
        SyncOptions::new("laptop".parse().unwrap(), "laptop's device"),
    );
    client.sync().unwrap();
    client.sync().unwrap();
    assert_eq!(hooked.rounds.load(Ordering::SeqCst), 2);
    assert_eq!(client.try_sync().unwrap().map(|r| r.pushed.len()), Some(0));
    client.link().unwrap();
    assert_eq!(hooked.rounds.load(Ordering::SeqCst), 4);
}
