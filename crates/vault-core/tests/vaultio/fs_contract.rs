// SPDX-License-Identifier: AGPL-3.0-or-later
//! One contract suite for every `Fs` (R-3.3.1, R-3.3.2, R-3.3.7): in memory, a real folder with
//! the atomic exchange, and a real folder with only renames and hard links (as on Windows).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use vault_core::vault::{ContentHash, Fs, FsError, MemoryFs, NativeFs, SwapOutcome};

use super::{h, p};

type Made = (Option<tempfile::TempDir>, Arc<dyn Fs>);

fn memory() -> Made {
    (None, Arc::new(MemoryFs::new()))
}

fn native() -> Made {
    let dir = tempfile::tempdir().unwrap();
    let fs = Arc::new(NativeFs::new(dir.path()));
    (Some(dir), fs)
}

fn portable() -> Made {
    let dir = tempfile::tempdir().unwrap();
    let fs = Arc::new(NativeFs::portable(dir.path()));
    (Some(dir), fs)
}

macro_rules! contract {
    ($($name:ident),* $(,)?) => {
        mod memory_fs {
            $(#[test] fn $name() { super::$name(&super::memory().1); })*
        }
        mod native_fs {
            $(#[test] fn $name() { let (_dir, fs) = super::native(); super::$name(&fs); })*
        }
        mod portable_fs {
            $(#[test] fn $name() { let (_dir, fs) = super::portable(); super::$name(&fs); })*
        }
    };
}

contract!(
    r_3_3_1_read_write_and_folders,
    r_3_3_1_read_from_and_append,
    r_3_3_1_rename_never_replaces,
    r_3_3_1_remove,
    r_3_3_1_list_skips_local_and_temp,
    r_3_3_1_file_and_folder_clash,
    r_3_3_1_empty_folders_are_made_listed_and_removed,
    r_3_3_1_a_folder_the_vault_empties_is_removed,
    r_3_10_14_shown_empty_folders_leave_hidden_ones_out,
    r_3_3_7_swap_compares_then_replaces,
    r_3_3_7_lock_serialises_threads,
);

fn r_3_3_1_read_write_and_folders(fs: &Arc<dyn Fs>) {
    // R-3.3.1, R-3.3.2
    let a = p("deep/er/a.md");
    assert_eq!(fs.read(&a).unwrap(), None);
    assert_eq!(fs.hash(&a).unwrap(), None);
    assert!(!fs.exists(&a).unwrap());
    assert_eq!(fs.stamp(&a).unwrap(), None);
    assert_eq!(fs.len(&a).unwrap(), None);
    fs.write_atomic(&a, b"one").unwrap();
    assert!(fs.exists(&a).unwrap());
    assert_eq!(fs.len(&a).unwrap(), Some(3));
    // A folder is not a file.
    assert!(!fs.exists(&p("deep/er")).unwrap());
    assert_eq!(fs.read(&a).unwrap().unwrap(), b"one");
    fs.write_atomic(&a, b"two").unwrap();
    assert_eq!(fs.read(&a).unwrap().unwrap(), b"two");
    assert_eq!(fs.hash(&a).unwrap(), Some(h("two")));
    fs.write_atomic(&a, b"").unwrap();
    assert_eq!(fs.read(&a).unwrap().unwrap(), b"");
}

fn r_3_3_1_read_from_and_append(fs: &Arc<dyn Fs>) {
    // R-3.3.1, R-3.3.9
    let log = p(".allmend/local/history/log.jsonl");
    assert_eq!(fs.read_from(&log, 0).unwrap(), None);
    fs.append(&log, b"abc\n").unwrap();
    fs.append(&log, b"def\n").unwrap();
    assert_eq!(fs.read(&log).unwrap().unwrap(), b"abc\ndef\n");
    assert_eq!(fs.read_from(&log, 4).unwrap().unwrap(), b"def\n");
    assert_eq!(fs.read_from(&log, 100).unwrap().unwrap(), b"");
}

fn r_3_3_1_rename_never_replaces(fs: &Arc<dyn Fs>) {
    // R-3.3.1
    fs.write_atomic(&p("a.md"), b"a").unwrap();
    fs.write_atomic(&p("b.md"), b"b").unwrap();
    assert_eq!(
        fs.rename(&p("a.md"), &p("b.md")).unwrap_err(),
        FsError::AlreadyExists(p("b.md"))
    );
    assert_eq!(
        fs.rename(&p("x.md"), &p("y.md")).unwrap_err(),
        FsError::NotFound(p("x.md"))
    );
    fs.rename(&p("a.md"), &p("sub/c.md")).unwrap();
    assert_eq!(fs.read(&p("a.md")).unwrap(), None);
    assert_eq!(fs.read(&p("sub/c.md")).unwrap().unwrap(), b"a");
    assert_eq!(fs.read(&p("b.md")).unwrap().unwrap(), b"b");
}

fn r_3_3_1_remove(fs: &Arc<dyn Fs>) {
    // R-3.3.1
    fs.write_atomic(&p("a.md"), b"a").unwrap();
    fs.remove(&p("a.md")).unwrap();
    assert_eq!(fs.read(&p("a.md")).unwrap(), None);
    assert_eq!(
        fs.remove(&p("a.md")).unwrap_err(),
        FsError::NotFound(p("a.md"))
    );
}

fn r_3_3_1_list_skips_local_and_temp(fs: &Arc<dyn Fs>) {
    // R-3.3.1
    assert_eq!(fs.list().unwrap().files, Vec::new());
    for path in [
        "z.md",
        "a/b.md",
        "a/a.md",
        ".allmend/config.toml",
        ".allmend/local/index.cache",
        "a/.allmend-tmp-1-1",
        "Ä.md",
    ] {
        fs.write_atomic(&p(path), b"x").unwrap();
    }
    let listing = fs.list().unwrap();
    let files: Vec<&str> = listing
        .files
        .iter()
        .map(vault_core::paths::VaultPath::as_str)
        .collect();
    assert_eq!(
        files,
        [".allmend/config.toml", "a/a.md", "a/b.md", "z.md", "Ä.md"]
    );
    assert_eq!(listing.skipped, Vec::new());
}

fn r_3_3_1_file_and_folder_clash(fs: &Arc<dyn Fs>) {
    // R-3.3.1: a clash is reported as the same kind on every storage and OS, so sync can skip
    // the path (R-3.4.22) instead of failing every round.
    use std::io::ErrorKind::{IsADirectory, NotADirectory};
    let kind = |r: Result<(), FsError>| match r {
        Err(FsError::Io { kind, .. }) => Some(kind),
        _ => None,
    };
    fs.write_atomic(&p("a/b.md"), b"x").unwrap();
    assert_eq!(kind(fs.write_atomic(&p("a"), b"x")), Some(IsADirectory));
    assert_eq!(
        kind(fs.write_atomic(&p("a/b.md/c.md"), b"x")),
        Some(NotADirectory)
    );
    assert_eq!(kind(fs.read(&p("a")).map(drop)), Some(IsADirectory));
    assert_eq!(kind(fs.len(&p("a")).map(drop)), Some(IsADirectory));
    assert_eq!(
        kind(fs.len(&p("a/b.md/c.md")).map(drop)),
        Some(NotADirectory)
    );
    assert_eq!(kind(fs.append(&p("a"), b"x")), Some(IsADirectory));
    assert_eq!(
        kind(fs.swap(&p("a/b.md/c.md"), None, Some(b"x")).map(drop)),
        Some(NotADirectory)
    );
    assert_eq!(
        kind(fs.rename(&p("a/b.md"), &p("a/b.md/x"))),
        Some(NotADirectory)
    );
    let e = fs.read(&p("a")).unwrap_err();
    assert!(e.to_string().contains('a'));
}

fn empties(fs: &Arc<dyn Fs>) -> Vec<String> {
    fs.empty_folders()
        .unwrap()
        .iter()
        .map(|f| f.as_str().to_owned())
        .collect()
}

fn r_3_3_1_empty_folders_are_made_listed_and_removed(fs: &Arc<dyn Fs>) {
    // R-3.3.1, R-3.10.15: "New folder" makes a real, empty folder (product owner, 2026-11-27).
    use std::io::ErrorKind::{DirectoryNotEmpty, IsADirectory};
    assert_eq!(empties(fs), Vec::<String>::new());
    fs.create_folder(&p("a/b")).unwrap();
    fs.create_folder(&p("a/b")).unwrap(); // one that exists is kept
    fs.create_folder(&p(".allmend/local/x")).unwrap();
    // Both are empty at every depth; a listing of files has neither.
    assert_eq!(empties(fs), ["a", "a/b"]);
    assert_eq!(fs.list().unwrap().files, Vec::new());
    assert!(!fs.exists(&p("a/b")).unwrap());
    // A folder is not a file.
    assert!(matches!(
        fs.write_atomic(&p("a/b"), b"x"),
        Err(FsError::Io {
            kind: IsADirectory,
            ..
        })
    ));
    // Writing a file into it makes it, and its parent, hold one.
    fs.write_atomic(&p("a/n.md"), b"x").unwrap();
    assert_eq!(empties(fs), ["a/b"]);
    // A file stands where the folder would be, or above it.
    assert!(fs.create_folder(&p("a/n.md")).is_err());
    assert!(fs.create_folder(&p("a/n.md/c")).is_err());
    // Only an empty folder is removed, and only it.
    assert!(matches!(
        fs.remove_folder(&p("a")),
        Err(FsError::Io {
            kind: DirectoryNotEmpty,
            ..
        })
    ));
    fs.remove_folder(&p("a/b")).unwrap();
    assert_eq!(empties(fs), Vec::<String>::new());
    assert_eq!(
        fs.remove_folder(&p("a/b")).unwrap_err(),
        FsError::NotFound(p("a/b"))
    );
    assert_eq!(fs.read(&p("a/n.md")).unwrap().unwrap(), b"x");
    // A folder made where files are kept already is kept as it is.
    fs.create_folder(&p("a")).unwrap();
    assert_eq!(fs.read(&p("a/n.md")).unwrap().unwrap(), b"x");
}

fn r_3_3_1_a_folder_the_vault_empties_is_removed(fs: &Arc<dyn Fs>) {
    // R-3.3.1, R-3.3.5: a folder made empty stays until it is removed; one the vault empties
    // (its last file moved or deleted) goes, with every parent it leaves empty.
    fs.create_folder(&p("kept")).unwrap();
    fs.create_folder(&p("p/made")).unwrap();
    fs.write_atomic(&p("p/made/a.md"), b"a").unwrap();
    fs.write_atomic(&p("q/r/b.md"), b"b").unwrap();
    fs.write_atomic(&p("s/c.md"), b"c").unwrap();
    fs.write_atomic(&p("t/d.md"), b"d").unwrap();
    fs.create_folder(&p("t/e")).unwrap();
    fs.rename(&p("p/made/a.md"), &p("a.md")).unwrap();
    fs.remove(&p("q/r/b.md")).unwrap();
    let c = Some(h("c"));
    assert!(matches!(
        fs.swap(&p("s/c.md"), c.as_ref(), None).unwrap(),
        SwapOutcome::Swapped { .. }
    ));
    // `t` still holds its empty folder, so only the file goes.
    fs.remove(&p("t/d.md")).unwrap();
    assert_eq!(empties(fs), ["kept", "t", "t/e"]);
}

fn r_3_10_14_shown_empty_folders_leave_hidden_ones_out(fs: &Arc<dyn Fs>) {
    // R-3.10.14: the notes tree never shows a hidden folder, so the empty folders it reads are
    // the full list without them; a hidden folder still decides whether its parent holds a file.
    fs.write_atomic(&p(".git/HEAD"), b"x").unwrap();
    fs.create_folder(&p(".git/refs/tags")).unwrap();
    fs.create_folder(&p(".empty")).unwrap();
    fs.create_folder(&p("w/.x/y")).unwrap();
    fs.write_atomic(&p("v/.obsidian/a.json"), b"{}").unwrap();
    fs.create_folder(&p("v/e")).unwrap();
    assert_eq!(
        empties(fs),
        [
            ".empty",
            ".git/refs",
            ".git/refs/tags",
            "v/e",
            "w",
            "w/.x",
            "w/.x/y"
        ]
    );
    let shown: Vec<String> = fs
        .shown_empty_folders()
        .unwrap()
        .iter()
        .map(|f| f.as_str().to_owned())
        .collect();
    assert_eq!(shown, ["v/e", "w"]);
}

fn r_3_3_7_swap_compares_then_replaces(fs: &Arc<dyn Fs>) {
    // R-3.3.5, R-3.3.7
    let a = p("n/a.md");
    // Create when absent.
    assert_eq!(
        fs.swap(&a, None, Some(b"one")).unwrap(),
        SwapOutcome::Swapped { replaced: None }
    );
    // Create when present: mismatch with the current content.
    assert_eq!(
        fs.swap(&a, None, Some(b"x")).unwrap(),
        SwapOutcome::Mismatch {
            current: Some(b"one".to_vec()),
            superseded: Vec::new()
        }
    );
    // Replace with the right hash.
    assert_eq!(
        fs.swap(&a, Some(&h("one")), Some(b"two")).unwrap(),
        SwapOutcome::Swapped {
            replaced: Some(b"one".to_vec())
        }
    );
    // Replace with a stale hash.
    assert_eq!(
        fs.swap(&a, Some(&h("one")), Some(b"x")).unwrap(),
        SwapOutcome::Mismatch {
            current: Some(b"two".to_vec()),
            superseded: Vec::new()
        }
    );
    // Remove with a stale hash, then the right one.
    assert!(matches!(
        fs.swap(&a, Some(&h("one")), None).unwrap(),
        SwapOutcome::Mismatch { .. }
    ));
    assert_eq!(
        fs.swap(&a, Some(&h("two")), None).unwrap(),
        SwapOutcome::Swapped {
            replaced: Some(b"two".to_vec())
        }
    );
    assert_eq!(fs.read(&a).unwrap(), None);
    // Remove when already absent and expected absent: nothing to do.
    assert_eq!(
        fs.swap(&a, None, None).unwrap(),
        SwapOutcome::Swapped { replaced: None }
    );
    // Expecting content of a missing file.
    assert_eq!(
        fs.swap(&a, Some(&ContentHash::of(b"x")), Some(b"y"))
            .unwrap(),
        SwapOutcome::Mismatch {
            current: None,
            superseded: Vec::new()
        }
    );
    // Nothing left behind.
    let listing = fs.list().unwrap();
    assert!(listing.files.is_empty(), "{:?}", listing.files);
}

fn r_3_3_7_lock_serialises_threads(fs: &Arc<dyn Fs>) {
    // R-3.3.7: a read-modify-write under the lock never loses an increment.
    let counter = p("counter.txt");
    fs.write_atomic(&counter, b"0").unwrap();
    let inside = Arc::new(AtomicUsize::new(0));
    std::thread::scope(|scope| {
        for _ in 0..8 {
            let fs = Arc::clone(fs);
            let counter = counter.clone();
            let inside = Arc::clone(&inside);
            scope.spawn(move || {
                for _ in 0..10 {
                    fs.with_lock(&mut || {
                        assert_eq!(
                            inside.fetch_add(1, Ordering::SeqCst),
                            0,
                            "two holders at once"
                        );
                        let n: u32 = String::from_utf8(fs.read(&counter)?.unwrap())
                            .unwrap()
                            .parse()
                            .unwrap();
                        fs.write_atomic(&counter, (n + 1).to_string().as_bytes())?;
                        inside.fetch_sub(1, Ordering::SeqCst);
                        Ok(())
                    })
                    .unwrap();
                }
            });
        }
    });
    assert_eq!(fs.read(&counter).unwrap().unwrap(), b"80");
    // An error inside the lock is returned and the lock released.
    let err = fs
        .with_lock(&mut || Err(FsError::NotFound(p("x.md"))))
        .unwrap_err();
    assert_eq!(err, FsError::NotFound(p("x.md")));
    fs.with_lock(&mut || Ok(())).unwrap();
}
