// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `allmend-server` command: `serve`, `migrate`, `verify`, `export`, `import` and
//! `healthcheck`.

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
    /// Writes one vault to a new folder (R-3.8.24): its files as they are now under `vault/`,
    /// and its history archive as `history.jsonl`, which `import` (or the app's Import) takes
    /// on another server.
    Export {
        /// The vault's id.
        vault_id: String,
        /// The folder to make (it must not exist, or be empty).
        dir: PathBuf,
    },
    /// Imports a history archive as a new vault of the account with `--owner`'s email
    /// (R-3.8.24); prints the new vault's id.
    Import {
        /// The archive (`history.jsonl` of an export).
        archive: PathBuf,
        /// The email of the account the vault is to belong to.
        #[arg(long)]
        owner: String,
        /// The vault's name; the archive's when left out.
        #[arg(long)]
        name: Option<String>,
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
            Command::Export { vault_id, dir } => export(&config, vault_id, dir).await,
            Command::Import {
                archive,
                owner,
                name,
            } => import(&config, archive, owner, name.as_deref()).await,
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

/// The vault `id` in the configured store, for the commands that read one.
async fn store_vault(
    config: &Config,
    id: &crate::ids::VaultId,
) -> Result<vault_store::VaultStore, String> {
    let store = vault_store::Store::connect(config.storage.vaults.s3())
        .await
        .map_err(|e| e.to_string())?;
    Ok(store.vault(id.as_str().parse().map_err(|_| "not a vault id")?))
}

async fn verify(config: &Config, vault_id: &str) -> Result<(), String> {
    let id = crate::ids::VaultId::parse(vault_id).ok_or("not a vault id")?;
    let vault = store_vault(config, &id).await?;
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

async fn export(config: &Config, vault_id: &str, dir: &std::path::Path) -> Result<(), String> {
    use futures_util::TryStreamExt as _;
    let id = crate::ids::VaultId::parse(vault_id).ok_or("not a vault id")?;
    let db = Db::connect(&config.storage.accounts)
        .await
        .map_err(|e| e.to_string())?;
    let name = db
        .vault_name(&id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or("no such vault")?;
    db.close().await;
    let vault = store_vault(config, &id).await?;
    crate::moving::empty_folder(dir).map_err(|e| e.to_string())?;
    let files = dir.join("vault");
    let head = vault.head().await.map_err(|e| e.to_string())?;
    let manifest = vault.manifest_at(head).await.map_err(|e| e.to_string())?;
    for (path, hash) in manifest.iter() {
        let content = vault.get_blob(hash).await.map_err(|e| e.to_string())?;
        crate::moving::write_file(&files, path, &content).map_err(|e| e.to_string())?;
    }
    // Up to the head the files were written at: a push meanwhile is in neither.
    let lines = crate::moving::export(
        vault,
        &name,
        &config.public_url,
        jiff::Timestamp::now(),
        Some(head),
    )
    .await
    .map_err(|e| e.to_string())?;
    let mut out = std::io::BufWriter::new(
        std::fs::File::create(dir.join("history.jsonl")).map_err(|e| e.to_string())?,
    );
    let mut lines = std::pin::pin!(lines);
    while let Some(line) = lines.try_next().await.map_err(|e| e.to_string())? {
        std::io::Write::write_all(&mut out, &line).map_err(|e| e.to_string())?;
    }
    std::io::Write::flush(&mut out).map_err(|e| e.to_string())?;
    tracing::info!(vault_id = %id, files = manifest.len(), head = head.get(), "vault exported");
    println!("{}", dir.display());
    Ok(())
}

async fn import(
    config: &Config,
    archive: &std::path::Path,
    owner: &str,
    name: Option<&str>,
) -> Result<(), String> {
    let email = crate::email::Email::parse(owner).map_err(|_| "--owner is not an email")?;
    let name = name
        .map(|n| {
            let n = n.trim();
            if crate::http::valid_display_name(n) {
                Ok(n.to_owned())
            } else {
                Err("--name must be 1 to 100 characters")
            }
        })
        .transpose()?;
    let db = Db::connect(&config.storage.accounts)
        .await
        .map_err(|e| e.to_string())?;
    let (user, _) = db
        .user_by_email(&email)
        .await
        .map_err(|e| e.to_string())?
        .ok_or("no account has this email")?;
    let store = vault_store::Store::connect(config.storage.vaults.s3())
        .await
        .map_err(|e| e.to_string())?;
    let file = std::fs::File::open(archive).map_err(|e| format!("{}: {e}", archive.display()))?;
    let body = crate::moving::file_chunks(file);
    let who = crate::moving::Importer {
        handle: crate::handle::Handle::from_email(&user.email),
        user: user.id,
        device: None,
    };
    let limits = crate::moving::Limits {
        max_blob_bytes: config.sync.max_blob_bytes,
        snapshot_every: config.sync.snapshot_every,
        max_history_bytes: config.sync.max_import_history_bytes,
        max_vaults: config.hosted.vaults_per_account,
    };
    let clock = crate::clock::Clock::default();
    let imported = crate::moving::import(&db, &store, &who, name.as_deref(), body, limits, &clock)
        .await
        .map_err(|e| e.to_string());
    db.close().await;
    let imported = imported?;
    println!("{}", imported.vault.id);
    Ok(())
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
