// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a server offers and how an app finds it, as the CLI and the desktop app ask
//! (docs/proposals/app-sync.md §3.16): finding a server from an email address or a domain through
//! `/.well-known/allmend` (R-3.8.22), `GET /info` (R-3.8.20), accepting an invite (R-3.8.8), the
//! Server page's requests (R-3.8.23) and a vault's history archive (R-3.8.24).

use std::io::Read as _;

use reqwest::Method;
use reqwest::blocking::{Body, Client, Response};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::api::{AccountApi, ApiFailure, ServerVault, error_chain};
use super::server_url;

/// The discovery document's path (R-3.8.22): `{server}`, the server's public URL.
pub const WELL_KNOWN_PATH: &str = "/.well-known/allmend";

/// The most of a discovery document that is read: it is one short URL, from any domain.
const MAX_DISCOVERY_BYTES: u64 = 64 * 1024;

/// How long an import may take, from its first byte sent to the server's answer (R-3.8.24): the
/// archive is the vault with its history, and the server answers once it has stored all of it.
pub const IMPORT_TIMEOUT: std::time::Duration = std::time::Duration::from_hours(1);

/// Whether `host` (as the URL parser writes it) names this device, which is reached over plain
/// `http` (R-3.4.33): `localhost`, `127.0.0.1` or `[::1]` (the URL parser writes every spelling
/// of those addresses in these forms). The one copy of this rule the CLI and the app use.
#[must_use]
pub fn is_this_device(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "[::1]"
}

/// Why a password may not go to a server's URL (R-3.4.33): the one rule
/// [`password_refusal`] applies, so a refusal says which part of it refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordRefusal {
    /// Not an `http(s)://` URL with a host: it does not parse, has no host or another scheme.
    NotAUrl,
    /// A URL carrying a user name, a password, a query or a fragment, which no server's
    /// address has.
    NotPlain,
    /// `http://` to another computer than this one.
    PlainHttp,
}

/// Why a password may not go to the server at `url` (R-3.4.33), `None` when it may: `https://`
/// with a host, or `http://` to this device ([`is_this_device`]); never a URL carrying a user
/// name, a password, a query or a fragment. As the desktop sign-in takes a server, so the CLI's
/// lookup does (R-3.3.61, R-3.8.22).
#[must_use]
pub fn password_refusal(url: &str) -> Option<PasswordRefusal> {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return Some(PasswordRefusal::NotAUrl);
    };
    let Some(host) = parsed.host_str().filter(|h| !h.is_empty()) else {
        return Some(PasswordRefusal::NotAUrl);
    };
    let plain = parsed.username().is_empty()
        && parsed.password().is_none()
        && parsed.query().is_none()
        && parsed.fragment().is_none();
    match parsed.scheme() {
        "https" | "http" if !plain => Some(PasswordRefusal::NotPlain),
        "https" => None,
        "http" if is_this_device(host) => None,
        "http" => Some(PasswordRefusal::PlainHttp),
        _ => Some(PasswordRefusal::NotAUrl),
    }
}

/// Whether a password may go to the server at `url`: [`password_refusal`] finds nothing to
/// refuse (R-3.4.33).
#[must_use]
pub fn password_may_go_to(url: &str) -> bool {
    password_refusal(url).is_none()
}

/// The most redirects a discovery document is followed through (R-3.8.22).
pub const DISCOVERY_REDIRECTS: usize = 5;

/// How a discovery document's redirects are followed: up to [`DISCOVERY_REDIRECTS`] (R-3.8.22).
#[must_use]
pub fn discovery_redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::limited(DISCOVERY_REDIRECTS)
}

/// Where the discovery document of the domain in `text` is (R-3.8.22), for an email address
/// (`ann@example.com`: its domain) or a domain (`example.com`, with a port if it has one);
/// `None` for anything else, a URL among them (it names its server itself). `https`, except to
/// this device, which is asked over `http` as a server there is (R-3.4.33).
#[must_use]
pub fn discovery_url(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.contains("://") || text.chars().any(char::is_whitespace) {
        return None;
    }
    let domain = match text.rsplit_once('@') {
        Some(("", _)) => return None,
        Some((_, domain)) => domain,
        None => text,
    };
    if domain.is_empty() || domain.contains(['/', '?', '#', '\\', '@']) {
        return None;
    }
    let parse = |scheme: &str| reqwest::Url::parse(&format!("{scheme}://{domain}/")).ok();
    let mut url = parse("https")?;
    if url.host_str().is_some_and(is_this_device) {
        url = parse("http")?;
    }
    if url.host_str().is_none_or(str::is_empty) {
        return None;
    }
    url.set_path(WELL_KNOWN_PATH);
    Some(url.to_string())
}

/// Why no server was found for an email address or a domain.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FindError {
    /// The text is neither an email address nor a domain ([`discovery_url`]).
    #[error("`{0}` is not an email address or a domain")]
    NotAnAddress(String),
    /// The domain answered, but names no server: no document, or one without a server URL.
    #[error("no server is named at {url}: {why}")]
    NoServer {
        /// The discovery document's address.
        url: String,
        /// What was there instead.
        why: String,
    },
    /// The domain cannot be reached, or answered with a server error.
    #[error("cannot reach {url}: {why}")]
    Unreachable {
        /// The discovery document's address.
        url: String,
        /// Why.
        why: String,
    },
}

/// The server an email address or a domain names (R-3.8.22): its discovery document, read
/// through `client` (which follows a redirect as the domain's owner may publish one), names the
/// server's URL, returned canonical ([`server_url`]). Whether the app may talk to that server
/// (`https`, or `http` to this device) is the caller's to check, as for any address typed.
///
/// # Errors
/// [`FindError`].
pub fn find_server(client: &Client, text: &str) -> Result<String, FindError> {
    let url = discovery_url(text).ok_or_else(|| FindError::NotAnAddress(text.trim().to_owned()))?;
    let unreachable = |why: String| FindError::Unreachable {
        url: url.clone(),
        why,
    };
    let no_server = |why: String| FindError::NoServer {
        url: url.clone(),
        why,
    };
    let response = client
        .get(&url)
        .send()
        .map_err(|e| unreachable(error_chain(&e)))?;
    let status = response.status();
    if status.is_server_error() {
        return Err(unreachable(format!("the answer was {status}")));
    }
    if !status.is_success() {
        return Err(no_server(format!("the answer was {status}")));
    }
    let mut text = String::new();
    response
        .take(MAX_DISCOVERY_BYTES)
        .read_to_string(&mut text)
        .map_err(|e| no_server(e.to_string()))?;
    let document: Value =
        serde_json::from_str(&text).map_err(|_| no_server("not a discovery document".into()))?;
    let server = document["server"]
        .as_str()
        .ok_or_else(|| no_server("the document names no server".into()))?;
    server_url(server).map_err(|e| no_server(e.to_string()))
}

/// Who may create an account on a server now (R-3.8.20).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SignupMode {
    /// Anyone.
    Open,
    /// Only the first account, which runs the server, is still to be made.
    FirstUser,
    /// Only by invite.
    Invite,
}

/// Who an operator lets sign up (`PUT /server/signup`, R-3.8.23): anyone, or only with an
/// invite. The config file's mode chosen is stored as none, so the file holds again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SignupChoice {
    /// Anyone.
    Open,
    /// Only by invite.
    Invite,
}

/// The limits an account meets on a server (R-3.8.21); `None` is no limit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    /// The vaults an account may own.
    pub vaults_per_account: Option<u32>,
    /// The members a vault may have.
    pub members_per_vault: Option<u32>,
    /// The bytes an account may store for the vaults it owns (R-3.8.21); `None`, also from a
    /// server that doesn't say (older than the storage quota).
    #[serde(default)]
    pub storage_per_account: Option<u64>,
    /// The largest file a vault takes, in bytes.
    pub file_bytes: u64,
}

/// What a server offers (`GET /info`, R-3.8.20), in the server's own shape both ways: the
/// desktop shell hands it to the UI as the web app reads it from its server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerInfo {
    /// The server's name.
    pub name: String,
    /// Its public URL.
    pub url: String,
    /// Who may create an account now.
    pub signup: SignupMode,
    /// The ways to sign in (`password`).
    pub sign_in: Vec<String>,
    /// The limits an account meets there.
    pub limits: Limits,
}

/// An account of the server, as its operator's Server page lists it (`GET /server/accounts`,
/// R-3.8.23).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
pub struct ServerAccount {
    /// The account's id.
    pub id: String,
    /// Its email.
    pub email: String,
    /// When it was made (RFC 3339).
    pub created_at: String,
    /// The vaults it owns as account owner (R-3.8.15).
    pub vaults_owned: u64,
    /// Its devices signed in now.
    pub devices: u64,
    /// When one of its devices was last used (RFC 3339), if ever.
    pub last_used_at: Option<String>,
    /// Whether it is one of the server's operators (R-3.8.23).
    #[serde(default)]
    pub operator: bool,
    /// Whether an operator disabled it (R-3.8.23).
    #[serde(default)]
    pub disabled: bool,
}

#[derive(Deserialize)]
struct Accounts {
    accounts: Vec<ServerAccount>,
}

/// The Server page of a server signed in to (R-3.6.175).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerPage {
    /// This account's id on the server: the row its operator steps down from (R-3.8.23).
    pub user_id: String,
    /// Whether this account is one of the server's operators (its first account until the role
    /// is stored, R-3.8.23).
    pub operator: bool,
    /// Every account, oldest first; empty unless `operator`.
    pub accounts: Vec<ServerAccount>,
    /// The vaults this account owns there as account owner (R-3.8.15).
    pub own_vaults: Vec<ServerVault>,
}

/// A server vault as `GET /vaults` lists it, with its account owner.
#[derive(Deserialize)]
struct ListedVault {
    #[serde(flatten)]
    vault: ServerVault,
    account_owner_id: String,
}

#[derive(Deserialize)]
struct Listed {
    vaults: Vec<ListedVault>,
}

/// A vault imported with its history (`POST /vaults/import`, R-3.8.24).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
pub struct ImportedVault {
    /// The new vault.
    pub vault: ServerVault,
    /// Its head revision.
    pub head: u64,
    /// The old server's revision the history was folded up to, as its older versions were gone
    /// there; 0 when every change came along.
    pub squashed: u64,
}

/// Why an invite was not accepted (R-3.8.8, R-3.8.21).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum InviteRefusal {
    /// It expired.
    Expired,
    /// It was used already or withdrawn, or there is no such invite.
    NotFound,
    /// It is for another email address.
    WrongAccount,
    /// The account is a member of the vault already.
    AlreadyMember,
    /// The vault has as many members as the server allows.
    Quota,
}

impl InviteRefusal {
    /// The refusal a server's problem `code` names, if it is one.
    #[must_use]
    pub fn of(code: &str) -> Option<Self> {
        Some(match code {
            "invite_expired" => Self::Expired,
            "invite_not_found" => Self::NotFound,
            "invite_wrong_account" => Self::WrongAccount,
            "already_member" => Self::AlreadyMember,
            "quota_exceeded" => Self::Quota,
            _ => return None,
        })
    }
}

/// Accepting an invite: the vault joined, or why not (`{"joined": …}` or `{"refused": …}`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum InviteOutcome {
    /// The vault joined.
    Joined(ServerVault),
    /// Why not.
    Refused(InviteRefusal),
}

#[derive(Deserialize)]
struct Joined {
    vault: ServerVault,
}

/// `id` when the server could have made it, so it never leaves its path segment; else the
/// refusal a missing one gets (404 `not_found`).
pub(super) fn path_segment(id: &str, what: &str) -> Result<(), ApiFailure> {
    if !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Ok(());
    }
    Err(ApiFailure::Refused {
        status: 404,
        code: "not_found".to_owned(),
        message: format!("no such {what}"),
        field: None,
        paths: Vec::new(),
    })
}

/// An answer read as `T`; one that isn't is a protocol failure (shared by the invite endpoints).
pub(super) fn decoded<T: for<'de> Deserialize<'de>>(v: Value) -> Result<T, ApiFailure> {
    serde_json::from_value(v).map_err(|e| ApiFailure::Protocol(e.to_string()))
}

impl AccountApi {
    /// `GET /info` (R-3.8.20): what the server offers, with no sign-in. `None` when it doesn't
    /// say: an older server (404) or an answer that is not one (a proxy's page).
    ///
    /// # Errors
    /// As [`super::send_json`], but for a 404.
    pub fn info(&self) -> Result<Option<ServerInfo>, ApiFailure> {
        match self.send(Method::GET, "/info", None, None) {
            Ok(v) => Ok(serde_json::from_value(v).ok()),
            Err(ApiFailure::Refused { status: 404, .. }) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// `POST /invites/accept {token}` (R-3.8.8): joins the vault the invite with `invite` is
    /// for. A refusal the invite explains (expired, used, for another address, a member already,
    /// the vault's member quota) is an [`InviteOutcome::Refused`], not an error.
    ///
    /// # Errors
    /// As [`super::send_json`] for anything else; [`ApiFailure::Protocol`] when the answer has
    /// no vault.
    pub fn accept_invite(&self, token: &str, invite: &str) -> Result<InviteOutcome, ApiFailure> {
        let body = json!({ "token": invite });
        match self.send(Method::POST, "/invites/accept", Some(token), Some(&body)) {
            Ok(v) => decoded::<Joined>(v).map(|j| InviteOutcome::Joined(j.vault)),
            Err(e) => match &e {
                ApiFailure::Refused { code, .. } => {
                    InviteRefusal::of(code).map(InviteOutcome::Refused).ok_or(e)
                }
                _ => Err(e),
            },
        }
    }

    /// The Server page (R-3.6.175): `GET /me` (whether this account is the operator, R-3.8.23),
    /// the vaults it owns (`GET /vaults`, as account owner) and, for the operator, every account
    /// (`GET /server/accounts`).
    ///
    /// # Errors
    /// As [`super::send_json`]; [`ApiFailure::Protocol`] for an answer that is not understood.
    pub fn server_page(&self, token: &str) -> Result<ServerPage, ApiFailure> {
        let me = self.send(Method::GET, "/me", Some(token), None)?;
        let user = me["user"]["id"]
            .as_str()
            .ok_or_else(|| ApiFailure::Protocol("the answer names no user".to_owned()))?;
        let operator = me["operator"].as_bool() == Some(true);
        let listed: Listed = decoded(self.send(Method::GET, "/vaults", Some(token), None)?)?;
        let own_vaults = listed
            .vaults
            .into_iter()
            .filter(|v| v.account_owner_id == user)
            .map(|v| v.vault)
            .collect();
        let accounts = if operator {
            decoded::<Accounts>(self.send(Method::GET, "/server/accounts", Some(token), None)?)?
                .accounts
        } else {
            Vec::new()
        };
        Ok(ServerPage {
            user_id: user.to_owned(),
            operator,
            accounts,
            own_vaults,
        })
    }

    /// For an operator (R-3.8.23): `PUT /server/accounts/{user_id}/operator` makes `user_id` an
    /// operator too; with `operator` false, `DELETE` steps the caller (`user_id` is its own id)
    /// down from the role.
    ///
    /// # Errors
    /// As [`super::send_json`]: 409 `last_operator` for the last operator who can sign in
    /// stepping down, 403 `forbidden` for stepping another operator down, 404 `not_found` for
    /// no such account (or a caller who is no operator).
    pub fn set_operator(
        &self,
        token: &str,
        user_id: &str,
        operator: bool,
    ) -> Result<(), ApiFailure> {
        path_segment(user_id, "account")?;
        let method = if operator {
            Method::PUT
        } else {
            Method::DELETE
        };
        let path = format!("/server/accounts/{user_id}/operator");
        self.send(method, &path, Some(token), None).map(drop)
    }

    /// For an operator (R-3.8.23): `PUT /server/signup {mode}`, who may sign up from now on; the
    /// mode the server then says (`GET /info`'s `signup`).
    ///
    /// # Errors
    /// As [`super::send_json`]: 404 `not_found` for a caller who is no operator;
    /// [`ApiFailure::Protocol`] for an answer that names no mode.
    pub fn set_signup(&self, token: &str, mode: SignupChoice) -> Result<SignupMode, ApiFailure> {
        let body = json!({ "mode": mode });
        let answer = self.send(Method::PUT, "/server/signup", Some(token), Some(&body))?;
        decoded(answer["signup"].clone())
    }

    /// For an operator (R-3.8.23): `PUT /server/accounts/{user_id}/disabled` disables another
    /// account (it can't sign in, its devices and agent tokens are refused; nothing is removed);
    /// with `disabled` false, `DELETE` enables it again.
    ///
    /// # Errors
    /// As [`super::send_json`]: 403 `forbidden` for the caller's own account, 409
    /// `last_operator` for the last operator who can sign in, 404 `not_found` for no such
    /// account.
    pub fn set_account_disabled(
        &self,
        token: &str,
        user_id: &str,
        disabled: bool,
    ) -> Result<(), ApiFailure> {
        path_segment(user_id, "account")?;
        let method = if disabled {
            Method::PUT
        } else {
            Method::DELETE
        };
        let path = format!("/server/accounts/{user_id}/disabled");
        self.send(method, &path, Some(token), None).map(drop)
    }

    /// For an operator (R-3.8.23): `DELETE /server/accounts/{user_id}` removes another account
    /// with its devices, agent tokens, memberships and the invites it sent.
    ///
    /// # Errors
    /// As [`super::send_json`]: 409 `account_owner` while it is the account owner of a vault,
    /// 403 `forbidden` for the caller's own, 404 `not_found` for no such account.
    pub fn remove_account(&self, token: &str, user_id: &str) -> Result<(), ApiFailure> {
        path_segment(user_id, "account")?;
        let path = format!("/server/accounts/{user_id}");
        self.send(Method::DELETE, &path, Some(token), None)
            .map(drop)
    }

    /// `GET /vaults/{id}/export` (R-3.8.24): the vault's history archive, as the answer to read
    /// it from, so it is streamed where it goes and never held whole.
    ///
    /// # Errors
    /// As [`super::send_json`]: 404 for a vault the account can't read (or an id the server
    /// could not have made).
    pub fn export_vault(&self, token: &str, vault_id: &str) -> Result<Response, ApiFailure> {
        path_segment(vault_id, "vault")?;
        let url = format!("{}/vaults/{vault_id}/export", self.server());
        super::api::sent(self.client().get(url).bearer_auth(token))
    }

    /// `POST /vaults/import?name=` (R-3.8.24): `archive` as a new vault of this account, named
    /// `name` or as the archive says, waiting up to [`IMPORT_TIMEOUT`] for it.
    ///
    /// # Errors
    /// As [`super::send_json`]: 422 `invalid_archive` or `archive_incomplete` (with the files it
    /// lacks in `paths`), 403 `quota_exceeded`, 413 `payload_too_large`;
    /// [`ApiFailure::Protocol`] when the answer is not the vault.
    pub fn import_vault(
        &self,
        token: &str,
        archive: Body,
        name: Option<&str>,
    ) -> Result<ImportedVault, ApiFailure> {
        let mut url = reqwest::Url::parse(&format!("{}/vaults/import", self.server()))
            .map_err(|e| ApiFailure::Protocol(e.to_string()))?;
        if let Some(name) = name {
            url.query_pairs_mut().append_pair("name", name);
        }
        let request = self
            .client()
            .post(url)
            .bearer_auth(token)
            .header(reqwest::header::CONTENT_TYPE, "application/x-ndjson")
            .timeout(IMPORT_TIMEOUT)
            .body(archive);
        let answer: Value = super::api::sent(request)?.json().unwrap_or(Value::Null);
        decoded(answer)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use proptest::prelude::*;

    use super::*;

    /// R-3.4.33, R-3.8.22: a password goes over `https`, or over `http` to this device only, and
    /// never to a URL carrying user info, a query or a fragment.
    #[test]
    fn r_3_4_33_a_password_goes_over_https_or_to_this_device_only() {
        for url in [
            "https://sync.example.org",
            "https://sync.example.org:8443/",
            "http://localhost:8080",
            "http://LOCALHOST",
            "http://127.0.0.1:1",
            "http://0x7f.0.0.1:1",
            "http://[::1]:2",
            "http://[0:0:0:0:0:0:0:1]:2",
        ] {
            assert!(password_may_go_to(url), "{url}");
        }
        for url in [
            "http://sync.example.org",
            "http://10.0.0.2",
            "http://localhost.example.org",
            "https://ann@sync.example.org",
            "https://ann:pw@sync.example.org",
            "https://sync.example.org/?a=b",
            "https://sync.example.org/#x",
            "http://localhost:8080/?a=b",
            "ftp://x",
            "file:///tmp",
            "nonsense",
            "",
        ] {
            assert!(!password_may_go_to(url), "{url}");
        }
        assert!(is_this_device("localhost") && is_this_device("[::1]"));
        assert!(!is_this_device("::1") && !is_this_device("127.0.0.2"));
    }

    /// R-3.4.33: a refusal names the part of the rule that refused, so no caller has to work it
    /// out again from the URL's text.
    #[test]
    fn r_3_4_33_a_refusal_says_why() {
        use PasswordRefusal::{NotAUrl, NotPlain, PlainHttp};
        for (url, why) in [
            ("https://sync.example.org", None),
            ("http://localhost:8080", None),
            ("http://sync.example.org", Some(PlainHttp)),
            ("http://10.0.0.2:1", Some(PlainHttp)),
            ("https://ann@sync.example.org", Some(NotPlain)),
            ("https://sync.example.org/?a=b", Some(NotPlain)),
            ("https://sync.example.org/#x", Some(NotPlain)),
            ("http://sync.example.org/?a=b", Some(NotPlain)),
            ("https://sync.example.org:99999", Some(NotAUrl)),
            ("https://sync example.org", Some(NotAUrl)),
            ("ftp://x", Some(NotAUrl)),
            ("file:///tmp", Some(NotAUrl)),
            ("nonsense", Some(NotAUrl)),
            ("", Some(NotAUrl)),
        ] {
            assert_eq!(password_refusal(url), why, "{url}");
            assert_eq!(password_may_go_to(url), why.is_none(), "{url}");
        }
    }

    /// R-3.8.22: an email address names its domain's document; a domain its own; this device is
    /// asked over `http`, everything else over `https`.
    #[test]
    fn r_3_8_22_an_email_or_a_domain_names_where_its_server_is_published() {
        let wk = |s: &str| discovery_url(s);
        let at = |s: &str| Some(format!("{s}{WELL_KNOWN_PATH}"));
        assert_eq!(wk("ann@example.com"), at("https://example.com"));
        assert_eq!(wk("  Ann.Lee+x@Example.COM "), at("https://example.com"));
        assert_eq!(wk("example.com"), at("https://example.com"));
        assert_eq!(
            wk("sync.example.com:8443"),
            at("https://sync.example.com:8443")
        );
        assert_eq!(wk("a@b@example.org"), at("https://example.org"));
        assert_eq!(wk("localhost:8080"), at("http://localhost:8080"));
        assert_eq!(wk("me@127.0.0.1:3000"), at("http://127.0.0.1:3000"));
        assert_eq!(wk("[::1]:3000"), at("http://[::1]:3000"));
        // Every spelling of this device is this device.
        assert_eq!(wk("0x7f.0.0.1:9"), at("http://127.0.0.1:9"));
        // International domains are asked by their ASCII form.
        assert_eq!(wk("bücher.example"), at("https://xn--bcher-kva.example"));
        for not in [
            "",
            "   ",
            "https://sync.example.com",
            "http://example.com",
            "@example.com",
            "ann@",
            "ann example.com",
            "example.com/allmend",
            "example.com?x",
            "example.com#x",
            "user:pw@",
            "example.com:port",
            "example.com:99999",
        ] {
            assert_eq!(wk(not), None, "{not:?}");
        }
    }

    #[test]
    fn r_3_8_8_invite_refusals_are_named_by_the_server_s_codes() {
        assert_eq!(
            InviteRefusal::of("invite_expired"),
            Some(InviteRefusal::Expired)
        );
        assert_eq!(
            InviteRefusal::of("invite_not_found"),
            Some(InviteRefusal::NotFound)
        );
        assert_eq!(
            InviteRefusal::of("invite_wrong_account"),
            Some(InviteRefusal::WrongAccount)
        );
        assert_eq!(
            InviteRefusal::of("already_member"),
            Some(InviteRefusal::AlreadyMember)
        );
        assert_eq!(
            InviteRefusal::of("quota_exceeded"),
            Some(InviteRefusal::Quota)
        );
        assert_eq!(InviteRefusal::of("forbidden"), None);
        let joined = InviteOutcome::Joined(ServerVault {
            id: "v".to_owned(),
            name: "Team".to_owned(),
            role: "editor".to_owned(),
        });
        assert_eq!(
            serde_json::to_value(joined).unwrap(),
            json!({"joined": {"id": "v", "name": "Team", "role": "editor"}})
        );
        assert_eq!(
            serde_json::to_value(InviteOutcome::Refused(InviteRefusal::WrongAccount)).unwrap(),
            json!({"refused": "wrongAccount"})
        );
    }

    /// R-3.8.20: `GET /info` crosses to the UI in the server's own shape.
    #[test]
    fn r_3_8_20_server_info_keeps_the_server_s_shape() {
        let raw = json!({
            "name": "Home", "url": "https://sync.example.com", "signup": "first-user",
            "sign_in": ["password"],
            "limits": {"vaults_per_account": 2, "members_per_vault": null,
                       "storage_per_account": 1_073_741_824_u64, "file_bytes": 33_554_432}
        });
        let info: ServerInfo = serde_json::from_value(raw.clone()).unwrap();
        assert_eq!(info.signup, SignupMode::FirstUser);
        assert_eq!(info.limits.storage_per_account, Some(1 << 30));
        assert_eq!(serde_json::to_value(&info).unwrap(), raw);
        // A server older than the storage quota says none, which is no limit.
        let mut older = raw;
        older["limits"]
            .as_object_mut()
            .unwrap()
            .remove("storage_per_account");
        let info: ServerInfo = serde_json::from_value(older).unwrap();
        assert_eq!(info.limits.storage_per_account, None);
    }

    /// R-3.8.23: an account crosses to the UI with whether it is an operator and disabled, in
    /// the UI's names; the sign-up choice goes to the server in its own.
    #[test]
    fn r_3_8_23_an_account_says_whether_it_is_an_operator_or_disabled() {
        let raw = json!({
            "id": "u1", "email": "ann@example.org", "created_at": "2026-12-25T10:00:00Z",
            "operator": true, "disabled": false, "vaults_owned": 2, "devices": 1,
            "last_used_at": null
        });
        let account: ServerAccount = serde_json::from_value(raw).unwrap();
        assert!(account.operator && !account.disabled);
        assert_eq!(
            serde_json::to_value(&account).unwrap(),
            json!({
                "id": "u1", "email": "ann@example.org", "createdAt": "2026-12-25T10:00:00Z",
                "vaultsOwned": 2, "devices": 1, "lastUsedAt": null,
                "operator": true, "disabled": false
            })
        );
        let page = ServerPage {
            user_id: "u1".to_owned(),
            operator: true,
            accounts: vec![account],
            own_vaults: Vec::new(),
        };
        let page = serde_json::to_value(page).unwrap();
        assert_eq!(page["userId"], "u1");
        assert_eq!(serde_json::to_value(SignupChoice::Open).unwrap(), "open");
        assert_eq!(
            serde_json::to_value(SignupChoice::Invite).unwrap(),
            "invite"
        );
    }

    /// R-3.8.23: an account id the server could not have made is refused before any request,
    /// as the server's 404 for no such account.
    #[test]
    fn r_3_8_23_an_operator_s_change_names_only_an_id_the_server_could_make() {
        // Nothing listens there: a request sent would be `Offline`, not refused.
        let api = AccountApi::new("http://127.0.0.1:9", Client::new());
        for bad in ["", "../x", "a/b", "a?b"] {
            for refused in [
                api.set_operator("t", bad, true).unwrap_err(),
                api.set_account_disabled("t", bad, true).unwrap_err(),
                api.remove_account("t", bad).unwrap_err(),
            ] {
                assert!(
                    matches!(refused, ApiFailure::Refused { status: 404, .. }),
                    "{bad}: {refused:?}"
                );
            }
        }
    }

    #[test]
    fn r_3_8_24_only_an_id_the_server_could_make_reaches_a_path() {
        assert!(path_segment("v_1-a", "vault").is_ok());
        for bad in ["", "../x", "a/b", "a?b", "a b", "%2e"] {
            let refused = path_segment(bad, "vault").unwrap_err();
            assert!(
                matches!(refused, ApiFailure::Refused { status: 404, .. }),
                "{bad}"
            );
        }
    }

    /// A valid host label. A label starting `xn--` must be valid punycode (RFC 5890 §2.3.2.1),
    /// which a random one almost never is, so those are left out here and pinned separately
    /// ([`r_3_8_22_a_broken_punycode_label_is_not_a_domain`]).
    fn label() -> impl Strategy<Value = String> {
        "[a-z0-9]([a-z0-9-]{0,10}[a-z0-9])?"
            .prop_filter("not an A-label", |l| !l.starts_with("xn--"))
    }

    /// R-3.8.22: a domain with a label that claims punycode but isn't (`xn--a`) has no address to
    /// ask, by itself or in an email address.
    #[test]
    fn r_3_8_22_a_broken_punycode_label_is_not_a_domain() {
        assert_eq!(discovery_url("xn--a.example"), None);
        assert_eq!(discovery_url("a@xn--a.example"), None);
        assert_eq!(
            discovery_url("xn--bcher-kva.example").as_deref(),
            Some("https://xn--bcher-kva.example/.well-known/allmend")
        );
    }

    fn domain() -> impl Strategy<Value = String> {
        (
            prop::collection::vec(label(), 1..4),
            prop::option::of(1u16..),
        )
            .prop_map(|(labels, port)| {
                let host = format!("{}.example", labels.join("."));
                port.map_or(host.clone(), |p| format!("{host}:{p}"))
            })
    }

    proptest! {
        /// R-3.8.22: any text gives a document address on the domain asked, or none; never a
        /// panic.
        #[test]
        fn r_3_8_22_any_text_gives_a_document_address_or_none(text in "\\PC{0,40}") {
            if let Some(url) = discovery_url(&text) {
                let parsed = reqwest::Url::parse(&url).unwrap();
                prop_assert_eq!(parsed.path(), WELL_KNOWN_PATH);
                prop_assert!(parsed.query().is_none() && parsed.fragment().is_none());
                prop_assert!(parsed.username().is_empty() && parsed.password().is_none());
                prop_assert!(matches!(parsed.scheme(), "https" | "http"));
                prop_assert!(!text.contains("://"));
            }
        }

        /// R-3.8.22: an email address finds what its domain finds, whatever its local part and
        /// the letters' case.
        #[test]
        fn r_3_8_22_an_email_finds_what_its_domain_finds(
            local in "[A-Za-z0-9._+-]{1,16}",
            domain in domain(),
        ) {
            let by_domain = discovery_url(&domain);
            prop_assert!(by_domain.is_some());
            prop_assert_eq!(&discovery_url(&format!("{local}@{domain}")), &by_domain);
            prop_assert_eq!(&discovery_url(&domain.to_uppercase()), &by_domain);
            prop_assert!(by_domain.unwrap().starts_with("https://"));
        }
    }
}
