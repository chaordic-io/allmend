// SPDX-License-Identifier: AGPL-3.0-or-later
//! OAuth 2.1 for remote MCP (docs/SPEC.md 3.11), against the real database and store.

use allmend_server::ids::VaultId;
use allmend_server::oauth::percent_encode;
use serde_json::{Value, json};

use crate::support::{App, Ctx, PASSWORD, Resp, put};

/// RFC 7636 appendix B.
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
const REDIRECT: &str = "http://127.0.0.1:33418/callback";
const RESOURCE: &str = "http://localhost/mcp";
const FORM: (&str, &str) = ("Content-Type", "application/x-www-form-urlencoded");

fn form(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{k}={}", percent_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

async fn post_form(app: &App, path: &str, pairs: &[(&str, &str)]) -> Resp {
    app.send_with("POST", path, None, Some(&form(pairs)), &[FORM])
        .await
}

async fn register(app: &App, name: &str) -> String {
    let r = app
        .post(
            "/oauth/register",
            None,
            json!({ "client_name": name, "redirect_uris": [REDIRECT] }),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.text);
    r.body["client_id"].as_str().unwrap().to_owned()
}

fn authorize_params<'a>(client: &'a str, scope: &'a str) -> Vec<(&'a str, &'a str)> {
    vec![
        ("response_type", "code"),
        ("client_id", client),
        ("redirect_uri", REDIRECT),
        ("state", "xyz"),
        ("code_challenge", CHALLENGE),
        ("code_challenge_method", "S256"),
        ("scope", scope),
        ("resource", RESOURCE),
    ]
}

/// The value of a hidden input or a query parameter in a page or a Location.
fn find<'a>(text: &'a str, before: &str, until: char) -> Option<&'a str> {
    let start = text.find(before)? + before.len();
    Some(&text[start..start + text[start..].find(until).unwrap_or(text.len() - start)])
}

fn location(r: &Resp) -> String {
    assert_eq!(r.status, 303, "{}", r.text);
    r.header("location").unwrap().to_owned()
}

/// Signs in on the consent flow and returns the consent page.
async fn sign_in(app: &App, client: &str, scope: &str, email: &str) -> Resp {
    let mut pairs = authorize_params(client, scope);
    pairs.push(("email", email));
    pairs.push(("password", PASSWORD));
    post_form(app, "/oauth/authorize", &pairs).await
}

/// Consents to `vaults` with `role` and returns the code.
async fn consent(app: &App, page: &Resp, vaults: &[&VaultId], role: &str) -> String {
    let ticket = find(&page.text, "name=\"ticket\" value=\"", '"')
        .expect("a ticket")
        .to_owned();
    let ids: Vec<String> = vaults.iter().map(ToString::to_string).collect();
    let mut pairs = vec![
        ("ticket", ticket.as_str()),
        ("role", role),
        ("decision", "allow"),
    ];
    pairs.extend(ids.iter().map(|v| ("vault", v.as_str())));
    let back = location(&post_form(app, "/oauth/consent", &pairs).await);
    assert!(back.starts_with(REDIRECT), "{back}");
    assert!(
        back.contains("&state=xyz") && back.contains("&iss=http%3A%2F%2Flocalhost"),
        "{back}"
    );
    find(&back, "code=", '&').unwrap().to_owned()
}

async fn exchange(app: &App, client: &str, code: &str, verifier: &str) -> Resp {
    post_form(
        app,
        "/oauth/token",
        &[
            ("grant_type", "authorization_code"),
            ("client_id", client),
            ("code", code),
            ("redirect_uri", REDIRECT),
            ("code_verifier", verifier),
            ("resource", RESOURCE),
        ],
    )
    .await
}

/// The whole flow for `email` (who must exist) on `vaults`; returns the token response.
async fn flow(app: &App, client: &str, email: &str, vaults: &[&VaultId], role: &str) -> Value {
    let page = sign_in(app, client, "vault.read vault.write", email).await;
    assert_eq!(page.status, 200, "{}", page.text);
    let code = consent(app, &page, vaults, role).await;
    let r = exchange(app, client, &code, VERIFIER).await;
    assert_eq!(r.status, 200, "{}", r.text);
    r.body
}

/// `owner_of` invites `owner@example.com` (signed in as `member`) to `vault` as a viewer, and
/// they accept.
async fn share_as_viewer(app: &App, vault: &VaultId, owner_of: &str, member: &str) {
    let invite = app
        .post(
            &format!("/vaults/{vault}/invites"),
            Some(owner_of),
            json!({ "email": "owner@example.com", "role": "viewer" }),
        )
        .await;
    app.post(
        "/invites/accept",
        Some(member),
        json!({ "token": invite.body["token"] }),
    )
    .await
    .expect(200);
}

/// An app with a user `owner@example.com`, their vault "Home" and a registered client.
async fn one_vault_and_client(ctx: &Ctx) -> (App, VaultId, String) {
    let app = ctx.app("").await;
    let (_, owner) = app.user("owner@example.com").await;
    let vault = app.vault(&owner, "Home").await;
    let client = register(&app, "agent").await;
    (app, vault, client)
}

async fn get(app: &App, pairs: &[(&str, &str)]) -> Resp {
    app.send(
        "GET",
        &format!("/oauth/authorize?{}", form(pairs)),
        None,
        None,
    )
    .await
}

// R-3.11.1: the metadata documents.
pub async fn oauth_metadata(ctx: Ctx) {
    let app = ctx.app("").await;
    let r = app
        .send("GET", "/.well-known/oauth-authorization-server", None, None)
        .await;
    assert_eq!(r.status, 200);
    assert_eq!(r.body["issuer"], "http://localhost");
    assert_eq!(r.body["token_endpoint"], "http://localhost/oauth/token");
    assert_eq!(r.body["code_challenge_methods_supported"], json!(["S256"]));
    assert_eq!(
        r.body["authorization_response_iss_parameter_supported"],
        true
    );
    assert_eq!(
        r.body["token_endpoint_auth_methods_supported"],
        json!(["none"])
    );
    for path in [
        "/.well-known/oauth-protected-resource",
        "/.well-known/oauth-protected-resource/mcp",
    ] {
        let r = app.send("GET", path, None, None).await;
        assert_eq!(r.body["resource"], RESOURCE);
        assert_eq!(r.body["authorization_servers"], json!(["http://localhost"]));
        assert_eq!(
            r.body["scopes_supported"],
            json!(["vault.read", "vault.write"])
        );
    }
}

// R-3.11.2: dynamic registration of public clients with exact, safe redirect URIs.
pub async fn oauth_registration(ctx: Ctx) {
    let app = ctx.app("").await;
    let r = app
        .post("/oauth/register", None, json!({ "client_name": "Claude", "redirect_uris": [REDIRECT, "https://app.example/cb"] }))
        .await;
    assert_eq!(r.status, 201);
    assert_eq!(r.body["token_endpoint_auth_method"], "none");
    assert!(r.body.get("client_secret").is_none());
    let refused = [
        (
            json!({ "redirect_uris": ["http://evil.example/cb"] }),
            "invalid_redirect_uri",
        ),
        (json!({ "redirect_uris": [] }), "invalid_redirect_uri"),
        (
            json!({ "redirect_uris": ["https://a.example/cb#x"] }),
            "invalid_redirect_uri",
        ),
        (
            json!({ "redirect_uris": [REDIRECT], "token_endpoint_auth_method": "client_secret_basic" }),
            "invalid_client_metadata",
        ),
        (
            json!({ "redirect_uris": [REDIRECT], "grant_types": ["client_credentials"] }),
            "invalid_client_metadata",
        ),
        (
            json!({ "redirect_uris": [REDIRECT], "response_types": ["token"] }),
            "invalid_client_metadata",
        ),
        (
            json!({ "redirect_uris": [REDIRECT], "client_name": "x".repeat(101) }),
            "invalid_client_metadata",
        ),
        (json!("not an object"), "invalid_client_metadata"),
    ];
    for (body, error) in refused {
        let r = app.post("/oauth/register", None, body.clone()).await;
        assert_eq!(
            (r.status, r.body["error"].as_str()),
            (400, Some(error)),
            "{body}"
        );
    }
    let r = app
        .post(
            "/oauth/register",
            None,
            json!({ "redirect_uris": [REDIRECT] }),
        )
        .await;
    assert_eq!(r.body["client_name"], "MCP client");
}

// R-3.11.3 R-3.11.4 R-3.11.6: sign in, consent to vaults and a role, exchange the code with PKCE;
// the access token is an agent token for exactly those vaults.
pub async fn oauth_authorization_code_flow(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_, owner) = app.user("owner@example.com").await;
    let home = app.vault(&owner, "Home <&>").await;
    let other = app.vault(&owner, "Other").await;
    let (_, friend) = app.user("friend@example.com").await;
    let shared = app.vault(&friend, "Friend's").await;
    share_as_viewer(&app, &shared, &friend, &owner).await;
    let client = register(&app, "Claude <Desktop>").await;
    // The sign-in page: escaped client name, the loopback warning, strict headers.
    let query = form(&authorize_params(&client, "vault.read vault.write"));
    let page = app
        .send("GET", &format!("/oauth/authorize?{query}"), None, None)
        .await;
    assert_eq!(page.status, 200);
    assert!(page.text.contains("Claude &lt;Desktop&gt;") && !page.text.contains("<Desktop>"));
    assert!(page.text.contains("127.0.0.1") && page.text.contains("on your own computer"));
    let csp = page.header("content-security-policy").unwrap();
    assert!(csp.contains("frame-ancestors 'none'"));
    // R-3.11.3: a failed sign-in redirects to the client, so form-action allows its origin.
    assert!(
        csp.contains("form-action 'self' http://127.0.0.1:33418;"),
        "{csp}"
    );
    assert_eq!(page.header("x-frame-options"), Some("DENY"));
    assert!(!page.text.contains("<script") && !page.text.contains("style="));
    // Wrong password: the page again, with an alert.
    let mut wrong = authorize_params(&client, "vault.read vault.write");
    wrong.extend([
        ("email", "owner@example.com"),
        ("password", "not the password"),
    ]);
    let r = post_form(&app, "/oauth/authorize", &wrong).await;
    assert_eq!(r.status, 401);
    assert!(r.text.contains("role=\"alert\""));
    // The consent page lists the vaults the user can grant: not the one they only view.
    let consent_page = sign_in(&app, &client, "vault.read vault.write", "owner@example.com").await;
    assert_eq!(consent_page.status, 200, "{}", consent_page.text);
    assert!(
        consent_page.text.contains("Home &lt;&amp;&gt;") && consent_page.text.contains("Other")
    );
    assert!(!consent_page.text.contains("Friend"));
    // R-3.11.4: the consent page, where the user decides, warns for the loopback redirect too.
    assert!(consent_page.text.contains("on your own computer"));
    assert!(
        consent_page
            .header("content-security-policy")
            .unwrap()
            .contains("http://127.0.0.1:33418")
    );
    let code = consent(&app, &consent_page, &[&home], "editor").await;
    let r = exchange(&app, &client, &code, VERIFIER).await;
    assert_eq!(r.status, 200, "{}", r.text);
    assert_eq!(r.header("cache-control"), Some("no-store"));
    assert_eq!(r.body["token_type"], "Bearer");
    assert_eq!(r.body["expires_in"], 3600);
    assert_eq!(r.body["scope"], "vault.read vault.write");
    let access = r.body["access_token"].as_str().unwrap().to_owned();
    assert!(access.starts_with("vlt_agt_"));
    assert!(
        r.body["refresh_token"]
            .as_str()
            .unwrap()
            .starts_with("vlt_ort_")
    );
    // It works as an agent token on the consented vault only, and shows in the user's tokens.
    app.write(&access, &home, "from-mcp.md", "hi", None)
        .await
        .expect(201);
    let log = app.get(&format!("/vaults/{home}/changes"), &owner).await;
    assert_eq!(log.body["changes"][0]["actor"], "agent:Claude-Desktop");
    app.get(&format!("/vaults/{other}/head"), &access)
        .await
        .expect_err(404, "not_found");
    let tokens = app.get("/agent-tokens", &owner).await;
    assert_eq!(tokens.body["agent_tokens"][0]["name"], "Claude-Desktop");
    // Replaying the code fails and revokes what it gave.
    let replay = exchange(&app, &client, &code, VERIFIER).await;
    assert_eq!(
        (replay.status, replay.body["error"].as_str()),
        (400, Some("invalid_grant"))
    );
    app.get(&format!("/vaults/{home}/head"), &access)
        .await
        .expect_err(401, "unauthenticated");
    // A second grant for the same client gets a distinct token name.
    let second = flow(&app, &client, "owner@example.com", &[&home], "viewer").await;
    assert_eq!(second["scope"], "vault.read");
    let token = second["access_token"].as_str().unwrap();
    app.push(token, &home, json!([put("x.md", "hi", None)]))
        .await
        .expect_err(403, "forbidden");
}

// R-3.11.6: access tokens expire; refresh tokens rotate, and a reused one revokes the grant.
pub async fn oauth_refresh_rotation_and_expiry(ctx: Ctx) {
    let (app, vault, client) = one_vault_and_client(&ctx).await;
    let tokens = flow(&app, &client, "owner@example.com", &[&vault], "viewer").await;
    let (access, refresh) = (
        tokens["access_token"].as_str().unwrap(),
        tokens["refresh_token"].as_str().unwrap(),
    );
    let refresh_with = |token: String| {
        let client = client.clone();
        let app = &app;
        async move {
            post_form(
                app,
                "/oauth/token",
                &[
                    ("grant_type", "refresh_token"),
                    ("client_id", &client),
                    ("refresh_token", &token),
                    ("resource", RESOURCE),
                ],
            )
            .await
        }
    };
    let rotated = refresh_with(refresh.to_owned()).await;
    assert_eq!(rotated.status, 200, "{}", rotated.text);
    let new_access = rotated.body["access_token"].as_str().unwrap().to_owned();
    let new_refresh = rotated.body["refresh_token"].as_str().unwrap().to_owned();
    assert_ne!(new_refresh, refresh);
    app.get(&format!("/vaults/{vault}/head"), access)
        .await
        .expect_err(401, "unauthenticated");
    app.get(&format!("/vaults/{vault}/head"), &new_access)
        .await
        .expect(200);
    // The new one expires after an hour.
    app.clock.advance(3601);
    app.get(&format!("/vaults/{vault}/head"), &new_access)
        .await
        .expect_err(401, "unauthenticated");
    // A refresh token is bound to its client: another registered client presenting the valid
    // one is refused, and that attempt is not a reuse, so its own client still rotates it.
    let thief = register(&app, "thief").await;
    let stolen = post_form(
        &app,
        "/oauth/token",
        &[
            ("grant_type", "refresh_token"),
            ("client_id", &thief),
            ("refresh_token", &new_refresh),
            ("resource", RESOURCE),
        ],
    )
    .await;
    assert_eq!(
        (stolen.status, stolen.body["error"].as_str()),
        (400, Some("invalid_grant")),
        "{}",
        stolen.text
    );
    let again = refresh_with(new_refresh.clone()).await;
    assert_eq!(again.status, 200);
    let third_access = again.body["access_token"].as_str().unwrap().to_owned();
    app.get(&format!("/vaults/{vault}/head"), &third_access)
        .await
        .expect(200);
    // Reusing a rotated refresh token revokes the whole grant.
    let reused = refresh_with(new_refresh).await;
    assert_eq!(reused.body["error"], "invalid_grant");
    app.get(&format!("/vaults/{vault}/head"), &third_access)
        .await
        .expect_err(401, "unauthenticated");
    // Garbage is refused.
    let r = refresh_with("vlt_ort_garbage".to_owned()).await;
    assert_eq!(r.body["error"], "invalid_grant");
}

/// Whether an access token from a token response still opens `vault`.
async fn still_works(app: &App, vault: &VaultId, response: &Resp) -> bool {
    let Some(access) = response.body["access_token"].as_str() else {
        return false;
    };
    app.send("GET", &format!("/vaults/{vault}/head"), Some(access), None)
        .await
        .status
        == 200
}

// R-3.11.3 R-3.11.6: a code, or a refresh token, used twice at the same moment leaves no working
// token, whichever request wins.
pub async fn concurrent_reuse_leaves_no_working_token(ctx: Ctx) {
    let (app, vault, client) = one_vault_and_client(&ctx).await;
    // Twice each: sign-in is rate limited per address (R-3.8.10).
    for _ in 0..2 {
        let page = sign_in(&app, &client, "vault.read", "owner@example.com").await;
        let code = consent(&app, &page, &[&vault], "viewer").await;
        let (a, b) = tokio::join!(
            exchange(&app, &client, &code, VERIFIER),
            exchange(&app, &client, &code, VERIFIER)
        );
        assert!(a.status != 200 || b.status != 200, "one code, two tokens");
        assert!(!still_works(&app, &vault, &a).await && !still_works(&app, &vault, &b).await);
    }
    for _ in 0..2 {
        let tokens = flow(&app, &client, "owner@example.com", &[&vault], "viewer").await;
        let refresh = tokens["refresh_token"].as_str().unwrap();
        let pairs = [
            ("grant_type", "refresh_token"),
            ("client_id", client.as_str()),
            ("refresh_token", refresh),
            ("resource", RESOURCE),
        ];
        let (a, b) = tokio::join!(
            post_form(&app, "/oauth/token", &pairs),
            post_form(&app, "/oauth/token", &pairs)
        );
        assert!(!still_works(&app, &vault, &a).await && !still_works(&app, &vault, &b).await);
    }
}

/// The number of rows in each OAuth table that pruning cleans up.
async fn oauth_rows(app: &App) -> [i64; 3] {
    let mut out = [0; 3];
    for (n, sql) in [
        "SELECT COUNT(*) FROM oauth_refresh_retired",
        "SELECT COUNT(*) FROM oauth_codes",
        "SELECT COUNT(*) FROM oauth_clients",
    ]
    .into_iter()
    .enumerate()
    {
        out[n] = sqlx::query_scalar(sql)
            .fetch_one(app.db.pool())
            .await
            .unwrap();
    }
    out
}

// R-3.11.6: rows of a grant that still works stay, so reuse is still detected; once its refresh
// token expired, its retired hashes and code go, and so does a client nobody used.
pub async fn oauth_rows_that_no_longer_matter_are_pruned(ctx: Ctx) {
    let (app, vault, client) = one_vault_and_client(&ctx).await;
    let tokens = flow(&app, &client, "owner@example.com", &[&vault], "viewer").await;
    let refresh = tokens["refresh_token"].as_str().unwrap();
    let r = post_form(
        &app,
        "/oauth/token",
        &[
            ("grant_type", "refresh_token"),
            ("client_id", &client),
            ("refresh_token", refresh),
            ("resource", RESOURCE),
        ],
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text);
    register(&app, "never used").await;
    assert_eq!(oauth_rows(&app).await, [1, 1, 2]);
    app.clock.advance(2 * 24 * 60 * 60);
    app.db.prune_oauth(app.clock.now()).await.unwrap();
    assert_eq!(oauth_rows(&app).await, [1, 1, 2], "the grant still works");
    // A month later the refresh token has expired: only the client with a token is kept.
    app.clock.advance(31 * 24 * 60 * 60);
    assert!(app.db.prune_oauth(app.clock.now()).await.unwrap() >= 3);
    assert_eq!(oauth_rows(&app).await, [0, 0, 1]);
    // The GC pass also revoked the ended token, so it is no longer listed (R-3.11.6).
    let active: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM agent_tokens WHERE revoked_at IS NULL")
            .fetch_one(app.db.pool())
            .await
            .unwrap();
    assert_eq!(active, 0);
}

// R-3.11.3 R-3.11.5: errors go back to the client only once the client and its redirect URI are
// known; otherwise a page says so and nothing is redirected.
pub async fn oauth_authorization_errors(ctx: Ctx) {
    let (app, vault, client) = one_vault_and_client(&ctx).await;
    let mut unknown = authorize_params("nobody", "vault.read");
    assert_eq!(get(&app, &unknown).await.status, 400);
    unknown[1] = ("client_id", &client);
    unknown[2] = ("redirect_uri", "http://127.0.0.1:1/elsewhere");
    let r = get(&app, &unknown).await;
    assert_eq!(r.status, 400);
    assert!(r.header("location").is_none());
    for (key, value, error) in [
        ("response_type", "token", "unsupported_response_type"),
        ("code_challenge_method", "plain", "invalid_request"),
        ("code_challenge", "short", "invalid_request"),
        ("resource", "https://other.example/mcp", "invalid_target"),
        ("scope", "admin", "invalid_scope"),
    ] {
        let mut pairs = authorize_params(&client, "vault.read");
        for p in &mut pairs {
            if p.0 == key {
                p.1 = value;
            }
        }
        let back = location(&get(&app, &pairs).await);
        assert!(
            back.starts_with(&format!("{REDIRECT}?error={error}&state=xyz&iss=")),
            "{key}: {back}"
        );
    }
    // Deny, and a read-only request upgraded on the form, go back as errors.
    let page = sign_in(&app, &client, "vault.read", "owner@example.com").await;
    let ticket = find(&page.text, "name=\"ticket\" value=\"", '"')
        .unwrap()
        .to_owned();
    assert!(
        !page.text.contains("value=\"editor\""),
        "a read-only request offers no write access"
    );
    let v = vault.to_string();
    let escalated = post_form(
        &app,
        "/oauth/consent",
        &[
            ("ticket", &ticket),
            ("vault", &v),
            ("role", "editor"),
            ("decision", "allow"),
        ],
    )
    .await;
    assert!(location(&escalated).contains("error=invalid_scope"));
    // The ticket was used up.
    let reused = post_form(
        &app,
        "/oauth/consent",
        &[("ticket", &ticket), ("vault", &v), ("decision", "allow")],
    )
    .await;
    assert_eq!(reused.status, 400);
    let page = sign_in(&app, &client, "vault.read", "owner@example.com").await;
    let ticket = find(&page.text, "name=\"ticket\" value=\"", '"')
        .unwrap()
        .to_owned();
    let denied = post_form(
        &app,
        "/oauth/consent",
        &[("ticket", &ticket), ("vault", &v), ("decision", "deny")],
    )
    .await;
    assert!(location(&denied).contains("error=access_denied"));
    // An expired consent page.
    let page = sign_in(&app, &client, "vault.read", "owner@example.com").await;
    let ticket = find(&page.text, "name=\"ticket\" value=\"", '"')
        .unwrap()
        .to_owned();
    app.clock.advance(601);
    let late = post_form(
        &app,
        "/oauth/consent",
        &[("ticket", &ticket), ("vault", &v), ("decision", "allow")],
    )
    .await;
    assert_eq!(late.status, 400);
}

// R-3.11.4 R-3.8.13: the consent form is the user's to edit; a vault id they only view, or of a
// vault they are not in, is refused there, and no code is issued.
pub async fn oauth_consent_refuses_forged_vaults(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_, owner) = app.user("owner@example.com").await;
    app.vault(&owner, "Home").await;
    let (_, friend) = app.user("friend@example.com").await;
    let viewed = app.vault(&friend, "Viewed").await;
    let foreign = app.vault(&friend, "Foreign").await;
    share_as_viewer(&app, &viewed, &friend, &owner).await;
    let client = register(&app, "agent").await;
    for (vault, role) in [
        (&viewed, "viewer"),
        (&foreign, "viewer"),
        (&foreign, "editor"),
    ] {
        let page = sign_in(&app, &client, "vault.read vault.write", "owner@example.com").await;
        let ticket = find(&page.text, "name=\"ticket\" value=\"", '"')
            .unwrap()
            .to_owned();
        let v = vault.to_string();
        let back = location(
            &post_form(
                &app,
                "/oauth/consent",
                &[
                    ("ticket", &ticket),
                    ("vault", &v),
                    ("role", role),
                    ("decision", "allow"),
                ],
            )
            .await,
        );
        assert!(
            back.contains("error=access_denied"),
            "{vault} {role}: {back}"
        );
        assert!(!back.contains("code="), "{back}");
    }
}

// R-3.11.3 R-3.11.5: the token endpoint checks the client, PKCE, the redirect URI and the
// resource, and the user's role again.
pub async fn oauth_token_errors(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_, owner) = app.user("owner@example.com").await;
    let vault = app.vault(&owner, "Home").await;
    let (_, editor) = app.member(&owner, &vault, "ed@example.com", "editor").await;
    let client = register(&app, "agent").await;
    let other_client = register(&app, "other").await;
    let code_for = |email: &'static str| {
        let (app, client, vault) = (&app, client.clone(), vault.clone());
        async move {
            let page = sign_in(app, &client, "vault.read", email).await;
            consent(app, &page, &[&vault], "viewer").await
        }
    };
    let r = post_form(
        &app,
        "/oauth/token",
        &[
            ("grant_type", "authorization_code"),
            ("client_id", "nobody"),
        ],
    )
    .await;
    assert_eq!(
        (r.status, r.body["error"].as_str()),
        (401, Some("invalid_client"))
    );
    let r = post_form(
        &app,
        "/oauth/token",
        &[("grant_type", "password"), ("client_id", &client)],
    )
    .await;
    assert_eq!(r.body["error"], "unsupported_grant_type");
    let code = code_for("owner@example.com").await;
    assert_eq!(
        exchange(
            &app,
            &client,
            &code,
            "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXl"
        )
        .await
        .body["error"],
        "invalid_grant"
    );
    let code = code_for("owner@example.com").await;
    assert_eq!(
        exchange(&app, &other_client, &code, VERIFIER).await.body["error"],
        "invalid_grant"
    );
    let code = code_for("owner@example.com").await;
    let r = post_form(
        &app,
        "/oauth/token",
        &[
            ("grant_type", "authorization_code"),
            ("client_id", &client),
            ("code", &code),
            ("code_verifier", VERIFIER),
        ],
    )
    .await;
    assert_eq!(r.body["error"], "invalid_target");
    let r = post_form(
        &app,
        "/oauth/token",
        &[
            ("grant_type", "authorization_code"),
            ("client_id", &client),
            ("code", &code),
            ("code_verifier", VERIFIER),
            ("resource", "https://x.example/mcp"),
        ],
    )
    .await;
    assert_eq!(r.body["error"], "invalid_target");
    let code = code_for("owner@example.com").await;
    app.clock.advance(301);
    assert_eq!(
        exchange(&app, &client, &code, VERIFIER).await.body["error"],
        "invalid_grant"
    );
    // The editor consents, then is demoted before the exchange.
    let code = code_for("ed@example.com").await;
    let ed_id = app.get("/me", &editor).await.body["user"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    app.patch(
        &format!("/vaults/{vault}/members/{ed_id}"),
        &owner,
        json!({ "role": "viewer" }),
    )
    .await
    .expect(200);
    assert_eq!(
        exchange(&app, &client, &code, VERIFIER).await.body["error"],
        "invalid_grant"
    );
}

// R-3.11.8: CORS only for the configured origins, on the OAuth metadata, registration and token
// endpoints; preflight answered; no credentials; the MCP headers exposed.
pub async fn cors_is_limited_to_configured_origins(ctx: Ctx) {
    let app = ctx
        .app("[cors]\nallowed_origins = [\"http://localhost:6274\"]")
        .await;
    let allowed = ("Origin", "http://localhost:6274");
    let preflight = app
        .send_with(
            "OPTIONS",
            "/oauth/token",
            None,
            None,
            &[
                allowed,
                ("Access-Control-Request-Method", "POST"),
                (
                    "Access-Control-Request-Headers",
                    "content-type, authorization, mcp-protocol-version",
                ),
            ],
        )
        .await;
    assert_eq!(preflight.status, 200, "{}", preflight.text);
    assert_eq!(
        preflight.header("access-control-allow-origin"),
        Some("http://localhost:6274")
    );
    let allow_headers = preflight
        .header("access-control-allow-headers")
        .unwrap()
        .to_ascii_lowercase();
    assert!(
        allow_headers.contains("authorization") && allow_headers.contains("mcp-protocol-version"),
        "{allow_headers}"
    );
    assert!(
        preflight
            .header("access-control-allow-credentials")
            .is_none()
    );
    let metadata = app
        .send_with(
            "GET",
            "/.well-known/oauth-protected-resource/mcp",
            None,
            None,
            &[allowed],
        )
        .await;
    assert_eq!(
        metadata.header("access-control-allow-origin"),
        Some("http://localhost:6274")
    );
    let exposed = metadata
        .header("access-control-expose-headers")
        .unwrap()
        .to_ascii_lowercase();
    assert!(
        exposed.contains("www-authenticate") && exposed.contains("mcp-session-id"),
        "{exposed}"
    );
    // Another origin, and the account API, get no CORS headers.
    let other = app
        .send_with(
            "GET",
            "/.well-known/oauth-authorization-server",
            None,
            None,
            &[("Origin", "https://evil.example")],
        )
        .await;
    assert_eq!(other.status, 200);
    assert!(other.header("access-control-allow-origin").is_none());
    let account = app
        .send_with("GET", "/healthz", None, None, &[allowed])
        .await;
    assert!(account.header("access-control-allow-origin").is_none());
    // None configured: none allowed.
    let closed = ctx.app("").await;
    let r = closed
        .send_with(
            "GET",
            "/.well-known/oauth-authorization-server",
            None,
            None,
            &[allowed],
        )
        .await;
    assert!(r.header("access-control-allow-origin").is_none());
}

/// The token endpoint's refresh grant with `refresh`.
async fn refresh_grant(app: &App, client: &str, refresh: &str) -> Resp {
    post_form(
        app,
        "/oauth/token",
        &[
            ("grant_type", "refresh_token"),
            ("client_id", client),
            ("refresh_token", refresh),
            ("resource", RESOURCE),
        ],
    )
    .await
}

// R-3.11.6: presenting any refresh token the grant replaced, not only the last one, revokes it.
pub async fn oauth_any_replaced_refresh_token_revokes_the_grant(ctx: Ctx) {
    let (app, vault, client) = one_vault_and_client(&ctx).await;
    let tokens = flow(&app, &client, "owner@example.com", &[&vault], "viewer").await;
    let r1 = tokens["refresh_token"].as_str().unwrap().to_owned();
    let second = refresh_grant(&app, &client, &r1).await;
    assert_eq!(second.status, 200, "{}", second.text);
    let r2 = second.body["refresh_token"].as_str().unwrap().to_owned();
    let third = refresh_grant(&app, &client, &r2).await;
    assert_eq!(third.status, 200, "{}", third.text);
    let access = third.body["access_token"].as_str().unwrap().to_owned();
    let r3 = third.body["refresh_token"].as_str().unwrap().to_owned();
    app.get(&format!("/vaults/{vault}/head"), &access)
        .await
        .expect(200);
    // The first one, replaced two rotations ago, is presented by whoever stole it.
    let stolen = refresh_grant(&app, &client, &r1).await;
    assert_eq!(stolen.body["error"], "invalid_grant");
    app.get(&format!("/vaults/{vault}/head"), &access)
        .await
        .expect_err(401, "unauthenticated");
    let current = refresh_grant(&app, &client, &r3).await;
    assert_eq!(current.body["error"], "invalid_grant");
}

// R-3.8.23: a disabled account's OAuth grant is refused, its refresh token too, and kept: enabled
// again, both work as before.
pub async fn oauth_a_disabled_account_s_grant_waits_until_it_is_enabled(ctx: Ctx) {
    let (app, vault, client) = one_vault_and_client(&ctx).await;
    let tokens = flow(&app, &client, "owner@example.com", &[&vault], "viewer").await;
    let access = tokens["access_token"].as_str().unwrap().to_owned();
    let refresh = tokens["refresh_token"].as_str().unwrap().to_owned();
    // The owner, the first account, shares the role with an operator who disables it.
    let (owner_id, owner) = app.user_token_for("owner@example.com").await;
    // Later, so the owner is the first account (the oldest, R-3.8.2).
    app.clock.advance(5);
    let (op_id, op) = app.user("op@example.com").await;
    app.send(
        "PUT",
        &format!("/server/accounts/{op_id}/operator"),
        Some(&owner),
        None,
    )
    .await
    .expect(204);
    let disabled = format!("/server/accounts/{owner_id}/disabled");
    app.send("PUT", &disabled, Some(&op), None)
        .await
        .expect(204);
    let head = format!("/vaults/{vault}/head");
    app.get(&head, &access)
        .await
        .expect_err(401, "unauthenticated");
    let refused = refresh_grant(&app, &client, &refresh).await;
    assert_eq!(refused.body["error"], "invalid_grant", "{}", refused.text);
    app.delete(&disabled, &op).await.expect(204);
    app.get(&head, &access).await.expect(200);
    let renewed = refresh_grant(&app, &client, &refresh).await;
    assert_eq!(renewed.status, 200, "{}", renewed.text);
}

const GENEROUS_LIMITS: &str = "[limits]\nlogin = { burst = 1000, per_minute = 1000 }\n\
     token_create = { burst = 1000, per_minute = 1000 }\n\
     oauth_token = { burst = 1000, per_minute = 1000 }";

// The token a grant gives is named after the client (exchange_code); the next free `-2` … `-20`
// follow while the earlier ones are active, and after that the exchange is refused and makes no token.
pub async fn oauth_token_names_take_the_next_free_suffix(ctx: Ctx) {
    let app = ctx.app(GENEROUS_LIMITS).await;
    let (_, owner) = app.user("owner@example.com").await;
    let vault = app.vault(&owner, "Home").await;
    let client = register(&app, "Claude Desktop").await;
    flow(&app, &client, "owner@example.com", &[&vault], "viewer").await;
    flow(&app, &client, "owner@example.com", &[&vault], "viewer").await;
    let names = |body: &Value| -> Vec<String> {
        let mut n: Vec<String> = body["agent_tokens"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_owned())
            .collect();
        n.sort();
        n
    };
    let listed = app.get("/agent-tokens", &owner).await.expect(200);
    assert_eq!(names(&listed.body), ["Claude-Desktop", "Claude-Desktop-2"]);
    for n in 3..=20 {
        app.agent_token(&owner, &format!("Claude-Desktop-{n}"), "viewer", &[&vault])
            .await
            .expect(201);
    }
    let page = sign_in(&app, &client, "vault.read", "owner@example.com").await;
    assert_eq!(page.status, 200, "{}", page.text);
    let code = consent(&app, &page, &[&vault], "viewer").await;
    let r = exchange(&app, &client, &code, VERIFIER).await;
    assert_eq!(
        (r.status, r.body["error"].as_str()),
        (400, Some("invalid_grant")),
        "{}",
        r.text
    );
    let listed = app.get("/agent-tokens", &owner).await.expect(200);
    assert_eq!(listed.body["agent_tokens"].as_array().unwrap().len(), 20);
    // Once their refresh tokens have expired, the two OAuth tokens are ended: the next exchange
    // revokes them before choosing a name, so it takes the first name again and the hand-made
    // tokens stay (R-3.11.6, docs/decisions/2026-11-27-ended-oauth-tokens-are-revoked.md).
    app.clock.advance(31 * 24 * 60 * 60);
    flow(&app, &client, "owner@example.com", &[&vault], "viewer").await;
    let listed = app.get("/agent-tokens", &owner).await.expect(200);
    let names = names(&listed.body);
    assert_eq!(names.len(), 19, "{names:?}");
    assert!(names.contains(&"Claude-Desktop".to_owned()));
    assert!(!names.contains(&"Claude-Desktop-2".to_owned()));
}

// R-3.11.3 and the OAuth decision: a rate limit on the OAuth endpoints is answered in OAuth's
// shape (with Retry-After), and on the sign-in form it goes back to the client's redirect URI.
pub async fn oauth_rate_limits_use_the_oauth_error_shape(ctx: Ctx) {
    // The token and registration endpoints have their own limits since
    // docs/decisions/2026-11-27-oauth-has-its-own-rate-limits.md (before: login, token_create).
    let app = ctx
        .app(
            "[limits]\nlogin = { burst = 1, per_minute = 1 }\n\
             oauth_token = { burst = 1, per_minute = 1 }\n\
             oauth_register = { burst = 1, per_minute = 1 }",
        )
        .await;
    let (_, owner) = app.user("owner@example.com").await;
    let _vault = app.vault(&owner, "Home").await;
    let client = register(&app, "agent").await;
    let again = app
        .post(
            "/oauth/register",
            None,
            json!({ "client_name": "agent", "redirect_uris": [REDIRECT] }),
        )
        .await;
    assert_eq!(again.status, 429, "{}", again.text);
    assert_eq!(again.body["error"], "temporarily_unavailable");
    assert!(again.header("retry-after").is_some());
    for expected in [400, 429] {
        let r = refresh_grant(&app, &client, "vlt_ort_garbage").await;
        assert_eq!(r.status, expected, "{}", r.text);
        if expected == 429 {
            assert_eq!(r.body["error"], "temporarily_unavailable");
            assert!(r.header("retry-after").is_some());
            assert!(
                !r.header("content-type")
                    .unwrap_or_default()
                    .contains("problem")
            );
        }
    }
    let mut pairs = authorize_params(&client, "vault.read");
    pairs.push(("email", "owner@example.com"));
    pairs.push(("password", "wrong password"));
    let first = post_form(&app, "/oauth/authorize", &pairs).await;
    assert_eq!(first.status, 401, "the sign-in page again: {}", first.text);
    let back = location(&post_form(&app, "/oauth/authorize", &pairs).await);
    assert!(back.starts_with(REDIRECT), "{back}");
    assert!(
        back.contains("error=temporarily_unavailable") && back.contains("state=xyz"),
        "{back}"
    );
}

// R-3.8.10: the OAuth endpoints take from their own limits, so tight login and token-create
// limits never refuse refreshes or registrations, and the reverse.
pub async fn oauth_limits_are_apart_from_login_and_token_create(ctx: Ctx) {
    let app = ctx
        .app(
            "[limits]\nlogin = { burst = 1, per_minute = 1 }\n\
             token_create = { burst = 1, per_minute = 1 }\n\
             oauth_token = { burst = 5, per_minute = 1 }\n\
             oauth_register = { burst = 3, per_minute = 1 }",
        )
        .await;
    let client = register(&app, "agent").await;
    register(&app, "second").await;
    register(&app, "third").await;
    let fourth = app
        .post(
            "/oauth/register",
            None,
            json!({ "client_name": "fourth", "redirect_uris": [REDIRECT] }),
        )
        .await;
    assert_eq!(fourth.status, 429, "{}", fourth.text);
    for _ in 0..5 {
        let r = refresh_grant(&app, &client, "vlt_ort_garbage").await;
        assert_eq!(r.status, 400, "{}", r.text);
    }
    let r = refresh_grant(&app, &client, "vlt_ort_garbage").await;
    assert_eq!(r.status, 429, "{}", r.text);
    // Password sign-in still has its own limit of one.
    let mut pairs = authorize_params(&client, "vault.read");
    pairs.push(("email", "owner@example.com"));
    pairs.push(("password", "wrong password"));
    assert_eq!(
        post_form(&app, "/oauth/authorize", &pairs).await.status,
        401
    );
    let back = location(&post_form(&app, "/oauth/authorize", &pairs).await);
    assert!(back.contains("error=temporarily_unavailable"), "{back}");
}

// R-3.11.3: a code presented again while its first exchange is still running leaves no usable
// token: the replay marks the code, and the first exchange then refuses to link (and so to
// issue) its token.
pub async fn a_code_replayed_during_its_exchange_issues_no_token(ctx: Ctx) {
    use allmend_server::authz::{self, Action, AgentRole, Role, Subject};
    use allmend_server::db::{Code, CodeRefusal, NewAgentToken, StoreError};
    let app = ctx.app("").await;
    let (user_id, owner) = app.user("owner@example.com").await;
    let home = app.vault(&owner, "Home").await;
    let now = app.clock.now();
    let client = app
        .db
        .register_client("Racer", &[REDIRECT.to_owned()], now)
        .await
        .unwrap();
    let code = Code {
        client_id: client.id.clone(),
        user_id: user_id.clone(),
        redirect_uri: REDIRECT.to_owned(),
        code_challenge: "challenge".to_owned(),
        role: AgentRole::Editor,
        vault_ids: vec![home.clone()],
    };
    let secret = app.db.create_code(&code, now + 60).await.unwrap();
    let Ok((allmend_server::token::TokenKind::OAuthCode, hash)) =
        allmend_server::token::parse(secret.expose())
    else {
        panic!("a code")
    };
    // The first exchange claims the code...
    assert!(app.db.redeem_code(&hash, now).await.unwrap().is_ok());
    // ...a replay arrives before it links a token...
    assert_eq!(
        app.db.redeem_code(&hash, now).await.unwrap().err(),
        Some(CodeRefusal::Replayed)
    );
    // ...and the first exchange then issues nothing.
    let subject = Subject::User {
        id: user_id.clone(),
        role: Some(Role::Owner),
    };
    let grant =
        authz::authorize(&subject, &home, Action::CreateAgentToken(AgentRole::Editor)).unwrap();
    let new = NewAgentToken {
        name: "Racer",
        role: AgentRole::Editor,
        created_by: &user_id,
    };
    assert!(matches!(
        app.db
            .create_oauth_token(&[grant], new, &client.id, &hash, now)
            .await,
        Err(StoreError::CodeReplayed)
    ));
    assert_eq!(
        app.db.list_own_agent_tokens(&user_id).await.unwrap(),
        Vec::new()
    );
}

// R-3.11.4: a consent ticket is single use, also when "Allow" is submitted twice at once (a
// double click): exactly one of the two takes it, on either engine, without an error.
pub async fn a_double_submitted_consent_is_taken_once(ctx: Ctx) {
    let app = ctx.app("").await;
    let (user, _) = app.user("owner@example.com").await;
    let client = register(&app, "agent").await;
    let now = app.clock.now();
    let consent = allmend_server::db::Consent {
        client_id: client,
        user_id: user,
        redirect_uri: REDIRECT.to_owned(),
        state: None,
        code_challenge: CHALLENGE.to_owned(),
        scope: "vault.read".to_owned(),
    };
    for _ in 0..10 {
        // Another user's consent expiring meanwhile must not make the second take count.
        app.db.create_consent(&consent, now).await.unwrap();
        let ticket = app.db.create_consent(&consent, now + 300).await.unwrap();
        let hash = match allmend_server::token::parse(ticket.expose()) {
            Ok((_, hash)) => hash,
            Err(e) => panic!("{e:?}"),
        };
        let (a, b) = tokio::join!(
            app.db.take_consent(&hash, now + 1),
            app.db.take_consent(&hash, now + 1)
        );
        let taken = [a.unwrap(), b.unwrap()];
        assert_eq!(taken.iter().filter(|t| t.is_some()).count(), 1);
    }
}
