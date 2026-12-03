#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::vault::{LOCAL_DIR, MemoryFs, NativeFs};

fn vault() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(LOCAL_DIR)).unwrap();
    dir
}

fn at(s: &str) -> Timestamp {
    s.parse().unwrap()
}

fn read(time: &str, kind: ReadKind, target: &str, task: Option<&str>) -> Read {
    let note = matches!(kind, ReadKind::Note | ReadKind::Backlinks);
    Read {
        time: at(time),
        actor: "agent:claude".into(),
        instance: Some("one".into()),
        kind,
        path: note.then(|| target.to_owned()),
        id: (!note).then(|| target.to_owned()),
        task: task.map(str::to_owned),
    }
}

#[test]
fn r_3_3_97_reads_go_to_their_utc_days_file_as_paths_and_ids() {
    let dir = vault();
    let fs = NativeFs::new(dir.path());
    let a = read(
        "2026-11-30T23:59:00Z",
        ReadKind::Note,
        "Venues.md",
        Some("t-aaaa"),
    );
    let b = read(
        "2026-12-01T00:01:00Z",
        ReadKind::Context,
        "t-aaaa",
        Some("t-aaaa"),
    );
    record(&fs, &a).unwrap();
    record(&fs, &b).unwrap();
    let days: Vec<String> = day_files(&fs).into_iter().map(|(d, _)| d).collect();
    assert_eq!(days, ["2026-11-30", "2026-12-01"]);
    let text =
        std::fs::read_to_string(dir.path().join(".allmend/local/reads/2026-11-30.jsonl")).unwrap();
    assert_eq!(
        text,
        "{\"time\":\"2026-11-30T23:59:00Z\",\"actor\":\"agent:claude\",\"instance\":\"one\",\"kind\":\"note\",\"path\":\"Venues.md\",\"task\":\"t-aaaa\"}\n"
    );
    assert_eq!(recent(&fs, at("2026-12-01T12:00:00Z")), [a, b]);
}

#[test]
fn r_3_3_97_off_records_nothing_and_on_again_records() {
    let dir = vault();
    let fs = NativeFs::new(dir.path());
    assert!(enabled(&fs), "on by default (product owner, 2026-11-30)");
    set_enabled(&fs, false).unwrap();
    assert!(!enabled(&fs));
    assert!(dir.path().join(".allmend/local/reads/off").exists());
    record(
        &fs,
        &read("2026-11-30T10:00:00Z", ReadKind::Task, "t-aaaa", None),
    )
    .unwrap();
    assert_eq!(day_files(&fs), []);
    set_enabled(&fs, true).unwrap();
    // Turning it on twice is fine.
    set_enabled(&fs, true).unwrap();
    record(
        &fs,
        &read("2026-11-30T10:00:00Z", ReadKind::Task, "t-aaaa", None),
    )
    .unwrap();
    assert_eq!(recent(&fs, at("2026-11-30T11:00:00Z")).len(), 1);
}

#[test]
fn r_3_3_97_a_damaged_line_is_skipped_not_an_error() {
    let fs = MemoryFs::new();
    let path = day_path("2026-11-30").unwrap();
    let good = read("2026-11-30T10:00:00Z", ReadKind::Backlinks, "Plan.md", None);
    fs.append(&path, b"{not json\n\xff\xfe\n").unwrap();
    record(&fs, &good).unwrap();
    fs.append(&path, b"{\"time\":\"2026-11-30T10:05:00Z\"")
        .unwrap();
    assert_eq!(recent(&fs, at("2026-11-30T12:00:00Z")), [good]);
}

#[test]
fn r_3_3_97_only_the_last_30_days_are_read_and_older_files_are_pruned() {
    let dir = vault();
    let fs = NativeFs::new(dir.path());
    for day in ["2026-10-31", "2026-11-01", "2026-11-30"] {
        record(
            &fs,
            &read(
                &format!("{day}T10:00:00Z"),
                ReadKind::Note,
                &format!("{day}.md"),
                None,
            ),
        )
        .unwrap();
    }
    let now = at("2026-11-30T12:00:00Z");
    // 2026-11-01 is the 30th day back, counting today.
    let paths: Vec<String> = recent(&fs, now)
        .into_iter()
        .filter_map(|r| r.path)
        .collect();
    assert_eq!(paths, ["2026-11-01.md", "2026-11-30.md"]);
    assert_eq!(prune(&fs, now).unwrap(), 1);
    let days: Vec<String> = day_files(&fs).into_iter().map(|(d, _)| d).collect();
    assert_eq!(days, ["2026-11-01", "2026-11-30"]);
}

#[test]
fn r_3_10_36_forget_removes_every_day_and_counts_the_reads() {
    let dir = vault();
    let fs = NativeFs::new(dir.path());
    for t in [
        "2026-11-29T10:00:00Z",
        "2026-11-30T10:00:00Z",
        "2026-11-30T11:00:00Z",
    ] {
        record(&fs, &read(t, ReadKind::Task, "t-aaaa", None)).unwrap();
    }
    // Not a day file: left alone.
    std::fs::write(dir.path().join(".allmend/local/reads/notes.txt"), "x").unwrap();
    assert_eq!(forget(&fs).unwrap(), 3);
    assert_eq!(day_files(&fs), []);
    assert!(dir.path().join(".allmend/local/reads/notes.txt").exists());
    assert_eq!(forget(&fs).unwrap(), 0);
}

#[test]
fn r_3_3_97_storage_without_a_local_folder_lists_no_day_files() {
    // The web keeps no reads (it runs no `allmend mcp`); listing there is empty, never an error.
    let fs = MemoryFs::new();
    record(
        &fs,
        &read("2026-11-30T10:00:00Z", ReadKind::Task, "t-aaaa", None),
    )
    .unwrap();
    assert_eq!(day_files(&fs), []);
    assert_eq!(recent(&fs, at("2026-11-30T12:00:00Z")).len(), 1);
}

/// A local folder whose remove of `stuck` fails (as a file another program holds open on
/// Windows) and whose read of `unreadable` fails.
struct Busy {
    inner: NativeFs,
    stuck: Option<VaultPath>,
    unreadable: Option<VaultPath>,
}

impl Fs for Busy {
    fn read(&self, path: &VaultPath) -> Result<Option<Vec<u8>>, FsError> {
        if self.unreadable.as_ref() == Some(path) {
            return Err(FsError::io("read", path, &std::io::Error::other("busy")));
        }
        self.inner.read(path)
    }
    fn write_atomic(&self, path: &VaultPath, data: &[u8]) -> Result<(), FsError> {
        self.inner.write_atomic(path, data)
    }
    fn append(&self, path: &VaultPath, data: &[u8]) -> Result<(), FsError> {
        self.inner.append(path, data)
    }
    fn rename(&self, from: &VaultPath, to: &VaultPath) -> Result<(), FsError> {
        self.inner.rename(from, to)
    }
    fn remove(&self, path: &VaultPath) -> Result<(), FsError> {
        if self.stuck.as_ref() == Some(path) {
            return Err(FsError::io(
                "remove",
                path,
                &std::io::Error::other("in use"),
            ));
        }
        self.inner.remove(path)
    }
    fn local_dir(&self) -> Option<std::path::PathBuf> {
        self.inner.local_dir()
    }
    fn list(&self) -> Result<crate::vault::Listing, FsError> {
        self.inner.list()
    }
    fn swap(
        &self,
        path: &VaultPath,
        expected: Option<&crate::vault::ContentHash>,
        new: Option<&[u8]>,
    ) -> Result<crate::vault::SwapOutcome, FsError> {
        self.inner.swap(path, expected, new)
    }
    fn with_lock(&self, f: &mut dyn FnMut() -> Result<(), FsError>) -> Result<(), FsError> {
        self.inner.with_lock(f)
    }
}

/// A vault folder with one read on each of `days`, as a [`Busy`] storage.
fn stuck_on(
    days: &[&str],
    stuck: Option<&str>,
    unreadable: Option<&str>,
) -> (tempfile::TempDir, Busy) {
    let dir = vault();
    let day_file = |d: &str| day_path(d).unwrap();
    let fs = Busy {
        inner: NativeFs::new(dir.path()),
        stuck: stuck.map(day_file),
        unreadable: unreadable.map(day_file),
    };
    for day in days {
        let r = read(&format!("{day}T10:00:00Z"), ReadKind::Task, "t-aaaa", None);
        record(&fs, &r).unwrap();
    }
    (dir, fs)
}

fn days_left(fs: &Busy) -> Vec<String> {
    day_files(fs).into_iter().map(|(d, _)| d).collect()
}

#[test]
fn r_3_3_97_a_day_file_that_cannot_be_removed_keeps_no_other_from_being_pruned() {
    // R-3.3.97: one that can't be removed is removed at a later open; the others go now.
    let (_dir, fs) = stuck_on(
        &["2026-09-01", "2026-09-02", "2026-09-03", "2026-11-30"],
        Some("2026-09-01"),
        None,
    );
    assert!(prune(&fs, at("2026-11-30T12:00:00Z")).is_err());
    assert_eq!(days_left(&fs), ["2026-09-01", "2026-11-30"]);
}

#[test]
fn r_3_6_90_forget_removes_a_day_file_it_cannot_read_and_every_other() {
    let (_dir, fs) = stuck_on(
        &["2026-11-28", "2026-11-29", "2026-11-30"],
        None,
        Some("2026-11-28"),
    );
    assert_eq!(forget(&fs).unwrap(), 2);
    assert_eq!(days_left(&fs), Vec::<String>::new());
    // One that can't be removed is reported, after the others are gone.
    let (_dir, fs) = stuck_on(
        &["2026-11-28", "2026-11-29", "2026-11-30"],
        Some("2026-11-28"),
        None,
    );
    assert!(forget(&fs).is_err());
    assert_eq!(days_left(&fs), ["2026-11-28"]);
}
