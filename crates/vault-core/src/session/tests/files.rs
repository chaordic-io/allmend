//! The notes tree's operations (R-3.10.14 to R-3.10.17) and the task removal and description
//! ops (R-3.1.60, R-3.1.61).

use proptest::prelude::*;

use super::*;
use crate::ops::FieldChange;

fn apply(s: &mut Session, op: Op) -> ApplyResult {
    s.apply_ops(&[op], &APP).unwrap()
}

fn text(s: &Session, path: &str) -> String {
    s.read_note(&vp(path)).unwrap().text
}

fn exists(fs: &MemoryFs, path: &str) -> bool {
    fs.read(&vp(path)).unwrap().is_some()
}

/// Undoes every change of `result`, newest first.
fn undo_all(s: &mut Session, result: &ApplyResult) {
    for c in result.changes.iter().rev() {
        s.undo(c.as_str(), &APP).unwrap();
    }
}

#[test]
fn r_3_10_15_create_note_portable_and_numbered() {
    let (mut s, fs) = session(&[("notes/a.md", "# A\n")]);
    let r = apply(
        &mut s,
        Op::CreateNote {
            folder: "notes".into(),
            name: "Plan: Q1 #big".into(),
        },
    );
    assert_eq!(r.created, Some(vp("notes/Plan- Q1 -big.md")));
    assert_eq!(text(&s, "notes/Plan- Q1 -big.md"), "# Plan: Q1 #big\n");
    assert_eq!(r.changes.len(), 1);
    let r = apply(
        &mut s,
        Op::CreateNote {
            folder: "notes".into(),
            name: "plan: q1 #big".into(),
        },
    );
    // Taken ignoring letter case: numbered.
    assert_eq!(r.created, Some(vp("notes/plan- q1 -big 2.md")));
    let r = apply(
        &mut s,
        Op::CreateNote {
            folder: String::new(),
            name: "  ".into(),
        },
    );
    assert_eq!(r.created, Some(vp("Untitled.md")));
    assert!(exists(&fs, "Untitled.md"));
    for (folder, name) in [(".vault", "x"), ("a/.hidden", "x"), ("", "two\nlines")] {
        let e = s
            .apply_ops(
                &[Op::CreateNote {
                    folder: folder.into(),
                    name: name.into(),
                }],
                &APP,
            )
            .unwrap_err();
        assert_eq!(e.code, "invalid", "{folder} {name}");
    }
}

#[test]
fn r_3_10_15_create_folder_writes_its_index_note() {
    // (assumed 2026-11-27, not confirmed): an empty folder cannot be stored or synced.
    let (mut s, _) = session(&[("Areas/x.md", "# X\n")]);
    let r = apply(
        &mut s,
        Op::CreateFolder {
            path: "Areas/Health: body".into(),
        },
    );
    assert_eq!(r.created, Some(vp("Areas/Health- body/index.md")));
    assert_eq!(text(&s, "Areas/Health- body/index.md"), "# Health- body\n");
    let e = s
        .apply_ops(
            &[Op::CreateFolder {
                path: "areas".into(),
            }],
            &APP,
        )
        .unwrap_err();
    assert_eq!(e.code, "conflict");
    let e = s
        .apply_ops(&[Op::CreateFolder { path: "/".into() }], &APP)
        .unwrap_err();
    assert_eq!(e.code, "invalid");
}

#[test]
fn r_3_10_16_rename_and_move_note_rewrite_links_and_undo() {
    let (mut s, fs) = session(&[
        ("notes/Plan.md", "# Plan\n\nSee [other](Other.md).\n"),
        ("notes/Other.md", "# Other\n"),
        (
            "Home.md",
            "# Home\n\n[[notes/Plan]] and [p](notes/Plan.md)\n",
        ),
        ("archive/x.md", "# X\n"),
    ]);
    let r = apply(
        &mut s,
        Op::MoveNote {
            path: vp("notes/Plan.md"),
            folder: "archive".into(),
        },
    );
    assert!(!exists(&fs, "notes/Plan.md"));
    assert_eq!(
        text(&s, "Home.md"),
        "# Home\n\n[[archive/Plan]] and [p](archive/Plan.md)\n"
    );
    assert_eq!(
        text(&s, "archive/Plan.md"),
        "# Plan\n\nSee [other](../notes/Other.md).\n"
    );
    assert!(r.changes.len() >= 2);
    undo_all(&mut s, &r);
    assert!(exists(&fs, "notes/Plan.md"));
    assert!(!exists(&fs, "archive/Plan.md"));
    assert_eq!(
        text(&s, "Home.md"),
        "# Home\n\n[[notes/Plan]] and [p](notes/Plan.md)\n"
    );
    apply(
        &mut s,
        Op::RenameNote {
            path: vp("notes/Plan.md"),
            to: vp("notes/Roadmap.md"),
        },
    );
    assert!(exists(&fs, "notes/Roadmap.md"));
    let e = s
        .apply_ops(
            &[Op::RenameNote {
                path: vp("notes/Roadmap.md"),
                to: vp("notes/Other.md"),
            }],
            &APP,
        )
        .unwrap_err();
    assert_eq!(e.code, "conflict");
    let e = s
        .apply_ops(
            &[Op::RenameNote {
                path: vp("nope.md"),
                to: vp("b.md"),
            }],
            &APP,
        )
        .unwrap_err();
    assert_eq!(e.code, "notFound");
}

#[test]
fn r_3_10_16_rename_folder_moves_every_file_and_keeps_links() {
    let (mut s, fs) = session(&[
        ("work/a.md", "# A\n\n[[work/b]] ![[work/img.png]]\n"),
        ("work/sub/b.md", "# B\n"),
        ("Home.md", "# Home\n\n[[work/a]] [b](work/sub/b.md)\n"),
    ]);
    fs.write_atomic(&vp("work/img.png"), b"png").unwrap();
    s.reload().unwrap();
    let r = apply(
        &mut s,
        Op::RenameFolder {
            from: "work".into(),
            to: "jobs/old".into(),
        },
    );
    for p in ["work/a.md", "work/sub/b.md", "work/img.png"] {
        assert!(!exists(&fs, p), "{p}");
    }
    for p in ["jobs/old/a.md", "jobs/old/sub/b.md", "jobs/old/img.png"] {
        assert!(exists(&fs, p), "{p}");
    }
    assert_eq!(
        text(&s, "Home.md"),
        "# Home\n\n[[jobs/old/a]] [b](jobs/old/sub/b.md)\n"
    );
    assert!(text(&s, "jobs/old/a.md").contains("![[jobs/old/img.png]]"));
    undo_all(&mut s, &r);
    for p in ["work/a.md", "work/sub/b.md", "work/img.png"] {
        assert!(exists(&fs, p), "{p}");
    }
    assert_eq!(
        text(&s, "Home.md"),
        "# Home\n\n[[work/a]] [b](work/sub/b.md)\n"
    );
    for (from, to, code) in [
        ("work", "work/inner", "invalid"),
        ("nope", "x", "notFound"),
        ("work", "", "invalid"),
    ] {
        let e = s
            .apply_ops(
                &[Op::RenameFolder {
                    from: from.into(),
                    to: to.into(),
                }],
                &APP,
            )
            .unwrap_err();
        assert_eq!(e.code, code, "{from} -> {to}");
    }
}

#[test]
fn r_3_10_16_renaming_a_project_folder_keeps_its_key() {
    // Regression (review question, answered "as recommended." 2026-11-27): a project's
    // generated key (R-3.1.38) is written into its index.md before its folder moves, so
    // `@project(web)` keeps naming it; a project with its key written is left alone.
    let (mut s, fs) = session(&[
        ("projects/Web/plan.md", "# Plan\n\n- [ ] Design\n"),
        ("projects/Shop/index.md", "# Shop\n"),
        ("projects/Keyed/index.md", "---\nkey: kd\n---\n# Keyed\n"),
        ("zeta/web/index.md", "---\ntype: project\n---\n# Zeta web\n"),
        (
            "Home.md",
            "# Home\n\n- [ ] Call @project(web)\n- [ ] Pay @project(shop)\n",
        ),
    ]);
    let key_of = |s: &Session, folder: &str| {
        s.list_projects()
            .into_iter()
            .find(|p| p.folder == folder)
            .map(|p| (p.key, p.open_tasks))
    };
    assert_eq!(key_of(&s, "zeta/web"), Some(("web-2".into(), 0)));
    let r = apply(
        &mut s,
        Op::RenameFolder {
            from: "projects/Web".into(),
            to: "projects/Website".into(),
        },
    );
    assert_eq!(
        text(&s, "projects/Website/index.md"),
        "---\nkey: web\n---\n# Web\n"
    );
    assert!(!exists(&fs, "projects/Web/index.md"));
    assert_eq!(key_of(&s, "projects/Website"), Some(("web".into(), 2)));
    // The other project numbered after it keeps its key too.
    assert_eq!(key_of(&s, "zeta/web"), Some(("web-2".into(), 0)));
    undo_all(&mut s, &r);
    assert!(!exists(&fs, "projects/Web/index.md"));
    assert!(exists(&fs, "projects/Web/plan.md"));
    // An existing index.md gets the key into its frontmatter; renaming the folder through
    // the tree's typed name works the same way.
    apply(
        &mut s,
        Op::RenameFolderAs {
            from: "projects/Shop".into(),
            name: "Store".into(),
        },
    );
    assert_eq!(
        text(&s, "projects/Store/index.md"),
        "---\nkey: shop\n---\n# Shop\n"
    );
    assert_eq!(key_of(&s, "projects/Store"), Some(("shop".into(), 1)));
    // A written key needs nothing: only the file moves.
    let r = apply(
        &mut s,
        Op::RenameFolder {
            from: "projects/Keyed".into(),
            to: "projects/Kept".into(),
        },
    );
    assert_eq!(r.changes.len(), 1);
    assert_eq!(key_of(&s, "projects/Kept"), Some(("kd".into(), 0)));
}

#[test]
fn r_3_10_16_moving_a_project_index_keeps_its_key() {
    // Regression: rename_note on a project's index.md (R-3.10.16) writes the key first, too.
    let (mut s, _) = session(&[
        ("areas/Web/index.md", "---\ntype: project\n---\n# Web\n"),
        ("Home.md", "# Home\n\n- [ ] Call @project(web)\n"),
    ]);
    apply(
        &mut s,
        Op::RenameNote {
            path: vp("areas/Web/index.md"),
            to: vp("areas/Website/index.md"),
        },
    );
    assert_eq!(
        text(&s, "areas/Website/index.md"),
        "---\ntype: project\nkey: web\n---\n# Web\n"
    );
    let p = s.list_projects();
    assert_eq!(p.len(), 1);
    assert_eq!((p[0].key.as_str(), p[0].open_tasks), ("web", 1));
}

#[test]
fn r_3_10_17_delete_note_and_folder_through_history() {
    let (mut s, fs) = session(&[
        ("old/a.md", "# A\n"),
        ("old/deep/b.md", "# B\n"),
        ("keep.md", "# Keep\n"),
    ]);
    let r = apply(
        &mut s,
        Op::DeleteNote {
            path: vp("keep.md"),
        },
    );
    assert!(!exists(&fs, "keep.md"));
    assert!(s.read_note(&vp("keep.md")).is_err());
    undo_all(&mut s, &r);
    assert_eq!(text(&s, "keep.md"), "# Keep\n");
    let r = apply(&mut s, Op::DeleteFolder { path: "old".into() });
    assert_eq!(r.changes.len(), 2);
    assert!(!exists(&fs, "old/a.md") && !exists(&fs, "old/deep/b.md"));
    let history = s.history(&HistoryFilter::default()).unwrap();
    assert!(history.iter().take(2).all(|e| e.actor == APP));
    undo_all(&mut s, &r);
    assert_eq!(text(&s, "old/a.md"), "# A\n");
    assert_eq!(text(&s, "old/deep/b.md"), "# B\n");
    let e = s
        .apply_ops(
            &[Op::DeleteFolder {
                path: "none".into(),
            }],
            &APP,
        )
        .unwrap_err();
    assert_eq!(e.code, "notFound");
    let e = s
        .apply_ops(
            &[Op::DeleteNote {
                path: vp("none.md"),
            }],
            &APP,
        )
        .unwrap_err();
    assert_eq!(e.code, "notFound");
}

#[test]
fn r_3_10_14_list_folders_hides_views_attachments_and_projects() {
    let (s, _) = session(&[
        ("b/z.md", "# Zed\n"),
        ("b/a.md", "# Alpha\n"),
        ("b/c/d/n.md", "# N\n"),
        ("A/x.md", "# X\n"),
        ("projects/Web/index.md", "# Web\n"),
        ("attachments/notes.md", "# In attachments\n"),
    ]);
    let all = s.list_folders(None).unwrap();
    let paths: Vec<&str> = all.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["", "A", "b", "b/c", "b/c/d"]);
    assert_eq!(all[0].name, "Personal");
    assert_eq!(all[0].folders, ["A", "b"]);
    let mut root_notes: Vec<&str> = all[0].notes.iter().map(|n| n.path.as_str()).collect();
    root_notes.sort_unstable();
    assert_eq!(root_notes, ["AGENTS.md", "Inbox.md"]);
    let b = &all[2];
    assert_eq!(b.name, "b");
    assert_eq!(b.folders, ["b/c"]);
    let titles: Vec<&str> = b.notes.iter().map(|n| n.title.as_str()).collect();
    assert_eq!(titles, ["Alpha", "Zed"]);
    assert_eq!(all[3].notes.len(), 0);
    let web = s.list_folders(Some("projects/Web")).unwrap();
    assert_eq!(web.len(), 1);
    assert_eq!(web[0].path, "projects/Web");
    assert_eq!(web[0].notes[0].path, vp("projects/Web/index.md"));
    let sub = s.list_folders(Some("b/c")).unwrap();
    let paths: Vec<&str> = sub.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["b/c", "b/c/d"]);
    assert_eq!(s.list_folders(Some(".vault")).unwrap_err().code, "invalid");
}

#[test]
fn r_3_1_60_delete_task_removes_its_subtree() {
    let (mut s, _) = session(&[(
        "n.md",
        "# N\n\n- [ ] Keep\n- [ ] Drop @id(t-drop1)\n  Some words.\n  - [ ] Sub\n- [ ] After\n",
    )]);
    let r = apply(
        &mut s,
        Op::DeleteTask {
            task: at("n.md", 4),
        },
    );
    assert_eq!(text(&s, "n.md"), "# N\n\n- [ ] Keep\n- [ ] After\n");
    assert_eq!(r.task, None);
    undo_all(&mut s, &r);
    assert!(text(&s, "n.md").contains("Drop @id(t-drop1)"));
}

#[test]
fn r_3_1_61_set_description_replaces_the_lines() {
    let (mut s, _) = session(&[(
        "n.md",
        "# N\n\n- [ ] Plan\n    Old one.\n    Old two.\n  - [ ] Sub\n- [ ] Bare",
    )]);
    apply(
        &mut s,
        Op::SetDescription {
            task: at("n.md", 3),
            lines: vec!["New text.".into()],
        },
    );
    assert_eq!(
        text(&s, "n.md"),
        "# N\n\n- [ ] Plan\n    New text.\n  - [ ] Sub\n- [ ] Bare"
    );
    // The last line, without a terminator, at the task's indent plus two spaces.
    apply(
        &mut s,
        Op::SetDescription {
            task: at("n.md", 6),
            lines: vec!["One".into(), "Two".into()],
        },
    );
    assert!(text(&s, "n.md").ends_with("- [ ] Bare\n  One\n  Two\n"));
    apply(
        &mut s,
        Op::SetDescription {
            task: at("n.md", 3),
            lines: vec![],
        },
    );
    assert!(text(&s, "n.md").starts_with("# N\n\n- [ ] Plan\n  - [ ] Sub\n"));
    for bad in ["- [ ] not a line", "", "a\nb"] {
        let e = s
            .apply_ops(
                &[Op::SetDescription {
                    task: at("n.md", 3),
                    lines: vec![bad.into()],
                }],
                &APP,
            )
            .unwrap_err();
        assert_eq!(e.code, "invalid", "{bad:?}");
    }
}

#[test]
fn field_change_json_round_trips_every_variant() {
    // Regression: `Title` was a newtype variant of an internally tagged enum, which serde
    // cannot (de)serialize, so `update_task` with a title failed over JSON.
    let all = [
        FieldChange::Set {
            key: "due".into(),
            value: Some("2026-11-30T09:00".into()),
        },
        FieldChange::Set {
            key: "flag".into(),
            value: None,
        },
        FieldChange::Add {
            key: "remind".into(),
            value: Some("2026-11-30T08:00".into()),
        },
        FieldChange::Remove { key: "p".into() },
        FieldChange::Title {
            title: "New title".into(),
        },
    ];
    for c in all {
        let v = serde_json::to_value(&c).unwrap();
        assert_eq!(serde_json::from_value::<FieldChange>(v).unwrap(), c);
    }
    let (mut s, _) = session(&[("n.md", "# N\n\n- [ ] Old @p(2)\n")]);
    let op: Op = serde_json::from_value(serde_json::json!({
        "kind": "update_task",
        "task": {"vault": "v1", "path": "n.md", "line": 3, "id": null},
        "changes": [{"kind": "title", "title": "x"}, {"kind": "remove", "key": "p"}],
    }))
    .unwrap();
    s.apply_ops(&[op], &APP).unwrap();
    assert!(text(&s, "n.md").contains("- [ ] x"));
    assert!(!text(&s, "n.md").contains("@p(2)"));
}

proptest! {
    #[test]
    fn r_3_10_15_any_title_names_a_portable_note(title in "\\PC{0,40}") {
        let stem = super::super::files::note_stem(&title);
        let path = VaultPath::new(&format!("{stem}.md"));
        if let Ok(p) = path {
            prop_assert!(p.is_markdown());
            prop_assert!(!p.as_str().contains(['#', '[', ']', '/']));
        }
    }
}

/// The paths a storage lists, as written, without the files a new vault starts with.
fn listed(fs: &dyn Fs) -> Vec<String> {
    fs.list()
        .unwrap()
        .files
        .iter()
        .map(|p| p.as_str().to_owned())
        .filter(|p| {
            let started = p.starts_with(".vault/") || p.starts_with("views/");
            !started && !["AGENTS.md", "Inbox.md"].contains(&p.as_str())
        })
        .collect()
}

/// How many changes history holds.
fn history_len(s: &Session) -> usize {
    s.vault
        .history()
        .list(&crate::history::ChangeFilter::default())
        .unwrap()
        .len()
}

/// Asserts that each op is refused as a change of a folder's letter case where storage folds
/// case (R-3.10.16).
fn refused_as_folder_case<const N: usize>(s: &mut Session, ops: [Op; N]) {
    for op in ops {
        let e = s.apply_ops(&[op], &APP).unwrap_err();
        assert_eq!(e.code, "invalid", "{}", e.message);
        assert!(e.message.contains("another name first"), "{}", e.message);
    }
}

#[test]
fn r_3_10_16_a_case_only_rename_works_where_the_filesystem_folds_case() {
    // R-3.1.3: `plan.md` and `Plan.md` are the same note; on macOS and Windows the storage
    // reads one as the other, which is not a clash with the note itself.
    let fs = Arc::new(crate::vault::FoldingFs::default());
    let (mut s, fs) = session_on(
        fs,
        &[
            ("notes/plan.md", "# Plan\n"),
            ("Home.md", "# Home\n\n[[notes/plan]]\n"),
        ],
    );
    let r = apply(
        &mut s,
        Op::RenameNote {
            path: vp("notes/plan.md"),
            to: vp("notes/Plan.md"),
        },
    );
    assert_eq!(listed(&*fs), ["Home.md", "notes/Plan.md"]);
    assert_eq!(text(&s, "Home.md"), "# Home\n\n[[notes/Plan]]\n");
    undo_all(&mut s, &r);
    assert_eq!(listed(&*fs), ["Home.md", "notes/plan.md"]);
    assert_eq!(text(&s, "Home.md"), "# Home\n\n[[notes/plan]]\n");
    // A folder keeps its spelling there, whatever its files are renamed to, so renaming it only
    // in letter case is `invalid` and changes nothing: neither the files, nor the links to them,
    // nor history (R-3.10.16).
    let (mut s, fs) = session_on(
        Arc::new(crate::vault::FoldingFs::default()),
        &[
            ("Work/a.md", "# A\n"),
            ("Work/b.md", "# B\n"),
            ("Home.md", "# Home\n\n[[Work/a]]\n"),
        ],
    );
    let changes = history_len(&s);
    refused_as_folder_case(
        &mut s,
        [
            Op::RenameFolder {
                from: "Work".into(),
                to: "work".into(),
            },
            Op::RenameNote {
                path: vp("Work/a.md"),
                to: vp("work/a.md"),
            },
        ],
    );
    assert_eq!(listed(&*fs), ["Home.md", "Work/a.md", "Work/b.md"]);
    assert_eq!(text(&s, "Home.md"), "# Home\n\n[[Work/a]]\n");
    assert_eq!(history_len(&s), changes);
    // Through another name, as the error says, it is renamed.
    for (from, to) in [("Work", "Work-"), ("Work-", "work")] {
        apply(
            &mut s,
            Op::RenameFolder {
                from: from.into(),
                to: to.into(),
            },
        );
    }
    assert_eq!(listed(&*fs), ["Home.md", "work/a.md", "work/b.md"]);
}

#[test]
fn r_3_10_16_a_case_only_rename_on_a_case_sensitive_filesystem() {
    let (mut s, fs) = session(&[("Work/a.md", "# A\n"), ("x/plan.md", "# P\n")]);
    apply(
        &mut s,
        Op::RenameFolder {
            from: "Work".into(),
            to: "work".into(),
        },
    );
    apply(
        &mut s,
        Op::RenameNote {
            path: vp("x/plan.md"),
            to: vp("x/Plan.md"),
        },
    );
    assert_eq!(listed(&*fs), ["work/a.md", "x/Plan.md"]);
    // Where both spellings are files, the other one is a clash.
    fs.write_atomic(&vp("x/plan.md"), b"# Other\n").unwrap();
    s.reload().unwrap();
    let e = s
        .apply_ops(
            &[Op::RenameNote {
                path: vp("x/Plan.md"),
                to: vp("x/plan.md"),
            }],
            &APP,
        )
        .unwrap_err();
    assert_eq!(e.code, "conflict");
    assert_eq!(text(&s, "x/plan.md"), "# Other\n");
}

#[test]
fn r_3_10_16_rename_folder_onto_a_taken_folder_is_a_conflict() {
    // R-3.10.16: a target that exists is `conflict`, ignoring letter case; nothing moves.
    let (mut s, fs) = session(&[
        ("work/a.md", "# A\n"),
        ("archive/x.md", "# X\n"),
        ("Home.md", "# Home\n\n[[work/a]]\n"),
    ]);
    for to in ["archive", "Archive", "archive/x.md"] {
        let e = s
            .apply_ops(
                &[Op::RenameFolder {
                    from: "work".into(),
                    to: to.into(),
                }],
                &APP,
            )
            .unwrap_err();
        assert_eq!(e.code, "conflict", "{to}");
        assert_eq!(listed(&*fs), ["Home.md", "archive/x.md", "work/a.md"]);
        assert_eq!(text(&s, "Home.md"), "# Home\n\n[[work/a]]\n");
    }
    // The folder's own parent is taken too: moving `work/sub` onto `work` would flatten it.
    let (mut s, fs) = session(&[("work/sub/n.md", "# N\n")]);
    for to in ["work", "Work"] {
        let e = s
            .apply_ops(
                &[Op::RenameFolder {
                    from: "work/sub".into(),
                    to: to.into(),
                }],
                &APP,
            )
            .unwrap_err();
        assert_eq!(e.code, "conflict", "{to}");
        assert_eq!(listed(&*fs), ["work/sub/n.md"]);
    }
}

#[test]
fn r_3_10_16_a_rename_that_fails_part_way_is_undone() {
    // The link rewrites are written before the file moves; a move that fails takes them back,
    // so no link points at a note that is not there.
    let (mut s, fs) = session_on(
        Arc::new(crate::vault::TestFs::default()),
        &[
            ("notes/Plan.md", "# Plan\n"),
            ("notes/Zed.md", "# Zed\n"),
            ("Home.md", "# Home\n\n[[notes/Plan]] [[notes/Zed]]\n"),
        ],
    );
    *fs.fail_rename.lock().unwrap() = Some(vp("notes/Plan.md"));
    let e = s
        .apply_ops(
            &[Op::RenameNote {
                path: vp("notes/Plan.md"),
                to: vp("notes/Roadmap.md"),
            }],
            &APP,
        )
        .unwrap_err();
    assert_ne!(e.code, "conflict");
    assert_eq!(
        text(&s, "Home.md"),
        "# Home\n\n[[notes/Plan]] [[notes/Zed]]\n"
    );
    assert_eq!(listed(&*fs), ["Home.md", "notes/Plan.md", "notes/Zed.md"]);
    // A folder whose second file cannot move: the first move and the links are undone too.
    *fs.fail_rename.lock().unwrap() = Some(vp("notes/Zed.md"));
    s.apply_ops(
        &[Op::RenameFolder {
            from: "notes".into(),
            to: "old".into(),
        }],
        &APP,
    )
    .unwrap_err();
    assert_eq!(
        text(&s, "Home.md"),
        "# Home\n\n[[notes/Plan]] [[notes/Zed]]\n"
    );
    assert_eq!(listed(&*fs), ["Home.md", "notes/Plan.md", "notes/Zed.md"]);
}

#[test]
fn r_3_10_16_a_note_moved_into_another_spelling_of_a_folder_is_refused_where_storage_folds_case() {
    // Regression: on macOS and Windows a note moved to `work/` lands in `Work/` as it is spelt,
    // so the session would track a name the disk does not have and index the note twice. As a
    // folder renamed only in letter case, it is `invalid` and changes nothing (R-3.10.16).
    let files = [
        ("Work/a.md", "# A\n"),
        ("Other/x.md", "# X\n"),
        ("Home.md", "# Home\n\n[[Work/a]] [[Other/x]]\n"),
    ];
    let (mut s, fs) = session_on(Arc::new(crate::vault::FoldingFs::default()), &files);
    let changes = history_len(&s);
    refused_as_folder_case(
        &mut s,
        [
            Op::RenameNote {
                path: vp("Work/a.md"),
                to: vp("work/b.md"),
            },
            Op::MoveNote {
                path: vp("Other/x.md"),
                folder: "work".into(),
            },
        ],
    );
    assert_eq!(listed(&*fs), ["Home.md", "Other/x.md", "Work/a.md"]);
    assert_eq!(text(&s, "Home.md"), files[2].1);
    assert_eq!(history_len(&s), changes);
    // Spelt as the folder is, the move is done; the note is listed and known once.
    apply(
        &mut s,
        Op::MoveNote {
            path: vp("Other/x.md"),
            folder: "Work".into(),
        },
    );
    assert_eq!(listed(&*fs), ["Home.md", "Work/a.md", "Work/x.md"]);
    s.reload().unwrap();
    let notes: Vec<&str> = s.notes().map(|n| n.path.as_str()).collect();
    assert_eq!(notes.iter().filter(|p| p.ends_with("/x.md")).count(), 1);
    // Where storage keeps case, `work/` is another folder, and the move is done.
    let (mut s, fs) = session(&files);
    apply(
        &mut s,
        Op::RenameNote {
            path: vp("Work/a.md"),
            to: vp("work/b.md"),
        },
    );
    assert_eq!(listed(&*fs), ["Home.md", "Other/x.md", "work/b.md"]);
}

#[test]
fn r_3_10_16_a_project_rename_that_fails_part_way_undoes_the_keys_it_wrote() {
    // A project folder without an index.md gets one with its key before it moves, and a
    // project numbered after it gets its key too (R-3.10.16); a move that fails takes both
    // back, so no index.md is left behind and no key is written.
    let files = [
        ("projects/Web/plan.md", "# Plan\n\n- [ ] Design\n"),
        ("zeta/web/index.md", "---\ntype: project\n---\n# Zeta web\n"),
        ("Home.md", "# Home\n\n[[projects/Web/plan]] @project(web)\n"),
    ];
    let (mut s, fs) = session_on(Arc::new(crate::vault::TestFs::default()), &files);
    let (before, changes) = (listed(&*fs), history_len(&s));
    *fs.fail_rename.lock().unwrap() = Some(vp("projects/Web/plan.md"));
    s.apply_ops(
        &[Op::RenameFolder {
            from: "projects/Web".into(),
            to: "projects/Website".into(),
        }],
        &APP,
    )
    .unwrap_err();
    assert_eq!(listed(&*fs), before);
    for (path, body) in files {
        assert_eq!(text(&s, path), body, "{path}");
    }
    assert!(fs.read(&vp("projects/Web/index.md")).unwrap().is_none());
    assert!(fs.read(&vp("projects/Website/index.md")).unwrap().is_none());
    // Each change made is undone by one more, so history keeps both: an even count.
    let made = history_len(&s) - changes;
    assert!(made > 0 && made.is_multiple_of(2), "{made}");
    // The same for a project's index.md renamed on its own.
    let files = [
        ("areas/Web/index.md", "---\ntype: project\n---\n# Web\n"),
        ("zeta/web/index.md", "---\ntype: project\n---\n# Zeta web\n"),
        ("Home.md", "# Home\n\n- [ ] Call @project(web)\n"),
    ];
    let (mut s, fs) = session_on(Arc::new(crate::vault::TestFs::default()), &files);
    let before = listed(&*fs);
    *fs.fail_rename.lock().unwrap() = Some(vp("areas/Web/index.md"));
    s.apply_ops(
        &[Op::RenameNote {
            path: vp("areas/Web/index.md"),
            to: vp("areas/Website/index.md"),
        }],
        &APP,
    )
    .unwrap_err();
    assert_eq!(listed(&*fs), before);
    for (path, body) in files {
        assert_eq!(text(&s, path), body, "{path}");
    }
}

#[test]
fn r_3_6_42_a_rename_whose_heading_cannot_be_written_is_undone() {
    // R-3.6.42: if the heading cannot be written after the rename, the rename and its link
    // rewrites are undone, so the op's error leaves the vault as it was.
    let files = [
        ("notes/Plan.md", "# Plan\n"),
        ("Home.md", "# Home\n\n[[notes/Plan]]\n"),
    ];
    let (mut s, fs) = session_on(Arc::new(crate::vault::TestFs::default()), &files);
    let before = listed(&*fs);
    *fs.fail_swap.lock().unwrap() = Some(vp("notes/Road.md"));
    let e = s
        .apply_ops(
            &[Op::RenameNoteAs {
                path: vp("notes/Plan.md"),
                name: "Road".into(),
            }],
            &APP,
        )
        .unwrap_err();
    assert_ne!(e.code, "conflict", "{}", e.message);
    assert_eq!(listed(&*fs), before);
    for (path, body) in files {
        assert_eq!(text(&s, path), body, "{path}");
    }
    assert!(s.note(&vp("notes/Road.md")).is_none());
}

#[test]
fn r_3_10_16_a_folder_move_rewrites_every_link_in_one_pass() {
    // R-3.1.49, R-3.1.59: links between moved notes stay as they read, a moved note's links
    // out of the folder get their new relative path, and links into it the new path.
    let (mut s, fs) = session(&[
        (
            "work/x.md",
            "# X\n\n[y](y.md) [o](../Other.md) [[Other]] [i](pic.png) ![[work/pic.png]]\n",
        ),
        ("work/y.md", "# Y\n\n[[x]] [x](x.md)\n"),
        ("Other.md", "# Other\n\n[x](work/x.md) [[work/y]]\n"),
    ]);
    fs.write_atomic(&vp("work/pic.png"), b"png").unwrap();
    s.reload().unwrap();
    let r = apply(
        &mut s,
        Op::RenameFolder {
            from: "work".into(),
            to: "a/b".into(),
        },
    );
    assert_eq!(
        text(&s, "a/b/x.md"),
        "# X\n\n[y](y.md) [o](../../Other.md) [[Other]] [i](pic.png) ![[a/b/pic.png]]\n"
    );
    assert_eq!(text(&s, "a/b/y.md"), "# Y\n\n[[x]] [x](x.md)\n");
    assert_eq!(text(&s, "Other.md"), "# Other\n\n[x](a/b/x.md) [[a/b/y]]\n");
    // One change for the links of each edited note, then one per moved file.
    assert_eq!(r.changes.len(), 2 + 3);
}

#[test]
fn r_3_6_42_rename_rewrites_the_heading_that_is_the_title() {
    // Regression (review question, answered "as recommended." 2026-11-27): Rename in the tree
    // renames the file and, when the first `# ` heading is the old title, that heading too, so
    // the tree shows the typed name; one undo set restores both.
    let (mut s, _) = session(&[
        (
            "notes/Plan.md",
            "---\ntags: [a]\n---\n# Plan   \n\nBody\n# Plan\n",
        ),
        ("notes/Bold.md", "# **Bold**\n"),
        ("notes/Bare.md", "Just text\n"),
        ("Home.md", "# Home\n\n[[notes/Plan]]\n"),
    ]);
    let r = apply(
        &mut s,
        Op::RenameNoteAs {
            path: vp("notes/Plan.md"),
            name: " Road: map ".into(),
        },
    );
    assert_eq!(r.created, Some(vp("notes/Road- map.md")));
    // Only the first heading's text changes; trailing spaces and the rest stay as written.
    assert_eq!(
        text(&s, "notes/Road- map.md"),
        "---\ntags: [a]\n---\n# Road: map   \n\nBody\n# Plan\n"
    );
    assert_eq!(
        s.note(&vp("notes/Road- map.md")).unwrap().title,
        "Road: map"
    );
    assert_eq!(text(&s, "Home.md"), "# Home\n\n[[notes/Road- map]]\n");
    assert_eq!(r.changes.len(), 3);
    undo_all(&mut s, &r);
    assert_eq!(
        text(&s, "notes/Plan.md"),
        "---\ntags: [a]\n---\n# Plan   \n\nBody\n# Plan\n"
    );
    // A heading with markup, or a note titled by its file name, keeps its text.
    for (from, to, body) in [
        ("notes/Bold.md", "notes/Brave.md", "# **Bold**\n"),
        ("notes/Bare.md", "notes/Plain.md", "Just text\n"),
    ] {
        let name = to.trim_start_matches("notes/").trim_end_matches(".md");
        let r = apply(
            &mut s,
            Op::RenameNoteAs {
                path: vp(from),
                name: name.into(),
            },
        );
        assert_eq!(r.created, Some(vp(to)));
        assert_eq!(text(&s, to), body);
    }
    // Renaming to the same file name with a new title rewrites only the heading.
    let r = apply(
        &mut s,
        Op::RenameNoteAs {
            path: vp("notes/Plan.md"),
            name: "Plan?".into(),
        },
    );
    assert_eq!(r.created, Some(vp("notes/Plan-.md")));
    assert!(text(&s, "notes/Plan-.md").contains("# Plan?   \n"));
}

#[test]
fn r_3_6_42_rename_to_a_typed_name_makes_it_portable() {
    // R-3.6.42: the core makes names portable; a `/` renames, never moves.
    let (mut s, fs) = session(&[
        ("notes/Plan.md", "# Plan\n"),
        ("work/a.md", "# A\n"),
        ("Home.md", "# Home\n\n[[notes/Plan]]\n"),
    ]);
    let r = apply(
        &mut s,
        Op::RenameNoteAs {
            path: vp("notes/Plan.md"),
            name: "Q1/Plan: final?".into(),
        },
    );
    assert_eq!(r.created, Some(vp("notes/Q1-Plan- final-.md")));
    assert_eq!(text(&s, "Home.md"), "# Home\n\n[[notes/Q1-Plan- final-]]\n");
    let r = apply(
        &mut s,
        Op::RenameFolderAs {
            from: "work".into(),
            name: "jobs/old".into(),
        },
    );
    assert_eq!(r.created, Some(vp("jobs-old")));
    assert_eq!(
        listed(&*fs),
        ["Home.md", "jobs-old/a.md", "notes/Q1-Plan- final-.md"]
    );
    let e = s
        .apply_ops(
            &[Op::RenameNoteAs {
                path: vp("Home.md"),
                name: "two\nlines".into(),
            }],
            &APP,
        )
        .unwrap_err();
    assert_eq!(e.code, "invalid");
}
