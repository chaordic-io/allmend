// SPDX-License-Identifier: AGPL-3.0-or-later
//! The server side of the CLI: login, remotes, clone, sync, watch and agent tokens
//! (R-3.3.61 to R-3.3.66).
//!
//! The device token from `allmend login` goes to the OS keychain (service `allmend`, account the
//! server URL). Where there is none (a headless Linux box, a container, or `ALLMEND_KEYRING=off`),
//! it goes to the user's credentials file, readable only by the user, with a warning:
//! `$XDG_CONFIG_HOME/allmend/credentials`, else `%APPDATA%\allmend\credentials` on Windows, else
//! `~/.config/allmend/credentials`; the account (email, device) is listed in `accounts.json` beside
//! it, which the desktop app reads (R-3.4.32). The store is `vault_core::sync::account`, shared
//! with the app. A server's certificate is checked as the app checks it (R-3.3.62,
//! `vault_core::sync::account::tls`): the OS trust store, or the self-signed certificate the app
//! accepted for that server, which is then the only one trusted. Never into a vault folder, where agents work (decision
//! 2026-11-29-wayland-gets-allmend-add-gui-and-the-cli-token-leaves-the-va): a
//! `.allmend/local/credentials` an earlier version wrote there is deleted unread on first use, as
//! agents can plant one (decision 2026-12-02-the-cli-s-device-token-never-lives-in-a-vault-folder-an-old-). A
//! vault's remote is `.allmend/local/remote.json`: per device, never synced.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use reqwest::blocking::Client;
use serde::Serialize;
use serde_json::{Value, json};
use vault_core::history::Actor;
use vault_core::paths::VaultPath;
use vault_core::sync::account::tls::{self, CertificateProblem, Seen};
use vault_core::sync::account::{
    self, AccountApi, AccountError, AccountStore, AgentRefusal, AgentTokens, ApiFailure,
    ConnectAgent, Credentials, KEYCHAIN_SERVICE, Keychain, SignInError, Stored,
};
use vault_core::sync::wire::{DeviceId, VaultId};
use vault_core::sync::{
    EVENT_SILENCE, HttpTransport, Remote, RemoteError, RoundFailure, RunnerOptions, SyncClient,
    SyncOptions, SyncReport, SyncRunner, SyncTransport,
};
use vault_core::vault::{
    CONFIG_PATH, Fs, LOCAL_DIR, Vault, VaultConfig, VaultEnv, WatchEvent, WatchOptions, Watcher,
};

use crate::cli::{Command, RemoteCommand, TokenCommand};
use crate::commands::{Failure, fail, find_root};

/// Exit code: the server cannot be reached or refused the request (R-3.3.53).
pub const EXIT_SERVER: u8 = 6;

/// How long a sync request waits for its answer, then for each read of its body: the transport's
/// own default (60 s), as the desktop app's rounds wait.
const ROUND_TIMEOUT: Duration = Duration::from_secs(60);

/// The server URL in canonical form: `http(s)://…` without a trailing `/`.
fn server_url(s: &str) -> Result<String, Failure> {
    account::server_url(s).map_err(|e| account_failure(&e))
}

/// A failure to keep or read an account, as exit 1.
fn account_failure(e: &AccountError) -> Failure {
    fail(1, e.to_string())
}

/// Splits `<server>/<vault-id>` at its last `/`.
fn split_remote(s: &str) -> Result<Remote, Failure> {
    let s = s.trim().trim_end_matches('/');
    let (server, id) = s
        .rsplit_once('/')
        .ok_or_else(|| fail(1, format!("`{s}` is not <server>/<vault-id>")))?;
    id.parse::<VaultId>()
        .map_err(|_| fail(1, format!("`{id}` is not a vault id")))?;
    Ok(Remote {
        server: server_url(server)?,
        vault_id: id.to_owned(),
    })
}

fn keyring_enabled() -> bool {
    std::env::var("ALLMEND_KEYRING").map_or(true, |v| v != "off")
}

/// Where an earlier version kept the token inside a vault (deleted by [`remove_old_vault_login`]).
fn old_vault_credentials_file(root: &Path) -> PathBuf {
    local_file(root, "credentials")
}

/// `name` in the vault's local folder ([`LOCAL_DIR`]), joined part by part so the path is
/// written with the system's separator: on Windows `root.join(".allmend/local")` printed as
/// `…\.allmend/local\credentials` in the messages that name it.
fn local_file(root: &Path, name: &str) -> PathBuf {
    let mut path = root.to_path_buf();
    path.extend(LOCAL_DIR.split('/'));
    path.push(name);
    path
}

/// The OS keychain through `keyring` (R-3.3.61): service [`KEYCHAIN_SERVICE`], account the
/// server URL.
struct OsKeychain;

impl Keychain for OsKeychain {
    fn get(&self, server: &str) -> Option<String> {
        keyring::Entry::new(KEYCHAIN_SERVICE, server)
            .and_then(|entry| entry.get_password())
            .ok()
    }

    fn set(&self, server: &str, secret: &str) -> bool {
        keyring::Entry::new(KEYCHAIN_SERVICE, server)
            .and_then(|entry| entry.set_password(secret))
            .is_ok()
    }

    fn delete(&self, server: &str) -> bool {
        let deleted = keyring::Entry::new(KEYCHAIN_SERVICE, server)
            .and_then(|entry| entry.delete_credential());
        matches!(deleted, Ok(()) | Err(keyring::Error::NoEntry))
    }
}

/// This computer's accounts (R-3.3.61): the keychain unless `ALLMEND_KEYRING=off`, and the
/// user's config folder, shared with the desktop app.
fn accounts() -> AccountStore {
    let keychain = keyring_enabled().then(|| Arc::new(OsKeychain) as Arc<dyn Keychain>);
    AccountStore::new(keychain, account::config_dir())
}

/// Deletes a login an earlier version kept inside the vault at `root` (`.allmend/local/credentials`)
/// without reading it (R-3.3.61, decision
/// 2026-12-02-the-cli-s-device-token-never-lives-in-a-vault-folder-an-old-): agents working in
/// the vault can write that file as well as read it, so a token in it may be one an agent planted
/// for an account it controls, and importing it would send every later sync of the user's vaults
/// there. Says so on stderr in one `note:` line; a file that cannot be deleted is a warning, and
/// the command still runs. Returns what happened; nothing happens when it is not there, or is gone
/// by the time it is deleted (another `allmend` process deleted it).
fn remove_old_vault_login(root: &Path) -> OldVaultLogin {
    let old = old_vault_credentials_file(root);
    // Not followed: a link planted there is removed itself, never its target.
    if std::fs::symlink_metadata(&old).map_or(true, |m| m.is_dir()) {
        return OldVaultLogin::Absent;
    }
    let mut err = std::io::stderr();
    match std::fs::remove_file(&old) {
        Ok(()) => {
            let _ = writeln!(
                err,
                "note: removed an old sync login from the vault folder ({}) for safety: agents \
                 working there can read and replace it; logins are kept outside the vault folder",
                old.display()
            );
            OldVaultLogin::Removed
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => OldVaultLogin::Absent,
        Err(e) => {
            let _ = writeln!(
                err,
                "warning: cannot remove an old sync login from the vault folder ({}): {e}; it is \
                 not used; delete the file",
                old.display()
            );
            OldVaultLogin::NotRemoved
        }
    }
}

/// What [`remove_old_vault_login`] found and did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OldVaultLogin {
    /// None there (or a directory, or gone meanwhile).
    Absent,
    /// One was there and is deleted.
    Removed,
    /// One is there and could not be deleted (it is still not used).
    NotRemoved,
}

/// The credentials for `server` (R-3.3.61): the keychain, then the user's file. With a vault in
/// scope, a login an earlier version kept inside it is deleted first, never used
/// ([`remove_old_vault_login`]); without a stored login the failure then says why.
fn load_credentials(
    store: &AccountStore,
    server: &str,
    vault_root: Option<&Path>,
) -> Result<Credentials, Failure> {
    let old = vault_root.map_or(OldVaultLogin::Absent, remove_old_vault_login);
    store.load(server).map(|(creds, _)| creds).ok_or_else(|| {
        let message = match old {
            OldVaultLogin::Removed => format!(
                "not logged in to {server}: the old sync login in the vault folder was removed \
                 for safety and is not used; run `allmend login {server}` once"
            ),
            OldVaultLogin::NotRemoved => format!(
                "not logged in to {server}: the old sync login in the vault folder is not used \
                 for safety; delete it and run `allmend login {server}` once"
            ),
            OldVaultLogin::Absent => {
                format!("not logged in to {server}; run `allmend login {server}`")
            }
        };
        fail(1, message)
    })
}

/// A client for `server` whose certificate is checked as the desktop app checks it (R-3.3.62,
/// R-3.4.33): by the OS trust store, or, where the app accepted the server's self-signed
/// certificate (its fingerprint in `accounts.json`), against that certificate only, still for its
/// name and dates. Plain `http://` is taken as given, `https://` is never left for it, and
/// redirects are followed as before; each wait takes at most `timeout`. The check's refusal lands
/// in the returned [`Seen`], for [`certificate_failure`].
///
/// # Errors
/// Exit 1 when `accounts.json` cannot be read; exit 6 when the client cannot be built.
fn server_client(
    store: &AccountStore,
    server: &str,
    timeout: Duration,
) -> Result<(Client, Seen), Failure> {
    let pinned = store
        .server(server)
        .map_err(|e| account_failure(&e))?
        .certificate;
    tls::client_with(
        pinned,
        server.starts_with("https://"),
        reqwest::redirect::Policy::default(),
        timeout,
        None,
    )
    .map_err(|e| fail(EXIT_SERVER, e))
}

/// `f`, or, when the certificate check refused the server (`seen`), what is wrong with its
/// certificate, as exit 6 (R-3.3.62): the CLI accepts no certificate itself.
fn certificate_failure(seen: &Seen, f: Failure) -> Failure {
    explain(Arc::clone(seen))().map_or(f, |said| fail(EXIT_SERVER, said))
}

/// What is wrong with a server's certificate, as the CLI says it (R-3.3.62): a self-signed or
/// changed one can only be accepted in the desktop app, after comparing its fingerprint.
fn certificate_message(problem: &CertificateProblem) -> String {
    let said = problem.describe();
    if problem.acceptable().is_some() {
        format!(
            "{said}; the CLI accepts no certificate itself: compare the fingerprint with the \
             server's and accept it when signing in to the server in the desktop app"
        )
    } else {
        said
    }
}

/// A JSON request to `server`; a non-success answer is a failure with the server's message.
fn request(
    store: &AccountStore,
    server: &str,
    method: reqwest::Method,
    path: &str,
    token: Option<&str>,
    body: Option<&Value>,
) -> Result<Value, Failure> {
    let (client, seen) = server_client(store, server, account::ACCOUNT_TIMEOUT)?;
    account::send_json(&client, method, &format!("{server}{path}"), token, body)
        .map_err(|e| certificate_failure(&seen, server_failure(&e)))
}

/// A failed server request as an exit code (R-3.3.53): a refusal (4xx) is 1, a server that
/// cannot be reached or fails is 6.
fn server_failure(e: &ApiFailure) -> Failure {
    let exit = match e {
        ApiFailure::Refused { status, .. } if (400..500).contains(status) => 1,
        _ => EXIT_SERVER,
    };
    fail(exit, e.to_string())
}

/// The vault folder for a command that needs a vault (R-3.3.54): exit code 3 if it is none.
fn vault_root(given: Option<&Path>) -> Result<PathBuf, Failure> {
    let root = find_root(given)?;
    if root.join(CONFIG_PATH).is_file() {
        Ok(root)
    } else {
        Err(fail(
            3,
            format!(
                "{} is not a vault (no `{CONFIG_PATH}`); run `allmend init`",
                root.display()
            ),
        ))
    }
}

/// Runs a server command (R-3.3.61 to R-3.3.66).
///
/// # Errors
/// A [`Failure`] with its message and exit code.
pub fn run(
    command: Command,
    given: Option<&Path>,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    match command {
        Command::Login {
            server,
            email,
            device_name,
        } => {
            let root = find_root(given).ok();
            login(&server, email, device_name, root.as_deref(), json, out)
        }
        Command::Clone { remote: spec, path } => clone(&spec, path, json, out),
        Command::Remote {
            command: RemoteCommand::Add { remote: spec },
        } => remote_add(&vault_root(given)?, &spec, json, out),
        Command::Sync => sync(&vault_root(given)?, json, out),
        Command::Watch { actor } => watch(&vault_root(given)?, actor.as_deref(), out),
        Command::Token {
            command:
                TokenCommand::Create {
                    name,
                    role,
                    vault_ids,
                },
        } => token_create(&vault_root(given)?, &name, &role, vault_ids, json, out),
        _ => Err(fail(2, "not a server command")),
    }
}

/// The machine's host name (R-3.3.61: the default device name), from the operating system.
fn host_name() -> Option<String> {
    vault_core::vault::device::host_name()
}

/// The password for `allmend login` (R-3.3.61): typed at a prompt with echo off when stdin is a
/// terminal (on Linux, macOS and Windows), else the first line of stdin.
fn read_password() -> Result<String, Failure> {
    use std::io::IsTerminal;
    if std::io::stdin().is_terminal() {
        return Ok(rpassword::prompt_password("Password: ")?);
    }
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;
    Ok(line.trim_end_matches(['\n', '\r']).to_owned())
}

/// `allmend login <server, email address or domain>` (R-3.3.61): the server as given, else the
/// one the email address's or domain's `/.well-known/allmend` names (R-3.8.22); `--email` (or
/// `ALLMEND_EMAIL`, else the email address given) and the password from `ALLMEND_PASSWORD`, a
/// prompt that does not echo on a terminal, or the first line of stdin.
pub fn login(
    given: &str,
    email: Option<String>,
    device_name: Option<String>,
    vault_root: Option<&Path>,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    // Text that is no address is refused first, as exit 1 (R-3.3.61), whether or not an email
    // was given.
    crate::find::refuse_no_address(given)?;
    let email = email
        .or_else(|| std::env::var("ALLMEND_EMAIL").ok())
        .or_else(|| crate::find::email_of(given))
        .ok_or_else(|| fail(2, "give --email (or ALLMEND_EMAIL)"))?;
    let found = crate::find::login_server(given)?;
    let server = found.url;
    let store = accounts();
    let (client, seen) = server_client(&store, &server, account::ACCOUNT_TIMEOUT)?;
    let api = AccountApi::new(&server, client);
    // A server that takes no password is refused before the password is asked for (R-3.8.20).
    let name = crate::find::password_server(&api)?;
    // So is a server whose certificate the check refused just now (R-3.3.62): no password is
    // asked for a connection that cannot get through.
    if let Some(said) = explain(Arc::clone(&seen))() {
        return Err(fail(EXIT_SERVER, said));
    }
    if let Some(from) = &found.looked_up_from {
        let named = name.map_or_default(|n| format!(" ({n})"));
        let _ = writeln!(
            std::io::stderr(),
            "note: {from} names the server {server}{named}"
        );
    }
    let password = match std::env::var("ALLMEND_PASSWORD") {
        Ok(p) => p,
        Err(_) => read_password()?,
    };
    let device_name = device_name
        .filter(|n| !n.trim().is_empty())
        .or_else(host_name)
        .unwrap_or_else(|| "allmend".to_owned());
    // A login an earlier version kept inside the vault is deleted unread; this one never goes in.
    if let Some(root) = vault_root {
        remove_old_vault_login(root);
    }
    let signed =
        account::sign_in(&store, &api, &email, &password, &device_name).map_err(|e| match e {
            SignInError::Api(e) => certificate_failure(&seen, server_failure(&e)),
            SignInError::Store(e) => account_failure(&e),
        })?;
    if let Stored::File(path) = &signed.stored {
        let _ = writeln!(
            std::io::stderr(),
            "warning: no OS keychain is available; the token is in {} (readable only by you)",
            path.display()
        );
    }
    let creds = signed.credentials;
    let place = signed.stored.to_string();
    let v = json!({ "server": server, "device_id": creds.device_id, "stored_in": place });
    crate::commands::print(out, json, &v, |v| {
        format!(
            "Logged in to {} as device {} (token in {})\n",
            v["server"].as_str().unwrap_or(""),
            v["device_id"].as_str().unwrap_or(""),
            v["stored_in"].as_str().unwrap_or("")
        )
    })?;
    Ok(0)
}

fn read_remote(root: &Path) -> Result<Remote, Failure> {
    find_remote(root)?.ok_or_else(|| {
        fail(
            1,
            "this vault has no remote; run `allmend remote add <server>/<vault-id>`",
        )
    })
}

/// The vault's remote, `None` when it has none; a remote file that exists but cannot be read
/// is exit 3.
/// The file is `vault_core`'s, the one the desktop app reads and writes (R-3.3.62).
fn find_remote(root: &Path) -> Result<Option<Remote>, Failure> {
    Remote::load(&crate::commands::native_fs(root)).map_err(|e| match e {
        RemoteError::Corrupt(_) => fail(3, e.to_string()),
        RemoteError::Fs(e) => fail(3, format!("`{LOCAL_DIR}/remote.json` cannot be read: {e}")),
    })
}

fn write_remote(root: &Path, remote: &Remote) -> Result<(), Failure> {
    remote.save(&crate::commands::native_fs(root)).map_err(|e| {
        let file = remote_file(root);
        fail(1, format!("`{}` cannot be written: {e}", file.display()))
    })
}

/// The remote's file, as a message names it.
fn remote_file(root: &Path) -> PathBuf {
    local_file(root, "remote.json")
}

/// `allmend remote add <server>/<vault-id>` (R-3.3.62).
pub fn remote_add(root: &Path, spec: &str, json: bool, out: &mut dyn Write) -> Result<u8, Failure> {
    let remote = split_remote(spec)?;
    if let Ok(existing) = read_remote(root) {
        return Err(fail(
            1,
            format!(
                "this vault already syncs with {}/{}",
                existing.server, existing.vault_id
            ),
        ));
    }
    write_remote(root, &remote)?;
    let v = to_value(&remote);
    crate::commands::print(out, json, &v, |v| {
        format!(
            "Remote set to {}/{}\n",
            v["server"].as_str().unwrap_or(""),
            v["vault_id"].as_str().unwrap_or("")
        )
    })?;
    Ok(0)
}

fn to_value<T: Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

/// The sync API of `remote`'s vault as this computer reaches it: with the device's sign-in
/// `creds`, and each local agent's own token where one is kept for the vault, for that agent's
/// pushes (R-3.4.36): `allmend sync`, `allmend watch` and the local `allmend mcp`'s confirmed
/// claims push an agent's work the same way the desktop app does. The server's certificate is
/// checked as the app checks it ([`server_client`]); what the check refused lands in the
/// returned [`Seen`].
fn transport(
    store: &AccountStore,
    remote: &Remote,
    creds: &Credentials,
) -> Result<(Arc<AgentTokens>, Seen), Failure> {
    let id: VaultId = remote
        .vault_id
        .parse()
        .map_err(|_| fail(1, "the remote's vault id is not valid"))?;
    let (requests, seen) = server_client(store, &remote.server, ROUND_TIMEOUT)?;
    // The event stream's refusal is the same server's, told by the requests' check.
    let (stream, _) = server_client(store, &remote.server, EVENT_SILENCE)?;
    let device = Arc::new(HttpTransport::with_clients(
        &remote.server,
        &id,
        &creds.token,
        requests,
        stream,
    ));
    // The agent's requests share the device's clients and round trace (R-3.4.28).
    let shared = Arc::clone(&device);
    let connect: ConnectAgent = Arc::new(move |token: &str| {
        Ok(Arc::new(shared.with_token(token)) as Arc<dyn SyncTransport>)
    });
    let agents = Arc::new(AgentTokens::new(
        device,
        store.clone(),
        &remote.server,
        &remote.vault_id,
        connect,
    ));
    Ok((agents, seen))
}

fn client(
    vault: Vault,
    transport: Arc<dyn SyncTransport>,
    creds: &Credentials,
) -> Result<SyncClient, Failure> {
    let device: DeviceId = creds.device_id.parse().map_err(|_| {
        fail(
            1,
            "the stored device id is not valid; run `allmend login` again",
        )
    })?;
    Ok(SyncClient::new(
        vault,
        transport,
        SyncOptions::new(device, creds.device_name.clone()),
    ))
}

fn env() -> Result<VaultEnv, Failure> {
    VaultEnv::system().map_err(|e| fail(3, e.to_string()))
}

fn report_json(r: &SyncReport) -> Value {
    json!({
        "rev": r.rev.to_string(),
        "updated": r.updated.iter().map(VaultPath::as_str).collect::<Vec<_>>(),
        "merged": r.merged.iter().map(|m| json!({ "path": m.path, "conflicts": m.conflicts })).collect::<Vec<_>>(),
        "pushed": r.pushed.len(),
        "skipped": r.skipped,
        "too_large": r.too_large,
    })
}

fn report_text(v: &Value) -> String {
    report_text_as("Synced", v)
}

/// What a round that failed only because local agents wait did for everyone else
/// ([`SyncClient::held_report`], R-3.4.36): said as [`report_text`] says a round, so its files
/// left out are named all the same (R-3.4.22), before the error names the agents.
fn held_text(v: &Value) -> String {
    report_text_as("Synced all but the waiting agents' changes", v)
}

fn report_text_as(headline: &str, v: &Value) -> String {
    use std::fmt::Write as _;
    let mut out = format!(
        "{headline} at rev {}: {} file(s) updated, {} merged, {} push(es)\n",
        v["rev"].as_str().unwrap_or(""),
        v["updated"].as_array().map_or(0, Vec::len),
        v["merged"].as_array().map_or(0, Vec::len),
        v["pushed"]
    );
    // R-3.3.64, R-3.4.22: every file left out is named, with what makes it sync again.
    let paths = |key: &str| -> Vec<&str> {
        v[key]
            .as_array()
            .map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_str).collect())
    };
    let too_large = paths("too_large");
    for path in &too_large {
        let _ = writeln!(
            out,
            "Not synced: {path} is too large for the server; make it smaller to sync it"
        );
    }
    for path in paths("skipped")
        .into_iter()
        .filter(|p| !too_large.contains(p))
    {
        let _ = writeln!(
            out,
            "Not synced: {path} has a name the server or another device cannot use; rename it to sync it"
        );
    }
    out
}

/// A transport failure as an exit (R-3.3.53): 6 for a server that cannot be reached or failed
/// (offline, an answer that makes no sense, a 5xx), 1 for one that refused the request (a token
/// it no longer accepts, no access, any other 4xx).
fn transport_failure(e: &vault_core::sync::TransportError) -> Failure {
    use vault_core::sync::TransportError as T;
    match e {
        T::Offline(_) | T::Protocol(_) => fail(EXIT_SERVER, e.to_string()),
        T::Server { status, .. } if *status >= 500 => fail(EXIT_SERVER, e.to_string()),
        T::Unauthorized => fail(
            1,
            format!("{e}: sign this device in again with `allmend login <server>`"),
        ),
        T::Forbidden | T::Server { .. } => fail(1, e.to_string()),
    }
}

fn sync_failure(e: &vault_core::sync::SyncError) -> Failure {
    match e {
        vault_core::sync::SyncError::Transport(t) => transport_failure(t),
        vault_core::sync::SyncError::Busy(_) => fail(4, e.to_string()),
        // A server that refuses the request is 1 (R-3.3.53): a write refused for the role, or
        // past the vault owner's storage quota (R-3.8.21), never a vault that cannot be opened.
        vault_core::sync::SyncError::ReadOnly | vault_core::sync::SyncError::Quota => {
            fail(1, e.to_string())
        }
        _ => fail(3, e.to_string()),
    }
}

/// A round refused because the server refused a local agent's own token (R-3.4.36), as exit 1
/// naming the agents whose sign-in needs renewing; `None` for any other failure. Only the
/// agents' changes wait, never pushed with the device's token instead; the round pushed the
/// rest before it failed.
///
/// `refused` are the agents the round refused and why ([`AgentTokens::refusals`]); a round
/// holds back each of them and goes on, so every one is named with its own remedy: a token the
/// server refused is renewed in Settings → Agents; one that could not be read here needs the
/// keychain unlocked, not renewing. Without them, the agents whose token kept for `remote`'s
/// vault is marked refused are named.
fn agent_failure(
    store: &AccountStore,
    remote: &Remote,
    refused: impl IntoIterator<Item = (String, AgentRefusal)>,
    e: &vault_core::sync::SyncError,
) -> Option<Failure> {
    let vault_core::sync::SyncError::Transport(t) = e else {
        return None;
    };
    if !account::is_agent_token_refused(t) {
        return None;
    }
    let (mut server, mut unread) = (Vec::new(), Vec::new());
    for (agent, why) in refused {
        match why {
            AgentRefusal::Server => server.push(format!("agent:{agent}")),
            AgentRefusal::Unreadable => unread.push(format!("agent:{agent}")),
        }
    }
    let unread = (!unread.is_empty()).then(|| {
        format!(
            "the own sign-in of {} cannot be read from the keychain or the credentials file; \
             its changes wait and are not pushed as this device's, and the rest were pushed: \
             unlock the keychain and sync again",
            unread.join(", ")
        )
    });
    if server.is_empty() {
        if let Some(unread) = unread {
            return Some(fail(1, unread));
        }
        server = store
            .agents(&remote.server)
            .unwrap_or_default()
            .into_values()
            .filter(|a| a.refused && a.vault_ids.contains(&remote.vault_id))
            .map(|a| format!("agent:{}", a.name))
            .collect();
    }
    let who = if server.is_empty() {
        "an agent".to_owned()
    } else {
        server.join(", ")
    };
    let refused = format!(
        "the server refused the own sign-in of {who} (revoked, or its role may not write); \
         its changes wait and are not pushed as this device's, and the rest were pushed: \
         renew it by connecting the agent again in the app's Connect, or stop using it in \
         Settings → Agents to have this device vouch for the agent"
    );
    Some(fail(
        1,
        match unread {
            Some(unread) => format!("{refused}. Also, {unread}"),
            None => refused,
        },
    ))
}

/// The line `allmend watch` prints for a round that failed with `e`: the agent's refusal as
/// [`agent_failure`] words it, else what is wrong with the server's certificate when the check
/// in `seen` refused it ([`certificate_failure`]), else the error.
fn watch_failure_line(
    store: &AccountStore,
    remote: Option<&Remote>,
    seen: Option<&Seen>,
    refused: impl IntoIterator<Item = (String, AgentRefusal)>,
    e: &vault_core::sync::SyncError,
) -> String {
    let said = remote
        .and_then(|remote| agent_failure(store, remote, refused, e))
        .or_else(|| {
            let problem = seen?
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take()?;
            Some(fail(EXIT_SERVER, certificate_message(&problem)))
        })
        .map_or_else(|| e.to_string(), |f| f.message);
    format!("sync: {said}")
}

/// A clone whose first sync failed (R-3.3.63): the error, then how to finish the vault that is
/// already set up at `root`.
fn unfinished_clone(mut f: Failure, root: &Path) -> Failure {
    f.message = format!(
        "{}\nthe vault is set up; run `allmend sync` in {} to finish",
        f.message,
        root.display()
    );
    f
}

/// `allmend clone <server>/<vault-id> [path]` (R-3.3.63): the server's `.allmend/config.toml` is
/// written first, exactly as stored there, so the first pull does not merge it; then one sync.
pub fn clone(
    spec: &str,
    path: Option<PathBuf>,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let remote = split_remote(spec)?;
    let root = path.unwrap_or_else(|| PathBuf::from(&remote.vault_id));
    if root.exists() && std::fs::read_dir(&root)?.next().is_some() {
        return Err(fail(1, format!("{} is not empty", root.display())));
    }
    let store = accounts();
    let creds = load_credentials(&store, &remote.server, None)?;
    let (transport, seen) = transport(&store, &remote, &creds)?;
    let (_, manifest) = transport
        .manifest(None)
        .map_err(|e| certificate_failure(&seen, transport_failure(&e)))?;
    let config_path = VaultPath::new(CONFIG_PATH).map_err(|e| fail(1, e.to_string()))?;
    let config = match manifest.get(&vault_core::sync::wire::VaultPath::from_portable(
        &config_path,
    )) {
        Some(hash) => transport
            .get_blob(&hash)
            .map_err(|e| certificate_failure(&seen, transport_failure(&e)))?,
        None => VaultConfig::new(remote.vault_id.clone(), "UTC")
            .to_toml()
            .into_bytes(),
    };
    std::fs::create_dir_all(&root)?;
    let fs: Arc<dyn Fs> = Arc::new(crate::commands::native_fs(&root));
    fs.write_atomic(&config_path, &config)
        .map_err(|e| fail(3, e.to_string()))?;
    write_remote(&root, &remote)?;
    // The vault is set up from here on: a failure leaves it, and says how to finish (R-3.3.63).
    let report = Vault::open(fs, env()?)
        .map_err(|e| fail(3, e.to_string()))
        .and_then(|vault| client(vault, transport, &creds))
        .and_then(|c| {
            c.sync()
                .map_err(|e| certificate_failure(&seen, sync_failure(&e)))
        })
        .map_err(|f| unfinished_clone(f, &root))?;
    let mut v = report_json(&report);
    v["path"] = json!(root.display().to_string());
    crate::commands::print(out, json, &v, |v| {
        format!(
            "Cloned into {}\n{}",
            v["path"].as_str().unwrap_or(""),
            report_text(v)
        )
    })?;
    Ok(0)
}

/// A vault at `root` opened for syncing ([`open_client`]).
struct Opened {
    client: SyncClient,
    vault: Vault,
    remote: Remote,
    /// The transport that pushes local agents' work with their own tokens (for naming one the
    /// server refused).
    agents: Arc<AgentTokens>,
    /// What the server's certificate check refused ([`certificate_failure`]).
    seen: Seen,
}

/// The sync client of the vault at `root`, with what goes with it ([`Opened`]).
fn open_client(store: &AccountStore, root: &Path) -> Result<Opened, Failure> {
    let remote = read_remote(root)?;
    let creds = load_credentials(store, &remote.server, Some(root))?;
    let vault = Vault::open(Arc::new(crate::commands::native_fs(root)), env()?)
        .map_err(|e| fail(3, e.to_string()))?;
    crate::commands::warn_compaction(&vault);
    let (agents, seen) = transport(store, &remote, &creds)?;
    let client = client(vault.clone(), Arc::clone(&agents) as _, &creds)?;
    Ok(Opened {
        client,
        vault,
        remote,
        agents,
        seen,
    })
}

/// How claims in `vault`, the open vault at `root`, are confirmed (R-3.4.30): no remote,
/// locally; a remote, by its server, through a client on `vault`; a remote whose client cannot
/// be made (no login), refused with the reason, so a claim is never made locally where a
/// server must confirm it.
///
/// # Errors
/// A remote file that cannot be read (exit 3).
pub fn claim_confirm(root: &Path, vault: &Vault) -> Result<vault_mcp::Confirm, Failure> {
    claim_confirm_in(&accounts(), root, vault)
}

/// [`claim_confirm`] with the sign-ins and agent tokens `store` keeps (R-3.4.36).
///
/// # Errors
/// As [`claim_confirm`].
pub(crate) fn claim_confirm_in(
    store: &AccountStore,
    root: &Path,
    vault: &Vault,
) -> Result<vault_mcp::Confirm, Failure> {
    let Some(remote) = find_remote(root)? else {
        return Ok(vault_mcp::Confirm::None);
    };
    let client = load_credentials(store, &remote.server, Some(root)).and_then(|creds| {
        let (agents, seen) = transport(store, &remote, &creds)?;
        Ok((client(vault.clone(), agents, &creds)?, seen))
    });
    Ok(match client {
        Ok((client, seen)) => vault_mcp::Confirm::Server(Arc::new(client), Some(explain(seen))),
        Err(e) => vault_mcp::Confirm::Unavailable(e.message),
    })
}

/// What the certificate check refused (`seen`), worded as the CLI's commands say it
/// ([`certificate_message`], R-3.3.62), for a claim the server did not confirm; taken once.
fn explain(seen: Seen) -> vault_mcp::Explain {
    Arc::new(move || {
        let problem = seen.lock().unwrap_or_else(PoisonError::into_inner).take();
        problem.as_ref().map(certificate_message)
    })
}

/// `allmend sync` (R-3.3.64): one round, pull then push.
pub fn sync(root: &Path, json: bool, out: &mut dyn Write) -> Result<u8, Failure> {
    sync_in(&accounts(), root, json, out)
}

/// [`sync`] with the sign-ins and agent tokens `store` keeps (R-3.4.36).
///
/// # Errors
/// As [`sync`].
pub(crate) fn sync_in(
    store: &AccountStore,
    root: &Path,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let Opened {
        client,
        remote,
        agents,
        seen,
        ..
    } = open_client(store, root)?;
    let report = match client.sync() {
        Ok(report) => report,
        Err(e) => {
            // Only agents wait: what the round did for everyone else is printed first (R-3.4.22).
            if let Some(held) = client.held_report() {
                crate::commands::print(out, json, &report_json(&held), held_text)?;
            }
            return Err(agent_failure(store, &remote, agents.refusals(), &e)
                .unwrap_or_else(|| certificate_failure(&seen, sync_failure(&e))));
        }
    };
    crate::commands::print(out, json, &report_json(&report), report_text)?;
    Ok(0)
}

/// Sets `flag` when the process gets Ctrl-C (SIGINT) or SIGTERM.
fn on_interrupt(flag: Arc<AtomicBool>) -> Result<(), Failure> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    std::thread::spawn(move || {
        rt.block_on(async {
            #[cfg(unix)]
            {
                let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {}
                    () = async { if let Some(t) = term.as_mut() { t.recv().await; } else { std::future::pending::<()>().await } } => {}
                }
            }
            #[cfg(not(unix))]
            let _ = tokio::signal::ctrl_c().await;
        });
        flag.store(true, Ordering::SeqCst);
    });
    Ok(())
}

/// `allmend watch [--as actor]` (R-3.3.65): the file watcher, attributing outside edits to the
/// actor, and, when the vault has a remote, the sync loop; until Ctrl-C.
pub fn watch(root: &Path, actor: Option<&str>, out: &mut dyn Write) -> Result<u8, Failure> {
    let actor: Actor = match actor {
        Some(a) => a
            .parse()
            .map_err(|e: vault_core::history::ActorError| fail(1, e.to_string()))?,
        None => Actor::External,
    };
    let stop = Arc::new(AtomicBool::new(false));
    on_interrupt(Arc::clone(&stop))?;
    // Only a vault without a remote is watched without syncing; a damaged remote file is an
    // error, as for `allmend sync`, not a silent end of syncing.
    let remote = find_remote(root)?;
    // The agents' transport and the certificate check, for wording a failed round.
    let mut checks = None;
    let (runner, vault) = match remote {
        Some(_) => {
            let Opened {
                client,
                vault,
                agents,
                seen,
                ..
            } = open_client(&accounts(), root)?;
            checks = Some((agents, seen));
            (
                Some(SyncRunner::start(
                    Arc::new(client),
                    RunnerOptions::default(),
                )),
                vault,
            )
        }
        None => (None, {
            let vault = Vault::open(Arc::new(crate::commands::native_fs(root)), env()?)
                .map_err(|e| fail(3, e.to_string()))?;
            crate::commands::warn_compaction(&vault);
            vault
        }),
    };
    let options = WatchOptions {
        actor,
        ..WatchOptions::default()
    };
    let watcher = Watcher::start(vault, root, options).map_err(|e| fail(3, e.to_string()))?;
    writeln!(
        out,
        "Watching {}{}",
        root.display(),
        if runner.is_some() { " and syncing" } else { "" }
    )?;
    out.flush()?;
    while !stop.load(Ordering::SeqCst) {
        let mut busy = false;
        while let Ok(event) = watcher.events().try_recv() {
            busy = true;
            match event {
                // A file a vault wrote (this one's sync, another Allmend process) is reported
                // without a record; only changes made outside any vault are printed (R-3.3.13).
                WatchEvent::FileChanged {
                    path,
                    change: Some(change),
                    ..
                } => {
                    writeln!(out, "changed {path} ({})", change.actor)?;
                    if let Some(r) = &runner {
                        r.local_changed();
                    }
                }
                // Another sandbox check's event (R-3.3.93) is no change.
                WatchEvent::FileChanged { change: None, .. } | WatchEvent::Probe { .. } => {}
                WatchEvent::Error(message) => {
                    let _ = writeln!(std::io::stderr(), "warning: {message}");
                }
            }
        }
        if let Some(r) = &runner {
            while let Ok(round) = r.rounds().try_recv() {
                busy = true;
                match round {
                    Ok(report) => write!(out, "{}", report_text(&report_json(&report)))?,
                    Err(RoundFailure { error: e, held }) => {
                        // Only agents wait: what the round did for the rest first (R-3.4.22),
                        // handed over with the round's own error.
                        if let Some(report) = held {
                            write!(out, "{}", held_text(&report_json(&report)))?;
                        }
                        let refused = checks.as_ref().map_or_else(Vec::new, |c| c.0.refusals());
                        let seen = checks.as_ref().map(|c| &c.1);
                        let line =
                            watch_failure_line(&accounts(), remote.as_ref(), seen, refused, &e);
                        writeln!(out, "{line}")?;
                    }
                }
            }
        }
        out.flush()?;
        if !busy {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    drop(runner);
    drop(watcher);
    writeln!(out, "Stopped")?;
    Ok(0)
}

/// `allmend token create --name --role [--vault-id …]` (R-3.3.66): an agent token for this vault's
/// remote (or the given vault ids) on its server, printed once.
pub fn token_create(
    root: &Path,
    name: &str,
    role: &str,
    vault_ids: Vec<String>,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    if role != "viewer" && role != "editor" {
        return Err(fail(
            1,
            format!("the role must be viewer or editor, not `{role}`"),
        ));
    }
    let remote = read_remote(root)?;
    let store = accounts();
    let creds = load_credentials(&store, &remote.server, Some(root))?;
    let ids = if vault_ids.is_empty() {
        vec![remote.vault_id.clone()]
    } else {
        vault_ids
    };
    let body = json!({ "name": name, "role": role, "vault_ids": ids });
    let v = request(
        &store,
        &remote.server,
        reqwest::Method::POST,
        "/agent-tokens",
        Some(&creds.token),
        Some(&body),
    )?;
    crate::commands::print(out, json, &v, |v| {
        format!(
            "Created agent token {} ({role}). It is shown only once:\n{}\n",
            name,
            v["token"].as_str().unwrap_or("")
        )
    })?;
    Ok(0)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn r_3_3_64_sync_output_names_every_file_left_out() {
        // R-3.3.64, R-3.4.22 (docs/decisions/2026-11-27-file-folder-clashes-are-left-out-like-case-twins.md,
        // docs/decisions/2026-11-27-a-file-too-large-for-the-server-is-skipped-and-reported.md)
        let report = SyncReport {
            skipped: vec!["Notes.md".to_owned(), "big.pdf".to_owned()],
            too_large: vec!["big.pdf".to_owned()],
            ..SyncReport::default()
        };
        let v = report_json(&report);
        assert_eq!(v["too_large"], json!(["big.pdf"]));
        let text = report_text(&v);
        assert_eq!(
            text.lines().skip(1).collect::<Vec<_>>(),
            [
                "Not synced: big.pdf is too large for the server; make it smaller to sync it",
                "Not synced: Notes.md has a name the server or another device cannot use; rename it to sync it",
            ]
        );
        assert_eq!(
            report_text(&report_json(&SyncReport::default()))
                .lines()
                .count(),
            1
        );
    }

    #[test]
    fn r_3_3_62_remote_specs() {
        // R-3.3.62
        let id = "VAULTID";
        let r = split_remote(&format!("https://sync.example.org/{id}/")).unwrap();
        assert_eq!(
            (r.server.as_str(), r.vault_id.as_str()),
            ("https://sync.example.org", id)
        );
        for bad in [
            "sync.example.org/v1",
            "https://x",
            "ftp://x/v1",
            "https:///v1",
        ] {
            assert!(split_remote(bad).is_err(), "{bad}");
        }
        assert_eq!(server_url("http://h:1/").unwrap(), "http://h:1");
    }

    /// R-3.3.61: the vault's local files are named with the system's separator.
    #[test]
    fn r_3_3_61_the_vault_s_local_files_are_written_with_the_system_s_separator() {
        // Regression (CI, Windows): `root.join(".allmend/local")` gave
        // `C:\…\.allmend/local\credentials` in the note naming the removed login.
        let sep = std::path::MAIN_SEPARATOR;
        let root = Path::new("vault");
        for (path, name) in [
            (old_vault_credentials_file(root), "credentials"),
            (remote_file(root), "remote.json"),
        ] {
            let expected = format!(
                "vault{sep}{}{sep}{name}",
                LOCAL_DIR.replace('/', &sep.to_string())
            );
            assert_eq!(path.as_os_str(), std::ffi::OsStr::new(&expected));
        }
    }

    #[test]
    fn r_3_3_63_a_failed_first_sync_says_how_to_finish() {
        // R-3.3.63: before the fix only the sync error was printed.
        let f = unfinished_clone(fail(4, "the server is busy"), Path::new("shared"));
        assert_eq!(f.exit, 4);
        assert_eq!(
            f.message,
            "the server is busy\nthe vault is set up; run `allmend sync` in shared to finish"
        );
    }

    proptest::proptest! {
        // R-3.3.62: a server URL and a vault id joined by `/` split back into both.
        #[test]
        fn split_remote_round_trips(
            https in proptest::bool::ANY,
            host in "[a-z0-9.-]{1,20}(:[0-9]{1,5})?(/[a-z0-9]{1,8}){0,2}",
            id in "[A-Za-z0-9_-]{1,64}",
            slash in proptest::bool::ANY,
        ) {
            let server = format!("{}://{host}", if https { "https" } else { "http" });
            let spec = format!("{server}/{id}{}", if slash { "/" } else { "" });
            let r = split_remote(&spec).unwrap();
            proptest::prop_assert_eq!(r.server, server);
            proptest::prop_assert_eq!(r.vault_id, id);
        }
    }

    #[test]
    fn transport_failures_map_to_exit_codes() {
        // R-3.3.53: unreachable or failing is 6; a refusal is 1.
        use vault_core::sync::TransportError as T;
        let exit = |e: T| transport_failure(&e).exit;
        assert_eq!(exit(T::Offline("x".into())), EXIT_SERVER);
        assert_eq!(exit(T::Protocol("x".into())), EXIT_SERVER);
        assert_eq!(
            exit(T::Server {
                status: 503,
                code: "store_unavailable".into()
            }),
            EXIT_SERVER
        );
        assert_eq!(exit(T::Unauthorized), 1);
        assert_eq!(exit(T::Forbidden), 1);
        assert_eq!(
            exit(T::Server {
                status: 422,
                code: "invalid_path".into()
            }),
            1
        );
        assert!(
            transport_failure(&T::Unauthorized)
                .message
                .contains("allmend login")
        );
    }

    #[test]
    fn a_server_refusal_in_a_round_exits_1_not_3() {
        // R-3.3.53 (regression: a round past the storage quota, R-3.8.21, exited 3, "a vault that
        // cannot be opened"): a write the server refused is 1; a vault that can't be read stays 3.
        use vault_core::sync::SyncError as S;
        assert_eq!(sync_failure(&S::Quota).exit, 1);
        assert_eq!(sync_failure(&S::ReadOnly).exit, 1);
        assert_eq!(
            sync_failure(&S::Transport(vault_core::sync::TransportError::Forbidden)).exit,
            1
        );
    }

    /// The refusal of an agent's push for its own token, as `AgentTokens` answers it.
    fn agent_refused() -> vault_core::sync::SyncError {
        vault_core::sync::SyncError::Transport(vault_core::sync::TransportError::Server {
            status: 401,
            code: account::AGENT_TOKEN_REFUSED.to_owned(),
        })
    }

    /// A store with `agents` kept on `remote`'s server: (name, vault, refused).
    fn agents_kept(
        remote: &Remote,
        agents: &[(&str, &str, bool)],
    ) -> (tempfile::TempDir, AccountStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = AccountStore::new(None, Some(dir.path().join("allmend")));
        for (name, vault, refused) in agents {
            let kept = account::KeptAgent {
                name: (*name).to_owned(),
                token_id: format!("tok-{name}"),
                role: "editor".to_owned(),
                vault_ids: vec![(*vault).to_owned()],
                refused: *refused,
                other: std::collections::BTreeMap::new(),
            };
            store
                .keep_agent(&remote.server, &kept, "vlt_agt_x")
                .unwrap();
        }
        (dir, store)
    }

    fn remote() -> Remote {
        Remote {
            server: "https://sync.example.org".to_owned(),
            vault_id: "v1".to_owned(),
        }
    }

    /// R-3.4.36: `allmend sync` names the agent whose own token the server refused, and only
    /// that one; a token that could not be read here is said to be unreadable, not refused.
    #[test]
    fn r_3_4_36_a_refused_agent_is_named_with_why() {
        let remote = remote();
        let (_dir, store) = agents_kept(
            &remote,
            &[
                ("claude", "v1", true),
                ("codex", "v1", true),
                ("other", "v2", true),
            ],
        );
        let e = agent_refused();
        // Another failure is not an agent's.
        let other =
            vault_core::sync::SyncError::Transport(vault_core::sync::TransportError::Server {
                status: 401,
                code: "unauthorized".to_owned(),
            });
        assert!(agent_failure(&store, &remote, None, &other).is_none());
        assert!(
            agent_failure(
                &store,
                &remote,
                None,
                &vault_core::sync::SyncError::ReadOnly
            )
            .is_none()
        );

        // The agent the round refused, alone.
        let named = agent_failure(
            &store,
            &remote,
            Some(("claude".to_owned(), AgentRefusal::Server)),
            &e,
        )
        .unwrap();
        assert_eq!(named.exit, 1);
        assert!(
            named
                .message
                .contains("server refused the own sign-in of agent:claude (")
        );
        assert!(named.message.contains("Settings → Agents"));
        // Renewed in Connect; the rest of the round went (task app-sync/24).
        assert!(
            named.message.contains("in the app's Connect"),
            "{}",
            named.message
        );
        assert!(
            named.message.contains("the rest were pushed"),
            "{}",
            named.message
        );
        assert!(!named.message.contains("codex"), "{}", named.message);

        // A token that could not be read: unlock the keychain, nothing about the server.
        let unread = agent_failure(
            &store,
            &remote,
            Some(("codex".to_owned(), AgentRefusal::Unreadable)),
            &e,
        )
        .unwrap();
        assert_eq!(unread.exit, 1);
        assert!(unread.message.contains("agent:codex"), "{}", unread.message);
        assert!(unread.message.contains("unlock the keychain"));
        assert!(
            !unread.message.contains("server refused"),
            "{}",
            unread.message
        );

        // Without the round's own word: every agent marked refused for this vault, never one
        // of another vault.
        let marked = agent_failure(&store, &remote, None, &e).unwrap();
        assert!(
            marked.message.contains("agent:claude, agent:codex ("),
            "{}",
            marked.message
        );
        assert!(
            !marked.message.contains("agent:other"),
            "{}",
            marked.message
        );
    }

    /// R-3.4.36 (review vault-cli#1): a round that held back several agents names every one,
    /// each with its own remedy, never only the last.
    #[test]
    fn r_3_4_36_every_held_agent_is_named_with_its_remedy() {
        let remote = remote();
        let (_dir, store) = agents_kept(&remote, &[("other", "v1", true)]);
        let both = vec![
            ("claude".to_owned(), AgentRefusal::Server),
            ("codex".to_owned(), AgentRefusal::Unreadable),
            ("gemini".to_owned(), AgentRefusal::Server),
        ];
        let f = agent_failure(&store, &remote, both, &agent_refused()).unwrap();
        assert_eq!(f.exit, 1);
        assert!(
            f.message
                .contains("server refused the own sign-in of agent:claude, agent:gemini ("),
            "{}",
            f.message
        );
        assert!(
            f.message
                .contains("Also, the own sign-in of agent:codex cannot be read from the keychain"),
            "{}",
            f.message
        );
        assert!(f.message.contains("unlock the keychain"), "{}", f.message);
        // Named by the round: nothing marked but not refused in it.
        assert!(!f.message.contains("agent:other"), "{}", f.message);
        let unread = vec![
            ("codex".to_owned(), AgentRefusal::Unreadable),
            ("pi".to_owned(), AgentRefusal::Unreadable),
        ];
        let f = agent_failure(&store, &remote, unread, &agent_refused()).unwrap();
        assert!(
            f.message
                .starts_with("the own sign-in of agent:codex, agent:pi cannot be read"),
            "{}",
            f.message
        );
        assert!(!f.message.contains("server refused"), "{}", f.message);
    }

    /// R-3.4.36, R-3.4.22: a round only agents held back is said as a round, its files left
    /// out named, under a headline that does not claim the whole vault synced.
    #[test]
    fn r_3_4_36_a_held_round_names_its_files_left_out() {
        let report = SyncReport {
            too_large: vec!["big.pdf".to_owned()],
            skipped: vec!["big.pdf".to_owned()],
            ..SyncReport::default()
        };
        let text = held_text(&report_json(&report));
        assert!(
            text.starts_with("Synced all but the waiting agents' changes at rev "),
            "{text}"
        );
        assert!(
            text.contains("Not synced: big.pdf is too large for the server"),
            "{text}"
        );
    }

    /// R-3.4.36: with no agent marked refused for the vault, the refusal names "an agent".
    #[test]
    fn r_3_4_36_an_unknown_refused_agent_is_an_agent() {
        let remote = remote();
        let (_dir, store) = agents_kept(&remote, &[("claude", "v1", false), ("other", "v2", true)]);
        let f = agent_failure(&store, &remote, None, &agent_refused()).unwrap();
        assert!(
            f.message.contains("the own sign-in of an agent ("),
            "{}",
            f.message
        );
    }

    /// R-3.3.65, R-3.4.36: `allmend watch` words a round an agent's token stopped as `allmend
    /// sync` does, any other failed round as its error, and one without a remote as its error.
    #[test]
    fn r_3_4_36_watch_words_an_agent_s_refusal() {
        let remote = remote();
        let (_dir, store) = agents_kept(&remote, &[]);
        let last = Some(("claude".to_owned(), AgentRefusal::Server));
        let line = watch_failure_line(&store, Some(&remote), None, last.clone(), &agent_refused());
        assert!(line.starts_with("sync: the server refused the own sign-in of agent:claude"));
        assert!(!line.contains(account::AGENT_TOKEN_REFUSED), "{line}");
        let e = vault_core::sync::SyncError::ReadOnly;
        assert_eq!(
            watch_failure_line(&store, Some(&remote), None, last.clone(), &e),
            format!("sync: {e}")
        );
        assert_eq!(
            watch_failure_line(&store, None, None, last, &agent_refused()),
            format!("sync: {}", agent_refused())
        );
    }

    /// R-3.3.62: a certificate the check refused is said as what is wrong with it, exit 6; a
    /// self-signed or changed one points to the app, as the CLI accepts none itself.
    #[test]
    fn r_3_3_62_a_refused_certificate_is_said_with_what_is_wrong() {
        let (old, new) = ("ab".repeat(32), "cd".repeat(32));
        let seen = Seen::default();
        let other = || fail(1, "other");
        // Nothing refused: the failure as it was.
        assert_eq!(certificate_failure(&seen, other()).message, "other");
        *seen.lock().unwrap() = Some(CertificateProblem::Changed {
            pinned: old.clone(),
            presented: new.clone(),
        });
        let f = certificate_failure(&seen, other());
        assert_eq!(f.exit, EXIT_SERVER);
        for part in [&old, &new, "accepts no certificate itself", "desktop app"] {
            assert!(f.message.contains(part), "{}", f.message);
        }
        // Taken once: the next failure is said as itself.
        assert_eq!(certificate_failure(&seen, other()).message, "other");
        let expired = CertificateProblem::Expired { fingerprint: old };
        assert_eq!(certificate_message(&expired), expired.describe());

        // `allmend watch` words a round's refusal the same way, once.
        let remote = remote();
        let (_dir, store) = agents_kept(&remote, &[]);
        *seen.lock().unwrap() = Some(expired.clone());
        let e = vault_core::sync::SyncError::Transport(vault_core::sync::TransportError::Offline(
            "error sending request".to_owned(),
        ));
        let line = |seen| watch_failure_line(&store, Some(&remote), seen, None, &e);
        assert_eq!(line(Some(&seen)), format!("sync: {}", expired.describe()));
        assert_eq!(line(Some(&seen)), format!("sync: {e}"));
        assert_eq!(line(None), format!("sync: {e}"));
    }
}

#[cfg(test)]
#[path = "agent_tokens_tests.rs"]
mod agent_tokens_tests;
