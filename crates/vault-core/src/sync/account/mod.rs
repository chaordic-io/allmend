// SPDX-License-Identifier: AGPL-3.0-or-later
//! Accounts on sync servers, one set per computer, shared by the CLI and the desktop app
//! (R-3.3.61, R-3.4.32; docs/proposals/app-sync.md §3.1, decision
//! 2026-12-19-app-sync-sign-in-shared-with-the-cli-folders-linked-when-no-).
//!
//! - The device token, device id and device name of a server go to the OS keychain (service
//!   [`KEYCHAIN_SERVICE`], account the server URL), through a [`Keychain`] each binary provides
//!   (the `keyring` crate). Without one, they go to the user's credentials file, which only its
//!   owner can read ([`write_owner_only`]). Never into a vault folder, where agents work.
//! - What is not secret goes to `accounts.json` beside it: each server's signed-in email, device
//!   and the self-signed certificate the user accepted for it (R-3.4.33). The app lists its
//!   accounts from it, as the keychain cannot be listed.
//!
//! Both files live in the user's config folder ([`config_dir`]): `$XDG_CONFIG_HOME/allmend`, else
//! `%APPDATA%\allmend` on Windows, else `~/.config/allmend`.

#[cfg(feature = "http")]
mod agent_api;
mod agents;
#[cfg(feature = "http")]
mod api;
#[cfg(feature = "http")]
mod hosting;
#[cfg(feature = "http")]
mod invites;
#[cfg(all(feature = "keychain", not(target_arch = "wasm32")))]
mod os_keychain;
mod owner_only;
#[cfg(feature = "http")]
pub mod tls;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

#[cfg(feature = "http")]
pub use agent_api::{
    AgentToken, AgentTokenError, forget_agent_token, issue_agent_token, issue_cloud_agent_token,
    restore_agent_token, revoke_agent_token,
};
pub use agents::{
    AGENT_TOKEN_REFUSED, AgentRefusal, AgentTokens, ConnectAgent, KeptAgent, agent_token_name_ok,
    is_agent_token_refused,
};
#[cfg(feature = "http")]
pub use api::{
    ACCOUNT_TIMEOUT, AccountApi, ApiFailure, ClientErrorReport, Device, ServerVault, SignInError,
    SignedIn, send_json, sent, sign_in, sign_out, sign_up, sign_up_invited,
};
#[cfg(feature = "http")]
pub use hosting::{
    DISCOVERY_REDIRECTS, FindError, IMPORT_TIMEOUT, ImportedVault, InviteOutcome, InviteRefusal,
    Limits, PasswordRefusal, ServerAccount, ServerInfo, ServerPage, SignupChoice, SignupMode,
    WELL_KNOWN_PATH, discovery_redirect_policy, discovery_url, find_server, is_this_device,
    password_may_go_to, password_refusal,
};
#[cfg(feature = "http")]
pub use invites::{CreatedInvite, VaultInvite, VaultInvites};
#[cfg(all(feature = "keychain", not(target_arch = "wasm32")))]
pub use os_keychain::OsKeychain;
pub use owner_only::write_owner_only;

/// The keychain service name (R-3.3.61).
pub const KEYCHAIN_SERVICE: &str = "allmend";

/// The credentials file's name in the user's config folder.
pub const CREDENTIALS_FILE: &str = "credentials";

/// The accounts file's name in the user's config folder.
pub const ACCOUNTS_FILE: &str = "accounts.json";

/// The lock file beside them: every change to the credentials file or `accounts.json` holds a
/// kernel lock on it (`flock`, `LockFileEx`), so the CLI and the app, and the app's own threads,
/// never lose each other's changes (decision 2026-12-21-account-files-change-under-a-lock-file).
pub const LOCK_FILE: &str = "accounts.lock";

/// What a sign-in keeps for one server: the secret part.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credentials {
    /// The device token (a bearer token).
    pub token: String,
    /// The device id the server gave this sign-in.
    pub device_id: String,
    /// The device's name.
    pub device_name: String,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The token stays out of logs and debug output (R-3.4.28, E7).
        f.debug_struct("Credentials")
            .field("device_id", &self.device_id)
            .field("device_name", &self.device_name)
            .finish_non_exhaustive()
    }
}

/// Why an account could not be kept or read.
#[derive(Debug, thiserror::Error)]
pub enum AccountError {
    /// The text is not a server URL.
    #[error("`{0}` is not a server URL (http:// or https://)")]
    NotAServer(String),
    /// Neither a keychain nor a config folder.
    #[error("no place to keep the token: no keychain and no home folder")]
    NoPlace,
    /// The credentials file could not be restricted to its owner (Windows).
    #[error("{0}")]
    Restrict(String),
    /// The accounts file or the credentials file is there but cannot be read; it is left as it
    /// is.
    #[error("{} cannot be read: {reason}", path.display())]
    Unreadable {
        /// The file.
        path: PathBuf,
        /// Why.
        reason: String,
    },
    /// The keychain did not answer (locked, or access refused): the sign-in it may hold for the
    /// server is kept, here and on the server, until it answers.
    #[error(
        "the OS keychain did not answer, so the sign-in to {0} is kept; unlock the keychain and try again"
    )]
    KeychainUnavailable(String),
    /// Reading or writing a file failed.
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// The server URL in canonical form (R-3.3.61): `http(s)://…`, trimmed, without a trailing `/`.
///
/// # Errors
/// [`AccountError::NotAServer`] for anything else.
pub fn server_url(s: &str) -> Result<String, AccountError> {
    let s = s.trim().trim_end_matches('/');
    if (s.starts_with("https://") || s.starts_with("http://")) && s.len() > "http://".len() {
        Ok(s.to_owned())
    } else {
        Err(AccountError::NotAServer(s.to_owned()))
    }
}

/// The user's config folder for Allmend (R-3.3.61), from the environment variables `var` gives:
/// `$XDG_CONFIG_HOME/allmend`, else (on `windows`) `%APPDATA%\allmend`, else
/// `$HOME/.config/allmend`; `None` without any of them. An empty variable counts as unset.
pub fn config_dir_in(
    var: impl Fn(&str) -> Option<std::ffi::OsString>,
    windows: bool,
) -> Option<PathBuf> {
    let set = |name: &str| var(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = set("XDG_CONFIG_HOME")
        .or_else(|| if windows { set("APPDATA") } else { None })
        .or_else(|| set("HOME").map(|h| h.join(".config")))?;
    Some(base.join("allmend"))
}

/// [`config_dir_in`] from this process's environment.
#[must_use]
pub fn config_dir() -> Option<PathBuf> {
    config_dir_in(|name| std::env::var_os(name), cfg!(windows))
}

/// The OS keychain (R-3.3.61; [`OsKeychain`] with the `keychain` feature). Every method is
/// best effort: a keychain that is missing or locked answers `None` or `false`, and the store
/// falls back to the credentials file.
pub trait Keychain: Send + Sync {
    /// The secret kept for `server`.
    fn get(&self, server: &str) -> Option<String>;
    /// Keeps `secret` for `server`; whether it was kept.
    fn set(&self, server: &str, secret: &str) -> bool;
    /// Removes what is kept for `server`; whether nothing is kept for it now.
    fn delete(&self, server: &str) -> bool;
}

/// Where a sign-in is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stored {
    /// The OS keychain.
    Keychain,
    /// The user's credentials file (no keychain).
    File(PathBuf),
}

impl std::fmt::Display for Stored {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Keychain => f.write_str("the OS keychain"),
            Self::File(path) => write!(f, "{}", path.display()),
        }
    }
}

/// The signed-in account of one server, as `accounts.json` keeps it (nothing secret).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// The account's email, as the server normalised it.
    pub email: String,
    /// This device's id on the server.
    pub device_id: String,
    /// This device's name.
    pub device_name: String,
}

/// One server in `accounts.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerEntry {
    /// The signed-in account; `None` once signed out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<Account>,
    /// The SHA-256 fingerprint (64 lowercase hex digits) of the self-signed certificate the user
    /// accepted for this server, the only one it is trusted with (R-3.4.33).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certificate: Option<String>,
    /// The agent tokens kept on this computer for local agents' pushes (docs/proposals/app-sync.md
    /// §3.17, §Q22 (b); R-3.4.36), by the agent's name folded (R-3.3.88); their secrets are in
    /// the keychain or the credentials file, never here.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub agents: BTreeMap<String, KeptAgent>,
    /// Fields a newer version wrote, kept as they are.
    #[serde(flatten)]
    pub other: BTreeMap<String, serde_json::Value>,
}

impl ServerEntry {
    /// Whether the entry holds nothing worth keeping.
    fn is_empty(&self) -> bool {
        self.account.is_none()
            && self.certificate.is_none()
            && self.agents.is_empty()
            && self.other.is_empty()
    }
}

/// `accounts.json`: the servers by URL.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountsFile {
    /// Each server by its canonical URL ([`server_url`]).
    #[serde(default)]
    pub servers: BTreeMap<String, ServerEntry>,
    /// Fields a newer version wrote, kept as they are.
    #[serde(flatten)]
    pub other: BTreeMap<String, serde_json::Value>,
}

/// The accounts of this computer: the keychain (when there is one) and the files in the user's
/// config folder.
#[derive(Clone)]
pub struct AccountStore {
    keychain: Option<Arc<dyn Keychain>>,
    dir: Option<PathBuf>,
}

impl std::fmt::Debug for AccountStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountStore")
            .field("keychain", &self.keychain.is_some())
            .field("dir", &self.dir)
            .finish()
    }
}

impl AccountStore {
    /// A store over `keychain` (none: the credentials file only) and the config folder `dir`.
    #[must_use]
    pub fn new(keychain: Option<Arc<dyn Keychain>>, dir: Option<PathBuf>) -> Self {
        Self { keychain, dir }
    }

    /// The credentials file, when there is a config folder.
    #[must_use]
    pub fn credentials_file(&self) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| d.join(CREDENTIALS_FILE))
    }

    /// The accounts file, when there is a config folder.
    #[must_use]
    pub fn accounts_file(&self) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| d.join(ACCOUNTS_FILE))
    }

    /// Runs `change` holding the lock on [`LOCK_FILE`] (made with the config folder when
    /// missing); without a config folder there is nothing to lock.
    fn locked<T>(
        &self,
        change: impl FnOnce() -> Result<T, AccountError>,
    ) -> Result<T, AccountError> {
        let Some(dir) = &self.dir else {
            return change();
        };
        std::fs::create_dir_all(dir)?;
        let lock = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join(LOCK_FILE))?;
        lock.lock()?;
        let out = change();
        drop(lock); // closing the file releases the lock
        out
    }

    /// Keeps `creds` for `server` (R-3.3.61): the keychain, else the credentials file, never a
    /// vault folder. Kept in the keychain, an older copy in the file is removed, so a stale token
    /// is never read back when the keychain is locked; kept in the file, an older copy in the
    /// keychain is removed if the keychain lets it, as it would come first once it answers again.
    ///
    /// # Errors
    /// No place to keep it, a credentials file that cannot be read (left as it is), or the file
    /// cannot be written owner-only.
    pub fn store(&self, server: &str, creds: &Credentials) -> Result<Stored, AccountError> {
        let text = serde_json::to_string(creds).unwrap_or_default();
        if let Some(keychain) = &self.keychain
            && keychain.set(server, &text)
        {
            self.locked(|| self.remove_from_file(server))?;
            return Ok(Stored::Keychain);
        }
        let path = self.credentials_file().ok_or(AccountError::NoPlace)?;
        self.locked(|| {
            let mut all = read_credentials(&path)?;
            all.insert(server.to_owned(), creds.clone());
            write_credentials(&path, &all)
        })?;
        if let Some(keychain) = &self.keychain {
            // Best effort: what a keychain that refuses this keeps is told apart by its device
            // ([`AccountStore::load`]).
            keychain.delete(server);
        }
        Ok(Stored::File(path))
    }

    /// The credentials for `server` and where they are kept: the keychain, then the file. When
    /// both hold some, the ones of the device `accounts.json` lists come first, so a keychain
    /// entry left from an earlier sign-in never wins over the file's newer one.
    #[must_use]
    pub fn load(&self, server: &str) -> Option<(Credentials, Stored)> {
        let listed = || {
            self.server(server)
                .ok()
                .and_then(|entry| entry.account)
                .map(|account| account.device_id)
        };
        self.load_expecting(server, listed)
    }

    /// The credentials kept under `key`, as [`AccountStore::load`] reads them, but where the
    /// keychain and the file both hold some, the ones whose id is `expected()` come first: an
    /// entry the keychain kept from before, when it refused the newer one, never wins over it.
    pub(crate) fn load_expecting(
        &self,
        server: &str,
        expected: impl FnOnce() -> Option<String>,
    ) -> Option<(Credentials, Stored)> {
        let in_keychain = self
            .keychain
            .as_ref()
            .and_then(|k| k.get(server))
            .and_then(|text| serde_json::from_str::<Credentials>(&text).ok());
        let in_file = self.credentials_file().and_then(|path| {
            if !path.exists() {
                return None;
            }
            let mut all = self
                .locked(|| read_credentials(&path))
                .or_else(|e| match e {
                    // A config folder this user cannot write (a read-only mount of a secret, a
                    // read-only home) holds no lock file, and nothing can change the file in it
                    // either: read it without the lock.
                    AccountError::Io(io) if cannot_write(&io) => read_credentials(&path),
                    other => Err(other),
                })
                .inspect_err(|e| {
                    // Not a sign-in: say why, so it never looks like being signed out silently.
                    tracing::warn!(error = %e, "the credentials file cannot be read");
                })
                .ok()?;
            all.remove(server).map(|creds| (creds, Stored::File(path)))
        });
        match (in_keychain, in_file) {
            (Some(kept), Some(file)) => {
                let listed = expected();
                if listed.as_ref() == Some(&file.0.device_id)
                    && listed.as_ref() != Some(&kept.device_id)
                {
                    Some(file)
                } else {
                    Some((kept, Stored::Keychain))
                }
            }
            (Some(kept), None) => Some((kept, Stored::Keychain)),
            (None, file) => file,
        }
    }

    /// Forgets the credentials for `server`, in the keychain and in the file.
    ///
    /// # Errors
    /// The file cannot be read or rewritten; [`AccountError::KeychainUnavailable`] when the
    /// keychain did not answer and the file held none, so the keychain may still hold them.
    pub fn remove(&self, server: &str) -> Result<(), AccountError> {
        let in_file = self.locked(|| self.remove_from_file(server))?;
        if let Some(keychain) = &self.keychain
            && !keychain.delete(server)
            && !in_file
        {
            return Err(AccountError::KeychainUnavailable(server.to_owned()));
        }
        Ok(())
    }

    /// Removes `server` from the credentials file (the caller holds the lock); whether it was
    /// there.
    fn remove_from_file(&self, server: &str) -> Result<bool, AccountError> {
        let Some(path) = self.credentials_file() else {
            return Ok(false);
        };
        let mut all = read_credentials(&path)?;
        if all.remove(server).is_none() {
            return Ok(false);
        }
        write_credentials(&path, &all)?;
        Ok(true)
    }

    /// `accounts.json`; empty when there is none.
    ///
    /// # Errors
    /// The file is there but cannot be read or is not an accounts file.
    pub fn servers(&self) -> Result<AccountsFile, AccountError> {
        let Some(path) = self.accounts_file() else {
            return Ok(AccountsFile::default());
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| AccountError::Unreadable {
                path: path.clone(),
                reason: e.to_string(),
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(AccountsFile::default()),
            Err(e) => Err(AccountError::Unreadable {
                path: path.clone(),
                reason: e.to_string(),
            }),
        }
    }

    /// The entry of `server` in `accounts.json`, empty when it has none.
    ///
    /// # Errors
    /// As [`AccountStore::servers`].
    pub fn server(&self, server: &str) -> Result<ServerEntry, AccountError> {
        Ok(self.servers()?.servers.remove(server).unwrap_or_default())
    }

    /// Changes the entry of `server` in `accounts.json` with `change`, and writes the file
    /// (a new file renamed over the old, so a reader never sees half of it). An entry left with
    /// nothing in it is removed.
    ///
    /// # Errors
    /// No config folder, the file cannot be read ([`AccountStore::servers`]: a file that is not
    /// an accounts file is never overwritten) or written.
    pub fn update_server<T>(
        &self,
        server: &str,
        change: impl FnOnce(&mut ServerEntry) -> T,
    ) -> Result<T, AccountError> {
        let path = self.accounts_file().ok_or(AccountError::NoPlace)?;
        self.locked(|| {
            let mut file = self.servers()?;
            let entry = file.servers.entry(server.to_owned()).or_default();
            let out = change(entry);
            if entry.is_empty() {
                file.servers.remove(server);
            }
            write_atomic(&path, &serde_json::to_vec_pretty(&file).unwrap_or_default())?;
            Ok(out)
        })
    }

    /// Forgets the sign-in to `server` on this computer: its credentials and its account in
    /// `accounts.json`; the accepted certificate stays (R-3.4.32).
    ///
    /// # Errors
    /// As [`AccountStore::remove`] and [`AccountStore::update_server`].
    pub fn forget_sign_in(&self, server: &str) -> Result<(), AccountError> {
        self.remove(server)?;
        if self.accounts_file().is_some() {
            self.update_server(server, |entry| entry.account = None)?;
        }
        Ok(())
    }

    /// Signs this computer out of `server` (R-3.4.32): `tell` is given the token held for it, to
    /// have the server revoke it and the agent tokens kept for it (R-3.4.36), and answers whether
    /// the server was told; then the sign-in and those agent tokens are forgotten here, whether
    /// or not it was. Returns whether the server was told: with no token held, there was nothing
    /// to tell, unless `accounts.json` lists a sign-in whose token is gone or agent tokens no
    /// device token is left to revoke. A keychain that does not answer while `accounts.json`
    /// lists a sign-in keeps it ([`AccountError::KeychainUnavailable`]): it may hold the token,
    /// which would come back. Once the server was told, an agent token that cannot be forgotten
    /// here is left for the next sign-out and the sign-out still says the server was told.
    ///
    /// # Errors
    /// [`AccountError::KeychainUnavailable`]; a file that cannot be read or rewritten.
    pub fn sign_out(
        &self,
        server: &str,
        tell: impl FnOnce(&str) -> bool,
    ) -> Result<bool, AccountError> {
        let told = if let Some((creds, _)) = self.load(server) {
            let told = tell(&creds.token);
            self.forget_sign_in(server)?;
            if told {
                // The server revoked the device token and every agent token, and the sign-in
                // is forgotten here: an agent token's secret or entry that cannot be forgotten
                // now (a keychain that stops answering) is one the server no longer takes, and
                // does not hide that the server was told, which a retry, with no sign-in left to
                // tell it with, could not say (R-3.4.32, R-3.4.36). It goes at the next sign-out.
                if let Err(e) = self.forget_agents(server) {
                    tracing::warn!(error = %e, "a revoked agent token could not be forgotten here");
                }
                return Ok(true);
            }
            told
        } else {
            let entry = self.server(server)?;
            if entry.account.is_some() {
                if let Some(keychain) = &self.keychain
                    && !keychain.delete(server)
                {
                    return Err(AccountError::KeychainUnavailable(server.to_owned()));
                }
                self.forget_sign_in(server)?;
                false
            } else {
                entry.agents.is_empty()
            }
        };
        self.forget_agents(server)?;
        Ok(told)
    }
}

/// Whether `e` says the file or folder cannot be written by this user, as on a read-only mount.
fn cannot_write(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem
    )
}

/// The credentials file's servers; empty when it is missing or empty.
///
/// # Errors
/// [`AccountError::Unreadable`] when it is there but cannot be read or is not a credentials file:
/// it is never overwritten, as the tokens of other servers in it could not be rebuilt.
fn read_credentials(path: &Path) -> Result<BTreeMap<String, Credentials>, AccountError> {
    let unreadable = |reason: String| AccountError::Unreadable {
        path: path.to_path_buf(),
        reason,
    };
    match std::fs::read_to_string(path) {
        Ok(text) if text.trim().is_empty() => Ok(BTreeMap::new()),
        Ok(text) => serde_json::from_str(&text).map_err(|e| unreadable(e.to_string())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(unreadable(e.to_string())),
    }
}

fn write_credentials(path: &Path, all: &BTreeMap<String, Credentials>) -> Result<(), AccountError> {
    let text = serde_json::to_string_pretty(all).unwrap_or_default();
    write_owner_only(path, text.as_bytes())
}

/// Writes `bytes` to a new file beside `path` and renames it over `path`. The new file's name is
/// this process's and this write's own, so two writers never share one.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), AccountError> {
    static WRITES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let write = WRITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.{write}.tmp", std::process::id()));
    let temp = path.with_file_name(name);
    std::fs::write(&temp, bytes)?;
    std::fs::rename(&temp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temp); // Best effort: the rename's error is the one reported.
    })?;
    Ok(())
}

#[cfg(test)]
mod tests;
