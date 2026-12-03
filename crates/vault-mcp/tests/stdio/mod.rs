// SPDX-License-Identifier: AGPL-3.0-or-later
//! Shared by the stdio tests that look at this device's state under `.allmend/local/` (presence,
//! the read log): the warnings log of the test binary, a vault in a temporary folder on a clock
//! the test moves, and a client of a stdio server run as an agent.

use std::path::Path;
use std::sync::{Arc, OnceLock};

use jiff::Timestamp;
use test_support::LogBuffer;
use vault_core::history::Actor;
use vault_core::ids::SeededIdGen;
use vault_core::vault::{ManualClock, NativeFs, Vault, VaultConfig, VaultEnv};
use vault_mcp::{McpServer, VaultService};

use crate::common;

/// When the tests' clock starts.
pub const NOW: &str = "2026-11-25T10:00:00Z";

/// The log of this test binary: only a failure-path test may warn.
pub fn logs() -> &'static LogBuffer {
    static LOGS: OnceLock<LogBuffer> = OnceLock::new();
    LOGS.get_or_init(|| {
        let buffer = LogBuffer::default();
        let writer = buffer.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::WARN)
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .finish();
        tracing::subscriber::set_global_default(subscriber).unwrap();
        buffer
    })
}

/// A vault in `dir` in time zone `zone`, holding `files` (written as another program would,
/// before it is opened), and the clock its server sees.
pub fn vault_in(dir: &Path, zone: &str, files: &[(&str, &str)]) -> (Vault, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::new(NOW.parse::<Timestamp>().unwrap()));
    let env = |seed| VaultEnv {
        clock: Arc::clone(&clock) as _,
        id_gen: Box::new(SeededIdGen::new(seed)),
    };
    let fs = || Arc::new(NativeFs::new(dir));
    Vault::init(
        fs(),
        VaultConfig::new("Test vault", zone),
        &Actor::System,
        env(7),
    )
    .unwrap();
    for (path, text) in files {
        std::fs::write(dir.join(path), text).unwrap();
    }
    (Vault::open(fs(), env(11)).unwrap(), clock)
}

/// A client of a stdio server over `service`, run as `allmend mcp --as agent:helper`.
pub async fn helper_client(service: VaultService) -> common::Client {
    let server = McpServer::stdio(service, false, Some(Actor::Agent("helper".into())));
    common::connect_to(server, "some client").await
}
