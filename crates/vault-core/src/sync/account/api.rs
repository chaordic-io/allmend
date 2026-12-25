// SPDX-License-Identifier: AGPL-3.0-or-later
//! `allmend-server`'s account API as the CLI and the desktop app call it (R-3.8.2 to R-3.8.6):
//! sign-up, sign-in, sign-out and the devices of an account, over a blocking `reqwest` client the
//! caller builds (the app's checks the certificate its own way, R-3.4.33).

use std::time::Duration;

use reqwest::Method;
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Account, AccountError, AccountStore, Credentials, Stored};

/// How long one account request may wait for its answer.
pub const ACCOUNT_TIMEOUT: Duration = Duration::from_secs(30);

/// Why a request to the server failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ApiFailure {
    /// The server cannot be reached: no connection, a refused certificate, or no answer in time.
    #[error("cannot reach the server: {0}")]
    Offline(String),
    /// The server answered with an error status.
    #[error("the server answered {status}: {message}")]
    Refused {
        /// The HTTP status.
        status: u16,
        /// The problem's `code` (`invalid_credentials`, `signup_closed`, …), empty without one.
        code: String,
        /// The problem's title and detail, for people.
        message: String,
        /// The request field the problem is about, if any.
        field: Option<String>,
        /// The files the problem names (an archive's missing ones, R-3.8.24); empty for most.
        paths: Vec<String>,
    },
    /// The server answered success with something that is not the expected answer.
    #[error("the server's answer is not understood: {0}")]
    Protocol(String),
}

impl ApiFailure {
    /// Whether the server no longer accepts the token (401): the device was signed out on the
    /// server or revoked (R-3.8.6).
    #[must_use]
    pub fn is_unauthorized(&self) -> bool {
        matches!(self, Self::Refused { status: 401, .. })
    }
}

/// A device of the account, as `GET /me/devices` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
pub struct Device {
    /// The device's id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// When it signed in (RFC 3339).
    pub created_at: String,
    /// When its token was last used (RFC 3339), if ever.
    pub last_used_at: Option<String>,
    /// Whether it is the device asking.
    pub current: bool,
}

#[derive(Deserialize)]
struct Devices {
    devices: Vec<Device>,
}

/// A server vault the account is a member of, as `GET /vaults` lists it (R-2.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
pub struct ServerVault {
    /// The vault's id on the server.
    pub id: String,
    /// Its name.
    pub name: String,
    /// The account's role in it (`owner`, `editor`, `viewer`).
    pub role: String,
}

#[derive(Deserialize)]
struct Vaults {
    vaults: Vec<ServerVault>,
}

#[derive(Deserialize)]
struct CreatedVault {
    vault: ServerVault,
}

/// An internal error of an app, as `POST /client-errors` takes it (R-3.8.18).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ClientErrorReport {
    /// The error's code (`internal`).
    pub code: String,
    /// What the app was doing (`queryTasks`).
    pub operation: String,
    /// What went wrong; the server cuts it to 2,000 characters.
    pub detail: String,
    /// The app's version.
    pub app_version: String,
    /// `linux`, `macos`, `windows`, `web`, `ios` or `android`.
    pub platform: String,
}

/// Sends a JSON request (with a bearer `token` if given) and returns the JSON answer, `null` for
/// an empty one. A non-success answer is [`ApiFailure::Refused`] with the problem's code and
/// message (`allmend-server` answers problem+json).
///
/// # Errors
/// [`ApiFailure::Offline`] when the request gets no answer, [`ApiFailure::Refused`] for an
/// error status.
pub fn send_json(
    client: &Client,
    method: Method,
    url: &str,
    token: Option<&str>,
    body: Option<&Value>,
) -> Result<Value, ApiFailure> {
    let mut request = client.request(method, url);
    if let Some(t) = token {
        request = request.bearer_auth(t);
    }
    if let Some(b) = body {
        request = request.json(b);
    }
    let response = sent(request)?;
    Ok(response.json().unwrap_or(Value::Null))
}

/// Sends `request` and returns the answer when it is a success; an error status is
/// [`ApiFailure::Refused`] with the problem's code, message, field and paths.
///
/// # Errors
/// [`ApiFailure::Offline`] when the request gets no answer, [`ApiFailure::Refused`] for an
/// error status.
pub fn sent(
    request: reqwest::blocking::RequestBuilder,
) -> Result<reqwest::blocking::Response, ApiFailure> {
    let response = request
        .send()
        .map_err(|e| ApiFailure::Offline(error_chain(&e)))?;
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let body: Value = response.json().unwrap_or(Value::Null);
    Err(refusal(status, &body))
}

/// An error status and its problem body (`allmend-server` answers problem+json, R-3.8.11) as
/// [`ApiFailure::Refused`].
fn refusal(status: reqwest::StatusCode, body: &Value) -> ApiFailure {
    let text = |key: &str| body[key].as_str().map(str::to_owned);
    let message = match (text("title"), text("detail")) {
        (Some(title), Some(detail)) => format!("{title} ({detail})"),
        (Some(title), None) => title,
        (None, Some(detail)) => detail,
        (None, None) => status.canonical_reason().unwrap_or("").to_owned(),
    };
    let paths = body["paths"].as_array().map_or_else(Vec::new, |list| {
        list.iter()
            .filter_map(|p| p.as_str().map(str::to_owned))
            .collect()
    });
    ApiFailure::Refused {
        status: status.as_u16(),
        code: text("code").unwrap_or_default(),
        message,
        field: text("field"),
        paths,
    }
}

/// An error with its sources, as reqwest's own message leaves out why (a refused certificate
/// is three sources down).
pub(super) fn error_chain(e: &dyn std::error::Error) -> String {
    let mut text = e.to_string();
    let mut source = e.source();
    while let Some(s) = source {
        let part = s.to_string();
        if !text.contains(&part) {
            text.push_str(": ");
            text.push_str(&part);
        }
        source = s.source();
    }
    text
}

/// The account API of one server.
#[derive(Debug, Clone)]
pub struct AccountApi {
    server: String,
    client: Client,
}

impl AccountApi {
    /// The account API of `server` (canonical, [`super::server_url`]) through `client`.
    #[must_use]
    pub fn new(server: &str, client: Client) -> Self {
        Self {
            server: server.to_owned(),
            client,
        }
    }

    /// A client that checks certificates against the OS trust store, each request taking at
    /// most [`ACCOUNT_TIMEOUT`].
    ///
    /// # Errors
    /// [`ApiFailure::Offline`] when the client cannot be built (no TLS backend).
    pub fn default_client() -> Result<Client, ApiFailure> {
        Client::builder()
            .timeout(ACCOUNT_TIMEOUT)
            .build()
            .map_err(|e| ApiFailure::Offline(e.to_string()))
    }

    /// The server's URL.
    #[must_use]
    pub fn server(&self) -> &str {
        &self.server
    }

    /// The client the requests go through.
    #[must_use]
    pub fn client(&self) -> &Client {
        &self.client
    }

    pub(super) fn send(
        &self,
        method: Method,
        path: &str,
        token: Option<&str>,
        body: Option<&Value>,
    ) -> Result<Value, ApiFailure> {
        send_json(
            &self.client,
            method,
            &format!("{}{path}", self.server),
            token,
            body,
        )
    }

    /// `POST /auth/signup` (R-3.8.2): creates the account. A server that takes no more sign-ups
    /// refuses with 403 `signup_closed`.
    ///
    /// # Errors
    /// As [`send_json`].
    pub fn sign_up(&self, email: &str, password: &str) -> Result<(), ApiFailure> {
        self.sign_up_invited(email, password, None)
    }

    /// `POST /auth/signup` with an invite's token (R-3.8.2): the address the open invite was
    /// sent to may create its account where sign-up is closed; anything else is refused as
    /// [`AccountApi::sign_up`] is.
    ///
    /// # Errors
    /// As [`send_json`].
    pub fn sign_up_invited(
        &self,
        email: &str,
        password: &str,
        invite: Option<&str>,
    ) -> Result<(), ApiFailure> {
        let body = match invite {
            Some(invite) => json!({ "email": email, "password": password, "invite": invite }),
            None => json!({ "email": email, "password": password }),
        };
        self.send(Method::POST, "/auth/signup", None, Some(&body))
            .map(drop)
    }

    /// `POST /auth/login` (R-3.8.4): a device token for `device_name`, and the account as the
    /// server keeps it.
    ///
    /// # Errors
    /// As [`send_json`]; [`ApiFailure::Protocol`] when the answer has no token.
    pub fn log_in(
        &self,
        email: &str,
        password: &str,
        device_name: &str,
    ) -> Result<(Credentials, Account), ApiFailure> {
        let body = json!({ "email": email, "password": password, "device_name": device_name });
        let v = self.send(Method::POST, "/auth/login", None, Some(&body))?;
        let token = v["token"]
            .as_str()
            .ok_or_else(|| ApiFailure::Protocol("the server sent no token".to_owned()))?;
        let device_id = v["device"]["id"].as_str().unwrap_or_default().to_owned();
        let creds = Credentials {
            token: token.to_owned(),
            device_id: device_id.clone(),
            device_name: device_name.to_owned(),
        };
        let account = Account {
            email: v["user"]["email"].as_str().unwrap_or(email).to_owned(),
            device_id,
            device_name: device_name.to_owned(),
        };
        Ok((creds, account))
    }

    /// `POST /auth/logout` (R-3.8.6): the server revokes `token`.
    ///
    /// # Errors
    /// As [`send_json`].
    pub fn log_out(&self, token: &str) -> Result<(), ApiFailure> {
        self.send(Method::POST, "/auth/logout", Some(token), None)
            .map(drop)
    }

    /// `GET /me/devices` (R-3.8.6): the account's devices.
    ///
    /// # Errors
    /// As [`send_json`]; [`ApiFailure::Protocol`] when the answer is not a device list.
    pub fn devices(&self, token: &str) -> Result<Vec<Device>, ApiFailure> {
        let v = self.send(Method::GET, "/me/devices", Some(token), None)?;
        serde_json::from_value::<Devices>(v)
            .map(|d| d.devices)
            .map_err(|e| ApiFailure::Protocol(e.to_string()))
    }

    /// `GET /vaults` (R-2.1): the vaults the account is a member of.
    ///
    /// # Errors
    /// As [`send_json`]; [`ApiFailure::Protocol`] when the answer is not a vault list.
    pub fn vaults(&self, token: &str) -> Result<Vec<ServerVault>, ApiFailure> {
        let v = self.send(Method::GET, "/vaults", Some(token), None)?;
        serde_json::from_value::<Vaults>(v)
            .map(|d| d.vaults)
            .map_err(|e| ApiFailure::Protocol(e.to_string()))
    }

    /// `POST /vaults {name}` (R-2.1): a new, empty server vault the account owns.
    ///
    /// # Errors
    /// As [`send_json`]; [`ApiFailure::Protocol`] when the answer is not the vault.
    pub fn create_vault(&self, token: &str, name: &str) -> Result<ServerVault, ApiFailure> {
        let body = json!({ "name": name });
        let v = self.send(Method::POST, "/vaults", Some(token), Some(&body))?;
        serde_json::from_value::<CreatedVault>(v)
            .map(|d| d.vault)
            .map_err(|e| ApiFailure::Protocol(e.to_string()))
    }

    /// `POST /client-errors` (R-3.8.18): reports an internal error of the app.
    ///
    /// # Errors
    /// As [`send_json`].
    pub fn report_error(&self, token: &str, report: &ClientErrorReport) -> Result<(), ApiFailure> {
        let body = serde_json::to_value(report).map_err(|e| ApiFailure::Protocol(e.to_string()))?;
        self.send(Method::POST, "/client-errors", Some(token), Some(&body))
            .map(drop)
    }

    /// `DELETE /me/devices/{id}` (R-3.8.6): revokes another device of the account.
    ///
    /// # Errors
    /// As [`send_json`].
    pub fn revoke_device(&self, token: &str, id: &str) -> Result<(), ApiFailure> {
        // Only an id the server could have made reaches the path.
        super::hosting::path_segment(id, "device")?;
        self.send(
            Method::DELETE,
            &format!("/me/devices/{id}"),
            Some(token),
            None,
        )
        .map(drop)
    }
}

/// Why signing in failed.
#[derive(Debug, thiserror::Error)]
pub enum SignInError {
    /// The server refused or could not be reached.
    #[error(transparent)]
    Api(#[from] ApiFailure),
    /// The sign-in could not be kept.
    #[error(transparent)]
    Store(#[from] AccountError),
}

/// A sign-in, kept.
#[derive(Debug, Clone)]
pub struct SignedIn {
    /// The device token and device.
    pub credentials: Credentials,
    /// The account as `accounts.json` lists it.
    pub account: Account,
    /// Where the token went.
    pub stored: Stored,
}

/// Signs in to `api`'s server as `device_name` and keeps the sign-in (R-3.3.61, R-3.4.32): the
/// token in `store` (keychain, else the owner-only file), the account in `accounts.json`. The
/// accounts file is read before anything is sent, so a file that cannot be read stops the
/// sign-in before a token exists.
///
/// The CLI and the app are one device per server on a computer (§Q9): the token this computer
/// held for the server before is revoked once the new one is kept, so no device is left behind
/// (assumption A6 of docs/assumptions/app-sync.md). A new token that cannot be kept is revoked as
/// well, so a failed sign-in leaves no device no client holds. Both are best effort: a token the
/// server cannot be told about stays revocable in Devices.
///
/// # Errors
/// The server's refusal, or a store that cannot keep it.
pub fn sign_in(
    store: &AccountStore,
    api: &AccountApi,
    email: &str,
    password: &str,
    device_name: &str,
) -> Result<SignedIn, SignInError> {
    let listed = store.accounts_file().is_some();
    if listed {
        store.servers()?;
    }
    let before = store.load(api.server()).map(|(creds, _)| creds.token);
    let (credentials, account) = api.log_in(email, password, device_name)?;
    let kept = keep(store, api.server(), &credentials, &account, listed);
    let old = before.filter(|old| *old != credentials.token);
    let stored = match kept {
        Ok(stored) => stored,
        Err(e) => {
            // Keeping it failed: neither token is held here any more (a failed update of
            // `accounts.json` has the new one forgotten again), so both are let go of.
            let _ = api.log_out(&credentials.token); // Best effort, as above.
            if let Some(old) = old.filter(|_| store.load(api.server()).is_none()) {
                let _ = api.log_out(&old); // Best effort, as above.
            }
            return Err(e.into());
        }
    };
    if let Some(old) = old {
        let _ = api.log_out(&old); // Best effort: it stays revocable in Devices.
    }
    Ok(SignedIn {
        credentials,
        account,
        stored,
    })
}

/// Keeps a new sign-in: the token in `store`, the account in `accounts.json` when `listed`. A
/// token kept whose account cannot be listed is forgotten again, so the two never disagree.
fn keep(
    store: &AccountStore,
    server: &str,
    credentials: &Credentials,
    account: &Account,
    listed: bool,
) -> Result<Stored, AccountError> {
    let stored = store.store(server, credentials)?;
    if listed {
        let kept = account.clone();
        if let Err(e) = store.update_server(server, |entry| entry.account = Some(kept)) {
            let _ = store.remove(server); // Best effort: the update's error is the one reported.
            return Err(e);
        }
    }
    Ok(stored)
}

/// Signs out of `api`'s server (R-3.4.32): the server revokes the agent tokens this computer
/// keeps for it (`DELETE /agent-tokens/{id}`, R-3.4.36), then the token (`POST /auth/logout`),
/// then this computer forgets them all. Returns whether the server was told; a server that cannot
/// be reached leaves the token listed among the account's devices, and the agent tokens in
/// Settings → Agents, to revoke from another device, and they are forgotten here all the same. A
/// token the server no longer accepts counts as told, and so does an agent token already gone;
/// an agent token it could not revoke does not.
///
/// # Errors
/// As [`AccountStore::sign_out`].
pub fn sign_out(store: &AccountStore, api: &AccountApi) -> Result<bool, AccountError> {
    let agents = store.agents(api.server())?;
    store.sign_out(api.server(), |token| {
        let mut told = true;
        for kept in agents.values() {
            told &= match api.delete_agent_token(token, &kept.token_id) {
                Ok(()) => true,
                Err(e) => matches!(e, ApiFailure::Refused { status: 404, .. }),
            };
        }
        let logged_out = match api.log_out(token) {
            Ok(()) => true,
            Err(e) => e.is_unauthorized(),
        };
        told && logged_out
    })
}

/// Creates an account on `api`'s server (R-3.8.2), then signs in to it as [`sign_in`] does.
///
/// # Errors
/// As [`AccountApi::sign_up`] (`signup_closed` when the server takes no more accounts) and
/// [`sign_in`].
pub fn sign_up(
    store: &AccountStore,
    api: &AccountApi,
    email: &str,
    password: &str,
    device_name: &str,
) -> Result<SignedIn, SignInError> {
    sign_up_invited(store, api, email, password, None, device_name)
}

/// [`sign_up`] with an invite's token (R-3.8.2): see [`AccountApi::sign_up_invited`].
///
/// # Errors
/// As [`sign_up`].
pub fn sign_up_invited(
    store: &AccountStore,
    api: &AccountApi,
    email: &str,
    password: &str,
    invite: Option<&str>,
    device_name: &str,
) -> Result<SignedIn, SignInError> {
    api.sign_up_invited(email, password, invite)?;
    sign_in(store, api, email, password, device_name)
}
