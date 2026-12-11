// SPDX-License-Identifier: AGPL-3.0-or-later
//! Connect against the agent apps' real CLIs in a temporary home (R-3.6.75 to R-3.6.77;
//! docs/proposals/agents-in-the-app.md §5 "Real services, not mocks"): Connect runs the row's own
//! command, the CLI writes its own config file, the test reads that file back with a JSON parser
//! and asks the CLI itself, and Disconnect removes the entry again. A CLI that isn't installed
//! here is skipped, saying so; nothing stands in for it (E5).

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};
use vault_app::connect::engine::{
    self, Change, Context, Disconnected, Env, Outcome, Records, Request, VaultRef,
};
use vault_app::connect::targets::Os;

const CLI: &str = "/opt/allmend/bin/allmend";

/// The agent app's CLI on this machine's `PATH`, or `None` with the reason printed.
fn installed(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let found = std::env::split_paths(&path)
        .map(|d| d.join(program))
        .find(|p| p.is_file());
    if found.is_none() {
        eprintln!("skipped: `{program}` is not installed in this test environment");
    }
    found
}

/// A temporary home whose environment has only `PATH` (the real one, so the CLI and its `node`
/// are found) and `HOME`: nothing of the user's own config is read or written.
struct Home {
    dir: tempfile::TempDir,
    env: Env,
}

impl Home {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = std::env::var_os("PATH").unwrap_or_default();
        let env = Env::isolated(Os::current(), dir.path(), &[("PATH", path.as_os_str())]);
        Self { dir, env }
    }

    fn vault(&self, name: &str) -> VaultRef {
        let root = self.dir.path().join(name);
        std::fs::create_dir_all(&root).unwrap();
        VaultRef {
            id: "v1".into(),
            root,
            name: name.into(),
        }
    }

    /// The CLI run as the test's user, in `cwd`.
    fn cli(&self, program: &Path, args: &[&str], cwd: &Path) -> String {
        let out = Command::new(program)
            .args(args)
            .current_dir(cwd)
            .env_clear()
            .env("HOME", self.dir.path())
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .output()
            .unwrap();
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    }

    fn json(&self, rel: &str) -> Value {
        serde_json::from_str(&std::fs::read_to_string(self.dir.path().join(rel)).unwrap()).unwrap()
    }
}

fn connect(
    home: &Home,
    request: &Request,
    vault: &VaultRef,
) -> (engine::Plan, engine::Record, Records) {
    let mut records = Records::default();
    let cx = Context {
        env: &home.env,
        cli: Some(Path::new(CLI)),
        records: &Records::default(),
    };
    let plan = engine::plan(&cx, request, vault).unwrap();
    let out = engine::connect(
        &cx,
        &mut records,
        request,
        vault,
        &plan.token,
        jiff::Timestamp::now(),
    )
    .unwrap();
    let Outcome::Connected { record } = out else {
        panic!("{out:?}");
    };
    (plan, *record, records)
}

fn args(vault: &VaultRef, agent: &str, read_only: bool) -> Value {
    let mut a = json!([
        "mcp",
        "--vault",
        vault.root.display().to_string(),
        "--as",
        format!("agent:{agent}")
    ]);
    if read_only {
        a.as_array_mut().unwrap().push(json!("--read-only"));
    }
    a
}

#[test]
fn r_3_6_75_claude_code_through_claude_mcp_add_in_the_vault_folder() {
    let Some(claude) = installed("claude") else {
        return;
    };
    let home = Home::new();
    // A folder name with a space: the command gets it as one argument.
    let vault = home.vault("My Notes");
    let request = Request {
        target: "claude-code".into(),
        vault: vault.id.clone(),
        agent: "claude".into(),
        read_only: true,
    };
    let (plan, record, mut records) = connect(&home, &request, &vault);
    let Some(Change::Command { command, folder }) = &plan.change else {
        panic!("{plan:?}");
    };
    assert_eq!(
        folder.as_deref(),
        Some(vault.root.display().to_string().as_str())
    );
    assert!(
        command.starts_with("claude mcp add --scope local allmend-my-notes -- "),
        "{command}"
    );
    // Claude Code's local scope: its own file, under the vault folder's project, which Claude
    // Code names by its real path (on macOS a temporary folder's `/var` is `/private/var`, found
    // on the first macOS gate run, 2026-12-11). The app itself never reads this key.
    let config = home.json(".claude.json");
    let project = std::fs::canonicalize(&vault.root).unwrap();
    let entry =
        &config["projects"][project.display().to_string()]["mcpServers"]["allmend-my-notes"];
    assert_eq!(entry["command"], CLI, "{config:#}");
    assert_eq!(entry["args"], args(&vault, "claude", true));
    let listed = home.cli(&claude, &["mcp", "get", "allmend-my-notes"], &vault.root);
    assert!(listed.contains("Local config"), "{listed}");
    // Disconnect runs `claude mcp remove`: the entry is gone, nothing else of the file.
    let other_keys: Vec<String> = config.as_object().unwrap().keys().cloned().collect();
    assert_eq!(
        engine::disconnect(&home.env, &mut records, &record.id).unwrap(),
        Disconnected::Removed
    );
    let after = home.json(".claude.json");
    let servers = &after["projects"][vault.root.display().to_string()]["mcpServers"];
    assert!(servers.get("allmend-my-notes").is_none(), "{after:#}");
    for key in other_keys {
        assert!(after.get(&key).is_some(), "{key} kept");
    }
    assert_eq!(records.connections, Vec::new());
}

#[test]
fn r_3_6_75_gemini_cli_through_gemini_mcp_add_at_user_scope() {
    let Some(gemini) = installed("gemini") else {
        return;
    };
    let home = Home::new();
    let vault = home.vault("Work");
    let request = Request {
        target: "gemini".into(),
        vault: vault.id.clone(),
        agent: "gemini".into(),
        read_only: false,
    };
    let (plan, record, mut records) = connect(&home, &request, &vault);
    let Some(Change::Command { command, folder }) = &plan.change else {
        panic!("{plan:?}");
    };
    assert!(
        command.starts_with("gemini mcp add -s user allmend-work "),
        "{command}"
    );
    assert_eq!(folder, &None);
    // User scope: `~/.gemini/settings.json`, never a file in the vault.
    let settings = home.json(".gemini/settings.json");
    assert_eq!(
        settings["mcpServers"]["allmend-work"],
        json!({"command": CLI, "args": args(&vault, "gemini", false)})
    );
    assert!(
        !vault.root.join(".gemini").exists(),
        "nothing written into the vault"
    );
    let listed = home.cli(&gemini, &["mcp", "list"], home.dir.path());
    assert!(listed.contains("allmend-work"), "{listed}");
    assert_eq!(
        engine::disconnect(&home.env, &mut records, &record.id).unwrap(),
        Disconnected::Removed
    );
    let settings = home.json(".gemini/settings.json");
    assert_eq!(settings["mcpServers"], json!({}));
}

#[test]
fn r_3_6_75_openclaw_through_openclaw_mcp_set() {
    let Some(_openclaw) = installed("openclaw") else {
        return;
    };
    let home = Home::new();
    let vault = home.vault("Work");
    let request = Request {
        target: "openclaw".into(),
        vault: vault.id.clone(),
        agent: "openclaw".into(),
        read_only: false,
    };
    let (_, record, mut records) = connect(&home, &request, &vault);
    let text = std::fs::read_to_string(home.dir.path().join(".openclaw/openclaw.json")).unwrap();
    assert!(
        text.contains("allmend-work") && text.contains("agent:openclaw"),
        "{text}"
    );
    assert_eq!(
        engine::disconnect(&home.env, &mut records, &record.id).unwrap(),
        Disconnected::Removed
    );
}

#[test]
fn r_3_6_75_copilot_and_codex_need_no_cli_connect_edits_their_files() {
    // These rows edit their file (decision 2026-11-29-connect-edits-a-config-file-…), so they
    // connect where their CLI isn't installed; with it installed, the CLI lists the entry.
    let home = Home::new();
    let vault = home.vault("Work");
    for (target, program, list) in [
        ("copilot", "copilot", &["mcp", "list"][..]),
        ("codex", "codex", &["mcp", "list"][..]),
    ] {
        if Os::current() == Os::Windows && target == "codex" {
            continue;
        }
        let request = Request {
            target: target.into(),
            vault: vault.id.clone(),
            agent: target.into(),
            read_only: false,
        };
        let (_, record, mut records) = connect(&home, &request, &vault);
        if let Some(cli) = which(program) {
            let listed = home.cli(&cli, list, home.dir.path());
            assert!(listed.contains("allmend-work"), "{target}: {listed}");
        } else {
            eprintln!(
                "skipped listing through `{program}`: not installed in this test environment"
            );
        }
        assert_eq!(
            engine::disconnect(&home.env, &mut records, &record.id).unwrap(),
            Disconnected::Removed
        );
    }
}

fn which(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(program))
        .find(|p| p.is_file())
}

#[test]
fn r_3_6_75_an_absent_cli_is_copy_setup() {
    let home = tempfile::tempdir().unwrap();
    let env = Env::isolated(Os::current(), home.path(), &[("PATH", OsStr::new(""))]);
    let vault_dir = home.path().join("v");
    std::fs::create_dir_all(&vault_dir).unwrap();
    let vault = VaultRef {
        id: "v".into(),
        root: vault_dir,
        name: "v".into(),
    };
    let cx = Context {
        env: &env,
        cli: Some(Path::new(CLI)),
        records: &Records::default(),
    };
    for target in ["claude-code", "gemini", "openclaw"] {
        let plan = engine::plan(
            &cx,
            &Request {
                target: target.into(),
                vault: "v".into(),
                agent: "x".into(),
                read_only: false,
            },
            &vault,
        )
        .unwrap();
        assert_eq!(
            (plan.change, plan.copy_reason),
            (None, Some("unconfirmed")),
            "{target}"
        );
    }
}
