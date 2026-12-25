// SPDX-License-Identifier: AGPL-3.0-or-later
//! A live co-editing session's writes (R-3.6.177; docs/proposals/app-sync.md §Q16 (a)): each
//! names the session and everyone else whose typing went into it, the Changes feed carries
//! both, and the session's changes are undone as a whole.

use super::*;

fn sam() -> Actor {
    Actor::User("sam".into())
}

fn bo() -> Actor {
    Actor::User("bo".into())
}

/// The app writes `text` to `n.md` over `expected` as session `id`'s writer, with `coauthors`.
fn live(
    s: &mut Session,
    expected: ContentHash,
    text: &str,
    id: &str,
    coauthors: Vec<Actor>,
    actor: &Actor,
) -> Result<ApplyResult, crate::session::ApiError> {
    s.apply_ops(
        &[Op::WriteLiveNote {
            vault: "v1".into(),
            path: vp("n.md"),
            expected: Some(expected),
            text: text.into(),
            session: id.into(),
            coauthors,
        }],
        actor,
    )
}

fn hash(s: &Session) -> ContentHash {
    s.read_note(&vp("n.md")).unwrap().hash
}

fn text(s: &Session) -> String {
    s.read_note(&vp("n.md")).unwrap().text
}

fn feed(s: &Session) -> Vec<ChangeEntry> {
    s.history(&HistoryFilter {
        path: Some(vp("n.md")),
        ..HistoryFilter::default()
    })
    .unwrap()
}

#[test]
fn r_3_6_177_a_session_s_writes_name_its_coauthors_and_session() {
    let (mut s, _) = session(&[("n.md", "# N\n\nOne\n")]);
    let first = hash(&s);
    // Each co-author once, sorted; the writer's own typing is not a co-author's.
    live(
        &mut s,
        first,
        "# N\n\nOne\nTwo\n",
        "s-1",
        vec![sam(), bo(), sam()],
        &APP,
    )
    .unwrap();
    let second = hash(&s);
    live(
        &mut s,
        second,
        "# N\n\nOne\nTwo\nThree\n",
        "s-1",
        vec![sam()],
        &APP,
    )
    .unwrap();
    let third = hash(&s);
    write_n_from(&mut s, third, "# N\n\nOne\nTwo\nThree\nFour\n");
    let entries = feed(&s);
    let shown: Vec<(Vec<Actor>, Option<&str>)> = entries
        .iter()
        .map(|e| (e.coauthors.clone(), e.session.as_deref()))
        .collect();
    assert_eq!(
        shown[..3],
        [
            (Vec::new(), None),
            (vec![sam()], Some("s-1")),
            (vec![bo(), sam()], Some("s-1")),
        ]
    );
    // History itself keeps them (the feed reads them from there).
    let records = s.vault.history().records().unwrap();
    let last_live = &records[records.len() - 2];
    assert_eq!(last_live.coauthors, vec![sam()]);
    assert_eq!(last_live.session.as_deref(), Some("s-1"));
    assert!(
        last_live
            .to_line()
            .contains(r#""coauthors":["user:sam"],"session":"s-1""#)
    );
    // The entry's JSON says both for the app; a change outside a session says none.
    let json = serde_json::to_value(&entries[0]).unwrap();
    assert_eq!(json["coauthors"], serde_json::json!([]));
    assert_eq!(json["session"], serde_json::Value::Null);
    let json = serde_json::to_value(&entries[1]).unwrap();
    assert_eq!(json["coauthors"], serde_json::json!(["user:sam"]));
    assert_eq!(json["session"], "s-1");
}

#[test]
fn r_3_6_177_a_session_is_undone_as_a_whole() {
    let (mut s, _) = session(&[("n.md", "# N\n\nOne\n")]);
    let first = hash(&s);
    live(&mut s, first, "# N\n\nOne\nTwo\n", "s-1", vec![sam()], &APP).unwrap();
    let second = hash(&s);
    live(
        &mut s,
        second,
        "# N\n\nOne\nTwo\nThree\n",
        "s-1",
        vec![sam()],
        &APP,
    )
    .unwrap();
    let ids: Vec<String> = feed(&s)
        .iter()
        .filter(|e| e.session.as_deref() == Some("s-1"))
        .map(|e| e.id.to_string())
        .collect();
    assert_eq!(ids.len(), 2);
    let report = s.undo_changes(&ids, &APP, false).unwrap();
    assert_eq!(report.undone.len(), 2, "{report:?}");
    assert!(report.skipped.is_empty(), "{report:?}");
    assert_eq!(text(&s), "# N\n\nOne\n");
    // The undos are the app's own changes, not the session's.
    assert!(feed(&s)[0].session.is_none());
}

#[test]
fn r_3_6_177_a_merged_session_write_names_the_session_and_an_outside_version_does_not() {
    let (mut s, fs) = session(&[("n.md", "# N\n\nOne\nTwo\n")]);
    let read = hash(&s);
    // Another program changes the note after the writer read it.
    fs.write_atomic(&vp("n.md"), b"# N\n\nZero\nOne\nTwo\n")
        .unwrap();
    live(
        &mut s,
        read,
        "# N\n\nOne\nTwo\nThree\n",
        "s-2",
        vec![sam()],
        &APP,
    )
    .unwrap();
    assert_eq!(text(&s), "# N\n\nZero\nOne\nTwo\nThree\n");
    let records = s.vault.history().records().unwrap();
    let [.., outside, merged] = &records[..] else {
        panic!("two records expected: {records:?}");
    };
    assert_eq!(outside.actor, Actor::External);
    assert!(outside.coauthors.is_empty() && outside.session.is_none());
    assert_eq!(merged.coauthors, vec![sam()]);
    assert_eq!(merged.session.as_deref(), Some("s-2"));
    // The session's say ends with its write: the next write is no session's.
    let now = hash(&s);
    write_n_from(&mut s, now, "# N\n\nZero\nOne\n");
    let last = s.vault.history().records().unwrap().pop().unwrap();
    assert!(last.coauthors.is_empty() && last.session.is_none());
}

#[test]
fn r_3_6_177_coauthors_are_people_and_a_session_has_an_id_of_its_form() {
    let (mut s, _) = session(&[("n.md", "# N\n")]);
    let read = hash(&s);
    let before = s.vault.history().records().unwrap().len();
    for (id, coauthors) in [
        ("s-1", vec![Actor::Agent("claude".into())]),
        ("s-1", vec![Actor::Device("laptop".into())]),
        ("a b", vec![sam()]),
        ("", Vec::new()),
    ] {
        let err = live(&mut s, read, "# N\nx\n", id, coauthors, &APP).unwrap_err();
        assert_eq!(err.code, "invalid", "{err:?}");
    }
    // The refusal of an agent co-author says sessions take people only, never that an agent
    // could be one (R-3.9.14: only a merge names an agent).
    let err = live(
        &mut s,
        read,
        "# N\nx\n",
        "s-1",
        vec![Actor::Agent("claude".into())],
        &APP,
    )
    .unwrap_err();
    assert_eq!(
        err.message,
        "a co-author in a live session is a person, user:<id>; agents never join a session"
    );
    assert_eq!(s.vault.history().records().unwrap().len(), before);
    assert_eq!(text(&s), "# N\n");
    // An agent never takes part in a session: its write records none of it.
    live(
        &mut s,
        read,
        "# N\nx\n",
        "s-1",
        vec![sam()],
        &Actor::Agent("bot".into()),
    )
    .unwrap();
    let last = s.vault.history().records().unwrap().pop().unwrap();
    assert!(last.coauthors.is_empty() && last.session.is_none());
}
