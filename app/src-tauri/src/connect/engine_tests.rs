#![allow(clippy::unwrap_used, clippy::too_many_lines)] // tests: a panic is the failure report
// SPDX-License-Identifier: AGPL-3.0-or-later

use std::ffi::OsStr;

use serde_json::json;

use super::*;
use crate::connect::targets::{self, Hint};

const CLI: &str = "/opt/allmend/bin/allmend";

/// Writes an executable script without this process ever holding it open for writing. A test
/// thread that forks meanwhile would inherit that handle until its child execs, and running the
/// script in that window fails with ETXTBSY, "Text file busy" (seen under a parallel build,
/// 2026-11-30): a shell child writes it instead.
#[cfg(unix)]
fn write_script(file: &Path, text: &str) {
    use std::io::Write as _;
    let mut child = std::process::Command::new("/bin/sh")
        .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
        .arg(file)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
    assert!(
        child.wait().unwrap().success(),
        "writing {}",
        file.display()
    );
}

struct Home {
    dir: tempfile::TempDir,
    bin: PathBuf,
}

impl Home {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("test-bin");
        std::fs::create_dir_all(&bin).unwrap();
        Self { dir, bin }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn env(&self, os: Os, vars: &[(&str, &OsStr)]) -> Env {
        let mut all: Vec<(&str, &OsStr)> = vec![("PATH", self.bin.as_os_str())];
        all.extend_from_slice(vars);
        Env::isolated(os, self.path(), &all)
    }

    fn linux(&self) -> Env {
        self.env(Os::Linux, &[])
    }

    /// A program on the test `PATH` that runs `script` (sh).
    #[cfg(unix)]
    fn program(&self, name: &str, script: &str) {
        write_script(&self.bin.join(name), &format!("#!/bin/sh\n{script}\n"));
    }

    fn vault(&self, name: &str) -> VaultRef {
        let root = self.path().join("vaults").join(name);
        std::fs::create_dir_all(&root).unwrap();
        VaultRef {
            id: format!("id-{name}"),
            root,
            name: name.to_owned(),
        }
    }
}

fn request(target: &str, vault: &VaultRef, agent: &str) -> Request {
    Request {
        target: target.to_owned(),
        vault: vault.id.clone(),
        agent: agent.to_owned(),
        read_only: false,
    }
}

fn cx<'a>(env: &'a Env, records: &'a Records) -> Context<'a> {
    Context {
        env,
        cli: Some(Path::new(CLI)),
        records,
    }
}

/// Plans and connects in one go, as the dialog does after the review.
fn connect_now(env: &Env, records: &mut Records, req: &Request, vault: &VaultRef) -> Outcome {
    let snapshot = records.clone();
    let plan = plan(&cx(env, &snapshot), req, vault).unwrap();
    assert!(plan.change.is_some(), "{plan:?}");
    connect(
        &cx(env, &snapshot),
        records,
        req,
        vault,
        &plan.token,
        Timestamp::UNIX_EPOCH,
    )
    .unwrap()
}

fn connected(outcome: Outcome) -> Record {
    match outcome {
        Outcome::Connected { record } => *record,
        other => panic!("not connected: {other:?}"),
    }
}

/// Connects Cursor for `a`, then for `b`.
fn connect_both(env: &Env, records: &mut Records, a: &VaultRef, b: &VaultRef) -> (Record, Record) {
    let first = connected(connect_now(
        env,
        records,
        &request("cursor", a, "cursor"),
        a,
    ));
    let second = connected(connect_now(
        env,
        records,
        &request("cursor", b, "cursor"),
        b,
    ));
    (first, second)
}

/// Cursor's file in `home`, holding `text`.
fn cursor_file(home: &Home, text: &str) -> PathBuf {
    let file = home.path().join(".cursor/mcp.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, text).unwrap();
    file
}

fn args_for(vault: &VaultRef, agent: &str) -> Value {
    json!([
        "mcp",
        "--vault",
        vault.root.display().to_string(),
        "--as",
        format!("agent:{agent}")
    ])
}

#[test]
fn the_home_folder_is_the_journeys_own_when_it_sets_one() {
    let mine = std::env::temp_dir().join("journey-home");
    assert_eq!(home_dir(Some(mine.clone().into_os_string())), Some(mine));
    // Relative or empty: the user's own, as without it.
    assert_eq!(home_dir(Some("relative".into())), dirs::home_dir());
    assert_eq!(home_dir(Some(OsString::new())), dirs::home_dir());
    assert_eq!(home_dir(None), dirs::home_dir());
}

#[test]
fn r_3_6_75_every_row_is_complete() {
    let mut ids: Vec<&str> = TARGETS.iter().map(|t| t.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), TARGETS.len(), "ids are unique");
    for t in TARGETS {
        assert_eq!(
            check_agent(t.default_agent).unwrap(),
            t.default_agent,
            "{}",
            t.id
        );
        assert!(
            !t.programs.is_empty() || !t.found_at.is_empty(),
            "{} is detectable",
            t.id
        );
        match &t.way {
            Way::Command(c) => {
                assert!(c.add.contains(&Arg::Server), "{}", t.id);
                assert!(
                    c.add.contains(&Arg::Line) || c.add.contains(&Arg::LineJson),
                    "{}",
                    t.id
                );
                assert!(c.remove.contains(&Arg::Server), "{}", t.id);
            }
            Way::File(f) => {
                let fields: Vec<&Field> = f.entry.iter().map(|(_, v)| v).collect();
                assert!(
                    fields.contains(&&Field::Command) && fields.contains(&&Field::Args),
                    "{}",
                    t.id
                );
                // A path on every OS, but where §2 left it unconfirmed (Codex CLI on Windows).
                for os in [Os::Linux, Os::Macos, Os::Windows] {
                    let has = f.places.iter().any(|p| p.os.contains(&os));
                    assert_eq!(
                        has,
                        !(t.id == "codex" && os == Os::Windows),
                        "{} on {os:?}",
                        t.id
                    );
                }
            }
        }
    }
    // The rows that run in the user's own sandbox (§3.4.5, decision 2026-11-29-agents-in-the-app-…).
    let sandboxed: Vec<&str> = TARGETS
        .iter()
        .filter(|t| t.sandbox.is_some())
        .map(|t| t.id)
        .collect();
    assert_eq!(
        sandboxed,
        ["claude-code", "copilot", "codex", "gemini", "hermes"]
    );
    let hints: Vec<(&str, Hint)> = TARGETS.iter().map(|t| (t.id, t.hint)).collect();
    assert!(hints.contains(&("claude-desktop", Hint::Restart)));
    assert!(hints.contains(&("hermes", Hint::Reload)));
    assert!(hints.contains(&("copilot", Hint::Trust)));
}

#[test]
fn r_3_6_75_the_files_per_os_and_the_variables_that_move_them() {
    let home = Home::new();
    let h = home.path();
    let row = |id: &str| match targets::target(id).unwrap().way {
        Way::File(f) => f,
        Way::Command(_) => panic!("{id} is a command row"),
    };
    let linux = home.linux();
    assert_eq!(
        file_path(&linux, &row("cursor")),
        Some(h.join(".cursor/mcp.json"))
    );
    assert_eq!(
        file_path(&linux, &row("claude-desktop")),
        Some(h.join(".config/Claude/claude_desktop_config.json"))
    );
    assert_eq!(
        file_path(&linux, &row("copilot")),
        Some(h.join(".copilot/mcp-config.json"))
    );
    assert_eq!(
        file_path(&linux, &row("codex")),
        Some(h.join(".codex/config.toml"))
    );
    assert_eq!(
        file_path(&linux, &row("hermes")),
        Some(h.join(".hermes/config.yaml"))
    );
    assert_eq!(
        file_path(&linux, &row("goose")),
        Some(h.join(".config/goose/config.yaml"))
    );
    let xdg = h.join("xdg");
    let moved = home.env(
        Os::Linux,
        &[
            ("XDG_CONFIG_HOME", xdg.as_os_str()),
            ("COPILOT_HOME", h.join("cp").as_os_str()),
            ("CODEX_HOME", h.join("cx").as_os_str()),
            ("HERMES_HOME", h.join("hm").as_os_str()),
        ],
    );
    assert_eq!(
        file_path(&moved, &row("claude-desktop")),
        Some(xdg.join("Claude/claude_desktop_config.json"))
    );
    assert_eq!(
        file_path(&moved, &row("goose")),
        Some(xdg.join("goose/config.yaml"))
    );
    assert_eq!(
        file_path(&moved, &row("copilot")),
        Some(h.join("cp/mcp-config.json"))
    );
    assert_eq!(
        file_path(&moved, &row("codex")),
        Some(h.join("cx/config.toml"))
    );
    assert_eq!(
        file_path(&moved, &row("hermes")),
        Some(h.join("hm/config.yaml"))
    );
    let mac = home.env(Os::Macos, &[]);
    assert_eq!(
        file_path(&mac, &row("claude-desktop")),
        Some(h.join("Library/Application Support/Claude/claude_desktop_config.json"))
    );
    assert_eq!(
        file_path(&mac, &row("goose")),
        Some(h.join(".config/goose/config.yaml"))
    );
    let appdata = h.join("Roaming");
    let local = h.join("Local");
    let windows = home.env(
        Os::Windows,
        &[
            ("APPDATA", appdata.as_os_str()),
            ("LOCALAPPDATA", local.as_os_str()),
        ],
    );
    assert_eq!(
        file_path(&windows, &row("claude-desktop")),
        Some(appdata.join("Claude/claude_desktop_config.json"))
    );
    assert_eq!(
        file_path(&windows, &row("goose")),
        Some(appdata.join("Block/goose/config/config.yaml"))
    );
    assert_eq!(
        file_path(&windows, &row("hermes")),
        Some(local.join("hermes/config.yaml"))
    );
    assert_eq!(
        file_path(&windows, &row("codex")),
        None,
        "Copy setup on Windows"
    );
    let rows = overview(&windows);
    let codex = rows.iter().find(|r| r.id == "codex").unwrap();
    assert_eq!(
        (codex.connect, codex.config_path.as_deref()),
        ("copy", None)
    );
}

#[cfg(unix)]
#[test]
fn r_3_6_75_detection_finds_programs_and_folders_and_lists_them_first() {
    let home = Home::new();
    let env = home.linux();
    let none = overview(&env);
    assert!(none.iter().all(|r| !r.detected));
    assert_eq!(
        none.iter().map(|r| r.id).collect::<Vec<_>>(),
        TARGETS.iter().map(|t| t.id).collect::<Vec<_>>()
    );
    std::fs::create_dir_all(home.path().join(".cursor")).unwrap();
    home.program("codex", "exit 0");
    // A file named like a program but not executable isn't one.
    std::fs::write(home.bin.join("gemini"), "").unwrap();
    let rows = overview(&env);
    let detected: Vec<&str> = rows.iter().filter(|r| r.detected).map(|r| r.id).collect();
    assert_eq!(detected, ["codex", "cursor"]);
    assert_eq!(rows[0].id, "codex");
    assert_eq!(rows[1].id, "cursor");
    // An app started from the desktop may lack the shell's `PATH`: `~/.local/bin` counts too.
    let local_bin = home.path().join(".local/bin");
    std::fs::create_dir_all(&local_bin).unwrap();
    std::fs::rename(home.bin.join("codex"), local_bin.join("codex")).unwrap();
    assert!(!overview(&env).iter().any(|r| r.id == "codex" && r.detected));
    let wide = home.linux().with_extra_dirs();
    assert_eq!(wide.find_program("codex"), Some(local_bin.join("codex")));
    // VS Code alone detects the Copilot row: they share its file.
    home.program("code", "exit 0");
    assert!(
        overview(&env)
            .iter()
            .any(|r| r.id == "copilot" && r.detected)
    );
    let cursor = rows.iter().find(|r| r.id == "cursor").unwrap();
    assert_eq!(cursor.connect, "file");
    assert_eq!(
        cursor.config_path,
        Some(home.path().join(".cursor/mcp.json").display().to_string())
    );
    assert_eq!(
        rows.iter().find(|r| r.id == "claude-code").unwrap().connect,
        "command"
    );
}

#[test]
fn r_3_6_75_agent_names_and_server_names() {
    assert_eq!(check_agent(" claude ").unwrap(), "claude");
    let bad = check_agent("two words").unwrap_err();
    assert_eq!((bad.code, bad.field), ("invalid", Some("agent")));
    assert!(check_agent("").is_err());
    assert_eq!(server_base("Work Notes"), "allmend-work-notes");
    assert_eq!(server_base("  Ünïcode!! vault  "), "allmend-n-code-vault");
    assert_eq!(server_base("😀"), "allmend");
    assert_eq!(
        server_base(&"x".repeat(60)),
        format!("allmend-{}", "x".repeat(40))
    );
    assert_eq!(
        server_base(&format!("{}-y", "x".repeat(39))),
        format!("allmend-{}", "x".repeat(39))
    );
}

#[test]
fn r_3_6_76_plan_connect_and_disconnect_a_json_file_keeping_the_rest() {
    let home = Home::new();
    let env = home.linux();
    let vault = home.vault("Work");
    let file = home.path().join(".cursor/mcp.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let original = "{\n  \"mcpServers\": {\n    \"github\": { \"command\": \"npx\", \"args\": [\"-y\", \"gh\"] }\n  },\n  \"other\": true\n}\n";
    std::fs::write(&file, original).unwrap();
    let mut records = Records::default();
    let req = request("cursor", &vault, "cursor");
    let p = plan(&cx(&env, &records), &req, &vault).unwrap();
    assert_eq!(p.server_name, "allmend-work");
    assert_eq!(
        p.line,
        format!(
            "{CLI} mcp --vault {} --as agent:cursor",
            vault.root.display()
        )
    );
    let Some(Change::File {
        path,
        created,
        diff,
    }) = &p.change
    else {
        panic!("{p:?}")
    };
    assert_eq!(path, &file.display().to_string());
    assert!(!created);
    assert!(diff.contains("+    \"allmend-work\": {"), "{diff}");
    assert!(
        diff.contains(&format!("+      \"command\": \"{CLI}\",")),
        "{diff}"
    );
    // A line diff: a line that only gained its comma counts as removed and added again.
    for removed in diff
        .lines()
        .filter(|l| l.starts_with('-') && !l.starts_with("---"))
    {
        let added = format!("+{},", &removed[1..]);
        assert!(
            diff.lines().any(|l| l == added),
            "nothing else changed: {diff}"
        );
    }
    assert!(p.setup.contains("\"allmend-work\""));
    // Planning changes nothing.
    assert_eq!(std::fs::read_to_string(&file).unwrap(), original);
    let record = connected(connect_now(&env, &mut records, &req, &vault));
    let written: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(
        written["mcpServers"]["allmend-work"],
        json!({"type": "stdio", "command": CLI, "args": args_for(&vault, "cursor")})
    );
    assert_eq!(written["mcpServers"]["github"]["command"], "npx");
    assert_eq!(written["other"], true);
    assert_eq!(std::fs::read_to_string(backup_of(&file)).unwrap(), original);
    assert_eq!(record.how, "file");
    assert_eq!(records.connections, vec![record.clone()]);
    assert_eq!(state(&record), (State::Connected, true));
    // Disconnect removes only our key: the file is as it was.
    assert_eq!(
        disconnect(&env, &mut records, &record.id).unwrap(),
        Disconnected::Removed
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), original);
    assert_eq!(records.connections, Vec::new());
}

#[test]
fn r_3_6_76_every_file_row_round_trips_through_its_real_format() {
    for (id, rel, original, table) in [
        (
            "claude-desktop",
            ".config/Claude/claude_desktop_config.json",
            "{\"globalShortcut\": \"\"}",
            "mcpServers",
        ),
        (
            "copilot",
            ".copilot/mcp-config.json",
            "{\n  \"mcpServers\": {}\n}\n",
            "mcpServers",
        ),
        (
            "codex",
            ".codex/config.toml",
            "model = \"o5\"\n\n[mcp_servers.docs]\ncommand = \"docs\"\n",
            "mcp_servers",
        ),
        (
            "hermes",
            ".hermes/config.yaml",
            "model: m\nmcp_servers:\n  docs:\n    command: docs\n",
            "mcp_servers",
        ),
        (
            "goose",
            ".config/goose/config.yaml",
            "GOOSE_PROVIDER: x\nextensions:\n  developer:\n    enabled: true\n    type: builtin\n",
            "extensions",
        ),
    ] {
        let home = Home::new();
        let env = home.linux();
        let vault = home.vault("Notes");
        let file = home.path().join(rel);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, original).unwrap();
        let mut records = Records::default();
        let mut req = request(id, &vault, "helper");
        req.read_only = true;
        let record = connected(connect_now(&env, &mut records, &req, &vault));
        let text = std::fs::read_to_string(&file).unwrap();
        // Read back with each format's own parser, not ours.
        let data: Value = match id {
            "codex" => {
                let doc: toml::Table = toml::from_str(&text).unwrap();
                serde_json::to_value(doc).unwrap()
            }
            "hermes" | "goose" => {
                let docs = yaml_rust2::YamlLoader::load_from_str(&text).unwrap();
                let entry = &docs[0][table]["allmend-notes"];
                let args: Vec<&str> = entry["args"]
                    .as_vec()
                    .unwrap()
                    .iter()
                    .map(|a| a.as_str().unwrap())
                    .collect();
                let command = entry["command"]
                    .as_str()
                    .or_else(|| entry["cmd"].as_str())
                    .unwrap();
                json!({table: {"allmend-notes": {"command": command, "args": args}}})
            }
            _ => serde_json::from_str(&text).unwrap(),
        };
        let entry = &data[table]["allmend-notes"];
        let mut args = args_for(&vault, "helper");
        args.as_array_mut().unwrap().push(json!("--read-only"));
        assert_eq!(entry["args"], args, "{id}: {text}");
        assert_eq!(entry["command"], CLI, "{id}");
        assert_eq!(state(&record), (State::Connected, true), "{id}");
        assert_eq!(
            disconnect(&env, &mut records, &record.id).unwrap(),
            Disconnected::Removed,
            "{id}"
        );
        // Only our key is removed: a table Connect had to add stays, empty (Undo restores
        // the file byte for byte).
        let after = if id == "claude-desktop" {
            "{\"globalShortcut\": \"\", \"mcpServers\": {}}"
        } else {
            original
        };
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            after,
            "{id}: only ours removed"
        );
    }
}

#[test]
fn r_3_6_77_undo_restores_the_backup_or_removes_the_created_file() {
    let home = Home::new();
    let env = home.linux();
    let vault = home.vault("V");
    let mut records = Records::default();
    // No file yet: Connect creates it (its folder too), Undo removes it.
    let file = home.path().join(".cursor/mcp.json");
    let req = request("cursor", &vault, "cursor");
    let p = plan(&cx(&env, &records), &req, &vault).unwrap();
    assert!(matches!(p.change, Some(Change::File { created: true, .. })));
    let record = connected(connect_now(&env, &mut records, &req, &vault));
    assert!(record.created && record.backup.is_none());
    assert!(file.is_file());
    assert_eq!(undo(&mut records, &record.id).unwrap(), Undone::Restored);
    assert!(!file.exists());
    assert_eq!(records.connections, Vec::new());
    // An existing file: Undo brings back its bytes. (Undo removed the folder Connect made for
    // the created file too, so the app makes it again here.)
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "{ \"mcpServers\": { } }").unwrap();
    let record = connected(connect_now(&env, &mut records, &req, &vault));
    assert_eq!(undo(&mut records, &record.id).unwrap(), Undone::Restored);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "{ \"mcpServers\": { } }"
    );
    // Changed since: Undo does nothing, and says so.
    let record = connected(connect_now(&env, &mut records, &req, &vault));
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(
        &file,
        text.replace("\"mcpServers\"", "\"theme\": 1, \"mcpServers\""),
    )
    .unwrap();
    assert_eq!(state(&record), (State::Connected, false));
    assert_eq!(undo(&mut records, &record.id).unwrap(), Undone::Changed);
    assert_eq!(records.connections.len(), 1);
    assert!(undo(&mut records, "c-nope").is_err());
}

#[test]
fn r_3_6_77_undo_never_restores_a_backup_another_connect_or_disconnect_wrote() {
    // Regression: every Connect and Disconnect of a file writes the one `<file>.allmend-backup`.
    // Connect A, connect B, disconnect B left the file as A wrote it but the backup holding B's
    // entry, and Undo A brought B back without a record.
    let home = Home::new();
    let env = home.linux();
    let a = home.vault("A");
    let b = home.vault("B");
    let file = cursor_file(&home, "{ \"mcpServers\": { } }");
    let mut records = Records::default();
    let first = connected(connect_now(
        &env,
        &mut records,
        &request("cursor", &a, "cursor"),
        &a,
    ));
    let with_a = std::fs::read_to_string(&file).unwrap();
    let second = connected(connect_now(
        &env,
        &mut records,
        &request("cursor", &b, "cursor"),
        &b,
    ));
    assert_eq!(
        disconnect(&env, &mut records, &second.id).unwrap(),
        Disconnected::Removed
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), with_a);
    assert_eq!(
        state(&first),
        (State::Connected, false),
        "Undo isn't offered"
    );
    assert_eq!(undo(&mut records, &first.id).unwrap(), Undone::Changed);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        with_a,
        "B isn't back"
    );
    assert_eq!(
        records.connections,
        vec![first.clone()],
        "A is still recorded"
    );
    // Disconnect still removes A exactly.
    assert_eq!(
        disconnect(&env, &mut records, &first.id).unwrap(),
        Disconnected::Removed
    );
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(!text.contains("allmend-"), "{text}");
    // Undo of the newest Connect still applies: its backup is its own.
    let (first, second) = connect_both(&env, &mut records, &a, &b);
    assert_eq!(state(&second), (State::Connected, true));
    assert_eq!(undo(&mut records, &second.id).unwrap(), Undone::Restored);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), with_a);
    assert_eq!(
        state(&first),
        (State::Connected, false),
        "A's backup was replaced"
    );
    assert_eq!(records.connections, vec![first]);
}

#[test]
fn r_3_6_77_undo_of_connecting_again_brings_back_the_record_it_replaced() {
    // Regression: Undo of a second Connect of the same vault restored the first entry but
    // dropped every record of it.
    let home = Home::new();
    let env = home.linux();
    let vault = home.vault("V");
    let file = cursor_file(&home, "{}");
    let mut records = Records::default();
    let req = request("cursor", &vault, "cursor");
    let first = connected(connect_now(&env, &mut records, &req, &vault));
    let with_first = std::fs::read_to_string(&file).unwrap();
    let mut read_only = req.clone();
    read_only.read_only = true;
    let again = connected(connect_now(&env, &mut records, &read_only, &vault));
    assert_eq!(again.previous.as_deref(), Some(&first));
    assert_eq!(undo(&mut records, &again.id).unwrap(), Undone::Restored);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), with_first);
    assert_eq!(records.connections, vec![first.clone()]);
    assert_eq!(state(&first).0, State::Connected);
    // A record carries one step back only.
    let again = connected(connect_now(&env, &mut records, &read_only, &vault));
    let third = connected(connect_now(&env, &mut records, &req, &vault));
    assert_eq!(
        third.previous.as_deref(),
        Some(&Record {
            previous: None,
            ..again
        })
    );
}

#[test]
fn r_3_6_76_a_toml_file_connect_cannot_parse_stays_out_of_the_log() {
    // E9: toml_edit's message quotes the offending line, and Codex's config may hold secrets.
    let home = Home::new();
    let env = home.linux();
    let vault = home.vault("V");
    let file = home.path().join(".codex/config.toml");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "api_key = \"sk-live-MARKER\" oops\n").unwrap();
    let records = Records::default();
    let logs = crate::logged(|| {
        let p = plan(
            &cx(&env, &records),
            &request("codex", &vault, "codex"),
            &vault,
        )
        .unwrap();
        assert_eq!(p.copy_reason, Some("unreadable"));
    });
    test_support::assert_one_warning(&logs, "Connect can't edit the app's config file");
    assert!(
        !logs.contains("MARKER"),
        "no file content in the log: {logs}"
    );
}

#[test]
fn r_3_6_76_an_atomic_write_leaves_no_copy_behind_when_it_fails() {
    let home = Home::new();
    // The target is a folder, so the rename fails after the copy was written.
    let target = home.path().join("taken");
    std::fs::create_dir_all(target.join("inside")).unwrap();
    assert!(write_atomic(&target, b"secret").is_err());
    let left: Vec<_> = std::fs::read_dir(home.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".allmend-"))
        .collect();
    assert_eq!(left, Vec::<String>::new());
    // A stale copy from a crashed run doesn't stop the next write.
    let file = home.path().join("f.json");
    let stale = home
        .path()
        .join(format!(".f.json.allmend-{}.tmp", std::process::id()));
    std::fs::write(&stale, "old").unwrap();
    write_atomic(&file, b"new").unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "new");
    assert!(!stale.exists());
}

#[cfg(unix)]
#[test]
fn r_3_6_76_the_atomic_copy_is_private_before_anything_is_written() {
    use std::os::unix::fs::PermissionsExt as _;
    let home = Home::new();
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    let fresh = home.path().join("fresh.tmp");
    drop(create_private(&fresh, None).unwrap());
    assert_eq!(mode(&fresh), 0o600);
    let original = home.path().join("config.toml");
    std::fs::write(&original, "").unwrap();
    std::fs::set_permissions(&original, std::fs::Permissions::from_mode(0o640)).unwrap();
    let like = home.path().join("like.tmp");
    drop(create_private(&like, Some(&std::fs::metadata(&original).unwrap())).unwrap());
    assert_eq!(mode(&like), 0o640);
    assert!(
        create_private(&like, None).is_err(),
        "never an existing file"
    );
}

#[test]
fn r_3_6_77_a_key_changed_by_hand_is_left_alone_and_a_gone_one_drops_the_record() {
    let home = Home::new();
    let env = home.linux();
    let vault = home.vault("V");
    let mut records = Records::default();
    let file = home.path().join(".cursor/mcp.json");
    let req = request("cursor", &vault, "cursor");
    let record = connected(connect_now(&env, &mut records, &req, &vault));
    let edited = std::fs::read_to_string(&file)
        .unwrap()
        .replace("agent:cursor", "agent:mine");
    std::fs::write(&file, &edited).unwrap();
    assert_eq!(state(&record).0, State::Changed);
    assert_eq!(
        disconnect(&env, &mut records, &record.id).unwrap(),
        Disconnected::Changed
    );
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        edited,
        "left alone"
    );
    assert_eq!(records.connections.len(), 1, "the record is kept");
    forget(&mut records, &record.id).unwrap();
    assert_eq!(records.connections, Vec::new());
    assert!(forget(&mut records, &record.id).is_err());
    // Removed by hand: Disconnect only drops the record.
    let record = connected(connect_now(&env, &mut records, &req, &vault));
    std::fs::write(&file, "{\"mcpServers\": {}}").unwrap();
    assert_eq!(state(&record).0, State::Gone);
    assert_eq!(
        disconnect(&env, &mut records, &record.id).unwrap(),
        Disconnected::Gone
    );
    assert_eq!(records.connections, Vec::new());
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "{\"mcpServers\": {}}"
    );
}

/// A Cursor connection made in `home`, its record moved to a row this build doesn't know
/// (`vscode`, as a newer version or a hand edit would name it): the records, the file and the
/// record.
fn connected_under_an_unknown_row(home: &Home, env: &Env) -> (Records, PathBuf, Record) {
    let vault = home.vault("V");
    let mut records = Records::default();
    let mut record = connected(connect_now(
        env,
        &mut records,
        &request("cursor", &vault, "cursor"),
        &vault,
    ));
    record.target = "vscode".into();
    (records, home.path().join(".cursor/mcp.json"), record)
}

#[test]
fn r_3_6_77_a_row_this_build_doesnt_have_is_never_disconnected_and_only_forget_drops_it() {
    // Review question app-shell#4: a record of a row this build doesn't have (a newer version's,
    // or one written by hand) was answered `Gone` and dropped without looking at the other app.
    let home = Home::new();
    let env = home.linux();
    let (mut records, file, record) = connected_under_an_unknown_row(&home, &env);
    // Its file still holds our entry.
    let written = std::fs::read_to_string(&file).unwrap();
    records.connections = vec![record.clone()];
    assert_eq!(state(&record), (State::Unknown, false));
    assert_eq!(
        disconnect(&env, &mut records, &record.id).unwrap(),
        Disconnected::Unknown
    );
    assert_eq!(
        records.connections,
        vec![record.clone()],
        "the record is kept"
    );
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        written,
        "left alone"
    );
    forget(&mut records, &record.id).unwrap();
    assert_eq!(records.connections, Vec::new());
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        written,
        "Forget touches nothing"
    );
}

#[test]
fn r_3_6_77_a_row_this_build_doesnt_have_is_dropped_only_when_the_other_app_no_longer_has_it() {
    // Q21 (docs/proposals/review-answers-2026-12-21.md; decision
    // 2026-12-21-the-owner-answers-the-21-open-review-questions): "check, keep if unsure". The
    // other app's config is looked at first; the record goes only when it plainly no longer
    // holds the connection, and is kept (Unknown) whenever that can't be told.
    let home = Home::new();
    let env = home.linux();
    let (mut records, file, record) = connected_under_an_unknown_row(&home, &env);
    let kept = |records: &mut Records, record: &Record, why: &str| {
        records.connections = vec![record.clone()];
        assert_eq!(state(record), (State::Unknown, false), "{why}");
        assert_eq!(
            disconnect(&env, records, &record.id).unwrap(),
            Disconnected::Unknown,
            "{why}"
        );
        assert_eq!(records.connections, vec![record.clone()], "{why}: kept");
    };
    let dropped = |records: &mut Records, record: &Record, why: &str| {
        records.connections = vec![record.clone()];
        assert_eq!(state(record), (State::Gone, false), "{why}");
        assert_eq!(
            disconnect(&env, records, &record.id).unwrap(),
            Disconnected::Gone,
            "{why}"
        );
        assert_eq!(records.connections, Vec::new(), "{why}: dropped");
    };

    // Removed in the other app: the file no longer names our server anywhere.
    let other = "{\"mcpServers\": {\"theirs\": {\"command\": \"x\"}}}";
    std::fs::write(&file, other).unwrap();
    dropped(&mut records, &record, "removed by hand");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), other, "left alone");

    // The name still appears, even only inside another entry: unsure, kept.
    let longer = format!("{{\"mcpServers\": {{\"{}-2\": {{}}}}}}", record.server);
    std::fs::write(&file, &longer).unwrap();
    kept(&mut records, &record, "the name is still in the file");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        longer,
        "left alone"
    );

    // A name that could be written escaped is never judged absent.
    let mut odd = record.clone();
    odd.server = "allmend vault".into();
    std::fs::write(&file, other).unwrap();
    kept(&mut records, &odd, "a name with other characters");

    // A command connection can't be looked at without its command: kept.
    let mut command = record.clone();
    command.how = "command".into();
    command.file = None;
    kept(&mut records, &command, "a command row");

    // The file itself gone: the other app has no config holding it.
    std::fs::remove_file(&file).unwrap();
    dropped(&mut records, &record, "the file is gone");

    // A link whose end is missing (a dotfiles folder not there now): kept.
    #[cfg(unix)]
    {
        symlink(&home.path().join("dotfiles/mcp.json"), &file);
        kept(&mut records, &record, "a dangling link");
    }
}

#[test]
fn r_3_6_76_a_file_changed_after_the_plan_is_reviewed_again() {
    let home = Home::new();
    let env = home.linux();
    let vault = home.vault("V");
    let file = home.path().join(".cursor/mcp.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "{}").unwrap();
    let mut records = Records::default();
    let req = request("cursor", &vault, "cursor");
    let p = plan(&cx(&env, &records), &req, &vault).unwrap();
    std::fs::write(&file, "{\"a\": 1}").unwrap();
    let snapshot = records.clone();
    let out = connect(
        &cx(&env, &snapshot),
        &mut records,
        &req,
        &vault,
        &p.token,
        Timestamp::UNIX_EPOCH,
    )
    .unwrap();
    assert!(matches!(out, Outcome::ChangedSincePlan));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{\"a\": 1}");
    // So does another name or access than the plan's.
    let p = plan(&cx(&env, &records), &req, &vault).unwrap();
    let mut other = req.clone();
    other.read_only = true;
    let out = connect(
        &cx(&env, &snapshot),
        &mut records,
        &other,
        &vault,
        &p.token,
        Timestamp::UNIX_EPOCH,
    )
    .unwrap();
    assert!(matches!(out, Outcome::ChangedSincePlan));
    assert_eq!(records.connections, Vec::new());
}

#[test]
fn r_3_6_76_what_connect_cannot_edit_is_copy_setup_with_its_reason() {
    let home = Home::new();
    let env = home.linux();
    let vault = home.vault("V");
    let records = Records::default();
    let file = home.path().join(".cursor/mcp.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "{ // mine\n}").unwrap();
    let req = request("cursor", &vault, "cursor");
    let logs = crate::logged(|| {
        let p = plan(&cx(&env, &records), &req, &vault).unwrap();
        assert_eq!((p.change, p.copy_reason), (None, Some("unreadable")));
        assert!(
            p.setup.contains("\"allmend-v\""),
            "Copy setup still offered"
        );
    });
    test_support::assert_one_warning(&logs, "Connect can't edit the app's config file");
    assert!(
        !logs.contains(&home.path().display().to_string()),
        "no path in the log: {logs}"
    );
    // Without a CLI: Copy setup only.
    std::fs::write(&file, "{}").unwrap();
    let none = Context {
        env: &env,
        cli: None,
        records: &records,
    };
    let p = plan(&none, &req, &vault).unwrap();
    assert_eq!((p.change, p.copy_reason), (None, Some("noCli")));
    assert!(p.line.starts_with("allmend mcp"));
    // A command row whose program isn't here: Copy setup.
    let p = plan(
        &cx(&env, &records),
        &request("claude-code", &vault, "claude"),
        &vault,
    )
    .unwrap();
    assert_eq!((p.change, p.copy_reason), (None, Some("unconfirmed")));
    // Another agent: the generic block.
    let p = plan(
        &cx(&env, &records),
        &request("other", &vault, "mine"),
        &vault,
    )
    .unwrap();
    assert_eq!(p.change, None);
    let block: Value = serde_json::from_str(&p.setup).unwrap();
    assert_eq!(
        block["mcpServers"]["allmend-v"],
        json!({"command": CLI, "args": args_for(&vault, "mine")})
    );
    assert!(plan(&cx(&env, &records), &request("nope", &vault, "x"), &vault).is_err());
}

#[test]
fn r_3_6_75_a_second_vault_of_the_same_name_gets_its_own_server() {
    let home = Home::new();
    let env = home.linux();
    let mut records = Records::default();
    let a = home.vault("Notes");
    let mut b = home.vault("Notes2");
    b.name = "Notes".into();
    let (first, second) = connect_both(&env, &mut records, &a, &b);
    assert_eq!(
        (first.server.as_str(), second.server.as_str()),
        ("allmend-notes", "allmend-notes-2")
    );
    // Connecting a vault again replaces its own record and entry.
    let again = connected(connect_now(
        &env,
        &mut records,
        &request("cursor", &a, "helper"),
        &a,
    ));
    assert_eq!(again.server, "allmend-notes");
    assert_eq!(records.connections.len(), 2);
    let text = std::fs::read_to_string(home.path().join(".cursor/mcp.json")).unwrap();
    assert_eq!(text.matches("allmend-notes\"").count(), 1, "{text}");
    assert!(text.contains("agent:helper"));
}

#[cfg(unix)]
#[test]
fn r_3_6_76_a_command_row_runs_its_command_and_shows_its_failure() {
    // The command runner, with a stand-in program that records its arguments (the real CLIs
    // are tested in tests/connect_cli.rs where they are installed).
    let home = Home::new();
    let env = home.linux();
    let vault = home.vault("V");
    let log = home.path().join("calls.txt");
    home.program(
        "openclaw",
        &format!(
            "printf '%s|' \"$@\" >> '{}'; echo >> '{}'",
            log.display(),
            log.display()
        ),
    );
    let mut records = Records::default();
    let req = request("openclaw", &vault, "claw");
    let p = plan(&cx(&env, &records), &req, &vault).unwrap();
    let json_arg = format!(
        "{{\"command\":\"{CLI}\",\"args\":{}}}",
        args_for(&vault, "claw")
    );
    let Some(Change::Command { command, folder }) = &p.change else {
        panic!("{p:?}")
    };
    assert_eq!(
        command,
        &format!("openclaw mcp set allmend-v {}", quote(Os::Linux, &json_arg))
    );
    assert_eq!(folder, &None);
    let first = connected(connect_now(&env, &mut records, &req, &vault));
    assert_eq!(first.how, "command");
    assert_eq!(
        std::fs::read_to_string(&log).unwrap(),
        format!("mcp|set|allmend-v|{json_arg}|\n")
    );
    // Connecting again removes ours first, then adds.
    connected(connect_now(&env, &mut records, &req, &vault));
    assert_eq!(
        std::fs::read_to_string(&log).unwrap().lines().nth(1),
        Some("mcp|unset|allmend-v|")
    );
    assert_eq!(state(&records.connections[0]), (State::Connected, false));
    let id = records.connections[0].id.clone();
    assert_eq!(
        disconnect(&env, &mut records, &id).unwrap(),
        Disconnected::Removed
    );
    assert!(
        std::fs::read_to_string(&log)
            .unwrap()
            .ends_with("mcp|unset|allmend-v|\n")
    );
    // A failing command: its output, nothing recorded, a warning at most.
    home.program("openclaw", "echo 'Gateway not running' >&2; exit 3");
    let logs = crate::logged(|| {
        let out = connect_now(&env, &mut records, &req, &vault);
        let Outcome::Failed { output } = out else {
            panic!("{out:?}")
        };
        assert!(output.contains("Gateway not running"), "{output}");
    });
    test_support::assert_one_warning(&logs, "the agent app's command failed");
    assert_eq!(records.connections, Vec::new());
}

#[cfg(unix)]
#[test]
fn r_3_6_76_connecting_again_drops_the_record_when_ours_was_removed_and_the_add_failed() {
    // Regression: the remove ran, the add failed, and the old record still said Connected for
    // a server the other app no longer had.
    let home = Home::new();
    let env = home.linux();
    let vault = home.vault("V");
    home.program("openclaw", "exit 0");
    let mut records = Records::default();
    let req = request("openclaw", &vault, "claw");
    connected(connect_now(&env, &mut records, &req, &vault));
    assert_eq!(records.connections.len(), 1);
    // `unset` works, `set` fails.
    home.program(
        "openclaw",
        "if [ \"$2\" = unset ]; then exit 0; fi; echo 'no gateway' >&2; exit 3",
    );
    let fails = |records: &mut Records| {
        let logs = crate::logged(|| {
            assert!(matches!(
                connect_now(&env, records, &req, &vault),
                Outcome::Failed { .. }
            ));
        });
        test_support::assert_one_warning(&logs, "the agent app's command failed");
    };
    fails(&mut records);
    assert_eq!(records.connections, Vec::new());
    // When the remove failed too, ours may still be there: the record stays.
    home.program("openclaw", "exit 0");
    connected(connect_now(&env, &mut records, &req, &vault));
    home.program("openclaw", "exit 3");
    fails(&mut records);
    assert_eq!(records.connections.len(), 1);
}

#[cfg(unix)]
#[test]
fn r_3_6_76_a_command_is_stopped_after_its_time_and_runs_with_its_folder_on_path() {
    let home = Home::new();
    let env = home.linux();
    let sleep = ["/usr/bin/sleep", "/bin/sleep"]
        .into_iter()
        .find(|p| Path::new(p).exists())
        .unwrap();
    // Far longer than the limit: returning well before it ends proves the program was stopped,
    // with room for a loaded machine (a 5 s program and a 4 s bound failed under a parallel build).
    home.program("slow", &format!("exec {sleep} 30"));
    let started = Instant::now();
    let out = run(
        &env,
        &home.bin.join("slow"),
        &[],
        None,
        Duration::from_millis(300),
    );
    let out = out.unwrap_err();
    assert!(out.contains("stopped after"), "{out}");
    assert!(started.elapsed() < Duration::from_secs(15));
    // An npm-installed CLI starts through the `node` beside it.
    let other = home.path().join("npm-bin");
    std::fs::create_dir_all(&other).unwrap();
    write_script(&other.join("tool"), "#!/bin/sh\necho \"$PATH\"\n");
    let out = run(&env, &other.join("tool"), &[], None, COMMAND_TIMEOUT).unwrap();
    assert!(out.starts_with(&other.display().to_string()), "{out}");
}

#[test]
fn r_3_6_80_the_sandbox_setup_uses_the_sandboxs_paths() {
    let home = Home::new();
    let vault = home.vault("V");
    let cli = Some(Path::new(CLI));
    let s = sandbox(cli, &request("claude-code", &vault, "claude"), &vault).unwrap();
    assert_eq!(s.line, "allmend mcp --vault /vault --as agent:claude");
    assert_eq!(
        s.setup,
        "claude mcp add --scope user allmend -- allmend mcp --vault /vault --as agent:claude"
    );
    assert_eq!((s.setup_kind, s.mount), ("command", "/vault"));
    assert_eq!(s.vault_folder, vault.root.display().to_string());
    assert_eq!(s.cli.as_deref(), Some(CLI));
    assert_eq!(s.static_builds, STATIC_BUILDS);
    let mut req = request("hermes", &vault, "hermes");
    req.read_only = true;
    let s = sandbox(cli, &req, &vault).unwrap();
    assert_eq!(s.setup_kind, "yaml");
    assert_eq!(
        s.setup,
        "mcp_servers:\n  allmend:\n    command: \"allmend\"\n    args: [\"mcp\",\"--vault\",\"/vault\",\"--as\",\"agent:hermes\",\"--read-only\"]\n"
    );
    let s = sandbox(None, &request("gemini", &vault, "gemini"), &vault).unwrap();
    assert_eq!(
        s.setup,
        "gemini mcp add -s user allmend allmend mcp --vault /vault --as agent:gemini"
    );
    assert_eq!(s.cli, None);
    let s = sandbox(cli, &request("other", &vault, "x"), &vault).unwrap();
    assert_eq!(s.setup_kind, "json");
    assert!(sandbox(cli, &request("cursor", &vault, "bad name"), &vault).is_err());
}

#[test]
fn r_3_6_76_commands_are_shown_quoted_for_the_os() {
    assert_eq!(quote(Os::Linux, "/a/b"), "/a/b");
    assert_eq!(quote(Os::Linux, "/my vault/it's"), "'/my vault/it'\\''s'");
    assert_eq!(quote(Os::Linux, ""), "''");
    assert_eq!(quote(Os::Linux, "{\"a\":1}"), "'{\"a\":1}'");
    assert_eq!(quote(Os::Windows, "C:\\Users\\a"), "C:\\Users\\a");
    assert_eq!(quote(Os::Windows, "C:\\My Vault"), "\"C:\\My Vault\"");
}

/// The records `file` holds, when it reads as ready.
fn ready(file: &Path) -> Records {
    match Records::load(file) {
        Loaded::Ready(records) => records,
        other => panic!("not ready: {other:?}"),
    }
}

#[test]
fn r_3_6_77_the_records_survive_a_restart() {
    let home = Home::new();
    let file = home.path().join("config/connections.json");
    assert_eq!(ready(&file), Records::default(), "missing: no records");
    let env = home.linux();
    let vault = home.vault("V");
    let mut records = Records::default();
    connected(connect_now(
        &env,
        &mut records,
        &request("cursor", &vault, "cursor"),
        &vault,
    ));
    records.save(&file).unwrap();
    let back = ready(&file);
    assert_eq!(back.version, RECORDS_VERSION);
    assert_eq!(back.connections, records.connections);
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(
        !text.to_lowercase().contains("token"),
        "no secret in the record: {text}"
    );
}

#[test]
fn r_3_6_77_a_damaged_file_is_moved_aside_never_overwritten() {
    // Review question app-shell#8: a damaged file used to read as "no records", and the next
    // save replaced it, losing the only way back for the edits it recorded (R-3.6.77).
    let home = Home::new();
    let file = home.path().join("config/connections.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    for damaged in ["{ damaged", "[]", "{\"connections\": [{\"id\": 1}]}"] {
        std::fs::write(&file, damaged).unwrap();
        assert_eq!(Records::load(&file), Loaded::Damaged, "{damaged}");
    }
    std::fs::write(&file, "{ damaged").unwrap();
    let now: Timestamp = "2026-11-29T17:27:05Z".parse().unwrap();
    let kept = move_aside(&file, now).unwrap();
    assert_eq!(
        kept,
        home.path()
            .join("config/connections.json.damaged-20261129T172705Z")
    );
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), "{ damaged");
    assert!(!file.exists());
    // A second one in the same second never replaces the first.
    std::fs::write(&file, "{ again").unwrap();
    let second = move_aside(&file, now).unwrap();
    assert_eq!(
        second,
        home.path()
            .join("config/connections.json.damaged-20261129T172705Z-2")
    );
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), "{ damaged");
    assert_eq!(std::fs::read_to_string(&second).unwrap(), "{ again");
}

#[test]
fn r_3_6_77_a_file_that_cant_be_read_or_is_newer_is_locked() {
    let home = Home::new();
    let file = home.path().join("config/connections.json");
    // A folder where the file should be: reading fails for every user, root included.
    std::fs::create_dir_all(file.join("inside")).unwrap();
    assert!(matches!(
        Records::load(&file),
        Loaded::Locked {
            why: Locked::Unreadable,
            ..
        }
    ));
    std::fs::remove_dir_all(&file).unwrap();
    // A newer version's file: listed as far as this build reads it, never saved over.
    let newer = json!({ "version": RECORDS_VERSION + 1, "connections": [], "vaults": {} });
    std::fs::write(&file, newer.to_string()).unwrap();
    match Records::load(&file) {
        Loaded::Locked {
            why: Locked::NewerVersion,
            records,
            ..
        } => assert_eq!(records.version, RECORDS_VERSION + 1),
        other => panic!("{other:?}"),
    }
    // Newer and in a shape this build can't read at all: still locked, not damaged.
    let newer = json!({ "version": RECORDS_VERSION + 1, "connections": "elsewhere" });
    std::fs::write(&file, newer.to_string()).unwrap();
    assert!(matches!(
        Records::load(&file),
        Loaded::Locked {
            why: Locked::NewerVersion,
            ..
        }
    ));
}

#[test]
fn r_3_6_77_a_valid_file_round_trips_with_fields_this_build_doesnt_know() {
    let home = Home::new();
    let file = home.path().join("config/connections.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let record = json!({
        "id": "c-1", "target": "cursor", "vault": "/v", "vault_name": "V", "agent": "cursor",
        "read_only": false, "server": "allmend-v", "how": "file", "file": "/h/.cursor/mcp.json",
        "entry": { "command": "allmend" }, "link_target": null, "backup": null,
        "backup_hash": null, "created": true, "hash_after": "ab",
        "connected_at": "2026-11-29T10:00:00Z", "previous": null, "note": "by hand",
        "colour": [1, 2]
    });
    let mut again = record.clone();
    again["id"] = json!("c-2");
    again["previous"] = record.clone();
    let text = json!({
        "version": 1, "devices": { "laptop": true }, "connections": [record, again]
    });
    std::fs::write(&file, text.to_string()).unwrap();
    let records = ready(&file);
    assert_eq!(records.connections[0].other["note"], json!("by hand"));
    records.save(&file).unwrap();
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(saved, text, "nothing dropped, nothing added");
    assert_eq!(ready(&file), records);
}

proptest::proptest! {
    #[test]
    fn r_3_6_77_unknown_fields_survive_a_save(
        top in proptest::collection::btree_map("x_[a-z]{1,8}", "[ -~]{0,12}", 0..4),
        inner in proptest::collection::btree_map("y_[a-z]{1,8}", proptest::num::i64::ANY, 0..4),
    ) {
        let home = Home::new();
        let file = home.path().join("connections.json");
        let mut record = json!({
            "id": "c-1", "target": "cursor", "vault": "/v", "vault_name": "V", "agent": "a",
            "read_only": true, "server": "s", "how": "command", "file": null, "entry": null,
            "backup": null, "created": false, "hash_after": null,
            "connected_at": "2026-11-29T10:00:00Z"
        });
        for (k, v) in &inner {
            record[k] = json!(v);
        }
        let mut text = json!({ "version": 1, "connections": [record] });
        for (k, v) in &top {
            text[k] = json!(v);
        }
        std::fs::write(&file, text.to_string()).unwrap();
        ready(&file).save(&file).unwrap();
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        for (k, v) in &top {
            proptest::prop_assert_eq!(&saved[k], &json!(v));
        }
        for (k, v) in &inner {
            proptest::prop_assert_eq!(&saved["connections"][0][k], &json!(v));
        }
    }
}

#[cfg(unix)]
#[test]
fn r_3_6_76_the_file_and_its_backup_keep_the_files_permissions() {
    // Another app's config may hold its own secrets: neither the edit nor the backup opens it up.
    use std::os::unix::fs::PermissionsExt as _;
    let home = Home::new();
    let env = home.linux();
    let vault = home.vault("V");
    let file = home.path().join(".copilot/mcp-config.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(
        &file,
        "{\"mcpServers\": {\"gh\": {\"env\": {\"TOKEN\": \"s3cret\"}}}}",
    )
    .unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    let mut records = Records::default();
    let record = connected(connect_now(
        &env,
        &mut records,
        &request("copilot", &vault, "copilot"),
        &vault,
    ));
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&file), 0o600);
    assert_eq!(mode(&backup_of(&file)), 0o600);
    let text = serde_json::to_string(&records).unwrap();
    assert!(
        !text.contains("s3cret"),
        "the record holds only our entry: {text}"
    );
    assert_eq!(
        disconnect(&env, &mut records, &record.id).unwrap(),
        Disconnected::Removed
    );
    assert_eq!(mode(&file), 0o600);
    assert_eq!(mode(&backup_of(&file)), 0o600);
}

#[test]
fn r_3_6_78_the_replies_have_the_shapes_the_ui_decodes() {
    // app/src/platform/fixtures/agents.json is what app/src/platform/agents.ts is tested against;
    // the engine's replies carry the same fields.
    let fixture: Value =
        serde_json::from_str(include_str!("../../../src/platform/fixtures/agents.json")).unwrap();
    let keys = |v: &Value| -> Vec<String> {
        let mut k: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
        k.sort();
        k
    };
    let home = Home::new();
    let env = home.linux();
    let vault = home.vault("V");
    let records = Records::default();
    let plan = plan(
        &cx(&env, &records),
        &request("cursor", &vault, "cursor"),
        &vault,
    )
    .unwrap();
    let plan = serde_json::to_value(&plan).unwrap();
    assert_eq!(keys(&plan), keys(&fixture["planFile"]));
    assert_eq!(keys(&plan["change"]), keys(&fixture["planFile"]["change"]));
    let target = serde_json::to_value(&overview(&env)[0]).unwrap();
    assert_eq!(keys(&target), keys(&fixture["overview"]["targets"][0]));
    let s = serde_json::to_value(
        sandbox(
            Some(Path::new(CLI)),
            &request("claude-code", &vault, "claude"),
            &vault,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(keys(&s), keys(&fixture["sandbox"]));
    let failed = serde_json::to_value(Disconnected::Failed { output: "x".into() }).unwrap();
    assert_eq!(keys(&failed), keys(&fixture["disconnectFailed"]));
    assert_eq!(
        serde_json::to_value(Disconnected::Changed).unwrap(),
        json!({"outcome": "changed"})
    );
    assert_eq!(
        serde_json::to_value(Disconnected::Unknown).unwrap(),
        json!({"outcome": "unknown"})
    );
    assert_eq!(
        serde_json::to_value(Undone::Restored).unwrap(),
        json!({"outcome": "restored"})
    );
    let t = serde_json::to_value(super::super::terminal::state(&env, None, None)).unwrap();
    assert_eq!(keys(&t), keys(&fixture["terminalNoCli"]));
}

// Symbolic links (R-3.6.76, review question app-shell#6). Unix only: on Windows a symbolic link
// needs a privilege (or developer mode) a test can't count on.

/// `link` made a symbolic link to `to`, its folder too.
#[cfg(unix)]
fn symlink(to: &Path, link: &Path) {
    std::fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(to, link).unwrap();
}

#[cfg(unix)]
fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

#[cfg(unix)]
#[test]
fn r_3_6_76_a_symlinked_config_stays_a_link_through_connect_disconnect_and_undo() {
    // GNU stow, yadm, home-manager or a dotfiles repository: the config is a link into another
    // folder. Connect, Undo and Disconnect write the file at the link's end, its backup beside
    // it, and the link stays a link. JSON, TOML and YAML, with a relative link, an absolute one,
    // and a chain of two.
    for (id, rel, original, how) in [
        (
            "copilot",
            ".copilot/mcp-config.json",
            "{\n  \"mcpServers\": {}\n}\n",
            "relative",
        ),
        (
            "codex",
            ".codex/config.toml",
            "model = \"o5\"\n\n[mcp_servers.docs]\ncommand = \"docs\"\n",
            "absolute",
        ),
        (
            "hermes",
            ".hermes/config.yaml",
            "model: m\nmcp_servers:\n  docs:\n    command: docs\n",
            "chain",
        ),
    ] {
        let home = Home::new();
        let env = home.linux();
        let vault = home.vault("Notes");
        let link = home.path().join(rel);
        let name = link.file_name().unwrap().to_owned();
        let target = home.path().join("dotfiles").join(id).join(&name);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, original).unwrap();
        let pointed = match how {
            "relative" => {
                let to = Path::new("../dotfiles").join(id).join(&name);
                symlink(&to, &link);
                to
            }
            "absolute" => {
                symlink(&target, &link);
                target.clone()
            }
            _ => {
                let middle = home.path().join("stow").join(&name);
                symlink(&target, &middle);
                symlink(&middle, &link);
                middle
            }
        };
        let kept = |what: &str| {
            assert!(
                is_link(&link),
                "{id}: the link is still a link after {what}"
            );
            assert_eq!(std::fs::read_link(&link).unwrap(), pointed, "{id}: {what}");
        };
        let mut records = Records::default();
        let req = request(id, &vault, "helper");
        let record = connected(connect_now(&env, &mut records, &req, &vault));
        kept("Connect");
        let text = std::fs::read_to_string(&target).unwrap();
        assert!(
            text.contains("allmend-notes"),
            "{id}: the target holds the edit: {text}"
        );
        assert_eq!(
            record.file.as_deref(),
            Some(link.display().to_string().as_str())
        );
        // The real place (a temporary folder may be behind a link itself, as on macOS).
        let real = target.canonicalize().unwrap();
        assert_eq!(
            record.link_target.as_deref(),
            Some(real.display().to_string().as_str())
        );
        // The backup is beside the target, not the link.
        assert_eq!(
            record.backup.as_deref(),
            Some(backup_of(&real).display().to_string().as_str())
        );
        assert_eq!(
            std::fs::read_to_string(backup_of(&target)).unwrap(),
            original
        );
        assert!(!backup_of(&link).exists(), "{id}");
        assert_eq!(state(&record), (State::Connected, true), "{id}");
        // Undo restores the target, byte for byte.
        assert_eq!(
            undo(&mut records, &record.id).unwrap(),
            Undone::Restored,
            "{id}"
        );
        kept("Undo");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), original, "{id}");
        // Disconnect removes our key from the target.
        let record = connected(connect_now(&env, &mut records, &req, &vault));
        assert_eq!(
            disconnect(&env, &mut records, &record.id).unwrap(),
            Disconnected::Removed,
            "{id}"
        );
        kept("Disconnect");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), original, "{id}");
        assert_eq!(
            std::fs::read_to_string(backup_of(&target)).unwrap(),
            text,
            "{id}"
        );
        assert!(!backup_of(&link).exists(), "{id}");
    }
}

#[cfg(unix)]
#[test]
fn r_3_6_77_undo_through_a_link_that_leads_elsewhere_now_does_nothing() {
    let home = Home::new();
    let env = home.linux();
    let vault = home.vault("V");
    let link = home.path().join(".cursor/mcp.json");
    let target = home.path().join("dotfiles/mcp.json");
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::write(&target, "{}").unwrap();
    symlink(&target, &link);
    let mut records = Records::default();
    let req = request("cursor", &vault, "cursor");
    let record = connected(connect_now(&env, &mut records, &req, &vault));
    let written = std::fs::read_to_string(&target).unwrap();
    // The link is pointed at another copy holding the same bytes: not the file Connect wrote.
    let other = home.path().join("elsewhere/mcp.json");
    std::fs::create_dir_all(other.parent().unwrap()).unwrap();
    std::fs::write(&other, &written).unwrap();
    std::fs::remove_file(&link).unwrap();
    symlink(&other, &link);
    // Regression: the state offered Undo here, and Undo then did nothing.
    assert_eq!(state(&record), (State::Connected, false));
    assert_eq!(undo(&mut records, &record.id).unwrap(), Undone::Changed);
    assert_eq!(std::fs::read_to_string(&other).unwrap(), written);
    assert_eq!(std::fs::read_to_string(&target).unwrap(), written);
    assert!(is_link(&link));
}

#[cfg(unix)]
#[test]
fn r_3_6_77_a_dangling_link_gets_its_target_made_and_undo_removes_only_that() {
    let home = Home::new();
    let env = home.linux();
    let vault = home.vault("V");
    let link = home.path().join(".cursor/mcp.json");
    let target = home.path().join("dotfiles/cursor/mcp.json");
    symlink(&target, &link);
    let mut records = Records::default();
    let req = request("cursor", &vault, "cursor");
    let record = connected(connect_now(&env, &mut records, &req, &vault));
    assert!(record.created);
    assert!(is_link(&link) && target.is_file());
    assert_eq!(undo(&mut records, &record.id).unwrap(), Undone::Restored);
    assert!(is_link(&link), "the link is left as it was");
    assert!(!target.exists());
}

// Regression (found on the first macOS gate run, 2026-12-11): a link to a file in folders not
// made yet, under a folder that is itself a link (a dotfiles folder linked from elsewhere; on
// macOS every temporary folder, `/var` → `/private/var`). Connect named the file through the
// link and Undo through the real folder, so Undo took Connect's own file for a change and left it.
#[cfg(unix)]
#[test]
fn r_3_6_77_a_dangling_link_through_a_linked_folder_is_undone() {
    let home = Home::new();
    let env = home.linux();
    let vault = home.vault("V");
    let real = home.path().join("disk/dotfiles");
    std::fs::create_dir_all(&real).unwrap();
    let linked = home.path().join("dotfiles");
    symlink(&real, &linked);
    let link = home.path().join(".cursor/mcp.json");
    let target = linked.join("cursor/new/mcp.json");
    symlink(&target, &link);
    // Named the same before the folders exist and after: by the real folder.
    let before = resolve_link(&link).unwrap();
    assert_eq!(
        before,
        std::fs::canonicalize(&real)
            .unwrap()
            .join("cursor/new/mcp.json")
    );
    let mut records = Records::default();
    let req = request("cursor", &vault, "cursor");
    let record = connected(connect_now(&env, &mut records, &req, &vault));
    assert!(record.created && target.is_file());
    assert_eq!(resolve_link(&link).unwrap(), before);
    assert_eq!(state(&record), (State::Connected, true));
    assert_eq!(undo(&mut records, &record.id).unwrap(), Undone::Restored);
    assert!(is_link(&link), "the link is left as it was");
    assert!(!target.exists());
}

/// Cursor's plan for `vault`, which must be Copy setup: its reason, and what was logged.
#[cfg(unix)]
fn cursor_copy_reason(env: &Env, vault: &VaultRef) -> (Option<&'static str>, String) {
    let records = Records::default();
    let mut reason = None;
    let logs = crate::logged(|| {
        let p = plan(
            &cx(env, &records),
            &request("cursor", vault, "cursor"),
            vault,
        )
        .unwrap();
        assert!(p.change.is_none(), "{p:?}");
        assert!(
            p.setup.contains("\"allmend-v\""),
            "Copy setup still offered"
        );
        reason = p.copy_reason;
    });
    (reason, logs)
}

/// The names in `dir`, sorted.
#[cfg(unix)]
fn names(dir: &Path) -> Vec<String> {
    let mut n: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    n.sort();
    n
}

#[cfg(unix)]
#[test]
fn r_3_6_76_a_read_only_target_is_copy_setup_and_nothing_is_written() {
    // Home-manager links the config into the read-only Nix store.
    use std::os::unix::fs::PermissionsExt as _;
    let home = Home::new();
    let env = home.linux();
    let vault = home.vault("V");
    let store = home.path().join("nix/store/abc-cursor");
    let target = store.join("mcp.json");
    std::fs::create_dir_all(&store).unwrap();
    std::fs::write(&target, "{}").unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o444)).unwrap();
    std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o555)).unwrap();
    let link = home.path().join(".cursor/mcp.json");
    symlink(&target, &link);
    let (reason, logs) = cursor_copy_reason(&env, &vault);
    assert_eq!(reason, Some("readOnly"));
    // An expected outcome: a warning at most (E9).
    test_support::assert_one_warning(&logs, "the file is read-only");
    // Connecting a Copy setup plan writes nothing.
    let records = Records::default();
    let req = request("cursor", &vault, "cursor");
    let mut after = records.clone();
    let logs = crate::logged(|| {
        let token = plan(&cx(&env, &records), &req, &vault).unwrap().token;
        let refused = connect(
            &cx(&env, &records),
            &mut after,
            &req,
            &vault,
            &token,
            Timestamp::UNIX_EPOCH,
        );
        assert!(refused.is_err());
    });
    assert_eq!(test_support::error_log_lines(&logs), Vec::<&str>::new());
    assert_eq!(after, records);
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "{}");
    assert_eq!(
        names(&store),
        vec!["mcp.json".to_owned()],
        "no backup, no copy"
    );
    assert_eq!(names(link.parent().unwrap()), vec!["mcp.json".to_owned()]);
    assert!(is_link(&link));
    // A plain read-only file is left alone the same way.
    std::fs::remove_file(&link).unwrap();
    std::fs::write(&link, "{}").unwrap();
    std::fs::set_permissions(&link, std::fs::Permissions::from_mode(0o444)).unwrap();
    let (reason, logs) = cursor_copy_reason(&env, &vault);
    assert_eq!(reason, Some("readOnly"));
    test_support::assert_one_warning(&logs, "the file is read-only");
    assert_eq!(std::fs::read_to_string(&link).unwrap(), "{}");
    // The temporary home can be removed again.
    std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Sets `path`'s mode and says whether this user is still kept from writing it; root is never
/// kept out, so a test that needs it says so and stops.
#[cfg(unix)]
pub(in crate::connect) fn kept_from_writing(path: &Path, mode: u32) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    let probe = if path.is_dir() {
        std::fs::File::create(path.join(".probe"))
            .map(|_| std::fs::remove_file(path.join(".probe")))
    } else {
        std::fs::OpenOptions::new()
            .append(true)
            .open(path)
            .map(|_| Ok(()))
    };
    probe.is_err()
}

#[cfg(unix)]
#[test]
fn r_3_6_76_a_file_or_folder_this_user_cant_write_is_copy_setup_though_its_write_bits_are_set() {
    // Regression: only the permission bits were read, so a `~/.cursor` that `sudo` made (root's,
    // 0755) got a Connect button, and Connect then failed with a raw "Permission denied".
    // Without root, a folder whose owner (this user) lacks the write bit others have stands in.
    use std::os::unix::fs::PermissionsExt as _;
    let home = Home::new();
    let env = home.linux();
    let vault = home.vault("V");
    let folder = home.path().join(".cursor");
    let file = folder.join("mcp.json");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(&file, "{}").unwrap();
    if !kept_from_writing(&folder, 0o577) {
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
        eprintln!("skipped: running as root, who may write any folder");
        return;
    }
    assert!(!std::fs::metadata(&folder).unwrap().permissions().readonly());
    let (reason, logs) = cursor_copy_reason(&env, &vault);
    assert_eq!(reason, Some("readOnly"));
    test_support::assert_one_warning(&logs, "the file is read-only");
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
    // A file this user can't write, in a folder they can, is left alone the same way.
    assert!(kept_from_writing(&file, 0o466));
    assert!(!std::fs::metadata(&file).unwrap().permissions().readonly());
    let (reason, logs) = cursor_copy_reason(&env, &vault);
    assert_eq!(reason, Some("readOnly"));
    test_support::assert_one_warning(&logs, "the file is read-only");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{}");
    assert_eq!(
        names(&folder),
        vec!["mcp.json".to_owned()],
        "no backup, no copy"
    );
    // A folder still to be made is judged by the nearest one that exists.
    assert!(writable(&home.path().join(".new/deeper/mcp.json")));
}

#[cfg(unix)]
#[test]
fn r_3_6_76_a_symbolic_link_loop_is_refused() {
    let home = Home::new();
    let env = home.linux();
    let vault = home.vault("V");
    let link = home.path().join(".cursor/mcp.json");
    let other = home.path().join(".cursor/other.json");
    symlink(&other, &link);
    symlink(&link, &other);
    assert!(resolve_link(&link).is_err());
    let (reason, logs) = cursor_copy_reason(&env, &vault);
    assert_eq!(reason, Some("unreadable"));
    test_support::assert_one_warning(&logs, "a symbolic link that loops");
    // The writers refuse it too, and make nothing.
    assert!(write_atomic(&link, b"{}").is_err());
    assert!(write_backup(&link, b"{}").is_err());
    assert_eq!(
        names(link.parent().unwrap()),
        vec!["mcp.json".to_owned(), "other.json".to_owned()]
    );
    // A link to itself is a loop of one.
    let own = home.path().join("own.json");
    symlink(&own, &own);
    assert!(resolve_link(&own).is_err());
}

#[test]
fn r_3_6_77_undo_of_a_created_file_removes_the_folders_connect_made() {
    // Regression: Undo left `~/.cursor`, which then marked Cursor as found on this computer.
    let home = Home::new();
    let env = home.linux();
    let vault = home.vault("V");
    let cursor = targets::target("cursor").unwrap();
    assert!(!detected(&env, cursor));
    let mut records = Records::default();
    let req = request("cursor", &vault, "cursor");
    let record = connected(connect_now(&env, &mut records, &req, &vault));
    let folder = home.path().join(".cursor");
    assert_eq!(record.created_dirs, vec![folder.display().to_string()]);
    assert!(detected(&env, cursor));
    assert_eq!(undo(&mut records, &record.id).unwrap(), Undone::Restored);
    assert!(!folder.exists());
    assert!(!detected(&env, cursor));
    // A folder something else was put in since stays.
    let record = connected(connect_now(&env, &mut records, &req, &vault));
    std::fs::write(folder.join("argv.json"), "{}").unwrap();
    assert_eq!(undo(&mut records, &record.id).unwrap(), Undone::Restored);
    assert!(folder.join("argv.json").is_file());
    assert!(!folder.join("mcp.json").exists());
}

#[test]
fn r_3_6_77_a_record_without_created_dirs_still_loads() {
    let record = Record {
        id: "c-1".into(),
        target: "cursor".into(),
        vault: "/v".into(),
        vault_name: "V".into(),
        agent: "cursor".into(),
        read_only: false,
        server: "allmend-v".into(),
        how: "file".into(),
        file: Some("/h/.cursor/mcp.json".into()),
        entry: None,
        link_target: None,
        backup: None,
        backup_hash: None,
        previous: None,
        created: true,
        created_dirs: Vec::new(),
        hash_after: None,
        connected_at: Timestamp::UNIX_EPOCH,
        other: serde_json::Map::new(),
    };
    let text = serde_json::to_string(&record).unwrap();
    assert!(!text.contains("created_dirs"), "{text}");
    assert_eq!(serde_json::from_str::<Record>(&text).unwrap(), record);
}

#[test]
fn r_3_6_76_missing_dirs_lists_only_the_folders_a_write_would_make() {
    let home = Home::new();
    let deep = home.path().join("a/b/c/file.json");
    assert_eq!(
        missing_dirs(&deep),
        vec![
            home.path().join("a/b/c"),
            home.path().join("a/b"),
            home.path().join("a")
        ]
    );
    std::fs::create_dir_all(home.path().join("a")).unwrap();
    assert_eq!(
        missing_dirs(&deep),
        vec![home.path().join("a/b/c"), home.path().join("a/b")]
    );
    assert_eq!(
        missing_dirs(&home.path().join("file.json")),
        Vec::<PathBuf>::new()
    );
}

/// Makes `file` read-only (mode 0444).
#[cfg(unix)]
fn read_only(file: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o444)).unwrap();
}

#[cfg(unix)]
#[test]
fn r_3_6_76_disconnect_and_undo_never_write_a_target_made_read_only_since() {
    // Regression: Undo renamed a copy over the read-only file, and Disconnect destroyed the
    // shared backup and then failed with a raw permission error.
    let home = Home::new();
    let env = home.linux();
    let vault = home.vault("V");
    let file = cursor_file(&home, "{ \"mcpServers\": { } }");
    let mut records = Records::default();
    let req = request("cursor", &vault, "cursor");
    let record = connected(connect_now(&env, &mut records, &req, &vault));
    let written = std::fs::read(&file).unwrap();
    let backup = backup_of(&file);
    let kept = std::fs::read(&backup).unwrap();
    read_only(&file);
    assert_eq!(state(&record), (State::Connected, false), "no Undo offered");
    let logs = crate::logged(|| {
        // The refusal names the file, so the app says it is read-only rather than "try again".
        let named = Some(vault_core::session::Refusal::ReadOnly {
            path: file.display().to_string(),
        });
        let refused = undo(&mut records, &record.id).unwrap_err();
        assert_eq!(refused.code, "conflict");
        assert_eq!(refused.refusal, named);
        let refused = disconnect(&env, &mut records, &record.id).unwrap_err();
        assert_eq!(refused.code, "conflict");
        assert_eq!(refused.refusal, named);
    });
    assert_eq!(test_support::error_log_lines(&logs), Vec::<&str>::new());
    assert_eq!(std::fs::read(&file).unwrap(), written);
    assert_eq!(std::fs::read(&backup).unwrap(), kept, "the backup stays");
    assert_eq!(records.connections, vec![record]);
}

#[cfg(unix)]
#[test]
fn r_3_6_76_a_backup_is_replaced_whole_even_for_a_read_only_file() {
    // Regression: the backup was removed, made empty and read-only, and then couldn't be
    // written, so the earlier backup was lost and an empty one left.
    use std::os::unix::fs::PermissionsExt as _;
    let home = Home::new();
    let file = cursor_file(&home, "new");
    std::fs::write(backup_of(&file), "old").unwrap();
    read_only(&file);
    write_backup(&file, b"new").unwrap();
    assert_eq!(std::fs::read_to_string(backup_of(&file)).unwrap(), "new");
    let mode = std::fs::metadata(backup_of(&file))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o444, "the file's own permissions");
    assert_eq!(
        names(file.parent().unwrap()),
        ["mcp.json", "mcp.json.allmend-backup"]
    );
    // A backup that can't be written leaves the one there was.
    std::fs::set_permissions(
        file.parent().unwrap(),
        std::fs::Permissions::from_mode(0o555),
    )
    .unwrap();
    let failed = write_backup(&file, b"newer");
    std::fs::set_permissions(
        file.parent().unwrap(),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    if failed.is_err() {
        assert_eq!(std::fs::read_to_string(backup_of(&file)).unwrap(), "new");
    }
}

#[test]
fn windowless_runs_the_program_given() {
    let c = windowless(Path::new("/bin/true"));
    assert_eq!(c.get_program(), OsStr::new("/bin/true"));
    assert_eq!(c.get_args().count(), 0);
}
