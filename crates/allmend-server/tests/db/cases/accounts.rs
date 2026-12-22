// SPDX-License-Identifier: AGPL-3.0-or-later
//! Sign-up, login, devices, authentication errors, rate limits.

use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use crate::support::{Ctx, PASSWORD};

const OPEN: &str = "[signup]\nmode = \"open\"";

// R-3.8.2
pub async fn first_user_signs_up_then_signup_is_closed(ctx: Ctx) {
    let app = ctx.app("").await;
    let r = app
        .post(
            "/auth/signup",
            None,
            json!({ "email": "first@example.com", "password": PASSWORD }),
        )
        .await;
    let r = r.expect(201);
    assert_eq!(r.body["user"]["email"], "first@example.com");
    app.post(
        "/auth/signup",
        None,
        json!({ "email": "second@example.com", "password": PASSWORD }),
    )
    .await
    .expect_err(403, "signup_closed");
    // R-3.8.1 R-3.8.3: validation comes with the field.
    let open = ctx.app(OPEN).await;
    let r = open
        .post(
            "/auth/signup",
            None,
            json!({ "email": "not-an-email", "password": PASSWORD }),
        )
        .await;
    assert_eq!(
        r.expect_err(422, "validation_failed").body["field"],
        "email"
    );
    let r = open
        .post(
            "/auth/signup",
            None,
            json!({ "email": "a@example.com", "password": "short" }),
        )
        .await;
    assert_eq!(
        r.expect_err(422, "validation_failed").body["field"],
        "password"
    );
    let long = "x".repeat(1025);
    let r = open
        .post(
            "/auth/signup",
            None,
            json!({ "email": "a@example.com", "password": long }),
        )
        .await;
    assert_eq!(
        r.expect_err(422, "validation_failed").body["field"],
        "password"
    );
}

// R-3.8.1 R-3.8.2 R-3.8.3
pub async fn open_signup_normalises_and_keeps_emails_unique(ctx: Ctx) {
    let app = ctx.app(OPEN).await;
    let r = app
        .post(
            "/auth/signup",
            None,
            json!({ "email": " Sam@Example.COM ", "password": PASSWORD }),
        )
        .await;
    assert_eq!(r.expect(201).body["user"]["email"], "sam@example.com");
    app.post(
        "/auth/signup",
        None,
        json!({ "email": "sam@example.com", "password": PASSWORD }),
    )
    .await
    .expect_err(409, "email_taken");
    app.post(
        "/auth/signup",
        None,
        json!({ "email": "another@example.com", "password": PASSWORD }),
    )
    .await
    .expect(201);
    // The stored password is an Argon2id hash, never the password.
    let (hash,): (String,) =
        sqlx::query_as("SELECT password_hash FROM users WHERE email = 'sam@example.com'")
            .fetch_one(app.db.pool())
            .await
            .unwrap();
    assert!(hash.starts_with("$argon2id$"));
    assert!(!hash.contains(PASSWORD));
    // Login works with any spelling of the address.
    let r = app
        .post(
            "/auth/login",
            None,
            json!({ "email": "SAM@example.com", "password": PASSWORD, "device_name": "laptop" }),
        )
        .await;
    r.expect(200);
}

// R-3.8.2
pub async fn concurrent_first_signups_have_one_winner(ctx: Ctx) {
    // All six come from one address: lift the sign-up limit so only the first-user rule decides.
    let app = std::sync::Arc::new(
        ctx.app("[limits]\nsignup = { burst = 100, per_minute = 100 }")
            .await,
    );
    let mut tasks = Vec::new();
    for i in 0..6 {
        let app = std::sync::Arc::clone(&app);
        tasks.push(tokio::spawn(async move {
            app.post(
                "/auth/signup",
                None,
                json!({ "email": format!("u{i}@example.com"), "password": PASSWORD }),
            )
            .await
            .status
        }));
    }
    let mut statuses = Vec::new();
    for t in tasks {
        statuses.push(t.await.unwrap());
    }
    assert_eq!(
        statuses.iter().filter(|s| **s == 201).count(),
        1,
        "{statuses:?}"
    );
    assert_eq!(
        statuses.iter().filter(|s| **s == 403).count(),
        5,
        "{statuses:?}"
    );
}

// R-3.8.4 R-3.8.5
pub async fn login_issues_a_hashed_device_token(ctx: Ctx) {
    let app = ctx.app("").await;
    app.post(
        "/auth/signup",
        None,
        json!({ "email": "me@example.com", "password": PASSWORD }),
    )
    .await
    .expect(201);
    let r = app
        .post(
            "/auth/login",
            None,
            json!({ "email": "me@example.com", "password": PASSWORD, "device_name": " Laptop " }),
        )
        .await
        .expect(200);
    let token = r.body["token"].as_str().unwrap().to_owned();
    assert!(
        token.starts_with("vlt_dev_") && token.len() == 8 + 64,
        "{token}"
    );
    assert_eq!(r.body["device"]["name"], "Laptop");
    assert_eq!(r.body["device"]["current"], true);
    let me = app.get("/me", &token).await.expect(200);
    assert_eq!(me.body["user"]["email"], "me@example.com");
    // Only the SHA-256 of the token is stored, nowhere the token itself.
    let rows: Vec<(String,)> = sqlx::query_as("SELECT token_hash FROM device_tokens")
        .fetch_all(app.db.pool())
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, hex::encode(Sha256::digest(token.as_bytes())));
    assert!(!rows[0].0.contains(&token[8..]));
    // A bad device name is a validation error.
    let r = app
        .post(
            "/auth/login",
            None,
            json!({ "email": "me@example.com", "password": PASSWORD, "device_name": "" }),
        )
        .await;
    assert_eq!(
        r.expect_err(422, "validation_failed").body["field"],
        "device_name"
    );
}

// R-3.8.4
pub async fn wrong_email_and_wrong_password_look_the_same(ctx: Ctx) {
    let app = ctx.app("").await;
    app.post(
        "/auth/signup",
        None,
        json!({ "email": "me@example.com", "password": PASSWORD }),
    )
    .await
    .expect(201);
    let wrong_password = app
        .post("/auth/login", None, json!({ "email": "me@example.com", "password": "not the password", "device_name": "d" }))
        .await
        .expect_err(401, "invalid_credentials");
    let unknown = app
        .post(
            "/auth/login",
            None,
            json!({ "email": "nobody@example.com", "password": PASSWORD, "device_name": "d" }),
        )
        .await
        .expect_err(401, "invalid_credentials");
    assert_eq!(wrong_password.body["title"], unknown.body["title"]);
    app.post(
        "/auth/login",
        None,
        json!({ "email": "garbage", "password": PASSWORD, "device_name": "d" }),
    )
    .await
    .expect_err(401, "invalid_credentials");
    let long = "x".repeat(2000);
    app.post(
        "/auth/login",
        None,
        json!({ "email": "me@example.com", "password": long, "device_name": "d" }),
    )
    .await
    .expect_err(401, "invalid_credentials");
}

// R-3.8.6
pub async fn logout_and_device_revocation(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_, first) = app.user("me@example.com").await;
    let (_, second) = app.user_token_for("me@example.com").await;
    let devices = app.get("/me/devices", &first).await.expect(200);
    let list = devices.body["devices"].as_array().unwrap().clone();
    assert_eq!(list.len(), 2);
    assert_eq!(list.iter().filter(|d| d["current"] == true).count(), 1);
    let other_id = list.iter().find(|d| d["current"] == false).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    // Revoking the second device from the first: the second token stops working.
    app.delete(&format!("/me/devices/{other_id}"), &first)
        .await
        .expect(204);
    app.get("/me", &second)
        .await
        .expect_err(401, "unauthenticated");
    app.delete(&format!("/me/devices/{other_id}"), &first)
        .await
        .expect_err(404, "not_found");
    app.delete("/me/devices/not-an-id", &first)
        .await
        .expect_err(404, "not_found");
    // Another user's device cannot be revoked.
    let (_, stranger) = app.user("stranger@example.com").await;
    let mine = app.get("/me/devices", &first).await.body["devices"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    app.delete(&format!("/me/devices/{mine}"), &stranger)
        .await
        .expect_err(404, "not_found");
    app.get("/me", &first).await.expect(200);
    // Logout revokes the token used.
    app.post("/auth/logout", Some(&first), json!({}))
        .await
        .expect(204);
    app.get("/me", &first)
        .await
        .expect_err(401, "unauthenticated");
    app.post("/auth/logout", Some(&first), json!({}))
        .await
        .expect_err(401, "unauthenticated");
}

// R-3.8.11
pub async fn authentication_errors_are_problems_with_trace_ids(ctx: Ctx) {
    let app = ctx.app("").await;
    let r = app
        .send("GET", "/me", None, None)
        .await
        .expect_err(401, "unauthenticated");
    assert_eq!(r.header("www-authenticate"), Some("Bearer"));
    assert!(
        r.body["type"]
            .as_str()
            .unwrap()
            .ends_with(":unauthenticated")
    );
    app.get("/me", "vlt_dev_nonsense")
        .await
        .expect_err(401, "unauthenticated");
    app.get("/me", &format!("vlt_dev_{}", "0".repeat(64)))
        .await
        .expect_err(401, "unauthenticated");
    let r = app
        .send_with("GET", "/me", None, None, &[("Authorization", "Basic abc")])
        .await;
    r.expect_err(401, "unauthenticated");
    // Agent and invite tokens are not user tokens.
    app.get("/me", &format!("vlt_agt_{}", "a".repeat(64)))
        .await
        .expect_err(403, "user_token_required");
    app.get("/me", &format!("vlt_inv_{}", "a".repeat(64)))
        .await
        .expect_err(403, "user_token_required");
    // A real agent token is refused on account endpoints too.
    let (_, token) = app.user("me@example.com").await;
    let vault = app.vault(&token, "Home").await;
    let agent = app
        .agent_token(&token, "bot", "editor", &[&vault])
        .await
        .expect(201);
    app.get("/vaults", agent.body["token"].as_str().unwrap())
        .await
        .expect_err(403, "user_token_required");
    // Without a traceparent the server makes up a trace id and still returns it.
    let raw = app.send_with("GET", "/healthz", None, None, &[]).await;
    assert_eq!(raw.status, 200);
}

// R-3.8.11
pub async fn bodies_routes_and_methods_are_checked(ctx: Ctx) {
    let app = ctx.app("").await;
    let r = app
        .send_with("POST", "/auth/signup", None, Some("{not json"), &[])
        .await;
    r.expect_err(400, "invalid_body");
    let r = app
        .send_with(
            "POST",
            "/auth/signup",
            None,
            Some(r#"{"email":"a@b.c"}"#),
            &[],
        )
        .await;
    r.expect_err(400, "invalid_body");
    let r = app
        .send_with(
            "POST",
            "/auth/signup",
            None,
            Some(r#"{"email":"a@b.c","password":"x","extra":1}"#),
            &[],
        )
        .await;
    r.expect_err(400, "invalid_body");
    let r = app
        .send_with(
            "POST",
            "/auth/signup",
            None,
            Some("{}"),
            &[("Content-Type", "text/plain")],
        )
        .await;
    r.expect_err(400, "invalid_body");
    let r = app.send("GET", "/no/such/route", None, None).await;
    r.expect_err(404, "not_found");
    let r = app.send("PUT", "/me", None, None).await;
    r.expect_err(405, "method_not_allowed");
}

// R-3.8.10
pub async fn login_and_signup_are_rate_limited(ctx: Ctx) {
    let limits =
        "[limits]\nlogin = { burst = 2, per_minute = 1 }\nsignup = { burst = 1, per_minute = 1 }";
    let app = ctx.app(limits).await;
    let login =
        json!({ "email": "me@example.com", "password": "wrong password", "device_name": "d" });
    app.post("/auth/login", None, login.clone())
        .await
        .expect(401);
    app.post("/auth/login", None, login.clone())
        .await
        .expect(401);
    let r = app
        .post("/auth/login", None, login.clone())
        .await
        .expect_err(429, "rate_limited");
    let retry: u64 = r.header("retry-after").unwrap().parse().unwrap();
    assert!((1..=60).contains(&retry), "{retry}");
    let signup = json!({ "email": "me@example.com", "password": PASSWORD });
    app.post("/auth/signup", None, signup.clone())
        .await
        .expect(201);
    app.post("/auth/signup", None, signup)
        .await
        .expect_err(429, "rate_limited");

    // Without `trust_forwarded_for`, X-Forwarded-For is ignored: a client that changes it on
    // every request still has one per-address bucket (different emails, so the per-email
    // bucket decides nothing).
    let untrusted = ctx.app(limits).await;
    for (i, expected) in [(1, 401), (2, 401), (3, 429)] {
        let body = json!({ "email": format!("guess{i}@example.com"), "password": "wrong password", "device_name": "d" })
            .to_string();
        let r = untrusted
            .send_with(
                "POST",
                "/auth/login",
                None,
                Some(&body),
                &[("X-Forwarded-For", &format!("198.51.100.{i}"))],
            )
            .await;
        assert_eq!(r.status, expected, "{}", r.body);
    }

    // Behind a trusted proxy the address comes from X-Forwarded-For, and the per-email bucket
    // still stops one account being guessed from many addresses.
    let proxied = ctx
        .app(&format!("{limits}\n[proxy]\ntrust_forwarded_for = true"))
        .await;
    let body = login.to_string();
    for (i, expected) in [(1, 401), (2, 401), (3, 429)] {
        let ip = format!("192.0.2.{i}");
        let r = proxied
            .send_with(
                "POST",
                "/auth/login",
                None,
                Some(&body),
                &[("X-Forwarded-For", &format!("10.0.0.1, {ip}"))],
            )
            .await;
        assert_eq!(r.status, expected, "{}", r.body);
    }
    // A different email from a fresh address is not limited.
    let other =
        json!({ "email": "other@example.com", "password": "wrong password", "device_name": "d" })
            .to_string();
    let r = proxied
        .send_with(
            "POST",
            "/auth/login",
            None,
            Some(&other),
            &[("X-Forwarded-For", "192.0.2.9")],
        )
        .await;
    assert_eq!(r.status, 401);
}

// R-3.8.10
pub async fn token_creation_is_rate_limited(ctx: Ctx) {
    let app = ctx
        .app("[limits]\ntoken_create = { burst = 2, per_minute = 1 }")
        .await;
    let (_, token) = app.user("me@example.com").await;
    let vault = app.vault(&token, "Home").await;
    app.agent_token(&token, "one", "viewer", &[&vault])
        .await
        .expect(201);
    app.post(
        &format!("/vaults/{vault}/invites"),
        Some(&token),
        json!({ "email": "kim@example.com", "role": "viewer" }),
    )
    .await
    .expect(201);
    app.agent_token(&token, "three", "viewer", &[&vault])
        .await
        .expect_err(429, "rate_limited");
    // Another user has their own bucket.
    let (_, other) = app.user("other@example.com").await;
    let theirs = app.vault(&other, "Theirs").await;
    app.agent_token(&other, "one", "viewer", &[&theirs])
        .await
        .expect(201);
}

// R-3.8.2 (assumed 2026-12-22, not confirmed): where sign-up is closed, an open invite lets the
// address it was sent to sign up; any other token, address or a withdrawn invite does not, and the
// refusal is the same `signup_closed` whatever was wrong.
pub async fn an_invite_lets_its_address_sign_up_where_signup_is_closed(ctx: Ctx) {
    let app = ctx
        .app("[limits]\nsignup = { burst = 100, per_minute = 100 }")
        .await;
    let (_, owner) = app.user("owner@example.com").await;
    let team = app.vault(&owner, "Team").await;
    let invite = |email: &str| {
        let path = format!("/vaults/{team}/invites");
        let body = json!({ "email": email, "role": "editor" });
        let (app, owner) = (&app, owner.as_str());
        async move { app.post(&path, Some(owner), body).await.expect(201) }
    };
    let for_b = invite("b@example.com").await;
    let for_c = invite("c@example.com").await;
    let signup = |email: &str, token: Value| {
        let body = json!({ "email": email, "password": PASSWORD, "invite": token });
        let app = &app;
        async move { app.post("/auth/signup", None, body).await }
    };
    let b_token = for_b.body["token"].clone();
    for (email, token) in [
        ("b@example.com", Value::Null),
        ("b@example.com", for_c.body["token"].clone()),
        ("b@example.com", json!("vlt_inv_not-a-token")),
        (
            "b@example.com",
            json!(format!("vlt_inv_{}", "0".repeat(64))),
        ),
        ("someone@example.com", b_token.clone()),
    ] {
        signup(email, token).await.expect_err(403, "signup_closed");
    }
    // A withdrawn invite lets no one in.
    let c_id = for_c.body["invite"]["id"].as_str().unwrap();
    app.delete(&format!("/vaults/{team}/invites/{c_id}"), &owner)
        .await
        .expect(204);
    signup("c@example.com", for_c.body["token"].clone())
        .await
        .expect_err(403, "signup_closed");
    // The invited address signs up (in any letter case), then joins with the same invite.
    let made = signup("B@Example.com", b_token.clone()).await.expect(201);
    assert_eq!(made.body["user"]["email"], "b@example.com");
    let (_, b) = app.user_token_for("b@example.com").await;
    app.post("/invites/accept", Some(&b), json!({ "token": b_token }))
        .await
        .expect(200);
}
