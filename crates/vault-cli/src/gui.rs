// SPDX-License-Identifier: AGPL-3.0-or-later
//! `allmend add --gui` (R-3.6.73): opens quick capture in the desktop app, for a desktop shortcut
//! where the app's global hotkey can't be registered (Wayland, R-3.6.4).
//!
//! It runs the app with `--capture`; a running app takes the request from that process (and
//! the process exits), otherwise the app starts and opens quick capture.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::commands::{Failure, fail};

/// The desktop app's executable, as the bundles name it.
pub const APP_NAME: &str = if cfg!(windows) {
    "allmend-app.exe"
} else {
    "allmend-app"
};

/// The file beside the app's per-user copy of the CLI that holds the app's own path (written by
/// the app, `app/src-tauri/src/cli_copy.rs`).
pub const APP_PATH_FILE: &str = "allmend-app.path";

/// The variable that names the app's executable, overriding the search.
pub const APP_VAR: &str = "ALLMEND_APP";

/// Where the desktop app is, for a CLI at `exe`: `ALLMEND_APP` when set; else `allmend-app` beside
/// the CLI (in an installed bundle the CLI sits next to the app); else the path in
/// `allmend-app.path` beside it (the per-user copy the app keeps for agents). `None` when none
/// of these names an existing file.
#[must_use]
pub fn find_app(var: Option<OsString>, exe: &Path) -> Option<PathBuf> {
    if let Some(given) = var.filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(given));
    }
    let dir = exe.parent()?;
    let beside = dir.join(APP_NAME);
    if beside.is_file() {
        return Some(beside);
    }
    let written = std::fs::read_to_string(dir.join(APP_PATH_FILE)).ok()?;
    let path = PathBuf::from(written.trim_end_matches(['\r', '\n']));
    path.is_file().then_some(path)
}

/// Opens quick capture in the desktop app; exit code 1 when the app isn't found or can't start.
///
/// # Errors
/// A [`Failure`] saying which.
pub fn open_capture() -> Result<u8, Failure> {
    let exe = std::env::current_exe().map_err(|e| fail(1, e.to_string()))?;
    let app = find_app(std::env::var_os(APP_VAR), &resolved(exe)).ok_or_else(|| {
        fail(
            1,
            format!(
                "the Allmend desktop app was not found next to this `allmend`; install the app, or set {APP_VAR} to its program"
            ),
        )
    })?;
    launch(&app)
}

/// The CLI's own program with symbolic links resolved: on macOS and Windows `current_exe` is
/// the path it was started by, which may be a link on PATH to the per-user copy, while "beside
/// the CLI" (R-3.6.73) means beside the program itself. The path as given when it can't be
/// resolved.
fn resolved(exe: PathBuf) -> PathBuf {
    std::fs::canonicalize(&exe).unwrap_or(exe)
}

/// Starts `app --capture`, detached: it outlives this process and the terminal.
fn launch(app: &Path) -> Result<u8, Failure> {
    let mut command = Command::new(app);
    command
        .arg("--capture")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    command
        .spawn()
        .map_err(|e| fail(1, format!("could not start {}: {e}", app.display())))?;
    Ok(0)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // tests: a panic is the failure report

    use super::*;

    #[test]
    fn r_3_6_73_finds_the_app_by_variable_beside_the_cli_or_by_its_recorded_path() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("allmend");
        assert_eq!(find_app(None, &exe), None, "no app");
        assert_eq!(
            find_app(Some("/opt/x/allmend-app".into()), &exe),
            Some(PathBuf::from("/opt/x/allmend-app"))
        );
        // The per-user copy: the app's path recorded beside it.
        let elsewhere = tempfile::tempdir().unwrap();
        let app = elsewhere.path().join("Allmend.AppImage");
        std::fs::write(
            dir.path().join(APP_PATH_FILE),
            format!("{}\n", app.display()),
        )
        .unwrap();
        assert_eq!(find_app(None, &exe), None, "a recorded app that is gone");
        std::fs::write(&app, b"").unwrap();
        assert_eq!(find_app(Some("".into()), &exe), Some(app.clone()));
        // In a bundle, the app beside the CLI wins.
        let beside = dir.path().join(APP_NAME);
        std::fs::write(&beside, b"").unwrap();
        assert_eq!(find_app(None, &exe), Some(beside));
    }

    #[cfg(unix)]
    #[test]
    fn r_3_6_73_a_link_to_the_cli_finds_the_app_beside_the_cli_itself() {
        // The per-user copy with the app's recorded path, linked into a folder on PATH.
        let copy = tempfile::tempdir().unwrap();
        let cli = copy.path().join("allmend");
        std::fs::write(&cli, b"").unwrap();
        let app = copy.path().join("Allmend.AppImage");
        std::fs::write(&app, b"").unwrap();
        std::fs::write(
            copy.path().join(APP_PATH_FILE),
            format!("{}\n", app.display()),
        )
        .unwrap();
        let path_dir = tempfile::tempdir().unwrap();
        let link = path_dir.path().join("allmend");
        std::os::unix::fs::symlink(&cli, &link).unwrap();
        assert_eq!(find_app(None, &link), None, "not beside the link");
        assert_eq!(find_app(None, &resolved(link)), Some(app));
        // A path that can't be resolved is used as it is.
        let gone = path_dir.path().join("gone");
        assert_eq!(resolved(gone.clone()), gone);
    }

    #[test]
    fn r_3_6_73_a_program_that_cannot_start_is_exit_code_1() {
        // Starting one that can, with `--capture`: tests/cli.rs.
        let dir = tempfile::tempdir().unwrap();
        let e = launch(&dir.path().join("missing")).unwrap_err();
        assert_eq!(e.exit, 1);
        assert!(e.message.contains("could not start"), "{}", e.message);
    }
}
