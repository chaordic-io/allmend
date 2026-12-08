// SPDX-License-Identifier: AGPL-3.0-or-later
//! The notes tree's operations (R-3.10.14 to R-3.10.17) and the task removal and description
//! ops (R-3.1.60, R-3.1.61).

use proptest::prelude::*;

use super::*;
use crate::ops::FieldChange;

pub(super) fn apply(s: &mut Session, op: Op) -> ApplyResult {
    s.apply_ops(&[op], &APP).unwrap()
}

pub(super) fn text(s: &Session, path: &str) -> String {
    s.read_note(&vp(path)).unwrap().text
}

pub(super) fn exists(fs: &MemoryFs, path: &str) -> bool {
    fs.read(&vp(path)).unwrap().is_some()
}

/// Undoes every change of `result`, newest first.
pub(super) fn undo_all(s: &mut Session, result: &ApplyResult) {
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
            template: None,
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
            template: None,
        },
    );
    // Taken ignoring letter case: numbered.
    assert_eq!(r.created, Some(vp("notes/plan- q1 -big 2.md")));
    let r = apply(
        &mut s,
        Op::CreateNote {
            folder: String::new(),
            name: "  ".into(),
            template: None,
        },
    );
    assert_eq!(r.created, Some(vp("Untitled.md")));
    assert!(exists(&fs, "Untitled.md"));
    for (folder, name) in [(".allmend", "x"), ("a/.hidden", "x"), ("", "two\nlines")] {
        let e = s
            .apply_ops(
                &[Op::CreateNote {
                    folder: folder.into(),
                    name: name.into(),
                    template: None,
                }],
                &APP,
            )
            .unwrap_err();
        assert_eq!(e.code, "invalid", "{folder} {name}");
    }
}

fn folder_paths(s: &Session, root: Option<&str>) -> Vec<String> {
    s.list_folders(root)
        .unwrap()
        .into_iter()
        .map(|f| f.path)
        .collect()
}

#[test]
fn r_3_10_15_create_folder_makes_an_empty_folder() {
    // R-3.10.15: "New folder" creates a real, empty folder, with no index.md (product owner,
    // 2026-11-27, docs/decisions/2026-11-27-new-folder-makes-an-empty-folder-numeric-dates-follow-the-da.md).
    let (mut s, fs) = session(&[("Areas/x.md", "# X\n")]);
    let r = apply(
        &mut s,
        Op::CreateFolder {
            path: "Areas/Health: body".into(),
        },
    );
    assert_eq!(r.created, Some(vp("Areas/Health- body")));
    assert!(
        r.changes.is_empty(),
        "no file is written, so no history change"
    );
    assert!(!exists(&fs, "Areas/Health- body/index.md"));
    assert_eq!(fs.empty_folders().unwrap(), [vp("Areas/Health- body")]);
    // The tree shows it, in its parent.
    let tree = s.list_folders(None).unwrap();
    let areas = tree.iter().find(|f| f.path == "Areas").unwrap();
    assert_eq!(areas.folders, ["Areas/Health- body"]);
    let health = tree
        .iter()
        .find(|f| f.path == "Areas/Health- body")
        .unwrap();
    assert!(health.notes.is_empty() && health.folders.is_empty());
    // A folder that exists, holding a file or empty, in any letter case, is taken.
    for taken in ["areas", "areas/health- BODY"] {
        let e = s
            .apply_ops(&[Op::CreateFolder { path: taken.into() }], &APP)
            .unwrap_err();
        assert_eq!(e.code, "conflict", "{taken}");
    }
    let e = s
        .apply_ops(&[Op::CreateFolder { path: "/".into() }], &APP)
        .unwrap_err();
    assert_eq!(e.code, "invalid");
    // A note created in it makes it a folder holding a note; moving that note out empties it,
    // and a folder the vault empties is removed (R-3.3.5).
    let n = apply(
        &mut s,
        Op::CreateNote {
            folder: "Areas/Health- body".into(),
            name: "Run".into(),
            template: None,
        },
    )
    .created
    .unwrap();
    assert_eq!(fs.empty_folders().unwrap(), Vec::<VaultPath>::new());
    apply(
        &mut s,
        Op::MoveNote {
            path: n,
            folder: String::new(),
        },
    );
    assert_eq!(fs.empty_folders().unwrap(), Vec::<VaultPath>::new());
    assert!(!folder_paths(&s, None).contains(&"Areas/Health- body".to_owned()));
}

#[test]
fn r_3_10_15_nested_empty_folders_are_listed_with_their_parents() {
    // R-3.10.14, R-3.10.15
    let (mut s, _) = session(&[("b/n.md", "# N\n")]);
    apply(
        &mut s,
        Op::CreateFolder {
            path: "a/b/c".into(),
        },
    );
    apply(&mut s, Op::CreateFolder { path: "b/e".into() });
    assert_eq!(
        folder_paths(&s, None),
        ["", "a", "a/b", "a/b/c", "b", "b/e"]
    );
    assert_eq!(folder_paths(&s, Some("a/b")), ["a/b", "a/b/c"]);
    let root = &s.list_folders(None).unwrap()[0];
    assert_eq!(root.folders, ["a", "b"]);
}

#[test]
fn r_3_10_15_create_folder_on_files_only_storage_is_invalid() {
    // R-3.10.15: storage that keeps files only (the server's store) cannot hold an empty folder.
    struct FilesOnly(MemoryFs);
    impl crate::vault::Fs for FilesOnly {
        fn read(&self, p: &VaultPath) -> Result<Option<Vec<u8>>, crate::vault::FsError> {
            self.0.read(p)
        }
        fn write_atomic(&self, p: &VaultPath, d: &[u8]) -> Result<(), crate::vault::FsError> {
            self.0.write_atomic(p, d)
        }
        fn append(&self, p: &VaultPath, d: &[u8]) -> Result<(), crate::vault::FsError> {
            self.0.append(p, d)
        }
        fn rename(&self, a: &VaultPath, b: &VaultPath) -> Result<(), crate::vault::FsError> {
            self.0.rename(a, b)
        }
        fn remove(&self, p: &VaultPath) -> Result<(), crate::vault::FsError> {
            self.0.remove(p)
        }
        fn list(&self) -> Result<crate::vault::Listing, crate::vault::FsError> {
            self.0.list()
        }
        fn swap(
            &self,
            p: &VaultPath,
            e: Option<&crate::vault::ContentHash>,
            n: Option<&[u8]>,
        ) -> Result<crate::vault::SwapOutcome, crate::vault::FsError> {
            self.0.swap(p, e, n)
        }
        fn with_lock(
            &self,
            f: &mut dyn FnMut() -> Result<(), crate::vault::FsError>,
        ) -> Result<(), crate::vault::FsError> {
            self.0.with_lock(f)
        }
    }
    let (mut s, fs) = session_on(
        Arc::new(FilesOnly(MemoryFs::new())),
        &[("p/q/n.md", "# N\n")],
    );
    let e = s
        .apply_ops(&[Op::CreateFolder { path: "a".into() }], &APP)
        .unwrap_err();
    assert_eq!(e.code, "invalid");
    // Deleting a folder there keeps working: there is no empty parent to keep.
    apply(&mut s, Op::DeleteFolder { path: "p/q".into() });
    assert!(
        fs.list()
            .unwrap()
            .files
            .iter()
            .all(|f| !f.as_str().starts_with("p/"))
    );
}

#[test]
fn r_3_10_16_rename_and_delete_empty_folders() {
    // R-3.10.15 to R-3.10.17: an empty folder, or one holding empty folders, renames, moves and
    // deletes as one holding files does.
    let (mut s, fs) = session(&[("p/n.md", "# N\n"), ("q/m.md", "# M\n")]);
    apply(&mut s, Op::CreateFolder { path: "e/f".into() });
    apply(&mut s, Op::CreateFolder { path: "p/g".into() });
    apply(
        &mut s,
        Op::RenameFolder {
            from: "e".into(),
            to: "x".into(),
        },
    );
    assert_eq!(fs.empty_folders().unwrap(), [vp("p/g"), vp("x"), vp("x/f")]);
    // A folder holding files and an empty folder moves both.
    apply(
        &mut s,
        Op::RenameFolder {
            from: "p".into(),
            to: "x/p".into(),
        },
    );
    assert!(exists(&fs, "x/p/n.md"));
    assert_eq!(fs.empty_folders().unwrap(), [vp("x/f"), vp("x/p/g")]);
    // A target that is an empty folder is taken.
    let e = s
        .apply_ops(
            &[Op::RenameFolder {
                from: "q".into(),
                to: "X/F".into(),
            }],
            &APP,
        )
        .unwrap_err();
    assert_eq!(e.code, "conflict");
    // A case-only rename of an empty folder.
    apply(
        &mut s,
        Op::RenameFolder {
            from: "x/f".into(),
            to: "x/F".into(),
        },
    );
    assert_eq!(fs.empty_folders().unwrap(), [vp("x/F"), vp("x/p/g")]);
    // Deleting a folder removes its empty folders, and keeps the folder that held it.
    apply(&mut s, Op::DeleteFolder { path: "x/p".into() });
    assert!(!exists(&fs, "x/p/n.md"));
    // `x` holds no file at any depth now, so it is empty too.
    assert_eq!(fs.empty_folders().unwrap(), [vp("x"), vp("x/F")]);
    apply(&mut s, Op::DeleteFolder { path: "x/F".into() });
    assert_eq!(fs.empty_folders().unwrap(), [vp("x")]);
    apply(&mut s, Op::DeleteFolder { path: "x".into() });
    assert_eq!(fs.empty_folders().unwrap(), Vec::<VaultPath>::new());
    let e = s
        .apply_ops(&[Op::DeleteFolder { path: "x".into() }], &APP)
        .unwrap_err();
    assert_eq!(e.code, "notFound");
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
        // Marked, as every project is (docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md;
        // `projects/Web` had no index.md here before it, and the rename created one).
        ("projects/Web/index.md", "---\ntype: project\n---\n# Web\n"),
        ("projects/Web/plan.md", "# Plan\n\n- [ ] Design\n"),
        (
            "projects/Shop/index.md",
            "---\ntype: project\n---\n# Shop\n",
        ),
        (
            "projects/Keyed/index.md",
            "---\ntype: project\nkey: kd\n---\n# Keyed\n",
        ),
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
        "---\ntype: project\nkey: web\n---\n# Web\n"
    );
    assert!(!exists(&fs, "projects/Web/index.md"));
    assert_eq!(key_of(&s, "projects/Website"), Some(("web".into(), 2)));
    // The other project numbered after it keeps its key too.
    assert_eq!(key_of(&s, "zeta/web"), Some(("web-2".into(), 0)));
    undo_all(&mut s, &r);
    assert_eq!(
        text(&s, "projects/Web/index.md"),
        "---\ntype: project\n---\n# Web\n"
    );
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
        "---\ntype: project\nkey: shop\n---\n# Shop\n"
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
fn r_3_10_16_a_project_index_is_never_renamed_to_another_name() {
    // Regression (review question, "yes on all", product owner, 2026-11-27): renaming
    // `projects/web/index.md` (key `site`) to "Website" gave `projects/web/Website.md`, and the
    // project quietly lost its key, title and status; `@project(site)` tasks stopped resolving.
    // A rename or move of a project's index.md to a path that is no index.md is `invalid`,
    // names the project and changes nothing (R-3.10.16).
    let files = [
        (
            "projects/web/index.md",
            "---\ntype: project\nkey: site\nstatus: active\n---\n# Website\n",
        ),
        ("areas/Ops/index.md", "---\ntype: project\n---\n# Ops\n"),
        ("Home.md", "# Home\n\n- [ ] Ship @project(site)\n"),
    ];
    let (mut s, fs) = session(&files);
    let changes = history_len(&s);
    for op in [
        Op::RenameNoteAs {
            path: vp("projects/web/index.md"),
            name: "Website".into(),
        },
        Op::RenameNote {
            path: vp("projects/web/index.md"),
            to: vp("projects/web/Website.md"),
        },
        Op::RenameNote {
            path: vp("projects/web/index.md"),
            to: vp("archive/web.md"),
        },
        Op::RenameNote {
            path: vp("areas/Ops/index.md"),
            to: vp("areas/Ops/ops.md"),
        },
    ] {
        let e = s.apply_ops(std::slice::from_ref(&op), &APP).unwrap_err();
        assert_eq!(e.code, "invalid", "{op:?}: {}", e.message);
        assert!(e.message.contains("project"), "{}", e.message);
    }
    let e = s
        .apply_ops(
            &[Op::RenameNote {
                path: vp("projects/web/index.md"),
                to: vp("projects/web/Website.md"),
            }],
            &APP,
        )
        .unwrap_err();
    assert!(e.message.contains("`site`"), "{}", e.message);
    assert_eq!(
        listed(&*fs),
        ["Home.md", "areas/Ops/index.md", "projects/web/index.md"]
    );
    assert_eq!(text(&s, "projects/web/index.md"), files[0].1);
    assert_eq!(history_len(&s), changes);
    let p = s.list_projects();
    let site = p.iter().find(|p| p.key == "site").unwrap();
    assert_eq!(site.open_tasks, 1);
    // Renaming the folder still renames the project, which keeps its key and tasks.
    apply(
        &mut s,
        Op::RenameFolderAs {
            from: "projects/web".into(),
            name: "Website".into(),
        },
    );
    let p = s.list_projects();
    let site = p.iter().find(|p| p.key == "site").unwrap();
    assert_eq!(
        (site.folder.as_str(), site.open_tasks),
        ("projects/Website", 1)
    );
    // As does moving the index note to another project folder's index.md.
    apply(
        &mut s,
        Op::RenameNote {
            path: vp("areas/Ops/index.md"),
            to: vp("areas/Operations/index.md"),
        },
    );
    assert!(exists(&fs, "areas/Operations/index.md"));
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
fn r_3_10_14_list_folders_hides_views_and_attachments_and_shows_projects() {
    // R-3.10.14: the projects folder is in the tree, as notes (product owner, 2026-11-27:
    // "Project folders should be first class notes in our new notes navigation tab.").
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
    assert_eq!(
        paths,
        ["", "A", "b", "b/c", "b/c/d", "projects", "projects/Web"]
    );
    assert_eq!(all[0].name, "Personal");
    assert_eq!(all[0].folders, ["A", "b", "projects"]);
    assert_eq!(all[5].folders, ["projects/Web"]);
    assert_eq!(all[6].notes[0].path, vp("projects/Web/index.md"));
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
    assert_eq!(
        s.list_folders(Some(".allmend")).unwrap_err().code,
        "invalid"
    );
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

/// A task with prose, a context list, comments and an Outcome, as the app and agents write them.
const WITH_BLOCKS: &str = "# N\n\n- [ ] Plan @id(t-plan1)\n  Compare three options.\n  Context:\n    - [[Budget]] the numbers\n  Comments:\n    - 2026-12-06 14:02 agent:claude: Looked at three vendors.\n  Outcome: Sanity\n";

#[test]
fn r_3_1_61_editing_the_detail_s_description_keeps_the_lists() {
    // Regression (owner 2026-12-08; docs/decisions/2026-12-08-the-task-details-description-box-
    // holds-only-the-prose.md): the detail gave every description line, the box sent them back
    // with a word changed, and the comment bullets failed the read-back (`invalid`).
    let (mut s, _) = session(&[("n.md", WITH_BLOCKS)]);
    let detail = s.get_task(&at("n.md", 3)).unwrap();
    assert_eq!(detail.description, ["Compare three options."]);
    assert_eq!(detail.outcome.as_deref(), Some("Sanity"));
    assert_eq!(detail.comments.len(), 1);
    let lines: Vec<String> = detail
        .description
        .iter()
        .map(|l| l.replace("three", "four"))
        .collect();
    apply(
        &mut s,
        Op::SetDescription {
            task: at("n.md", 3),
            lines,
        },
    );
    assert_eq!(
        text(&s, "n.md"),
        WITH_BLOCKS.replace("three options", "four options")
    );
}

#[test]
fn r_3_1_61_clearing_the_detail_s_description_keeps_the_lists() {
    // Regression: clearing the box deleted the comments, the context list and the Outcome.
    let (mut s, _) = session(&[("n.md", WITH_BLOCKS)]);
    apply(
        &mut s,
        Op::SetDescription {
            task: at("n.md", 3),
            lines: vec![],
        },
    );
    assert_eq!(
        text(&s, "n.md"),
        WITH_BLOCKS.replace("  Compare three options.\n", "")
    );
    let detail = s.get_task(&at("n.md", 3)).unwrap();
    assert_eq!(detail.description, Vec::<String>::new());
    assert_eq!(detail.comments.len(), 1);
    assert_eq!(detail.outcome.as_deref(), Some("Sanity"));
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
    let (mut s, _) = session(&[("n.md", "# N\n\n- [ ] Old @p(medium)\n")]);
    let op: Op = serde_json::from_value(serde_json::json!({
        "kind": "update_task",
        "task": {"vault": "v1", "path": "n.md", "line": 3, "id": null},
        "changes": [{"kind": "title", "title": "x"}, {"kind": "remove", "key": "p"}],
    }))
    .unwrap();
    s.apply_ops(&[op], &APP).unwrap();
    assert!(text(&s, "n.md").contains("- [ ] x"));
    assert!(!text(&s, "n.md").contains("@p(medium)"));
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
            let started = p.starts_with(".allmend/") || p.starts_with("views/");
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

/// Asserts that each op is refused as a move into another letter-case spelling of a folder
/// where storage folds case (R-3.10.16).
fn refused_as_folder_case<const N: usize>(s: &mut Session, ops: [Op; N]) {
    refused_saying(s, ops, "rename the folder itself");
}

/// Asserts that each op is `invalid` with a message that contains `says`.
fn refused_saying<const N: usize>(s: &mut Session, ops: [Op; N], says: &str) {
    for op in ops {
        let e = s.apply_ops(&[op], &APP).unwrap_err();
        assert_eq!(e.code, "invalid", "{}", e.message);
        assert!(e.message.contains(says), "{}", e.message);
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
    // Regression: the old spelling still reads as the note there, and was kept, so the note
    // was known, listed and indexed twice.
    let notes: Vec<&str> = s.notes().map(|n| n.path.as_str()).collect();
    assert_eq!(notes.iter().filter(|p| p.starts_with("notes/")).count(), 1);
    undo_all(&mut s, &r);
    assert_eq!(listed(&*fs), ["Home.md", "notes/plan.md"]);
    assert_eq!(text(&s, "Home.md"), "# Home\n\n[[notes/plan]]\n");
}

/// A folding-storage session with `Work/` holding two notes (one in a subfolder) and a note
/// linking to both.
fn work_on_folding_storage() -> (Session, Arc<crate::vault::FoldingFs>) {
    session_on(
        Arc::new(crate::vault::FoldingFs::default()),
        &[
            ("Work/a.md", "# A\n"),
            ("Work/sub/b.md", "# B\n"),
            ("Home.md", "# Home\n\n[[Work/a]] [[Work/sub/b]]\n"),
        ],
    )
}

const WORK_HOME: &str = "# Home\n\n[[Work/a]] [[Work/sub/b]]\n";

fn rename_work(to: &str) -> Op {
    Op::RenameFolder {
        from: "Work".into(),
        to: to.into(),
    }
}

#[test]
fn r_3_10_16_a_folder_renamed_only_in_case_where_storage_folds_case() {
    // Review question ("yes on all", product owner, 2026-11-27): on macOS and Windows a folder
    // renamed only in letter case was refused; its files are now moved out to temporary names
    // and back under the new spelling, so the result is the one Linux gives (R-3.10.16).
    let (mut s, fs) = work_on_folding_storage();
    let r = apply(&mut s, rename_work("work"));
    assert_eq!(listed(&*fs), ["Home.md", "work/a.md", "work/sub/b.md"]);
    assert_eq!(text(&s, "Home.md"), "# Home\n\n[[work/a]] [[work/sub/b]]\n");
    assert_eq!(text(&s, "work/sub/b.md"), "# B\n");
    assert!(
        fs.read(&vp(crate::vault::CASE_RENAME_RECORD))
            .unwrap()
            .is_none()
    );
    // One change for the links, one per file; the tree's typed name works the same way.
    assert_eq!(r.changes.len(), 3);
    // Undoing one file's rename there is `invalid` while the folder holds other files, and
    // changes nothing; renaming the folder back does it (assumed 2026-11-27, not confirmed).
    for c in r.changes[1..].iter().rev() {
        let e = s.undo(c.as_str(), &APP).unwrap_err();
        assert_eq!(e.code, "invalid", "{}", e.message);
    }
    assert_eq!(listed(&*fs), ["Home.md", "work/a.md", "work/sub/b.md"]);
    let r = apply(
        &mut s,
        Op::RenameFolderAs {
            from: "work".into(),
            name: "WORK".into(),
        },
    );
    assert_eq!(r.created, Some(vp("WORK")));
    assert_eq!(listed(&*fs), ["Home.md", "WORK/a.md", "WORK/sub/b.md"]);
    s.reload().unwrap();
    let notes: Vec<&str> = s.notes().map(|n| n.path.as_str()).collect();
    let work: Vec<&&str> = notes
        .iter()
        .filter(|p| p.to_lowercase().starts_with("work/"))
        .collect();
    assert_eq!(work, [&"WORK/a.md", &"WORK/sub/b.md"]);
    // A note moved into another spelling of a folder that holds other files still is
    // `invalid`: the folder keeps its spelling while anything is in it.
    let changes = history_len(&s);
    refused_as_folder_case(
        &mut s,
        [Op::RenameNote {
            path: vp("WORK/a.md"),
            to: vp("work/a.md"),
        }],
    );
    assert_eq!(history_len(&s), changes);
}

#[test]
fn r_3_10_16_a_folder_case_rename_the_storage_cannot_do_changes_nothing() {
    // Something the listing leaves out (here a temporary file) keeps the folder's spelling:
    // every file is moved back, the links are put back, and it is `invalid`.
    let (mut s, fs) = work_on_folding_storage();
    fs.write_atomic(&vp("Work/.allmend-tmp-stray"), b"x")
        .unwrap();
    // R-3.10.16: what keeps the folder is something the listing leaves out, so the message
    // says that, not "rename the folder itself" (the advice for moving one note, which the
    // user has just followed; review finding vault-core-vault-history#3).
    refused_saying(
        &mut s,
        [rename_work("work")],
        "holds something the vault does not list",
    );
    assert_eq!(listed(&*fs), ["Home.md", "Work/a.md", "Work/sub/b.md"]);
    assert_eq!(text(&s, "Home.md"), WORK_HOME);
    assert!(
        fs.read(&vp(crate::vault::CASE_RENAME_RECORD))
            .unwrap()
            .is_none()
    );
}

#[test]
fn r_3_10_16_an_interrupted_folder_case_rename_is_repaired_at_open() {
    // R-3.3.5: a folder case rename stopped while its files are under temporary names (here
    // every later rename fails, as when the disk goes away; a crash leaves the same state) is
    // put back where history has the files when the vault is next opened.
    let (mut s, fs) = work_on_folding_storage();
    fs.fail_temp_renames
        .store(true, std::sync::atomic::Ordering::SeqCst);
    s.apply_ops(&[rename_work("work")], &APP).unwrap_err();
    fs.fail_temp_renames
        .store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(listed(&*fs), ["Home.md"]);
    assert!(
        fs.read(&vp(crate::vault::CASE_RENAME_RECORD))
            .unwrap()
            .is_some()
    );
    // The link rewrites were undone at once.
    assert_eq!(text(&s, "Home.md"), WORK_HOME);
    let s = Session::open("v1", fs.clone(), env()).unwrap();
    assert!(s.vault().case_rename_error().is_none());
    assert_eq!(listed(&*fs), ["Home.md", "Work/a.md", "Work/sub/b.md"]);
    assert_eq!(text(&s, "Work/sub/b.md"), "# B\n");
    assert!(
        fs.read(&vp(crate::vault::CASE_RENAME_RECORD))
            .unwrap()
            .is_none()
    );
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
fn r_3_6_42_rename_changes_only_the_file_name() {
    // The file name and the heading change independently: Rename renames the file and leaves
    // the heading, and so the title, as written (product owner, 2026-11-27, "we do the simple
    // thing", docs/decisions/2026-11-27-file-names-and-headings-change-independently.md, which
    // supersedes the heading rewrite of
    // docs/decisions/2026-11-27-renames-keep-project-keys-and-note-titles-new-projects-write.md).
    let plan = "---\ntags: [a]\n---\n# Plan   \n\nBody\n# Plan\n";
    let (mut s, _) = session(&[
        ("notes/Plan.md", plan),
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
    assert_eq!(text(&s, "notes/Road- map.md"), plan);
    assert_eq!(s.note(&vp("notes/Road- map.md")).unwrap().title, "Plan");
    assert_eq!(text(&s, "Home.md"), "# Home\n\n[[notes/Road- map]]\n");
    // The link rewrite and the rename: nothing else is written.
    assert_eq!(r.changes.len(), 2);
    undo_all(&mut s, &r);
    assert_eq!(text(&s, "notes/Plan.md"), plan);
    // The tree lists the note by its file name, which is what it shows (R-3.6.41).
    apply(
        &mut s,
        Op::RenameNoteAs {
            path: vp("notes/Plan.md"),
            name: "Zebra".into(),
        },
    );
    apply(
        &mut s,
        Op::CreateNote {
            folder: "notes".into(),
            name: "Apple".into(),
            template: None,
        },
    );
    let tree = s.list_folders(Some("notes")).unwrap();
    let shown: Vec<(&str, &str)> = tree[0]
        .notes
        .iter()
        .map(|n| (n.path.file_name(), n.title.as_str()))
        .collect();
    assert_eq!(shown, [("Apple.md", "Apple"), ("Zebra.md", "Plan")]);
    // Creating a note still writes its name as the first heading.
    assert_eq!(text(&s, "notes/Apple.md"), "# Apple\n");
}

#[test]
fn r_3_6_41_tree_lists_a_name_before_its_longer_variants() {
    // The tree sorts by the name it shows, without `.md`: "Plan" comes before "Plan 2",
    // although ' ' sorts before '.' (regression: the sort compared "plan.md" with "plan 2.md").
    let (s, _) = session(&[
        ("notes/Plan 2.md", "# Two\n"),
        ("notes/Plan-b.md", "# B\n"),
        ("notes/Plan.md", "# Plan\n"),
        ("notes/Plan (old).md", "# Old\n"),
    ]);
    let tree = s.list_folders(Some("notes")).unwrap();
    let names: Vec<&str> = tree[0].notes.iter().map(|n| n.path.file_name()).collect();
    assert_eq!(
        names,
        ["Plan.md", "Plan (old).md", "Plan 2.md", "Plan-b.md"]
    );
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

#[test]
fn r_3_10_16_a_folder_with_an_empty_folder_renamed_only_in_case_where_storage_folds_case() {
    // Regression: on macOS and Windows an empty folder in `Work/` kept the folder's spelling
    // while its files were moved out, so they came back into `Work/` and the rename was refused.
    // The folder and its empty folders are renamed (R-3.10.16, R-3.10.17).
    let (mut s, fs) = session_on(
        Arc::new(crate::vault::FoldingFs::default()),
        &[("Work/a.md", "# A\n")],
    );
    apply(
        &mut s,
        Op::CreateFolder {
            path: "Work/empty".into(),
        },
    );
    apply(&mut s, rename_work("work"));
    assert_eq!(listed(&*fs), ["work/a.md"]);
    assert_eq!(fs.empty_folders().unwrap(), [vp("work/empty")]);
    assert_eq!(folder_paths(&s, None), ["", "work", "work/empty"]);
}

#[test]
fn r_3_10_16_a_folder_made_in_another_spelling_of_a_folder_is_refused_where_storage_folds_case() {
    // R-3.10.16: on macOS and Windows `work/x` lands in `Work/` as it is spelt, so the tree
    // would be told of a folder the disk does not have; as a note moved there, it is `invalid`
    // and nothing is made, whether `Work/` holds a file or is empty.
    let (mut s, fs) = session_on(
        Arc::new(crate::vault::FoldingFs::default()),
        &[("Work/a.md", "# A\n"), ("q/b.md", "# B\n")],
    );
    apply(
        &mut s,
        Op::CreateFolder {
            path: "Empty".into(),
        },
    );
    for path in ["work/new", "empty/sub/x"] {
        let e = s
            .apply_ops(&[Op::CreateFolder { path: path.into() }], &APP)
            .unwrap_err();
        assert_eq!(e.code, "invalid", "{path}: {}", e.message);
    }
    let e = s
        .apply_ops(
            &[Op::RenameFolder {
                from: "q".into(),
                to: "empty/q".into(),
            }],
            &APP,
        )
        .unwrap_err();
    assert_eq!(e.code, "invalid", "{}", e.message);
    assert_eq!(listed(&*fs), ["Work/a.md", "q/b.md"]);
    assert_eq!(fs.empty_folders().unwrap(), [vp("Empty")]);
    // Spelt as the folder is, it is made.
    let r = apply(
        &mut s,
        Op::CreateFolder {
            path: "Empty/sub".into(),
        },
    );
    assert_eq!(r.created, Some(vp("Empty/sub")));
    assert_eq!(fs.empty_folders().unwrap(), [vp("Empty"), vp("Empty/sub")]);
    // Where storage keeps case, `empty/` is another folder, and both are made.
    let (mut s, fs) = session(&[("q/b.md", "# B\n")]);
    apply(
        &mut s,
        Op::CreateFolder {
            path: "Empty".into(),
        },
    );
    apply(
        &mut s,
        Op::CreateFolder {
            path: "empty/sub".into(),
        },
    );
    apply(
        &mut s,
        Op::RenameFolder {
            from: "q".into(),
            to: "empty/q".into(),
        },
    );
    assert_eq!(listed(&*fs), ["empty/q/b.md"]);
    assert_eq!(fs.empty_folders().unwrap(), [vp("Empty"), vp("empty/sub")]);
}

#[test]
fn r_3_10_17_a_folder_still_holding_a_stray_file_is_left_in_place() {
    // R-3.3.5, R-3.10.16, R-3.10.17: a folder that still holds a file the listing skips (a
    // temporary file another write left) is not removed, and the delete or rename succeeds.
    let (mut s, fs) = session(&[("p/n.md", "# N\n"), ("r/m.md", "# M\n")]);
    apply(&mut s, Op::CreateFolder { path: "p/e".into() });
    apply(&mut s, Op::CreateFolder { path: "r/e".into() });
    fs.write_atomic(&vp("p/.allmend-tmp-1"), b"x").unwrap();
    fs.write_atomic(&vp("r/.allmend-tmp-2"), b"x").unwrap();
    apply(&mut s, Op::DeleteFolder { path: "p".into() });
    assert!(!exists(&fs, "p/n.md"));
    assert!(exists(&fs, "p/.allmend-tmp-1"));
    apply(
        &mut s,
        Op::RenameFolder {
            from: "r".into(),
            to: "x".into(),
        },
    );
    assert!(exists(&fs, "x/m.md"));
    assert!(exists(&fs, "r/.allmend-tmp-2"));
    assert_eq!(fs.empty_folders().unwrap(), [vp("x/e")]);
}

#[test]
fn r_3_3_98_open_daily_note_writes_once_and_finds_it_after() {
    // R-3.3.98: the day's note under `daily_note` (R-3.1.74) is made when missing, with its date
    // as its title (notes-round §Q8(a), assumed 2026-11-30, not confirmed), through history by
    // the actor, undoable; opening it again writes nothing.
    let (mut s, fs) = session(&[]);
    let day = Some(jiff::civil::date(2026, 11, 30));
    let r = apply(&mut s, Op::OpenDailyNote { date: day });
    assert_eq!(r.created, Some(vp("daily/2026-11-30.md")));
    assert_eq!(r.changes.len(), 1);
    assert_eq!(text(&s, "daily/2026-11-30.md"), "# 2026-11-30\n");
    let history = s.history(&HistoryFilter::default()).unwrap();
    assert_eq!(history[0].actor, APP);
    // Idempotent: the note exists, so nothing is written, whatever it holds now.
    apply(
        &mut s,
        Op::AppendToNote {
            path: vp("daily/2026-11-30.md"),
            text: "Met Sam.".into(),
            heading: None,
        },
    );
    let again = apply(&mut s, Op::OpenDailyNote { date: day });
    assert_eq!(again.created, Some(vp("daily/2026-11-30.md")));
    assert!(again.changes.is_empty() && again.files.is_empty());
    assert_eq!(text(&s, "daily/2026-11-30.md"), "# 2026-11-30\nMet Sam.\n");
    // Another day is another note; without a date it is today (the session's day).
    let today = apply(&mut s, Op::OpenDailyNote { date: None });
    let today_path = format!("daily/{}.md", s.today());
    assert_eq!(today.created, Some(vp(&today_path)));
    assert_eq!(today.changes.len(), 1);
    assert_eq!(text(&s, &today_path), format!("# {}\n", s.today()));
    // Undo takes a made note away.
    let made = apply(
        &mut s,
        Op::OpenDailyNote {
            date: Some(jiff::civil::date(2026, 12, 24)),
        },
    );
    assert!(exists(&fs, "daily/2026-12-24.md"));
    undo_all(&mut s, &made);
    assert!(!exists(&fs, "daily/2026-12-24.md"));
}

#[test]
fn r_3_3_98_a_daily_note_that_arrived_unseen_is_returned_not_a_conflict() {
    // R-3.3.98: a day's note another device wrote (through sync or a tool) before the session
    // heard of it is returned and nothing is written, not a `conflict`.
    let (mut s, fs) = session(&[]);
    fs.write_atomic(&vp("daily/2026-12-01.md"), b"# From the phone\n")
        .unwrap();
    let r = apply(
        &mut s,
        Op::OpenDailyNote {
            date: Some(jiff::civil::date(2026, 12, 1)),
        },
    );
    assert_eq!(r.created, Some(vp("daily/2026-12-01.md")));
    assert!(r.changes.is_empty() && r.files.is_empty());
    assert_eq!(text(&s, "daily/2026-12-01.md"), "# From the phone\n");
}

#[test]
fn r_3_3_98_open_daily_note_finds_the_note_in_any_letter_case() {
    // R-3.3.98: a note at the path in another letter case is the day's note: no second one.
    let (mut s, _) = session(&[("Daily/2026-11-30.md", "# Monday\n")]);
    let r = apply(
        &mut s,
        Op::OpenDailyNote {
            date: Some(jiff::civil::date(2026, 11, 30)),
        },
    );
    assert_eq!(r.created, Some(vp("Daily/2026-11-30.md")));
    assert_eq!(r.changes, []);
}

#[test]
fn r_3_3_98_open_daily_note_follows_the_pattern_and_refuses_a_bad_one() {
    // R-3.3.98, R-3.1.74: the vault's own pattern; one that names no note is `invalid` about
    // `daily_note`, and writes nothing.
    let mut config = VaultConfig::new("Personal", "UTC");
    config.daily_note = "Journal/{yyyy}/{MM}/{dd}.md".into();
    let (mut s, fs) = session_configured(Arc::new(MemoryFs::new()), config, &[]);
    let day = Some(jiff::civil::date(2027, 1, 5));
    let r = apply(&mut s, Op::OpenDailyNote { date: day });
    assert_eq!(r.created, Some(vp("Journal/2027/01/05.md")));
    assert!(exists(&fs, "Journal/2027/01/05.md"));
    let mut bad = VaultConfig::new("Personal", "UTC");
    bad.daily_note = "daily/{date}.md".into();
    let (mut s, _) = session_configured(Arc::new(MemoryFs::new()), bad, &[]);
    let e = s
        .apply_ops(&[Op::OpenDailyNote { date: day }], &APP)
        .unwrap_err();
    assert_eq!((e.code, e.field), ("invalid", Some("daily_note")));
    assert!(e.message.contains("{date}"), "{}", e.message);
}

#[test]
fn r_3_3_98_open_daily_note_reads_its_date_from_json() {
    // R-3.3.98: the app's and MCP's shape: `{ "kind": "open_daily_note", "date": "YYYY-MM-DD" }`,
    // the date optional.
    let op: Op = serde_json::from_str(r#"{"kind":"open_daily_note","date":"2026-11-30"}"#).unwrap();
    assert_eq!(
        op,
        Op::OpenDailyNote {
            date: Some(jiff::civil::date(2026, 11, 30))
        }
    );
    let op: Op = serde_json::from_str(r#"{"kind":"open_daily_note"}"#).unwrap();
    assert_eq!(op, Op::OpenDailyNote { date: None });
    assert!(serde_json::from_str::<Op>(r#"{"kind":"open_daily_note","date":"tomorrow"}"#).is_err());
}
