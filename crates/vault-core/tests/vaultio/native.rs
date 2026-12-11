// SPDX-License-Identifier: AGPL-3.0-or-later
//! The native folder: what listing reports, atomic writes, a vault on disk (R-3.3.1 to R-3.3.4).

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use proptest::prelude::*;
use vault_core::history::{Actor, ChangeOp};
use vault_core::vault::{
    AGENTS_MD, Fs, FsError, NativeFs, NewContent, SkipReason, UndoOutcome, VAULT_DIR, Vault,
    VaultEnv, WriteOutcome, is_temp_name,
};

use super::{h, native_vault, p};

fn temp_files(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_dir() {
                stack.push(entry.path());
            } else if is_temp_name(&entry.file_name().to_string_lossy()) {
                out.push(entry.path().display().to_string());
            }
        }
    }
    out
}

/// Whether a file or folder whose name is not UTF-8 was made: `false` when the file system refuses
/// such names (EILSEQ, "Illegal byte sequence": APFS on macOS, found on the first macOS gate run,
/// 2026-12-11), where a vault can never hold one, so that case has nothing to test. Any other
/// failure fails the test.
#[cfg(unix)]
fn made_non_utf8(made: std::io::Result<()>) -> bool {
    match made {
        Ok(()) => true,
        Err(e) if e.raw_os_error() == Some(rustix::io::Errno::ILSEQ.raw_os_error()) => false,
        Err(e) => panic!("{e}"),
    }
}

#[test]
fn r_3_3_1_listing_reports_unusable_names() {
    // R-3.3.1
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("ok")).unwrap();
    fs::write(root.join("ok/fine.md"), "x").unwrap();
    fs::write(root.join("what?.md"), "x").unwrap();
    fs::write(root.join("trailing."), "x").unwrap();
    fs::write(root.join("cafe\u{301}.md"), "x").unwrap(); // NFD on disk
    #[cfg(unix)]
    let raw = {
        use std::os::unix::ffi::OsStrExt;
        let made = made_non_utf8(fs::write(
            root.join(std::ffi::OsStr::from_bytes(b"bad\xff.md")),
            "x",
        ));
        std::os::unix::fs::symlink(root.join("ok/fine.md"), root.join("link.md")).unwrap();
        std::os::unix::fs::symlink(root.join("ok"), root.join("linked-dir")).unwrap();
        made
    };
    let listing = NativeFs::new(root).list().unwrap();
    assert_eq!(listing.files, vec![p("ok/fine.md")]);
    let mut skipped: Vec<(String, String)> = listing
        .skipped
        .iter()
        .map(|s| {
            let reason = match &s.reason {
                SkipReason::NotPortable(_) => "portable",
                SkipReason::NotUtf8 => "utf8",
                SkipReason::NotNfc => "nfc",
                SkipReason::Symlink => "symlink",
            };
            (s.path.clone(), reason.to_owned())
        })
        .collect();
    skipped.sort();
    let mut expected = vec![
        ("cafe\u{301}.md".to_owned(), "nfc".to_owned()),
        ("trailing.".to_owned(), "portable".to_owned()),
        ("what?.md".to_owned(), "portable".to_owned()),
    ];
    #[cfg(unix)]
    if raw {
        expected.push(("bad\u{fffd}.md".to_owned(), "utf8".to_owned()));
    }
    #[cfg(unix)]
    expected.extend([
        ("link.md".to_owned(), "symlink".to_owned()),
        ("linked-dir".to_owned(), "symlink".to_owned()),
    ]);
    expected.sort();
    assert_eq!(skipped, expected);
    // A vault folder that does not exist yet lists as empty.
    assert_eq!(
        NativeFs::new(root.join("nope")).list().unwrap().files,
        Vec::new()
    );
}

#[test]
fn r_3_3_2_failed_write_leaves_no_temp_file() {
    // R-3.3.2
    let dir = tempfile::tempdir().unwrap();
    let fs_impl = NativeFs::new(dir.path());
    fs::create_dir_all(dir.path().join("a.md")).unwrap(); // a folder where the file should go
    let err = fs_impl.write_atomic(&p("a.md"), b"x").unwrap_err();
    assert!(matches!(err, FsError::Io { op: "write", .. }), "{err:?}");
    let err = fs_impl.swap(&p("a.md"), None, Some(b"x")).unwrap_err();
    assert!(matches!(err, FsError::Io { .. }), "{err:?}");
    assert_eq!(temp_files(dir.path()), Vec::<String>::new());
    assert_eq!(fs_impl.root(), dir.path());
    assert_eq!(
        fs_impl.absolute(&p("x/y.md")),
        dir.path().join("x").join("y.md")
    );
}

#[test]
fn r_3_3_2_readers_never_see_a_partial_file() {
    // R-3.3.2: a reader running alongside sees only whole versions.
    let dir = tempfile::tempdir().unwrap();
    let fs_impl = Arc::new(NativeFs::new(dir.path()));
    let path = p("big.md");
    let versions: Vec<Vec<u8>> = (0..20u8)
        .map(|i| vec![b'a' + i; 64 * 1024 + usize::from(i)])
        .collect();
    fs_impl.write_atomic(&path, &versions[0]).unwrap();
    let done = Arc::new(AtomicBool::new(false));
    let reader = {
        let fs_impl = Arc::clone(&fs_impl);
        let done = Arc::clone(&done);
        let versions = versions.clone();
        let path = path.clone();
        std::thread::spawn(move || {
            let mut reads = 0;
            while !done.load(Ordering::SeqCst) {
                let got = fs_impl.read(&path).unwrap().unwrap();
                assert!(
                    versions.contains(&got),
                    "partial read of {} bytes",
                    got.len()
                );
                reads += 1;
            }
            reads
        })
    };
    for (i, v) in versions.iter().enumerate().skip(1) {
        if i % 2 == 0 {
            fs_impl.write_atomic(&path, v).unwrap();
        } else {
            let current = fs_impl.hash(&path).unwrap();
            fs_impl.swap(&path, current.as_ref(), Some(v)).unwrap();
        }
    }
    done.store(true, Ordering::SeqCst);
    assert!(reader.join().unwrap() > 0);
    assert_eq!(temp_files(dir.path()), Vec::<String>::new());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]
    #[test]
    fn r_3_3_2_writes_leave_no_temp_files(steps in proptest::collection::vec((0usize..3, proptest::option::of("[a-z\n]{0,40}")), 1..12)) {
        // R-3.3.2: after any sequence of writes, swaps and removals the folder holds exactly the
        // files written and no temporary file.
        let dir = tempfile::tempdir().unwrap();
        let fs_impl = NativeFs::new(dir.path());
        let names = ["a.md", "d/b.md", "d/e/c.md"];
        let mut model: [Option<String>; 3] = [None, None, None];
        for (which, content) in steps {
            let path = p(names[which]);
            let current = fs_impl.hash(&path).unwrap();
            let out = fs_impl.swap(&path, current.as_ref(), content.as_deref().map(str::as_bytes)).unwrap();
            let swapped = matches!(out, vault_core::vault::SwapOutcome::Swapped { .. });
            prop_assert!(swapped);
            model[which] = content;
        }
        for (name, want) in names.iter().zip(&model) {
            let got = fs_impl.read(&p(name)).unwrap();
            prop_assert_eq!(got, want.as_ref().map(|s| s.as_bytes().to_vec()));
        }
        prop_assert_eq!(temp_files(dir.path()), Vec::<String>::new());
    }
}

#[test]
fn r_3_3_3_init_and_open_on_disk() {
    // R-3.3.3, R-3.3.4
    let (dir, vault) = native_vault();
    let root = dir.path();
    for file in [
        ".allmend/config.toml",
        "AGENTS.md",
        "Inbox.md",
        "views/Today.md",
        "views/Upcoming.md",
        // Decision 2026-11-26-upcoming-lists-every-dated-task-and-a-by-project-view.
        "views/By project.md",
    ] {
        assert!(root.join(file).is_file(), "{file}");
    }
    assert_eq!(
        fs::read_to_string(root.join("AGENTS.md")).unwrap(),
        AGENTS_MD
    );
    assert!(root.join(".allmend/local/history/log.jsonl").is_file());
    assert!(root.join(".allmend/local/write.lock").is_file());
    // A user adds an unknown key by hand; open keeps it.
    let config = root.join(".allmend/config.toml");
    let mut text = fs::read_to_string(&config).unwrap();
    text.push_str("\n[sync]\nserver = \"https://example.invalid\"\n");
    fs::write(&config, &text).unwrap();
    let fs_impl: Arc<dyn Fs> = Arc::new(NativeFs::new(root));
    let opened = Vault::open(fs_impl, VaultEnv::system().unwrap()).unwrap();
    assert_eq!(opened.config().name, "Test");
    assert!(opened.config().extra.contains_key("sync"));
    assert!(
        opened
            .config()
            .to_toml()
            .contains("server = \"https://example.invalid\"")
    );
    drop(vault);
}

#[test]
fn a_new_vault_on_disk_has_only_the_allmend_folder() {
    // R-3.3.3; decision 2026-11-29-the-product-is-renamed-to-allmend: a fresh vault's one hidden
    // folder is `.allmend/` (`VAULT_DIR`), so nothing is made under an earlier product name.
    let (dir, vault) = native_vault();
    assert_eq!(VAULT_DIR, ".allmend");
    let hidden: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with('.'))
        .collect();
    assert_eq!(hidden, [VAULT_DIR]);
    assert!(dir.path().join(VAULT_DIR).join("config.toml").is_file());
    drop(vault);
}

#[test]
fn r_3_3_11_undo_on_disk() {
    // R-3.3.5, R-3.3.11
    let (dir, vault) = native_vault();
    let inbox = p("Inbox.md");
    let claude = Actor::Agent("claude".into());
    let base = vault.read(&inbox).unwrap().unwrap();
    let out = vault
        .write(
            &inbox,
            Some(&base.hash),
            &NewContent::Text("# Inbox\n- [ ] a\n".into()),
            &claude,
        )
        .unwrap();
    let id = out.change().unwrap().id.clone();
    // Undo while unchanged: restored.
    let undone = vault.undo(&id, &Actor::Cli).unwrap();
    assert!(matches!(undone, UndoOutcome::Undone(ref r) if r.op == ChangeOp::Modify));
    assert_eq!(
        fs::read_to_string(dir.path().join("Inbox.md")).unwrap(),
        base.content
    );
    // Redo by hand, then an editor changes the file: moved on, with a diff.
    let again = vault
        .write(
            &inbox,
            Some(&base.hash),
            &NewContent::Text("# Inbox\n- [ ] a\n".into()),
            &claude,
        )
        .unwrap();
    fs::write(dir.path().join("Inbox.md"), "# Inbox\n- [ ] a\n- [ ] b\n").unwrap();
    match vault
        .undo(&again.change().unwrap().id, &Actor::Cli)
        .unwrap()
    {
        UndoOutcome::MovedOn {
            diff, current_hash, ..
        } => {
            assert!(diff.contains("+- [ ] b"), "{diff}");
            assert_eq!(current_hash, Some(h("# Inbox\n- [ ] a\n- [ ] b\n")));
        }
        other => panic!("{other:?}"),
    }
    // The undo attempt noticed the outside edit and recorded it.
    let last = vault.history().records().unwrap().pop().unwrap();
    assert_eq!(last.actor, Actor::External);
    assert!(matches!(
        vault
            .write(&inbox, Some(&base.hash), &NewContent::Delete, &claude)
            .unwrap(),
        WriteOutcome::Conflict { .. }
    ));
}

#[cfg(unix)]
#[test]
fn r_3_3_1_storage_errors_are_reported() {
    // R-3.3.1: failures surface as errors naming the operation, never as "missing".
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let fs_impl = NativeFs::new(dir.path());
    fs::create_dir_all(dir.path().join("folder.md")).unwrap();
    assert!(matches!(
        fs_impl.read_from(&p("folder.md"), 0),
        Err(FsError::Io { op: "read", .. })
    ));
    assert!(matches!(
        fs_impl.remove(&p("folder.md")),
        Err(FsError::Io { op: "remove", .. })
    ));
    // An unreadable folder fails the listing.
    let locked = dir.path().join("locked");
    fs::create_dir_all(&locked).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let listing = fs_impl.list();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        matches!(listing, Err(FsError::Io { op: "list", .. })),
        "{listing:?}"
    );
    // `.allmend/local` blocked by a file: the lock cannot be taken.
    fs::create_dir_all(dir.path().join(".allmend")).unwrap();
    fs::write(dir.path().join(".allmend/local"), "not a folder").unwrap();
    let err = fs_impl.with_lock(&mut || Ok(())).unwrap_err();
    assert!(matches!(err, FsError::Io { op: "lock", .. }), "{err:?}");
}

#[cfg(unix)]
#[test]
fn r_3_3_1_paths_through_a_symlink_are_refused() {
    // R-3.3.1 (docs/decisions/2026-11-27-paths-through-a-symlink-are-refused.md): reads, writes
    // and the watcher never follow a symbolic link, of a file or of a folder on the path.
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("secret.md"), "secret").unwrap();
    let (dir, vault) = native_vault();
    let root = dir.path();
    std::os::unix::fs::symlink(outside.path().join("secret.md"), root.join("key.md")).unwrap();
    std::os::unix::fs::symlink(outside.path(), root.join("shared")).unwrap();
    let fs_impl = NativeFs::new(root);
    let refused = |r: Result<(), FsError>, path: &str| {
        assert_eq!(r, Err(FsError::Symlink(p(path))), "{path}");
    };
    for path in ["key.md", "shared/secret.md", "shared/new.md"] {
        refused(fs_impl.read(&p(path)).map(drop), path);
        refused(fs_impl.read_from(&p(path), 0).map(drop), path);
        refused(fs_impl.exists(&p(path)).map(drop), path);
        refused(fs_impl.stamp(&p(path)).map(drop), path);
        refused(fs_impl.len(&p(path)).map(drop), path);
        refused(fs_impl.write_atomic(&p(path), b"x"), path);
        refused(fs_impl.append(&p(path), b"x"), path);
        refused(fs_impl.remove(&p(path)), path);
        refused(fs_impl.swap(&p(path), None, Some(b"x")).map(drop), path);
        refused(fs_impl.rename(&p(path), &p("moved.md")), path);
        refused(fs_impl.rename(&p("Inbox.md"), &p(path)), path);
    }
    // Nothing outside the vault was read into history or changed.
    assert_eq!(
        vault
            .record_external(&p("key.md"), &Actor::External)
            .unwrap(),
        None
    );
    assert_eq!(
        vault
            .record_external(&p("shared/secret.md"), &Actor::External)
            .unwrap(),
        None
    );
    assert_eq!(vault.reconcile(&Actor::External).unwrap(), []);
    assert_eq!(
        fs::read_to_string(outside.path().join("secret.md")).unwrap(),
        "secret"
    );
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 1);
    assert!(root.join("Inbox.md").is_file());
    // Folders are made and removed by path as well: never through a link, nor at one.
    for path in ["shared", "shared/x", "shared/x/y"] {
        refused(fs_impl.create_folder(&p(path)), path);
        refused(fs_impl.remove_folder(&p(path)), path);
    }
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 1);
    // A linked folder is never walked into for empty folders, and counts as something its
    // folder holds: neither `holder` nor anything under `elsewhere` (empty there) is listed.
    let empty_outside = tempfile::tempdir().unwrap();
    fs::create_dir(empty_outside.path().join("empty")).unwrap();
    fs::create_dir(root.join("holder")).unwrap();
    std::os::unix::fs::symlink(empty_outside.path(), root.join("holder/elsewhere")).unwrap();
    std::os::unix::fs::symlink(empty_outside.path(), root.join("elsewhere")).unwrap();
    for listed in [
        fs_impl.empty_folders().unwrap(),
        fs_impl.shown_empty_folders().unwrap(),
    ] {
        assert!(
            listed.iter().all(|f| {
                let f = f.as_str();
                !f.starts_with("holder") && !f.starts_with("elsewhere") && !f.starts_with("shared")
            }),
            "{listed:?}"
        );
    }
    assert_eq!(fs::read_dir(empty_outside.path()).unwrap().count(), 1);
    // A vault whose root folder is itself a link works as any other.
    let link_root = tempfile::tempdir().unwrap();
    let linked = link_root.path().join("vault");
    std::os::unix::fs::symlink(root, &linked).unwrap();
    assert!(
        NativeFs::new(&linked)
            .read(&p("Inbox.md"))
            .unwrap()
            .is_some()
    );
}

#[cfg(unix)]
#[test]
fn r_3_2_29_the_local_folder_is_never_reached_through_a_link() {
    // R-3.2.29: the search index lives in `.allmend/local/`; a symbolic link or a file on
    // that path gives no local folder (the index then stays in memory), never one elsewhere.
    use std::os::unix::fs::symlink;
    type Setup<'a> = &'a dyn Fn(&Path);
    let outside = tempfile::tempdir().unwrap();
    let local_of = |setup: Setup<'_>| {
        let dir = tempfile::tempdir().unwrap();
        setup(dir.path());
        (NativeFs::new(dir.path()).local_dir(), dir)
    };
    let (got, dir) = local_of(&|_| {});
    assert_eq!(got, Some(dir.path().join(".allmend/local")));
    let (got, dir) = local_of(&|root| fs::create_dir_all(root.join(".allmend/local")).unwrap());
    assert_eq!(got, Some(dir.path().join(".allmend/local")));
    let refused: [(&str, Setup<'_>); 4] = [
        ("a linked .allmend", &|root| {
            symlink(outside.path(), root.join(".allmend")).unwrap();
        }),
        ("a linked local", &|root| {
            fs::create_dir(root.join(".allmend")).unwrap();
            symlink(outside.path(), root.join(".allmend/local")).unwrap();
        }),
        ("a file at .allmend", &|root| {
            fs::write(root.join(".allmend"), "x").unwrap();
        }),
        ("a file at local", &|root| {
            fs::create_dir(root.join(".allmend")).unwrap();
            fs::write(root.join(".allmend/local"), "x").unwrap();
        }),
    ];
    for (case, setup) in refused {
        assert_eq!(local_of(setup).0, None, "{case}");
    }
    // Storage that is no local folder has none.
    assert_eq!(vault_core::vault::MemoryFs::new().local_dir(), None);
}

#[test]
fn r_3_3_5_a_folder_the_vault_empties_is_removed() {
    // R-3.3.5, R-3.10.16: where storage folds case, a folder left behind empty would keep its
    // spelling for the next file created in any spelling of it.
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let store = NativeFs::new(root);
    for path in ["Work/deep/a.md", "Work/b.md", "Other/c.md"] {
        store.write_atomic(&p(path), b"x").unwrap();
    }
    store
        .rename(&p("Work/deep/a.md"), &p("Work-/a.md"))
        .unwrap();
    assert!(!root.join("Work/deep").exists());
    assert!(root.join("Work").is_dir(), "still holds b.md");
    store.rename(&p("Work/b.md"), &p("Work-/b.md")).unwrap();
    assert!(!root.join("Work").exists());
    store.remove(&p("Other/c.md")).unwrap();
    assert!(!root.join("Other").exists());
    // A delete through compare-and-swap, too; the vault root and `.allmend/` stay.
    store.write_atomic(&p("x/y.md"), b"y").unwrap();
    store.swap(&p("x/y.md"), Some(&h("y")), None).unwrap();
    assert!(!root.join("x").exists());
    store.write_atomic(&p(".allmend/local/t"), b"t").unwrap();
    store.remove(&p(".allmend/local/t")).unwrap();
    assert!(root.join(".allmend/local").is_dir());
    assert!(root.is_dir());
}

#[cfg(unix)] // Windows cannot make a folder named `odd:name`, nor one that is not UTF-16
#[test]
fn r_3_3_1_a_folder_the_vault_cannot_name_is_never_listed_as_empty() {
    // R-3.3.1, R-3.1.1: a folder whose name is not portable or not NFC is not listed, nor any
    // empty folder in it, and its folder counts as holding something; `.allmend/local/` is
    // the vault's own and counts as holding too.
    use std::os::unix::ffi::OsStrExt;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let decomposed = "Cafe\u{301}";
    for path in [
        "top/odd:name/inner".to_owned(),
        format!("nfc/{decomposed}/inner"),
        ".allmend/local".to_owned(),
        "plain/empty".to_owned(),
    ] {
        fs::create_dir_all(root.join(path)).unwrap();
    }
    let bad = std::ffi::OsStr::from_bytes(b"raw\xff");
    if !made_non_utf8(fs::create_dir_all(
        root.join("utf8").join(bad).join("inner"),
    )) {
        // `utf8` itself was made before the refusal: without its odd child it would be empty.
        fs::remove_dir(root.join("utf8")).unwrap();
    }
    let store = NativeFs::new(root);
    let names = |listed: Vec<vault_core::paths::VaultPath>| -> Vec<String> {
        listed.iter().map(ToString::to_string).collect()
    };
    // `plain` holds only an empty folder, so both are empty; nothing else is.
    assert_eq!(
        names(store.empty_folders().unwrap()),
        ["plain", "plain/empty"]
    );
    assert_eq!(
        names(store.shown_empty_folders().unwrap()),
        ["plain", "plain/empty"]
    );
}
