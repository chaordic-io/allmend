// SPDX-License-Identifier: AGPL-3.0-or-later
//! Tests for `members.json` (R-3.1.82, R-3.1.83).

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use proptest::prelude::*;

use super::*;

/// The case table both handle rules are checked against (`allmend-server` reads it too).
pub const CASES: &str = include_str!("person_handles.txt");

/// The table's cases: each handle and whether it is accepted.
fn cases() -> Vec<(String, bool)> {
    CASES
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| (l[2..].to_owned(), l.starts_with('+')))
        .collect()
}

const CANONICAL: &str = "{\n  \"version\": 1,\n  \"members\": [\n    {\"handle\": \"lee\", \"name\": \"Lee Chen\", \"kind\": \"person\"},\n    {\"handle\": \"sam\", \"name\": \"Sam Meier\", \"kind\": \"person\", \"note\": \"x\"}\n  ],\n  \"zeta\": true\n}\n";

// R-3.1.83: the shared case table.
#[test]
fn r_3_1_83_the_handle_rule_follows_the_shared_table() {
    let cases = cases();
    assert!(cases.len() > 15);
    for (handle, ok) in cases {
        assert_eq!(PersonHandle::parse(&handle).is_some(), ok, "{handle:?}");
    }
}

// R-3.1.83
#[test]
fn r_3_1_83_a_collaborator_is_never_a_token_key() {
    assert_eq!(collaborator_handle("due"), Err(HandleProblem::TokenKey));
    assert_eq!(collaborator_handle("assign"), Err(HandleProblem::TokenKey));
    assert_eq!(collaborator_handle("Sam"), Err(HandleProblem::Invalid));
    assert_eq!(collaborator_handle("sam").unwrap().as_str(), "sam");
}

// R-3.1.83
#[test]
fn r_3_1_83_default_handles_come_from_the_name() {
    let none = |_: &str| false;
    let h = |n: &str| default_handle(n, none).as_str().to_owned();
    assert_eq!(h("Lee Chen"), "lee-chen");
    assert_eq!(h("Zoë"), "zoe");
    assert_eq!(h("  Ana-María  López "), "ana-maria-lopez");
    assert_eq!(h("李"), "person");
    assert_eq!(h("Due"), "due-2");
    assert_eq!(h(&"a".repeat(40)).len(), 28);
    assert_eq!(h("__x"), "x");
    let taken = |t: &str| ["sam", "sam-2"].contains(&t);
    assert_eq!(default_handle("Sam", taken).as_str(), "sam-3");
}

// R-3.1.82
#[test]
fn r_3_1_82_the_canonical_form_round_trips_and_keeps_unknown_fields() {
    let file = MembersFile::parse(Some(CANONICAL)).unwrap();
    assert_eq!(file.to_text(), CANONICAL);
    let (members, skipped) = file.members();
    assert_eq!(skipped, []);
    assert_eq!(
        members
            .iter()
            .map(|m| m.handle.as_str())
            .collect::<Vec<_>>(),
        ["lee", "sam"]
    );
    assert_eq!(members[1].name.as_deref(), Some("Sam Meier"));
    // An empty list.
    let empty = MembersFile::default().to_text();
    assert_eq!(empty, "{\n  \"version\": 1,\n  \"members\": []\n}\n");
    assert_eq!(MembersFile::parse(Some(&empty)).unwrap().to_text(), empty);
}

// R-3.1.82: a change touches only its own line.
#[test]
fn r_3_1_82_a_change_touches_only_its_own_line() {
    let mut file = MembersFile::parse(Some(CANONICAL)).unwrap();
    file.rename("lee", "Lee C.").unwrap();
    let after = file.to_text();
    let changed: Vec<(&str, &str)> = CANONICAL
        .lines()
        .zip(after.lines())
        .filter(|(a, b)| a != b)
        .collect();
    assert_eq!(changed.len(), 1, "{after}");
    assert!(changed[0].1.contains("Lee C."));
    // Adding one in the middle inserts one line.
    let mut file = MembersFile::parse(Some(CANONICAL)).unwrap();
    assert_eq!(file.add(None, "Mia").unwrap(), "mia");
    let after = file.to_text();
    assert_eq!(after.lines().count(), CANONICAL.lines().count() + 1);
    assert!(
        after.contains("\n    {\"handle\": \"mia\", \"name\": \"Mia\", \"kind\": \"person\"},\n")
    );
    // Removing it gives the file back.
    file.remove("mia").unwrap();
    assert_eq!(file.to_text(), CANONICAL);
}

// R-3.1.82: reading is forgiving.
#[test]
fn r_3_1_82_reading_is_forgiving() {
    assert_eq!(read_members(None), MembersRead::default());
    for bad in [
        "not json",
        "[]",
        "{\"members\": []}",
        "{\"version\": 1, \"members\": 3}",
    ] {
        let r = read_members(Some(bad));
        assert!(r.damaged.is_some(), "{bad}");
        assert!(r.members.is_empty() && r.exists);
    }
    let newer = read_members(Some("{\"version\": 2, \"members\": []}"));
    assert_eq!(
        newer.damaged.as_deref(),
        Some("written by a newer version (version 2)")
    );
    let r = read_members(Some(
        "{\"version\": 1, \"members\": [{\"handle\": \"Sam\"}, 3, {\"handle\": \"lee\", \"name\": \" x\"}, {\"handle\": \"lee\"}], \"as_of\": \"2026-12-01T10:00:00Z\"}",
    ));
    assert_eq!(r.damaged, None);
    assert_eq!(
        r.members,
        vec![Member {
            handle: "lee".into(),
            name: None,
            role: None
        }]
    );
    assert_eq!(
        r.skipped.iter().map(|s| s.index).collect::<Vec<_>>(),
        [0, 1, 3]
    );
    assert_eq!(r.as_of.as_deref(), Some("2026-12-01T10:00:00Z"));
}

// R-3.1.82: entries this core can't use are kept on write.
#[test]
fn r_3_1_82_skipped_entries_are_kept_on_write() {
    let text = "{\"version\": 1, \"members\": [{\"handle\": \"Sam\"}, 3]}";
    let mut file = MembersFile::parse(Some(text)).unwrap();
    file.add(Some("lee"), "Lee").unwrap();
    let out = file.to_text();
    // R-3.1.82: entries without a valid handle (`Sam` breaks the rule) go last, in file order.
    assert_eq!(
        out,
        "{\n  \"version\": 1,\n  \"members\": [\n    {\"handle\": \"lee\", \"name\": \"Lee\", \"kind\": \"person\"},\n    {\"handle\": \"Sam\"},\n    3\n  ]\n}\n"
    );
}

// R-3.10.46: the refusals name their field.
#[test]
fn r_3_10_46_edits_refuse_with_the_field() {
    let mut file = MembersFile::parse(Some(CANONICAL)).unwrap();
    let e = file.add(Some("Lee"), "Lee").unwrap_err();
    assert_eq!(
        (e.field(), e.clone()),
        (
            Some("handle"),
            MembersEditError::InvalidHandle("Lee".into())
        )
    );
    assert_eq!(
        file.add(Some("lee"), "Lee").unwrap_err(),
        MembersEditError::Taken("lee".into())
    );
    assert_eq!(
        file.add(Some("p"), "P").unwrap_err(),
        MembersEditError::TokenKey("p".into())
    );
    let e = file.add(None, " Lee").unwrap_err();
    assert_eq!(
        (e.field(), e),
        (Some("name"), MembersEditError::InvalidName)
    );
    assert_eq!(
        file.add(None, "two\nlines").unwrap_err(),
        MembersEditError::InvalidName
    );
    assert_eq!(
        file.rename("zed", "Zed").unwrap_err(),
        MembersEditError::Missing("zed".into())
    );
    assert_eq!(
        file.remove("zed").unwrap_err(),
        MembersEditError::Missing("zed".into())
    );
    assert_eq!(file.to_text(), CANONICAL);
}

fn a_name() -> impl Strategy<Value = String> {
    "[A-Za-zÀ-ÿ李 .'-]{1,40}".prop_filter("a display name", |n| valid_name(n))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    // R-3.1.83: the default handle is always valid, a collaborator's, and free.
    #[test]
    fn r_3_1_83_default_handles_are_valid_and_unique(name in "\\PC{0,60}", taken in prop::collection::btree_set("[a-z]{1,4}(-[2-4])?", 0..30)) {
        let h = default_handle(&name, |t| taken.contains(t));
        prop_assert!(collaborator_handle(h.as_str()).is_ok(), "{:?}", h);
        prop_assert!(!taken.contains(h.as_str()));
    }

    // R-3.1.82: any list of valid entries round-trips through the canonical form, whatever
    // order they were added in, and reads back as added.
    #[test]
    fn r_3_1_82_any_list_round_trips(names in prop::collection::vec(a_name(), 0..12)) {
        let mut file = MembersFile::default();
        let mut added = Vec::new();
        for n in &names {
            added.push((file.add(None, n).unwrap(), n.clone()));
        }
        let text = file.to_text();
        let back = MembersFile::parse(Some(&text)).unwrap();
        prop_assert_eq!(back.to_text(), text.clone());
        let (members, skipped) = back.members();
        prop_assert!(skipped.is_empty());
        added.sort();
        let read: Vec<(String, String)> = members.into_iter().map(|m| (m.handle, m.name.unwrap())).collect();
        prop_assert_eq!(read, added);
        // One entry per line.
        prop_assert_eq!(text.lines().count(), if names.is_empty() { 4 } else { 5 + names.len() });
    }
}

/// A JSON value an entry or a top-level field may hold: scalars and small lists.
fn a_json_value() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        "\\PC{0,8}".prop_map(Value::from),
    ];
    leaf.prop_recursive(2, 8, 4, |inner| {
        prop::collection::vec(inner, 0..4).prop_map(Value::Array)
    })
}

/// Any entry a hand-edited members file may hold: an object with a valid, invalid, missing or
/// non-string handle and unknown keys, or no object at all.
fn an_entry() -> impl Strategy<Value = Value> {
    let handle = prop_oneof![
        "[a-z0-9][a-z0-9_-]{0,6}".prop_map(|h| Some(Value::from(h))),
        "[A-Za-z :.]{0,6}".prop_map(|h| Some(Value::from(h))),
        any::<i64>().prop_map(|n| Some(Value::from(n))),
        Just(None),
    ];
    let object = (
        handle,
        prop::option::of("\\PC{0,10}"),
        prop::collection::btree_map("[a-z_]{1,6}", a_json_value(), 0..3),
    )
        .prop_map(|(handle, name, extra)| {
            let mut fields: Map<String, Value> = extra.into_iter().collect();
            if let Some(name) = name {
                fields.insert("name".to_owned(), Value::from(name));
            }
            if let Some(handle) = handle {
                fields.insert("handle".to_owned(), handle);
            }
            Value::Object(fields)
        });
    prop_oneof![4 => object, 1 => a_json_value()]
}

/// The entries as a sorted list of their JSON, to compare as a multiset.
fn sorted_json(entries: &[Value]) -> Vec<String> {
    let mut out: Vec<String> = entries.iter().map(Value::to_string).collect();
    out.sort();
    out
}

/// The usable members, by handle.
fn usable(file: &MembersFile) -> Vec<Member> {
    let mut out = file.members().0;
    out.sort_by(|a, b| a.handle.cmp(&b.handle));
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    // R-3.1.82: whatever a hand-edited file holds (invalid, missing or non-string handles,
    // duplicates, entries that are no object, unknown keys in an entry or at the top), writing
    // it canonically is idempotent, keeps every entry and every unknown field as it was, and
    // reads back the same usable members.
    #[test]
    fn r_3_1_82_any_file_canonicalises_without_loss(
        mut entries in prop::collection::vec(an_entry(), 0..10),
        dup in any::<prop::sample::Index>(),
        extra in prop::collection::btree_map("[a-z_]{1,6}", a_json_value(), 0..3),
    ) {
        // A duplicate of one entry, so the earlier-wins rule is exercised.
        if !entries.is_empty() {
            let copy = entries[dup.index(entries.len())].clone();
            entries.push(copy);
        }
        let mut top: Map<String, Value> = extra
            .into_iter()
            .filter(|(k, _)| k != "version" && k != "members")
            .collect();
        top.insert("version".to_owned(), Value::from(MEMBERS_VERSION));
        top.insert("members".to_owned(), Value::Array(entries.clone()));
        let original = Value::Object(top.clone()).to_string();
        let file = MembersFile::parse(Some(&original)).unwrap();
        let text = file.to_text();
        let back = MembersFile::parse(Some(&text)).unwrap();
        prop_assert_eq!(back.to_text(), text.clone(), "not idempotent");
        prop_assert_eq!(sorted_json(&back.entries), sorted_json(&entries));
        top.remove("version");
        top.remove("members");
        prop_assert_eq!(&back.extra, &top);
        prop_assert_eq!(usable(&back), usable(&file));
    }
}

// R-3.1.82: the member cache, replaced in full from the server's list, is written canonically:
// each member a person with their role, `as_of` after the list.
#[test]
fn r_3_1_82_the_member_cache_is_the_server_s_list() {
    let file = MembersFile::from_server(
        [
            ("sam", Some("editor")),
            ("ana", Some("owner")),
            ("lee", None),
        ],
        "2026-12-22T10:00:00Z",
    );
    assert_eq!(
        file.to_text(),
        "{\n  \"version\": 1,\n  \"members\": [\n    {\"handle\": \"ana\", \"kind\": \"person\", \"role\": \"owner\"},\n    {\"handle\": \"lee\", \"kind\": \"person\"},\n    {\"handle\": \"sam\", \"kind\": \"person\", \"role\": \"editor\"}\n  ],\n  \"as_of\": \"2026-12-22T10:00:00Z\"\n}\n"
    );
    let read = read_members(Some(&file.to_text()));
    assert_eq!(read.as_of.as_deref(), Some("2026-12-22T10:00:00Z"));
    assert_eq!(
        read.members
            .iter()
            .map(|m| (m.handle.as_str(), m.role.as_deref()))
            .collect::<Vec<_>>(),
        [
            ("ana", Some("owner")),
            ("lee", None),
            ("sam", Some("editor"))
        ]
    );
    // An empty list is a cache all the same: the server was asked, and no one is a member.
    let empty = read_members(Some(
        &MembersFile::from_server([], "2026-12-22T10:00:00Z").to_text(),
    ));
    assert!(empty.exists && empty.damaged.is_none() && empty.members.is_empty());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    // R-3.1.82: any member list the server gives (valid handles, unique as the server keeps
    // them) reads back from the cache as given, and its text round-trips.
    #[test]
    fn r_3_1_82_any_server_list_reads_back_from_the_cache(
        listed in prop::collection::btree_map(
            "[a-z0-9][a-z0-9_-]{0,31}",
            prop::option::of(prop_oneof![Just("owner"), Just("editor"), Just("viewer")]),
            0..12,
        ),
    ) {
        let text = MembersFile::from_server(listed.iter().map(|(h, r)| (h.as_str(), *r)), "2026-12-22T10:00:00Z").to_text();
        prop_assert_eq!(MembersFile::parse(Some(&text)).unwrap().to_text(), text.clone());
        let read = read_members(Some(&text));
        prop_assert!(read.skipped.is_empty());
        let back: Vec<(String, Option<String>)> = read.members.into_iter().map(|m| (m.handle, m.role)).collect();
        let given: Vec<(String, Option<String>)> = listed.into_iter().map(|(h, r)| (h, r.map(str::to_owned))).collect();
        prop_assert_eq!(back, given);
    }
}
