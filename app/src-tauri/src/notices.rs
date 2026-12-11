// SPDX-License-Identifier: AGPL-3.0-or-later
//! The third-party notices (R-3.6.145): every bundle carries `THIRD-PARTY-NOTICES.txt` among its
//! resources (written at bundle time by `app/scripts/notices.ts`, put in by
//! `tauri.bundle.json`'s `bundle.resources`), and Settings → About opens it in the system's app
//! for text files, through the same opener as an attachment. A build without bundling (a debug
//! or `--no-bundle` build) carries none and says so.

use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager, Runtime, State};
use vault_core::session::ApiError;

use crate::attach::FileOpener;

/// The file's name among the app's resources (`tauri.bundle.json`).
pub const NOTICES_FILE: &str = "THIRD-PARTY-NOTICES.txt";

/// The notices in `resource_dir`.
///
/// # Errors
/// `not_found` when the build carries none (only bundles do).
pub fn notices_path(resource_dir: &Path) -> Result<PathBuf, ApiError> {
    let path = resource_dir.join(NOTICES_FILE);
    if path.is_file() {
        Ok(path)
    } else {
        Err(ApiError::not_found(
            "this build carries no third-party notices: they are added when the app is bundled",
        ))
    }
}

/// Opens the third-party notices in the system's app for text files.
///
/// # Errors
/// As [`notices_path`] (`notFound` too when the app has no resource folder); `io` when the system could not
/// open the file.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn open_third_party_notices<R: Runtime>(
    app: AppHandle<R>,
    opener: State<'_, FileOpener>,
) -> Result<(), ApiError> {
    // No resource folder (a build that isn't bundled, on macOS: found on the first macOS gate
    // run, 2026-12-11) carries no notices either: `notFound`, as R-3.6.145 says, not a failure.
    let Ok(dir) = app.path().resource_dir() else {
        return Err(ApiError::not_found(
            "this build carries no third-party notices: they are added when the app is bundled",
        ));
    };
    let path = notices_path(&dir)?;
    opener
        .open(&path)
        .map_err(|e| ApiError::io(format!("could not open the third-party notices: {e}")))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn r_3_6_145_the_notices_are_found_among_the_resources() {
        let dir = tempfile::tempdir().expect("dir");
        std::fs::write(dir.path().join(NOTICES_FILE), "notices").expect("write");
        assert_eq!(
            notices_path(dir.path()).ok(),
            Some(dir.path().join(NOTICES_FILE))
        );
    }

    #[test]
    fn r_3_6_145_a_build_without_them_says_so() {
        let dir = tempfile::tempdir().expect("dir");
        let err = notices_path(dir.path()).expect_err("no notices");
        assert_eq!(err.code, "notFound");
        // A folder of that name is no notices file either.
        std::fs::create_dir(dir.path().join(NOTICES_FILE)).expect("mkdir");
        assert!(notices_path(dir.path()).is_err());
    }
}
