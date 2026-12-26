// SPDX-License-Identifier: AGPL-3.0-or-later
//! The desktop shell (Tauri 2) around the React UI in `app/src`. It composes `vault-core` and
//! does IO; it holds no format or merge logic (E12, `.agents/review-context.md` "architecture").
//! Mobile shells reuse this crate in phase 3.

pub mod accounts;
pub mod attach;
pub mod changes;
pub mod cli_copy;
pub mod commands;
pub mod connect;
pub mod core;
pub mod instance;
pub mod live;
pub mod menu;
pub mod notices;
pub mod quick_capture;
pub mod remote;
pub mod start;
pub mod sync;
pub mod update;

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use tauri::{Builder, Manager, Runtime, WindowEvent};

/// How often the shell asks the OS for its time zone, besides when a window gets focus
/// (R-3.6.32).
pub const ZONE_CHECK_EVERY: Duration = Duration::from_secs(60);

/// The shell's log subscriber: warnings and errors (`ALLMEND_LOG` overrides), in
/// tracing-subscriber's default layout, to `writer` (stderr), as the CLI logs (E9). The OS trust
/// store's own error for a certificate it refused is dropped: the app says what is wrong with the
/// certificate (R-3.4.33), an expected outcome, not an error (E9, `tls::is_refusal_log`).
pub fn log_subscriber<W>(writer: W) -> impl tracing::Subscriber + Send + Sync
where
    W: for<'w> tracing_subscriber::fmt::MakeWriter<'w> + Send + Sync + 'static,
{
    use tracing_subscriber::layer::SubscriberExt as _;
    let filter = tracing_subscriber::EnvFilter::try_from_env("ALLMEND_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .finish()
        .with(tracing_subscriber::filter::filter_fn(|meta| {
            !vault_core::sync::account::tls::is_refusal_log(meta)
        }))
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

// E9, R-3.4.33: the OS trust store's report of a certificate it refused is no error line in the
// shell's log (the app says what is wrong with the certificate); other errors still are.
#[cfg(test)]
#[test]
fn a_refused_certificate_is_no_error_line() {
    let log = logged(|| {
        tracing::error!(
            target: "rustls_platform_verifier::verification::others",
            "failed to verify TLS certificate"
        );
        tracing::error!("reading failed");
    });
    let errors = test_support::error_log_lines(&log);
    assert_eq!(errors.len(), 1, "{log}");
    assert!(errors[0].contains("reading failed"), "{log}");
}

/// Adds the app's plugins and state to a builder.
fn with_state<R: Runtime>(base: Builder<R>) -> Builder<R> {
    base.plugin(tauri_plugin_dialog::init())
        // Its commands are not granted to the webview (capabilities): the UI updates through
        // the shell's own (`update.rs`, R-3.6.168).
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(update::Updates::default())
        .manage(accounts::Accounts::default())
        .manage(accounts::server::ArchiveFiles::default())
        .manage(core::Vaults::default())
        .manage(core::ZoneWatch::default())
        .manage(attach::FileOpener::default())
        .manage(instance::PendingCapture::default())
        .manage(connect::Connect::default())
        .manage(menu::MenuLabels::default())
        .manage(live::Live::default())
}

/// Adds the app's plugins, state and commands to a builder, on any runtime (the tests pass
/// Tauri's mock builder).
#[must_use]
#[allow(clippy::too_many_lines)] // one line per command: Tauri takes them as one `generate_handler!` list
pub fn with_commands<R: Runtime>(base: Builder<R>) -> Builder<R> {
    with_state(base).invoke_handler(tauri::generate_handler![
        commands::app_info,
        menu::close_window,
        menu::set_menu_labels,
        instance::take_capture_request,
        commands::pick_vault_folder,
        commands::report_client_error,
        remote::fetch_remote_image,
        remote::open_web_link,
        notices::open_third_party_notices,
        core::core_list_vaults,
        core::core_open_vault,
        core::core_close_vault,
        core::core_unavailable_vaults,
        core::core_retry_vault,
        core::core_forget_vault,
        core::core_folder_kind,
        core::core_recent_vaults,
        core::core_open_recent_vault,
        core::core_clear_recent_vaults,
        core::core_query_tasks,
        core::core_list_folders,
        core::core_get_task,
        core::core_get_task_context,
        core::core_list_projects,
        core::core_list_notes,
        core::core_list_views,
        core::core_list_assignees,
        core::core_list_agents,
        core::core_set_agent,
        core::core_people,
        core::core_people_file,
        core::core_default_person_handle,
        core::core_add_person,
        core::core_set_person,
        core::core_remove_person,
        core::core_set_aside_members_file,
        core::core_register_agent,
        core::core_agent_activity,
        core::core_agent_reads,
        core::core_reads_enabled,
        core::core_set_reads_enabled,
        core::core_forget_reads,
        core::core_read_note,
        core::core_parse_note,
        core::core_procedure_check,
        core::core_edit_procedure,
        core::core_edit_table,
        core::core_new_table,
        core::core_backlinks,
        core::core_graph,
        core::core_note_health,
        core::core_stats,
        core::core_resolve_link,
        core::core_link_for,
        core::core_link_states,
        core::core_link_preview,
        core::core_embed,
        core::core_bookmarks,
        core::core_templates,
        core::core_procedures,
        core::core_offered_procedures,
        core::core_preview_run,
        core::core_template_text,
        core::core_suggest,
        core::core_search,
        core::core_search_status,
        core::core_read_pdfs_again,
        core::core_apply_ops,
        core::core_undo,
        core::core_restore,
        core::core_capture_preview,
        core::core_title_project,
        core::core_capture_date_order,
        core::core_context_text,
        core::core_capture,
        core::core_history,
        core::core_history_unreviewed_count,
        core::core_note_versions,
        core::core_read_version,
        core::core_restore_version,
        core::core_deleted_notes,
        core::core_undo_since,
        core::core_undo_changes,
        core::core_acknowledge,
        core::core_list_conflicts,
        core::core_sync_conflicts,
        core::core_resolve_sync_conflict,
        core::core_sync_notice,
        core::core_dismiss_sync_notice,
        core::core_exclude_from_dropbox,
        core::core_git_merge,
        core::agents_set_change_check,
        core::core_sync_status,
        attach::core_add_attachment,
        attach::core_add_file,
        attach::core_attach_to_task,
        attach::core_read_file,
        attach::core_list_attachments,
        attach::core_file_info,
        attach::core_open_file,
        connect::agents_overview,
        connect::agents_plan,
        connect::agents_sandbox,
        connect::agents_connect,
        connect::agents_connections,
        connect::agents_records,
        connect::agents_disconnect,
        connect::agents_undo,
        connect::agents_forget,
        connect::agents_presence,
        connect::agents_terminal,
        connect::agents_terminal_add,
        connect::agents_terminal_undo,
        connect::agents_check_start,
        connect::agents_check_status,
        connect::agents_check_cancel,
        update::update_check,
        update::update_download,
        update::update_install,
        accounts::accounts_list,
        accounts::accounts_sign_in,
        accounts::accounts_sign_up,
        accounts::accounts_sign_out,
        accounts::accounts_devices,
        accounts::accounts_revoke_device,
        accounts::agents::accounts_agent_tokens,
        accounts::agents::accounts_revoke_agent_token,
        accounts::agents::accounts_issue_agent_token,
        accounts::agents::accounts_issue_cloud_agent_token,
        accounts::agents::accounts_forget_agent_token,
        accounts::agents::accounts_restore_agent_token,
        accounts::accounts_check_certificate,
        accounts::accounts_accept_certificate,
        accounts::accounts_forget_certificate,
        accounts::server::accounts_find_server,
        accounts::server::accounts_info,
        accounts::server::accounts_accept_invite,
        accounts::invites::accounts_vault_invites,
        accounts::invites::accounts_invite,
        accounts::invites::accounts_revoke_invite,
        accounts::server::accounts_server_page,
        accounts::server::accounts_set_operator,
        accounts::server::accounts_set_signup,
        accounts::server::accounts_set_account_disabled,
        accounts::server::accounts_remove_account,
        accounts::server::accounts_export_vault,
        accounts::server::accounts_import_vault,
        sync::sync_server_vaults,
        sync::sync_upload,
        sync::sync_link,
        sync::sync_open,
        sync::sync_check_new_folder,
        sync::sync_disconnect,
        sync::people::sync_people,
        live::live_targets,
        live::live_open,
        live::live_close,
        live::live_presence,
        live::live_relay,
    ])
}

/// The folder named on the command line (`allmend-app <folder>`), if any (SPEC R-3.6.28). The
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
/// valid UTF-8) leaves the app on its "no vault" screen. A folder in no vault becomes one with
/// its starter templates in the system's language, the UI's language before the webview runs
/// (R-3.6.5, R-3.6.146).
pub fn open_argument<R: Runtime, A: Into<OsString>>(
    app: &tauri::AppHandle<R>,
    args: impl IntoIterator<Item = A>,
) {
    open_argument_in(app, args, start::system_locale());
}

/// [`open_argument`] in the UI language `locale` (`de-CH`), which picks a new vault's starter
/// templates (R-3.3.3, R-3.1.88).
pub fn open_argument_in<R: Runtime, A: Into<OsString>>(
    app: &tauri::AppHandle<R>,
    args: impl IntoIterator<Item = A>,
    locale: &str,
) {
    let Some(folder) = folder_argument(args) else {
        return;
    };
    let vaults = app.state::<core::Vaults>();
    let created = core::NewVault {
        statuses: None,
        locale: Some(locale.to_owned()),
        without_starters: false,
    };
    let opened = commands::folder_to_string(folder.clone()).and_then(|path| {
        let path = std::path::Path::new(&path);
        vaults.grant(path);
        vaults.open_creating(path, Some(app.clone()), Some(&created))
    });
    match opened {
        // A recent vault opened this way leaves "Open Recent" in the macOS menu too (R-3.6.149).
        Ok(_) => menu::refresh(app),
        Err(error) => {
            // The user named a folder that can't be a vault: expected, not a failure of the app.
            tracing::warn!(folder = %folder.display(), "could not open the folder: {error}");
        }
    }
}

/// Reopens the folders mounted when the app last ran (R-3.6.33), remembered in `mounts.json`
/// in the app's config folder on this device.
pub fn restore_mounts<R: Runtime>(app: &tauri::AppHandle<R>) {
    let vaults = app.state::<core::Vaults>();
    match app.path().app_config_dir() {
        Ok(dir) => {
            vaults.remember_in(dir.join("mounts.json"));
            // The vaults closed on this device, for "Open recent" (R-3.6.149).
            vaults.recent_in(dir.join("recent.json"));
        }
        Err(error) => {
            tracing::error!(
                "the app's config folder is unknown, folders are not remembered: {error}"
            );
            return;
        }
    }
    vaults.restore(Some(app));
    menu::refresh(app);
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
/// When the app can't be built (its main window failing is reported by [`start::fail`]).
pub fn run() -> tauri::Result<()> {
    tracing_subscriber::util::SubscriberInitExt::init(log_subscriber(std::io::stderr));
    // `args_os`: `args` panics on an argument that is not valid Unicode.
    let args: Vec<OsString> = std::env::args_os().collect();
    let context = tauri::generate_context!();
    // The app's config folder, as Tauri's `app_config_dir` resolves it, known before the app
    // is built: a running app takes `--capture` over and this process ends (R-3.6.73).
    let config_dir = dirs::config_dir().map(|d| d.join(&context.config().identifier));
    let capture = instance::wants_capture(&args);
    // Only a bundle build (tauri.bundle.json merged into the context) carries the CLI (R-3.6.74).
    let carries_cli = cli_copy::carries_cli(context.config().bundle.external_bin.as_deref());
    if capture && config_dir.as_deref().is_some_and(instance::forward) {
        return Ok(());
    }
    // macOS gets the app's menu, with "Close Tab" on Cmd+W (R-3.6.107); elsewhere no menu.
    menu::install(
        with_commands(Builder::default()),
        menu::MenuKind::for_os(std::env::consts::OS),
    )
    .setup(move |app| {
        // The window first, as Tauri would; if it can't be made, the person is told why
        // (R-3.6.139) and nothing else starts.
        if let Err(error) = start::create_main_window(app.handle()) {
            start::fail(app.handle(), error);
            return Ok(());
        }
        quick_capture::install(app)?;
        if capture {
            app.state::<instance::PendingCapture>().ask();
        }
        let handle = app.handle().clone();
        // Off the main thread: listening first checks whether another app still answers.
        std::thread::spawn(move || listen_for_capture(&handle, config_dir));
        let local_data = app.path().local_data_dir().ok();
        std::thread::spawn(move || cli_copy::install_for_user(carries_cli, local_data));
        start_vaults(app.handle(), move |handle| {
            // This computer's device first: every vault opens with it (R-3.3.115).
            handle.state::<core::Vaults>().use_user_device();
            restore_mounts(handle);
            open_argument(handle, args);
        });
        // A round in every synced vault when the computer wakes (R-3.4.26).
        sync::watch_wakes(app.handle());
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
            // A round in every synced vault on focus (R-3.4.26).
            sync::sync_all_now(app);
        }
    })
    .run(context)
}

/// Lets `allmend add --gui` reach this app (R-3.6.73): each request opens quick capture as the
/// hotkey does, or, while the UI is still loading, waits for it as `--capture` does. Without it
/// the app works on; a later `--capture` starts a second app.
fn listen_for_capture<R: Runtime>(app: &tauri::AppHandle<R>, config_dir: Option<PathBuf>) {
    let handle = app.clone();
    let listening = config_dir
        .ok_or_else(|| std::io::Error::other("the app's config folder is unknown"))
        .and_then(|dir| {
            instance::listen(&dir, instance::new_token()?, move || {
                if handle.state::<instance::PendingCapture>().deliver() {
                    quick_capture::open_capture(&handle);
                }
            })
        });
    if let Err(error) = listening {
        tracing::warn!("`allmend add --gui` can't reach this app: {error}");
    }
}
