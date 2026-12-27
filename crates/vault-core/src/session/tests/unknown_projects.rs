// SPDX-License-Identifier: AGPL-3.0-or-later
//! A task is never given a project that does not exist silently (product owner, 2026-12-26;
//! docs/proposals/open-vaults-and-unknown-projects.md §Q3, §Q5, §Q7, §Q8; R-3.7.15, R-3.10.8):
//! capture reports an unknown project and saves with the answer (create or drop), a typed
//! `@project(key)` naming an existing project files the task there, a title edit reads its
//! `#Name` as capture does, and the field routes refuse a project that does not exist.

use proptest::prelude::*;

use super::*;

/// A project `Website` (key `web`, folder `projects/Web`) and an Inbox with one task.
const INBOX: &str = "# Inbox\n- [ ] Buy milk #errand\n";

fn vault() -> Session {
    session(&[("projects/Web/index.md", WEB), ("Inbox.md", INBOX)]).0
}

fn request(text: &str) -> CaptureRequest {
    super::capture_request(text, None)
}

fn answered(text: &str, answer: UnknownProject, name: Option<&str>) -> CaptureRequest {
    CaptureRequest {
        unknown_project: Some(answer),
        project_name: name.map(str::to_owned),
        ..request(text)
    }
}

/// Every note's path and text, to show that nothing was written.
fn snapshot(s: &Session) -> Vec<(VaultPath, String)> {
    let mut notes: Vec<(VaultPath, String)> = s
        .notes
        .values()
        .map(|n| (n.path.clone(), n.source().to_owned()))
        .collect();
    notes.sort();
    notes
}

fn text(s: &Session, path: &str) -> String {
    s.read_note(&vp(path)).unwrap().text
}

/// Every `@project(...)` token in the vault names a project that exists.
fn every_project_token_resolves(s: &Session) -> Result<(), String> {
    let projects = s.index.projects_resolved();
    for note in s.notes.values() {
        for t in &note.tasks {
            for token in t.tokens.iter().filter(|t| t.key == "project") {
                let key = token.value.as_deref().unwrap_or_default();
                if projects.by_key(key).is_none() {
                    return Err(format!(
                        "`@project({key})` in {} names no project",
                        note.path
                    ));
                }
            }
        }
    }
    Ok(())
}

#[test]
fn a_typed_project_token_is_previewed_with_whether_its_key_exists() {
    let s = vault();
    let p = s
        .capture_preview("Call Bob @project(acme)", &[], "en-GB", None)
        .unwrap();
    assert_eq!(
        p.project,
        Some(crate::capture::CaptureProject {
            name: "acme".into(),
            key: None,
            exists: false,
            token: true,
        })
    );
    let p = s
        .capture_preview("Call Bob @project(web)", &[], "en-GB", None)
        .unwrap();
    let project = p.project.unwrap();
    assert!(project.exists && project.token);
    assert_eq!(project.key.as_deref(), Some("web"));
    // A token is found by its key, as the index reads it (R-3.2.21): the title is no key.
    let p = s
        .capture_preview("Call Bob @project(Website)", &[], "en-GB", None)
        .unwrap();
    assert!(!p.project.unwrap().exists);
}

#[test]
fn a_typed_project_token_naming_an_existing_project_files_the_task_there() {
    // Regression (§Q5, owner 2026-12-26): it stayed in Inbox.md with the token.
    let mut s = vault();
    let done = s.capture(&request("Call Bob @project(web)"), &APP).unwrap();
    assert_eq!(done.task.path, vp("projects/Web/index.md"));
    assert!(!done.inbox);
    assert_eq!(done.created_project, None);
    let web = text(&s, "projects/Web/index.md");
    assert!(web.contains("- [ ] Call Bob @id("), "{web}");
    assert!(!web.contains("@project("), "the location says it: {web}");
    assert_eq!(text(&s, "Inbox.md"), INBOX);
    // With a `>Name` elsewhere it goes there, with the token naming the project.
    let done = s
        .capture(&request("Call Bob >Inbox @project(web)"), &APP)
        .unwrap();
    assert_eq!(done.task.path, vp("Inbox.md"));
    let detail = s.get_task(&done.task).unwrap();
    assert_eq!(
        detail.task.project.as_ref().map(|p| p.key.as_str()),
        Some("web")
    );
}

#[test]
fn an_unknown_project_token_without_an_answer_is_refused_and_writes_nothing() {
    let mut s = vault();
    let before = snapshot(&s);
    let e = s
        .capture(&request("Call Bob @project(acme)"), &APP)
        .unwrap_err();
    assert_eq!(e.code, "invalid");
    assert_eq!(e.field, Some("unknown_project"));
    assert_eq!(
        e.refusal,
        Some(super::super::Refusal::UnknownProject {
            name: "acme".into(),
            token: true,
        })
    );
    assert_eq!(snapshot(&s), before, "nothing written");
}

#[test]
fn create_makes_the_project_named_with_the_token_s_value_as_its_key() {
    // §Q8: the name the user gave, prefilled with the token's value; the value is the key.
    let mut s = vault();
    let done = s
        .capture(
            &answered(
                "Call Bob @project(acme)",
                UnknownProject::Create,
                Some("Acme Corp"),
            ),
            &APP,
        )
        .unwrap();
    assert_eq!(done.created_project.as_deref(), Some("acme"));
    assert_eq!(done.task.path, vp("Acme Corp/index.md"));
    assert_eq!(done.changes.len(), 2, "the project, then the task");
    let index = text(&s, "Acme Corp/index.md");
    assert!(
        index.starts_with("---\ntype: project\nkey: acme\n---\n# Acme Corp\n- [ ] Call Bob @id("),
        "{index}"
    );
    every_project_token_resolves(&s).unwrap();
    // Without a name, the token's value names it.
    let done = s
        .capture(
            &answered("Ship @project(beta)", UnknownProject::Create, None),
            &APP,
        )
        .unwrap();
    assert_eq!(done.task.path, vp("beta/index.md"));
    // A token with no value names no project: nothing is made, and it stays title text (assumed
    // 2026-12-27, not confirmed; review vault-core-capture#2, which replaced the refusal of the
    // empty key this expected before).
    let done = s
        .capture(
            &answered("Ship @project", UnknownProject::Create, Some("Gamma")),
            &APP,
        )
        .unwrap();
    assert_eq!((done.created_project, done.inbox), (None, true));
    assert!(s.read_note(&vp("Gamma/index.md")).is_err());
    assert!(text(&s, "Inbox.md").contains("- [ ] Ship \\@project @id("));
}

#[test]
fn drop_saves_the_task_without_the_project_in_the_list_s_project_else_the_inbox() {
    let mut s = vault();
    let done = s
        .capture(
            &answered("Call Bob @project(acme)", UnknownProject::Drop, None),
            &APP,
        )
        .unwrap();
    assert!(done.inbox);
    assert_eq!(done.created_project, None);
    let inbox = text(&s, "Inbox.md");
    assert!(inbox.contains("- [ ] Call Bob @id("), "{inbox}");
    assert!(!inbox.contains("@project"), "{inbox}");
    // A new `#Name` dropped in a list that has a project: no new project and no tag, and the
    // task stays in the list's project. The owner (2026-12-26): Don't add a project only means
    // "don't make it", so the expectation that it went to the Inbox was wrong (decision
    // docs/decisions/2026-12-26-a-task-is-never-given-a-project-that-does-not-exist-silently.md,
    // App; R-3.10.8).
    let defaults = TaskDefaults {
        project: Some("web".into()),
        ..TaskDefaults::default()
    };
    for text in ["Plant roses #Garden", "Plant roses @project(garden)"] {
        let done = s
            .capture(
                &CaptureRequest {
                    unknown_project: Some(UnknownProject::Drop),
                    ..super::capture_request(text, Some(defaults.clone()))
                },
                &APP,
            )
            .unwrap();
        assert!(!done.inbox, "{text}");
        assert_eq!(done.task.path, vp("projects/Web/index.md"), "{text}");
        let task = s.get_task(&done.task).unwrap().task;
        assert_eq!(task.title, "Plant roses", "{text}");
        assert_eq!(
            task.project.map(|p| p.key).as_deref(),
            Some("web"),
            "{text}"
        );
    }
    assert!(s.read_note(&vp("Garden/index.md")).is_err());
    assert_eq!(s.list_projects().len(), 1);
    every_project_token_resolves(&s).unwrap();
}

/// No project for `task`, which moves to the Inbox with no project: the Inbox's text then.
fn cleared_to_inbox(s: &mut Session, task: TaskAddress) -> String {
    let moved = s.apply_ops(&[Op::ClearProject { task }], &APP).unwrap();
    let task = moved.task.unwrap();
    assert_eq!(task.path, vp("Inbox.md"));
    assert_eq!(s.get_task(&task).unwrap().task.project, None);
    text(s, "Inbox.md")
}

#[test]
fn clear_project_takes_a_task_out_of_its_project() {
    // "No project" in the project picker (owner, 2026-12-26; proposal §3): a token goes where
    // the task is; a top-level task in its project's folder moves to the Inbox, the reverse of
    // triage (R-3.1.48); a subtask with its parent's project is refused and nothing is written.
    let (mut s, _) = session(&[
        ("projects/Web/index.md", WEB),
        ("Inbox.md", "# Inbox\n- [ ] Call Bob @project(web)\n"),
        (
            "Plan.md",
            "# Plan\n- [ ] Book venue @project(web) @p(high)\n",
        ),
    ]);
    let clear = |s: &mut Session, path: &str, line: u32| {
        s.apply_ops(
            &[Op::ClearProject {
                task: at(path, line),
            }],
            &APP,
        )
    };
    clear(&mut s, "Plan.md", 2).unwrap();
    assert!(text(&s, "Plan.md").starts_with("# Plan\n- [ ] Book venue @p(high) @id("));
    clear(&mut s, "Inbox.md", 2).unwrap();
    assert!(text(&s, "Inbox.md").starts_with("# Inbox\n- [ ] Call Bob @id("));
    assert!(!text(&s, "Inbox.md").contains("@project"));
    // Nothing to take out of: no write.
    let none = clear(&mut s, "Inbox.md", 2).unwrap();
    assert!(none.changes.is_empty(), "{none:?}");
    // The subtask has its parent's project: refused.
    let before = snapshot(&s);
    let refused = clear(&mut s, "projects/Web/index.md", 10).unwrap_err();
    assert_eq!((refused.code, refused.field), ("invalid", Some("task")));
    // Refused by name, so the app can say why (owner, 2026-12-26: "Refuse, explain").
    assert_eq!(
        serde_json::to_value(&refused).unwrap()["refusal"],
        serde_json::json!({ "kind": "parentsProject" })
    );
    assert_eq!(snapshot(&s), before);
    // A top-level task of the project's own note moves to the Inbox with its subtask.
    let inbox = cleared_to_inbox(&mut s, at("projects/Web/index.md", 9));
    assert!(
        inbox.contains("- [ ] Pick a CMS @p(medium) @id(t-cms1)\n  - [ ] Ask Sam @assign(sam)\n"),
        "{inbox}"
    );
    assert!(!text(&s, "projects/Web/index.md").contains("Pick a CMS"));
    // A missing task.
    assert_eq!(clear(&mut s, "Gone.md", 2).unwrap_err().code, "notFound");
}

#[test]
fn clear_project_moves_a_task_with_another_project_s_token_to_the_inbox_without_it() {
    // Review vault-core-format#1: a top-level task in a project's folder that carries its own
    // `@project(other)` moves to the Inbox, and the token goes with No project, so it has no
    // project afterwards.
    let web = WEB.replace(
        "- [ ] Pick a CMS",
        "- [ ] Draft copy @project(other)\n- [ ] Pick a CMS",
    );
    let (mut s, _) = session(&[
        ("projects/Web/index.md", web.as_str()),
        (
            "Other/index.md",
            "---\ntype: project\ntitle: Other\nkey: other\n---\n# Other\n",
        ),
        ("Inbox.md", "# Inbox\n"),
    ]);
    let address = at("projects/Web/index.md", 9);
    let before = s.get_task(&address).unwrap().task;
    assert_eq!(before.title, "Draft copy");
    assert_eq!(
        before.project.as_ref().map(|p| p.key.as_str()),
        Some("other")
    );
    let inbox = cleared_to_inbox(&mut s, address);
    assert!(
        inbox.starts_with("# Inbox\n- [ ] Draft copy @id("),
        "{inbox}"
    );
    assert!(!inbox.contains("@project"), "{inbox}");
    assert!(!text(&s, "projects/Web/index.md").contains("Draft copy"));
}

#[test]
fn clear_project_reports_the_inbox_it_creates() {
    // No Inbox.md: taking a top-level task out of its project's note creates it, and the result
    // says so, so the app reloads its files (review delta1#1).
    let (mut s, _) = session(&[("projects/Web/index.md", WEB)]);
    s.apply_ops(
        &[Op::DeleteNote {
            path: vp("Inbox.md"),
        }],
        &APP,
    )
    .unwrap();
    let moved = s
        .apply_ops(
            &[Op::ClearProject {
                task: at("projects/Web/index.md", 9),
            }],
            &APP,
        )
        .unwrap();
    assert_eq!(moved.created, Some(vp("Inbox.md")));
    assert!(text(&s, "Inbox.md").contains("Pick a CMS"));
    // A token taken off where the task is creates nothing.
    let (mut s, _) = session(&[
        ("Plan.md", "# Plan\n- [ ] Book venue @project(web)\n"),
        ("projects/Web/index.md", WEB),
    ]);
    let cleared = s
        .apply_ops(
            &[Op::ClearProject {
                task: at("Plan.md", 2),
            }],
            &APP,
        )
        .unwrap();
    assert_eq!(cleared.created, None);
}

#[test]
fn a_new_hash_name_is_still_created_without_an_answer_and_takes_a_name() {
    // `#Name` keeps its behaviour (the app asks the folder first, R-3.7.15); `create` with a
    // name makes the project under that name.
    let mut s = vault();
    let done = s.capture(&request("Plant roses #Garden"), &APP).unwrap();
    assert_eq!(done.created_project.as_deref(), Some("garden"));
    let done = s
        .capture(
            &answered("Book #hotel", UnknownProject::Create, Some("Trip 2027")),
            &APP,
        )
        .unwrap();
    assert_eq!(done.task.path, vp("Trip 2027/index.md"));
    assert_eq!(done.created_project.as_deref(), Some("trip-2027"));
    // An existing project needs no answer, and an answer changes nothing for it.
    let done = s
        .capture(
            &answered("Fix footer #web", UnknownProject::Drop, None),
            &APP,
        )
        .unwrap();
    assert_eq!(done.task.path, vp("projects/Web/index.md"));
}

#[test]
fn a_subtask_keeps_its_project_token_only_for_a_project_that_exists() {
    let mut s = vault();
    let parent = at("projects/Web/index.md", 9);
    let under = |text: &str, answer: Option<UnknownProject>| CaptureRequest {
        parent: Some(parent.clone()),
        unknown_project: answer,
        ..request(text)
    };
    let e = s
        .capture(&under("Draft @project(acme)", None), &APP)
        .unwrap_err();
    assert_eq!(e.field, Some("unknown_project"));
    let done = s
        .capture(
            &under("Draft @project(acme)", Some(UnknownProject::Create)),
            &APP,
        )
        .unwrap();
    assert_eq!(done.created_project.as_deref(), Some("acme"));
    assert_eq!(done.task.path, vp("projects/Web/index.md"));
    let detail = s.get_task(&done.task).unwrap();
    assert_eq!(
        detail.task.project.as_ref().map(|p| p.key.as_str()),
        Some("acme")
    );
    let done = s
        .capture(
            &under("Review @project(zeta)", Some(UnknownProject::Drop)),
            &APP,
        )
        .unwrap();
    let web = text(&s, "projects/Web/index.md");
    assert!(!web.contains("zeta"), "{web}");
    assert_eq!(s.get_task(&done.task).unwrap().task.title, "Review");
    every_project_token_resolves(&s).unwrap();
}

#[test]
fn update_task_refuses_a_project_that_does_not_exist() {
    let mut s = vault();
    let task = at("Inbox.md", 2);
    let set = |value: &str| Op::UpdateTask {
        task: task.clone(),
        changes: vec![crate::ops::FieldChange::Set {
            key: "project".into(),
            value: Some(value.into()),
        }],
    };
    let e = s.apply_ops(&[set("acme")], &APP).unwrap_err();
    assert_eq!((e.code, e.field), ("notFound", Some("project")));
    assert!(e.message.contains("`acme`"), "{}", e.message);
    assert_eq!(text(&s, "Inbox.md"), INBOX);
    // An existing project, by key or by title, is written as its key.
    s.apply_ops(&[set("Website")], &APP).unwrap();
    assert!(text(&s, "Inbox.md").contains("@project(web)"));
    // A new task's `@project` is checked too.
    let create = Op::CreateTask {
        task: crate::ops::NewTask {
            title: "Call".into(),
            tokens: vec![("project".into(), Some("acme".into()))],
        },
        target: crate::ops::Target::Inbox,
    };
    let e = s.apply_ops(&[create], &APP).unwrap_err();
    assert_eq!((e.code, e.field), ("notFound", Some("project")));
    every_project_token_resolves(&s).unwrap();
}

fn edit(title: &str, answer: Option<UnknownProject>, name: Option<&str>) -> Op {
    Op::EditTitle {
        task: at("Inbox.md", 2),
        title: title.into(),
        unknown_project: answer,
        project_name: name.map(str::to_owned),
        project_folder: String::new(),
    }
}

#[test]
fn a_title_edit_reads_a_new_hash_name_as_capture_does() {
    // Regression (§Q5, owner 2026-12-26): `#Name` typed while editing stayed a tag.
    let mut s = vault();
    let task = at("Inbox.md", 2);
    // The tag the task has is no project; a new `#Name` is, found as capture finds it.
    assert_eq!(
        s.title_project(&task, "Buy oat milk #errand").unwrap(),
        None
    );
    let p = s
        .title_project(&task, "Buy milk #errand #Website")
        .unwrap()
        .unwrap();
    assert_eq!((p.key.as_deref(), p.exists), (Some("web"), true));
    let r = s
        .apply_ops(&[edit("Buy milk #errand #Website", None, None)], &APP)
        .unwrap();
    assert_eq!(text(&s, "Inbox.md"), "# Inbox\n");
    let web = text(&s, "projects/Web/index.md");
    assert!(web.contains("- [ ] Buy milk #errand @id("), "{web}");
    let moved = r.task.unwrap();
    assert_eq!(moved.path, vp("projects/Web/index.md"));
}

#[test]
fn a_title_edit_with_an_unknown_project_asks_then_creates_or_drops() {
    let mut s = vault();
    let task = at("Inbox.md", 2);
    let p = s.title_project(&task, "Buy milk #Garden").unwrap().unwrap();
    assert_eq!(
        (p.name.as_str(), p.exists, p.token),
        ("Garden", false, false)
    );
    let before = snapshot(&s);
    let e = s
        .apply_ops(&[edit("Buy milk #Garden", None, None)], &APP)
        .unwrap_err();
    assert_eq!((e.code, e.field), ("invalid", Some("unknown_project")));
    assert_eq!(snapshot(&s), before, "nothing written");
    // A name that cannot be a project is refused before the title is written.
    let e = s
        .apply_ops(
            &[edit(
                "Buy milk #Garden",
                Some(UnknownProject::Create),
                Some("Website"),
            )],
            &APP,
        )
        .unwrap_err();
    assert_eq!(e.code, "invalid");
    assert_eq!(snapshot(&s), before, "nothing written");
    // Drop: the title without the phrase, no project.
    s.apply_ops(
        &[edit(
            "Buy oat milk #errand #Garden",
            Some(UnknownProject::Drop),
            None,
        )],
        &APP,
    )
    .unwrap();
    let inbox = text(&s, "Inbox.md");
    assert!(
        inbox.starts_with("# Inbox\n- [ ] Buy oat milk #errand @id("),
        "{inbox}"
    );
    assert!(!inbox.contains("Garden"));
    // Create: a top-level project, the task moved into it.
    let r = s
        .apply_ops(
            &[edit(
                "Buy oat milk #errand #Garden",
                Some(UnknownProject::Create),
                Some("Home garden"),
            )],
            &APP,
        )
        .unwrap();
    assert_eq!(r.created, Some(vp("Home garden/index.md")));
    assert_eq!(r.task.unwrap().path, vp("Home garden/index.md"));
    let garden = text(&s, "Home garden/index.md");
    assert!(
        garden.contains("# Home garden\n- [ ] Buy oat milk #errand @id("),
        "{garden}"
    );
    assert_eq!(text(&s, "Inbox.md"), "# Inbox\n");
}

#[test]
fn a_title_edit_creating_a_project_in_another_spelling_of_a_folder_writes_nothing() {
    // Regression (review vault-core-session#1; R-3.10.16): the title edit checked the
    // project's folder without the case-spelling check creating it makes, so the title was
    // saved without `#Garden` and then the project was refused. Its own folder spelt as one
    // holding only attachments (`Garden/photo.png` for `#garden`) is refused the same way.
    let (mut s, fs) = session_on(
        Arc::new(crate::vault::FoldingFs::default()),
        &[("Work/a.md", "# A\n"), ("Inbox.md", INBOX)],
    );
    fs.write_atomic(&vp("Garden/photo.png"), b"png").unwrap();
    s.reload().unwrap();
    let edit_in = |title: &str, folder: &str| Op::EditTitle {
        task: at("Inbox.md", 2),
        title: title.into(),
        unknown_project: Some(UnknownProject::Create),
        project_name: None,
        project_folder: folder.into(),
    };
    let before = snapshot(&s);
    for (title, folder) in [("Buy milk #Garden", "work"), ("Buy milk #garden", "")] {
        let op = edit_in(title, folder);
        let e = s.apply_ops(&[op], &APP).unwrap_err();
        assert_eq!(e.code, "invalid", "{title} in {folder:?}");
        assert_eq!(
            snapshot(&s),
            before,
            "nothing written for {title} in {folder:?}"
        );
    }
    // The folder as it is spelt works.
    let op = edit_in("Buy milk #Garden", "Work");
    let r = s.apply_ops(&[op], &APP).unwrap();
    assert_eq!(r.created, Some(vp("Work/Garden/index.md")));
}

#[test]
fn a_title_edit_outside_the_inbox_gets_a_project_token_and_none_for_its_own_project() {
    let mut s = session(&[
        ("projects/Web/index.md", WEB),
        ("Home.md", "# Home\n- [ ] Fix tap\n"),
    ])
    .0;
    let op = |title: &str, path: &str, line: u32| Op::EditTitle {
        task: at(path, line),
        title: title.into(),
        unknown_project: None,
        project_name: None,
        project_folder: String::new(),
    };
    // As triage gives a project (R-3.1.48): a task in another note keeps its place.
    s.apply_ops(&[op("Fix tap #web", "Home.md", 2)], &APP)
        .unwrap();
    let home = text(&s, "Home.md");
    assert!(
        home.starts_with("# Home\n- [ ] Fix tap @project(web) @id("),
        "{home}"
    );
    // A task in the project it names only loses the phrase.
    let web = text(&s, "projects/Web/index.md");
    s.apply_ops(&[op("Pick a CMS #web", "projects/Web/index.md", 9)], &APP)
        .unwrap();
    assert_eq!(text(&s, "projects/Web/index.md"), web);
}

#[test]
fn create_project_takes_a_key() {
    // §Q8: a project made for a `@project(key)` in a note keeps that key, so the token matches.
    let mut s = session(&[("Home.md", "# Home\n- [ ] Call @project(acme)\n")]).0;
    let r = s
        .apply_ops(
            &[Op::CreateProject {
                name: "Acme Corp".into(),
                folder: String::new(),
                key: Some("acme".into()),
            }],
            &APP,
        )
        .unwrap();
    assert_eq!(r.created, Some(vp("Acme Corp/index.md")));
    every_project_token_resolves(&s).unwrap();
    let taken = Op::CreateProject {
        name: "Other".into(),
        folder: String::new(),
        key: Some("acme".into()),
    };
    assert_eq!(s.apply_ops(&[taken], &APP).unwrap_err().code, "invalid");
}

/// A piece of a capture: words, `#Name`s and `@project(...)` tokens, known and unknown.
fn piece() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec![
        "Call",
        "Bob",
        "tomorrow",
        "#web",
        "#Website",
        "#Garden",
        "#\"New one\"",
        "@project(web)",
        "@project(acme)",
        "@project",
        "@project(Website)",
        ">Inbox",
        ">web",
        "p1",
        "#errand",
    ])
}

fn answer() -> impl Strategy<Value = Option<UnknownProject>> {
    prop::option::of(prop::sample::select(vec![
        UnknownProject::Create,
        UnknownProject::Drop,
    ]))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// No capture save, answered or not, accepted or refused, writes a project token that
    /// resolves to no project (docs/proposals/open-vaults-and-unknown-projects.md §5).
    #[test]
    fn no_capture_save_writes_a_project_token_naming_no_project(
        saves in prop::collection::vec(
            (prop::collection::vec(piece(), 1..6), answer(), prop::option::of("[A-Z][a-z]{1,6}"), any::<bool>()),
            1..4,
        )
    ) {
        let mut s = vault();
        for (words, unknown_project, project_name, subtask) in saves {
            let request = CaptureRequest {
                unknown_project,
                project_name,
                parent: subtask.then(|| at("projects/Web/index.md", 9)),
                ..request(&words.join(" "))
            };
            let _ = s.capture(&request, &APP);
            prop_assert_eq!(every_project_token_resolves(&s), Ok(()));
        }
    }

    /// No title edit writes a project token naming no project either.
    #[test]
    fn no_title_edit_writes_a_project_token_naming_no_project(
        words in prop::collection::vec(piece(), 1..5),
        unknown_project in answer(),
    ) {
        let mut s = vault();
        let words: Vec<&str> = words.into_iter().filter(|w| !w.starts_with('@')).collect();
        let _ = s.apply_ops(&[edit(&words.join(" "), unknown_project, None)], &APP);
        prop_assert_eq!(every_project_token_resolves(&s), Ok(()));
    }
}
