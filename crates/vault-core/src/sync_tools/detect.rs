// SPDX-License-Identifier: AGPL-3.0-or-later
//! Which sync tools a vault folder on this computer is in (R-3.3.118), from the data in
//! [`super::TOOLS`], and the two exclusions Allmend makes or offers: Dropbox's ignore attribute
//! on `.allmend/local`, and the line for Syncthing's `.stignore`.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use serde::Serialize;

use super::{SyncTool, TOOLS, ToolSigns};

/// A tool the vault's folder is in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Detected {
    /// The tool.
    pub tool: SyncTool,
    /// The folder the tool syncs (or the repository's), which holds the vault's folder.
    pub folder: PathBuf,
}

/// The tools whose folder holds `root` (the vault's folder, absolute), in [`TOOLS`] order,
/// each with the nearest such folder. `var` reads the environment.
#[must_use]
pub fn detect(root: &Path, var: &dyn Fn(&str) -> Option<OsString>) -> Vec<Detected> {
    TOOLS
        .iter()
        .filter_map(|signs| {
            folder_of(signs, root, var).map(|folder| Detected {
                tool: signs.tool,
                folder,
            })
        })
        .collect()
}

fn folder_of(
    signs: &ToolSigns,
    root: &Path,
    var: &dyn Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    for dir in root.ancestors() {
        if signs
            .markers
            .iter()
            .any(|m| std::fs::symlink_metadata(dir.join(m)).is_ok())
        {
            return Some(dir.to_path_buf());
        }
    }
    if let Some(folder) = signs.path_parts.iter().find_map(|p| by_parts(root, p)) {
        return Some(folder);
    }
    signs.env_roots.iter().find_map(|name| {
        let folder = PathBuf::from(var(name).filter(|v| !v.is_empty())?);
        root.starts_with(&folder).then_some(folder)
    })
}

/// The folder ending the first run of `root`'s segments that matches `pattern` (segments
/// separated by `/`; a last segment ending in `*` matches any segment starting with the rest).
fn by_parts(root: &Path, pattern: &str) -> Option<PathBuf> {
    let want: Vec<&str> = pattern.split('/').collect();
    let comps: Vec<Component<'_>> = root.components().collect();
    let names: Vec<Option<&str>> = comps
        .iter()
        .map(|c| match c {
            Component::Normal(n) => n.to_str(),
            _ => None,
        })
        .collect();
    let fits = |name: Option<&str>, w: &str| {
        name.is_some_and(|n| match w.strip_suffix('*') {
            Some(prefix) => n.starts_with(prefix),
            None => n == w,
        })
    };
    (0..names.len()).find_map(|start| {
        let end = start + want.len();
        (end <= names.len()
            && want
                .iter()
                .enumerate()
                .all(|(k, w)| fits(names[start + k], w)))
        .then(|| comps[..end].iter().collect())
    })
}

/// The line to add to the `.stignore` of the Syncthing folder `folder` so it leaves the
/// per-computer state of the vault at `root` alone (R-3.3.118): `/<vault's path in the
/// folder>/.allmend/local*`, which also covers set-aside folders (R-3.3.116). The vault's path
/// is written literally: Syncthing's glob characters in it are escaped ([`glob_literal`]).
#[must_use]
pub fn stignore_line(folder: &Path, root: &Path) -> String {
    let rel = root.strip_prefix(folder).unwrap_or(Path::new(""));
    let mut line = String::new();
    for c in rel.components() {
        if let Component::Normal(n) = c {
            line.push('/');
            line.push_str(&glob_literal(&n.to_string_lossy(), cfg!(windows)));
        }
    }
    line.push_str(concat!("/", vault_dir!(), "/local*"));
    line
}

/// `name` as a `.stignore` pattern that matches only itself: each of Syncthing's glob
/// characters (`*`, `?`, `[`, `]`, `{`, `}` and `\`) after a backslash, its escape; on Windows,
/// where the backslash separates folders, `*`, `?`, `[`, `{` and `}` each in a one-character
/// class (`[*]`) instead (a `]` outside a class, and a `\`, which no Windows name holds, need
/// nothing there).
pub(crate) fn glob_literal(name: &str, windows: bool) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        match c {
            '*' | '?' | '[' | '{' | '}' if windows => {
                out.push('[');
                out.push(c);
                out.push(']');
            }
            '*' | '?' | '[' | ']' | '{' | '}' | '\\' if !windows => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// The extended attribute (macOS) or stream (Windows) Dropbox leaves a file or folder out of
/// syncing for, set to `1`. Linux keeps user attributes under `user.`.
#[cfg(target_os = "linux")]
const DROPBOX_IGNORED: &str = "user.com.dropbox.ignored";
#[cfg(not(target_os = "linux"))]
const DROPBOX_IGNORED: &str = "com.dropbox.ignored";

/// The attribute macOS's File Provider (Dropbox in `~/Library/CloudStorage`) leaves an item out
/// of syncing for (spike §3, Dropbox's help page).
#[cfg(target_vendor = "apple")]
const FILE_PROVIDER_IGNORED: &str = "com.apple.fileprovider.ignore#P";

/// The attribute Dropbox reads for `local`: File Provider's under `Library/CloudStorage`.
#[cfg(any(target_os = "linux", target_vendor = "apple"))]
fn attribute_for(local: &Path) -> &'static str {
    #[cfg(target_vendor = "apple")]
    if by_parts(local, "Library/CloudStorage").is_some() {
        return FILE_PROVIDER_IGNORED;
    }
    let _ = local;
    DROPBOX_IGNORED
}

/// Tells Dropbox to leave the folder `local` (a vault's `.allmend/local`) out of syncing
/// (R-3.3.118): its ignore attribute, `1`, as Dropbox's help page "How to set a Dropbox file or
/// folder to be ignored" gives it per platform (File Provider's attribute under
/// `Library/CloudStorage` on macOS). Dropbox removes a folder it already synced from its server
/// and the other computers once it is ignored (spike §3).
///
/// # Errors
/// The attribute or stream could not be set (a file system without them); a platform without
/// either says so.
pub fn exclude_from_dropbox(local: &Path) -> std::io::Result<()> {
    #[cfg(any(target_os = "linux", target_vendor = "apple"))]
    {
        rustix::fs::setxattr(
            local,
            attribute_for(local),
            b"1",
            rustix::fs::XattrFlags::empty(),
        )
        .map_err(std::io::Error::from)
    }
    #[cfg(windows)]
    {
        let mut stream = local.as_os_str().to_owned();
        stream.push(":");
        stream.push(DROPBOX_IGNORED);
        std::fs::write(PathBuf::from(stream), b"1")
    }
    #[cfg(not(any(target_os = "linux", target_vendor = "apple", windows)))]
    {
        let _ = (local, DROPBOX_IGNORED);
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "no extended attributes here",
        ))
    }
}

/// Whether Dropbox's ignore attribute is set on `local` (for tests and the notice).
#[must_use]
pub fn dropbox_excluded(local: &Path) -> bool {
    #[cfg(any(target_os = "linux", target_vendor = "apple"))]
    {
        let mut buf = [0u8; 8];
        rustix::fs::getxattr(local, attribute_for(local), &mut buf[..])
            .is_ok_and(|n| &buf[..n] == b"1")
    }
    #[cfg(windows)]
    {
        let mut stream = local.as_os_str().to_owned();
        stream.push(":");
        stream.push(DROPBOX_IGNORED);
        std::fs::read(PathBuf::from(stream)).is_ok_and(|b| b == b"1")
    }
    #[cfg(not(any(target_os = "linux", target_vendor = "apple", windows)))]
    {
        let _ = local;
        false
    }
}
