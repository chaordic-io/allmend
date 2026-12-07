// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `allmend-server` command: `allmend-server serve` and `allmend-server migrate`.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use crate::config::Config;
use crate::db::Db;
use crate::{server, telemetry};

/// The sync server.
#[derive(Debug, Parser)]
#[command(name = "allmend-server", version, about)]
pub struct Cli {
    /// The config file.
    #[arg(
        long,
        short,
        env = "ALLMEND_SERVER_CONFIG",
        default_value = "/etc/allmend-server/allmend-server.toml"
    )]
    pub config: PathBuf,
    /// What to do.
    #[command(subcommand)]
    pub command: Command,
}

/// An `allmend-server` subcommand.
#[derive(Debug, Clone, Subcommand)]
pub enum Command {
    /// Apply pending migrations, then serve until SIGTERM or Ctrl-C.
    Serve,
    /// Apply pending migrations to the account database and exit.
    Migrate,
    /// Check one vault in the store: every blob the log refers to exists and matches its hash,
    /// the log has no gaps, and it replays. Prints a JSON report; exits 1 when problems are found.
    Verify {
        /// The vault's id.
        vault_id: String,
    },
    /// Asks this server, over loopback on its `listen` port, for `path` (`/healthz` or
    /// `/readyz`); exits 0 on a 200. The container's health check, so the image needs no shell
    /// or HTTP client.
    Healthcheck {
        /// The path to ask for.
        #[arg(long, default_value = "/healthz")]
        path: String,
    },
}

/// Parses the command line and runs it.
pub fn main() -> ExitCode {
    run(&Cli::parse())
}

/// Runs a parsed command line. Errors are printed (and logged once logging is up).
pub fn run(cli: &Cli) -> ExitCode {
    let config = match Config::load(&cli.config) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("allmend-server: {e}");
            return ExitCode::from(2);
        }
    };
    if let Command::Healthcheck { path } = &cli.command {
        // Before telemetry: a probe every few seconds exports nothing and logs nothing.
        return match healthcheck(config.listen, path) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("allmend-server: unhealthy: {e}");
                ExitCode::FAILURE
            }
        };
    }
    let telemetry = match telemetry::init(&config.log, &config.telemetry) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("allmend-server: {e}");
            return ExitCode::from(2);
        }
    };
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            tracing::error!(error = %e, "cannot start the async runtime");
            return ExitCode::FAILURE;
        }
    };
    let outcome = runtime.block_on(async {
        let outcome = match &cli.command {
            Command::Serve => {
                // The handlers first, so a stop during startup is graceful too (R-3.8.16).
                let shutdown = server::shutdown_signal();
                tracing::info!("allmend-server starting");
                server::run(&config, shutdown)
                    .await
                    .map_err(|e| e.to_string())
            }
            Command::Migrate => migrate(&config).await,
            Command::Verify { vault_id } => verify(&config, vault_id).await,
            Command::Healthcheck { .. } => Ok(()),
        };
        // Flush buffered spans and metrics before exiting, inside the runtime: the listener for
        // a second stop signal keeps running while an unreachable collector holds the flush up
        // (R-3.8.16, "at any point"). Regression: the flush ran after the runtime was dropped,
        // so a second signal during it was ignored (2026-12-07).
        if let Err(e) = tokio::task::spawn_blocking(move || telemetry.shutdown()).await {
            std::panic::resume_unwind(e.into_panic());
        }
        outcome
    });
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!(error = %e, "allmend-server failed");
            ExitCode::FAILURE
        }
    }
}

async fn verify(config: &Config, vault_id: &str) -> Result<(), String> {
    let id = crate::ids::VaultId::parse(vault_id).ok_or("not a vault id")?;
    let store = vault_store::Store::connect(config.storage.vaults.s3())
        .await
        .map_err(|e| e.to_string())?;
    let vault = store.vault(id.as_str().parse().map_err(|_| "not a vault id")?);
    let retention = config.gc.policy().retention;
    let report = crate::sync::verify(&vault, jiff::Timestamp::now(), retention)
        .await
        .map_err(|e| e.to_string())?;
    println!(
        "{}",
        serde_json::to_string(&report).map_err(|e| e.to_string())?
    );
    if report.problems.is_empty() {
        Ok(())
    } else {
        Err(format!("{} problem(s) found", report.problems.len()))
    }
}

/// `GET path` on the loopback address of `listen` (an unspecified address means this machine),
/// within 3 seconds; `Ok` on a 200.
fn healthcheck(listen: std::net::SocketAddr, path: &str) -> Result<(), String> {
    use std::io::{Read as _, Write as _};
    let mut addr = listen;
    if addr.ip().is_unspecified() {
        addr.set_ip(if addr.is_ipv4() {
            std::net::Ipv4Addr::LOCALHOST.into()
        } else {
            std::net::Ipv6Addr::LOCALHOST.into()
        });
    }
    let timeout = std::time::Duration::from_secs(3);
    let mut stream =
        std::net::TcpStream::connect_timeout(&addr, timeout).map_err(|e| e.to_string())?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|e| e.to_string())?;
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
    )
    .map_err(|e| e.to_string())?;
    let mut head = [0_u8; 12];
    stream.read_exact(&mut head).map_err(|e| e.to_string())?;
    let status = String::from_utf8_lossy(&head);
    if status.starts_with("HTTP/1.1 200") {
        Ok(())
    } else {
        Err(format!("{path} answered {}", status.trim()))
    }
}

async fn migrate(config: &Config) -> Result<(), String> {
    let db = Db::connect(&config.storage.accounts)
        .await
        .map_err(|e| e.to_string())?;
    db.migrate().await.map_err(|e| e.to_string())?;
    db.close().await;
    tracing::info!("migrations applied");
    Ok(())
}
