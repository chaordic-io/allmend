// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `allmend` CLI the desktop app ships (R-3.6.74): the bundle carries it as a sidecar beside
//! the app's own executable, and on each start the app copies it to a stable folder per user,
//! where agent setups point. That path survives app updates and the `AppImage`'s mount, whose
//! path changes with every launch.
//!
//! Beside the copy the app writes `allmend-app.path`, its own path (the `AppImage` file itself
//! under `AppImage`), so `allmend add --gui` run from the copy finds the app
//! (`crates/vault-cli/src/gui.rs`).

use std::io::Write as _;
use std::path::{Path, PathBuf};

/// The CLI's file name.
pub const CLI_NAME: &str = if cfg!(windows) {
    "allmend.exe"
} else {
    "allmend"
};

/// The file beside the copy naming the app's executable (`crates/vault-cli/src/gui.rs`
/// `APP_PATH_FILE`).
pub const APP_PATH_FILE: &str = "allmend-app.path";

/// The sidecar as the bundle config (`src-tauri/tauri.bundle.json`) names it in
/// `bundle.externalBin`.
pub const SIDECAR: &str = "binaries/allmend";

/// What [`install`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Installed {
    /// The app carries no CLI: a build made without the bundle config (`tauri dev`, `make
    /// app-build`, the e2e builds, cargo), even where a workspace `allmend` sits beside it.
    NoSidecar,
    /// The copy was already the same as the bundled CLI.
    Unchanged(PathBuf),
    /// The bundled CLI was copied to this path.
    Copied(PathBuf),
}

/// The stable folder for the CLI copy, under the user's local data folder (`local_data`:
/// `$XDG_DATA_HOME` or `~/.local/share`, `~/Library/Application Support`, `%LOCALAPPDATA%`), by
/// `os` as [`std::env::consts::OS`] names it: `allmend/bin` on Linux (and other Unixes),
/// `app.allmend/bin` on macOS, `Allmend\bin` on Windows.
#[must_use]
pub fn stable_dir(os: &str, local_data: &Path) -> PathBuf {
    match os {
        "macos" => local_data.join("app.allmend").join("bin"),
        "windows" => local_data.join("Allmend").join("bin"),
        _ => local_data.join("allmend").join("bin"),
    }
}

/// Whether this build carries the CLI: only a bundle build merges `src-tauri/tauri.bundle.json`,
/// whose `bundle.externalBin` (`external_bin`, as compiled into the app's context) names
/// [`SIDECAR`]. An unbundled build finds the workspace's own `allmend` beside it in `target/`,
/// which must not replace the per-user copy agents are pointed at.
#[must_use]
pub fn carries_cli(external_bin: Option<&[String]>) -> bool {
    external_bin.is_some_and(|bins| bins.iter().any(|b| b == SIDECAR))
}

/// Where the bundle keeps the CLI: beside the app's executable `exe` (Tauri's `externalBin`).
#[must_use]
pub fn bundled(exe: &Path) -> Option<PathBuf> {
    Some(exe.parent()?.join(CLI_NAME))
}

/// The path agents and `allmend add --gui` should start the app by: the `AppImage` file under
/// `AppImage` (`appimage`, its `$APPIMAGE`), whose mounted executable `exe` moves with each launch;
/// else `exe`.
#[must_use]
pub fn launch_path(appimage: Option<PathBuf>, exe: &Path) -> PathBuf {
    appimage
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| exe.to_path_buf())
}

/// Copies the bundled CLI at `source` into `dir` (created if missing) unless the copy there is
/// already the same, atomically (a copy beside it, then a rename), executable; and records
/// `app` in [`APP_PATH_FILE`] beside it.
///
/// # Errors
/// IO errors. On Windows a copy that an agent is running can't be replaced; the next start
/// tries again.
pub fn install(source: &Path, dir: &Path, app: &Path) -> std::io::Result<Installed> {
    if !source.is_file() {
        return Ok(Installed::NoSidecar);
    }
    std::fs::create_dir_all(dir)?;
    let target = dir.join(CLI_NAME);
    let outcome = if same_content(source, &target)? {
        Installed::Unchanged(target)
    } else {
        let temp = dir.join(format!(".{CLI_NAME}.{}.tmp", std::process::id()));
        std::fs::copy(source, &temp)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o755))?;
        }
        if let Err(error) = std::fs::rename(&temp, &target) {
            let _ = std::fs::remove_file(&temp);
            return Err(error);
        }
        Installed::Copied(target)
    };
    record_app(dir, app)?;
    Ok(outcome)
}

/// Whether two files hold the same bytes; false when `b` is missing.
fn same_content(a: &Path, b: &Path) -> std::io::Result<bool> {
    let Ok(b_meta) = std::fs::metadata(b) else {
        return Ok(false);
    };
    if std::fs::metadata(a)?.len() != b_meta.len() {
        return Ok(false);
    }
    Ok(std::fs::read(a)? == std::fs::read(b)?)
}

/// Writes the app's path beside the copy when it changed; a path that is not valid UTF-8 is not
/// written (the CLI then finds the app only beside itself or by `ALLMEND_APP`).
fn record_app(dir: &Path, app: &Path) -> std::io::Result<()> {
    let file = dir.join(APP_PATH_FILE);
    let Some(text) = app.to_str() else {
        return Ok(());
    };
    if std::fs::read_to_string(&file).is_ok_and(|old| old.trim_end() == text) {
        return Ok(());
    }
    let temp = dir.join(format!(".{APP_PATH_FILE}.{}.tmp", std::process::id()));
    let mut out = std::fs::File::create(&temp)?;
    writeln!(out, "{text}")?;
    out.sync_all()?;
    drop(out);
    std::fs::rename(&temp, &file)
}

/// [`install`] for the app at `exe` into the stable folder under `local_data`, when the build
/// `carries` the CLI ([`carries_cli`]); else [`Installed::NoSidecar`], writing nothing.
///
/// # Errors
/// As [`install`].
pub fn install_from(
    carries: bool,
    exe: &Path,
    local_data: &Path,
    appimage: Option<PathBuf>,
) -> std::io::Result<Installed> {
    let (true, Some(source)) = (carries, bundled(exe)) else {
        return Ok(Installed::NoSidecar);
    };
    let dir = stable_dir(std::env::consts::OS, local_data);
    install(&source, &dir, &launch_path(appimage, exe))
}

/// Copies the bundled CLI to the stable folder for this user when the build `carries` it,
/// logging what it couldn't do. Run off the main thread at start.
pub fn install_for_user(carries: bool, local_data: Option<PathBuf>) {
    if !carries {
        return;
    }
    let (Ok(exe), Some(local_data)) = (std::env::current_exe(), local_data) else {
        tracing::warn!(
            "the app's own path or the user's data folder is unknown; agents can't be pointed at `allmend`"
        );
        return;
    };
    let appimage = std::env::var_os("APPIMAGE").map(PathBuf::from);
    if let Err(error) = install_from(carries, &exe, &local_data, appimage) {
        let dir = stable_dir(std::env::consts::OS, &local_data);
        // Agents keep the copy from an earlier start, if any: a warning, retried at the next start.
        tracing::warn!(dir = %dir.display(), "could not copy `allmend` for agents: {error}");
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // tests: a panic is the failure report

    use super::*;

    #[test]
    fn r_3_6_74_the_stable_folder_per_os() {
        let base = Path::new("/base");
        assert_eq!(stable_dir("linux", base), base.join("allmend").join("bin"));
        assert_eq!(
            stable_dir("freebsd", base),
            base.join("allmend").join("bin")
        );
        assert_eq!(
            stable_dir("macos", base),
            base.join("app.allmend").join("bin")
        );
        assert_eq!(
            stable_dir("windows", base),
            base.join("Allmend").join("bin")
        );
    }

    #[test]
    fn r_3_6_74_the_bundled_cli_sits_beside_the_app() {
        let exe = Path::new("/usr/bin/allmend-app");
        assert_eq!(bundled(exe), Some(Path::new("/usr/bin").join(CLI_NAME)));
    }

    #[test]
    fn r_3_6_74_under_appimage_the_app_is_started_by_the_appimage_file() {
        let exe = Path::new("/tmp/.mount_AllmeXYZ/usr/bin/allmend-app");
        assert_eq!(
            launch_path(Some("/home/me/Allmend.AppImage".into()), exe),
            PathBuf::from("/home/me/Allmend.AppImage")
        );
        assert_eq!(launch_path(None, exe), exe);
        assert_eq!(launch_path(Some("relative".into()), exe), exe);
    }

    #[test]
    fn r_3_6_74_copies_once_then_only_when_the_bundled_cli_changes() {
        let bundle = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("allmend/bin");
        let source = bundle.path().join(CLI_NAME);
        let app = bundle.path().join("allmend-app");
        assert_eq!(install(&source, &dir, &app).unwrap(), Installed::NoSidecar);
        assert!(!dir.exists(), "nothing written without a sidecar");
        std::fs::write(&source, b"version 1").unwrap();
        let target = dir.join(CLI_NAME);
        assert_eq!(
            install(&source, &dir, &app).unwrap(),
            Installed::Copied(target.clone())
        );
        assert_eq!(std::fs::read(&target).unwrap(), b"version 1");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&target).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o755, "executable");
        }
        assert_eq!(
            std::fs::read_to_string(dir.join(APP_PATH_FILE)).unwrap(),
            format!("{}\n", app.display())
        );
        assert_eq!(
            install(&source, &dir, &app).unwrap(),
            Installed::Unchanged(target.clone())
        );
        // An update of the app brings a new CLI; the same size still compares the bytes.
        std::fs::write(&source, b"version 2").unwrap();
        assert_eq!(
            install(&source, &dir, &app).unwrap(),
            Installed::Copied(target.clone())
        );
        assert_eq!(std::fs::read(&target).unwrap(), b"version 2");
        // The app moved: the recorded path follows.
        let moved = bundle.path().join("Allmend.AppImage");
        install(&source, &dir, &moved).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join(APP_PATH_FILE)).unwrap(),
            format!("{}\n", moved.display())
        );
        // No temporary files are left behind.
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        let mut expected = [APP_PATH_FILE, CLI_NAME];
        expected.sort_unstable();
        assert_eq!(names, expected);
    }

    fn external_bin(config: &str) -> Option<Vec<String>> {
        let value: serde_json::Value = serde_json::from_str(config).unwrap();
        serde_json::from_value(value["bundle"]["externalBin"].clone()).unwrap()
    }

    #[test]
    fn r_3_6_74_only_a_build_with_the_bundle_config_carries_the_cli() {
        let bundle = external_bin(include_str!("../tauri.bundle.json"));
        assert!(
            carries_cli(bundle.as_deref()),
            "the bundle config names {SIDECAR}"
        );
        let plain = external_bin(include_str!("../tauri.conf.json"));
        assert!(
            !carries_cli(plain.as_deref()),
            "unbundled builds carry none"
        );
        assert!(!carries_cli(Some(&["binaries/other".to_owned()])));
    }

    #[test]
    fn r_3_6_74_an_unbundled_build_writes_nothing_though_a_cli_sits_beside_it() {
        // `target/debug/` holds the workspace's `allmend` beside `allmend-app`.
        let target = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let exe = target.path().join("allmend-app");
        std::fs::write(target.path().join(CLI_NAME), b"debug build").unwrap();
        assert_eq!(
            install_from(false, &exe, home.path(), None).unwrap(),
            Installed::NoSidecar
        );
        assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0);
        install_for_user(false, Some(home.path().to_path_buf()));
        assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0);
        // A bundle build copies it.
        let dir = stable_dir(std::env::consts::OS, home.path());
        assert_eq!(
            install_from(true, &exe, home.path(), None).unwrap(),
            Installed::Copied(dir.join(CLI_NAME))
        );
    }

    #[test]
    fn r_3_6_74_the_app_path_file_is_the_one_the_cli_reads() {
        // `crates/vault-cli/src/gui.rs` names the same file; the CLI is a separate binary, so
        // the name is pinned by reading its source.
        let gui = include_str!("../../../crates/vault-cli/src/gui.rs");
        assert!(
            gui.contains(&format!(
                "pub const APP_PATH_FILE: &str = \"{APP_PATH_FILE}\";"
            )),
            "the CLI reads another file"
        );
    }
}
