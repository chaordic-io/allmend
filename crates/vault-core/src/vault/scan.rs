// SPDX-License-Identifier: AGPL-3.0-or-later
//! The metadata scan (R-3.6.87): which files changed since the last scan, by size and
//! modification time, for an app on a mount that reports no change events (a container on
//! Docker Desktop, WSL 2's Windows drives, a network drive). Reads no file's content; the
//! caller checks what it names as the watcher does ([`super::Vault::observe`]).

use std::collections::HashMap;
use std::path::Path;
use std::time::SystemTime;

use crate::paths::VaultPath;

use super::is_watch_ignored;

/// What a file looked like at the last scan.
type Seen = (Option<SystemTime>, u64);

/// The files of a vault folder as the last scan saw them. The first scan only takes stock.
#[derive(Debug, Default, Clone)]
pub struct Scan {
    seen: HashMap<VaultPath, Seen>,
    primed: bool,
}

impl Scan {
    /// A scan that has not looked yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The files under `root` that were added, removed, or changed size or modification time
    /// since the last scan, in path order; none on the first scan. Skips what the watcher
    /// skips ([`is_watch_ignored`]: `.allmend/local/`, hidden folders, temporary files),
    /// symbolic links, and names that are no vault path. A folder that can't be read is
    /// skipped this time; its files count as removed only once it is gone.
    pub fn changes(&mut self, root: &Path) -> Vec<VaultPath> {
        let mut now: HashMap<VaultPath, Seen> = HashMap::with_capacity(self.seen.len());
        let mut unreadable: Vec<String> = Vec::new();
        walk(root, "", &mut now, &mut unreadable);
        let mut out: Vec<VaultPath> = Vec::new();
        if self.primed {
            for (path, seen) in &now {
                if self.seen.get(path) != Some(seen) {
                    out.push(path.clone());
                }
            }
            for (path, seen) in &self.seen {
                if now.contains_key(path) {
                    continue;
                }
                if unreadable
                    .iter()
                    .any(|f| path.as_str().starts_with(f.as_str()))
                {
                    // Not read this time: kept as it was.
                    now.insert(path.clone(), *seen);
                } else {
                    out.push(path.clone());
                }
            }
        }
        out.sort();
        self.seen = now;
        self.primed = true;
        out
    }
}

fn walk(
    dir: &Path,
    prefix: &str,
    out: &mut HashMap<VaultPath, Seen>,
    unreadable: &mut Vec<String>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        unreadable.push(prefix.to_owned());
        return;
    };
    for entry in entries.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let rel = format!("{prefix}{name}");
        if is_watch_ignored(&rel) {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            walk(&entry.path(), &format!("{rel}/"), out, unreadable);
        } else if kind.is_file() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if let Ok(path) = VaultPath::new(&rel)
                && path.as_str() == rel
            {
                out.insert(path, (meta.modified().ok(), meta.len()));
            }
        }
        // Symbolic links are never followed (R-3.3.1).
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    fn names(paths: &[VaultPath]) -> Vec<&str> {
        paths.iter().map(VaultPath::as_str).collect()
    }

    #[test]
    fn r_3_6_87_names_added_changed_and_removed_files_once() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("A.md"), "a").unwrap();
        std::fs::create_dir_all(root.join("Sub")).unwrap();
        std::fs::write(root.join("Sub/B.md"), "b").unwrap();
        let mut scan = Scan::new();
        assert!(scan.changes(root).is_empty(), "the first scan takes stock");
        assert!(scan.changes(root).is_empty(), "nothing changed");
        std::fs::write(root.join("A.md"), "a, longer").unwrap();
        std::fs::write(root.join("Sub/C.md"), "c").unwrap();
        std::fs::remove_file(root.join("Sub/B.md")).unwrap();
        assert_eq!(names(&scan.changes(root)), ["A.md", "Sub/B.md", "Sub/C.md"]);
        assert!(scan.changes(root).is_empty(), "each once");
    }

    #[test]
    fn r_3_6_87_skips_what_the_watcher_skips() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut scan = Scan::new();
        scan.changes(root);
        for path in [
            ".allmend/local/history/log.jsonl",
            ".git/HEAD",
            "Notes/.hidden/x.md",
            ".allmend-tmp-probe-ABC",
            "draft.md~",
        ] {
            let abs = root.join(path);
            std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
            std::fs::write(abs, "x").unwrap();
        }
        std::fs::write(root.join(".allmend/config.toml"), "x").unwrap();
        assert_eq!(names(&scan.changes(root)), [".allmend/config.toml"]);
    }

    #[cfg(unix)]
    #[test]
    fn r_3_6_87_a_folder_that_cannot_be_read_is_not_reported_removed() {
        use std::os::unix::fs::PermissionsExt as _;
        if rustix::process::geteuid().is_root() {
            return; // root reads anything: no folder is unreadable
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for path in ["Sub/B.md", "Sub2/D.md"] {
            std::fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
            std::fs::write(root.join(path), "x").unwrap();
        }
        let mut scan = Scan::new();
        scan.changes(root);
        let mode =
            |m| std::fs::set_permissions(root.join("Sub"), std::fs::Permissions::from_mode(m));
        mode(0o000).unwrap();
        // A sibling whose name starts the same is no part of the unreadable folder.
        std::fs::remove_file(root.join("Sub2/D.md")).unwrap();
        let unreadable = scan.changes(root);
        mode(0o755).unwrap();
        assert_eq!(names(&unreadable), ["Sub2/D.md"], "Sub's files kept");
        assert!(
            scan.changes(root).is_empty(),
            "readable again: nothing changed"
        );
        std::fs::remove_dir_all(root.join("Sub")).unwrap();
        assert_eq!(names(&scan.changes(root)), ["Sub/B.md"], "gone: removed");
    }
}

/// The scan's cost (R-3.6.87): `cargo test --release -p vault-core --lib
/// scan_of_many_notes -- --ignored --nocapture`. Notes in folders of 100, as a large vault has.
#[cfg(test)]
#[test]
#[ignore = "a measurement, not a check"]
#[allow(clippy::unwrap_used)] // a measurement: a panic is the report
fn scan_of_many_notes() {
    for count in [10_000_usize, 100_000] {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..count {
            let folder = dir.path().join(format!("f{}", i / 100));
            if i % 100 == 0 {
                std::fs::create_dir_all(&folder).unwrap();
            }
            std::fs::write(
                folder.join(format!("Note {i}.md")),
                "# Note\n- [ ] A task\n",
            )
            .unwrap();
        }
        let mut scan = Scan::new();
        scan.changes(dir.path());
        let mut times = Vec::new();
        for _ in 0..5 {
            let start = std::time::Instant::now();
            assert!(scan.changes(dir.path()).is_empty(), "unchanged");
            times.push(start.elapsed());
        }
        times.sort();
        println!(
            "{count} notes: median {:?}, fastest {:?}, slowest {:?}",
            times[2], times[0], times[4]
        );
    }
}
