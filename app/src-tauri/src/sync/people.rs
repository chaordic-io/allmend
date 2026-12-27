// SPDX-License-Identifier: AGPL-3.0-or-later
//! Who is who on a vault's server, as the app shows it (docs/proposals/app-sync.md §3.6, §3.7,
//! §Q7; SPEC R-3.6.23, R-3.6.70):
//!
//! - **The app's person:** signed in, the app's person in a vault on a server is the account's
//!   member handle there (`GET /me`, then `GET /vaults/{id}/members`), so "Take this" assigns it
//!   and "Me" means it.
//! - **Names in Changes:** pulled changes are recorded as their wire actor (R-3.4.27): a person's
//!   `user:<id>` is named by that member's handle, and this account's devices' `device:<id>` by
//!   the device's name (`GET /me/devices`). An agent's `agent:<name>` is its own name already.
//!
//! The answer is kept in the app's config folder, beside the accounts (`people/<vault id>.json`,
//! readable by the user only), never in the vault's `.allmend/local/`, where agents read: it is
//! rebuilt from the server whenever the server answers, and read from there while it does not.

use std::collections::BTreeMap;
use std::path::PathBuf;

use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use vault_core::sync::Remote;
use vault_core::sync::account::{self, AccountApi, AccountStore, Device, write_owner_only};
use vault_core::sync::wire::VaultId;

use tauri::State;

use crate::accounts::{Accounts, AccountsError, Connection};
use crate::core::Vaults;

/// The folder in the app's config folder that keeps the names per server vault.
const PEOPLE_DIR: &str = "people";

/// Who is who in one vault on a server.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPeople {
    /// The account's member handle in the vault: the app's person (§Q7). None for a vault on
    /// this device only, or before the server ever answered.
    pub me: Option<String>,
    /// What the app calls each wire actor it can name: `user:<id>` the member's handle,
    /// `device:<id>` (this account's devices) the device's name.
    pub names: BTreeMap<String, String>,
}

/// The kept answer for one server vault: the server it is from, so a vault linked to another
/// server never reads the names of the first, and the account it was asked as (its email), so
/// another account signed in to that server later never takes the first one's handle as its own.
#[derive(Debug, Serialize, Deserialize)]
struct Kept {
    server: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    account: Option<String>,
    people: SyncPeople,
}

/// The email of the account signed in to `server` (a canonical URL) on this computer, if any.
fn signed_in(store: &AccountStore, server: &str) -> Option<String> {
    store.server(server).ok()?.account.map(|a| a.email)
}

/// `text` of a JSON answer at `key`, if it is a string.
fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// The people of a vault from the server's answers: `me` (`GET /me`), `members`
/// (`GET /vaults/{id}/members`) and this account's `devices`.
#[must_use]
pub fn from_answers(me: &Value, members: &Value, devices: &[Device]) -> SyncPeople {
    let user = me.get("user").and_then(|u| text(u, "id"));
    let mut people = SyncPeople::default();
    for member in members
        .get("members")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let (Some(id), Some(handle)) = (text(member, "user_id"), text(member, "handle")) else {
            continue;
        };
        if user == Some(id) {
            people.me = Some(handle.to_owned());
        }
        people.names.insert(format!("user:{id}"), handle.to_owned());
    }
    for device in devices {
        people
            .names
            .insert(format!("device:{}", device.id), device.name.clone());
    }
    people
}

/// Where the names of the server vault `vault_id` are kept, in the folder of `store`.
fn kept_path(store: &AccountStore, vault_id: &VaultId) -> Option<PathBuf> {
    let dir = store.accounts_file()?.parent()?.to_path_buf();
    Some(dir.join(PEOPLE_DIR).join(format!("{vault_id}.json")))
}

/// The names last kept for `remote`, if any. The app's person among them (`me`) is left out once
/// another account than the one they were asked as is signed in to the server: after a sign-out
/// and another account's sign-in, a claim must never assign the first account's handle. Signed
/// out, the kept handle still answers (nothing is claimed then: a claim needs the server).
#[must_use]
pub fn kept(store: &AccountStore, remote: &Remote) -> Option<SyncPeople> {
    let id: VaultId = remote.vault_id.parse().ok()?;
    let raw = std::fs::read_to_string(kept_path(store, &id)?).ok()?;
    let kept: Kept = serde_json::from_str(&raw).ok()?;
    let server = account::server_url(&remote.server).ok()?;
    if kept.server != server {
        return None;
    }
    let mut people = kept.people;
    let now = signed_in(store, &server);
    if now.is_some() && now != kept.account {
        people.me = None;
    }
    Some(people)
}

/// Keeps `people` for `remote` (best effort: the names are rebuilt from the server).
fn keep(store: &AccountStore, remote: &Remote, people: &SyncPeople) {
    let (Ok(id), Ok(server)) = (
        remote.vault_id.parse::<VaultId>(),
        account::server_url(&remote.server),
    ) else {
        return;
    };
    let Some(path) = kept_path(store, &id) else {
        return;
    };
    let kept = Kept {
        account: signed_in(store, &server),
        server,
        people: people.clone(),
    };
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .map_err(|e| e.to_string())
        .and_then(|()| serde_json::to_vec_pretty(&kept).map_err(|e| e.to_string()))
        .and_then(|bytes| write_owner_only(&path, &bytes).map_err(|e| e.to_string()));
    if let Err(e) = written {
        // The names are a cache: the next answer of the server writes them again.
        tracing::warn!("keeping the names of a server vault failed: {e}");
    }
}

/// Asks the server of `remote` who is who in its vault, and keeps the answer.
///
/// # Errors
/// As `accounts_devices`: `notSignedIn`, `signedOut` (this computer is then signed out),
/// `certificate`, `unavailable`, `refused`.
pub fn fetch(store: &AccountStore, remote: &Remote) -> Result<SyncPeople, AccountsError> {
    let connection = Connection::open(store.clone(), &remote.server)?;
    let server = connection.server().to_owned();
    let vault = remote.vault_id.clone();
    let people = connection.signed(|api: &AccountApi, token| {
        let get = |path: &str| {
            account::send_json(
                api.client(),
                Method::GET,
                &format!("{server}{path}"),
                Some(token),
                None,
            )
        };
        let me = get("/me")?;
        let members = get(&format!("/vaults/{vault}/members"))?;
        let devices = api.devices(token)?;
        Ok(from_answers(&me, &members, &devices))
    })?;
    keep(store, remote, &people);
    Ok(people)
}

/// The people of `remote`'s vault: the server's answer when it gives one, else the names last
/// kept, else none.
#[must_use]
pub fn current(store: &AccountStore, remote: &Remote) -> SyncPeople {
    fetch(store, remote).unwrap_or_else(|_| kept(store, remote).unwrap_or_default())
}

/// The app's person in `remote`'s vault (§Q7): the handle kept for the account signed in now (a
/// member's handle never changes, R-3.1.83), else the server's answer.
///
/// # Errors
/// As [`fetch`], when no handle is kept.
pub fn me(store: &AccountStore, remote: &Remote) -> Result<Option<String>, AccountsError> {
    if let Some(me) = kept(store, remote).and_then(|p| p.me) {
        return Ok(Some(me));
    }
    Ok(fetch(store, remote)?.me)
}

/// The server vault the open vault `vault` syncs with, if any.
///
/// # Errors
/// `notFound` for a vault that is not open; `vaultIo` when its remote can't be read.
pub(crate) fn remote_of(vaults: &Vaults, vault: &str) -> Result<Option<Remote>, AccountsError> {
    let open = vaults
        .get(vault)
        .map_err(|e| AccountsError::new("notFound", e.message))?;
    Remote::load(open.session().vault().fs().as_ref())
        .map_err(|e| AccountsError::new("vaultIo", e.to_string()))
}

/// The server vault the open vault `vault` syncs with, for a command that needs one.
///
/// # Errors
/// As [`remote_of`]; `notConnected` for a vault that does not sync.
pub(crate) fn synced_remote(vaults: &Vaults, vault: &str) -> Result<Remote, AccountsError> {
    remote_of(vaults, vault)?
        .ok_or_else(|| AccountsError::new("notConnected", "this vault does not sync"))
}

/// Who is who in the open vault `vault` (§3.6, §3.7): the account's handle there and the names
/// of the actors in its Changes feed; none for a vault on this device only. The server's answer
/// when it gives one, else the names last kept.
///
/// # Errors
/// `notFound` for a vault that is not open; `vaultIo` when its remote can't be read.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn sync_people(
    vaults: State<'_, Vaults>,
    accounts: State<'_, Accounts>,
    vault: String,
) -> Result<SyncPeople, AccountsError> {
    let Some(remote) = remote_of(&vaults, &vault)? else {
        return Ok(SyncPeople::default());
    };
    let store = accounts.store();
    Ok(crate::accounts::blocking(|| current(&store, &remote)))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // tests: a panic is the failure report

    use serde_json::json;

    use super::*;

    fn device(id: &str, name: &str) -> Device {
        serde_json::from_value(json!({
            "id": id, "name": name, "created_at": "2026-12-22T10:00:00Z",
            "last_used_at": null, "current": false
        }))
        .unwrap()
    }

    /// This computer signed in to the test server as `email`.
    fn sign_in_as(store: &AccountStore, email: &str) {
        store
            .update_server("http://127.0.0.1:9", |e| {
                e.account = Some(account::Account {
                    email: email.to_owned(),
                    device_id: "d1".to_owned(),
                    device_name: "Laptop".to_owned(),
                });
            })
            .unwrap();
    }

    /// A config folder of its own, its accounts' store, and a vault on the test server.
    fn config_folder() -> (tempfile::TempDir, AccountStore, Remote) {
        let config = tempfile::tempdir().unwrap();
        let store = AccountStore::new(None, Some(config.path().to_path_buf()));
        let remote = Remote {
            server: "http://127.0.0.1:9/".to_owned(),
            vault_id: "0123456789abcdef0123456789abcdef".to_owned(),
        };
        (config, store, remote)
    }

    /// Signed in as bo, the people of `remote` kept as the server named them.
    fn kept_as_bo(store: &AccountStore, remote: &Remote) -> SyncPeople {
        sign_in_as(store, "bo@example.org");
        let people = SyncPeople {
            me: Some("bo".to_owned()),
            names: BTreeMap::from([("user:u1".to_owned(), "ana".to_owned())]),
        };
        keep(store, remote, &people);
        people
    }

    #[test]
    fn r_3_6_70_the_apps_person_is_the_accounts_member_handle() {
        let me = json!({"user": {"id": "u2", "email": "bo@example.org"}});
        let members = json!({"members": [
            {"user_id": "u1", "handle": "ana", "role": "owner"},
            {"user_id": "u2", "handle": "bo", "role": "editor"},
            {"handle": "no-id"},
        ]});
        let people = from_answers(&me, &members, &[device("d1", "Laptop")]);
        assert_eq!(people.me.as_deref(), Some("bo"));
        assert_eq!(
            people.names,
            BTreeMap::from([
                ("user:u1".to_owned(), "ana".to_owned()),
                ("user:u2".to_owned(), "bo".to_owned()),
                ("device:d1".to_owned(), "Laptop".to_owned()),
            ])
        );
        // Not a member (yet): no handle, so "Take this" assigns nobody.
        let stranger = json!({"user": {"id": "u9"}});
        assert_eq!(from_answers(&stranger, &members, &[]).me, None);
        assert_eq!(
            from_answers(&json!(null), &json!(null), &[]),
            SyncPeople::default()
        );
    }

    #[test]
    fn r_3_6_23_the_names_are_kept_beside_the_accounts_never_in_the_vault() {
        let (config, store, remote) = config_folder();
        assert_eq!(kept(&store, &remote), None);
        let people = kept_as_bo(&store, &remote);
        let file = config
            .path()
            .join("people")
            .join("0123456789abcdef0123456789abcdef.json");
        assert!(file.is_file());
        assert_eq!(kept(&store, &remote), Some(people.clone()));
        // Out of reach, the kept names answer; the handle too.
        assert_eq!(current(&store, &remote), people);
        assert_eq!(me(&store, &remote).unwrap().as_deref(), Some("bo"));
        // The same vault id on another server reads nothing.
        let other = Remote {
            server: "http://127.0.0.1:8/".to_owned(),
            ..remote
        };
        assert_eq!(kept(&store, &other), None);
    }

    #[test]
    fn r_3_6_70_another_account_never_takes_the_kept_handle_as_its_own() {
        // Signed out as bo and signed in as sam on the same computer and server: the names stay,
        // but bo's handle is no longer the app's person, so a claim asks the server (here out of
        // reach: no claim) instead of assigning bo.
        let (_config, store, remote) = config_folder();
        let people = kept_as_bo(&store, &remote);
        assert_eq!(me(&store, &remote).unwrap().as_deref(), Some("bo"));
        sign_in_as(&store, "sam@example.org");
        let now = kept(&store, &remote).unwrap();
        assert_eq!(now.me, None);
        assert_eq!(now.names, people.names);
        assert!(me(&store, &remote).is_err());
    }
}
