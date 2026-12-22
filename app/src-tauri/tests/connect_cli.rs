// SPDX-License-Identifier: AGPL-3.0-or-later
//! Connect against the agent apps' real CLIs in a temporary home (R-3.6.75 to R-3.6.77;
//! docs/proposals/agents-in-the-app.md §5 "Real services, not mocks"): Connect runs the row's own
//! command, the CLI writes its own config file, the test reads that file back with a JSON parser
//! and asks the CLI itself, and Disconnect removes the entry again. A CLI that isn't installed
//! here is skipped, saying so; nothing stands in for it (E5). CI installs Claude Code and Copilot
//! CLI, pinned, and sets `CONNECT_CLIS=required`, so there a missing one fails its test instead
//! (R-3.6.75; review question Q19, decision 2026-12-21-the-owner-answers-the-21-open-review-questions).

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

/// The agent CLIs CI installs, each with its npm package: .github/workflows/check.yml installs
/// exactly these at exact versions, and deny.toml notes each as a CI-only tool with its licence.
const CI_CLIS: [(&str, &str); 2] = [
    ("claude", "@anthropic-ai/claude-code"),
    ("copilot", "@github/copilot"),
];

/// What a test does when its CLI isn't on `PATH`.
#[derive(Debug, PartialEq, Eq)]
enum Missing {
    /// Skipped, saying so: a developer's machine need not have every agent app.
    Skip,
    /// Failed: `CONNECT_CLIS=required` (CI) and the CLI is one CI installs.
    Fail,
}

/// `CONNECT_CLIS` unset or empty skips every missing CLI; `required` fails for the ones CI
/// installs; anything else is a mistake in the setup and fails, so a typo never turns the
/// requirement off.
fn when_missing(program: &str, setting: Option<&OsStr>) -> Missing {
    match setting.and_then(OsStr::to_str) {
        Some("required") if CI_CLIS.iter().any(|(p, _)| *p == program) => Missing::Fail,
        None | Some("" | "required") => Missing::Skip,
        Some(other) => panic!("CONNECT_CLIS={other:?}: only `required` or nothing is understood"),
    }
}

/// The agent app's CLI on this machine's `PATH`; or `None` with the reason printed, unless this
/// environment requires it (`when_missing`), when the test fails instead.
fn installed(program: &str) -> Option<PathBuf> {
    let found = which(program);
    if found.is_none() {
        match when_missing(program, std::env::var_os("CONNECT_CLIS").as_deref()) {
            Missing::Skip => {
                eprintln!("skipped: `{program}` is not installed in this test environment");
            }
            Missing::Fail => panic!(
                "`{program}` is not installed, and CONNECT_CLIS=required says this environment has it"
            ),
        }
    }
    found
}

fn which(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(program))
        .find(|p| p.is_file())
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
        if let Some(cli) = installed(program) {
            let listed = home.cli(&cli, list, home.dir.path());
            assert!(listed.contains("allmend-work"), "{target}: {listed}");
        }
        assert_eq!(
            engine::disconnect(&home.env, &mut records, &record.id).unwrap(),
            Disconnected::Removed
        );
    }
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

#[test]
fn q19_connect_clis_required_fails_for_a_missing_cli_ci_installs() {
    // Without the setting a missing CLI skips, as on a developer's machine.
    assert_eq!(when_missing("claude", None), Missing::Skip);
    assert_eq!(when_missing("copilot", Some(OsStr::new(""))), Missing::Skip);
    // CI's setting: the CLIs CI installs fail instead of skipping; the others still skip.
    let required = Some(OsStr::new("required"));
    assert_eq!(when_missing("claude", required), Missing::Fail);
    assert_eq!(when_missing("copilot", required), Missing::Fail);
    for program in ["gemini", "openclaw", "codex"] {
        assert_eq!(when_missing(program, required), Missing::Skip, "{program}");
    }
}

#[test]
#[should_panic(expected = "only `required` or nothing is understood")]
fn q19_an_unknown_connect_clis_value_fails_rather_than_skips() {
    let _ = when_missing("claude", Some(OsStr::new("require")));
}

/// A file of the repository, relative to its root.
fn repo_file(rel: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// `<package>@<version>` split at the version's `@` (a scoped name starts with one).
fn package_at(spec: &str) -> Option<(&str, &str)> {
    let at = spec.rfind('@').filter(|&at| at > 0)?;
    Some((&spec[..at], &spec[at + 1..]))
}

fn exact_version(version: &str) -> bool {
    let parts: Vec<&str> = version.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

/// The packages of an `npm install --global` line's arguments, each split at its version. Its
/// options must be the ones the pinned install uses: Claude Code's postinstall the only script
/// allowed, and an install script of any other package failing the install
/// (decision 2026-12-22-the-agent-clis-are-installed-pinned-in-ci-only). Every other word is a
/// package and must carry a version.
fn install_packages(args: &str) -> Vec<(&str, &str)> {
    let mut words = args.split_whitespace();
    let mut options = Vec::new();
    let mut packages = Vec::new();
    while let Some(word) = words.next() {
        if !word.starts_with('-') {
            packages.push(package_at(word).unwrap_or_else(|| panic!("{word}: no version")));
            continue;
        }
        let name = word.split_once('=').map_or(word, |(name, _)| name);
        match name {
            // The one option that takes its value as the next word.
            "--prefix" if !word.contains('=') => {
                words.next().expect("--prefix without a folder");
            }
            "--prefix"
            | "--before"
            | "--allow-scripts"
            | "--strict-allow-scripts"
            | "--no-audit"
            | "--no-fund" => {}
            _ => panic!("{word}: an option the pinned install doesn't use"),
        }
        options.push(word);
    }
    // Claude Code's postinstall the only script allowed: one `--allow-scripts`, naming it alone
    // (checked first, so a value naming more packages fails as what it is).
    let allowed: Vec<&&str> = options
        .iter()
        .filter(|o| o.split_once('=').map_or(**o, |(name, _)| name) == "--allow-scripts")
        .collect();
    assert_eq!(
        allowed,
        [&"--allow-scripts=@anthropic-ai/claude-code"],
        "scripts allowed beyond Claude Code's postinstall: {args}"
    );
    for required in [
        "--allow-scripts=@anthropic-ai/claude-code",
        "--strict-allow-scripts",
    ] {
        assert!(options.contains(&required), "no {required}: {args}");
    }
    assert!(
        options.iter().any(|o| o.starts_with("--before=")),
        "no --before=: {args}"
    );
    packages
}

#[test]
fn install_packages_takes_every_non_option_word_as_a_package() {
    let pinned = "--prefix \"$DIR\" --before=2026-12-19T00:00:00Z \
        --allow-scripts=@anthropic-ai/claude-code --strict-allow-scripts --no-audit --no-fund";
    assert_eq!(
        install_packages(&format!("{pinned} @a/b@1.2.3 c@4.5.6")),
        [("@a/b", "1.2.3"), ("c", "4.5.6")]
    );
}

#[test]
#[should_panic(expected = "typescript: no version")]
fn install_packages_fails_on_an_unscoped_package_without_a_version() {
    install_packages(
        "--before=x --allow-scripts=@anthropic-ai/claude-code --strict-allow-scripts @a/b@1.2.3 typescript",
    );
}

#[test]
#[should_panic(expected = "no --strict-allow-scripts")]
fn install_packages_fails_without_strict_allow_scripts() {
    install_packages("--before=x --allow-scripts=@anthropic-ai/claude-code @a/b@1.2.3");
}

#[test]
#[should_panic(expected = "an option the pinned install doesn't use")]
fn install_packages_fails_on_an_unknown_option() {
    install_packages(
        "--before=x --allow-scripts=@anthropic-ai/claude-code --strict-allow-scripts --dangerously-allow-all-scripts @a/b@1.2.3",
    );
}

#[test]
#[should_panic(expected = "scripts allowed beyond Claude Code's postinstall")]
fn install_packages_fails_on_a_second_allow_scripts_option() {
    install_packages(
        "--before=x --allow-scripts=@anthropic-ai/claude-code --allow-scripts=some-pkg --strict-allow-scripts @a/b@1.2.3",
    );
}

#[test]
#[should_panic(expected = "scripts allowed beyond Claude Code's postinstall")]
fn install_packages_fails_on_a_second_package_in_the_allow_scripts_value() {
    install_packages(
        "--before=x --allow-scripts=@anthropic-ai/claude-code,some-pkg --strict-allow-scripts @a/b@1.2.3",
    );
}

#[test]
fn q19_ci_installs_the_agent_clis_pinned_in_the_workflow_only_with_their_licence_noted() {
    // The workflow: one install, of exactly CI_CLIS, each at an exact version, with every
    // dependency's range resolved as of a fixed date, and the tests told to require them.
    let workflow = repo_file(".github/workflows/check.yml");
    // Every command line that runs a JavaScript package manager: only the one install, so a
    // second one written another way (`npm i -g`, `npx`) can't get past this check.
    let installs: Vec<&str> = workflow
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter(|l| {
            l.split(|c: char| c.is_whitespace() || "();&|`$\"'".contains(c))
                .any(|w| matches!(w, "npm" | "npx" | "pnpm" | "pnpx" | "yarn" | "bunx" | "bun"))
        })
        .collect();
    assert_eq!(installs.len(), 1, "{installs:?}");
    let (_, args) = installs[0]
        .split_once("npm install --global ")
        .unwrap_or_else(|| panic!("not `npm install --global`: {}", installs[0]));
    let installed = install_packages(args);
    let mut packages: Vec<&str> = installed.iter().map(|(p, _)| *p).collect();
    packages.sort_unstable();
    let mut wanted: Vec<&str> = CI_CLIS.iter().map(|(_, p)| *p).collect();
    wanted.sort_unstable();
    assert_eq!(packages, wanted);
    assert!(workflow.contains("CONNECT_CLIS: required"), "{workflow}");
    // deny.toml notes each as a CI-only tool at the same version, with its licence.
    let deny = repo_file("deny.toml");
    for (package, version) in &installed {
        assert!(
            exact_version(version),
            "{package}@{version} is not an exact version"
        );
        let noted = format!("# ci-only: {package}@{version} ");
        assert!(
            deny.lines()
                .any(|l| l.starts_with(&noted) && l.len() > noted.len()),
            "deny.toml has no `{noted}<licence>` line"
        );
        // Checked after install: the version that answers is the pinned one.
        assert!(
            workflow.contains(&format!("--version | grep -F '{version}")),
            "{package}: no version check"
        );
    }
    assert_eq!(
        deny.lines()
            .filter(|l| l.starts_with("# ci-only: "))
            .count(),
        installed.len(),
        "a ci-only line for a CLI the workflow doesn't install"
    );
    // Never in a package.json or a lockfile: nothing proprietary reaches the npm side.
    for file in [
        "app/package.json",
        "app/package-lock.json",
        "crates/vault-wasm/js/package.json",
        "crates/vault-wasm/js/package-lock.json",
    ] {
        let text = repo_file(file);
        for (_, package) in CI_CLIS {
            assert!(!text.contains(package), "{file} names {package}");
        }
    }
}
