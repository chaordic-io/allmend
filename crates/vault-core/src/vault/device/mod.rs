// SPDX-License-Identifier: AGPL-3.0-or-later
//! Which computer the per-computer state in `.allmend/local/` belongs to (R-3.3.115,
//! R-3.3.116; docs/proposals/bring-your-own-sync.md §3.2).
//!
//! A device is a random id made once per user account of a computer, kept outside every vault
//! in the account's local data folder ([`user_device_file`]). The desktop app makes it; the CLI
//! only reads it, so a CLI in a sandbox that does not share the account's data folder has no
//! device and judges nothing (the cross-kernel lock of R-3.3.7 stays as it was there).
//!
//! The vault's `.allmend/local/device.json` names the device whose state the folder holds.
//! When a vault opens with a device and the stamp names another one, the state came from
//! another computer (a sync tool, a copy, a restore). Nothing is moved: a sync tool carries a
//! rename of the folder to the other computer, where it would move that computer's live state
//! away (docs/spikes/2026-12-03-bring-your-own-sync.md §5). Instead the stamp is rewritten, a
//! case-rename record (R-3.3.5), which only the computer that wrote it may act on, is renamed
//! out of the way and kept, the other device's lock records are broken at once (R-3.3.115),
//! and what is derived (the search index, PDF text) is checked against the files by hash, as
//! on every open.
//!
//! The stamp also records this computer ([`Computer`]): its machine, so that a stamp another
//! user account of this computer wrote is this computer's state (no notice, its case-rename
//! record left where it is, the stamp left as it is), and the names of the computers that
//! stamped the folder, which tell `OneDrive`'s conflict copies from ordinary names (R-3.1.86).

use std::ffi::OsString;
use std::io::{self, ErrorKind, Write as _};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

mod computer;

pub use computer::{Computer, MAX_NAMES, is_computer_name, parse_ioreg, parse_reg_query};
#[cfg(not(target_arch = "wasm32"))]
pub use computer::{host_name, this_computer};

use super::case_rename::CASE_RENAME_RECORD;
use super::fs::{Fs, FsError};
use crate::paths::VaultPath;

/// The vault's device stamp.
pub const DEVICE_STAMP: &str = concat!(vault_dir!(), "/local/device.json");

/// The name of the per-user file that holds this account's device, under the data folder.
pub const USER_DEVICE_FILE: &str = "device.json";

/// A device: 32 lowercase hex digits, random.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DeviceId(String);

impl DeviceId {
    /// A new random device id.
    ///
    /// # Errors
    /// The OS offered no randomness.
    pub fn random() -> Result<Self, getrandom::Error> {
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes)?;
        Ok(Self(hex::encode(bytes)))
    }

    /// The id written as `text`, if it is one (surrounding whitespace ignored).
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let t = text.trim();
        (t.len() == 32
            && t.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
        .then(|| Self(t.to_owned()))
    }

    /// The id as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Its first 8 digits: how a notice and a kept case-rename record name the device.
    #[must_use]
    pub fn short(&self) -> &str {
        &self.0[..8]
    }
}

impl std::fmt::Display for DeviceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// The content of a device file, in the vault and in the user's data folder. Only the vault's
/// stamp records the computer: its machine and the names of the computers that stamped it.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Stamp {
    device: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    machine: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    names: Vec<String>,
}

fn stamp_bytes(device: &DeviceId) -> Vec<u8> {
    vault_stamp_bytes(device, None, &[])
}

/// The vault's stamp: the device, and the computer when it is known.
fn vault_stamp_bytes(device: &DeviceId, machine: Option<&str>, names: &[String]) -> Vec<u8> {
    let mut out = serde_json::to_vec(&Stamp {
        device: device.as_str().to_owned(),
        machine: machine.map(str::to_owned),
        names: names.to_vec(),
    })
    .unwrap_or_default();
    out.push(b'\n');
    out
}

fn parse_stamp(bytes: &[u8]) -> Option<DeviceId> {
    read_stamp(bytes).map(|(device, _)| device)
}

/// The device a stamp names, with the rest of it.
fn read_stamp(bytes: &[u8]) -> Option<(DeviceId, Stamp)> {
    let stamp = serde_json::from_slice::<Stamp>(bytes).ok()?;
    Some((DeviceId::parse(&stamp.device)?, stamp))
}

/// Where this user account keeps its device: the local (never roaming) data folder,
/// `%LOCALAPPDATA%\allmend\device.json` on Windows, `~/Library/Application
/// Support/allmend/device.json` on macOS, `$XDG_DATA_HOME/allmend/device.json` (else
/// `~/.local/share/allmend/device.json`) elsewhere. `var` reads the environment; `None` when it
/// names no such folder. Not the config folder: people sync dotfiles between computers, which
/// would give two computers one device.
#[must_use]
pub fn user_device_file(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let set = |name: &str| var(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = if cfg!(windows) {
        set("LOCALAPPDATA")?
    } else if cfg!(target_vendor = "apple") {
        set("HOME")?.join("Library").join("Application Support")
    } else {
        set("XDG_DATA_HOME").or_else(|| set("HOME").map(|h| h.join(".local").join("share")))?
    };
    Some(base.join("allmend").join(USER_DEVICE_FILE))
}

/// The device in the file at `path`; `None` when there is no file or it holds no device.
///
/// # Errors
/// The file exists but cannot be read.
pub fn read_user_device(path: &Path) -> io::Result<Option<DeviceId>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(parse_stamp(&bytes)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// The device in the file at `path`, made (a new random id) when there is none: the desktop
/// app's start. Two starts at once agree: the new id is written whole to a file of its own and
/// then linked in under `path` only if no file is there, so `path` never holds half an id, and
/// the start that loses reads the winner's. A file there that holds no device (damaged) is
/// replaced. Where the folder takes no hard links, the file is created only if absent and
/// written then.
///
/// # Errors
/// The file or its folder cannot be read or made; no randomness.
pub fn ensure_user_device(path: &Path) -> io::Result<DeviceId> {
    if let Some(device) = read_user_device(path)? {
        return Ok(device);
    }
    let device = DeviceId::random().map_err(io::Error::other)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Named by the new id, so two starts never share it.
    let tmp = path.with_extension(format!("json.{device}.tmp"));
    {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(&stamp_bytes(&device))?;
        file.sync_all()?;
    }
    let linked = std::fs::hard_link(&tmp, path);
    let outcome = match linked {
        Ok(()) => Ok(device),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            let Some(winner) = read_user_device(path)? else {
                // Damaged: replaced by the id written whole.
                std::fs::rename(&tmp, path)?;
                return Ok(device);
            };
            Ok(winner)
        }
        Err(_) => create_user_device(path, &device),
    };
    remove_if_there(&tmp)?;
    outcome
}

/// Writes `device` to `path` if no file is there, else reads the device there: for a folder that
/// takes no hard links ([`ensure_user_device`]).
fn create_user_device(path: &Path, device: &DeviceId) -> io::Result<DeviceId> {
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(mut file) => {
            file.write_all(&stamp_bytes(device))?;
            file.sync_all()?;
            Ok(device.clone())
        }
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            read_user_device(path)?.ok_or_else(|| io::Error::other("device file is empty"))
        }
        Err(e) => Err(e),
    }
}

/// Removes the file at `path`; one already gone is fine.
fn remove_if_there(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The device of this user account as the CLI sees it: read, never made (module docs).
#[must_use]
pub fn user_device() -> Option<DeviceId> {
    let path = user_device_file(|name| std::env::var_os(name))?;
    read_user_device(&path).ok().flatten()
}

/// Per-computer state from another device that an open found (R-3.3.116).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Foreign {
    /// The device the stamp named (its short form).
    pub from_device: String,
}

/// Where a case-rename record of the device `short` is kept when another device finds it:
/// `case-rename.from-<short>.json`, then `….from-<short>-2.json`, … beside ones kept before.
fn kept_case_rename(short: &str, n: usize) -> VaultPath {
    let suffix = if n == 1 {
        format!(".from-{short}.json")
    } else {
        format!(".from-{short}-{n}.json")
    };
    let path = CASE_RENAME_RECORD.replace(".json", &suffix);
    VaultPath::new(&path).unwrap_or_else(|_| unreachable!())
}

/// Checks the vault's device stamp against `fs`'s device (R-3.3.115, R-3.3.116). A missing or
/// unreadable stamp is written with this device; nothing else changes then. A stamp of another
/// device written on this computer (the same machine: another user account of it) is this
/// computer's state and left as it is (review question 24, product owner 2026-12-03). A stamp of another
/// device from elsewhere is rewritten with this one, and a case-rename record there is renamed
/// to `case-rename.from-<device>.json` (kept beside any kept before, never acted on here). The
/// stamp written records this computer's machine and adds its name to the computer names the
/// stamp had (R-3.1.86). Storage without a device does nothing. Every write runs under the
/// write lock, which records of another device do not hold up (R-3.3.115); a stamp that needs
/// none (this device's, recording this computer already, or another account's of this computer)
/// is only read, without the lock, so an open of an up-to-date vault waits on no writer and
/// writes nothing, read-only storage included.
///
/// # Errors
/// Storage errors: the stamp stays as it was, so the next open tries again.
pub(crate) fn settle(fs: &dyn Fs) -> Result<Option<Foreign>, FsError> {
    let Some(mine) = fs.device().and_then(DeviceId::parse) else {
        return Ok(None);
    };
    let here = fs.computer().cloned().unwrap_or_default();
    let stamp = VaultPath::new(DEVICE_STAMP).unwrap_or_else(|_| unreachable!());
    let record = VaultPath::new(CASE_RENAME_RECORD).unwrap_or_else(|_| unreachable!());
    let read = || -> Result<Option<(DeviceId, Stamp)>, FsError> {
        Ok(fs.read(&stamp)?.as_deref().and_then(read_stamp))
    };
    if plan(read()?, &mine, &here).is_none() {
        return Ok(None);
    }
    let mut result = None;
    fs.with_lock(&mut || {
        // Read again under the lock: another process may have settled it meanwhile.
        let Some(Plan {
            machine,
            names,
            foreign,
        }) = plan(read()?, &mine, &here)
        else {
            return Ok(());
        };
        if let Some(theirs) = foreign {
            if fs.exists(&record)? {
                // Beside any kept before, never over one.
                let mut n = 1;
                let kept = loop {
                    let kept = kept_case_rename(theirs.short(), n);
                    if !fs.exists(&kept)? {
                        break kept;
                    }
                    n += 1;
                };
                fs.rename(&record, &kept)?;
            }
            result = Some(Foreign {
                from_device: theirs.short().to_owned(),
            });
        }
        fs.write_atomic(
            &stamp,
            &vault_stamp_bytes(&mine, machine.as_deref(), &names),
        )
    })?;
    Ok(result)
}

/// What [`settle`] writes: the stamp's machine and names, and the other device whose state it
/// found, if any.
struct Plan {
    machine: Option<String>,
    names: Vec<String>,
    foreign: Option<DeviceId>,
}

/// What [`settle`] writes for the stamp `found`; `None` when it writes nothing.
fn plan(found: Option<(DeviceId, Stamp)>, mine: &DeviceId, here: &Computer) -> Option<Plan> {
    let machine = here.machine().map(str::to_owned);
    match found {
        Some((theirs, st)) if &theirs == mine => {
            // Ours: written again only to record this computer where it lacks it.
            let machine = machine.or(st.machine.clone());
            let names = computer::with_name(&st.names, here.name());
            (machine != st.machine || names != st.names).then_some(Plan {
                machine,
                names,
                foreign: None,
            })
        }
        // Another user account of this computer: its state is this computer's.
        Some((_, st)) if machine.is_some() && st.machine == machine => None,
        Some((theirs, st)) => Some(Plan {
            names: computer::with_name(&st.names, here.name()),
            machine,
            foreign: Some(theirs),
        }),
        None => Some(Plan {
            machine,
            names: computer::with_name(&[], here.name()),
            foreign: None,
        }),
    }
}

/// The names of the computers known to share this vault (R-3.1.86): this computer's, and those
/// the vault's stamp recorded, where a sync tool that carries `.allmend/local` (`OneDrive` does)
/// brings the other computers' names. An unreadable stamp knows none.
pub(crate) fn known_names(fs: &dyn Fs) -> Vec<String> {
    read_known_names(fs)
        .unwrap_or_else(|| computer::with_name(&[], fs.computer().and_then(Computer::name)))
}

/// [`known_names`], or `None` when the stamp exists but could not be read or parsed: a read
/// can fail for a moment (a sharing violation while `OneDrive` replaces the file, a placeholder
/// read while offline), and the names known until then still hold. No stamp records none.
pub(crate) fn read_known_names(fs: &dyn Fs) -> Option<Vec<String>> {
    let stamp = VaultPath::new(DEVICE_STAMP).unwrap_or_else(|_| unreachable!());
    let recorded = match fs.read(&stamp).ok()? {
        None => Vec::new(),
        Some(bytes) => read_stamp(&bytes)?.1.names,
    };
    Some(computer::with_name(
        &recorded,
        fs.computer().and_then(Computer::name),
    ))
}

#[cfg(test)]
mod tests;
