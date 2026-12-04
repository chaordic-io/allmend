// SPDX-License-Identifier: AGPL-3.0-or-later
//! File sync tools a vault folder may live in: Dropbox, Syncthing, iCloud Drive, `OneDrive`,
//! Google Drive and git (docs/proposals/bring-your-own-sync.md; R-3.1.86, R-3.1.87, R-3.3.118).
//!
//! Everything that tells one tool from another is data, one entry per tool or pattern, never a
//! branch per tool (CLAUDE.md, E4): [`TOOLS`] says how to recognise a tool's folder,
//! [`COPY_PATTERNS`] how each names its conflict copies. [`markers`] reads git's conflict
//! markers into the same two versions a conflict copy gives.

mod copies;
#[cfg(not(target_arch = "wasm32"))]
mod detect;
#[cfg(not(target_arch = "wasm32"))]
pub mod git;
#[cfg(not(target_arch = "wasm32"))]
pub mod git_index;
pub mod markers;

#[cfg(test)]
pub(crate) mod tests;

pub use copies::{COPY_PATTERNS, CopyContext, CopyOf, CopyPattern, conflict_copies, copy_of};
#[cfg(not(target_arch = "wasm32"))]
pub use detect::{Detected, detect, dropbox_excluded, exclude_from_dropbox, stignore_line};

use serde::{Deserialize, Serialize};

/// git's one-time fix when git tracks a vault's per-computer state (R-3.3.122), run in the vault's
/// folder: git keeps the files, only no longer tracks them, and `.allmend/.gitignore` keeps them
/// out from then on. Allmend shows it and never runs it.
pub const UNTRACK_LOCAL: &str = concat!("git rm -r --cached ", vault_dir!(), "/local");

/// A file sync tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncTool {
    /// Dropbox.
    Dropbox,
    /// Syncthing.
    Syncthing,
    /// iCloud Drive.
    IcloudDrive,
    /// Microsoft `OneDrive`.
    Onedrive,
    /// Google Drive for desktop.
    GoogleDrive,
    /// A git repository.
    Git,
}

impl SyncTool {
    /// Its stable name (`dropbox`, `icloud_drive`): what the app's catalogues and the help page
    /// key on.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dropbox => "dropbox",
            Self::Syncthing => "syncthing",
            Self::IcloudDrive => "icloud_drive",
            Self::Onedrive => "onedrive",
            Self::GoogleDrive => "google_drive",
            Self::Git => "git",
        }
    }
}

/// How a tool's synced folder is recognised (R-3.3.118): all of it is data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolSigns {
    /// The tool.
    pub tool: SyncTool,
    /// Its name as conflict callouts and lint messages write it (English, as the files are).
    pub name: &'static str,
    /// Names, any of which in the vault's folder or a folder above it marks that folder as the
    /// tool's synced folder (`.stfolder`, `.dropbox`, `.git`).
    pub markers: &'static [&'static str],
    /// Runs of path segments, any of which in the vault's absolute path (matched as whole
    /// segments, a trailing `*` matching the rest of one) marks it as in the tool's folder
    /// (`Library/Mobile Documents/com~apple~CloudDocs`). The folder they end in is the synced one.
    pub path_parts: &'static [&'static str],
    /// Environment variables that name the tool's folder (`OneDrive`).
    pub env_roots: &'static [&'static str],
    /// Whether the tool can be told to leave `.allmend/local` alone (R-3.3.118): git
    /// (`.allmend/.gitignore`), Dropbox (its ignore attribute) and Syncthing (`.stignore`).
    pub can_exclude: bool,
}

/// The tools, in the order a notice names them. Sources: docs/spikes/2026-12-03-bring-your-own-sync.md.
pub const TOOLS: &[ToolSigns] = &[
    ToolSigns {
        tool: SyncTool::Git,
        name: "git",
        markers: &[".git"],
        path_parts: &[],
        env_roots: &[],
        can_exclude: true,
    },
    ToolSigns {
        tool: SyncTool::Syncthing,
        name: "Syncthing",
        markers: &[".stfolder"],
        path_parts: &[],
        env_roots: &[],
        can_exclude: true,
    },
    ToolSigns {
        tool: SyncTool::Dropbox,
        name: "Dropbox",
        markers: &[".dropbox", ".dropbox.cache"],
        path_parts: &["Library/CloudStorage/Dropbox*"],
        env_roots: &[],
        can_exclude: true,
    },
    ToolSigns {
        tool: SyncTool::IcloudDrive,
        name: "iCloud Drive",
        markers: &[],
        path_parts: &[
            "Library/Mobile Documents/com~apple~CloudDocs",
            "iCloudDrive",
        ],
        env_roots: &[],
        can_exclude: false,
    },
    ToolSigns {
        tool: SyncTool::Onedrive,
        name: "OneDrive",
        markers: &[],
        path_parts: &["Library/CloudStorage/OneDrive*"],
        env_roots: &["OneDrive", "OneDriveConsumer", "OneDriveCommercial"],
        can_exclude: false,
    },
    ToolSigns {
        tool: SyncTool::GoogleDrive,
        name: "Google Drive",
        markers: &[".tmp.drivedownload", ".tmp.driveupload"],
        path_parts: &["Library/CloudStorage/GoogleDrive*", "My Drive"],
        env_roots: &[],
        can_exclude: false,
    },
];

/// The signs of `tool`.
#[must_use]
pub fn signs(tool: SyncTool) -> &'static ToolSigns {
    TOOLS
        .iter()
        .find(|s| s.tool == tool)
        .unwrap_or_else(|| unreachable!("every tool has signs"))
}
