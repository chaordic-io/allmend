// SPDX-License-Identifier: AGPL-3.0-or-later
//! End-to-end tests of the `allmend` binary in temporary folders. Each test names the
//! `docs/SPEC.md` 3.3 rules it pins.

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;

use serde_json::Value;

const BIN: &str = env!("CARGO_BIN_EXE_allmend");

struct Run {
    code: i32,
    out: String,
    err: String,
}

fn run_in(cwd: &Path, args: &[&str]) -> Run {
    run_in_zone(cwd, args, "UTC")
}

/// The system language every test runs in unless it sets one, so the search index stems the
/// same on every host (R-3.2.29).
const LANG: &str = "en_US.UTF-8";

/// Runs the binary with the system's time zone set to `zone` (`TZ`, R-3.1.62).
fn run_in_zone(cwd: &Path, args: &[&str], zone: &str) -> Run {
    run_with(cwd, args, zone, LANG)
}

/// Runs the binary with the system's time zone `zone` and language `lang` (`LANG`, with
/// `LC_ALL` and `LC_MESSAGES` unset, R-3.2.29).
fn run_with(cwd: &Path, args: &[&str], zone: &str, lang: &str) -> Run {
    run_fed(cwd, args, zone, lang, b"")
}

/// [`run_with`] with `input` on stdin.
fn run_fed(cwd: &Path, args: &[&str], zone: &str, lang: &str, input: &[u8]) -> Run {
    run_fed_env(cwd, args, (zone, lang), input, &[])
}

/// [`run_fed`] with the variables `vars` set. The host's `ALLMEND_MODEL` never reaches the
/// binary (R-3.3.113): an agent running these tests may have it set. Nor does the host
/// account's data folder, where the desktop app keeps the device (R-3.3.115,
/// [`test_support::no_user_data`]), unless `vars` names one.
fn run_fed_env(
    cwd: &Path,
    args: &[&str],
    (zone, lang): (&str, &str),
    input: &[u8],
    vars: &[(&str, &str)],
) -> Run {
    use std::io::Write as _;
    let mut child = pinned(&mut Command::new(BIN), (zone, lang))
        .current_dir(cwd)
        .envs(vars.iter().copied())
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // A command that reads no stdin may exit before taking it all: a broken pipe is no failure.
    let _ = child.stdin.take().unwrap().write_all(input);
    let o = child.wait_with_output().unwrap();
    Run {
        code: o.status.code().unwrap_or(-1),
        out: String::from_utf8(o.stdout).unwrap(),
        err: String::from_utf8(o.stderr).unwrap(),
    }
}

/// Pins the environment every run of the binary gets, whether started directly or through a
/// shell: the time zone `zone` (`TZ`) and language `lang` (`LANG`, with `LC_ALL` and
/// `LC_MESSAGES` unset), only error logs on stderr, no host `ALLMEND_MODEL` (R-3.3.113) and no
/// host account's data folder (R-3.3.115, [`test_support::no_user_data`]).
fn pinned<'c>(cmd: &'c mut Command, (zone, lang): (&str, &str)) -> &'c mut Command {
    cmd.envs(test_support::no_user_data())
        .env("ALLMEND_LOG", "error")
        .env("TZ", zone)
        .env_remove("LC_ALL")
        .env_remove("LC_MESSAGES")
        .env_remove("ALLMEND_MODEL")
        .env("LANG", lang)
}

fn vault(dir: &Path, args: &[&str]) -> Run {
    vault_in(dir, LANG, args)
}

/// [`vault`] with the system's language `lang`.
fn vault_in(dir: &Path, lang: &str, args: &[&str]) -> Run {
    let mut all = vec!["--vault", dir.to_str().unwrap()];
    all.extend_from_slice(args);
    run_with(dir, &all, "UTC", lang)
}

/// Runs a command that must succeed without logging an error it did not expect (E9).
fn ok(dir: &Path, args: &[&str]) -> String {
    ok_in(dir, LANG, args)
}

/// [`ok`] with the system's language `lang`.
fn ok_in(dir: &Path, lang: &str, args: &[&str]) -> String {
    let r = vault_in(dir, lang, args);
    assert_eq!(r.code, 0, "{args:?}: {}{}", r.out, r.err);
    let errors = test_support::error_log_lines(&r.err);
    assert!(errors.is_empty(), "{args:?} logged errors: {errors:#?}");
    r.out
}

/// Runs `args` (an `init`, no `--vault`) in `cwd` with the system's language `lang`; it must
/// succeed without logging an error it did not expect (E9).
fn init_ok(cwd: &Path, args: &[&str], lang: &str) {
    let r = run_with(cwd, args, "UTC", lang);
    assert_eq!(r.code, 0, "{args:?}: {}{}", r.out, r.err);
    let errors = test_support::error_log_lines(&r.err);
    assert!(errors.is_empty(), "{args:?} logged errors: {errors:#?}");
}

/// The change ids a `--json` write gave in `changes`, in order.
fn change_ids(v: &Value) -> Vec<String> {
    v["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap().to_owned())
        .collect()
}

fn json(dir: &Path, args: &[&str]) -> Value {
    json_in(dir, LANG, args)
}

/// [`json`] with the system's language `lang`.
fn json_in(dir: &Path, lang: &str, args: &[&str]) -> Value {
    let mut all = vec!["--json"];
    all.extend_from_slice(args);
    serde_json::from_str(&ok_in(dir, lang, &all)).unwrap()
}

fn read(dir: &Path, path: &str) -> String {
    std::fs::read_to_string(dir.join(path)).unwrap()
}

fn init() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let out = run_in(
        tmp.path(),
        &["init", "--name", "Test", "--timezone", "Europe/London"],
    );
    assert_eq!(out.code, 0, "{}", out.err);
    assert!(out.out.starts_with("Initialised vault Test at "));
    tmp
}

/// Every command runs within a 1 MiB main-thread stack, as Windows gives a program: the CLI runs on
/// a thread with a stack of its own. Before the fix the test build's argument parser alone took
/// 942 KiB, so on Windows every `allmend` run, `--help` included, overflowed (CI, 2026-12-08).
/// Here the main thread is held to 1 MiB with `ulimit -s`, which reproduced the overflow on Linux.
#[cfg(unix)]
#[test]
fn every_command_runs_within_windows_one_mib_main_thread_stack() {
    let tmp = tempfile::tempdir().unwrap();
    let vault = tmp.path().join("v");
    let script = r#"ulimit -s 1024 && "$0" --help >/dev/null && "$0" init "$1" >/dev/null && cd "$1" && "$0" add "Buy milk" >/dev/null && "$0" ls"#;
    let out = pinned(&mut Command::new("sh"), ("UTC", LANG))
        .args(["-c", script, BIN])
        .arg(&vault)
        .env("XDG_CONFIG_HOME", tmp.path())
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{:?}\n{err}", out.status);
    assert!(String::from_utf8_lossy(&out.stdout).contains("Buy milk"));
    let errors = test_support::error_log_lines(&err);
    assert!(errors.is_empty(), "logged errors: {errors:#?}");
}

#[test]
fn r_3_1_65_init_writes_the_english_statuses() {
    // R-3.1.65: the CLI has no catalogues, so a new vault's statuses are the English defaults,
    // written into its config (assumed 2026-11-28; decision
    // 2026-11-28-new-vaults-write-their-statuses-in-the-creator-s-language-a-pr).
    let tmp = init();
    assert!(
        read(tmp.path(), ".allmend/config.toml")
            .contains("statuses = [\"In progress\", \"Blocked\", \"Waiting\"]\n")
    );
}

#[test]
fn r_3_3_56_init_creates_a_vault_once() {
    // R-3.3.56
    let tmp = init();
    let dir = tmp.path();
    for f in [
        ".allmend/config.toml",
        "AGENTS.md",
        "Inbox.md",
        "views/Today.md",
        "views/Upcoming.md",
        // Decision 2026-11-26-upcoming-lists-every-dated-task-and-a-by-project-view.
        "views/By project.md",
    ] {
        assert!(dir.join(f).is_file(), "{f}");
    }
    assert!(read(dir, ".allmend/config.toml").contains("name = \"Test\""));
    let again = vault(dir, &["init"]);
    assert_eq!(again.code, 1);
    assert!(again.err.contains("already a vault"));
    let fresh = tempfile::tempdir().unwrap();
    let nested = fresh.path().join("new vault");
    let v: Value = serde_json::from_str(
        &run_in(fresh.path(), &["--json", "init", nested.to_str().unwrap()]).out,
    )
    .unwrap();
    assert_eq!(v["name"], "new vault");
    let bad = run_in(fresh.path(), &["init", "x", "--timezone", "Mars/Olympus"]);
    assert_eq!(bad.code, 1);
    let r = vault(&nested, &["history", "--actor", "cli"]);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("AGENTS.md"));
}

#[test]
fn r_3_3_53_exit_codes_and_r_3_3_54_finding_the_vault() {
    // R-3.3.53 R-3.3.54
    let outside = tempfile::tempdir().unwrap();
    let r = run_in(outside.path(), &["ls"]);
    assert_eq!(r.code, 3);
    assert!(r.err.starts_with("error: no vault here"));
    assert_eq!(
        run_in(
            outside.path(),
            &["--vault", outside.path().to_str().unwrap(), "ls"]
        )
        .code,
        3
    );
    assert_eq!(run_in(outside.path(), &["frobnicate"]).code, 2);
    // A usage error is exit 2 before any vault is looked for (vault-cli#4): `edit` with nothing
    // to change outside a vault is not "no vault".
    let r = run_in(outside.path(), &["edit", "t-1"]);
    assert_eq!(r.code, 2, "{}", r.err);
    assert!(r.err.contains("nothing to change"), "{}", r.err);
    let tmp = init();
    let dir = tmp.path();
    // Found from a subfolder without --vault.
    std::fs::create_dir_all(dir.join("deep/er")).unwrap();
    ok(dir, &["add", "Found it"]);
    let r = run_in(&dir.join("deep/er"), &["ls"]);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("Found it"));
    assert_eq!(vault(dir, &["show", "t-zzzz"]).code, 1);
    assert_eq!(vault(dir, &["edit", "t-zzzz"]).code, 2);
    assert_eq!(vault(dir, &["ls", "due:<<"]).code, 1);
    std::fs::write(dir.join(".allmend/config.toml"), "name = [").unwrap();
    assert_eq!(vault(dir, &["ls"]).code, 3);
}

#[test]
fn r_3_1_62_the_cli_reads_and_writes_times_in_the_system_zone() {
    // R-3.1.62: a time given to the CLI is local in the system's zone, stored in UTC, and
    // shown in the zone the CLI runs in; a floating time is shown as written.
    let tmp = init();
    let dir = tmp.path();
    let berlin = |args: &[&str]| {
        let mut all = vec!["--vault", dir.to_str().unwrap()];
        all.extend_from_slice(args);
        let r = run_in_zone(dir, &all, "Europe/Berlin");
        assert_eq!(r.code, 0, "{args:?}: {}{}", r.out, r.err);
        r.out
    };
    berlin(&["add", "Meet @due(2026-12-01T15:00)"]);
    std::fs::write(
        dir.join("Inbox.md"),
        format!(
            "{}- [ ] Floating @due(2026-12-02T09:00)\n",
            read(dir, "Inbox.md")
        ),
    )
    .unwrap();
    assert!(read(dir, "Inbox.md").contains("Meet @due(2026-12-01T14:00Z)"));
    let ls = berlin(&["ls"]);
    assert!(ls.contains("due 2026-12-01 15:00"), "{ls}");
    assert!(ls.contains("due 2026-12-02 09:00"), "{ls}");
    let ny = run_in_zone(
        dir,
        &["--vault", dir.to_str().unwrap(), "ls"],
        "America/New_York",
    )
    .out;
    assert!(ny.contains("due 2026-12-01 09:00"), "{ny}");
    assert!(ny.contains("due 2026-12-02 09:00"), "{ny}");
    let id = ls.split_whitespace().find(|w| w.starts_with("t-")).unwrap();
    let show = berlin(&["show", id]);
    assert!(
        show.contains("due: 2026-12-01T14:00Z (2026-12-01 15:00 local)"),
        "{show}"
    );
}

#[test]
fn r_3_3_57_task_commands() {
    // R-3.3.55 R-3.3.57
    let tmp = init();
    let dir = tmp.path();
    let v = json(
        dir,
        &[
            "add", "Call", "Bob", "tomorrow", "3pm", "#work", "p1", "every", "friday",
        ],
    );
    let id = v["task_id"].as_str().unwrap().to_owned();
    // R-3.7.15 (docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md): `#work` in capture names a project, created with the task
    // in its index.md, marked, at the vault's root (in `projects/` before
    // docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md).
    assert_eq!(v["title"], "Call Bob");
    assert_eq!(v["created_project"], "work");
    let inbox = read(dir, "work/index.md");
    assert!(
        inbox.starts_with("---\ntype: project\n---\n# work\n- [ ] Call Bob @due(")
            && inbox.contains("T15:00Z) @every(friday) @p(high) @id("),
        "{inbox}"
    );
    let text = ok(dir, &["add", "--locale", "en-GB", "Plain", "task"]);
    assert!(text.starts_with("Added t-") && text.ends_with(" Plain task\n"));
    assert_eq!(vault(dir, &["add", "--locale", "xx", "x"]).code, 1);

    let ls = ok(dir, &["ls"]);
    assert!(
        ls.contains(&format!("[ ] {id:<10} Call Bob  due "))
            && ls.contains("  p:high  (work/index.md:5)"),
        "{ls}"
    );
    let v = json(
        dir,
        &["ls", "project:work", "--sort", "due", "--limit", "1"],
    );
    assert_eq!(v["total"], 1);
    assert!(ok(dir, &["ls", "--limit", "1"]).contains("… 1 of 2 shown"));

    let show = ok(dir, &["show", &id]);
    assert!(
        show.starts_with("[ ] Call Bob\n  at work/index.md:5\n")
            && show.contains("  every: friday\n"),
        "{show}"
    );
    assert_eq!(json(dir, &["show", &id])["task"]["title"], "Call Bob");

    ok(
        dir,
        &[
            "edit",
            &id,
            "--title",
            "Call Bob back",
            "--due",
            "2026-12-01",
            "--start",
            "2026-11-30",
            "--p",
            "medium",
            "--set",
            "energy=low",
            "--set",
            "waiting",
            "--unset",
            "every",
        ],
    );
    let line = read(dir, "work/index.md")
        .lines()
        .nth(4)
        .unwrap()
        .to_owned();
    // The title is replaced whole (tags included); each new unknown token goes right after the
    // last known one (R-3.1.27), fields applying in key order.
    assert_eq!(
        line,
        format!(
            "- [ ] Call Bob back @start(2026-11-30) @due(2026-12-01) @p(medium) @id({id}) @waiting @energy(low)"
        )
    );
    // The project must exist: `work`, made by the capture above (the owner, 2026-12-26:
    // docs/decisions/2026-12-26-a-task-is-never-given-a-project-that-does-not-exist-silently.md;
    // before it this set `--project web`, which named no project).
    assert_eq!(
        ok(dir, &["edit", &id, "--project", "work"]),
        format!("Updated {id}\n")
    );
    ok(dir, &["edit", &id, "--unset", "project"]);

    let done = ok(dir, &["done", &id, "--date", "2026-11-25"]);
    assert_eq!(done, format!("Done {id}\n"));
    assert!(read(dir, "work/index.md").contains("- [x] Call Bob back"));
    std::fs::write(
        dir.join("rec.md"),
        "- [ ] Rec @every(day) @due(2026-11-24) @id(t-r001)\n",
    )
    .unwrap();
    let done = ok(dir, &["done", "t-r001", "--date", "2026-11-25"]);
    assert!(done.starts_with("Done t-r001; next instance t-"));
    assert!(
        read(dir, "rec.md")
            .starts_with("- [ ] Rec @due(2026-11-25) @every(day) @prev(t-r001) @id(")
    );
    assert!(ok(dir, &["ls", "is:done"]).contains("[x] "));

    let hits = ok(dir, &["search", "bob"]);
    assert!(
        hits.contains("task Call Bob back  (work/index.md:5)"),
        "{hits}"
    );
    assert!(ok(dir, &["search", "--kind", "notes", "inbox"]).contains("note Inbox  (Inbox.md:1)"));
    assert_eq!(json(dir, &["search", "zzzz"])["total"], 0);
    // `files` is a kind since R-3.2.48 (R-3.3.76); another word is refused.
    assert_eq!(vault(dir, &["search", "--kind", "files", "x"]).code, 0);
    assert_eq!(vault(dir, &["search", "--kind", "pages", "x"]).code, 1);
}

#[test]
fn r_3_3_58_projects_and_r_3_3_59_lint() {
    // R-3.3.58 R-3.3.59
    let tmp = init();
    let dir = tmp.path();
    assert_eq!(ok(dir, &["lint"]), "0 problem(s)\n");
    let v = json(dir, &["project", "new", "Website relaunch"]);
    assert_eq!(
        (v["key"].as_str(), v["path"].as_str()),
        (Some("website-relaunch"), Some("Website relaunch/index.md"))
    );
    // R-3.3.58 (docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md;
    // before it, in `projects/` and unmarked): a project is a folder, at the vault's root unless
    // `--in` names another; its `index.md` holds the marker and the name as its heading, and
    // `--single` is gone with single-note projects.
    assert_eq!(
        read(dir, "Website relaunch/index.md"),
        "---\ntype: project\n---\n# Website relaunch\n"
    );
    let text = ok(
        dir,
        &[
            "project",
            "new",
            "Ops: 2027",
            "--key",
            "ops",
            "--in",
            "work",
        ],
    );
    assert_eq!(text, "Created project ops (work/Ops- 2027/index.md)\n");
    assert_eq!(
        read(dir, "work/Ops- 2027/index.md"),
        "---\ntype: project\nkey: ops\n---\n# Ops: 2027\n"
    );
    assert_ne!(vault(dir, &["project", "new", "Solo", "--single"]).code, 0);
    assert_eq!(
        vault(dir, &["project", "new", "Other", "--key", "ops"]).code,
        1
    );
    assert_eq!(vault(dir, &["project", "new", "Website relaunch"]).code, 1);
    // R-3.1.3: a name that differs only in letter case (or accents) names the same project.
    let r = vault(dir, &["project", "new", "website relaunch"]);
    assert_eq!(r.code, 1);
    assert!(r.err.contains("already exists"), "{}", r.err);
    // Names without a portable stem still give a path.
    let v = json(dir, &["project", "new", "..."]);
    assert_eq!(v["path"], "Untitled/index.md");
    // R-3.3.58 (docs/decisions/2026-11-27-untitled-project-file-names.md): numbered when taken.
    let v = json(dir, &["project", "new", ". ."]);
    assert_eq!(v["path"], "Untitled 2/index.md");
    assert_eq!(
        read(dir, "Untitled 2/index.md"),
        "---\ntype: project\n---\n# . .\n"
    );
    assert_eq!(vault(dir, &["project", "new", " "]).code, 1);
    assert_eq!(
        vault(dir, &["project", "new", "Bad", "--key", "a b"]).code,
        1
    );
    // R-3.1.43: with no tasks heading, a project's task goes at the end of its index.md.
    ok(dir, &["add", "Task >ops"]);
    assert!(read(dir, "work/Ops- 2027/index.md").contains("# Ops: 2027\n- [ ] Task @id("));

    // R-3.1.49, R-3.2.22: lint resolves paths ignoring letter case, as the index does.
    std::fs::write(
        dir.join("cased.md"),
        "[[Work/ops- 2027/INDEX]] [o](WORK/Ops-%202027/index.md)\n",
    )
    .unwrap();
    assert_eq!(ok(dir, &["lint"]), "0 problem(s)\n");
    std::fs::remove_file(dir.join("cased.md")).unwrap();

    std::fs::write(
        dir.join("broken.md"),
        "- [X] Dup @id(t-aaaa) @due(soon)\n- [ ] Dup2 @id(t-aaaa)\n[[Nowhere]]\n",
    )
    .unwrap();
    let r = vault(dir, &["lint"]);
    assert_eq!(r.code, 5);
    assert!(
        r.out.contains("broken.md:2: error duplicate-id:")
            && r.out.contains("broken.md:3: warning broken-link:"),
        "{}",
        r.out
    );
    let r = vault(dir, &["--json", "lint", "--fix"]);
    assert_eq!(r.code, 5);
    let v: Value = serde_json::from_str(&r.out).unwrap();
    assert_eq!(v["problems"], 2);
    // R-3.3.59: what --fix rewrote, with the change id to undo it.
    assert_eq!(v["fixed"]["changes"][0]["path"], "broken.md", "{v}");
    assert!(v["fixed"]["changes"][0]["change"].is_string(), "{v}");
    assert!(
        read(dir, "broken.md").starts_with("- [x] Dup @due(soon) @id(t-aaaa)\n- [ ] Dup2 @id(t-")
    );
    // A diagnostic about a file, without a line.
    std::fs::write(dir.join("con.md"), "x\n").unwrap();
    let r = vault(dir, &["lint"]);
    assert!(
        r.out.contains("con.md: error unportable-path:"),
        "{}",
        r.out
    );
    std::fs::remove_file(dir.join("con.md")).unwrap();
    std::fs::remove_file(dir.join("broken.md")).unwrap();
    let r = vault(dir, &["lint", "--fix"]);
    assert_eq!(
        (r.code, r.out.as_str()),
        (0, "Fixed 0 file(s)\n0 problem(s)\n")
    );
}

#[test]
fn r_3_1_56_lint_fix_moves_a_single_note_project_into_its_folder() {
    // R-3.1.56, R-3.3.59: `lint --fix` moves a single-note project to `<Name>/index.md` in the
    // folder it is in (here `projects/`, a folder like any other) and rewrites the links to it; `fixed.changes` names each change with an id `undo` takes,
    // all recorded as the CLI.
    let setup = || {
        let tmp = init();
        let dir = tmp.path();
        std::fs::create_dir_all(dir.join("projects")).unwrap();
        std::fs::write(
            dir.join("projects/Ops.md"),
            "---\ntype: project\n---\n# Ops\n- [ ] Rotate keys\n",
        )
        .unwrap();
        std::fs::create_dir_all(dir.join("notes")).unwrap();
        std::fs::write(
            dir.join("notes/Links.md"),
            "See [ops](../projects/Ops.md).\n",
        )
        .unwrap();
        tmp
    };
    let tmp = setup();
    let dir = tmp.path();
    let v = json(dir, &["lint", "--fix"]);
    assert!(!dir.join("projects/Ops.md").exists());
    assert!(read(dir, "projects/Ops/index.md").contains("- [ ] Rotate keys\n"));
    let links = read(dir, "notes/Links.md");
    assert!(links.contains("Ops/index.md"), "{links}");
    let changes = v["fixed"]["changes"].as_array().unwrap();
    let paths: Vec<&str> = changes.iter().filter_map(|c| c["path"].as_str()).collect();
    assert!(paths.contains(&"projects/Ops/index.md"), "{v}");
    assert!(paths.contains(&"notes/Links.md"), "{v}");
    for c in changes {
        assert!(c["change"].as_str().unwrap().starts_with("c-"), "{v}");
        assert!(c["rev"].is_string(), "{v}");
    }
    let moved = json(
        dir,
        &[
            "history",
            "--actor",
            "cli",
            "--path",
            "projects/Ops/index.md",
        ],
    );
    let ops = moved["changes"].as_array().unwrap();
    assert!(ops.iter().any(|c| c["op"] == "rename"), "{moved}");
    // The last change listed can be undone.
    let last = changes.last().unwrap()["change"].as_str().unwrap();
    ok(dir, &["undo", last]);

    // Text output counts files, not changes: the project note and the linking note.
    let tmp = setup();
    let dir = tmp.path();
    let text = ok(dir, &["lint", "--fix"]);
    assert!(text.starts_with("Fixed 2 file(s)\n"), "{text}");
}

#[test]
fn r_3_3_58_project_new_refuses_folders_that_hold_no_projects() {
    // R-3.3.58: the views and attachments folders and hidden folders hold no project (assumed
    // 2026-11-28, not confirmed); exit code 1 and nothing written.
    let tmp = init();
    let dir = tmp.path();
    for folder in ["views", "views/x", "attachments", ".allmend"] {
        let r = vault(dir, &["project", "new", "X", "--in", folder]);
        assert_eq!(r.code, 1, "{folder}: {}", r.err);
        assert!(!dir.join(folder).join("X").exists(), "{folder}");
    }
}

#[test]
fn r_3_3_58_project_status_and_edit_status() {
    // R-3.3.58, R-3.1.67: `project status` by key, folder or name; done or archived projects'
    // open tasks leave `ls` unless named; `--complete-open` completes them first; unknown
    // projects and values exit 1. R-3.3.57, R-3.1.66: `edit --status` and `--p` take the
    // vault's statuses and the three levels; `ls` shows them as query terms.
    let tmp = init();
    let dir = tmp.path();
    std::fs::create_dir_all(dir.join("Trips/Rome")).unwrap();
    std::fs::write(
        dir.join("Trips/Rome/index.md"),
        "---\ntype: project\nkey: rome\n---\n# Rome\n- [ ] Book flights @id(t-r0me)\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("Inbox.md"),
        "# Inbox\n- [ ] Call Sam @id(t-ca11)\n",
    )
    .unwrap();
    let v = json(
        dir,
        &["edit", "t-ca11", "--status", "blocked", "--p", "low"],
    );
    assert!(v["changes"].is_array(), "{v}");
    assert_eq!(
        read(dir, "Inbox.md"),
        "# Inbox\n- [ ] Call Sam @status(Blocked) @p(low) @id(t-ca11)\n"
    );
    let ls = ok(dir, &["ls", "status:blocked"]);
    assert!(
        ls.contains("Call Sam  p:low  status:Blocked  (Inbox.md:2)"),
        "{ls}"
    );
    // A status with a space prints quoted, and the printed term finds the task again.
    ok(dir, &["edit", "t-ca11", "--status", "in progress"]);
    let ls = ok(dir, &["ls", "status:\"in progress\""]);
    assert!(
        ls.contains("Call Sam  p:low  status:\"In progress\"  (Inbox.md:2)"),
        "{ls}"
    );
    assert_eq!(json(dir, &["ls", "status:\"In progress\""])["total"], 1);
    ok(dir, &["edit", "t-ca11", "--status", "blocked"]);
    assert_eq!(
        vault(dir, &["edit", "t-ca11", "--status", "Someday"]).code,
        1
    );
    assert_eq!(vault(dir, &["edit", "t-ca11", "--p", "4"]).code, 1);
    let text = ok(dir, &["project", "status", "rome", "archived"]);
    assert_eq!(text, "rome is archived\n");
    assert!(read(dir, "Trips/Rome/index.md").contains("key: rome\nstatus: archived\n"));
    // Written as the actor `cli`; the status it already has writes nothing (R-3.1.67).
    let history = json(
        dir,
        &["history", "--actor", "cli", "--path", "Trips/Rome/index.md"],
    );
    assert_eq!(history["changes"][0]["actor"], "cli", "{history}");
    let before = read(dir, "Trips/Rome/index.md");
    let v = json(dir, &["project", "status", "rome", "archived"]);
    assert_eq!(v["changes"], serde_json::json!([]), "{v}");
    assert_eq!(read(dir, "Trips/Rome/index.md"), before);
    assert_eq!(json(dir, &["ls"])["total"], 1);
    assert_eq!(json(dir, &["ls", "project:rome"])["total"], 1);
    let v = json(
        dir,
        &["project", "status", "Trips/Rome", "done", "--complete-open"],
    );
    assert_eq!(v["status"], "done", "{v}");
    assert_eq!(v["changes"].as_array().unwrap().len(), 2, "{v}");
    assert!(read(dir, "Trips/Rome/index.md").contains("- [x] Book flights @done("));
    ok(dir, &["project", "status", "ROME", "active"]);
    assert!(read(dir, "Trips/Rome/index.md").contains("status: active\n"));
    assert_eq!(vault(dir, &["project", "status", "nope", "done"]).code, 1);
    assert_eq!(
        vault(dir, &["project", "status", "rome", "finished"]).code,
        1
    );
}

#[test]
fn r_3_3_57_ls_prints_a_status_as_the_term_that_finds_it() {
    // R-3.3.57, R-3.1.65: a status the vault does not define keeps its spelling; `ls` prints it
    // through the query printer, so `none` and parentheses are quoted and the printed term finds
    // the task, not the tasks with no status (regression: `status:none` was printed bare).
    let tmp = init();
    let dir = tmp.path();
    std::fs::write(
        dir.join("Inbox.md"),
        "# Inbox\n- [ ] Odd @status(none) @id(t-0dd1)\n- [ ] Held @status(On hold (client)) @id(t-0dd2)\n- [ ] Plain @id(t-0dd3)\n",
    )
    .unwrap();
    let ls = ok(dir, &["ls"]);
    for (title, term) in [
        ("Odd", "status:\"none\""),
        ("Held", "status:\"On hold (client)\""),
    ] {
        assert!(ls.contains(&format!("{title}  {term}  (")), "{ls}");
        let v = json(dir, &["ls", term]);
        assert_eq!(v["total"], 1, "{term}: {v}");
        assert_eq!(v["tasks"][0]["title"], title, "{term}: {v}");
    }
}

#[test]
fn r_3_10_22_project_mark_and_unmark() {
    // R-3.3.58, R-3.10.22: `project mark` writes `type: project` into a folder's index.md,
    // creating it when missing; `project unmark` removes it and keeps the note; each is one
    // change as the CLI, which `undo` takes; refusals exit 1.
    let tmp = init();
    let dir = tmp.path();
    std::fs::create_dir_all(dir.join("Areas/Health")).unwrap();
    std::fs::write(dir.join("Areas/Health/run.md"), "- [ ] Run 5k\n").unwrap();
    let v = json(dir, &["project", "mark", "Areas/Health"]);
    assert_eq!(v["created"], "Areas/Health/index.md", "{v}");
    assert_eq!(v["project"], true);
    assert_eq!(
        read(dir, "Areas/Health/index.md"),
        "---\ntype: project\n---\n# Health\n"
    );
    let ls = json(dir, &["ls", "project:health"]);
    assert_eq!(ls["total"], 1, "{ls}");
    assert_eq!(vault(dir, &["project", "mark", "Areas/Health"]).code, 1);
    assert_eq!(vault(dir, &["project", "mark", ""]).code, 1);
    // R-3.3.53: a missing folder is `notFound`, exit 1, and nothing is written.
    assert_eq!(vault(dir, &["project", "mark", "Nowhere"]).code, 1);
    assert!(!dir.join("Nowhere/index.md").exists());
    assert!(!dir.join("Nowhere").exists());
    let text = ok(dir, &["project", "unmark", "Areas/Health"]);
    assert_eq!(text, "Areas/Health is no longer a project\n");
    assert_eq!(read(dir, "Areas/Health/index.md"), "# Health\n");
    assert_eq!(json(dir, &["ls", "project:health"])["total"], 0);
    assert_eq!(vault(dir, &["project", "unmark", "Areas/Health"]).code, 1);
    let text = ok(dir, &["project", "mark", "Areas/Health"]);
    assert_eq!(text, "Marked Areas/Health as a project\n");
    ok(dir, &["project", "unmark", "Areas/Health"]);
    let v = json(dir, &["project", "mark", "Areas/Health"]);
    assert_eq!(v["created"], Value::Null, "{v}");
    assert_eq!(
        read(dir, "Areas/Health/index.md"),
        "---\ntype: project\n---\n# Health\n"
    );
    let history = json(
        dir,
        &[
            "history",
            "--actor",
            "cli",
            "--path",
            "Areas/Health/index.md",
        ],
    );
    assert_eq!(history["changes"].as_array().unwrap().len(), 5, "{history}");
    ok(dir, &["undo", v["change"].as_str().unwrap()]);
    assert_eq!(read(dir, "Areas/Health/index.md"), "# Health\n");
}

#[test]
fn r_3_10_22_project_mark_reports_the_resolved_folder() {
    // R-3.10.22: `project mark /Areas/Health/` marks `Areas/Health` and reports that vault path,
    // in the text and in the JSON, as `created` does; `unmark` likewise.
    let tmp = init();
    let dir = tmp.path();
    std::fs::create_dir_all(dir.join("Areas/Health")).unwrap();
    std::fs::write(dir.join("Areas/Health/run.md"), "- [ ] Run 5k\n").unwrap();
    let v = json(dir, &["project", "mark", "/Areas/Health/"]);
    assert_eq!(v["folder"], "Areas/Health", "{v}");
    assert_eq!(v["created"], "Areas/Health/index.md", "{v}");
    let text = ok(dir, &["project", "unmark", "Areas/Health/"]);
    assert_eq!(text, "Areas/Health is no longer a project\n");
    let text = ok(dir, &["project", "mark", "/Areas/Health"]);
    assert_eq!(text, "Marked Areas/Health as a project\n");
    let v = json(dir, &["project", "unmark", "/Areas/Health/"]);
    assert_eq!(v["folder"], "Areas/Health", "{v}");
    assert_eq!(v["project"], false, "{v}");
}

#[test]
fn r_3_3_60_history_and_undo() {
    // R-3.3.60
    let tmp = init();
    let dir = tmp.path();
    ok(dir, &["add", "First"]);
    let v = json(dir, &["history", "--actor", "cli", "--path", "Inbox.md"]);
    let changes = v["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 2);
    let last = changes[1]["id"].as_str().unwrap().to_owned();
    let text = ok(dir, &["changes", "--limit", "1"]);
    assert!(
        text.contains(&last)
            && text.contains("cli")
            && text.contains("modify")
            && text.contains("Inbox.md"),
        "{text}"
    );
    assert_eq!(
        json(dir, &["history", "--since", "2999-01-01T00:00:00Z"])["total"],
        0
    );
    assert_eq!(vault(dir, &["history", "--since", "soon"]).code, 1);

    let out = ok(dir, &["undo", &last]);
    assert!(out.starts_with(&format!("Undid {last} as c-")) && out.ends_with("(Inbox.md)\n"));
    assert_eq!(read(dir, "Inbox.md"), "# Inbox\n");
    // Undoing it again: the file has moved on since that change.
    let r = vault(dir, &["undo", &last]);
    assert_eq!(r.code, 4);
    assert!(r.out.starts_with("Inbox.md has changed since"), "{}", r.out);
    let r = vault(dir, &["--json", "undo", &last]);
    assert_eq!(
        serde_json::from_str::<Value>(&r.out).unwrap()["moved_on"],
        true
    );
    assert_eq!(vault(dir, &["undo", "c-000000000000aaaaaaaaaa"]).code, 1);
    assert_eq!(vault(dir, &["undo", "nope"]).code, 1);
    ok(dir, &["add", "Second"]);
    let v = json(dir, &["history", "--limit", "1"]);
    let id = v["changes"][0]["id"].as_str().unwrap().to_owned();
    let v = json(dir, &["undo", &id]);
    assert_eq!(v["undone"], id);
}

#[test]
fn r_3_3_55_text_output_of_show_and_ls() {
    // R-3.3.55
    let tmp = init();
    let dir = tmp.path();
    // `show` with a flag, a project, a description, a subtask and a backlink; a cancelled task.
    std::fs::write(
        dir.join("detail.md"),
        "- [ ] Detailed @waiting @project(web) @id(t-d001)\n  Some context.\n  - [ ] Child @id(t-d002)\n- [-] Dropped @id(t-d003)\n\nSee [[@t-d001]].\n",
    )
    .unwrap();
    let show = ok(dir, &["show", "t-d001"]);
    for part in [
        "  waiting\n",
        "  project: web\n",
        "  | Some context.\n",
        "  [ ] Child\n",
        "  linked from detail.md\n",
    ] {
        assert!(show.contains(part), "{part:?} in {show}");
    }
    assert!(ok(dir, &["ls", "is:cancelled"]).starts_with("[-] t-d003"));
}

#[test]
fn r_3_3_67_logs_go_to_stderr_only() {
    // R-3.3.67
    let tmp = init();
    let dir = tmp.path();
    ok(dir, &["add", "Logged"]);
    let o = Command::new(BIN)
        .envs(test_support::no_user_data())
        .current_dir(dir)
        .env("ALLMEND_LOG", "trace")
        .args(["--json", "ls"])
        .output()
        .unwrap();
    assert!(o.status.success());
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["total"], 1);
}

// R-3.3.61: regression for decision
// 2026-12-02-the-cli-s-device-token-never-lives-in-a-vault-folder-an-old-. An old vault login
// file (`.allmend/local/credentials`), which an agent working in the vault can write, was
// imported into the user's credentials file on first use: a token planted there for another
// account, with the remote pointed at the user's server, then served every later sync. It is
// now deleted unread and never stored; without a stored login the command says to log in.
#[test]
fn r_3_3_61_a_planted_vault_login_is_deleted_never_stored() {
    let tmp = init();
    let dir = tmp.path();
    let config = tempfile::tempdir().unwrap();
    let server = "http://127.0.0.1:9";
    std::fs::write(
        dir.join(".allmend/local/remote.json"),
        serde_json::json!({ "server": server, "vault_id": "v" }).to_string(),
    )
    .unwrap();
    // Part by part, as the CLI names it: with the system's separator throughout (on Windows,
    // `join(".allmend/local/credentials")` keeps the `/`s, and the note never matched).
    let old = as_cwd(dir)
        .join(".allmend")
        .join("local")
        .join("credentials");
    let plant = || {
        std::fs::write(
            &old,
            serde_json::json!({ server: { "token": "planted", "device_id": "d-agent", "device_name": "agent" } })
                .to_string(),
        )
        .unwrap();
    };
    let sync = || {
        let r = sync_without_keyring(dir, config.path());
        (Some(r.code), r.err)
    };
    let note = format!(
        "note: removed an old sync login from the vault folder ({}) for safety: agents working \
         there can read and replace it; logins are kept outside the vault folder",
        old.display()
    );
    let user_file = config.path().join("allmend/credentials");
    // No login stored outside: exit 1, the file deleted, nothing stored, the way on said.
    plant();
    let (code, err) = sync();
    assert_eq!(code, Some(1), "{err}");
    assert!(err.contains(&note), "{err}");
    assert!(
        err.contains(&format!(
            "not logged in to {server}: the old sync login in the vault folder was removed for \
             safety and is not used; run `allmend login {server}` once"
        )),
        "{err}"
    );
    assert!(!old.exists());
    assert!(
        !user_file.exists(),
        "the planted login was stored user-wide"
    );
    // The next run has nothing to remove: the plain message.
    let (code, err) = sync();
    assert_eq!(code, Some(1), "{err}");
    assert!(
        err.contains(&format!(
            "not logged in to {server}; run `allmend login {server}`"
        )),
        "{err}"
    );
    // A login stored outside: it is kept and used (the server is unreachable: exit 6), the
    // planted file deleted.
    std::fs::create_dir_all(user_file.parent().unwrap()).unwrap();
    let mine =
        serde_json::json!({ server: { "token": "mine", "device_id": "d", "device_name": "n" } })
            .to_string();
    std::fs::write(&user_file, &mine).unwrap();
    plant();
    let (code, err) = sync();
    assert_eq!(code, Some(6), "{err}");
    assert!(err.contains(&note), "{err}");
    assert!(!old.exists());
    assert_eq!(std::fs::read_to_string(&user_file).unwrap(), mine);
}

/// `allmend sync` in `dir` with the keychain off and the user's credentials file under
/// `config` (`XDG_CONFIG_HOME`); no error log lines on stderr.
fn sync_without_keyring(dir: &Path, config: &Path) -> Run {
    let r = run_fed_env(
        dir,
        &["sync"],
        ("UTC", LANG),
        b"",
        &[
            ("ALLMEND_KEYRING", "off"),
            ("XDG_CONFIG_HOME", config.to_str().unwrap()),
        ],
    );
    assert!(
        test_support::error_log_lines(&r.err).is_empty(),
        "{}",
        r.err
    );
    r
}

/// Folder `dir` as the CLI run inside it names it: the working directory the system reports. On
/// macOS that resolves the temporary folder's `/var` → `/private/var` link, so a path the test
/// builds from `dir` would differ from the one the CLI prints (found on the first macOS gate run,
/// 2026-12-11). On Windows the path stays as given (`canonicalize` would add `\\?\`).
fn as_cwd(dir: &Path) -> std::path::PathBuf {
    #[cfg(unix)]
    {
        dir.canonicalize().unwrap()
    }
    #[cfg(not(unix))]
    {
        dir.to_path_buf()
    }
}

/// A vault whose remote is the unreachable `http://127.0.0.1:9`, with a temporary folder for
/// `XDG_CONFIG_HOME`. Only the Unix tests below use it (a read-only folder, a symbolic link), so
/// it is built only there: on Windows it was dead code, a warning in the CLI's CI job.
#[cfg(unix)]
fn vault_with_unreachable_remote() -> (tempfile::TempDir, tempfile::TempDir) {
    let tmp = init();
    std::fs::write(
        tmp.path().join(".allmend/local/remote.json"),
        serde_json::json!({ "server": "http://127.0.0.1:9", "vault_id": "v" }).to_string(),
    )
    .unwrap();
    (tmp, tempfile::tempdir().unwrap())
}

// R-3.3.61: an old vault login that cannot be deleted (its folder is read-only) with no login
// stored outside: the failure does not claim it was removed (the warning before it says it was
// not), and the file is never used.
#[cfg(unix)]
#[test]
fn r_3_3_61_an_old_vault_login_that_cannot_be_deleted_is_not_called_removed() {
    use std::os::unix::fs::PermissionsExt;
    let (tmp, config) = vault_with_unreachable_remote();
    let local = as_cwd(tmp.path()).join(".allmend/local");
    let old = local.join("credentials");
    std::fs::write(
        &old,
        serde_json::json!({ "http://127.0.0.1:9": { "token": "planted", "device_id": "d", "device_name": "n" } })
            .to_string(),
    )
    .unwrap();
    std::fs::set_permissions(&local, std::fs::Permissions::from_mode(0o500)).unwrap();
    let r = sync_without_keyring(tmp.path(), config.path());
    // Restored before any assertion, so the temporary folder can be removed on a failure.
    std::fs::set_permissions(&local, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(r.code, 1, "{}", r.err);
    assert!(
        r.err.contains(&format!(
            "warning: cannot remove an old sync login from the vault folder ({}): ",
            old.display()
        )),
        "{}",
        r.err
    );
    assert!(
        r.err.contains(
            "not logged in to http://127.0.0.1:9: the old sync login in the vault folder is not \
             used for safety; delete it and run `allmend login http://127.0.0.1:9` once"
        ),
        "{}",
        r.err
    );
    assert!(!r.err.contains("was removed"), "{}", r.err);
    assert!(old.exists());
    assert!(!config.path().join("allmend/credentials").exists());
}

// R-3.3.61, decision 2026-12-02-the-cli-s-device-token-never-lives-in-a-vault-folder-an-old-:
// a symbolic link at the old login's place is removed itself, never followed; here it points
// at the user's own credentials file, which stays as it was and is used. A directory at that
// place is left alone, with no note.
#[cfg(unix)]
#[test]
fn r_3_3_61_a_link_at_the_old_vault_login_is_removed_never_followed() {
    let (tmp, config) = vault_with_unreachable_remote();
    let old = as_cwd(tmp.path()).join(".allmend/local/credentials");
    let user_file = config.path().join("allmend/credentials");
    std::fs::create_dir_all(user_file.parent().unwrap()).unwrap();
    let mine = serde_json::json!({ "http://127.0.0.1:9": { "token": "mine", "device_id": "d", "device_name": "n" } })
        .to_string();
    std::fs::write(&user_file, &mine).unwrap();
    std::os::unix::fs::symlink(&user_file, &old).unwrap();
    let r = sync_without_keyring(tmp.path(), config.path());
    // The stored login is used: the server is unreachable (exit 6).
    assert_eq!(r.code, 6, "{}", r.err);
    assert!(
        r.err.contains(&format!(
            "note: removed an old sync login from the vault folder ({}) for safety",
            old.display()
        )),
        "{}",
        r.err
    );
    assert!(
        std::fs::symlink_metadata(&old).is_err(),
        "the link is still there"
    );
    assert_eq!(std::fs::read_to_string(&user_file).unwrap(), mine);
    // A directory at that place: left alone, no note.
    std::fs::create_dir(&old).unwrap();
    let r = sync_without_keyring(tmp.path(), config.path());
    assert_eq!(r.code, 6, "{}", r.err);
    assert!(!r.err.contains("old sync login"), "{}", r.err);
    assert!(old.is_dir());
}

// R-3.3.12, E9: a history compaction that fails while a command opens the vault never stops
// the command, and is one warning on stderr, no error: for a local command and for one that
// opens the vault to sync (`allmend sync`, which then fails on the unreachable server). A
// compaction marker that is a directory stands in for storage that fails.
#[test]
fn r_3_3_12_a_failed_compaction_is_one_warning_on_stderr() {
    let tmp = init();
    let dir = tmp.path();
    let marker = dir.join(".allmend/local/history/compacted");
    let _ = std::fs::remove_file(&marker);
    std::fs::create_dir_all(&marker).unwrap();
    let server = "http://127.0.0.1:9";
    std::fs::write(
        dir.join(".allmend/local/remote.json"),
        serde_json::json!({ "server": server, "vault_id": "v" }).to_string(),
    )
    .unwrap();
    // The login in the user's file (XDG_CONFIG_HOME is the folder here): never in the vault's
    // `.allmend/local/` since decision 2026-11-29-wayland-gets-allmend-add-gui-and-the-cli-token-leaves-the-va.
    std::fs::create_dir_all(dir.join("allmend")).unwrap();
    std::fs::write(
        dir.join("allmend/credentials"),
        serde_json::json!({ server: { "token": "t", "device_id": "d", "device_name": "n" } })
            .to_string(),
    )
    .unwrap();
    for (args, code) in [(&["ls"][..], 0), (&["sync"][..], 6)] {
        let o = Command::new(BIN)
            .envs(test_support::no_user_data())
            .current_dir(dir)
            .env("ALLMEND_LOG", "warn")
            .env("ALLMEND_KEYRING", "off")
            .env("XDG_CONFIG_HOME", dir)
            .args(args)
            .output()
            .unwrap();
        let err = String::from_utf8(o.stderr).unwrap();
        assert_eq!(o.status.code(), Some(code), "{args:?}: {err}");
        test_support::assert_one_warning(
            &err,
            "history compaction failed, history was left as it was: ",
        );
    }
    // `allmend watch` without a remote opens the vault itself: it warns before it watches.
    std::fs::remove_file(dir.join(".allmend/local/remote.json")).unwrap();
    let mut watch = Command::new(BIN)
        .envs(test_support::no_user_data())
        .current_dir(dir)
        .env("ALLMEND_LOG", "warn")
        .arg("watch")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut first = String::new();
    std::io::BufRead::read_line(
        &mut std::io::BufReader::new(watch.stdout.take().unwrap()),
        &mut first,
    )
    .unwrap();
    assert!(first.starts_with("Watching "), "{first}");
    watch.kill().unwrap();
    let err = String::from_utf8(watch.wait_with_output().unwrap().stderr).unwrap();
    test_support::assert_one_warning(
        &err,
        "history compaction failed, history was left as it was: ",
    );
}

#[test]
fn r_3_3_12_history_compact() {
    // R-3.3.12, R-3.3.60, docs/decisions/2026-11-27-history-compaction-runs-at-vault-open-at-most-once-a-day.md:
    // `allmend history compact` applies the retention rules now, keeping lines it cannot read.
    let tmp = init();
    let dir = tmp.path();
    let log = dir.join(".allmend/local/history/log.jsonl");
    let now = jiff::Timestamp::now();
    // Opening looked a moment ago, so only the command compacts.
    std::fs::write(
        dir.join(".allmend/local/history/compacted"),
        now.to_string(),
    )
    .unwrap();
    let old = (now - jiff::SignedDuration::from_hours(40 * 24)).to_string();
    let sha = |s: &str| vault_core::vault::ContentHash::of(s.as_bytes()).to_string();
    let future = r#"{"id":"c-000000000000000000000a","op":"copy","from_a_newer":"version"}"#;
    let old_create = format!(
        "{{\"id\":\"c-0000000000000000000001\",\"time\":\"{old}\",\"actor\":\"cli\",\"op\":\"create\",\"path\":\"old.md\",\"before\":null,\"after\":\"{}\"}}\n",
        sha("1")
    );
    let old_modify = format!(
        "{{\"id\":\"c-0000000000000000000002\",\"time\":\"{old}\",\"actor\":\"cli\",\"op\":\"modify\",\"path\":\"old.md\",\"before\":\"{}\",\"after\":\"{}\"}}\n",
        sha("1"),
        sha("2")
    );
    let text = [
        std::fs::read_to_string(&log).unwrap(),
        old_create,
        format!("{future}\n"),
        old_modify,
    ]
    .concat();
    std::fs::write(&log, &text).unwrap();
    let before = text.lines().count() - 1;
    let v = json(dir, &["history", "compact"]);
    assert_eq!(v["records_before"], before);
    assert_eq!(v["records_after"], before - 1);
    assert_eq!(v["unreadable_kept"], 1);
    let after = std::fs::read_to_string(&log).unwrap();
    assert!(after.lines().any(|l| l == future), "{after}");
    let out = ok(dir, &["history", "compact"]);
    assert!(out.starts_with("History compacted: "), "{out}");
    assert!(out.ends_with("1 unreadable line(s) kept\n"), "{out}");
    // `history` with its filters still lists.
    assert_eq!(vault(dir, &["history", "--limit", "1"]).code, 0);
}

#[test]
fn r_3_3_60_history_compact_reports_what_the_daily_compaction_would_have_done() {
    // R-3.3.60, R-3.3.12: regression, the command opened the vault with the daily compaction,
    // which did the work first when it was due (here: never looked before), so the command
    // reported "N change(s) to N, 0 stored version(s) removed".
    let tmp = init();
    let dir = tmp.path();
    let history = dir.join(".allmend/local/history");
    let _ = std::fs::remove_file(history.join("compacted"));
    let old = (jiff::Timestamp::now() - jiff::SignedDuration::from_hours(40 * 24)).to_string();
    let sha = |s: &str| vault_core::vault::ContentHash::of(s.as_bytes()).to_string();
    std::fs::create_dir_all(history.join("blobs")).unwrap();
    for content in ["1", "2"] {
        std::fs::write(history.join("blobs").join(sha(content)), content).unwrap();
    }
    let record = |n: u8, op: &str, before: &str, after: &str| {
        format!(
            "{{\"id\":\"c-000000000000000000000{n}\",\"time\":\"{old}\",\"actor\":\"cli\",\"op\":\"{op}\",\"path\":\"old.md\",\"before\":{before},\"after\":\"{after}\"}}\n"
        )
    };
    let log = history.join("log.jsonl");
    let mut text = std::fs::read_to_string(&log).unwrap_or_default();
    text.push_str(&record(1, "create", "null", &sha("1")));
    text.push_str(&record(
        2,
        "modify",
        &format!("\"{}\"", sha("1")),
        &sha("2"),
    ));
    std::fs::write(&log, &text).unwrap();
    let before = text.lines().count();
    let v = json(dir, &["history", "compact"]);
    assert_eq!(v["records_before"], before, "{v}");
    assert_eq!(v["records_after"], before - 1, "{v}");
    assert_eq!(v["blobs_removed"], 1, "{v}");
}

#[test]
fn r_3_3_68_attach_with_a_task_attaches_the_file_as_the_app_does() {
    // R-3.3.68, R-3.6.39 (decision 2026-12-13-a-task-s-files-and-notes-are-attached-in-its-
    // context-list): `--task` puts the file's link in the task's `Context:` list, as the app's
    // "Attach file" and MCP's `add_attachment` with `task` do; `show` lists what is attached,
    // the notes attached through `--context` too; `--note` with `--task` is refused.
    let (tmp, outside) = trip_with_tickets();
    let dir = tmp.path();
    std::fs::write(dir.join("Plan.md"), "# Plan\n").unwrap();
    let file = outside.path().join("tickets.pdf");
    let file = file.to_str().unwrap();
    let out = ok(dir, &["attach", file, "--task", "t-trip"]);
    assert_eq!(out, "Attached attachments/tickets.pdf to t-trip\n");
    assert_eq!(
        read(dir, "Trip.md"),
        "- [ ] Book flights @id(t-trip)\n  Context:\n    - [[attachments/tickets.pdf]]\n"
    );
    ok(dir, &["edit", "t-trip", "--context", "[[Plan]]"]);
    let shown = ok(dir, &["show", "t-trip"]);
    assert!(
        shown.contains("  attached: attachments/tickets.pdf\n  attached: Plan (Plan.md)\n"),
        "{shown}"
    );
    let v = json(dir, &["show", "t-trip"]);
    assert_eq!(v["attached_notes"][0]["path"], "Plan.md");
    assert_eq!(
        vault(
            dir,
            &["attach", file, "--task", "t-trip", "--note", "Inbox.md"]
        )
        .code,
        2
    );
    assert_eq!(vault(dir, &["attach", file, "--task", "t-none"]).code, 1);
    assert_eq!(vault(dir, &["attach", file]).code, 2);
    // vault-cli#5: `--json` gives `path`, `link` and `task`; the same bytes again keep the
    // link once; `--heading` goes with `--note` only, as MCP refuses it with `task`.
    let v = json(dir, &["attach", file, "--task", "t-trip"]);
    assert_eq!(v["path"], "attachments/tickets.pdf");
    assert_eq!(v["link"], "[[attachments/tickets.pdf]]");
    assert_eq!(v["task"], "t-trip");
    assert_eq!(
        read(dir, "Trip.md")
            .matches("[[attachments/tickets.pdf]]")
            .count(),
        1
    );
    assert_eq!(
        vault(dir, &["attach", file, "--task", "t-trip", "--heading", "H"]).code,
        2
    );
}

/// A vault with the task `t-trip` in `Trip.md`, and a folder outside it holding `tickets.pdf`.
fn trip_with_tickets() -> (tempfile::TempDir, tempfile::TempDir) {
    let tmp = init();
    std::fs::write(
        tmp.path().join("Trip.md"),
        "- [ ] Book flights @id(t-trip)\n",
    )
    .unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("tickets.pdf"), b"%PDF-1.7").unwrap();
    (tmp, outside)
}

#[test]
fn r_3_3_68_attach_reads_a_task_id_as_mcp_does() {
    // vault-cli#3: surrounding whitespace and an `@` are dropped, as `show`, `claim` and MCP
    // read an id; an id that is none says why, not that no task has it.
    let (tmp, outside) = trip_with_tickets();
    let dir = tmp.path();
    let file = outside.path().join("tickets.pdf");
    let file = file.to_str().unwrap();
    let out = ok(dir, &["attach", file, "--task", " @t-trip "]);
    assert_eq!(out, "Attached attachments/tickets.pdf to t-trip\n");
    let bad = vault(dir, &["attach", file, "--task", "not an id"]);
    assert_eq!(bad.code, 1);
    assert!(!bad.err.contains("no task has the id"), "{}", bad.err);
}

#[test]
fn r_3_3_68_attach_copies_the_file_and_links_it() {
    // R-3.3.68 (proposal attachments §Q10(a)), R-3.1.59: lint lists unused attachments as
    // information only.
    let tmp = init();
    let dir = tmp.path();
    let outside = tempfile::tempdir().unwrap();
    let file = outside.path().join("Scan #1.pdf");
    std::fs::write(&file, b"%PDF-1.7 bytes").unwrap();
    let file = file.to_str().unwrap();
    let out = ok(
        dir,
        &["attach", file, "--note", "Trip.md", "--heading", "Files"],
    );
    assert_eq!(out, "Attached attachments/Scan -1.pdf to Trip.md\n");
    assert_eq!(
        std::fs::read(dir.join("attachments/Scan -1.pdf")).unwrap(),
        b"%PDF-1.7 bytes"
    );
    assert_eq!(
        read(dir, "Trip.md"),
        "## Files\n![[attachments/Scan -1.pdf]]\n"
    );
    // The same file again reuses the copy; the link is appended once more.
    let v = json(dir, &["attach", file, "--note", "Inbox.md"]);
    assert_eq!(v["path"], "attachments/Scan -1.pdf");
    assert_eq!(v["link"], "![[attachments/Scan -1.pdf]]");
    let history = json(dir, &["history", "--path", "attachments/Scan -1.pdf"]);
    assert_eq!(history["changes"][0]["actor"], "cli", "{history}");
    // Listing.
    std::fs::write(dir.join("attachments/old.zip"), b"zip").unwrap();
    let listed = ok(dir, &["attachments"]);
    assert_eq!(
        listed,
        "attachments/Scan -1.pdf  14 bytes  linked from Inbox.md, Trip.md\nattachments/old.zip  3 bytes  (no note links to it)\n"
    );
    let only = json(dir, &["attachments", "--note", "Trip.md"]);
    assert_eq!(
        only,
        serde_json::json!({"attachments": [{"path": "attachments/Scan -1.pdf", "size": 14, "linked_from": ["Inbox.md", "Trip.md"]}]})
    );
    // A `--note` that is no vault path is refused, as the MCP tool refuses it.
    assert_eq!(vault(dir, &["attachments", "--note", "../Trip.md"]).code, 1);
    // An unused attachment is information: lint still passes.
    let lint = json(dir, &["lint"]);
    assert_eq!(lint["problems"], 0, "{lint}");
    assert_eq!(
        lint["diagnostics"][0]["code"], "unused-attachment",
        "{lint}"
    );
    // Refusals: a missing file, a note path that is not a note; nothing is written.
    assert_eq!(
        vault(dir, &["attach", "/no/such/file.png", "--note", "Inbox.md"]).code,
        1
    );
    let r = vault(dir, &["attach", file, "--note", "x.png"]);
    assert_eq!(r.code, 1, "{}", r.err);
    // R-3.10.10: a file named as a note is refused, in any letter case, and nothing is written.
    for name in ["Plan.md", "Plan.MD"] {
        let md = outside.path().join(name);
        std::fs::write(&md, b"# Plan\n").unwrap();
        let r = vault(dir, &["attach", md.to_str().unwrap(), "--note", "Inbox.md"]);
        assert_eq!(r.code, 1, "{}", r.err);
        assert!(r.err.contains("notes are added as notes"), "{}", r.err);
        assert!(!dir.join("attachments").join(name).exists());
    }
    let big = outside.path().join("big.bin");
    let f = std::fs::File::create(&big).unwrap();
    f.set_len(32 * 1024 * 1024 + 1).unwrap();
    let r = vault(
        dir,
        &["attach", big.to_str().unwrap(), "--note", "Inbox.md"],
    );
    assert_eq!(r.code, 1);
    assert!(r.err.contains("32 MiB"), "{}", r.err);
    assert!(!dir.join("attachments/big.bin").exists());
}

#[test]
fn r_3_3_69_note_new_and_r_3_3_70_folder_new() {
    // R-3.3.69, R-3.3.70
    let tmp = init();
    let dir = tmp.path();
    let text = ok(dir, &["note", "new", "Plan: Q1", "--folder", "work"]);
    assert_eq!(text, "Created work/Plan- Q1.md\n");
    assert_eq!(read(dir, "work/Plan- Q1.md"), "# Plan: Q1\n");
    let v = json(dir, &["note", "new", "plan: q1", "--folder", "work"]);
    assert_eq!(v["path"], "work/plan- q1 2.md");
    assert!(v["change"].as_str().unwrap().starts_with("c-"));
    // A real, empty folder, no index.md (product owner, 2026-11-27; R-3.10.15).
    let v = json(dir, &["folder", "new", "Areas/Health"]);
    assert_eq!(v["path"], "Areas/Health");
    assert_eq!(v["change"], serde_json::Value::Null);
    assert!(dir.join("Areas/Health").is_dir());
    assert_eq!(
        std::fs::read_dir(dir.join("Areas/Health")).unwrap().count(),
        0
    );
    assert_eq!(
        ok(dir, &["folder", "new", "Areas/Run"]),
        "Created Areas/Run\n"
    );
    // The help says what the command does: an empty folder, no index.md (claims match code).
    let help = ok(dir, &["folder", "--help"]);
    assert!(help.contains("Create an empty folder"), "{help}");
    assert!(!help.contains("index.md"), "{help}");
    // Taken, empty or not: a conflict (R-3.3.53).
    assert_eq!(vault(dir, &["folder", "new", "Areas/Health"]).code, 4);
    assert_eq!(vault(dir, &["folder", "new", "work"]).code, 4);
    // Each create of a file is recorded as the CLI.
    let v = json(dir, &["history", "--path", "work/Plan- Q1.md"]);
    let changes = v["changes"].as_array().unwrap();
    assert!(!changes.is_empty(), "{v}");
    assert!(changes.iter().all(|c| c["actor"] == "cli"), "{v}");
}

#[test]
fn r_3_3_73_help_agents_prints_the_full_guide_without_a_vault() {
    // R-3.3.73: the same text as the MCP resource, from the same source as AGENTS.md's block.
    let outside = tempfile::tempdir().unwrap();
    let r = run_in(outside.path(), &["help", "agents"]);
    assert_eq!(r.code, 0, "{}", r.err);
    assert_eq!(r.out, vault_mcp::full_guide());
    assert!(r.out.starts_with(vault_core::vault::GUIDE_BODY));
    // `help` alone lists the commands, `help <command>` gives its options.
    let all = run_in(outside.path(), &["help"]);
    assert_eq!(all.code, 0);
    assert!(all.out.contains("init") && all.out.contains("help"));
    let new = run_in(outside.path(), &["help", "project", "new"]);
    assert_eq!(new.code, 0);
    assert!(new.out.contains("--key"));
    // As `project new --help` shows them: the full usage line and the global options.
    assert!(
        new.out
            .contains("Usage: allmend project new [OPTIONS] <TITLE>"),
        "{}",
        new.out
    );
    assert!(new.out.contains("--vault") && new.out.contains("--json"));
    // The help shows no internal requirement IDs.
    assert!(
        !all.out.split_whitespace().any(|w| w.contains("(R-")),
        "{}",
        all.out
    );
    let bad = run_in(outside.path(), &["help", "frobnicate"]);
    assert_eq!(bad.code, 2);
    assert!(bad.err.contains("allmend help agents"), "{}", bad.err);
}

#[test]
fn r_3_3_3_init_writes_the_managed_guide_and_no_claude_md() {
    // R-3.3.3, R-3.3.71: AGENTS.md is the managed block; no CLAUDE.md, which Claude Code would
    // read instead of AGENTS.md (R-3.3.75).
    let tmp = init();
    let dir = tmp.path();
    assert_eq!(read(dir, "AGENTS.md"), vault_core::vault::AGENTS_MD);
    assert!(!dir.join("CLAUDE.md").exists());
    // An AGENTS.md of the user's own is never touched; lint gives a hint, information only.
    std::fs::write(dir.join("AGENTS.md"), "# Our rules\n").unwrap();
    let v = json(dir, &["lint"]);
    let text = v.to_string();
    assert!(text.contains("agents-md-unmanaged"), "{text}");
    assert_eq!(read(dir, "AGENTS.md"), "# Our rules\n");
}

#[test]
fn r_3_3_76_search_is_ranked_and_the_index_has_status_and_rebuild() {
    let tmp = init();
    let dir = tmp.path();
    std::fs::write(dir.join("budget.md"), "# Budget\n\nThe plan.\n").unwrap();
    std::fs::write(
        dir.join("notes.md"),
        "# Notes\n\nAbout the budget, budgets and more.\n\n- [ ] Review budget #work\n",
    )
    .unwrap();
    // Best first, with the line and the snippet.
    let text = ok(dir, &["search", "budget"]);
    let first = text.lines().next().unwrap();
    assert_eq!(first, "note Budget  (budget.md:1)", "{text}");
    // `--json`: the ranked hits with snippets, highlights and scores; `--limit`.
    let v = json(dir, &["search", "budget", "--limit", "1"]);
    assert_eq!(v["total"], 3);
    assert_eq!(v["hits"].as_array().unwrap().len(), 1);
    let hit = &v["hits"][0];
    assert_eq!(hit["kind"], "note");
    assert_eq!(hit["snippet"], "# Budget The plan.");
    assert_eq!(
        hit["highlights"][0],
        serde_json::json!({ "start": 2, "end": 8 })
    );
    assert!(hit["score"].as_f64().unwrap() > 0.0);
    assert!(ok(dir, &["search", "budget", "--limit", "1"]).contains("1 of 3 hits"));
    // Query terms filter: the task tagged #work, and its note, which carries the tag.
    let v = json(dir, &["search", "budget", "#work"]);
    assert_eq!(v["total"], 2);
    assert!(
        v["hits"]
            .as_array()
            .unwrap()
            .iter()
            .all(|h| h["path"] == "notes.md")
    );
    let v = json(dir, &["search", "budget", "#work", "--kind", "tasks"]);
    assert_eq!(v["hits"][0]["task"]["title"], "Review budget #work");
    assert_eq!(v["filter"], "#work");
    assert!(ok(dir, &["search", "zzzz"]).contains("no hits"));
    // The index on disk: status, then rebuild.
    let status = json(dir, &["index", "status"]);
    assert_eq!(status["storage"], "disk");
    assert!(status["notes"].as_u64().unwrap() >= 3);
    assert!(dir.join(".allmend/local/search").is_dir());
    let text = ok(dir, &["index", "rebuild"]);
    assert!(
        text.contains(" notes, 1 tasks, ") && text.contains("disk"),
        "{text}"
    );
    // A later process finds the index current and still reports its last update.
    let status = json(dir, &["index", "status"]);
    assert!(status["updated"].is_string(), "{status}");
    assert!(!ok(dir, &["index", "status"]).contains("updated never"));
}

#[test]
fn r_3_2_29_the_cli_stems_in_the_system_language() {
    let tmp = init();
    let dir = tmp.path();
    std::fs::write(dir.join("h.md"), "# Häuser\n").unwrap();
    let status = json_in(dir, "de_CH.UTF-8", &["index", "status"]);
    assert_eq!(status["language"], "german");
    assert_eq!(json_in(dir, "de_CH.UTF-8", &["search", "haus"])["total"], 1);
    assert_eq!(
        json_in(dir, "C", &["index", "status"])["language"],
        "english"
    );
}

#[test]
fn r_3_3_57_ls_names_assignees_and_the_task_tree() {
    // R-3.3.57, R-3.2.32, R-3.2.33: `ls` names each task's assignees as the `assign:` terms that
    // find them, a parent's closed subtasks of how many, and a subtask's parent.
    let tmp = init();
    let dir = tmp.path();
    std::fs::write(
        dir.join("Inbox.md"),
        "# Inbox\n- [ ] Launch @assign(sam) @id(t-1a1a)\n  - [x] Venue @done(2026-11-20)\n  - [ ] Copy @assign(agent:claude)\n",
    )
    .unwrap();
    let ls = ok(dir, &["ls", "in:Inbox.md"]);
    assert!(
        ls.contains("Launch  assign:sam  subtasks 1/2  (Inbox.md:2)"),
        "{ls}"
    );
    assert!(
        ls.contains("Copy  assign:agent:claude  in: Launch  (Inbox.md:4)"),
        "{ls}"
    );
    let mine = ok(dir, &["ls", "assign:agent:claude"]);
    assert_eq!(mine.lines().count(), 1, "{mine}");
    assert!(mine.contains(" Copy  "), "{mine}");
}

#[test]
fn r_3_3_78_edit_adds_and_removes_blockers_and_show_and_ls_name_them() {
    // R-3.3.78, R-3.3.57: `edit --blocked-by` and `--unblock` change `@blocked-by` on the
    // task's line; `show` prints what it waits on and what waits on it; `ls` marks it
    // `is:blocked`, the term that finds it.
    let tmp = init();
    let dir = tmp.path();
    std::fs::write(
        dir.join("Inbox.md"),
        "# Inbox\n- [ ] Ship @id(t-1a1a)\n- [ ] Decide @id(t-2b2b)\n",
    )
    .unwrap();
    ok(dir, &["edit", "t-1a1a", "--blocked-by", "t-2b2b"]);
    assert_eq!(
        std::fs::read_to_string(dir.join("Inbox.md")).unwrap(),
        "# Inbox\n- [ ] Ship @blocked-by(t-2b2b) @id(t-1a1a)\n- [ ] Decide @id(t-2b2b)\n"
    );
    let show = ok(dir, &["show", "t-1a1a"]);
    assert!(
        show.contains("  blocked by: [ ] Decide (t-2b2b)\n"),
        "{show}"
    );
    let show = ok(dir, &["show", "t-2b2b"]);
    assert!(show.contains("  blocks: [ ] Ship (t-1a1a)\n"), "{show}");
    let ls = ok(dir, &["ls", "is:blocked"]);
    assert_eq!(ls.lines().count(), 1, "{ls}");
    assert!(ls.contains(" Ship  is:blocked  (Inbox.md:2)"), "{ls}");
    ok(dir, &["edit", "t-1a1a", "--unblock", "t-2b2b"]);
    assert_eq!(
        std::fs::read_to_string(dir.join("Inbox.md")).unwrap(),
        "# Inbox\n- [ ] Ship @id(t-1a1a)\n- [ ] Decide @id(t-2b2b)\n"
    );
    assert_eq!(ok(dir, &["ls", "is:blocked"]), "");
}

#[test]
fn r_3_3_80_done_takes_an_outcome_and_show_prints_the_answer() {
    // R-3.3.80: `done --outcome` writes the Outcome with the completion; `show` of the task
    // waiting on it prints the blocker's Outcome, ticked options and linked notes.
    let tmp = init();
    let dir = tmp.path();
    std::fs::write(
        dir.join("Inbox.md"),
        "# Inbox\n- [ ] Ship @blocked-by(t-2b2b) @id(t-1a1a)\n- [ ] Which day? @id(t-2b2b)\n  - [ ] Monday\n  - [x] Friday\n",
    )
    .unwrap();
    std::fs::write(dir.join("Plan.md"), "# Plan\n").unwrap();
    ok(
        dir,
        &["done", "t-2b2b", "--outcome", "Friday, see [[Plan]]"],
    );
    let text = std::fs::read_to_string(dir.join("Inbox.md")).unwrap();
    assert!(
        text.contains("\n  Outcome: Friday, see [[Plan]]\n  - [ ] Monday\n"),
        "{text}"
    );
    let show = ok(dir, &["show", "t-1a1a"]);
    assert!(show.contains("  blocked by: [x] Which day? (t-2b2b)\n    outcome: Friday, see [[Plan]]\n    ticked: Friday\n    note: Plan (Plan.md)\n"), "{show}");
}

#[test]
fn r_3_3_123_comment_adds_edits_and_deletes_and_show_prints_them() {
    // R-3.3.123, R-3.1.89: `comment` writes a bullet of the task's `Comments:` list with the
    // time and the actor (`cli`, or the agent with `--as`); `show` numbers them from 1, and
    // `--edit`/`--delete` take that number, for one's own comment only.
    let tmp = init();
    let dir = tmp.path();
    std::fs::write(dir.join("Inbox.md"), "# Inbox\n- [ ] Ship @id(t-1a1a)\n").unwrap();
    assert_eq!(
        ok(dir, &["comment", "t-1a1a", "Tested", "on", "Linux"]),
        "Comments of t-1a1a saved\n"
    );
    ok(
        dir,
        &[
            "comment",
            "t-1a1a",
            "Found it\nsee [[Plan]]",
            "--as",
            "agent:claude",
        ],
    );
    let text = read(dir, "Inbox.md");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[2], "  Comments:", "{text}");
    assert!(lines[3].starts_with("    - 20") && lines[3].ends_with(" cli: Tested on Linux"));
    assert!(lines[4].ends_with(" agent:claude: Found it"), "{text}");
    assert_eq!(lines[5], "      see [[Plan]]");
    let show = ok(dir, &["show", "t-1a1a"]);
    let stamp = &lines[3][6..22];
    assert!(
        show.contains(&format!("  comment 1 ({stamp}, cli): Tested on Linux\n")),
        "{show}"
    );
    assert!(
        show.contains("agent:claude): Found it\n    see [[Plan]]\n"),
        "{show}"
    );
    // Another's comment: refused, nothing written.
    let r = vault(dir, &["comment", "t-1a1a", "--edit", "2", "mine"]);
    assert_eq!(r.code, 1, "{}", r.err);
    assert!(r.err.contains("only its author"), "{}", r.err);
    assert!(
        test_support::error_log_lines(&r.err).is_empty(),
        "{}",
        r.err
    );
    let r = vault(dir, &["comment", "t-1a1a", "--delete", "0"]);
    assert_eq!(r.code, 1, "{}", r.err);
    // No comment 9 of the two: refused, nothing written.
    let r = vault(dir, &["comment", "t-1a1a", "--delete", "9"]);
    assert_eq!(r.code, 1, "{}", r.err);
    assert_eq!(read(dir, "Inbox.md"), text);
    // A refusal is an expected outcome: no error logged (E9).
    assert!(
        test_support::error_log_lines(&r.err).is_empty(),
        "{}",
        r.err
    );
    // One's own; `--json` gives the tool's result.
    let json = ok(
        dir,
        &[
            "--json",
            "comment",
            "t-1a1a",
            "--edit",
            "1",
            "Tested on macOS",
        ],
    );
    let v: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v["task_id"], "t-1a1a", "{json}");
    assert!(
        v["changes"].as_array().is_some_and(|c| !c.is_empty()),
        "{json}"
    );
    assert!(read(dir, "Inbox.md").contains(" cli: Tested on macOS\n"));
    // The same text again: nothing written.
    let edited = read(dir, "Inbox.md");
    assert_eq!(
        ok(
            dir,
            &["comment", "t-1a1a", "--edit", "1", "Tested on macOS"],
        ),
        "Comments of t-1a1a unchanged\n"
    );
    assert_eq!(read(dir, "Inbox.md"), edited);
    ok(
        dir,
        &["comment", "t-1a1a", "--delete", "2", "--as", "agent:claude"],
    );
    ok(dir, &["comment", "t-1a1a", "--delete", "1"]);
    assert_eq!(read(dir, "Inbox.md"), "# Inbox\n- [ ] Ship @id(t-1a1a)\n");
}

#[test]
fn r_3_3_123_expected_guards_a_comment_number_that_moved() {
    // Review question vault-cli#1 (R-3.3.123): with `--expected`, a comment number that no
    // longer has the text read (another comment was deleted, so the numbers moved) writes
    // nothing and exits 4; the text it still has is written; `--expected` alone is refused.
    let tmp = init();
    let dir = tmp.path();
    std::fs::write(dir.join("Inbox.md"), "# Inbox\n- [ ] Ship @id(t-1a1a)\n").unwrap();
    ok(dir, &["comment", "t-1a1a", "First"]);
    ok(dir, &["comment", "t-1a1a", "Second"]);
    ok(dir, &["comment", "t-1a1a", "--delete", "1"]);
    let before = read(dir, "Inbox.md");
    let delete = ["comment", "t-1a1a", "--delete", "1", "--expected", "First"];
    let edit = [
        "comment",
        "t-1a1a",
        "--edit",
        "1",
        "x",
        "--expected",
        "First",
    ];
    for args in [&delete[..], &edit[..]] {
        let r = vault(dir, args);
        assert_eq!(r.code, 4, "{args:?}: {}", r.err);
        assert_eq!(read(dir, "Inbox.md"), before);
    }
    let r = vault(dir, &["comment", "t-1a1a", "more", "--expected", "x"]);
    assert_eq!(r.code, 1, "{}", r.err);
    assert_eq!(read(dir, "Inbox.md"), before);
    let edit = [
        "comment",
        "t-1a1a",
        "--edit",
        "1",
        "Second, edited",
        "--expected",
        "Second",
    ];
    ok(dir, &edit);
    assert!(read(dir, "Inbox.md").contains(" cli: Second, edited\n"));
    let delete = [
        "comment",
        "t-1a1a",
        "--delete",
        "1",
        "--expected",
        "Second, edited",
    ];
    ok(dir, &delete);
    assert_eq!(read(dir, "Inbox.md"), "# Inbox\n- [ ] Ship @id(t-1a1a)\n");
}

#[test]
fn r_3_3_78_show_names_a_missing_blocker_and_a_blocked_task_without_an_id() {
    // R-3.3.78 (review finding vault-cli#1): a blocker no task has prints as `(missing) <id>`;
    // a blocked task without an `@id` is named by its place. `edit --help` lists the blocker
    // options the guide gives.
    let tmp = init();
    let dir = tmp.path();
    let inbox = "# Inbox\n- [ ] Ship @blocked-by(t-9z9z) @id(t-1a1a)\n- [ ] Decide @id(t-2b2b)\n- [ ] Wait @blocked-by(t-2b2b)\n";
    std::fs::write(dir.join("Inbox.md"), inbox).unwrap();
    let show = ok(dir, &["show", "t-1a1a"]);
    assert!(show.contains("  blocked by: (missing) t-9z9z\n"), "{show}");
    let show = ok(dir, &["show", "t-2b2b"]);
    assert!(show.contains("  blocks: [ ] Wait (Inbox.md:4)\n"), "{show}");
    assert_eq!(read(dir, "Inbox.md"), inbox);
    let help = ok(dir, &["edit", "--help"]);
    assert!(
        help.contains("--blocked-by <BLOCKED_BY>") && help.contains("--unblock <UNBLOCK>"),
        "{help}"
    );
}

#[test]
fn r_3_3_78_edit_refuses_a_blocker_id_more_than_one_task_has() {
    // R-3.3.78, R-3.3.53 (review question vault-core-session#1; assumed 2026-11-29, not
    // confirmed): `t-2b2b` is on two tasks, so `--blocked-by t-2b2b` names no one blocker:
    // exit 1 with the message naming the id and `lint --fix`, nothing written; once `lint --fix`
    // has given the copy its own id, the same command links the first.
    let tmp = init();
    let dir = tmp.path();
    let inbox = "# Inbox\n- [ ] Ship @id(t-1a1a)\n- [ ] Decide @id(t-2b2b)\n- [ ] Decide again @id(t-2b2b)\n";
    std::fs::write(dir.join("Inbox.md"), inbox).unwrap();
    let r = vault(dir, &["edit", "t-1a1a", "--blocked-by", "t-2b2b"]);
    assert_eq!(r.code, 1, "{}{}", r.out, r.err);
    assert!(
        r.err
            .starts_with("error: `t-2b2b` is the id of more than one task")
            && r.err.contains("allmend lint --fix"),
        "{}",
        r.err
    );
    assert_eq!(read(dir, "Inbox.md"), inbox);
    ok(dir, &["lint", "--fix"]);
    ok(dir, &["edit", "t-1a1a", "--blocked-by", "t-2b2b"]);
    let after = read(dir, "Inbox.md");
    assert!(
        after.starts_with(
            "# Inbox\n- [ ] Ship @blocked-by(t-2b2b) @id(t-1a1a)\n- [ ] Decide @id(t-2b2b)\n"
        ),
        "{after}"
    );
}

#[test]
fn r_3_3_78_edit_refuses_set_and_unset_of_blocked_by() {
    // R-3.3.78 (review question vault-mcp#5; assumed 2026-11-29, not confirmed): `--set` and
    // `--unset` cannot write `@blocked-by` past the id checks; exit 1 naming `--blocked-by` and
    // `--unblock`, nothing written. Other `--set`/`--unset` keys still work.
    let tmp = init();
    let dir = tmp.path();
    let inbox = "# Inbox\n- [ ] Ship @blocked-by(t-2b2b) @id(t-1a1a)\n- [ ] Decide @id(t-2b2b)\n";
    std::fs::write(dir.join("Inbox.md"), inbox).unwrap();
    for args in [
        &["--set", "blocked-by=t-zzzz"][..],
        &["--set", "blocked-by=t-1a1a"],
        &["--set", " blocked-by "],
        &["--unset", "blocked-by"],
        &["--set", "client=acme", "--unset", "blocked-by"],
    ] {
        let mut all = vec!["edit", "t-1a1a"];
        all.extend_from_slice(args);
        let r = vault(dir, &all);
        assert_eq!(r.code, 1, "{args:?}: {}{}", r.out, r.err);
        assert!(
            r.err.contains("--blocked-by <id>") && r.err.contains("--unblock <id>"),
            "{args:?}: {}",
            r.err
        );
        assert_eq!(read(dir, "Inbox.md"), inbox, "{args:?}");
    }
    ok(
        dir,
        &["edit", "t-1a1a", "--set", "client=acme", "--set", "urgent"],
    );
    ok(dir, &["edit", "t-1a1a", "--unset", "urgent"]);
    assert_eq!(
        read(dir, "Inbox.md"),
        "# Inbox\n- [ ] Ship @blocked-by(t-2b2b) @id(t-1a1a) @client(acme)\n- [ ] Decide @id(t-2b2b)\n"
    );
}

#[cfg(unix)]
#[test]
fn r_3_6_73_add_gui_starts_the_desktop_app_for_quick_capture() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let seen = tmp.path().join("args");
    let app = tmp.path().join("app.sh");
    std::fs::write(
        &app,
        format!("#!/bin/sh\nprintf '%s' \"$*\" > '{}'\n", seen.display()),
    )
    .unwrap();
    std::fs::set_permissions(&app, std::fs::Permissions::from_mode(0o755)).unwrap();
    // No vault is needed: the app captures into its own open vault (R-3.6.4).
    let o = Command::new(BIN)
        .envs(test_support::no_user_data())
        .current_dir(tmp.path())
        .env("ALLMEND_LOG", "error")
        .env("ALLMEND_APP", &app)
        .args(["add", "--gui"])
        .output()
        .unwrap();
    assert_eq!(
        o.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(o.stdout.is_empty(), "printed: {:?}", o.stdout);
    // The shell creates the file before it writes to it: wait for the content, not the file.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let read = || std::fs::read_to_string(&seen).unwrap_or_default();
    while read() != "--capture" && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(read(), "--capture");
    // A program that isn't there: exit code 1, with its path.
    let o = Command::new(BIN)
        .envs(test_support::no_user_data())
        .env("ALLMEND_APP", tmp.path().join("missing"))
        .args(["add", "--gui"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("could not start"));
}

#[test]
fn r_3_6_73_add_takes_text_or_gui_not_both() {
    let tmp = init();
    // Text with --gui, or neither: invalid usage (R-3.3.53).
    assert_eq!(vault(tmp.path(), &["add", "--gui", "Call Bob"]).code, 2);
    assert_eq!(
        vault(tmp.path(), &["add", "--gui", "--locale", "en-GB"]).code,
        2
    );
    assert_eq!(vault(tmp.path(), &["add"]).code, 2);
}

/// Runs a command with `input` on stdin that must succeed without logging an error (E9).
fn ok_fed(dir: &Path, args: &[&str], input: &str) -> String {
    let r = fed(dir, args, input);
    assert_eq!(r.code, 0, "{args:?}: {}{}", r.out, r.err);
    let errors = test_support::error_log_lines(&r.err);
    assert!(errors.is_empty(), "{args:?} logged errors: {errors:#?}");
    r.out
}

/// Runs a command on the vault `dir` with `input` on stdin, whatever its exit code.
fn fed(dir: &Path, args: &[&str], input: &str) -> Run {
    let mut all = vec!["--vault", dir.to_str().unwrap()];
    all.extend_from_slice(args);
    run_fed(dir, &all, "UTC", LANG, input.as_bytes())
}

/// Runs a command with `input` on stdin that must be refused with exit `code`, an expected
/// outcome, without logging an error (E9).
fn refused(dir: &Path, args: &[&str], input: &str, code: i32) -> Run {
    let r = fed(dir, args, input);
    assert_eq!(r.code, code, "{args:?}: {}{}", r.out, r.err);
    let errors = test_support::error_log_lines(&r.err);
    assert!(errors.is_empty(), "{args:?} logged errors: {errors:#?}");
    r
}

/// The actors of the changes to `path`, oldest first.
fn actors(dir: &Path, path: &str) -> Vec<String> {
    json(dir, &["history", "--path", path])["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["actor"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn r_3_3_84_note_show_and_write_compare_and_swap_as_an_agent() {
    // R-3.3.84: the note commands run MCP's note tools, attributed to `--as agent:<name>`.
    let tmp = init();
    let dir = tmp.path();
    std::fs::create_dir(dir.join("work")).unwrap();
    std::fs::write(dir.join("work/plan.md"), "# Launch plan\n\nDraft.\n").unwrap();
    // By path, file name or title, as a link names it (R-3.1.49).
    for name in ["work/plan.md", "work/plan", "plan", "launch plan"] {
        assert_eq!(
            ok(dir, &["note", "show", name]),
            "# Launch plan\n\nDraft.\n"
        );
    }
    let shown = json(dir, &["note", "show", "Launch plan"]);
    assert_eq!(shown["path"], "work/plan.md");
    assert_eq!(shown["content"], "# Launch plan\n\nDraft.\n");
    let rev = shown["rev"].as_str().unwrap().to_owned();
    let r = refused(dir, &["note", "show", "Nowhere"], "", 1);
    assert!(r.err.contains("no note is called `Nowhere`"), "{}", r.err);

    // A note that exists is replaced only with the rev it was read at (compare-and-swap).
    let r = refused(dir, &["note", "write", "plan"], "# Other\n", 1);
    assert!(
        r.err.contains("exists; to replace its text, pass --if-rev"),
        "{}",
        r.err
    );
    let as_claude = ["--as", "agent:claude", "--instance", "laptop-1"];
    let mut args = vec!["note", "write", "plan", "--if-rev", &rev];
    args.extend_from_slice(&as_claude);
    let out = ok_fed(dir, &args, "# Launch plan\n\nFinal.\n");
    assert!(out.starts_with("Wrote work/plan.md (rev "), "{out}");
    assert_eq!(read(dir, "work/plan.md"), "# Launch plan\n\nFinal.\n");
    assert_eq!(actors(dir, "work/plan.md").last().unwrap(), "agent:claude");
    // Its use is noted as its presence, with the instance (R-3.3.83).
    let presence: Value =
        serde_json::from_str(&read(dir, ".allmend/local/agents/claude.json")).unwrap();
    assert_eq!(presence["name"], "claude");
    assert_eq!(presence["instance"], "laptop-1");
    assert_eq!(presence["client"], Value::Null);
    assert_eq!(presence["read_only"], false);
    // How it reached the vault's folder (R-3.3.83).
    assert_eq!(
        presence["mount"],
        vault_core::vault::presence::mount_of(dir).as_str()
    );
    // The same text again changes nothing.
    let now = json(dir, &["note", "show", "plan"])["rev"]
        .as_str()
        .unwrap()
        .to_owned();
    let out = ok_fed(
        dir,
        &["note", "write", "plan", "--if-rev", &now],
        "# Launch plan\n\nFinal.\n",
    );
    assert_eq!(out, format!("Unchanged work/plan.md (rev {now})\n"));
    // The rev read before that write is stale now: refused, and nothing is written.
    let r = refused(
        dir,
        &["note", "write", "plan", "--if-rev", &rev],
        "# Lost\n",
        1,
    );
    assert!(r.err.contains("has changed since that rev"), "{}", r.err);
    assert_eq!(read(dir, "work/plan.md"), "# Launch plan\n\nFinal.\n");
}

#[test]
fn r_3_3_84_note_write_creates_and_append_appends() {
    // R-3.3.84: `note write` creates a note at a `.md` path; `note append` is `append_to_note`.
    let tmp = init();
    let dir = tmp.path();
    // A new note, from a file; without `--as`, the actor is `cli`.
    let source = dir.join("source.txt");
    std::fs::write(&source, "# Ideas\n").unwrap();
    let v = json(
        dir,
        &[
            "note",
            "write",
            "ideas.md",
            "--file",
            source.to_str().unwrap(),
        ],
    );
    assert_eq!(v["path"], "ideas.md");
    assert_eq!(v["changes"][0]["path"], "ideas.md");
    assert_eq!(read(dir, "ideas.md"), "# Ideas\n");
    assert_eq!(actors(dir, "ideas.md"), ["cli"]);
    // Text that is not UTF-8 is refused.
    std::fs::write(&source, b"# \xff\n").unwrap();
    let r = refused(
        dir,
        &[
            "note",
            "write",
            "bytes.md",
            "--file",
            source.to_str().unwrap(),
        ],
        "",
        1,
    );
    assert!(r.err.contains("not UTF-8"), "{}", r.err);
    assert!(!dir.join("bytes.md").exists());
    // A name that is no note and no `.md` path: nothing to create.
    let r = refused(dir, &["note", "write", "Brand new"], "x\n", 1);
    assert!(
        r.err.contains("give a vault path ending in `.md`"),
        "{}",
        r.err
    );

    // Append, from an argument or from stdin, under a heading.
    ok(
        dir,
        &["note", "append", "ideas", "- one", "--as", "agent:claude"],
    );
    ok_fed(
        dir,
        &["note", "append", "ideas", "--heading", "Later"],
        "- two\n",
    );
    let text = read(dir, "ideas.md");
    assert!(
        text.starts_with("# Ideas\n") && text.contains("- one"),
        "{text}"
    );
    assert!(
        text.contains("## Later\n") && text.ends_with("- two\n"),
        "{text}"
    );
    assert_eq!(actors(dir, "ideas.md"), ["cli", "agent:claude", "cli"]);
    // Appending to a `.md` path no note has creates the note.
    ok(dir, &["note", "append", "fresh.md", "- x"]);
    assert_eq!(read(dir, "fresh.md"), "- x\n");
    assert_eq!(actors(dir, "fresh.md"), ["cli"]);
    // A rev for a note that does not exist: refused, and nothing is written.
    let rev = json(dir, &["note", "show", "ideas"])["rev"]
        .as_str()
        .unwrap()
        .to_owned();
    let r = refused(
        dir,
        &["note", "write", "gone.md", "--if-rev", &rev],
        "# Gone\n",
        1,
    );
    assert!(
        r.err
            .contains("`gone.md` no longer exists; leave out --if-rev to create it"),
        "{}",
        r.err
    );
    assert!(!dir.join("gone.md").exists());
}

#[test]
fn r_3_3_83_a_presence_the_cli_cannot_write_is_one_warning() {
    // R-3.3.83, R-3.3.84: presence is only "last used" on this device; a presence folder that
    // cannot be written costs one warning, and the command still does its work. A file where
    // the folder belongs stands in for one that cannot be written.
    let tmp = init();
    let dir = tmp.path();
    let agents = dir.join(".allmend/local/agents");
    let _ = std::fs::remove_dir_all(&agents);
    std::fs::write(&agents, "not a folder").unwrap();
    let o = Command::new(BIN)
        .envs(test_support::no_user_data())
        .current_dir(dir)
        .env("ALLMEND_LOG", "warn")
        .args(["note", "append", "Inbox", "- from x", "--as", "agent:x"])
        .output()
        .unwrap();
    let err = String::from_utf8(o.stderr).unwrap();
    assert_eq!(o.status.code(), Some(0), "{err}");
    test_support::assert_one_warning(&err, "could not note the agent's presence: ");
    assert!(read(dir, "Inbox.md").contains("- from x"));
    assert_eq!(actors(dir, "Inbox.md").last().unwrap(), "agent:x");
}

#[test]
fn r_3_3_84_note_edit_is_edit_note_as_an_agent() {
    // R-3.3.84: `note edit` is MCP's `edit_note`, with its refusals.
    let tmp = init();
    let dir = tmp.path();
    // Edit: a literal match that must occur exactly once, with MCP's refusals.
    std::fs::write(dir.join("todo.md"), "# Todo\n\nfix a, fix b\n").unwrap();
    let r = refused(
        dir,
        &["note", "edit", "todo", "--replace", "fix", "--with", "do"],
        "",
        1,
    );
    assert!(
        r.err.contains("`fix` occurs 2 times; make it unique"),
        "{}",
        r.err
    );
    let r = refused(
        dir,
        &["note", "edit", "todo", "--replace", "fix c", "--with", "x"],
        "",
        1,
    );
    assert!(r.err.contains("does not occur in the note"), "{}", r.err);
    assert_eq!(read(dir, "todo.md"), "# Todo\n\nfix a, fix b\n");
    let todo_rev = json(dir, &["note", "show", "todo"])["rev"]
        .as_str()
        .unwrap()
        .to_owned();
    let args = [
        "note",
        "edit",
        "todo",
        "--replace",
        "fix a",
        "--with",
        "-done a",
        "--replace",
        "b",
        "--with",
        "B",
        "--if-rev",
        &todo_rev,
        "--as",
        "agent:claude",
    ];
    ok(dir, &args);
    assert_eq!(read(dir, "todo.md"), "# Todo\n\n-done a, fix B\n");
    assert_eq!(actors(dir, "todo.md").last().unwrap(), "agent:claude");
    // Text starting with `-` is text, not an option.
    ok(
        dir,
        &[
            "note",
            "edit",
            "todo",
            "--replace",
            "-done a",
            "--with",
            "done a",
        ],
    );
    ok(
        dir,
        &[
            "note",
            "edit",
            "todo",
            "--replace",
            "done a",
            "--with",
            "-done a",
        ],
    );
    // The rev is stale now.
    let args = [
        "note",
        "edit",
        "todo",
        "--replace",
        "B",
        "--with",
        "C",
        "--if-rev",
        &todo_rev,
    ];
    refused(dir, &args, "", 1);
    assert_eq!(read(dir, "todo.md"), "# Todo\n\n-done a, fix B\n");
    // Each --replace needs its --with.
    refused(
        dir,
        &[
            "note",
            "edit",
            "todo",
            "--replace",
            "a",
            "--replace",
            "B",
            "--with",
            "x",
        ],
        "",
        2,
    );
}

#[test]
fn r_3_3_84_as_takes_only_an_agent_and_instance_needs_it() {
    // R-3.3.84, R-3.3.82: `--as` is checked as `allmend mcp --as` is.
    let tmp = init();
    let dir = tmp.path();
    // `--as` names an agent; `--instance` needs it.
    let r = refused(dir, &["note", "show", "Inbox", "--as", "user:sam"], "", 1);
    assert!(r.err.contains("--as takes an agent"), "{}", r.err);
    refused(dir, &["note", "show", "Inbox", "--instance", "x"], "", 2);
}

#[test]
fn r_3_3_85_note_rename_rewrites_the_links_to_it() {
    // R-3.3.85: `rename` is the app's rename (R-3.6.42): the file name made portable, the
    // heading left as written, every link to it rewritten, as the agent.
    let tmp = init();
    let dir = tmp.path();
    std::fs::write(dir.join("Venue.md"), "# Venue\n").unwrap();
    std::fs::write(
        dir.join("Plan.md"),
        "# Plan\n\nSee [[Venue]] and [[Venue#Map]].\n",
    )
    .unwrap();
    let out = ok(
        dir,
        &[
            "note",
            "rename",
            "venue",
            "Venue: final",
            "--as",
            "agent:claude",
        ],
    );
    assert_eq!(out, "Renamed Venue.md to Venue- final.md\n");
    assert!(!dir.join("Venue.md").exists());
    assert_eq!(read(dir, "Venue- final.md"), "# Venue\n");
    assert_eq!(
        read(dir, "Plan.md"),
        "# Plan\n\nSee [[Venue- final]] and [[Venue- final#Map]].\n"
    );
    assert_eq!(actors(dir, "Plan.md").last().unwrap(), "agent:claude");
    assert_eq!(
        actors(dir, "Venue- final.md").last().unwrap(),
        "agent:claude"
    );
    // A name another note has: a conflict, nothing renamed.
    refused(dir, &["note", "rename", "Venue- final", "Plan"], "", 4);
    assert_eq!(read(dir, "Venue- final.md"), "# Venue\n");
    let v = json(dir, &["note", "rename", "Venue- final", "Venue"]);
    assert_eq!(v["from"], "Venue- final.md");
    assert_eq!(v["path"], "Venue.md");
    assert!(!v["changes"].as_array().unwrap().is_empty(), "{v}");
}

#[test]
fn r_3_3_85_note_move_rewrites_the_links_to_it() {
    // R-3.3.85: `move` keeps the file name and rewrites the links to the note.
    let tmp = init();
    let dir = tmp.path();
    std::fs::write(dir.join("Venue.md"), "# Venue\n").unwrap();
    std::fs::write(dir.join("Plan.md"), "# Plan\n\n[the venue](Venue.md)\n").unwrap();
    let v = json(
        dir,
        &[
            "note",
            "move",
            "Venue",
            "Events/2027",
            "--as",
            "agent:claude",
        ],
    );
    assert_eq!(v["from"], "Venue.md");
    assert_eq!(v["path"], "Events/2027/Venue.md");
    assert_eq!(read(dir, "Events/2027/Venue.md"), "# Venue\n");
    assert_eq!(
        read(dir, "Plan.md"),
        "# Plan\n\n[the venue](Events/2027/Venue.md)\n"
    );
    assert_eq!(
        actors(dir, "Events/2027/Venue.md").last().unwrap(),
        "agent:claude"
    );
    // Back to the vault's root.
    assert_eq!(
        ok(dir, &["note", "move", "Events/2027/Venue.md", ""]),
        "Moved Events/2027/Venue.md to Venue.md\n"
    );
    assert_eq!(read(dir, "Plan.md"), "# Plan\n\n[the venue](Venue.md)\n");
}

#[test]
fn r_3_3_85_note_delete_is_undone_by_undo() {
    // R-3.3.85: a delete goes through history, and `allmend undo` brings the note back.
    let tmp = init();
    let dir = tmp.path();
    std::fs::write(dir.join("Old.md"), "# Old\n\nKeep me.\n").unwrap();
    let v = json(dir, &["note", "delete", "Old", "--as", "agent:claude"]);
    assert_eq!(v["path"], "Old.md");
    let change = v["change"].as_str().unwrap().to_owned();
    assert!(!dir.join("Old.md").exists());
    assert_eq!(actors(dir, "Old.md").last().unwrap(), "agent:claude");
    refused(dir, &["note", "delete", "Old"], "", 1);
    ok(dir, &["undo", &change]);
    assert_eq!(read(dir, "Old.md"), "# Old\n\nKeep me.\n");
    let out = ok(dir, &["note", "delete", "Old.md"]);
    assert!(out.starts_with("Deleted Old.md; `allmend undo c-"), "{out}");
}

#[test]
fn r_3_3_86_file_add_rename_move_and_delete() {
    // R-3.3.86: the notes tree's file ops (R-3.10.25, R-3.10.26) on files that are not notes.
    let tmp = init();
    let dir = tmp.path();
    let outside = tempfile::tempdir().unwrap();
    let pdf = outside.path().join("Receipt 1.pdf");
    std::fs::write(&pdf, b"%PDF-1.7").unwrap();
    let pdf = pdf.to_str().unwrap();
    let v = json(
        dir,
        &[
            "file",
            "add",
            pdf,
            "--folder",
            "Money",
            "--as",
            "agent:claude",
        ],
    );
    assert_eq!(v["path"], "Money/Receipt 1.pdf");
    assert_eq!(v["link"], "![[Money/Receipt 1.pdf]]");
    assert_eq!(
        std::fs::read(dir.join("Money/Receipt 1.pdf")).unwrap(),
        b"%PDF-1.7"
    );
    assert_eq!(actors(dir, "Money/Receipt 1.pdf"), ["agent:claude"]);
    let png = outside.path().join("map.png");
    std::fs::write(&png, b"png").unwrap();
    assert_eq!(
        ok(dir, &["file", "add", png.to_str().unwrap()]),
        "Added map.png\n"
    );
    // A taken name is refused, never overwritten (R-3.10.26).
    refused(dir, &["file", "add", pdf, "--folder", "Money"], "", 4);
    // A note is no file here.
    let r = refused(dir, &["file", "delete", "Inbox.md"], "", 1);
    assert!(r.err.contains("is a note"), "{}", r.err);

    std::fs::write(
        dir.join("Taxes.md"),
        "# Taxes\n\n![[Money/Receipt 1.pdf]]\n",
    )
    .unwrap();
    let out = ok(
        dir,
        &["file", "rename", "Money/Receipt 1.pdf", "receipt.pdf"],
    );
    assert_eq!(out, "Renamed Money/Receipt 1.pdf to Money/receipt.pdf\n");
    assert_eq!(read(dir, "Taxes.md"), "# Taxes\n\n![[Money/receipt.pdf]]\n");
    let v = json(dir, &["file", "move", "Money/receipt.pdf", "Archive"]);
    assert_eq!(v["path"], "Archive/receipt.pdf");
    assert_eq!(
        read(dir, "Taxes.md"),
        "# Taxes\n\n![[Archive/receipt.pdf]]\n"
    );
    let v = json(
        dir,
        &[
            "file",
            "delete",
            "Archive/receipt.pdf",
            "--as",
            "agent:claude",
        ],
    );
    assert!(!dir.join("Archive/receipt.pdf").exists());
    ok(dir, &["undo", v["change"].as_str().unwrap()]);
    assert_eq!(
        std::fs::read(dir.join("Archive/receipt.pdf")).unwrap(),
        b"%PDF-1.7"
    );
}

#[test]
fn r_3_3_126_note_delete_redirect_points_links_at_the_kept_note() {
    // R-3.3.126, R-3.3.125: merging notes from the command line.
    let tmp = init();
    let dir = tmp.path();
    std::fs::write(dir.join("Draft.md"), "# Draft\n").unwrap();
    std::fs::create_dir_all(dir.join("Plans")).unwrap();
    std::fs::write(dir.join("Plans/Roadmap.md"), "# Roadmap\n").unwrap();
    let home = "# Home\n\n[[Draft]] and [[Draft#Goals|goals]]\n";
    std::fs::write(dir.join("Home.md"), home).unwrap();
    // A missing kept note is exit 1 and nothing changes.
    refused(
        dir,
        &["note", "delete", "Draft", "--redirect", "Nope"],
        "",
        1,
    );
    assert!(dir.join("Draft.md").exists());
    let v = json(
        dir,
        &[
            "note",
            "delete",
            "Draft",
            "--redirect",
            "Roadmap",
            "--as",
            "agent:claude",
        ],
    );
    assert_eq!(v["path"], "Draft.md");
    let changes = change_ids(&v);
    assert_eq!(changes.len(), 2, "{v}");
    assert_eq!(v["change"], changes[1]);
    assert!(!dir.join("Draft.md").exists());
    assert_eq!(
        read(dir, "Home.md"),
        "# Home\n\n[[Roadmap]] and [[Roadmap#Goals|goals]]\n"
    );
    assert_eq!(actors(dir, "Home.md").last().unwrap(), "agent:claude");
    for c in changes.iter().rev() {
        ok(dir, &["undo", c]);
    }
    assert_eq!(read(dir, "Home.md"), home);
    assert_eq!(read(dir, "Draft.md"), "# Draft\n");
}

#[test]
fn r_3_3_126_folder_move_and_delete() {
    // R-3.3.126: a folder moves with everything in it, and is deleted only with `--recursive`
    // when it holds anything.
    let tmp = init();
    let dir = tmp.path();
    std::fs::create_dir_all(dir.join("Old/deep")).unwrap();
    std::fs::write(dir.join("Old/a.md"), "# A\n").unwrap();
    std::fs::write(dir.join("Old/deep/b.md"), "# B\n").unwrap();
    std::fs::write(dir.join("Home.md"), "[[Old/a]]\n").unwrap();
    // Not a folder, or nothing there: exit 1.
    let r = refused(dir, &["folder", "move", "Home.md", "X"], "", 1);
    assert!(r.err.contains("is not a folder"), "{}", r.err);
    refused(dir, &["folder", "delete", "Nothing"], "", 1);
    // `--instance` needs `--as`: exit 2 (R-3.3.84).
    refused(dir, &["folder", "delete", "Old", "--instance", "x"], "", 2);
    // The views folder stays where it is, as other invalid input: exit 1, nothing changed.
    let r = refused(dir, &["folder", "move", "views", "Saved"], "", 1);
    assert!(r.err.contains("views folder"), "{}", r.err);
    let r = refused(dir, &["folder", "delete", "views", "--recursive"], "", 1);
    assert!(r.err.contains("views folder"), "{}", r.err);
    assert!(dir.join("views").is_dir() && !dir.join("Saved").exists());
    let v = json(
        dir,
        &[
            "folder",
            "move",
            "Old",
            "Archive/2026/Old",
            "--as",
            "agent:claude",
        ],
    );
    assert_eq!(v["from"], "Old");
    assert_eq!(v["path"], "Archive/2026/Old");
    assert_eq!(read(dir, "Archive/2026/Old/deep/b.md"), "# B\n");
    assert_eq!(read(dir, "Home.md"), "[[Archive/2026/Old/a]]\n");
    assert_eq!(
        actors(dir, "Archive/2026/Old/a.md").last().unwrap(),
        "agent:claude"
    );
    // A taken path: exit 4, nothing overwritten.
    std::fs::create_dir_all(dir.join("Taken")).unwrap();
    std::fs::write(dir.join("Taken/x.md"), "# X\n").unwrap();
    refused(dir, &["folder", "move", "Archive/2026/Old", "Taken"], "", 4);
    // Not empty: exit 1 without `--recursive`.
    let r = refused(dir, &["folder", "delete", "Archive/2026/Old"], "", 1);
    assert!(r.err.contains("recursive"), "{}", r.err);
    assert!(dir.join("Archive/2026/Old/a.md").exists());
    let out = ok(
        dir,
        &["folder", "delete", "Archive/2026/Old", "--recursive"],
    );
    assert!(
        out.starts_with("Deleted Archive/2026/Old; `allmend undo` with each of these"),
        "{out}"
    );
    assert!(!dir.join("Archive/2026/Old/a.md").exists());
    let ids: Vec<&str> = out
        .trim_end()
        .rsplit(": ")
        .next()
        .unwrap()
        .split(' ')
        .collect();
    assert_eq!(ids.len(), 2, "{out}");
    for id in ids {
        ok(dir, &["undo", id]);
    }
    assert_eq!(read(dir, "Archive/2026/Old/deep/b.md"), "# B\n");
    // `--json`: the path, every change oldest first as history lists them, and the last one.
    let v = json(
        dir,
        &["folder", "delete", "Archive/2026/Old", "--recursive"],
    );
    assert_eq!(v["path"], "Archive/2026/Old");
    let listed = change_ids(&v);
    assert_eq!(listed.len(), 2, "{v}");
    assert_eq!(v["change"], listed[1], "{v}");
    let history = json(dir, &["history"]);
    let ids: Vec<&str> = history["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids[ids.len() - 2..], listed, "{history}");
    // An empty folder is deleted without `--recursive`, with no change to undo.
    std::fs::create_dir_all(dir.join("Empty")).unwrap();
    assert_eq!(ok(dir, &["folder", "delete", "Empty"]), "Deleted Empty\n");
    assert!(!dir.join("Empty").exists());
    std::fs::create_dir_all(dir.join("Empty")).unwrap();
    let v = json(dir, &["folder", "delete", "Empty"]);
    assert_eq!(v["changes"], serde_json::json!([]), "{v}");
    assert_eq!(v["change"], Value::Null, "{v}");
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(24))]

    /// R-3.3.84: `note write` of any text, then `note show`, gives the text back byte for byte.
    #[test]
    fn r_3_3_84_note_write_then_show_round_trips(text in "(?s)(.|\r\n|\r|\n){0,200}") {
        let tmp = init();
        let dir = tmp.path();
        ok_fed(dir, &["note", "write", "round.md"], &text);
        proptest::prop_assert_eq!(&ok(dir, &["note", "show", "round.md"]), &text);
        proptest::prop_assert_eq!(&read(dir, "round.md"), &text);
        // Once more over the note it wrote, with its rev.
        let rev = json(dir, &["note", "show", "round.md"])["rev"].as_str().unwrap().to_owned();
        let again = format!("{text}\n# More\n");
        ok_fed(dir, &["note", "write", "round.md", "--if-rev", &rev], &again);
        proptest::prop_assert_eq!(&ok(dir, &["note", "show", "round.md"]), &again);
    }
}

#[test]
fn r_3_3_84_note_write_and_append_outside_a_vault_say_so_without_reading_stdin() {
    // Review finding: they read stdin before looking for the vault, so outside one they waited
    // for input instead of saying "no vault" (exit 3, R-3.3.53). Stdin stays open and empty here.
    let tmp = tempfile::tempdir().unwrap();
    for args in [["note", "write", "Idea.md"], ["note", "append", "Idea.md"]] {
        let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_allmend"))
            .args(args)
            .current_dir(tmp.path())
            .env("TZ", "UTC")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let _open_stdin = child.stdin.take();
        let start = std::time::Instant::now();
        let status = loop {
            if let Some(s) = child.try_wait().unwrap() {
                break Some(s);
            }
            if start.elapsed() > std::time::Duration::from_secs(10) {
                child.kill().unwrap();
                break None;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        let status = status.unwrap_or_else(|| panic!("{args:?} waited on stdin outside a vault"));
        assert_eq!(status.code(), Some(3), "{args:?}");
        // The exit is the "no vault" one, and the expected outcome isn't logged as an error (E9).
        let mut err = String::new();
        std::io::Read::read_to_string(&mut child.stderr.take().unwrap(), &mut err).unwrap();
        assert!(err.starts_with("error: no vault here"), "{args:?}: {err}");
        assert_eq!(
            test_support::error_log_lines(&err),
            Vec::<&str>::new(),
            "{args:?}"
        );
    }
}

/// A POSIX command line of bare and single-quoted words (with `\'`) split into its words.
fn posix_words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ' ' => words.extend(word.take()),
            '\'' => {
                let w = word.get_or_insert_with(String::new);
                for q in chars.by_ref() {
                    if q == '\'' {
                        break;
                    }
                    w.push(q);
                }
            }
            '\\' => {
                if let Some(n) = chars.next() {
                    word.get_or_insert_with(String::new).push(n);
                }
            }
            c => word.get_or_insert_with(String::new).push(c),
        }
    }
    words.extend(word);
    words
}

#[test]
fn r_3_3_91_the_prompts_cli_fallback_leaves_out_what_the_person_removed() {
    // Review questions app-ui-core#2 and vault-core-session#7: the command the ready prompt
    // gives an agent without MCP runs as written and leaves out the one task the person removed
    // (a task without an id, by `path:line`). A note is a link, never its content, so there is
    // no secret check (decision
    // 2026-11-30-a-context-pack-is-text-and-links-the-agent-follows-the-links).
    let tmp = init();
    let dir = tmp.path();
    std::fs::write(
        dir.join("Plan.md"),
        "# Plan\n- [ ] Parent\n  - [ ] Draft the shortlist, see [[Bob's keys]] @id(t-plan)\n  - [ ] Sibling one\n  - [ ] Sibling two\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("Bob's keys.md"),
        "# Keys\nghp_0123456789abcdefghijklmnopqrstuvwxyz\n",
    )
    .unwrap();
    let prompt = vault_core::vault::work_on_task_prompt(
        "t-plan",
        "Draft the shortlist",
        &["Plan.md:4".into()],
    );
    let command = prompt
        .split("(without MCP, run `")
        .nth(1)
        .and_then(|r| r.split('`').next())
        .unwrap();
    let words = posix_words(command);
    assert_eq!(words[0], "allmend");
    let args: Vec<&str> = words[1..].iter().map(String::as_str).collect();
    let v = json(dir, &args);
    let titles: Vec<&str> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["title"].as_str().unwrap())
        .collect();
    assert!(titles.contains(&"Keys"), "{titles:?}");
    assert!(titles.contains(&"Sibling two"), "{titles:?}");
    assert!(!titles.contains(&"Sibling one"), "{titles:?}");
    assert!(titles.contains(&"Parent"), "{titles:?}");
    // Without the choice the sibling is in. The Markdown names each found item as `--exclude`
    // takes it, and gives no note's content.
    let text = ok(dir, &["context", "t-plan"]);
    assert!(
        text.contains("\n## Found\n\n- Keys (Bob's keys.md) — linked from the task\n"),
        "{text}"
    );
    assert!(
        text.contains("\n- Sibling one (Plan.md:4) — in the same parent task\n"),
        "{text}"
    );
    assert!(!text.contains("ghp_"), "{text}");
    assert!(text.contains("open the ones you need"), "{text}");
}

#[test]
fn r_3_3_90_the_context_text_names_a_section_by_path_and_heading() {
    // vault-cli#3, R-3.3.90: a section is named `path#heading`, as `--exclude` takes it; the
    // note's text is not in the pack, however long.
    let tmp = init();
    let dir = tmp.path();
    std::fs::write(
        dir.join("Plan.md"),
        "# Plan\n- [ ] Draft the shortlist, see [[Long#Big part]] @id(t-plan)\n",
    )
    .unwrap();
    let words = "venue words ".repeat(400);
    std::fs::write(
        dir.join("Long.md"),
        format!("# Long\n\n## Big part\n\n{words}\n\n## Other\nSmall.\n"),
    )
    .unwrap();
    let text = ok(dir, &["context", "t-plan"]);
    assert!(
        text.contains("\n- Long (Long.md#Big part) — linked from the task\n"),
        "{text}"
    );
    assert!(!text.contains("venue words"), "{text}");
    let without = ok(dir, &["context", "t-plan", "--exclude", "Long.md#Big part"]);
    assert!(!without.contains("(Long.md#Big part)"), "{without}");
}

#[test]
fn r_3_3_90_uncontext_matches_bullets_as_the_app_does() {
    // vault-cli#5: `--uncontext` takes off a bullet by what its link resolves to from the task's
    // note, whatever its spelling (a path for a link written by title), and a bullet without a
    // link by its exact text, as the app's `set_context` does (one rule, in vault-core). Before,
    // the CLI compared spellings, so `Plans/Budget 2027` left `[[Budget 2027]]` in place.
    let tmp = init();
    let dir = tmp.path();
    let plan = "# Plan\n- [ ] Draft @id(t-plan)\n  Context:\n    - [[Budget 2027]] — the numbers\n    - ask Sam first\n    - [[Venue]]\n";
    std::fs::write(dir.join("Plan.md"), plan).unwrap();
    std::fs::create_dir_all(dir.join("Plans")).unwrap();
    std::fs::write(dir.join("Plans/Budget 2027.md"), "# Budget 2027\n").unwrap();
    std::fs::write(dir.join("Venue.md"), "# Venue\n").unwrap();
    let out = ok(
        dir,
        &[
            "edit",
            "t-plan",
            "--uncontext",
            "Plans/Budget 2027",
            "--uncontext",
            "ask Sam first",
        ],
    );
    assert_eq!(out, "Updated t-plan\n");
    assert_eq!(
        read(dir, "Plan.md"),
        "# Plan\n- [ ] Draft @id(t-plan)\n  Context:\n    - [[Venue]]\n"
    );
    // An `--uncontext` that names no item: one warning, no change reported, nothing written.
    let before = read(dir, "Plan.md");
    let o = Command::new(BIN)
        .envs(test_support::no_user_data())
        .current_dir(dir)
        .env("ALLMEND_LOG", "warn")
        .args(["edit", "t-plan", "--uncontext", "Nowhere"])
        .output()
        .unwrap();
    let err = String::from_utf8(o.stderr).unwrap();
    assert_eq!(o.status.code(), Some(0), "{err}");
    test_support::assert_one_warning(&err, "--uncontext Nowhere: ");
    assert_eq!(
        String::from_utf8(o.stdout).unwrap(),
        "Nothing changed in t-plan\n"
    );
    assert_eq!(read(dir, "Plan.md"), before);
}

#[test]
fn r_3_1_72_edit_context_links_a_note_named_like_an_unlinked_bullet() {
    // Review question delta2#1 (assumed 2026-11-30): the list is given back as read, so a bullet
    // without a link stays as written, and `--context "[[Budget]]"` attaches the note although
    // a bullet `Budget` is there. Before, the link was taken for that bullet and nothing was
    // written.
    let tmp = init();
    let dir = tmp.path();
    std::fs::write(
        dir.join("Plan.md"),
        "# Plan\n- [ ] Draft @id(t-plan)\n  Context:\n    - Budget\n",
    )
    .unwrap();
    std::fs::write(dir.join("Budget.md"), "# Budget\n").unwrap();
    ok(dir, &["edit", "t-plan", "--context", "[[Budget]]"]);
    assert_eq!(
        read(dir, "Plan.md"),
        "# Plan\n- [ ] Draft @id(t-plan)\n  Context:\n    - Budget\n    - [[Budget]]\n"
    );
}

#[test]
fn r_3_3_90_edit_context_text_writes_a_text_bullet_word_for_word() {
    // Decision 2026-11-30-a-context-pack-is-text-and-links-the-agent-follows-the-links:
    // `--context-text` adds a summary as a bullet without a link through `update_task`'s
    // `context_add_text` (a link inside it kept as text, a leading `- ` dropped as the bullet is
    // one already); `allmend context` gives it as text, attributed to the actor in history;
    // `--uncontext` takes it off by its exact text. Before, `--context "<text>"` made it a link.
    let tmp = init();
    let dir = tmp.path();
    std::fs::write(dir.join("Plan.md"), "# Plan\n- [ ] Draft @id(t-plan)\n").unwrap();
    std::fs::write(dir.join("Budget.md"), "# Budget\n").unwrap();
    let summary = "Venues near the station cost 2,000; see [[Budget]] — ask Sam";
    let out = ok(
        dir,
        &[
            "edit",
            "t-plan",
            "--context-text",
            summary,
            "--context-text",
            "- Book by Friday",
            "--context",
            "Budget",
        ],
    );
    assert_eq!(out, "Updated t-plan\n");
    assert_eq!(
        read(dir, "Plan.md"),
        format!(
            "# Plan\n- [ ] Draft @id(t-plan)\n  Context:\n    - [[Budget]]\n    - {summary}\n    - Book by Friday\n"
        )
    );
    let v = json(dir, &["context", "t-plan", "--include", "attached"]);
    let attached: Vec<(&str, &str, &str)> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["tier"] == "attached")
        .map(|i| {
            (
                i["kind"].as_str().unwrap(),
                i["text"].as_str().unwrap(),
                i["reason"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        attached,
        [
            ("note", "", "attached by cli"),
            ("text", summary, "attached by cli"),
            ("text", "Book by Friday", "attached by cli"),
        ]
    );
    let text = ok(dir, &["context", "t-plan"]);
    assert!(
        text.contains(&format!("\n- {summary} — attached by cli\n")),
        "{text}"
    );
    let history = json(dir, &["history", "--path", "Plan.md", "--actor", "cli"]);
    assert_eq!(history["changes"].as_array().unwrap().len(), 1, "{history}");
    // The same text again writes nothing; `--uncontext` takes a text off by its exact text.
    assert_eq!(
        ok(dir, &["edit", "t-plan", "--context-text", "Book by Friday"]),
        "Nothing changed in t-plan\n"
    );
    ok(dir, &["edit", "t-plan", "--uncontext", summary]);
    assert_eq!(
        read(dir, "Plan.md"),
        "# Plan\n- [ ] Draft @id(t-plan)\n  Context:\n    - [[Budget]]\n    - Book by Friday\n"
    );
    // A text that would read back as a link or a task is refused (exit 1), nothing written.
    let before = read(dir, "Plan.md");
    for bad in ["[[Budget]] has the numbers", "[ ] not a task"] {
        let r = refused(dir, &["edit", "t-plan", "--context-text", bad], "", 1);
        assert!(r.err.contains("cannot be written as text"), "{}", r.err);
    }
    assert_eq!(read(dir, "Plan.md"), before);
}

#[test]
fn r_3_3_90_edit_context_and_the_context_command() {
    // R-3.3.90: `--context` attaches (a name, an id or a link; one already there kept once),
    // `--uncontext` takes off by link whatever the spelling; `allmend context` prints the
    // pack with each item's reason.
    let tmp = init();
    let dir = tmp.path();
    std::fs::write(
        dir.join("Plan.md"),
        "# Plan\n- [ ] Draft the venue shortlist @id(t-plan)\n  Near the station.\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("Venue requirements.md"),
        "# Venue requirements\n80 people.\n",
    )
    .unwrap();
    ok(
        dir,
        &[
            "edit",
            "t-plan",
            "--context",
            "Venue requirements",
            "--context",
            "[[Plan]]",
        ],
    );
    assert_eq!(
        read(dir, "Plan.md"),
        "# Plan\n- [ ] Draft the venue shortlist @id(t-plan)\n  Near the station.\n  Context:\n    - [[Venue requirements]]\n    - [[Plan]]\n"
    );
    ok(
        dir,
        &[
            "edit",
            "t-plan",
            "--context",
            "venue requirements",
            "--uncontext",
            "plan",
        ],
    );
    assert_eq!(
        read(dir, "Plan.md"),
        "# Plan\n- [ ] Draft the venue shortlist @id(t-plan)\n  Near the station.\n  Context:\n    - [[Venue requirements]]\n"
    );
    let text = ok(dir, &["context", "t-plan"]);
    assert!(
        text.starts_with("# Context for Draft the venue shortlist (t-plan)\n"),
        "{text}"
    );
    assert!(
        text.contains(
            "\n## Attached\n\n- Venue requirements (Venue requirements.md) — attached by cli\n"
        ),
        "{text}"
    );
    assert!(!text.contains("80 people."), "{text}");
    let v = json(dir, &["context", "t-plan"]);
    let tiers: Vec<&str> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["tier"].as_str().unwrap())
        .collect();
    assert_eq!(tiers[..2], ["task", "attached"]);
    let v = json(dir, &["context", "t-plan", "--include", "attached"]);
    let tiers: Vec<&str> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["tier"].as_str().unwrap())
        .collect();
    assert_eq!(tiers, ["task", "attached"]);
    // An unknown id is exit 1 (not_found), a removed option a usage error (exit 2), nothing to
    // edit exit 2: each an expected outcome, never logged as an error (E9), saying its cause.
    let none = refused(dir, &["context", "t-none"], "", 1);
    assert!(none.err.contains("t-none"), "{}", none.err);
    for gone in ["--budget", "--expand", "--allow-secret"] {
        refused(dir, &["context", "t-plan", gone, "x"], "", 2);
    }
    let tier = refused(dir, &["context", "t-plan", "--include", "all"], "", 1);
    assert!(tier.err.contains("`all`"), "{}", tier.err);
    let nothing = refused(dir, &["edit", "t-plan"], "", 2);
    assert!(nothing.err.contains("nothing to change"), "{}", nothing.err);
    assert!(nothing.err.contains("--context"), "{}", nothing.err);
    // Taking off the last entry removes the list.
    ok(
        dir,
        &["edit", "t-plan", "--uncontext", "[[Venue requirements]]"],
    );
    assert_eq!(
        read(dir, "Plan.md"),
        "# Plan\n- [ ] Draft the venue shortlist @id(t-plan)\n  Near the station.\n"
    );
}

#[test]
fn r_3_3_92_add_done_and_edit_write_as_the_agent_as_names() {
    // R-3.3.92: `add`, `done` and `edit` take `--as agent:<name>` and `--instance` as the note
    // commands do (R-3.3.84), so a CLI-only agent's task writes (its `--context-text` summary
    // among them) are recorded as that agent, not `cli`.
    let tmp = init();
    let dir = tmp.path();
    std::fs::write(dir.join("Plan.md"), "# Plan\n- [ ] Draft @id(t-plan)\n").unwrap();
    // The note written above is history's first change to it, by `external`.
    let after_first = |dir: &Path| actors(dir, "Plan.md")[1..].to_vec();
    let scout = ["--as", "agent:scout", "--instance", "box-1"];
    let with = |args: &[&'static str]| {
        let mut all = args.to_vec();
        all.extend_from_slice(&scout);
        all
    };
    let added = json(dir, &with(&["add", "Check", "the", "venue"]));
    let id = added["task_id"].as_str().unwrap();
    let shown = json(dir, &["show", id]);
    let path = shown["path"].as_str().unwrap();
    // `init` wrote the inbox as `cli`; the task is the agent's.
    assert_eq!(actors(dir, path), ["cli", "agent:scout"], "{shown}");
    // Its use is noted as its presence, with the instance (R-3.3.83).
    let presence: Value =
        serde_json::from_str(&read(dir, ".allmend/local/agents/scout.json")).unwrap();
    assert_eq!(presence["name"], "scout");
    assert_eq!(presence["instance"], "box-1");
    assert_eq!(presence["client"], Value::Null);

    ok(
        dir,
        &with(&[
            "edit",
            "t-plan",
            "--context-text",
            "Venues near the station",
        ]),
    );
    assert_eq!(after_first(dir), ["agent:scout"]);
    let v = json(dir, &["context", "t-plan", "--include", "attached"]);
    let reasons: Vec<&str> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["tier"] == "attached")
        .map(|i| i["reason"].as_str().unwrap())
        .collect();
    assert_eq!(reasons, ["attached by agent:scout"]);
    // `--context` reads the task first and writes with its rev: the same actor.
    std::fs::write(dir.join("Budget.md"), "# Budget\n").unwrap();
    ok(
        dir,
        &with(&[
            "edit",
            "t-plan",
            "--context",
            "Budget",
            "--due",
            "2026-12-01",
        ]),
    );
    assert_eq!(after_first(dir), ["agent:scout", "agent:scout"]);
    // `--force`: the agent holds no claim on it, and an agent completes only a task it has
    // claimed (docs/decisions/2026-12-07-an-agent-completes-only-a-task-it-has-claimed.md; the call
    // had no `--force` before that rule).
    ok(
        dir,
        &with(&["done", "t-plan", "--outcome", "Booked the hall", "--force"]),
    );
    assert_eq!(
        after_first(dir),
        ["agent:scout", "agent:scout", "agent:scout"]
    );
    // Without `--as`, the actor is `cli`.
    ok(dir, &["edit", "t-plan", "--title", "Draft it"]);
    assert_eq!(actors(dir, "Plan.md").last().unwrap(), "cli");

    assert_eq!(actors(dir, "Plan.md").len(), 5);
}

#[test]
fn r_3_3_92_add_done_and_edit_refuse_anything_but_an_agent_and_write_nothing() {
    // R-3.3.92: `--as` and `--instance` are checked as the note commands check them (R-3.3.84).
    let tmp = init();
    let dir = tmp.path();
    std::fs::write(dir.join("Plan.md"), "# Plan\n- [ ] Draft @id(t-plan)\n").unwrap();
    let added = json(dir, &["add", "Check", "--as", "agent:scout"]);
    let shown = json(dir, &["show", added["task_id"].as_str().unwrap()]);
    let path = shown["path"].as_str().unwrap();
    // Checked as the note commands check it: anything but an agent is exit 1, `--instance`
    // without `--as` exit 2, each for that reason and with no error logged (E9), and nothing
    // is written either way: not the task's note, not the inbox a refused `add` would write
    // to, not the agents' presence (review finding vault-cli#2).
    let before = read(dir, "Plan.md");
    let changes = actors(dir, "Plan.md");
    let inbox = read(dir, path);
    let presences = || {
        let mut all: Vec<(String, String)> = std::fs::read_dir(dir.join(".allmend/local/agents"))
            .unwrap()
            .map(|e| {
                let e = e.unwrap();
                let text = std::fs::read_to_string(e.path()).unwrap();
                (e.file_name().to_string_lossy().into_owned(), text)
            })
            .collect();
        all.sort();
        all
    };
    let seen = presences();
    for (args, code, why) in [
        (
            vec!["edit", "t-plan", "--title", "X", "--as", "user:sam"],
            1,
            "--as takes an agent, `agent:<name>`, not `user:sam`",
        ),
        (
            vec!["done", "t-plan", "--as", "scout"],
            1,
            "`scout` is not an actor",
        ),
        (
            vec!["add", "Y", "--as", "cli"],
            1,
            "--as takes an agent, `agent:<name>`, not `cli`",
        ),
        (
            vec!["edit", "t-plan", "--title", "X", "--instance", "box-1"],
            2,
            "--as",
        ),
        (vec!["done", "t-plan", "--instance", "box-1"], 2, "--as"),
        (vec!["add", "Y", "--instance", "box-1"], 2, "--as"),
        (
            vec!["add", "--gui", "--as", "agent:scout"],
            2,
            "cannot be used with",
        ),
    ] {
        let r = refused(dir, &args, "", code);
        assert!(r.err.contains(why), "{args:?}: {}", r.err);
    }
    assert_eq!(read(dir, "Plan.md"), before);
    assert_eq!(read(dir, path), inbox);
    assert_eq!(presences(), seen);
    assert_eq!(actors(dir, "Plan.md"), changes);
}

#[test]
fn r_3_3_92_instance_without_as_is_a_usage_error_outside_a_vault_too() {
    // R-3.3.92, R-3.3.84: `--instance` without `--as` is exit 2 anywhere, checked before the
    // vault is opened. Regression (review finding vault-cli#1): `add`, `done` and `edit`
    // checked it only after opening the vault, so outside one they exited 3 ("no vault here").
    let tmp = tempfile::tempdir().unwrap();
    for args in [
        vec!["edit", "t-x", "--title", "X", "--instance", "b"],
        vec!["done", "t-x", "--instance", "b"],
        vec!["add", "Y", "--instance", "b"],
        vec!["note", "show", "Inbox", "--instance", "b"],
    ] {
        let r = run_in(tmp.path(), &args);
        assert_eq!(r.code, 2, "{args:?}: {}{}", r.out, r.err);
        assert!(r.err.contains("--as"), "{args:?}: {}", r.err);
        assert!(!r.err.contains("no vault"), "{args:?}: {}", r.err);
        assert!(
            test_support::error_log_lines(&r.err).is_empty(),
            "{}",
            r.err
        );
    }
    assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
}

#[test]
fn r_3_3_98_daily_prints_and_creates_the_day_s_note_once() {
    // R-3.3.98: `allmend daily` opens the day's note at `daily_note` (R-3.1.74), creating it
    // with its date as its title only when it is missing; `--json` says whether it was made.
    let tmp = init();
    let dir = tmp.path();
    // Init writes the starter templates (R-3.3.3); the day's note is the Daily note's (R-3.3.98),
    // whose file this test removes to see the plain date heading.
    std::fs::remove_file(dir.join("templates/Daily note.md")).unwrap();
    assert_eq!(
        ok(dir, &["daily", "--date", "2026-11-30"]),
        "daily/2026-11-30.md\n"
    );
    assert_eq!(read(dir, "daily/2026-11-30.md"), "# 2026-11-30\n");
    let v = json(dir, &["daily", "--date", "2026-11-30"]);
    assert_eq!(v["path"], "daily/2026-11-30.md");
    assert_eq!(v["created"], false);
    assert!(v["change"].is_null());
    // Without `--date`, today in the vault's zone.
    let path = json(dir, &["daily"])["path"].as_str().unwrap().to_owned();
    let day = path
        .strip_prefix("daily/")
        .unwrap()
        .strip_suffix(".md")
        .unwrap();
    assert!(day.parse::<jiff::civil::Date>().is_ok(), "{path}");
    // A made note's change can be undone.
    let v = json(dir, &["daily", "--date", "2026-12-24"]);
    assert_eq!(v["created"], true);
    ok(dir, &["undo", v["change"].as_str().unwrap()]);
    assert!(!dir.join("daily/2026-12-24.md").exists());
    // Exactly `YYYY-MM-DD`: a basic-format date, a time or an offset is refused, not dropped
    // (regression, review finding vault-cli#2: jiff's parser took them and kept the date part).
    for date in [
        "30.11.2026",
        "20261130",
        "2026-11-30T10:00",
        "2026-11-30T23:00-08:00",
        "+002026-11-30",
    ] {
        let r = refused(dir, &["daily", "--date", date], "", 1);
        assert!(r.err.contains("is not a date"), "{}", r.err);
    }
    assert!(!dir.join("daily/2026-11-30T10:00.md").exists());
}

/// The day it is now in `zone`, `YYYY-MM-DD`.
fn day_in(zone: &str) -> String {
    jiff::Timestamp::now()
        .in_tz(zone)
        .unwrap()
        .date()
        .to_string()
}

/// Runs `args` on the vault `dir` with the system's time zone `zone`; it must succeed without
/// logging an error (E9); its `--json` answer.
fn json_in_zone(dir: &Path, zone: &str, args: &[&str]) -> Value {
    let mut all = vec!["--vault", dir.to_str().unwrap(), "--json"];
    all.extend_from_slice(args);
    let r = run_in_zone(dir, &all, zone);
    assert_eq!(r.code, 0, "{args:?}: {}{}", r.out, r.err);
    let errors = test_support::error_log_lines(&r.err);
    assert!(errors.is_empty(), "{args:?} logged errors: {errors:#?}");
    serde_json::from_str(&r.out).unwrap()
}

#[test]
fn r_3_3_98_daily_and_a_template_s_date_are_the_vault_s_day_not_the_system_s() {
    // R-3.3.98, notes-round §3: "today" through the CLI is the day in the vault's zone
    // (Europe/London here). Regression (review finding vault-cli#1): the CLI took the system's
    // day. At any moment one of UTC+14 and UTC-12 is on another day than London, so one of the
    // two runs below tells the zones apart, whatever the hour.
    let tmp = init();
    let dir = tmp.path();
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(
        dir.join("templates/Day.md"),
        "# Day

On {{date}}
",
    )
    .unwrap();
    for (i, zone) in ["Pacific/Kiritimati", "Etc/GMT+12"].into_iter().enumerate() {
        // Around London's midnight the day may change between the reads: try again then.
        for attempt in 0..3 {
            let before = day_in("Europe/London");
            let path = json_in_zone(dir, zone, &["daily"])["path"]
                .as_str()
                .unwrap()
                .to_owned();
            let name = format!("N{i}-{attempt}");
            let made = json_in_zone(dir, zone, &["note", "new", &name, "--template", "Day"]);
            let text = read(dir, made["path"].as_str().unwrap());
            if day_in("Europe/London") != before {
                continue;
            }
            assert_eq!(path, format!("daily/{before}.md"), "TZ={zone}");
            assert_eq!(text, format!("# {name}\n\nOn {before}\n"), "TZ={zone}");
            break;
        }
    }
}

#[test]
fn r_3_1_74_lint_and_daily_report_a_bad_daily_note_pattern() {
    // R-3.1.74: a pattern that names no note still opens the vault; `allmend lint` warns
    // `daily-note-pattern` and `allmend daily` says why (exit 1), writing nothing.
    let tmp = init();
    let dir = tmp.path();
    let config = read(dir, ".allmend/config.toml").replace("{yyyy}-{MM}-{dd}", "{date}");
    std::fs::write(dir.join(".allmend/config.toml"), config).unwrap();
    let r = refused(dir, &["lint"], "", 5);
    assert!(
        r.out
            .contains(".allmend/config.toml: warning daily-note-pattern:"),
        "{}",
        r.out
    );
    let r = refused(dir, &["daily", "--date", "2026-11-30"], "", 1);
    assert!(r.err.contains("{date}"), "{}", r.err);
    assert!(!dir.join("daily").exists());
}

#[test]
fn r_3_10_39_templates_lists_and_note_new_template_expands() {
    // R-3.10.39, R-3.1.75, R-3.1.76: `allmend templates` lists the templates folder's notes by
    // title; `note new --template` names one by title, file name or path; its tasks are no
    // tasks until copied, and lint passes over them.
    let tmp = init();
    let dir = tmp.path();
    // Init writes the starter templates (R-3.3.3, R-3.1.88); this test lists its own alone.
    std::fs::remove_dir_all(dir.join("templates")).unwrap();
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(
        dir.join("templates/Meeting.md"),
        "# Meeting\n\nOn {{date}}\n- [ ] Send notes @due({{date+1d}}) @id(t-tmpl)\n",
    )
    .unwrap();
    assert_eq!(ok(dir, &["templates"]), "templates/Meeting.md  Meeting\n");
    assert_eq!(
        json(dir, &["templates"]),
        serde_json::json!([{ "path": "templates/Meeting.md", "title": "Meeting" }])
    );
    assert!(!ok(dir, &["ls"]).contains("Send notes"));
    let r = vault(dir, &["lint"]);
    assert_eq!(r.code, 0, "{}{}", r.out, r.err);
    for name in ["meeting", "Meeting.md", "templates/Meeting"] {
        let v = json(
            dir,
            &[
                "note",
                "new",
                "Kick-off",
                "--folder",
                "m",
                "--template",
                name,
            ],
        );
        let path = v["path"].as_str().unwrap().to_owned();
        let text = read(dir, &path);
        assert!(text.starts_with("# Kick-off\n\nOn "), "{text}");
        assert!(text.contains("- [ ] Send notes @due("), "{text}");
        assert!(!text.contains("@id(") && !text.contains("{{"), "{text}");
    }
    assert!(ok(dir, &["ls"]).contains("Send notes"));
    let r = refused(dir, &["note", "new", "X", "--template", "Nope"], "", 1);
    assert!(
        r.err.contains("no template or note is called `Nope`"),
        "{}",
        r.err
    );
    assert!(!dir.join("X.md").exists());
    // R-3.3.69: a name no template has is any note it names, as a `[[link]]` does; the note
    // used as the template stays as it was.
    std::fs::create_dir_all(dir.join("Notes")).unwrap();
    let plan = "# Plan\n\nFor {{title}}\n";
    std::fs::write(dir.join("Notes/Plan.md"), plan).unwrap();
    let v = json(dir, &["note", "new", "Launch", "--template", "Plan"]);
    assert_eq!(v["path"], "Launch.md");
    assert_eq!(read(dir, "Launch.md"), "# Launch\n\nFor Launch\n");
    assert_eq!(read(dir, "Notes/Plan.md"), plan);
}

/// Waits a few milliseconds and gives the time: what `--since` takes after it.
fn mark() -> String {
    std::thread::sleep(std::time::Duration::from_millis(5));
    let t = jiff::Timestamp::now().to_string();
    std::thread::sleep(std::time::Duration::from_millis(5));
    t
}

#[test]
#[allow(clippy::too_many_lines)] // One scenario: an agent's work, a dry run, the undo, the versions.
fn r_3_3_101_undo_since_note_history_show_at_restore_and_deleted() {
    // R-3.3.101, R-3.10.41, R-3.10.42 (docs/proposals/version-history.md step 3).
    let tmp = init();
    let dir = tmp.path();
    ok_fed(dir, &["note", "write", "Plan.md"], "# Plan\n\nOne\n");
    let first = read(dir, "Plan.md");
    let t0 = mark();
    let claude = ["--as", "agent:claude"];
    ok(
        dir,
        &[&["note", "append", "Plan.md", "Two"][..], &claude].concat(),
    );
    ok(
        dir,
        &[&["note", "append", "Ideas.md", "# Ideas"][..], &claude].concat(),
    );
    // The person's later edit, away from the agent's line.
    ok(
        dir,
        &[
            "note",
            "edit",
            "Plan.md",
            "--replace",
            "# Plan",
            "--with",
            "# Plan (mine)",
        ],
    );
    let plan = read(dir, "Plan.md");

    // A dry run lists and writes nothing; it exits 0.
    let out = ok(
        dir,
        &[&["undo", "--since", &t0, "--dry-run"][..], &claude].concat(),
    );
    assert!(
        out.starts_with("Would undo 2 change(s), newest first:\n"),
        "{out}"
    );
    assert!(
        out.contains("Nothing was written. To undo these, add --until "),
        "{out}"
    );
    assert_eq!(read(dir, "Plan.md"), plan);
    assert!(dir.join("Ideas.md").exists(), "a dry run deletes nothing");
    // An agent can't undo someone else's (R-3.10.42): exit 1, nothing written.
    let r = refused(
        dir,
        &[&["undo", "--since", &t0, "--actor", "cli"][..], &claude].concat(),
        "",
        1,
    );
    assert!(r.err.contains("only its own changes"), "{}", r.err);
    assert_eq!(read(dir, "Plan.md"), plan);
    // No actor and no `--as`: say whose.
    let r = refused(dir, &["undo", "--since", &t0], "", 2);
    assert!(r.err.contains("say whose changes to undo"), "{}", r.err);
    let r = refused(
        dir,
        &["undo", "c-0000000000000000000000", "--since", &t0],
        "",
        2,
    );
    assert!(r.err.contains("cannot be used with"), "{}", r.err);
    // The kinds `--actor` takes: the agents' changes, Claude's among them.
    let v = json(
        dir,
        &["undo", "--since", &t0, "--actor", "agents", "--dry-run"],
    );
    assert_eq!(v["undone"].as_array().unwrap().len(), 2, "{v}");
    assert_eq!(v["undone"][0]["actor"], "agent:claude", "{v}");
    assert_eq!(read(dir, "Plan.md"), plan);

    let v = json(dir, &["undo", "--since", &t0, "--actor", "agent:claude"]);
    assert_eq!(v["dry_run"], false);
    assert_eq!(v["undone"].as_array().unwrap().len(), 2, "{v}");
    assert_eq!(v["undone"][0]["path"], "Ideas.md");
    assert!(v["skipped"].as_array().unwrap().is_empty(), "{v}");
    assert!(!dir.join("Ideas.md").exists());
    assert_eq!(read(dir, "Plan.md"), "# Plan (mine)\n\nOne\n");

    // The note's versions, one of them shown, and restored.
    let h = json(dir, &["note", "history", "Plan.md"]);
    let versions: Vec<&Value> = h["groups"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|g| g["versions"].as_array().unwrap())
        .collect();
    assert_eq!(versions.len(), 4, "{h}");
    assert_eq!(versions[0]["current"], true);
    let oldest = versions[3]["change"].as_str().unwrap().to_owned();
    let text = ok(dir, &["note", "history", "plan"]);
    assert!(
        text.contains("agent:claude") && text.contains("(current"),
        "{text}"
    );
    assert_eq!(
        ok(dir, &["note", "show", "Plan.md", "--at", &oldest]),
        first
    );
    let v = json(dir, &["note", "show", "Plan.md", "--at", &oldest]);
    assert_eq!(v["text"], first.as_str());
    let out = ok(dir, &["note", "restore", "Plan.md", "--to", &oldest]);
    assert!(
        out.starts_with(&format!("Restored Plan.md to {oldest} as c-")),
        "{out}"
    );
    assert_eq!(read(dir, "Plan.md"), first);
    // A stale rev is refused, and nothing is written.
    let r = refused(
        dir,
        &[
            "note",
            "restore",
            "Plan.md",
            "--to",
            &oldest,
            "--if-rev",
            &"0".repeat(64),
        ],
        "",
        1,
    );
    assert!(r.err.contains("rev"), "{}", r.err);
    assert_eq!(read(dir, "Plan.md"), first);

    // The deleted note, listed and brought back.
    let gone = json(dir, &["note", "deleted"]);
    assert_eq!(gone["notes"][0]["path"], "Ideas.md", "{gone}");
    let delete = gone["notes"][0]["change"].as_str().unwrap().to_owned();
    assert!(ok(dir, &["note", "deleted"]).contains("Ideas.md"));
    ok(dir, &["note", "restore", "Ideas.md", "--to", &delete]);
    assert!(dir.join("Ideas.md").exists());
    assert_eq!(
        ok(dir, &["note", "deleted"]),
        "No notes were deleted within the history's retention.\n"
    );

    // An agent's change someone edited since in the same place is left: exit 4.
    let t1 = mark();
    ok(
        dir,
        &[
            &[
                "note",
                "edit",
                "Plan.md",
                "--replace",
                "One",
                "--with",
                "Uno",
            ][..],
            &claude,
        ]
        .concat(),
    );
    ok(
        dir,
        &[
            "note",
            "edit",
            "Plan.md",
            "--replace",
            "Uno",
            "--with",
            "Eins",
        ],
    );
    let r = refused(
        dir,
        &[&["undo", "--since", &t1][..], &claude].concat(),
        "",
        4,
    );
    assert!(r.out.contains("Left 1 change(s) as they are:"), "{}", r.out);
    assert!(
        r.out.contains("changed since in the same place"),
        "{}",
        r.out
    );
    assert!(read(dir, "Plan.md").contains("Eins"));
}

/// The id of the newest change in the vault.
fn newest_change(dir: &Path) -> String {
    json(dir, &["history", "--limit", "1"])["changes"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn r_3_3_60_an_agent_undoes_its_own_change_by_id_and_no_one_elses() {
    // R-3.3.60, R-3.10.42: `undo <change> --as agent:<name>` acts as the agent, which takes
    // back only its own changes: another's is exit 1 with nothing written.
    let tmp = init();
    let dir = tmp.path();
    ok_fed(dir, &["note", "write", "Plan.md"], "# Plan\n\nOne\n");
    let mine = newest_change(dir);
    let claude = ["--as", "agent:claude"];
    ok(
        dir,
        &[&["note", "append", "Plan.md", "Two"][..], &claude].concat(),
    );
    let its = newest_change(dir);
    let plan = read(dir, "Plan.md");
    let r = refused(dir, &[&["undo", &mine][..], &claude].concat(), "", 1);
    assert!(r.err.contains("only its own changes"), "{}", r.err);
    assert_eq!(read(dir, "Plan.md"), plan);
    let v = json(dir, &[&["undo", &its][..], &claude].concat());
    assert_eq!(v["undone"], its.as_str(), "{v}");
    assert_eq!(read(dir, "Plan.md"), "# Plan\n\nOne\n");
    assert_eq!(
        actors(dir, "Plan.md").last().map(String::as_str),
        Some("agent:claude")
    );
}

#[test]
fn r_3_3_101_undo_since_without_whose_is_a_usage_error_outside_a_vault_too() {
    // R-3.3.101: no `--actor` and no `--as` agent is exit 2, checked before the vault opens.
    // Regression (review finding vault-cli#2): outside a vault it exited 3.
    let tmp = tempfile::tempdir().unwrap();
    let r = run_in(tmp.path(), &["undo", "--since", "2026-01-01T00:00:00Z"]);
    assert_eq!(r.code, 2, "{}{}", r.out, r.err);
    assert!(r.err.contains("say whose changes to undo"), "{}", r.err);
    assert!(
        test_support::error_log_lines(&r.err).is_empty(),
        "{}",
        r.err
    );
}

#[test]
fn r_3_10_41_a_deleted_notes_path_is_that_note_not_another_of_the_same_name() {
    // R-3.3.101, R-3.10.41: `note deleted` prints a deleted note's path; `note history`,
    // `show --at` and `restore` take it even when a live note elsewhere has the same file name.
    // Regression (review finding vault-cli#1): `Ideas.md` resolved to `Archive/Ideas.md`.
    let tmp = init();
    let dir = tmp.path();
    ok_fed(dir, &["note", "write", "Ideas.md"], "# Root ideas\n");
    ok_fed(dir, &["note", "write", "Archive/Ideas.md"], "# Old ideas\n");
    ok(dir, &["note", "delete", "Ideas.md"]);
    let gone = json(dir, &["note", "deleted"]);
    assert_eq!(gone["notes"][0]["path"], "Ideas.md", "{gone}");
    let delete = gone["notes"][0]["change"].as_str().unwrap().to_owned();
    let h = json(dir, &["note", "history", "Ideas.md"]);
    assert_eq!(h["path"], "Ideas.md", "{h}");
    let first = h["groups"][0]["versions"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()["change"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        ok(dir, &["note", "show", "Ideas", "--at", &first]),
        "# Root ideas\n"
    );
    ok(dir, &["note", "restore", "Ideas.md", "--to", &delete]);
    assert_eq!(read(dir, "Ideas.md"), "# Root ideas\n");
    assert_eq!(read(dir, "Archive/Ideas.md"), "# Old ideas\n");
    // With the root note back, a file name still finds the live note it names.
    assert_eq!(
        json(dir, &["note", "history", "Archive/Ideas"])["path"],
        "Archive/Ideas.md"
    );
}

/// The last `@id(…)` on the first line of `text` that holds `marker`.
fn last_id_on_line(text: &str, marker: &str) -> String {
    let line = text.lines().find(|l| l.contains(marker)).unwrap();
    let (_, tail) = line.rsplit_once("@id(").unwrap();
    tail[..tail.find(')').unwrap()].to_owned()
}

/// How many changes the vault's history holds.
fn change_count(dir: &Path) -> usize {
    json(dir, &["history"])["changes"].as_array().unwrap().len()
}

#[test]
fn r_3_3_102_procedures_run_and_decide() {
    // R-3.3.102, R-3.1.77 to R-3.1.80: `procedure mark` marks a note; `procedures` lists it;
    // `run --set` starts it (in any letter case, by title) as `--as`; its steps are tasks, the
    // procedure's are not; `done --option` decides and the branch follows; lint is clean, and
    // a decision ticked in an editor is continued by `lint --fix`.
    let tmp = init();
    let dir = tmp.path();
    std::fs::create_dir_all(dir.join("sops")).unwrap();
    let procedure = "---\ninputs: [client]\n---\n# Onboarding\n\n- [ ] Folder for {{client}} @due(+2d)\n- [ ] Which plan?\n  - [ ] Standard → [[#Standard]]\n  - [ ] Enterprise → [[#Enterprise]]\n- [ ] Kick-off with {{client}}\n\n## Standard\n- [ ] Standard setup\n\n## Enterprise\n- [ ] Security review\n";
    std::fs::write(dir.join("sops/Onboarding.md"), procedure).unwrap();
    assert!(ok(dir, &["ls"]).contains("Folder for"));
    assert_eq!(
        ok(dir, &["procedure", "mark", "Onboarding"]),
        "Marked sops/Onboarding.md as a procedure\n"
    );
    assert!(
        read(dir, "sops/Onboarding.md")
            .starts_with("---\ninputs: [client]\ntype: procedure\n---\n")
    );
    assert!(!ok(dir, &["ls"]).contains("Folder for"));
    assert_eq!(
        ok(dir, &["procedures"]),
        "sops/Onboarding.md  Onboarding  inputs: client\n"
    );
    assert_eq!(
        json(dir, &["procedures"]),
        serde_json::json!({ "procedures": [{ "path": "sops/Onboarding.md", "title": "Onboarding", "project": null, "inputs": ["client"] }] })
    );
    let v = json(
        dir,
        &[
            "run",
            "ONBOARDING",
            "--set",
            "client=Acme",
            "--as",
            "agent:claude",
        ],
    );
    assert!(v["task_id"].as_str().unwrap().starts_with("t-"));
    let inbox = read(dir, "Inbox.md");
    assert!(
        inbox.contains("- [ ] Onboarding: Acme [[Onboarding]] @id("),
        "{inbox}"
    );
    assert!(inbox.contains("@procedure(sops/Onboarding.md)"), "{inbox}");
    assert!(
        inbox.contains("  - [ ] Kick-off with Acme @blocked-by("),
        "{inbox}"
    );
    let listed = ok(dir, &["ls"]);
    assert!(
        listed.contains("Folder for Acme") && !listed.contains("{{client}}"),
        "{listed}"
    );
    // R-3.3.104: `show` names the run (how far along, what it waits on); R-3.2.35: `procedure:`
    // finds the run's task, not its steps.
    let shown = ok(dir, &["show", v["task_id"].as_str().unwrap()]);
    let want = "  run: 0 of 3 steps done (sops/Onboarding.md)\n    waiting on: Which plan?\n";
    assert!(shown.contains(want), "{shown}");
    let runs = ok(dir, &["ls", "procedure:Onboarding"]);
    assert!(runs.contains("Acme") && !runs.contains("Folder"), "{runs}");
    let changes = json(dir, &["history"]);
    assert!(changes.to_string().contains("agent:claude"), "{changes}");
    let decision = last_id_on_line(&inbox, "Which plan?");
    let done = ok(dir, &["done", &decision, "--option", "2"]);
    let decided = read(dir, "Inbox.md");
    // The chosen option is the one reported done, not the cancelled first one (R-3.1.79).
    let chosen = last_id_on_line(&decided, "Enterprise →");
    assert!(done.contains(&format!("Done {chosen}")), "{done}");
    assert!(decided.contains("Security review"), "{decided}");
    assert!(!decided.contains("Standard setup"), "{decided}");
    assert!(decided.contains("@continued"), "{decided}");
    // Lint is clean, without an error log (E9, review finding vault-cli#6).
    ok(dir, &["lint"]);
    // Refusals: an unknown procedure, a `--set` without `=`, an input it does not have; none
    // writes anything (R-3.3.103, review finding vault-cli#6).
    let history = change_count(dir);
    refused(dir, &["run", "Nope"], "", 1);
    refused(dir, &["run", "Onboarding", "--set", "client"], "", 2);
    let r = refused(dir, &["run", "Onboarding", "--set", "budget=1"], "", 1);
    assert!(r.err.contains("no input `budget`"), "{}", r.err);
    assert_eq!(read(dir, "Inbox.md"), decided);
    assert_eq!(change_count(dir), history);
    // Decided in an editor: lint reports it, `--fix` adds the branch.
    let beta_run = json(
        dir,
        &[
            "run",
            "Onboarding",
            "--set",
            "client=Beta",
            "--note",
            "Beta.md",
        ],
    );
    let beta = read(dir, "Beta.md")
        .replace("- [ ] Which plan?", "- [x] Which plan?")
        .replace("- [ ] Standard →", "- [x] Standard →");
    std::fs::write(dir.join("Beta.md"), &beta).unwrap();
    // R-3.3.104: `show` names the decision whose branch is pending (review finding vault-cli#5).
    let shown = ok(dir, &["show", beta_run["task_id"].as_str().unwrap()]);
    let want = "    pending: Which plan? (allmend lint --fix adds its steps)\n";
    assert!(shown.contains(want), "{shown}");
    let r = refused(dir, &["lint"], "", 5);
    assert!(r.out.contains("procedure-branch-pending"), "{}", r.out);
    ok(dir, &["lint", "--fix"]);
    assert!(read(dir, "Beta.md").contains("Standard setup"));
    ok(dir, &["lint"]);
    assert_eq!(
        ok(dir, &["procedure", "unmark", "sops/Onboarding.md"]),
        "sops/Onboarding.md is no longer a procedure\n"
    );
}

#[test]
fn r_3_3_104_show_says_when_a_run_s_procedure_changed_or_is_gone() {
    // R-3.3.104, R-3.1.81 (review finding vault-cli#5): `show` says the procedure changed since
    // the run started, and names a procedure that is no longer one as no such procedure.
    let tmp = init();
    let dir = tmp.path();
    let procedure = "---\ntype: procedure\n---\n# Weekly\n\n- [ ] Call\n- [ ] Write\n";
    std::fs::write(dir.join("Weekly.md"), procedure).unwrap();
    let id = json(dir, &["run", "Weekly"])["task_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let changed = "    the procedure changed since the run started\n";
    let shown = ok(dir, &["show", &id]);
    assert!(
        shown.contains("  run: 0 of 2 steps done (Weekly.md)\n") && !shown.contains(changed),
        "{shown}"
    );
    std::fs::write(dir.join("Weekly.md"), format!("{procedure}- [ ] File\n")).unwrap();
    let shown = ok(dir, &["show", &id]);
    assert!(shown.contains(changed), "{shown}");
    ok(dir, &["procedure", "unmark", "Weekly.md"]);
    let shown = ok(dir, &["show", &id]);
    let want = "  run: 0 of 2 steps done (Weekly.md (no such procedure))\n";
    assert!(shown.contains(want), "{shown}");
}

#[test]
fn r_3_3_102_procedures_names_a_project_s_and_lists_them_first_for_it() {
    // R-3.3.102 (review finding vault-cli#5): `procedures` names the project whose folder holds
    // a procedure; with `--project` that project's own come first, then the vault-wide ones.
    let tmp = init();
    let dir = tmp.path();
    ok(dir, &["project", "new", "Clients", "--key", "clients"]);
    let marked = "---\ntype: procedure\n---\n";
    std::fs::write(
        dir.join("Audit.md"),
        format!("{marked}# Audit\n\n- [ ] Check\n"),
    )
    .unwrap();
    std::fs::write(
        dir.join("Clients/Renewal.md"),
        format!("{marked}# Renewal\n\n- [ ] Ask\n"),
    )
    .unwrap();
    assert_eq!(
        ok(dir, &["procedures"]),
        "Audit.md  Audit\nClients/Renewal.md  Renewal  (project clients)\n"
    );
    assert_eq!(
        ok(dir, &["procedures", "--project", "clients"]),
        "Clients/Renewal.md  Renewal  (project clients)\nAudit.md  Audit\n"
    );
}

#[test]
fn r_3_3_102_run_s_relative_dates_are_the_vault_s_day_not_the_system_s() {
    // R-3.3.102 (review finding vault-cli#4): `run` starts the run in the vault's zone
    // (Europe/London here), so `@due(+0d)` is the vault's day, not the system's. At any moment
    // one of UTC+14 and UTC-12 is on another day than London, so one of the two runs below
    // tells the zones apart, whatever the hour.
    let tmp = init();
    let dir = tmp.path();
    let procedure =
        "---\ntype: procedure\n---\n# Dated\n\n- [ ] Now @due(+0d)\n- [ ] Later @due(+2d)\n";
    std::fs::write(dir.join("Dated.md"), procedure).unwrap();
    for zone in ["Pacific/Kiritimati", "Etc/GMT+12"] {
        // Around London's midnight the day may change between the reads: try again then.
        for _ in 0..3 {
            let before = day_in("Europe/London");
            let note = format!("Run {}.md", zone.replace('/', "-"));
            json_in_zone(dir, zone, &["run", "Dated", "--note", &note]);
            let text = read(dir, &note);
            std::fs::remove_file(dir.join(&note)).unwrap();
            if day_in("Europe/London") != before {
                continue;
            }
            let today: jiff::civil::Date = before.parse().unwrap();
            let later = today.checked_add(jiff::Span::new().days(2)).unwrap();
            assert!(
                text.contains(&format!("Now @due({today})")),
                "TZ={zone}: {text}"
            );
            assert!(
                text.contains(&format!("Later @due({later})")),
                "TZ={zone}: {text}"
            );
            break;
        }
    }
}

// R-3.7.9 regression (docs/proposals/people-and-agents-list.md §1): `allmend add` with
// `@agent:claude` assigns the agent; before the fix it stayed in the title.
#[test]
fn r_3_7_9_add_assigns_an_agent_handle() {
    let tmp = init();
    let d = tmp.path();
    ok(d, &["add", "Draft shortlist @agent:claude @sam"]);
    let inbox = read(d, "Inbox.md");
    assert!(
        inbox.contains("- [ ] Draft shortlist @assign(agent:claude) @assign(sam) @id("),
        "{inbox}"
    );
}

// R-3.3.105: `allmend people` lists whom tasks can be assigned to; `add`, `rename` and
// `remove` change the local vault's collaborators, as the CLI or `--as`.
#[test]
fn r_3_3_105_people_lists_and_changes_collaborators() {
    let tmp = init();
    let d = tmp.path();
    assert_eq!(
        ok(d, &["people"]),
        "Nobody yet: assign a task, or `allmend people add <name>`\n"
    );
    assert_eq!(
        ok(d, &["people", "add", "Lee Chen"]),
        "Added Lee Chen: assign with @lee-chen\n"
    );
    let v = json(
        d,
        &[
            "people",
            "add",
            "Sam Meier",
            "--handle",
            "sam",
            "--as",
            "agent:claude",
        ],
    );
    assert_eq!(
        v,
        serde_json::json!({ "handle": "sam", "name": "Sam Meier" })
    );
    ok(d, &["add", "Draft @agent:claude @sam @old"]);
    assert_eq!(
        ok(d, &["people"]),
        "lee-chen  Lee Chen  (collaborator)  0 open\n\
         sam  Sam Meier  (collaborator)  1 open\n\
         agent:claude  (agent)  1 open\n\
         old  (in use only)  1 open\n"
    );
    let v = json(d, &["people"]);
    assert_eq!(
        v["people"][1]["sources"],
        serde_json::json!(["collaborator"])
    );
    assert_eq!(v["people"][2]["kind"], "agent");
    ok(d, &["people", "rename", "sam", "Sam M."]);
    assert!(read(d, ".allmend/members.json").contains("\"name\": \"Sam M.\""));
    assert_eq!(
        ok(d, &["people", "remove", "lee-chen"]),
        "Removed @lee-chen; tasks assigned to them keep it\n"
    );
    // The history names who changed the file.
    let changes = json(d, &["history", "--path", ".allmend/members.json"]);
    let actors: Vec<&str> = changes["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["actor"].as_str().unwrap())
        .collect();
    assert!(
        actors.contains(&"agent:claude") && actors.contains(&"cli"),
        "{actors:?}"
    );
    // Refusals: a handle the rules refuse, one not in the list (exit 1); no error logged and
    // nothing written (E9).
    let before = read(d, ".allmend/members.json");
    refused(d, &["people", "add", "X", "--handle", "Due"], "", 1);
    refused(d, &["people", "rename", "nobody", "N"], "", 1);
    assert_eq!(read(d, ".allmend/members.json"), before);
    // A vault on a sync server: its people are its members (exit 2 to add or rename), lint
    // says so.
    std::fs::write(
        d.join(".allmend/local/remote.json"),
        r#"{"server": "https://sync.example.org", "vault_id": "v"}"#,
    )
    .unwrap();
    let r = refused(d, &["people", "add", "Mia"], "", 2);
    assert!(r.err.contains("its people are its members"), "{}", r.err);
    refused(d, &["people", "rename", "sam", "S"], "", 2);
    assert_eq!(read(d, ".allmend/members.json"), before);
    let lint = |d: &Path| -> (i32, Value) {
        let r = vault(d, &["--json", "lint"]);
        let errors = test_support::error_log_lines(&r.err);
        assert!(errors.is_empty(), "lint logged errors: {errors:#?}");
        (r.code, serde_json::from_str(&r.out).unwrap())
    };
    let on_server = |v: &Value| {
        v["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["code"] == "members-file-on-server")
    };
    let (code, v) = lint(d);
    assert_eq!(code, 5, "a warning is a problem: {v}");
    assert!(on_server(&v), "{v}");
    // Removing is allowed there, so the leftover can be cleared: the file goes with its last
    // entry, and lint stops warning.
    ok(d, &["people", "remove", "sam"]);
    assert!(!d.join(".allmend/members.json").exists());
    let (_, v) = lint(d);
    assert!(!on_server(&v), "{v}");
}

// R-3.3.108, R-3.3.107: `allmend stats` and `allmend graph` print MCP `vault_stats` and
// `get_graph`'s answers, as plain text or with `--json` as they are; a bound out of range or an
// unknown centre fails with 1 and no error log.
#[test]
fn r_3_3_108_stats_and_graph_from_the_command_line() {
    let tmp = init();
    let d = tmp.path();
    std::fs::write(
        d.join("Hub.md"),
        "# Hub\n\n- [ ] Plan @id(t-plan)\n- [ ] Write it @blocked-by(t-plan)\n",
    )
    .unwrap();
    std::fs::create_dir_all(d.join("a")).unwrap();
    std::fs::write(d.join("a/One.md"), "# One\n\n[[Hub]] and [[Nowhere]].\n").unwrap();
    std::fs::write(d.join("a/Two.md"), "# Two\n\n[[Hub]]\n").unwrap();
    let both = ok(d, &["stats"]);
    // Init writes eight starter templates (R-3.3.3, R-3.1.88), which are no notes of the graph
    // (R-3.2.36; decision 2026-12-04-templates-are-no-part-of-the-link-graph-and-its-note-stats,
    // which changed this from 16 notes and 13 orphans): AGENTS.md, Inbox.md, the three views and
    // the three notes above.
    assert!(
        both.starts_with("Notes: 8, links: 2, broken links: 1, orphans: 5\n"),
        "{both}"
    );
    assert!(both.contains("Tasks: "), "{both}");
    let v = json(d, &["stats"]);
    assert_eq!(v["notes"]["kind"], "notes");
    assert_eq!(v["tasks"]["kind"], "tasks");
    let v = json(d, &["stats", "tasks", "--days", "7"]);
    assert_eq!(v["done_per_day"].as_array().unwrap().len(), 7);
    assert_eq!(v["totals"]["open"], 2);
    assert_eq!(ok(d, &["stats", "broken"]), "a/One.md:3  Nowhere\n");
    assert_eq!(
        ok(d, &["stats", "hubs", "--limit", "1"]),
        "Hub.md  2 links in\n"
    );
    let page = ok(d, &["stats", "orphans", "--limit", "1"]);
    assert!(
        page.ends_with("More: the next page's cursor is `next` in --json\n"),
        "{page}"
    );
    let v = json(d, &["stats", "orphans", "--limit", "1"]);
    let next = v["next"].as_str().unwrap().to_owned();
    let v2 = json(d, &["stats", "orphans", "--limit", "1", "--cursor", &next]);
    assert_ne!(v["items"][0]["path"], v2["items"][0]["path"]);
    assert!(json(d, &["stats", "actors"])["actors"].is_array());
    assert!(ok(d, &["stats", "untouched"]).contains("no change in history"));

    let text = ok(d, &["graph", "--centre", "Hub.md", "--tasks"]);
    assert!(
        text.starts_with("5 nodes, 5 edges, 3 notes matched\nHub.md\na/One.md\na/Two.md\nHub.md › Plan\nHub.md › Write it\n"),
        "{text}"
    );
    assert!(text.contains("a/One.md -> Hub.md (1)\n"), "{text}");
    assert!(
        text.contains("Hub.md › Write it -> Hub.md › Plan (1, blocked_by)\n"),
        "{text}"
    );
    let g = json(d, &["graph", "--folder", "a"]);
    assert_eq!(g["matched"], 2);
    assert_eq!(g["edges"].as_array().unwrap().len(), 0);
    let g = json(d, &["graph", "--max-nodes", "3"]);
    assert_eq!(g["clustered"], true);
    assert!(ok(d, &["graph", "--max-nodes", "3"]).contains("a/ (2 notes)"));

    refused(d, &["stats", "tasks", "--days", "0"], "", 1);
    refused(d, &["stats", "graphs"], "", 1);
    refused(d, &["graph", "--centre", "Gone.md"], "", 1);
    refused(d, &["graph", "--centre", "Hub.md", "--depth", "4"], "", 1);
}

#[test]
fn r_3_3_108_stats_text_and_flags_with_history() {
    // R-3.3.108, R-3.2.36 to R-3.2.39: the per-actor lines, a project's tasks, untouched notes
    // with and without a last change, an empty page, and the graph's tag filter and bound.
    let tmp = init();
    let d = tmp.path();
    std::fs::create_dir_all(d.join("projects/web")).unwrap();
    std::fs::write(
        d.join("projects/web/index.md"),
        "---\ntype: project\nkey: web\n---\n# Web\n\n- [ ] Launch @id(t-lnch)\n",
    )
    .unwrap();
    std::fs::write(
        d.join("Solo.md"),
        "---\ntags: [solo]\n---\n# Solo\n\n[[Web]]\n",
    )
    .unwrap();
    ok(d, &["add", "--as", "agent:claude", "Draft the copy"]);
    // `--force`: unclaimed (docs/decisions/2026-12-07-an-agent-completes-only-a-task-it-has-claimed.md; no `--force` before that rule).
    ok(d, &["done", "t-lnch", "--as", "agent:claude", "--force"]);
    // Solo.md was last changed 60 days ago.
    let old = (jiff::Timestamp::now() - jiff::SignedDuration::from_hours(60 * 24)).to_string();
    let solo = std::fs::read_to_string(d.join("Solo.md")).unwrap();
    let after = vault_core::vault::ContentHash::of(solo.as_bytes());
    let log = d.join(".allmend/local/history/log.jsonl");
    let line = format!(
        "{{\"id\":\"c-0000000000000000000001\",\"time\":\"{old}\",\"actor\":\"cli\",\"op\":\"create\",\"path\":\"Solo.md\",\"before\":null,\"after\":\"{after}\"}}\n"
    );
    std::fs::write(&log, std::fs::read_to_string(&log).unwrap() + &line).unwrap();

    let actors = ok(d, &["stats", "actors"]);
    assert!(
        actors.contains("agent:claude  2 changes, 1 created, 1 completed\n"),
        "{actors}"
    );
    assert_eq!(
        ok(d, &["stats", "actors", "--actor", "agent:claude"]),
        "agent:claude  2 changes, 1 created, 1 completed\n"
    );
    let none = ok(
        d,
        &["stats", "actors", "--actor", "agent:nobody", "--days", "1"],
    );
    assert!(
        none.starts_with("No changes from ") && none.ends_with(" (UTC)\n"),
        "{none}"
    );
    let web = ok(d, &["stats", "tasks", "--project", "web"]);
    let mut lines = web.lines();
    assert_eq!(
        lines.next(),
        Some("Tasks in project web: 0 open (0 overdue), 1 done, 0 cancelled")
    );
    let done = lines.next().unwrap();
    assert!(
        done.starts_with("Done ") && !done.ends_with(": none"),
        "{web}"
    );
    refused(d, &["stats", "tasks", "--project", "nope"], "", 1);
    let untouched = ok(d, &["stats", "untouched", "--months", "1"]);
    assert_eq!(untouched, format!("Solo.md  last changed {}\n", &old[..10]));
    assert_eq!(ok(d, &["stats", "broken"]), "None\n");

    assert_eq!(
        ok(d, &["graph", "--tag", "#solo"]),
        "1 nodes, 0 edges, 1 notes matched\nSolo.md\n"
    );
    assert_eq!(
        ok(d, &["graph", "--centre", "Solo.md", "--max-nodes", "1"]),
        "1 nodes, 0 edges, 2 notes matched, cut to the bound\nSolo.md\n"
    );
}

// R-3.3.110, R-3.2.42, R-3.2.44: `allmend stats agents` prints each agent's track record, every
// rate with its counts; `--json` gives MCP's numbers with `n` and the interval bounds.
#[test]
fn r_3_3_110_stats_agents_from_the_command_line() {
    let tmp = init();
    let d = tmp.path();
    std::fs::write(
        d.join("Plan.md"),
        "# Plan\n\n- [ ] Write it @assign(agent:claude) @id(t-writ)\n- [ ] Test it @id(t-test)\n",
    )
    .unwrap();
    ok(d, &["claim", "t-writ", "--as", "agent:claude"]);
    ok(d, &["done", "t-writ", "--as", "agent:claude"]);
    // `--force`: unclaimed (docs/decisions/2026-12-07-an-agent-completes-only-a-task-it-has-claimed.md; no `--force` before that rule).
    ok(d, &["done", "t-test", "--as", "agent:claude", "--force"]);
    let text = ok(d, &["stats", "agents"]);
    assert!(text.starts_with("Agents from "), "{text}");
    assert!(
        text.contains("  Took 2: finished 2, handed back 0"),
        "{text}"
    );
    assert!(text.contains("1 without a claim"), "{text}");
    assert!(
        text.contains("  Finished: 2 of 2 finished or handed back (too few to say)\n"),
        "{text}"
    );
    let v = json(d, &["stats", "agents", "--actor", "claude", "--all-work"]);
    assert_eq!(v["agents"][0]["agent"], "agent:claude");
    assert_eq!(v["agents"][0]["finish_rate"]["n"], 2);
    assert!(v["agents"][0]["finish_rate"]["low"].is_number());
    assert_eq!(v["same_work"], Value::Null);
    let v = json(d, &["stats", "agents", "--actor", "nobody"]);
    assert_eq!(v["agents"], serde_json::json!([]));
    refused(d, &["stats", "agents", "--project", "nope"], "", 1);
}

// R-3.3.110, R-3.2.45: two agents are compared on the same work by default, `--all-work`
// counts every task, `--tag` narrows to the tagged ones; the claim mode reads as what it claims.
#[test]
fn r_3_3_110_stats_agents_compares_on_the_same_work_unless_all_work() {
    let tmp = init();
    let d = tmp.path();
    let mut plan = String::from("# Plan\n\n");
    for i in 0..12 {
        let who = if i % 2 == 0 { "claude" } else { "codex" };
        let tag = if i < 10 { " #ops" } else { "" };
        let _ = writeln!(
            plan,
            "- [ ] Task {i}{tag} @assign(agent:{who}) @id(t-ta{i:02})"
        );
    }
    std::fs::write(d.join("Plan.md"), plan).unwrap();
    for i in 0..12 {
        let who = if i % 2 == 0 {
            "agent:claude"
        } else {
            "agent:codex"
        };
        ok(d, &["claim", &format!("t-ta{i:02}"), "--as", who]);
    }
    // Both agents' taken tasks, claude's first.
    let taken = |v: &Value| [0, 1].map(|i| v["agents"][i]["work"]["taken"].as_u64().unwrap());
    let v = json(d, &["stats", "agents"]);
    assert_eq!(v["same_work"], serde_json::json!(["#ops"]));
    assert_eq!(taken(&v), [5, 5]);
    let text = ok(d, &["stats", "agents"]);
    assert!(
        text.contains("\nCompared on the same work: #ops\n"),
        "{text}"
    );
    assert!(
        text.contains("\nagent:claude (claims tasks assigned to it)\n"),
        "{text}"
    );
    assert!(
        text.contains("  The comparison covers 5 of its 6 tasks\n"),
        "{text}"
    );
    let v = json(d, &["stats", "agents", "--all-work"]);
    assert_eq!(v["same_work"], Value::Null);
    assert_eq!(taken(&v), [6, 6]);
    let v = json(d, &["stats", "agents", "--all-work", "--tag", "ops"]);
    assert_eq!(v["tag"], "ops");
    assert_eq!(taken(&v), [5, 5]);
}

/// Runs `args` in `dir`'s vault with `ALLMEND_MODEL` set to `var`, or unset; no error is logged.
fn with_model_var(dir: &Path, var: Option<&str>, args: &[&str]) -> Run {
    let mut all = vec!["--vault", dir.to_str().unwrap()];
    all.extend_from_slice(args);
    let vars: Vec<(&str, &str)> = var.map(|v| ("ALLMEND_MODEL", v)).into_iter().collect();
    let r = run_fed_env(dir, &all, ("UTC", LANG), b"", &vars);
    let errors = test_support::error_log_lines(&r.err);
    assert!(
        errors.is_empty(),
        "{args:?}: unexpected error logs {errors:?}"
    );
    r
}

/// The `agent` object of history's newest record (null without one).
fn newest_details(dir: &Path) -> Value {
    let log = read(dir, ".allmend/local/history/log.jsonl");
    let last: Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
    last.get("agent").cloned().unwrap_or(Value::Null)
}

#[test]
fn r_3_3_113_model_flag_and_variable_on_an_agent_s_writes() {
    // R-3.3.113: `--model`, else `ALLMEND_MODEL`; the flag wins; only an agent's writes carry it.
    let tmp = init();
    let dir = tmp.path();
    let run = |var: Option<&str>, args: &[&str]| {
        let r = with_model_var(dir, var, args);
        assert_eq!(r.code, 0, "{args:?}: {}{}", r.out, r.err);
    };
    run(
        None,
        &[
            "add",
            "One",
            "--as",
            "agent:claude",
            "--model",
            "claude-opus-4-5",
        ],
    );
    assert_eq!(
        newest_details(dir),
        serde_json::json!({ "model": "claude-opus-4-5" })
    );
    run(Some("from-env"), &["add", "Two", "--as", "agent:claude"]);
    assert_eq!(
        newest_details(dir),
        serde_json::json!({ "model": "from-env" })
    );
    run(
        Some("from-env"),
        &[
            "--model",
            "from-flag",
            "add",
            "Three",
            "--as",
            "agent:claude",
        ],
    );
    assert_eq!(
        newest_details(dir),
        serde_json::json!({ "model": "from-flag" })
    );
    // Not stated: nothing recorded ("model not stated").
    run(None, &["add", "Four", "--as", "agent:claude"]);
    assert_eq!(newest_details(dir), Value::Null);
    run(Some(""), &["add", "Five", "--as", "agent:claude"]);
    assert_eq!(
        newest_details(dir),
        Value::Null,
        "an empty variable is unset"
    );
    // A write as `cli` has no agent to describe.
    run(Some("from-env"), &["add", "Six"]);
    assert_eq!(newest_details(dir), Value::Null);
    // An empty flag is a usage error, before anything is written.
    let r = with_model_var(
        dir,
        None,
        &["add", "Seven", "--as", "agent:claude", "--model", " "],
    );
    assert_eq!(r.code, 2, "{}{}", r.out, r.err);
    assert!(r.err.contains("--model"), "{}", r.err);
    assert!(!read(dir, "Inbox.md").contains("Seven"));
}

#[test]
fn r_3_3_114_stats_agents_by_model() {
    let tmp = init();
    let dir = tmp.path();
    for (title, model) in [("One", "opus"), ("Two", "sonnet")] {
        let r = with_model_var(dir, Some(model), &["add", title, "--as", "agent:claude"]);
        assert_eq!(r.code, 0, "{}{}", r.out, r.err);
    }
    let text = ok(dir, &["stats", "agents"]);
    assert!(
        text.contains("  Models, as stated by the agent: opus, sonnet\n"),
        "{text}"
    );
    let text = ok(dir, &["stats", "agents", "--by", "model"]);
    assert!(
        text.contains("  Model: opus, as stated by the agent\n"),
        "{text}"
    );
    assert!(
        text.contains("  Model: sonnet, as stated by the agent\n"),
        "{text}"
    );
    let v = json(dir, &["stats", "agents", "--by", "model"]);
    assert_eq!(v["agents"].as_array().unwrap().len(), 2);
    let r = with_model_var(dir, None, &["stats", "agents", "--by", "vendor"]);
    assert_eq!(r.code, 2, "{}{}", r.out, r.err);
}

/// The variables that make `data` the account's data folder on every platform, and where its
/// device file is then (R-3.3.115).
fn data_folder(data: &Path) -> (Vec<(&'static str, &str)>, std::path::PathBuf) {
    let d = data.to_str().unwrap();
    let file = if cfg!(target_vendor = "apple") {
        data.join("Library").join("Application Support")
    } else {
        data.to_path_buf()
    }
    .join("allmend")
    .join("device.json");
    (
        vec![("HOME", d), ("XDG_DATA_HOME", d), ("LOCALAPPDATA", d)],
        file,
    )
}

/// Makes a vault in `dir` and lints it, with `data` as the account's data folder, which holds
/// `device` when one is given: where the device file is.
fn init_and_lint_as(dir: &Path, data: &Path, device: Option<&str>) -> std::path::PathBuf {
    let (vars, file) = data_folder(data);
    if let Some(device) = device {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, format!("{{\"device\":\"{device}\"}}\n")).unwrap();
    }
    let root = dir.to_str().unwrap();
    let r = run_fed_env(dir, &["init", root], ("UTC", LANG), b"", &vars);
    assert_eq!(r.code, 0, "{}", r.err);
    let r = run_fed_env(dir, &["--vault", root, "lint"], ("UTC", LANG), b"", &vars);
    assert_eq!(r.code, 0, "{}{}", r.out, r.err);
    file
}

#[test]
fn r_3_3_115_the_cli_works_as_the_account_s_device() {
    // The CLI reads the device the desktop app made and stamps the vault's state with it.
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let device = "0123456789abcdef0123456789abcdef";
    init_and_lint_as(dir.path(), data.path(), Some(device));
    let stamp = std::fs::read_to_string(dir.path().join(".allmend/local/device.json")).unwrap();
    let v: serde_json::Value = serde_json::from_str(&stamp).unwrap();
    assert_eq!(v["device"], device, "{stamp}");
    // And with this computer (R-3.3.116, R-3.1.86): its machine, and its name among the
    // computer's names, as the CLI passes it to the vault's storage.
    let this = vault_core::vault::device::this_computer();
    assert_eq!(v["machine"].as_str(), this.machine(), "{stamp}");
    let names: Vec<&str> = v["names"]
        .as_array()
        .map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_str).collect());
    let expected: Vec<&str> = this
        .name()
        .filter(|n| vault_core::vault::device::is_computer_name(n))
        .into_iter()
        .collect();
    assert_eq!(names, expected, "{stamp}");
}

#[test]
fn r_3_3_115_without_the_account_s_device_the_cli_stamps_nothing() {
    // An account whose app never made a device (a sandbox): no stamp is written.
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let file = init_and_lint_as(dir.path(), data.path(), None);
    assert!(!dir.path().join(".allmend/local/device.json").exists());
    assert!(
        !file.exists(),
        "the CLI only reads the device, never makes it"
    );
}

/// The template notes' paths, sorted, as `allmend templates --json` lists them.
fn template_paths(dir: &Path) -> Vec<String> {
    let mut paths: Vec<String> = json(dir, &["templates"])
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["path"].as_str().unwrap().to_owned())
        .collect();
    paths.sort();
    paths
}

#[test]
fn r_3_3_3_init_writes_the_starter_templates_in_the_system_s_language() {
    // R-3.3.3, R-3.3.121, R-3.1.88: the system's language (`LANG`), else `--locale`; `C` is
    // en-US. Each is a change by `cli`, and a new vault is lint-clean.
    let tmp = tempfile::tempdir().unwrap();
    let ch = tmp.path().join("ch");
    init_ok(tmp.path(), &["init", ch.to_str().unwrap()], "de_CH.UTF-8");
    let paths = template_paths(&ch);
    assert_eq!(paths.len(), 8, "{paths:?}");
    assert!(
        paths.contains(&"templates/Sitzungsnotizen.md".to_owned()),
        "{paths:?}"
    );
    assert!(read(&ch, "templates/Sitzungsnotizen.md").contains("## Traktanden\n"));
    assert_eq!(actors(&ch, "templates/Sitzungsnotizen.md"), ["cli"]);
    let r = vault(&ch, &["lint"]);
    assert_eq!(r.code, 0, "{}{}", r.out, r.err);

    let fr = tmp.path().join("fr");
    init_ok(
        tmp.path(),
        &["init", fr.to_str().unwrap(), "--locale", "fr"],
        "de_CH.UTF-8",
    );
    assert!(fr.join("templates/Compte rendu de réunion.md").is_file());

    let c = tmp.path().join("c");
    init_ok(tmp.path(), &["init", c.to_str().unwrap()], "C");
    assert!(c.join("templates/Meeting notes.md").is_file());
    assert!(c.join("templates/1-1 notes.md").is_file());
}

#[test]
fn r_3_3_56_init_no_templates_writes_no_templates_folder() {
    // R-3.3.56, R-3.6.149 (docs/decisions/
    // 2026-12-10-new-vaults-ask-whether-to-add-the-starter-templates-without-.md):
    // `--no-templates` makes the vault with everything else and no templates folder;
    // `templates add-starter` makes it later. `--locale` picks the starters' language, so it is
    // refused beside `--no-templates`.
    let tmp = tempfile::tempdir().unwrap();
    let bare = tmp.path().join("bare");
    init_ok(
        tmp.path(),
        &["init", bare.to_str().unwrap(), "--no-templates"],
        "de_CH.UTF-8",
    );
    for f in [
        ".allmend/config.toml",
        "AGENTS.md",
        "Inbox.md",
        "views/Today.md",
        "views/Upcoming.md",
        "views/By project.md",
    ] {
        assert!(bare.join(f).is_file(), "{f}");
    }
    assert!(!bare.join("templates").exists());
    assert_eq!(template_paths(&bare), Vec::<String>::new());
    let r = vault(&bare, &["lint"]);
    assert_eq!(r.code, 0, "{}{}", r.out, r.err);
    let v = json(&bare, &["templates", "add-starter", "--locale", "de-CH"]);
    assert_eq!(v["written"].as_array().unwrap().len(), 8, "{v}");
    assert!(bare.join("templates/Sitzungsnotizen.md").is_file());

    let both = tmp.path().join("both");
    let r = run_in(
        tmp.path(),
        &[
            "init",
            both.to_str().unwrap(),
            "--no-templates",
            "--locale",
            "fr",
        ],
    );
    assert_eq!(r.code, 2, "{}{}", r.out, r.err);
    assert!(!both.exists());
}

#[test]
fn r_3_3_121_templates_add_starter_adds_only_the_missing_ones() {
    // R-3.3.121, R-3.10.50: a deleted starter comes back only when asked for; an edited one is
    // never overwritten; nothing missing writes nothing; the day's note is the Daily note's.
    let tmp = init();
    let dir = tmp.path();
    std::fs::remove_file(dir.join("templates/Weekly review.md")).unwrap();
    std::fs::write(dir.join("templates/Meeting notes.md"), "# Our meetings\n").unwrap();
    // Opening the vault again writes nothing back (R-3.1.88).
    assert_eq!(template_paths(dir).len(), 7);
    assert_eq!(
        ok(dir, &["templates", "add-starter", "--locale", "en-US"]),
        "Added templates/Weekly review.md\n"
    );
    assert_eq!(read(dir, "templates/Meeting notes.md"), "# Our meetings\n");
    assert!(read(dir, "templates/Weekly review.md").starts_with("# Weekly review\n"));
    assert_eq!(
        ok(dir, &["templates", "add-starter"]),
        "All starter templates are there already\n"
    );
    let v = json(dir, &["templates", "add-starter", "--locale", "nb"]);
    assert_eq!(v["written"].as_array().unwrap().len(), 8, "{v}");
    let changes = change_ids(&v);
    assert_eq!(changes.len(), 8);
    for change in changes.iter().rev() {
        ok(dir, &["undo", change]);
    }
    assert!(!dir.join("templates/Møtereferat.md").exists());
    // The daily-note command uses the Daily note template (R-3.3.98).
    ok(dir, &["daily", "--date", "2026-12-03"]);
    assert_eq!(
        read(dir, "daily/2026-12-03.md"),
        "# 2026-12-03\n\n## Top 3 today\n1. \n2.\n3.\n\n## Log\n\n## Carried over\n"
    );
}

#[test]
fn add_refuses_a_typed_project_token_naming_no_project_and_files_an_existing_one() {
    // docs/decisions/2026-12-26-a-task-is-never-given-a-project-that-does-not-exist-silently.md
    // (§Q5, §Q7 of docs/proposals/open-vaults-and-unknown-projects.md): before it the task went
    // to the Inbox with `@project(acme)` naming no project.
    let tmp = init();
    let dir = tmp.path();
    let inbox = read(dir, "Inbox.md");
    let r = refused(dir, &["add", "Call", "Bob", "@project(acme)"], "", 1);
    assert!(
        r.err.contains("`@project(acme)` names no project"),
        "{}",
        r.err
    );
    assert_eq!(read(dir, "Inbox.md"), inbox);
    std::fs::create_dir_all(dir.join("Acme")).unwrap();
    std::fs::write(
        dir.join("Acme/index.md"),
        "---\ntype: project\nkey: acme\n---\n# Acme\n",
    )
    .unwrap();
    ok(dir, &["add", "Call", "Bob", "@project(acme)"]);
    let acme = read(dir, "Acme/index.md");
    assert!(acme.contains("- [ ] Call Bob @id("), "{acme}");
    assert_eq!(read(dir, "Inbox.md"), inbox);
}

#[test]
fn edit_refuses_a_project_that_does_not_exist() {
    // docs/decisions/2026-12-26-a-task-is-never-given-a-project-that-does-not-exist-silently.md
    // (§Q7 of docs/proposals/open-vaults-and-unknown-projects.md): refused, exit 1, nothing
    // written; one that exists, by key or title, is written as its key.
    let tmp = init();
    let dir = tmp.path();
    let id = json(dir, &["add", "Call", "Bob"])["task_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let before = read(dir, "Inbox.md");
    for args in [["--project", "web"], ["--set", "project=web"]] {
        let mut edit = vec!["edit", id.as_str()];
        edit.extend(args);
        let r = refused(dir, &edit, "", 1);
        assert!(
            r.err.contains("no project has the key or name `web`"),
            "{}",
            r.err
        );
    }
    assert_eq!(read(dir, "Inbox.md"), before);
    std::fs::create_dir_all(dir.join("Web")).unwrap();
    std::fs::write(
        dir.join("Web/index.md"),
        "---\ntype: project\ntitle: Website\n---\n# Website\n",
    )
    .unwrap();
    ok(dir, &["edit", &id, "--project", "Website"]);
    assert!(read(dir, "Inbox.md").contains("@project(web)"));
}
