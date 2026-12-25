// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local agents on a synced vault (R-3.9.14; docs/proposals/app-sync.md §3.17, §Q22 (a)): a
//! device pushes an agent's own work as that agent, which the server records with the device
//! that vouched for it; everything else stays the device's person's. The same against a real
//! `allmend-server` is in `crates/allmend-server/tests/db/cases/agent_attribution.rs`.

use super::*;
use crate::history::Actor;

pub(super) fn claude() -> Actor {
    Actor::Agent("claude".into())
}

/// Writes `text` to `path` in `d`'s vault as `actor` (`None`: removes it).
pub(super) fn write_as(d: &Device, path: &str, text: Option<&str>, actor: &Actor) {
    let current = d.vault.read(&p(path)).unwrap().map(|v| v.hash);
    let content = text.map_or(NewContent::Delete, |t| NewContent::Text(t.into()));
    let out = d
        .vault
        .write(&p(path), current.as_ref(), &content, actor)
        .unwrap();
    assert!(matches!(out, WriteOutcome::Written(_)), "{out:?}");
}

/// The newest change on the server that touched `path`.
pub(super) fn newest_change(server: &MemoryServer, path: &str) -> wire::Change {
    server
        .log()
        .into_iter()
        .rev()
        .find(|c| {
            c.ops.iter().any(|op| match op {
                wire::Op::Put { path: q, .. } | wire::Op::Delete { path: q, .. } => {
                    q.as_str() == path
                }
                wire::Op::Rename { from, to, .. } => from.as_str() == path || to.as_str() == path,
            })
        })
        .unwrap()
}

/// The actor and device the server recorded for the newest change that touched `path`.
pub(super) fn recorded(server: &MemoryServer, path: &str) -> (String, Option<String>) {
    let change = newest_change(server, path);
    (
        change.actor.to_string(),
        change.device.map(|d| d.to_string()),
    )
}

/// Two devices synced with `a.md` and `b.md` on both.
pub(super) fn synced_pair() -> (MemoryServer, Device, Device) {
    let (server, a, b) = pair();
    a.put("a.md", "one\n");
    a.put("b.md", "two\n");
    a.sync();
    b.sync();
    (server, a, b)
}

#[test]
fn r_3_9_14_an_agent_s_own_work_is_pushed_as_the_agent_and_the_rest_as_the_person() {
    let (server, a, b) = synced_pair();
    write_as(&a, "a.md", Some("one, by the agent\n"), &claude());
    write_as(&a, "new.md", Some("new, by the agent\n"), &claude());
    a.put("b.md", "two, by the person\n");
    a.sync();
    let laptop = Some("laptop".to_owned());
    assert_eq!(
        recorded(&server, "a.md"),
        ("agent:claude".into(), laptop.clone())
    );
    assert_eq!(
        recorded(&server, "new.md"),
        ("agent:claude".into(), laptop.clone())
    );
    assert_eq!(recorded(&server, "b.md"), ("user:laptop".into(), laptop));
    // One push per actor, never one change mixing them.
    let log = server.log();
    let last_two: Vec<String> = log[log.len() - 2..]
        .iter()
        .map(|c| c.actor.to_string())
        .collect();
    assert_eq!(last_two, ["agent:claude", "user:laptop"]);
    // Every other device records and shows the agent's work as the agent's.
    b.sync();
    assert_eq!(b.text("a.md").as_deref(), Some("one, by the agent\n"));
    let on_b = b
        .vault
        .history()
        .list(&ChangeFilter {
            path: Some(p("new.md")),
            ..ChangeFilter::default()
        })
        .unwrap();
    assert_eq!(on_b.last().unwrap().actor, claude());
}

/// R-3.9.14: a round that lists an agent's file between the write's swap and its history
/// record still pushes it as the agent's: the record is read under the write lock, which the
/// write holds until its record is in (another process's write here; seen 2026-12-23 in the
/// desktop journey under load).
#[test]
fn r_3_9_14_an_agent_s_write_caught_before_its_record_is_still_the_agent_s() {
    let (server, a, _b) = synced_pair();
    let (swapped, heard) = std::sync::mpsc::channel();
    let other = Arc::new(crate::vault::TestFs {
        inner: a.fs.clone(),
        ..Default::default()
    });
    *other.pause_after_swap.lock().unwrap() =
        Some((p("race.md"), swapped, std::time::Duration::from_millis(300)));
    let agent = Vault::open(other, env(99)).unwrap();
    let writing = std::thread::spawn(move || {
        let out = agent
            .write(
                &p("race.md"),
                None,
                &NewContent::Text("by claude\n".into()),
                &claude(),
            )
            .unwrap();
        assert!(matches!(out, WriteOutcome::Written(_)), "{out:?}");
    });
    heard.recv().unwrap();
    a.sync();
    writing.join().unwrap();
    assert_eq!(
        recorded(&server, "race.md"),
        ("agent:claude".into(), Some("laptop".to_owned()))
    );
}

#[test]
fn r_3_9_14_a_file_a_person_also_changed_is_the_person_s() {
    // The agent wrote, then the person: the push carries both, so it is the person's, never
    // the agent's (the device vouches only for what is the agent's alone).
    let (server, a, _) = synced_pair();
    write_as(&a, "a.md", Some("agent\n"), &claude());
    a.put("a.md", "agent, then person\n");
    // The person first, then the agent: the same.
    a.put("b.md", "person\n");
    write_as(&a, "b.md", Some("person, then agent\n"), &claude());
    a.sync();
    assert_eq!(recorded(&server, "a.md").0, "user:laptop");
    assert_eq!(recorded(&server, "b.md").0, "user:laptop");
}

/// Compacts `d`'s history as it would be once its records are past retention (R-3.3.12).
pub(super) fn compact_past_retention(d: &Device) {
    let retention = crate::history::Retention::default();
    let now = d
        .vault
        .clock()
        .now()
        .checked_add(retention.full)
        .unwrap()
        .checked_add(jiff::SignedDuration::from_hours(48))
        .unwrap();
    d.vault.history().compact(now, &retention).unwrap();
}

/// The newest history record of `path` in `d`'s vault.
pub(super) fn newest_record(d: &Device, path: &str) -> crate::history::ChangeRecord {
    d.vault
        .history()
        .records()
        .unwrap()
        .into_iter()
        .rev()
        .find(|r| r.path.as_str() == path)
        .unwrap()
}

#[test]
fn r_3_9_14_a_compacted_record_vouches_for_no_agent() {
    // Regression: compaction merges a day's changes of a file into one record carrying the last
    // writer's actor (R-3.3.12). A note the person made and the agent then edited, never
    // synced, became one record from nothing to the agent's text, as the agent: the whole note
    // was pushed as the agent's.
    let (server, a, _) = synced_pair();
    a.put("plan.md", "the person's plan\n");
    write_as(
        &a,
        "plan.md",
        Some("the person's plan, by the agent\n"),
        &claude(),
    );
    compact_past_retention(&a);
    let merged = newest_record(&a, "plan.md");
    assert_eq!(
        (merged.merged, &merged.actor, merged.before),
        (2, &claude(), None)
    );
    a.sync();
    assert_eq!(recorded(&server, "plan.md").0, "user:laptop");
}

#[test]
fn r_3_9_14_a_compacted_record_of_the_agent_alone_is_the_person_s() {
    // A merged record does not say who made the changes it replaced, so even when every one was
    // the agent's, the device does not vouch for it: the push is the person's.
    let (server, a, _) = synced_pair();
    write_as(&a, "new.md", Some("by the agent\n"), &claude());
    write_as(&a, "new.md", Some("by the agent, twice\n"), &claude());
    compact_past_retention(&a);
    let merged = newest_record(&a, "new.md");
    assert_eq!((merged.merged, &merged.actor), (2, &claude()));
    a.sync();
    assert_eq!(recorded(&server, "new.md").0, "user:laptop");
}

#[test]
fn r_3_9_14_two_agents_on_one_file_are_the_person_s_and_case_is_one_agent() {
    let (server, a, _) = synced_pair();
    write_as(&a, "a.md", Some("claude\n"), &claude());
    write_as(&a, "a.md", Some("codex\n"), &Actor::Agent("codex".into()));
    // `agent:Claude` is `agent:claude` (R-3.3.88).
    write_as(&a, "b.md", Some("claude\n"), &claude());
    write_as(&a, "b.md", Some("Claude\n"), &Actor::Agent("Claude".into()));
    a.sync();
    assert_eq!(recorded(&server, "a.md").0, "user:laptop");
    // Pushed under the newest write's spelling.
    assert_eq!(recorded(&server, "b.md").0, "agent:Claude");
}

#[test]
fn r_3_9_14_an_agent_s_rename_and_delete_are_the_agent_s() {
    let (server, a, b) = synced_pair();
    let hash = a.vault.read(&p("a.md")).unwrap().unwrap().hash;
    a.vault
        .rename(&p("a.md"), &p("moved.md"), &hash, &claude())
        .unwrap();
    write_as(&a, "b.md", None, &claude());
    a.sync();
    assert_eq!(recorded(&server, "moved.md").0, "agent:claude");
    assert_eq!(recorded(&server, "b.md").0, "agent:claude");
    b.sync();
    assert_eq!(b.text("moved.md").as_deref(), Some("one\n"));
    assert_eq!(b.text("b.md"), None);
}

#[test]
fn r_3_9_14_an_outside_edit_after_the_agent_s_is_the_person_s() {
    // The watcher records an outside edit as `external`: not the agent's.
    let (server, a, _) = synced_pair();
    write_as(&a, "a.md", Some("agent\n"), &claude());
    write_as(
        &a,
        "a.md",
        Some("agent, then an editor\n"),
        &Actor::External,
    );
    a.sync();
    assert_eq!(recorded(&server, "a.md").0, "user:laptop");
}

#[test]
fn r_3_9_14_a_connection_without_a_device_vouches_for_nobody() {
    // The in-process server applies the server's rule: an agent stated by a caller that is no
    // device is refused, and so is another person.
    let server = MemoryServer::new();
    let agent = server.connect("agent:claude".parse().unwrap(), None);
    let person = server.connect("user:u1".parse().unwrap(), Some("laptop".parse().unwrap()));
    let hash = wire::BlobHash::of(b"x");
    person.put_blob(&hash, b"x").unwrap();
    let ops = [wire::Op::Put {
        path: "x.md".parse().unwrap(),
        hash,
        base_hash: None,
    }];
    let refused = TransportError::Server {
        status: 422,
        code: "validation_failed".into(),
    };
    assert_eq!(
        agent
            .push_as(&ops, "1", Some(&"agent:codex".parse().unwrap()))
            .unwrap_err(),
        refused
    );
    assert_eq!(
        person
            .push_as(&ops, "2", Some(&"user:u2".parse().unwrap()))
            .unwrap_err(),
        refused
    );
    // A retry of a committed push with the same id and ops but another actor is no replay.
    assert!(matches!(
        person.push_as(&ops, "3", Some(&"agent:claude".parse().unwrap())),
        Ok(PushOutcome::Committed(_))
    ));
    assert_eq!(person.push_as(&ops, "3", None).unwrap_err(), refused);
}

/// R-3.9.14, R-3.4.36 (assumed 2026-12-25, not confirmed): a local agent's own work not pushed
/// yet when a pull merges another device's edit into it is named as the merge's co-author,
/// whether its push would have waited or not; a file a person also changed stays the person's
/// alone, as it would without the merge (R-3.4.27).
#[test]
fn r_3_9_14_a_merge_names_the_agent_whose_work_it_took_in() {
    let (server, a, b) = synced_pair();
    write_as(&a, "a.md", Some("one\nby the agent\n"), &claude());
    write_as(&a, "b.md", Some("two\nby the agent\n"), &claude());
    a.put("b.md", "two\nby the agent\nand the person\n");
    b.put("a.md", "from b\none\n");
    b.put("b.md", "from b\ntwo\n");
    b.sync();
    a.sync();
    let laptop = Some("laptop".to_owned());
    assert_eq!(
        recorded(&server, "a.md"),
        ("user:laptop".into(), laptop.clone())
    );
    let named = |path: &str| -> Vec<String> {
        newest_change(&server, path)
            .coauthors
            .iter()
            .map(ToString::to_string)
            .collect()
    };
    assert_eq!(named("a.md"), ["agent:claude"]);
    assert_eq!(recorded(&server, "b.md"), ("user:laptop".into(), laptop));
    assert_eq!(named("b.md"), Vec::<String>::new());
}

/// R-3.9.14: only a caller on a device names an agent as a co-author (it vouches for it); a
/// connection without a device is refused, committing nothing.
#[test]
fn r_3_9_14_a_caller_without_a_device_names_no_agent() {
    let server = MemoryServer::new();
    let t = server.connect("user:ana".parse().unwrap(), None);
    let content = b"x";
    t.put_blob(&wire::BlobHash::of(content), content).unwrap();
    let put = wire::Op::Put {
        path: "x.md".parse().unwrap(),
        hash: wire::BlobHash::of(content),
        base_hash: None,
    };
    let by = wire::PushedBy {
        actor: None,
        coauthors: vec!["agent:claude".parse().unwrap()],
        session: None,
    };
    assert!(matches!(
        t.push_by(&[put], "c-1", &by),
        Err(TransportError::Server { status: 422, .. })
    ));
    assert_eq!(server.log(), Vec::new());
}
