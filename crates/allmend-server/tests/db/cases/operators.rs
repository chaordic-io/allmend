// SPDX-License-Identifier: AGPL-3.0-or-later
//! R-3.8.23: the server's operators. The first account runs the server until a role is stored;
//! an operator shares the role or hands it over, and the last one can't give it up (product
//! owner 2026-12-25; the last-operator rule assumed 2026-12-25, docs/assumptions/app-sync.md#a165).

use allmend_server::db::StoreError;
use allmend_server::ids::UserId;

use crate::support::{App, Ctx};

fn role(id: &UserId) -> String {
    format!("/server/accounts/{id}/operator")
}

async fn is_operator(a: &App, token: &str) -> bool {
    a.get("/me", token).await.expect(200).body["operator"] == true
}

/// The emails the operator's list marks as operators, oldest first.
async fn operators(a: &App, token: &str) -> Vec<String> {
    let r = a.get("/server/accounts", token).await.expect(200);
    r.body["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|x| x["operator"] == true)
        .map(|x| x["email"].as_str().unwrap().to_owned())
        .collect()
}

/// Three accounts, made five seconds apart: first, second and third.
async fn accounts(a: &App) -> [(UserId, String); 3] {
    let first = a.user("first@example.com").await;
    a.clock.advance(5);
    let second = a.user("second@example.com").await;
    a.clock.advance(5);
    [first, second, a.user("third@example.com").await]
}

pub async fn the_first_account_shares_the_role_and_hands_it_over(ctx: Ctx) {
    let a = ctx.app("").await;
    let [(first_id, first), (second_id, second), (_, third)] = accounts(&a).await;
    assert!(
        is_operator(&a, &first).await,
        "the first account, by default"
    );
    assert!(!is_operator(&a, &second).await);
    assert_eq!(operators(&a, &first).await, ["first@example.com"]);
    // Alone, the first account can't give the role up.
    a.delete(&role(&first_id), &first)
        .await
        .expect_err(409, "last_operator");
    // Shared: both run the server, the first account stored with the second.
    a.send("PUT", &role(&second_id), Some(&first), None)
        .await
        .expect(204);
    assert!(is_operator(&a, &first).await && is_operator(&a, &second).await);
    assert!(!is_operator(&a, &third).await);
    assert_eq!(
        operators(&a, &second).await,
        ["first@example.com", "second@example.com"]
    );
    // Made one again: nothing changes.
    a.send("PUT", &role(&second_id), Some(&second), None)
        .await
        .expect(204);
    // Handed over: the first account steps down, and the stored role wins over the default.
    a.delete(&role(&first_id), &first).await.expect(204);
    assert!(!is_operator(&a, &first).await);
    a.get("/server/accounts", &first)
        .await
        .expect_err(404, "not_found");
    assert_eq!(operators(&a, &second).await, ["second@example.com"]);
    a.delete(&role(&second_id), &second)
        .await
        .expect_err(409, "last_operator");
    // Given back, the first account runs the server again beside the second.
    a.send("PUT", &role(&first_id), Some(&second), None)
        .await
        .expect(204);
    assert_eq!(
        operators(&a, &first).await,
        ["first@example.com", "second@example.com"]
    );
}

// Regression (the desktop's hosting test in the gate, 2026-12-25): the role went to the oldest
// account by `created_at` in seconds, then by id, so an account made in the same second as the
// first, its id sorting lower, took the role over. The first account is stored at its sign-up.
pub async fn an_account_made_in_the_first_one_s_second_never_takes_the_role(ctx: Ctx) {
    let a = ctx.app("").await;
    let (first_id, first) = a.user("first@example.com").await;
    // Accounts in the same second until one's id sorts below the first's.
    let mut lower = None;
    for n in 0..500 {
        let (id, token) = a.user(&format!("same{n}@example.com")).await;
        if id.as_str() < first_id.as_str() {
            lower = Some(token);
            break;
        }
    }
    let lower = lower.expect("an id below the first account's");
    assert!(is_operator(&a, &first).await);
    assert!(!is_operator(&a, &lower).await);
    assert_eq!(operators(&a, &first).await, ["first@example.com"]);
}

pub async fn only_an_operator_changes_the_operators(ctx: Ctx) {
    let a = ctx.app("").await;
    let [(first_id, first), (second_id, second), (third_id, third)] = accounts(&a).await;
    // Anyone else gets the 404 a route that isn't there gets.
    a.send("PUT", &role(&second_id), Some(&second), None)
        .await
        .expect_err(404, "not_found");
    a.send("PUT", &role(&third_id), Some(&second), None)
        .await
        .expect_err(404, "not_found");
    a.delete(&role(&second_id), &second)
        .await
        .expect_err(404, "not_found");
    a.delete(&role(&first_id), &second)
        .await
        .expect_err(404, "not_found");
    let vault = a.vault(&first, "Ops").await;
    let agent = a.agent_token(&first, "scout", "editor", &[&vault]).await;
    let agent = agent.body["token"].as_str().unwrap().to_owned();
    a.send("PUT", &role(&second_id), Some(&agent), None)
        .await
        .expect_err(404, "not_found");
    a.send("PUT", &role(&second_id), None, None)
        .await
        .expect_err(401, "unauthenticated");
    // No such account, or no account id at all.
    a.send("PUT", &role(&UserId::random()), Some(&first), None)
        .await
        .expect_err(404, "not_found");
    a.send(
        "PUT",
        "/server/accounts/nonsense/operator",
        Some(&first),
        None,
    )
    .await
    .expect_err(404, "not_found");
    // An operator steps down only themselves, never another operator.
    a.send("PUT", &role(&second_id), Some(&first), None)
        .await
        .expect(204);
    a.delete(&role(&first_id), &second)
        .await
        .expect_err(403, "forbidden");
    assert_eq!(
        operators(&a, &first).await,
        ["first@example.com", "second@example.com"]
    );
    assert!(!is_operator(&a, &third).await);
}

pub async fn operators_stepping_down_together_leave_one(ctx: Ctx) {
    let a = ctx.app("").await;
    let mut people = Vec::new();
    for n in 0..4 {
        people.push(a.user(&format!("op{n}@example.com")).await);
        a.clock.advance(1);
    }
    for (id, _) in &people[1..] {
        a.send("PUT", &role(id), Some(&people[0].1), None)
            .await
            .expect(204);
    }
    let app = &a;
    let racing = people
        .iter()
        .map(|(id, token)| async move { app.delete(&role(id), token).await.status });
    let mut outcomes = futures_util::future::join_all(racing).await;
    outcomes.sort_unstable();
    assert_eq!(outcomes, [204, 204, 204, 409], "exactly one stays");
    let mut left = Vec::new();
    for (id, token) in &people {
        if is_operator(&a, token).await {
            left.push(id.clone());
        }
    }
    assert_eq!(left.len(), 1, "a server always has an operator");
}

/// A segment that doesn't decode is answered as a route that isn't there, for the operator and
/// anyone else alike (R-3.8.11, R-3.8.23): never a plain-text 400 that says the route exists.
pub async fn an_undecodable_account_id_is_not_found(ctx: Ctx) {
    let a = ctx.app("").await;
    let [(_, first), (_, second), _] = accounts(&a).await;
    for method in ["PUT", "DELETE"] {
        // Unauthenticated too: the id is refused before anyone is asked who they are.
        for token in [Some(first.as_str()), Some(second.as_str()), None] {
            a.send(method, "/server/accounts/%FF/operator", token, None)
                .await
                .expect_err(404, "not_found");
        }
    }
    assert_eq!(operators(&a, &first).await, ["first@example.com"]);
}

/// The store checks the caller again under its lock (R-3.8.23): an operator who stepped down
/// after the route's own check adds no one, and someone who isn't one steps down nothing.
pub async fn the_store_checks_the_caller_is_still_an_operator(ctx: Ctx) {
    let a = ctx.app("").await;
    let [(first_id, first), (second_id, second), (third_id, _)] = accounts(&a).await;
    a.send("PUT", &role(&second_id), Some(&first), None)
        .await
        .expect(204);
    a.delete(&role(&first_id), &first).await.expect(204);
    let now = a.clock.now();
    let r = a.db.make_operator(&first_id, &third_id, now).await;
    assert!(matches!(r, Err(StoreError::NotFound)), "{r:?}");
    assert!(!a.db.is_operator(&third_id).await.unwrap(), "not stored");
    let r = a.db.stop_being_operator(&third_id, now).await;
    assert!(matches!(r, Err(StoreError::NotFound)), "{r:?}");
    let r = a.db.stop_being_operator(&first_id, now).await;
    assert!(matches!(r, Err(StoreError::NotFound)), "{r:?}");
    assert!(
        a.db.is_operator(&second_id).await.unwrap(),
        "nothing deleted"
    );
    assert_eq!(operators(&a, &second).await, ["second@example.com"]);
}
