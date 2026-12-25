// SPDX-License-Identifier: AGPL-3.0-or-later
//! Serving and graceful shutdown.

use std::future::Future;
use std::net::SocketAddr;

use tokio::net::TcpListener;

use crate::clock::Clock;
use tracing::Instrument as _;

use crate::config::{Config, GcConfig};
use crate::db::{Db, DbError};
use crate::http::{self, AppState};

/// Why the server stopped with an error.
#[derive(Debug, thiserror::Error)]
pub enum ServeError {
    /// The account database failed.
    #[error(transparent)]
    Db(#[from] DbError),
    /// The vault store cannot be used (unreachable, or it failed the conditional-write probe).
    #[error("vault store: {0}")]
    Store(#[from] vault_store::StoreError),
    /// Binding or serving failed.
    #[error("cannot serve on {addr}: {source}")]
    Io {
        /// The listen address.
        addr: SocketAddr,
        /// Why.
        source: std::io::Error,
    },
}

/// Connects to the vault store (refusing a store that fails the conditional-write probe,
/// R-3.5.8) and the account database, applies pending migrations, starts the GC job, and serves
/// until `shutdown` completes; then ends event streams, finishes the requests in flight and
/// closes the database.
///
/// # Errors
/// When the store, the database or the listener fails.
pub async fn run(
    config: &Config,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<(), ServeError> {
    let store = vault_store::Store::connect(config.storage.vaults.s3()).await?;
    let db = Db::connect(&config.storage.accounts).await?;
    db.migrate().await?;
    let listener = TcpListener::bind(config.listen)
        .await
        .map_err(|source| ServeError::Io {
            addr: config.listen,
            source,
        })?;
    let addr = listener.local_addr().map_err(|source| ServeError::Io {
        addr: config.listen,
        source,
    })?;
    tracing::info!(%addr, backend = ?db.backend(), "allmend-server listening");
    let state = AppState::new(config, db.clone(), store, Clock::default());
    let gc = config
        .gc
        .enabled
        .then(|| tokio::spawn(gc_loop(state.clone(), config.gc)));
    let relay = state.start_relay();
    serve(listener, state, shutdown)
        .await
        .map_err(|source| ServeError::Io { addr, source })?;
    if let Some(gc) = gc {
        gc.abort();
    }
    relay.abort();
    db.close().await;
    tracing::info!("allmend-server stopped");
    Ok(())
}

/// Serves the API on `listener` until `shutdown` completes, then ends event streams and drains
/// in-flight requests.
///
/// # Errors
/// When serving fails.
pub async fn serve(
    listener: TcpListener,
    state: AppState,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    let closing = state.clone();
    let app = http::router(state).into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            shutdown.await;
            closing.sync().close();
        })
        .await
}

/// Runs GC over every vault every `interval_secs`, until aborted (R-3.9.9). The first pass runs
/// shortly after start ([`first_gc_delay`]), so a server restarted more often than the interval
/// still collects.
async fn gc_loop(state: AppState, config: GcConfig) {
    let interval = std::time::Duration::from_secs(config.interval_secs);
    let jitter: f64 = rand::RngExt::random_range(&mut rand::rng(), 0.0..1.0);
    tokio::time::sleep(first_gc_delay(interval, jitter)).await;
    loop {
        gc_once(&state, &config).await;
        tokio::time::sleep(interval).await;
    }
}

/// The most the first GC pass waits after start.
const FIRST_GC_WITHIN: std::time::Duration = std::time::Duration::from_secs(60);

/// How long the first GC pass waits: a random part (`jitter`, in `[0, 1)`) of a minute, so
/// replicas started together do not all run at once, and never longer than the interval.
fn first_gc_delay(interval: std::time::Duration, jitter: f64) -> std::time::Duration {
    FIRST_GC_WITHIN
        .mul_f64(jitter.clamp(0.0, 1.0))
        .min(interval)
}

/// A GC pass stops after this many vaults in a row failed on the store or the account database:
/// that dependency is then taken to be down, and the remaining vaults would fail the same way.
const GC_STORE_FAILURES_TO_STOP: usize = 3;

/// Whether a vault's GC failed because the store or the account database did (likely down for
/// the next vaults too), not because of something in the vault.
fn dependency_failed(e: &crate::sync::GcError) -> bool {
    matches!(
        e,
        crate::sync::GcError::Store(vault_store::StoreError::Backend(_))
            | crate::sync::GcError::Db(crate::db::DbError::Sqlx(_))
    )
}

/// One GC pass over every vault that is not deleted, starting at a random one so a pass that
/// stops early does not leave the same vaults uncollected every time. A vault whose lease another
/// process holds is skipped. A store or account-database failure in one vault does not stop the
/// pass; after [`GC_STORE_FAILURES_TO_STOP`] in a row it stops (the database can go away part-way
/// through a pass, after the vaults were listed). These failures are logged once per pass, not
/// once per vault (E9); any other failure is logged for its vault.
pub async fn gc_once(state: &AppState, config: &GcConfig) {
    let span = crate::telemetry::job_span("gc");
    let started = std::time::Instant::now();
    let mut pass = crate::telemetry::GcPass::default();
    let record = |pass| {
        state
            .gc_metrics()
            .record(started.elapsed().as_secs_f64(), pass);
    };
    let mut ids = match state.database().all_vault_ids().await {
        Ok(ids) => ids,
        Err(e) => {
            span.in_scope(|| tracing::error!(error = %e, "gc: cannot list vaults"));
            record(pass);
            return;
        }
    };
    // OAuth rows that can no longer matter go with the same pass (R-3.11.6).
    match state.database().prune_oauth(state.now_secs()).await {
        Ok(deleted) => span.in_scope(|| tracing::debug!(deleted, "gc: oauth rows pruned")),
        Err(e) => span.in_scope(|| tracing::error!(error = %e, "gc: pruning oauth rows failed")),
    }
    // So do the rows replicas share that can no longer matter: rate-limit buckets full again
    // (R-3.8.10) and MCP sessions past their keep (R-3.13.9).
    match state.prune_rate_limits().await {
        Ok(deleted) => span.in_scope(|| tracing::debug!(deleted, "gc: rate-limit rows pruned")),
        Err(e) => {
            span.in_scope(|| tracing::error!(error = %e, "gc: pruning rate-limit rows failed"));
        }
    }
    match state.database().prune_mcp(state.now_secs()).await {
        Ok(deleted) => span.in_scope(|| tracing::debug!(deleted, "gc: mcp session rows pruned")),
        Err(e) => {
            span.in_scope(|| tracing::error!(error = %e, "gc: pruning mcp session rows failed"));
        }
    }
    // So do the store vaults of imports that stopped part-way (R-3.8.24).
    match crate::moving::purge_stopped_imports(state.database(), state.sync(), state.now_secs())
        .instrument(span.clone())
        .await
    {
        Ok(purged) => span.in_scope(|| tracing::debug!(purged, "gc: stopped imports purged")),
        Err(e) => span.in_scope(|| {
            tracing::error!(error = %e, "gc: purging stopped imports failed; the next pass tries again");
        }),
    }
    // Deleted vaults past their restore window go with the same pass (R-3.8.12).
    purge_deleted_vaults(state, config, &mut pass)
        .instrument(span.clone())
        .await;
    let total = ids.len();
    if total > 1 {
        ids.rotate_left(rand::RngExt::random_range(&mut rand::rng(), 0..total));
    }
    let mut first_failure = None;
    let (mut failed, mut in_a_row, mut skipped) = (0_usize, 0_usize, 0_usize);
    for (done, id) in ids.iter().enumerate() {
        let outcome = state
            .sync()
            .gc_vault(id, config.policy(), jiff::Timestamp::now())
            .instrument(span.clone())
            .await;
        match outcome {
            Ok(Some(report)) => {
                pass.collected += 1;
                span.in_scope(|| tracing::debug!(vault_id = %id, trashed = report.trashed.len(), purged = report.purged.len(), "gc done"));
            }
            Ok(None) => {
                pass.leased += 1;
                span.in_scope(|| tracing::debug!(vault_id = %id, "gc: lease held elsewhere"));
            }
            Err(e) if dependency_failed(&e) => {
                failed += 1;
                in_a_row += 1;
                if first_failure.is_none() {
                    first_failure = Some((id.clone(), e));
                } else {
                    span.in_scope(
                        || tracing::debug!(vault_id = %id, error = %e, "gc: a dependency failed"),
                    );
                }
                if in_a_row == GC_STORE_FAILURES_TO_STOP {
                    skipped = total - done - 1;
                    break;
                }
                continue;
            }
            Err(e) => {
                pass.failed += 1;
                span.in_scope(|| tracing::error!(vault_id = %id, error = %e, "gc failed"));
            }
        }
        in_a_row = 0;
    }
    pass.failed += u64::try_from(failed).unwrap_or(u64::MAX);
    pass.skipped = u64::try_from(skipped).unwrap_or(u64::MAX);
    record(pass);
    if let Some((id, e)) = first_failure {
        if in_a_row == GC_STORE_FAILURES_TO_STOP {
            span.in_scope(|| tracing::error!(vault_id = %id, error = %e, failed, skipped, "gc: the store or the account database failed; pass stopped"));
        } else {
            span.in_scope(|| tracing::error!(vault_id = %id, error = %e, failed, "gc: the store or the account database failed for some vaults; the pass went on"));
        }
    }
}

/// Purges the vaults deleted `[gc] deleted_vault_days` ago or longer (R-3.8.12): marks each
/// one's purge as begun (so it can no longer be restored), removes its data from the store, then
/// its account record. A vault restored meanwhile is left alone; one whose purge fails is tried
/// again by the next pass, and failures are logged once per pass (E9).
async fn purge_deleted_vaults(
    state: &AppState,
    config: &GcConfig,
    pass: &mut crate::telemetry::GcPass,
) {
    let db = state.database();
    let now = state.now_secs();
    let cutoff = now.saturating_sub(config.deleted_vault_keep_secs());
    let due = match db.vaults_due_for_purge(cutoff).await {
        Ok(due) => due,
        Err(e) => {
            tracing::error!(error = %e, "gc: cannot list the deleted vaults due for purge");
            return;
        }
    };
    let mut first_failure: Option<(crate::ids::VaultId, String)> = None;
    for id in &due {
        let outcome = async {
            if !db.begin_vault_purge(id, cutoff, now).await? {
                return Ok::<_, PurgeError>(None);
            }
            let removed = state.sync().purge_vault(id).await?;
            db.finish_vault_purge(id).await?;
            Ok(Some(removed))
        }
        .await;
        match outcome {
            Ok(Some(removed)) => {
                pass.purged += 1;
                tracing::info!(vault_id = %id, removed, "deleted vault purged");
            }
            Ok(None) => tracing::debug!(vault_id = %id, "gc: vault restored before its purge"),
            Err(e) => {
                pass.purge_failed += 1;
                if first_failure.is_none() {
                    first_failure = Some((id.clone(), e.to_string()));
                } else {
                    tracing::debug!(vault_id = %id, error = %e, "gc: purging a deleted vault failed");
                }
            }
        }
    }
    if let Some((id, error)) = first_failure {
        let failed = pass.purge_failed;
        tracing::error!(vault_id = %id, error, failed, "gc: purging deleted vaults failed; the next pass tries again");
    }
}

/// Why purging one deleted vault failed.
#[derive(Debug, thiserror::Error)]
enum PurgeError {
    #[error(transparent)]
    Db(#[from] DbError),
    #[error(transparent)]
    Store(#[from] vault_store::StoreError),
}

/// Installs the SIGTERM and Ctrl-C (SIGINT) handlers now, and returns a future that completes on
/// the first of them, including one that arrived before it was first polled (R-3.8.16). Call it
/// before startup: a handler installed only when the future is first polled (once serving) left a
/// signal during startup to the default action, which killed the process without a word
/// (2026-12-07). A handler that cannot be installed leaves that signal to its default action.
///
/// A second signal stops the process at once, logging one line and exiting with
/// [`STOPPED_AT_ONCE`]: startup can sit on a store's or database's retries for a minute, and a
/// second Ctrl-C is the way out (review question vaultd#1, recommended answer, assumed 2026-12-07,
/// not confirmed).
///
/// Must be called inside a Tokio runtime with signals enabled.
pub fn shutdown_signal() -> impl Future<Output = ()> + Send + 'static {
    #[cfg(unix)]
    let (mut terminate, mut interrupt) = {
        use tokio::signal::unix::{SignalKind, signal};
        (
            signal(SignalKind::terminate()).ok(),
            signal(SignalKind::interrupt()).ok(),
        )
    };
    #[cfg(windows)]
    let (mut terminate, mut interrupt) = (
        None::<tokio::signal::windows::CtrlC>,
        tokio::signal::windows::ctrl_c().ok(),
    );
    let (stop, mut stopping) = tokio::sync::watch::channel(false);
    tokio::spawn(async move {
        tokio::select! {
            () = received(terminate.as_mut()) => {},
            () = received(interrupt.as_mut()) => {},
        }
        tracing::info!("shutting down");
        let _ = stop.send(true);
        tokio::select! {
            () = received(terminate.as_mut()) => {},
            () = received(interrupt.as_mut()) => {},
        }
        tracing::warn!("a second stop signal: stopping at once");
        std::process::exit(STOPPED_AT_ONCE);
    });
    async move {
        // The sender lives as long as the listening task, which ends only with the process.
        let _ = stopping.wait_for(|stop| *stop).await;
    }
}

/// The exit code of a stop at once on a second signal (128 + SIGINT, as shells report Ctrl-C).
pub const STOPPED_AT_ONCE: i32 = 130;

/// Completes when `signal` is received; never when there is no handler.
#[cfg(unix)]
async fn received(signal: Option<&mut tokio::signal::unix::Signal>) {
    match signal {
        Some(signal) => {
            signal.recv().await;
        }
        None => std::future::pending().await,
    }
}

/// Completes when `signal` is received; never when there is no handler.
#[cfg(windows)]
async fn received(signal: Option<&mut tokio::signal::windows::CtrlC>) {
    match signal {
        Some(signal) => {
            signal.recv().await;
        }
        None => std::future::pending().await,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::first_gc_delay;

    #[test]
    fn r_3_9_9_the_first_gc_pass_runs_soon_after_start() {
        let day = Duration::from_hours(24);
        assert_eq!(first_gc_delay(day, 0.0), Duration::ZERO);
        assert!(first_gc_delay(day, 0.999) < Duration::from_secs(60));
        assert_eq!(first_gc_delay(day, 0.5), Duration::from_secs(30));
        // Never later than one interval, however short.
        assert_eq!(
            first_gc_delay(Duration::from_secs(5), 0.9),
            Duration::from_secs(5)
        );
    }
}
