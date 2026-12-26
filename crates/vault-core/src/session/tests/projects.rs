// SPDX-License-Identifier: AGPL-3.0-or-later
//! Projects as marked folders through the session (R-3.3.58, R-3.6.43, R-3.7.15, R-3.10.22):
//! the folder a new project goes in, and marking or unmarking a folder, each one undoable
//! change by the actor that made it
//! (docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md).

use super::*;

fn apply(s: &mut Session, op: Op) -> ApplyResult {
    s.apply_ops(&[op], &APP).unwrap()
}

fn refused(s: &mut Session, op: Op) -> String {
    s.apply_ops(&[op], &APP).unwrap_err().code.to_owned()
}

fn text(s: &Session, path: &str) -> String {
    s.read_note(&vp(path)).unwrap().text
}

fn keys(s: &Session) -> Vec<String> {
    s.list_projects().into_iter().map(|p| p.key).collect()
}

fn mark(folder: &str) -> Op {
    Op::MarkProject {
        folder: folder.into(),
    }
}

fn unmark(folder: &str) -> Op {
    Op::UnmarkProject {
        folder: folder.into(),
    }
}

#[test]
fn r_3_3_58_create_project_op_in_the_root_or_a_folder() {
    // R-3.3.58, R-3.6.43: the folder with its index.md marked `type: project`, in the vault's
    // root by default or in the folder given (this test expected `projects/` and no marker
    // before docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md);
    // a taken name is refused as `invalid`; undo removes it.
    let (mut s, _) = session(&[("Home/index.md", "---\ntype: project\n---\n# Home\n")]);
    let r = apply(
        &mut s,
        Op::CreateProject {
            name: "Website relaunch".into(),
            folder: String::new(),
            key: None,
        },
    );
    assert_eq!(r.created, Some(vp("Website relaunch/index.md")));
    assert_eq!(r.changes.len(), 1);
    assert_eq!(
        text(&s, "Website relaunch/index.md"),
        "---\ntype: project\n---\n# Website relaunch\n"
    );
    let r2 = apply(
        &mut s,
        Op::CreateProject {
            name: "Acme".into(),
            folder: "/work/clients/".into(),
            key: None,
        },
    );
    assert_eq!(r2.created, Some(vp("work/clients/Acme/index.md")));
    let p = s
        .list_projects()
        .into_iter()
        .find(|p| p.title == "Website relaunch")
        .unwrap();
    assert_eq!(p.key, "website-relaunch");
    for taken in ["home", "WEBSITE RELAUNCH", "website-relaunch", "acme"] {
        let e = refused(
            &mut s,
            Op::CreateProject {
                name: taken.into(),
                folder: "elsewhere".into(),
                key: None,
            },
        );
        assert_eq!(e, "invalid", "{taken}");
    }
    let blank = Op::CreateProject {
        name: " ".into(),
        folder: String::new(),
        key: None,
    };
    assert_eq!(refused(&mut s, blank), "invalid");
    for folder in [".allmend", "views", "views/x", "attachments", ".hidden/x"] {
        let op = Op::CreateProject {
            name: "New".into(),
            folder: folder.into(),
            key: None,
        };
        assert_eq!(refused(&mut s, op), "invalid", "{folder}");
    }
    s.undo(r.change.unwrap().as_str(), &APP).unwrap();
    assert!(s.read_note(&vp("Website relaunch/index.md")).is_err());
}

#[test]
fn r_3_10_22_mark_and_unmark_a_folder_with_its_index_md() {
    // R-3.10.22: Mark writes `type: project` into the index.md, keeping everything else;
    // the folder's tasks join the project; Unmark removes the line again and the tasks leave.
    let before = "---\nowner: me\n---\n# Plans\n- [ ] Draft\n";
    let (mut s, _) = session(&[("Areas/Health/index.md", before)]);
    assert_eq!(keys(&s), Vec::<String>::new());
    let r = apply(&mut s, mark("Areas/Health"));
    assert_eq!(r.created, None);
    assert_eq!(r.changes.len(), 1);
    assert_eq!(
        text(&s, "Areas/Health/index.md"),
        "---\nowner: me\ntype: project\n---\n# Plans\n- [ ] Draft\n"
    );
    assert_eq!(keys(&s), ["health"]);
    let record = s.vault().history().get(&r.changes[0]).unwrap().unwrap();
    assert_eq!(record.actor, APP);
    let u = apply(&mut s, unmark("Areas/Health"));
    assert_eq!(u.changes.len(), 1);
    assert_eq!(text(&s, "Areas/Health/index.md"), before);
    assert_eq!(keys(&s), Vec::<String>::new());
    // Both undo like any change.
    s.undo(u.change.unwrap().as_str(), &APP).unwrap();
    assert_eq!(keys(&s), ["health"]);
    s.undo(r.change.unwrap().as_str(), &APP).unwrap();
    assert_eq!(text(&s, "Areas/Health/index.md"), before);
    assert_eq!(keys(&s), Vec::<String>::new());
}

#[test]
fn r_3_10_22_mark_creates_a_missing_index_md() {
    // R-3.10.22: a folder of notes, or an empty folder, gets an index.md holding the marker
    // and `# <folder name>`; undo removes it again.
    let (mut s, _) = session(&[("Garden/beds.md", "# Beds\n- [ ] Dig\n")]);
    let r = apply(&mut s, mark("Garden"));
    assert_eq!(r.created, Some(vp("Garden/index.md")));
    assert_eq!(
        text(&s, "Garden/index.md"),
        "---\ntype: project\n---\n# Garden\n"
    );
    let garden = s.list_projects().into_iter().next().unwrap();
    assert_eq!((garden.key.as_str(), garden.open_tasks), ("garden", 1));
    s.undo(r.change.unwrap().as_str(), &APP).unwrap();
    assert!(s.read_note(&vp("Garden/index.md")).is_err());
    assert_eq!(keys(&s), Vec::<String>::new());
    apply(
        &mut s,
        Op::CreateFolder {
            path: "Empty".into(),
        },
    );
    let r = apply(&mut s, mark("Empty"));
    assert_eq!(r.created, Some(vp("Empty/index.md")));
    assert_eq!(keys(&s), ["empty"]);
}

#[test]
fn r_3_10_22_mark_keeps_the_note_s_line_endings() {
    // R-3.10.22, R-3.1.4: the added lines take the note's line ending.
    let before = "---\r\nowner: me\r\n---\r\n# Plans\r\n";
    let (mut s, _) = session(&[("Plans/index.md", before)]);
    apply(&mut s, mark("Plans"));
    assert_eq!(
        text(&s, "Plans/index.md"),
        "---\r\nowner: me\r\ntype: project\r\n---\r\n# Plans\r\n"
    );
    apply(&mut s, unmark("Plans"));
    assert_eq!(text(&s, "Plans/index.md"), before);
}

#[test]
fn r_3_10_22_refusals() {
    // R-3.10.22: a project already, the root, a hidden, views or attachments folder, another
    // `type:` (left as it is, assumed 2026-11-28, not confirmed) are `invalid`; a folder that
    // does not exist is `notFound`; unmarking a plain folder is `invalid`.
    let procedure = "---\ntype: procedure\n---\n# Steps\n";
    let (mut s, _) = session(&[
        ("P/index.md", "---\ntype: project\n---\n# P\n"),
        ("Steps/index.md", procedure),
        ("views/Mine/index.md", "# Mine\n"),
        ("attachments/x/index.md", "# X\n"),
        ("Plain/a.md", "# A\n"),
    ]);
    for folder in [
        "P",
        "",
        "/",
        ".allmend",
        "views",
        "views/Mine",
        "attachments/x",
    ] {
        assert_eq!(refused(&mut s, mark(folder)), "invalid", "{folder}");
    }
    assert_eq!(refused(&mut s, mark("Steps")), "invalid");
    assert_eq!(text(&s, "Steps/index.md"), procedure);
    assert_eq!(refused(&mut s, mark("Nowhere")), "notFound");
    assert_eq!(refused(&mut s, mark("Plain/a.md")), "notFound");
    assert_eq!(refused(&mut s, unmark("Plain")), "invalid");
    assert_eq!(refused(&mut s, unmark("")), "invalid");
}

#[test]
fn r_3_10_22_unmark_reports_tokens_that_named_the_project() {
    // R-3.10.22, R-3.1.56: unmarked, the folder's tasks leave the project and `@project(key)`
    // tokens elsewhere that named it are `unknown-project` in lint.
    let (mut s, _) = session(&[
        (
            "Acme/index.md",
            "---\ntype: project\nkey: acme\n---\n# Acme\n",
        ),
        ("Inbox.md", "# Inbox\n- [ ] Call @project(acme)\n"),
    ]);
    apply(&mut s, unmark("Acme"));
    assert_eq!(text(&s, "Acme/index.md"), "---\nkey: acme\n---\n# Acme\n");
    let notes: Vec<_> = s.notes().cloned().collect();
    let set = crate::ops::NoteSet::new(&notes, vp("Inbox.md"));
    let d = crate::lint::lint(&set, &[]);
    assert!(
        d.iter()
            .any(|d| d.code == crate::lint::Code::UnknownProject && d.path == "Inbox.md"),
        "{d:?}"
    );
}

#[test]
fn r_3_7_15_a_new_hash_project_goes_to_the_folder_asked_for() {
    // R-3.7.15, R-3.6.43: saving a capture with a new project's chip makes the project in the
    // folder the request names (the root when none is given).
    let (mut s, _) = session(&[]);
    let mut request = CaptureRequest {
        vault: "v1".into(),
        text: "Plan #Garden".into(),
        ignored: vec![],
        locale: "en-GB".into(),
        date_order: None,
        defaults: None,
        project_folder: "Home".into(),
        parent: None,
        description: Vec::new(),
        unknown_project: None,
        project_name: None,
    };
    let done = s.capture(&request, &APP).unwrap();
    assert_eq!(done.created_project.as_deref(), Some("garden"));
    assert_eq!(done.task.path, vp("Home/Garden/index.md"));
    assert!(text(&s, "Home/Garden/index.md").starts_with("---\ntype: project\n---\n"));
    request.text = "Fix #Roof".into();
    request.project_folder = String::new();
    let done = s.capture(&request, &APP).unwrap();
    assert_eq!(done.task.path, vp("Roof/index.md"));
    // An existing project ignores the folder; a refused folder refuses the save.
    request.text = "Water #garden".into();
    request.project_folder = "views".into();
    let done = s.capture(&request, &APP).unwrap();
    assert_eq!(done.task.path, vp("Home/Garden/index.md"));
    request.text = "Paint #Shed".into();
    assert_eq!(s.capture(&request, &APP).unwrap_err().code, "invalid");
    assert!(s.read_note(&vp("views/Shed/index.md")).is_err());
}

#[test]
fn r_3_10_16_a_project_or_note_made_in_another_spelling_of_a_folder_is_refused_where_storage_folds_case()
 {
    // Regression (R-3.10.16, R-3.3.58, R-3.7.15): on macOS and Windows `work/Acme/index.md`
    // lands in `Work/` as it is spelt, so the session would track a path the disk does not
    // have. As a folder made or a note moved there, a project or a note made in `work` (or a
    // folder inside it) is `invalid` and nothing is written.
    let (mut s, fs) = session_on(
        Arc::new(crate::vault::FoldingFs::default()),
        &[("Work/a.md", "# A\n")],
    );
    for folder in ["work", "work/clients"] {
        let project = Op::CreateProject {
            name: "Acme".into(),
            folder: folder.into(),
            key: None,
        };
        assert_eq!(refused(&mut s, project), "invalid", "{folder}");
        let note = Op::CreateNote {
            folder: folder.into(),
            name: "Plan".into(),
            template: None,
        };
        assert_eq!(refused(&mut s, note), "invalid", "{folder}");
    }
    let request = CaptureRequest {
        vault: "v1".into(),
        text: "Plan #Acme".into(),
        ignored: vec![],
        locale: "en-GB".into(),
        date_order: None,
        defaults: None,
        project_folder: "work".into(),
        parent: None,
        description: Vec::new(),
        unknown_project: None,
        project_name: None,
    };
    assert_eq!(s.capture(&request, &APP).unwrap_err().code, "invalid");
    let work: Vec<String> = fs
        .list()
        .unwrap()
        .files
        .iter()
        .map(|p| p.as_str().to_owned())
        .filter(|p| p.to_lowercase().starts_with("work/"))
        .collect();
    assert_eq!(work, ["Work/a.md"]);
    // The folder as it is spelt works.
    let r = apply(
        &mut s,
        Op::CreateProject {
            name: "Acme".into(),
            folder: "Work".into(),
            key: None,
        },
    );
    assert_eq!(r.created, Some(vp("Work/Acme/index.md")));
}

mod listed_status {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        /// R-3.1.67: the status `list_projects` reports is the project's own, read by the one
        /// rule the core's closed-project filtering uses (`Project::project_status`), whatever
        /// is written.
        #[test]
        fn r_3_1_67_listed_status_is_the_projects_own_status(
            value in prop_oneof![
                Just(String::new()),
                prop::sample::select(vec!["active", " Paused ", "DONE", "archived", "someday"]).prop_map(str::to_owned),
                "[a-zA-Z ]{0,12}",
            ],
        ) {
            let index = format!("---\ntype: project\nstatus: {value}\n---\n# Acme\n");
            let (s, _) = session(&[("Acme/index.md", index.as_str())]);
            let listed = s.list_projects();
            prop_assert_eq!(listed.len(), 1);
            let own = s.index.projects_resolved().by_key("acme").unwrap().project_status();
            prop_assert_eq!(listed[0].status, own);
        }
    }
}
