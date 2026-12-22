// SPDX-License-Identifier: AGPL-3.0-or-later
//! The OAuth 2.1 endpoints for remote MCP (MCP authorization spec 2026-07-28; docs/SPEC.md 3.11):
//! authorization server metadata (RFC 8414), protected resource metadata (RFC 9728), dynamic
//! client registration (RFC 7591), the authorization endpoint (sign-in, then consent) and the
//! token endpoint. OAuth errors use OAuth's own JSON shape (`{error, error_description}`), not
//! problem+json, because clients expect it.

use std::fmt::Write as _;
use std::net::SocketAddr;

use axum::body::Bytes;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use std::collections::HashMap;

use super::extract::{Query, RawBody, valid_display_name};
use super::{ApiError, AppState, client_ip};
use crate::authz::{self, Action, AgentRole, Decision, Subject};
use crate::catalogue::{self, Messages};
use crate::db::{Code, CodeRefusal, Consent, NewAgentToken, OAuthClient, StoreError};
use crate::oauth::{self, html_escape};
use crate::token::{self, TokenKind};

/// `GET /.well-known/oauth-authorization-server` (RFC 8414).
pub(super) async fn server_metadata(State(state): State<AppState>) -> impl IntoResponse {
    let issuer = oauth::issuer(&state.inner.public_url);
    axum::Json(serde_json::json!({
        "issuer": issuer,
        "authorization_endpoint": format!("{issuer}/oauth/authorize"),
        "token_endpoint": format!("{issuer}/oauth/token"),
        "registration_endpoint": format!("{issuer}/oauth/register"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none"],
        "scopes_supported": [oauth::SCOPE_READ, oauth::SCOPE_WRITE],
        "authorization_response_iss_parameter_supported": true,
    }))
}

/// `GET /.well-known/oauth-protected-resource[/mcp]` (RFC 9728).
pub(super) async fn resource_metadata(State(state): State<AppState>) -> impl IntoResponse {
    axum::Json(serde_json::json!({
        "resource": oauth::resource(&state.inner.public_url),
        "authorization_servers": [oauth::issuer(&state.inner.public_url)],
        "scopes_supported": [oauth::SCOPE_READ, oauth::SCOPE_WRITE],
        "bearer_methods_supported": ["header"],
    }))
}

/// An OAuth error response (`{error, error_description}`), never cached.
fn oauth_error(status: StatusCode, error: &str, description: &str) -> Response {
    tracing::debug!(error, "oauth request refused");
    let mut response = (
        status,
        axum::Json(serde_json::json!({ "error": error, "error_description": description })),
    )
        .into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// The OAuth error shape for a failure that is not the request's fault (a rate limit, a failed
/// dependency, a bug), on the endpoints an OAuth client reads (`{error, error_description}`,
/// not problem+json). The failure is logged as every API failure is (once, at error level for a
/// real failure), and a rate limit keeps its `Retry-After`.
fn oauth_failure(e: ApiError) -> Response {
    let status = e.status();
    let error = oauth_failure_code(status);
    let description = if status == StatusCode::TOO_MANY_REQUESTS {
        "too many requests; retry later"
    } else if error == "temporarily_unavailable" {
        "the server is temporarily unavailable; retry later"
    } else {
        "the server could not handle the request"
    };
    let problem = e.into_response();
    let mut response = oauth_error(status, error, description);
    if let Some(retry) = problem.headers().get(header::RETRY_AFTER) {
        response
            .headers_mut()
            .insert(header::RETRY_AFTER, retry.clone());
    }
    response
}

/// The OAuth error code for a failure with `status`.
fn oauth_failure_code(status: StatusCode) -> &'static str {
    match status {
        StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE => {
            "temporarily_unavailable"
        }
        s if s.is_server_error() => "server_error",
        _ => "invalid_request",
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct RegisterRequest {
    #[serde(default)]
    client_name: Option<String>,
    #[serde(default)]
    redirect_uris: Vec<String>,
    #[serde(default)]
    token_endpoint_auth_method: Option<String>,
    #[serde(default)]
    grant_types: Option<Vec<String>>,
    #[serde(default)]
    response_types: Option<Vec<String>>,
}

/// `POST /oauth/register` (RFC 7591): registers a public client with exact redirect URIs. Every
/// error, a rate limit or a failed database included, is in OAuth's shape.
pub(super) async fn register(
    state: State<AppState>,
    peer: ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Result<RawBody, ApiError>,
) -> Response {
    register_client(state, peer, headers, body)
        .await
        .unwrap_or_else(oauth_failure)
}

async fn register_client(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Result<RawBody, ApiError>,
) -> Result<Response, ApiError> {
    AppState::limit(
        &state.inner.limits.oauth_register,
        &format!("register:{}", client_ip(&state, peer, &headers)),
    )
    .await?;
    // A body over the limit is answered in OAuth's shape too (oauth_failure), not axum's text.
    let RawBody(body) = body?;
    let Ok(request) = serde_json::from_slice::<RegisterRequest>(&body) else {
        return Ok(oauth_error(
            StatusCode::BAD_REQUEST,
            "invalid_client_metadata",
            "the body is not client metadata",
        ));
    };
    let uris = &request.redirect_uris;
    if uris.is_empty()
        || uris.len() > oauth::MAX_REDIRECT_URIS
        || !uris.iter().all(|u| oauth::valid_redirect_uri(u))
    {
        return Ok(oauth_error(
            StatusCode::BAD_REQUEST,
            "invalid_redirect_uri",
            "1 to 10 redirect URIs, each https:// or http:// to a loopback address, without a fragment",
        ));
    }
    let public = request
        .token_endpoint_auth_method
        .as_deref()
        .is_none_or(|m| m == "none");
    let grants_ok = request.grant_types.as_ref().is_none_or(|g| {
        g.iter()
            .all(|t| t == "authorization_code" || t == "refresh_token")
    });
    let responses_ok = request
        .response_types
        .as_ref()
        .is_none_or(|r| r.iter().all(|t| t == "code"));
    if !(public && grants_ok && responses_ok) {
        return Ok(oauth_error(
            StatusCode::BAD_REQUEST,
            "invalid_client_metadata",
            "only public clients (auth method none) with authorization_code and refresh_token",
        ));
    }
    let name = request
        .client_name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or("MCP client");
    if !valid_display_name(name) {
        return Ok(oauth_error(
            StatusCode::BAD_REQUEST,
            "invalid_client_metadata",
            "client_name: at most 100 characters",
        ));
    }
    let client = state.db().register_client(name, uris, state.now()).await?;
    let body = serde_json::json!({
        "client_id": client.id,
        "client_id_issued_at": client.created_at,
        "client_name": client.name,
        "redirect_uris": client.redirect_uris,
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
    });
    Ok((StatusCode::CREATED, axum::Json(body)).into_response())
}

/// A checked authorization request.
struct Authorize {
    client: OAuthClient,
    redirect_uri: String,
    state: Option<String>,
    code_challenge: String,
    scope: String,
    max_role: AgentRole,
}

/// How an authorization request failed: on an error page (the client or redirect URI cannot be
/// trusted, so nothing is redirected), or back to the client.
enum Refusal {
    Page,
    Redirect(Response),
}

/// Checks an authorization request's parameters (the same on the sign-in GET and POST).
async fn check_authorize(
    state: &AppState,
    params: &HashMap<String, String>,
) -> Result<Result<Authorize, Refusal>, ApiError> {
    let get = |k: &str| params.get(k).map(String::as_str).filter(|v| !v.is_empty());
    let Some(client) = (match get("client_id") {
        Some(id) => state.db().oauth_client(id).await?,
        None => None,
    }) else {
        return Ok(Err(Refusal::Page));
    };
    let redirect_uri = match get("redirect_uri") {
        Some(uri) if client.redirect_uris.iter().any(|r| r == uri) => uri.to_owned(),
        None if client.redirect_uris.len() == 1 => client.redirect_uris[0].clone(),
        _ => return Ok(Err(Refusal::Page)),
    };
    let client_state = get("state").map(str::to_owned);
    let back = |error: &str| {
        Refusal::Redirect(redirect_to(
            state,
            &redirect_uri,
            &[("error", error)],
            client_state.as_deref(),
        ))
    };
    if get("response_type") != Some("code") {
        return Ok(Err(back("unsupported_response_type")));
    }
    let challenge = get("code_challenge").filter(|c| oauth::valid_challenge(c));
    let (Some(challenge), Some("S256")) = (challenge, get("code_challenge_method")) else {
        return Ok(Err(back("invalid_request")));
    };
    if !get("resource").is_some_and(|r| oauth::is_our_resource(&state.inner.public_url, r)) {
        return Ok(Err(back("invalid_target")));
    }
    let scope = get("scope").unwrap_or(oauth::SCOPE_READ).to_owned();
    let Some(max_role) = oauth::role_for_scope(&scope) else {
        return Ok(Err(back("invalid_scope")));
    };
    Ok(Ok(Authorize {
        client,
        redirect_uri,
        state: client_state,
        code_challenge: challenge.to_owned(),
        scope,
        max_role,
    }))
}

/// A 303 redirect to the client with `params`, its `state` and our `iss` (RFC 9207).
fn redirect_to(
    state: &AppState,
    redirect_uri: &str,
    params: &[(&str, &str)],
    client_state: Option<&str>,
) -> Response {
    let issuer = oauth::issuer(&state.inner.public_url);
    let mut all: Vec<(&str, &str)> = params.to_vec();
    if let Some(s) = client_state {
        all.push(("state", s));
    }
    all.push(("iss", &issuer));
    let location = oauth::with_query(redirect_uri, &all);
    let mut response = StatusCode::SEE_OTHER.into_response();
    if let Ok(value) = HeaderValue::from_str(&location) {
        response.headers_mut().insert(header::LOCATION, value);
    }
    response
}

/// An HTML page with the strict headers: no scripts or styles, no framing, not cached, forms
/// only to us and (for the redirect after consent) the client's redirect origin.
fn page(
    status: StatusCode,
    m: &Messages,
    title: &str,
    body: &str,
    redirect_uri: Option<&str>,
) -> Response {
    let html = format!(
        "<!doctype html>\n<html lang=\"{}\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <title>{title}</title></head><body><main><h1>{title}</h1>{body}</main></body></html>\n",
        html_escape(m.lang())
    );
    let origin = redirect_uri
        .and_then(|u| {
            u.split_once("://")
                .map(|(scheme, rest)| (scheme, rest.split(['/', '?']).next().unwrap_or("")))
        })
        .map_or_else(String::new, |(scheme, authority)| {
            format!(" {scheme}://{authority}")
        });
    let csp = format!(
        "default-src 'none'; form-action 'self'{origin}; frame-ancestors 'none'; base-uri 'none'"
    );
    let mut response = (status, html).into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    if let Ok(value) = HeaderValue::from_str(&csp) {
        headers.insert(header::CONTENT_SECURITY_POLICY, value);
    }
    response
}

fn messages(headers: &HeaderMap) -> &'static Messages {
    catalogue::for_accept_language(
        headers
            .get(header::ACCEPT_LANGUAGE)
            .and_then(|v| v.to_str().ok()),
    )
}

fn error_page(m: &Messages) -> Response {
    page(
        StatusCode::BAD_REQUEST,
        m,
        &html_escape(&m.text("error_title", &[])),
        &format!("<p>{}</p>", html_escape(&m.text("error_body", &[]))),
        None,
    )
}

/// Where the client sends the user back, and the loopback warning when that is this machine
/// (R-3.11.4): shown on the sign-in and the consent page alike.
fn redirect_notices(m: &Messages, request: &Authorize) -> String {
    let host = html_escape(&oauth::redirect_host(&request.redirect_uri));
    let mut out = format!("<p>{}</p>", m.text("redirect_notice", &[("host", &host)]));
    if oauth::is_loopback(&request.redirect_uri) {
        let _ = write!(
            out,
            "<p><strong>{}</strong></p>",
            m.text("loopback_warning", &[("host", &host)])
        );
    }
    out
}

/// The sign-in page, carrying the authorization request in hidden fields.
fn sign_in_page(
    m: &Messages,
    request: &Authorize,
    params: &HashMap<String, String>,
    failed: bool,
) -> Response {
    let client = html_escape(&request.client.name);
    let mut body = format!(
        "<p>{}</p>{}",
        m.text("sign_in_intro", &[("client", &client)]),
        redirect_notices(m, request)
    );
    if failed {
        let _ = write!(
            body,
            "<p role=\"alert\">{}</p>",
            html_escape(&m.text("sign_in_failed", &[]))
        );
    }
    body.push_str("<form method=\"post\" action=\"/oauth/authorize\">");
    for key in [
        "response_type",
        "client_id",
        "redirect_uri",
        "state",
        "code_challenge",
        "code_challenge_method",
        "scope",
        "resource",
    ] {
        if let Some(v) = params.get(key) {
            let _ = write!(
                body,
                "<input type=\"hidden\" name=\"{key}\" value=\"{}\">",
                html_escape(v)
            );
        }
    }
    let _ = write!(
        body,
        "<p><label>{} <input type=\"email\" name=\"email\" autocomplete=\"username\" required></label></p>\
         <p><label>{} <input type=\"password\" name=\"password\" autocomplete=\"current-password\" required></label></p>\
         <p><button type=\"submit\">{}</button></p></form>",
        html_escape(&m.text("email", &[])),
        html_escape(&m.text("password", &[])),
        html_escape(&m.text("sign_in", &[])),
    );
    let title = html_escape(&m.text("sign_in_title", &[("client", &request.client.name)]));
    let status = if failed {
        StatusCode::UNAUTHORIZED
    } else {
        StatusCode::OK
    };
    // The form's errors redirect to the client (R-3.11.3), which form-action must allow.
    page(status, m, &title, &body, Some(&request.redirect_uri))
}

/// `GET /oauth/authorize`: checks the request and shows the sign-in page.
pub(super) async fn authorize(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Response, ApiError> {
    let m = messages(&headers);
    Ok(match check_authorize(&state, &params).await? {
        Ok(request) => sign_in_page(m, &request, &params, false),
        Err(Refusal::Page) => error_page(m),
        Err(Refusal::Redirect(r)) => r,
    })
}

/// `POST /oauth/authorize` (form: the request plus `email`, `password`): signs the user in and
/// shows the consent page.
pub(super) async fn sign_in(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let m = messages(&headers);
    let pairs = oauth::parse_form(&String::from_utf8_lossy(&body));
    let params: HashMap<String, String> = pairs.into_iter().collect();
    let request = match check_authorize(&state, &params).await? {
        Ok(r) => r,
        Err(Refusal::Page) => return Ok(error_page(m)),
        Err(Refusal::Redirect(r)) => return Ok(r),
    };
    // The client and its redirect URI are known: every later error goes back to it (R-3.11.3).
    match sign_in_known(&state, peer, &headers, m, &request, &params).await {
        Ok(response) => Ok(response),
        Err(e) => {
            let error = oauth_failure_code(e.status());
            // Logged as every API failure is; the body is not shown.
            drop(e.into_response());
            Ok(redirect_to(
                &state,
                &request.redirect_uri,
                &[("error", error)],
                request.state.as_deref(),
            ))
        }
    }
}

async fn sign_in_known(
    state: &AppState,
    peer: SocketAddr,
    headers: &HeaderMap,
    m: &Messages,
    request: &Authorize,
    params: &HashMap<String, String>,
) -> Result<Response, ApiError> {
    let ip = client_ip(state, peer, headers);
    let user = super::accounts::authenticate_password(
        state,
        &ip,
        params.get("email").map_or("", String::as_str),
        params.get("password").cloned().unwrap_or_default(),
    )
    .await?;
    let Some(user) = user else {
        return Ok(sign_in_page(m, request, params, true));
    };
    let consent = Consent {
        client_id: request.client.id.clone(),
        user_id: user.id.clone(),
        redirect_uri: request.redirect_uri.clone(),
        state: request.state.clone(),
        code_challenge: request.code_challenge.clone(),
        scope: request.scope.clone(),
    };
    let ticket = state
        .db()
        .create_consent(&consent, state.now() + oauth::CONSENT_TTL)
        .await?;
    // The vaults the user may create a token for (R-2.4).
    let vaults = state.db().list_vaults(&user.id).await?;
    let grantable: Vec<_> = vaults
        .iter()
        .filter(|v| {
            let subject = Subject::User {
                id: user.id.clone(),
                role: Some(v.role),
            };
            authz::decide(&subject, &Action::CreateAgentToken(AgentRole::Viewer)) == Decision::Allow
        })
        .collect();
    Ok(consent_page(m, request, ticket.expose(), &grantable))
}

/// The consent page: the vaults the user may grant, the access, allow or deny.
fn consent_page(
    m: &Messages,
    request: &Authorize,
    ticket: &str,
    grantable: &[&crate::db::VaultWithRole],
) -> Response {
    let client = html_escape(&request.client.name);
    let mut body = format!(
        "<p>{}</p>{}<form method=\"post\" action=\"/oauth/consent\"><input type=\"hidden\" name=\"ticket\" value=\"{}\">",
        m.text("consent_intro", &[("client", &client)]),
        redirect_notices(m, request),
        html_escape(ticket),
    );
    let _ = write!(
        body,
        "<fieldset><legend>{}</legend>",
        html_escape(&m.text("vaults", &[]))
    );
    if grantable.is_empty() {
        let _ = write!(body, "<p>{}</p>", html_escape(&m.text("no_vaults", &[])));
    }
    for v in grantable {
        let _ = write!(
            body,
            "<p><label><input type=\"checkbox\" name=\"vault\" value=\"{}\"> {}</label></p>",
            html_escape(v.vault.id.as_str()),
            html_escape(&v.vault.name)
        );
    }
    let _ = write!(
        body,
        "</fieldset><fieldset><legend>{}</legend><p><label><input type=\"radio\" name=\"role\" value=\"viewer\" checked> {}</label></p>",
        html_escape(&m.text("access", &[])),
        html_escape(&m.text("read_only", &[]))
    );
    if request.max_role == AgentRole::Editor {
        let _ = write!(
            body,
            "<p><label><input type=\"radio\" name=\"role\" value=\"editor\"> {}</label></p>",
            html_escape(&m.text("read_write", &[]))
        );
    }
    let _ = write!(
        body,
        "</fieldset><p><button type=\"submit\" name=\"decision\" value=\"allow\">{}</button> \
         <button type=\"submit\" name=\"decision\" value=\"deny\">{}</button></p></form>",
        html_escape(&m.text("allow", &[])),
        html_escape(&m.text("deny", &[]))
    );
    let title = html_escape(&m.text("consent_title", &[("client", &request.client.name)]));
    page(
        StatusCode::OK,
        m,
        &title,
        &body,
        Some(&request.redirect_uri),
    )
}

/// `POST /oauth/consent` (form: `ticket`, `decision`, `vault`…, `role`): on allow, issues a code
/// for the chosen vaults and role and sends the user back to the client (R-3.11.4).
pub(super) async fn consent(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let m = messages(&headers);
    let pairs = oauth::parse_form(&String::from_utf8_lossy(&body));
    let ticket = oauth::form_value(&pairs, "ticket").and_then(|t| match token::parse(t) {
        Ok((TokenKind::OAuthConsent, hash)) => Some(hash),
        _ => None,
    });
    let consent = match ticket {
        Some(hash) => state.db().take_consent(&hash, state.now()).await?,
        None => None,
    };
    let Some(consent) = consent else {
        return Ok(page(
            StatusCode::BAD_REQUEST,
            m,
            &html_escape(&m.text("expired", &[])),
            "",
            None,
        ));
    };
    let back = |params: &[(&str, &str)]| {
        redirect_to(
            &state,
            &consent.redirect_uri,
            params,
            consent.state.as_deref(),
        )
    };
    let max_role = oauth::role_for_scope(&consent.scope).unwrap_or(AgentRole::Viewer);
    let role = match oauth::form_value(&pairs, "role") {
        Some("editor") if max_role == AgentRole::Editor => AgentRole::Editor,
        Some("viewer") | None => AgentRole::Viewer,
        _ => return Ok(back(&[("error", "invalid_scope")])),
    };
    let vault_ids: Vec<_> = pairs
        .iter()
        .filter(|(k, _)| k == "vault")
        .filter_map(|(_, v)| crate::ids::VaultId::parse(v))
        .collect();
    if oauth::form_value(&pairs, "decision") != Some("allow")
        || vault_ids.is_empty()
        || vault_ids.len() > super::agent_tokens::MAX_VAULTS
    {
        return Ok(back(&[("error", "access_denied")]));
    }
    // The user's role in each vault is checked now and again when the code is exchanged.
    for vault in &vault_ids {
        let role_now = state.db().vault_role(&consent.user_id, vault).await?;
        let subject = Subject::User {
            id: consent.user_id.clone(),
            role: role_now,
        };
        if authz::decide(&subject, &Action::CreateAgentToken(role)) != Decision::Allow {
            return Ok(back(&[("error", "access_denied")]));
        }
    }
    let code = Code {
        client_id: consent.client_id.clone(),
        user_id: consent.user_id.clone(),
        redirect_uri: consent.redirect_uri.clone(),
        code_challenge: consent.code_challenge.clone(),
        role,
        vault_ids,
    };
    let secret = state
        .db()
        .create_code(&code, state.now() + oauth::CODE_TTL)
        .await?;
    Ok(back(&[("code", secret.expose())]))
}

fn token_response(access: &str, refresh: &str, role: AgentRole) -> Response {
    let mut response = axum::Json(serde_json::json!({
        "access_token": access,
        "token_type": "Bearer",
        "expires_in": oauth::ACCESS_TTL,
        "refresh_token": refresh,
        "scope": oauth::scope_for_role(role),
    }))
    .into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// `POST /oauth/token` (form): `authorization_code` with PKCE, or `refresh_token` (rotated).
/// Every error, a rate limit or a failed database included, is in OAuth's shape.
pub(super) async fn token(
    state: State<AppState>,
    peer: ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Result<RawBody, ApiError>,
) -> Response {
    issue_token(state, peer, headers, body)
        .await
        .unwrap_or_else(oauth_failure)
}

async fn issue_token(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Result<RawBody, ApiError>,
) -> Result<Response, ApiError> {
    AppState::limit(
        &state.inner.limits.oauth_token,
        &format!("token:{}", client_ip(&state, peer, &headers)),
    )
    .await?;
    let RawBody(body) = body?;
    let pairs = oauth::parse_form(&String::from_utf8_lossy(&body));
    let get = |k: &str| oauth::form_value(&pairs, k).filter(|v| !v.is_empty());
    let bad = |error: &str, description: &str| {
        Ok(oauth_error(StatusCode::BAD_REQUEST, error, description))
    };
    let Some(client) = (match get("client_id") {
        Some(id) => state.db().oauth_client(id).await?,
        None => None,
    }) else {
        return Ok(oauth_error(
            StatusCode::UNAUTHORIZED,
            "invalid_client",
            "unknown client_id",
        ));
    };
    if get("resource").is_some_and(|r| !oauth::is_our_resource(&state.inner.public_url, r)) {
        return bad(
            "invalid_target",
            "resource must be this server's MCP endpoint",
        );
    }
    match get("grant_type") {
        Some("authorization_code") => exchange_code(&state, &client, get).await,
        Some("refresh_token") => {
            let Some(Ok((TokenKind::OAuthRefresh, hash))) = get("refresh_token").map(token::parse)
            else {
                return bad("invalid_grant", "unknown refresh token");
            };
            match state
                .db()
                .rotate_refresh(&hash, &client.id, state.now())
                .await
            {
                Ok(pair) => Ok(token_response(
                    pair.access.expose(),
                    pair.refresh.expose(),
                    pair.role,
                )),
                Err(StoreError::NotFound) => bad(
                    "invalid_grant",
                    "unknown, expired, revoked or reused refresh token",
                ),
                Err(e) => Err(e.into()),
            }
        }
        _ => bad(
            "unsupported_grant_type",
            "authorization_code or refresh_token",
        ),
    }
}

async fn exchange_code<'a>(
    state: &AppState,
    client: &OAuthClient,
    get: impl Fn(&str) -> Option<&'a str>,
) -> Result<Response, ApiError> {
    let bad = |error: &str, description: &str| {
        Ok(oauth_error(StatusCode::BAD_REQUEST, error, description))
    };
    if get("resource").is_none() {
        return bad("invalid_target", "resource is required");
    }
    let Some(Ok((TokenKind::OAuthCode, code_hash))) = get("code").map(token::parse) else {
        return bad("invalid_grant", "unknown code");
    };
    let now = state.now();
    let code = match state.db().redeem_code(&code_hash, now).await? {
        Ok(code) => code,
        Err(CodeRefusal::Invalid) => return bad("invalid_grant", "unknown or expired code"),
        Err(CodeRefusal::Replayed) => {
            return bad(
                "invalid_grant",
                "the code was used before; its token is revoked",
            );
        }
    };
    if code.client_id != client.id || get("redirect_uri").is_some_and(|r| r != code.redirect_uri) {
        return bad(
            "invalid_grant",
            "the code was issued to another client or redirect URI",
        );
    }
    if !get("code_verifier").is_some_and(|v| oauth::pkce_matches(v, &code.code_challenge)) {
        return bad(
            "invalid_grant",
            "code_verifier does not match the code challenge",
        );
    }
    let mut grants = Vec::with_capacity(code.vault_ids.len());
    for vault in &code.vault_ids {
        let role = state.db().vault_role(&code.user_id, vault).await?;
        let subject = Subject::User {
            id: code.user_id.clone(),
            role,
        };
        match authz::authorize(&subject, vault, Action::CreateAgentToken(code.role)) {
            Ok(grant) => grants.push(grant),
            Err(_) => {
                return bad(
                    "invalid_grant",
                    "the user may no longer grant access to these vaults",
                );
            }
        }
    }
    // Tokens whose refresh token expired are ended: revoked first, so they free their names
    // (R-3.11.6).
    state
        .db()
        .revoke_ended_oauth_tokens(Some(&code.user_id), now)
        .await?;
    let base = oauth::token_name(&client.name);
    for n in 1..=20 {
        let name = if n == 1 {
            base.clone()
        } else {
            format!("{base}-{n}")
        };
        let new = NewAgentToken {
            name: &name,
            role: code.role,
            created_by: &code.user_id,
        };
        match state
            .db()
            .create_oauth_token(&grants, new, &client.id, &code_hash, now)
            .await
        {
            Ok((access, token, refresh)) => {
                tracing::info!(agent_token_id = %token.id, "oauth token issued");
                return Ok(token_response(access.expose(), refresh.expose(), code.role));
            }
            Err(StoreError::TokenNameTaken) => {}
            Err(StoreError::CodeReplayed) => {
                return bad("invalid_grant", "the code was used twice");
            }
            Err(e) => return Err(e.into()),
        }
    }
    bad(
        "invalid_grant",
        "too many active tokens for this client; revoke some",
    )
}
