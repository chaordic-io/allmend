// SPDX-License-Identifier: AGPL-3.0-or-later
//! Tests against the account database: every case runs against SQLite (a temp file) and a real
//! Postgres in Docker (E5). One Postgres container serves the whole run and is removed at the end,
//! so this binary has its own runner (`harness = false`): `cargo test -p allmend-server --test db [filter]`.
//!
//! A case fails when it panics, when it times out, or when it leaves an error-level log line it
//! did not take and check (`support::logs`).

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

mod cases;
mod support;

use std::future::Future;
use std::pin::Pin;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use allmend_server::db::Backend;
use tracing::Instrument as _;

use support::{Ctx, logs};
use test_support::{Postgres, Seaweed};

/// A case: an async function of the context.
pub type CaseFn = fn(Ctx) -> Pin<Box<dyn Future<Output = ()> + Send>>;

const PARALLEL: usize = 8;
const TIMEOUT: Duration = Duration::from_secs(180);

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let list = args.iter().any(|a| a == "--list");
    let filters: Vec<&String> = args.iter().filter(|a| !a.starts_with('-')).collect();
    let cases: Vec<(String, CaseFn)> = cases::all()
        .into_iter()
        .flat_map(|(name, f)| {
            [
                (format!("{name}::sqlite"), f),
                (format!("{name}::postgres"), f),
            ]
        })
        .filter(|(name, _)| filters.is_empty() || filters.iter().any(|f| name.contains(f.as_str())))
        .collect();
    if list {
        for (name, _) in &cases {
            println!("{name}: test");
        }
        return ExitCode::SUCCESS;
    }
    logs::install();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("runtime");
    runtime.block_on(run(cases))
}

/// Starts Postgres and `SeaweedFS` (test-support's harness, under Docker or Podman); on failure
/// reports why. Whichever started is removed when it is dropped.
async fn start_services() -> Option<(Arc<Postgres>, Arc<Seaweed>)> {
    let (postgres, seaweed) = tokio::join!(
        tokio::task::spawn_blocking(Postgres::start),
        tokio::task::spawn_blocking(|| Seaweed::start(true))
    );
    match (postgres, seaweed) {
        (Ok(pg), Ok(sw)) => Some((Arc::new(pg), Arc::new(sw))),
        (pg, sw) => {
            for e in [pg.err(), sw.err()].into_iter().flatten() {
                eprintln!("error: cannot start the test services: {e}");
            }
            None
        }
    }
}

async fn run(cases: Vec<(String, CaseFn)>) -> ExitCode {
    let Some((postgres, seaweed)) = Box::pin(start_services()).await else {
        return ExitCode::from(101);
    };
    println!(
        "\nrunning {} tests (Postgres at {}, SeaweedFS at {})",
        cases.len(),
        postgres.endpoint,
        seaweed.endpoint
    );
    let semaphore = Arc::new(tokio::sync::Semaphore::new(PARALLEL));
    let mut tasks = Vec::new();
    for (i, (name, case)) in cases.into_iter().enumerate() {
        let backend = if name.ends_with("::sqlite") {
            Backend::Sqlite
        } else {
            Backend::Postgres
        };
        let prefix = format!(
            "{:08x}",
            0x1000_0000_u32 + u32::try_from(i).expect("case count")
        );
        let ctx = Ctx {
            backend,
            postgres: Arc::clone(&postgres),
            seaweed: Arc::clone(&seaweed),
            prefix: prefix.clone(),
            seq: Arc::new(std::sync::atomic::AtomicU32::new(0)),
        };
        let semaphore = Arc::clone(&semaphore);
        let span = tracing::info_span!("case", trace_id = %format!("{prefix}{}", "0".repeat(24)));
        tasks.push((
            name,
            prefix,
            tokio::spawn(async move {
                let _permit = semaphore.acquire_owned().await.expect("semaphore");
                tokio::time::timeout(TIMEOUT, case(ctx).instrument(span)).await
            }),
        ));
    }
    let mut failed = Vec::new();
    let mut passed = 0;
    for (name, prefix, task) in tasks {
        let outcome = match task.await {
            Ok(Ok(())) => {
                let stray = logs::take(&prefix);
                if stray.is_empty() {
                    Ok(())
                } else {
                    Err(format!("unexpected error logs: {stray:#?}"))
                }
            }
            Ok(Err(_)) => Err(format!("timed out after {TIMEOUT:?}")),
            Err(e) => Err(format!("panicked: {e}")),
        };
        match outcome {
            Ok(()) => {
                passed += 1;
                println!("test {name} ... ok");
            }
            Err(why) => {
                println!("test {name} ... FAILED\n    {why}");
                failed.push(name);
            }
        }
    }
    let unattributed = logs::take_all();
    if !unattributed.is_empty() {
        println!("unexpected error logs outside any case: {unattributed:#?}");
        failed.push("(error logs)".to_owned());
    }
    // Dropping the last reference removes each container.
    if Arc::try_unwrap(postgres).is_err() || Arc::try_unwrap(seaweed).is_err() {
        println!("could not remove the test containers: a container is still in use");
        failed.push("(container cleanup)".to_owned());
    }
    let status = if failed.is_empty() { "ok" } else { "FAILED" };
    println!(
        "\ntest result: {status}. {passed} passed; {} failed",
        failed.len()
    );
    if failed.is_empty() {
        ExitCode::SUCCESS
    } else {
        println!("failures:\n    {}", failed.join("\n    "));
        ExitCode::from(101)
    }
}
