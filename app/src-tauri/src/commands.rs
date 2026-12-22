// SPDX-License-Identifier: AGPL-3.0-or-later
//! The shell's own commands (not vault content: that is the core's, through `core_*` commands
//! added with the core API). Their TypeScript side is `app/src/platform/tauri.ts`. They fail
//! with the core's [`ApiError`], the one error shape the UI decodes (`app/src/core/errors.ts`).

use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime, State};
use tauri_plugin_dialog::{DialogExt, FilePath};
use vault_core::session::ApiError;

use crate::core::Vaults;

use crate::quick_capture::{self, Registration};

/// What `app_info` answers; `app/src/platform/api.ts` `AppInfo` decodes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    /// The app's version.
    pub app_version: String,
    /// Whether this build is the release its version names ([`is_release`]).
    pub released: bool,
    /// The vault format version the linked vault-core reads and writes.
    pub format_version: u32,
    /// The global quick-capture hotkey.
    pub quick_capture: QuickCapture,
}

/// The global quick-capture hotkey and whether the OS accepted it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickCapture {
    /// The hotkey in Tauri's accelerator syntax.
    pub accelerator: String,
    /// False under Wayland, or when another app holds the hotkey.
    pub registered: bool,
}

/// Whether a build is the release its version names: built from the tag `v<version>` (R-3.6.168,
/// a release's version is its tag without the "v"). No tag, an empty one or another version's
/// is a development build (assumed 2026-12-13, docs/assumptions/general.md#a6). The tag is `ALLMEND_RELEASE_TAG` at
/// build time, which release.yml sets to the tag of a run started by one (empty otherwise);
/// build.rs builds again when it changes.
#[must_use]
pub fn is_release(tag: Option<&str>, version: &str) -> bool {
    tag.and_then(|tag| tag.strip_prefix('v')) == Some(version)
}

/// Builds the `app_info` answer.
#[must_use]
pub fn build_app_info(registration: Registration) -> AppInfo {
    AppInfo {
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        released: is_release(
            option_env!("ALLMEND_RELEASE_TAG"),
            env!("CARGO_PKG_VERSION"),
        ),
        format_version: vault_core::FORMAT_VERSION,
        quick_capture: QuickCapture {
            accelerator: quick_capture::ACCELERATOR.to_owned(),
            registered: registration.registered,
        },
    }
}

/// The shell's version, the vault format version and the hotkey state.
#[tauri::command]
#[must_use]
#[allow(clippy::needless_pass_by_value)] // Tauri passes managed state by value.
pub fn app_info(registration: State<'_, Registration>) -> AppInfo {
    build_app_info(*registration)
}

/// Turns a picked path into the string the UI and the core use; a path that isn't valid UTF-8 is
/// rejected rather than altered (portable paths, docs/spec/01-vault-format.md).
///
/// # Errors
/// `invalid` when the path isn't valid UTF-8.
pub fn folder_to_string(path: std::path::PathBuf) -> Result<String, ApiError> {
    path.into_os_string().into_string().map_err(|raw| {
        ApiError::invalid(format!(
            "folder path is not valid UTF-8: {}",
            raw.to_string_lossy()
        ))
    })
}

/// Turns the dialog's answer into a folder path: `None` when cancelled, an error for a location
/// that isn't a local path (a URL from a document provider) or isn't valid UTF-8.
///
/// # Errors
/// `invalid` for a location that can't be a vault folder.
pub fn picked_folder(picked: Option<FilePath>) -> Result<Option<String>, ApiError> {
    let Some(picked) = picked else {
        return Ok(None);
    };
    let path = picked
        .into_path()
        .map_err(|error| ApiError::invalid(error.to_string()))?;
    folder_to_string(path).map(Some)
}

/// The variable a debug build's folder dialog answers with, for the end-to-end journeys
/// (`app/src/test/e2e/fixtures.ts`): the folder "picked", or empty for a cancelled dialog.
pub const TEST_PICKED_FOLDER: &str = "ALLMEND_TEST_PICKED_FOLDER";

/// Asks the user for a vault folder with the OS's dialog; `None` when they cancel. The folder
/// picked is one the webview may then open (R-3.6.34).
///
/// # Errors
/// `invalid` for a location that can't be a vault folder (`picked_folder`); `internal` when the
/// dialog couldn't be shown.
#[tauri::command]
pub async fn pick_vault_folder<R: Runtime>(app: AppHandle<R>) -> Result<Option<String>, ApiError> {
    // The end-to-end journeys can't drive the system's dialog: a debug build answers with the
    // folder they name (empty: cancelled). Release builds have no such answer.
    #[cfg(debug_assertions)]
    if let Some(folder) = std::env::var_os(TEST_PICKED_FOLDER) {
        if folder.is_empty() {
            return Ok(None);
        }
        let folder = folder_to_string(folder.into())?;
        app.state::<Vaults>().grant(std::path::Path::new(&folder));
        return Ok(Some(folder));
    }
    // The blocking dialog must not run on the main thread; this runs on a worker.
    let dialog = app.clone();
    let picked =
        tauri::async_runtime::spawn_blocking(move || dialog.dialog().file().blocking_pick_folder())
            .await
            .map_err(|error| ApiError::internal(error.to_string()))?;
    let folder = picked_folder(picked)?;
    if let Some(folder) = &folder {
        app.state::<Vaults>().grant(std::path::Path::new(folder));
    }
    Ok(folder)
}

/// The longest detail of a reported client error that is logged; the rest is cut.
pub const CLIENT_ERROR_DETAIL_MAX: usize = 2000;

/// Logs an error the UI reports (R-3.6.35): only `internal` ones (a bug), once, at error level;
/// expected codes are never logged. The webview's text is logged quoted, so it can't forge
/// log lines, and cut to [`CLIENT_ERROR_DETAIL_MAX`] characters.
pub fn log_client_error(code: &str, operation: &str, detail: &str) {
    if code != "internal" {
        return;
    }
    let cut = |text: &str, max: usize| text.chars().take(max).collect::<String>();
    tracing::error!(
        target: "vault_app::client",
        operation = ?cut(operation, 100),
        detail = ?cut(detail, CLIENT_ERROR_DETAIL_MAX),
        "the UI hit an internal error"
    );
}

/// An internal error the UI hit (`PlatformApi.reportError`, R-3.6.35): to the server of the first
/// open vault on a server this computer is signed in to (R-3.8.18), else into the shell's log
/// (`crate::sync::report_client_error`).
#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn report_client_error<R: Runtime>(
    app: AppHandle<R>,
    code: String,
    operation: String,
    detail: String,
) {
    crate::sync::report_client_error(&app, &code, &operation, &detail);
}

#[cfg(test)]
mod tests {
    use super::{build_app_info, folder_to_string, is_release, log_client_error, picked_folder};
    use crate::logged;
    use crate::quick_capture::Registration;
    use tauri_plugin_dialog::FilePath;

    /// The same fixture the TypeScript decoder is tested with, so the two sides can't drift.
    const FIXTURE: &str = include_str!("../../src/platform/fixtures/app-info.json");

    #[test]
    fn app_info_matches_the_typescript_fixture() -> Result<(), serde_json::Error> {
        let mut expected: serde_json::Value = serde_json::from_str(FIXTURE)?;
        expected["appVersion"] = env!("CARGO_PKG_VERSION").into();
        expected["released"] = is_release(
            option_env!("ALLMEND_RELEASE_TAG"),
            env!("CARGO_PKG_VERSION"),
        )
        .into();
        assert_eq!(
            serde_json::to_value(build_app_info(Registration { registered: true }))?,
            expected
        );
        Ok(())
    }

    #[test]
    fn a_release_is_built_from_its_versions_tag() {
        assert!(is_release(Some("v0.1.3"), "0.1.3"));
        assert!(!is_release(None, "0.1.3"));
        assert!(!is_release(Some(""), "0.1.3"));
        assert!(!is_release(Some("0.1.3"), "0.1.3"));
        assert!(!is_release(Some("v0.1.2"), "0.1.3"));
        assert!(!is_release(Some("v0.1.3-rc.1"), "0.1.3"));
    }

    proptest::proptest! {
        #[test]
        fn only_the_tag_v_version_is_that_versions_release(
            version in "[0-9]{1,3}\\.[0-9]{1,3}\\.[0-9]{1,3}",
            tag in proptest::option::of(".{0,12}"),
        ) {
            let own = format!("v{version}");
            proptest::prop_assert!(is_release(Some(&own), &version));
            let tag = tag.as_deref();
            proptest::prop_assert_eq!(is_release(tag, &version), tag == Some(own.as_str()));
        }
    }

    #[test]
    fn r_3_6_4_app_info_reports_an_unregistered_hotkey() -> Result<(), serde_json::Error> {
        let info = serde_json::to_value(build_app_info(Registration { registered: false }))?;
        assert_eq!(info["quickCapture"]["registered"], false);
        assert_eq!(
            info["quickCapture"]["accelerator"],
            "CommandOrControl+Shift+Space"
        );
        Ok(())
    }

    #[test]
    fn keeps_utf8_folders_and_rejects_others() {
        assert_eq!(
            folder_to_string("/home/me/Notizen für 2026".into()),
            Ok("/home/me/Notizen für 2026".to_owned())
        );
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            let raw = std::ffi::OsString::from_vec(vec![b'/', 0xff, b'x']);
            let error = folder_to_string(raw.into()).err();
            assert_eq!(error.map(|e| e.code), Some("invalid"));
        }
    }

    #[test]
    fn a_picked_folder_becomes_its_path() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(picked_folder(None), Ok(None));
        assert_eq!(
            picked_folder(Some(FilePath::Path("/home/me/Vault".into()))),
            Ok(Some("/home/me/Vault".to_owned()))
        );
        #[cfg(unix)]
        assert_eq!(
            picked_folder(Some(FilePath::Url("file:///home/me/Vault".parse()?))),
            Ok(Some("/home/me/Vault".to_owned()))
        );
        let remote = picked_folder(Some(FilePath::Url("https://example.com/vault".parse()?)));
        assert_eq!(remote.err().map(|e| e.code), Some("invalid"));
        Ok(())
    }

    // R-3.6.35, E9: an internal error the UI reports is one error line in the shell's log, its
    // text quoted (a newline can't start a forged line) and cut; expected codes log nothing.
    #[test]
    fn r_3_6_35_internal_client_errors_are_logged_once_and_others_never() {
        let log = logged(|| {
            log_client_error("internal", "queryTasks", "boom\nERROR forged");
            log_client_error("notFound", "readNote", "no such note");
            log_client_error("conflict", "applyOps", "moved on");
            log_client_error("invalid", "openVault", "not picked");
        });
        let errors = test_support::error_log_lines(&log);
        assert_eq!(errors.len(), 1, "{log}");
        assert!(errors[0].contains("the UI hit an internal error"), "{log}");
        assert!(
            errors[0].contains(r#"detail="boom\nERROR forged""#),
            "{log}"
        );
        assert!(errors[0].contains(r#"operation="queryTasks""#), "{log}");
        let cut = logged(|| log_client_error("internal", "x", &"a".repeat(5000)));
        assert!(cut.contains(&"a".repeat(super::CLIENT_ERROR_DETAIL_MAX)));
        assert!(!cut.contains(&"a".repeat(super::CLIENT_ERROR_DETAIL_MAX + 1)));
    }
}
