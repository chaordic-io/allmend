//! End-to-end tests of the `mimirbase` binary in temporary folders. Each test names the
//! `docs/SPEC.md` 3.3 rules it pins.

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use std::path::Path;
use std::process::Command;

use serde_json::Value;

const BIN: &str = env!("CARGO_BIN_EXE_mimirbase");

struct Run {
    code: i32,
    out: String,
    err: String,
}

fn run_in(cwd: &Path, args: &[&str]) -> Run {
    run_in_zone(cwd, args, "UTC")
}

/// Runs the binary with the system's time zone set to `zone` (`TZ`, R-3.1.62).
fn run_in_zone(cwd: &Path, args: &[&str], zone: &str) -> Run {
    let o = Command::new(BIN)
        .current_dir(cwd)
        .env("MIMIRBASE_LOG", "error")
        .env("TZ", zone)
        .args(args)
        .output()
        .unwrap();
    Run {
        code: o.status.code().unwrap_or(-1),
        out: String::from_utf8(o.stdout).unwrap(),
        err: String::from_utf8(o.stderr).unwrap(),
    }
}

fn vault(dir: &Path, args: &[&str]) -> Run {
    let mut all = vec!["--vault", dir.to_str().unwrap()];
    all.extend_from_slice(args);
    run_in(dir, &all)
}

/// Runs a command that must succeed without logging an error it did not expect (E9).
fn ok(dir: &Path, args: &[&str]) -> String {
    let r = vault(dir, args);
    assert_eq!(r.code, 0, "{args:?}: {}{}", r.out, r.err);
    let errors = test_support::error_log_lines(&r.err);
    assert!(errors.is_empty(), "{args:?} logged errors: {errors:#?}");
    r.out
}

fn json(dir: &Path, args: &[&str]) -> Value {
    let mut all = vec!["--json"];
    all.extend_from_slice(args);
    serde_json::from_str(&ok(dir, &all)).unwrap()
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

#[test]
fn r_3_3_56_init_creates_a_vault_once() {
    // R-3.3.56
    let tmp = init();
    let dir = tmp.path();
    for f in [
        ".mimirbase/config.toml",
        "AGENTS.md",
        "Inbox.md",
        "views/Today.md",
        "views/Upcoming.md",
        // Decision 2026-11-26-upcoming-lists-every-dated-task-and-a-by-project-view.
        "views/By project.md",
    ] {
        assert!(dir.join(f).is_file(), "{f}");
    }
    assert!(read(dir, ".mimirbase/config.toml").contains("name = \"Test\""));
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
    std::fs::write(dir.join(".mimirbase/config.toml"), "name = [").unwrap();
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
    // in its index.md.
    assert_eq!(v["title"], "Call Bob");
    assert_eq!(v["created_project"], "work");
    let inbox = read(dir, "projects/work/index.md");
    assert!(
        inbox.starts_with("# work\n- [ ] Call Bob @due(")
            && inbox.contains("T15:00Z) @every(friday) @p(1) @id("),
        "{inbox}"
    );
    let text = ok(dir, &["add", "--locale", "en-GB", "Plain", "task"]);
    assert!(text.starts_with("Added t-") && text.ends_with(" Plain task\n"));
    assert_eq!(vault(dir, &["add", "--locale", "xx", "x"]).code, 1);

    let ls = ok(dir, &["ls"]);
    assert!(
        ls.contains(&format!("[ ] {id:<10} Call Bob  due "))
            && ls.contains("  p1  (projects/work/index.md:2)"),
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
        show.starts_with("[ ] Call Bob\n  at projects/work/index.md:2\n")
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
            "2",
            "--set",
            "energy=low",
            "--set",
            "waiting",
            "--unset",
            "every",
        ],
    );
    let line = read(dir, "projects/work/index.md")
        .lines()
        .nth(1)
        .unwrap()
        .to_owned();
    // The title is replaced whole (tags included); each new unknown token goes right after the
    // last known one (R-3.1.27), fields applying in key order.
    assert_eq!(
        line,
        format!(
            "- [ ] Call Bob back @start(2026-11-30) @due(2026-12-01) @p(2) @id({id}) @waiting @energy(low)"
        )
    );
    assert_eq!(
        ok(dir, &["edit", &id, "--project", "web"]),
        format!("Updated {id}\n")
    );
    ok(dir, &["edit", &id, "--unset", "project"]);

    let done = ok(dir, &["done", &id, "--date", "2026-11-25"]);
    assert_eq!(done, format!("Done {id}\n"));
    assert!(read(dir, "projects/work/index.md").contains("- [x] Call Bob back"));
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
        hits.contains("task Call Bob back  (projects/work/index.md)"),
        "{hits}"
    );
    assert!(ok(dir, &["search", "--kind", "notes", "inbox"]).contains("note Inbox  (Inbox.md)"));
    assert_eq!(json(dir, &["search", "zzzz"])["total"], 0);
    assert_eq!(vault(dir, &["search", "--kind", "files", "x"]).code, 1);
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
        (
            Some("website-relaunch"),
            Some("projects/Website relaunch/index.md")
        )
    );
    // R-3.3.58 (docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md):
    // a project is a folder; its `index.md` holds only the name as its heading, and `--single`
    // is gone with single-note projects.
    assert_eq!(
        read(dir, "projects/Website relaunch/index.md"),
        "# Website relaunch\n"
    );
    let text = ok(dir, &["project", "new", "Ops: 2027", "--key", "ops"]);
    assert_eq!(text, "Created project ops (projects/Ops- 2027/index.md)\n");
    assert_eq!(
        read(dir, "projects/Ops- 2027/index.md"),
        "---\nkey: ops\n---\n# Ops: 2027\n"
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
    assert_eq!(v["path"], "projects/Untitled/index.md");
    // R-3.3.58 (docs/decisions/2026-11-27-untitled-project-file-names.md): numbered when taken.
    let v = json(dir, &["project", "new", ". ."]);
    assert_eq!(v["path"], "projects/Untitled 2/index.md");
    assert_eq!(read(dir, "projects/Untitled 2/index.md"), "# . .\n");
    assert_eq!(vault(dir, &["project", "new", " "]).code, 1);
    assert_eq!(
        vault(dir, &["project", "new", "Bad", "--key", "a b"]).code,
        1
    );
    // R-3.1.43: with no tasks heading, a project's task goes at the end of its index.md.
    ok(dir, &["add", "Task >ops"]);
    assert!(read(dir, "projects/Ops- 2027/index.md").contains("# Ops: 2027\n- [ ] Task @id("));

    // R-3.1.49, R-3.2.22: lint resolves paths ignoring letter case, as the index does.
    std::fs::write(
        dir.join("cased.md"),
        "[[Projects/ops- 2027/INDEX]] [o](PROJECTS/Ops-%202027/index.md)\n",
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
    // R-3.1.56, R-3.3.59: `lint --fix` moves a single-note project to `projects/<Name>/index.md`
    // and rewrites the links to it; `fixed.changes` names each change with an id `undo` takes,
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
        .current_dir(dir)
        .env("MIMIRBASE_LOG", "trace")
        .args(["--json", "ls"])
        .output()
        .unwrap();
    assert!(o.status.success());
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["total"], 1);
}

// R-3.3.12, E9: a history compaction that fails while a command opens the vault never stops
// the command, and is one warning on stderr, no error: for a local command and for one that
// opens the vault to sync (`mimirbase sync`, which then fails on the unreachable server). A
// compaction marker that is a directory stands in for storage that fails.
#[test]
fn r_3_3_12_a_failed_compaction_is_one_warning_on_stderr() {
    let tmp = init();
    let dir = tmp.path();
    let marker = dir.join(".mimirbase/local/history/compacted");
    let _ = std::fs::remove_file(&marker);
    std::fs::create_dir_all(&marker).unwrap();
    let server = "http://127.0.0.1:9";
    std::fs::write(
        dir.join(".mimirbase/local/remote.json"),
        serde_json::json!({ "server": server, "vault_id": "v" }).to_string(),
    )
    .unwrap();
    std::fs::write(
        dir.join(".mimirbase/local/credentials"),
        serde_json::json!({ server: { "token": "t", "device_id": "d", "device_name": "n" } })
            .to_string(),
    )
    .unwrap();
    for (args, code) in [(&["ls"][..], 0), (&["sync"][..], 6)] {
        let o = Command::new(BIN)
            .current_dir(dir)
            .env("MIMIRBASE_LOG", "warn")
            .env("MIMIRBASE_KEYRING", "off")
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
    // `mimirbase watch` without a remote opens the vault itself: it warns before it watches.
    std::fs::remove_file(dir.join(".mimirbase/local/remote.json")).unwrap();
    let mut watch = Command::new(BIN)
        .current_dir(dir)
        .env("MIMIRBASE_LOG", "warn")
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
    // `mimirbase history compact` applies the retention rules now, keeping lines it cannot read.
    let tmp = init();
    let dir = tmp.path();
    let log = dir.join(".mimirbase/local/history/log.jsonl");
    let now = jiff::Timestamp::now();
    // Opening looked a moment ago, so only the command compacts.
    std::fs::write(
        dir.join(".mimirbase/local/history/compacted"),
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
    let history = dir.join(".mimirbase/local/history");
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
