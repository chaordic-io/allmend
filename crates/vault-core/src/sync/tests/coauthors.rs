// SPDX-License-Identifier: AGPL-3.0-or-later
//! A live co-editing session's writes through sync (R-3.6.177; docs/proposals/app-sync.md
//! §Q16 (a)): the writer's device pushes them with their co-authors and session, the server
//! records both, and every other device's history keeps them. The same against a real
//! `allmend-server` is in `crates/allmend-server/tests/db/cases/agent_attribution.rs`.

use super::attribution::{newest_change, recorded, synced_pair};
use super::*;
use crate::history::{Actor, ChangeFilter, Coauthorship};

fn person(id: &str) -> Actor {
    Actor::User(id.into())
}

fn in_session(id: &str, coauthors: &[&str]) -> Coauthorship {
    Coauthorship::new(
        None,
        coauthors.iter().map(|c| person(c)).collect(),
        Some(id.into()),
    )
    .unwrap()
}

/// `d` writes `text` to `path` as the app, as a live session's write with `credit`.
fn write_live(d: &Device, path: &str, text: &str, credit: &Coauthorship) {
    let current = d.vault.read(&p(path)).unwrap().map(|v| v.hash);
    let out = d
        .vault
        .write_credited(
            &p(path),
            current.as_ref(),
            &NewContent::Text(text.into()),
            &Actor::App,
            credit,
        )
        .unwrap();
    assert!(matches!(out, WriteOutcome::Written(_)), "{out:?}");
}

/// The co-authors and session the server recorded for the newest change of `path`.
fn recorded_credit(server: &MemoryServer, path: &str) -> (Vec<String>, Option<String>) {
    let change = newest_change(server, path);
    (
        change.coauthors.iter().map(ToString::to_string).collect(),
        change.session,
    )
}

/// What `d`'s history recorded for the newest change of `path`.
fn local_credit(d: &Device, path: &str) -> Coauthorship {
    let records = d
        .vault
        .history()
        .list(&ChangeFilter {
            path: Some(p(path)),
            ..ChangeFilter::default()
        })
        .unwrap();
    Coauthorship::of(records.last().unwrap())
}

#[test]
fn r_3_6_177_a_session_s_writes_reach_every_device_with_their_coauthors() {
    let (server, a, b) = synced_pair();
    // Two writes of one session on a.md (sam, then bo too), a plain edit of b.md.
    write_live(&a, "a.md", "one\nsam\n", &in_session("s-1", &["sam"]));
    write_live(&a, "a.md", "one\nsam\nbo\n", &in_session("s-1", &["bo"]));
    a.put("b.md", "two, alone\n");
    a.sync();
    // The person's own pushes; the session's with everyone who typed in it, once each.
    assert_eq!(recorded(&server, "a.md").0, "user:laptop");
    assert_eq!(
        recorded_credit(&server, "a.md"),
        (
            vec!["user:bo".to_owned(), "user:sam".to_owned()],
            Some("s-1".to_owned())
        )
    );
    assert_eq!(recorded_credit(&server, "b.md"), (Vec::new(), None));
    // Never one push mixing a session's writes with others.
    let log = server.log();
    let last_two: Vec<Option<String>> = log[log.len() - 2..]
        .iter()
        .map(|c| c.session.clone())
        .collect();
    assert_eq!(last_two.iter().filter(|s| s.is_some()).count(), 1);
    // The other device's history names them; its plain change names nobody.
    b.sync();
    assert_eq!(local_credit(&b, "a.md"), in_session("s-1", &["bo", "sam"]));
    assert!(local_credit(&b, "b.md").is_empty());
    assert_eq!(
        b.vault.read_bytes(&p("a.md")).unwrap().unwrap(),
        b"one\nsam\nbo\n"
    );
}

#[test]
fn r_3_6_177_a_later_write_of_the_writer_keeps_the_session_s_coauthors() {
    // The writer typed on alone after the session ended, before the device synced: what is
    // pushed still holds the others' typing, so it still names them.
    let (server, a, _) = synced_pair();
    write_live(&a, "a.md", "one\nsam\n", &in_session("s-2", &["sam"]));
    a.put("a.md", "one\nsam\nme\n");
    a.sync();
    assert_eq!(
        recorded_credit(&server, "a.md"),
        (vec!["user:sam".to_owned()], Some("s-2".to_owned()))
    );
}

#[test]
fn r_3_6_177_a_server_refuses_coauthors_no_push_could_state() {
    let server = MemoryServer::new();
    let t = server.connect("user:ana".parse().unwrap(), Some("laptop".parse().unwrap()));
    let refused = |by: &wire::PushedBy| {
        let put = wire::Op::Put {
            path: "x.md".parse().unwrap(),
            hash: wire::BlobHash::of(b"x"),
            base_hash: None,
        };
        t.put_blob(&wire::BlobHash::of(b"x"), b"x").unwrap();
        matches!(
            t.push_by(&[put], "c-1", by),
            Err(TransportError::Server { status: 422, .. })
        )
    };
    let user = |id: &str| -> wire::Actor { format!("user:{id}").parse().unwrap() };
    let s1 = Some("s-1".to_owned());
    for by in [
        // An agent's change with an agent as a co-author (a device's own change may name the
        // held agent it merged since the product owner's answer of 2026-12-25, R-3.9.14), or
        // with co-authors.
        wire::PushedBy {
            actor: Some("agent:claude".parse().unwrap()),
            coauthors: vec!["agent:codex".parse().unwrap()],
            session: None,
        },
        wire::PushedBy {
            actor: Some("agent:claude".parse().unwrap()),
            coauthors: vec![user("sam")],
            session: s1.clone(),
        },
        // Co-authors without their session; a session of another form.
        wire::PushedBy {
            actor: None,
            coauthors: vec![user("sam")],
            session: None,
        },
        wire::PushedBy {
            actor: None,
            coauthors: Vec::new(),
            session: Some("a b".into()),
        },
    ] {
        assert!(refused(&by), "{by:?}");
    }
    assert_eq!(server.log(), Vec::new());
}

#[test]
fn r_3_6_177_a_chain_history_cannot_follow_back_still_states_its_coauthors() {
    // The history before the session's write is gone (a cleared log) and another program
    // changed the file meanwhile: the look back from the push stops short of the base, and
    // the push still states the co-authors and session it found.
    let (server, a, _) = synced_pair();
    a.put("c.md", "one\n");
    a.sync();
    let fs = a.vault.fs();
    fs.write_atomic(&crate::history::log_path(), b"").unwrap();
    fs.write_atomic(&p("c.md"), b"one\nout\n").unwrap();
    write_live(&a, "c.md", "one\nout\nsam\n", &in_session("s-3", &["sam"]));
    // The version the other program wrote is recorded from nothing: no record leads to the base.
    let records = a.vault.history().list(&ChangeFilter::default()).unwrap();
    let outside = records
        .iter()
        .find(|r| r.actor == Actor::External && r.path == p("c.md"))
        .unwrap();
    assert_eq!(outside.before, None);
    a.sync();
    assert_eq!(
        recorded_credit(&server, "c.md"),
        (vec!["user:sam".to_owned()], Some("s-3".to_owned()))
    );
}

#[test]
fn r_3_6_177_a_compacted_session_still_states_its_coauthors_and_session() {
    // Compaction merges a session's two writes into one record (R-3.3.12) with the union of
    // their co-authors and the session they share: the push names them all.
    let (server, a, _) = synced_pair();
    write_live(&a, "n.md", "one\nsam\n", &in_session("s-4", &["sam"]));
    write_live(&a, "n.md", "one\nsam\nbo\n", &in_session("s-4", &["bo"]));
    super::attribution::compact_past_retention(&a);
    let merged = super::attribution::newest_record(&a, "n.md");
    assert_eq!(merged.merged, 2);
    a.sync();
    assert_eq!(
        recorded_credit(&server, "n.md"),
        (
            vec!["user:bo".to_owned(), "user:sam".to_owned()],
            Some("s-4".to_owned())
        )
    );
}

#[test]
fn r_3_6_177_a_coauthor_who_left_the_vault_never_blocks_the_push() {
    // Sam left the vault before this device synced the session's write (assumed 2026-12-23, not
    // confirmed): the server refuses the push naming Sam, so it goes once more without the
    // co-authors, in its session, and the device's other changes follow.
    let (server, a, b) = synced_pair();
    server.set_non_members(vec!["user:sam".parse().unwrap()]);
    write_live(&a, "a.md", "one\nsam\n", &in_session("s-5", &["sam"]));
    a.put("b.md", "two, alone\n");
    let report = a.sync();
    assert_eq!(report.uncredited, vec!["a.md".to_owned()]);
    assert_eq!(
        recorded_credit(&server, "a.md"),
        (Vec::new(), Some("s-5".to_owned()))
    );
    assert_eq!(recorded_credit(&server, "b.md"), (Vec::new(), None));
    b.sync();
    assert_eq!(
        b.vault.read_bytes(&p("b.md")).unwrap().unwrap(),
        b"two, alone\n"
    );
    // Nothing waits: the next round pushes nothing and leaves nothing out.
    let again = a.sync();
    assert!(
        again.pushed.is_empty() && again.uncredited.is_empty(),
        "{again:?}"
    );
}

#[test]
fn r_3_6_177_a_coauthor_who_left_is_left_out_and_the_others_keep_their_credit() {
    // Sam left the vault, Bo is still a member (assumed 2026-12-23, not confirmed): the push
    // refused because of Sam goes once more naming only the members the server lists, so Bo
    // keeps the credit and the file is not reported as pushed without its co-authors.
    let (server, a, _) = synced_pair();
    server.set_non_members(vec!["user:sam".parse().unwrap()]);
    server.set_member_people(Some(vec![
        "user:bo".parse().unwrap(),
        "user:ana".parse().unwrap(),
    ]));
    write_live(
        &a,
        "a.md",
        "one\nsam\nbo\n",
        &in_session("s-6", &["bo", "sam"]),
    );
    let report = a.sync();
    assert!(report.uncredited.is_empty(), "{report:?}");
    assert_eq!(
        recorded_credit(&server, "a.md"),
        (vec!["user:bo".to_owned()], Some("s-6".to_owned()))
    );
}

#[test]
fn r_3_6_177_when_the_members_left_are_still_refused_the_push_goes_without_coauthors() {
    // The server's member list is out of step with its refusal (Bo is listed, yet refused): the
    // push still goes, without the co-authors, and the file is reported (assumed 2026-12-23,
    // not confirmed).
    let (server, a, _) = synced_pair();
    server.set_non_members(vec![
        "user:sam".parse().unwrap(),
        "user:bo".parse().unwrap(),
    ]);
    server.set_member_people(Some(vec!["user:bo".parse().unwrap()]));
    write_live(
        &a,
        "a.md",
        "one\nsam\nbo\n",
        &in_session("s-7", &["bo", "sam"]),
    );
    let report = a.sync();
    assert_eq!(report.uncredited, vec!["a.md".to_owned()]);
    assert_eq!(
        recorded_credit(&server, "a.md"),
        (Vec::new(), Some("s-7".to_owned()))
    );
}

#[test]
fn r_3_9_14_a_merge_s_agent_keeps_its_credit_when_a_person_who_left_is_left_out() {
    // A push naming a merge's agent beside a person who has left the vault (R-3.4.36, R-3.6.177;
    // assumed 2026-12-23, not confirmed): the push once more names the agent and the members
    // still listed, as an agent is no member.
    let (server, a, _) = synced_pair();
    server.set_non_members(vec!["user:sam".parse().unwrap()]);
    server.set_member_people(Some(vec!["user:ana".parse().unwrap()]));
    let content = b"merged\n";
    let hash = wire::BlobHash::of(content);
    a.transport.put_blob(&hash, content).unwrap();
    let ops = [wire::Op::Put {
        path: "m.md".parse().unwrap(),
        hash,
        base_hash: None,
    }];
    let by = wire::PushedBy {
        actor: None,
        coauthors: vec!["agent:claude".parse().unwrap(), "user:sam".parse().unwrap()],
        session: Some("s-8".into()),
    };
    let mut uncredited = Vec::new();
    let pushed = block_on(a.client.push_credited(&ops, "c-8", &by, &mut uncredited));
    assert!(
        matches!(pushed, Ok(PushOutcome::Committed(_))),
        "{pushed:?}"
    );
    assert!(uncredited.is_empty(), "{uncredited:?}");
    assert_eq!(
        recorded_credit(&server, "m.md"),
        (vec!["agent:claude".to_owned()], Some("s-8".to_owned()))
    );
}
