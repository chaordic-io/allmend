// SPDX-License-Identifier: AGPL-3.0-or-later
//! The app updates itself (R-3.6.168, docs/proposals/auto-update.md): it asks GitHub's latest
//! published release for `latest.json` (tauri.conf.json `plugins.updater`), offers a newer
//! version, downloads it and checks its signature against the update key in the app, and
//! installs it in place: the `AppImage`, the macOS app and the Windows msi. The deb and rpm,
//! which their package manager owns, are offered the release page instead. Everything runs
//! here in the shell: the webview gets no updater permissions, only these commands.
//!
//! The UI saves every open editor before it asks for the install; the install stops every vault
//! (watcher and lease) only once the update is in place, then the app starts again.

use std::sync::{Mutex, PoisonError};

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::utils::config::BundleType;
use tauri::utils::platform::bundle_type;
use tauri::{AppHandle, Manager, Runtime, State};
use tauri_plugin_updater::{Update, UpdaterBuilder, UpdaterExt};
use vault_core::session::ApiError;

use crate::core::Vaults;

/// Where a version's release page is: this, then the version (`0.1.1`).
pub const RELEASE_PAGE: &str = "https://github.com/chaordic-io/allmend/releases/tag/v";

/// How many bytes a download takes between two progress reports to the UI: a report per chunk
/// would be thousands of messages.
pub const PROGRESS_EVERY: u64 = 512 * 1024;

/// How the running build is updated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Installs {
    /// The updater replaces the app: the `AppImage`, the macOS app, the Windows msi (or NSIS).
    InPlace,
    /// The package manager owns the files (deb, rpm): the release page is offered instead.
    ReleasePage,
}

/// How a build of `bundle` is updated; `None` for a build that isn't bundled (development, the
/// end-to-end tests), which has nothing to update.
#[must_use]
pub fn installs(bundle: Option<BundleType>) -> Option<Installs> {
    Some(match bundle? {
        BundleType::Deb | BundleType::Rpm => Installs::ReleasePage,
        BundleType::AppImage
        | BundleType::App
        | BundleType::Dmg
        | BundleType::Msi
        | BundleType::Nsis => Installs::InPlace,
    })
}

/// What a check found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Checked {
    /// The build isn't bundled: updates come with installed builds.
    NotBundled,
    /// The running version is the latest published one.
    UpToDate {
        /// The running version.
        version: String,
    },
    /// A newer version is published.
    Available {
        /// The new version (`0.1.1`).
        version: String,
        /// The running version.
        current: String,
        /// Its release notes, as the release's `latest.json` gives them (markdown, shown as text).
        notes: Option<String>,
        /// When it was published (RFC 3339), if `latest.json` says.
        date: Option<String>,
        /// Whether this build installs it ([`Installs::InPlace`]); else the page is offered.
        in_place: bool,
        /// Its release page.
        page: String,
    },
}

/// How far a download got, sent to the UI every [`PROGRESS_EVERY`] bytes and at its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    /// Bytes downloaded so far.
    pub downloaded: u64,
    /// The download's size, when the server says.
    pub total: Option<u64>,
}

/// The update offered by the last check, and the one downloaded and verified, ready to install.
#[derive(Default)]
pub struct Updates {
    offered: Mutex<Option<Update>>,
    downloaded: Mutex<Option<(Update, Vec<u8>)>>,
}

impl std::fmt::Debug for Updates {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Updates").finish_non_exhaustive()
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Updates {
    /// Keeps `update` as the one offered (none when the last check offered nothing to install).
    pub fn offer(&self, update: Option<Update>) {
        *lock(&self.offered) = update;
    }

    /// The update offered, if it is `version`'s.
    ///
    /// # Errors
    /// `conflict` when that version isn't the one offered (or nothing is).
    pub fn offered(&self, version: &str) -> Result<Update, ApiError> {
        lock(&self.offered)
            .as_ref()
            .filter(|u| u.version == version)
            .cloned()
            .ok_or_else(|| {
                ApiError::conflict(format!("version {version} is not the update offered"))
            })
    }

    /// Keeps `update`, downloaded and verified as `bytes`, ready to install.
    pub fn keep_downloaded(&self, update: Update, bytes: Vec<u8>) {
        *lock(&self.downloaded) = Some((update, bytes));
    }

    /// Takes the downloaded update, if it is `version`'s; one of another version stays kept.
    ///
    /// # Errors
    /// `conflict` when that version isn't the one downloaded (or nothing is).
    pub fn take_downloaded(&self, version: &str) -> Result<(Update, Vec<u8>), ApiError> {
        let mut downloaded = lock(&self.downloaded);
        match downloaded.take() {
            Some((update, bytes)) if update.version == version => Ok((update, bytes)),
            other => {
                *downloaded = other;
                Err(ApiError::conflict(format!(
                    "version {version} is not the update downloaded"
                )))
            }
        }
    }
}

/// The target a deb or rpm reads the version from: the `AppImage`'s entry (`linux-x86_64`), as
/// there is no update of its own to install.
#[must_use]
pub fn plain_target() -> String {
    // The updater's names: `darwin` for macOS (`linux`, `windows` as Rust names them).
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    };
    format!("{os}-{}", std::env::consts::ARCH)
}

/// Asks the endpoints of `builder` whether a version newer than `current` (the running version,
/// `0.1.0`) is published. `current` is the one version the check compares with and reports, so
/// what is offered and what is said to be running never disagree. Returns what was found and,
/// when this build installs it, the update to download.
///
/// # Errors
/// `unavailable` when the endpoints can't be reached or don't answer with a release (offline:
/// expected, logged at info); `internal` when the updater can't be set up (a bad configuration,
/// or `current` isn't a version).
pub async fn check_with(
    builder: UpdaterBuilder,
    how: Installs,
    current: &str,
) -> Result<(Checked, Option<Update>), ApiError> {
    let running = current.parse().map_err(|e| {
        ApiError::internal(format!(
            "the running version {current} is not a version: {e}"
        ))
    })?;
    let builder = builder.version_comparator(move |_, release| release.version > running);
    let builder = match how {
        Installs::InPlace => builder,
        Installs::ReleasePage => builder.target(plain_target()),
    };
    let updater = builder
        .build()
        .map_err(|e| ApiError::internal(format!("the updater could not be set up: {e}")))?;
    match updater.check().await {
        Ok(Some(update)) => {
            let checked = Checked::Available {
                version: update.version.clone(),
                current: current.to_owned(),
                notes: update.body.clone(),
                date: update
                    .raw_json
                    .get("pub_date")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned),
                in_place: how == Installs::InPlace,
                page: format!("{RELEASE_PAGE}{}", update.version),
            };
            Ok((checked, (how == Installs::InPlace).then_some(update)))
        }
        Ok(None) => Ok((
            Checked::UpToDate {
                version: current.to_owned(),
            },
            None,
        )),
        Err(error) => {
            // Offline, GitHub unreachable, no release published yet: expected, said in Settings.
            tracing::info!("could not check for updates: {error}");
            Err(ApiError::unavailable(format!(
                "could not check for updates: {error}"
            )))
        }
    }
}

/// Downloads `update`, reporting progress to `progress`, and verifies its signature.
///
/// # Errors
/// `invalid` when the signature doesn't verify (logged once at error: a release signed with
/// another key, or tampered with); `unavailable` when the download fails.
pub async fn download(
    update: &Update,
    mut progress: impl FnMut(Progress),
) -> Result<Vec<u8>, ApiError> {
    let mut downloaded = 0u64;
    let mut reported = 0u64;
    let mut total = None;
    let bytes = update
        .download(
            |chunk, length| {
                downloaded += chunk as u64;
                total = length;
                if downloaded - reported >= PROGRESS_EVERY {
                    reported = downloaded;
                    progress(Progress { downloaded, total });
                }
            },
            || {},
        )
        .await
        .map_err(|error| match error {
            tauri_plugin_updater::Error::Minisign(_)
            | tauri_plugin_updater::Error::Base64(_)
            | tauri_plugin_updater::Error::SignatureUtf8(_)
            | tauri_plugin_updater::Error::SignedVersionMismatch { .. }
            | tauri_plugin_updater::Error::MissingSignedVersion => {
                // Not a network hiccup: what was published doesn't verify against the key in the app.
                tracing::error!(version = %update.version, "an update's signature was refused: {error}");
                ApiError::invalid(format!("the update's signature was refused: {error}"))
            }
            other => {
                tracing::info!("could not download the update: {other}");
                ApiError::unavailable(format!("could not download the update: {other}"))
            }
        })?;
    progress(Progress {
        downloaded: bytes.len() as u64,
        total: Some(bytes.len() as u64),
    });
    Ok(bytes)
}

/// The updater of `app`, whose installer stops every vault before it ends the app (Windows: the
/// msi's installer replaces the running app), then cleans up as Tauri does.
fn builder_of<R: Runtime>(app: &AppHandle<R>) -> UpdaterBuilder {
    let handle = app.clone();
    app.updater_builder().on_before_exit(move || {
        handle.state::<Vaults>().stop_all();
        handle.cleanup_before_exit();
    })
}

/// Checks for a newer version (R-3.6.168).
///
/// # Errors
/// As [`check_with`].
#[tauri::command]
pub async fn update_check<R: Runtime>(
    app: AppHandle<R>,
    updates: State<'_, Updates>,
) -> Result<Checked, ApiError> {
    let Some(how) = installs(bundle_type()) else {
        return Ok(Checked::NotBundled);
    };
    let current = app.package_info().version.to_string();
    let (checked, update) = check_with(builder_of(&app), how, &current).await?;
    updates.offer(update);
    Ok(checked)
}

/// Downloads and verifies the offered update of `version`, reporting progress on `progress`;
/// it is then ready for [`update_install`].
///
/// # Errors
/// `conflict` when that version isn't the one offered (or nothing is); as [`download`].
#[tauri::command]
pub async fn update_download(
    updates: State<'_, Updates>,
    version: String,
    progress: Channel<Progress>,
) -> Result<(), ApiError> {
    let update = updates.offered(&version)?;
    let bytes = download(&update, |p| {
        // The dialog only shows progress: a webview that went away doesn't stop the download.
        let _ = progress.send(p);
    })
    .await?;
    updates.keep_downloaded(update, bytes);
    Ok(())
}

/// Installs the downloaded update of `version`, stops every vault, and starts the app again.
/// Only once the update is in place are the vaults stopped: a failed install leaves the app as it
/// was. The UI saved every open editor first.
///
/// # Errors
/// `conflict` when that version isn't the one downloaded; `io` when it can't be installed.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn update_install<R: Runtime>(
    app: AppHandle<R>,
    updates: State<'_, Updates>,
    version: String,
) -> Result<(), ApiError> {
    let (update, bytes) = updates.take_downloaded(&version)?;
    install(&update, &bytes)?;
    app.state::<Vaults>().stop_all();
    app.restart()
}

/// Installs `bytes` of `update` (its signature checked again).
///
/// # Errors
/// `io` when it can't be installed (a read-only location, a full disk).
pub fn install(update: &Update, bytes: &[u8]) -> Result<(), ApiError> {
    update.install(bytes).map_err(|error| {
        // The app goes on as it was; the dialog says why.
        tracing::warn!(version = %update.version, "could not install the update: {error}");
        ApiError::io(format!("could not install the update: {error}"))
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn r_3_6_168_appimage_mac_and_windows_update_in_place_deb_and_rpm_get_the_page() {
        assert_eq!(installs(None), None);
        for bundle in [
            BundleType::AppImage,
            BundleType::App,
            BundleType::Dmg,
            BundleType::Msi,
            BundleType::Nsis,
        ] {
            assert_eq!(
                installs(Some(bundle.clone())),
                Some(Installs::InPlace),
                "{bundle:?}"
            );
        }
        for bundle in [BundleType::Deb, BundleType::Rpm] {
            assert_eq!(
                installs(Some(bundle.clone())),
                Some(Installs::ReleasePage),
                "{bundle:?}"
            );
        }
    }

    #[test]
    fn r_3_6_168_the_offer_is_camel_case_tagged_json() {
        let offer = Checked::Available {
            version: "0.1.1".into(),
            current: "0.1.0".into(),
            notes: Some("Notes".into()),
            date: None,
            in_place: true,
            page: format!("{RELEASE_PAGE}0.1.1"),
        };
        assert_eq!(
            serde_json::to_value(&offer).unwrap(),
            serde_json::json!({
                "kind": "available", "version": "0.1.1", "current": "0.1.0", "notes": "Notes",
                "date": null, "inPlace": true,
                "page": "https://github.com/chaordic-io/allmend/releases/tag/v0.1.1"
            })
        );
        assert_eq!(
            serde_json::to_value(Checked::NotBundled).unwrap(),
            serde_json::json!({ "kind": "notBundled" })
        );
    }
}
