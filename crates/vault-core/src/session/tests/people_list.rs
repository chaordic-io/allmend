// SPDX-License-Identifier: AGPL-3.0-or-later
//! The people list (R-3.10.45, R-3.10.46; docs/proposals/people-and-agents-list.md): whom a
//! task can be assigned to, from the collaborators file, the member cache, the agents and the
//! handles in use; and the writes of `.allmend/members.json` and of a connected agent's table.

use std::fmt::Write as _;

use proptest::prelude::*;

use super::*;
use crate::history::{ChangeFilter, ChangeOp};
use crate::session::api::{PersonKind, PersonSource};
use crate::vault::members::{MEMBERS_CACHE_PATH, MEMBERS_PATH, REMOTE_PATH};
use crate::vault::{AgentChange, KeyChange};

const TASKS: &str = "# Inbox\n\
- [ ] Plan @assign(Sam) @id(t-plan)\n\
- [ ] Draft @assign(agent:claude) @assign(lee) @id(t-draft)\n\
- [ ] Review @assign(old) @id(t-review)\n\
- [x] Shipped @assign(agent:bot) @done(2026-11-20) @id(t-ship)\n";

const FILE: &str = "{\n  \"version\": 1,\n  \"members\": [\n    {\"handle\": \"lee\", \"name\": \"Lee Chen\", \"kind\": \"person\"},\n    {\"handle\": \"sam\", \"name\": \"Sam Meier\", \"kind\": \"person\"}\n  ]\n}\n";

fn put(fs: &MemoryFs, path: &str, text: &str) {
    fs.write_atomic(&vp(path), text.as_bytes()).unwrap();
}

fn read(fs: &MemoryFs, path: &str) -> Option<String> {
    fs.read(&vp(path))
        .unwrap()
        .map(|b| String::from_utf8(b).unwrap())
}

fn handles(list: &[Person]) -> Vec<&str> {
    list.iter().map(|p| p.handle.as_str()).collect()
}

fn find<'a>(list: &'a [Person], handle: &str) -> &'a Person {
    list.iter()
        .find(|p| p.handle == handle)
        .unwrap_or_else(|| panic!("no {handle} in {list:?}"))
}

// R-3.10.45: a local vault's collaborators, its agents and the handles in use, in that order,
// case folded as `assign:` folds it.
#[test]
fn r_3_10_45_people_come_from_the_file_the_agents_and_the_handles_in_use() {
    let (s, fs) = session(&[("Inbox.md", TASKS)]);
    put(&fs, MEMBERS_PATH, FILE);
    s.vault()
        .edit_agent(
            "claude",
            &AgentChange {
                label: KeyChange::Set("Claude Code".into()),
                ..AgentChange::default()
            },
            &APP,
        )
        .unwrap();
    let list = s.people().unwrap();
    assert_eq!(
        handles(&list),
        ["lee", "sam", "agent:claude", "agent:bot", "old"]
    );
    let sam = find(&list, "sam");
    assert_eq!(sam.name.as_deref(), Some("Sam Meier"));
    assert_eq!(sam.sources, [PersonSource::Collaborator]);
    // `@assign(Sam)` is sam's.
    assert_eq!(sam.open_tasks, 1);
    assert!(!sam.former);
    let claude = find(&list, "agent:claude");
    assert_eq!(
        (claude.kind, claude.name.as_deref(), claude.open_tasks),
        (PersonKind::Agent, Some("Claude Code"), 1)
    );
    assert_eq!(
        claude.sources,
        [PersonSource::AgentConfig, PersonSource::InUse]
    );
    assert!(claude.color.is_some());
    // An agent only on a done task is in use, not on the Agents page.
    let bot = find(&list, "agent:bot");
    assert_eq!(
        (bot.kind, bot.sources.as_slice(), bot.open_tasks),
        (PersonKind::Agent, &[PersonSource::InUse][..], 0)
    );
    let old = find(&list, "old");
    assert_eq!(
        (old.kind, old.sources.as_slice(), old.former),
        (PersonKind::Person, &[PersonSource::InUse][..], false)
    );
}

// R-3.10.45: a vault on a sync server offers its members, not the local collaborators; a
// collaborator a member has is that member; a person handle no member has is a former member.
#[test]
fn r_3_10_45_a_synced_vault_offers_its_members_and_marks_former_ones() {
    let (s, fs) = session(&[("Inbox.md", TASKS)]);
    put(&fs, MEMBERS_PATH, FILE);
    put(
        &fs,
        REMOTE_PATH,
        "{\"server\": \"https://x\", \"vault_id\": \"v\"}",
    );
    put(
        &fs,
        MEMBERS_CACHE_PATH,
        "{\"version\": 1, \"members\": [{\"handle\": \"sam\", \"kind\": \"person\", \"role\": \"editor\"}], \"as_of\": \"2026-12-01T10:00:00Z\"}",
    );
    let list = s.people().unwrap();
    assert_eq!(
        handles(&list),
        ["sam", "agent:claude", "agent:bot", "lee", "old"]
    );
    let sam = find(&list, "sam");
    assert_eq!(sam.role.as_deref(), Some("editor"));
    assert_eq!(
        sam.sources,
        [PersonSource::Member, PersonSource::Collaborator]
    );
    assert!(find(&list, "lee").former && find(&list, "old").former);
    assert!(!find(&list, "agent:bot").former);
    let file = s.people_file().unwrap();
    assert!(file.synced);
    assert_eq!(file.members_as_of.as_deref(), Some("2026-12-01T10:00:00Z"));
    assert_eq!(file.collaborators.len(), 2);
}

// R-3.10.45 (review question vault-core-session#2, recommended answer): with no member list
// fetched yet, or a damaged one, nobody is called a former member.
#[test]
fn r_3_10_45_without_a_readable_member_list_nobody_is_former() {
    for cache in [None, Some("{ not json")] {
        let (s, fs) = session(&[("Inbox.md", TASKS)]);
        put(
            &fs,
            REMOTE_PATH,
            "{\"server\": \"https://x\", \"vault_id\": \"v\"}",
        );
        if let Some(text) = cache {
            put(&fs, MEMBERS_CACHE_PATH, text);
        }
        let list = s.people().unwrap();
        assert!(list.iter().all(|p| !p.former), "{cache:?}: {list:?}");
    }
}

// R-3.10.46: add, rename and remove write one line each, as the caller, in history.
#[test]
fn r_3_10_46_collaborator_writes_are_minimal_and_recorded() {
    let (mut s, fs) = session(&[("Inbox.md", TASKS)]);
    assert_eq!(s.default_person_handle("Lee Chen").unwrap(), "lee-chen");
    assert_eq!(s.add_person("Lee Chen", None, &APP).unwrap(), "lee-chen");
    // R-3.10.45: the handle the next one would get, shown before saving.
    assert_eq!(s.default_person_handle("Lee  CHEN").unwrap(), "lee-chen-2");
    assert_eq!(
        read(&fs, MEMBERS_PATH).unwrap(),
        "{\n  \"version\": 1,\n  \"members\": [\n    {\"handle\": \"lee-chen\", \"name\": \"Lee Chen\", \"kind\": \"person\"}\n  ]\n}\n"
    );
    let cli = Actor::Cli;
    assert_eq!(s.add_person("Sam Meier", Some("sam"), &cli).unwrap(), "sam");
    let before = read(&fs, MEMBERS_PATH).unwrap();
    s.set_person("sam", "Sam M.", &cli).unwrap();
    let after = read(&fs, MEMBERS_PATH).unwrap();
    let changed = before
        .lines()
        .zip(after.lines())
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(changed, 1);
    // A change that changes nothing writes nothing.
    let records = |s: &Session| {
        s.vault()
            .history()
            .list(&ChangeFilter {
                path: Some(vp(MEMBERS_PATH)),
                ..ChangeFilter::default()
            })
            .unwrap()
    };
    let n = records(&s).len();
    s.set_person("sam", "Sam M.", &cli).unwrap();
    assert_eq!(records(&s).len(), n);
    let last = records(&s).last().cloned().unwrap();
    assert_eq!((last.actor, last.op), (cli.clone(), ChangeOp::Modify));
    s.remove_person("lee-chen", &cli).unwrap();
    assert_eq!(
        handles(&s.people().unwrap())[..1],
        ["sam"],
        "the removed collaborator is gone; its tasks keep their assignment"
    );
    assert!(read(&fs, "Inbox.md").unwrap().contains("@assign(lee)"));
    // The refusals name their field.
    let e = s.add_person("X", Some("Due"), &cli).unwrap_err();
    assert_eq!((e.code, e.field), ("invalid", Some("handle")));
    let e = s.add_person("", None, &cli).unwrap_err();
    assert_eq!((e.code, e.field), ("invalid", Some("name")));
    let e = s.set_person("nobody", "N", &cli).unwrap_err();
    assert_eq!((e.code, e.field), ("notFound", Some("handle")));
    // Undo takes the file back as any change.
    let (mut s2, fs2) = session(&[]);
    s2.add_person("Mia", None, &APP).unwrap();
    let change = records(&s2).last().unwrap().id.clone();
    s2.undo(change.as_str(), &APP).unwrap();
    assert_eq!(read(&fs2, MEMBERS_PATH), None);
}

// R-3.1.82 R-3.10.46: a damaged file is never saved over until it is set aside.
#[test]
fn r_3_10_46_a_damaged_file_is_never_saved_over() {
    let (mut s, fs) = session(&[]);
    put(&fs, MEMBERS_PATH, "{ not json");
    let file = s.people_file().unwrap();
    assert!(file.damaged.unwrap().starts_with("not JSON"));
    let e = s.add_person("Lee", None, &APP).unwrap_err();
    assert_eq!(e.code, "invalid");
    assert_eq!(
        serde_json::to_value(&e).unwrap()["refusal"],
        serde_json::json!({ "kind": "damagedMembersFile" })
    );
    assert_eq!(read(&fs, MEMBERS_PATH).unwrap(), "{ not json");
    let codes: Vec<&str> = s
        .members_diagnostics()
        .unwrap()
        .iter()
        .map(|d| d.code.as_str())
        .collect();
    assert_eq!(codes, ["invalid-members-file"]);
    let aside = s.set_aside_members_file(&APP).unwrap();
    assert_eq!(aside, ".allmend/members.json.damaged-20261125T094640Z");
    assert_eq!(read(&fs, &aside).unwrap(), "{ not json");
    assert_eq!(read(&fs, MEMBERS_PATH), None);
    s.add_person("Lee", None, &APP).unwrap();
    // A readable file is never set aside.
    assert_eq!(s.set_aside_members_file(&APP).unwrap_err().code, "invalid");
}

// R-3.1.82 R-3.10.46: in a vault on a sync server the file is never written, except to remove
// a leftover, and the last one removes the file.
#[test]
fn r_3_10_46_a_synced_vault_refuses_collaborator_writes() {
    let (mut s, fs) = session(&[]);
    put(&fs, MEMBERS_PATH, FILE);
    put(&fs, REMOTE_PATH, "{}");
    for e in [
        s.add_person("Mia", None, &APP).unwrap_err(),
        s.set_person("sam", "Sam", &APP).unwrap_err(),
    ] {
        assert_eq!(e.code, "invalid");
        assert_eq!(
            serde_json::to_value(&e).unwrap()["refusal"],
            serde_json::json!({ "kind": "syncedVault" })
        );
    }
    assert_eq!(read(&fs, MEMBERS_PATH).unwrap(), FILE);
    let codes: Vec<&str> = s
        .members_diagnostics()
        .unwrap()
        .iter()
        .map(|d| d.code.as_str())
        .collect();
    assert_eq!(codes, ["members-file-on-server"]);
    s.remove_person("lee", &APP).unwrap();
    assert!(read(&fs, MEMBERS_PATH).is_some());
    s.remove_person("sam", &APP).unwrap();
    assert_eq!(read(&fs, MEMBERS_PATH), None);
}

// R-3.1.84: skipped entries are reported by lint.
#[test]
fn r_3_1_84_lint_reports_skipped_entries() {
    let (s, fs) = session(&[]);
    put(
        &fs,
        MEMBERS_PATH,
        "{\"version\": 1, \"members\": [{\"handle\": \"Sam\"}, {\"handle\": \"lee\"}]}",
    );
    let d = s.members_diagnostics().unwrap();
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].code.as_str(), "invalid-member-entry");
    assert_eq!(d[0].path, ".allmend/members.json");
    assert!(d[0].message.contains("entry 1"), "{}", d[0].message);
}

// R-3.10.46: Connect's write creates a table that stays, and leaves an existing one byte for
// byte, in any letter case (R-3.3.88).
#[test]
fn r_3_10_46_register_agent_records_a_connected_agent_once() {
    let (mut s, fs) = session(&[]);
    let config = crate::vault::CONFIG_PATH;
    let before = read(&fs, config).unwrap();
    assert!(
        s.register_agent("claude", Some("Claude Code"), &APP)
            .unwrap()
    );
    assert_eq!(
        read(&fs, config).unwrap(),
        format!("{before}\n[agents.claude]\nlabel = \"Claude Code\"\n")
    );
    // Without a label the default claim mode is written out, so the table isn't removed.
    assert!(s.register_agent("bot", None, &APP).unwrap());
    let with_bot = read(&fs, config).unwrap();
    assert!(
        with_bot.ends_with("[agents.bot]\nclaim = \"assigned\"\n"),
        "{with_bot}"
    );
    // An existing table (a case twin too) is left as it is.
    put(&fs, config, &format!("# mine\n{with_bot}"));
    let kept = read(&fs, config).unwrap();
    assert!(!s.register_agent("Claude", Some("Other"), &APP).unwrap());
    assert!(!s.register_agent("bot", None, &APP).unwrap());
    assert_eq!(read(&fs, config).unwrap(), kept);
    assert_eq!(
        find(&s.people().unwrap(), "agent:claude").name.as_deref(),
        Some("Claude Code")
    );
    let e = s.register_agent("two words", None, &APP).unwrap_err();
    assert_eq!((e.code, e.field), ("invalid", Some("name")));
    let e = s.register_agent("x", Some(" pad"), &APP).unwrap_err();
    assert_eq!((e.code, e.field), ("invalid", Some("label")));
}

// R-3.1.82 R-3.10.46: a file that is no UTF-8 can't be read either: every write is refused
// with `damagedMembersFile`, and the bytes stay as they are (regression: it was a plain
// `invalid` without the refusal).
#[test]
fn r_3_10_46_a_file_that_is_no_utf8_is_refused_as_damaged() {
    let (mut s, fs) = session(&[]);
    let bytes: &[u8] = b"\xff{}";
    fs.write_atomic(&vp(MEMBERS_PATH), bytes).unwrap();
    assert_eq!(
        s.people_file().unwrap().damaged.as_deref(),
        Some("not UTF-8 text")
    );
    for e in [
        s.add_person("Lee", None, &APP).unwrap_err(),
        s.set_person("lee", "Lee", &APP).unwrap_err(),
        s.remove_person("lee", &APP).unwrap_err(),
    ] {
        assert_eq!(e.code, "invalid");
        assert_eq!(
            serde_json::to_value(&e).unwrap()["refusal"],
            serde_json::json!({ "kind": "damagedMembersFile" })
        );
    }
    assert_eq!(fs.read(&vp(MEMBERS_PATH)).unwrap().unwrap(), bytes);
}

// R-3.1.82: a remote file that can't be read is an error, never "local-only", so nothing is
// written to the collaborators file of what may be a synced vault (regression: it was taken
// as no remote).
#[test]
fn r_3_1_82_a_remote_that_cant_be_read_is_an_error_not_local_only() {
    let (mut s, fs) = session_on(Arc::new(crate::vault::TestFs::default()), &[]);
    fs.inner
        .write_atomic(&vp(MEMBERS_PATH), FILE.as_bytes())
        .unwrap();
    let remote = vp(REMOTE_PATH);
    for run in 0..4 {
        *fs.fail.lock().unwrap() = Some(remote.clone());
        let e = match run {
            0 => s.add_person("Lee", None, &APP).unwrap_err(),
            1 => s.people().unwrap_err(),
            2 => s.people_file().unwrap_err(),
            _ => s.members_diagnostics().unwrap_err(),
        };
        assert_ne!(e.code, "invalid", "{e:?}");
        assert_eq!(
            fs.inner.read(&vp(MEMBERS_PATH)).unwrap().unwrap(),
            FILE.as_bytes()
        );
    }
    *fs.fail.lock().unwrap() = None;
    assert_eq!(s.add_person("Mia", None, &APP).unwrap(), "mia");
}

// R-3.10.46: the "already has a table" condition is checked on exactly the text swapped, so a
// case twin another program writes between the read and the write is left as it is
// (regression: its label was overwritten).
#[test]
fn r_3_10_46_register_agent_leaves_a_table_written_meanwhile() {
    let (mut s, fs) = session_on(Arc::new(crate::vault::TestFs::default()), &[]);
    let config = crate::vault::CONFIG_PATH;
    let theirs = format!(
        "{}\n[agents.Claude]\nlabel = \"Mine\"\n",
        String::from_utf8(fs.inner.read(&vp(config)).unwrap().unwrap()).unwrap()
    );
    fs.on_read(config, config, &theirs);
    assert!(
        !s.register_agent("claude", Some("Claude Code"), &APP)
            .unwrap()
    );
    assert_eq!(
        String::from_utf8(fs.inner.read(&vp(config)).unwrap().unwrap()).unwrap(),
        theirs
    );
    assert_eq!(s.config().agent_label("Claude"), Some("Mine"));
    // The edit itself: a case twin's text comes back as it is; otherwise the table is added.
    let change = AgentChange {
        label: KeyChange::Set("Claude Code".into()),
        ..AgentChange::default()
    };
    assert_eq!(
        crate::session::people::register_edit(&theirs, "CLAUDE", &change).unwrap(),
        theirs
    );
    assert!(
        crate::session::people::register_edit(&theirs, "bot", &change)
            .unwrap()
            .ends_with("[agents.bot]\nlabel = \"Claude Code\"\n")
    );
}

// R-3.10.45: an agent holding an open task through a claim is in use, and the people list and
// the Agents page both have it.
#[test]
fn r_3_10_45_an_agent_holding_a_task_is_in_use() {
    let (mut s, _) = session(&[("Inbox.md", "# Inbox\n- [ ] Write docs @id(t-docs)\n")]);
    let id = crate::ids::TaskId::parse("t-docs").unwrap();
    let t = s.index().task_by_id(&id).unwrap();
    let at = crate::ops::TaskRef {
        path: t.note_path().clone(),
        index: t.position(),
    };
    let who = crate::ops::Claimant {
        by: Some("agent:claude".into()),
        instance: Some("i1".into()),
        mode: Some(crate::vault::ClaimMode::Unassigned),
    };
    let actor = Actor::Agent("claude".into());
    assert!(matches!(
        s.claim(&at, &who, false, &actor).unwrap(),
        crate::session::ClaimResult::Claimed { .. }
    ));
    assert!(s.hold(&vp("Inbox.md"), 0).is_some());
    let people = s.people().unwrap();
    let claude = find(&people, "agent:claude");
    assert_eq!(claude.kind, PersonKind::Agent);
    assert!(claude.sources.contains(&PersonSource::InUse), "{claude:?}");
    assert!(s.list_agents().unwrap().iter().any(|a| a.name == "claude"));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    // R-3.10.45: every agent the Agents page lists is in the people list as `agent:<name>`, and
    // every agent the people list has from anything but a task's assignment is on the page.
    #[test]
    fn r_3_10_45_people_and_the_agents_page_agree(
        config in prop::collection::vec(prop::sample::select(&["claude", "Claude", "bot", "codex"][..]), 0..3),
        assigned in prop::collection::vec((prop::sample::select(&["agent:claude", "agent:BOT", "agent:gem", "sam", "Sam"][..]), any::<bool>()), 0..6),
    ) {
        let mut text = String::from("# Inbox\n");
        for (i, (who, done)) in assigned.iter().enumerate() {
            let mark = if *done { "x" } else { " " };
            let _ = writeln!(text, "- [{mark}] Task {i} @assign({who})");
        }
        let (s, _) = session(&[("Inbox.md", &text)]);
        for name in &config {
            s.vault().edit_agent(name, &AgentChange { claim: Some(crate::vault::ClaimMode::Assigned), ..AgentChange::default() }, &APP).unwrap();
        }
        let people = s.people().unwrap();
        let agents = s.list_agents().unwrap();
        for a in &agents {
            let handle = format!("agent:{}", a.name);
            prop_assert!(people.iter().any(|p| p.handle == handle && p.kind == PersonKind::Agent), "{} missing from {:?}", handle, people);
        }
        for p in people.iter().filter(|p| p.kind == PersonKind::Agent && p.sources != [PersonSource::InUse]) {
            prop_assert!(agents.iter().any(|a| format!("agent:{}", a.name) == p.handle), "{} not on the page", p.handle);
        }
        // Every handle in use is listed once, case folded.
        for h in s.list_assignees() {
            let n = people.iter().filter(|p| crate::model::fold::eq_folded(&p.handle, &h)).count();
            prop_assert_eq!(n, 1, "{} in {:?}", h, people);
        }
    }
}
