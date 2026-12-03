// SPDX-License-Identifier: AGPL-3.0-or-later
//! Probes and migrations.

use crate::support::{Ctx, logs};

pub async fn probes(ctx: Ctx) {
    let app = ctx.app("").await;
    let r = app.send("GET", "/healthz", None, None).await.expect(200);
    assert_eq!(r.body["status"], "ok");
    let r = app.send("GET", "/readyz", None, None).await.expect(200);
    assert_eq!(r.body["status"], "ready");
    // Losing the database: not ready, and one error log line, not one per probe.
    app.db.close().await;
    app.send("GET", "/readyz", None, None)
        .await
        .expect_err(503, "not_ready");
    app.send("GET", "/readyz", None, None)
        .await
        .expect_err(503, "not_ready");
    let errors = logs::take(&ctx.prefix);
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert!(
        errors[0].text.contains("account database unreachable"),
        "{errors:#?}"
    );
    // A request that needs the database fails with a generic 500 and one error log.
    let token = format!("vlt_dev_{}", "a".repeat(64));
    let r = app
        .send("GET", "/me", Some(&token), None)
        .await
        .expect_err(500, "internal");
    assert!(
        r.body.get("detail").is_none(),
        "no internals leak: {}",
        r.body
    );
    let errors = logs::take(&ctx.prefix);
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert!(errors[0].text.contains("request failed"));
    assert!(
        errors[0].trace_id.as_deref() == r.header("x-trace-id"),
        "the error log carries the request's trace id"
    );
}

pub async fn migrations_are_idempotent(ctx: Ctx) {
    let (db, _, _dir) = ctx.fresh_db().await;
    db.migrate().await.unwrap();
    db.migrate().await.unwrap();
    db.ping().await.unwrap();
    assert_eq!(db.backend(), ctx.backend);
    let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM _sqlx_migrations")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(
        usize::try_from(n).unwrap(),
        allmend_server::db::MIGRATOR.iter().count()
    );
}
