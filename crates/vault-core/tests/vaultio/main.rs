// SPDX-License-Identifier: AGPL-3.0-or-later
//! Vault IO against real folders (E5): the storage contract for every `Fs`, concurrent writers
//! (threads, a second process, an outside editor), the watcher and undo (`docs/SPEC.md` 3.3.1).

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

mod concurrency;
mod fs_contract;
mod lock_perf;
mod native;
#[cfg(feature = "watch")]
mod watcher;

use std::sync::Arc;

use vault_core::history::Actor;
use vault_core::paths::VaultPath;
use vault_core::vault::{ContentHash, Fs, NativeFs, Vault, VaultConfig, VaultEnv};

fn p(s: &str) -> VaultPath {
    VaultPath::new(s).unwrap()
}

fn h(s: &str) -> ContentHash {
    ContentHash::of(s.as_bytes())
}

/// A new vault in a fresh temporary folder.
fn native_vault() -> (tempfile::TempDir, Vault) {
    let dir = tempfile::tempdir().unwrap();
    let fs: Arc<dyn Fs> = Arc::new(NativeFs::new(dir.path()));
    let vault = Vault::init(
        fs,
        VaultConfig::new("Test", "UTC"),
        &Actor::System,
        VaultEnv::system().unwrap(),
    )
    .unwrap();
    (dir, vault)
}
