// SPDX-License-Identifier: AGPL-3.0-or-later
//! The device's member cache (R-3.1.82): a round of a vault with a remote replaces
//! `.allmend/local/sync/members.json` from the server's list once it is a minute old, so a vault
//! on a sync server lists its members in Settings and as assignees (task app-sync/18).

use super::*;
use crate::session::Session;
use crate::sync::client::MEMBERS_REFRESH;
use crate::vault::members::{MEMBERS_CACHE_PATH, read_members};

/// The clock every test device reads (`env`).
const NOW: &str = "2026-11-25T10:00:00Z";

/// The server's member list; with no member, a server that doesn't list them.
fn listed(members: &[(&str, Option<MemberRole>)]) -> Option<Vec<ListedMember>> {
    let list = members
        .iter()
        .map(|(handle, role)| ListedMember {
            handle: (*handle).to_owned(),
            role: *role,
        })
        .collect::<Vec<_>>();
    (!list.is_empty()).then_some(list)
}

/// A first device of a vault on `server` that has a remote, as a linked folder has.
fn linked(server: &MemoryServer) -> Device {
    let d = device(server, "laptop", true);
    Remote {
        server: "https://sync.example".into(),
        vault_id: "0123456789abcdef0123456789abcdef".into(),
    }
    .save(d.fs.as_ref())
    .unwrap();
    d
}

fn cache(d: &Device) -> Option<String> {
    d.fs.read(&p(MEMBERS_CACHE_PATH))
        .unwrap()
        .map(|b| String::from_utf8(b).unwrap())
}

fn cached_handles(d: &Device) -> Vec<String> {
    read_members(cache(d).as_deref())
        .members
        .into_iter()
        .map(|m| m.handle)
        .collect()
}

/// Puts a cache replaced at `as_of` in place.
fn cached_at(d: &Device, as_of: Timestamp) {
    let text = crate::vault::members::MembersFile::from_server([], &as_of.to_string()).to_text();
    d.fs.write_atomic(&p(MEMBERS_CACHE_PATH), text.as_bytes())
        .unwrap();
}

#[test]
fn r_3_1_82_a_round_writes_the_member_cache_from_the_server() {
    // Regression (task app-sync/18): nothing wrote the cache, so a vault on a sync server
    // listed no members and Settings said they come "at the next sync" after every sync.
    let server = MemoryServer::new();
    server.set_members(listed(&[
        ("sam", Some(MemberRole::Editor)),
        ("ana", Some(MemberRole::Owner)),
    ]));
    let d = linked(&server);
    d.sync();
    assert_eq!(
        cache(&d).unwrap(),
        format!(
            "{{\n  \"version\": 1,\n  \"members\": [\n    {{\"handle\": \"ana\", \"kind\": \"person\", \"role\": \"owner\"}},\n    {{\"handle\": \"sam\", \"kind\": \"person\", \"role\": \"editor\"}}\n  ],\n  \"as_of\": \"{NOW}\"\n}}\n"
        )
    );
    assert_eq!(server.members_asked(), 1);
    // The session reads it: the members are the vault's people, as of the round.
    let session = Session::from_vault("v1", d.vault.clone());
    let people = session.people().unwrap();
    assert!(
        people
            .iter()
            .any(|p| p.handle == "ana" && p.role.as_deref() == Some("owner"))
    );
    assert_eq!(
        session.people_file().unwrap().members_as_of.as_deref(),
        Some(NOW)
    );
}

#[test]
fn r_3_1_82_a_busy_vault_asks_for_the_members_once_a_minute() {
    let server = MemoryServer::new();
    server.set_members(listed(&[("ana", Some(MemberRole::Owner))]));
    let d = linked(&server);
    d.sync();
    // Rounds within the minute leave the cache as it is.
    d.put("Inbox.md", "# Inbox\n- [ ] one\n");
    d.sync();
    d.sync();
    assert_eq!(server.members_asked(), 1);
    // A minute old: a member who joined meanwhile is listed after the next round.
    let now: Timestamp = NOW.parse().unwrap();
    cached_at(&d, now - MEMBERS_REFRESH);
    server.set_members(listed(&[
        ("ana", Some(MemberRole::Owner)),
        ("lee", Some(MemberRole::Editor)),
    ]));
    d.sync();
    assert_eq!(server.members_asked(), 2);
    assert_eq!(cached_handles(&d), ["ana", "lee"]);
    // One from the future (another device's clock, a clock set back) is asked again too.
    cached_at(&d, now + MEMBERS_REFRESH);
    server.set_members(listed(&[("ana", Some(MemberRole::Owner))]));
    d.sync();
    assert_eq!(server.members_asked(), 3);
    assert_eq!(cached_handles(&d), ["ana"]);
}

#[test]
fn r_3_1_82_no_cache_without_a_remote_or_a_list() {
    // A vault without a remote (a link whose first round has not got through) writes no cache.
    let server = MemoryServer::new();
    server.set_members(listed(&[("ana", Some(MemberRole::Owner))]));
    let local = device(&server, "laptop", true);
    local.sync();
    assert_eq!(cache(&local), None);
    assert_eq!(server.members_asked(), 0);
    // A server that doesn't list them (an agent token's refusal, a transport that can't ask)
    // leaves the cache as it is, and the round goes on.
    let quiet = MemoryServer::new();
    let d = linked(&quiet);
    let report = d.client.sync().unwrap();
    assert_eq!(report.rev, quiet.snapshot().0);
    assert_eq!(cache(&d), None);
}

#[test]
fn r_3_1_82_a_cache_that_cannot_be_read_is_replaced() {
    // A damaged cache counts as missing: the round asks the server and writes it anew.
    let server = MemoryServer::new();
    server.set_members(listed(&[("ana", Some(MemberRole::Owner))]));
    let d = linked(&server);
    let mut asked = 0;
    for damaged in [
        "{not json",
        "{\n  \"version\": 1,\n  \"members\": []\n}\n",
        "{\n  \"version\": 1,\n  \"members\": [],\n  \"as_of\": \"yesterday\"\n}\n",
    ] {
        d.fs.write_atomic(&p(MEMBERS_CACHE_PATH), damaged.as_bytes())
            .unwrap();
        d.sync();
        asked += 1;
        assert_eq!(server.members_asked(), asked, "{damaged}");
        assert_eq!(cached_handles(&d), ["ana"], "{damaged}");
    }
}
