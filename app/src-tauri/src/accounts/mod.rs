// SPDX-License-Identifier: AGPL-3.0-or-later
//! Accounts on sync servers in the desktop shell (R-3.4.32, R-3.4.33; docs/proposals/app-sync.md
//! §3.1, §3.11): signing in, up and out, the account's devices and revoking them, and the
//! certificate the user accepted for a self-signed server; and in [`server`], finding a server
//! from an email address or a domain, what it offers, accepting an invite and the Server page.
//!
//! The sign-ins are the CLI's (`vault_core::sync::account`; decision
//! 2026-12-19-app-sync-sign-in-shared-with-the-cli-…): the token in the OS keychain under the
//! CLI's entry, else in the user's owner-only credentials file, never in a vault folder; the
//! account and the accepted certificate in `accounts.json` beside it. All server traffic runs here
//! in Rust ([`tls`]); the webview never reaches a server, and the password crosses the bridge once
//! per sign-in and is never kept or logged (R-3.8.3).

pub mod agents;
pub mod server;
pub mod tls;

use std::sync::{Arc, Mutex, PoisonError};

use serde::Serialize;
use tauri::{AppHandle, Runtime, State};
use vault_core::sync::account::{
    self, AccountApi, AccountError, AccountStore, ApiFailure, Credentials, Device,
    KEYCHAIN_SERVICE, Keychain, SignInError, Stored,
};

pub use tls::CertificateProblem;
use tls::{AddressProblem, Seen};

/// An account command's failure, as the UI words it: a language-neutral `code`, an English
/// `message` for logs, the request `field` it is about, and the `certificate` when that is what
/// is wrong (R-3.4.33).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountsError {
    /// `invalidAddress`, `plainHttp`, `certificate`, `unavailable`, `invalidCredentials`,
    /// `signupClosed`, `signedOut`, `notSignedIn`, `refused` (with field `quota` for a quota of
    /// the server, R-3.8.21), `io` (the sign-in couldn't be read or kept) or `internal`; for a
    /// vault's sync (R-3.4.34) also `filesDiffer`,
    /// `accessLost`, `connected`, `notConnected`, `notEmpty`, `notFound`, `invalid` and
    /// `vaultIo` (the vault's own files couldn't be read or written).
    pub code: &'static str,
    /// What happened, in English.
    pub message: String,
    /// The field the refusal is about (`server`, `email`, `password`, `deviceName`, …).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// What is wrong with the server's certificate, for `certificate` (boxed: a rare part of
    /// an error that is otherwise small).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub certificate: Option<Box<CertificateProblem>>,
    /// The files that differ between a vault and the server vault it is to be linked to, for
    /// `filesDiffer` (R-3.4.34).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paths: Option<Vec<String>>,
    /// The server's own problem code (R-3.8.11), when the refusal is the server's answer
    /// (`invalid_archive`, `archive_incomplete`, …).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_code: Option<String>,
}

impl AccountsError {
    pub(crate) fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            field: None,
            certificate: None,
            paths: None,
            server_code: None,
        }
    }

    pub(crate) fn on(mut self, field: &str) -> Self {
        self.field = Some(field.to_owned());
        self
    }
}

fn store_error(e: &AccountError) -> AccountsError {
    AccountsError::new("io", e.to_string())
}

pub(crate) fn address_error(problem: &AddressProblem) -> AccountsError {
    match problem {
        AddressProblem::NotAServer => {
            AccountsError::new("invalidAddress", "not a server address (https://…)")
        }
        AddressProblem::PlainHttp => AccountsError::new(
            "plainHttp",
            "plain http:// only to this computer; use https://",
        ),
    }
    .on("server")
}

/// A certificate the app does not trust (R-3.4.33), with what is wrong with it.
pub(crate) fn certificate_error(problem: &CertificateProblem) -> AccountsError {
    AccountsError {
        certificate: Some(Box::new(problem.clone())),
        ..AccountsError::new("certificate", problem.describe())
    }
    .on("server")
}

/// The server no longer takes this computer's sign-in (401, R-3.4.32).
pub(crate) fn signed_out_error() -> AccountsError {
    AccountsError::new("signedOut", "Signed out on the server. Sign in again")
}

/// The sign-in this computer holds for `server`.
pub(crate) fn credentials(
    store: &AccountStore,
    server: &str,
) -> Result<Credentials, AccountsError> {
    store.load(server).map(|(creds, _)| creds).ok_or_else(|| {
        AccountsError::new("notSignedIn", format!("not signed in to {server}")).on("server")
    })
}

/// Forgets this computer's sign-in to `server` after the server refused `token` (401), unless
/// another sign-in has replaced it since: a request that was in flight with an old token never
/// signs out a newer sign-in (R-3.4.32, R-3.4.35). The accepted certificate stays.
///
/// # Errors
/// When the sign-in cannot be forgotten (a keychain that does not answer keeps it).
pub(crate) fn forget_refused(
    store: &AccountStore,
    server: &str,
    token: &str,
) -> Result<(), AccountError> {
    let same = store.load(server).is_some_and(|(c, _)| c.token == token);
    if same {
        store.forget_sign_in(server)?;
    }
    Ok(())
}

/// The canonical address of the server at `raw`, and the certificate accepted for it.
///
/// # Errors
/// `invalidAddress`, `plainHttp` (field `server`); `io` when `accounts.json` cannot be read.
pub(crate) fn address(
    store: &AccountStore,
    raw: &str,
) -> Result<(String, Option<String>), AccountsError> {
    let server = tls::server_address(raw).map_err(|p| address_error(&p))?;
    let pinned = store
        .server(&server)
        .map_err(|e| store_error(&e))?
        .certificate;
    Ok((server, pinned))
}

/// What a refusal of the server means to the UI. The server's own code goes with it, and the
/// files it names (an archive's missing ones, R-3.8.24); a quota of the server is said as the
/// quota it is (`refused`, field `quota`, R-3.8.21), never as access lost.
fn api_error(e: ApiFailure) -> AccountsError {
    let message = e.to_string();
    let ApiFailure::Refused {
        code, field, paths, ..
    } = e
    else {
        let code = if matches!(e, ApiFailure::Offline(_)) {
            "unavailable"
        } else {
            "internal"
        };
        return AccountsError::new(code, message);
    };
    let mut error = match code.as_str() {
        "invalid_credentials" => AccountsError::new("invalidCredentials", message),
        "signup_closed" => AccountsError::new("signupClosed", message),
        "quota_exceeded" => AccountsError::new("refused", message).on("quota"),
        _ => {
            let mut error = AccountsError::new("refused", message);
            error.field = field.map(|f| {
                if f == "device_name" {
                    "deviceName".to_owned()
                } else {
                    f
                }
            });
            error
        }
    };
    if !paths.is_empty() {
        error.paths = Some(paths);
    }
    error.server_code = Some(code).filter(|c| !c.is_empty());
    error
}

/// The OS keychain through `keyring`, at the CLI's entry (R-3.3.61).
struct OsKeychain;

fn keychain_entry(server: &str) -> Option<keyring::Entry> {
    keyring::Entry::new(KEYCHAIN_SERVICE, server).ok()
}

impl Keychain for OsKeychain {
    fn get(&self, server: &str) -> Option<String> {
        keychain_entry(server)?.get_password().ok()
    }

    fn set(&self, server: &str, secret: &str) -> bool {
        keychain_entry(server).is_some_and(|e| e.set_password(secret).is_ok())
    }

    fn delete(&self, server: &str) -> bool {
        keychain_entry(server).is_some_and(|e| match e.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => true,
            Err(_) => false,
        })
    }
}

/// This computer's accounts: the CLI's (`ALLMEND_KEYRING=off` leaves the keychain out, as for the
/// CLI).
fn system_store() -> AccountStore {
    let keychain = std::env::var("ALLMEND_KEYRING")
        .map_or(true, |v| v != "off")
        .then(|| Arc::new(OsKeychain) as Arc<dyn Keychain>);
    AccountStore::new(keychain, account::config_dir())
}

/// The shell's accounts, managed as Tauri state: this computer's ([`system_store`]) unless a
/// test gives its own ([`Accounts::use_store`]).
#[derive(Default)]
pub struct Accounts(Mutex<Option<AccountStore>>);

impl Accounts {
    /// Uses `store` from now on (tests: a temporary config folder and no keychain).
    pub fn use_store(&self, store: AccountStore) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(store);
    }

    /// The store in use.
    #[must_use]
    pub fn store(&self) -> AccountStore {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert_with(system_store)
            .clone()
    }
}

/// Where a sign-in's token is kept, for the warning in Accounts when it is the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TokenPlace {
    /// The OS keychain.
    Keychain,
    /// The user's owner-only credentials file: no keychain on this computer.
    File,
}

/// A server in Settings → Accounts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountView {
    /// The server's URL.
    pub server: String,
    /// The signed-in email, if signed in.
    pub email: Option<String>,
    /// This device's id on the server.
    pub device_id: Option<String>,
    /// This device's name.
    pub device_name: Option<String>,
    /// Whether this computer holds a token for the server.
    pub signed_in: bool,
    /// Where the token is kept.
    pub stored_in: Option<TokenPlace>,
    /// The fingerprint of the self-signed certificate accepted for the server.
    pub certificate: Option<String>,
}

fn view(store: &AccountStore, server: &str) -> Result<AccountView, AccountsError> {
    let entry = store.server(server).map_err(|e| store_error(&e))?;
    let held = store.load(server);
    let account = entry.account;
    Ok(AccountView {
        server: server.to_owned(),
        email: account.as_ref().map(|a| a.email.clone()),
        device_id: held
            .as_ref()
            .map(|(c, _)| c.device_id.clone())
            .or_else(|| account.as_ref().map(|a| a.device_id.clone())),
        device_name: held
            .as_ref()
            .map(|(c, _)| c.device_name.clone())
            .or_else(|| account.as_ref().map(|a| a.device_name.clone())),
        signed_in: held.is_some(),
        stored_in: held.map(|(_, place)| match place {
            Stored::Keychain => TokenPlace::Keychain,
            Stored::File(_) => TokenPlace::File,
        }),
        certificate: entry.certificate,
    })
}

/// One server as the shell reaches it: its canonical address and the account API through a
/// client that checks the certificate (R-3.4.33).
pub(crate) struct Connection {
    store: AccountStore,
    api: AccountApi,
    seen: Seen,
}

impl Connection {
    /// The server at `raw`, with the certificate accepted for it.
    pub(crate) fn open(store: AccountStore, raw: &str) -> Result<Self, AccountsError> {
        Self::open_waiting(store, raw, account::ACCOUNT_TIMEOUT)
    }

    /// The server at `raw`, its client waiting at most `timeout` for an answer and then for each
    /// read of its body (a live stream waits longer than an account call, `crate::live`).
    pub(crate) fn open_waiting(
        store: AccountStore,
        raw: &str,
        timeout: std::time::Duration,
    ) -> Result<Self, AccountsError> {
        let (server, pinned) = address(&store, raw)?;
        let (client, seen) =
            tls::client(&server, pinned, timeout).map_err(|e| AccountsError::new("internal", e))?;
        Ok(Self {
            store,
            api: AccountApi::new(&server, client),
            seen,
        })
    }

    pub(crate) fn server(&self) -> &str {
        self.api.server()
    }

    /// What the certificate check refused, if it did.
    fn certificate_problem(&self) -> Option<CertificateProblem> {
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    /// A failed request, with the certificate's trouble first when that is why.
    fn failure(&self, e: ApiFailure) -> AccountsError {
        match self.certificate_problem() {
            Some(problem) => certificate_error(&problem),
            None => api_error(e),
        }
    }

    /// Runs `call` with this computer's token. A token the server no longer accepts (401: signed
    /// out or revoked on the server) signs this computer out of the server, keeping the
    /// accepted certificate (R-3.4.32, R-3.8.6), unless another sign-in replaced it meanwhile
    /// ([`forget_refused`]).
    pub(crate) fn signed<T>(
        &self,
        call: impl FnOnce(&AccountApi, &str) -> Result<T, ApiFailure>,
    ) -> Result<T, AccountsError> {
        let creds = credentials(&self.store, self.server())?;
        call(&self.api, &creds.token).map_err(|e| self.refusal(&creds.token, e))
    }

    /// A failed request made with this computer's `token`, as [`Connection::signed`] words it.
    fn refusal(&self, token: &str, e: ApiFailure) -> AccountsError {
        if e.is_unauthorized() {
            if let Err(error) = forget_refused(&self.store, self.server(), token) {
                return store_error(&error);
            }
            return signed_out_error();
        }
        self.failure(e)
    }

    fn sign_in_error(&self, e: SignInError) -> AccountsError {
        match e {
            SignInError::Api(e) => self.failure(e),
            SignInError::Store(e) => store_error(&e),
        }
    }
}

/// Runs `work` on a thread of its own: the blocking HTTP client and the keychain each start
/// their own runtime, which must not be inside the async runtime's threads.
pub(crate) fn blocking<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|scope| {
        scope
            .spawn(work)
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

/// The device name to sign in as: the one given, else this computer's host name (R-3.3.61).
fn device_name(given: Option<String>) -> String {
    given
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
        .or_else(vault_core::vault::device::host_name)
        .unwrap_or_else(|| "Allmend".to_owned())
}

/// What a sign-in or sign-up is given.
struct Given {
    server: String,
    email: String,
    password: String,
    device_name: Option<String>,
    /// For a sign-up: the invite that lets its address in where sign-up is closed (R-3.8.2).
    invite: Option<String>,
}

/// Signing in ([`account::sign_in`]) or up ([`account::sign_up_invited`]) with what is given.
type Sign = fn(&AccountStore, &AccountApi, &Given, &str) -> Result<account::SignedIn, SignInError>;

fn sign_in(
    store: &AccountStore,
    api: &AccountApi,
    given: &Given,
    name: &str,
) -> Result<account::SignedIn, SignInError> {
    account::sign_in(store, api, &given.email, &given.password, name)
}

fn sign_up(
    store: &AccountStore,
    api: &AccountApi,
    given: &Given,
    name: &str,
) -> Result<account::SignedIn, SignInError> {
    let invite = given.invite.as_deref().filter(|i| !i.is_empty());
    account::sign_up_invited(store, api, &given.email, &given.password, invite, name)
}

/// Signs in with `sign` (in, or up then in), which lets go of a token this computer held for the
/// server before: one account per server per device (§Q9), and no device left behind. The open
/// vaults on the server then sync with the new sign-in (R-3.4.35).
fn signing_in<R: Runtime>(
    app: &AppHandle<R>,
    accounts: &Accounts,
    sign: Sign,
    given: Given,
) -> Result<AccountView, AccountsError> {
    let store = accounts.store();
    let server = given.server.clone();
    let result = blocking(move || {
        let connection = Connection::open(store, &given.server)?;
        let name = device_name(given.device_name.clone());
        sign(&connection.store, &connection.api, &given, &name)
            .map_err(|e| connection.sign_in_error(e))?;
        view(&connection.store, connection.server())
    });
    then_sync(app, &server, true, result)
}

/// Signs this computer out of the server at `raw` (R-3.4.32); whether the server was told. A
/// server the app may not talk to (plain `http://` to another computer, which `allmend login`
/// accepts; R-3.4.33), or one no client can be built for, is not told, and the sign-in is
/// forgotten here all the same.
fn signing_out(store: &AccountStore, raw: &str) -> Result<bool, AccountsError> {
    let connection = match Connection::open(store.clone(), raw) {
        Ok(connection) => connection,
        Err(e) if e.code == "plainHttp" || e.code == "internal" => {
            let server = account::server_url(raw).map_err(|_| e)?;
            return store
                .sign_out(&server, |_| false)
                .map_err(|e| store_error(&e));
        }
        Err(e) => return Err(e),
    };
    let told =
        account::sign_out(&connection.store, &connection.api).map_err(|e| store_error(&e))?;
    // A certificate refused on the way is no reason to keep the token.
    connection.certificate_problem();
    Ok(told)
}

/// `result` of a command on `server`, after which the open vaults on that server are connected
/// again (R-3.4.35): when it changed the sign-in or the certificate (`changed` and it succeeded),
/// or when the server refused the sign-in (`signedOut`), so their sync follows.
pub(crate) fn then_sync<R: Runtime, T>(
    app: &AppHandle<R>,
    server: &str,
    changed: bool,
    result: Result<T, AccountsError>,
) -> Result<T, AccountsError> {
    if follows(changed, &result) {
        crate::sync::reconnect_server(app, server);
    }
    result
}

/// Whether a command's `result` starts the vaults of its server again ([`then_sync`]).
fn follows<T>(changed: bool, result: &Result<T, AccountsError>) -> bool {
    match result {
        Ok(_) => changed,
        Err(e) => e.code == "signedOut",
    }
}

/// Settings → Accounts: every server this computer has an account or an accepted certificate
/// for (R-3.4.32), in URL order.
///
/// # Errors
/// `io` when `accounts.json` cannot be read.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_list(accounts: State<'_, Accounts>) -> Result<Vec<AccountView>, AccountsError> {
    let store = accounts.store();
    blocking(move || {
        let servers = store.servers().map_err(|e| store_error(&e))?;
        servers
            .servers
            .keys()
            .map(|server| view(&store, server))
            .collect()
    })
}

/// Signs in to `server` (R-3.4.32, `POST /auth/login`) as `device_name` (the host name by
/// default) and keeps the token in the keychain, else the owner-only file.
///
/// # Errors
/// `invalidAddress` or `plainHttp` (field `server`); `certificate` with what is wrong with it;
/// `unavailable`; `invalidCredentials`; `refused` (rate limits, a bad device name); `io`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_sign_in<R: Runtime>(
    app: AppHandle<R>,
    accounts: State<'_, Accounts>,
    server: String,
    email: String,
    password: String,
    device_name: Option<String>,
) -> Result<AccountView, AccountsError> {
    let given = Given {
        server,
        email,
        password,
        device_name,
        invite: None,
    };
    signing_in(&app, &accounts, sign_in, given)
}

/// Creates an account on `server` and signs in to it (R-3.8.2). A server that takes no more
/// accounts says so (`signupClosed`): the UI then offers only signing in. With `invite`, the
/// token of an open invite for `email`, the account is made where sign-up is closed (R-3.8.2,
/// assumed 2026-12-22, not confirmed).
///
/// # Errors
/// As [`accounts_sign_in`]; `signupClosed`; `refused` with field `email` or `password` for one
/// the server does not take.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_sign_up<R: Runtime>(
    accounts: State<'_, Accounts>,
    app: AppHandle<R>,
    device_name: Option<String>,
    server: String,
    email: String,
    password: String,
    invite: Option<String>,
) -> Result<AccountView, AccountsError> {
    let given = Given {
        server,
        email,
        password,
        device_name,
        invite,
    };
    signing_in(&app, &accounts, sign_up, given)
}

/// What signing out did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignedOut {
    /// Whether the server revoked the token; when it could not be reached, the device stays
    /// in the account's list until it is revoked from another device.
    pub server_told: bool,
}

/// Signs out of `server` (R-3.4.32): the server revokes the token, and this computer forgets
/// it, whether or not the server could be told; the accepted certificate stays. Vaults keep
/// their files and waiting edits (§Q6).
///
/// # Errors
/// `invalidAddress`; `io` when the token cannot be forgotten (a keychain that does not answer
/// keeps it).
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_sign_out<R: Runtime>(
    app: AppHandle<R>,
    accounts: State<'_, Accounts>,
    server: String,
) -> Result<SignedOut, AccountsError> {
    let store = accounts.store();
    let result = blocking(|| {
        Ok(SignedOut {
            server_told: signing_out(&store, &server)?,
        })
    });
    then_sync(&app, &server, true, result)
}

/// The account's devices on `server` (R-3.8.6), this one marked `current`.
///
/// # Errors
/// `notSignedIn`; `signedOut` when the server no longer takes the token (this computer is
/// then signed out); `certificate`; `unavailable`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_devices<R: Runtime>(
    app: AppHandle<R>,
    accounts: State<'_, Accounts>,
    server: String,
) -> Result<Vec<Device>, AccountsError> {
    let store = accounts.store();
    let result = blocking(|| Connection::open(store, &server)?.signed(AccountApi::devices));
    then_sync(&app, &server, false, result)
}

/// Revokes device `device_id` of the account on `server` (R-3.8.6); this computer's own device
/// is signed out instead, as Sign out does. Returns whether this computer was signed out.
///
/// # Errors
/// As [`accounts_devices`]; `refused` for a device the account does not have.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_revoke_device<R: Runtime>(
    app: AppHandle<R>,
    accounts: State<'_, Accounts>,
    server: String,
    device_id: String,
) -> Result<bool, AccountsError> {
    let store = accounts.store();
    let result = blocking(|| {
        let own = account::server_url(&server)
            .ok()
            .and_then(|s| store.load(&s))
            .is_some_and(|(creds, _)| creds.device_id == device_id);
        if own {
            signing_out(&store, &server)?;
            return Ok(true);
        }
        Connection::open(store, &server)?
            .signed(|api, token| api.revoke_device(token, &device_id))?;
        Ok(false)
    });
    let own = matches!(result, Ok(true));
    then_sync(&app, &server, own, result)
}

/// Asks `server` for its certificate (R-3.4.33): `None` when the app may talk to it, else what
/// is wrong, with the fingerprint to compare and, for a self-signed or changed one, accept.
///
/// # Errors
/// `invalidAddress`, `plainHttp`; `unavailable` when the server cannot be reached at all.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_check_certificate(
    accounts: State<'_, Accounts>,
    server: String,
) -> Result<Option<CertificateProblem>, AccountsError> {
    let store = accounts.store();
    blocking(move || probe(&Connection::open(store, &server)?))
}

/// One request to the server's health check, for its certificate.
fn probe(connection: &Connection) -> Result<Option<CertificateProblem>, AccountsError> {
    let url = format!("{}/healthz", connection.server());
    match account::send_json(
        &reqwest_client(connection),
        reqwest::Method::GET,
        &url,
        None,
        None,
    ) {
        Ok(_) | Err(ApiFailure::Refused { .. } | ApiFailure::Protocol(_)) => {
            Ok(connection.certificate_problem())
        }
        Err(e) => match connection.certificate_problem() {
            Some(problem) => Ok(Some(problem)),
            None => Err(api_error(e)),
        },
    }
}

/// The connection's client (the account API keeps it; cloning a client shares it).
fn reqwest_client(connection: &Connection) -> reqwest::blocking::Client {
    connection.api.client().clone()
}

/// Accepts the certificate `server` shows now, if it is the self-signed (or changed) one with
/// `fingerprint` (R-3.4.33): it becomes the only certificate that server is trusted with.
/// Returns the fingerprint now accepted, `None` when the OS trusts the server's certificate and
/// nothing needed accepting.
///
/// # Errors
/// `certificate` when the server's certificate is one that cannot be accepted (expired, another
/// name, an unknown issuer) or is no longer the one with `fingerprint` (field `fingerprint`);
/// `unavailable`; `io`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_accept_certificate<R: Runtime>(
    app: AppHandle<R>,
    accounts: State<'_, Accounts>,
    server: String,
    fingerprint: String,
) -> Result<Option<String>, AccountsError> {
    let store = accounts.store();
    let result = blocking(|| {
        let connection = Connection::open(store, &server)?;
        let Some(problem) = probe(&connection)? else {
            return Ok(None);
        };
        let wanted = fingerprint.trim().to_ascii_lowercase();
        match problem.acceptable() {
            Some(presented) if presented == wanted => {
                connection
                    .store
                    .update_server(connection.server(), |e| {
                        e.certificate = Some(wanted.clone());
                    })
                    .map_err(|e| store_error(&e))?;
                Ok(Some(wanted))
            }
            acceptable => {
                let error = certificate_error(&problem);
                Err(if acceptable.is_some() {
                    error.on("fingerprint")
                } else {
                    error
                })
            }
        }
    });
    let accepted = matches!(result, Ok(Some(_)));
    then_sync(&app, &server, accepted, result)
}

/// Forgets the certificate accepted for `server` (R-3.4.33): its next connection warns again.
///
/// # Errors
/// `invalidAddress`, `plainHttp`; `io`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_forget_certificate<R: Runtime>(
    app: AppHandle<R>,
    accounts: State<'_, Accounts>,
    server: String,
) -> Result<(), AccountsError> {
    let store = accounts.store();
    let result = blocking(|| {
        let server = tls::server_address(&server).map_err(|p| address_error(&p))?;
        store
            .update_server(&server, |e| e.certificate = None)
            .map_err(|e| store_error(&e))
    });
    then_sync(&app, &server, true, result)
}

/// The TLS server the integration tests put in front of a server, shared with the unit tests of
/// [`tls`] and [`server`], which present its certificates as a domain's (R-3.8.22).
#[cfg(test)]
#[path = "../../tests/support/tls_proxy.rs"]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
#[allow(dead_code)] // Shared with tests/: the unit tests don't change the certificate presented.
mod tls_proxy;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn r_3_4_32_the_server_s_refusals_get_codes_the_ui_words() {
        let refused = |status: u16, code: &str, field: Option<&str>| ApiFailure::Refused {
            status,
            code: code.to_owned(),
            message: "m".to_owned(),
            field: field.map(str::to_owned),
            paths: Vec::new(),
        };
        assert_eq!(
            api_error(refused(401, "invalid_credentials", None)).code,
            "invalidCredentials"
        );
        assert_eq!(
            api_error(refused(403, "signup_closed", None)).code,
            "signupClosed"
        );
        let bad = api_error(refused(422, "validation", Some("device_name")));
        assert_eq!(
            (bad.code, bad.field.as_deref()),
            ("refused", Some("deviceName"))
        );
        let bad = api_error(refused(422, "validation", Some("password")));
        assert_eq!(bad.field.as_deref(), Some("password"));
        assert_eq!(
            api_error(ApiFailure::Offline("x".to_owned())).code,
            "unavailable"
        );
        assert_eq!(
            api_error(ApiFailure::Protocol("x".to_owned())).code,
            "internal"
        );
        // The server's code goes with the refusal; none for a refusal without one.
        assert_eq!(bad.server_code.as_deref(), Some("validation"));
        assert_eq!(api_error(refused(429, "", None)).server_code, None);
    }

    /// R-3.8.21 (regression: an Upload past the vault quota was said as a refusal to try again
    /// later): a quota of the server is a refusal about the quota, never access lost.
    #[test]
    fn r_3_8_21_a_quota_refusal_is_said_as_the_quota() {
        let quota = api_error(ApiFailure::Refused {
            status: 403,
            code: "quota_exceeded".to_owned(),
            message: "m".to_owned(),
            field: None,
            paths: Vec::new(),
        });
        assert_eq!(
            (
                quota.code,
                quota.field.as_deref(),
                quota.server_code.as_deref()
            ),
            ("refused", Some("quota"), Some("quota_exceeded"))
        );
        // An archive's missing files cross with its refusal (R-3.8.24).
        let incomplete = api_error(ApiFailure::Refused {
            status: 422,
            code: "archive_incomplete".to_owned(),
            message: "m".to_owned(),
            field: None,
            paths: vec!["a.md".to_owned()],
        });
        let json = serde_json::to_value(&incomplete).unwrap();
        assert_eq!(json["serverCode"], "archive_incomplete");
        assert_eq!(json["paths"], serde_json::json!(["a.md"]));
    }

    fn signed_in(store: &AccountStore, server: &str, token: &str) {
        let creds = Credentials {
            token: token.to_owned(),
            device_id: "d".repeat(32),
            device_name: "desk".to_owned(),
        };
        store.store(server, &creds).unwrap();
    }

    /// R-3.4.32, R-3.4.35: a refused token signs out only while it is still the one held; one
    /// that a newer sign-in replaced meanwhile leaves that sign-in alone.
    #[test]
    fn r_3_4_35_a_refused_token_forgets_only_the_sign_in_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let store = AccountStore::new(None, Some(dir.path().to_path_buf()));
        let server = "https://sync.example.org";
        signed_in(&store, server, "new-token");
        forget_refused(&store, server, "old-token").unwrap();
        assert_eq!(store.load(server).unwrap().0.token, "new-token");
        forget_refused(&store, server, "new-token").unwrap();
        assert!(store.load(server).is_none());
        // Nothing held: nothing to forget.
        forget_refused(&store, server, "new-token").unwrap();
        let held = credentials(&store, server).unwrap_err();
        assert_eq!(
            (held.code, held.field.as_deref()),
            ("notSignedIn", Some("server"))
        );
    }

    /// R-3.4.35: which commands start the vaults of their server again: one that changed the
    /// sign-in or the certificate and succeeded, and any whose sign-in the server refused.
    #[test]
    fn r_3_4_35_the_vaults_follow_a_change_or_a_refused_sign_in() {
        let failed = |code| Err::<(), _>(AccountsError::new(code, "m"));
        assert!(follows(true, &Ok(())));
        assert!(!follows(false, &Ok(())));
        assert!(follows(false, &failed("signedOut")));
        assert!(follows(true, &failed("signedOut")));
        for code in ["certificate", "unavailable", "notSignedIn", "io", "refused"] {
            assert!(!follows(true, &failed(code)), "{code}");
            assert!(!follows(false, &failed(code)), "{code}");
        }
    }

    #[test]
    fn r_3_4_33_a_certificate_error_names_the_server_and_the_problem() {
        let problem = CertificateProblem::SelfSigned {
            fingerprint: "ab".repeat(32),
        };
        let error = certificate_error(&problem);
        assert_eq!(error.code, "certificate");
        assert_eq!(error.field.as_deref(), Some("server"));
        assert_eq!(error.certificate.as_deref(), Some(&problem));
        assert_eq!(signed_out_error().code, "signedOut");
    }

    #[test]
    fn r_3_4_32_the_device_name_defaults_to_the_host_name() {
        assert_eq!(device_name(Some("  Desk ".to_owned())), "Desk");
        let default = device_name(Some("   ".to_owned()));
        assert_eq!(default, device_name(None));
        assert_ne!(default, "");
    }

    /// R-3.4.32: the error the UI reads: a code, a message, and the field and certificate only
    /// when there is one.
    #[test]
    fn r_3_4_32_an_account_error_crosses_the_bridge_as_the_ui_reads_it() {
        let json = serde_json::to_value(address_error(&AddressProblem::PlainHttp)).unwrap();
        assert_eq!(json["code"], "plainHttp");
        assert_eq!(json["field"], "server");
        assert!(json.get("certificate").is_none());
        let json = serde_json::to_value(AccountsError::new("io", "x")).unwrap();
        assert_eq!(json, serde_json::json!({"code": "io", "message": "x"}));
    }
}
