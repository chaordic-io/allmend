//! The desktop shell (Tauri 2) around the React UI in `app/src`. It composes `vault-core` and
//! does IO; it holds no format or merge logic (E12, `.agents/review-context.md` "architecture").
//! Mobile shells reuse this crate in phase 3.

pub mod attach;
pub mod commands;
pub mod core;
pub mod quick_capture;
pub mod remote;

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use tauri::{Builder, Manager, Runtime, WindowEvent};

/// How often the shell asks the OS for its time zone, besides when a window gets focus
/// (R-3.6.32).
pub const ZONE_CHECK_EVERY: Duration = Duration::from_secs(60);

/// The shell's log subscriber: warnings and errors (`MIMIRBASE_LOG` overrides), in
/// tracing-subscriber's default layout, to `writer` (stderr), as the CLI logs (E9).
pub fn log_subscriber<W>(writer: W) -> impl tracing::Subscriber + Send + Sync
where
    W: for<'w> tracing_subscriber::fmt::MakeWriter<'w> + Send + Sync + 'static,
{
    let filter = tracing_subscriber::EnvFilter::try_from_env("MIMIRBASE_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .finish()
}

/// What `f` logs through the shell's log subscriber, without terminal colours.
#[cfg(test)]
pub(crate) fn logged(f: impl FnOnce()) -> String {
    let buffer = test_support::LogBuffer::default();
    let writer = buffer.clone();
    let subscriber = log_subscriber(move || writer.clone());
    tracing::subscriber::with_default(subscriber, f);
    buffer.text()
}

/// Adds the app's plugins, state and commands to a builder, on any runtime (the tests pass
/// Tauri's mock builder).
#[must_use]
pub fn with_commands<R: Runtime>(base: Builder<R>) -> Builder<R> {
    base.plugin(tauri_plugin_dialog::init())
        .manage(core::Vaults::default())
        .manage(core::ZoneWatch::default())
        .manage(attach::FileOpener::default())
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::pick_vault_folder,
            commands::report_client_error,
            remote::fetch_remote_image,
            remote::open_web_link,
            core::core_list_vaults,
            core::core_open_vault,
            core::core_close_vault,
            core::core_unavailable_vaults,
            core::core_retry_vault,
            core::core_forget_vault,
            core::core_query_tasks,
            core::core_list_folders,
            core::core_get_task,
            core::core_list_projects,
            core::core_list_notes,
            core::core_list_views,
            core::core_list_assignees,
            core::core_read_note,
            core::core_parse_note,
            core::core_backlinks,
            core::core_resolve_link,
            core::core_suggest,
            core::core_search,
            core::core_apply_ops,
            core::core_undo,
            core::core_restore,
            core::core_capture_preview,
            core::core_capture_date_order,
            core::core_capture,
            core::core_history,
            core::core_acknowledge,
            core::core_list_conflicts,
            core::core_sync_status,
            attach::core_add_attachment,
            attach::core_add_file,
            attach::core_read_file,
            attach::core_list_attachments,
            attach::core_file_info,
            attach::core_open_file,
        ])
}

/// The folder named on the command line (`mimirbase-app <folder>`), if any (SPEC R-3.6.28). The
/// arguments are taken as the OS gives them, so one that is not valid UTF-8 is never a reason
/// to fail here: [`open_argument`] refuses such a folder like any other it cannot open.
#[must_use]
pub fn folder_argument<A: Into<OsString>>(args: impl IntoIterator<Item = A>) -> Option<PathBuf> {
    args.into_iter()
        .skip(1)
        .map(Into::into)
        .find(|a| !a.as_encoded_bytes().starts_with(b"-"))
        .map(PathBuf::from)
}

/// Opens the folder named on the command line, if any, before the UI asks for vaults, and lets
/// the webview open it again (R-3.6.34). A folder that can't be opened (or whose path is not
/// valid UTF-8) leaves the app on its "no vault" screen.
pub fn open_argument<R: Runtime, A: Into<OsString>>(
    app: &tauri::AppHandle<R>,
    args: impl IntoIterator<Item = A>,
) {
    let Some(folder) = folder_argument(args) else {
        return;
    };
    let vaults = app.state::<core::Vaults>();
    let opened = commands::folder_to_string(folder.clone()).and_then(|path| {
        let path = std::path::Path::new(&path);
        vaults.grant(path);
        vaults.open(path, Some(app.clone()))
    });
    if let Err(error) = opened {
        // The user named a folder that can't be a vault: expected, not a failure of the app.
        tracing::warn!(folder = %folder.display(), "could not open the folder: {error}");
    }
}

/// Reopens the folders mounted when the app last ran (R-3.6.33), remembered in `mounts.json`
/// in the app's config folder on this device.
pub fn restore_mounts<R: Runtime>(app: &tauri::AppHandle<R>) {
    let vaults = app.state::<core::Vaults>();
    match app.path().app_config_dir() {
        Ok(dir) => vaults.remember_in(dir.join("mounts.json")),
        Err(error) => {
            tracing::error!(
                "the app's config folder is unknown, folders are not remembered: {error}"
            );
            return;
        }
    }
    vaults.restore(Some(app));
}

/// Runs the startup opens `open` (the remembered folders, then the command-line folder: R-3.6.33,
/// R-3.6.28) on a worker thread, since each open indexes a whole vault: the window paints and
/// answers meanwhile, and the UI's list of vaults waits until they are done
/// ([`core::Vaults::start_begins`]). Returns the worker.
pub fn start_vaults<R: Runtime>(
    app: &tauri::AppHandle<R>,
    open: impl FnOnce(&tauri::AppHandle<R>) + Send + 'static,
) -> std::thread::JoinHandle<()> {
    let handle = app.clone();
    // Marked before the worker runs, so a list asked for at once already waits.
    app.state::<core::Vaults>().start_begins();
    std::thread::spawn(move || {
        let vaults = handle.state::<core::Vaults>();
        let _done = vaults.start_ends();
        open(&handle);
    })
}

/// Builds and runs the app until its last window closes.
///
/// # Errors
/// When the webview or the event loop can't be created.
pub fn run() -> tauri::Result<()> {
    tracing_subscriber::util::SubscriberInitExt::init(log_subscriber(std::io::stderr));
    with_commands(Builder::default())
        .setup(|app| {
            quick_capture::install(app)?;
            // `args_os`: `args` panics on an argument that is not valid Unicode.
            let args: Vec<OsString> = std::env::args_os().collect();
            start_vaults(app.handle(), move |handle| {
                restore_mounts(handle);
                open_argument(handle, args);
            });
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                loop {
                    std::thread::sleep(ZONE_CHECK_EVERY);
                    handle.state::<core::ZoneWatch>().check(&handle);
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::Focused(true) = event {
                let app = window.app_handle();
                app.state::<core::ZoneWatch>().check(app);
            }
        })
        .run(tauri::generate_context!())
}
