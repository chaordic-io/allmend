// SPDX-License-Identifier: AGPL-3.0-or-later
//! Signing in against a real `allmend-server` (E5; R-3.3.61, R-3.4.32): the shared `sign_in` the
//! CLI and the app both call replaces this computer's sign-in and revokes the earlier token, and
//! a sign-in that cannot be kept leaves no device behind.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::json;
use test_support::{Method, Seaweed, Server, api};
use vault_core::sync::account::{self, AccountApi, AccountStore, Keychain, SignInError};

const EMAIL: &str = "owner@example.org";
const PASSWORD: &str = "correct horse battery";

/// The status of a bearer request to the server.
fn status(url: &str, token: &str) -> u16 {
    reqwest::blocking::Client::new()
        .get(format!("{url}/me"))
        .bearer_auth(token)
        .send()
        .unwrap()
        .status()
        .as_u16()
}

/// A keychain in memory that, once armed, spoils `accounts.json` (as another client writing a
/// broken one would) right after it keeps a token: the token is kept, and listing its account
/// then fails.
#[derive(Default)]
struct SpoilingKeychain {
    secrets: Mutex<BTreeMap<String, String>>,
    spoil: Mutex<Option<PathBuf>>,
}

impl Keychain for SpoilingKeychain {
    fn get(&self, server: &str) -> Option<String> {
        self.secrets.lock().unwrap().get(server).cloned()
    }
    fn set(&self, server: &str, secret: &str) -> bool {
        self.secrets
            .lock()
            .unwrap()
            .insert(server.to_owned(), secret.to_owned());
        if let Some(path) = self.spoil.lock().unwrap().take() {
            std::fs::write(path, "not an accounts file").unwrap();
        }
        true
    }
    fn delete(&self, server: &str) -> bool {
        self.secrets.lock().unwrap().remove(server);
        true
    }
}

/// The names of the account's devices, as a device signed in apart from the tests sees them.
fn devices(url: &str, token: &str) -> Vec<String> {
    let mut names: Vec<String> = api(
        Method::GET,
        &format!("{url}/me/devices"),
        Some(token),
        &json!(null),
    )["devices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["name"].as_str().unwrap().to_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn r_3_4_32_signing_in_again_revokes_the_earlier_token_and_a_failed_one_leaves_no_device() {
    let store = Seaweed::start(false);
    let server = Server::start(&store, &format!("e2e-acct-{}", std::process::id()));
    let url = server.url.clone();
    let api_of = || AccountApi::new(&url, AccountApi::default_client().unwrap());
    api(
        Method::POST,
        &format!("{url}/auth/signup"),
        None,
        &json!({"email": EMAIL, "password": PASSWORD}),
    );
    let watcher = api(
        Method::POST,
        &format!("{url}/auth/login"),
        None,
        &json!({"email": EMAIL, "password": PASSWORD, "device_name": "watcher"}),
    )["token"]
        .as_str()
        .unwrap()
        .to_owned();

    let config = tempfile::tempdir().unwrap();
    let accounts = AccountStore::new(None, Some(config.path().to_path_buf()));
    let first = account::sign_in(&accounts, &api_of(), EMAIL, PASSWORD, "laptop").unwrap();
    let second = account::sign_in(&accounts, &api_of(), EMAIL, PASSWORD, "laptop 2").unwrap();
    assert_eq!(
        status(&url, &first.credentials.token),
        401,
        "the earlier token is revoked"
    );
    assert_eq!(status(&url, &second.credentials.token), 200);
    assert_eq!(devices(&url, &watcher), ["laptop 2", "watcher"]);
    assert_eq!(
        accounts.server(&url).unwrap().account.unwrap().device_id,
        second.credentials.device_id
    );

    // Nowhere to keep it: the token the server issued is revoked, and no device is added.
    let nowhere = AccountStore::new(None, None);
    let refused = account::sign_in(&nowhere, &api_of(), EMAIL, PASSWORD, "lost").unwrap_err();
    assert!(matches!(refused, SignInError::Store(_)), "{refused}");
    assert_eq!(devices(&url, &watcher), ["laptop 2", "watcher"]);

    // Kept in the keychain, over the earlier token, but `accounts.json` cannot list it: the new
    // token is forgotten again, and as this computer now holds neither, both are revoked (A6).
    let keychain = Arc::new(SpoilingKeychain::default());
    let desk_config = tempfile::tempdir().unwrap();
    let desk = AccountStore::new(
        Some(keychain.clone() as Arc<dyn Keychain>),
        Some(desk_config.path().to_path_buf()),
    );
    let earlier = account::sign_in(&desk, &api_of(), EMAIL, PASSWORD, "desk").unwrap();
    assert_eq!(devices(&url, &watcher), ["desk", "laptop 2", "watcher"]);
    *keychain.spoil.lock().unwrap() = desk.accounts_file();
    let refused = account::sign_in(&desk, &api_of(), EMAIL, PASSWORD, "desk 2").unwrap_err();
    assert!(matches!(refused, SignInError::Store(_)), "{refused}");
    assert_eq!(desk.load(&url), None, "the new token is forgotten again");
    assert_eq!(
        status(&url, &earlier.credentials.token),
        401,
        "the earlier token, overwritten in the keychain, is revoked"
    );
    assert_eq!(
        devices(&url, &watcher),
        ["laptop 2", "watcher"],
        "the new token is revoked as well"
    );

    // Signing out tells the server.
    assert!(account::sign_out(&accounts, &api_of()).unwrap());
    assert_eq!(status(&url, &second.credentials.token), 401);
    assert_eq!(accounts.load(&url), None);
    assert_eq!(
        server.error_lines(),
        Vec::<String>::new(),
        "allmend-server logged errors"
    );
    drop(server);
    drop(store);
}
