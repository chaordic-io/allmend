// SPDX-License-Identifier: AGPL-3.0-or-later
//! The web app's server side (docs/proposals/app-sync.md step 3): the session cookie and its
//! client header (R-3.8.17), client error reports (R-3.8.18), and the web app's files (R-3.8.19).

use opentelemetry::KeyValue;
use opentelemetry::metrics::MeterProvider as _;
use opentelemetry_sdk::metrics::data::{AggregatedMetrics, MetricData};
use opentelemetry_sdk::metrics::{InMemoryMetricExporter, PeriodicReader, SdkMeterProvider};
use serde_json::{Value, json};

use crate::support::{App, Ctx, PASSWORD, logs, put, sha};

pub const WEB: (&str, &str) = ("X-Allmend-Client", "web");

/// Signs `email` up and in with `"session": "cookie"`; the `Cookie` header value to send.
pub async fn cookie_login(app: &App, email: &str) -> String {
    app.post(
        "/auth/signup",
        None,
        json!({ "email": email, "password": PASSWORD }),
    )
    .await
    .expect(201);
    let r = app
        .post(
            "/auth/login",
            None,
            json!({ "email": email, "password": PASSWORD, "device_name": "Browser", "session": "cookie" }),
        )
        .await
        .expect(200);
    // The token is never in the body: the web app's scripts never see it.
    assert!(r.body.get("token").is_none(), "{}", r.body);
    assert_eq!(r.body["user"]["email"], email);
    let set = r.header("set-cookie").expect("a session cookie").to_owned();
    for attr in ["HttpOnly", "Secure", "SameSite=Strict", "Path=/"] {
        assert!(set.split("; ").any(|a| a == attr), "{set} lacks {attr}");
    }
    let pair = set.split(';').next().unwrap().to_owned();
    assert!(pair.starts_with("allmend_session=vlt_dev_"), "{pair}");
    pair
}

pub async fn with_cookie(
    app: &App,
    method: &str,
    path: &str,
    cookie: &str,
    body: Option<&Value>,
    web: bool,
) -> crate::support::Resp {
    let mut headers = vec![("Cookie", cookie)];
    if web {
        headers.push(WEB);
    }
    app.send_with(
        method,
        path,
        None,
        body.map(ToString::to_string).as_deref(),
        &headers,
    )
    .await
}

// R-3.8.17: the web app signs in by cookie; every route a device token reaches works with it,
// and every request that changes anything needs the client header.
pub async fn a_cookie_session_reaches_the_device_routes_with_its_header(ctx: Ctx) {
    let app = ctx.app("").await;
    let cookie = cookie_login(&app, "web@example.com").await;
    let me = with_cookie(&app, "GET", "/me", &cookie, None, false)
        .await
        .expect(200);
    assert_eq!(me.body["user"]["email"], "web@example.com");
    // A change without the header is refused before anything happens.
    let body = json!({ "name": "Web" });
    with_cookie(&app, "POST", "/vaults", &cookie, Some(&body), false)
        .await
        .expect_err(403, "client_header_required");
    assert_eq!(
        with_cookie(&app, "GET", "/vaults", &cookie, None, false)
            .await
            .expect(200)
            .body["vaults"],
        json!([])
    );
    let made = with_cookie(&app, "POST", "/vaults", &cookie, Some(&body), true)
        .await
        .expect(201);
    let vault = made.body["vault"]["id"].as_str().unwrap().to_owned();
    // The sync routes: a blob, a change, the head and the manifest.
    let content = "# Inbox\n";
    let hash = sha(content);
    let r = app
        .send_with(
            "PUT",
            &format!("/vaults/{vault}/blobs/{hash}"),
            None,
            Some(content),
            &[
                ("Content-Type", "application/octet-stream"),
                ("Cookie", &cookie),
            ],
        )
        .await;
    assert_eq!(r.expect_err(403, "client_header_required").status, 403);
    let r = app
        .send_with(
            "PUT",
            &format!("/vaults/{vault}/blobs/{hash}"),
            None,
            Some(content),
            &[
                ("Content-Type", "application/octet-stream"),
                ("Cookie", &cookie),
                WEB,
            ],
        )
        .await;
    assert_eq!(r.status, 204, "{}", r.body);
    let change = json!({ "ops": [put("Inbox.md", content, None)] });
    let path = format!("/vaults/{vault}/changes");
    with_cookie(&app, "POST", &path, &cookie, Some(&change), false)
        .await
        .expect_err(403, "client_header_required");
    with_cookie(&app, "POST", &path, &cookie, Some(&change), true)
        .await
        .expect(201);
    let head = with_cookie(
        &app,
        "GET",
        &format!("/vaults/{vault}/head"),
        &cookie,
        None,
        false,
    )
    .await
    .expect(200);
    assert_eq!(head.body["rev"], 1);
    let manifest = with_cookie(
        &app,
        "GET",
        &format!("/vaults/{vault}/manifest"),
        &cookie,
        None,
        false,
    )
    .await
    .expect(200);
    assert_eq!(manifest.body["files"]["Inbox.md"], hash);
    // Logging out revokes the device and removes the cookie.
    with_cookie(&app, "POST", "/auth/logout", &cookie, None, false)
        .await
        .expect_err(403, "client_header_required");
    let out = with_cookie(&app, "POST", "/auth/logout", &cookie, None, true)
        .await
        .expect(204);
    let cleared = out.header("set-cookie").unwrap();
    assert!(
        cleared.starts_with("allmend_session=;") && cleared.contains("Max-Age=0"),
        "{cleared}"
    );
    with_cookie(&app, "GET", "/me", &cookie, None, false)
        .await
        .expect_err(401, "unauthenticated");
}

// R-3.8.17: a bearer token wins over a cookie, needs no client header, and a cookie holds only
// a device token.
pub async fn a_bearer_token_wins_and_a_cookie_holds_only_device_tokens(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_, token) = app.user("cli@example.com").await;
    let vault = app.vault(&token, "Home").await;
    // A bearer request is as before: no header needed, whatever cookie comes with it.
    let r = app
        .send_with(
            "POST",
            "/vaults",
            Some(&token),
            Some(&json!({ "name": "Second" }).to_string()),
            &[("Cookie", "allmend_session=vlt_dev_wrong")],
        )
        .await;
    assert_eq!(r.expect(201).status, 201);
    // An agent token in the cookie is not a session.
    let agent = app
        .agent_token(&token, "bot", "editor", &[&vault])
        .await
        .expect(201);
    let secret = agent.body["token"].as_str().unwrap();
    let cookie = format!("allmend_session={secret}");
    with_cookie(
        &app,
        "GET",
        &format!("/vaults/{vault}/head"),
        &cookie,
        None,
        false,
    )
    .await
    .expect_err(401, "unauthenticated");
    // Nor is a token that isn't one, or no cookie at all.
    with_cookie(&app, "GET", "/me", "allmend_session=nonsense", None, false)
        .await
        .expect_err(401, "unauthenticated");
    with_cookie(&app, "GET", "/me", "theme=dark", None, false)
        .await
        .expect_err(401, "unauthenticated");
}

// R-3.8.13, R-3.8.17: a cookie reaches only its own user's vaults (tenant isolation).
pub async fn a_cookie_session_stays_in_its_own_vaults(ctx: Ctx) {
    let app = ctx.app("[signup]\nmode = \"open\"").await;
    let (_, alice) = app.user("alice@example.com").await;
    let a = app.vault(&alice, "A").await;
    app.write(&alice, &a, "Inbox.md", "# Alice\n", None)
        .await
        .expect(201);
    let bob = cookie_login(&app, "bob@example.com").await;
    for path in [
        format!("/vaults/{a}"),
        format!("/vaults/{a}/head"),
        format!("/vaults/{a}/manifest"),
        format!("/vaults/{a}/changes?since=0"),
        format!("/vaults/{a}/blobs/{}", sha("# Alice\n")),
        format!("/vaults/{a}/members"),
    ] {
        with_cookie(&app, "GET", &path, &bob, None, false)
            .await
            .expect_err(404, "not_found");
    }
    let change = json!({ "ops": [put("Bob.md", "x", None)] });
    with_cookie(
        &app,
        "POST",
        &format!("/vaults/{a}/changes"),
        &bob,
        Some(&change),
        true,
    )
    .await
    .expect_err(404, "not_found");
    let listed = with_cookie(&app, "GET", "/vaults", &bob, None, false)
        .await
        .expect(200);
    assert_eq!(listed.body["vaults"], json!([]));
}

fn client_error_counts(exporter: &InMemoryMetricExporter) -> Vec<(Vec<(String, String)>, u64)> {
    let mut out = Vec::new();
    for resource in exporter.get_finished_metrics().unwrap() {
        for scope in resource.scope_metrics() {
            for metric in scope.metrics() {
                if metric.name() != allmend_server::telemetry::CLIENT_ERRORS {
                    continue;
                }
                if let AggregatedMetrics::U64(MetricData::Sum(sum)) = metric.data() {
                    for p in sum.data_points() {
                        let mut labels: Vec<(String, String)> = p
                            .attributes()
                            .map(|kv: &KeyValue| (kv.key.to_string(), kv.value.to_string()))
                            .collect();
                        labels.sort();
                        out.push((labels, p.value()));
                    }
                }
            }
        }
    }
    out
}

fn report(platform: &str) -> Value {
    json!({
        "code": "internal",
        "operation": "queryTasks",
        "detail": "index broken\u{1b}[0m",
        "app_version": "0.1.6",
        "platform": platform,
    })
}

// R-3.8.18: an app's internal error is logged once at error level with the request's trace id,
// and counted by platform and code only; reports are checked and limited per device.
pub async fn client_errors_are_logged_once_counted_and_limited(ctx: Ctx) {
    let exporter = InMemoryMetricExporter::default();
    let provider = SdkMeterProvider::builder()
        .with_reader(PeriodicReader::builder(exporter.clone()).build())
        .build();
    let app = ctx
        .app_with_meter(
            "[limits]\nclient_errors = { burst = 3, per_minute = 1 }",
            &provider.meter("test"),
        )
        .await;
    let (_, token) = app.user("me@example.com").await;
    let r = app
        .post("/client-errors", Some(&token), report("linux"))
        .await
        .expect(204);
    let errors = logs::take(&ctx.prefix);
    assert_eq!(errors.len(), 1, "{errors:#?}");
    let line = &errors[0];
    assert_eq!(line.trace_id.as_deref(), r.header("x-trace-id"));
    assert!(line.text.contains("client error reported"), "{line:?}");
    assert!(line.text.contains("queryTasks"), "{line:?}");
    // The free-text detail can name the user's notes: logged at debug only, never in the
    // error line (R-3.8.18; assumed 2026-12-22, not confirmed, docs/assumptions/app-sync.md).
    assert!(!line.text.contains("index broken"), "{line:?}");
    assert!(
        !line.text.contains('\u{1b}'),
        "control characters are dropped: {line:?}"
    );
    assert!(
        !line.text.contains("me@example.com"),
        "no email in the log: {line:?}"
    );
    // Checked: nothing logged for a refused report.
    let mut bad = report("linux");
    bad["platform"] = json!("amiga");
    let r = app.post("/client-errors", Some(&token), bad).await;
    assert_eq!(
        r.expect_err(422, "validation_failed").body["field"],
        "platform"
    );
    let mut bad = report("linux");
    bad["code"] = json!("two words");
    let r = app.post("/client-errors", Some(&token), bad).await;
    assert_eq!(r.expect_err(422, "validation_failed").body["field"], "code");
    let mut bad = report("linux");
    bad["extra"] = json!(1);
    app.post("/client-errors", Some(&token), bad)
        .await
        .expect_err(400, "invalid_body");
    // Signed in as a user only.
    app.post("/client-errors", None, report("web"))
        .await
        .expect_err(401, "unauthenticated");
    let vault = app.vault(&token, "Home").await;
    let agent = app
        .agent_token(&token, "bot", "editor", &[&vault])
        .await
        .expect(201);
    app.post(
        "/client-errors",
        Some(agent.body["token"].as_str().unwrap()),
        report("web"),
    )
    .await
    .expect_err(403, "user_token_required");
    // Limited per device: the burst of 3 was used by the three checked reports above and the
    // first one; another device of the same user still reports.
    app.post("/client-errors", Some(&token), report("linux"))
        .await
        .expect_err(429, "rate_limited");
    let (_, other) = app.user_token_for("me@example.com").await;
    app.post("/client-errors", Some(&other), report("web"))
        .await
        .expect(204);
    assert_eq!(logs::take(&ctx.prefix).len(), 1);
    // A code the app does not send is counted as `other`, so no client makes new metric
    // series; the log line keeps the code (R-3.8.18; assumed 2026-12-22, not confirmed).
    let mut unknown = report("web");
    unknown["code"] = json!("made:up-1");
    app.post("/client-errors", Some(&other), unknown)
        .await
        .expect(204);
    let errors = logs::take(&ctx.prefix);
    assert!(
        errors.len() == 1 && errors[0].text.contains("made:up-1"),
        "{errors:#?}"
    );
    provider.force_flush().unwrap();
    let mut counts = client_error_counts(&exporter);
    counts.sort();
    let label = |code: &str, p: &str| {
        vec![
            ("code".to_owned(), code.to_owned()),
            ("platform".to_owned(), p.to_owned()),
        ]
    };
    assert_eq!(
        counts,
        vec![
            (label("internal", "linux"), 1),
            (label("internal", "web"), 1),
            (label("other", "web"), 1),
        ]
    );
}

/// A web build in a temporary folder: `index.html` and one script.
fn web_build() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("index.html"),
        "<!doctype html><title>Allmend</title>",
    )
    .unwrap();
    std::fs::create_dir(dir.path().join("assets")).unwrap();
    std::fs::write(dir.path().join("assets/app.js"), "console.log(1)").unwrap();
    dir
}

// R-3.8.19: with `[web] dir`, the web app's files are served at `/`, with headers that keep
// other sites from framing them; the API answers as before.
pub async fn the_web_app_is_served_beside_the_api(ctx: Ctx) {
    let build = web_build();
    let dir = build.path().display().to_string().replace('\\', "\\\\");
    let app = ctx.app(&format!("[web]\ndir = \"{dir}\"")).await;
    for path in ["/", "/index.html"] {
        let r = app.send("GET", path, None, None).await;
        assert_eq!(r.status, 200, "{path}");
        assert!(r.text.contains("<title>Allmend</title>"), "{path}");
        assert!(r.header("content-type").unwrap().starts_with("text/html"));
        assert_eq!(
            r.header("content-security-policy"),
            Some("frame-ancestors 'none'")
        );
        assert_eq!(r.header("x-frame-options"), Some("DENY"));
        assert_eq!(r.header("x-content-type-options"), Some("nosniff"));
        assert_eq!(r.header("referrer-policy"), Some("no-referrer"));
    }
    let js = app.send("GET", "/assets/app.js", None, None).await;
    assert_eq!(js.status, 200);
    assert!(
        js.header("content-type").unwrap().contains("javascript"),
        "{:?}",
        js.headers
    );
    // Nothing outside the folder, nothing that isn't there, and no other method.
    for path in [
        "/../Cargo.toml",
        "/assets/../../etc/passwd",
        "/%2e%2e/etc/passwd",
        "/missing.js",
    ] {
        app.send("GET", path, None, None)
            .await
            .expect_err(404, "not_found");
    }
    app.send("POST", "/index.html", None, Some(&json!({})))
        .await
        .expect_err(404, "not_found");
    // The API is unchanged.
    app.send("GET", "/healthz", None, None).await.expect(200);
    app.send("GET", "/me", None, None)
        .await
        .expect_err(401, "unauthenticated");
    // Without `[web] dir` there is no web app.
    let plain = ctx.app("").await;
    plain
        .send("GET", "/", None, None)
        .await
        .expect_err(404, "not_found");
}
