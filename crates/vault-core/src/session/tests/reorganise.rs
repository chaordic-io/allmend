// SPDX-License-Identifier: AGPL-3.0-or-later
//! Reorganising a vault as agents do (R-3.3.124, R-3.3.125; docs/proposals/reorganising-notes.md):
//! one move and one delete for notes, other files and folders, and a delete that points the
//! deleted note's links at another note.

use proptest::prelude::*;

use super::files::{exists, text};
use super::*;
use crate::history::ChangeOp;
use crate::session::{ApiError, DeleteItem, ItemKind};

const AGENT: fn() -> Actor = || Actor::Agent("claude".into());

/// Whether every change of `r` is recorded as the agent (the newest entries of history).
fn all_by_agent(s: &Session, r: &ApplyResult) -> bool {
    let history = s.history(&HistoryFilter::default()).unwrap();
    history
        .iter()
        .take(r.changes.len())
        .all(|e| e.actor == AGENT())
}

/// Undoes every change of `result`, newest first.
fn undo_all(s: &mut Session, result: &ApplyResult) {
    for c in result.changes.iter().rev() {
        s.undo(c.as_str(), &AGENT()).unwrap();
    }
}

fn moved(s: &mut Session, from: &str, to: &str) -> ApplyResult {
    s.move_item(from, to, &AGENT()).unwrap()
}

fn move_refused(s: &mut Session, from: &str, to: &str) -> ApiError {
    s.move_item(from, to, &AGENT()).unwrap_err()
}

fn deleted(s: &mut Session, path: &str, how: DeleteItem<'_>) -> ApplyResult {
    s.delete_item(path, &how, &AGENT()).unwrap()
}

fn delete_refused(s: &mut Session, path: &str, how: DeleteItem<'_>) -> ApiError {
    s.delete_item(path, &how, &AGENT()).unwrap_err()
}

fn redirect(to: &str) -> DeleteItem<'_> {
    DeleteItem {
        recursive: false,
        redirect_to: Some(to),
    }
}

/// Every note's text, by path.
fn texts(s: &Session) -> Vec<(String, String)> {
    let paths: Vec<VaultPath> = s.notes.keys().cloned().collect();
    paths
        .iter()
        .map(|p| (p.as_str().to_owned(), text(s, p.as_str())))
        .collect()
}

#[test]
fn r_3_3_124_item_at_names_notes_files_and_folders() {
    let (mut s, fs) = session(&[("Work/Plan.md", "# Plan\n")]);
    fs.write_atomic(&vp("Work/scan.pdf"), b"pdf").unwrap();
    s.file_changed(&[vp("Work/scan.pdf")]).unwrap();
    assert_eq!(s.item_at("Work/Plan.md").unwrap().0, ItemKind::Note);
    assert_eq!(s.item_at("Work/scan.pdf").unwrap().0, ItemKind::File);
    assert_eq!(s.item_at("Work").unwrap().0, ItemKind::Folder);
    assert_eq!(s.item_at("/Work/").unwrap(), (ItemKind::Folder, vp("Work")));
    // The path alone, as item_at matches it, without a lookup.
    assert_eq!(crate::session::item_path(" /Work/ ").unwrap(), vp("Work"));
    assert_eq!(crate::session::item_path("Gone.md").unwrap(), vp("Gone.md"));
    assert_eq!(crate::session::item_path("/").unwrap_err().code, "invalid");
    assert_eq!(s.item_at("work/plan.md").unwrap_err().code, "notFound");
    assert_eq!(s.item_at("Nothing").unwrap_err().code, "notFound");
    assert_eq!(s.item_at("").unwrap_err().code, "invalid");
    assert_eq!(s.item_at("/").unwrap_err().code, "invalid");
    assert_eq!(s.item_at("a:b.md").unwrap_err().code, "invalid");
    // Hidden things are never an item (R-3.1.68).
    assert_eq!(s.item_at(".allmend").unwrap_err().code, "notFound");
    assert_eq!(
        s.item_at(".allmend/config.toml").unwrap_err().code,
        "notFound"
    );
    s.apply_ops(
        &[Op::CreateFolder {
            path: "Empty".into(),
        }],
        &APP,
    )
    .unwrap();
    assert_eq!(s.item_at("Empty").unwrap().0, ItemKind::Folder);
}

#[test]
fn r_3_3_124_a_note_moves_and_renames_in_one_step_into_new_folders() {
    let (mut s, fs) = session(&[
        ("notes/Plan.md", "# Plan\n\nSee [other](Other.md).\n"),
        ("notes/Other.md", "# Other\n"),
        (
            "Home.md",
            "# Home\n\n[[Plan]], [[notes/Plan#Goals]] and [p](notes/Plan.md)\n",
        ),
    ]);
    let r = moved(&mut s, "notes/Plan.md", "Areas/2027/Roadmap.md");
    assert_eq!(r.created, Some(vp("Areas/2027/Roadmap.md")));
    assert!(!exists(&fs, "notes/Plan.md"));
    assert_eq!(
        text(&s, "Home.md"),
        "# Home\n\n[[Roadmap]], [[Areas/2027/Roadmap#Goals]] and [p](Areas/2027/Roadmap.md)\n"
    );
    assert_eq!(
        text(&s, "Areas/2027/Roadmap.md"),
        "# Plan\n\nSee [other](../../notes/Other.md).\n"
    );
    // Recorded as the agent, every change listed, so undoing them all puts everything back.
    assert!(all_by_agent(&s, &r));
    undo_all(&mut s, &r);
    assert_eq!(
        text(&s, "notes/Plan.md"),
        "# Plan\n\nSee [other](Other.md).\n"
    );
    assert_eq!(
        text(&s, "Home.md"),
        "# Home\n\n[[Plan]], [[notes/Plan#Goals]] and [p](notes/Plan.md)\n"
    );
    // Its own path again is no change.
    let r = moved(&mut s, "notes/Plan.md", "notes/Plan.md");
    assert_eq!(r.changes.len(), 0);
}

#[test]
fn r_3_3_124_a_note_s_target_is_checked_before_anything_is_written() {
    let (mut s, _) = session(&[("a.md", "# A\n"), ("b.md", "# B\n"), ("c.md", "[[a]]\n")]);
    let before = texts(&s);
    for (to, code) in [
        ("b.md", "conflict"),
        ("B.md", "conflict"),
        ("a.txt", "invalid"),
        ("Folder/a", "invalid"),
        ("C# notes.md", "invalid"),
        ("x/[draft].md", "invalid"),
        (".hidden/a.md", "invalid"),
        (".allmend/a.md", "invalid"),
        ("a:b.md", "invalid"),
        ("", "invalid"),
    ] {
        let e = move_refused(&mut s, "a.md", to);
        assert_eq!(e.code, code, "{to}: {}", e.message);
    }
    assert_eq!(move_refused(&mut s, "none.md", "z.md").code, "notFound");
    assert_eq!(texts(&s), before);
}

#[test]
fn r_3_3_124_a_project_index_keeps_its_name() {
    // R-3.10.16: a project's index.md moved to another name is refused; its folder moves.
    let (mut s, _) = session(&[
        ("Launch/index.md", "---\ntype: project\n---\n# Launch\n"),
        ("Launch/Plan.md", "- [ ] Draft @project(launch)\n"),
    ]);
    let e = move_refused(&mut s, "Launch/index.md", "Launch/Overview.md");
    assert_eq!(e.code, "invalid", "{}", e.message);
    let r = moved(&mut s, "Launch", "Projects/Launch 2027");
    assert_ne!(r.changes.len(), 0);
    assert!(
        text(&s, "Projects/Launch 2027/index.md").contains("key: launch"),
        "{}",
        text(&s, "Projects/Launch 2027/index.md")
    );
}

#[test]
fn r_3_3_124_a_file_moves_with_its_links() {
    let (mut s, fs) = session(&[("Home.md", "# Home\n\n![[scan.pdf]] [s](Work/scan.pdf)\n")]);
    fs.write_atomic(&vp("Work/scan.pdf"), b"pdf").unwrap();
    s.file_changed(&[vp("Work/scan.pdf")]).unwrap();
    let r = moved(&mut s, "Work/scan.pdf", "Archive/2026/Receipt.pdf");
    assert_eq!(r.created, Some(vp("Archive/2026/Receipt.pdf")));
    assert!(exists(&fs, "Archive/2026/Receipt.pdf") && !exists(&fs, "Work/scan.pdf"));
    assert_eq!(
        text(&s, "Home.md"),
        "# Home\n\n![[Receipt.pdf]] [s](Archive/2026/Receipt.pdf)\n"
    );
    let e = move_refused(&mut s, "Archive/2026/Receipt.pdf", "Receipt.md");
    assert_eq!(e.code, "invalid");
    assert_eq!(e.field, Some("to"));
    fs.write_atomic(&vp("taken.pdf"), b"x").unwrap();
    s.file_changed(&[vp("taken.pdf")]).unwrap();
    let e = move_refused(&mut s, "Archive/2026/Receipt.pdf", "TAKEN.pdf");
    assert_eq!(e.code, "conflict");
    assert_eq!(fs.read(&vp("taken.pdf")).unwrap().unwrap(), b"x");
    undo_all(&mut s, &r);
    assert!(exists(&fs, "Work/scan.pdf"));
    assert_eq!(
        text(&s, "Home.md"),
        "# Home\n\n![[scan.pdf]] [s](Work/scan.pdf)\n"
    );
}

#[test]
fn r_3_3_124_a_folder_moves_with_everything_in_it() {
    let (mut s, fs) = session(&[
        ("Old/a.md", "# A\n\n[[b]]\n"),
        ("Old/deep/b.md", "# B\n"),
        ("Home.md", "[[Old/a]] [b](Old/deep/b.md)\n"),
        ("Taken/x.md", "# X\n"),
    ]);
    assert_eq!(move_refused(&mut s, "Old", "Taken").code, "conflict");
    assert_eq!(move_refused(&mut s, "Old", "Old/deeper").code, "invalid");
    assert_eq!(move_refused(&mut s, "Old", ".hidden").code, "invalid");
    let r = moved(&mut s, "Old", "Archive/2026/Old");
    assert_eq!(r.created, Some(vp("Archive/2026/Old")));
    assert!(exists(&fs, "Archive/2026/Old/deep/b.md") && !exists(&fs, "Old/a.md"));
    assert_eq!(
        text(&s, "Home.md"),
        "[[Archive/2026/Old/a]] [b](Archive/2026/Old/deep/b.md)\n"
    );
    undo_all(&mut s, &r);
    assert_eq!(text(&s, "Home.md"), "[[Old/a]] [b](Old/deep/b.md)\n");
    assert_eq!(text(&s, "Old/deep/b.md"), "# B\n");
}

#[test]
fn r_3_3_125_delete_takes_notes_files_and_folders_through_history() {
    let (mut s, fs) = session(&[
        ("a.md", "# A\n"),
        ("Home.md", "[[a]]\n"),
        ("Old/x.md", "# X\n"),
        ("Old/deep/y.md", "# Y\n"),
    ]);
    fs.write_atomic(&vp("scan.pdf"), b"pdf").unwrap();
    s.file_changed(&[vp("scan.pdf")]).unwrap();
    let r = deleted(&mut s, "a.md", DeleteItem::default());
    assert!(!exists(&fs, "a.md"));
    // Without a redirect, links are left as written (R-3.10.17).
    assert_eq!(text(&s, "Home.md"), "[[a]]\n");
    undo_all(&mut s, &r);
    assert_eq!(text(&s, "a.md"), "# A\n");
    let r = deleted(&mut s, "scan.pdf", DeleteItem::default());
    assert!(!exists(&fs, "scan.pdf"));
    undo_all(&mut s, &r);
    assert!(exists(&fs, "scan.pdf"));
    // A folder that holds anything needs `recursive`; nothing changes without it.
    let e = delete_refused(&mut s, "Old", DeleteItem::default());
    assert_eq!((e.code, e.field), ("invalid", Some("recursive")));
    assert!(exists(&fs, "Old/x.md"));
    let r = deleted(
        &mut s,
        "Old",
        DeleteItem {
            recursive: true,
            redirect_to: None,
        },
    );
    assert_eq!(r.changes.len(), 2);
    assert!(!exists(&fs, "Old/x.md") && !exists(&fs, "Old/deep/y.md"));
    undo_all(&mut s, &r);
    assert_eq!(text(&s, "Old/deep/y.md"), "# Y\n");
    // An empty folder goes without it.
    s.apply_ops(
        &[Op::CreateFolder {
            path: "Empty".into(),
        }],
        &APP,
    )
    .unwrap();
    let r = deleted(&mut s, "Empty", DeleteItem::default());
    assert_eq!(r.changes.len(), 0);
    assert_eq!(s.item_at("Empty").unwrap_err().code, "notFound");
    // A folder holding only an empty folder holds something.
    s.apply_ops(&[Op::CreateFolder { path: "E/F".into() }], &APP)
        .unwrap();
    assert_eq!(
        delete_refused(&mut s, "E", DeleteItem::default()).code,
        "invalid"
    );
    assert_eq!(
        delete_refused(&mut s, "none.md", DeleteItem::default()).code,
        "notFound"
    );
}

#[test]
fn r_3_3_125_a_redirect_points_every_link_at_the_kept_note() {
    let home = "# Home\n\n[[Draft]] [[notes/Draft#Goals]] [[Draft|the draft]] ![[Draft.md]] [d](notes/Draft.md#goals) [[Other]]\n";
    let (mut s, fs) = session(&[
        ("notes/Draft.md", "# Draft\n\nOld text [[Other]].\n"),
        ("Plans/Roadmap.md", "# Roadmap\n\nSee [[Draft]].\n"),
        ("Other.md", "# Other\n"),
        ("Home.md", home),
    ]);
    let r = deleted(&mut s, "notes/Draft.md", redirect("Plans/Roadmap.md"));
    assert!(!exists(&fs, "notes/Draft.md"));
    assert_eq!(
        text(&s, "Home.md"),
        "# Home\n\n[[Roadmap]] [[Roadmap#Goals]] [[Roadmap|the draft]] ![[Roadmap.md]] [d](Plans/Roadmap.md#goals) [[Other]]\n"
    );
    // The kept note's own link to the deleted one now names itself.
    assert_eq!(
        text(&s, "Plans/Roadmap.md"),
        "# Roadmap\n\nSee [[Roadmap]].\n"
    );
    assert!(all_by_agent(&s, &r));
    undo_all(&mut s, &r);
    assert_eq!(text(&s, "Home.md"), home);
    assert_eq!(
        text(&s, "notes/Draft.md"),
        "# Draft\n\nOld text [[Other]].\n"
    );
    assert_eq!(
        text(&s, "Plans/Roadmap.md"),
        "# Roadmap\n\nSee [[Draft]].\n"
    );
}

#[test]
fn r_3_3_125_a_redirect_uses_the_path_when_the_name_is_shared() {
    let (mut s, _) = session(&[
        ("a/Plan.md", "# Plan A\n"),
        ("b/Plan.md", "# Plan B\n"),
        ("c/Plan.md", "# Plan C\n"),
        ("Home.md", "[[a/Plan]]\n"),
    ]);
    deleted(&mut s, "a/Plan.md", redirect("b/Plan.md"));
    assert_eq!(text(&s, "Home.md"), "[[b/Plan]]\n");
}

#[test]
fn r_3_3_125_a_redirect_is_checked_before_anything_is_written() {
    let (mut s, fs) = session(&[("a.md", "# A\n"), ("b.md", "# B\n"), ("Home.md", "[[a]]\n")]);
    fs.write_atomic(&vp("scan.pdf"), b"pdf").unwrap();
    s.file_changed(&[vp("scan.pdf")]).unwrap();
    let before = texts(&s);
    let e = delete_refused(&mut s, "a.md", redirect("none.md"));
    assert_eq!((e.code, e.field), ("notFound", Some("redirect_to")));
    let e = delete_refused(&mut s, "a.md", redirect("a.md"));
    assert_eq!((e.code, e.field), ("invalid", Some("redirect_to")));
    // The kept note is named exactly, as `read_note` names it.
    let e = delete_refused(&mut s, "a.md", redirect("B.md"));
    assert_eq!(e.code, "notFound");
    let e = delete_refused(&mut s, "scan.pdf", redirect("b.md"));
    assert_eq!((e.code, e.field), ("invalid", Some("redirect_to")));
    let e = delete_refused(&mut s, "a.md", redirect("bad:path.md"));
    assert_eq!(e.code, "invalid");
    assert_eq!(texts(&s), before);
    assert!(exists(&fs, "scan.pdf"));
}

#[test]
fn r_3_3_125_a_link_that_cannot_be_pointed_elsewhere_changes_nothing() {
    // A reference-style link to the deleted note can't be rewritten: refused, all undone.
    let home = "# Home\n\nSee [the draft][d] and [[Draft]].\n\n[d]: Draft.md\n";
    let (mut s, fs) = session(&[
        ("Draft.md", "# Draft\n"),
        ("Kept.md", "# Kept\n"),
        ("Home.md", home),
    ]);
    let changes = s.history(&HistoryFilter::default()).unwrap().len();
    let e = delete_refused(&mut s, "Draft.md", redirect("Kept.md"));
    assert_eq!(e.code, "invalid", "{}", e.message);
    assert!(e.message.contains("Home.md"), "{}", e.message);
    assert!(exists(&fs, "Draft.md"));
    assert_eq!(text(&s, "Home.md"), home);
    // What was written was undone: history gained the writes (Home.md's link, then the delete)
    // and, newest first, an undo of each in reverse order, touching the same file.
    let history = s.history(&HistoryFilter::default()).unwrap();
    let added = &history[..history.len() - changes];
    assert_eq!(added.len(), 4, "{added:?}");
    let (undos, writes) = added.split_at(2);
    assert_eq!(writes[1].paths, [vp("Home.md")]);
    assert_eq!(writes[0].paths, [vp("Draft.md")]);
    assert_eq!(writes[0].op, ChangeOp::Delete);
    assert_eq!(undos[1].paths, writes[0].paths);
    assert_eq!(undos[1].op, ChangeOp::Create);
    assert_eq!(undos[0].paths, writes[1].paths);
    assert_eq!(undos[0].op, ChangeOp::Modify);
}

#[test]
fn r_3_3_125_a_link_to_a_task_in_the_deleted_note_is_not_checked() {
    // The task goes with the note (move it first with `move_task`), so its links don't stop
    // the redirect; the note's own links are pointed at the kept one.
    let old = "# Old\n\n- [ ] Call Sam @id(t-abcd)\n";
    let home = "# Home\n\nSee [[Old]] and [[@t-abcd]].\n";
    let (mut s, fs) = session(&[("Old.md", old), ("Kept.md", "# Kept\n"), ("Home.md", home)]);
    let r = deleted(&mut s, "Old.md", redirect("Kept.md"));
    assert!(!exists(&fs, "Old.md"));
    assert_eq!(
        text(&s, "Home.md"),
        "# Home\n\nSee [[Kept]] and [[@t-abcd]].\n"
    );
    undo_all(&mut s, &r);
    assert_eq!(text(&s, "Old.md"), old);
    assert_eq!(text(&s, "Home.md"), home);
}

#[test]
fn r_3_3_125_a_run_of_the_deleted_procedure_names_the_kept_note() {
    let procedure = "---\ntype: procedure\n---\n# Old\n\n- [ ] Step\n";
    let run = "# Inbox\n\n- [ ] Ship it @procedure(notes/Old.md)\n  - [ ] Step\n";
    let (mut s, fs) = session(&[
        ("notes/Old.md", procedure),
        (
            "Kept.md",
            "---\ntype: procedure\n---\n# Kept\n\n- [ ] Step\n",
        ),
        ("Inbox.md", run),
    ]);
    let r = deleted(&mut s, "notes/Old.md", redirect("Kept.md"));
    assert!(!exists(&fs, "notes/Old.md"));
    assert_eq!(
        text(&s, "Inbox.md"),
        "# Inbox\n\n- [ ] Ship it @procedure(Kept.md)\n  - [ ] Step\n"
    );
    undo_all(&mut s, &r);
    assert_eq!(text(&s, "notes/Old.md"), procedure);
    assert_eq!(text(&s, "Inbox.md"), run);
}

/// One link to `Old.md` (in `notes/`), its task, or another note, in the forms a person writes.
fn link_form() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("[[Old]]".to_owned()),
        Just("[[notes/Old]]".to_owned()),
        Just("[[Old.md]]".to_owned()),
        Just("[[Old#Part]]".to_owned()),
        Just("[[Old|shown]]".to_owned()),
        Just("![[Old]]".to_owned()),
        Just("[o](notes/Old.md)".to_owned()),
        Just("[o](<notes/Old.md>)".to_owned()),
        Just("[[Other]]".to_owned()),
        Just("[[Kept]]".to_owned()),
        Just("[[Missing]]".to_owned()),
        Just("[[@t-old1]]".to_owned()),
        Just("plain words".to_owned()),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]
    /// R-3.3.125: after a redirected delete, every link that pointed at the deleted note points
    /// at the kept one and every other link where it did; undoing the changes newest first
    /// gives back every note byte for byte.
    #[test]
    fn r_3_3_125_a_redirect_never_loses_a_link(
        lines in prop::collection::vec(prop::collection::vec(link_form(), 1..4), 1..4),
        kept_in in prop_oneof![Just("Kept.md"), Just("deep/Kept.md")],
    ) {
        let mut files: Vec<(String, String)> = vec![
            ("notes/Old.md".into(), "# Old\n\n[[Other]]\n\n- [ ] Task @id(t-old1)\n".into()),
            (kept_in.to_owned(), "# Kept\n".into()),
            ("Other.md".into(), "# Other\n".into()),
        ];
        for (i, links) in lines.iter().enumerate() {
            files.push((format!("n{i}.md"), format!("# N{i}\n\n{}\n", links.join(" "))));
        }
        let (mut s, _) = session(&borrowed(&files));
        let before = texts(&s);
        let resolved_before = s.link_targets();
        let r = s
            .delete_item("notes/Old.md", &redirect(kept_in), &AGENT())
            .unwrap();
        let after = s.link_targets();
        let kept = vp(kept_in);
        for (note, targets) in resolved_before.iter().filter(|(n, _)| n.as_str() != "notes/Old.md") {
            let now = &after[note];
            prop_assert_eq!(now.len(), targets.len());
            for (was, now) in targets.iter().zip(now) {
                match was {
                    Some(crate::index::LinkTarget::Note(p)) if p.as_str() == "notes/Old.md" => {
                        prop_assert_eq!(now, &Some(crate::index::LinkTarget::Note(kept.clone())));
                    }
                    // A link to a task in the deleted note went with it (not checked).
                    Some(crate::index::LinkTarget::Task(p, _)) if p.as_str() == "notes/Old.md" => {}
                    other => prop_assert_eq!(now, other),
                }
            }
        }
        undo_all(&mut s, &r);
        prop_assert_eq!(texts(&s), before);
    }
}

fn recursive() -> DeleteItem<'static> {
    DeleteItem {
        recursive: true,
        redirect_to: None,
    }
}

/// A session over the test storage, whose reads can meddle or fail.
fn meddled(files: &[(&str, &str)]) -> (Session, Arc<crate::vault::TestFs>) {
    session_on(Arc::new(crate::vault::TestFs::default()), files)
}

#[test]
fn r_3_3_125_a_folder_delete_that_fails_part_way_changes_nothing() {
    // Regression: a folder's files were deleted one by one with no undo, so a file that
    // changed meanwhile left the files before it deleted and their changes unreported.
    let files = [
        ("Old/a.md", "# A\n"),
        ("Old/b.md", "# B\n"),
        ("Old/c.md", "# C\n"),
        ("Home.md", "[[Old/a]]\n"),
    ];
    let (mut s, fs) = meddled(&files);
    // `Old/b.md` changes between its hash and its delete: a conflict, the second file's.
    fs.on_later_read("Old/b.md", 1, "Old/b.md", "# B, theirs\n");
    let e = s.delete_item("Old", &recursive(), &AGENT()).unwrap_err();
    assert_eq!(e.code, "conflict", "{}", e.message);
    assert_eq!(text(&s, "Old/a.md"), "# A\n");
    assert_eq!(text(&s, "Old/c.md"), "# C\n");
    assert_eq!(
        fs.inner.read(&vp("Old/b.md")).unwrap().unwrap(),
        b"# B, theirs\n"
    );
    // The tree's Delete runs the same op: a storage error part-way changes nothing either.
    let (mut s, fs) = meddled(&files);
    *fs.fail.lock().unwrap() = Some(vp("Old/c.md"));
    s.apply_ops(&[Op::DeleteFolder { path: "Old".into() }], &APP)
        .unwrap_err();
    assert_eq!(text(&s, "Old/a.md"), "# A\n");
    assert_eq!(text(&s, "Old/b.md"), "# B\n");
    assert_eq!(text(&s, "Old/c.md"), "# C\n");
    assert_eq!(text(&s, "Home.md"), "[[Old/a]]\n");
}

#[test]
fn r_3_3_125_a_failed_folder_delete_undoes_without_rereading_the_vault() {
    // Regression: the undo re-read the whole vault after every file it put back, so a large
    // folder whose delete failed late read every note once per file in the folder.
    let names: Vec<String> = (0..6).map(|i| format!("Old/n{i}.md")).collect();
    let rest: Vec<String> = (0..5).map(|i| format!("Rest/r{i}.md")).collect();
    let files: Vec<(&str, &str)> = names
        .iter()
        .chain(&rest)
        .map(|p| (p.as_str(), "# Note\n"))
        .collect();
    let (mut s, fs) = meddled(&files);
    fs.read_paths.lock().unwrap().clear();
    *fs.fail.lock().unwrap() = Some(vp("Old/n5.md"));
    s.apply_ops(&[Op::DeleteFolder { path: "Old".into() }], &APP)
        .unwrap_err();
    for name in &names {
        assert_eq!(text(&s, name), "# Note\n", "{name}");
    }
    // At most one re-read of the notes outside the folder, however many files were put back.
    assert!(
        fs.reads_under("Rest") <= rest.len(),
        "{}",
        fs.reads_under("Rest")
    );
}

#[test]
fn r_3_3_125_a_redirect_whose_delete_fails_changes_nothing() {
    // The links are pointed at the kept note first; a delete that then fails takes them back.
    let home = "# Home\n\n[[Draft]]\n";
    let (mut s, fs) = meddled(&[
        ("Draft.md", "# Draft\n"),
        ("Kept.md", "# Kept\n"),
        ("Home.md", home),
    ]);
    fs.on_later_read("Draft.md", 1, "Draft.md", "# Draft, theirs\n");
    let e = s
        .delete_item("Draft.md", &redirect("Kept.md"), &AGENT())
        .unwrap_err();
    assert_eq!(e.code, "conflict", "{}", e.message);
    assert_eq!(text(&s, "Home.md"), home);
    assert_eq!(
        fs.inner.read(&vp("Draft.md")).unwrap().unwrap(),
        b"# Draft, theirs\n"
    );
}

#[test]
fn r_3_3_124_the_views_and_attachments_folders_stay_where_they_are() {
    // As R-3.10.22 treats them: the folders themselves, and a folder holding one, are refused;
    // what is inside them can still be moved or deleted.
    let mut config = VaultConfig::new("Personal", "UTC");
    config.attachments = vp("files/att");
    let (mut s, fs) = session_configured(
        Arc::new(MemoryFs::default()),
        config,
        &[
            ("views/Mine.md", "# Mine\n"),
            ("files/other.md", "# Other\n"),
        ],
    );
    fs.write_atomic(&vp("files/att/scan.pdf"), b"pdf").unwrap();
    s.file_changed(&[vp("files/att/scan.pdf")]).unwrap();
    let before = texts(&s);
    for (path, setting) in [
        ("views", "views folder"),
        ("files/att", "`attachments`"),
        ("files", "`attachments`"),
    ] {
        let e = move_refused(&mut s, path, "elsewhere");
        assert_eq!((e.code, e.field), ("invalid", Some("from")), "{path}");
        assert!(e.message.contains(setting), "{}", e.message);
        let e = delete_refused(&mut s, path, recursive());
        assert_eq!((e.code, e.field), ("invalid", Some("path")), "{path}");
        assert!(e.message.contains(setting), "{}", e.message);
    }
    assert_eq!(texts(&s), before);
    assert!(exists(&fs, "files/att/scan.pdf"));
    moved(&mut s, "views/Mine.md", "views/Ours.md");
    moved(&mut s, "files/other.md", "Other.md");
    deleted(&mut s, "files/att/scan.pdf", DeleteItem::default());
    assert!(!exists(&fs, "files/att/scan.pdf"));
}

#[test]
fn r_3_1_3_the_reserved_folders_are_the_same_whatever_their_letter_case() {
    // Regression: the notes tree and the project folder check compared the views and
    // attachments folders case-sensitively while move and delete folded case (R-3.1.3), so
    // `Views/` was refused as the views folder but listed in the tree and accepted for a project.
    let (mut s, _fs) = session_on(
        Arc::new(MemoryFs::default()),
        &[("Views/Mine.md", "# Mine\n"), ("Attachments/a.md", "# A\n")],
    );
    for folder in ["Views", "Attachments"] {
        let e = move_refused(&mut s, folder, "elsewhere");
        assert_eq!(e.code, "invalid", "{folder}");
        assert!(s.project_folder(folder).is_err(), "{folder}");
        assert!(
            s.project_folder(&format!("{folder}/Sub")).is_err(),
            "{folder}"
        );
    }
    let tree = s.list_folders(None).unwrap();
    let paths: Vec<&str> = tree.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, [""]);
}
