// SPDX-License-Identifier: AGPL-3.0-or-later
//! The desktop app driven through Tauri's IPC layer, shared by `tests/hosting.rs` and
//! `tests/vaults_sync.rs`: its accounts in a config folder of its own (no keychain), every core
//! event it sends, and the shell's log, which has no error line a test didn't expect when the
//! app closes (E9).

use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::{Value, json};
use tauri::http::HeaderMap;
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder};
use tauri::webview::{InvokeRequest, WebviewWindowBuilder};
use tauri::{App, Listener, Manager, WebviewUrl, WebviewWindow};
use test_support::LogBuffer;
use vault_app::accounts::Accounts;
use vault_app::core::{CORE_EVENT, Vaults};
use vault_app::quick_capture::Registration;
use vault_core::sync::account::AccountStore;

/// The shell's log, from every thread, at info: a failed sync round is logged there with its
/// trace id.
pub fn shell_log() -> &'static LogBuffer {
    static LOG: OnceLock<LogBuffer> = OnceLock::new();
    LOG.get_or_init(|| {
        let buffer = LogBuffer::default();
        let writer = buffer.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::new("info"))
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .finish();
        tracing::subscriber::set_global_default(subscriber).unwrap();
        buffer
    })
}

/// What error lines a test expects in the shared shell log (each a text in the line), so no
/// test's check of the log trips on another's.
pub static EXPECTED_ERRORS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The app with its accounts in a config folder of its own (no keychain), and every core event
/// it sends.
pub struct Desk {
    pub app: App<MockRuntime>,
    webview: WebviewWindow<MockRuntime>,
    pub events: Arc<Mutex<Vec<Value>>>,
}

impl Drop for Desk {
    fn drop(&mut self) {
        // The vaults' watchers and sync threads stop before their folders are deleted.
        let vaults = self.app.state::<Vaults>();
        for open in vaults.listed() {
            let _ = vaults.close(&open.id);
        }
        if std::thread::panicking() {
            return;
        }
        let log = shell_log().text();
        let expected = EXPECTED_ERRORS.lock().unwrap().clone();
        let errors: Vec<&str> = test_support::error_log_lines(&log)
            .into_iter()
            .filter(|line| !expected.iter().any(|e| line.contains(e.as_str())))
            .collect();
        assert!(
            errors.is_empty(),
            "unexpected error logs:\n{}",
            errors.join("\n")
        );
    }
}

impl Desk {
    pub fn new(config: &Path) -> Self {
        shell_log();
        let app = vault_app::with_commands(mock_builder())
            .build(tauri::generate_context!(test = true))
            .unwrap();
        app.manage(Registration { registered: true });
        app.state::<Accounts>()
            .use_store(AccountStore::new(None, Some(config.to_path_buf())));
        let events = Arc::new(Mutex::new(Vec::new()));
        let heard = Arc::clone(&events);
        app.listen(CORE_EVENT, move |event| {
            let value: Value = serde_json::from_str(event.payload()).unwrap();
            heard.lock().unwrap().push(value);
        });
        let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .unwrap();
        Self {
            app,
            webview,
            events,
        }
    }

    pub fn invoke(&self, cmd: &str, args: Value) -> Result<Value, Value> {
        let request = InvokeRequest {
            cmd: cmd.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().unwrap(),
            body: InvokeBody::Json(args),
            headers: HeaderMap::default(),
            invoke_key: INVOKE_KEY.to_owned(),
        };
        get_ipc_response(&self.webview, request)
            .map(|body| body.deserialize::<Value>().unwrap_or(Value::Null))
    }

    pub fn ok(&self, cmd: &str, args: Value) -> Value {
        self.invoke(cmd, args)
            .unwrap_or_else(|e| panic!("{cmd}: {e}"))
    }

    pub fn refused(&self, cmd: &str, args: Value) -> Value {
        match self.invoke(cmd, args) {
            Ok(v) => panic!("{cmd} succeeded: {v}"),
            Err(e) => e,
        }
    }

    /// The folder, given to the shell as the folder dialog would, opened as a vault: its id.
    pub fn open(&self, folder: &Path) -> String {
        std::fs::create_dir_all(folder).unwrap();
        self.app.state::<Vaults>().grant(folder);
        let opened = self.ok(
            "core_open_vault",
            json!({"folder": folder.display().to_string()}),
        );
        opened["id"].as_str().unwrap().to_owned()
    }
}
