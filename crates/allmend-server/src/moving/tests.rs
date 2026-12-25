// SPDX-License-Identifier: AGPL-3.0-or-later
//! The history archive's pure parts: lines, the plan and the actor rule (R-3.8.24).

use std::collections::HashSet;

use proptest::prelude::*;

use super::*;

fn hash(content: &str) -> BlobHash {
    BlobHash::of(content.as_bytes())
}

fn path(p: &str) -> VaultPath {
    p.parse().unwrap()
}

fn user(id: &str) -> Actor {
    Actor::new(ActorKind::User, id).unwrap()
}

fn change(rev: u64, ops: Vec<Op>) -> Change {
    Change {
        rev: Rev::new(rev).unwrap(),
        parent: Rev::new(rev - 1).unwrap(),
        actor: user("a"),
        device: None,
        timestamp: Timestamp::from_second(1_000 + i64::try_from(rev).unwrap()).unwrap(),
        ops,
        client_change_id: None,
        coauthors: Vec::new(),
        session: None,
    }
}

fn put(p: &str, content: &str, base: Option<&str>) -> Op {
    Op::Put {
        path: path(p),
        hash: hash(content),
        base_hash: base.map(hash),
    }
}

/// The files a list of changes leaves.
fn applied(changes: &[Change]) -> Manifest {
    let mut m = Manifest::new();
    for c in changes {
        m.apply(&c.ops).unwrap();
    }
    m
}

// R-3.8.24: every change is kept when every content is there.
#[test]
fn a_complete_archive_replays_every_change() {
    let changes = vec![
        change(1, vec![put("a.md", "1", None)]),
        change(2, vec![put("a.md", "2", Some("1"))]),
    ];
    let plan = plan(changes.clone(), &|_| true).unwrap();
    assert_eq!(plan.squashed, Rev::ZERO);
    assert!(plan.base.is_empty());
    assert_eq!(plan.squashed_at, None);
    assert_eq!(plan.replay, changes);
}

// R-3.8.24: history before a version GC removed is folded into the opening revisions.
#[test]
fn history_before_a_lost_version_is_folded() {
    let changes = vec![
        change(1, vec![put("a.md", "1", None), put("b.md", "b", None)]),
        change(2, vec![put("a.md", "2", Some("1"))]),
        change(3, vec![put("a.md", "3", Some("2"))]),
        change(4, vec![put("b.md", "b2", Some("b"))]),
    ];
    // "1" and "2" were removed at the source.
    let gone: HashSet<BlobHash> = [hash("1"), hash("2")].into();
    let plan = plan(changes.clone(), &|h| !gone.contains(h)).unwrap();
    assert_eq!(plan.squashed.get(), 3);
    assert_eq!(plan.base, applied(&changes[..3]));
    assert_eq!(plan.squashed_at, Some(changes[2].timestamp));
    assert_eq!(plan.replay, changes[3..].to_vec());
}

// R-3.8.24: a file whose old version is still current keeps the opening state later, until it
// is replaced.
#[test]
fn the_opening_state_waits_until_every_file_is_present() {
    let changes = vec![
        change(1, vec![put("a.md", "1", None)]),
        change(2, vec![put("b.md", "b", None)]),
        change(3, vec![put("a.md", "2", Some("1"))]),
        change(4, vec![put("b.md", "b2", Some("b"))]),
    ];
    let gone: HashSet<BlobHash> = [hash("1")].into();
    let plan = plan(changes.clone(), &|h| !gone.contains(h)).unwrap();
    assert_eq!(plan.squashed.get(), 3);
    assert_eq!(plan.replay, changes[3..].to_vec());
}

// R-3.8.24: an archive without a file's current content is refused, naming the file.
#[test]
fn an_archive_without_the_current_content_is_refused() {
    let changes = vec![
        change(1, vec![put("a.md", "1", None), put("b.md", "b", None)]),
        change(2, vec![put("b.md", "b2", Some("b"))]),
    ];
    let gone: HashSet<BlobHash> = [hash("1")].into();
    match plan(changes, &|h| !gone.contains(h)) {
        Err(ArchiveError::Incomplete(paths)) => assert_eq!(paths, vec!["a.md".to_owned()]),
        other => panic!("expected incomplete, got {other:?}"),
    }
}

// R-3.8.24: changes out of order, or that don't apply, are refused as a push would refuse them.
#[test]
fn changes_out_of_order_or_not_applying_are_refused() {
    let gap = vec![
        change(1, vec![put("a.md", "1", None)]),
        change(3, vec![put("b.md", "b", None)]),
    ];
    assert!(matches!(
        plan(gap, &|_| true),
        Err(ArchiveError::Invalid { .. })
    ));
    let stale = vec![
        change(1, vec![put("a.md", "1", None)]),
        change(2, vec![put("a.md", "3", Some("2"))]),
    ];
    assert!(matches!(
        plan(stale, &|_| true),
        Err(ArchiveError::Invalid { .. })
    ));
    let local = vec![change(1, vec![put(".allmend/local/x.md", "1", None)])];
    assert!(matches!(
        plan(local, &|_| true),
        Err(ArchiveError::Invalid { .. })
    ));
}

// R-3.8.24, R-3.9.3: an imported change is checked as a push would be: 1 to 1000 ops.
#[test]
fn a_change_with_more_ops_than_a_push_takes_is_refused() {
    let ops: Vec<Op> = (0..=crate::sync::MAX_OPS)
        .map(|i| put(&format!("n{i:04}.md"), &i.to_string(), None))
        .collect();
    assert_eq!(ops.len(), 1001);
    match plan(vec![change(1, ops.clone())], &|_| true) {
        Err(ArchiveError::Invalid { detail, .. }) => assert!(detail.contains("ops"), "{detail}"),
        other => panic!("{other:?}"),
    }
    let fits = plan(vec![change(1, ops[..1000].to_vec())], &|_| true).unwrap();
    assert_eq!(fits.replay.len(), 1);
}

#[test]
fn opening_revisions_put_the_base_in_batches_then_replay_renumbered() {
    let mut base = Manifest::new();
    let ops: Vec<Op> = (0..2500)
        .map(|i| put(&format!("n{i:04}.md"), &i.to_string(), None))
        .collect();
    base.apply(&ops).unwrap();
    let later = change(9, vec![put("n0000.md", "x", Some("0"))]);
    let plan = Plan {
        squashed: Rev::new(8).unwrap(),
        base,
        squashed_at: Some(Timestamp::from_second(42).unwrap()),
        replay: vec![later.clone()],
    };
    let me = user("me");
    let out = commits(&plan, &me, None, &Identities::default());
    assert_eq!(out.len(), 4);
    assert_eq!(
        out.iter().map(|c| c.ops.len()).collect::<Vec<_>>(),
        vec![1000, 1000, 500, 1]
    );
    for (i, c) in out.iter().enumerate() {
        assert_eq!(c.rev.get(), i as u64 + 1);
        c.validate().unwrap();
    }
    assert!(
        out[..3]
            .iter()
            .all(|c| c.actor == me && c.timestamp.as_second() == 42)
    );
    assert_eq!(out[3].actor, later.actor);
    assert_eq!(out[3].timestamp, later.timestamp);
    assert_eq!(out[3].ops, later.ops);
}

const IMPORTER: &str = "11111111111111111111111111111111";
const OTHER: &str = "22222222222222222222222222222222";
const STRANGER: &str = "33333333333333333333333333333333";

fn identities() -> Identities {
    Identities {
        importer: UserId::parse(IMPORTER),
        users: [IMPORTER.to_owned(), OTHER.to_owned()].into(),
        devices: [
            ("d-mine".to_owned(), IMPORTER.to_owned()),
            ("d-theirs".to_owned(), OTHER.to_owned()),
        ]
        .into(),
    }
}

// R-3.8.24: an archive never names another person or device of this server.
#[test]
fn another_account_of_this_server_is_marked_moved() {
    let ids = identities();
    let device = |d: &str| -> DeviceId { d.parse().unwrap() };
    let (a, d) = ids.actor(&user(OTHER), Some(&device("d-theirs")));
    assert_eq!(a.to_string(), format!("user:moved-{OTHER}"));
    assert_eq!(d.unwrap().as_str(), "moved-d-theirs");
    // The importer and their devices stay themselves (a vault moved back and forth).
    let (a, d) = ids.actor(&user(IMPORTER), Some(&device("d-mine")));
    assert_eq!(a, user(IMPORTER));
    assert_eq!(d.unwrap().as_str(), "d-mine");
    // People and devices this server doesn't know stay as they were.
    let (a, d) = ids.actor(&user(STRANGER), Some(&device("d-elsewhere")));
    assert_eq!(a, user(STRANGER));
    assert_eq!(d.unwrap().as_str(), "d-elsewhere");
    // Another server's device of someone here still says moved.
    let dev = Actor::new(ActorKind::Device, "d-theirs").unwrap();
    assert_eq!(ids.actor(&dev, None).0.to_string(), "device:moved-d-theirs");
    // An agent is a name, not an account.
    let agent = Actor::new(ActorKind::Agent, OTHER).unwrap();
    assert_eq!(ids.actor(&agent, None).0, agent);
}

/// The one change `commits` replays from a session change by `actor` naming `coauthors`: its
/// co-authors as text, and its session.
fn replayed_session(actor: &str, coauthors: &[&str]) -> (Vec<String>, Option<String>) {
    let mut live = change(1, vec![put("a.md", "x", None)]);
    live.actor = user(actor);
    live.coauthors = coauthors.iter().map(|c| user(c)).collect();
    live.session = Some("s-1".into());
    let plan = Plan {
        squashed: Rev::ZERO,
        base: Manifest::new(),
        squashed_at: None,
        replay: vec![live],
    };
    let out = commits(&plan, &user(IMPORTER), None, &identities());
    let [replayed] = &out[..] else {
        panic!("{out:?}");
    };
    (
        replayed.coauthors.iter().map(ToString::to_string).collect(),
        replayed.session.clone(),
    )
}

// R-3.8.24, R-3.6.177: a replayed session's change keeps its session and its co-authors, each
// named as the actors are; R-3.9.14: sorted as the server records them (`moved-<OTHER>` sorts
// after STRANGER).
#[test]
fn a_replayed_session_s_coauthors_are_named_as_actors_are() {
    assert_eq!(
        replayed_session("a", &[OTHER, STRANGER]),
        (
            vec![format!("user:{STRANGER}"), format!("user:moved-{OTHER}")],
            Some("s-1".to_owned())
        )
    );
}

// R-3.6.177, R-3.9.14: an archive's session change is kept in the shape a push records, its
// co-authors sorted, each once, the writer left out, however the archive lists them.
/// Room for every archive line these tests read.
fn roomy() -> Limits {
    Limits {
        max_blob_bytes: 1 << 20,
        snapshot_every: 100,
        max_history_bytes: 1 << 20,
        quotas: crate::config::HostedConfig::default(),
    }
}

#[test]
fn an_archive_change_s_coauthors_are_kept_as_a_push_records_them() {
    let limits = roomy();
    let mut reader = Reader::default();
    // More raw entries than a push may name, but only two other people.
    let mut coauthors = vec![user("c"), user("b"), user("a")];
    coauthors.extend(std::iter::repeat_n(
        user("b"),
        vault_core::history::MAX_COAUTHORS + 10,
    ));
    let line = ChangeIn {
        rev: Rev::new(1).unwrap(),
        parent: Rev::ZERO,
        actor: user("a"),
        device: None,
        timestamp: Timestamp::from_second(1_000).unwrap(),
        ops: vec![put("a.md", "x", None)],
        client_change_id: None,
        coauthors,
        session: Some("s-1".into()),
    };
    reader
        .take_change(1, 100, line, Rev::new(1).unwrap(), &limits)
        .unwrap();
    let [kept] = &reader.changes[..] else {
        panic!("{:?}", reader.changes);
    };
    assert_eq!(kept.coauthors, [user("b"), user("c")]);
    assert_eq!(kept.session.as_deref(), Some("s-1"));
}

// R-3.8.24, R-3.9.14 (product owner 2026-12-25): a device's change naming the agent whose text
// it merged moves with it, the agent's name kept as it is; the same from no device is one no
// push could state, and refused.
#[test]
fn an_archive_change_naming_a_merged_agent_moves_only_from_a_device() {
    let agent = Actor::new(ActorKind::Agent, "claude").unwrap();
    let read = |device: Option<&str>| {
        let line = ChangeIn {
            rev: Rev::new(1).unwrap(),
            parent: Rev::ZERO,
            actor: user("a"),
            device: device.map(|d| d.parse().unwrap()),
            timestamp: Timestamp::from_second(1_000).unwrap(),
            ops: vec![put("a.md", "x", None)],
            client_change_id: None,
            coauthors: vec![agent.clone()],
            session: None,
        };
        let mut reader = Reader::default();
        reader
            .take_change(1, 100, line, Rev::new(1).unwrap(), &roomy())
            .map(|()| reader.changes)
    };
    let kept = read(Some("laptop")).unwrap();
    assert_eq!(kept[0].coauthors, std::slice::from_ref(&agent));
    assert_eq!(kept[0].session, None);
    assert!(read(None).is_err());
    // An export keeps the agent's name: it is no account.
    let mut merged = change(1, vec![put("a.md", "x", None)]);
    merged.coauthors = vec![agent.clone()];
    let plan = Plan {
        squashed: Rev::ZERO,
        base: Manifest::new(),
        squashed_at: None,
        replay: vec![merged],
    };
    let out = commits(&plan, &user(IMPORTER), None, &identities());
    assert_eq!(out[0].coauthors, [agent]);
}

// R-3.8.24, R-3.9.14: co-authors mapped as the actors are stay each once, the writer left out,
// whatever the plan holds.
#[test]
fn replayed_coauthors_stay_once_and_without_the_writer() {
    assert_eq!(
        replayed_session(IMPORTER, &[STRANGER, IMPORTER, STRANGER]).0,
        [format!("user:{STRANGER}")]
    );
}

#[test]
fn the_line_splitter_refuses_a_line_over_its_limit() {
    let mut s = LineSplitter::new(4);
    assert_eq!(s.feed(b"abcd\n").unwrap(), vec![(1, b"abcd".to_vec())]);
    assert!(s.feed(b"abcde").is_err());
    assert_eq!(max_line_bytes(3), 4 + 256);
}

fn arb_change_list() -> impl Strategy<Value = Vec<Change>> {
    // Each step writes one of 4 files with a new content, or deletes one that exists.
    proptest::collection::vec((0u8..4, any::<bool>()), 1..30).prop_map(|steps| {
        let mut m: HashMap<String, String> = HashMap::new();
        let mut out = Vec::new();
        for (i, (file, delete)) in steps.into_iter().enumerate() {
            let rev = i as u64 + 1;
            let p = format!("f{file}.md");
            let base = m.get(&p).cloned();
            let op = match (delete, base) {
                (true, Some(b)) => {
                    m.remove(&p);
                    Op::Delete {
                        path: path(&p),
                        base_hash: hash(&b),
                    }
                }
                (_, base) => {
                    let content = format!("{p} v{rev}");
                    m.insert(p.clone(), content.clone());
                    put(&p, &content, base.as_deref())
                }
            };
            out.push(change(rev, vec![op]));
        }
        out
    })
}

proptest! {
    // Any chunking of a stream gives the same lines.
    #[test]
    fn lines_do_not_depend_on_chunks(lines in proptest::collection::vec("[a-z{}\":]{0,20}", 0..10), cuts in proptest::collection::vec(0usize..200, 0..10)) {
        let text = lines.join("\n");
        let whole = {
            let mut s = LineSplitter::new(1000);
            let mut out = s.feed(text.as_bytes()).unwrap();
            out.extend(s.finish().unwrap());
            out
        };
        let mut cuts: Vec<usize> = cuts.into_iter().map(|c| c.min(text.len())).collect();
        cuts.sort_unstable();
        let mut s = LineSplitter::new(1000);
        let mut out = Vec::new();
        let mut at = 0;
        for cut in cuts.into_iter().chain([text.len()]) {
            out.extend(s.feed(&text.as_bytes()[at..cut]).unwrap());
            at = cut;
        }
        out.extend(s.finish().unwrap());
        prop_assert_eq!(&out, &whole);
        let expected: Vec<&str> = lines.iter().map(String::as_str).filter(|l| !l.is_empty()).collect();
        let got: Vec<String> = out.iter().map(|(_, l)| String::from_utf8(l.clone()).unwrap()).collect();
        prop_assert_eq!(got, expected);
    }

    // R-3.8.24: whatever versions are gone, an import that is taken ends with the source's
    // files exactly, refers only to contents it has, and keeps every change after the fold as
    // it was; one that is refused is refused because a current content is missing.
    #[test]
    fn a_plan_ends_where_the_source_ends(changes in arb_change_list(), gone_mask in any::<u32>()) {
        let all: Vec<BlobHash> = {
            let mut v: Vec<BlobHash> = changes.iter().flat_map(Change::put_hashes).collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        let gone: HashSet<BlobHash> = all.iter().enumerate().filter(|(i, _)| gone_mask & (1 << (i % 32)) != 0).map(|(_, h)| *h).collect();
        let head = applied(&changes);
        let present = |h: &BlobHash| !gone.contains(h);
        match plan(changes.clone(), &present) {
            Ok(plan) => {
                let out = commits(&plan, &user("me"), None, &Identities::default());
                let mut m = Manifest::new();
                for (i, c) in out.iter().enumerate() {
                    prop_assert_eq!(c.rev.get(), i as u64 + 1);
                    prop_assert!(c.validate().is_ok());
                    prop_assert!(c.put_hashes().iter().all(&present));
                    prop_assert!(m.apply(&c.ops).is_ok());
                }
                prop_assert_eq!(m, head);
                let squashed = usize::try_from(plan.squashed.get()).unwrap();
                prop_assert_eq!(&plan.replay[..], &changes[squashed..]);
            }
            Err(ArchiveError::Incomplete(paths)) => {
                prop_assert!(!paths.is_empty());
                prop_assert!(head.iter().any(|(_, h)| !present(h)));
            }
            Err(e) => prop_assert!(false, "unexpected {e}"),
        }
    }
}

// R-3.8.24: `allmend-server export` writes only below its folder, and only into an empty one.
#[test]
fn an_export_writes_only_inside_its_empty_folder() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("out");
    empty_folder(&root).unwrap();
    write_file(&root, &path("notes/a.md"), b"a").unwrap();
    assert_eq!(
        std::fs::read(root.join("notes").join("a.md")).unwrap(),
        b"a"
    );
    for bad in ["../escape.md", "notes/../../x.md", "/abs.md"] {
        if let Ok(p) = bad.parse::<VaultPath>() {
            assert!(write_file(&root, &p, b"x").is_err(), "{bad} was written");
        }
    }
    assert!(!dir.path().join("escape.md").exists());
    assert!(
        empty_folder(&root).is_err(),
        "a folder with files is refused"
    );
    empty_folder(dir.path().join("fresh").as_path()).unwrap();
}
