// SPDX-License-Identifier: AGPL-3.0-or-later
//! The core commands through Tauri's IPC layer, on a real vault folder (a copy of the end-to-end
//! fixture, `app/src/test/e2e/vault`): what the UI sends is what the session gets (SPEC 3.10).

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use serde_json::{Value, json};
use tauri::http::HeaderMap;
use tauri::ipc::{CallbackFn, InvokeBody, InvokeResponseBody};
use tauri::test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder};
use tauri::webview::{InvokeRequest, WebviewWindowBuilder};
use tauri::{App, Listener, Manager, WebviewUrl, WebviewWindow};
use vault_app::core::Vaults;
use vault_app::quick_capture::Registration;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Every file of the vault folder at `root` with its bytes, by path; the app's own dot folders
/// (index, history) are left out, as history is compared through `core_history`.
fn vault_files(
    root: &Path,
) -> std::io::Result<std::collections::BTreeMap<std::path::PathBuf, Vec<u8>>> {
    fn walk(
        dir: &Path,
        out: &mut std::collections::BTreeMap<std::path::PathBuf, Vec<u8>>,
    ) -> std::io::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if entry.file_type()?.is_dir() {
                walk(&entry.path(), out)?;
            } else {
                out.insert(entry.path(), std::fs::read(entry.path())?);
            }
        }
        Ok(())
    }
    let mut out = std::collections::BTreeMap::new();
    walk(root, &mut out)?;
    Ok(out)
}

/// The argument that makes this binary the PDF helper ([`pdf_helper_process`]).
const PDF_HELPER: &str = "as-pdf-helper";

/// This test binary as `allmend __extract-pdf`: the runner's own arguments (`--start`,
/// `--memory`) follow as free arguments, which match no test.
fn pdf_helper() -> vault_core::pdf::runner::Helper {
    vault_core::pdf::runner::Helper {
        program: std::env::current_exe().unwrap_or_else(|e| panic!("{e}")),
        args: [
            "--exact",
            "pdf_helper_process",
            "--nocapture",
            "--test-threads=1",
            "--",
            PDF_HELPER,
        ]
        .iter()
        .map(Into::into)
        .collect(),
    }
}

/// The PDF helper the vaults' scans run (R-3.2.48): the real extractor, as `allmend
/// __extract-pdf` runs it, on the PDF read from standard input from the page after `--start`.
/// Run only as a child of a scan (its arguments carry [`PDF_HELPER`]); a normal test run passes
/// through it at once.
#[test]
fn pdf_helper_process() {
    let args: Vec<String> = std::env::args().collect();
    if !args.iter().any(|a| a == PDF_HELPER) {
        return;
    }
    let start = args
        .iter()
        .position(|a| a == "--start")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(1);
    let mut input = Vec::new();
    std::io::Read::read_to_end(&mut std::io::stdin(), &mut input).unwrap_or_else(|e| panic!("{e}"));
    let mut out = std::io::stdout();
    // The test harness has written "test … ... " without a line break: end that line first.
    std::io::Write::write_all(&mut out, b"\n").unwrap_or_else(|e| panic!("{e}"));
    vault_core::pdf::helper::serve(&input, start, &mut out, &|| false)
        .unwrap_or_else(|e| panic!("{e}"));
    std::process::exit(0);
}

/// Fields drop in order: the app (and its watchers) before the folder it watches.
struct Fixture {
    webview: WebviewWindow<MockRuntime>,
    app: App<MockRuntime>,
    root: std::path::PathBuf,
    _dir: tempfile::TempDir,
}

/// The log of every thread that has no log of its own: the shell's commands and watcher
/// threads log here, for every test in this file (E9).
fn shared_log() -> &'static test_support::LogBuffer {
    static LOG: std::sync::OnceLock<test_support::LogBuffer> = std::sync::OnceLock::new();
    LOG.get_or_init(|| {
        let buffer = test_support::LogBuffer::default();
        let writer = buffer.clone();
        // Fails only if a subscriber is installed already; then nothing would be captured, and
        // the check on drop could not see an error: fail loudly instead.
        tracing::subscriber::set_global_default(vault_app::log_subscriber(move || writer.clone()))
            .unwrap_or_else(|e| panic!("{e}"));
        buffer
    })
}

/// `f` with its own thread's log captured: for a test that drives a failure path and asserts
/// the one error log it expects, so that log is not taken as unexpected elsewhere.
fn logged<T>(f: impl FnOnce() -> T) -> (T, String) {
    let buffer = test_support::LogBuffer::default();
    let writer = buffer.clone();
    let out =
        tracing::subscriber::with_default(vault_app::log_subscriber(move || writer.clone()), f);
    (out, buffer.text())
}

impl Drop for Fixture {
    // Tests fail on error logs they did not expect (E9): none of these tests expects one in
    // the shared log.
    fn drop(&mut self) {
        // The vaults still open are closed first, their watchers and PDF scans stopped: the app
        // isn't dropped with the fixture (each watcher thread holds a handle to it), so they
        // would otherwise go on working on a folder that is deleted next.
        let vaults = self.app.state::<Vaults>();
        for open in vaults.listed() {
            let _ = vaults.close(&open.id);
        }
        if std::thread::panicking() {
            return;
        }
        let log = shared_log().text();
        let errors = test_support::error_log_lines(&log);
        assert!(
            errors.is_empty(),
            "unexpected error logs:\n{}",
            errors.join("\n")
        );
    }
}

impl Fixture {
    fn new() -> Result<Self, Box<dyn std::error::Error>> {
        shared_log();
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("Personal");
        copy_dir(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/test/e2e/vault"),
            &root,
        )?;
        let app = vault_app::with_commands(mock_builder())
            .build(tauri::generate_context!(test = true))?;
        app.manage(Registration { registered: false });
        // No `allmend` sidecar is beside a test binary: the vaults' PDF scans read with this
        // binary as the real extractor instead (R-3.2.48), so a PDF a test adds is read, never
        // a missing helper's error log at whatever moment the scan wakes.
        app.state::<Vaults>().set_pdf_helper(pdf_helper());
        let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default()).build()?;
        Ok(Self {
            _dir: dir,
            root,
            app,
            webview,
        })
    }

    /// Replaces the system opener with one that records what it was asked to open instead of
    /// launching anything; the returned function reads that record.
    fn record_opened(&self) -> impl Fn() -> Vec<PathBuf> + use<> {
        let opened = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = opened.clone();
        self.app
            .state::<vault_app::attach::FileOpener>()
            .replace(move |p| {
                log.lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push(p.to_path_buf());
                Ok(())
            });
        move || {
            opened
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone()
        }
    }

    /// The command's answer; a rejection becomes an error carrying the core's error JSON.
    fn invoke(&self, cmd: &str, args: Value) -> Result<Value, String> {
        self.call(cmd, args).map_err(|e| e.to_string())
    }

    /// The `code` of the core error a command rejects with, if it does.
    fn error_code(&self, cmd: &str, args: Value) -> Option<Value> {
        self.call(cmd, args).err().map(|e| e["code"].clone())
    }

    fn call(&self, cmd: &str, args: Value) -> Result<Value, Value> {
        self.call_raw(cmd, InvokeBody::Json(args), HeaderMap::default())
            .map(|body| body.deserialize::<Value>().unwrap_or(Value::Null))
    }

    /// A command invoked with any body and headers, as `invoke(cmd, bytes, { headers })` does.
    fn call_raw(
        &self,
        cmd: &str,
        body: InvokeBody,
        headers: HeaderMap,
    ) -> Result<InvokeResponseBody, Value> {
        let request = InvokeRequest {
            cmd: cmd.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().map_err(|_| json!("url"))?,
            body,
            headers,
            invoke_key: INVOKE_KEY.to_owned(),
        };
        get_ipc_response(&self.webview, request)
    }

    /// `core_add_attachment` as `app/src/core/tauri.ts` calls it: the bytes as the raw body,
    /// the rest percent-encoded in headers.
    fn add_attachment(
        &self,
        vault: &str,
        note: &str,
        file_name: &str,
        bytes: Vec<u8>,
    ) -> Result<Value, Value> {
        self.call_bytes(
            "core_add_attachment",
            &[
                ("x-vault", vault),
                ("x-note", note),
                ("x-file-name", file_name),
            ],
            bytes,
        )
    }

    /// `core_attach_to_task` as `app/src/core/tauri.ts` calls it (R-3.6.39): the bytes as the
    /// raw body, the task's address as JSON and the file name percent-encoded in headers.
    fn attach_to_task(
        &self,
        task: &Value,
        file_name: &str,
        bytes: Vec<u8>,
    ) -> Result<Value, Value> {
        self.call_bytes(
            "core_attach_to_task",
            &[("x-task", &task.to_string()), ("x-file-name", file_name)],
            bytes,
        )
    }

    /// `core_add_file` as `app/src/core/tauri.ts` calls it (R-3.10.27).
    fn add_file(
        &self,
        vault: &str,
        folder: &str,
        file_name: &str,
        bytes: Vec<u8>,
    ) -> Result<Value, Value> {
        self.call_bytes(
            "core_add_file",
            &[
                ("x-vault", vault),
                ("x-folder", folder),
                ("x-file-name", file_name),
            ],
            bytes,
        )
    }

    /// A command that takes the bytes as the raw body and `headers` percent-encoded as
    /// `encodeURIComponent` encodes them.
    fn call_bytes(
        &self,
        cmd: &str,
        headers: &[(&'static str, &str)],
        bytes: Vec<u8>,
    ) -> Result<Value, Value> {
        let mut map = HeaderMap::new();
        for (name, value) in headers {
            let encoded: String = value
                .bytes()
                .map(|b| {
                    if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
                        char::from(b).to_string()
                    } else {
                        format!("%{b:02X}")
                    }
                })
                .collect();
            map.insert(*name, encoded.parse().map_err(|_| json!("header"))?);
        }
        self.call_raw(cmd, InvokeBody::Raw(bytes), map)
            .map(|body| body.deserialize::<Value>().unwrap_or(Value::Null))
    }

    /// Opens a folder through the webview's command, as the user's pick does: the shell grants
    /// it first (R-3.6.34).
    fn open_folder(&self, folder: &Path) -> Result<String, String> {
        self.app.state::<Vaults>().grant(folder);
        let summary = self.invoke("core_open_vault", json!({ "folder": folder }))?;
        Ok(summary["id"].as_str().unwrap_or_default().to_owned())
    }

    fn open(&self) -> Result<String, String> {
        self.open_folder(&self.root)
    }

    /// Makes Connect's commands work in a home, records file and CLI of this fixture's own,
    /// never the developer's (their `~/.cursor`, the app's real `connections.json`); returns the
    /// home.
    fn isolate_connect(&self) -> Result<PathBuf, Box<dyn std::error::Error>> {
        use vault_app::connect::{Connect, engine::Env, targets::Os};
        let base = self.root.parent().ok_or("a fixture folder")?;
        let home = base.join("home");
        let bin = base.join("bin");
        std::fs::create_dir_all(&home)?;
        std::fs::create_dir_all(&bin)?;
        let env = Env::isolated(
            Os::current(),
            &home,
            &[
                ("PATH", bin.as_os_str()),
                ("SHELL", std::ffi::OsStr::new("/bin/zsh")),
            ],
        );
        self.app.state::<Connect>().isolate(
            env,
            base.join("connections.json"),
            Some(bin.join("allmend")),
        );
        Ok(home)
    }
}

fn titles(result: &Value) -> Vec<String> {
    result["tasks"].as_array().map_or_else(Vec::new, |tasks| {
        tasks
            .iter()
            .filter_map(|t| t["title"].as_str().map(str::to_owned))
            .collect()
    })
}

#[test]
fn r_3_6_28_opens_a_plain_folder_as_a_vault_and_lists_it() -> TestResult {
    let f = Fixture::new()?;
    assert_eq!(f.invoke("core_list_vaults", json!({}))?, json!([]));
    let id = f.open()?;
    let listed = f.invoke("core_list_vaults", json!({}))?;
    assert_eq!(listed[0]["name"], "Personal");
    assert_eq!(listed[0]["location"]["kind"], "folder");
    assert!(
        f.root.join(".allmend").is_dir(),
        "the folder got its .allmend/"
    );
    // R-3.3.4, R-3.6.32: a vault the app creates is in UTC, as `allmend init` makes it; what the
    // app shows follows the device's zone instead.
    let config = std::fs::read_to_string(f.root.join(".allmend/config.toml"))?;
    assert!(config.contains("timezone = \"UTC\""), "{config}");
    // Opening it again returns the same vault.
    assert_eq!(f.open()?, id);
    f.invoke("core_close_vault", json!({ "vault": id }))?;
    assert_eq!(f.invoke("core_list_vaults", json!({}))?, json!([]));
    assert_eq!(
        f.error_code("core_close_vault", json!({ "vault": id })),
        Some(json!("notFound"))
    );
    Ok(())
}

#[test]
fn r_3_3_4_a_vault_lists_the_day_its_weeks_start_on() -> TestResult {
    // R-3.3.4, R-3.6.14: the date picker starts its weeks on the vault's `week_start`, which the
    // shell reports with the vault: Monday for a new vault, else what its config says.
    let f = Fixture::new()?;
    let id = f.open()?;
    assert_eq!(
        f.invoke("core_list_vaults", json!({}))?[0]["week_start"],
        "monday"
    );
    f.invoke("core_close_vault", json!({ "vault": id }))?;
    let path = f.root.join(".allmend/config.toml");
    let config = std::fs::read_to_string(&path)?;
    let rest: Vec<&str> = config
        .lines()
        .filter(|l| !l.trim_start().starts_with("week_start"))
        .collect();
    std::fs::write(
        &path,
        format!("week_start = \"sunday\"\n{}\n", rest.join("\n")),
    )?;
    let id = f.open()?;
    let listed = f.invoke("core_list_vaults", json!({}))?;
    assert_eq!(listed[0]["id"], json!(id));
    assert_eq!(listed[0]["week_start"], "sunday");
    Ok(())
}

#[test]
fn r_3_1_65_a_vault_lists_its_statuses_in_config_order() -> TestResult {
    // R-3.1.65, R-3.10.24: the status menu and `group: status` use the vault's statuses, which
    // the shell reports with the vault: the defaults for a new vault, else its config's, in order.
    let f = Fixture::new()?;
    let first = f.open()?;
    let defaults = &f.invoke("core_list_vaults", json!({}))?[0]["statuses"];
    assert_eq!(defaults, &json!(["In progress", "Blocked", "Waiting"]));
    f.invoke("core_close_vault", json!({ "vault": first }))?;
    let config = f.root.join(".allmend/config.toml");
    let mut custom = String::from("statuses = [\"Waiting\", \"Review\"]\n");
    for l in std::fs::read_to_string(&config)?.lines() {
        if !l.trim_start().starts_with("statuses") {
            custom.push_str(l);
            custom.push('\n');
        }
    }
    std::fs::write(&config, custom)?;
    f.open()?;
    assert_eq!(
        f.invoke("core_list_vaults", json!({}))?[0]["statuses"],
        json!(["Waiting", "Review"])
    );
    Ok(())
}

#[test]
fn r_3_3_3_a_vault_the_app_creates_gets_the_starter_templates_in_its_language() -> TestResult {
    // R-3.3.3, R-3.10.50, R-3.6.146: `core_open_vault` passes the UI's locale to the vault it
    // creates; the summary names the templates folder; "Add starter templates" crosses the bridge
    // and writes only what is missing.
    let f = Fixture::new()?;
    f.app.state::<Vaults>().grant(&f.root);
    let summary = f.invoke(
        "core_open_vault",
        json!({ "folder": f.root, "statuses": ["In Arbeit", "Blockiert", "Wartet"], "locale": "de-CH" }),
    )?;
    assert_eq!(summary["templates"], json!("templates"));
    let vault = summary["id"].clone();
    let sitting = f.root.join("templates/Sitzungsnotizen.md");
    assert!(std::fs::read_to_string(&sitting)?.contains("## Traktanden\n"));
    assert_eq!(std::fs::read_dir(f.root.join("templates"))?.count(), 8);
    let delete = json!([{ "kind": "delete_note", "path": "templates/Sitzungsnotizen.md" }]);
    f.invoke("core_apply_ops", json!({ "vault": vault, "ops": delete }))?;
    assert!(!sitting.exists());
    let op = json!([{ "kind": "add_starter_templates", "locale": "de-CH" }]);
    let added = f.invoke("core_apply_ops", json!({ "vault": vault, "ops": op }))?;
    assert_eq!(added["files"].as_array().map(Vec::len), Some(1), "{added}");
    assert!(sitting.is_file());
    Ok(())
}

#[test]
fn r_3_6_149_a_vault_made_without_the_starters_has_no_templates_folder() -> TestResult {
    // R-3.6.149, R-3.3.3, R-3.6.146: "Add starter templates" unticked crosses the bridge as
    // `starters: false`; the vault gets AGENTS.md, the inbox and the views but no templates
    // folder, and "Add starter templates" later makes it with all eight.
    let f = Fixture::new()?;
    f.app.state::<Vaults>().grant(&f.root);
    let summary = f.invoke(
        "core_open_vault",
        json!({ "folder": f.root, "locale": "de-CH", "starters": false }),
    )?;
    assert!(f.root.join(".allmend/config.toml").is_file());
    assert!(f.root.join("AGENTS.md").is_file());
    assert!(f.root.join("views/Today.md").is_file());
    assert!(!f.root.join("templates").exists());
    let op = json!([{ "kind": "add_starter_templates", "locale": "de-CH" }]);
    let added = f.invoke(
        "core_apply_ops",
        json!({ "vault": summary["id"], "ops": op }),
    )?;
    assert_eq!(added["files"].as_array().map(Vec::len), Some(8), "{added}");
    assert!(f.root.join("templates/Sitzungsnotizen.md").is_file());
    Ok(())
}

#[test]
fn r_3_2_29_ranked_search_crosses_the_bridge() -> TestResult {
    let f = Fixture::new()?;
    f.open()?;
    let all = json!({ "kind": "all" });
    // R-3.2.29: ranked search through the bridge, merged over the scope by score.
    let ranked = f.invoke(
        "core_search",
        json!({ "scope": all, "request": { "text": "landing", "kind": "notes", "limit": 1, "locale": "en-GB" } }),
    )?;
    assert_eq!(ranked["hits"][0]["title"], "Landing page", "{ranked}");
    assert_eq!(ranked["hits"].as_array().map(Vec::len), Some(1));
    assert_eq!(ranked["words"], json!(["landing"]));
    Ok(())
}

#[test]
fn r_3_10_47_graph_note_health_and_stats_cross_the_bridge() -> TestResult {
    let f = Fixture::new()?;
    let vault = f.open()?;
    // R-3.10.47: the neighbourhood of a linked note, a health page and each kind of stats.
    let graph = f.invoke(
        "core_graph",
        json!({ "vault": vault, "request": { "centre": "projects/Website relaunch/index.md", "depth": 1, "tasks": true } }),
    )?;
    assert_eq!(graph["nodes"][0]["kind"], "note", "{graph}");
    assert_eq!(graph["nodes"][0]["depth"], 0);
    assert!(
        graph["edges"].as_array().is_some_and(|e| !e.is_empty()),
        "{graph}"
    );
    let overview = f.invoke(
        "core_graph",
        json!({ "vault": vault, "request": { "filter": { "folder": "PROJECTS" } } }),
    )?;
    assert_eq!(overview["clustered"], false, "{overview}");
    let page = f.invoke(
        "core_note_health",
        json!({ "vault": vault, "request": { "kind": "orphans", "limit": 1 } }),
    )?;
    assert_eq!(page["kind"], "orphans");
    assert!(
        page["items"].as_array().is_some_and(|i| i.len() <= 1),
        "{page}"
    );
    let notes = f.invoke(
        "core_stats",
        json!({ "vault": vault, "request": { "kind": "notes" } }),
    )?;
    assert_eq!(notes["kind"], "notes");
    assert!(notes["notes"].as_u64().is_some_and(|n| n >= 3), "{notes}");
    let tasks = f.invoke(
        "core_stats",
        json!({ "vault": vault, "request": { "kind": "tasks", "days": 7 } }),
    )?;
    assert_eq!(
        tasks["done_per_day"].as_array().map(Vec::len),
        Some(7),
        "{tasks}"
    );
    let actors = f.invoke(
        "core_stats",
        json!({ "vault": vault, "request": { "kind": "actors" } }),
    )?;
    assert!(actors["actors"].is_array(), "{actors}");
    assert_eq!(
        f.error_code(
            "core_graph",
            json!({ "vault": vault, "request": { "centre": "Gone.md" } }),
        ),
        Some(json!("notFound"))
    );
    Ok(())
}

#[test]
fn quick_open_lists_the_first_notes_only() -> TestResult {
    // R-3.6.54: quick open's list with its field empty asks for its first rows only.
    let f = Fixture::new()?;
    f.open()?;
    let all = json!({ "kind": "all" });
    let every = f.invoke("core_list_notes", json!({ "scope": all, "limit": null }))?;
    let first = f.invoke("core_list_notes", json!({ "scope": all, "limit": 2 }))?;
    assert!(every.as_array().is_some_and(|n| n.len() > 2), "{every}");
    assert_eq!(
        first.as_array().map(Vec::as_slice),
        every.as_array().map(|n| &n[..2])
    );
    Ok(())
}

#[test]
fn a_table_comes_across_with_its_rows_cells_and_alignments() -> TestResult {
    // R-3.1.69: the parse of unsaved text carries a table's block as the core makes it.
    let f = Fixture::new()?;
    let parsed = f.invoke(
        "core_parse_note",
        json!({ "path": "a.md", "text": "| a | b |\n|:-:|--:|\n| c | d |\n" }),
    )?;
    assert_eq!(parsed["blocks"][0]["kind"], "table");
    assert_eq!(
        parsed["blocks"][0]["table"]["alignments"],
        json!(["center", "right"])
    );
    assert_eq!(
        parsed["blocks"][0]["table"]["rows"][1]["cells"][1],
        json!({ "start": 26, "end": 27 })
    );
    Ok(())
}

#[test]
fn r_3_10_28_the_assigned_to_choice_and_the_task_tree_come_across() -> TestResult {
    // R-3.10.28: `assign` narrows the list in the core; rows carry parent, depth and progress
    // (R-3.2.32).
    let f = Fixture::new()?;
    f.open()?;
    let all = json!({ "kind": "all" });
    let every = json!({ "kind": "query", "text": "" });
    let sams = f.invoke(
        "core_query_tasks",
        json!({ "scope": all, "query": every, "assign": { "handle": "sam" } }),
    )?;
    let rows = sams["tasks"].as_array().cloned().unwrap_or_default();
    assert!(!rows.is_empty(), "{sams}");
    assert!(
        rows.iter().all(|r| r["assignees"] == json!(["sam"])),
        "{sams}"
    );
    assert!(
        rows.iter().all(|r| r.get("depth").is_some()
            && r.get("progress").is_some()
            && r.get("parent").is_some()),
        "{sams}"
    );
    let nobody = f.invoke(
        "core_query_tasks",
        json!({ "scope": all, "query": every, "assign": "none" }),
    )?;
    let rows = nobody["tasks"].as_array().cloned().unwrap_or_default();
    assert!(
        !rows.is_empty() && rows.iter().all(|r| r["assignees"] == json!([])),
        "{nobody}"
    );
    Ok(())
}

#[test]
fn r_3_2_24_suggestions_leave_out_the_note_a_link_is_written_in() -> TestResult {
    let f = Fixture::new()?;
    let id = f.open()?;
    let all = json!({ "kind": "all" });
    // R-3.2.24: the note a link is written in is not among its own suggestions; `from` names a
    // note of one vault, so with every vault in scope it is refused.
    let vault = json!({ "kind": "vault", "vault": id });
    let hits = f.invoke(
        "core_suggest",
        json!({ "scope": vault, "text": "Landing", "kinds": ["notes"], "from": "Landing page.md" }),
    )?;
    assert!(
        hits.as_array()
            .is_some_and(|h| h.iter().all(|x| x["path"] != "Landing page.md")),
        "{hits}"
    );
    assert_eq!(
        f.error_code(
            "core_suggest",
            json!({ "scope": all, "text": "Landing", "kinds": ["notes"], "from": "Landing page.md" }),
        ),
        Some(json!("invalid"))
    );
    Ok(())
}

#[test]
fn reads_go_to_the_session() -> TestResult {
    let f = Fixture::new()?;
    let id = f.open()?;
    let all = json!({ "kind": "all" });
    let inbox = f.invoke(
        "core_query_tasks",
        json!({ "scope": all, "query": { "kind": "builtin", "view": "inbox" } }),
    )?;
    assert!(
        titles(&inbox).contains(&"Buy a birthday present for Mia".to_owned()),
        "{inbox}"
    );
    let bad = f.invoke(
        "core_query_tasks",
        json!({ "scope": all, "query": { "kind": "query", "text": "nosuchkey:x" } }),
    )?;
    assert_eq!(bad["ok"], false);
    assert_eq!(bad["error"]["kind"], "unknown_key");
    let projects = f.invoke("core_list_projects", json!({ "scope": all }))?;
    assert_eq!(projects[0]["key"], "website");
    assert!(
        f.invoke("core_list_notes", json!({ "scope": all }))?
            .as_array()
            .is_some_and(|n| n.len() >= 4)
    );
    let views = f.invoke("core_list_views", json!({ "scope": all }))?;
    assert!(
        views
            .as_array()
            .is_some_and(|v| v.iter().any(|x| x["path"] == "views/Writing.md")),
        "{views}"
    );
    assert_eq!(
        f.invoke("core_list_assignees", json!({ "scope": all }))?,
        json!(["sam"])
    );
    let note = f.invoke(
        "core_read_note",
        json!({ "vault": id, "path": "projects/Website relaunch/index.md" }),
    )?;
    assert_eq!(note["parsed"]["title"], "Website relaunch");
    assert!(note["parsed"]["list_items"][0]["checkbox_span"].is_object());
    // R-3.6.49: unsaved text parses as the same note's text would, and nothing is written.
    let text = note["text"].as_str().unwrap_or_default();
    let parsed = f.invoke(
        "core_parse_note",
        json!({ "path": "projects/Website relaunch/index.md", "text": text }),
    )?;
    assert_eq!(parsed, note["parsed"]);
    let parsed = f.invoke(
        "core_parse_note",
        json!({ "path": "a.md", "text": "# A\n\n**b**\n" }),
    )?;
    assert_eq!(parsed["inline_styles"][0]["kind"], "strong");
    assert_eq!(
        f.error_code("core_parse_note", json!({ "path": "../x.md", "text": "" })),
        Some(json!("invalid"))
    );
    let hits = f.invoke(
        "core_suggest",
        json!({ "scope": all, "text": "Landing", "kinds": ["notes"] }),
    )?;
    assert!(
        hits.as_array()
            .is_some_and(|h| h.iter().any(|x| x["label"] == "Landing page")),
        "{hits}"
    );
    let links = f.invoke(
        "core_backlinks",
        json!({ "vault": id, "path": "Landing page.md" }),
    )?;
    assert_eq!(links[0]["path"], "projects/Website relaunch/index.md");
    // R-3.2.22, R-3.6.19: the core resolves a link, also by words that are only in its path.
    let link = |target: &str| json!({ "kind": "note", "syntax": "wiki", "target": target });
    assert_eq!(
        f.invoke(
            "core_resolve_link",
            json!({ "vault": id, "from": "Inbox.md", "link": link("projects/Website relaunch/index") }),
        )?,
        json!({ "note": "projects/Website relaunch/index.md" })
    );
    assert_eq!(
        f.invoke(
            "core_resolve_link",
            json!({ "vault": id, "from": "Inbox.md", "link": link("No such note") }),
        )?,
        Value::Null
    );
    let task = f.invoke("core_get_task", json!({ "task": { "vault": id, "path": "projects/Website relaunch/index.md", "line": 11, "id": "t-1a2b" } }))?;
    assert_eq!(task["task"]["title"], "Pick a CMS #web");
    assert_eq!(
        f.error_code("core_read_note", json!({ "vault": "nope", "path": "a.md" })),
        Some(json!("notFound"))
    );
    assert_eq!(
        f.error_code("core_read_note", json!({ "vault": id, "path": "../x.md" })),
        Some(json!("invalid"))
    );
    Ok(())
}

// R-3.10.34: the task's context pack crosses the bridge with the options the dialog sends.
#[test]
fn r_3_10_34_the_context_pack_crosses_the_bridge() -> TestResult {
    let f = Fixture::new()?;
    let id = f.open()?;
    // R-3.10.34: the task's context pack, with the options the dialog sends.
    let pack = f.invoke(
        "core_get_task_context",
        json!({
            "task": { "vault": id, "path": "projects/Website relaunch/index.md", "line": 11, "id": "t-1a2b" },
            "options": { "exclude": [] },
        }),
    )?;
    // Text and links, no budget (decision
    // 2026-11-30-a-context-pack-is-text-and-links-the-agent-follows-the-links).
    assert_eq!(
        pack.as_object().map(serde_json::Map::len),
        Some(2),
        "{pack}"
    );
    assert_eq!(pack["items"][0]["tier"], "task");
    assert_eq!(pack["task"]["title"], "Pick a CMS #web");
    Ok(())
}

// R-3.10.18 to R-3.10.21, R-3.7.15, R-3.10.14: the calls the projects, tasks and notes work added
// cross the bridge with the argument names the UI sends.
#[test]
fn status_choice_folders_projects_and_capture_defaults_cross_the_bridge() -> TestResult {
    let f = Fixture::new()?;
    let id = f.open()?;
    let all = json!({ "kind": "all" });
    let project = json!({ "kind": "project", "key": "website" });
    let done = f.invoke(
        "core_query_tasks",
        json!({ "scope": all, "query": project, "status": "done" }),
    )?;
    assert_eq!(titles(&done), ["Book photographer"]);
    assert_eq!(done["status_fixed"], false);
    assert_eq!(done["defaults"]["project"], "website");
    let open = f.invoke(
        "core_query_tasks",
        json!({ "scope": all, "query": project, "status": null }),
    )?;
    assert!(!titles(&open).contains(&"Book photographer".to_owned()));
    let projects = f.invoke("core_list_projects", json!({ "scope": all }))?;
    assert_eq!(projects[0]["folder"], "projects/Website relaunch");
    assert_eq!(projects[0]["index"], "projects/Website relaunch/index.md");
    let folders = f.invoke("core_list_folders", json!({ "vault": id, "root": null }))?;
    assert_eq!(folders[0]["path"], "");
    // The projects folder is in the tree (product owner, 2026-11-27: "Project folders should be
    // first class notes in our new notes navigation tab."; R-3.10.14); views stay out.
    let paths: Vec<&str> = folders.as_array().map_or_else(Vec::new, |f| {
        f.iter().filter_map(|e| e["path"].as_str()).collect()
    });
    assert!(paths.contains(&"projects/Website relaunch"), "{folders}");
    assert!(!paths.contains(&"views"), "{folders}");
    let inside = f.invoke(
        "core_list_folders",
        json!({ "vault": id, "root": "projects/Website relaunch" }),
    )?;
    assert_eq!(
        inside[0]["notes"][0]["path"],
        "projects/Website relaunch/index.md"
    );
    let preview = f.invoke(
        "core_capture_preview",
        json!({ "text": "Ship it #website", "ignored": [], "locale": "en-US", "vault": id }),
    )?;
    assert_eq!(preview["project"]["key"], "website");
    assert_eq!(preview["project"]["exists"], true);
    let saved = f.invoke(
        "core_capture",
        json!({ "request": { "vault": id, "text": "Plan launch", "ignored": [], "locale": "en-US", "defaults": { "due": "2026-12-01", "project": "website" } } }),
    )?;
    assert_eq!(saved["task"]["path"], "projects/Website relaunch/index.md");
    let index = std::fs::read_to_string(f.root.join("projects/Website relaunch/index.md"))?;
    assert!(
        index.contains("- [ ] Plan launch @due(2026-12-01)"),
        "{index}"
    );
    let created = f.invoke(
        "core_apply_ops",
        json!({ "vault": id, "ops": [{ "kind": "create_note", "folder": "", "name": "Ideas" }] }),
    )?;
    assert_eq!(created["created"], "Ideas.md");
    assert_eq!(created["changes"].as_array().map(Vec::len), Some(1));
    Ok(())
}

// R-3.10.15, R-3.7.12: "New folder" makes an empty folder on disk, and the capture preview and
// save take the user's date order with the names the UI sends (product owner, 2026-11-27).
#[test]
fn empty_folders_and_the_date_order_cross_the_bridge() -> TestResult {
    let f = Fixture::new()?;
    let id = f.open()?;
    let made = f.invoke(
        "core_apply_ops",
        json!({ "vault": id, "ops": [{ "kind": "create_folder", "path": "Someday" }] }),
    )?;
    assert_eq!(made["created"], "Someday");
    assert_eq!(made["changes"].as_array().map(Vec::len), Some(0));
    assert_eq!(std::fs::read_dir(f.root.join("Someday"))?.count(), 0);
    let folders = f.invoke("core_list_folders", json!({ "vault": id, "root": null }))?;
    assert!(folders.to_string().contains("\"Someday\""), "{folders}");
    let due = |order: Value| -> Result<Value, Box<dyn std::error::Error>> {
        let p = f.invoke(
            "core_capture_preview",
            json!({ "text": "Pay rent 03/04/2027", "ignored": [], "locale": "en-US", "vault": id, "dateOrder": order }),
        )?;
        Ok(p["due"].clone())
    };
    assert_eq!(due(Value::Null)?, "2027-03-04");
    assert_eq!(due(json!("dmy"))?, "2027-04-03");
    let saved = f.invoke(
        "core_capture",
        json!({ "request": { "vault": id, "text": "Pay rent 3.4.2027", "ignored": [], "locale": "en-US", "date_order": "dmy" } }),
    )?;
    assert_eq!(saved["task"]["path"], "Inbox.md");
    let inbox = std::fs::read_to_string(f.root.join("Inbox.md"))?;
    assert!(inbox.contains("- [ ] Pay rent @due(2027-04-03)"), "{inbox}");
    Ok(())
}

// R-3.6.158: "Add subtask" saves a capture under a task with the `parent` the UI sends (its
// `TaskRef`): the new line is the parent's last subtask, and `>Name` stays title text.
#[test]
fn r_3_6_158_a_subtask_capture_crosses_the_bridge() -> TestResult {
    let f = Fixture::new()?;
    let id = f.open()?;
    let parent = f.invoke(
        "core_capture",
        json!({ "request": { "vault": id, "text": "Plan party", "ignored": [], "locale": "en-US" } }),
    )?;
    let saved = f.invoke(
        "core_capture",
        json!({ "request": { "vault": id, "text": "Order cake p1 >website", "ignored": [], "locale": "en-US", "parent": parent["task"] } }),
    )?;
    assert_eq!(saved["task"]["path"], "Inbox.md");
    assert_eq!(saved["inbox"], false);
    let inbox = std::fs::read_to_string(f.root.join("Inbox.md"))?;
    let at = inbox.find("- [ ] Plan party").ok_or("no parent")?;
    let lines: Vec<&str> = inbox[at..].lines().take(2).collect();
    assert!(
        lines[1].starts_with("  - [ ] Order cake >website @p(high) @id("),
        "{inbox}"
    );
    Ok(())
}

// R-3.10.22, R-3.3.58, R-3.7.15: Mark and Unmark as project, a new project in a folder, and a
// capture's new `#Name` project in the folder asked for cross the bridge as the UI sends them
// (docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md).
#[test]
fn r_3_10_22_projects_by_marker_cross_the_bridge() -> TestResult {
    let f = Fixture::new()?;
    let id = f.open()?;
    std::fs::create_dir_all(f.root.join("Areas/Health"))?;
    std::fs::write(f.root.join("Areas/Health/run.md"), "- [ ] Run\n")?;
    let ops = |ops: Value| json!({ "vault": id, "ops": ops });
    let marked = f.invoke(
        "core_apply_ops",
        ops(json!([{ "kind": "mark_project", "folder": "Areas/Health" }])),
    )?;
    assert_eq!(marked["created"], "Areas/Health/index.md");
    assert_eq!(
        std::fs::read_to_string(f.root.join("Areas/Health/index.md"))?,
        "---\ntype: project\n---\n# Health\n"
    );
    assert_eq!(
        f.error_code(
            "core_apply_ops",
            ops(json!([{ "kind": "mark_project", "folder": "Areas/Health" }]))
        ),
        Some(json!("invalid"))
    );
    f.invoke(
        "core_apply_ops",
        ops(json!([{ "kind": "unmark_project", "folder": "Areas/Health" }])),
    )?;
    assert_eq!(
        std::fs::read_to_string(f.root.join("Areas/Health/index.md"))?,
        "# Health\n"
    );
    let made = f.invoke(
        "core_apply_ops",
        ops(json!([{ "kind": "create_project", "name": "Kitchen", "folder": "Areas" }])),
    )?;
    assert_eq!(made["created"], "Areas/Kitchen/index.md");
    let saved = f.invoke(
        "core_capture",
        json!({ "request": { "vault": id, "text": "Fix #Roof", "ignored": [], "locale": "en-US", "project_folder": "Areas" } }),
    )?;
    assert_eq!(saved["task"]["path"], "Areas/Roof/index.md");
    assert_eq!(saved["created_project"], "roof");
    Ok(())
}

// R-3.10.23: "Save as view" (R-3.6.55) makes a view through the bridge; a query the language
// refuses is `invalid`, a taken name `conflict`.
#[test]
fn r_3_10_23_create_view_crosses_the_bridge() -> TestResult {
    let f = Fixture::new()?;
    let id = f.open()?;
    let ops = |ops: Value| json!({ "vault": id, "ops": ops });
    let made = f.invoke(
        "core_apply_ops",
        ops(json!([{ "kind": "create_view", "name": "Invoices", "query": "invoice #work" }])),
    )?;
    assert_eq!(made["created"], "views/Invoices.md");
    assert_eq!(
        std::fs::read_to_string(f.root.join("views/Invoices.md"))?,
        "# Invoices\n\n```query\ninvoice #work\n```\n"
    );
    assert_eq!(
        f.error_code(
            "core_apply_ops",
            ops(json!([{ "kind": "create_view", "name": "Bad", "query": "due:" }]))
        ),
        Some(json!("invalid"))
    );
    assert_eq!(
        f.error_code(
            "core_apply_ops",
            ops(json!([{ "kind": "create_view", "name": "invoices", "query": "is:open" }]))
        ),
        Some(json!("conflict"))
    );
    Ok(())
}

#[test]
fn capture_ops_history_and_undo_write_the_files_as_the_app() -> TestResult {
    let f = Fixture::new()?;
    let id = f.open()?;
    let preview = f.invoke(
        "core_capture_preview",
        json!({ "text": "Call Bob p1", "ignored": [], "locale": "en-US" }),
    )?;
    // p1 captures as `@p(high)`: the three-level priority replaced `@p(1)`–`@p(4)` (R-3.1.18,
    // R-3.7.6; docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md).
    assert_eq!(preview["p"], "high");
    assert_eq!(preview["chips"][0]["field"], "priority");
    let captured = f.invoke("core_capture", json!({ "request": { "vault": id, "text": "Call Bob p1", "ignored": [], "locale": "en-US" } }))?;
    let inbox = std::fs::read_to_string(f.root.join("Inbox.md"))?;
    assert!(inbox.contains("- [ ] Call Bob @p(high)"), "{inbox}");
    let applied = f.invoke(
        "core_apply_ops",
        json!({ "vault": id, "ops": [{ "kind": "complete", "task": captured["task"] }] }),
    )?;
    assert!(std::fs::read_to_string(f.root.join("Inbox.md"))?.contains("- [x] Call Bob"));
    let history = f.invoke(
        "core_history",
        json!({ "scope": { "kind": "all" }, "filter": { "limit": 5 } }),
    )?;
    assert_eq!(history[0]["actor"], "app");
    assert_eq!(history[0]["paths"][0], "Inbox.md");
    f.invoke(
        "core_undo",
        json!({ "vault": id, "change": applied["change"] }),
    )?;
    assert!(std::fs::read_to_string(f.root.join("Inbox.md"))?.contains("- [ ] Call Bob"));
    assert_eq!(
        f.error_code("core_acknowledge", json!({ "vault": id, "changes": [] })),
        Some(json!("unavailable"))
    );
    // R-3.6.24 (app sync step 2, `Session::conflicts`): the fixture's conflict callout in
    // "Meeting notes" comes across as the card shows it (was `[]` while the core listed none).
    let conflicts = f.invoke("core_list_conflicts", json!({ "scope": { "kind": "all" } }))?;
    assert_eq!(conflicts.as_array().map(Vec::len), Some(1), "{conflicts}");
    assert_eq!(conflicts[0]["vault"], json!(id));
    assert_eq!(conflicts[0]["path"], "Meeting notes.md");
    assert_eq!(conflicts[0]["kind"], "text");
    assert_eq!(conflicts[0]["line"], 5);
    assert!(
        conflicts[0]["theirs"]["text"]
            .as_str()
            .is_some_and(|t| !t.is_empty()),
        "{conflicts}"
    );
    // R-3.4.35 (app sync step 5): the answer also lists every open vault's own state; this
    // vault has no server, so both are `local` (was `{ "state": "local" }` alone).
    assert_eq!(
        f.invoke("core_sync_status", json!({}))?,
        json!({ "state": "local", "vaults": [{ "vault": id, "state": "local" }] })
    );
    Ok(())
}

#[test]
fn r_3_10_52_a_procedure_being_written_is_checked_without_a_vault() -> TestResult {
    // R-3.10.52: the check of unsaved text, as JSON: null for no procedure, else its parts and
    // its problems, each with its code, severity, line and name; a path that is none refused.
    let f = Fixture::new()?;
    assert_eq!(
        f.invoke(
            "core_procedure_check",
            json!({ "path": "a.md", "text": "# A\n- [ ] B → [[#Gone]]\n" })
        )?,
        json!(null)
    );
    let text = "---\ntype: procedure\ninputs: [client]\n---\n# P\n- [ ] Ask {{client}}\n- [ ] Pick\n  - [ ] Yes → [[#Contract]]\n";
    assert_eq!(
        f.invoke(
            "core_procedure_check",
            json!({ "path": "procedures/P.md", "text": text })
        )?,
        json!({
            "inputs": ["client"],
            "steps": 2,
            "sections": [],
            "decisions": 1,
            "problems": [{ "code": "procedure-missing-section", "severity": "error", "line": 8, "name": "Contract" }],
        })
    );
    assert_eq!(
        f.error_code(
            "core_procedure_check",
            json!({ "path": "../x.md", "text": text })
        ),
        Some(json!("invalid"))
    );
    Ok(())
}

#[test]
fn r_3_10_53_a_procedure_item_is_written_by_the_core_without_a_vault() -> TestResult {
    // R-3.10.53: the "/" menu's procedure items as JSON: the replacements and the selection; a
    // name that can be no input refused with its reason; text that is no procedure refused.
    let f = Fixture::new()?;
    let text = "---\ntype: procedure\n---\n# P\n\n";
    assert_eq!(
        f.invoke(
            "core_edit_procedure",
            json!({ "text": text, "line": 5, "op": { "kind": "section" } })
        )?,
        json!({ "changes": [{ "span": { "start": 28, "end": 28 }, "insert": "## \n- [ ] " }], "selection": { "start": 31, "end": 31 } })
    );
    assert_eq!(
        f.invoke(
            "core_edit_procedure",
            json!({ "text": text, "line": 5, "op": { "kind": "input", "name": "client", "column": 0 } })
        )?,
        json!({
            "changes": [
                { "span": { "start": 20, "end": 20 }, "insert": "inputs: [client]\n" },
                { "span": { "start": 28, "end": 28 }, "insert": "{{client}}" },
            ],
            "selection": { "start": 55, "end": 55 },
        })
    );
    let decision = f.invoke(
        "core_edit_procedure",
        json!({ "text": text, "line": 5, "op": { "kind": "decision", "question": "Q?", "yes": "Yes", "no": "No", "section": "New section" } }),
    )?;
    assert_eq!(
        decision["changes"],
        json!([
            { "span": { "start": 28, "end": 28 }, "insert": "- [ ] Q?\n  - [ ] Yes → [[#New section]]\n  - [ ] No" },
            { "span": { "start": 29, "end": 29 }, "insert": "\n## New section\n- [ ] …\n" },
        ])
    );
    assert_eq!(decision["selection"], json!({ "start": 34, "end": 36 }));
    let refused = f
        .call(
            "core_edit_procedure",
            json!({ "text": text, "line": 5, "op": { "kind": "input", "name": "date", "column": 0 } }),
        )
        .err()
        .ok_or("a template variable is no input")?;
    assert_eq!(refused["code"], "invalid");
    assert_eq!(
        refused["refusal"],
        json!({ "kind": "inputName", "reason": "variable" })
    );
    assert_eq!(
        f.error_code(
            "core_edit_procedure",
            json!({ "text": "# P\n", "line": 1, "op": { "kind": "section" } })
        ),
        Some(json!("invalid"))
    );
    Ok(())
}

#[test]
fn r_3_6_85_a_note_for_the_agent_is_checked_without_a_vault() -> TestResult {
    // R-3.6.85 (review question app-ui#2): the core's verdict on a text, as JSON.
    let f = Fixture::new()?;
    assert_eq!(
        f.invoke("core_context_text", json!({ "text": "- Ask Sam " }))?,
        json!({ "kind": "text", "text": "Ask Sam" })
    );
    for (text, kind) in [
        ("-", "empty"),
        ("[[Budget]] has the numbers", "link"),
        ("[ ] a box", "markdown"),
        ("> a quote", "markdown"),
        ("two\nlines", "line_break"),
    ] {
        assert_eq!(
            f.invoke("core_context_text", json!({ "text": text }))?,
            json!({ "kind": kind }),
            "{text}"
        );
    }
    Ok(())
}

#[test]
fn r_3_1_69_table_ops_need_no_vault() -> TestResult {
    // R-3.1.69: a table op's edit and a new table, as JSON; refusals are `invalid`.
    let f = Fixture::new()?;
    let text = "| a | b |\n|---|---|\n| c | d |\n";
    assert_eq!(
        f.invoke(
            "core_edit_table",
            json!({ "text": text, "tableLine": 1, "op": { "kind": "insert_row", "at": 1 } })
        )?,
        json!({ "span": { "start": 20, "end": 20 }, "insert": "|  |  |\n", "caret": { "row": 1, "col": 0 } })
    );
    let tidy = f.invoke(
        "core_edit_table",
        json!({ "text": text, "tableLine": 1, "op": { "kind": "tidy" } }),
    )?;
    assert_eq!(
        tidy["insert"],
        "| a   | b   |\n| --- | --- |\n| c   | d   |\n"
    );
    for (line, op) in [
        (2, json!({ "kind": "tidy" })),
        (1, json!({ "kind": "delete_row", "row": 0 })),
        (
            1,
            json!({ "kind": "set_cell", "row": 9, "col": 0, "text": "x" }),
        ),
    ] {
        assert_eq!(
            f.error_code(
                "core_edit_table",
                json!({ "text": text, "tableLine": line, "op": op })
            ),
            Some(json!("invalid")),
            "{op}"
        );
    }
    assert_eq!(
        f.invoke("core_new_table", json!({ "columns": 1, "rows": 2 }))?,
        json!("|     |\n| --- |\n|     |")
    );
    assert_eq!(
        f.error_code("core_new_table", json!({ "columns": 0, "rows": 2 })),
        Some(json!("invalid"))
    );
    Ok(())
}

#[test]
fn r_3_7_12_the_grammars_date_order_needs_no_vault() -> TestResult {
    let f = Fixture::new()?;
    // R-3.7.12: the grammar's own numeric date order, which the date field follows.
    assert_eq!(
        f.invoke("core_capture_date_order", json!({ "locale": "en-GB" }))?,
        json!("dmy")
    );
    assert_eq!(
        f.invoke("core_capture_date_order", json!({ "locale": "en-US" }))?,
        json!("mdy")
    );
    assert_eq!(
        f.error_code("core_capture_date_order", json!({ "locale": "sv" })),
        Some(json!("invalid"))
    );
    Ok(())
}

#[test]
fn capture_preview_needs_an_open_vault() -> TestResult {
    let f = Fixture::new()?;
    assert_eq!(
        f.error_code(
            "core_capture_preview",
            json!({ "text": "x", "ignored": [], "locale": "en-US" })
        ),
        Some(json!("unavailable"))
    );
    Ok(())
}

#[test]
fn r_3_6_20_an_outside_edit_reaches_the_session_and_the_ui() -> TestResult {
    let f = Fixture::new()?;
    let (tx, rx) = mpsc::channel();
    f.app.listen_any(vault_app::core::CORE_EVENT, move |event| {
        let _ = tx.send(event.payload().to_owned());
    });
    let vaults = f.app.state::<Vaults>();
    let id = vaults
        .open(&f.root, Some(f.app.handle().clone()))?
        .id
        .clone();
    let inbox = f.root.join("Inbox.md");
    std::fs::write(
        &inbox,
        format!(
            "{}- [ ] Added by an agent\n",
            std::fs::read_to_string(&inbox)?
        ),
    )?;
    // Wait for the event that carries the edited file. (Opening a fresh folder writes the vault's
    // own files, which the watcher may report too.)
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        let payload: Value = serde_json::from_str(
            &rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))?,
        )?;
        assert_eq!(payload["kind"], "vaultChanged");
        assert_eq!(payload["vault"], json!(id));
        if payload["paths"]
            .as_array()
            .is_some_and(|p| p.contains(&json!("Inbox.md")))
        {
            break;
        }
    }
    let tasks = f.invoke(
        "core_query_tasks",
        json!({ "scope": { "kind": "all" }, "query": { "kind": "builtin", "view": "inbox" } }),
    )?;
    assert!(titles(&tasks).contains(&"Added by an agent".to_owned()));
    vaults.close(&id)?;
    Ok(())
}

// R-3.10.1, R-3.6.20: a claim another Allmend process writes (the CLI's `claim --as`, which
// records its own history) reaches the open vault's session and the UI without a reload: the
// agentsPage e2e saw the task stay under Assigned. Decision
// 2026-11-30-the-watcher-reports-what-changed-on-disk.
#[test]
fn r_3_10_1_another_processs_claim_reaches_the_session_and_the_ui() -> TestResult {
    let f = Fixture::new()?;
    std::fs::write(
        f.root.join("Agents.md"),
        "# Agents\n\n- [ ] Launch @assign(agent:scout) @id(t-launch)\n",
    )?;
    let (tx, rx) = mpsc::channel();
    f.app.listen_any(vault_app::core::CORE_EVENT, move |event| {
        let _ = tx.send(event.payload().to_owned());
    });
    let vaults = f.app.state::<Vaults>();
    let open = vaults.open(&f.root, Some(f.app.handle().clone()))?;
    let id = vault_core::ids::TaskId::parse("t-launch")?;
    let status = |s: &vault_core::session::Session| {
        s.index()
            .task_by_id(&id)
            .and_then(|t| t.shown_status().map(str::to_owned))
    };
    assert_eq!(status(&open.session()), None);
    // The other process: its own session on the folder.
    let mut other = vault_core::session::Session::open(
        "other",
        std::sync::Arc::new(vault_core::vault::NativeFs::new(&f.root)),
        vault_core::vault::VaultEnv::system()?,
    )?;
    let at = {
        let t = other.index().task_by_id(&id).ok_or("no task")?;
        vault_core::ops::TaskRef {
            path: t.note_path().clone(),
            index: t.position(),
        }
    };
    let scout = vault_core::history::Actor::Agent("scout".into());
    let who = other.claimant(&scout, None, Some("one"));
    let claimed = other.claim(&at, &who, false, &scout)?;
    assert!(
        matches!(claimed, vault_core::session::ClaimResult::Claimed { .. }),
        "{claimed:?}"
    );
    let claimed_status = status(&other);
    assert!(claimed_status.is_some());
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        let payload: Value = serde_json::from_str(
            &rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))?,
        )?;
        assert_eq!(payload["kind"], "vaultChanged");
        if payload["paths"]
            .as_array()
            .is_some_and(|p| p.contains(&json!("Agents.md")))
        {
            break;
        }
    }
    assert_eq!(status(&open.session()), claimed_status);
    vaults.close(&open.id)?;
    Ok(())
}

#[test]
fn r_3_10_32_an_outside_write_over_a_recent_edit_is_flagged_and_restored() -> TestResult {
    // R-3.3.81, R-3.10.32: the app adds a line; another program writes the file from its copy
    // before that; the watcher records it, the feed flags it, `core_restore` merges both.
    let f = Fixture::new()?;
    let (tx, rx) = mpsc::channel();
    f.app.listen_any(vault_app::core::CORE_EVENT, move |event| {
        let _ = tx.send(event.payload().to_owned());
    });
    let vaults = f.app.state::<Vaults>();
    let id = vaults
        .open(&f.root, Some(f.app.handle().clone()))?
        .id
        .clone();
    let inbox = f.root.join("Inbox.md");
    let before = std::fs::read_to_string(&inbox)?;
    let note = f.invoke("core_read_note", json!({ "vault": id, "path": "Inbox.md" }))?;
    f.invoke(
        "core_apply_ops",
        json!({ "vault": id, "ops": [{ "kind": "write_note", "vault": id, "path": "Inbox.md", "expected": note["hash"], "text": format!("{before}- [ ] Mine\n") }] }),
    )?;
    std::fs::write(&inbox, format!("{before}- [ ] Theirs\n"))?;
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let flagged = loop {
        let _ = rx.recv_timeout(Duration::from_millis(200));
        // Opening a fresh folder writes the vault's own files, which the watcher reports too:
        // wait for the Inbox's.
        let history = f.invoke(
            "core_history",
            json!({ "scope": { "kind": "all" }, "filter": { "limit": 1, "path": "Inbox.md" } }),
        )?;
        if history[0]["actor"] == "external" {
            break history[0].clone();
        }
        assert!(
            std::time::Instant::now() < deadline,
            "no outside change recorded"
        );
    };
    assert_eq!(flagged["overwrote"]["changes"][0]["actor"], "app");
    assert_eq!(flagged["overwrote"]["restored"], false);
    f.invoke(
        "core_restore",
        json!({ "vault": id, "change": flagged["id"] }),
    )?;
    let text = std::fs::read_to_string(&inbox)?;
    assert!(
        text.contains("- [ ] Mine\n") && text.contains("- [ ] Theirs\n"),
        "{text}"
    );
    vaults.close(&id)?;
    Ok(())
}

#[test]
fn r_3_10_31_complete_takes_an_outcome() -> TestResult {
    // R-3.10.31, R-3.1.71: the op's `outcome` goes through the bridge as JavaScript sends it.
    let f = Fixture::new()?;
    let id = f.open()?;
    let inbox = f.root.join("Inbox.md");
    let note = f.invoke("core_read_note", json!({ "vault": id, "path": "Inbox.md" }))?;
    f.invoke(
        "core_apply_ops",
        json!({ "vault": id, "ops": [{ "kind": "write_note", "vault": id, "path": "Inbox.md", "expected": note["hash"], "text": "# Inbox\n- [ ] Which? @id(t-ask1)\n- [ ] Wait @blocked-by(t-ask1)\n" }] }),
    )?;
    let task = json!({ "vault": id, "path": "Inbox.md", "line": 2, "id": "t-ask1" });
    f.invoke(
        "core_apply_ops",
        json!({ "vault": id, "ops": [{ "kind": "complete", "task": task, "outcome": "Yes, see [[Inbox]]" }] }),
    )?;
    let text = std::fs::read_to_string(&inbox)?;
    assert!(text.contains("\n  Outcome: Yes, see [[Inbox]]\n"), "{text}");
    let waiting = f.invoke(
        "core_get_task",
        json!({ "task": { "vault": id, "path": "Inbox.md", "line": 4, "id": null } }),
    )?;
    assert_eq!(waiting["answers"][0]["outcome"], "Yes, see [[Inbox]]");
    Ok(())
}

#[test]
fn r_3_10_33_agents_their_settings_and_the_feed_by_agent_cross_the_bridge() -> TestResult {
    // R-3.10.33, R-3.3.88, R-3.10.7: the Agents page's list, an agent's settings written into
    // `config.toml` as the app, and the Changes feed filtered by one actor.
    let f = Fixture::new()?;
    let id = f.open()?;
    let note = f.invoke("core_read_note", json!({ "vault": id, "path": "Inbox.md" }))?;
    f.invoke(
        "core_apply_ops",
        json!({ "vault": id, "ops": [{ "kind": "write_note", "vault": id, "path": "Inbox.md", "expected": note["hash"], "text": "# Inbox\n- [ ] Draft @assign(agent:claude)\n" }] }),
    )?;
    f.invoke(
        "core_set_agent",
        json!({ "vault": id, "name": "claude", "change": { "label": "Claude", "color": "teal", "claim": "unassigned" } }),
    )?;
    let config = std::fs::read_to_string(f.root.join(".allmend/config.toml"))?;
    assert!(
        config.ends_with(
            "[agents.claude]\nlabel = \"Claude\"\ncolor = \"teal\"\nclaim = \"unassigned\"\n"
        ),
        "{config}"
    );
    // `null` removes a key.
    f.invoke(
        "core_set_agent",
        json!({ "vault": id, "name": "claude", "change": { "color": null } }),
    )?;
    let agents = f.invoke("core_list_agents", json!({ "scope": { "kind": "all" } }))?;
    let claude = &agents[0];
    assert_eq!(claude["name"], "claude");
    assert_eq!(claude["label"], "Claude");
    assert_eq!(claude["color_set"], false);
    assert_eq!(claude["claim"], "unassigned");
    assert_eq!(claude["assigned"][0]["title"], "Draft");
    assert_eq!(claude["counts"]["assigned"], 1);
    assert_eq!(
        f.error_code(
            "core_set_agent",
            json!({ "vault": id, "name": "two words", "change": {} })
        ),
        Some(json!("invalid"))
    );
    // The settings were the app's changes; filtered by the app, only those and the note's.
    let by_app = f.invoke(
        "core_history",
        json!({ "scope": { "kind": "all" }, "filter": { "actor": "app" } }),
    )?;
    let by_app = by_app.as_array().cloned().unwrap_or_default();
    assert!(by_app.iter().all(|e| e["actor"] == "app"), "{by_app:?}");
    // Both edits of `config.toml` (the set and the `null` removal) are the app's; the other
    // app change to it is the vault's creation.
    let config_edits = by_app
        .iter()
        .filter(|e| {
            e["op"] == "modify"
                && e["paths"]
                    .as_array()
                    .is_some_and(|p| p.iter().any(|p| p == ".allmend/config.toml"))
        })
        .count();
    assert_eq!(config_edits, 2, "{by_app:?}");
    let by_claude = f.invoke(
        "core_history",
        json!({ "scope": { "kind": "all" }, "filter": { "actor": "agent:claude" } }),
    )?;
    assert_eq!(by_claude, json!([]));
    Ok(())
}

// R-3.6.28: the desktop app opens the folder named on its command line.
#[test]
fn r_3_6_28_the_folder_argument_is_the_first_non_flag_argument() {
    let args = |a: &[&str]| a.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        vault_app::folder_argument(args(&["allmend-app", "/home/me/Notes"])),
        Some("/home/me/Notes".into())
    );
    assert_eq!(
        vault_app::folder_argument(args(&["allmend-app", "--flag", "/v"])),
        Some("/v".into())
    );
    assert_eq!(vault_app::folder_argument(args(&["allmend-app"])), None);
}

// R-3.6.28: an argument that is not valid UTF-8 leaves the app without a vault; it never
// stops the app.
#[cfg(unix)]
#[test]
fn r_3_6_28_a_folder_argument_that_is_not_utf8_opens_nothing() -> TestResult {
    use std::os::unix::ffi::OsStringExt as _;
    let f = Fixture::new()?;
    let raw = std::ffi::OsString::from_vec(b"/home/me/Notizen\xff".to_vec());
    assert_eq!(
        vault_app::folder_argument([std::ffi::OsString::from("allmend-app"), raw.clone()]),
        Some(raw.clone().into())
    );
    vault_app::open_argument(
        f.app.handle(),
        [std::ffi::OsString::from("allmend-app"), raw],
    );
    assert_eq!(f.invoke("core_list_vaults", json!({}))?, json!([]));
    Ok(())
}

#[test]
fn r_3_6_28_open_argument_opens_the_folder_or_leaves_the_app_without_one() -> TestResult {
    let f = Fixture::new()?;
    let handle = f.app.handle();
    vault_app::open_argument(
        handle,
        ["allmend-app".to_owned(), "/no/such/folder".to_owned()],
    );
    assert_eq!(f.invoke("core_list_vaults", json!({}))?, json!([]));
    vault_app::open_argument(
        handle,
        ["allmend-app".to_owned(), f.root.display().to_string()],
    );
    assert_eq!(
        f.invoke("core_list_vaults", json!({}))?[0]["name"],
        "Personal"
    );
    Ok(())
}

#[test]
fn r_3_6_146_a_vault_the_command_line_creates_gets_starters_in_the_ui_language() -> TestResult {
    // R-3.6.28, R-3.6.146, R-3.3.3: a command-line folder in no vault becomes one with the
    // starter templates in the UI's language, not always English.
    let f = Fixture::new()?;
    vault_app::open_argument_in(
        f.app.handle(),
        ["allmend-app".to_owned(), f.root.display().to_string()],
        "de-CH",
    );
    assert_eq!(
        f.invoke("core_list_vaults", json!({}))?[0]["name"],
        "Personal"
    );
    assert!(f.root.join("templates/Sitzungsnotizen.md").is_file());
    assert!(!f.root.join("templates/Meeting notes.md").exists());
    assert_eq!(std::fs::read_dir(f.root.join("templates"))?.count(), 8);
    Ok(())
}

/// The command names the UI calls (`CORE_COMMANDS` in `app/src/core/tauri.ts`).
fn ui_core_commands() -> Vec<String> {
    let source = include_str!("../../src/core/tauri.ts");
    let start = source
        .find("export const CORE_COMMANDS = {")
        .unwrap_or_else(|| panic!("CORE_COMMANDS is in tauri.ts"));
    let block = &source[start..];
    let block = &block[..block.find("} as const").unwrap_or(block.len())];
    block
        .split('"')
        .filter(|s| s.starts_with("core_"))
        .map(str::to_owned)
        .collect()
}

/// The shell command names the UI's platform adapter calls (`SHELL_COMMANDS` in
/// `app/src/platform/tauri.ts`): every quoted value in that object.
fn ui_shell_commands() -> Vec<String> {
    ui_command_object("SHELL_COMMANDS")
}

/// Every quoted value in the object `export const <name> = { … } as const` of
/// `app/src/platform/tauri.ts`.
fn ui_command_object(name: &str) -> Vec<String> {
    quoted_in(
        include_str!("../../src/platform/tauri.ts"),
        "tauri.ts",
        name,
        "{",
        "}",
    )
}

/// Every quoted value in `export const <name> = <open> … <close> as const` of `source` (the
/// file `file` in app/src/platform/).
fn quoted_in(source: &str, file: &str, name: &str, open: &str, close: &str) -> Vec<String> {
    let start = source
        .find(&format!("export const {name} = {open}"))
        .unwrap_or_else(|| panic!("{name} is in platform/{file}"));
    let block = &source[start..];
    let block = &block[..block
        .find(&format!("{close} as const"))
        .unwrap_or(block.len())];
    block
        .split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_owned)
        .collect()
}

/// The shell's account and sync commands' sources, without their tests: where every
/// `AccountsError` is made.
const ACCOUNTS_SOURCES: [&str; 5] = [
    include_str!("../src/accounts/mod.rs"),
    include_str!("../src/accounts/server.rs"),
    include_str!("../src/accounts/tls.rs"),
    include_str!("../src/sync/mod.rs"),
    include_str!("../src/sync/status.rs"),
];

/// The codes the account and sync commands make: the literal first argument of every
/// `AccountsError::new(…)` and `error(…)` outside the tests.
fn accounts_codes_made() -> std::collections::BTreeSet<String> {
    let mut codes = std::collections::BTreeSet::new();
    for source in ACCOUNTS_SOURCES {
        let source = &source[..source.find("#[cfg(test)]").unwrap_or(source.len())];
        let made = source
            .match_indices("AccountsError::new(")
            .map(|(at, _)| at);
        let helper = source
            .match_indices("error(")
            .map(|(at, _)| at)
            .filter(|&at| {
                // `error(…)`, not `io_error(…)` or `core_error(…)`, which take no literal code.
                !source[..at]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_alphanumeric() || c == '_')
            });
        for at in made.chain(helper) {
            let rest = source[at..]
                .split_once('(')
                .map_or("", |(_, r)| r)
                .trim_start();
            if let Some(literal) = rest.strip_prefix('"') {
                codes.insert(literal[..literal.find('"').unwrap_or(0)].to_owned());
            }
        }
    }
    codes
}

// R-3.4.32 to R-3.4.34: every account and sync command the UI's adapter calls (`ACCOUNT_COMMANDS`
// in app/src/platform/accounts.ts) is registered, and the UI knows every code the shell refuses
// with (`ACCOUNTS_ERROR_CODES`): a code it doesn't know is `internal`, reported as a bug and
// worded "Something went wrong".
#[test]
fn every_account_command_the_ui_calls_is_registered_and_its_codes_known() {
    let accounts_ts = include_str!("../../src/platform/accounts.ts");
    let names = quoted_in(accounts_ts, "accounts.ts", "ACCOUNT_COMMANDS", "{", "}");
    // 15 with `sync_people` (app sync step 7, R-3.6.23: who is who in a vault on a server); 21
    // with the hosting commands (task app-sync/20: finding a server, its info, accepting an
    // invite, the Server page and a vault's history archive; R-3.8.22, R-3.6.174, R-3.6.175); 25
    // with the agent tokens (task app-sync/17: list, revoke, issue and forget a local agent's own
    // token; R-3.4.36, R-3.8.7); 26 with giving an agent the access it had back when Connect is
    // cancelled (R-3.6.78, assumed 2026-12-23); 27 with Connect by URL issuing a cloud agent's
    // token shown once (task app-sync/36, R-3.6.78, owner 2026-12-25); 31 with the operator's
    // controls on the desktop Server page (task app-sync/41: the role, the sign-up choice,
    // disabling and removing an account; R-3.6.175, R-3.8.23); 32 with checking the folder a
    // New vault goes into (task open-vaults-and-unknown-projects/02, R-3.4.34); 35 with a
    // vault's invites, inviting and revoking (task open-vaults-and-unknown-projects/06, R-3.8.8).
    assert_eq!(names.len(), 35, "{names:?}");
    for name in &names {
        assert!(
            name.starts_with("accounts_") || name.starts_with("sync_"),
            "{name}"
        );
        assert!(
            registered(name),
            "{name} is not in the shell's invoke handler"
        );
    }
    let known: std::collections::BTreeSet<String> =
        quoted_in(accounts_ts, "accounts.ts", "ACCOUNTS_ERROR_CODES", "[", "]")
            .into_iter()
            .collect();
    assert_eq!(known, accounts_codes_made());
}

/// The names in the shell's invoke handler (`generate_handler!` in `src/lib.rs`).
fn registered(name: &str) -> bool {
    let handlers = include_str!("../src/lib.rs");
    let handlers = &handlers[handlers.find("generate_handler![").unwrap_or(0)..];
    handlers.contains(&format!("::{name},"))
}

// R-3.6.75: every connect command the UI's adapter calls (`AGENT_COMMANDS`) is registered.
#[test]
fn every_agent_command_the_ui_calls_is_registered() {
    let names = ui_command_object("AGENT_COMMANDS");
    assert_eq!(names.len(), 17, "{names:?}"); // R-3.6.75 to R-3.6.81, R-3.3.93 (the sandbox check), R-3.6.87
    for name in &names {
        assert!(name.starts_with("agents_"), "{name}");
        assert!(
            registered(name),
            "{name} is not in the shell's invoke handler"
        );
    }
}

// R-3.6.35, R-3.10.13: the shell registers every shell command the UI's platform adapter calls,
// with the argument names it sends; `reportError` swallows its failures, so a rename would
// otherwise stop error reports without a sign.
#[test]
fn every_shell_command_the_ui_calls_is_registered() -> TestResult {
    let f = Fixture::new()?;
    let names = ui_shell_commands();
    for expected in [
        "app_info",
        "pick_vault_folder",
        "report_client_error",
        "core_open_file",
        "open_web_link",
    ] {
        assert!(names.iter().any(|n| n == expected), "{expected}: {names:?}");
    }
    for name in &names {
        assert!(
            registered(name),
            "{name} is not in the shell's invoke handler"
        );
    }
    // Invoked with the arguments the adapter sends (the folder picker would show a dialog).
    assert!(f.call("app_info", json!({})).is_ok());
    f.invoke(
        "report_client_error",
        json!({ "code": "notFound", "operation": "readNote", "detail": "expected" }),
    )?;
    assert_eq!(
        f.error_code(
            "core_open_file",
            json!({ "vault": "/no/such/vault", "path": "a.pdf" })
        ),
        Some(json!("notFound"))
    );
    Ok(())
}

// R-3.10.2: the shell registers every command the UI calls; a name renamed or added on one side
// only fails here instead of at runtime.
#[test]
fn every_command_the_ui_calls_is_registered() -> TestResult {
    let f = Fixture::new()?;
    let names = ui_core_commands();
    assert!(names.len() >= 20, "{names:?}");
    let unknown = |name: &str| match f.call(name, json!({})) {
        Err(Value::String(message)) => message.contains("not found") && message.contains(name),
        _ => false,
    };
    assert!(
        unknown("core_no_such_command"),
        "an unregistered name is refused as one"
    );
    for name in &names {
        assert!(!unknown(name), "{name} is not registered by the shell");
    }
    Ok(())
}

// R-3.10.45, R-3.10.46, R-3.6.124: the people list's commands cross the bridge with the
// argument names `app/src/core/tauri.ts` sends (`handle`/`label` as `null` too), each write is
// the app's in history, and the scope `all` lists one vault after the other.
#[test]
fn r_3_10_46_the_people_commands_cross_the_bridge_as_the_app() -> TestResult {
    let f = Fixture::new()?;
    let first = f.open()?;
    let other = second_vault(&f, "Team")?;
    let second = f.open_folder(&other)?;
    assert_eq!(
        f.invoke(
            "core_default_person_handle",
            json!({ "vault": first, "name": "Lee Chen" })
        )?,
        json!("lee-chen")
    );
    assert_eq!(
        f.invoke(
            "core_add_person",
            json!({ "vault": first, "name": "Lee Chen", "handle": null })
        )?,
        json!("lee-chen")
    );
    assert_eq!(
        f.invoke(
            "core_add_person",
            json!({ "vault": second, "name": "Sam", "handle": "sam" })
        )?,
        json!("sam")
    );
    f.invoke(
        "core_set_person",
        json!({ "vault": first, "handle": "lee-chen", "name": "Lee C." }),
    )?;
    let file = f.invoke("core_people_file", json!({ "vault": first }))?;
    assert_eq!(file["vault"], json!(first));
    assert_eq!(file["synced"], false);
    assert_eq!(
        file["collaborators"],
        json!([{ "handle": "lee-chen", "name": "Lee C.", "open_tasks": 0 }])
    );
    let people = f.invoke("core_people", json!({ "scope": { "kind": "all" } }))?;
    let listed: Vec<(String, String)> = people.as_array().map_or_else(Vec::new, |a| {
        a.iter()
            .map(|p| {
                (
                    p["vault"].as_str().unwrap_or_default().to_owned(),
                    p["handle"].as_str().unwrap_or_default().to_owned(),
                )
            })
            .collect()
    });
    assert!(
        listed.contains(&(first.clone(), "lee-chen".to_owned())),
        "{listed:?}"
    );
    assert!(
        listed.contains(&(second.clone(), "sam".to_owned())),
        "{listed:?}"
    );
    // One vault after the other: every entry of the first vault before any of the second.
    let last_first = listed.iter().rposition(|(v, _)| *v == first);
    let first_second = listed.iter().position(|(v, _)| *v == second);
    assert!(last_first < first_second, "{listed:?}");
    f.invoke(
        "core_remove_person",
        json!({ "vault": second, "handle": "sam" }),
    )?;
    let file = f.invoke("core_people_file", json!({ "vault": second }))?;
    assert_eq!(file["collaborators"], json!([]));
    // Lee added and renamed, Sam added and removed: each the app's.
    let members = actors_on(&f, ".allmend/members.json")?;
    assert!(members.len() >= 4, "{members:?}");
    assert!(members.iter().all(|a| a == "app"), "{members:?}");
    Ok(())
}

/// The actor of every change in history that touches a path starting with `path`.
fn actors_on(f: &Fixture, path: &str) -> Result<Vec<Value>, String> {
    let changes = f.invoke(
        "core_history",
        json!({ "scope": { "kind": "all" }, "filter": {} }),
    )?;
    Ok(changes.as_array().map_or_else(Vec::new, |a| {
        a.iter()
            .filter(|e| {
                e["paths"].as_array().is_some_and(|p| {
                    p.iter()
                        .any(|p| p.as_str().is_some_and(|p| p.starts_with(path)))
                })
            })
            .map(|e| e["actor"].clone())
            .collect()
    }))
}

// R-3.10.46, R-3.6.124: Connect's record of an agent (`label` as `null` too) and "Start a new
// list" cross the bridge as the app; a damaged file is refused with its refusal.
#[test]
fn r_3_10_46_register_agent_and_set_aside_cross_the_bridge_as_the_app() -> TestResult {
    let f = Fixture::new()?;
    let first = f.open()?;
    assert_eq!(
        f.invoke(
            "core_register_agent",
            json!({ "vault": first, "name": "claude", "label": null })
        )?,
        json!(true)
    );
    assert_eq!(
        f.invoke(
            "core_register_agent",
            json!({ "vault": first, "name": "claude", "label": "Claude Code" })
        )?,
        json!(false)
    );
    let config = std::fs::read_to_string(f.root.join(".allmend/config.toml"))?;
    assert!(
        config.ends_with("[agents.claude]\nclaim = \"assigned\"\n"),
        "{config}"
    );
    // A damaged file: refused with its refusal, then set aside.
    std::fs::write(f.root.join(".allmend/members.json"), "{ not json")?;
    let refused = f
        .call(
            "core_add_person",
            json!({ "vault": first, "name": "Mia", "handle": null }),
        )
        .err()
        .ok_or("a damaged file is refused")?;
    assert_eq!(refused["code"], "invalid");
    assert_eq!(refused["refusal"], json!({ "kind": "damagedMembersFile" }));
    let aside = f.invoke("core_set_aside_members_file", json!({ "vault": first }))?;
    let aside = aside.as_str().ok_or("the path set aside")?;
    assert!(
        aside.starts_with(".allmend/members.json.damaged-"),
        "{aside}"
    );
    assert_eq!(std::fs::read_to_string(f.root.join(aside))?, "{ not json");
    // The set aside is the app's; the damaged file written above the one outside write.
    let members = actors_on(&f, ".allmend/members.json")?;
    assert_eq!(
        members.iter().filter(|a| *a != "app").collect::<Vec<_>>(),
        [&json!("external")],
        "{members:?}"
    );
    assert!(members.iter().any(|a| a == "app"), "{members:?}");
    let configs = actors_on(&f, ".allmend/config.toml")?;
    assert!(configs.iter().all(|a| a == "app"), "{configs:?}");
    Ok(())
}

/// The fixture vault copied into a second folder next to the first.
/// A copy of the test vault beside the fixture's, named by its real path, as the app records an
/// open vault's folder (on macOS a temporary folder's `/var` is `/private/var`, found on the first
/// macOS gate run, 2026-12-11; elsewhere the same path).
fn second_vault(f: &Fixture, name: &str) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    let root = f.root.with_file_name(name);
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/test/e2e/vault"),
        &root,
    )?;
    Ok(std::fs::canonicalize(root)?)
}

// R-3.7.15: the capture preview matches `#Name` against the vault the capture is for (the first
// open vault when none is named), so a project only the second vault has is found there, not
// offered as new; an unknown vault is not found.
#[test]
fn r_3_7_15_the_capture_preview_reads_the_vault_it_is_for() -> TestResult {
    let f = Fixture::new()?;
    f.open()?;
    let other = second_vault(&f, "Team")?;
    std::fs::create_dir_all(other.join("projects/Garage"))?;
    // Marked, as every project is (R-3.1.36).
    std::fs::write(
        other.join("projects/Garage/index.md"),
        "---\ntype: project\n---\n# Garage\n",
    )?;
    let second = f.open_folder(&other)?;
    let args = |vault: Value| json!({ "text": "Fix the door #Garage", "ignored": [], "locale": "en-US", "vault": vault });
    let preview = f.invoke("core_capture_preview", args(json!(second)))?;
    assert_eq!(preview["project"]["exists"], true);
    assert_eq!(preview["project"]["key"], "garage");
    let first = f.invoke("core_capture_preview", args(Value::Null))?;
    assert_eq!(first["project"]["exists"], false);
    assert_eq!(
        f.error_code("core_capture_preview", args(json!("nope"))),
        Some(json!("notFound"))
    );
    Ok(())
}

// 06-ux "All vaults" and the scope of every read: one vault's scope reads only that vault, an
// unknown vault is not found, and the merged lists combine both vaults.
#[test]
fn scopes_read_one_vault_or_merge_all() -> TestResult {
    let f = Fixture::new()?;
    let first = f.open()?;
    let other = second_vault(&f, "Team")?;
    let second = f.open_folder(&other)?;
    assert_ne!(first, second);
    let inbox = json!({ "kind": "builtin", "view": "inbox" });
    let vaults_of = |result: &Value| -> Vec<String> {
        let mut v: Vec<String> = result["tasks"].as_array().map_or_else(Vec::new, |t| {
            t.iter()
                .filter_map(|x| x["vault"].as_str().map(str::to_owned))
                .collect()
        });
        v.sort();
        v.dedup();
        v
    };
    let one = f.invoke(
        "core_query_tasks",
        json!({ "scope": { "kind": "vault", "vault": second }, "query": inbox }),
    )?;
    assert_eq!(vaults_of(&one), std::slice::from_ref(&second));
    let all = f.invoke(
        "core_query_tasks",
        json!({ "scope": { "kind": "all" }, "query": inbox }),
    )?;
    let mut both = vec![first.clone(), second.clone()];
    both.sort();
    assert_eq!(vaults_of(&all), both);
    assert_eq!(
        titles(&all).len(),
        2 * titles(&one).len(),
        "both vaults' inboxes"
    );
    assert_eq!(
        f.error_code(
            "core_query_tasks",
            json!({ "scope": { "kind": "vault", "vault": "nope" }, "query": inbox })
        ),
        Some(json!("notFound"))
    );
    // The same assignee in both vaults is listed once.
    assert_eq!(
        f.invoke("core_list_assignees", json!({ "scope": { "kind": "all" } }))?,
        json!(["sam"])
    );
    // The newest change across both vaults comes first; the limit keeps only it.
    f.invoke(
        "core_capture",
        json!({ "request": { "vault": first, "text": "Older", "ignored": [], "locale": "en-US" } }),
    )?;
    std::thread::sleep(Duration::from_millis(20));
    f.invoke("core_capture", json!({ "request": { "vault": second, "text": "Newer", "ignored": [], "locale": "en-US" } }))?;
    let newest = f.invoke(
        "core_history",
        json!({ "scope": { "kind": "all" }, "filter": { "limit": 1 } }),
    )?;
    assert_eq!(newest.as_array().map(Vec::len), Some(1));
    assert_eq!(newest[0]["vault"], json!(second));
    // Capture preview uses the first vault opened.
    assert!(
        f.invoke(
            "core_capture_preview",
            json!({ "text": "x", "ignored": [], "locale": "en-US" })
        )
        .is_ok()
    );
    Ok(())
}

// R-3.6.23, R-3.10.5 (2026-12-09: lean reads for several large vaults): the sidebar's count and
// a limited suggestion list cross the bridge over one vault and over all of them.
#[test]
fn several_vaults_answer_the_unreviewed_count_and_a_limited_suggestion_list() -> TestResult {
    let f = Fixture::new()?;
    let first = f.open()?;
    let other = second_vault(&f, "Team")?;
    let second = f.open_folder(&other)?;
    f.invoke(
        "core_capture",
        json!({ "request": { "vault": second, "text": "Newer", "ignored": [], "locale": "en-US" } }),
    )?;
    // The sidebar's count of unreviewed changes (R-3.6.23; 2026-12-09: a count, not a page of
    // the feed per vault): what the feed's unreviewed filter lists, over the scope.
    for scope in [
        json!({ "kind": "all" }),
        json!({ "kind": "vault", "vault": second }),
    ] {
        let listed = f.invoke(
            "core_history",
            json!({ "scope": scope, "filter": { "unreviewed": true } }),
        )?;
        assert_eq!(
            f.invoke("core_history_unreviewed_count", json!({ "scope": scope }))?,
            json!(listed.as_array().map_or(0, Vec::len))
        );
    }
    assert_eq!(
        f.error_code(
            "core_history_unreviewed_count",
            json!({ "scope": { "kind": "vault", "vault": "nope" } })
        ),
        Some(json!("notFound"))
    );
    // Suggestions across both vaults are the first vault's, then the second's (R-3.2.24), the
    // vaults read at once; a limit keeps the whole answer's first hits.
    let suggest = |limit: Value| {
        f.invoke(
            "core_suggest",
            json!({ "scope": { "kind": "all" }, "text": "Inbox", "kinds": ["notes", "headings"], "limit": limit }),
        )
    };
    let whole = suggest(Value::Null)?;
    let whole = whole.as_array().cloned().unwrap_or_default();
    let in_vault: Vec<&str> = whole.iter().filter_map(|h| h["vault"].as_str()).collect();
    let split = in_vault
        .iter()
        .position(|v| *v == second)
        .unwrap_or(in_vault.len());
    assert!(split > 0 && split < in_vault.len(), "{in_vault:?}");
    assert!(in_vault[..split].iter().all(|v| *v == first));
    assert!(in_vault[split..].iter().all(|v| *v == second));
    for limit in [1, split, split + 1] {
        assert_eq!(suggest(json!(limit))?, json!(whole[..limit]));
    }
    Ok(())
}

// A closed vault's watcher stops: an edit after closing sends no event and writes no history.
#[test]
fn closing_a_vault_stops_its_watcher() -> TestResult {
    let f = Fixture::new()?;
    let (tx, rx) = mpsc::channel();
    f.app.listen_any(vault_app::core::CORE_EVENT, move |event| {
        let _ = tx.send(event.payload().to_owned());
    });
    let vaults = f.app.state::<Vaults>();
    let id = vaults
        .open(&f.root, Some(f.app.handle().clone()))?
        .id
        .clone();
    vaults.close(&id)?;
    // Whatever the watcher reported before the close is drained first.
    while rx.recv_timeout(Duration::from_millis(300)).is_ok() {}
    let log = f.root.join(".allmend/local/history/log.jsonl");
    let before = std::fs::read_to_string(&log).unwrap_or_default();
    let inbox = f.root.join("Inbox.md");
    std::fs::write(
        &inbox,
        format!("{}- [ ] After closing\n", std::fs::read_to_string(&inbox)?),
    )?;
    assert!(
        rx.recv_timeout(Duration::from_secs(2)).is_err(),
        "no event for a closed vault"
    );
    assert_eq!(
        std::fs::read_to_string(&log).unwrap_or_default(),
        before,
        "no history for a closed vault"
    );
    Ok(())
}

// R-3.1.62, R-3.6.32: an app session reads local times and counts days in the device's zone,
// not the vault's `timezone`; a vault in another zone than the device's tells the two apart.
#[test]
fn an_app_session_takes_its_zone_from_the_device() -> TestResult {
    let f = Fixture::new()?;
    let vaults = f.app.state::<Vaults>();
    let open = vaults.open::<MockRuntime>(&f.root, None)?;
    vaults.close(&open.id)?;
    drop(open);
    let path = f.root.join(".allmend/config.toml");
    let config = std::fs::read_to_string(&path)?;
    assert!(config.contains("timezone = \"UTC\""), "{config}");
    std::fs::write(
        &path,
        config.replace("timezone = \"UTC\"", "timezone = \"Pacific/Kiritimati\""),
    )?;
    let open = vaults.open::<MockRuntime>(&f.root, None)?;
    let session = open.session();
    assert_eq!(session.vault().config().timezone, "Pacific/Kiritimati");
    assert_eq!(session.zone(), jiff::tz::TimeZone::system());
    Ok(())
}

// R-3.10.1: when the watcher reports a failed check, the shell re-reads the whole vault, so a
// change it recorded but never reported still reaches the session, and the UI hears about it.
#[test]
fn a_failed_watcher_check_reloads_the_vault() -> TestResult {
    let f = Fixture::new()?;
    let vaults = f.app.state::<Vaults>();
    let open = vaults.open::<MockRuntime>(&f.root, None)?;
    let inbox = f.root.join("Inbox.md");
    std::fs::write(
        &inbox,
        format!(
            "{}- [ ] Seen after a failed check\n",
            std::fs::read_to_string(&inbox)?
        ),
    )?;
    let (paths, log) = logged(|| {
        vault_app::core::take_in(
            &open,
            vec![vault_core::vault::WatchEvent::Error(
                "history append failed".into(),
            )],
        )
    });
    let paths = paths.unwrap_or_default();
    // The one error log this failure path writes (E9).
    let errors = test_support::error_log_lines(&log);
    assert_eq!(errors.len(), 1, "{log}");
    assert!(
        errors[0].contains("checking outside changes failed"),
        "{log}"
    );
    assert!(paths.iter().any(|p| p.as_str() == "Inbox.md"), "{paths:?}");
    let tasks = f.invoke(
        "core_query_tasks",
        json!({ "scope": { "kind": "all" }, "query": { "kind": "builtin", "view": "inbox" } }),
    )?;
    assert!(titles(&tasks).contains(&"Seen after a failed check".to_owned()));
    // A batch with nothing in it reports nothing.
    assert_eq!(vault_app::core::take_in(&open, Vec::new()), None);
    vaults.close(&open.id)?;
    Ok(())
}

// R-3.6.33, R-3.6.28: the startup opens run off the main thread (they index whole vaults), and
// the UI's list of vaults waits for them, so it still lists the remembered folders, then the
// command-line folder, at once.
#[test]
fn startup_opens_run_on_a_worker_and_the_list_waits_for_them() -> TestResult {
    let f = Fixture::new()?;
    let state = tempfile::tempdir()?;
    let file = state.path().join("mounts.json");
    let team_root = second_vault(&f, "Team")?;
    std::fs::create_dir_all(team_root.join(".allmend"))?;
    std::fs::write(
        &file,
        serde_json::to_string(&json!({ "folders": [team_root] }))?,
    )?;
    let (release, gate) = mpsc::channel::<()>();
    let args = vec![
        std::ffi::OsString::from("allmend-app"),
        f.root.clone().into_os_string(),
    ];
    let worker = vault_app::start_vaults(f.app.handle(), move |handle| {
        // Held until the test has asked for the list: the opens are still running then.
        let _ = gate.recv_timeout(Duration::from_secs(5));
        let vaults = handle.state::<Vaults>();
        vaults.remember_in(file);
        vaults.restore(Some(handle));
        vault_app::open_argument(handle, args);
    });
    let listing = std::thread::spawn({
        let handle = f.app.handle().clone();
        move || {
            handle
                .state::<Vaults>()
                .listed()
                .iter()
                .map(|v| v.id.clone())
                .collect::<Vec<_>>()
        }
    });
    std::thread::sleep(Duration::from_millis(50));
    assert!(
        !listing.is_finished(),
        "the list waits for the startup opens"
    );
    release.send(())?;
    worker.join().map_err(|_| "the startup opens panicked")?;
    let ids = listing.join().map_err(|_| "listing panicked")?;
    let canonical = |p: &Path| p.canonicalize().map(|c| c.display().to_string());
    assert_eq!(ids, [canonical(&team_root)?, canonical(&f.root)?]);
    assert_eq!(
        f.invoke("core_list_vaults", json!({}))?
            .as_array()
            .map(Vec::len),
        Some(2)
    );
    for id in ids {
        f.app.state::<Vaults>().close(&id)?;
    }
    Ok(())
}

// R-3.6.33: opens and closes that run at once (the commands are async) never forget a mount or
// leave the remembered list half-written: it always ends as the open vaults.
#[test]
fn concurrent_opens_and_closes_remember_the_open_vaults() -> TestResult {
    let f = Fixture::new()?;
    let state = tempfile::tempdir()?;
    let file = state.path().join("mounts.json");
    let vaults = f.app.state::<Vaults>();
    vaults.remember_in(file.clone());
    let mut roots = Vec::new();
    for n in 0..6 {
        let root = second_vault(&f, &format!("V{n}"))?;
        std::fs::create_dir_all(root.join(".allmend"))?;
        roots.push(root);
    }
    std::thread::scope(|scope| {
        for root in &roots {
            let handle = f.app.handle().clone();
            scope.spawn(move || {
                let vaults = handle.state::<Vaults>();
                let open = vaults
                    .open::<MockRuntime>(root, None)
                    .unwrap_or_else(|e| panic!("{e:?}"));
                // Every other one is closed again at once.
                if root.ends_with("V1") || root.ends_with("V3") || root.ends_with("V5") {
                    vaults.close(&open.id).unwrap_or_else(|e| panic!("{e:?}"));
                }
            });
        }
    });
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file)?)?;
    let mut remembered: Vec<String> = saved["folders"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    remembered.sort();
    let mut open: Vec<String> = vaults.listed().iter().map(|v| v.id.clone()).collect();
    open.sort();
    assert_eq!(open.len(), 3, "{open:?}");
    assert_eq!(remembered, open);
    assert!(!file.with_extension("json.tmp").exists());
    for id in open {
        vaults.close(&id)?;
    }
    Ok(())
}

// R-3.6.34: the webview opens only folders the user gave the shell; any other path is refused
// before anything is read or written there.
#[test]
fn r_3_6_34_the_webview_opens_only_folders_the_user_gave() -> TestResult {
    let f = Fixture::new()?;
    assert_eq!(
        f.error_code("core_open_vault", json!({ "folder": f.root })),
        Some(json!("invalid"))
    );
    assert!(!f.root.join(".allmend").exists(), "nothing written");
    assert_eq!(f.invoke("core_list_vaults", json!({}))?, json!([]));
    // A missing folder is still not found, granted or not.
    assert_eq!(
        f.error_code("core_open_vault", json!({ "folder": "/no/such/folder" })),
        Some(json!("notFound"))
    );
    // Granted by the dialog or the command line (here: directly), it opens.
    f.open()?;
    // The command-line folder is granted too, so the UI can open it again after closing it.
    let other = second_vault(&f, "Team")?;
    vault_app::open_argument(
        f.app.handle(),
        ["allmend-app".to_owned(), other.display().to_string()],
    );
    let team = f.invoke("core_list_vaults", json!({}))?[1]["id"].clone();
    f.invoke("core_close_vault", json!({ "vault": team }))?;
    f.invoke("core_open_vault", json!({ "folder": other }))?;
    Ok(())
}

// R-3.6.28: regression, opening a folder inside an open vault initialised a second vault in it
// (its own .allmend/, Inbox.md and views/), whose files then showed up in the first vault too.
#[test]
fn r_3_6_28_a_folder_inside_a_vault_opens_that_vault() -> TestResult {
    let f = Fixture::new()?;
    let id = f.open()?;
    let inner = f.root.join("projects");
    assert!(inner.is_dir());
    assert_eq!(f.open_folder(&inner)?, id, "the enclosing vault");
    assert!(!inner.join(".allmend").exists(), "no nested vault");
    assert!(!inner.join("Inbox.md").exists());
    assert_eq!(
        f.invoke("core_list_vaults", json!({}))?
            .as_array()
            .map(Vec::len),
        Some(1)
    );
    // Also when the enclosing vault is not open yet: the vault opens, not a new one inside it.
    f.invoke("core_close_vault", json!({ "vault": id }))?;
    assert_eq!(f.open_folder(&inner)?, id);
    assert!(!inner.join(".allmend").exists());
    Ok(())
}

// R-3.6.28: a plain folder that holds an open vault is not made a vault around it.
#[test]
fn r_3_6_28_a_folder_around_an_open_vault_is_refused() -> TestResult {
    let f = Fixture::new()?;
    f.open()?;
    let around = f
        .root
        .parent()
        .ok_or("the fixture has a parent")?
        .to_path_buf();
    f.app.state::<Vaults>().grant(&around);
    assert_eq!(
        f.error_code("core_open_vault", json!({ "folder": around })),
        Some(json!("invalid"))
    );
    assert!(!around.join(".allmend").exists());
    Ok(())
}

// R-3.6.28 (docs/decisions/2026-11-27-review-answers-attachments-named-as-notes-pasting-text-neste.md):
// regression, a plain folder holding a vault that isn't open became a vault around it, which
// then indexed and wrote the inner vault's notes too.
#[test]
fn r_3_6_28_a_folder_around_a_closed_vault_is_refused() -> TestResult {
    let f = Fixture::new()?;
    let around = tempfile::tempdir()?;
    let inner = around.path().join("Work/team");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/test/e2e/vault"),
        &inner,
    )?;
    // Made a vault, then closed: it isn't open when the folder around it is opened.
    let id = f.open_folder(&inner)?;
    f.invoke("core_close_vault", json!({ "vault": id }))?;
    assert!(inner.join(".allmend").is_dir());
    f.app.state::<Vaults>().grant(around.path());
    assert_eq!(
        f.error_code("core_open_vault", json!({ "folder": around.path() })),
        Some(json!("invalid"))
    );
    assert!(!around.path().join(".allmend").exists(), "not initialised");
    assert!(!around.path().join("Inbox.md").exists());
    // A plain folder with no vault in it still becomes one.
    let plain = tempfile::tempdir()?;
    std::fs::create_dir_all(plain.path().join("a/b"))?;
    f.app.state::<Vaults>().grant(plain.path());
    f.invoke("core_open_vault", json!({ "folder": plain.path() }))?;
    assert!(plain.path().join(".allmend").is_dir());
    Ok(())
}

// R-3.1.65 (docs/decisions/2026-11-28-new-vaults-write-their-statuses-in-the-creator-s-language-a-pr.md):
// a folder that becomes a vault gets the statuses the UI gives, in the user's language, written
// into its config; names a config could not hold create nothing; an existing vault keeps its own.
#[test]
fn r_3_1_65_a_new_vault_gets_the_ui_s_statuses() -> TestResult {
    let f = Fixture::new()?;
    let plain = tempfile::tempdir()?;
    f.app.state::<Vaults>().grant(plain.path());
    let bad = json!({ "folder": plain.path(), "statuses": ["Blockiert", "blockiert"] });
    assert_eq!(f.error_code("core_open_vault", bad), Some(json!("invalid")));
    assert!(!plain.path().join(".allmend/config.toml").exists());
    let german =
        json!({ "folder": plain.path(), "statuses": ["In Arbeit", "Blockiert", "Wartet"] });
    let summary = f.invoke("core_open_vault", german)?;
    assert_eq!(
        summary["statuses"],
        json!(["In Arbeit", "Blockiert", "Wartet"])
    );
    let config = std::fs::read_to_string(plain.path().join(".allmend/config.toml"))?;
    assert!(
        config.contains("statuses = [\"In Arbeit\", \"Blockiert\", \"Wartet\"]\n"),
        "{config}"
    );
    // An existing vault without the key, opened with names, keeps its config as it is.
    let existing = tempfile::tempdir()?;
    std::fs::create_dir_all(existing.path().join(".allmend"))?;
    let config = existing.path().join(".allmend/config.toml");
    std::fs::write(&config, "name = \"Old\"\n")?;
    f.app.state::<Vaults>().grant(existing.path());
    let french = json!({ "folder": existing.path(), "statuses": ["En cours"] });
    let summary = f.invoke("core_open_vault", french)?;
    assert_eq!(
        summary["statuses"],
        json!(["In progress", "Blocked", "Waiting"])
    );
    assert_eq!(std::fs::read_to_string(&config)?, "name = \"Old\"\n");
    Ok(())
}

// R-3.6.168: just before the app restarts into an update every open vault is stopped (its
// watcher no longer reports an outside edit) and stays remembered, so the next start opens it
// again.
#[test]
fn r_3_6_168_stopping_every_vault_for_an_update_keeps_them_remembered() -> TestResult {
    let f = Fixture::new()?;
    let state = tempfile::tempdir()?;
    let file = state.path().join("config/mounts.json");
    let vaults = f.app.state::<Vaults>();
    vaults.remember_in(file.clone());
    let id = f.open()?;
    let (tx, rx) = mpsc::channel();
    f.app.listen_any(vault_app::core::CORE_EVENT, move |event| {
        let _ = tx.send(event.payload().to_owned());
    });
    vaults.stop_all();
    // Whatever the watcher reported before it stopped (opening writes the vault's own files).
    while rx.try_recv().is_ok() {}
    let inbox = f.root.join("Inbox.md");
    std::fs::write(
        &inbox,
        format!(
            "{}- [ ] Written after the stop\n",
            std::fs::read_to_string(&inbox)?
        ),
    )?;
    // The watcher reports an outside edit within a second (r_3_6_20); a stopped one never does.
    assert!(
        rx.recv_timeout(Duration::from_secs(3)).is_err(),
        "a stopped vault's watcher reported a change"
    );
    let listed: Vec<String> = vaults.listed().iter().map(|v| v.id.clone()).collect();
    assert_eq!(listed, [id]);
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file)?)?;
    assert_eq!(saved["folders"], json!([f.root]), "{saved}");
    Ok(())
}

// R-3.6.33 (docs/decisions/2026-11-27-review-answers-attachments-named-as-notes-pasting-text-neste.md): the
// open folders are remembered on this device and reopened at the next start; a folder that
// can't be reached then (gone, or no longer a vault) stays remembered as unavailable, never
// initialised, until a retry opens it or the user closes it.
#[test]
fn r_3_6_33_mounted_folders_are_remembered_and_reopened() -> TestResult {
    let f = Fixture::new()?;
    let state = tempfile::tempdir()?;
    let file = state.path().join("config/mounts.json");
    let vaults = f.app.state::<Vaults>();
    vaults.remember_in(file.clone());
    let personal = f.open()?;
    let team_root = second_vault(&f, "Team")?;
    let team = f.open_folder(&team_root)?;
    let gone_root = second_vault(&f, "Gone")?;
    let gone = f.open_folder(&gone_root)?;
    let plain_root = second_vault(&f, "Plain")?;
    f.open_folder(&plain_root)?;
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file)?)?;
    assert_eq!(
        saved["folders"].as_array().map(Vec::len),
        Some(4),
        "{saved}"
    );
    f.invoke("core_close_vault", json!({ "vault": gone }))?;
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file)?)?;
    assert_eq!(
        saved["folders"].as_array().map(Vec::len),
        Some(3),
        "closing forgets it"
    );
    // The app quits (every watcher stops); before the next start one remembered folder is
    // deleted and another loses its .allmend/.
    for v in f
        .invoke("core_list_vaults", json!({}))?
        .as_array()
        .cloned()
        .unwrap_or_default()
    {
        vaults.close(v["id"].as_str().unwrap_or_default())?;
    }
    std::fs::write(
        &file,
        serde_json::to_string(&json!({ "folders": [team_root, plain_root, gone_root, f.root] }))?,
    )?;
    // "Gone" is on a drive that is unplugged: moved away, to come back later.
    let unplugged = gone_root.with_file_name("Unplugged");
    std::fs::rename(&gone_root, &unplugged)?;
    std::fs::remove_dir_all(plain_root.join(".allmend"))?;
    let next = Fixture::new()?;
    let restored = next.app.state::<Vaults>();
    restored.remember_in(file.clone());
    let opened = restored.restore::<MockRuntime>(None);
    let ids: Vec<&str> = opened.iter().map(|v| v.id.as_str()).collect();
    assert_eq!(ids, [team.as_str(), personal.as_str()], "in their order");
    assert!(
        !plain_root.join(".allmend").exists(),
        "never initialised again"
    );
    assert!(!gone_root.exists());
    // Both stay remembered, as unavailable (the expectation was "dropped" before the decision).
    assert_eq!(
        next.invoke("core_unavailable_vaults", json!({}))?,
        json!([plain_root, gone_root])
    );
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file)?)?;
    assert_eq!(
        saved["folders"].as_array().map(Vec::len),
        Some(4),
        "{saved}"
    );
    retry_and_close_unavailable(&next, &gone_root, &unplugged, &plain_root, &gone)?;
    next.invoke("core_close_vault", json!({ "vault": gone }))?;
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file)?)?;
    assert_eq!(
        saved["folders"].as_array().map(Vec::len),
        Some(2),
        "{saved}"
    );
    // Reopened folders may be opened again from the webview.
    for v in &opened {
        next.invoke("core_close_vault", json!({ "vault": v.id }))?;
    }
    next.invoke("core_open_vault", json!({ "folder": team_root }))?;
    // No file yet, or an unreadable one: nothing is reopened.
    let empty = tempfile::tempdir()?;
    restored.remember_in(empty.path().join("mounts.json"));
    assert!(restored.restore::<MockRuntime>(None).is_empty());
    std::fs::write(empty.path().join("mounts.json"), "not json")?;
    assert!(restored.restore::<MockRuntime>(None).is_empty());
    Ok(())
}

/// The folders the mounts file `file` remembers, in its order.
fn remembered(file: &Path) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(file)?)?;
    Ok(saved["folders"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect())
}

/// Starts the app again on the mounts file `file` with the first folder of [A, B] unplugged
/// (moved to `unplugged`), as in [`r_3_6_33_an_unavailable_folder_keeps_its_place`].
fn start_with_first_unplugged(
    file: &Path,
    a: &Path,
    b: &Path,
    unplugged: &Path,
) -> Result<Fixture, Box<dyn std::error::Error>> {
    std::fs::write(file, serde_json::to_string(&json!({ "folders": [a, b] }))?)?;
    std::fs::rename(a, unplugged)?;
    let next = Fixture::new()?;
    let vaults = next.app.state::<Vaults>();
    vaults.remember_in(file.to_path_buf());
    let opened = vaults.restore::<MockRuntime>(None);
    assert_eq!(opened.len(), 1);
    Ok(next)
}

// R-3.6.33: regression, an unavailable folder was saved after the open ones, so one start with
// A unplugged turned the remembered [A, B] into [B, A] for good, and B became the default vault.
// It keeps its place, also after a retry or an "Open folder" opens it again.
#[test]
fn r_3_6_33_an_unavailable_folder_keeps_its_place() -> TestResult {
    let f = Fixture::new()?;
    let state = tempfile::tempdir()?;
    let file = state.path().join("mounts.json");
    let a = second_vault(&f, "A")?;
    let b = second_vault(&f, "B")?;
    // Made vaults once, then closed.
    for folder in [&a, &b] {
        let id = f.open_folder(folder)?;
        f.invoke("core_close_vault", json!({ "vault": id }))?;
    }
    let unplugged = a.with_file_name("Unplugged");
    let order = vec![a.display().to_string(), b.display().to_string()];

    // A retry once the drive is back.
    let next = start_with_first_unplugged(&file, &a, &b, &unplugged)?;
    assert_eq!(
        remembered(&file)?,
        order,
        "saved as [A, B] while A is unavailable"
    );
    std::fs::rename(&unplugged, &a)?;
    next.invoke("core_retry_vault", json!({ "folder": a }))?;
    assert_eq!(
        remembered(&file)?,
        order,
        "A is still first after the retry"
    );
    // A newly opened folder is added at the end.
    let c = second_vault(&f, "C")?;
    next.open_folder(&c)?;
    let mut with_c = order.clone();
    with_c.push(c.display().to_string());
    assert_eq!(remembered(&file)?, with_c);
    next.app.state::<Vaults>().close(&c.display().to_string())?;
    assert_eq!(remembered(&file)?, order);
    for id in [&a, &b] {
        next.app
            .state::<Vaults>()
            .close(&id.display().to_string())?;
    }

    // "Open folder" on the unavailable folder instead of a retry.
    let again = start_with_first_unplugged(&file, &a, &b, &unplugged)?;
    std::fs::rename(&unplugged, &a)?;
    again.open_folder(&a)?;
    assert_eq!(
        remembered(&file)?,
        order,
        "A is still first after Open folder"
    );
    assert_eq!(
        again.invoke("core_unavailable_vaults", json!({}))?,
        json!([])
    );
    let ids: Vec<String> = again
        .invoke("core_list_vaults", json!({}))?
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|v| v["id"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(ids.len(), 2);
    for id in ids {
        again.app.state::<Vaults>().close(&id)?;
    }
    Ok(())
}

// R-3.6.149, regression (review, 2026-12-03): the macOS menu's "Open Recent" items were named by
// their place in the list, read against the list as it is now: a vault opened another way (Open
// folder…) shifted the list, and the stale menu's item for it opened the next vault instead.
// An item names its folder, and one no longer in the list opens nothing.
#[test]
fn r_3_6_149_a_stale_open_recent_item_never_opens_another_vault() -> TestResult {
    use std::sync::{Arc, Mutex, PoisonError};
    use vault_app::menu;
    let f = Fixture::new()?;
    let state = tempfile::tempdir()?;
    let vaults = f.app.state::<Vaults>();
    vaults.recent_in(state.path().join("recent.json"));
    let personal = f.open()?;
    let team_root = second_vault(&f, "Team")?;
    let team = f.open_folder(&team_root)?;
    f.invoke("core_close_vault", json!({ "vault": personal }))?;
    f.invoke("core_close_vault", json!({ "vault": team }))?;
    // The menu as built now: Team, then Personal.
    let ids: Vec<String> = vaults.recent().iter().map(menu::recent_id).collect();
    assert_eq!(ids.len(), 2);
    let asked = Arc::new(Mutex::new(Vec::<String>::new()));
    let record = Arc::clone(&asked);
    f.app.listen_any(menu::OPEN_RECENT_EVENT, move |event| {
        record
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(event.payload().to_owned());
    });
    // Team opened with Open folder…: it leaves the list, and its stale item opens nothing.
    f.open_folder(&team_root)?;
    assert_eq!(vaults.recent().len(), 1);
    menu::on_menu(f.app.handle(), &ids[0]);
    assert_eq!(
        *asked.lock().unwrap_or_else(PoisonError::into_inner),
        Vec::<String>::new()
    );
    // Personal's item still opens Personal.
    menu::on_menu(f.app.handle(), &ids[1]);
    assert_eq!(
        *asked.lock().unwrap_or_else(PoisonError::into_inner),
        [serde_json::to_string(&personal)?]
    );
    Ok(())
}

/// R-3.6.33: the unavailable folders of [`r_3_6_33_mounted_folders_are_remembered_and_reopened`]
/// are retried (`gone_root` comes back from `unplugged`) and closed (`plain_root`).
// R-3.6.149: a closed vault heads "Open recent" (`recent.json` in the config folder, newest
// first, at most 10); opening it again takes it off the list. Only a folder the list holds opens
// from it (R-3.6.34), and only while its `.allmend/` can be seen: one that can't be reached is
// listed as such and never made a vault. "Clear recent" empties the list; the next start reads it.
#[test]
fn r_3_6_149_closed_vaults_are_recent_and_reopen_from_there() -> TestResult {
    let f = Fixture::new()?;
    let state = tempfile::tempdir()?;
    let file = state.path().join("config/recent.json");
    let vaults = f.app.state::<Vaults>();
    vaults.recent_in(file.clone());
    assert_eq!(f.invoke("core_recent_vaults", json!({}))?, json!([]));
    let personal = f.open()?;
    let team_root = second_vault(&f, "Team")?;
    let team = f.open_folder(&team_root)?;
    f.invoke("core_close_vault", json!({ "vault": personal }))?;
    f.invoke("core_close_vault", json!({ "vault": team }))?;
    let recent = f.invoke("core_recent_vaults", json!({}))?;
    let paths: Vec<&str> = recent
        .as_array()
        .ok_or("a list")?
        .iter()
        .filter_map(|v| v["path"].as_str())
        .collect();
    assert_eq!(paths, [team.as_str(), personal.as_str()], "newest first");
    assert_eq!(recent[0]["reachable"], json!(true));
    assert!(recent[0]["name"].as_str().is_some_and(|n| !n.is_empty()));
    assert!(recent[0]["closed"].as_u64() >= recent[1]["closed"].as_u64());
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file)?)?;
    assert_eq!(saved["vaults"].as_array().map(Vec::len), Some(2), "{saved}");

    // Reopened from the list: it is open again and no longer recent.
    let reopened = f.invoke("core_open_recent_vault", json!({ "folder": personal }))?;
    assert_eq!(reopened["id"], json!(personal));
    assert_eq!(
        f.invoke("core_recent_vaults", json!({}))?
            .as_array()
            .map(Vec::len),
        Some(1)
    );
    // A folder the list doesn't hold is refused before anything is read or written there.
    let plain = tempfile::tempdir()?;
    assert_eq!(
        f.error_code("core_open_recent_vault", json!({ "folder": plain.path() })),
        Some(json!("invalid"))
    );
    assert!(!plain.path().join(".allmend").exists());
    // A recent vault that can't be reached (its .allmend/ gone) is listed so, and never made a vault.
    std::fs::remove_dir_all(team_root.join(".allmend"))?;
    assert_eq!(
        f.invoke("core_recent_vaults", json!({}))?[0]["reachable"],
        json!(false)
    );
    assert_eq!(
        f.error_code("core_open_recent_vault", json!({ "folder": team })),
        Some(json!("notFound"))
    );
    assert!(!team_root.join(".allmend").exists(), "never initialised");

    // The next start reads the list; one written longer than the limit keeps the newest 10.
    let next = Fixture::new()?;
    let restarted = next.app.state::<Vaults>();
    restarted.recent_in(file.clone());
    assert_eq!(restarted.recent().len(), 1);
    let many: Vec<Value> = (0..12)
        .map(
            |i| json!({ "path": format!("/gone/{i}"), "name": format!("V{i}"), "closed": 100 - i }),
        )
        .collect();
    std::fs::write(&file, serde_json::to_string(&json!({ "vaults": many }))?)?;
    restarted.recent_in(file.clone());
    let kept = restarted.recent();
    assert_eq!(kept.len(), vault_app::core::RECENT_LIMIT);
    assert_eq!(kept.first().map(|v| v.name.as_str()), Some("V0"));
    // Closing one more keeps 10, the closed one first.
    let id = next.open()?;
    next.invoke("core_close_vault", json!({ "vault": id }))?;
    let kept = restarted.recent();
    assert_eq!(kept.len(), vault_app::core::RECENT_LIMIT);
    assert_eq!(kept.first().map(|v| v.path.display().to_string()), Some(id));
    assert_eq!(kept.last().map(|v| v.name.as_str()), Some("V8"));

    // "Clear recent" empties it, on disk too; an unreadable file is an empty list.
    next.invoke("core_clear_recent_vaults", json!({}))?;
    assert_eq!(next.invoke("core_recent_vaults", json!({}))?, json!([]));
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file)?)?;
    assert_eq!(saved["vaults"], json!([]));
    std::fs::write(&file, "not json")?;
    let ((), log) = logged(|| restarted.recent_in(file.clone()));
    assert_eq!(restarted.recent(), Vec::new());
    test_support::assert_one_warning(&log, "recent vaults unreadable, forgotten: ");
    Ok(())
}

// R-3.6.149 (Q2, assumed 2026-12-03): before a plain folder becomes a vault the UI asks, so the
// shell says what opening a picked folder would do, writing nothing: `new` for a plain folder,
// `vault` for one in a vault; a folder the user didn't give is refused (R-3.6.34), and one that
// opening would refuse (it holds a vault) is refused here too.
#[test]
fn r_3_6_149_the_shell_says_whether_opening_makes_a_vault() -> TestResult {
    let f = Fixture::new()?;
    let plain = tempfile::tempdir()?;
    assert_eq!(
        f.error_code("core_folder_kind", json!({ "folder": plain.path() })),
        Some(json!("invalid")),
        "not picked by the user"
    );
    f.app.state::<Vaults>().grant(plain.path());
    assert_eq!(
        f.invoke("core_folder_kind", json!({ "folder": plain.path() }))?,
        json!("new")
    );
    assert_eq!(
        std::fs::read_dir(plain.path())?.count(),
        0,
        "nothing written"
    );
    f.open()?;
    let inner = f.root.join("projects");
    f.app.state::<Vaults>().grant(&inner);
    assert_eq!(
        f.invoke("core_folder_kind", json!({ "folder": inner }))?,
        json!("vault")
    );
    let around = f.root.parent().ok_or("a parent")?.to_path_buf();
    f.app.state::<Vaults>().grant(&around);
    assert_eq!(
        f.error_code("core_folder_kind", json!({ "folder": around })),
        Some(json!("invalid"))
    );
    assert!(!around.join(".allmend").exists());
    Ok(())
}

fn retry_and_close_unavailable(
    next: &Fixture,
    gone_root: &Path,
    unplugged: &Path,
    plain_root: &Path,
    gone: &str,
) -> TestResult {
    // A retry while it still can't be reached is notFound, and it stays unavailable; nothing is
    // initialised.
    assert_eq!(
        next.error_code("core_retry_vault", json!({ "folder": gone_root })),
        Some(json!("notFound"))
    );
    assert!(!gone_root.exists());
    assert_eq!(
        next.error_code("core_retry_vault", json!({ "folder": plain_root })),
        Some(json!("notFound"))
    );
    assert!(!plain_root.join(".allmend").exists());
    // Only a remembered unavailable folder can be retried from the webview.
    assert_eq!(
        next.error_code("core_retry_vault", json!({ "folder": "/somewhere/else" })),
        Some(json!("invalid"))
    );
    // The drive is back: a retry opens it, and it is an open vault again.
    std::fs::rename(unplugged, gone_root)?;
    let back = next.invoke("core_retry_vault", json!({ "folder": gone_root }))?;
    assert_eq!(back["id"], json!(gone));
    assert_eq!(
        next.invoke("core_unavailable_vaults", json!({}))?,
        json!([plain_root])
    );
    // Closed by the user, it is forgotten.
    next.invoke("core_forget_vault", json!({ "folder": plain_root }))?;
    assert_eq!(
        next.invoke("core_unavailable_vaults", json!({}))?,
        json!([])
    );
    assert_eq!(
        next.error_code("core_forget_vault", json!({ "folder": plain_root })),
        Some(json!("notFound"))
    );
    Ok(())
}

// R-3.6.31: with two vaults open, one whose Today view doesn't parse is reported beside the
// other vault's tasks instead of hiding them.
#[test]
fn r_3_6_31_a_failing_vault_is_listed_beside_the_others_tasks() -> TestResult {
    let f = Fixture::new()?;
    let personal = f.open()?;
    let team_root = second_vault(&f, "Team")?;
    std::fs::create_dir_all(team_root.join("views"))?;
    std::fs::write(
        team_root.join("views/Today.md"),
        "# Today\n\n```query\nnosuchkey:x\n```\n",
    )?;
    let team = f.open_folder(&team_root)?;
    let merged = f.invoke(
        "core_query_tasks",
        json!({ "scope": { "kind": "all" }, "query": { "kind": "builtin", "view": "today" } }),
    )?;
    assert_eq!(merged["ok"], true, "{merged}");
    assert_eq!(merged["failed"][0]["vault"], json!(team), "{merged}");
    assert_eq!(merged["failed"][0]["error"]["kind"], "unknown_key");
    let vaults_listed: Vec<&str> = merged["tasks"].as_array().map_or_else(Vec::new, |t| {
        t.iter().filter_map(|x| x["vault"].as_str()).collect()
    });
    assert!(!vaults_listed.is_empty(), "{merged}");
    assert!(vaults_listed.iter().all(|v| *v == personal), "{merged}");
    Ok(())
}

// R-3.10.25 to R-3.10.27, R-3.10.14: a file added to a folder as raw bytes lands there and is
// listed in the tree; renamed through the ops with its link rewritten; a taken name is refused.
#[test]
fn r_3_10_26_files_in_folders_cross_the_bridge() -> TestResult {
    let f = Fixture::new()?;
    let id = f.open()?;
    let bytes: Vec<u8> = (0..=255u8).cycle().take(5_000).collect();
    let added = f
        .add_file(&id, "Work/Clients", "Offer é.pdf", bytes.clone())
        .map_err(|e| e.to_string())?;
    assert_eq!(added["path"], "Work/Clients/Offer é.pdf", "{added}");
    assert_eq!(
        std::fs::read(f.root.join("Work/Clients/Offer é.pdf"))?,
        bytes
    );
    let tree = f.invoke("core_list_folders", json!({ "vault": id, "root": "Work" }))?;
    let clients = tree
        .as_array()
        .and_then(|a| a.iter().find(|e| e["path"] == "Work/Clients"))
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        clients["files"],
        json!([{ "path": "Work/Clients/Offer é.pdf", "name": "Offer é.pdf", "kind": "pdf", "size": 5_000 }]),
        "{tree}"
    );
    let taken = f
        .add_file(&id, "Work/Clients", "offer É.PDF", vec![1])
        .err()
        .unwrap_or(Value::Null);
    assert_eq!(taken["code"], "conflict", "{taken}");
    assert_eq!(
        std::fs::read(f.root.join("Work/Clients/Offer é.pdf"))?,
        bytes
    );
    // A link to it follows a rename.
    f.invoke(
        "core_apply_ops",
        json!({ "vault": id, "ops": [{ "kind": "write_note", "vault": id, "path": "Work/Plan.md",
            "expected": null, "text": "# Plan\n\n![[Work/Clients/Offer é.pdf]]\n" }] }),
    )?;
    let renamed = f.invoke(
        "core_apply_ops",
        json!({ "vault": id, "ops": [{ "kind": "rename_file", "path": "Work/Clients/Offer é.pdf", "name": "Offer 2026.pdf" }] }),
    )?;
    assert_eq!(
        renamed["created"], "Work/Clients/Offer 2026.pdf",
        "{renamed}"
    );
    assert_eq!(
        std::fs::read_to_string(f.root.join("Work/Plan.md"))?,
        "# Plan\n\n![[Work/Clients/Offer 2026.pdf]]\n"
    );
    let deleted = f.invoke(
        "core_apply_ops",
        json!({ "vault": id, "ops": [{ "kind": "delete_file", "path": "Work/Clients/Offer 2026.pdf" }] }),
    )?;
    assert_eq!(
        deleted["changes"].as_array().map(Vec::len),
        Some(1),
        "{deleted}"
    );
    assert!(!f.root.join("Work/Clients/Offer 2026.pdf").exists());
    // A JSON body is not the file.
    assert_eq!(
        f.error_code("core_add_file", json!({ "vault": id })),
        Some(json!("invalid"))
    );
    Ok(())
}

// R-3.6.39 (app-shell#1): a file attached to a task crosses the bridge as raw bytes with the
// task's address in a header; it is copied into the attachments folder and its link written into
// the task's `Context:` list as the app; a JSON body, a missing or malformed address and a line
// with no task are refused.
#[test]
fn r_3_6_39_a_file_is_attached_to_a_task_across_the_bridge() -> TestResult {
    let f = Fixture::new()?;
    let id = f.open()?;
    let note = f.invoke("core_read_note", json!({ "vault": id, "path": "Inbox.md" }))?;
    f.invoke(
        "core_apply_ops",
        json!({ "vault": id, "ops": [{ "kind": "write_note", "vault": id, "path": "Inbox.md",
            "expected": note["hash"], "text": "# Inbox\n\n- [ ] Pay the rent\n" }] }),
    )?;
    let bytes: Vec<u8> = (0..=255u8).cycle().take(1_000).collect();
    let task = json!({ "vault": id, "path": "Inbox.md", "line": 3, "id": null });
    let added = f
        .attach_to_task(&task, "Quittung é.pdf", bytes.clone())
        .map_err(|e| e.to_string())?;
    assert_eq!(added["path"], "attachments/Quittung é.pdf", "{added}");
    assert_eq!(added["link"], "[[attachments/Quittung é.pdf]]");
    assert_eq!(
        std::fs::read(f.root.join("attachments/Quittung é.pdf"))?,
        bytes
    );
    let text = std::fs::read_to_string(f.root.join("Inbox.md"))?;
    assert!(
        text.starts_with("# Inbox\n\n- [ ] Pay the rent @id("),
        "{text}"
    );
    assert!(
        text.ends_with(")\n  Context:\n    - [[attachments/Quittung é.pdf]]\n"),
        "{text}"
    );
    let history = f.invoke(
        "core_history",
        json!({ "scope": { "kind": "all" }, "filter": { "limit": 1, "path": "Inbox.md" } }),
    )?;
    assert_eq!(history[0]["actor"], "app", "{history}");
    // A JSON body is not the file; the address is required and must be one.
    assert_eq!(
        f.error_code("core_attach_to_task", json!({ "task": task })),
        Some(json!("invalid"))
    );
    let no_task = f
        .call_bytes("core_attach_to_task", &[("x-file-name", "x.pdf")], vec![1])
        .err()
        .unwrap_or(Value::Null);
    assert_eq!(no_task["code"], "invalid", "{no_task}");
    let not_address = f
        .call_bytes(
            "core_attach_to_task",
            &[("x-task", "Inbox.md:3"), ("x-file-name", "x.pdf")],
            vec![1],
        )
        .err()
        .unwrap_or(Value::Null);
    assert_eq!(not_address["code"], "invalid", "{not_address}");
    let gone = f
        .attach_to_task(
            &json!({ "vault": id, "path": "Inbox.md", "line": 1, "id": null }),
            "x.pdf",
            vec![1],
        )
        .err()
        .unwrap_or(Value::Null);
    assert_eq!(gone["code"], "notFound", "{gone}");
    assert!(!f.root.join("attachments/x.pdf").exists());
    Ok(())
}

// R-3.10.10 to R-3.10.13: an attachment added as raw bytes is written into the attachments
// folder, read back byte for byte as an ArrayBuffer, listed with the note that links to it
// once the UI inserted the link, and opened only through the checked path.
#[test]
fn r_3_10_10_attachments_cross_the_bridge_as_raw_bytes() -> TestResult {
    let f = Fixture::new()?;
    let id = f.open()?;
    let bytes: Vec<u8> = (0..=255u8).cycle().take(70_000).collect();
    let added = f
        .add_attachment(&id, "Inbox.md", "Scan é #1.pdf", bytes.clone())
        .map_err(|e| e.to_string())?;
    assert_eq!(added["path"], "attachments/Scan é -1.pdf", "{added}");
    assert_eq!(added["link"], "![[attachments/Scan é -1.pdf]]");
    assert_eq!(
        std::fs::read(f.root.join("attachments/Scan é -1.pdf"))?,
        bytes
    );
    let read = f
        .call_raw(
            "core_read_file",
            InvokeBody::Json(json!({ "vault": id, "path": added["path"] })),
            HeaderMap::default(),
        )
        .map_err(|e| e.to_string())?;
    match read {
        InvokeResponseBody::Raw(b) => assert_eq!(b, bytes),
        InvokeResponseBody::Json(j) => panic!("expected raw bytes, got JSON {j}"),
    }
    // The UI inserts the link through its normal write; then the list names the note.
    let inbox = std::fs::read_to_string(f.root.join("Inbox.md"))?;
    let note = f.invoke("core_read_note", json!({ "vault": id, "path": "Inbox.md" }))?;
    f.invoke(
        "core_apply_ops",
        json!({ "vault": id, "ops": [{ "kind": "write_note", "vault": id, "path": "Inbox.md",
            "expected": note["hash"], "text": format!("{inbox}{}\n", added["link"].as_str().unwrap_or_default()) }] }),
    )?;
    let listed = f.invoke(
        "core_list_attachments",
        json!({ "vault": id, "note": "Inbox.md" }),
    )?;
    assert_eq!(
        listed,
        json!([{ "path": "attachments/Scan é -1.pdf", "size": 70_000, "linkedFrom": ["Inbox.md"] }])
    );
    let all = f.invoke("core_list_attachments", json!({ "vault": id }))?;
    assert_eq!(all, listed);
    // One file's page (R-3.6.63): its size and the notes linking to it, by title.
    let info = f.invoke(
        "core_file_info",
        json!({ "vault": id, "path": "attachments/Scan é -1.pdf" }),
    )?;
    assert_eq!(
        info,
        json!({ "path": "attachments/Scan é -1.pdf", "size": 70_000,
                "linkedFrom": [{ "vault": id, "path": "Inbox.md", "title": "Inbox" }] })
    );
    assert_eq!(
        f.error_code(
            "core_file_info",
            json!({ "vault": id, "path": "attachments/none.pdf" })
        ),
        Some(json!("notFound"))
    );
    let target = f.invoke(
        "core_resolve_link",
        json!({ "vault": id, "from": "Inbox.md", "link": { "kind": "embed", "syntax": "wiki", "target": "attachments/Scan é -1.pdf" } }),
    )?;
    assert_eq!(target, json!({ "file": "attachments/Scan é -1.pdf" }));
    // Too large: refused before anything is written, naming the field.
    let too_big = f
        .add_attachment(&id, "Inbox.md", "big.bin", vec![0; 32 * 1024 * 1024 + 1])
        .err()
        .unwrap_or(Value::Null);
    assert_eq!(too_big["code"], "invalid");
    assert_eq!(too_big["field"], "bytes");
    assert!(!f.root.join("attachments/big.bin").exists());
    // A JSON body is not the file.
    assert_eq!(
        f.error_code("core_add_attachment", json!({ "vault": id })),
        Some(json!("invalid"))
    );
    // Opening goes through the checked path, and only there.
    let opened = f.record_opened();
    f.invoke(
        "core_open_file",
        json!({ "vault": id, "path": "attachments/Scan é -1.pdf" }),
    )?;
    assert_eq!(
        f.error_code("core_open_file", json!({ "vault": id, "path": "Inbox.md" })),
        Some(json!("invalid"))
    );
    assert_eq!(
        f.error_code("core_open_file", json!({ "vault": id, "path": "../x.pdf" })),
        Some(json!("invalid"))
    );
    let files = opened();
    assert_eq!(files.len(), 1);
    assert!(files[0].ends_with("attachments/Scan é -1.pdf"), "{files:?}");
    Ok(())
}

// R-3.6.13, R-3.10.13: a web link in a task's title goes to the system opener attachments use,
// http and https only.
#[test]
fn r_3_6_13_web_links_open_through_the_system_opener() -> TestResult {
    let f = Fixture::new()?;
    let opened = f.record_opened();
    f.invoke(
        "open_web_link",
        json!({ "url": "https://example.com/a?b=1" }),
    )?;
    for refused in ["file:///etc/passwd", "javascript:alert(1)"] {
        assert_eq!(
            f.error_code("open_web_link", json!({ "url": refused })),
            Some(json!("invalid")),
            "{refused}"
        );
    }
    assert_eq!(opened(), [PathBuf::from("https://example.com/a?b=1")]);
    // A system that can't open the link answers `io`, which the UI's toast names (R-3.10.13).
    f.app
        .state::<vault_app::attach::FileOpener>()
        .replace(|_| Err(std::io::Error::other("no browser")));
    assert_eq!(
        f.error_code("open_web_link", json!({ "url": "https://example.com/" })),
        Some(json!("io"))
    );
    Ok(())
}

// R-3.6.145: Settings → About opens the third-party notices among the app's resources; a build
// that isn't bundled (as this test's) carries none, says `notFound` and opens nothing.
#[test]
fn r_3_6_145_a_build_without_notices_opens_nothing() -> TestResult {
    let f = Fixture::new()?;
    let opened = f.record_opened();
    // On macOS a test binary, outside an app bundle, has no resource folder at all, which is
    // "carries none" too (the command says `notFound` for it, found 2026-12-11).
    if let Ok(resources) = f.app.path().resource_dir() {
        assert!(
            !resources.join(vault_app::notices::NOTICES_FILE).exists(),
            "the test's resource folder {} has notices",
            resources.display()
        );
    }
    assert_eq!(
        f.error_code("open_third_party_notices", json!({})),
        Some(json!("notFound"))
    );
    assert_eq!(opened(), [] as [PathBuf; 0]);
    Ok(())
}

/// Closes every vault open in `f`.
fn close_every_vault(f: &Fixture) -> TestResult {
    let vaults = f.app.state::<Vaults>();
    for open in vaults.listed() {
        vaults.close(&open.id)?;
    }
    Ok(())
}

/// Folders `a` and `b`, made vaults once (opened in `f`, then closed).
fn made_vaults(f: &Fixture) -> Result<(PathBuf, PathBuf), Box<dyn std::error::Error>> {
    let a = second_vault(f, "A")?;
    let b = second_vault(f, "B")?;
    for folder in [&a, &b] {
        f.open_folder(folder)?;
    }
    close_every_vault(f)?;
    Ok((a, b))
}

// R-3.6.33: regression, "Open folder" on an unavailable folder whose .allmend/ can't be seen (an
// empty mount point while the drive is unplugged, a folder whose .allmend/ was deleted) made it a
// new vault and dropped it from the unavailable list. It opens as "Try again" would: never
// initialised, still unavailable.
#[test]
fn r_3_6_33_open_folder_never_initialises_an_unavailable_folder() -> TestResult {
    let f = Fixture::new()?;
    let state = tempfile::tempdir()?;
    let file = state.path().join("mounts.json");
    let (a, b) = made_vaults(&f)?;
    let unplugged = a.with_file_name("Unplugged");
    let next = start_with_first_unplugged(&file, &a, &b, &unplugged)?;
    // The empty mount point the drive is mounted on.
    std::fs::create_dir(&a)?;
    next.app.state::<Vaults>().grant(&a);
    assert_eq!(
        next.error_code("core_open_vault", json!({ "folder": a })),
        Some(json!("notFound"))
    );
    assert!(!a.join(".allmend").exists(), "never initialised");
    assert_eq!(
        next.invoke("core_unavailable_vaults", json!({}))?,
        json!([a])
    );
    assert_eq!(
        remembered(&file)?,
        [a.display().to_string(), b.display().to_string()]
    );
    // The drive is back: "Open folder" opens it, and it keeps its place.
    std::fs::remove_dir(&a)?;
    std::fs::rename(&unplugged, &a)?;
    next.open_folder(&a)?;
    assert_eq!(
        next.invoke("core_unavailable_vaults", json!({}))?,
        json!([])
    );
    assert_eq!(
        remembered(&file)?,
        [a.display().to_string(), b.display().to_string()]
    );
    close_every_vault(&next)
}

// R-3.6.33: a remembered entry that resolves to another folder (a link to vault A) is replaced
// by A in its place, or dropped when A is remembered too, opened first or not; a retry of an
// unavailable link that now resolves to an open vault drops the link.
#[cfg(unix)]
#[test]
fn r_3_6_33_a_remembered_link_gives_way_to_its_vault() -> TestResult {
    let f = Fixture::new()?;
    let state = tempfile::tempdir()?;
    let file = state.path().join("mounts.json");
    let (a, b) = made_vaults(&f)?;
    let link = a.with_file_name("Link");
    std::os::unix::fs::symlink(&a, &link)?;
    let expected = [a.display().to_string(), b.display().to_string()];
    let start = |folders: Value| -> Result<Fixture, Box<dyn std::error::Error>> {
        std::fs::write(
            &file,
            serde_json::to_string(&json!({ "folders": folders }))?,
        )?;
        let next = Fixture::new()?;
        let vaults = next.app.state::<Vaults>();
        vaults.remember_in(file.clone());
        vaults.restore::<MockRuntime>(None);
        Ok(next)
    };
    for (folders, why) in [
        (json!([link, b]), "the link's place"),
        (json!([link, a, b]), "the link goes, A is remembered too"),
        (json!([a, link, b]), "the link goes, A is open already"),
    ] {
        let next = start(folders)?;
        assert_eq!(remembered(&file)?, expected, "{why}");
        assert_eq!(next.app.state::<Vaults>().listed().len(), 2, "{why}");
        close_every_vault(&next)?;
    }
    // The link doesn't resolve at start; once it resolves to the open A, a retry drops it.
    std::fs::remove_file(&link)?;
    std::os::unix::fs::symlink(a.with_file_name("Missing"), &link)?;
    let next = start(json!([link, a, b]))?;
    assert_eq!(
        next.invoke("core_unavailable_vaults", json!({}))?,
        json!([link])
    );
    std::fs::remove_file(&link)?;
    std::os::unix::fs::symlink(&a, &link)?;
    let back = next.invoke("core_retry_vault", json!({ "folder": link }))?;
    assert_eq!(back["id"], json!(a.display().to_string()));
    assert_eq!(remembered(&file)?, expected);
    assert_eq!(
        next.invoke("core_unavailable_vaults", json!({}))?,
        json!([])
    );
    close_every_vault(&next)
}

#[test]
fn r_3_6_36_remote_images_load_through_the_shell_over_https_only() -> TestResult {
    let f = Fixture::new()?;
    // Refused before any request: not https, or not a URL.
    for url in ["http://example.com/a.png", "file:///etc/passwd", "a.png"] {
        let refused = f.call("fetch_remote_image", json!({ "url": url }));
        let error = refused.err().ok_or("refused")?;
        assert_eq!(
            (&error["code"], &error["field"]),
            (&json!("invalid"), &json!("url")),
            "{url}"
        );
    }
    Ok(())
}

#[test]
fn r_3_6_75_connects_commands_cross_the_bridge_as_the_ui_calls_them() -> TestResult {
    // The shapes app/src/platform/tauri.ts decodes (the contract of Settings → Agents):
    // camelCase fields, the request as one `request` argument, ApiError rejections.
    let f = Fixture::new()?;
    f.isolate_connect()?;
    let vault = f.open()?;
    let overview = f.invoke("agents_overview", json!({}))?;
    assert!(overview["cli"].is_null() || overview["cli"].is_string());
    let targets = overview["targets"].as_array().ok_or("targets")?;
    assert_eq!(targets.len(), vault_app::connect::targets::TARGETS.len());
    for t in targets {
        for key in [
            "id",
            "name",
            "defaultAgent",
            "detected",
            "connect",
            "configPath",
            "sandbox",
            "hint",
        ] {
            assert!(t.get(key).is_some(), "{key} in {t}");
        }
    }
    let request = json!({ "target": "other", "vault": vault, "agent": "helper", "readOnly": true });
    let plan = f.invoke("agents_plan", json!({ "request": request }))?;
    assert_eq!(plan["serverName"], "allmend-personal");
    assert_eq!(plan["readOnly"], true);
    assert_eq!(plan["change"], Value::Null);
    assert!(
        plan["line"]
            .as_str()
            .ok_or("line")?
            .ends_with("--as agent:helper --read-only")
    );
    assert!(plan["token"].is_string() && plan["setup"].is_string());
    let sandbox = f.invoke("agents_sandbox", json!({ "request": request }))?;
    assert_eq!(sandbox["mount"], "/vault");
    assert_eq!(sandbox["setupKind"], "json");
    let bad =
        json!({ "target": "cursor", "vault": vault, "agent": "two words", "readOnly": false });
    let refused = f
        .call("agents_plan", json!({ "request": bad }))
        .err()
        .ok_or("refused")?;
    assert_eq!(
        (refused["code"].clone(), refused["field"].clone()),
        (json!("invalid"), json!("agent"))
    );
    // The live check: no presence, then the agent's first call (R-3.3.83, R-3.6.79).
    let seen = f.invoke(
        "agents_presence",
        json!({ "vault": vault, "agent": "helper" }),
    )?;
    assert_eq!(seen, json!({ "lastSeen": null }));
    let dir = f.root.join(".allmend/local/agents");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join("helper.json"),
        r#"{"name":"helper","last_seen":"2026-11-29T20:00:00Z","client":null,"read_only":false,"instance":null}"#,
    )?;
    let seen = f.invoke(
        "agents_presence",
        json!({ "vault": vault, "agent": "helper" }),
    )?;
    assert_eq!(seen, json!({ "lastSeen": "2026-11-29T20:00:00Z" }));
    let terminal = f.invoke("agents_terminal", json!({}))?;
    assert!(
        ["onPath", "added", "available", "noCli"]
            .contains(&terminal["state"].as_str().ok_or("state")?)
    );
    Ok(())
}

/// The values of the list `export const <name> = [ … ] as const` in app/src/platform/agents.ts.
fn ui_list(name: &str) -> Vec<String> {
    let source = include_str!("../../src/platform/agents.ts");
    let start = source
        .find(&format!("export const {name} = ["))
        .unwrap_or_else(|| panic!("{name} is in platform/agents.ts"));
    let block = &source[start..];
    let block = &block[..block.find("] as const").unwrap_or(block.len())];
    block
        .split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_owned)
        .collect()
}

#[test]
fn r_3_6_75_the_values_the_ui_decodes_are_the_ones_the_shell_sends() -> TestResult {
    // The UI rejects a value outside its lists (a TypeError, the whole Agents list gone), so
    // each list is the shell's own: a row added to targets.rs alone fails here.
    use vault_app::connect::{engine::copy_reason, targets::TARGETS, terminal::states};
    let ids: Vec<&str> = TARGETS.iter().map(|t| t.id).collect();
    assert_eq!(ui_list("TARGET_IDS"), ids);
    assert_eq!(ui_list("COPY_REASONS"), copy_reason::ALL);
    assert_eq!(ui_list("TERMINAL_STATES"), states::ALL);
    // The sandbox check's values (R-3.3.93): its lines, the mounts, its states.
    {
        use vault_core::vault::presence::Mount;
        use vault_core::vault::probe::{Line, Status};
        let lines: Vec<Value> = Line::ALL
            .iter()
            .map(serde_json::to_value)
            .collect::<Result<_, _>>()?;
        assert_eq!(ui_list("CHECK_LINES"), lines);
        let mounts: Vec<&str> = Mount::ALL.iter().map(|m| m.as_str()).collect();
        assert_eq!(ui_list("MOUNTS"), mounts);
        assert_eq!(ui_list("CHECK_STATES"), Status::STATES);
    }
    let hints = ui_list("HINTS");
    let f = Fixture::new()?;
    f.isolate_connect()?;
    let overview = f.invoke("agents_overview", json!({}))?;
    let sent = overview["targets"].as_array().ok_or("targets")?;
    for t in sent {
        assert!(hints.iter().any(|h| t["hint"] == h.as_str()), "{t}");
    }
    // The UI's tests decode the fixture: its rows say what the shell says of each row (the
    // folder, whether the app is here and so how it connects depend on the machine).
    let fixture: Value =
        serde_json::from_str(include_str!("../../src/platform/fixtures/agents.json"))?;
    for row in fixture["overview"]["targets"]
        .as_array()
        .ok_or("fixture targets")?
    {
        let shell = sent
            .iter()
            .find(|t| t["id"] == row["id"])
            .ok_or("a row the shell has")?;
        for key in ["name", "defaultAgent", "sandbox", "hint"] {
            assert_eq!(row[key], shell[key], "{key} of {}", row["id"]);
        }
    }
    Ok(())
}

/// The keys of a JSON object, sorted.
fn keys(v: &Value) -> Vec<String> {
    let mut k: Vec<String> = v
        .as_object()
        .map_or_else(Vec::new, |o| o.keys().cloned().collect());
    k.sort();
    k
}

#[test]
fn r_3_6_77_connect_undo_disconnect_and_forget_cross_the_bridge_as_the_ui_calls_them() -> TestResult
{
    // The replies keep the shapes of app/src/platform/fixtures/agents.json, which the UI's
    // decoders are tested against, and the arguments are the ones platform/tauri.ts sends:
    // `{request: {...request, token}}` and `{id}`.
    let fixture: Value =
        serde_json::from_str(include_str!("../../src/platform/fixtures/agents.json"))?;
    let f = Fixture::new()?;
    let home = f.isolate_connect()?;
    let vault = f.open()?;
    let file = home.join(".cursor/mcp.json");
    std::fs::create_dir_all(file.parent().ok_or("folder")?)?;
    std::fs::write(&file, "{\"mcpServers\": {}}")?;
    let request =
        json!({ "target": "cursor", "vault": vault, "agent": "cursor", "readOnly": false });
    let connect = |f: &Fixture| -> Result<Value, Box<dyn std::error::Error>> {
        let plan = f.invoke("agents_plan", json!({ "request": request }))?;
        assert_eq!(keys(&plan), keys(&fixture["planFile"]));
        let mut with_token = request.clone();
        with_token["token"] = plan["token"].clone();
        Ok(f.invoke("agents_connect", json!({ "request": with_token }))?)
    };
    let reply = connect(&f)?;
    assert_eq!(keys(&reply), keys(&fixture["connected"]));
    assert_eq!(reply["kind"], "connected");
    assert_eq!(
        keys(&reply["connection"]),
        keys(&fixture["connected"]["connection"])
    );
    assert_eq!(reply["connection"]["state"], "connected");
    let id = reply["connection"]["id"].clone();
    let listed = f.invoke("agents_connections", json!({}))?;
    let listed = listed.as_array().ok_or("a list")?;
    assert_eq!(listed.len(), 1);
    assert_eq!(keys(&listed[0]), keys(&fixture["connections"][0]));
    assert_eq!(listed[0]["canUndo"], true);
    // A stale token: review again.
    let mut stale = request.clone();
    stale["token"] = json!("t-stale");
    assert_eq!(
        f.invoke("agents_connect", json!({ "request": stale }))?,
        fixture["changedSincePlan"]
    );
    assert_eq!(
        f.invoke("agents_undo", json!({ "id": id }))?,
        json!({ "outcome": "restored" })
    );
    assert_eq!(std::fs::read_to_string(&file)?, "{\"mcpServers\": {}}");
    let id = connect(&f)?["connection"]["id"].clone();
    assert_eq!(
        f.invoke("agents_disconnect", json!({ "id": id }))?,
        json!({ "outcome": "removed" })
    );
    let id = connect(&f)?["connection"]["id"].clone();
    assert_eq!(f.invoke("agents_forget", json!({ "id": id }))?, Value::Null);
    assert_eq!(f.invoke("agents_connections", json!({}))?, json!([]));
    let missing = f
        .call("agents_forget", json!({ "id": id }))
        .err()
        .ok_or("refused")?;
    assert_eq!(missing["code"], "notFound");
    Ok(())
}

#[test]
fn r_3_6_77_a_record_of_a_row_this_build_doesnt_have_is_still_listed() -> TestResult {
    // Written by a newer version or by hand: listed under its id; `how` is one of the contract's
    // two. Review question app-shell#4: its state is `unknown` and Disconnect is refused with the
    // record kept (it used to answer `gone` and drop the record without looking at the other
    // app); Forget is the way to drop it.
    let f = Fixture::new()?;
    let home = f.isolate_connect()?;
    let records = home.parent().ok_or("base")?.join("connections.json");
    std::fs::write(
        &records,
        serde_json::to_string(&json!({ "version": 1, "connections": [{
            "id": "c-new", "target": "vscode", "vault": "/v", "vault_name": "V", "agent": "code",
            "read_only": false, "server": "allmend-v", "how": "extension", "file": null,
            "entry": null, "backup": null, "created": false, "hash_after": null,
            "connected_at": "2026-11-29T10:00:00Z"
        }] }))?,
    )?;
    let listed = f.invoke("agents_connections", json!({}))?;
    let row = &listed.as_array().ok_or("a list")?[0];
    assert_eq!(
        (
            &row["target"],
            &row["targetName"],
            &row["how"],
            &row["state"],
            &row["canUndo"]
        ),
        (
            &json!("vscode"),
            &json!("vscode"),
            &json!("command"),
            &json!("unknown"),
            &json!(false)
        )
    );
    let before = std::fs::read_to_string(&records)?;
    assert_eq!(
        f.invoke("agents_disconnect", json!({ "id": "c-new" }))?,
        json!({ "outcome": "unknown" })
    );
    assert_eq!(std::fs::read_to_string(&records)?, before);
    let listed = f.invoke("agents_connections", json!({}))?;
    assert_eq!(listed.as_array().ok_or("a list")?.len(), 1);
    assert_eq!(
        f.invoke("agents_forget", json!({ "id": "c-new" }))?,
        Value::Null
    );
    assert_eq!(f.invoke("agents_connections", json!({}))?, json!([]));
    Ok(())
}

#[test]
fn r_3_6_77_a_damaged_record_file_is_moved_aside_and_told_once() -> TestResult {
    // Review question app-shell#8: it used to read as "no records" and the next Connect saved
    // over it, losing the only way back for the edits it recorded.
    let f = Fixture::new()?;
    let home = f.isolate_connect()?;
    let base = home.parent().ok_or("base")?;
    let records = base.join("connections.json");
    std::fs::write(&records, "{ \"version\": 1, \"connections\": [ damaged")?;
    let state = f.invoke("agents_records", json!({}))?;
    let kept = state["movedAside"]["kept"]
        .as_str()
        .ok_or("kept")?
        .to_owned();
    assert_eq!(
        state["movedAside"]["path"],
        json!(records.display().to_string())
    );
    assert!(
        kept.starts_with(&format!("{}.damaged-", records.display())),
        "{kept}"
    );
    assert_eq!(state["locked"], Value::Null);
    assert_eq!(
        std::fs::read_to_string(&kept)?,
        "{ \"version\": 1, \"connections\": [ damaged"
    );
    assert!(!records.exists());
    // Told once.
    assert_eq!(
        f.invoke("agents_records", json!({}))?,
        json!({ "movedAside": null, "lockedPath": null, "locked": null })
    );
    // A Connect after it starts a new file and leaves the kept one alone.
    let vault = f.open()?;
    let file = home.join(".cursor/mcp.json");
    std::fs::create_dir_all(file.parent().ok_or("folder")?)?;
    std::fs::write(&file, "{\"mcpServers\": {}}")?;
    let request =
        json!({ "target": "cursor", "vault": vault, "agent": "cursor", "readOnly": false });
    let plan = f.invoke("agents_plan", json!({ "request": request }))?;
    let mut with_token = request.clone();
    with_token["token"] = plan["token"].clone();
    assert_eq!(
        f.invoke("agents_connect", json!({ "request": with_token }))?["kind"],
        "connected"
    );
    assert!(records.is_file());
    assert_eq!(
        std::fs::read_to_string(&kept)?,
        "{ \"version\": 1, \"connections\": [ damaged"
    );
    // Moved aside by another command first: the next look still tells it.
    std::fs::write(&records, "not json")?;
    assert_eq!(f.invoke("agents_connections", json!({}))?, json!([]));
    assert!(f.invoke("agents_records", json!({}))?["movedAside"].is_object());
    Ok(())
}

/// The refusal of a change while `connections.json` is locked, checked to have written nothing.
fn refuses_every_change(f: &Fixture, home: &Path, records: &Path, why: &str) -> TestResult {
    let before = std::fs::symlink_metadata(records)?.is_dir();
    let bytes = if before {
        None
    } else {
        Some(std::fs::read(records)?)
    };
    let state = f.invoke("agents_records", json!({}))?;
    assert_eq!(
        state,
        json!({
            "movedAside": null,
            "lockedPath": records.display().to_string(),
            "locked": why
        })
    );
    let vault = f.open()?;
    let request =
        json!({ "target": "cursor", "vault": vault, "agent": "cursor", "readOnly": false });
    // A plan only reads: shown, so Copy setup still works.
    let plan = f.invoke("agents_plan", json!({ "request": request }))?;
    let mut with_token = request.clone();
    with_token["token"] = plan["token"].clone();
    let refusal = json!({
        "kind": "connectionsLocked", "path": records.display().to_string(), "why": why
    });
    let refused = [
        f.call("agents_connect", json!({ "request": with_token })),
        f.call("agents_disconnect", json!({ "id": "c-1" })),
        f.call("agents_undo", json!({ "id": "c-1" })),
        f.call("agents_forget", json!({ "id": "c-1" })),
    ];
    for reply in refused {
        let error = reply.err().ok_or("refused")?;
        assert_eq!(
            (&error["code"], &error["refusal"]),
            (&json!("unavailable"), &refusal)
        );
    }
    // Nothing written: not the other app's file, not the records.
    assert!(!home.join(".cursor").exists());
    match bytes {
        Some(bytes) => assert_eq!(std::fs::read(records)?, bytes),
        None => assert!(records.is_dir()),
    }
    let parent = records.parent().ok_or("folder")?;
    for entry in std::fs::read_dir(parent)? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        assert!(!name.starts_with("connections.json."), "{name}");
    }
    Ok(())
}

#[test]
fn r_3_6_77_an_unreadable_record_file_refuses_every_change() -> TestResult {
    let f = Fixture::new()?;
    let home = f.isolate_connect()?;
    let records = home.parent().ok_or("base")?.join("connections.json");
    // A folder where the file should be: reading fails for every user, root included.
    std::fs::create_dir_all(records.join("inside"))?;
    refuses_every_change(&f, &home, &records, "unreadable")
}

#[test]
fn r_3_6_77_a_record_file_from_a_newer_version_refuses_every_change() -> TestResult {
    let f = Fixture::new()?;
    let home = f.isolate_connect()?;
    let records = home.parent().ok_or("base")?.join("connections.json");
    std::fs::write(
        &records,
        serde_json::to_string(&json!({ "version": 2, "connections": [{
            "id": "c-1", "target": "cursor", "vault": "/v", "vault_name": "V", "agent": "cursor",
            "read_only": false, "server": "allmend-v", "how": "file", "file": "/h/mcp.json",
            "entry": null, "backup": null, "created": false, "hash_after": null,
            "connected_at": "2026-11-29T10:00:00Z", "kind_of_thing": "v2 only"
        }] }))?,
    )?;
    // Still listed, as far as this build reads it.
    let listed = f.invoke("agents_connections", json!({}))?;
    assert_eq!(listed.as_array().map(Vec::len), Some(1));
    refuses_every_change(&f, &home, &records, "newerVersion")
}

#[cfg(unix)]
#[test]
fn r_3_6_77_connect_changes_nothing_when_the_records_cant_be_saved() -> TestResult {
    // Regression: the other app's file was changed first and the records saved after, so a
    // folder the records can't be written in left a connection nothing recorded.
    use std::os::unix::fs::PermissionsExt as _;
    let f = Fixture::new()?;
    let home = f.isolate_connect()?;
    let vault = f.open()?;
    let base = home.parent().ok_or("base")?.to_path_buf();
    let file = home.join(".cursor/mcp.json");
    std::fs::create_dir_all(file.parent().ok_or("folder")?)?;
    std::fs::write(&file, "{\"mcpServers\": {}}")?;
    let request =
        json!({ "target": "cursor", "vault": vault, "agent": "cursor", "readOnly": false });
    let plan = f.invoke("agents_plan", json!({ "request": request }))?;
    let mut with_token = request.clone();
    with_token["token"] = plan["token"].clone();
    // Write bits for others but not for this user, who owns it: root could still write it.
    std::fs::set_permissions(&base, std::fs::Permissions::from_mode(0o577))?;
    if std::fs::File::create(base.join(".probe")).is_ok() {
        std::fs::set_permissions(&base, std::fs::Permissions::from_mode(0o755))?;
        eprintln!("skipped: running as root, who may write any folder");
        return Ok(());
    }
    let refused = f.call("agents_connect", json!({ "request": with_token }));
    std::fs::set_permissions(&base, std::fs::Permissions::from_mode(0o755))?;
    assert_eq!(refused.err().ok_or("refused")?["code"], "io");
    assert_eq!(std::fs::read_to_string(&file)?, "{\"mcpServers\": {}}");
    let left: Vec<_> = std::fs::read_dir(file.parent().ok_or("folder")?)?.collect();
    assert_eq!(left.len(), 1, "no backup, no copy");
    assert!(!base.join("connections.json").exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn r_3_6_76_a_failed_command_and_the_terminal_steps_cross_the_bridge() -> TestResult {
    let fixture: Value =
        serde_json::from_str(include_str!("../../src/platform/fixtures/agents.json"))?;
    let f = Fixture::new()?;
    let home = f.isolate_connect()?;
    let vault = f.open()?;
    // A stand-in `openclaw` whose command fails.
    let program = home.parent().ok_or("base")?.join("bin/openclaw");
    // Written by a shell child: this process never holds it open for writing, so a test thread
    // forking meanwhile can't make running it fail with "Text file busy" (ETXTBSY).
    let mut writer = std::process::Command::new("/bin/sh")
        .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
        .arg(&program)
        .stdin(std::process::Stdio::piped())
        .spawn()?;
    std::io::Write::write_all(
        &mut writer.stdin.take().ok_or("stdin")?,
        b"#!/bin/sh\necho 'no gateway' >&2; exit 3\n",
    )?;
    assert!(writer.wait()?.success());
    let request =
        json!({ "target": "openclaw", "vault": vault, "agent": "claw", "readOnly": false });
    let plan = f.invoke("agents_plan", json!({ "request": request }))?;
    let mut with_token = request.clone();
    with_token["token"] = plan["token"].clone();
    let failed = f.invoke("agents_connect", json!({ "request": with_token }))?;
    assert_eq!(keys(&failed), keys(&fixture["failed"]));
    assert!(
        failed["output"]
            .as_str()
            .ok_or("output")?
            .contains("no gateway")
    );
    // "Use allmend in my terminal": add, then Undo, in the fixture's home.
    let available = f.invoke("agents_terminal", json!({}))?;
    assert_eq!(keys(&available), keys(&fixture["terminalAvailable"]));
    assert_eq!(available["state"], "available");
    let added = f.invoke("agents_terminal_add", json!({}))?;
    assert_eq!(added["state"], "added");
    assert!(std::fs::read_to_string(home.join(".zshrc"))?.contains("# >>> allmend >>>"));
    let undone = f.invoke("agents_terminal_undo", json!({}))?;
    assert_eq!(undone["state"], "available");
    Ok(())
}

// R-3.3.93: "Check connection" for a sandbox across the bridge as the dialog calls it: start, a
// sandbox answering (here `allmend check`'s own side, on the same folder), the status with the
// four lines; the app's watcher sees the sandbox's event. Cancel removes the check.
#[test]
fn r_3_3_93_a_sandbox_check_crosses_the_bridge() -> TestResult {
    use vault_core::vault::NativeFs;
    use vault_core::vault::probe::{self, Timings};
    let f = Fixture::new()?;
    let vault = f.open()?;
    std::thread::sleep(Duration::from_millis(200)); // the watcher is live
    // The replies keep the shapes of app/src/platform/fixtures/agents.json, which the UI's
    // decoders are tested against.
    let fixture: Value =
        serde_json::from_str(include_str!("../../src/platform/fixtures/agents.json"))?;
    // The dialog's claim of how long the code works is the core's (connect.probe.run).
    let en: Value = serde_json::from_str(include_str!("../../src/i18n/locales/en-US.json"))?;
    let lifetime = format!("{} minutes", probe::CODE_LIFETIME.as_mins());
    assert!(
        en["connect.probe.run"]
            .as_str()
            .is_some_and(|t| t.contains(&lifetime)),
        "{}",
        en["connect.probe.run"]
    );
    let started = f.invoke("agents_check_start", json!({ "vault": vault }))?;
    assert_eq!(keys(&started), keys(&fixture["checkStarted"]));
    let code = started["code"].as_str().ok_or("code")?.to_owned();
    assert_eq!(code.len(), probe::CODE_LEN);
    let status = f.invoke(
        "agents_check_status",
        json!({ "vault": vault, "code": code }),
    )?;
    assert_eq!(status, fixture["checkWaiting"]);
    let sandbox = std::thread::spawn({
        let (root, code) = (f.root.clone(), code.clone());
        move || probe::sandbox(&NativeFs::new(root), &code, Timings::default())
    });
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    let done = loop {
        let status = f.invoke(
            "agents_check_status",
            json!({ "vault": vault, "code": code }),
        )?;
        if status["state"] == "done" {
            break status;
        }
        if std::time::Instant::now() > deadline {
            return Err(format!("never done: {status}").into());
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(keys(&done), keys(&fixture["checkDone"]));
    // Every key, `mount` too, even when it is null.
    assert_eq!(keys(&done["result"]), keys(&fixture["checkDone"]["result"]));
    let result = &done["result"];
    assert!(
        ui_list("MOUNTS")
            .iter()
            .any(|m| result["mount"] == m.as_str()),
        "{done}"
    );
    for line in [
        "same_vault",
        "writes_reach_app",
        "locks_shared",
        "owned_by_you",
    ] {
        assert_eq!(result[line], "pass", "{line}: {done}");
    }
    assert!(matches!(
        sandbox.join().map_err(|_| "sandbox panicked")??,
        probe::SandboxOutcome::Checked { .. }
    ));
    f.invoke(
        "agents_check_cancel",
        json!({ "vault": vault, "code": code }),
    )?;
    let gone = f.invoke(
        "agents_check_status",
        json!({ "vault": vault, "code": code }),
    )?;
    assert_eq!(gone, json!({ "state": "gone" }));
    assert_eq!(
        f.error_code(
            "agents_check_status",
            json!({ "vault": vault, "code": "nope" })
        ),
        Some(json!("invalid"))
    );
    Ok(())
}

// R-3.6.87: the setting crosses the bridge; an interval it doesn't offer is refused. The
// intervals are the ones the UI offers: the fixture's, which agents.test.ts pins to
// CHANGE_CHECK_CHOICES and DEFAULT_CHANGE_CHECK.
#[test]
fn r_3_6_87_the_change_check_setting_crosses_the_bridge() -> TestResult {
    use vault_app::changes::{CHOICES, DEFAULT_SECS};
    let fixture: Value =
        serde_json::from_str(include_str!("../../src/platform/fixtures/agents.json"))?;
    assert_eq!(fixture["changeCheck"]["choices"], json!(CHOICES));
    assert_eq!(fixture["changeCheck"]["default"], json!(DEFAULT_SECS));
    let f = Fixture::new()?;
    for seconds in CHOICES {
        f.invoke("agents_set_change_check", json!({ "seconds": seconds }))?;
    }
    assert_eq!(
        f.error_code("agents_set_change_check", json!({ "seconds": 3 })),
        Some(json!("invalid"))
    );
    Ok(())
}

/// Notes `n` reads in the read log of the vault at `root`, as `allmend mcp` does (R-3.3.97).
fn record_reads(root: &Path, n: usize) -> TestResult {
    use vault_core::vault::reads::{self, Read, ReadKind};
    let fs = vault_core::vault::NativeFs::new(root);
    for k in 0..n {
        let read = Read {
            time: "2026-11-30T10:00:00Z".parse::<jiff::Timestamp>()?
                + jiff::SignedDuration::from_hours(i64::try_from(k)? * 24),
            actor: "agent:claude".into(),
            instance: None,
            kind: ReadKind::Note,
            path: Some("Inbox.md".into()),
            id: None,
            task: None,
        };
        reads::record(&fs, &read)?;
    }
    Ok(())
}

// R-3.6.90, R-3.3.97: the read log's switch and "Forget what agents read" across the bridge, over
// every open vault: the switch reads off while any vault has it off, a change and a forget reach
// every vault in scope, and the forgotten reads are summed (review finding app-shell#1).
#[test]
fn r_3_6_90_the_read_log_commands_cover_every_vault_in_scope() -> TestResult {
    let f = Fixture::new()?;
    let first = f.open()?;
    let other = second_vault(&f, "Team")?;
    let second = f.open_folder(&other)?;
    let all = json!({ "kind": "all" });
    let one = |id: &str| json!({ "kind": "vault", "vault": id });
    let enabled = |scope: Value| f.invoke("core_reads_enabled", json!({ "scope": scope }));
    assert_eq!(enabled(all.clone())?, json!(true));
    f.invoke(
        "core_set_reads_enabled",
        json!({ "scope": one(&second), "on": false }),
    )?;
    assert_eq!(enabled(all.clone())?, json!(false));
    assert_eq!(enabled(one(&first))?, json!(true));
    assert_eq!(enabled(one(&second))?, json!(false));
    f.invoke(
        "core_set_reads_enabled",
        json!({ "scope": all.clone(), "on": true }),
    )?;
    assert_eq!(enabled(one(&first))?, json!(true));
    assert_eq!(enabled(one(&second))?, json!(true));
    // Forgetting: the reads of both vaults, summed; then nothing is left.
    record_reads(&f.root, 2)?;
    record_reads(&other, 3)?;
    let forget = |scope: Value| f.invoke("core_forget_reads", json!({ "scope": scope }));
    assert_eq!(forget(all.clone())?, json!(5));
    assert_eq!(forget(all)?, json!(0));
    // One vault's alone.
    record_reads(&f.root, 1)?;
    record_reads(&other, 4)?;
    assert_eq!(forget(one(&second))?, json!(4));
    assert_eq!(forget(one(&first))?, json!(1));
    // An unknown vault.
    for (cmd, args) in [
        ("core_reads_enabled", json!({ "scope": one("nope") })),
        (
            "core_set_reads_enabled",
            json!({ "scope": one("nope"), "on": true }),
        ),
        ("core_forget_reads", json!({ "scope": one("nope") })),
    ] {
        assert_eq!(f.error_code(cmd, args), Some(json!("notFound")), "{cmd}");
    }
    Ok(())
}

#[test]
fn r_3_10_36_r_3_10_37_the_agents_activity_and_reads_cross_the_bridge() -> TestResult {
    // R-3.10.37: activity counts agents' changes only; the app's writes are a person's.
    // R-3.10.36: the read log, as `allmend mcp` writes it, grouped for the timeline, each group
    // carrying its vault.
    let f = Fixture::new()?;
    let id = f.open()?;
    // A change through the app: a person's, so no agent's activity.
    let inbox = std::fs::read_to_string(f.root.join("Inbox.md"))?;
    let note = f.invoke("core_read_note", json!({ "vault": id, "path": "Inbox.md" }))?;
    f.invoke(
        "core_apply_ops",
        json!({ "vault": id, "ops": [{ "kind": "write_note", "vault": id, "path": "Inbox.md", "expected": note["hash"], "text": format!("{inbox}- [ ] Mine\n") }] }),
    )?;
    let activity = f.invoke("core_agent_activity", json!({ "scope": { "kind": "all" } }))?;
    assert_eq!(activity, json!([]));
    // An agent's change, as `allmend mcp` writes it with its own session on the folder.
    {
        let mut agent = vault_core::session::Session::open(
            "agent",
            std::sync::Arc::new(vault_core::vault::NativeFs::new(&f.root)),
            vault_core::vault::VaultEnv::system()?,
        )?;
        let path = vault_core::paths::VaultPath::new("Agent.md")?;
        agent.apply_ops(
            &[vault_core::session::api::Op::WriteNote {
                vault: "agent".into(),
                path,
                expected: None,
                text: "# Agent\n\n- [ ] Theirs\n".into(),
            }],
            &vault_core::history::Actor::Agent("scout".into()),
        )?;
    }
    let activity = f.invoke("core_agent_activity", json!({ "scope": { "kind": "all" } }))?;
    assert_eq!(activity.as_array().map(Vec::len), Some(1), "{activity}");
    assert_eq!(activity[0]["vault"], json!(id));
    assert_eq!(activity[0]["name"], "scout");
    let days = activity[0]["days"].as_array().ok_or("days")?;
    assert_eq!(days.len(), 7);
    // The counts are flattened into each day: a plain object of the day and four numbers.
    let last = days.last().ok_or("a day")?;
    assert!(last["day"].is_string(), "{last}");
    assert_eq!(last["created"], 1, "{last}");
    assert_eq!(last["edited"], 1, "{last}");
    assert_eq!(last["completed"], 0, "{last}");
    assert_eq!(last["asked"], 0, "{last}");
    assert_eq!(activity[0]["week"]["created"], 1);
    // The same loose read on the same day in two vaults: two groups, told apart by vault.
    let other = second_vault(&f, "Team")?;
    let second = f.open_folder(&other)?;
    let today = jiff::Timestamp::now().strftime("%Y-%m-%d").to_string();
    for root in [&f.root, &other] {
        let reads = root.join(".allmend/local/reads");
        std::fs::create_dir_all(&reads)?;
        std::fs::write(
            reads.join(format!("{today}.jsonl")),
            format!(
                "{{\"time\":\"{today}T00:00:01Z\",\"actor\":\"agent:claude\",\"kind\":\"note\",\"path\":\"Inbox.md\"}}\n"
            ),
        )?;
    }
    let groups = f.invoke(
        "core_agent_reads",
        json!({ "scope": { "kind": "all" }, "filter": { "actor": "agent:Claude" } }),
    )?;
    assert_eq!(groups.as_array().map(Vec::len), Some(2), "{groups}");
    let mut vaults: Vec<&Value> = groups
        .as_array()
        .into_iter()
        .flatten()
        .map(|g| &g["vault"])
        .collect();
    vaults.sort_by_key(|v| v.as_str().map(str::to_owned));
    let mut expected = [json!(id), json!(second)];
    expected.sort_by_key(|v| v.as_str().map(str::to_owned));
    assert_eq!(vaults, expected.iter().collect::<Vec<_>>());
    assert_eq!(groups[0]["actor"], "agent:claude");
    assert_eq!(groups[0]["task"], Value::Null);
    assert_eq!(groups[0]["reads"][0]["path"], "Inbox.md");
    assert_eq!(groups[0]["reads"][0]["kind"], "note");
    assert_eq!(
        f.error_code(
            "core_agent_reads",
            json!({ "scope": { "vault": id, "kind": "vault" }, "filter": { "since": "yesterday" } })
        ),
        Some(json!("invalid"))
    );
    Ok(())
}

#[test]
fn r_3_10_40_an_embed_is_drawn_across_the_bridge() -> TestResult {
    // R-3.10.40: an embed's section, its parse and the embeds inside it come in one call.
    let f = Fixture::new()?;
    let id = f.open()?;
    f.invoke(
        "core_apply_ops",
        json!({ "vault": id, "ops": [
            { "kind": "write_note", "vault": id, "path": "Plan.md", "expected": null, "text": "# Plan\n\n## Goals\n\nShip it.\n\n![[Plan]]\n" },
        ] }),
    )?;
    let e = f.invoke(
        "core_embed",
        json!({ "vault": id, "from": "Inbox.md", "link": { "kind": "embed", "syntax": "wiki", "target": "Plan", "heading": "goals" } }),
    )?;
    assert_eq!(e["kind"], "note");
    assert_eq!(e["heading"], "Goals");
    assert_eq!(e["line"], 3);
    assert_eq!(e["text"], "Ship it.\n\n![[Plan]]\n");
    assert_eq!(e["embeds"][0]["embed"]["kind"], "cycle");
    assert!(e["parsed"]["links"].is_array());
    let missing = f.invoke(
        "core_embed",
        json!({ "vault": id, "from": "Inbox.md", "link": { "kind": "embed", "syntax": "wiki", "target": "Nowhere" } }),
    )?;
    assert_eq!(missing, json!({ "kind": "missing" }));
    Ok(())
}

#[test]
fn r_3_3_99_r_3_10_39_bookmarks_and_templates_cross_the_bridge() -> TestResult {
    // R-3.3.99, R-3.10.39: the commands take the UI's argument names and answer in the shapes
    // app/src/core/types.ts declares (`cursor` a number or null, never left out).
    let f = Fixture::new()?;
    let id = f.open()?;
    f.invoke(
        "core_apply_ops",
        json!({ "vault": id, "ops": [
            { "kind": "write_note", "vault": id, "path": "templates/Meeting.md", "expected": null, "text": "# Meeting\n\nFor {{title}}: {{cursor}}\n" },
            { "kind": "write_note", "vault": id, "path": "templates/Plain.md", "expected": null, "text": "# Plain\n\nNotes\n" },
            { "kind": "write_note", "vault": id, "path": "Plan.md", "expected": null, "text": "# Plan\n" },
            { "kind": "write_note", "vault": id, "path": "Bookmarks.md", "expected": null, "text": "# Bookmarks\n\n- [[Plan]]\n- [[Gone]]\n" },
        ] }),
    )?;
    let templates = f.invoke("core_templates", json!({ "vault": id }))?;
    let meeting = templates
        .as_array()
        .and_then(|t| t.iter().find(|n| n["path"] == "templates/Meeting.md"))
        .ok_or("no Meeting template")?;
    assert_eq!(meeting["title"], "Meeting");
    let into = f.invoke(
        "core_template_text",
        json!({ "vault": id, "template": "templates/Meeting.md", "into": "Plan.md" }),
    )?;
    assert_eq!(
        into,
        json!({ "text": "For Plan: \n", "cursor": "For Plan: ".len() })
    );
    let plain = f.invoke(
        "core_template_text",
        json!({ "vault": id, "template": "templates/Plain.md", "into": null }),
    )?;
    assert_eq!(plain, json!({ "text": "Notes\n", "cursor": null }));
    let unknown = f
        .call(
            "core_template_text",
            json!({ "vault": id, "template": "templates/Nope.md", "into": null }),
        )
        .err()
        .ok_or("an unknown template is refused")?;
    assert_eq!(
        (&unknown["code"], &unknown["field"]),
        (&json!("notFound"), &json!("template"))
    );
    let b = f.invoke("core_bookmarks", json!({ "vault": id }))?;
    assert_eq!(b["vault"], json!(id));
    assert_eq!(b["path"], "Bookmarks.md");
    let items = b["items"].as_array().ok_or("items")?;
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["line"], 3);
    assert_eq!(items[0]["link"]["target"], "Plan");
    assert_eq!(items[0]["text"], Value::Null);
    assert_eq!(items[0]["state"]["kind"], "note");
    assert_eq!(items[0]["state"]["path"], "Plan.md");
    assert_eq!(items[1]["line"], 4);
    assert_eq!(items[1]["state"]["kind"], "missing");
    Ok(())
}

#[test]
fn r_3_10_38_links_are_written_and_read_across_the_bridge() -> TestResult {
    // R-3.10.38: a link written for a note resolves back to it; chips and cards read the index;
    // a task without an id is given one by `ensure_id` (R-3.6.21).
    let f = Fixture::new()?;
    let id = f.open()?;
    let note = f.invoke("core_read_note", json!({ "vault": id, "path": "Inbox.md" }))?;
    f.invoke(
        "core_apply_ops",
        json!({ "vault": id, "ops": [
            { "kind": "write_note", "vault": id, "path": "Inbox.md", "expected": note["hash"], "text": "# Inbox\n- [ ] Pay rent\n" },
            { "kind": "write_note", "vault": id, "path": "Plan.md", "expected": null, "text": "# Plan\n\nFirst line.\n" },
        ] }),
    )?;
    let link = f.invoke(
        "core_link_for",
        json!({ "vault": id, "from": "Inbox.md", "to": { "kind": "note", "path": "Plan.md" }, "text": "the plan", "inTableCell": false }),
    )?;
    assert_eq!(link, "[[Plan|the plan]]");
    assert_eq!(
        f.error_code(
            "core_link_for",
            json!({ "vault": id, "from": "Inbox.md", "to": { "kind": "note", "path": "Plan.md" }, "text": "a ]", "inTableCell": false })
        ),
        Some(json!("invalid"))
    );
    let states = f.invoke(
        "core_link_states",
        json!({ "vault": id, "from": "Inbox.md", "links": [{ "kind": "note", "syntax": "wiki", "target": "Plan" }, { "kind": "note", "syntax": "wiki", "target": "Nowhere" }] }),
    )?;
    assert_eq!(states[0]["kind"], "note");
    assert_eq!(states[0]["title"], "Plan");
    assert_eq!(states[1]["kind"], "missing");
    let card = f.invoke(
        "core_link_preview",
        json!({ "vault": id, "from": "Inbox.md", "link": { "kind": "note", "syntax": "wiki", "target": "Plan" } }),
    )?;
    // Each line as plain text parts (R-3.10.38, friendlier-linking §3.1), not source text.
    assert_eq!(
        card["lines"],
        json!([[{ "kind": "text", "text": "First line." }]])
    );
    // `[[@` offers the task without an id; `ensure_id` gives it one, in the file.
    let hits = f.invoke(
        "core_suggest",
        json!({ "scope": { "kind": "all" }, "text": "Pay rent", "kinds": ["tasks"] }),
    )?;
    assert_eq!(hits[0]["insert"], "");
    let result = f.invoke(
        "core_apply_ops",
        json!({ "vault": id, "ops": [{ "kind": "ensure_id", "task": hits[0]["task"] }] }),
    )?;
    let given = result["task"]["id"].as_str().unwrap_or_default().to_owned();
    assert!(given.starts_with("t-"), "{result}");
    let text = std::fs::read_to_string(f.root.join("Inbox.md"))?;
    assert!(
        text.contains(&format!("- [ ] Pay rent @id({given})")),
        "{text}"
    );
    Ok(())
}

/// The vault's history records, as many as the log holds.
fn history_len(root: &Path) -> Result<usize, Box<dyn std::error::Error>> {
    let log = std::fs::read_to_string(root.join(".allmend/local/history/log.jsonl"))?;
    Ok(log.lines().filter(|l| !l.is_empty()).count())
}

#[test]
fn r_3_10_41_versions_restore_and_recently_deleted_cross_the_bridge() -> TestResult {
    // R-3.10.41, R-3.3.100: the history commands take the arguments app/src/core/tauri.ts sends
    // (`expected` null or left out), answer in its types' shapes, and write as the app.
    let f = Fixture::new()?;
    let id = f.open()?;
    assert_eq!(
        f.invoke("core_list_vaults", json!({}))?[0]["history_days"],
        30
    );
    let write = |text: &str, expected: &Value| {
        f.invoke(
            "core_apply_ops",
            json!({ "vault": id, "ops": [{ "kind": "write_note", "vault": id, "path": "Plan.md", "expected": expected, "text": text }] }),
        )
    };
    let first = write("# Plan\n\nOne\n", &Value::Null)?["files"][0]["hash"].clone();
    let now = write("# Plan\n\nOne\nTwo\n", &first)?["files"][0]["hash"].clone();
    let versions = f.invoke(
        "core_note_versions",
        json!({ "vault": id, "path": "Plan.md", "limit": null }),
    )?;
    assert_eq!(
        (&versions["vault"], &versions["path"]),
        (&json!(id), &json!("Plan.md"))
    );
    let list: Vec<&Value> = versions["groups"]
        .as_array()
        .ok_or("groups")?
        .iter()
        .flat_map(|g| g["versions"].as_array().into_iter().flatten())
        .collect();
    assert_eq!(
        list.iter().map(|v| &v["hash"]).collect::<Vec<_>>(),
        [&now, &first]
    );
    let page = f.invoke(
        "core_note_versions",
        json!({ "vault": id, "path": "Plan.md", "limit": 1 }),
    )?;
    assert_eq!(page["more"], true);
    let older = list.get(1).ok_or("older")?["change"].clone();
    let read = f.invoke(
        "core_read_version",
        json!({ "vault": id, "path": "Plan.md", "change": older }),
    )?;
    assert_eq!(
        (&read["text"], &read["hash"]),
        (&json!("# Plan\n\nOne\n"), &first)
    );
    assert_eq!(
        read["compare"].as_array().and_then(|c| c.last()),
        Some(&json!({ "kind": "added", "text": "Two" }))
    );
    // A stale hash writes nothing; the hash as read restores, as the app.
    let count = history_len(&f.root)?;
    assert_eq!(
        f.error_code(
            "core_restore_version",
            json!({ "vault": id, "path": "Plan.md", "change": older, "expected": first }),
        ),
        Some(json!("conflict"))
    );
    assert_eq!(history_len(&f.root)?, count);
    let restored = f.invoke(
        "core_restore_version",
        json!({ "vault": id, "path": "Plan.md", "change": older, "expected": now }),
    )?;
    assert_eq!(restored["changes"].as_array().map(Vec::len), Some(1));
    let feed = f.invoke(
        "core_history",
        json!({ "scope": { "kind": "all" }, "filter": { "limit": 1 } }),
    )?;
    assert_eq!(feed[0]["actor"], "app");
    assert_eq!(
        std::fs::read_to_string(f.root.join("Plan.md"))?,
        "# Plan\n\nOne\n"
    );
    // Recently deleted lists the delete; restoring it with `expected` left out brings it back.
    f.invoke(
        "core_apply_ops",
        json!({ "vault": id, "ops": [{ "kind": "delete_note", "path": "Plan.md" }] }),
    )?;
    let deleted = f.invoke("core_deleted_notes", json!({ "vault": id, "since": null }))?;
    let gone = deleted
        .as_array()
        .and_then(|d| d.iter().find(|n| n["path"] == "Plan.md"))
        .ok_or("Plan.md is not listed as deleted")?;
    assert_eq!(
        (&gone["title"], &gone["actor"]),
        (&json!("Plan"), &json!("app"))
    );
    let back = f.invoke(
        "core_restore_version",
        json!({ "vault": id, "path": "Plan.md", "change": gone["change"] }),
    )?;
    assert_eq!(back["created"], "Plan.md");
    assert!(f.root.join("Plan.md").exists());
    Ok(())
}

#[test]
fn r_3_10_42_bulk_undo_crosses_the_bridge() -> TestResult {
    // R-3.10.42: `request` in camelCase (`actorKind`, `until`) and `dryRun` arrive as the UI
    // sends them; a dry run writes nothing; the run covers only what it showed; "Undo" takes
    // the run back through `core_undo_changes`.
    let f = Fixture::new()?;
    let id = f.open()?;
    let put = |path: &str, text: &str| {
        f.invoke(
            "core_apply_ops",
            json!({ "vault": id, "ops": [{ "kind": "write_note", "vault": id, "path": path, "expected": null, "text": text }] }),
        )
    };
    put("Plan.md", "# Plan\n")?;
    let feed = f.invoke(
        "core_history",
        json!({ "scope": { "kind": "all" }, "filter": { "limit": 1 } }),
    )?;
    let since = feed[0]["at"].clone();
    put("Ideas.md", "# Ideas\n")?;
    let count = history_len(&f.root)?;
    let dry = f.invoke(
        "core_undo_since",
        json!({ "vault": id, "request": { "since": since, "actor": "app" }, "dryRun": true }),
    )?;
    assert_eq!(dry["dry_run"], true);
    let paths = |r: &Value| -> Vec<Value> {
        r["undone"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|u| u["path"].clone())
            .collect()
    };
    assert_eq!(paths(&dry), [json!("Ideas.md"), json!("Plan.md")]);
    assert_eq!(history_len(&f.root)?, count, "a dry run writes nothing");
    assert!(f.root.join("Plan.md").exists());
    assert_eq!(
        f.error_code(
            "core_undo_since",
            json!({ "vault": id, "request": { "since": since }, "dryRun": true }),
        ),
        Some(json!("invalid"))
    );
    let run = f.invoke(
        "core_undo_since",
        json!({ "vault": id, "request": { "since": since, "until": dry["until"], "actorKind": "people" }, "dryRun": false }),
    )?;
    assert_eq!(run["dry_run"], false);
    assert_eq!(paths(&run), paths(&dry));
    assert!(!f.root.join("Plan.md").exists());
    assert!(!f.root.join("Ideas.md").exists());
    let undos: Vec<Value> = run["undone"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|u| u["undo"].clone())
        .collect();
    let back = f.invoke(
        "core_undo_changes",
        json!({ "vault": id, "changes": undos, "dryRun": false }),
    )?;
    assert_eq!(back["undone"].as_array().map(Vec::len), Some(2));
    assert_eq!(std::fs::read_to_string(f.root.join("Plan.md"))?, "# Plan\n");
    assert_eq!(
        std::fs::read_to_string(f.root.join("Ideas.md"))?,
        "# Ideas\n"
    );
    assert_eq!(
        f.error_code(
            "core_undo_changes",
            json!({ "vault": id, "changes": ["not-an-id"], "dryRun": true }),
        ),
        Some(json!("invalid"))
    );
    Ok(())
}

#[test]
fn r_3_10_43_procedures_cross_the_bridge() -> TestResult {
    // R-3.10.43: `core_procedures` answers in app/src/core/types.ts's `ProcedureSummary`;
    // `start_procedure`, `complete` with `option` and `mark_procedure` go through `apply` with
    // the UI's argument names; an unknown vault is refused.
    let f = Fixture::new()?;
    let id = f.open()?;
    f.invoke(
        "core_apply_ops",
        json!({ "vault": id, "ops": [
            { "kind": "write_note", "vault": id, "path": "sops/Onboarding.md", "expected": null, "text": "---\ntype: procedure\ninputs: [client]\n---\n# Onboarding\n- [ ] Pick for {{client}}\n  - [ ] Small → [[#Small]]\n  - [ ] Large → [[#Large]]\n## Small\n- [ ] Small step\n## Large\n- [ ] Large step\n" },
            { "kind": "write_note", "vault": id, "path": "Plan.md", "expected": null, "text": "# Plan\n- [ ] Real\n" },
        ] }),
    )?;
    let list = f.invoke("core_procedures", json!({ "vault": id }))?;
    assert_eq!(
        list,
        json!([{ "vault": id, "path": "sops/Onboarding.md", "title": "Onboarding", "project": null, "inputs": ["client"] }])
    );
    // R-3.10.44: the offered ones, outside a project the vault-wide ones.
    let offered = f.invoke(
        "core_offered_procedures",
        json!({ "vault": id, "project": null }),
    )?;
    assert_eq!(offered, list);
    let started = f.invoke(
        "core_apply_ops",
        json!({ "vault": id, "ops": [
            { "kind": "start_procedure", "procedure": "sops/Onboarding.md", "inputs": { "client": "Acme" }, "target": { "kind": "note", "path": "Runs.md", "heading": null }, "title": null },
        ] }),
    )?;
    assert_eq!(started["created"], "Runs.md");
    let runs = f.invoke("core_read_note", json!({ "vault": id, "path": "Runs.md" }))?;
    let text = runs["text"].as_str().ok_or("text")?.to_owned();
    assert!(text.contains("  - [ ] Pick for Acme @id("), "{text}");
    let line = 1 + text
        .lines()
        .position(|l| l.contains("Pick for Acme"))
        .ok_or("no decision")?;
    // R-3.10.44: the decision's panel has its options and its run, in the app's shapes.
    let detail = f.invoke(
        "core_get_task",
        json!({ "task": { "vault": id, "path": "Runs.md", "line": line, "id": null } }),
    )?;
    assert_eq!(detail["options"][1]["label"], "Large");
    assert_eq!(detail["options"][1]["number"], 2);
    assert_eq!(detail["run"]["procedure"]["path"], "sops/Onboarding.md");
    assert_eq!(detail["run"]["waiting"]["line"], line);
    assert_eq!(detail["run"]["changed"], false);
    f.invoke(
        "core_apply_ops",
        json!({ "vault": id, "ops": [
            { "kind": "complete", "task": { "vault": id, "path": "Runs.md", "line": line, "id": null }, "option": "Large" },
            { "kind": "mark_procedure", "note": "Plan.md" },
        ] }),
    )?;
    let runs = f.invoke("core_read_note", json!({ "vault": id, "path": "Runs.md" }))?;
    let text = runs["text"].as_str().ok_or("text")?;
    assert!(
        text.contains("Large step") && !text.contains("Small step"),
        "{text}"
    );
    let list = f.invoke("core_procedures", json!({ "vault": id }))?;
    assert_eq!(list.as_array().map(Vec::len), Some(2));
    let unknown = f
        .call("core_procedures", json!({ "vault": "nope" }))
        .err()
        .ok_or("an unknown vault is refused")?;
    assert_eq!(unknown["code"], "notFound");
    Ok(())
}

#[test]
fn r_3_10_44_offered_procedures_take_the_project_across_the_bridge() -> TestResult {
    // §Q4 (a), R-3.10.44: in a project (named by its key, letter case aside), its own
    // procedures first, then the vault-wide ones; the argument is `project`, so a misnamed one
    // (read as none) fails here. An unknown vault is refused.
    let f = Fixture::new()?;
    let id = f.open()?;
    f.invoke(
        "core_apply_ops",
        json!({ "vault": id, "ops": [
            { "kind": "write_note", "vault": id, "path": "sops/Onboarding.md", "expected": null, "text": "---\ntype: procedure\n---\n# Onboarding\n- [ ] Welcome\n" },
            { "kind": "write_note", "vault": id, "path": "Web/index.md", "expected": null, "text": "---\ntype: project\nkey: web\n---\n# Website\n" },
            { "kind": "write_note", "vault": id, "path": "Web/Release.md", "expected": null, "text": "---\ntype: procedure\n---\n# Release\n- [ ] Tag it\n" },
        ] }),
    )?;
    let titles = |v: &Value| -> Vec<(String, Value)> {
        v.as_array().map_or_else(Vec::new, |a| {
            a.iter()
                .map(|p| {
                    (
                        p["title"].as_str().unwrap_or("").to_owned(),
                        p["project"].clone(),
                    )
                })
                .collect()
        })
    };
    let offered = f.invoke(
        "core_offered_procedures",
        json!({ "vault": id, "project": "WEB" }),
    )?;
    assert_eq!(
        titles(&offered),
        [
            ("Release".to_owned(), json!("web")),
            ("Onboarding".to_owned(), Value::Null),
        ]
    );
    let outside = f.invoke(
        "core_offered_procedures",
        json!({ "vault": id, "project": null }),
    )?;
    assert_eq!(titles(&outside), [("Onboarding".to_owned(), Value::Null)]);
    let unknown = f
        .call(
            "core_offered_procedures",
            json!({ "vault": "nope", "project": null }),
        )
        .err()
        .ok_or("an unknown vault is refused")?;
    assert_eq!(unknown["code"], "notFound");
    Ok(())
}

#[test]
fn r_3_10_54_the_run_preview_crosses_the_bridge() -> TestResult {
    // R-3.10.54: `core_preview_run { vault, request }` gives what the run would hold, in the
    // app's shape, writes nothing, and refuses a value as `start_procedure` does; an unknown
    // vault is refused.
    let f = Fixture::new()?;
    let id = f.open()?;
    f.invoke(
        "core_apply_ops",
        json!({ "vault": id, "ops": [
            { "kind": "write_note", "vault": id, "path": "sops/Onboarding.md", "expected": null, "text": "---\ntype: procedure\ninputs: [client]\n---\n# Onboarding\n- [ ] Call {{client}} @due(+2d)\n- [ ] Pick\n  - [ ] Large → [[#Large]]\n  - [ ] Small\n## Large\n- [ ] Large step for {{client}}\n" },
        ] }),
    )?;
    let history = || {
        f.invoke(
            "core_history",
            json!({ "scope": { "kind": "all" }, "filter": {} }),
        )
    };
    // Taken before any preview, so both the one given and the one refused are held to it.
    let before = (history()?, vault_files(&f.root)?);
    let request = json!({ "procedure": "sops/Onboarding.md", "inputs": { "client": "Acme" }, "target": null });
    let p = f.invoke(
        "core_preview_run",
        json!({ "vault": id, "request": request }),
    )?;
    assert_eq!(
        (history()?, vault_files(&f.root)?),
        before,
        "the preview writes nothing"
    );
    assert_eq!(p["title"], "Onboarding: Acme");
    assert_eq!(p["target"], json!({ "kind": "inbox" }));
    assert_eq!(p["steps"][0]["title"], "Call Acme");
    assert!(p["steps"][0]["due"].as_str().is_some_and(|d| d.len() == 10));
    assert_eq!(p["steps"][1]["decision"], true);
    assert_eq!(
        p["steps"][1]["options"],
        json!([{ "label": "Large", "section": "Large" }, { "label": "Small", "section": null }])
    );
    assert_eq!(p["sections"][0]["steps"][0]["title"], "Large step for Acme");
    let refused = f
        .call(
            "core_preview_run",
            json!({ "vault": id, "request": { "procedure": "sops/Onboarding.md", "inputs": { "client": "Acme @due(+1d)" } } }),
        )
        .err()
        .ok_or("a value that changes the steps is refused")?;
    assert_eq!(refused["field"], "inputs");
    assert_eq!(
        refused["refusal"],
        json!({ "kind": "invalidInput", "input": "client" })
    );
    assert_eq!(
        (history()?, vault_files(&f.root)?),
        before,
        "the refused preview writes nothing"
    );
    let unknown = f
        .call(
            "core_preview_run",
            json!({ "vault": "nope", "request": request }),
        )
        .err()
        .ok_or("an unknown vault is refused")?;
    assert_eq!(unknown["code"], "notFound");
    Ok(())
}

#[test]
fn r_3_2_48_the_pdf_commands_and_the_vault_s_scan_cross_the_bridge() -> TestResult {
    use vault_core::pdf::PdfState;
    use vault_core::pdf::cache::{CacheEntry, PageText};

    let f = Fixture::new()?;
    // A PDF whose text the cache holds already: the scan the vault starts on opening takes it
    // in from the cache, without reading it.
    let bytes = test_support::pdf::text_pdf(&["the zebra crossing"]);
    std::fs::create_dir_all(f.root.join("docs"))?;
    std::fs::write(f.root.join("docs/contract.pdf"), &bytes)?;
    let hash = vault_core::vault::ContentHash::of(&bytes).to_hex();
    let mut entry = CacheEntry::new();
    entry.pages = 1;
    entry.read = vec![PageText {
        page: 1,
        text: "the zebra crossing".into(),
    }];
    entry.next = 2;
    entry.state = PdfState::Done;
    let cache = f.root.join(".allmend/local/extract/v1");
    std::fs::create_dir_all(&cache)?;
    std::fs::write(cache.join(format!("{hash}.json")), entry.to_json()?)?;
    let id = f.open()?;
    let scope = json!({ "kind": "vault", "vault": id });
    let files = |text: &str| {
        f.invoke(
            "core_search",
            json!({ "scope": scope, "request": { "text": text, "kind": "files", "locale": "en-GB" } }),
        )
    };
    let start = std::time::Instant::now();
    while files("zebra")?["hits"].as_array().is_none_or(Vec::is_empty) {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "the scan never took the PDF in"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(files("zebra")?["hits"][0]["path"], "docs/contract.pdf");
    let status = f.invoke(
        "core_search_status",
        json!({ "scope": scope, "locale": "en-GB" }),
    )?;
    assert_eq!(status[0]["vault"], id.as_str());
    assert_eq!(status[0]["pdfs"]["total"], 1);
    assert_eq!(status[0]["pdfs"]["done"], 1);
    // Always on (§Q8 (b)): there is no switch, and no command for one.
    assert!(status[0]["pdfs"].get("enabled").is_none());
    assert!(
        f.invoke(
            "core_set_pdf_search",
            json!({ "vault": id, "enabled": false })
        )
        .is_err()
    );
    assert!(!f.root.join(".allmend/local/extract/settings.json").exists());
    // "Read PDFs again" crosses the bridge, answers how many PDFs there are and wakes the scan,
    // which reads the PDF anew with the helper. That reading again forgets the text read is
    // pinned in vault-core (r_3_2_48_read_pdfs_again_empties_the_cache_and_reads_them_anew).
    assert_eq!(
        f.invoke("core_read_pdfs_again", json!({ "vault": id }))?,
        json!(1)
    );
    wait_until_read(&f, &id, 1)?;
    assert_eq!(files("zebra")?["hits"][0]["path"], "docs/contract.pdf");
    f.invoke("core_close_vault", json!({ "vault": id }))?;
    Ok(())
}

/// Waits until the scan has read `n` of the vault's PDFs to the end or found them not readable
/// (R-3.3.76's "N of M read") and is idle; the status then.
fn wait_until_read(f: &Fixture, id: &str, n: usize) -> Result<Value, String> {
    let start = std::time::Instant::now();
    loop {
        let status = f.invoke(
            "core_search_status",
            json!({ "scope": { "kind": "vault", "vault": id }, "locale": "en-GB" }),
        )?;
        let pdfs = &status[0]["pdfs"];
        if pdfs["read"] == n && pdfs["total"] == n && status[0]["scanning"] != true {
            return Ok(status);
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "the scan never read the PDFs: {status}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

// R-3.2.48, E9 (regression: the bridge tests' PDFs were read with the sidecar beside the test
// binary, which isn't there, so a scan that woke while a test's PDF existed logged "the PDF
// helper could not be started" and failed every test after it): PDFs added through the bridge
// while the vault is open are read by its scan, a real one to its text and one that is no PDF
// as unreadable, with no error log.
#[test]
fn r_3_2_48_pdfs_added_to_an_open_vault_are_read_by_its_scan() -> TestResult {
    let f = Fixture::new()?;
    let id = f.open()?;
    f.add_file(
        &id,
        "Work/Clients",
        "Offer.pdf",
        test_support::pdf::text_pdf(&["the walrus clause"]),
    )
    .map_err(|e| e.to_string())?;
    let not_a_pdf: Vec<u8> = (0..=255u8).cycle().take(5_000).collect();
    f.add_attachment(&id, "Inbox.md", "Scan.pdf", not_a_pdf)
        .map_err(|e| e.to_string())?;
    let status = wait_until_read(&f, &id, 2)?;
    let pdfs = &status[0]["pdfs"];
    assert_eq!(pdfs["done"], 1, "{status}");
    assert_eq!(
        pdfs["not_read"][0]["path"], "attachments/Scan.pdf",
        "{status}"
    );
    assert_eq!(pdfs["not_read"][0]["state"], "unreadable", "{status}");
    let hits = f.invoke(
        "core_search",
        json!({ "scope": { "kind": "vault", "vault": id },
                "request": { "text": "walrus", "kind": "files", "locale": "en-GB" } }),
    )?;
    assert_eq!(hits["hits"][0]["path"], "Work/Clients/Offer.pdf", "{hits}");
    assert_eq!(hits["hits"][0]["page"], 1, "{hits}");
    f.invoke("core_close_vault", json!({ "vault": id }))?;
    Ok(())
}

// E9 (regression: the vaults a test opened were never closed, so a PDF scan woken after the
// fixture's folder was deleted failed to update the search index and logged an error that failed
// every test after it): dropping the fixture stops its vaults' scans before the folder goes.
#[test]
fn the_fixture_stops_its_vaults_scans_before_its_folder_is_deleted() -> TestResult {
    let open = {
        let f = Fixture::new()?;
        let id = f.open()?;
        let not_a_pdf: Vec<u8> = (0..=255u8).cycle().take(5_000).collect();
        f.add_file(&id, "Work", "Scan.pdf", not_a_pdf)
            .map_err(|e| e.to_string())?;
        wait_until_read(&f, &id, 1)?;
        f.app
            .state::<Vaults>()
            .listed()
            .into_iter()
            .find(|v| v.id == id)
            .ok_or("the vault is open")?
    };
    // A scan still running would now drop the PDF's entry from the index in the deleted folder.
    open.wake_pdfs();
    std::thread::sleep(Duration::from_secs(3));
    let log = shared_log().text();
    let errors = test_support::error_log_lines(&log);
    assert!(errors.is_empty(), "{}", errors.join("\n"));
    Ok(())
}

/// The change ids of a write, newest last (`ApplyResult.changes`).
fn changes_of(result: &Value) -> Vec<String> {
    result["changes"].as_array().map_or_else(Vec::new, |c| {
        c.iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect()
    })
}

// R-3.6.142, R-3.1.86: a sync tool's conflict copy crosses the bridge as a card with both
// versions and what differs; nothing is written until a choice, the choice is the app's, the
// copy goes only after the note holds the choice, and undoing its changes newest first brings
// both files back.
#[test]
fn r_3_6_142_a_conflict_copy_crosses_the_bridge_and_resolves_as_the_app() -> TestResult {
    let f = Fixture::new()?;
    let copy = "Meeting notes (Sam's conflicted copy 2026-12-03).md";
    let original = std::fs::read_to_string(f.root.join("Meeting notes.md"))?;
    let other = "# Meeting notes\n\n- [ ] Book the room for Friday\n";
    std::fs::write(f.root.join(copy), other)?;
    let id = f.open()?;
    let all = f.invoke("core_sync_conflicts", json!({ "scope": { "kind": "all" } }))?;
    let cards = all.as_array().ok_or("a list")?;
    assert_eq!(cards.len(), 1, "{all}");
    let card = &cards[0];
    assert_eq!(card["path"], "Meeting notes.md");
    assert_eq!(
        card["source"],
        json!({ "kind": "copy", "copy": copy, "tool": "dropbox" })
    );
    assert_eq!(card["this_text"], original.as_str());
    assert_eq!(card["other_text"], other);
    let kinds: Vec<&str> = card["differences"]
        .as_array()
        .ok_or("differences")?
        .iter()
        .filter_map(|d| d["kind"].as_str())
        .collect();
    assert!(
        kinds.contains(&"same") && kinds.contains(&"removed") && kinds.contains(&"added"),
        "{kinds:?}"
    );
    // Listing wrote nothing.
    assert!(f.root.join(copy).exists());
    let request = |hash: &Value| {
        json!({ "vault": id, "request": {
            "path": "Meeting notes.md", "copy": copy, "choice": "keep_other",
            "this_hash": hash, "other_hash": card["other_hash"] } })
    };
    // A version that changed since the card showed it is refused (R-3.6.142).
    let stale = json!("0".repeat(64));
    assert_eq!(
        f.error_code("core_resolve_sync_conflict", request(&stale)),
        Some(json!("conflict"))
    );
    let result = f.invoke("core_resolve_sync_conflict", request(&card["this_hash"]))?;
    assert_eq!(
        std::fs::read_to_string(f.root.join("Meeting notes.md"))?,
        other
    );
    assert!(!f.root.join(copy).exists());
    let history = f.invoke(
        "core_history",
        json!({ "scope": { "kind": "all" }, "filter": { "limit": 2 } }),
    )?;
    assert_eq!(history[0]["actor"], "app");
    let changes = changes_of(&result);
    assert_eq!(changes.len(), 2, "{result}");
    for change in changes.iter().rev() {
        f.invoke("core_undo", json!({ "vault": id, "change": change }))?;
    }
    assert_eq!(
        std::fs::read_to_string(f.root.join("Meeting notes.md"))?,
        original
    );
    assert_eq!(std::fs::read_to_string(f.root.join(copy))?, other);
    close_every_vault(&f)
}

// R-3.6.142, R-3.1.87: git's markers in a note cross as the same card, git's labels kept;
// Merge leaves no markers.
#[test]
fn r_3_6_142_git_markers_cross_the_bridge_and_merge() -> TestResult {
    let f = Fixture::new()?;
    let text = "# Plan\n\n<<<<<<< HEAD\n- [ ] Call Ann\n=======\n- [ ] Call Bob\n>>>>>>> laptop\n";
    std::fs::write(f.root.join("Plan.md"), text)?;
    let id = f.open()?;
    let all = f.invoke(
        "core_sync_conflicts",
        json!({ "scope": { "kind": "vault", "vault": id } }),
    )?;
    let card = &all[0];
    assert_eq!(card["path"], "Plan.md");
    assert_eq!(
        card["source"],
        json!({ "kind": "markers", "ours": "HEAD", "theirs": "laptop" })
    );
    f.invoke(
        "core_resolve_sync_conflict",
        json!({ "vault": id, "request": { "path": "Plan.md", "choice": "merge",
            "this_hash": card["this_hash"], "other_hash": card["other_hash"] } }),
    )?;
    let merged = std::fs::read_to_string(f.root.join("Plan.md"))?;
    assert!(
        !merged.contains("<<<<<<<") && !merged.contains(">>>>>>>"),
        "{merged}"
    );
    assert!(
        merged.contains("Call Ann") && merged.contains("Call Bob"),
        "{merged}"
    );
    assert_eq!(
        f.invoke("core_sync_conflicts", json!({ "scope": { "kind": "all" } }))?,
        json!([])
    );
    close_every_vault(&f)
}

// R-3.3.115, R-3.3.116, R-3.6.141: the app opens vaults with its device; another computer's
// stamp in `.allmend/local` gives the notice, which a dismissal hides on this device.
#[test]
fn r_3_6_141_another_computers_state_gives_the_notice_until_dismissed() -> TestResult {
    let f = Fixture::new()?;
    let base = f.root.parent().ok_or("a fixture folder")?;
    let vaults = f.app.state::<Vaults>();
    vaults.use_device_file(Some(base.join("data").join("allmend").join("device.json")));
    let device = vaults.device().ok_or("a device")?;
    assert_ne!(device.as_str(), "fedcba9876543210fedcba9876543210");
    // Made once: a second start reads the same.
    vaults.use_device_file(Some(base.join("data").join("allmend").join("device.json")));
    assert_eq!(vaults.device().ok_or("a device")?, device);
    let local = f.root.join(".allmend").join("local");
    std::fs::create_dir_all(&local)?;
    std::fs::write(
        local.join("device.json"),
        "{\"device\":\"fedcba9876543210fedcba9876543210\"}\n",
    )?;
    let id = f.open()?;
    let notice = f.invoke("core_sync_notice", json!({ "vault": id }))?;
    assert_eq!(notice["foreign"]["from_device"], "fedcba98", "{notice}");
    assert_eq!(notice["tools"], json!([]));
    // The vault is this device's now (R-3.3.116).
    assert!(std::fs::read_to_string(local.join("device.json"))?.contains(device.as_str()));
    f.invoke("core_dismiss_sync_notice", json!({ "vault": id }))?;
    assert_eq!(
        f.invoke("core_sync_notice", json!({ "vault": id }))?,
        Value::Null
    );
    close_every_vault(&f)
}

// R-3.3.116, R-3.1.86: the app stamps the vault with this computer too (its keyed machine hash
// and its name), so another account of this computer is no other computer and OneDrive's copies
// from it are known; a stamp another account of this computer wrote gives no notice and stays.
#[test]
fn r_3_3_116_the_stamp_records_this_computer_and_another_account_of_it_is_no_other() -> TestResult {
    let here = vault_core::vault::device::this_computer();
    let f = Fixture::new()?;
    let base = f.root.parent().ok_or("a fixture folder")?;
    let vaults = f.app.state::<Vaults>();
    vaults.use_device_file(Some(base.join("data").join("allmend").join("device.json")));
    f.open()?;
    let local = f.root.join(".allmend").join("local");
    let stamp: Value = serde_json::from_slice(&std::fs::read(local.join("device.json"))?)?;
    assert_eq!(stamp["machine"].as_str(), here.machine(), "{stamp}");
    let names: Vec<&str> = stamp["names"]
        .as_array()
        .map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_str).collect());
    assert_eq!(
        names,
        here.name().into_iter().collect::<Vec<_>>(),
        "{stamp}"
    );
    close_every_vault(&f)?;
    // Another user account of this computer stamped it: this computer's state, left as it is.
    if let Some(machine) = here.machine() {
        let theirs = json!({ "device": "fedcba9876543210fedcba9876543210", "machine": machine });
        let text = format!("{theirs}\n");
        std::fs::write(local.join("device.json"), &text)?;
        let id = f.open()?;
        assert_eq!(
            f.invoke("core_sync_notice", json!({ "vault": id }))?,
            Value::Null
        );
        assert_eq!(std::fs::read_to_string(local.join("device.json"))?, text);
        close_every_vault(&f)?;
    }
    Ok(())
}

// R-3.3.115: a device file that can't be made leaves the vaults without a device, after one
// warning, and they still open.
#[test]
fn r_3_3_115_no_device_file_opens_without_a_device() -> TestResult {
    let f = Fixture::new()?;
    let ((), log) = logged(|| f.app.state::<Vaults>().use_device_file(None));
    test_support::assert_one_warning(&log, "this computer's device id could not be made");
    assert!(f.app.state::<Vaults>().device().is_none());
    f.open()?;
    close_every_vault(&f)
}

// R-3.6.143, R-3.3.120: outside a git repository there is nothing to set up; inside one the
// preview writes nothing, and the write puts the line in `.gitattributes` and the driver, with
// the app's CLI, in the repository's config. A build without a CLI says so instead.
#[test]
fn r_3_6_143_git_merge_is_shown_then_written_with_the_apps_cli() -> TestResult {
    let f = Fixture::new()?;
    let id = f.open()?;
    assert_eq!(
        f.error_code("core_git_merge", json!({ "vault": id, "apply": false })),
        Some(json!("unavailable"))
    );
    close_every_vault(&f)?;
    let base = f.root.parent().ok_or("a fixture folder")?;
    let home = base.join("git-home");
    std::fs::create_dir_all(&home)?;
    let status = test_support::git_command(&home, &f.root)
        .args(["init", "--quiet"])
        .status()?;
    assert!(status.success());
    let id = f.open()?;
    // No CLI: the repository, and nothing to write with.
    f.app.state::<vault_app::connect::Connect>().isolate(
        vault_app::connect::engine::Env::isolated(
            vault_app::connect::targets::Os::current(),
            base,
            &[],
        ),
        base.join("connections.json"),
        None,
    );
    let none = f.invoke("core_git_merge", json!({ "vault": id, "apply": false }))?;
    assert_eq!(none["kind"], "no_cli", "{none}");
    assert_eq!(
        f.error_code("core_git_merge", json!({ "vault": id, "apply": true })),
        Some(json!("invalid"))
    );
    f.isolate_connect()?;
    // The CLI `isolate_connect` gives the app: the driver must be exactly it (R-3.6.143).
    let cli = f
        .root
        .parent()
        .ok_or("a fixture folder")?
        .join("bin")
        .join("allmend");
    let section = vault_core::sync_tools::git::config_section(&cli);
    let preview = f.invoke("core_git_merge", json!({ "vault": id, "apply": false }))?;
    assert_eq!(preview["kind"], "ready", "{preview}");
    assert_eq!(preview["config_section"], section.as_str(), "{preview}");
    assert_eq!(preview["attributes_needed"], true);
    assert_eq!(preview["config_needed"], true);
    assert_eq!(preview["written"], false);
    assert!(!f.root.join(".gitattributes").exists());
    let written = f.invoke("core_git_merge", json!({ "vault": id, "apply": true }))?;
    assert_eq!(written["written"], true);
    let attributes = std::fs::read_to_string(f.root.join(".gitattributes"))?;
    assert!(attributes.contains(preview["attributes_line"].as_str().ok_or("a line")?));
    let config = std::fs::read_to_string(f.root.join(".git").join("config"))?;
    assert!(config.contains("[merge \"allmend\"]"), "{config}");
    let driver = section
        .lines()
        .find(|l| l.contains("driver ="))
        .ok_or("a driver line")?;
    assert!(config.contains(driver), "{config}");
    let again = f.invoke("core_git_merge", json!({ "vault": id, "apply": false }))?;
    assert_eq!(again["attributes_needed"], false);
    assert_eq!(again["config_needed"], false);
    // Dropbox's attribute (R-3.3.118): set where the file system has extended attributes,
    // else `unavailable`, never another failure.
    match f.call("core_exclude_from_dropbox", json!({ "vault": id })) {
        Ok(_) => assert!(f.root.join(".allmend").join("local").is_dir()),
        Err(e) => assert_eq!(e["code"], "unavailable", "{e}"),
    }
    close_every_vault(&f)
}

/// The string literal `export const <name> = "…";` gives in `source`.
fn ts_const<'a>(source: &'a str, name: &str) -> &'a str {
    let rest = source
        .split_once(&format!("export const {name} = \""))
        .unwrap_or_else(|| panic!("no `{name}` in the source"))
        .1;
    &rest[..rest.find('"').unwrap_or(0)]
}

// R-3.4.30: the app words a claim or release the sync server couldn't confirm by the error's
// field ("can't take or release this task while offline", "the sync server didn't confirm
// this"); the UI's names for those fields are the shell's, or the wording falls back to the
// generic one.
#[test]
fn the_claim_fields_the_ui_words_are_the_shells() {
    let errors_ts = include_str!("../../src/core/errors.ts");
    assert_eq!(
        ts_const(errors_ts, "CLAIM_OFFLINE_FIELD"),
        vault_app::sync::claims::OFFLINE_FIELD
    );
    assert_eq!(
        ts_const(errors_ts, "CLAIM_UNCONFIRMED_FIELD"),
        vault_app::sync::claims::UNCONFIRMED_FIELD
    );
}
