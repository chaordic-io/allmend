// SPDX-License-Identifier: AGPL-3.0-or-later
//! Conflicts sync tools and git leave (R-3.1.86, R-3.1.87, R-3.6.141, R-3.6.142): copies stay
//! out of the index, the card's choices write what they say and can be undone, lint reports
//! them, and the notice shows once per device.

use super::*;
use crate::ids::TaskId;
use crate::lint::Code;

const NOTE: &str = "# Plan\n\nShared intro\n- [ ] Call Bob @id(t-bob1)\nOnly here\n";
const COPY: &str = "# Plan\n\nShared intro\n- [ ] Call Bob @id(t-bob1)\nOnly there\n";
const COPY_PATH: &str = "Plan (Sam's conflicted copy 2026-12-03).md";

/// A vault with `Plan.md` and a Dropbox conflict copy of it, written as Dropbox writes it
/// (outside the vault's write path), the session re-read.
fn with_copy() -> (Session, Arc<MemoryFs>) {
    let (mut s, fs) = session(&[("Plan.md", NOTE)]);
    fs.write_atomic(&vp(COPY_PATH), COPY.as_bytes()).unwrap();
    s.reload().unwrap();
    (s, fs)
}

fn read(fs: &MemoryFs, path: &str) -> Option<String> {
    fs.read(&vp(path))
        .unwrap()
        .map(|b| String::from_utf8(b).unwrap())
}

fn resolve(s: &mut Session, c: &SyncConflict, choice: SyncConflictChoice) -> ApplyResult {
    let copy = match &c.source {
        SyncConflictSource::Copy { copy, .. } => Some(copy.clone()),
        SyncConflictSource::Markers { .. } => None,
    };
    s.resolve_sync_conflict(
        &ResolveSyncConflict {
            path: c.path.clone(),
            copy,
            choice,
            this_hash: c.this_hash,
            other_hash: c.other_hash,
        },
        &APP,
    )
    .unwrap()
}

#[test]
fn r_3_1_86_a_copy_is_no_note_and_its_tasks_are_not_counted_twice() {
    let (s, _) = with_copy();
    assert!(s.note(&vp(COPY_PATH)).is_none());
    assert_eq!(
        s.notes()
            .filter(|n| n.path.as_str().contains("Plan"))
            .count(),
        1
    );
    let id = TaskId::parse("t-bob1").unwrap();
    assert_eq!(s.task_by_id(&id).unwrap().path, vp("Plan.md"));
    let lint = s.lint().unwrap();
    assert!(lint.iter().all(|d| d.code != Code::DuplicateId), "{lint:?}");
    let copies: Vec<_> = lint
        .iter()
        .filter(|d| d.code == Code::SyncConflictCopy)
        .collect();
    assert_eq!(copies.len(), 1);
    assert_eq!(copies[0].path, COPY_PATH);
    assert!(
        copies[0].message.contains("Dropbox"),
        "{}",
        copies[0].message
    );
    // Without its original, a copy is the only version of the note: it is a note again.
    let (mut s, fs) = with_copy();
    fs.remove(&vp("Plan.md")).unwrap();
    s.reload().unwrap();
    assert!(s.note(&vp(COPY_PATH)).is_some());
}

#[test]
fn r_3_6_142_the_card_lists_both_versions_and_what_merge_writes() {
    let (s, _) = with_copy();
    let list = s.sync_conflicts().unwrap();
    assert_eq!(list.len(), 1);
    let c = &list[0];
    assert_eq!(c.path, vp("Plan.md"));
    assert_eq!(c.note_title, "Plan");
    assert_eq!(
        c.source,
        SyncConflictSource::Copy {
            copy: vp(COPY_PATH),
            tool: crate::sync_tools::SyncTool::Dropbox
        }
    );
    assert_eq!((c.this_text.as_str(), c.other_text.as_str()), (NOTE, COPY));
    assert_eq!(c.merged.matches("Call Bob").count(), 1, "{}", c.merged);
    assert!(c.merged.contains("Only here\n"));
    assert!(c.merged.contains("> Only there\n"), "{}", c.merged);
    assert!(c.merged.contains("conflict copy (Dropbox)"), "{}", c.merged);
    assert_eq!(c.merge_conflicts, 1);
}

#[test]
fn r_3_6_142_keep_this_removes_the_copy_and_undo_brings_it_back() {
    let (mut s, fs) = with_copy();
    let c = s.sync_conflicts().unwrap().remove(0);
    let r = resolve(&mut s, &c, SyncConflictChoice::KeepThis);
    assert_eq!(read(&fs, "Plan.md").as_deref(), Some(NOTE));
    assert_eq!(read(&fs, COPY_PATH), None);
    assert_eq!(s.sync_conflicts().unwrap().len(), 0);
    s.undo(r.change.unwrap().as_str(), &APP).unwrap();
    assert_eq!(read(&fs, COPY_PATH).as_deref(), Some(COPY));
}

#[test]
fn r_3_6_142_keep_the_copy_writes_it_over_the_note_and_undo_restores_both() {
    let (mut s, fs) = with_copy();
    let c = s.sync_conflicts().unwrap().remove(0);
    let r = resolve(&mut s, &c, SyncConflictChoice::KeepOther);
    assert_eq!(read(&fs, "Plan.md").as_deref(), Some(COPY));
    assert_eq!(read(&fs, COPY_PATH), None);
    assert_eq!(r.changes.len(), 2);
    for change in r.changes.iter().rev() {
        s.undo(change.as_str(), &APP).unwrap();
    }
    assert_eq!(read(&fs, "Plan.md").as_deref(), Some(NOTE));
    assert_eq!(read(&fs, COPY_PATH).as_deref(), Some(COPY));
}

#[test]
fn r_3_6_142_merge_writes_the_merge_and_removes_the_copy() {
    let (mut s, fs) = with_copy();
    let c = s.sync_conflicts().unwrap().remove(0);
    resolve(&mut s, &c, SyncConflictChoice::Merge);
    assert_eq!(read(&fs, "Plan.md"), Some(c.merged.clone()));
    assert_eq!(read(&fs, COPY_PATH), None);
    // The callout it wrote is an open conflict callout, as a sync merge's is.
    let lint = s.lint().unwrap();
    assert!(
        lint.iter().any(|d| d.code == Code::ConflictCallout),
        "{lint:?}"
    );
}

#[test]
fn r_3_6_142_nothing_is_written_when_either_version_changed_since_it_was_shown() {
    let (mut s, fs) = with_copy();
    let c = s.sync_conflicts().unwrap().remove(0);
    fs.write_atomic(&vp(COPY_PATH), b"# Plan\n\nchanged again\n")
        .unwrap();
    let err = s
        .resolve_sync_conflict(
            &ResolveSyncConflict {
                path: c.path.clone(),
                copy: Some(vp(COPY_PATH)),
                choice: SyncConflictChoice::KeepOther,
                this_hash: c.this_hash,
                other_hash: c.other_hash,
            },
            &APP,
        )
        .unwrap_err();
    assert_eq!(err.code, "conflict");
    assert_eq!(read(&fs, "Plan.md").as_deref(), Some(NOTE));
    // A copy that is no copy of the note is refused.
    let err = s
        .resolve_sync_conflict(
            &ResolveSyncConflict {
                path: vp("Plan.md"),
                copy: Some(vp("Other.md")),
                choice: SyncConflictChoice::KeepThis,
                this_hash: c.this_hash,
                other_hash: c.other_hash,
            },
            &APP,
        )
        .unwrap_err();
    assert_eq!(err.code, "invalid");
}

const MARKED: &str = "# Plan\n\n<<<<<<< HEAD\nOurs\n||||||| base\nBase\n=======\nTheirs\n>>>>>>> a1b2c3d (theirs)\nEnd\n";

/// The lines lint reports git's markers at, one per note that has them.
fn marker_lines(s: &Session) -> Vec<Option<u32>> {
    s.lint()
        .unwrap()
        .into_iter()
        .filter(|d| d.code == Code::GitConflictMarkers)
        .map(|d| d.line)
        .collect()
}

/// A temporary folder with a vault folder inside a Dropbox folder: the folder and the vault's.
fn in_dropbox() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let dropbox = dir.path().join("Dropbox");
    let root = dropbox.join("vault");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(dropbox.join(".dropbox"), b"{}").unwrap();
    (dir, root)
}

#[test]
fn r_3_1_87_git_markers_show_as_the_same_card() {
    let (mut s, fs) = session(&[("Plan.md", MARKED)]);
    assert_eq!(marker_lines(&s), [Some(3)]);
    let c = s.sync_conflicts().unwrap().remove(0);
    assert_eq!(
        c.source,
        SyncConflictSource::Markers {
            ours: "HEAD".into(),
            theirs: "a1b2c3d (theirs)".into()
        }
    );
    assert_eq!(c.this_text, "# Plan\n\nOurs\nEnd\n");
    assert_eq!(c.other_text, "# Plan\n\nTheirs\nEnd\n");
    // With git's base, Merge is the 3-way merge: both changed the line, ours stays and theirs
    // is quoted.
    assert!(
        c.merged.contains("Ours\n") && c.merged.contains("> Theirs\n"),
        "{}",
        c.merged
    );
    let r = resolve(&mut s, &c, SyncConflictChoice::KeepOther);
    assert_eq!(
        read(&fs, "Plan.md").as_deref(),
        Some("# Plan\n\nTheirs\nEnd\n")
    );
    assert_eq!(s.sync_conflicts().unwrap().len(), 0);
    s.undo(r.change.unwrap().as_str(), &APP).unwrap();
    assert_eq!(read(&fs, "Plan.md").as_deref(), Some(MARKED));
}

/// The vault in `fs` opened, or made when it is none yet.
fn open_or_init(fs: Arc<crate::vault::NativeFs>) -> Session {
    match Session::open("v1", fs.clone(), env()) {
        Ok(s) => s,
        Err(_) => Session::init("v1", fs, VaultConfig::new("V", "UTC"), &APP, env()).unwrap(),
    }
}

/// A temporary folder with a vault folder inside a `OneDrive` folder: the folder and the vault's.
fn in_onedrive() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir
        .path()
        .join("Library/CloudStorage/OneDrive-Personal/vault");
    std::fs::create_dir_all(&root).unwrap();
    (dir, root)
}

/// The vault at `root` as the device `device` on `computer` opens it.
fn open_as(
    root: &std::path::Path,
    device: &str,
    computer: crate::vault::device::Computer,
) -> Session {
    open_or_init(Arc::new(
        crate::vault::NativeFs::new(root)
            .with_device(crate::vault::DeviceId::parse(device).as_ref())
            .with_computer(Some(computer)),
    ))
}

/// The copies the conflict cards offer, in order.
fn copy_cards(s: &Session) -> Vec<String> {
    s.sync_conflicts()
        .unwrap()
        .into_iter()
        .filter_map(|c| match c.source {
            SyncConflictSource::Copy { copy, .. } => Some(copy.as_str().to_owned()),
            SyncConflictSource::Markers { .. } => None,
        })
        .collect()
}

#[test]
fn r_3_6_141_no_tool_and_no_other_device_means_no_notice() {
    let (s, _) = session(&[("Plan.md", NOTE)]);
    assert_eq!(s.sync_notice(), None);
}

#[test]
fn r_3_6_141_the_notice_names_the_tool_once_per_device() {
    use crate::sync_tools::SyncTool;
    use crate::vault::{DeviceId, NativeFs};
    let dir = tempfile::tempdir().unwrap();
    let sync = dir.path().join("Sync");
    let root = sync.join("vault");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir(sync.join(".stfolder")).unwrap();
    let here = DeviceId::parse("0123456789abcdef0123456789abcdef").unwrap();
    let open = || open_or_init(Arc::new(NativeFs::new(&root).with_device(Some(&here))));
    let s = open();
    let notice = s.sync_notice().unwrap();
    assert_eq!(notice.tools, [SyncTool::Syncthing]);
    assert_eq!(notice.cannot_exclude.len(), 0);
    assert_eq!(
        notice.stignore_line.as_deref(),
        Some("/vault/.allmend/local*")
    );
    assert_eq!(notice.foreign, None);
    s.dismiss_sync_notice().unwrap();
    assert_eq!(s.sync_notice(), None);
    assert_eq!(open().sync_notice(), None);
    // Another computer's state turns up: told once more, then not again.
    std::fs::write(
        root.join(".allmend").join("local").join("device.json"),
        b"{\"device\":\"fedcba9876543210fedcba9876543210\"}\n",
    )
    .unwrap();
    let s = open();
    let notice = s.sync_notice().unwrap();
    assert_eq!(notice.foreign.unwrap().from_device, "fedcba98");
    s.dismiss_sync_notice().unwrap();
    assert_eq!(s.sync_notice(), None);
    // The line in `.stignore` is not asked for again once it is there.
    std::fs::write(sync.join(".stignore"), "// mine\n/vault/.allmend/local*\n").unwrap();
    std::fs::remove_file(root.join(".allmend").join("local").join("sync-notice.json")).unwrap();
    assert_eq!(open().sync_notice().unwrap().stignore_line, None);
}

#[test]
fn r_3_3_118_dropbox_is_told_to_skip_a_new_local_folder_and_asked_for_an_old_one() {
    use crate::sync_tools::{SyncTool, dropbox_excluded};
    use crate::vault::NativeFs;
    let (_dir, root) = in_dropbox();
    let dropbox = root.parent().unwrap().to_path_buf();
    let local = root.join(".allmend").join("local");
    let fs = Arc::new(NativeFs::new(&root));
    let s = Session::init("v1", fs.clone(), VaultConfig::new("V", "UTC"), &APP, env()).unwrap();
    // Made by this open: told at once, if this file system keeps attributes at all.
    let set = dropbox_excluded(&local);
    assert_eq!(s.vault().dropbox_excluded_now(), set);
    let warnings = s.vault().open_warnings();
    assert!(
        set || warnings.iter().any(|w| w.contains("exclude from Dropbox")),
        "{warnings:?}"
    );
    let notice = s.sync_notice().unwrap();
    assert_eq!(notice.tools, [SyncTool::Dropbox]);
    assert_eq!(notice.dropbox_excluded, set);
    // An existing folder is left alone at the next open, until the person asks.
    let other = dropbox.join("old");
    std::fs::create_dir_all(other.join(".allmend").join("local")).unwrap();
    let s = Session::init(
        "v2",
        Arc::new(NativeFs::new(&other)),
        VaultConfig::new("V", "UTC"),
        &APP,
        env(),
    )
    .unwrap();
    assert!(!s.vault().dropbox_excluded_now());
    let other_local = other.join(".allmend").join("local");
    assert!(!dropbox_excluded(&other_local));
    match s.exclude_from_dropbox() {
        Ok(()) => assert!(dropbox_excluded(&other_local)),
        Err(e) => assert_eq!(e.code, "unavailable"),
    }
    // Storage that is no folder can't.
    let (mem, _) = session(&[]);
    assert_eq!(mem.exclude_from_dropbox().unwrap_err().code, "unavailable");
}

#[cfg(unix)]
#[test]
fn r_3_3_118_nothing_is_made_through_a_linked_allmend_folder() {
    // Regression: `.allmend/local` was found by its path, so where `.allmend` had become a
    // link, telling Dropbox to skip it made the folder, and set the attribute, where the link
    // pointed (decision 2026-11-27-paths-through-a-symlink-are-refused).
    use crate::vault::NativeFs;
    let (dir, root) = in_dropbox();
    let s = Session::init(
        "v1",
        Arc::new(NativeFs::new(&root)),
        VaultConfig::new("V", "UTC"),
        &APP,
        env(),
    )
    .unwrap();
    let outside = dir.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::rename(root.join(".allmend"), dir.path().join("kept")).unwrap();
    std::os::unix::fs::symlink(&outside, root.join(".allmend")).unwrap();
    assert_eq!(s.exclude_from_dropbox().unwrap_err().code, "unavailable");
    assert!(!outside.join("local").exists());
    // The notice reads nothing through it either: the vault is in a Dropbox folder, so a notice
    // is due, and it must not report the folder the link points to as skipped. That folder is
    // made and marked skipped here, so a notice that followed the link would say so; where
    // this file system keeps no attributes, there is nothing to tell apart.
    let pointed = outside.join("local");
    std::fs::create_dir(&pointed).unwrap();
    let marked = crate::sync_tools::exclude_from_dropbox(&pointed).is_ok()
        && crate::sync_tools::dropbox_excluded(&pointed);
    let notice = s
        .sync_notice()
        .expect("a vault in a Dropbox folder has a notice");
    if marked {
        assert!(!notice.dropbox_excluded);
    }
}

#[test]
fn r_3_6_142_the_card_lists_what_differs() {
    let (s, _) = with_copy();
    let c = s.sync_conflicts().unwrap().remove(0);
    let diff = serde_json::to_string(&c.differences()).unwrap();
    assert!(
        diff.contains("Only here") && diff.contains("Only there"),
        "{diff}"
    );
}

/// Whether the session holds `COPY_PATH` as a note, and how many notes carry Bob's task.
fn copy_state(s: &Session) -> (bool, usize) {
    let id = TaskId::parse("t-bob1").unwrap();
    let held = s.note(&vp(COPY_PATH)).is_some();
    let bobs = s
        .notes()
        .filter(|n| n.tasks.iter().any(|t| t.id() == Some(id.clone())))
        .count();
    (held, bobs)
}

/// Whether search finds the copy's own line.
fn finds_copy(s: &Session) -> bool {
    s.search(&SearchRequest {
        text: "there".into(),
        locale: Some("en-US".into()),
        ..SearchRequest::default()
    })
    .unwrap()
    .hits
    .iter()
    .any(|h| h.path == vp(COPY_PATH))
}

#[test]
fn r_3_1_86_a_copy_whose_original_goes_is_a_note_again_without_a_reload() {
    // Outside the app: the watcher reports only the original's path.
    let (mut s, fs) = with_copy();
    fs.remove(&vp("Plan.md")).unwrap();
    s.file_changed(&[vp("Plan.md")]).unwrap();
    assert_eq!(copy_state(&s), (true, 1));
    assert!(finds_copy(&s));
    // Through the app: deleting the original.
    let (mut s, _) = with_copy();
    s.apply_ops(
        &[Op::DeleteNote {
            path: vp("Plan.md"),
        }],
        &APP,
    )
    .unwrap();
    assert_eq!(copy_state(&s), (true, 1));
    // And renaming it: the copy names an original that is gone.
    let (mut s, _) = with_copy();
    s.apply_ops(
        &[Op::RenameNote {
            path: vp("Plan.md"),
            to: vp("Plans.md"),
        }],
        &APP,
    )
    .unwrap();
    assert!(s.note(&vp(COPY_PATH)).is_some());
    assert_eq!(s.sync_conflicts().unwrap().len(), 0);
}

#[test]
fn r_3_1_86_a_copy_leaves_the_index_when_its_original_appears() {
    // The copy arrives first, so it is the only version and a note.
    let (mut s, fs) = session(&[]);
    fs.write_atomic(&vp(COPY_PATH), COPY.as_bytes()).unwrap();
    s.file_changed(&[vp(COPY_PATH)]).unwrap();
    assert_eq!(copy_state(&s), (true, 1));
    // Then the original: only its path is reported, and the copy is hidden, its task counted once.
    fs.write_atomic(&vp("Plan.md"), NOTE.as_bytes()).unwrap();
    s.file_changed(&[vp("Plan.md")]).unwrap();
    assert_eq!(copy_state(&s), (false, 1));
    let lint = s.lint().unwrap();
    assert!(lint.iter().all(|d| d.code != Code::DuplicateId), "{lint:?}");
    assert_eq!(s.sync_conflicts().unwrap().len(), 1);
    assert!(!finds_copy(&s));
}

#[test]
fn r_3_6_141_dismissing_hides_what_this_open_told_dropbox() {
    use crate::vault::NativeFs;
    let (_dir, root) = in_dropbox();
    let s = Session::init(
        "v1",
        Arc::new(NativeFs::new(&root)),
        VaultConfig::new("V", "UTC"),
        &APP,
        env(),
    )
    .unwrap();
    let local = root.join(".allmend").join("local");
    assert_eq!(
        s.vault().dropbox_excluded_now(),
        crate::sync_tools::dropbox_excluded(&local)
    );
    // Without the attribute this open told Dropbox nothing, and dismissing records Dropbox as
    // seen, so the notice would go with or without the fix: this path can't be checked here
    // (the test above covers that case).
    if !s.vault().dropbox_excluded_now() {
        eprintln!(
            "SKIPPED r_3_6_141_dismissing_hides_what_this_open_told_dropbox: the file system of {} \
             keeps no Dropbox ignore attribute",
            local.display()
        );
        return;
    }
    // The notice says what this open did.
    assert!(s.sync_notice().unwrap().dropbox_excluded_now);
    s.dismiss_sync_notice().unwrap();
    // Asked again in the same open (the app's notice mounted anew): dismissed stays dismissed.
    assert_eq!(s.sync_notice(), None);
}

#[test]
fn r_3_6_142_a_copy_rewritten_after_the_note_was_written_keeps_the_notes_change() {
    let fs = Arc::new(crate::vault::TestFs::default());
    let (mut s, fs) = session_on(fs, &[("Plan.md", NOTE)]);
    fs.inner
        .write_atomic(&vp(COPY_PATH), COPY.as_bytes())
        .unwrap();
    s.reload().unwrap();
    let c = s.sync_conflicts().unwrap().remove(0);
    // The tool writes the copy again while the note is being written: on the copy's second
    // read from here (the first is the hash check).
    let rewritten = "# Plan\n\nwritten again\n";
    fs.on_later_read(COPY_PATH, 1, COPY_PATH, rewritten);
    let r = resolve(&mut s, &c, SyncConflictChoice::KeepOther);
    assert!(
        fs.trigger.lock().unwrap().is_none(),
        "the copy was rewritten"
    );
    // The note holds what was chosen, the session knows it, and the change can be undone.
    assert_eq!(read(&fs.inner, "Plan.md").as_deref(), Some(COPY));
    assert_eq!(s.read_note(&vp("Plan.md")).unwrap().text, COPY);
    assert_eq!(read(&fs.inner, COPY_PATH).as_deref(), Some(rewritten));
    let again = s.sync_conflicts().unwrap();
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].other_text, rewritten);
    s.undo(r.change.unwrap().as_str(), &APP).unwrap();
    assert_eq!(read(&fs.inner, "Plan.md").as_deref(), Some(NOTE));
}

#[test]
fn r_3_2_28_listing_sync_conflicts_reads_no_file_when_there_are_none() {
    // R-3.2.28 (10,000 notes, 50 ms): the shell and every open note ask on each revision; the
    // copies and git's markers are known from the re-reads, so a vault without any reads
    // nothing and walks no folder.
    let slack: u32 = if cfg!(debug_assertions) { 20 } else { 1 };
    let fs = Arc::new(crate::vault::TestFs::default());
    let (mut s, fs) = session_on(fs, &[]);
    for i in 0..10_000 {
        let text = format!("# Note {i}\n\n- [ ] a {i}\n- [ ] b\n- [ ] c\n- [ ] d\n- [ ] e\n");
        fs.inner
            .write_atomic(&vp(&format!("area{}/Note {i}.md", i % 20)), text.as_bytes())
            .unwrap();
    }
    s.reload().unwrap();
    let reads = fs.read_count();
    let started = std::time::Instant::now();
    assert_eq!(s.sync_conflicts().unwrap().len(), 0);
    let took = started.elapsed();
    assert_eq!(fs.read_count(), reads);
    assert!(
        took < std::time::Duration::from_millis(50) * slack,
        "took {took:?}"
    );
}

#[test]
fn r_3_1_87_lint_points_at_gits_first_marker_not_at_a_line_of_arrows() {
    let text = "# Plan\n<<<<<<<<<< arrows\n\n<<<<<<< HEAD\nA\n=======\nB\n>>>>>>> x\n";
    let (s, _) = session(&[("Plan.md", text)]);
    assert_eq!(marker_lines(&s), [Some(4)]);
}

#[test]
fn r_3_1_86_a_computer_that_joins_while_the_vault_is_open_has_its_copies_hidden() {
    // Regression: the computer names were read once per session, so a copy from a computer
    // whose name OneDrive brought while the vault was open stayed a note, its tasks counted
    // twice, until the app started again.
    use crate::vault::device::Computer;
    let (_dir, root) = in_onedrive();
    let open = |device: &str, computer: Computer| open_as(&root, device, computer);
    std::fs::write(root.join("Project.md"), NOTE).unwrap();
    let mut s = open(
        "0123456789abcdef0123456789abcdef",
        Computer::new(Some("m-lap"), Some("LAPTOP-7Q2")),
    );
    // A copy from DESKTOP-9 arrives before its stamp: only a possible copy, a note.
    let copy = "Project-DESKTOP-9.md";
    std::fs::write(root.join(copy), "# Plan\n- [ ] Desk @id(t-desk)\n").unwrap();
    s.file_changed(&[vp(copy)]).unwrap();
    assert!(s.note(&vp(copy)).is_some());
    // DESKTOP-9 opens the vault; OneDrive brings its stamp here.
    drop(open(
        "fedcba9876543210fedcba9876543210",
        Computer::new(Some("m-desk"), Some("DESKTOP-9")),
    ));
    // The next re-read, of any file, hides the copy that is now one for certain.
    std::fs::write(root.join("Other.md"), "# Other\n").unwrap();
    s.file_changed(&[vp("Other.md")]).unwrap();
    assert!(s.note(&vp(copy)).is_none());
    assert!(s.task_by_id(&TaskId::parse("t-desk").unwrap()).is_none());
    // The card offers it, as after a restart.
    let cards = copy_cards(&s);
    assert_eq!(cards, [copy]);
    // A copy from a computer that arrives after its stamp is hidden at once.
    std::fs::write(root.join("Notes.md"), "# Notes\n").unwrap();
    let second = "Notes-DESKTOP-9.md";
    std::fs::write(root.join(second), "# Notes\n- [ ] Again @id(t-again)\n").unwrap();
    s.file_changed(&[vp("Notes.md"), vp(second)]).unwrap();
    assert!(s.note(&vp(second)).is_none());
    assert!(s.task_by_id(&TaskId::parse("t-again").unwrap()).is_none());
}

#[test]
fn r_3_1_86_a_stamp_that_cannot_be_read_for_a_moment_keeps_copies_hidden() {
    // Regression: every re-read read the computer names again, and a stamp it could not read
    // (a sharing violation while OneDrive replaces it) knew none, so the hidden copies became
    // notes again, their tasks counted twice, until a later re-read read the stamp.
    use crate::vault::device::Computer;
    let (_dir, root) = in_onedrive();
    let open = |device: &str, computer: Computer| open_as(&root, device, computer);
    drop(open(
        "fedcba9876543210fedcba9876543210",
        Computer::new(Some("m-desk"), Some("DESKTOP-9")),
    ));
    std::fs::write(root.join("Project.md"), NOTE).unwrap();
    let copy = "Project-DESKTOP-9.md";
    std::fs::write(root.join(copy), "# Plan\n- [ ] Desk @id(t-desk)\n").unwrap();
    let mut s = open(
        "0123456789abcdef0123456789abcdef",
        Computer::new(Some("m-lap"), Some("LAPTOP-7Q2")),
    );
    assert!(s.note(&vp(copy)).is_none());
    // The stamp cannot be read for a moment: a folder where the file was.
    let stamp = root.join(".allmend").join("local").join("device.json");
    let saved = std::fs::read(&stamp).unwrap();
    std::fs::remove_file(&stamp).unwrap();
    std::fs::create_dir(&stamp).unwrap();
    std::fs::write(root.join("Other.md"), "# Other\n").unwrap();
    s.file_changed(&[vp("Other.md")]).unwrap();
    assert!(s.note(&vp(copy)).is_none());
    assert!(s.task_by_id(&TaskId::parse("t-desk").unwrap()).is_none());
    assert_eq!(copy_cards(&s), [copy]);
    // A stamp it cannot parse keeps them too.
    std::fs::remove_dir(&stamp).unwrap();
    std::fs::write(&stamp, "{ half written").unwrap();
    s.file_changed(&[vp("Other.md")]).unwrap();
    assert!(s.note(&vp(copy)).is_none());
    // Readable again, the names are read from it as before.
    std::fs::write(&stamp, saved).unwrap();
    s.file_changed(&[vp("Other.md")]).unwrap();
    assert!(s.note(&vp(copy)).is_none());
    assert_eq!(copy_cards(&s), [copy]);
}

#[test]
fn r_3_1_86_in_onedrive_only_a_known_computer_s_copy_is_hidden() {
    // Regression (review question 25): in a OneDrive folder every `-<suffix>` name beside its
    // original was hidden as a conflict copy, real notes too.
    use crate::vault::device::Computer;
    let (_dir, root) = in_onedrive();
    let open = |device: &str, computer: Computer| open_as(&root, device, computer);
    // The other computer stamped the folder first; OneDrive carried its stamp here.
    drop(open(
        "fedcba9876543210fedcba9876543210",
        Computer::new(Some("m-desk"), Some("DESKTOP-9")),
    ));
    for (name, text) in [
        ("Project.md", NOTE),
        ("Project-ideas.md", "# Ideas\n- [ ] Sketch @id(t-idea)\n"),
        ("Project-LAPTOP-7Q2.md", COPY),
        ("Project-desktop-9.md", COPY),
    ] {
        std::fs::write(root.join(name), text).unwrap();
    }
    let s = open(
        "0123456789abcdef0123456789abcdef",
        Computer::new(Some("m-lap"), Some("LAPTOP-7Q2")),
    );
    // A note whose suffix is no known computer stays a note, with its task.
    assert!(s.note(&vp("Project-ideas.md")).is_some());
    assert!(s.task_by_id(&TaskId::parse("t-idea").unwrap()).is_some());
    // This computer's copy and the other computer's are hidden.
    assert!(s.note(&vp("Project-LAPTOP-7Q2.md")).is_none());
    assert!(s.note(&vp("Project-desktop-9.md")).is_none());
    // Lint says the note may be a copy, as information; the copies are warnings.
    let lint = s.lint().unwrap();
    let of = |code: Code| -> Vec<&str> {
        lint.iter()
            .filter(|d| d.code == code)
            .map(|d| d.path.as_str())
            .collect()
    };
    assert_eq!(of(Code::PossibleSyncConflictCopy), ["Project-ideas.md"]);
    // Its message says only that it may be one (R-3.1.86): never to merge or delete it, as it
    // may be an ordinary note.
    let possible = lint
        .iter()
        .find(|d| d.code == Code::PossibleSyncConflictCopy)
        .unwrap();
    assert_eq!(
        possible.message,
        "may be a OneDrive conflict copy of `Project.md`; it is kept as a note, and a person decides what it is"
    );
    assert_eq!(
        of(Code::SyncConflictCopy),
        ["Project-LAPTOP-7Q2.md", "Project-desktop-9.md"]
    );
    // The card offers only the copies: a possible one is a note, never removed by it.
    let cards = copy_cards(&s);
    assert_eq!(cards, ["Project-LAPTOP-7Q2.md", "Project-desktop-9.md"]);
}

#[test]
fn r_3_6_153_git_tracking_local_state_is_told_once_and_linted_until_fixed() {
    use crate::sync_tools::git::UNTRACK_LOCAL;
    use crate::sync_tools::tests::git_in;
    use crate::vault::NativeFs;
    let home = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    std::fs::create_dir_all(&root).unwrap();
    git_in(home.path(), &root, &["init", "-q"]);
    let open = || open_or_init(Arc::new(NativeFs::new(&root)));
    let tracked = |s: &Session| {
        s.lint()
            .unwrap()
            .into_iter()
            .filter(|d| d.code == Code::GitTracksLocalState)
            .map(|d| (d.path, d.message))
            .collect::<Vec<_>>()
    };
    let s = open();
    // A vault in git that tracks nothing of `.allmend/local`: nothing to say (R-3.3.117 covers it).
    git_in(home.path(), &root, &["add", "-A"]);
    git_in(home.path(), &root, &["commit", "-q", "-m", "vault"]);
    assert_eq!(s.sync_notice(), None);
    assert_eq!(tracked(&s), Vec::<(String, String)>::new());
    // Committed before the `.gitignore` (here forced past it).
    std::fs::write(root.join(".allmend/local/history.log"), "x\n").unwrap();
    git_in(
        home.path(),
        &root,
        &["add", "-f", ".allmend/local/history.log"],
    );
    git_in(home.path(), &root, &["commit", "-q", "-m", "local"]);
    let notice = s.sync_notice().unwrap();
    assert_eq!(notice.git_untrack.as_deref(), Some(UNTRACK_LOCAL));
    assert!(notice.tools.is_empty() && notice.foreign.is_none());
    assert_eq!(
        tracked(&s),
        [(
            ".allmend/local".to_owned(),
            format!(
                "git tracks 1 file of this computer's own state, which `.allmend/.gitignore` can't untrack: run `{UNTRACK_LOCAL}` once in the vault's folder, then commit"
            )
        )]
    );
    // Told once per device: dismissed, it stays away, also on the next open; lint goes on.
    s.dismiss_sync_notice().unwrap();
    assert_eq!(s.sync_notice(), None);
    assert_eq!(open().sync_notice(), None);
    assert_eq!(tracked(&open()).len(), 1);
    // Never run for the person: the index still has it.
    assert_eq!(crate::sync_tools::git::tracked_local_files(&root), 1);
    // The fix, as the notice gives it, in the vault's folder: lint is clean of it.
    let fix: Vec<&str> = UNTRACK_LOCAL.split(' ').skip(1).collect();
    git_in(home.path(), &root, &fix);
    assert_eq!(tracked(&s), Vec::<(String, String)>::new());
    assert_eq!(s.sync_notice(), None);
    // A dismissal with nothing tracked forgets it, so tracking it again is told again.
    s.dismiss_sync_notice().unwrap();
    git_in(
        home.path(),
        &root,
        &["add", "-f", ".allmend/local/history.log"],
    );
    assert!(s.sync_notice().unwrap().git_untrack.is_some());
}
