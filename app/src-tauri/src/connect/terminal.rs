// SPDX-License-Identifier: AGPL-3.0-or-later
//! "Use `allmend` in my terminal" (R-3.6.81; §Q9 (a)): the per-user copy's folder on `PATH`, on
//! request, with Undo: a marked block at the end of the login shell's file on Linux and macOS,
//! an entry in the user's `Path` on Windows.

use std::path::{Path, PathBuf};

use serde::Serialize;
use vault_core::session::ApiError;

use super::engine::{Env, write_atomic};
use super::targets::Os;

/// The block's first line.
pub const BEGIN: &str = "# >>> allmend >>>";
/// The block's last line.
pub const END: &str = "# <<< allmend <<<";

/// Where `allmend` stands for the terminal, as [`TerminalPath::state`] says it. The UI decodes
/// exactly these (`TERMINAL_STATES` in `app/src/platform/agents.ts`, pinned by `tests/core_bridge.rs`).
pub mod states {
    /// `allmend` is found on the terminal's path already, not through us.
    pub const ON_PATH: &str = "onPath";
    /// Our lines (or folder) are in.
    pub const ADDED: &str = "added";
    /// They can be added.
    pub const AVAILABLE: &str = "available";
    /// The file can't be written, or is a link that loops: the lines to add by hand.
    pub const READ_ONLY: &str = "readOnly";
    /// The file can't be read: the lines to add by hand.
    pub const UNREADABLE: &str = "unreadable";
    /// No `allmend` to add.
    pub const NO_CLI: &str = "noCli";
    /// Every state.
    pub const ALL: &[&str] = &[ON_PATH, ADDED, AVAILABLE, READ_ONLY, UNREADABLE, NO_CLI];
}

/// Where `allmend` stands for the terminal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalPath {
    /// One of [`states::ALL`].
    pub state: &'static str,
    /// `onPath`: where `allmend` is found; else the file changed (or "user Path").
    pub at: Option<String>,
    /// The lines added (or the folder, on Windows).
    pub change: Option<String>,
    /// What changes: `profile`, lines at the end of a shell's file (Linux, macOS), or
    /// `userPath`, a folder added to the user's `Path` (Windows).
    pub kind: &'static str,
}

/// [`TerminalPath::kind`] on Linux and macOS.
const PROFILE: &str = "profile";

/// The shell file Connect adds the block to, by `$SHELL` (R-3.6.81), and whether it is fish.
fn profile(env: &Env, shell: Option<&str>) -> (PathBuf, bool) {
    let name = shell
        .and_then(|s| Path::new(s).file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("");
    let home = &env.home;
    match name {
        "zsh" => (home.join(".zshrc"), false),
        "bash" if env.os == Os::Macos => (home.join(".bash_profile"), false),
        "bash" => (home.join(".bashrc"), false),
        "fish" => (
            home.join(".config")
                .join("fish")
                .join("conf.d")
                .join("allmend.fish"),
            true,
        ),
        _ => (home.join(".profile"), false),
    }
}

/// The block adding `dir` to `PATH`.
#[must_use]
pub fn block(dir: &Path, fish: bool) -> String {
    let dir = dir.display().to_string();
    let line = if fish {
        format!(
            "set -gx PATH {} $PATH",
            super::engine::quote(Os::Linux, &dir)
        )
    } else {
        let escaped: String = dir
            .chars()
            .flat_map(|c| match c {
                '"' | '\\' | '$' | '`' => vec!['\\', c],
                c => vec![c],
            })
            .collect();
        format!("export PATH=\"{escaped}:$PATH\"")
    };
    format!("{BEGIN}\n{line}\n{END}\n")
}

/// Where `needle` first appears in `bytes`.
fn find(bytes: &[u8], needle: &[u8]) -> Option<usize> {
    bytes.windows(needle.len()).position(|w| w == needle)
}

/// The file's bytes without our block, if it has one. Bytes, not text: a shell file may hold
/// bytes that aren't UTF-8 (an old Latin-1 comment), and every one of them stays.
fn without_block(text: &[u8]) -> Option<Vec<u8>> {
    let start = find(text, format!("{BEGIN}\n").as_bytes())?;
    let end_at =
        find(&text[start..], format!("{END}\n").as_bytes()).map(|i| start + i + END.len() + 1)?;
    // The line ending added before the block goes with it.
    let start = if start > 0 && text[..start].ends_with(b"\n\n") {
        start - 1
    } else {
        start
    };
    Some([&text[..start], &text[end_at..]].concat())
}

/// The shell file's bytes: empty when it doesn't exist, `None` when it can't be read (it is then
/// never written: replacing what can't be read would lose it).
fn read_profile(file: &Path) -> Option<Vec<u8>> {
    match std::fs::read(file) {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Vec::new()),
        Err(_) => None,
    }
}

/// Where `allmend` is on `PATH` (only `PATH`: the usual folders don't count here).
fn on_path(env: &Env) -> Option<PathBuf> {
    let name = if env.os == Os::Windows {
        "allmend.exe"
    } else {
        "allmend"
    };
    env.path_var()
        .map_or_else(Vec::new, |p| std::env::split_paths(&p).collect::<Vec<_>>())
        .into_iter()
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

/// The state for the CLI copy at `cli` (R-3.6.81).
#[must_use]
pub fn state(env: &Env, cli: Option<&Path>, shell: Option<&str>) -> TerminalPath {
    let Some(dir) = cli.and_then(Path::parent) else {
        return TerminalPath {
            state: states::NO_CLI,
            at: None,
            change: None,
            kind: if env.os == Os::Windows {
                windows::USER_PATH
            } else {
                PROFILE
            },
        };
    };
    if env.os == Os::Windows {
        return windows::state(env, dir);
    }
    let (file, fish) = profile(env, shell);
    let text = read_profile(&file);
    let change = block(dir, fish);
    if text
        .as_deref()
        .is_some_and(|t| find(t, change.as_bytes()).is_some())
    {
        return TerminalPath {
            state: states::ADDED,
            at: Some(file.display().to_string()),
            change: Some(change),
            kind: PROFILE,
        };
    }
    if let Some(found) = on_path(env) {
        return TerminalPath {
            state: states::ON_PATH,
            at: Some(found.display().to_string()),
            change: None,
            kind: PROFILE,
        };
    }
    // A profile that is a link into a read-only place (home-manager's Nix store), a link that
    // loops, or a file that can't be read isn't written: the lines are shown for the user to add
    // (R-3.6.81), with the reason that applies. A looping link fails to read as well, so the link
    // is looked at first.
    let state = match super::engine::resolve_link(&file) {
        Err(_) => states::READ_ONLY,
        Ok(_) if text.is_none() => states::UNREADABLE,
        Ok(f) if !super::engine::writable(&f) => states::READ_ONLY,
        Ok(_) => states::AVAILABLE,
    };
    TerminalPath {
        state,
        at: Some(file.display().to_string()),
        change: Some(change),
        kind: PROFILE,
    }
}

/// The folder of the CLI copy; `invalid` for a build that carries none.
fn cli_dir(cli: Option<&Path>) -> Result<&Path, ApiError> {
    cli.and_then(Path::parent)
        .ok_or_else(|| ApiError::invalid("this build carries no CLI"))
}

/// Adds the folder of `cli` to `PATH` (R-3.6.81).
///
/// # Errors
/// `io` when the file can't be written; `invalid` without a CLI.
pub fn add(env: &Env, cli: Option<&Path>, shell: Option<&str>) -> Result<TerminalPath, ApiError> {
    let dir = cli_dir(cli)?;
    if env.os == Os::Windows {
        return windows::add(env, dir);
    }
    let now = state(env, cli, shell);
    if now.state != states::AVAILABLE {
        return Ok(now);
    }
    let (file, fish) = profile(env, shell);
    let text = match std::fs::read(&file) {
        Ok(t) => {
            super::engine::write_backup(&file, &t).map_err(|e| ApiError::io(e.to_string()))?;
            t
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        // Unreadable since `state` looked: nothing is written.
        Err(e) => return Err(ApiError::io(e.to_string())),
    };
    let sep: &[u8] = if text.is_empty() {
        b""
    } else if text.ends_with(b"\n") {
        b"\n"
    } else {
        b"\n\n"
    };
    let out = [&text, sep, block(dir, fish).as_bytes()].concat();
    write_atomic(&file, &out).map_err(|e| ApiError::io(e.to_string()))?;
    Ok(state(env, cli, shell))
}

/// Removes exactly our block (or entry) again (R-3.6.81).
///
/// # Errors
/// As [`add`]; `conflict` when the file is read-only (nothing written).
pub fn undo(env: &Env, cli: Option<&Path>, shell: Option<&str>) -> Result<TerminalPath, ApiError> {
    let dir = cli_dir(cli)?;
    if env.os == Os::Windows {
        return windows::undo(env, dir);
    }
    let (file, _) = profile(env, shell);
    if let Ok(text) = std::fs::read(&file)
        && let Some(out) = without_block(&text)
    {
        // A read-only file is never written (R-3.6.81): the block stays, and the user is told
        // which file it is.
        super::engine::refuse_read_only(&file)?;
        if out.trim_ascii().is_empty() && file.extension().is_some_and(|e| e == "fish") {
            std::fs::remove_file(&file).map_err(|e| ApiError::io(e.to_string()))?;
        } else {
            write_atomic(&file, &out).map_err(|e| ApiError::io(e.to_string()))?;
        }
    }
    Ok(state(env, cli, shell))
}

/// The user's `Path` on Windows, read and written in the registry through PowerShell (the value
/// passed in a variable, never through a command line). It is read unexpanded and written back
/// with its own kind, so `%USERPROFILE%` and the like stay as they were (R-3.6.81: Undo removes
/// exactly that entry).
mod windows {
    use std::path::Path;

    use super::{ApiError, Env, TerminalPath, states};

    /// [`TerminalPath::kind`] on Windows.
    pub(super) const USER_PATH: &str = "userPath";

    /// The user's `Path` as stored, `%VARS%` unexpanded, empty when there is none: as hex of its
    /// UTF-16 code units, since PowerShell writes redirected output in the console's code page
    /// (850 or 437, not UTF-8), which would turn a `ü` in a folder's name into something else.
    const READ: &str = "$v = (Get-Item -LiteralPath 'HKCU:\\Environment').GetValue('Path', '', 'DoNotExpandEnvironmentNames'); \
        -join ([Text.Encoding]::Unicode.GetBytes([string]$v) | ForEach-Object { $_.ToString('x2') })";

    /// Stores `$env:ALLMEND_USER_PATH` as the user's `Path`, keeping the value's kind (a new one
    /// is `REG_EXPAND_SZ`, as Windows makes it), then tells running programs the environment
    /// changed (setting a variable through .NET broadcasts `WM_SETTINGCHANGE`).
    const WRITE: &str = "$k = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true); \
        $kind = [Microsoft.Win32.RegistryValueKind]::ExpandString; \
        if ($k.GetValueNames() -contains 'Path') { $kind = $k.GetValueKind('Path') }; \
        $k.SetValue('Path', [string]$env:ALLMEND_USER_PATH, $kind); $k.Close(); \
        [Environment]::SetEnvironmentVariable('ALLMEND_PATH_CHANGED', $null, 'User')";

    /// `Path` with `dir` appended, or removed, and every other byte as it was, so that adding
    /// then removing gives the value back (a trailing `;`, the default user `Path`'s, included).
    pub(super) fn with(path: &str, dir: &str, add: bool) -> String {
        let has = |p: &&str| p.eq_ignore_ascii_case(dir);
        if add {
            if path.split(';').any(|p| has(&p)) {
                path.to_owned()
            } else if path.is_empty() {
                dir.to_owned()
            } else if path.ends_with(';') {
                format!("{path}{dir};")
            } else {
                format!("{path};{dir}")
            }
        } else {
            let parts: Vec<&str> = path.split(';').collect();
            let kept: Vec<&str> = parts.iter().copied().filter(|p| !has(p)).collect();
            if kept.len() == parts.len() {
                path.to_owned()
            } else {
                kept.join(";")
            }
        }
    }

    /// The text whose UTF-16LE bytes `hex` spells ([`READ`]'s output); `None` for anything
    /// else, so a value that can't be read exactly is never written back.
    pub(super) fn from_utf16_hex(hex: &str) -> Option<String> {
        let bytes = hex::decode(hex.trim()).ok()?;
        let (pairs, rest) = bytes.as_chunks::<2>();
        if !rest.is_empty() {
            return None;
        }
        let units: Vec<u16> = pairs.iter().map(|b| u16::from_le_bytes(*b)).collect();
        String::from_utf16(&units).ok()
    }

    fn run(env: &Env, script: &str, value: Option<&str>) -> Result<String, ApiError> {
        let program = env
            .find_program("powershell")
            .ok_or_else(|| ApiError::unavailable("PowerShell isn't on this computer"))?;
        let mut c = super::super::engine::windowless(&program);
        c.args(["-NoProfile", "-NonInteractive", "-Command", script]);
        if let Some(v) = value {
            c.env("ALLMEND_USER_PATH", v);
        }
        let out = c.output().map_err(|e| ApiError::io(e.to_string()))?;
        if !out.status.success() {
            return Err(ApiError::io(
                String::from_utf8_lossy(&out.stderr).into_owned(),
            ));
        }
        // Only PowerShell's line ending goes: the value's own bytes stay.
        Ok(String::from_utf8_lossy(&out.stdout)
            .trim_end_matches(['\r', '\n'])
            .to_owned())
    }

    pub(super) fn read(env: &Env) -> Result<String, ApiError> {
        from_utf16_hex(&run(env, READ, None)?)
            .ok_or_else(|| ApiError::io("the user's Path can't be read exactly"))
    }

    pub(super) fn write(env: &Env, value: &str) -> Result<(), ApiError> {
        run(env, WRITE, Some(value)).map(|_| ())
    }

    pub(super) fn state(env: &Env, dir: &Path) -> TerminalPath {
        let dir = dir.display().to_string();
        let current = read(env).unwrap_or_default();
        let added = current.split(';').any(|p| p.eq_ignore_ascii_case(&dir));
        if !added && let Some(found) = super::on_path(env) {
            return TerminalPath {
                state: states::ON_PATH,
                at: Some(found.display().to_string()),
                change: None,
                kind: USER_PATH,
            };
        }
        TerminalPath {
            state: if added {
                states::ADDED
            } else {
                states::AVAILABLE
            },
            at: Some("Path".to_owned()),
            change: Some(dir),
            kind: USER_PATH,
        }
    }

    pub(super) fn add(env: &Env, dir: &Path) -> Result<TerminalPath, ApiError> {
        let now = state(env, dir);
        if now.state != states::AVAILABLE {
            return Ok(now);
        }
        change(env, dir, true)
    }

    pub(super) fn undo(env: &Env, dir: &Path) -> Result<TerminalPath, ApiError> {
        change(env, dir, false)
    }

    fn change(env: &Env, dir: &Path, add: bool) -> Result<TerminalPath, ApiError> {
        let current = read(env)?;
        let next = with(&current, &dir.display().to_string(), add);
        if next != current {
            write(env, &next)?;
        }
        Ok(state(env, dir))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // tests: a panic is the failure report

    use super::*;

    fn env(home: &Path, os: Os) -> Env {
        Env::isolated(os, home, &[("PATH", std::ffi::OsStr::new("/nonexistent"))])
    }

    #[test]
    fn r_3_6_81_the_block_goes_to_the_login_shells_file_and_undo_removes_exactly_it() {
        let home = tempfile::tempdir().unwrap();
        let cli = home.path().join(".local/share/allmend/bin/allmend");
        let env = env(home.path(), Os::Linux);
        let rc = home.path().join(".zshrc");
        std::fs::write(&rc, "alias ll='ls -l'").unwrap();
        let s = state(&env, Some(&cli), Some("/usr/bin/zsh"));
        assert_eq!(s.state, "available");
        assert_eq!(s.at.as_deref(), Some(rc.display().to_string().as_str()));
        let dir = cli.parent().unwrap().display().to_string();
        assert_eq!(
            s.change.as_deref(),
            Some(format!("{BEGIN}\nexport PATH=\"{dir}:$PATH\"\n{END}\n").as_str())
        );
        let s = add(&env, Some(&cli), Some("/usr/bin/zsh")).unwrap();
        assert_eq!(s.state, "added");
        let text = std::fs::read_to_string(&rc).unwrap();
        assert_eq!(
            text,
            format!("alias ll='ls -l'\n\n{BEGIN}\nexport PATH=\"{dir}:$PATH\"\n{END}\n")
        );
        assert_eq!(
            std::fs::read_to_string(home.path().join(".zshrc.allmend-backup")).unwrap(),
            "alias ll='ls -l'"
        );
        // Adding again adds nothing.
        add(&env, Some(&cli), Some("/usr/bin/zsh")).unwrap();
        assert_eq!(std::fs::read_to_string(&rc).unwrap(), text);
        // The user writes after the block; Undo removes only the block.
        std::fs::write(&rc, format!("{text}export EDITOR=vi\n")).unwrap();
        let s = undo(&env, Some(&cli), Some("/usr/bin/zsh")).unwrap();
        assert_eq!(s.state, "available");
        assert_eq!(
            std::fs::read_to_string(&rc).unwrap(),
            "alias ll='ls -l'\nexport EDITOR=vi\n"
        );
    }

    // Unix only: on Windows a symbolic link needs a privilege (or developer mode) a test can't
    // count on, and the Windows option writes the registry, not a file.
    #[cfg(unix)]
    #[test]
    fn r_3_6_81_a_symlinked_profile_stays_a_link_and_its_target_gets_the_block() {
        // A dotfiles repository (stow, yadm, home-manager) links ~/.zshrc.
        let home = tempfile::tempdir().unwrap();
        let cli = home.path().join(".local/share/allmend/bin/allmend");
        let env = env(home.path(), Os::Linux);
        let target = home.path().join("dotfiles/zsh/zshrc");
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, "alias ll='ls -l'\n").unwrap();
        let rc = home.path().join(".zshrc");
        std::os::unix::fs::symlink("dotfiles/zsh/zshrc", &rc).unwrap();
        let is_link = |p: &Path| {
            std::fs::symlink_metadata(p)
                .unwrap()
                .file_type()
                .is_symlink()
        };
        assert_eq!(state(&env, Some(&cli), Some("zsh")).state, "available");
        let s = add(&env, Some(&cli), Some("zsh")).unwrap();
        assert_eq!(s.state, "added");
        assert!(is_link(&rc), "still a link after adding");
        assert_eq!(
            std::fs::read_link(&rc).unwrap(),
            Path::new("dotfiles/zsh/zshrc")
        );
        let text = std::fs::read_to_string(&target).unwrap();
        assert!(
            text.starts_with("alias ll='ls -l'\n\n") && text.contains(BEGIN),
            "{text}"
        );
        // The backup is beside the target.
        assert_eq!(
            std::fs::read_to_string(home.path().join("dotfiles/zsh/zshrc.allmend-backup")).unwrap(),
            "alias ll='ls -l'\n"
        );
        assert!(!home.path().join(".zshrc.allmend-backup").exists());
        let s = undo(&env, Some(&cli), Some("zsh")).unwrap();
        assert_eq!(s.state, "available");
        assert!(is_link(&rc), "still a link after Undo");
        assert_eq!(
            std::fs::read_to_string(&target).unwrap(),
            "alias ll='ls -l'\n"
        );
    }

    #[cfg(unix)]
    #[test]
    fn r_3_6_81_a_profile_this_user_cant_write_is_shown_not_written_though_its_write_bits_are_set()
    {
        // Regression: a root-owned ~/.zshrc (0644) read as `available`, as only the bits were read.
        use std::os::unix::fs::PermissionsExt as _;
        let home = tempfile::tempdir().unwrap();
        let cli = home.path().join("bin/allmend");
        let env = env(home.path(), Os::Linux);
        let rc = home.path().join(".zshrc");
        std::fs::write(&rc, "# mine\n").unwrap();
        if !crate::connect::engine::tests::kept_from_writing(&rc, 0o466) {
            eprintln!("skipped: running as root, who may write any file");
            return;
        }
        let s = state(&env, Some(&cli), Some("zsh"));
        assert_eq!(s.state, "readOnly");
        assert_eq!(
            add(&env, Some(&cli), Some("zsh")).unwrap(),
            s,
            "nothing written"
        );
        std::fs::set_permissions(&rc, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(std::fs::read_to_string(&rc).unwrap(), "# mine\n");
        assert!(!home.path().join(".zshrc.allmend-backup").exists());
    }

    #[cfg(unix)]
    #[test]
    fn r_3_6_81_a_read_only_or_looping_profile_is_shown_not_written() {
        use std::os::unix::fs::PermissionsExt as _;
        let home = tempfile::tempdir().unwrap();
        let cli = home.path().join("bin/allmend");
        let env = env(home.path(), Os::Linux);
        // Home-manager: ~/.zshrc links into the read-only Nix store.
        let store = home.path().join("nix/store/abc-zshrc");
        std::fs::create_dir_all(&store).unwrap();
        let target = store.join("zshrc");
        std::fs::write(&target, "# managed\n").unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o444)).unwrap();
        std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o555)).unwrap();
        let rc = home.path().join(".zshrc");
        std::os::unix::fs::symlink(&target, &rc).unwrap();
        let s = state(&env, Some(&cli), Some("zsh"));
        assert_eq!(s.state, "readOnly");
        assert_eq!(s.at.as_deref(), Some(rc.display().to_string().as_str()));
        assert_eq!(
            s.change,
            Some(block(cli.parent().unwrap(), false)),
            "the lines to add by hand"
        );
        assert_eq!(
            add(&env, Some(&cli), Some("zsh")).unwrap(),
            s,
            "nothing written"
        );
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "# managed\n");
        assert_eq!(
            std::fs::read_dir(&store).unwrap().count(),
            1,
            "no backup, no copy"
        );
        assert!(!home.path().join(".zshrc.allmend-backup").exists());
        std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o755)).unwrap();
        // A link that loops is never written either.
        std::fs::remove_file(&rc).unwrap();
        let other = home.path().join(".zshrc-other");
        std::os::unix::fs::symlink(&other, &rc).unwrap();
        std::os::unix::fs::symlink(&rc, &other).unwrap();
        assert_eq!(
            add(&env, Some(&cli), Some("zsh")).unwrap().state,
            "readOnly"
        );
        assert!(
            std::fs::symlink_metadata(&rc)
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }

    /// An empty Linux home, and where the CLI copy is in it.
    fn linux_home() -> (tempfile::TempDir, PathBuf, Env) {
        let home = tempfile::tempdir().unwrap();
        let env = env(home.path(), Os::Linux);
        let cli = home.path().join("bin/allmend");
        (home, cli, env)
    }

    #[test]
    fn r_3_6_81_a_profile_that_isnt_utf8_keeps_every_byte() {
        // Regression: a profile with one Latin-1 byte read as "", and adding replaced the
        // whole file with our block, without a backup.
        let (home, cli, env) = linux_home();
        let rc = home.path().join(".zshrc");
        let original: &[u8] = b"# J\xe9rgen\nalias ll='ls -l'\n";
        std::fs::write(&rc, original).unwrap();
        assert_eq!(state(&env, Some(&cli), Some("zsh")).state, "available");
        assert_eq!(add(&env, Some(&cli), Some("zsh")).unwrap().state, "added");
        let added = std::fs::read(&rc).unwrap();
        let block = block(cli.parent().unwrap(), false);
        assert_eq!(added, [original, b"\n", block.as_bytes()].concat());
        assert_eq!(
            std::fs::read(home.path().join(".zshrc.allmend-backup")).unwrap(),
            original
        );
        assert_eq!(
            undo(&env, Some(&cli), Some("zsh")).unwrap().state,
            "available"
        );
        assert_eq!(std::fs::read(&rc).unwrap(), original);
    }

    #[test]
    fn r_3_6_81_a_profile_that_cant_be_read_is_never_written() {
        // A folder where the file should be: reading fails for every user, root included.
        let (home, cli, env) = linux_home();
        let rc = home.path().join(".zshrc");
        std::fs::create_dir_all(rc.join("inside")).unwrap();
        let s = state(&env, Some(&cli), Some("zsh"));
        // Its own state, so the setting gives the true reason (it can't be read), not that the
        // file is read-only.
        assert_eq!(s.state, "unreadable");
        assert_eq!(s.at, Some(rc.display().to_string()));
        assert_eq!(s.change, Some(block(cli.parent().unwrap(), false)));
        assert_eq!(add(&env, Some(&cli), Some("zsh")).unwrap(), s);
        assert!(rc.join("inside").is_dir());
        assert!(!home.path().join(".zshrc.allmend-backup").exists());
    }

    #[cfg(unix)]
    #[test]
    fn r_3_6_81_undo_leaves_a_profile_made_read_only_since() {
        use std::os::unix::fs::PermissionsExt as _;
        let (home, cli, env) = linux_home();
        add(&env, Some(&cli), Some("bash")).unwrap();
        let rc = home.path().join(".bashrc");
        let text = std::fs::read(&rc).unwrap();
        std::fs::set_permissions(&rc, std::fs::Permissions::from_mode(0o444)).unwrap();
        let refused = undo(&env, Some(&cli), Some("bash")).unwrap_err();
        assert_eq!(refused.code, "conflict");
        // Named, so the app says the file is read-only rather than "try again".
        assert_eq!(
            refused.refusal,
            Some(vault_core::session::Refusal::ReadOnly {
                path: rc.display().to_string()
            })
        );
        assert_eq!(std::fs::read(&rc).unwrap(), text);
    }

    #[test]
    fn r_3_6_81_on_windows_allmend_already_on_path_is_said() {
        // Regression: Windows never looked at PATH, and offered a second entry.
        let home = tempfile::tempdir().unwrap();
        let scoop = home.path().join("scoop-shims");
        std::fs::create_dir_all(&scoop).unwrap();
        std::fs::write(scoop.join("allmend.exe"), "").unwrap();
        let env = Env::isolated(Os::Windows, home.path(), &[("PATH", scoop.as_os_str())]);
        let cli = home.path().join("copy/allmend.exe");
        let s = state(&env, Some(&cli), None);
        assert_eq!(s.state, "onPath");
        assert_eq!(
            s.at.as_deref(),
            Some(scoop.join("allmend.exe").display().to_string().as_str())
        );
        assert_eq!(s.kind, "userPath");
        assert_eq!(add(&env, Some(&cli), None).unwrap(), s, "nothing added");
    }

    #[test]
    fn r_3_6_81_the_windows_path_is_read_as_utf16_not_the_console_code_page() {
        // `C:\Ü` as UTF-16LE: 43 00 3a 00 5c 00 dc 00.
        assert_eq!(
            windows::from_utf16_hex("43003a005c00dc00\r\n").as_deref(),
            Some("C:\\\u{dc}")
        );
        assert_eq!(windows::from_utf16_hex("").as_deref(), Some(""));
        assert_eq!(windows::from_utf16_hex("430"), None, "odd digits");
        assert_eq!(windows::from_utf16_hex("4300dc"), None, "half a unit");
        assert_eq!(windows::from_utf16_hex("00d8"), None, "a lone surrogate");
        assert_eq!(windows::from_utf16_hex("zz00"), None);
    }

    #[test]
    fn r_3_6_81_the_file_per_shell_and_os() {
        let home = Path::new("/h");
        let linux = env(home, Os::Linux);
        let mac = env(home, Os::Macos);
        assert_eq!(profile(&linux, Some("/bin/bash")).0, home.join(".bashrc"));
        assert_eq!(
            profile(&mac, Some("/bin/bash")).0,
            home.join(".bash_profile")
        );
        assert_eq!(profile(&mac, Some("/bin/zsh")).0, home.join(".zshrc"));
        assert_eq!(
            profile(&linux, Some("/usr/bin/fish")),
            (home.join(".config/fish/conf.d/allmend.fish"), true)
        );
        assert_eq!(profile(&linux, None).0, home.join(".profile"));
        assert_eq!(profile(&linux, Some("/bin/dash")).0, home.join(".profile"));
        assert_eq!(
            block(Path::new("/a b/$x"), false),
            format!("{BEGIN}\nexport PATH=\"/a b/\\$x:$PATH\"\n{END}\n")
        );
        assert_eq!(
            block(Path::new("/a b"), true),
            format!("{BEGIN}\nset -gx PATH '/a b' $PATH\n{END}\n")
        );
    }

    #[test]
    fn r_3_6_81_fish_gets_a_file_of_its_own_removed_on_undo() {
        let home = tempfile::tempdir().unwrap();
        let cli = home.path().join("bin/allmend");
        let env = env(home.path(), Os::Linux);
        add(&env, Some(&cli), Some("fish")).unwrap();
        let file = home.path().join(".config/fish/conf.d/allmend.fish");
        assert!(file.is_file());
        undo(&env, Some(&cli), Some("fish")).unwrap();
        assert!(!file.exists());
    }

    #[test]
    fn r_3_6_81_already_on_path_or_no_cli() {
        let home = tempfile::tempdir().unwrap();
        let bin = home.path().join("usr-bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("allmend"), "").unwrap();
        let env = Env::isolated(Os::Linux, home.path(), &[("PATH", bin.as_os_str())]);
        let s = state(&env, Some(&home.path().join("copy/allmend")), Some("bash"));
        assert_eq!(s.state, "onPath");
        assert_eq!(
            s.at.as_deref(),
            Some(bin.join("allmend").display().to_string().as_str())
        );
        assert_eq!(state(&env, None, None).state, "noCli");
        assert!(add(&env, None, None).is_err());
    }

    #[test]
    fn r_3_6_81_windows_path_entries() {
        assert_eq!(
            windows::with("C:\\a;C:\\b", "C:\\x", true),
            "C:\\a;C:\\b;C:\\x"
        );
        // Already there: nothing changes. (This expected `C:\a;C:\x`, dropping the user's own
        // empty entry; R-3.6.81 says Undo removes exactly our entry, so every other byte stays.)
        assert_eq!(windows::with("C:\\a;c:\\X;", "C:\\x", true), "C:\\a;c:\\X;");
        // The default user Path ends in `;`: adding then removing gives it back.
        let default = "%USERPROFILE%\\AppData\\Local\\Microsoft\\WindowsApps;";
        let added = windows::with(default, "C:\\x", true);
        assert_eq!(added, format!("{default}C:\\x;"));
        assert_eq!(windows::with(&added, "C:\\x", false), default);
        assert_eq!(
            windows::with("C:\\a;;C:\\b", "C:\\x", false),
            "C:\\a;;C:\\b"
        );
        assert_eq!(windows::with("C:\\x", "C:\\x", false), "");
        assert_eq!(windows::with("C:\\a;C:\\x", "C:\\x", false), "C:\\a");
        assert_eq!(windows::with("", "C:\\x", true), "C:\\x");
    }

    proptest::proptest! {
        #[test]
        fn r_3_6_81_property_adding_then_removing_gives_the_path_back(
            path in "[A-Za-z%:\\\\;]{0,40}",
            dir in "[A-Z]:\\\\[a-z]{1,8}",
        ) {
            proptest::prop_assume!(!path.split(';').any(|p| p.eq_ignore_ascii_case(&dir)));
            let added = windows::with(&path, &dir, true);
            proptest::prop_assert!(added.split(';').any(|p| p == dir));
            proptest::prop_assert_eq!(windows::with(&added, &dir, false), path);
        }
    }

    proptest::proptest! {
        #[test]
        fn r_3_6_81_property_every_path_reads_back_as_stored(path in "\\PC{0,40}") {
            let hex = hex::encode(path.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>());
            proptest::prop_assert_eq!(windows::from_utf16_hex(&hex), Some(path));
        }
    }

    /// The user's `Path` value and its kind as stored, for the Windows test.
    #[cfg(windows)]
    fn stored(env: &Env) -> (String, String) {
        let kind = std::process::Command::new(env.find_program("powershell").unwrap())
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "(Get-Item -LiteralPath 'HKCU:\\Environment').GetValueKind('Path')",
            ])
            .output()
            .unwrap();
        (
            windows::read(env).unwrap(),
            String::from_utf8_lossy(&kind.stdout).trim().to_owned(),
        )
    }

    #[cfg(windows)]
    #[test]
    fn r_3_6_81_on_windows_add_and_undo_keep_the_user_paths_variables_and_kind() {
        // Regression: Get/SetEnvironmentVariable expanded `%USERPROFILE%` and stored REG_SZ, so
        // Undo didn't give the user's Path back. This edits the real user Path and restores it.
        struct Restore(Env, String);
        impl Drop for Restore {
            fn drop(&mut self) {
                let _ = windows::write(&self.0, &self.1);
            }
        }
        let env = Env::current().unwrap();
        let (original, _) = stored(&env);
        let _restore = Restore(env.clone(), original.clone());
        // A folder named outside ASCII: PowerShell's console code page would mangle it.
        let mine = format!("%USERPROFILE%\\allmend-test-bin;C:\\\u{dc}n\u{ef}code-test;{original}");
        windows::write(&env, &mine).unwrap();
        let before = stored(&env);
        assert_eq!(before.0, mine);
        let home = tempfile::tempdir().unwrap();
        let cli = home.path().join("allmend.exe");
        assert_eq!(add(&env, Some(&cli), None).unwrap().state, "added");
        assert_eq!(undo(&env, Some(&cli), None).unwrap().state, "available");
        assert_eq!(stored(&env), before);
        assert_eq!(before.1, "ExpandString");
    }
}
