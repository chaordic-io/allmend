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

/// A server vault with `Shared.md`, and a folder that never synced with the same `Shared.md`
/// and a file of its own, `Mine.md`: one that links.
fn linkable() -> (MemoryServer, Device) {
    let server = MemoryServer::new();
    let a = device(&server, "laptop", true);
    a.put("Shared.md", "same\n");
    a.sync();
    let b = folder_with(
        &server,
        "copy",
        &[("Shared.md", "same\n"), ("Mine.md", "mine\n")],
    );
    (server, b)
}

#[test]
fn r_3_4_34_a_sync_state_that_cannot_be_read_does_not_stop_the_link() {
    // The folder's old state is dropped by the link, readable or not: the check does not read
    // it, so a truncated or newer `state.json` never keeps the folder from linking.
    let (server, b) = linkable();
    b.fs.write_atomic(&p(STATE_PATH), b"{\"format\": 1, \"rev\"")
        .unwrap();
    assert!(b.client.state().is_err());
    b.client.link().unwrap();
    let state = b.client.state().unwrap();
    assert_eq!(state.bases, server.snapshot().1);
    assert!(!state.linking);
    assert_eq!(
        server_text(&server, &b, "Mine.md").as_deref(),
        Some("mine\n")
    );
}

#[test]
fn r_3_4_34_an_old_server_s_clashes_play_no_part_in_the_check() {
    // A path the old server had as a file (`Notes`, skipped there for a clash) says nothing
    // about the new server: `Notes/Plan.md` differs, and the link is refused for it.
    let server = MemoryServer::new();
    let a = device(&server, "laptop", true);
    a.put("Notes/Plan.md", "server plan\n");
    a.sync();
    let b = folder_with(&server, "copy", &[("Notes/Plan.md", "local plan\n")]);
    let old = SyncState {
        format: 1,
        clashed: [(
            wire::VaultPath::from_portable(&p("Notes")),
            Some(wire::BlobHash::of(b"a file there\n")),
        )]
        .into_iter()
        .collect(),
        ..SyncState::default()
    };
    old.save(b.fs.as_ref()).unwrap();
    assert_eq!(
        b.client.link().unwrap_err(),
        LinkError::Differ(vec!["Notes/Plan.md".into()])
    );
    assert_eq!(b.text("Notes/Plan.md").as_deref(), Some("local plan\n"));
    assert_eq!(SyncState::load(b.fs.as_ref()).unwrap(), old);
}

/// `b`'s client over a hooked transport that goes offline just after the link's check (the
/// manifest), before its round reaches the server.
fn offline_after_the_check(b: &Device) -> (Arc<Hooked>, SyncClient) {
    let (t, client) = hooked(b);
    let inner = b.transport.clone();
    *t.after_manifest.lock().unwrap() = Some(Box::new(move || inner.set_online(false)));
    (t, client)
}

#[test]
fn r_3_4_34_a_link_whose_round_failed_never_merges_against_an_empty_base() {
    // The check passed, then the round failed before reaching the server: the link says so,
    // and stays unfinished. A file that came to differ meanwhile (edited here while offline,
    // and changed on the server) is refused by the next round, nothing written, instead of
    // being merged against an empty base, which would keep both texts twice (R-3.4.10).
    let server = MemoryServer::new();
    let a = device(&server, "laptop", true);
    a.put("Shared.md", "# Shared\n- [ ] the same task\n");
    a.sync();
    let b = folder_with(
        &server,
        "copy",
        &[("Shared.md", "# Shared\n- [ ] the same task\n")],
    );
    let (_t, client) = offline_after_the_check(&b);
    let failed = client.link().unwrap_err();
    assert!(
        matches!(
            &failed,
            LinkError::Round {
                error: SyncError::Transport(TransportError::Offline(_)),
                reached: false,
            }
        ),
        "{failed:?}"
    );
    let state = client.state().unwrap();
    assert!(state.linking);
    assert_eq!(state.bases, wire::Manifest::new());
    // Meanwhile: an edit here, another on the server.
    b.put("Shared.md", "# Shared\n- [ ] edited here\n");
    a.put("Shared.md", "# Shared\n- [ ] edited there\n");
    a.sync();
    let before = server.snapshot();
    b.transport.set_online(true);
    assert_eq!(
        client.sync(),
        Err(SyncError::Differ(vec!["Shared.md".into()]))
    );
    assert_eq!(
        b.text("Shared.md").as_deref(),
        Some("# Shared\n- [ ] edited here\n")
    );
    assert_eq!(server.snapshot(), before);
    assert!(client.state().unwrap().linking);
}

#[test]
fn r_3_4_34_a_link_whose_round_reached_the_server_is_finished_by_the_next_round() {
    // The pull got the server's files, then the push failed: the link says it reached the
    // server (so `remote.json` is written), and the next round pushes the rest and ends the
    // link's check.
    let (server, b) = linkable();
    let (t, client) = hooked(&b);
    t.offline_once.store(true, Ordering::SeqCst);
    let failed = client.link().unwrap_err();
    assert!(
        matches!(&failed, LinkError::Round { reached: true, .. }),
        "{failed:?}"
    );
    assert!(client.state().unwrap().linking);
    client.sync().unwrap();
    let state = client.state().unwrap();
    assert!(!state.linking);
    assert_eq!(state.bases, server.snapshot().1);
    assert_eq!(
        server_text(&server, &b, "Mine.md").as_deref(),
        Some("mine\n")
    );
}

#[test]
fn r_3_4_34_a_file_that_comes_to_differ_during_the_link_is_refused_by_its_round() {
    // Another device pushes between the link's check and its round's pull: the round repeats
    // the check and refuses, with no vault file written on either side.
    let server = MemoryServer::new();
    let a = device(&server, "laptop", true);
    a.put("Shared.md", "same\n");
    a.sync();
    let b = folder_with(&server, "copy", &[("Shared.md", "same\n")]);
    let (t, client) = hooked(&b);
    let other = a.client.clone();
    let fs = a.fs.clone();
    let srv = server.clone();
    // The server as the other device left it, before the link's round.
    let pushed = Arc::new(std::sync::Mutex::new(None));
    let seen = pushed.clone();
    *t.after_manifest.lock().unwrap() = Some(Box::new(move || {
        fs.write_atomic(&p("Shared.md"), b"changed there\n")
            .unwrap();
        other.sync().unwrap();
        *seen.lock().unwrap() = Some(srv.snapshot());
    }));
    let files = b.synced_files();
    let before_link = server.snapshot();
    assert_eq!(
        client.link().unwrap_err(),
        LinkError::Differ(vec!["Shared.md".into()])
    );
    let pushed = pushed
        .lock()
        .unwrap()
        .take()
        .expect("the other device pushed");
    assert_ne!(pushed, before_link, "the other device pushed");
    assert_eq!(b.synced_files(), files);
    assert_eq!(
        server.snapshot(),
        pushed,
        "the refused round pushed nothing"
    );
}

#[test]
fn r_3_4_34_a_file_that_comes_to_differ_after_the_link_s_pull_is_the_round_s_error() {
    // The round's pull got the server's files, then another device creates the folder's own
    // `Mine.md` with other content before the push: the push conflicts, the next pull refuses
    // `Mine.md`. The folder is linked (its bases are the server's), so this is the round's
    // error, not a refused link.
    let (server, b) = linkable();
    let a = device(&server, "phone", false);
    a.sync();
    let (t, client) = hooked(&b);
    let other = a.client.clone();
    let fs = a.fs.clone();
    *t.before_push.lock().unwrap() = Some(Box::new(move || {
        fs.write_atomic(&p("Mine.md"), b"theirs\n").unwrap();
        other.sync().unwrap();
    }));
    let failed = client.link().unwrap_err();
    assert_eq!(
        failed,
        LinkError::Round {
            error: SyncError::Differ(vec!["Mine.md".into()]),
            reached: true,
        }
    );
    assert_eq!(b.text("Mine.md").as_deref(), Some("mine\n"));
    assert_eq!(
        server_text(&server, &b, "Mine.md").as_deref(),
        Some("theirs\n")
    );
    let state = client.state().unwrap();
    assert!(state.linking);
    assert!(!state.bases.is_empty());
}

#[test]
fn r_3_4_34_a_viewer_s_link_ends_with_its_pull_so_later_pulls_still_come_through() {
    // R-3.4.34, R-2.2 (review open#1): a viewer links a folder with a file of its own. The
    // pull brings the server's files, the push is refused (read-only), so no round of the link
    // can ever finish: the link ends with that pull. When an editor then creates the folder's
    // `Mine.md` with other content, the viewer's next pull still brings every other change
    // instead of refusing all of them with `Differ(["Mine.md"])`, and keeps the viewer's text.
    let (server, b) = linkable();
    b.transport.set_role(Some(MemberRole::Viewer));
    assert_eq!(
        b.client.link().unwrap_err(),
        LinkError::Round {
            error: SyncError::ReadOnly,
            reached: true,
        }
    );
    let state = b.client.state().unwrap();
    assert!(!state.linking);
    assert_eq!(state.bases, server.snapshot().1);
    let a = device(&server, "phone", false);
    a.sync();
    a.put("Mine.md", "theirs\n");
    a.put("Shared.md", "changed there\n");
    a.sync();
    assert_eq!(b.client.sync(), Err(SyncError::ReadOnly));
    assert_eq!(b.text("Shared.md").as_deref(), Some("changed there\n"));
    assert!(b.text("Mine.md").unwrap().contains("mine\n"));
    assert!(!b.client.state().unwrap().linking);
}

#[test]
fn r_3_8_21_a_link_past_the_storage_quota_keeps_its_check_on() {
    // Decision 2026-12-25 (a storage quota refusal in a sync round is the server's refusal),
    // R-3.6.169: unlike a read-only refusal, which ends the link with its pull (above), a
    // refusal past the vault owner's storage quota leaves the link's check on, the role kept:
    // the round can finish once there is space, and until then a file that comes to differ is
    // refused, never merged against an empty base.
    let (server, b) = linkable();
    b.transport.set_role(Some(MemberRole::Editor));
    let (t, client) = hooked(&b);
    *t.refuse_blobs.lock().unwrap() = Some(TransportError::Server {
        status: 403,
        code: QUOTA_EXCEEDED.into(),
    });
    assert_eq!(
        client.link().unwrap_err(),
        LinkError::Round {
            error: SyncError::Quota,
            reached: true,
        }
    );
    let state = client.state().unwrap();
    assert!(state.linking);
    assert_eq!(state.role, Some(MemberRole::Editor));
    assert_eq!(server_text(&server, &b, "Mine.md"), None);
    // Space again: the next round pushes the folder's file and ends the link's check.
    *t.refuse_blobs.lock().unwrap() = None;
    client.sync().unwrap();
    assert!(!client.state().unwrap().linking);
    assert_eq!(
        server_text(&server, &b, "Mine.md").as_deref(),
        Some("mine\n")
    );
}

#[test]
fn r_3_4_22_a_kept_waiting_count_reads_only_what_changed() {
    // The count follows every local change while signed out: an unchanged file is not read and
    // hashed again (R-3.4.22), only the state is.
    let (_server, a, _b) = pair();
    a.put("Big.md", "lots of text\n");
    a.sync();
    let (fs, vault, _client) = on_stamped_storage(&a, Arc::new(a.transport.clone()));
    let count = WaitingCount::new(vault.clone());
    let before = fs.read_count();
    assert_eq!(count.count().unwrap(), 0);
    let first = fs.read_count() - before;
    assert!(first > 2, "the first count reads every file");
    let before = fs.read_count();
    assert_eq!(count.count().unwrap(), 0);
    assert_eq!(fs.read_count() - before, 1, "only the state is read");
    let hash = ContentHash::of(b"lots of text\n");
    vault
        .write(
            &p("Big.md"),
            Some(&hash),
            &NewContent::Text("changed\n".into()),
            &Actor::Cli,
        )
        .unwrap();
    let before = fs.read_count();
    assert_eq!(count.count().unwrap(), 1);
    assert_eq!(
        fs.read_count() - before,
        2,
        "the state and the changed file"
    );
}
