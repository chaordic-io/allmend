// SPDX-License-Identifier: AGPL-3.0-or-later
//! `allmend claim`, `release` and `next` (R-3.3.79, R-3.4.30): the binary on a folder, many
//! processes racing for one task, and devices racing through a real `allmend-server` on a real S3
//! store (`SeaweedFS`, through `test-support`; Docker or Podman is required, E5).

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};
use test_support::{Seaweed, Server};

const BIN: &str = env!("CARGO_BIN_EXE_allmend");
const EMAIL: &str = "owner@example.com";
const PASSWORD: &str = "correct horse battery";
const TASKS: &str = "# Inbox\n- [ ] Write docs @id(t-docs)\n- [ ] Fix bug @assign(agent:claude) @id(t-bugs)\n- [ ] Low one @p(low) @assign(agent:claude) @id(t-low1)\n";

fn command(home: &Path, dir: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(BIN);
    c.envs(test_support::no_user_data());
    c.arg("--vault")
        .arg(dir)
        .args(args)
        .env("ALLMEND_KEYRING", "off")
        .env("XDG_CONFIG_HOME", home)
        .env("ALLMEND_PASSWORD", PASSWORD)
        .env("ALLMEND_LOG", "error")
        // The host's model never reaches the agent's writes (R-3.3.113).
        .env_remove("ALLMEND_MODEL")
        .env("TZ", "UTC");
    c
}

/// Runs a command, whatever its exit code, and asserts that it logged no error: a refusal or
/// an unreachable server is an expected outcome, never an error log (E9).
fn run(home: &Path, dir: &Path, args: &[&str]) -> Output {
    let o = command(home, dir, args).output().unwrap();
    assert_no_error_logs(&o, &format!("{args:?}"));
    o
}

fn assert_no_error_logs(o: &Output, what: &str) {
    let stderr = err(o);
    let errors = test_support::error_log_lines(&stderr);
    assert!(errors.is_empty(), "{what} logged errors: {errors:#?}");
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// Runs a command that must succeed without logging an error (E9).
fn ok(home: &Path, dir: &Path, args: &[&str]) -> String {
    let o = run(home, dir, args);
    assert!(o.status.success(), "{args:?}: {}{}", out(&o), err(&o));
    out(&o)
}

/// Starts every command before waiting for any, and returns their outputs in order; none may
/// log an error, whoever wins (E9).
fn all_at_once(commands: Vec<Command>) -> Vec<Output> {
    let children: Vec<_> = commands
        .into_iter()
        .map(|mut c| {
            c.stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect();
    let outputs: Vec<Output> = children
        .into_iter()
        .map(|c| c.wait_with_output().unwrap())
        .collect();
    for (i, o) in outputs.iter().enumerate() {
        assert_no_error_logs(o, &format!("process {i}"));
    }
    outputs
}

/// A local vault holding [`TASKS`].
fn local_vault() -> (tempfile::TempDir, tempfile::TempDir) {
    let home = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    ok(home.path(), dir.path(), &["init", "--name", "Claims"]);
    fs::write(dir.path().join("Inbox.md"), TASKS).unwrap();
    (home, dir)
}

fn inbox(dir: &Path) -> String {
    fs::read_to_string(dir.join("Inbox.md")).unwrap()
}

#[test]
#[allow(clippy::too_many_lines)] // one scenario on one folder, step by step
fn r_3_3_79_claim_release_and_next_from_the_command_line() {
    // R-3.3.79, R-3.3.53: claim sets In progress and assigns; the same instance again is a
    // no-op; another instance is exit 7 with the holder; release frees it; next follows
    // Today's order and the mode.
    let (home, dir) = local_vault();
    let (h, d) = (home.path(), dir.path());
    // The default mode is `assigned`: a task nobody assigned to the agent is refused.
    let o = run(h, d, &["claim", "t-docs", "--as", "agent:claude"]);
    assert_eq!(o.status.code(), Some(7), "{}", err(&o));
    assert!(
        err(&o).contains("not assigned to this agent"),
        "{}",
        err(&o)
    );
    let v: Value = serde_json::from_str(&ok(
        h,
        d,
        &[
            "--json",
            "claim",
            "t-bugs",
            "--as",
            "agent:claude",
            "--instance",
            "one",
        ],
    ))
    .unwrap();
    assert_eq!(v["claimed"], true);
    assert_eq!(v["already"], false);
    assert_eq!(v["id"], "t-bugs");
    assert!(
        inbox(d).contains("- [ ] Fix bug @status(In progress) @assign(agent:claude) @id(t-bugs)")
    );
    let again = ok(
        h,
        d,
        &[
            "claim",
            "t-bugs",
            "--as",
            "agent:claude",
            "--instance",
            "one",
        ],
    );
    assert_eq!(again, "Already yours: t-bugs Fix bug\n");
    let other = run(
        h,
        d,
        &[
            "claim",
            "t-bugs",
            "--as",
            "agent:claude",
            "--instance",
            "two",
        ],
    );
    assert_eq!(other.status.code(), Some(7));
    assert!(
        err(&other).contains("held by agent:claude (instance one) since 20"),
        "{}",
        err(&other)
    );
    // Without --instance, every run is its own instance.
    assert_eq!(
        run(h, d, &["claim", "t-bugs", "--as", "agent:claude"])
            .status
            .code(),
        Some(7)
    );
    // Another instance may not release it; a person may.
    let o = run(
        h,
        d,
        &[
            "release",
            "t-bugs",
            "--as",
            "agent:claude",
            "--instance",
            "two",
        ],
    );
    assert_eq!(o.status.code(), Some(7));
    assert_eq!(
        ok(h, d, &["release", "t-bugs"]),
        "Released (was held by agent:claude)\n"
    );
    assert_eq!(
        ok(h, d, &["release", "t-bugs"]),
        "Nothing to release: nobody holds it\n"
    );
    assert!(inbox(d).contains("- [ ] Fix bug @assign(agent:claude) @id(t-bugs)\n"));
    // `next` is the claimable task first in Today's order (`sort: p, due`).
    // `sort: p` puts a priority before none.
    assert_eq!(
        ok(h, d, &["next", "--for", "agent:claude"]),
        "t-low1 Low one (Inbox.md:4)\n"
    );
    let v: Value = serde_json::from_str(&ok(
        h,
        d,
        &["--json", "next", "--for", "agent:claude", "--claim"],
    ))
    .unwrap();
    assert_eq!(v["claimed"], true);
    assert_eq!(v["task"]["id"], "t-low1");
    let v: Value = serde_json::from_str(&ok(
        h,
        d,
        &["--json", "next", "--for", "agent:claude", "--claim"],
    ))
    .unwrap();
    assert_eq!(v["task"]["id"], "t-bugs");
    assert_eq!(
        ok(h, d, &["next", "--for", "agent:claude"]),
        "Nothing to do for agent:claude\n"
    );
    // The `unassigned` mode, set in the vault's config, also takes a task nobody has.
    let config = d.join(".allmend/config.toml");
    let mut text = fs::read_to_string(&config).unwrap();
    text.push_str("\n[agents.claude]\nclaim = \"unassigned\"\n");
    fs::write(&config, text).unwrap();
    assert_eq!(
        ok(h, d, &["next", "--for", "agent:claude"]),
        "t-docs Write docs (Inbox.md:2)\n"
    );
    // A done task needs --force, which reopens it.
    ok(h, d, &["done", "t-docs"]);
    assert_eq!(
        run(h, d, &["claim", "t-docs", "--as", "sam"]).status.code(),
        Some(7)
    );
    ok(h, d, &["claim", "t-docs", "--as", "sam", "--force"]);
    assert!(inbox(d).contains("- [ ] Write docs @status(In progress) @assign(sam) @id(t-docs)"));
    // History keeps who claimed, as which instance.
    let log = fs::read_to_string(d.join(".allmend/local/history/log.jsonl")).unwrap();
    assert!(log.contains("\"instance\":\"one\""), "{log}");
}

#[test]
fn r_3_3_79_processes_racing_for_one_task_one_wins() {
    // R-3.3.79, R-3.3.7: N `allmend claim` processes started together on one folder: exactly
    // one exits 0, every other exits 7 naming the one holder. Repeated with fresh folders.
    const PROCESSES: usize = 8;
    const ROUNDS: usize = 25;
    for round in 0..ROUNDS {
        let (home, dir) = local_vault();
        let mut config = fs::read_to_string(dir.path().join(".allmend/config.toml")).unwrap();
        for i in 0..PROCESSES {
            let _ = write!(config, "\n[agents.bot{i}]\nclaim = \"unassigned\"\n");
        }
        config.push_str("\n[agents.claude]\nclaim = \"unassigned\"\n");
        fs::write(dir.path().join(".allmend/config.toml"), config).unwrap();
        let children: Vec<Command> = (0..PROCESSES)
            .map(|i| {
                // Half are instances of one agent, half other agents.
                let who = if i % 2 == 0 {
                    "agent:claude".to_owned()
                } else {
                    format!("agent:bot{i}")
                };
                let instance = format!("i{i}");
                command(
                    home.path(),
                    dir.path(),
                    &["claim", "t-docs", "--as", &who, "--instance", &instance],
                )
            })
            .collect();
        let outputs = all_at_once(children);
        let winners = outputs.iter().filter(|o| o.status.success()).count();
        assert_eq!(
            winners,
            1,
            "round {round}: {:#?}",
            outputs
                .iter()
                .map(|o| (o.status, err(o)))
                .collect::<Vec<_>>()
        );
        for o in outputs.iter().filter(|o| !o.status.success()) {
            assert_eq!(o.status.code(), Some(7), "round {round}: {}", err(o));
            let e = err(o);
            assert!(
                e.contains("held by agent:") || e.contains("assigned to agent:"),
                "round {round}: {e}"
            );
        }
        let text = inbox(dir.path());
        let line = text.lines().nth(1).unwrap();
        assert_eq!(line.matches("@assign(").count(), 1, "round {round}: {line}");
    }
}

/// Runs `allmend` without `--vault` (login to the user's credentials file, clone).
fn bare(home: &Path, args: &[&str]) -> String {
    let o = Command::new(BIN)
        .envs(test_support::no_user_data())
        .args(args)
        .env("ALLMEND_KEYRING", "off")
        .env("XDG_CONFIG_HOME", home)
        .env("ALLMEND_PASSWORD", PASSWORD)
        .env("ALLMEND_LOG", "error")
        .env_remove("ALLMEND_MODEL")
        .output()
        .unwrap();
    assert!(o.status.success(), "{args:?}: {}{}", out(&o), err(&o));
    out(&o)
}

/// A server with one vault, and devices that cloned it.
struct Shared {
    _store: Seaweed,
    server: Server,
    home: tempfile::TempDir,
    /// Each device's folder, under a temporary folder kept alive here.
    devices: Vec<(tempfile::TempDir, std::path::PathBuf)>,
}

impl Shared {
    fn start(devices: usize) -> Self {
        let store = Seaweed::start(false);
        let server = Server::start(&store, &format!("claims-{}", std::process::id()));
        let url = server.url.clone();
        let (_, vault_id) = test_support::owner_with_vault(&url, EMAIL, PASSWORD, "Shared");
        let remote = format!("{url}/{vault_id}");
        let home = tempfile::tempdir().unwrap();
        let h = home.path();
        let first = tempfile::tempdir().unwrap();
        let d = first.path().to_path_buf();
        ok(h, &d, &["init", "--name", "Shared"]);
        ok(
            h,
            &d,
            &["login", &url, "--email", EMAIL, "--device-name", "first"],
        );
        ok(h, &d, &["remote", "add", &remote]);
        fs::write(d.join("Inbox.md"), TASKS).unwrap();
        ok(h, &d, &["sync"]);
        let mut all = vec![(first, d)];
        for n in 1..devices {
            bare(
                h,
                &[
                    "login",
                    &url,
                    "--email",
                    EMAIL,
                    "--device-name",
                    &format!("d{n}"),
                ],
            );
            let parent = tempfile::tempdir().unwrap();
            let folder = parent.path().join("shared");
            bare(h, &["clone", &remote, folder.to_str().unwrap()]);
            all.push((parent, folder));
        }
        Self {
            _store: store,
            server,
            home,
            devices: all,
        }
    }

    fn folder(&self, n: usize) -> std::path::PathBuf {
        self.devices[n].1.clone()
    }
}

#[test]
#[allow(clippy::too_many_lines)] // one scenario against one server, step by step
fn r_3_4_30_devices_claiming_through_allmend_server() {
    // R-3.4.30, R-3.3.79 (E5: a real server): of devices claiming one task, exactly one
    // succeeds, the server having committed it; a device whose claim the server refuses as out
    // of date puts it back, pulls and is refused with the holder; offline, a claim is refused.
    const DEVICES: usize = 3;
    const ROUNDS: usize = 6;
    let shared = Shared::start(DEVICES);
    let h = shared.home.path();
    // One after the other: the second device is told who holds it.
    ok(
        h,
        &shared.folder(0),
        &[
            "claim",
            "t-bugs",
            "--as",
            "agent:claude",
            "--instance",
            "laptop",
        ],
    );
    let o = run(
        h,
        &shared.folder(1),
        &[
            "claim",
            "t-bugs",
            "--as",
            "agent:claude",
            "--instance",
            "desk",
        ],
    );
    assert_eq!(o.status.code(), Some(7), "{}{}", out(&o), err(&o));
    // Another device's history has the claim as a synced change: it names the holder, not the
    // instance, which only the claiming device's history keeps.
    assert!(err(&o).contains("held by agent:claude"), "{}", err(&o));
    assert!(
        !inbox(&shared.folder(1))
            .contains("Fix bug @status(In progress) @assign(agent:claude) @assign")
    );
    // At once, round after round, each round on a task of its own.
    let mut tasks = String::from("# Races\n");
    for round in 0..ROUNDS {
        let _ = writeln!(tasks, "- [ ] Race {round} @id(t-rc{round:02})");
    }
    fs::write(shared.folder(0).join("Races.md"), &tasks).unwrap();
    ok(h, &shared.folder(0), &["sync"]);
    for n in 1..DEVICES {
        ok(h, &shared.folder(n), &["sync"]);
    }
    for round in 0..ROUNDS {
        let id = format!("t-rc{round:02}");
        let children: Vec<Command> = (0..DEVICES)
            .map(|n| {
                // People: no claim mode narrows what they may take.
                let who = format!("dev{n}");
                command(
                    h,
                    &shared.folder(n),
                    &["claim", &id, "--as", &who, "--force"],
                )
            })
            .collect();
        let outputs = all_at_once(children);
        let results: Vec<_> = outputs.iter().map(|o| (o.status.code(), err(o))).collect();
        let winners = outputs.iter().filter(|o| o.status.success()).count();
        assert_eq!(winners, 1, "round {round}: {results:#?}");
        for (code, e) in &results {
            if *code != Some(0) {
                assert_eq!(*code, Some(7), "round {round}: {e}");
                assert!(
                    e.contains("the task is taken: held by dev"),
                    "round {round}: {e}"
                );
            }
        }
        // The server has exactly one claimant on the task.
        ok(h, &shared.folder(0), &["sync"]);
        let text = fs::read_to_string(shared.folder(0).join("Races.md")).unwrap();
        let line = text.lines().find(|l| l.contains(&id)).unwrap();
        assert_eq!(line.matches("@assign(").count(), 1, "round {round}: {line}");
        assert!(
            line.contains("@status(In progress)"),
            "round {round}: {line}"
        );
    }
    // How often a device's claim lost at the server and was put back (a release in its own
    // history): races decide it, so it is reported, not asserted (the in-process tests pin it).
    let put_back: usize = (0..DEVICES)
        .map(|n| {
            fs::read_to_string(shared.folder(n).join(".allmend/local/history/log.jsonl"))
                .unwrap()
                .matches("\"action\":\"release\"")
                .count()
        })
        .sum();
    eprintln!("claims put back after a server refusal: {put_back}");
    // Offline: the remote points at a server that is not there (with the same login).
    let dead = shared.folder(2);
    let remote_file = dead.join(".allmend/local/remote.json");
    let mut remote: Value =
        serde_json::from_str(&fs::read_to_string(&remote_file).unwrap()).unwrap();
    let url = remote["server"].as_str().unwrap().to_owned();
    remote["server"] = json!("http://127.0.0.1:9");
    fs::write(&remote_file, remote.to_string()).unwrap();
    // The login is in the user's file, never in the vault (decision
    // 2026-11-29-wayland-gets-allmend-add-gui-and-the-cli-token-leaves-the-va).
    assert!(!dead.join(".allmend/local/credentials").exists());
    let creds_path = h.join("allmend/credentials");
    let mut creds: Value = serde_json::from_str(&fs::read_to_string(&creds_path).unwrap()).unwrap();
    creds["http://127.0.0.1:9"] = creds[&url].clone();
    fs::write(&creds_path, creds.to_string()).unwrap();
    let before = inbox(&dead);
    let o = run(h, &dead, &["claim", "t-low1", "--as", "agent:claude"]);
    assert_eq!(o.status.code(), Some(6), "{}{}", out(&o), err(&o));
    assert!(err(&o).contains("can't claim while offline"), "{}", err(&o));
    assert_eq!(inbox(&dead), before);
    shared.server.assert_no_error_lines();
}

/// A local vault holding [`TASKS`] whose remote is set but has no login (no credentials in
/// `home`, the keyring off).
fn vault_without_login() -> (tempfile::TempDir, tempfile::TempDir) {
    let (home, dir) = local_vault();
    fs::write(
        dir.path().join(".allmend/local/remote.json"),
        json!({ "server": "http://127.0.0.1:9", "vault_id": "v-none" }).to_string(),
    )
    .unwrap();
    (home, dir)
}

#[test]
fn r_3_4_30_a_remote_without_a_login_refuses_claims() {
    // R-3.4.30, R-3.3.53: a vault with a sync server but no usable login never claims
    // locally: exit 6, the reason named, the file unchanged; `next` without `--claim` still
    // answers, needing no server.
    let (home, dir) = vault_without_login();
    let (h, d) = (home.path(), dir.path());
    let o = run(h, d, &["claim", "t-bugs", "--as", "agent:claude"]);
    assert_eq!(o.status.code(), Some(6), "{}{}", out(&o), err(&o));
    assert!(err(&o).contains("not logged in"), "{}", err(&o));
    assert_eq!(inbox(d), TASKS);
    assert_eq!(
        ok(h, d, &["next", "--for", "agent:claude"]),
        "t-low1 Low one (Inbox.md:4)\n"
    );
}

#[test]
fn r_3_4_30_next_claim_of_a_task_without_id_writes_nothing_when_unconfirmed() {
    // R-3.3.79, R-3.4.30: regression, `next --claim` gave an id-less task its `@id` in a write
    // of its own before the claim, so a claim the server could not confirm still changed the
    // file. The claim gives the `@id` in its one write, which is put back or never made.
    let (home, dir) = vault_without_login();
    let (h, d) = (home.path(), dir.path());
    let text = "# Inbox\n- [ ] No id yet @assign(agent:claude)\n";
    fs::write(d.join("Inbox.md"), text).unwrap();
    let o = run(h, d, &["next", "--for", "agent:claude", "--claim"]);
    assert_eq!(o.status.code(), Some(6), "{}{}", out(&o), err(&o));
    assert_eq!(inbox(d), text);
    let log = fs::read_to_string(d.join(".allmend/local/history/log.jsonl")).unwrap_or_default();
    assert!(!log.contains("agent:claude"), "{log}");
}

#[test]
fn r_3_3_79_next_claim_reports_the_id_it_gave() {
    // R-3.3.79: regression, `next --claim --json` reported `task.id: null` for a task the claim
    // had just given its `@id`.
    let (home, dir) = local_vault();
    let (h, d) = (home.path(), dir.path());
    fs::write(
        d.join("Inbox.md"),
        "# Inbox\n- [ ] No id yet @assign(agent:claude)\n",
    )
    .unwrap();
    let v: Value = serde_json::from_str(&ok(
        h,
        d,
        &["--json", "next", "--for", "agent:claude", "--claim"],
    ))
    .unwrap();
    assert_eq!(v["claimed"], true);
    let id = v["claim"]["id"].as_str().unwrap();
    assert_eq!(v["task"]["id"], id);
    assert!(inbox(d).contains(&format!("@id({id})")), "{}", inbox(d));
}

/// Today in UTC (the vault's zone: `init` runs with `TZ=UTC`), as a date.
fn today() -> jiff::civil::Date {
    jiff::Timestamp::now()
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .date()
}

#[test]
fn r_3_3_79_an_agent_claims_and_completes_only_from_the_start_or_due() {
    // R-3.3.79, R-3.3.53 (docs/decisions/2026-12-07-agents-claim-take-next-and-complete-a-task-only-from-its-sta.md):
    // before its start, else its due, an agent's claim and completion are exit 7 naming when;
    // `next` skips it; `--force` overrides; a person is not restricted.
    let (home, dir) = local_vault();
    let (h, d) = (home.path(), dir.path());
    fs::write(
        d.join("Inbox.md"),
        "# Inbox\n- [ ] Later @start(2999-01-01) @assign(agent:claude) @id(t-late)\n- [ ] Later too @due(2999-02-01) @assign(agent:claude) @id(t-lat2)\n",
    )
    .unwrap();
    assert_eq!(
        ok(h, d, &["next", "--for", "agent:claude", "--claim"]),
        "Nothing to do for agent:claude\n"
    );
    let o = run(h, d, &["claim", "t-late", "--as", "agent:claude"]);
    assert_eq!(o.status.code(), Some(7), "{}", err(&o));
    assert!(
        err(&o).contains("the task isn't ready until 2999-01-01 (UTC, its start date)"),
        "{}",
        err(&o)
    );
    let o = run(h, d, &["done", "t-lat2", "--as", "agent:claude"]);
    assert_eq!(o.status.code(), Some(7), "{}", err(&o));
    assert!(
        err(&o).contains("isn't ready until 2999-02-01 (UTC, its due date)"),
        "{}",
        err(&o)
    );
    assert!(inbox(d).contains("- [ ] Later too @due(2999-02-01)"));
    ok(
        h,
        d,
        &["claim", "t-late", "--as", "agent:claude", "--force"],
    );
    ok(h, d, &["done", "t-lat2", "--as", "agent:claude", "--force"]);
    assert!(inbox(d).contains("- [x] Later too"), "{}", inbox(d));
    // People: no restriction.
    ok(h, d, &["release", "t-late"]);
    ok(h, d, &["claim", "t-late", "--as", "sam"]);
    ok(h, d, &["done", "t-late"]);
}

#[test]
fn r_3_3_79_an_agent_s_done_needs_its_claim() {
    // R-3.3.79, R-3.3.53 (docs/decisions/2026-12-07-an-agent-completes-only-a-task-it-has-claimed.md):
    // "We should require claim for agents" (owner 2026-12-07). Unclaimed: exit 7 with the
    // command that claims it; held by another agent: exit 7 naming it; claimed (by any
    // instance): done; `--force` overrides; a person is not restricted.
    let (home, dir) = local_vault();
    let (h, d) = (home.path(), dir.path());
    fs::write(
        d.join("Inbox.md"),
        "# Inbox\n- [ ] Write docs @assign(agent:claude) @id(t-docs)\n- [ ] Plan party @assign(agent:codex) @id(t-prty)\n- [ ] Tidy up @assign(agent:claude) @id(t-tidy)\n",
    )
    .unwrap();
    let before = inbox(d);
    let o = run(h, d, &["done", "t-docs", "--as", "agent:claude"]);
    assert_eq!(o.status.code(), Some(7), "{}", err(&o));
    assert_eq!(
        err(&o),
        "error: nobody has claimed the task: an agent completes only a task it has claimed (force overrides this); claim it first (allmend claim t-docs --as agent:claude)\n"
    );
    ok(h, d, &["claim", "t-prty", "--as", "agent:codex"]);
    let o = run(h, d, &["done", "t-prty", "--as", "agent:claude"]);
    assert_eq!(o.status.code(), Some(7), "{}", err(&o));
    assert!(
        err(&o).contains("the task is held by agent:codex (instance cli-")
            && err(&o)
                .contains("claim it once it is released (allmend claim t-prty --as agent:claude)"),
        "{}",
        err(&o)
    );
    let held = inbox(d);
    assert!(held.contains("- [ ] Write docs @assign(agent:claude) @id(t-docs)"));
    assert_eq!(held.replace(" @status(In progress)", ""), before);
    // Claimed in one run, completed in another (each run its own instance).
    ok(h, d, &["claim", "t-docs", "--as", "agent:claude"]);
    ok(h, d, &["done", "t-docs", "--as", "agent:claude"]);
    ok(h, d, &["done", "t-tidy", "--as", "agent:claude", "--force"]);
    ok(h, d, &["done", "t-prty"]);
    let text = inbox(d);
    assert!(!text.contains("- [ ] "), "{text}");
}

#[test]
fn r_3_3_79_a_next_claim_and_done_loop_on_a_monthly_task_stops_after_one_occurrence() {
    // Regression for the owner's report (2026-12-07): "if I have a task marked '1st day of the
    // month, every month', I don't want it to start an infinite loop of taking each subsequent
    // next instance of the task". An agent's `next --claim` then `done`, repeated, takes today's
    // occurrence once; the next one, on the 1st of next month, is not offered, and completing
    // it without claiming is refused too.
    let (home, dir) = local_vault();
    let (h, d) = (home.path(), dir.path());
    // The date is read once: a run that crosses UTC midnight (at a month's end, into the
    // next occurrence's day) has nothing to judge and stops below, so it can't flake.
    let day = today();
    fs::write(
        d.join("Inbox.md"),
        format!(
            "# Inbox\n- [ ] Pay rent @due({day}) @every(month on 1) @assign(agent:claude) @id(t-rent)\n"
        ),
    )
    .unwrap();
    let mut done = Vec::new();
    for _ in 0..5 {
        let v: Value = serde_json::from_str(&ok(
            h,
            d,
            &["--json", "next", "--for", "agent:claude", "--claim"],
        ))
        .unwrap();
        let Some(id) = v["task"]["id"].as_str() else {
            break;
        };
        ok(h, d, &["done", id, "--as", "agent:claude"]);
        done.push(id.to_owned());
    }
    if today() != day {
        return;
    }
    assert_eq!(done, ["t-rent"]);
    let text = inbox(d);
    let next = text
        .lines()
        .find(|l| l.contains("@prev(t-rent)"))
        .unwrap()
        .to_owned();
    let first = day
        .first_of_month()
        .checked_add(jiff::Span::new().months(1))
        .unwrap();
    assert!(
        next.starts_with(&format!("- [ ] Pay rent @due({first})")),
        "{text}"
    );
    let id = next.rsplit_once("@id(").unwrap().1.trim_end_matches(')');
    let o = run(h, d, &["done", id, "--as", "agent:claude"]);
    if today() != day {
        return;
    }
    assert_eq!(o.status.code(), Some(7), "{}", err(&o));
    assert_eq!(inbox(d), text, "nothing written");
}

#[test]
fn r_3_4_30_next_claim_refuses_a_claim_the_server_cannot_confirm() {
    // R-3.4.30 (assumed 2026-11-29, not confirmed), E5: regression, `next --claim` in a vault
    // without statuses, with a server, took the `unconfirmable` refusal of a task already
    // assigned to the claimant for a lost race, asked again, was offered the same task each
    // time and exited 4 with "other claimants kept taking the next tasks first". It is refused
    // as `claim` is (exit 7, `unconfirmable`), and nothing is written.
    let shared = Shared::start(1);
    let (h, d) = (shared.home.path(), shared.folder(0));
    let config = d.join(".allmend/config.toml");
    let toml: String = fs::read_to_string(&config)
        .unwrap()
        .lines()
        .map(|l| {
            if l.starts_with("statuses = ") {
                "statuses = []\n".to_owned()
            } else {
                format!("{l}\n")
            }
        })
        .collect();
    assert!(toml.contains("statuses = []\n"), "{toml}");
    fs::write(&config, toml).unwrap();
    ok(h, &d, &["sync"]);
    let before = inbox(&d);
    let o = run(h, &d, &["next", "--for", "agent:claude", "--claim"]);
    assert_eq!(o.status.code(), Some(7), "{}{}", out(&o), err(&o));
    // The CLI prints the refusal's message (exit 7 is `claim_refused`), which here says why
    // the server can't confirm it.
    let both = format!("{}{}", out(&o), err(&o));
    assert!(
        both.contains("the sync server can't confirm the claim"),
        "{both}"
    );
    assert!(!both.contains("other claimants"), "{both}");
    assert_eq!(inbox(&d), before);
    let log = fs::read_to_string(d.join(".allmend/local/history/log.jsonl")).unwrap_or_default();
    assert!(!log.contains("\"action\":\"claim\""), "{log}");
    shared.server.assert_no_error_lines();
}

#[test]
fn r_3_3_87_claim_release_and_next_note_the_agents_presence() {
    // R-3.3.87: `claim`, `release` and `next` as an agent note its presence as the note
    // commands do (R-3.3.83, R-3.3.84): `client` null, `read_only` false, `instance` from
    // `--instance`; as a person, none.
    let (home, dir) = local_vault();
    let (h, d) = (home.path(), dir.path());
    let presence = |name: &str| -> Option<Value> {
        fs::read_to_string(d.join(format!(".allmend/local/agents/{name}.json")))
            .ok()
            .map(|t| serde_json::from_str(&t).unwrap())
    };
    ok(h, d, &["next", "--for", "agent:scout"]);
    let seen = presence("scout").expect("next notes presence");
    assert_eq!(seen["name"], "scout");
    assert_eq!(seen["instance"], Value::Null);
    assert_eq!(seen["client"], Value::Null);
    assert_eq!(seen["read_only"], false);
    assert_eq!(
        seen["mount"],
        vault_core::vault::presence::mount_of(d).as_str()
    );
    ok(
        h,
        d,
        &[
            "claim",
            "t-bugs",
            "--as",
            "agent:claude",
            "--instance",
            "laptop-1",
        ],
    );
    let seen = presence("claude").expect("claim notes presence");
    assert_eq!(seen["instance"], "laptop-1");
    fs::remove_file(d.join(".allmend/local/agents/claude.json")).unwrap();
    ok(
        h,
        d,
        &[
            "release",
            "t-bugs",
            "--as",
            "agent:claude",
            "--instance",
            "laptop-1",
        ],
    );
    assert!(presence("claude").is_some(), "release notes presence");
    // A person's claim is no agent's presence.
    ok(h, d, &["claim", "t-docs", "--as", "sam"]);
    let names: Vec<String> = fs::read_dir(d.join(".allmend/local/agents"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
}
