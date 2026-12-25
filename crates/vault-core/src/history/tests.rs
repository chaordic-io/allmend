#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::Arc;

use jiff::{SignedDuration, Timestamp};
use proptest::prelude::*;

use super::*;
use crate::vault::MemoryFs;

fn ts(s: &str) -> Timestamp {
    s.parse().unwrap()
}

fn p(s: &str) -> VaultPath {
    VaultPath::new(s).unwrap()
}

fn h(s: &str) -> ContentHash {
    ContentHash::of(s.as_bytes())
}

fn rec(
    n: u64,
    time: &str,
    actor: Actor,
    path: &str,
    before: Option<&str>,
    after: Option<&str>,
) -> ChangeRecord {
    let before = before.map(h);
    let after = after.map(h);
    ChangeRecord {
        op: ChangeOp::between(before.as_ref(), after.as_ref()),
        after,
        ..ChangeRecord::test_write(ts(time), n, actor, p(path), before, h(""))
    }
}

fn agent(name: &str) -> Actor {
    Actor::Agent(name.into())
}

#[test]
fn r_3_3_9_change_ids() {
    // R-3.3.9
    let id = ChangeId::new(ts("2026-11-25T10:00:00Z"), 0xabc);
    assert_eq!(id.as_str().len(), 24);
    assert!(id.as_str().starts_with("c-01"));
    assert!(id.as_str().ends_with("0000000abc"));
    assert_eq!(ChangeId::parse(id.as_str()).unwrap(), id);
    assert_eq!(id.to_string(), id.as_str());
    for bad in [
        "",
        "c-",
        "x-0000000000000000000000",
        "c-000000000000000000000G",
        "c-00",
    ] {
        assert!(ChangeId::parse(bad).is_err(), "{bad}");
    }
    assert!(
        ChangeId::parse("c-xyz")
            .unwrap_err()
            .to_string()
            .contains("c-xyz")
    );
    assert!(serde_json::from_str::<ChangeId>("\"nope\"").is_err());
    let later = ChangeId::new(ts("2026-11-25T10:00:01Z"), 0);
    assert!(later > id);
}

#[test]
fn r_3_3_9_record_line_format() {
    // R-3.3.9
    let mut r = rec(
        1,
        "2026-11-25T10:00:00Z",
        agent("claude"),
        "Inbox.md",
        None,
        Some("a"),
    );
    let line = r.to_line();
    assert!(line.ends_with('\n'));
    assert_eq!(line.matches('\n').count(), 1);
    let v: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(v["actor"], "agent:claude");
    assert_eq!(v["op"], "create");
    assert_eq!(v["path"], "Inbox.md");
    assert_eq!(v["time"], "2026-11-25T10:00:00Z");
    assert!(v["before"].is_null());
    assert_eq!(v["after"], h("a").to_string());
    assert!(v.get("from").is_none() && v.get("undoes").is_none() && v.get("merged").is_none());
    r.op = ChangeOp::Rename;
    r.from = Some(p("old.md"));
    r.undoes = Some(r.id.clone());
    r.merged = 2;
    let back: ChangeRecord = serde_json::from_str(&r.to_line()).unwrap();
    assert_eq!(back, r);
    assert!(back.touches(&p("old.md")) && back.touches(&p("Inbox.md")));
    assert!(!back.touches(&p("x.md")));
    assert!(
        serde_json::from_str::<ChangeRecord>(&line.replace("2026-11-25T10:00:00Z", "yesterday"))
            .is_err()
    );
}

#[test]
fn r_3_3_111_an_agent_s_record_keeps_its_client_and_model_and_old_lines_read() {
    // R-3.3.111: the details are one optional `agent` object, each part left out when unknown.
    let mut r = rec(
        1,
        "2026-12-02T10:00:00Z",
        agent("claude"),
        "Inbox.md",
        None,
        Some("a"),
    );
    r.agent = Some(Box::new(AgentDetails {
        client: Some("claude-code".into()),
        client_version: Some("2.1.3".into()),
        model: Some("claude-opus-4-5".into()),
    }));
    let line = r.to_line();
    let v: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(
        v["agent"],
        serde_json::json!({"client": "claude-code", "client_version": "2.1.3", "model": "claude-opus-4-5"})
    );
    assert_eq!(serde_json::from_str::<ChangeRecord>(&line).unwrap(), r);
    r.agent = Some(Box::new(AgentDetails {
        model: Some("m".into()),
        ..AgentDetails::default()
    }));
    let v: serde_json::Value = serde_json::from_str(&r.to_line()).unwrap();
    assert_eq!(v["agent"], serde_json::json!({"model": "m"}));
    // A line written before the field existed reads, with no details ("model not stated").
    let old = r#"{"id":"c-019ad3f0a0000000000001","time":"2026-11-25T10:00:00Z","actor":"agent:claude","op":"create","path":"Inbox.md","before":null,"after":"ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb"}"#;
    let back: ChangeRecord = serde_json::from_str(old).unwrap();
    assert_eq!(back.agent, None);
    assert!(back.extra.is_empty());
    assert!(!back.to_line().contains("\"agent\""));
    // Older versions keep the object as an unknown field (R-3.3.9); this one reads it.
    let newer = old.replace(r#""before""#, r#""agent":{"model":"m"},"before""#);
    let back: ChangeRecord = serde_json::from_str(&newer).unwrap();
    assert_eq!(
        back.agent.as_ref().and_then(|a| a.model.as_deref()),
        Some("m")
    );
}

#[test]
fn r_3_6_177_a_session_s_record_names_its_coauthors_and_session() {
    // R-3.6.177, §Q16 (a): both fields written only when there are any, read back, and absent
    // from a line written before they existed.
    let mut r = rec(
        1,
        "2026-11-25T10:00:00Z",
        Actor::App,
        "a.md",
        None,
        Some("x"),
    );
    assert!(!r.to_line().contains("coauthors") && !r.to_line().contains("session"));
    r.coauthors = vec![Actor::User("bo".into()), Actor::User("sam".into())];
    r.session = Some("s-1".into());
    let v: serde_json::Value = serde_json::from_str(&r.to_line()).unwrap();
    assert_eq!(v["coauthors"], serde_json::json!(["user:bo", "user:sam"]));
    assert_eq!(v["session"], "s-1");
    assert_eq!(
        serde_json::from_str::<ChangeRecord>(&r.to_line()).unwrap(),
        r
    );
    assert_eq!(
        Coauthorship::of(&r),
        Coauthorship {
            coauthors: r.coauthors.clone(),
            session: Some("s-1".into()),
        }
    );
    let old = r#"{"id":"c-019ad3f0a0000000000001","time":"2026-11-25T10:00:00Z","actor":"app","op":"create","path":"a.md","before":null,"after":"ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb"}"#;
    let back: ChangeRecord = serde_json::from_str(old).unwrap();
    assert!(back.coauthors.is_empty() && back.session.is_none() && back.extra.is_empty());
    assert!(Coauthorship::of(&back).is_empty());
}

#[test]
fn r_3_6_177_coauthors_are_people_each_once_in_a_session_of_its_form() {
    let sam = || Actor::User("sam".into());
    let ana = Actor::User("ana".into());
    let s1 = || Some("s-1".to_owned());
    // Sorted, each once, the writer left out.
    let c = Coauthorship::new(Some(&ana), vec![sam(), ana.clone(), sam()], s1()).unwrap();
    assert_eq!(c.coauthors, vec![sam()]);
    assert!(!c.is_empty());
    // A session alone (the writer typed alone so far) is one; nothing at all is empty.
    assert!(Coauthorship::new(None, Vec::new(), s1()).is_ok());
    assert!(
        Coauthorship::new(None, Vec::new(), None)
            .unwrap()
            .is_empty()
    );
    let refused = |coauthors: Vec<Actor>, session: Option<String>| {
        Coauthorship::new(Some(&ana), coauthors, session).unwrap_err()
    };
    for not_a_person in [
        Actor::Agent("claude".into()),
        Actor::Device("laptop".into()),
        Actor::App,
        Actor::External,
    ] {
        assert_eq!(
            refused(vec![not_a_person], s1()),
            CoauthorshipError::NotAPerson
        );
    }
    assert_eq!(refused(vec![sam()], None), CoauthorshipError::NoSession);
    let many = (0..=MAX_COAUTHORS)
        .map(|i| Actor::User(format!("u{i}")))
        .collect();
    assert_eq!(refused(many, s1()), CoauthorshipError::TooMany);
    for bad in ["", "a b", "s/1", "é", &"x".repeat(MAX_SESSION_ID + 1)] {
        assert_eq!(
            refused(Vec::new(), Some(bad.to_owned())),
            CoauthorshipError::BadSession,
            "{bad:?}"
        );
    }
    assert!(valid_session_id(&"aZ09._:-".repeat(16)));
}

// R-3.9.14, R-3.4.36 (product owner 2026-12-25): a device's change carrying a held agent's
// text merged under it names that agent, with no session; sessions stay people-only (a live
// session's credit, `Coauthorship::new`, names no agent), and an agent's own change names no
// agent.
#[test]
fn r_3_9_14_an_agent_co_authors_a_merge_without_a_session() {
    let claude = || Actor::Agent("claude".into());
    let sam = || Actor::User("sam".into());
    let laptop = Actor::Device("laptop".into());
    let merged = Coauthorship::with_agents(Some(&laptop), vec![claude(), claude()], None).unwrap();
    assert_eq!(merged.coauthors, vec![claude()]);
    assert_eq!(merged.session, None);
    assert!(!merged.is_empty());
    // Beside a session's people, people first.
    let both = Coauthorship::with_agents(Some(&laptop), vec![claude(), sam()], Some("s-1".into()));
    assert_eq!(both.unwrap().coauthors, vec![sam(), claude()]);
    // People still need their session.
    assert_eq!(
        Coauthorship::with_agents(Some(&laptop), vec![claude(), sam()], None).unwrap_err(),
        CoauthorshipError::NoSession
    );
    // Never on an agent's change, another agent's name or its own.
    for agent in ["claude", "codex"] {
        assert_eq!(
            Coauthorship::with_agents(
                Some(&Actor::Agent(agent.into())),
                vec![claude(), Actor::Agent("codex".into())],
                None
            )
            .unwrap_err(),
            CoauthorshipError::AgentOnAgent
        );
    }
    // The writer itself is left out, as for people.
    assert!(
        Coauthorship::with_agents(Some(&claude()), vec![claude()], None)
            .unwrap()
            .is_empty()
    );
    // Devices and programs are still no co-authors.
    assert_eq!(
        Coauthorship::with_agents(Some(&laptop), vec![Actor::App], None).unwrap_err(),
        CoauthorshipError::NotAPersonOrAgent
    );
    for e in [
        CoauthorshipError::NotAPerson,
        CoauthorshipError::NotAPersonOrAgent,
        CoauthorshipError::AgentOnAgent,
    ] {
        assert!(e.to_string().contains("agent"), "{e}");
    }
}

#[test]
fn r_3_6_177_compaction_keeps_who_wrote_a_session_and_its_id() {
    // R-3.3.12, R-3.6.177: a run of one session's writes keeps every co-author and the
    // session; a run that mixes a session's writes with others keeps the co-authors only.
    let at = |n: u64,
              path: &str,
              before: Option<&str>,
              after: &str,
              session: Option<&str>,
              who: &str| {
        let mut r = rec(
            n,
            "2026-10-01T10:00:00Z",
            Actor::App,
            path,
            before,
            Some(after),
        );
        r.session = session.map(str::to_owned);
        r.coauthors = (!who.is_empty())
            .then(|| Actor::User(who.into()))
            .into_iter()
            .collect();
        r
    };
    let records = vec![
        at(1, "a.md", None, "1", Some("s-1"), "sam"),
        at(2, "a.md", Some("1"), "2", Some("s-1"), "bo"),
        at(3, "a.md", Some("2"), "3", Some("s-1"), "sam"),
        at(4, "b.md", None, "1", Some("s-1"), "sam"),
        at(5, "b.md", Some("1"), "2", None, ""),
    ];
    let kept = compact_records(&records, ts("2026-11-25T12:00:00Z"), &Retention::default());
    assert_eq!(kept.len(), 2, "{kept:#?}");
    assert_eq!((kept[0].path.as_str(), kept[0].merged), ("a.md", 3));
    assert_eq!(
        kept[0].coauthors,
        vec![Actor::User("bo".into()), Actor::User("sam".into())]
    );
    assert_eq!(kept[0].session.as_deref(), Some("s-1"));
    assert_eq!(kept[1].coauthors, vec![Actor::User("sam".into())]);
    assert_eq!(kept[1].session, None);
}

#[test]
fn r_3_3_9_parse_log_skips_bad_lines_and_waits_for_partial_ones() {
    // R-3.3.9
    let a = rec(
        1,
        "2026-11-25T10:00:00Z",
        Actor::Cli,
        "a.md",
        None,
        Some("a"),
    );
    let b = rec(
        2,
        "2026-11-25T10:00:01Z",
        Actor::Cli,
        "a.md",
        Some("a"),
        Some("b"),
    );
    let text = format!(
        "{}not json\n\n{}{}",
        a.to_line(),
        b.to_line(),
        &b.to_line()[..10]
    );
    let (records, consumed, corrupt) = parse_log(text.as_bytes());
    assert_eq!(records, vec![a, b.clone()]);
    assert_eq!(corrupt, 1);
    assert_eq!(consumed, text.len() - 10);
    assert_eq!(parse_log(b""), (Vec::new(), 0, 0));
}

fn arb_record() -> impl Strategy<Value = ChangeRecord> {
    (
        0u64..u64::MAX,
        0i64..4_000_000_000,
        prop_oneof![
            Just(Actor::External),
            Just(Actor::Cli),
            "[a-z0-9-]{1,12}".prop_map(Actor::Agent),
            "[a-z0-9]{1,8}".prop_map(Actor::User)
        ],
        "[a-zA-Z0-9 äéü_-]{1,12}(/[a-zA-Z0-9_-]{1,8}){0,2}\\.md",
        proptest::option::of(".{0,20}"),
        proptest::option::of(".{0,20}"),
        proptest::option::of("[a-z]{1,8}\\.md"),
        0u32..5,
        (
            proptest::option::of(arb_note()),
            proptest::collection::vec(arb_conflict(), 0..3),
        ),
        arb_extra(),
        proptest::option::of(arb_claim()),
        (proptest::option::of(arb_details()), arb_coauthorship()),
    )
        .prop_filter_map(
            "portable path",
            |(
                n,
                secs,
                actor,
                path,
                before,
                after,
                from,
                merged,
                (merge, conflicts),
                extra,
                claim,
                (details, Coauthorship { coauthors, session }),
            )| {
                let path = VaultPath::new(&path).ok()?;
                let time = Timestamp::from_second(secs).ok()?;
                let before = before.map(|b| h(&b));
                let after = after.map(|a| h(&a));
                let is_agent = matches!(actor, Actor::Agent(_));
                Some(ChangeRecord {
                    id: ChangeId::new(time, n),
                    time,
                    actor,
                    op: ChangeOp::between(before.as_ref(), after.as_ref()),
                    path,
                    from: from.and_then(|f| VaultPath::new(&f).ok()),
                    before,
                    after,
                    undoes: (n % 3 == 0).then(|| ChangeId::new(time, n / 3)),
                    // R-3.3.9, R-3.10.41: a restore's record names the version it brought back.
                    restores: (n % 5 == 0).then(|| ChangeId::new(time, n / 5)),
                    merged,
                    merge: merge.map(Box::new),
                    conflicts,
                    claim: claim.map(Box::new),
                    // R-3.3.111: only an agent's write carries its client and model.
                    agent: details
                        .filter(|_| is_agent)
                        .and_then(AgentDetails::non_empty)
                        .map(Box::new),
                    coauthors,
                    session,
                    extra,
                })
            },
        )
}

/// A live session's co-authors and session (R-3.6.177), or none: people, sorted and each once,
/// and a session id of any allowed form.
fn arb_coauthorship() -> impl Strategy<Value = Coauthorship> {
    prop_oneof![
        Just(Coauthorship::default()),
        (
            proptest::collection::vec("[a-z0-9_-]{1,10}".prop_map(Actor::User), 0..4),
            "[A-Za-z0-9._:-]{1,128}",
        )
            .prop_map(|(coauthors, session)| {
                Coauthorship::new(None, coauthors, Some(session)).unwrap()
            }),
        // A merge's held agents (R-3.9.14), without a session.
        proptest::collection::vec("[a-z0-9_.-]{1,10}".prop_map(Actor::Agent), 1..3)
            .prop_map(|agents| Coauthorship::with_agents(None, agents, None).unwrap()),
    ]
}

/// An agent's client, client version and stated model (R-3.3.111), any of them.
fn arb_details() -> impl Strategy<Value = AgentDetails> {
    (
        proptest::option::of("[a-z][a-z0-9-]{0,11}"),
        proptest::option::of("[0-9]{1,2}\\.[0-9]{1,2}(\\.[0-9]{1,3})?"),
        proptest::option::of("[a-zA-Z][a-zA-Z0-9 ._-]{0,20}[a-z0-9]"),
    )
        .prop_map(|(client, client_version, model)| AgentDetails {
            client,
            client_version,
            model,
        })
}

/// A claim note (R-3.3.79): a claim or a release, with or without whom and the instance.
fn arb_claim() -> impl Strategy<Value = super::ClaimNote> {
    (
        "t-[a-z0-9]{1,6}",
        any::<bool>(),
        proptest::option::of(prop_oneof![Just("agent:claude".to_owned()), "[a-z]{1,5}"]),
        proptest::option::of("[a-z0-9-]{1,8}"),
        any::<bool>(),
    )
        .prop_filter_map(
            "valid task id",
            |(task, release, by, instance, assigned)| {
                Some(super::ClaimNote {
                    task: crate::ids::TaskId::parse(&task).ok()?,
                    action: if release {
                        super::ClaimAction::Release
                    } else {
                        super::ClaimAction::Claim
                    },
                    by,
                    instance,
                    assigned,
                })
            },
        )
}

/// A conflict callout a merge wrote (R-3.4.24).
fn arb_conflict() -> impl Strategy<Value = crate::merge::ConflictInfo> {
    (1u32..500, ".{0,20}", ".{0,20}", any::<bool>()).prop_map(|(line, local, remote, separated)| {
        crate::merge::ConflictInfo {
            kind: crate::merge::ConflictKind::Text,
            line,
            local,
            remote,
            separated,
        }
    })
}

/// A small merge note: a resolution and a dropped duplicate, either of them or both.
fn arb_note() -> impl Strategy<Value = MergeNote> {
    use crate::merge::{DroppedDuplicate, FieldResolution, Side, WinnerRule};
    (
        proptest::option::of((
            "t-[a-z0-9]{1,6}",
            prop_oneof![Just("due"), Just("priority"), Just("done")],
            any::<bool>(),
            prop_oneof![
                Just(WinnerRule::CompletionOverReopen),
                Just(WinnerRule::LaterDone),
                Just(WinnerRule::LaterEdit)
            ],
            ".{0,12}",
            ".{0,12}",
        )),
        proptest::option::of(("t-[a-z0-9]{1,6}", ".{0,20}")),
    )
        .prop_filter_map("a note decides something", |(resolution, dropped)| {
            let note = MergeNote {
                resolutions: resolution
                    .map(|(task, field, local, rule, kept, lost)| FieldResolution {
                        task,
                        field: field.into(),
                        winner: if local { Side::Local } else { Side::Remote },
                        rule,
                        kept,
                        lost,
                    })
                    .into_iter()
                    .collect(),
                dropped_duplicates: dropped
                    .map(|(id, text)| DroppedDuplicate {
                        prev: format!("{id}-0"),
                        kept: format!("{id}-1"),
                        dropped: id,
                        text,
                    })
                    .into_iter()
                    .collect(),
                extra: std::collections::BTreeMap::new(),
            };
            (!note.is_empty()).then_some(note)
        })
}

/// Fields a newer version may write: names this version does not use (theirs have no `-`),
/// with text, number or object values.
fn arb_extra() -> impl Strategy<Value = std::collections::BTreeMap<String, serde_json::Value>> {
    proptest::collection::btree_map(
        "x-[a-z]{1,6}",
        prop_oneof![
            ".{0,10}".prop_map(serde_json::Value::from),
            any::<i64>().prop_map(serde_json::Value::from),
            ("[a-z]{1,4}", ".{0,6}").prop_map(|(k, v)| serde_json::json!({ k: v })),
        ],
        0..3,
    )
}

proptest! {
    #[test]
    fn r_3_3_9_log_round_trips(records in proptest::collection::vec(arb_record(), 0..20), cut in 0usize..400) {
        // R-3.3.9: append then parse gives the records back; a cut-off last line is left for later.
        let text: String = records.iter().map(ChangeRecord::to_line).collect();
        let (parsed, consumed, corrupt) = parse_log(text.as_bytes());
        prop_assert_eq!(&parsed, &records);
        prop_assert_eq!(consumed, text.len());
        prop_assert_eq!(corrupt, 0);
        let cut = cut.min(text.len());
        let (prefix, consumed, corrupt) = parse_log(&text.as_bytes()[..cut]);
        prop_assert_eq!(corrupt, 0);
        prop_assert_eq!(&prefix[..], &records[..prefix.len()]);
        prop_assert!(consumed <= cut);
        let rest = parse_log(&text.as_bytes()[consumed..]).0;
        prop_assert_eq!([prefix, rest].concat(), records);
    }
}

fn history_with(records: &[ChangeRecord]) -> (Arc<MemoryFs>, History) {
    let fs = Arc::new(MemoryFs::new());
    let history = History::new(fs.clone());
    for r in records {
        history.append(r).unwrap();
    }
    (fs, history)
}

#[test]
fn r_3_3_10_list_filters() {
    // R-3.3.10
    let a = rec(
        1,
        "2026-11-25T10:00:00Z",
        agent("claude"),
        "a.md",
        None,
        Some("a"),
    );
    let b = rec(
        2,
        "2026-11-25T11:00:00Z",
        Actor::External,
        "b.md",
        None,
        Some("b"),
    );
    let mut c = rec(
        3,
        "2026-11-25T12:00:00Z",
        agent("claude"),
        "c.md",
        Some("b"),
        Some("b"),
    );
    c.op = ChangeOp::Rename;
    c.from = Some(p("b.md"));
    let (_, history) = history_with(&[a.clone(), b.clone(), c.clone()]);
    assert_eq!(
        history.list(&ChangeFilter::default()).unwrap(),
        vec![a.clone(), b.clone(), c.clone()]
    );
    let since = ChangeFilter {
        since: Some(ts("2026-11-25T11:00:00Z")),
        ..Default::default()
    };
    assert_eq!(history.list(&since).unwrap(), vec![b.clone(), c.clone()]);
    let by = ChangeFilter {
        actor: Some(agent("claude")),
        ..Default::default()
    };
    assert_eq!(history.list(&by).unwrap(), vec![a.clone(), c.clone()]);
    // An agent is every spelling of its name (R-3.3.88; review question vault-core-session#2,
    // assumed 2026-11-30, not confirmed); a person of the same name is not that agent.
    let cased = ChangeFilter {
        actor: Some(agent("CLAUDE")),
        ..Default::default()
    };
    assert_eq!(history.list(&cased).unwrap(), vec![a.clone(), c.clone()]);
    let person = ChangeFilter {
        actor: Some(Actor::User("claude".into())),
        ..Default::default()
    };
    assert_eq!(history.list(&person).unwrap(), vec![]);
    let on = ChangeFilter {
        path: Some(p("b.md")),
        ..Default::default()
    };
    assert_eq!(history.list(&on).unwrap(), vec![b, c.clone()]);
    assert_eq!(history.get(&c.id).unwrap(), Some(c));
    assert_eq!(
        history
            .get(&ChangeId::new(ts("2026-01-01T00:00:00Z"), 9))
            .unwrap(),
        None
    );
    assert_eq!(history.latest(&p("b.md")), Some(None));
    assert_eq!(history.latest(&p("c.md")), Some(Some(h("b"))));
    assert_eq!(history.latest(&p("zzz.md")), None);
    assert_eq!(history.known_paths(), vec![p("a.md"), p("c.md")]);
    assert_eq!(
        history.recorded_paths(),
        vec![p("a.md"), p("b.md"), p("c.md")]
    );
    assert!(format!("{history:?}").contains("History"));
}

#[test]
fn r_3_3_9_refresh_reads_appends_and_notices_rewrites() {
    // R-3.3.9
    let a = rec(
        1,
        "2026-11-25T10:00:00Z",
        Actor::Cli,
        "a.md",
        None,
        Some("a"),
    );
    let b = rec(
        2,
        "2026-11-25T10:00:01Z",
        Actor::Cli,
        "a.md",
        Some("a"),
        Some("b"),
    );
    let (fs, history) = history_with(std::slice::from_ref(&a));
    assert_eq!(history.records().unwrap(), vec![a.clone()]);
    // Another process appends, partly at first.
    let line = b.to_line();
    fs.append(&log_path(), &line.as_bytes()[..5]).unwrap();
    assert_eq!(history.records().unwrap(), vec![a.clone()]);
    fs.append(&log_path(), &line.as_bytes()[5..]).unwrap();
    assert_eq!(history.records().unwrap(), vec![a.clone(), b.clone()]);
    fs.append(&log_path(), b"garbage\n").unwrap();
    assert_eq!(history.records().unwrap().len(), 2);
    assert_eq!(history.corrupt_lines(), 1);
    // Another process rewrites the log (compaction) with different content.
    fs.write_atomic(&log_path(), b.to_line().as_bytes())
        .unwrap();
    assert_eq!(history.records().unwrap(), vec![b.clone()]);
    assert_eq!(history.corrupt_lines(), 0);
    // The log is removed.
    fs.remove(&log_path()).unwrap();
    assert_eq!(history.records().unwrap(), Vec::new());
}

#[test]
fn r_3_3_9_blobs_are_content_addressed() {
    // R-3.3.9
    let (fs, history) = history_with(&[]);
    let hash = history.store_blob(b"hello").unwrap();
    assert_eq!(hash, ContentHash::of(b"hello"));
    assert_eq!(history.store_blob(b"hello").unwrap(), hash);
    assert_eq!(history.blob(&hash).unwrap().unwrap(), b"hello");
    assert_eq!(blob_path(&hash).as_str(), format!("{BLOBS_DIR}/{hash}"));
    assert!(
        fs.list().unwrap().files.is_empty(),
        "history is under .allmend/local"
    );
    assert_eq!(history.blob(&ContentHash::of(b"x")).unwrap(), None);
}

#[test]
fn r_3_3_10_feed_groups_by_actor_and_window() {
    // R-3.3.10
    let claude = agent("claude");
    let records = vec![
        rec(
            1,
            "2026-11-25T10:42:00Z",
            claude.clone(),
            "a.md",
            Some("1"),
            Some("2"),
        ),
        rec(
            2,
            "2026-11-25T10:43:00Z",
            Actor::External,
            "x.md",
            Some("1"),
            Some("2"),
        ),
        rec(
            3,
            "2026-11-25T10:44:00Z",
            claude.clone(),
            "b.md",
            Some("1"),
            Some("2"),
        ),
        rec(
            4,
            "2026-11-25T10:45:00Z",
            claude.clone(),
            "a.md",
            Some("2"),
            Some("3"),
        ),
        // More than the window after the last one: a new group.
        rec(
            5,
            "2026-11-25T11:30:00Z",
            claude.clone(),
            "c.md",
            Some("1"),
            Some("2"),
        ),
    ];
    let mut shuffled = records.clone();
    shuffled.reverse();
    let groups = group_feed(&shuffled, SignedDuration::from_mins(10));
    assert_eq!(groups.len(), 3);
    assert_eq!(groups[0].actor, claude);
    assert_eq!(groups[0].changes, vec![records[4].id.clone()]);
    assert_eq!(groups[1].actor, claude);
    assert_eq!(groups[1].start, ts("2026-11-25T10:42:00Z"));
    assert_eq!(groups[1].end, ts("2026-11-25T10:45:00Z"));
    assert_eq!(
        groups[1].changes,
        vec![
            records[0].id.clone(),
            records[2].id.clone(),
            records[3].id.clone()
        ]
    );
    assert_eq!(groups[1].files, vec![p("a.md"), p("b.md")]);
    assert_eq!(groups[2].actor, Actor::External);
    let mut moved = rec(
        6,
        "2026-11-25T12:00:00Z",
        Actor::Cli,
        "new.md",
        Some("1"),
        Some("1"),
    );
    moved.op = ChangeOp::Rename;
    moved.from = Some(p("old.md"));
    assert_eq!(
        group_feed(&[moved], SignedDuration::from_mins(1))[0].files,
        vec![p("new.md"), p("old.md")]
    );
    assert_eq!(group_feed(&[], SignedDuration::from_mins(1)), Vec::new());
}

#[test]
fn r_3_3_12_compaction_keeps_recent_and_daily_snapshots() {
    // R-3.3.12
    let now = ts("2026-11-25T12:00:00Z");
    let old_day = "2026-10-01";
    let at = |hm: &str| format!("{old_day}T{hm}:00Z");
    let recent = rec(
        9,
        "2026-11-20T09:00:00Z",
        Actor::Cli,
        "a.md",
        Some("3"),
        Some("4"),
    );
    let r1 = rec(1, &at("09:00"), Actor::Cli, "a.md", None, Some("1"));
    let r2 = rec(2, &at("10:00"), agent("x"), "a.md", Some("1"), Some("2"));
    let r3 = rec(3, &at("11:00"), agent("y"), "a.md", Some("2"), Some("3"));
    // A change on b.md that is reverted the same day: dropped.
    let b1 = rec(4, &at("09:30"), Actor::Cli, "b.md", Some("b0"), Some("b1"));
    let b2 = rec(5, &at("09:40"), Actor::Cli, "b.md", Some("b1"), Some("b0"));
    // A single change on another day is kept as it is.
    let c1 = rec(
        6,
        "2026-10-02T08:00:00Z",
        Actor::Cli,
        "c.md",
        None,
        Some("c"),
    );
    // A rename splits runs and is kept.
    let mut mv = rec(
        7,
        "2026-10-02T09:00:00Z",
        Actor::Cli,
        "d.md",
        Some("c"),
        Some("c"),
    );
    mv.op = ChangeOp::Rename;
    mv.from = Some(p("c.md"));
    let c2 = rec(
        8,
        "2026-10-02T10:00:00Z",
        Actor::Cli,
        "c.md",
        None,
        Some("c2"),
    );
    let records = vec![
        r1.clone(),
        b1,
        r2,
        b2,
        r3.clone(),
        c1.clone(),
        mv.clone(),
        c2.clone(),
        recent.clone(),
    ];
    let kept = compact_records(&records, now, &Retention::default());
    let mut merged = r3.clone();
    merged.before = None;
    merged.op = ChangeOp::Create;
    merged.merged = 3;
    assert_eq!(kept, vec![merged, c1, mv, c2, recent]);
    // Idempotent.
    assert_eq!(compact_records(&kept, now, &Retention::default()), kept);
    // A longer retention keeps everything.
    let long = Retention {
        full: SignedDuration::from_hours(24 * 365),
    };
    assert_eq!(compact_records(&records, now, &long), records);
    assert_eq!(Retention::default().full, SignedDuration::from_hours(720));
}

#[test]
fn r_3_3_12_compact_rewrites_log_and_removes_unreferenced_blobs() {
    // R-3.3.12
    let (fs, history) = history_with(&[]);
    for (i, text) in ["one", "two", "three"].iter().enumerate() {
        history.store_blob(text.as_bytes()).unwrap();
        let before = if i == 0 {
            None
        } else {
            Some(["one", "two"][i - 1])
        };
        let r = rec(
            i as u64,
            &format!("2026-10-01T0{i}:00:00Z"),
            Actor::Cli,
            "a.md",
            before,
            Some(text),
        );
        history.append(&r).unwrap();
    }
    let now = ts("2026-11-25T00:00:00Z");
    let report = history.compact(now, &Retention::default()).unwrap();
    assert_eq!(
        report,
        CompactReport {
            records_before: 3,
            records_after: 1,
            blobs_removed: 2,
            unreadable_kept: 0,
        }
    );
    assert_eq!(history.records().unwrap().len(), 1);
    assert!(history.blob(&h("three")).unwrap().is_some());
    assert!(history.blob(&h("one")).unwrap().is_none());
    assert!(history.blob(&h("two")).unwrap().is_none());
    // Nothing left to do.
    let again = history.compact(now, &Retention::default()).unwrap();
    assert_eq!(
        again,
        CompactReport {
            records_before: 1,
            records_after: 1,
            blobs_removed: 0,
            unreadable_kept: 0,
        }
    );
    let parsed = parse_log(&fs.read(&log_path()).unwrap().unwrap());
    assert_eq!(parsed.0.len(), 1);
}

#[test]
fn r_3_3_12_a_blob_a_compaction_failed_to_remove_is_removed_by_the_next() {
    // R-3.3.12: regression, compaction rewrote the log and then removed the blobs it no longer
    // named; a removal that failed (or a process that ended) left the blob for good, as no later
    // compaction saw a record naming it.
    let fs = Arc::new(crate::vault::TestFs::default());
    let history = History::new(fs.clone());
    for (i, text) in ["one", "two", "three"].iter().enumerate() {
        history.store_blob(text.as_bytes()).unwrap();
        let before = (i > 0).then(|| ["one", "two"][i - 1]);
        let time = format!("2026-10-01T0{i}:00:00Z");
        history
            .append(&rec(
                i as u64,
                &time,
                Actor::Cli,
                "a.md",
                before,
                Some(text),
            ))
            .unwrap();
    }
    let now = ts("2026-11-25T00:00:00Z");
    *fs.fail_remove.lock().unwrap() = Some(blob_path(&h("two")));
    assert!(history.compact(now, &Retention::default()).is_err());
    assert_eq!(history.records().unwrap().len(), 1, "the log is compacted");
    assert!(history.blob(&h("two")).unwrap().is_some(), "left behind");
    assert!(
        history.blob(&h("one")).unwrap().is_none(),
        "the others removed"
    );
    let report = history.compact(now, &Retention::default()).unwrap();
    assert_eq!(
        report,
        CompactReport {
            records_before: 1,
            records_after: 1,
            blobs_removed: 1,
            unreadable_kept: 0,
        }
    );
    assert!(history.blob(&h("one")).unwrap().is_none());
    assert!(history.blob(&h("two")).unwrap().is_none());
    assert!(history.blob(&h("three")).unwrap().is_some());
    assert!(!fs.exists(&fixed(UNREFERENCED_PATH)).unwrap(), "done");
    // A noted blob a record names again (the same content came back) stays.
    fs.write_atomic(
        &fixed(UNREFERENCED_PATH),
        format!("{}\n", h("three")).as_bytes(),
    )
    .unwrap();
    assert_eq!(
        history
            .compact(now, &Retention::default())
            .unwrap()
            .blobs_removed,
        0
    );
    assert!(history.blob(&h("three")).unwrap().is_some());
}

/// Each existing path's newest hash, as reloading the log computes it. A path the log never
/// names and one it names as removed read the same (`record_version`: no file either way), so
/// removed paths are left out: a run that created and removed a file is dropped whole.
fn latest_of(records: &[ChangeRecord]) -> HashMap<VaultPath, ContentHash> {
    let mut state = LogState::default();
    state.absorb(records.to_vec());
    state
        .latest
        .into_iter()
        .filter_map(|(p, h)| Some((p, h?)))
        .collect()
}

/// Whether each record's `before` is the previous record's `after` for its file (`None` for a
/// file not seen yet), in log order.
fn chain_holds(records: &[ChangeRecord]) -> bool {
    let mut latest: HashMap<VaultPath, Option<ContentHash>> = HashMap::new();
    records.iter().all(|r| {
        let at = r.from.as_ref().unwrap_or(&r.path);
        let ok = latest.get(at).copied().flatten() == r.before;
        if let Some(from) = &r.from {
            latest.insert(from.clone(), None);
        }
        latest.insert(r.path.clone(), r.after);
        ok
    })
}

fn renamed(n: u64, time: &str, from: &str, to: &str, content: &str) -> ChangeRecord {
    let mut r = rec(n, time, Actor::Cli, to, Some(content), Some(content));
    r.op = ChangeOp::Rename;
    r.from = Some(p(from));
    r
}

#[test]
fn r_3_3_12_compaction_keeps_log_order_on_equal_times() {
    // R-3.3.9, R-3.3.12: regression, compaction sorted by time and then the random id, so an
    // edit written in the same millisecond as the rename before it could move ahead of it.
    let now = ts("2026-11-25T12:00:00Z");
    let t = "2026-10-01T09:00:00Z";
    let records = vec![
        rec(5, t, Actor::Cli, "a.md", None, Some("1")),
        renamed(9, t, "a.md", "b.md", "1"),
        rec(1, t, Actor::Cli, "b.md", Some("1"), Some("2")),
    ];
    let kept = compact_records(&records, now, &Retention::default());
    assert_eq!(kept, records);
    assert_eq!(latest_of(&kept), latest_of(&records));
    assert_eq!(latest_of(&kept)[&p("b.md")], h("2"));
}

#[test]
fn r_3_3_12_compaction_keeps_log_order_when_the_clock_steps() {
    // R-3.3.9, R-3.3.12: the clock stepped back across midnight between two writes, and a
    // record with a future time stayed recent while later ones turned old.
    let now = ts("2026-11-25T12:00:00Z");
    let records = vec![
        rec(
            1,
            "2026-10-02T00:10:00Z",
            Actor::Cli,
            "a.md",
            None,
            Some("1"),
        ),
        rec(
            2,
            "2026-10-01T23:55:00Z",
            Actor::Cli,
            "a.md",
            Some("1"),
            Some("2"),
        ),
        rec(
            3,
            "2026-10-02T00:20:00Z",
            Actor::Cli,
            "a.md",
            Some("2"),
            Some("3"),
        ),
        rec(
            4,
            "2026-12-01T00:00:00Z",
            Actor::Cli,
            "a.md",
            Some("3"),
            Some("4"),
        ),
        rec(
            5,
            "2026-10-02T00:30:00Z",
            Actor::Cli,
            "a.md",
            Some("4"),
            Some("5"),
        ),
        rec(
            6,
            "2026-10-02T00:40:00Z",
            Actor::Cli,
            "a.md",
            Some("5"),
            Some("6"),
        ),
    ];
    let kept = compact_records(&records, now, &Retention::default());
    assert!(chain_holds(&kept), "{kept:#?}");
    assert_eq!(latest_of(&kept), latest_of(&records));
    // The last two are one day's run after the recent record: merged into one.
    let merged: Vec<u32> = kept.iter().map(|r| r.merged).collect();
    assert_eq!(merged, [0, 0, 0, 0, 2]);
    assert_eq!(kept[3], records[3]);
}

/// A valid log: content changes chained per file, renames to free paths, deletes, and times
/// from a small set (ties, steps back, some recent), in random order.
fn arb_log() -> impl Strategy<Value = Vec<ChangeRecord>> {
    const TIMES: [&str; 6] = [
        "2026-10-01T10:00:00Z",
        "2026-10-01T10:00:00Z",
        "2026-10-01T23:00:00Z",
        "2026-10-02T01:00:00Z",
        "2026-11-20T10:00:00Z",
        "2026-11-21T10:00:00Z",
    ];
    proptest::collection::vec(
        (
            0u8..4,
            0usize..3,
            0usize..3,
            0usize..6,
            any::<u64>(),
            0u8..6,
        ),
        0..40,
    )
    .prop_map(|steps| {
        let paths = ["a.md", "b.md", "c.md"];
        let mut state: HashMap<&str, Option<String>> = HashMap::new();
        let mut out = Vec::new();
        for (kind, i, j, t, n, decor) in steps {
            let (path, time) = (paths[i], TIMES[t]);
            let current = state.get(path).cloned().flatten();
            if kind == 3 {
                let to = paths[j];
                let (Some(content), None) = (&current, state.get(to).cloned().flatten()) else {
                    continue;
                };
                out.push(renamed(n, time, path, to, content));
                state.insert(to, Some(content.clone()));
                state.insert(path, None);
                continue;
            }
            // A claim that changes nothing in the file (`write_claim` without statuses): a
            // record with the same before and after, carrying only its claim note.
            if decor == 5 && kind != 2 && current.is_some() {
                let mut record = rec(
                    n,
                    time,
                    Actor::Cli,
                    path,
                    current.as_deref(),
                    current.as_deref(),
                );
                record.claim = Some(Box::new(claim_at(out.len())));
                out.push(record);
                continue;
            }
            // Values from a small set, so some runs end where they started.
            let next = (kind != 2).then(|| format!("{}", j + usize::from(kind)));
            if next == current {
                continue;
            }
            let mut record = rec(
                n,
                time,
                Actor::Cli,
                path,
                current.as_deref(),
                next.as_deref(),
            );
            // Some content changes are a sync merge's, with a note only they carry (its task
            // is the record's place); some carry fields of a newer version; some are a claim's.
            match decor {
                0 => record.merge = Some(Box::new(note_at(out.len()))),
                1 => {
                    record
                        .extra
                        .insert("x-newer".into(), serde_json::json!(out.len()));
                }
                2 => record.claim = Some(Box::new(claim_at(out.len()))),
                // A live session's write (R-3.6.177): one of two sessions, one co-author.
                3 => {
                    record.session = Some(format!("s-{}", n % 2));
                    record.coauthors = vec![Actor::User(format!("u{}", n % 3))];
                }
                _ => {}
            }
            out.push(record);
            state.insert(path, next);
        }
        out
    })
}

/// A claim note no other record of an [`arb_log`] carries: its instance is `<at>`.
fn claim_at(at: usize) -> super::ClaimNote {
    super::ClaimNote {
        task: crate::ids::TaskId::parse("t-task").unwrap(),
        action: if at.is_multiple_of(2) {
            super::ClaimAction::Claim
        } else {
            super::ClaimAction::Release
        },
        by: Some("agent:claude".into()),
        instance: Some(at.to_string()),
        assigned: at.is_multiple_of(3),
    }
}

/// A merge note no other record of an [`arb_log`] carries: its task is `t-<at>`.
fn note_at(at: usize) -> MergeNote {
    use crate::merge::{DroppedDuplicate, FieldResolution, Side, WinnerRule};
    let task = format!("t-{at}");
    MergeNote {
        resolutions: vec![FieldResolution {
            task: task.clone(),
            field: "due".into(),
            winner: Side::Remote,
            rule: WinnerRule::LaterEdit,
            kept: "@due(2026-12-02)".into(),
            lost: "@due(2026-12-01)".into(),
        }],
        dropped_duplicates: vec![DroppedDuplicate {
            prev: format!("{task}-0"),
            kept: task.clone(),
            dropped: format!("{task}-2"),
            text: format!("- [ ] Water @id({task}-2)\n"),
        }],
        extra: std::collections::BTreeMap::new(),
    }
}

/// Every resolution's task and every dropped duplicate's id the records' notes carry, in order.
fn notes_of(records: &[ChangeRecord]) -> (Vec<String>, Vec<String>) {
    let notes = || records.iter().filter_map(|r| r.merge.as_deref());
    (
        notes()
            .flat_map(|n| n.resolutions.iter().map(|r| r.task.clone()))
            .collect(),
        notes()
            .flat_map(|n| n.dropped_duplicates.iter().map(|d| d.dropped.clone()))
            .collect(),
    )
}

proptest! {
    /// R-3.3.9, R-3.3.12: compaction keeps each file's newest hash and the before/after chain,
    /// leaves recent records as they are and in order, and a second run changes nothing.
    #[test]
    fn r_3_3_12_compaction_keeps_latest_and_the_chain(records in arb_log()) {
        // R-3.3.9, R-3.3.12
        let now = ts("2026-11-25T12:00:00Z");
        let retention = Retention::default();
        prop_assert!(chain_holds(&records));
        let kept = compact_records(&records, now, &retention);
        prop_assert_eq!(latest_of(&kept), latest_of(&records));
        prop_assert!(chain_holds(&kept), "{:#?}", kept);
        let cutoff = now.checked_sub(retention.full).unwrap();
        let recent = |rs: &[ChangeRecord]| -> Vec<ChangeRecord> {
            rs.iter().filter(|r| r.time >= cutoff).cloned().collect()
        };
        prop_assert_eq!(recent(&kept), recent(&records));
        prop_assert_eq!(compact_records(&kept, now, &retention), kept);
    }

    /// R-3.3.12, R-3.4.6, R-3.4.24: compaction keeps a record with fields it does not know, and a
    /// claim's record, as it is, never duplicates a merge note, carries only notes it was given, and keeps every note:
    /// a run that ends where it started is dropped only when it carries none.
    #[test]
    fn r_3_3_12_compaction_keeps_unknown_fields_and_merge_notes(records in arb_log()) {
        // R-3.3.12, R-3.4.6
        let now = ts("2026-11-25T12:00:00Z");
        let kept = compact_records(&records, now, &Retention::default());
        let unknown = |rs: &[ChangeRecord]| -> Vec<ChangeRecord> {
            rs.iter().filter(|r| !r.extra.is_empty()).cloned().collect()
        };
        prop_assert_eq!(unknown(&kept), unknown(&records));
        // A claim's record is never merged: each is kept as it is (R-3.3.79).
        let claims = |rs: &[ChangeRecord]| -> Vec<ChangeRecord> {
            rs.iter().filter(|r| r.claim.is_some()).cloned().collect()
        };
        prop_assert_eq!(claims(&kept), claims(&records));
        prop_assert!(chain_holds(&kept), "{:#?}", kept);
        let (tasks, dropped) = notes_of(&kept);
        let (all_tasks, all_dropped) = notes_of(&records);
        let mut once = tasks.clone();
        once.sort();
        once.dedup();
        prop_assert_eq!(once.len(), tasks.len(), "a note duplicated: {:?}", tasks);
        let sorted = |mut v: Vec<String>| {
            v.sort();
            v
        };
        prop_assert_eq!(&once, &sorted(all_tasks));
        prop_assert_eq!(sorted(dropped.clone()), sorted(all_dropped));
        // Compacting the log again carries the same notes.
        let again = compact_records(&kept, now, &Retention::default());
        prop_assert_eq!(notes_of(&again), (tasks, dropped));
    }
}

#[test]
fn r_3_3_12_compaction_keeps_unreadable_lines_and_unknown_fields() {
    // R-3.3.12, docs/decisions/2026-11-27-history-compaction-keeps-what-it-cannot-read.md:
    // regression, compaction rewrote the log from the records it could parse, so a newer
    // version's records (an op or a field this version does not know) were deleted for good.
    let fs = Arc::new(MemoryFs::new());
    let history = History::new(fs.clone());
    for text in ["one", "two", "future", "kept"] {
        history.store_blob(text.as_bytes()).unwrap();
    }
    let old = |n: u64, before: Option<&str>, after: &str| {
        rec(
            n,
            "2026-10-01T09:00:00Z",
            Actor::Cli,
            "a.md",
            before,
            Some(after),
        )
    };
    // A newer version's op this one cannot read, naming a blob of its own.
    let unreadable = format!(
        r#"{{"id":"c-0000000000000000000009","time":"2026-10-01T09:30:00Z","actor":"cli","op":"copy","path":"c.md","before":null,"after":"{}"}}"#,
        h("future")
    );
    // A record with a field this version does not know: kept whole, and not merged away.
    let mut unknown = rec(
        7,
        "2026-10-01T10:00:00Z",
        Actor::Cli,
        "b.md",
        None,
        Some("kept"),
    );
    unknown
        .extra
        .insert("losing".into(), serde_json::json!({"due": "2026-12-01"}));
    let text = [
        old(1, None, "one").to_line(),
        format!("{unreadable}\n"),
        old(2, Some("one"), "two").to_line(),
        unknown.to_line(),
    ]
    .concat();
    assert!(
        unknown
            .to_line()
            .contains(r#""losing":{"due":"2026-12-01"}"#)
    );
    fs.write_atomic(&log_path(), text.as_bytes()).unwrap();
    let report = history
        .compact(ts("2026-11-25T00:00:00Z"), &Retention::default())
        .unwrap();
    assert_eq!(
        report,
        CompactReport {
            records_before: 3,
            records_after: 2,
            blobs_removed: 1,
            unreadable_kept: 1,
        }
    );
    let after = String::from_utf8(fs.read(&log_path()).unwrap().unwrap()).unwrap();
    let lines: Vec<&str> = after.lines().collect();
    assert_eq!(lines.len(), 3, "{after}");
    assert_eq!(lines[0], unreadable, "kept verbatim, in its place");
    let merged: ChangeRecord = serde_json::from_str(lines[1]).unwrap();
    assert_eq!(
        (merged.before, merged.after, merged.merged),
        (None, Some(h("two")), 2)
    );
    assert_eq!(
        format!("{}\n", lines[2]),
        unknown.to_line(),
        "unknown fields kept"
    );
    assert_eq!(
        serde_json::from_str::<ChangeRecord>(lines[2]).unwrap(),
        unknown
    );
    assert!(
        history.blob(&h("future")).unwrap().is_some(),
        "its blob stays"
    );
    assert!(history.blob(&h("one")).unwrap().is_none());
    assert_eq!(history.corrupt_lines(), 1);
}

#[test]
fn r_3_3_12_unknown_fields_end_a_run() {
    // R-3.3.12: a record with fields this version does not know is never merged into another.
    let now = ts("2026-11-25T12:00:00Z");
    let t = "2026-10-01T09:00:00Z";
    let mut middle = rec(2, t, Actor::Cli, "a.md", Some("1"), Some("2"));
    middle.extra.insert("x".into(), serde_json::json!(1));
    let records = vec![
        rec(1, t, Actor::Cli, "a.md", None, Some("1")),
        middle,
        rec(3, t, Actor::Cli, "a.md", Some("2"), Some("3")),
    ];
    assert_eq!(
        compact_records(&records, now, &Retention::default()),
        records
    );
}

#[test]
fn r_3_3_12_merged_records_keep_every_merge_note() {
    // R-3.3.12, R-3.4.6: the losing values of a day's merges survive compaction.
    use crate::merge::{DroppedDuplicate, FieldResolution, Side, WinnerRule};
    let now = ts("2026-11-25T12:00:00Z");
    let t = "2026-10-01T09:00:00Z";
    let resolution = FieldResolution {
        task: "t-1".into(),
        field: "due".into(),
        winner: Side::Remote,
        rule: WinnerRule::LaterEdit,
        kept: "@due(2026-12-02)".into(),
        lost: "@due(2026-12-01)".into(),
    };
    let dropped = DroppedDuplicate {
        prev: "t-0".into(),
        kept: "t-1".into(),
        dropped: "t-2".into(),
        text: "- [ ] Water @id(t-2)\n".into(),
    };
    let mut first = rec(1, t, Actor::Cli, "a.md", Some("0"), Some("1"));
    first.merge = Some(Box::new(MergeNote {
        resolutions: vec![resolution.clone()],
        ..MergeNote::default()
    }));
    let mut second = rec(2, t, Actor::Cli, "a.md", Some("1"), Some("2"));
    second.merge = Some(Box::new(MergeNote {
        dropped_duplicates: vec![dropped.clone()],
        ..MergeNote::default()
    }));
    let kept = compact_records(&[first, second], now, &Retention::default());
    assert_eq!(kept.len(), 1);
    assert_eq!(
        kept[0].merge.as_deref(),
        Some(&MergeNote {
            resolutions: vec![resolution],
            dropped_duplicates: vec![dropped],
            extra: std::collections::BTreeMap::new(),
        })
    );
    // The note round-trips through a log line.
    let back: ChangeRecord = serde_json::from_str(kept[0].to_line().trim_end()).unwrap();
    assert_eq!(back, kept[0]);
    // A plain record has no `merge` key.
    assert!(
        !rec(3, t, Actor::Cli, "a.md", None, Some("x"))
            .to_line()
            .contains("merge\"")
    );
}

/// A text conflict callout's entry, quoting `remote` against `local`.
fn conflict_entry(local: &str, remote: &str) -> crate::merge::ConflictInfo {
    crate::merge::ConflictInfo {
        kind: crate::merge::ConflictKind::Text,
        line: 3,
        local: local.into(),
        remote: remote.into(),
        separated: true,
    }
}

#[test]
fn r_3_3_12_records_with_conflict_callouts_are_kept_as_they_are() {
    // R-3.3.12, R-3.4.24, R-3.6.24: two merges of one day that wrote the same quote against
    // different local text stay two records, so the newest one still tells the callout's local
    // text; merged into one, its entries would come oldest first.
    let now = ts("2026-11-25T12:00:00Z");
    let t = "2026-10-01T09:00:00Z";
    let mut first = rec(1, t, Actor::Cli, "a.md", Some("0"), Some("1"));
    first.conflicts = vec![conflict_entry("a\n", "theirs\n")];
    let mut second = rec(2, t, Actor::Cli, "a.md", Some("1"), Some("2"));
    second.conflicts = vec![conflict_entry("b\n", "theirs\n")];
    let third = rec(3, t, Actor::Cli, "a.md", Some("2"), Some("3"));
    let fourth = rec(4, t, Actor::Cli, "a.md", Some("3"), Some("4"));
    let records = [first.clone(), second.clone(), third, fourth];
    let kept = compact_records(&records, now, &Retention::default());
    // The two plain records after them still merge into one.
    assert_eq!(kept.len(), 3, "{kept:#?}");
    assert_eq!((&kept[0], &kept[1]), (&first, &second));
    assert_eq!(
        (kept[2].merged, kept[2].before, kept[2].after),
        (2, Some(h("2")), Some(h("4")))
    );
}

#[test]
fn r_3_3_12_conflict_callouts_are_a_field_of_the_record_not_of_merge() {
    // R-3.3.12, R-3.4.24: `conflicts` sits beside `merge`, so a version that does not know it
    // keeps it in its unknown fields and never compacts the record (inside `merge`, which older
    // versions read without unknown fields, it would be dropped by their rewrite of the log).
    let t = "2026-10-01T09:00:00Z";
    let mut r = rec(1, t, Actor::Cli, "a.md", Some("0"), Some("1"));
    r.merge = Some(Box::new(note_at(1)));
    r.conflicts = vec![conflict_entry("mine\n", "theirs\n")];
    let line: serde_json::Value = serde_json::from_str(r.to_line().trim_end()).unwrap();
    assert_eq!(line["conflicts"][0]["local"], "mine\n");
    assert_eq!(line["conflicts"][0]["separated"], true);
    assert!(line["merge"].get("conflicts").is_none(), "{line}");
}

#[test]
fn r_3_3_12_an_unknown_field_inside_merge_survives_compaction() {
    // R-3.3.12: a newer version's field inside `merge` is kept verbatim, and its record is never
    // merged into another (a merged record would be written without it).
    let now = ts("2026-11-25T12:00:00Z");
    let t = "2026-10-01T09:00:00Z";
    let mut first = rec(1, t, Actor::Cli, "a.md", Some("0"), Some("1"));
    let mut note = note_at(1);
    note.extra
        .insert("future".into(), serde_json::json!({"kept": [1, 2]}));
    first.merge = Some(Box::new(note));
    let line = first.to_line();
    let back: ChangeRecord = serde_json::from_str(line.trim_end()).unwrap();
    assert_eq!(back, first);
    let second = rec(2, t, Actor::Cli, "a.md", Some("1"), Some("2"));
    let third = rec(3, t, Actor::Cli, "a.md", Some("2"), Some("3"));
    let kept = compact_records(&[back, second, third], now, &Retention::default());
    assert_eq!(kept.len(), 2, "{kept:#?}");
    assert_eq!(kept[0].to_line(), line);
    assert!(line.contains(r#""future":{"kept":[1,2]}"#), "{line}");
}

#[test]
fn r_3_3_12_a_run_back_to_its_start_keeps_its_merge_notes() {
    // R-3.3.12, R-3.4.24: a day's run that ends where it started is dropped, but not when one of
    // its records carries a merge note: one record with the same before and after keeps the
    // notes ("as recommended." (product owner, 2026-11-27);
    // docs/decisions/2026-11-27-the-sync-merge-records-its-losing-values-in-history.md).
    let now = ts("2026-11-25T12:00:00Z");
    let t = "2026-10-01T09:00:00Z";
    // A user edit v0 -> v1, a sync merge this side won (before = after) with its losing values,
    // and an undo of the edit back to v0.
    let edit = rec(1, t, Actor::Cli, "a.md", Some("v0"), Some("v1"));
    let mut merge = rec(2, t, Actor::Cli, "a.md", Some("v1"), Some("v1"));
    merge.merge = Some(Box::new(note_at(7)));
    let mut undo = rec(3, t, Actor::Cli, "a.md", Some("v1"), Some("v0"));
    undo.undoes = Some(edit.id.clone());
    let records = [edit, merge, undo.clone()];
    let kept = compact_records(&records, now, &Retention::default());
    assert_eq!(kept.len(), 1, "{kept:#?}");
    let one = &kept[0];
    assert_eq!(one.merge.as_deref(), Some(&note_at(7)));
    assert_eq!((one.before, one.after), (Some(h("v0")), Some(h("v0"))));
    assert_eq!(
        (one.id.clone(), one.merged, one.undoes.clone()),
        (undo.id, 3, None)
    );
    // A second compaction changes nothing.
    assert_eq!(compact_records(&kept, now, &Retention::default()), kept);
    // Without a note, the same run is still dropped.
    let plain: Vec<_> = records
        .iter()
        .cloned()
        .map(|mut r| {
            r.merge = None;
            r
        })
        .collect();
    assert_eq!(
        compact_records(&plain, now, &Retention::default()),
        Vec::new()
    );
}

#[test]
fn r_3_3_12_a_merged_run_is_no_restore_but_a_lone_restore_stays_one() {
    // R-3.3.12, R-3.10.41: a day's merged record spans many changes, so it does not claim to
    // restore the version its last record brought back; a restore alone in its day keeps it.
    let now = ts("2026-11-25T12:00:00Z");
    let t = "2026-10-01T09:00:00Z";
    let edit = rec(1, t, Actor::Cli, "a.md", Some("v0"), Some("v1"));
    let mut restore = rec(2, t, Actor::Cli, "a.md", Some("v1"), Some("v2"));
    restore.restores = Some(edit.id.clone());
    let kept = compact_records(&[edit.clone(), restore.clone()], now, &Retention::default());
    assert_eq!(kept.len(), 1, "{kept:#?}");
    assert_eq!(
        (kept[0].id.clone(), kept[0].merged, kept[0].restores.clone()),
        (restore.id.clone(), 2, None)
    );
    let mut alone = rec(
        3,
        "2026-10-02T09:00:00Z",
        Actor::Cli,
        "a.md",
        Some("v2"),
        Some("v1"),
    );
    alone.restores = Some(edit.id.clone());
    let kept = compact_records(&[edit, restore, alone.clone()], now, &Retention::default());
    assert_eq!(kept.last(), Some(&alone));
}

#[test]
fn r_3_3_12_compaction_runs_at_most_once_a_day_and_only_when_due() {
    // R-3.3.12: compaction at open runs when the oldest record is past the retention period,
    // and looks at most once a day.
    let (fs, history) = history_with(&[
        rec(
            1,
            "2026-10-01T09:00:00Z",
            Actor::Cli,
            "a.md",
            None,
            Some("1"),
        ),
        rec(
            2,
            "2026-10-01T10:00:00Z",
            Actor::Cli,
            "a.md",
            Some("1"),
            Some("2"),
        ),
    ]);
    let retention = Retention::default();
    // Young history: nothing to do, but the look is noted.
    let early = ts("2026-10-02T00:00:00Z");
    assert_eq!(history.compact_if_due(early, &retention).unwrap(), None);
    let marker = VaultPath::new(COMPACTED_PATH).unwrap();
    assert_eq!(
        fs.read(&marker).unwrap().unwrap(),
        early.to_string().into_bytes()
    );
    // Old enough, but looked less than a day ago: not again.
    let later = ts("2026-11-25T00:00:00Z");
    fs.write_atomic(&marker, ts("2026-11-24T12:00:00Z").to_string().as_bytes())
        .unwrap();
    assert_eq!(history.compact_if_due(later, &retention).unwrap(), None);
    assert_eq!(history.records().unwrap().len(), 2);
    // A day later it runs.
    let report = history
        .compact_if_due(ts("2026-11-25T12:00:00Z"), &retention)
        .unwrap()
        .unwrap();
    assert_eq!((report.records_before, report.records_after), (2, 1));
    // A marker after now (a clock that stepped back) does not stop it for good.
    fs.write_atomic(&marker, b"2099-01-01T00:00:00Z").unwrap();
    assert!(history.compact_if_due(later, &retention).unwrap().is_some());
    // Nor does an unreadable one.
    fs.write_atomic(&marker, b"yesterday").unwrap();
    assert!(history.compact_if_due(later, &retention).unwrap().is_some());
}

#[test]
fn r_3_3_79_claims_are_read_after_where_a_reader_stopped() {
    // R-3.3.79: a list's rows learn which tasks have a claim note from the records added since
    // they last looked; a log rewritten under them (its record before that point changed) is
    // read from the start again.
    let claim = |n: u64, task: &str| {
        let mut r = rec(
            n,
            "2026-11-25T10:00:00Z",
            agent("claude"),
            "a.md",
            Some("a"),
            Some("b"),
        );
        r.claim = Some(Box::new(super::ClaimNote {
            task: crate::ids::TaskId::parse(task).unwrap(),
            action: super::ClaimAction::Claim,
            by: Some("agent:claude".into()),
            instance: None,
            assigned: false,
        }));
        r
    };
    let plain = rec(
        2,
        "2026-11-25T10:01:00Z",
        Actor::Cli,
        "a.md",
        Some("b"),
        Some("c"),
    );
    let (_, history) = history_with(&[claim(1, "t-aaaa"), plain.clone()]);
    history.refresh().unwrap();
    let first = history.claims_after(0, None).unwrap();
    assert_eq!(first.tasks.len(), 1);
    assert_eq!(first.seen, 2);
    assert_eq!(first.last.as_ref(), Some(&plain.id));
    history.append(&claim(3, "t-bbbb")).unwrap();
    history.refresh().unwrap();
    let next = history
        .claims_after(first.seen, first.last.as_ref())
        .unwrap();
    assert_eq!(
        next.tasks,
        vec![crate::ids::TaskId::parse("t-bbbb").unwrap()]
    );
    assert_eq!(next.seen, 3);
    // Not where the reader stopped: start again.
    assert_eq!(history.claims_after(2, Some(&claim(9, "t-cccc").id)), None);
    assert_eq!(history.claims_after(7, first.last.as_ref()), None);
}

#[test]
fn r_3_10_32_a_note_is_followed_forward_to_where_it_is_now() {
    // R-3.3.79, R-3.10.32 (review question Q13,
    // docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md): the reverse
    // of the lineage. The note a record wrote is carried along its later renames and moves; a
    // delete ends it unless a later write at the path writes it again; a file moved onto the
    // path after the delete is another note's; a record that itself removed the note leaves it
    // at its path while nothing took that path since.
    let t = |m: u32| format!("2026-11-25T10:{m:02}:00Z");
    let renamed = |n, m, from: &str, to: &str| renamed(n, &t(m), from, to, "x");
    let records = [
        rec(1, &t(1), Actor::Cli, "a.md", None, Some("o")),
        rec(2, &t(2), Actor::Cli, "a.md", Some("o"), Some("p")),
        renamed(3, 3, "a.md", "b.md"),
        rec(4, &t(4), Actor::Cli, "a.md", None, Some("other")),
        renamed(5, 5, "b.md", "Work/b.md"),
        rec(6, &t(6), Actor::Cli, "d.md", None, Some("d")),
        rec(7, &t(7), Actor::Cli, "d.md", Some("d"), None),
        rec(8, &t(8), Actor::Cli, "e.md", None, Some("e")),
        rec(9, &t(9), Actor::Cli, "e.md", Some("e"), None),
        rec(10, &t(10), Actor::Cli, "e.md", None, Some("again")),
        rec(11, &t(11), Actor::Cli, "f.md", None, Some("f")),
        rec(12, &t(12), Actor::Cli, "f.md", Some("f"), None),
        renamed(13, 13, "g.md", "f.md"),
        rec(14, &t(14), Actor::Cli, "h.md", Some("h"), None),
        rec(15, &t(15), Actor::Cli, "i.md", Some("i"), None),
        renamed(16, 16, "j.md", "i.md"),
    ];
    let (_, history) = history_with(&records);
    let id = |n: usize| records[n - 1].id.clone();
    let now = |path: &str, n| history.note_now(&p(path), &id(n)).unwrap();
    assert_eq!(now("a.md", 2), NoteNow::At(p("Work/b.md")));
    assert_eq!(now("b.md", 3), NoteNow::At(p("Work/b.md")));
    assert_eq!(now("a.md", 4), NoteNow::At(p("a.md")));
    assert_eq!(now("d.md", 6), NoteNow::Deleted);
    assert_eq!(now("e.md", 8), NoteNow::At(p("e.md")));
    assert_eq!(now("f.md", 11), NoteNow::Deleted);
    assert_eq!(now("h.md", 14), NoteNow::At(p("h.md")));
    assert_eq!(now("i.md", 15), NoteNow::Deleted);
    let missing = ChangeId::new(ts(&t(30)), 99);
    assert_eq!(
        history.note_now(&p("a.md"), &missing).unwrap(),
        NoteNow::At(p("a.md"))
    );
    // Each note found forward has the record in its lineage, as of now.
    for (path, n) in [("a.md", 2), ("b.md", 3), ("a.md", 4), ("e.md", 8)] {
        let NoteNow::At(at) = now(path, n) else {
            unreachable!()
        };
        assert!(
            history
                .note_lineage(&at, None)
                .unwrap()
                .iter()
                .any(|r| r.id == id(n)),
            "{path} {n}"
        );
    }
}

/// A log a vault could write: each step (`kind`, a path, another path) creates a file at a
/// free path, modifies or deletes an existing one, or renames one to a free path.
fn valid_log(steps: &[(u8, u8, u8)]) -> Vec<ChangeRecord> {
    let names = ["a.md", "b.md", "W/a.md"];
    let mut exists = [false; 3];
    let mut records = Vec::new();
    for (n, &(kind, x, y)) in steps.iter().enumerate() {
        let (x, y) = (usize::from(x) % 3, usize::from(y) % 3);
        let time = format!("2026-11-25T10:{:02}:{:02}Z", n / 60, n % 60);
        let n = n as u64 + 1;
        let record = match (kind % 4, exists[x]) {
            (0, false) => {
                exists[x] = true;
                rec(n, &time, Actor::Cli, names[x], None, Some("c"))
            }
            (1, true) => rec(n, &time, Actor::Cli, names[x], Some("c"), Some("m")),
            (2, true) => {
                exists[x] = false;
                rec(n, &time, Actor::Cli, names[x], Some("c"), None)
            }
            (3, true) if !exists[y] => {
                exists[x] = false;
                exists[y] = true;
                renamed(n, &time, names[x], names[y], "c")
            }
            _ => continue,
        };
        records.push(record);
    }
    records
}

proptest! {
    #[test]
    fn r_3_10_32_following_a_note_forward_is_the_reverse_of_its_lineage(steps in prop::collection::vec((0u8..4, 0u8..3, 0u8..3), 0..24)) {
        // R-3.3.79, R-3.10.32: the note a record is followed to has that record in its
        // lineage; a note found deleted has it in no lineage of a file that exists now.
        let records = valid_log(&steps);
        let (_, history) = history_with(&records);
        let existing = history.known_paths();
        for r in &records {
            match history.note_now(&r.path, &r.id).unwrap() {
                NoteNow::At(at) => {
                    let lineage = history.note_lineage(&at, None).unwrap();
                    prop_assert!(lineage.iter().any(|l| l.id == r.id), "{:?} at {at:?}", r.id);
                }
                NoteNow::Deleted => {
                    for path in &existing {
                        let lineage = history.note_lineage(path, None).unwrap();
                        prop_assert!(!lineage.iter().any(|l| l.id == r.id), "{:?} in {path:?}", r.id);
                    }
                }
            }
        }
    }
}

#[test]
fn r_3_3_79_a_note_s_lineage_follows_its_renames_and_stops_at_another_file() {
    // R-3.3.79 (assumed 2026-11-29, not confirmed): the records of the note now at a path,
    // across its renames and moves; a file moved away from a path it later had ends the look
    // back, a file created at an old path after the note left it is another note's, and
    // `before` reads the lineage as of an earlier record.
    let t = |m: u32| format!("2026-11-25T10:{m:02}:00Z");
    let renamed = |n, m, from: &str, to: &str| renamed(n, &t(m), from, to, "x");
    let records = [
        rec(1, &t(1), Actor::Cli, "a.md", None, Some("o")),
        renamed(2, 2, "a.md", "old.md"),
        rec(3, &t(3), Actor::Cli, "b.md", None, Some("x")),
        rec(4, &t(4), Actor::Cli, "b.md", Some("x"), Some("y")),
        renamed(5, 5, "b.md", "c.md"),
        rec(6, &t(6), Actor::Cli, "b.md", None, Some("other")),
        rec(7, &t(7), Actor::Cli, "c.md", Some("y"), Some("z")),
        renamed(8, 8, "c.md", "Work/c.md"),
        rec(9, &t(9), Actor::Cli, "elsewhere.md", None, Some("e")),
    ];
    let (_, history) = history_with(&records);
    let ids = |l: Vec<ChangeRecord>| l.into_iter().map(|r| r.id).collect::<Vec<_>>();
    let id = |n: usize| records[n - 1].id.clone();
    assert_eq!(
        ids(history.note_lineage(&p("Work/c.md"), None).unwrap()),
        vec![id(3), id(4), id(5), id(7), id(8)]
    );
    assert_eq!(
        ids(history.note_lineage(&p("b.md"), None).unwrap()),
        vec![id(6)]
    );
    assert_eq!(
        ids(history.note_lineage(&p("c.md"), None).unwrap()),
        Vec::<ChangeId>::new()
    );
    assert_eq!(
        ids(history.note_lineage(&p("c.md"), Some(&id(8))).unwrap()),
        vec![id(3), id(4), id(5), id(7)]
    );
    assert_eq!(
        ids(history.note_lineage(&p("old.md"), None).unwrap()),
        vec![id(1), id(2)]
    );
    let missing = ChangeId::new(ts(&t(30)), 99);
    assert_eq!(
        ids(history
            .note_lineage(&p("Work/c.md"), Some(&missing))
            .unwrap()),
        Vec::<ChangeId>::new()
    );
}

proptest! {
    #[test]
    fn the_index_by_id_and_by_path_agrees_with_a_scan(steps in prop::collection::vec((0u8..4, 0u8..3, 0u8..3), 0..24), split in 0usize..24) {
        // `get` and `last_touching` read an index kept as the log is read; it gives what a scan
        // of every record gives, also when the log is read in two parts.
        let records = valid_log(&steps);
        let split = split.min(records.len());
        let (fs, history) = history_with(&records[..split]);
        history.refresh().unwrap();
        let other = History::new(fs);
        for r in &records[split..] {
            other.append(r).unwrap();
        }
        for r in &records {
            prop_assert_eq!(history.get(&r.id).unwrap().map(|g| g.id), Some(r.id.clone()));
        }
        prop_assert_eq!(history.get(&ChangeId::new(ts("2027-01-01T00:00:00Z"), 999)).unwrap(), None);
        for name in ["a.md", "b.md", "W/a.md", "none.md"] {
            let path = VaultPath::new(name).unwrap();
            let scanned = records.iter().rfind(|r| r.touches(&path));
            prop_assert_eq!(history.last_touching(&path).map(|r| r.id), scanned.map(|r| r.id.clone()));
            prop_assert_eq!(history.last_touching_time(&path), scanned.map(|r| r.time));
        }
    }
}

/// A run of three changes to `a.md` by `agent:claude` on 2026-10-01 (created, done, reopened),
/// its blobs stored; `upto` of them appended.
fn task_run(history: &History, from: usize, upto: usize) {
    const TEXTS: [&str; 3] = [
        "- [ ] Book @id(t-book)\n",
        "- [x] Book @id(t-book)\n",
        "- [ ] Book @id(t-book)\n",
    ];
    for (i, text) in TEXTS.iter().enumerate().take(upto).skip(from) {
        history.store_blob(text.as_bytes()).unwrap();
        let before = i.checked_sub(1).map(|j| TEXTS[j]);
        let time = format!("2026-10-01T0{i}:00:00Z");
        history
            .append(&rec(
                i as u64,
                &time,
                agent("claude"),
                "a.md",
                before,
                Some(text),
            ))
            .unwrap();
    }
}

fn kept_buckets(fs: &MemoryFs) -> Option<Buckets> {
    fs.read(&fixed(BUCKETS_PATH))
        .unwrap()
        .and_then(|bytes| Buckets::from_bytes(&bytes))
}

#[test]
fn r_3_2_39_compaction_without_kept_buckets_computes_none() {
    // R-3.2.39: a vault whose stats were never asked for pays nothing at compaction.
    let (fs, history) = history_with(&[]);
    task_run(&history, 0, 3);
    let report = history
        .compact(ts("2026-11-25T00:00:00Z"), &Retention::default())
        .unwrap();
    assert_eq!(report.records_after, 1);
    assert_eq!(kept_buckets(&fs), None);
}

#[test]
fn r_3_2_39_compaction_brings_kept_buckets_up_to_date_before_merging() {
    // R-3.2.39: buckets kept in the file are advanced to the last record before the merge.
    let (fs, history) = history_with(&[]);
    fs.write_atomic(&fixed(BUCKETS_PATH), &Buckets::default().to_bytes())
        .unwrap();
    task_run(&history, 0, 3);
    let last = history.records().unwrap().last().unwrap().id.clone();
    history
        .compact(ts("2026-11-25T00:00:00Z"), &Retention::default())
        .unwrap();
    let b = kept_buckets(&fs).unwrap();
    assert_eq!(b.through.map(|m| m.id), Some(last));
    let day = &b.days[&jiff::civil::date(2026, 10, 1)]["agent:claude"];
    assert_eq!(
        (day.changes, day.created, day.completed, day.reopened),
        (3, 1, 1, 1)
    );
}

#[test]
fn r_3_2_39_buckets_held_in_memory_follow_another_process_compaction() {
    // R-3.2.39 (regression): a process holding buckets through a record that another process's
    // compaction merged away read them again from the file, not from its own copy, so nothing
    // was counted twice.
    let (fs, app) = history_with(&[]);
    task_run(&app, 0, 2);
    let none = |_: &VaultPath| false;
    app.buckets("", &none).unwrap();
    task_run(&app, 2, 3);
    let cli = History::new(fs.clone());
    cli.compact(ts("2026-11-25T00:00:00Z"), &Retention::default())
        .unwrap();
    let compacted = kept_buckets(&fs).unwrap();
    assert_eq!(*app.buckets("", &none).unwrap(), compacted);
    let day = &compacted.days[&jiff::civil::date(2026, 10, 1)]["agent:claude"];
    assert_eq!((day.changes, day.completed), (3, 1));
}

#[test]
fn r_3_2_39_compaction_never_reads_an_attachment_to_bring_buckets_up_to_date() {
    // R-3.2.39 (regression): compaction's catch-up judged every touched file by its front
    // matter, so it read and parsed each attachment in full; a file that is not markdown is
    // judged by its path only, as `Index::tasks_hidden` does.
    let fs = Arc::new(crate::vault::TestFs::default());
    let history = History::new(fs.clone());
    fs.write_atomic(&fixed(BUCKETS_PATH), &Buckets::default().to_bytes())
        .unwrap();
    let photo = p("photo.png");
    fs.write_atomic(&photo, &[0xff, 0xd8, 0xff, 0x00]).unwrap();
    let note = p("a.md");
    fs.write_atomic(&note, b"# A\n").unwrap();
    for (n, path) in [(0, "photo.png"), (1, "a.md")] {
        history
            .append(&rec(
                n,
                "2026-10-01T10:00:00Z",
                agent("claude"),
                path,
                None,
                Some("x"),
            ))
            .unwrap();
    }
    history
        .compact(ts("2026-11-25T00:00:00Z"), &Retention::default())
        .unwrap();
    let read = fs.read_paths.lock().unwrap().clone();
    assert!(!read.contains(&photo), "{read:?}");
    assert!(read.contains(&note), "a note is still read: {read:?}");
    let b = Buckets::from_bytes(&fs.read(&fixed(BUCKETS_PATH)).unwrap().unwrap()).unwrap();
    assert_eq!(
        b.days[&jiff::civil::date(2026, 10, 1)]["agent:claude"].changes,
        2
    );
}

#[test]
fn r_3_2_42_compaction_never_changes_the_scorecards_tables() {
    // R-3.2.42, R-3.2.43: the lifecycles and agent day counts are absorbed before compaction
    // merges the day's records, and stay as they were after it.
    let (fs, history) = history_with(&[]);
    let none = |_: &VaultPath| false;
    task_run(&history, 0, 3);
    let before = history.buckets("", &none).unwrap().scorecards.clone();
    let life = &before.tasks["t-book"];
    assert_eq!(life.events.len(), 3);
    assert_eq!(
        before.days[&jiff::civil::date(2026, 10, 1)]["claude"].lines_added,
        3
    );
    let report = history
        .compact(ts("2026-11-25T00:00:00Z"), &Retention::default())
        .unwrap();
    assert_eq!(report.records_after, 1);
    assert_eq!(kept_buckets(&fs).unwrap().scorecards, before);
    assert_eq!(history.buckets("", &none).unwrap().scorecards, before);
}

#[test]
fn r_3_2_43_a_version_that_fails_to_read_once_is_absorbed_on_the_next_call() {
    // R-3.2.42, R-3.2.43 (regression): a blob read that failed once counted as no text, and
    // the record was absorbed without its events, lines and lint, for good. Absorbing now stops
    // at its record, and the next call absorbs it.
    let fs = Arc::new(crate::vault::TestFs::default());
    let history = History::new(fs.clone());
    task_run(&history, 0, 3);
    let none = |_: &VaultPath| false;
    let (_, clean) = history_with(&history.records().unwrap());
    for text in ["- [ ] Book @id(t-book)\n", "- [x] Book @id(t-book)\n"] {
        clean.store_blob(text.as_bytes()).unwrap();
    }
    let whole = clean.buckets("", &none).unwrap();
    *fs.fail.lock().unwrap() = Some(blob_path(&h("- [x] Book @id(t-book)\n")));
    let first = history.buckets("", &none).unwrap();
    let records = history.records().unwrap();
    assert_eq!(
        first.through.as_ref().map(|m| &m.id),
        Some(&records[0].id),
        "stopped before the record it could not read"
    );
    assert_eq!(*history.buckets("", &none).unwrap(), *whole);
    assert_eq!(
        whole.scorecards.days[&jiff::civil::date(2026, 10, 1)]["claude"].lines_added,
        3
    );
}

#[test]
fn r_3_2_43_a_version_that_never_reads_is_taken_as_gone_after_a_bound() {
    // R-3.2.42, R-3.2.43, E9 (regression): absorbing stopped at a record whose version could
    // not be read and tried it again on the next call, for good when the blob stayed
    // unreadable, so the stats stayed frozen and nothing said so. After `READ_ATTEMPTS` calls
    // it counts as gone (no text, as a pruned blob), absorbing goes past it, and one warning
    // is logged.
    let fs = Arc::new(crate::vault::TestFs::default());
    let history = History::new(fs.clone());
    task_run(&history, 0, 3);
    let none = |_: &VaultPath| false;
    let records = history.records().unwrap();
    *fs.fail_always.lock().unwrap() = Some(blob_path(&h("- [x] Book @id(t-book)\n")));
    let logs = test_support::LogBuffer::default();
    let writer = logs.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || writer.clone())
        .finish();
    tracing::subscriber::with_default(subscriber, || {
        for attempt in 1..=super::READ_ATTEMPTS {
            let b = history.buckets("", &none).unwrap();
            assert_eq!(
                b.through.as_ref().map(|m| &m.id),
                Some(&records[0].id),
                "call {attempt} still waits for the version"
            );
        }
        let b = history.buckets("", &none).unwrap();
        assert_eq!(
            b.through.as_ref().map(|m| &m.id),
            records.last().map(|r| &r.id),
            "absorbed past the version that stays unreadable"
        );
        assert_eq!(
            b.days[&jiff::civil::date(2026, 10, 1)]["agent:claude"].changes,
            3
        );
        history.buckets("", &none).unwrap();
    });
    test_support::assert_one_warning(
        &logs.text(),
        "a history version could not be read, the stats count it as gone",
    );
}

proptest! {
    /// R-3.3.88 (2026-12-09: the agents are kept as the records are read, not found by a pass
    /// over the whole log on every Agents listing): whatever another process appends, in any
    /// pieces, and when the log is rewritten under the reader (a compaction keeping some
    /// records), each agent's newest change is what a pass over the records finds; and
    /// [`History::count`] counts as a pass does.
    #[test]
    fn r_3_3_88_the_agents_kept_equal_a_pass_over_the_records(
        steps in prop::collection::vec((0u8..3, 0usize..4, 0i64..100_000, any::<bool>()), 0..30),
    ) {
        let fs = Arc::new(MemoryFs::new());
        let history = History::new(fs.clone());
        let actors = [agent("claude"), agent("Claude"), agent("bot"), Actor::App];
        let mut written: Vec<ChangeRecord> = Vec::new();
        for (n, (kind, who, secs, read)) in steps.into_iter().enumerate() {
            let time = ts("2026-11-01T00:00:00Z") + SignedDuration::from_secs(secs);
            match kind {
                // Rewritten underneath (a compaction by another process): every other record kept.
                0 if !written.is_empty() => {
                    written = written.iter().step_by(2).cloned().collect();
                    let text: String = written.iter().flat_map(|r| [r.to_line(), "\n".to_owned()]).collect();
                    fs.write_atomic(&log_path(), text.as_bytes()).unwrap();
                }
                _ => {
                    let mut r = rec(n as u64, "2026-11-01T00:00:00Z", actors[who].clone(), "a.md", None, Some("x"));
                    r.time = time;
                    r.id = ChangeId::new(time, n as u64);
                    fs.append(&log_path(), format!("{}\n", r.to_line()).as_bytes()).unwrap();
                    written.push(r);
                }
            }
            if !read {
                continue;
            }
            let mut expected: BTreeMap<String, Timestamp> = BTreeMap::new();
            for r in history.records().unwrap() {
                if let Actor::Agent(name) = &r.actor {
                    let at = expected.entry(name.clone()).or_insert(r.time);
                    *at = (*at).max(r.time);
                }
            }
            prop_assert_eq!(history.agents().unwrap(), expected);
            let apps = history.records().unwrap().iter().filter(|r| r.actor == Actor::App).count();
            prop_assert_eq!(history.count(|r| r.actor == Actor::App).unwrap(), apps);
        }
    }
}
