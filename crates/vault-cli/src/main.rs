// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `allmend` command-line tool (`docs/spec/03-agents-mcp-cli.md` "CLI", `docs/SPEC.md` 3.3.3).
//!
//! Every command works on one vault: `--vault <path>`, or the nearest folder at or above the
//! current one that has a `.allmend/` folder. Reads print text, or JSON with `--json`. Writes go
//! through the same tools the MCP server offers ([`vault_mcp::VaultService`]), attributed to the
//! actor `cli`.
//!
//! Exit codes (R-3.3.53): 0 success; 1 the command failed (not found, invalid input, the file
//! changed since the given rev); 2 invalid usage; 3 no vault, or the vault cannot be read; 4 a
//! write kept conflicting or an undo found the file moved on; 5 `lint` found errors or warnings;
//! 6 the server cannot be reached or refused; 7 a claim was refused (R-3.3.79).

mod check;
mod claims;
mod cli;
mod commands;
mod find;
mod git;
mod gui;
mod insights;
mod notes;
mod output;
mod remote;
mod versions;

use std::io::Write;
use std::process::ExitCode;

use clap::Parser;

/// The CLI's log subscriber: `filter`'s events, in tracing-subscriber's default layout, to
/// `writer` (stderr). The tests' error-log guard (`test_support::error_log_lines`) reads this
/// layout; a test below pins the two together (E9). The OS trust store's own error for a
/// certificate it refused is dropped: the command says what is wrong with it (R-3.3.62), an
/// expected outcome, not an error (E9, `tls::is_refusal_log`).
fn subscriber<W>(
    filter: tracing_subscriber::EnvFilter,
    writer: W,
) -> impl tracing::Subscriber + Send + Sync
where
    W: for<'w> tracing_subscriber::fmt::MakeWriter<'w> + Send + Sync + 'static,
{
    use tracing_subscriber::layer::SubscriberExt as _;
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .finish()
        .with(tracing_subscriber::filter::filter_fn(|meta| {
            !vault_core::sync::account::tls::is_refusal_log(meta)
        }))
}

/// The stack the CLI runs on, the same on every OS: Linux's default for a program's main thread.
/// Windows gives the main thread 1 MiB, and the debug build's argument parser alone (clap's derived
/// `augment_subcommands` for [`cli::Command`]) took 942 KiB of it, so every `allmend` run of the
/// test build overflowed on Windows (CI, 2026-12-08). The release build needs about a tenth of it.
const STACK: usize = 8 * 1024 * 1024;

fn main() -> ExitCode {
    // Named `main`, so a panic reads as it did on the main thread.
    let cli = std::thread::Builder::new()
        .name("main".to_owned())
        .stack_size(STACK)
        .spawn(run);
    match cli {
        Ok(cli) => cli
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
        Err(e) => {
            let _ = writeln!(std::io::stderr(), "error: cannot start: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> ExitCode {
    let args = cli::Args::parse();
    let filter = tracing_subscriber::EnvFilter::try_from_env("ALLMEND_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn"));
    tracing_subscriber::util::SubscriberInitExt::init(subscriber(filter, std::io::stderr));
    // Not `lock()`: `allmend mcp` writes stdout from the MCP transport, which takes the same lock.
    let mut out = std::io::stdout();
    let code = match commands::run(args, &mut out) {
        Ok(code) => code,
        Err(e) => {
            let _ = writeln!(std::io::stderr(), "error: {}", e.message);
            e.exit
        }
    };
    let _ = out.flush();
    ExitCode::from(code)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use std::sync::{Arc, Mutex};

    /// A writer into a shared buffer.
    #[derive(Clone, Default)]
    struct Buffer(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for Buffer {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(data);
            Ok(data.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    // E9: the guard the CLI tests use finds exactly the error lines the CLI's own logging
    // writes, so a change of layout fails here rather than silencing every E9 assertion.
    #[test]
    fn the_test_guard_finds_the_cli_s_error_lines() {
        let buffer = Buffer::default();
        let writer = buffer.clone();
        let subscriber = super::subscriber(tracing_subscriber::EnvFilter::new("warn"), move || {
            writer.clone()
        });
        tracing::subscriber::with_default(subscriber, || {
            tracing::warn!("ERROR in a warning's text");
            tracing::error!(path = "a.md", "reading failed");
            // The OS trust store's report of a refused certificate is no error (R-3.3.62).
            tracing::error!(
                target: "rustls_platform_verifier::verification::others",
                "failed to verify TLS certificate"
            );
        });
        let log = String::from_utf8(buffer.0.lock().unwrap().clone()).unwrap();
        let errors = test_support::error_log_lines(&log);
        assert_eq!(errors.len(), 1, "{log}");
        assert!(errors[0].contains("reading failed"), "{log}");
        assert_eq!(
            test_support::error_log_lines("error: no vault here\n"),
            Vec::<&str>::new()
        );
    }
}
