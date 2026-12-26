// SPDX-License-Identifier: AGPL-3.0-or-later
//! R-3.8.23: what an operator manages on the Server page besides the operators: who may sign up,
//! and disabling and removing accounts (product owner 2026-12-25, decision
//! 2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-; what disabling stops
//! and what removal takes confirmed 2026-12-26, docs/assumptions/app-sync.md#a166 to #a168).

use std::time::Duration;

use allmend_server::config::{GcConfig, SignupMode};
use allmend_server::db::{Backend, StoreError};
use allmend_server::ids::UserId;
use serde_json::json;

use crate::support::{App, Ctx, PASSWORD, Resp};

fn disabled(id: &UserId) -> String {
    format!("/server/accounts/{id}/disabled")
}

fn account(id: &UserId) -> String {
    format!("/server/accounts/{id}")
}

async fn info_signup(a: &App) -> String {
    let r = a.send("GET", "/info", None, None).await.expect(200);
    r.body["signup"].as_str().unwrap().to_owned()
}

async fn set_signup(a: &App, token: &str, mode: &str) -> Resp {
    a.send(
        "PUT",
        "/server/signup",
        Some(token),
        Some(&json!({ "mode": mode })),
    )
    .await
}

async fn sign_up(a: &App, email: &str) -> Resp {
    a.post(
        "/auth/signup",
        None,
        json!({ "email": email, "password": PASSWORD }),
    )
    .await
}

async fn login(a: &App, email: &str) -> Resp {
    a.post(
        "/auth/login",
        None,
        json!({ "email": email, "password": PASSWORD, "device_name": "laptop" }),
    )
    .await
}

/// The operator's list: (email, disabled), oldest first.
async fn listed(a: &App, token: &str) -> Vec<(String, bool)> {
    let r = a.get("/server/accounts", token).await.expect(200);
    r.body["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| {
            (
                x["email"].as_str().unwrap().to_owned(),
                x["disabled"].as_bool().unwrap(),
            )
        })
        .collect()
}

/// The first account (the operator) and a second one, five seconds later.
async fn two(a: &App) -> ((UserId, String), (UserId, String)) {
    let first = a.user("first@example.com").await;
    a.clock.advance(5);
    (first, a.user("second@example.com").await)
}

pub async fn an_operator_sets_who_may_sign_up(ctx: Ctx) {
    let a = ctx.app("").await;
    let ((_, first), (_, second)) = two(&a).await;
    assert_eq!(info_signup(&a).await, "invite", "the config file's mode");
    sign_up(&a, "late@example.com")
        .await
        .expect_err(403, "signup_closed");
    // Open: stored, it wins over the config file's mode.
    let r = set_signup(&a, &first, "open").await.expect(200);
    assert_eq!(r.body, json!({ "signup": "open" }));
    assert_eq!(info_signup(&a).await, "open");
    assert_eq!(
        a.db.stored_signup_mode().await.unwrap(),
        Some(SignupMode::Open)
    );
    sign_up(&a, "late@example.com").await.expect(201);
    // Back to the config file's: nothing is stored, the file holds again.
    let r = set_signup(&a, &first, "invite").await.expect(200);
    assert_eq!(r.body, json!({ "signup": "invite" }));
    assert_eq!(a.db.stored_signup_mode().await.unwrap(), None);
    sign_up(&a, "later@example.com")
        .await
        .expect_err(403, "signup_closed");
    // Anyone else gets the 404 a route that isn't there gets, a malformed body too.
    set_signup(&a, &second, "open")
        .await
        .expect_err(404, "not_found");
    a.send(
        "PUT",
        "/server/signup",
        Some(&second),
        Some(&json!({ "mode": 1 })),
    )
    .await
    .expect_err(404, "not_found");
    a.send(
        "PUT",
        "/server/signup",
        None,
        Some(&json!({ "mode": "open" })),
    )
    .await
    .expect_err(401, "unauthenticated");
    // The operator's malformed body, or a mode there is no choosing.
    for mode in ["first-user", "anyone"] {
        set_signup(&a, &first, mode)
            .await
            .expect_err(400, "invalid_body");
    }
    assert_eq!(info_signup(&a).await, "invite");

    // A server whose file opens sign-up is closed by the operator, and opened again.
    let open = ctx.app("[signup]\nmode = \"open\"").await;
    let (_, op) = open.user("op@example.com").await;
    set_signup(&open, &op, "invite").await.expect(200);
    assert_eq!(
        open.db.stored_signup_mode().await.unwrap(),
        Some(SignupMode::FirstUser)
    );
    assert_eq!(info_signup(&open).await, "invite");
    sign_up(&open, "late@example.com")
        .await
        .expect_err(403, "signup_closed");
    set_signup(&open, &op, "open").await.expect(200);
    assert_eq!(open.db.stored_signup_mode().await.unwrap(), None);
    sign_up(&open, "late@example.com").await.expect(201);
}

pub async fn a_disabled_account_is_refused_until_it_is_enabled(ctx: Ctx) {
    let a = ctx.app("").await;
    let ((_, first), (second_id, second)) = two(&a).await;
    let vault = a.vault(&second, "Notes").await;
    a.write(&second, &vault, "a.md", "kept\n", None)
        .await
        .expect(201);
    let agent = a.agent_token(&second, "scout", "editor", &[&vault]).await;
    let agent = agent.body["token"].as_str().unwrap().to_owned();
    let head = format!("/vaults/{vault}/head");
    a.send("PUT", &disabled(&second_id), Some(&first), None)
        .await
        .expect(204);
    // Disabling it again changes nothing.
    a.send("PUT", &disabled(&second_id), Some(&first), None)
        .await
        .expect(204);
    assert_eq!(
        listed(&a, &first).await,
        [
            ("first@example.com".to_owned(), false),
            ("second@example.com".to_owned(), true)
        ]
    );
    // Its device token, its agent token and its password: all refused, as unknown ones are.
    a.get("/me", &second)
        .await
        .expect_err(401, "unauthenticated");
    a.get(&head, &agent)
        .await
        .expect_err(401, "unauthenticated");
    login(&a, "second@example.com")
        .await
        .expect_err(401, "invalid_credentials");
    // Enabled again: nothing of it was removed.
    a.delete(&disabled(&second_id), &first).await.expect(204);
    a.get("/me", &second).await.expect(200);
    a.get(&head, &agent).await.expect(200);
    login(&a, "second@example.com").await.expect(200);
    let r = a
        .get(&format!("/vaults/{vault}/manifest"), &second)
        .await
        .expect(200);
    assert!(r.text.contains("a.md"), "{}", r.text);
    assert_eq!(
        listed(&a, &first).await,
        [
            ("first@example.com".to_owned(), false),
            ("second@example.com".to_owned(), false)
        ]
    );
}

/// An operator disables and removes others, never their own account, so the last operator who
/// can sign in always stays one; a disabled operator doesn't count as one who can.
pub async fn an_operator_never_disables_or_removes_their_own_account(ctx: Ctx) {
    let a = ctx.app("").await;
    let ((first_id, first), (second_id, second)) = two(&a).await;
    a.send("PUT", &disabled(&first_id), Some(&first), None)
        .await
        .expect_err(403, "forbidden");
    a.delete(&account(&first_id), &first)
        .await
        .expect_err(403, "forbidden");
    // Shared, one disables the other; the one left can't step down.
    a.send(
        "PUT",
        &format!("/server/accounts/{second_id}/operator"),
        Some(&first),
        None,
    )
    .await
    .expect(204);
    a.send("PUT", &disabled(&first_id), Some(&second), None)
        .await
        .expect(204);
    a.delete(&format!("/server/accounts/{second_id}/operator"), &second)
        .await
        .expect_err(409, "last_operator");
    // The disabled operator, checked again under the lock, changes nothing.
    let now = a.clock.now();
    let r =
        a.db.set_account_disabled(&first_id, &second_id, true, now)
            .await;
    assert!(matches!(r, Err(StoreError::NotFound)), "{r:?}");
    let r = a.db.remove_account(&first_id, &second_id, now).await;
    assert!(matches!(r, Err(StoreError::NotFound)), "{r:?}");
    let r =
        a.db.set_signup_mode(&first_id, Some(SignupMode::Open), now)
            .await;
    assert!(matches!(r, Err(StoreError::NotFound)), "{r:?}");
    a.get("/me", &second).await.expect(200);
    // Enabled again, the first account can take over.
    a.delete(&disabled(&first_id), &second).await.expect(204);
    a.delete(&format!("/server/accounts/{second_id}/operator"), &second)
        .await
        .expect(204);
    assert!(a.db.is_operator(&first_id).await.unwrap());
}

/// Two operators disabling each other at once: exactly one wins, and one stays able to sign in.
pub async fn operators_disabling_each_other_leave_one(ctx: Ctx) {
    let a = ctx.app("").await;
    let ((first_id, first), (second_id, second)) = two(&a).await;
    a.send(
        "PUT",
        &format!("/server/accounts/{second_id}/operator"),
        Some(&first),
        None,
    )
    .await
    .expect(204);
    let (one, other) = futures_util::future::join(
        a.send("PUT", &disabled(&second_id), Some(&first), None),
        a.send("PUT", &disabled(&first_id), Some(&second), None),
    )
    .await;
    let mut statuses = [one.status, other.status];
    statuses.sort_unstable();
    assert_eq!(statuses[0], 204, "one wins");
    assert!(
        statuses[1] == 401 || statuses[1] == 404,
        "the other is no operator who can sign in by then: {statuses:?}"
    );
    let me = [
        a.get("/me", &first).await.status,
        a.get("/me", &second).await.status,
    ];
    assert_eq!(
        me.iter().filter(|s| **s == 200).count(),
        1,
        "exactly one still signs in"
    );
}

pub async fn removing_an_account_takes_its_access_and_keeps_its_history(ctx: Ctx) {
    let a = ctx.app("").await;
    let (_, first) = a.user("first@example.com").await;
    a.clock.advance(5);
    let team = a.vault(&first, "Team").await;
    let (second_id, second) = a
        .member(&first, &team, "second@example.com", "editor")
        .await;
    a.write(&second, &team, "theirs.md", "by second\n", None)
        .await
        .expect(201);
    let agent = a.agent_token(&second, "scout", "editor", &[&team]).await;
    let agent = agent.body["token"].as_str().unwrap().to_owned();
    let own = a.vault(&second, "Own").await;
    // While it owns a vault, it stays: the vault would be left without an account owner.
    a.delete(&account(&second_id), &first)
        .await
        .expect_err(409, "account_owner");
    a.get("/me", &second).await.expect(200);
    // Deleted, the vault no longer holds it; removed, it goes with its access.
    a.delete(&format!("/vaults/{own}"), &second)
        .await
        .expect(204);
    a.delete(&account(&second_id), &first).await.expect(204);
    a.get("/me", &second)
        .await
        .expect_err(401, "unauthenticated");
    a.get(&format!("/vaults/{team}/head"), &agent)
        .await
        .expect_err(401, "unauthenticated");
    login(&a, "second@example.com")
        .await
        .expect_err(401, "invalid_credentials");
    assert_eq!(
        listed(&a, &first).await,
        [("first@example.com".to_owned(), false)]
    );
    let members = a
        .get(&format!("/vaults/{team}/members"), &first)
        .await
        .expect(200);
    assert_eq!(members.body["members"].as_array().unwrap().len(), 1);
    // History keeps naming it as it wrote.
    let changes = a
        .get(
            &format!("/vaults/{team}/changes?since=0&limit=1000"),
            &first,
        )
        .await
        .expect(200);
    let actors: Vec<&str> = changes.body["changes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["actor"].as_str())
        .collect();
    assert!(
        actors.contains(&format!("user:{second_id}").as_str()),
        "{actors:?}"
    );
    for table in ["device_tokens", "agent_tokens", "memberships", "users"] {
        assert_eq!(rows_for(&a, table, &second_id).await, 0, "{table}");
    }
    // Its deleted vault can no longer be restored, and the next GC pass purges it, its 30 days
    // or not.
    a.send(
        "POST",
        &format!("/vaults/{own}/restore"),
        Some(&first),
        None,
    )
    .await
    .expect_err(404, "not_found");
    allmend_server::server::gc_once(&a.state, &GcConfig::default()).await;
    let (left,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM vaults WHERE id = $1")
        .bind(own.as_str())
        .fetch_one(a.db.pool())
        .await
        .unwrap();
    assert_eq!(left, 0, "purged");
    // The address is free again: the operator can let it sign up anew.
    set_signup(&a, &first, "open").await.expect(200);
    sign_up(&a, "second@example.com").await.expect(201);
}

/// The rows of `table` that name the account.
async fn rows_for(a: &App, table: &str, user: &UserId) -> i64 {
    let sql = match table {
        "device_tokens" => "SELECT COUNT(*) FROM device_tokens WHERE user_id = $1",
        "agent_tokens" => "SELECT COUNT(*) FROM agent_tokens WHERE created_by = $1",
        "memberships" => "SELECT COUNT(*) FROM memberships WHERE user_id = $1",
        "users" => "SELECT COUNT(*) FROM users WHERE id = $1",
        other => panic!("no table {other}"),
    };
    let (n,): (i64,) = sqlx::query_as(sql)
        .bind(user.as_str())
        .fetch_one(a.db.pool())
        .await
        .unwrap();
    n
}

pub async fn only_an_operator_disables_or_removes_accounts(ctx: Ctx) {
    let a = ctx.app("").await;
    let ((first_id, first), (_, second)) = two(&a).await;
    let vault = a.vault(&first, "Ops").await;
    let agent = a.agent_token(&first, "scout", "editor", &[&vault]).await;
    let agent = agent.body["token"].as_str().unwrap().to_owned();
    for (method, path) in [
        ("PUT", disabled(&first_id)),
        ("DELETE", disabled(&first_id)),
        ("DELETE", account(&first_id)),
    ] {
        // Anyone else, an agent token too, gets the 404 a route that isn't there gets.
        for token in [&second, &agent] {
            a.send(method, &path, Some(token), None)
                .await
                .expect_err(404, "not_found");
        }
        a.send(method, &path, None, None)
            .await
            .expect_err(401, "unauthenticated");
    }
    // No such account, or no account id at all.
    for path in [
        disabled(&UserId::random()),
        account(&UserId::random()),
        "/server/accounts/nonsense/disabled".to_owned(),
        "/server/accounts/nonsense".to_owned(),
        "/server/accounts/%FF".to_owned(),
    ] {
        let method = if path.ends_with("/disabled") {
            "PUT"
        } else {
            "DELETE"
        };
        a.send(method, &path, Some(&first), None)
            .await
            .expect_err(404, "not_found");
    }
    a.get("/me", &first).await.expect(200);
    a.get("/me", &second).await.expect(200);
}

/// E9, R-3.8.15: a removal racing a write that makes the account a vault's account owner (a
/// transfer to it, a restore of its own vault, a vault it creates) is refused as `account_owner`,
/// never a failure. The other write is held open in a transaction of its own while the removal
/// starts, and committed once the removal waits on it (Postgres; SQLite serialises its writers).
pub async fn a_removal_racing_a_new_account_owner_is_refused(ctx: Ctx) {
    if ctx.backend != Backend::Postgres {
        return;
    }
    let a = ctx.app("").await;
    let (first_id, first) = a.user("first@example.com").await;
    a.clock.advance(5);
    let team = a.vault(&first, "Team").await;
    let (second_id, _) = a
        .member(&first, &team, "second@example.com", "editor")
        .await;
    let other = a.vault(&first, "Other").await;
    // Handed over (the vault's row locked, as a transfer or a restore locks it), and a vault it
    // doesn't belong to now naming it (the account row held, as a new vault of its own holds it).
    for vault in [&team, &other] {
        let mut held = a.db.pool().begin().await.unwrap();
        sqlx::query("UPDATE vaults SET owner_id = $1 WHERE id = $2")
            .bind(second_id.as_str())
            .bind(vault.as_str())
            .execute(&mut *held)
            .await
            .unwrap();
        let db = a.db.clone();
        let (by, user, now) = (first_id.clone(), second_id.clone(), a.clock.now());
        let removal = tokio::spawn(async move { db.remove_account(&by, &user, now).await });
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(
            !removal.is_finished(),
            "the removal waits on the held write"
        );
        held.commit().await.unwrap();
        let r = removal.await.unwrap();
        assert!(matches!(r, Err(StoreError::AccountOwner)), "{vault}: {r:?}");
        assert_eq!(rows_for(&a, "users", &second_id).await, 1, "{vault}");
        sqlx::query("UPDATE vaults SET owner_id = $1 WHERE id = $2")
            .bind(first_id.as_str())
            .bind(vault.as_str())
            .execute(a.db.pool())
            .await
            .unwrap();
    }
    // Neither owning a vault any longer, it goes.
    a.delete(&account(&second_id), &first).await.expect(204);
}

/// R-3.8.23, R-3.9.7: disabling an account also ends what it opened before: its device's and its
/// agent's event streams end at the next re-check, and its agent token, re-checked before each
/// remote MCP write, is no longer active; enabled again, the token is.
pub async fn a_disabled_account_s_open_streams_end(ctx: Ctx) {
    use super::sync::{ends_within, open_events, read_event};
    let a = ctx.app("[sync]\nevents_recheck_secs = 1").await;
    let ((_, first), (second_id, second)) = two(&a).await;
    let vault = a.vault(&second, "Notes").await;
    let agent = a
        .agent_token(&second, "scout", "editor", &[&vault])
        .await
        .expect(201);
    let secret = agent.body["token"].as_str().unwrap().to_owned();
    let agent_id =
        allmend_server::ids::AgentTokenId::parse(agent.body["agent_token"]["id"].as_str().unwrap())
            .unwrap();
    assert!(
        a.db.agent_by_id(&agent_id, a.clock.now())
            .await
            .unwrap()
            .is_some()
    );
    let mut streams = Vec::new();
    for token in [&second, &secret] {
        let mut lines = open_events(&a, &vault, token).await;
        assert_eq!(read_event(&mut lines).await.0, "head");
        streams.push(lines);
    }
    a.send("PUT", &disabled(&second_id), Some(&first), None)
        .await
        .expect(204);
    for (n, lines) in streams.iter_mut().enumerate() {
        assert!(ends_within(lines, 10).await, "stream {n} ended");
    }
    assert!(
        a.db.agent_by_id(&agent_id, a.clock.now())
            .await
            .unwrap()
            .is_none(),
        "the remote MCP write re-check refuses it"
    );
    a.delete(&disabled(&second_id), &first).await.expect(204);
    assert!(
        a.db.agent_by_id(&agent_id, a.clock.now())
            .await
            .unwrap()
            .is_some(),
        "enabled again, nothing of it was removed"
    );
    let mut lines = open_events(&a, &vault, &secret).await;
    assert_eq!(read_event(&mut lines).await.0, "head");
}

/// R-3.8.23 (assumed 2026-12-25, not confirmed; review vaultd-http#1): the open invites a
/// disabled account sent are refused as unknown ones, for joining and for signing up where
/// sign-up is closed; nothing of them is removed, and they work again once it is enabled. An
/// accept already checked when the account is disabled is refused too.
pub async fn a_disabled_account_s_invites_wait_until_it_is_enabled(ctx: Ctx) {
    use allmend_server::{authz, token};
    let a = ctx.app("").await;
    let ((_, first), (second_id, second)) = two(&a).await;
    let vault = a.vault(&second, "Notes").await;
    let path = format!("/vaults/{vault}/invites");
    let mut tokens = Vec::new();
    for email in ["kim@example.com", "new@example.com"] {
        let body = json!({ "email": email, "role": "editor" });
        let r = a.post(&path, Some(&second), body).await.expect(201);
        tokens.push(r.body["token"].as_str().unwrap().to_owned());
    }
    let (kim_id, kim) = a.user("kim@example.com").await;
    let signup = |token: &str| {
        let body = json!({ "email": "new@example.com", "password": PASSWORD, "invite": token });
        a.post("/auth/signup", None, body)
    };
    // Checked while the account is enabled, accepted once it is disabled.
    let (_, hash) = token::parse(&tokens[0]).unwrap();
    let row = a.db.invite_by_token(&hash).await.unwrap().unwrap();
    let grant =
        authz::authorize_accept(&row.facts(), "kim@example.com", None, a.clock.now()).unwrap();
    a.send("PUT", &disabled(&second_id), Some(&first), None)
        .await
        .expect(204);
    let now = a.clock.now();
    let r =
        a.db.accept_invite(&grant, &row, &kim_id, None, None, now)
            .await;
    assert!(matches!(r, Err(StoreError::NotFound)), "{r:?}");
    a.post("/invites/accept", Some(&kim), json!({ "token": tokens[0] }))
        .await
        .expect_err(404, "invite_not_found");
    signup(&tokens[1]).await.expect_err(403, "signup_closed");
    // Enabled again, both work as they did.
    a.delete(&disabled(&second_id), &first).await.expect(204);
    a.post("/invites/accept", Some(&kim), json!({ "token": tokens[0] }))
        .await
        .expect(200);
    signup(&tokens[1]).await.expect(201);
    // Signing up accepts nothing: that invite is still open, kept through the disabling.
    let listed = a.get(&path, &second).await.expect(200);
    let open: Vec<&str> = listed.body["invites"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["email"].as_str())
        .collect();
    assert_eq!(open, ["new@example.com"]);
}
