// SPDX-License-Identifier: AGPL-3.0-or-later
//! git with Allmend's merge (R-3.3.119, R-3.3.120), against real repositories: two clones edit
//! the same note, `git pull` runs `allmend merge-driver`, and nothing is dropped.

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use std::path::{Path, PathBuf};
use std::process::Command;

use proptest::prelude::*;

const BIN: &str = env!("CARGO_BIN_EXE_allmend");

struct Run {
    code: i32,
    out: String,
    err: String,
}

fn run(cmd: &mut Command) -> Run {
    let o = cmd.output().unwrap();
    Run {
        code: o.status.code().unwrap_or(-1),
        out: String::from_utf8_lossy(&o.stdout).into_owned(),
        err: String::from_utf8_lossy(&o.stderr).into_owned(),
    }
}

/// A home of its own for git and allmend, so neither the person's git config nor their
/// device is read.
fn home() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn git(home: &Path, cwd: &Path, args: &[&str]) -> Run {
    run(test_support::git_command(home, cwd).args(args))
}

fn git_ok(home: &Path, cwd: &Path, args: &[&str]) -> String {
    let r = git(home, cwd, args);
    assert_eq!(r.code, 0, "git {args:?}: {}{}", r.out, r.err);
    r.out
}

fn allmend(home: &Path, cwd: &Path, args: &[&str]) -> Run {
    let r = run(Command::new(BIN)
        .current_dir(cwd)
        .env("HOME", home)
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("ALLMEND_LOG", "error")
        .env("TZ", "UTC")
        .args(args));
    let errors = test_support::error_log_lines(&r.err);
    assert!(errors.is_empty(), "{args:?} logged errors: {errors:?}");
    r
}

/// A bare repository and a first clone holding a vault set up with `--git`, pushed.
/// `base`, `ours` and `theirs` written into `dir` as git hands them to the driver, which is then
/// run on them for the note `n.md`.
fn drive(home: &Path, dir: &Path, sides: [&[u8]; 3]) -> (Run, PathBuf) {
    let paths = ["o", "a", "b"].map(|n| dir.join(n));
    for (path, bytes) in paths.iter().zip(sides) {
        std::fs::write(path, bytes).unwrap();
    }
    let [o, a, b] = paths.map(|p| p.to_str().unwrap().to_owned());
    let r = allmend(home, dir, &["merge-driver", &o, &a, &b, "n.md"]);
    (r, dir.join("a"))
}

fn origin_and_first(home: &Path, base: &Path) -> (PathBuf, PathBuf) {
    let origin = base.join("origin.git");
    git_ok(
        home,
        base,
        &["init", "--bare", "-b", "main", origin.to_str().unwrap()],
    );
    let a = base.join("a");
    git_ok(
        home,
        base,
        &["clone", origin.to_str().unwrap(), a.to_str().unwrap()],
    );
    let r = allmend(home, &a, &["init", a.to_str().unwrap(), "--git"]);
    assert_eq!(r.code, 0, "{}{}", r.out, r.err);
    assert!(r.out.contains("Wrote to .gitattributes"), "{}", r.out);
    // Each clone sets its own driver up, which git never copies (R-3.3.120).
    assert!(
        r.out
            .contains("Run `allmend init --git` on every clone: git keeps the driver per clone."),
        "{}",
        r.out
    );
    std::fs::write(
        a.join("Note.md"),
        "# Note\n\nIntro\n- [ ] Call Bob @id(t-bob1) @due(2026-12-04)\nMiddle\nEnd\n",
    )
    .unwrap();
    git_ok(home, &a, &["add", "-A"]);
    git_ok(home, &a, &["commit", "-qm", "first"]);
    git_ok(home, &a, &["push", "-q", "origin", "main"]);
    (origin, a)
}

#[test]
fn r_3_3_120_init_git_writes_attributes_and_the_clones_own_driver() {
    let home = home();
    let base = tempfile::tempdir().unwrap();
    let (_, a) = origin_and_first(home.path(), base.path());
    let attributes = std::fs::read_to_string(a.join(".gitattributes")).unwrap();
    assert!(
        attributes.lines().any(|l| l == "*.md merge=allmend"),
        "{attributes}"
    );
    let config = std::fs::read_to_string(a.join(".git").join("config")).unwrap();
    assert!(config.contains("[merge \"allmend\"]"), "{config}");
    assert!(config.contains("merge-driver %O %A %B %P"), "{config}");
    assert_eq!(
        git_ok(home.path(), &a, &["config", "merge.allmend.driver"]).trim(),
        format!("'{BIN}' merge-driver %O %A %B %P")
    );
    // This computer's state stays out of git (R-3.3.117).
    let tracked = git_ok(home.path(), &a, &["ls-files"]);
    assert!(
        tracked.lines().all(|l| !l.starts_with(".allmend/local")),
        "{tracked}"
    );
    assert!(
        tracked.lines().any(|l| l == ".allmend/.gitignore"),
        "{tracked}"
    );
    // Again: nothing more to write.
    let r = allmend(home.path(), &a, &["init", "--git"]);
    assert_eq!(r.code, 0, "{}", r.err);
    assert!(r.out.contains("already merges"), "{}", r.out);
    assert_eq!(
        std::fs::read_to_string(a.join(".gitattributes")).unwrap(),
        attributes
    );
}

/// A new repository `r` in `base` with a vault, set up without `--git`, in its folder
/// `folder` (`""` for its top): the repository and the vault.
fn repository_with_vault(home: &Path, base: &Path, folder: &str) -> (PathBuf, PathBuf) {
    let repo = base.join("r");
    git_ok(home, base, &["init", "-q", repo.to_str().unwrap()]);
    let vault = if folder.is_empty() {
        repo.clone()
    } else {
        repo.join(folder)
    };
    let r = allmend(home, base, &["init", vault.to_str().unwrap()]);
    assert_eq!(r.code, 0, "{}", r.err);
    (repo, vault)
}

/// What a `--dry-run` prints as text says what would go where, the config's section indented
/// under its file, and no reminder for other clones, as nothing was written.
fn assert_dry_run_text(out: &str) {
    assert!(
        out.contains("Would write to .gitattributes in the vault:\n  *.md merge=allmend\n"),
        "{out}"
    );
    assert!(out.contains("\n  [merge \"allmend\"]\n"), "{out}");
    assert!(!out.contains("every clone"), "{out}");
}

/// `allmend <args> --json` run in `cwd`, which succeeds: its JSON.
fn json_of(home: &Path, cwd: &Path, args: &[&str]) -> serde_json::Value {
    let r = allmend(home, cwd, &[args, &["--json"]].concat());
    assert_eq!(r.code, 0, "{}", r.err);
    serde_json::from_str(&r.out).unwrap()
}

#[test]
fn r_3_3_120_dry_run_shows_and_writes_nothing() {
    let home = home();
    let base = tempfile::tempdir().unwrap();
    let (repo, vault) = repository_with_vault(home.path(), base.path(), "notes");
    std::fs::write(vault.join(".gitattributes"), "*.png binary").unwrap();
    let config_before = std::fs::read_to_string(repo.join(".git/config")).unwrap();
    // As text: what would go where, the config's section indented under its file, and no
    // reminder for other clones, as nothing was written.
    let r = allmend(home.path(), &vault, &["init", "--git", "--dry-run"]);
    assert_eq!(r.code, 0, "{}", r.err);
    assert_dry_run_text(&r.out);
    let v = json_of(home.path(), &vault, &["init", "--git", "--dry-run"]);
    assert_eq!(v["written"], false);
    assert_eq!(v["attributes_needed"], true);
    assert_eq!(v["config_needed"], true);
    assert_eq!(
        std::fs::read_to_string(vault.join(".gitattributes")).unwrap(),
        "*.png binary"
    );
    assert_eq!(
        std::fs::read_to_string(repo.join(".git/config")).unwrap(),
        config_before
    );
    // Written: appended to the person's `.gitattributes`, their line kept.
    let r = allmend(home.path(), &vault, &["init", "--git"]);
    assert_eq!(r.code, 0, "{}", r.err);
    assert_eq!(
        std::fs::read_to_string(vault.join(".gitattributes")).unwrap(),
        "*.png binary\n*.md merge=allmend\n"
    );
    // Outside a repository, it says so.
    let plain = tempfile::tempdir().unwrap();
    let r = allmend(
        home.path(),
        plain.path(),
        &["init", plain.path().to_str().unwrap(), "--git"],
    );
    assert_eq!(r.code, 1);
    assert!(r.err.contains("no git repository"), "{}", r.err);
    // A command that fails writes nothing: no vault was made.
    assert!(!plain.path().join(".allmend").exists());
    assert_eq!(std::fs::read_dir(plain.path()).unwrap().count(), 0);
    // Nor the folder it was given, when that did not exist yet.
    let missing = plain.path().join("missing");
    let r = allmend(
        home.path(),
        plain.path(),
        &["init", missing.join("vault").to_str().unwrap(), "--git"],
    );
    assert_eq!(r.code, 1);
    assert!(r.err.contains("no git repository"), "{}", r.err);
    assert!(!missing.exists());
    // A relative path is taken against the current folder.
    let r = allmend(
        home.path(),
        plain.path(),
        &["init", "missing/vault", "--git"],
    );
    assert_eq!(r.code, 1);
    assert!(r.err.contains("no git repository"), "{}", r.err);
    assert!(!missing.exists());
    // Inside a repository, a folder that does not exist yet is made, with its parents.
    let nested = repo.join("new/notes");
    let r = allmend(home.path(), &repo, &["init", "new/notes", "--git"]);
    assert_eq!(r.code, 0, "{}", r.err);
    assert!(nested.join(".allmend").exists());
    assert!(
        std::fs::read_to_string(nested.join(".gitattributes"))
            .unwrap()
            .lines()
            .any(|l| l == "*.md merge=allmend")
    );
}

#[test]
fn r_3_3_119_git_pull_merges_notes_with_allmend_and_drops_nothing() {
    let home = home();
    let base = tempfile::tempdir().unwrap();
    let (origin, a) = origin_and_first(home.path(), base.path());
    let b = base.path().join("b");
    git_ok(
        home.path(),
        base.path(),
        &["clone", "-q", origin.to_str().unwrap(), b.to_str().unwrap()],
    );
    let r = allmend(home.path(), &b, &["init", "--git"]);
    assert_eq!(r.code, 0, "{}", r.err);
    // The clone has the `.gitattributes` it pulled: only its own config is written.
    assert!(!r.out.contains(".gitattributes"), "{}", r.out);
    assert!(r.out.contains("Wrote to "), "{}", r.out);
    assert!(r.out.contains("\n  [merge \"allmend\"]\n"), "{}", r.out);
    // A: a new due date and a changed line. B: the task done and the same line changed.
    std::fs::write(
        a.join("Note.md"),
        "# Note\n\nIntro\n- [ ] Call Bob @id(t-bob1) @due(2026-12-05)\nMiddle from A\nEnd\nAdded by A\n",
    )
    .unwrap();
    git_ok(home.path(), &a, &["commit", "-qam", "a"]);
    git_ok(home.path(), &a, &["push", "-q", "origin", "main"]);
    std::fs::write(
        b.join("Note.md"),
        "# Note\n\nIntro by B\n- [x] Call Bob @id(t-bob1) @due(2026-12-04) @done(2026-12-03)\nMiddle from B\nEnd\n",
    )
    .unwrap();
    git_ok(home.path(), &b, &["commit", "-qam", "b"]);
    let pull = git(home.path(), &b, &["pull", "--no-rebase", "--no-edit", "-q"]);
    assert_eq!(pull.code, 0, "git pull stopped: {}{}", pull.out, pull.err);
    let merged = std::fs::read_to_string(b.join("Note.md")).unwrap();
    assert!(!merged.contains("<<<<<<<"), "{merged}");
    // The task merged field by field: done from B, the new date from A.
    assert!(
        merged.contains("- [x] Call Bob @id(t-bob1) @due(2026-12-05) @done(2026-12-03)"),
        "{merged}"
    );
    // One side's edits alone are taken; the clash keeps both, the other in a callout.
    for line in [
        "Intro by B",
        "Added by A",
        "Middle from B",
        "> Middle from A",
    ] {
        assert!(merged.contains(line), "{line} missing:\n{merged}");
    }
    assert!(
        merged.contains("> [!conflict] Remote version — git: the other side"),
        "{merged}"
    );
    // The merge committed as git's own would.
    let log = git_ok(home.path(), &b, &["log", "--oneline", "-1"]);
    assert!(log.contains("Merge"), "{log}");
}

#[test]
fn r_3_3_119_a_version_that_is_not_text_is_left_to_git() {
    let dir = tempfile::tempdir().unwrap();
    let home = home();
    let (r, ours) = drive(
        home.path(),
        dir.path(),
        [b"x\n", &[0xff, 0xfe, b'\n'], b"y\n"],
    );
    assert_eq!(r.code, 1);
    assert_eq!(std::fs::read(&ours).unwrap(), [0xff, 0xfe, b'\n']);
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

    /// R-3.3.119, R-3.4.14: the driver never drops a line of either side.
    #[test]
    fn r_3_3_119_the_driver_never_drops_a_line(
        base in prop::collection::vec("[a-d ]{1,5}", 0..6),
        ours in prop::collection::vec("[a-d ]{1,5}", 0..6),
        theirs in prop::collection::vec("[a-d ]{1,5}", 0..6),
    ) {
        let join = |v: &[String]| v.iter().flat_map(|l| [l.as_str(), "\n"]).collect::<String>();
        let dir = tempfile::tempdir().unwrap();
        let home = home();
        let sides = [join(&base), join(&ours), join(&theirs)];
        let (r, a) = drive(home.path(), dir.path(), sides.each_ref().map(String::as_bytes));
        prop_assert_eq!(r.code, 0, "{}", r.err);
        let merged = std::fs::read_to_string(&a).unwrap();
        let added = ours.iter().chain(&theirs).filter(|l| !base.contains(l));
        for line in added {
            let l = line.trim();
            if l.is_empty() { continue; }
            prop_assert!(
                merged.lines().any(|m| m.trim() == l || m.trim_start_matches('>').trim() == l),
                "lost {:?}:\n{}", l, merged
            );
        }
    }
}

#[test]
fn r_3_3_119_a_side_that_cannot_be_read_is_left_to_git() {
    // git always hands over three files; one that is gone leaves `<ours>` as it is, exit 1.
    let dir = tempfile::tempdir().unwrap();
    let home = home();
    std::fs::write(dir.path().join("a"), b"ours\n").unwrap();
    std::fs::write(dir.path().join("b"), b"theirs\n").unwrap();
    let at = |n: &str| dir.path().join(n).to_str().unwrap().to_owned();
    let r = allmend(
        home.path(),
        dir.path(),
        &["merge-driver", &at("missing"), &at("a"), &at("b"), "n.md"],
    );
    assert_eq!(r.code, 1);
    assert!(r.err.contains("is not text on every side"), "{}", r.err);
    assert_eq!(std::fs::read(dir.path().join("a")).unwrap(), b"ours\n");
}

#[test]
fn r_3_3_53_init_git_exits_as_every_write_does() {
    // `init --git`'s errors take R-3.3.53's exit codes: a `.gitattributes` that cannot be read
    // is a vault that cannot be read (3), not a plain failure (1).
    let home = home();
    let base = tempfile::tempdir().unwrap();
    let (repo, _) = repository_with_vault(home.path(), base.path(), "");
    std::fs::create_dir(repo.join(".gitattributes")).unwrap();
    let r = allmend(home.path(), &repo, &["init", "--git"]);
    assert_eq!(r.code, 3, "{}{}", r.out, r.err);
}

#[test]
fn r_3_3_120_dry_run_on_a_new_folder_writes_nothing_at_all() {
    // Regression (review question 27): `init <new folder> --git --dry-run` made the vault and
    // dry-ran only git's part, though its help says it writes nothing.
    let home = home();
    let base = tempfile::tempdir().unwrap();
    let repo = base.path().join("r");
    git_ok(
        home.path(),
        base.path(),
        &["init", "-q", repo.to_str().unwrap()],
    );
    let config_before = std::fs::read_to_string(repo.join(".git/config")).unwrap();
    let listed = |dir: &Path| {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    };
    let repo_before = listed(&repo);
    // A folder that exists but is no vault, and one that does not exist yet.
    std::fs::create_dir(repo.join("notes")).unwrap();
    for (arg, folder) in [
        ("notes", repo.join("notes")),
        ("new/notes", repo.join("new/notes")),
    ] {
        let r = allmend(
            home.path(),
            &repo,
            &["init", arg, "--git", "--dry-run", "--name", "Work"],
        );
        assert_eq!(r.code, 0, "{}", r.err);
        assert!(
            r.out.starts_with("Would initialise vault Work at "),
            "{}",
            r.out
        );
        assert_dry_run_text(&r.out);
        let v = json_of(home.path(), &repo, &["init", arg, "--git", "--dry-run"]);
        assert_eq!(v["written"], false);
        assert_eq!(v["git"]["written"], false);
        assert_eq!(v["git"]["attributes_needed"], true);
        assert_eq!(v["git"]["config_needed"], true);
        assert_eq!(v["name"], "notes");
        // Nothing was made: not the vault, not the folder, not git's config.
        if arg == "notes" {
            assert_eq!(listed(&folder), Vec::<String>::new());
        } else {
            assert!(!repo.join("new").exists());
        }
    }
    // Regression: the dry run said it would write the line into a `.gitattributes` that
    // already had it, which `init --git` then leaves alone ("written only when missing").
    let attributes = repo.join("notes/.gitattributes");
    let kept = "*.pdf binary\n*.md merge=allmend\n";
    std::fs::write(&attributes, kept).unwrap();
    let r = allmend(home.path(), &repo, &["init", "notes", "--git", "--dry-run"]);
    assert_eq!(r.code, 0, "{}", r.err);
    assert!(!r.out.contains(".gitattributes"), "{}", r.out);
    let v = json_of(home.path(), &repo, &["init", "notes", "--git", "--dry-run"]);
    assert_eq!(v["git"]["attributes_needed"], false);
    assert_eq!(v["git"]["config_needed"], true);
    assert_eq!(std::fs::read_to_string(&attributes).unwrap(), kept);
    std::fs::remove_file(&attributes).unwrap();
    std::fs::remove_dir(repo.join("notes")).unwrap();
    assert_eq!(listed(&repo), repo_before);
    assert_eq!(
        std::fs::read_to_string(repo.join(".git/config")).unwrap(),
        config_before
    );
}

#[test]
fn r_3_3_120_init_git_repairs_a_driver_of_an_allmend_that_moved() {
    // Regression (review questions 26, 28): after allmend moved, `init --git` said git already
    // merged with allmend while the config's driver named the old path.
    let home = home();
    let base = tempfile::tempdir().unwrap();
    let (repo, vault) = repository_with_vault(home.path(), base.path(), "");
    let r = allmend(home.path(), &vault, &["init", "--git"]);
    assert_eq!(r.code, 0, "{}", r.err);
    let old = "'/opt/gone/allmend' merge-driver %O %A %B %P";
    git_ok(home.path(), &repo, &["config", "merge.allmend.driver", old]);
    let config_before = std::fs::read_to_string(repo.join(".git/config")).unwrap();
    // Said, before it is written.
    let r = allmend(home.path(), &vault, &["init", "--git", "--dry-run"]);
    assert_eq!(r.code, 0, "{}", r.err);
    assert!(
        r.out.contains(&format!(
            "git's merge driver runs another allmend: {old}\nWould replace it with this one.\n"
        )),
        "{}",
        r.out
    );
    assert!(!r.out.contains("already merges"), "{}", r.out);
    let v = json_of(home.path(), &vault, &["init", "--git", "--dry-run"]);
    assert_eq!(v["config_needed"], true);
    assert_eq!(v["attributes_needed"], false);
    assert_eq!(v["config_driver"], old);
    assert_eq!(
        std::fs::read_to_string(repo.join(".git/config")).unwrap(),
        config_before
    );
    // Written: git now runs this allmend, and says so.
    let r = allmend(home.path(), &vault, &["init", "--git"]);
    assert_eq!(r.code, 0, "{}", r.err);
    assert!(r.out.contains("Replaced it with this one."), "{}", r.out);
    assert!(r.out.contains("every clone"), "{}", r.out);
    assert_eq!(
        git_ok(home.path(), &repo, &["config", "merge.allmend.driver"]).trim(),
        format!("'{BIN}' merge-driver %O %A %B %P")
    );
    let r = allmend(home.path(), &vault, &["init", "--git"]);
    assert!(r.out.contains("already merges"), "{}", r.out);
}

/// R-3.3.122: `allmend lint` says when the repository already tracks this computer's state, until
/// the one-time fix is run (by the person: lint never runs it); a vault in no repository has
/// nothing to say.
#[test]
fn r_3_3_122_lint_reports_tracked_local_state_until_it_is_untracked() {
    let home = home();
    let base = tempfile::tempdir().unwrap();
    let (_, a) = origin_and_first(home.path(), base.path());
    let lint = |dir: &Path| {
        allmend(
            home.path(),
            dir,
            &["--vault", dir.to_str().unwrap(), "lint"],
        )
    };
    // Nothing tracked there: clean of it (the note's own info aside).
    let clean = |r: &Run| {
        assert_eq!(r.code, 0, "{}{}", r.out, r.err);
        assert!(r.out.ends_with("0 problem(s)\n"), "{}", r.out);
        assert!(!r.out.contains("git-tracks-local-state"), "{}", r.out);
    };
    clean(&lint(&a));
    // History committed before `.allmend/.gitignore` was there (here forced past it).
    let history = a.join(".allmend").join("local").join("history");
    std::fs::create_dir_all(&history).unwrap();
    std::fs::write(history.join("2026-12.log"), "x\n").unwrap();
    git_ok(home.path(), &a, &["add", "-f", ".allmend/local/history"]);
    git_ok(home.path(), &a, &["commit", "-qm", "history"]);
    let r = lint(&a);
    assert_eq!(r.code, 5, "{}{}", r.out, r.err);
    // Every file of the folder `git add` took (the history logs this vault wrote, and ours).
    let added = git_ok(home.path(), &a, &["ls-files", ".allmend/local"])
        .lines()
        .count();
    assert!(added > 1);
    assert!(
        r.out.contains(&format!(
            ".allmend/local: warning git-tracks-local-state: git tracks {added} files of this computer's own state, which `.allmend/.gitignore` can't untrack: run `git rm -r --cached .allmend/local` once in the vault's folder, then commit\n"
        )),
        "{}",
        r.out
    );
    let r = allmend(
        home.path(),
        &a,
        &["--vault", a.to_str().unwrap(), "--json", "lint"],
    );
    let v: serde_json::Value = serde_json::from_str(&r.out).unwrap();
    assert_eq!(v["problems"], 1, "{v}");
    let codes: Vec<&str> = v["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["severity"] != "info")
        .map(|d| d["code"].as_str().unwrap())
        .collect();
    assert_eq!(codes, ["git-tracks-local-state"], "{v}");
    // Lint ran no git: the file is still tracked.
    assert!(git_ok(home.path(), &a, &["ls-files", ".allmend/local"]).contains("2026-12.log"));
    git_ok(
        home.path(),
        &a,
        &["rm", "-r", "-q", "--cached", ".allmend/local"],
    );
    clean(&lint(&a));
    assert!(history.join("2026-12.log").exists());
    // The same files in a folder that is no repository: nothing.
    let plain = base.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let r = allmend(home.path(), &plain, &["init", plain.to_str().unwrap()]);
    assert_eq!(r.code, 0, "{}{}", r.out, r.err);
    std::fs::create_dir_all(plain.join(".allmend/local/history")).unwrap();
    std::fs::write(plain.join(".allmend/local/history/2026-12.log"), "x\n").unwrap();
    clean(&lint(&plain));
}
