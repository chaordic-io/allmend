// SPDX-License-Identifier: AGPL-3.0-or-later
//! The OS keychain the CLI and the desktop app keep a sign-in in (R-3.3.61): one entry per server,
//! service [`KEYCHAIN_SERVICE`] and account the server URL, so the app and the CLI on one computer
//! are one device. Through keyring-core with the store of each OS: the user's login keychain on
//! macOS, the credential manager on Windows, the Secret Service (over zbus) elsewhere on Unix.
//!
//! Each store finds the entries keyring 3 made before 0.2.0 by their defaults, so a sign-in kept
//! by an earlier version is still read: the Secret Service by the `service` and `username`
//! attributes (keyring 3 added `target` and `application`, which a search for the two still
//! matches), Windows by the target name `{user}.{service}`, macOS by the generic password's
//! service and account (decision
//! 2026-12-28-the-keychain-moves-from-keyring-3-to-keyring-core-and-its-os; `tests/os_keychain.rs`).
//!
//! The store is made on first use. Where none can be made (no Secret Service on a headless box,
//! another OS) every call answers as a missing keychain does, and [`AccountStore`] falls back to
//! the credentials file.
//!
//! [`AccountStore`]: super::AccountStore

use std::sync::{Arc, OnceLock};

use keyring_core::{CredentialStore, Entry, Error};

use super::{KEYCHAIN_SERVICE, Keychain};

/// The OS keychain (module docs).
#[derive(Default)]
pub struct OsKeychain {
    store: OnceLock<Option<Arc<CredentialStore>>>,
}

impl OsKeychain {
    /// This computer's keychain, reached on first use.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn entry(&self, server: &str) -> Option<Entry> {
        let store = self.store.get_or_init(system_store).as_ref()?;
        Entry::new_in_store(store, KEYCHAIN_SERVICE, server).ok()
    }
}

impl Keychain for OsKeychain {
    fn get(&self, server: &str) -> Option<String> {
        self.entry(server)?.get_password().ok()
    }

    fn set(&self, server: &str, secret: &str) -> bool {
        self.entry(server)
            .is_some_and(|e| e.set_password(secret).is_ok())
    }

    fn delete(&self, server: &str) -> bool {
        self.entry(server)
            .is_some_and(|e| matches!(e.delete_credential(), Ok(()) | Err(Error::NoEntry)))
    }
}

#[cfg(target_os = "macos")]
fn system_store() -> Option<Arc<CredentialStore>> {
    let store: Arc<CredentialStore> = apple_native_keyring_store::keychain::Store::new().ok()?;
    Some(store)
}

#[cfg(windows)]
fn system_store() -> Option<Arc<CredentialStore>> {
    let store: Arc<CredentialStore> = windows_native_keyring_store::Store::new().ok()?;
    Some(store)
}

#[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
fn system_store() -> Option<Arc<CredentialStore>> {
    let store: Arc<CredentialStore> = zbus_secret_service_keyring_store::Store::new().ok()?;
    Some(store)
}

/// No keychain store for this OS yet (iOS, Android: the mobile apps, phase 3).
#[cfg(not(any(
    target_os = "macos",
    windows,
    all(unix, not(any(target_vendor = "apple", target_os = "android")))
)))]
fn system_store() -> Option<Arc<CredentialStore>> {
    None
}
