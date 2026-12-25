// SPDX-License-Identifier: AGPL-3.0-or-later
//! A round past the account's storage quota (R-3.8.21, R-3.6.169; task app-sync/42), end to end
//! against a real `allmend-server` with a small `storage_per_account` on a real S3 store (E5):
//! the round stops with the quota, not read-only or access lost, the vault keeps its role and its
//! waiting changes, and the next round after space is freed goes on.

use std::sync::Arc;

use serde_json::json;
use test_support::{Method, Seaweed, Server, api};

use super::*;
use crate::vault::{Fs, NativeFs, VaultConfig, VaultEnv};

/// The account's storage, in bytes: room for a new vault's own files, not for `BIG` besides
/// `OTHER` in another of the account's vaults.
const LIMIT: u64 = 100_000;
const OTHER: usize = 50_000;
const BIG: usize = 60_000;

/// A vault initialised in a temporary folder, syncing with `vault_id` on `server` as `token`.
fn device(server: &Server, vault_id: &str, token: &str) -> (tempfile::TempDir, Vault, SyncClient) {
    let dir = tempfile::tempdir().unwrap();
    let fs: Arc<dyn Fs> = Arc::new(NativeFs::new(dir.path()));
    let vault = Vault::init(
        fs,
        VaultConfig::new("Shared", "Europe/London"),
        &Actor::System,
        VaultEnv::system().unwrap(),
    )
    .unwrap();
    let transport = HttpTransport::new(&server.url, &vault_id.parse().unwrap(), token).unwrap();
    let client = SyncClient::new(
        vault.clone(),
        Arc::new(transport),
        SyncOptions::new("laptop".parse().unwrap(), "laptop (quota)"),
    );
    (dir, vault, client)
}

#[test]
fn r_3_8_21_a_round_past_the_storage_quota_is_the_quota_and_goes_on_once_space_is_freed() {
    // Regression (task app-sync/42): every 403 on a blob upload was read-only, so the app said
    // the vault was read-only when the account was at its storage quota.
    let store = Seaweed::start(false);
    let prefix = format!("quota-{}", std::process::id());
    let storage = store.server_storage(&prefix);
    let server = Server::start_with(&|dir: &std::path::Path| {
        format!(
            "{storage}[storage.accounts]\nkind = \"sqlite\"\npath = \"{}\"\n\
             [hosted]\nstorage_per_account = {LIMIT}\n",
            dir.join("accounts.db").display()
        )
    });
    let url = &server.url;
    let (token, vault_id) =
        test_support::owner_with_vault(url, "owner@example.com", "correct horse battery", "Shared");
    let other = api(
        Method::POST,
        &format!("{url}/vaults"),
        Some(&token),
        &json!({ "name": "Other" }),
    )["vault"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    // Another vault of the account takes part of its storage.
    let other_blob = vec![b'o'; OTHER];
    HttpTransport::new(url, &other.parse().unwrap(), &token)
        .unwrap()
        .put_blob(&wire::BlobHash::of(&other_blob), &other_blob)
        .unwrap();

    let (_dir, vault, client) = device(&server, &vault_id, &token);
    client.sync().unwrap();
    assert_eq!(client.state().unwrap().role, Some(MemberRole::Owner));
    let big = VaultPath::new("big.md").unwrap();
    vault
        .write(
            &big,
            None,
            &crate::vault::NewContent::Text("b".repeat(BIG)),
            &Actor::Cli,
        )
        .unwrap();

    // Past the quota: the account's limit, not read-only, not access lost.
    assert_eq!(client.sync(), Err(SyncError::Quota));
    assert_eq!(
        client.status(),
        SyncStatus::Error {
            message: SyncError::Quota.to_string()
        }
    );
    assert!(SyncError::Quota.to_string().contains("`quota_exceeded`"));
    assert!(!SyncError::Quota.is_retried());
    // The vault keeps its role and its waiting change; nothing of it reached the server.
    assert_eq!(client.state().unwrap().role, Some(MemberRole::Owner));
    assert_eq!(client.waiting().unwrap(), 1);
    let reader = HttpTransport::new(url, &vault_id.parse().unwrap(), &token).unwrap();
    let wire_big = wire::VaultPath::from_portable(&big);
    let on_server = || reader.manifest(None).unwrap().1.get(&wire_big).is_some();
    assert!(!on_server());

    // Space freed (the other vault deleted, R-3.8.21): the next round goes on and pushes it.
    api(
        Method::DELETE,
        &format!("{url}/vaults/{other}"),
        Some(&token),
        &json!({}),
    );
    let report = client.sync().unwrap();
    assert_eq!(report.pushed.len(), 1, "{report:?}");
    assert!(matches!(client.status(), SyncStatus::Synced { .. }));
    assert_eq!(client.waiting().unwrap(), 0);
    assert!(on_server());
    server.assert_no_error_lines();
}
