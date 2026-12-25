// SPDX-License-Identifier: AGPL-3.0-or-later
//! A TLS server in front of an `allmend-server` whose certificate a test changes (R-3.4.33),
//! shared by the app's tests (`app/src-tauri/tests/accounts.rs`, `tests/vaults_sync.rs`, the
//! unit tests of `src/accounts`: a domain's certificate, R-3.8.22) and the CLI's
//! (`crates/vault-cli/tests/sync_e2e.rs`: the certificate the app accepted, R-3.3.62). Behind
//! this crate's `tls` feature. Unlike most of this crate it runs on a Tokio runtime of its own.
//!
//! The certificates in `fixtures/tls` (EC P-256) were made with `openssl req -x509` for
//! `localhost` and `127.0.0.1` (valid for 100 years; `self-signed`, `renewed`), for
//! `example.invalid` (`other-name`), with `openssl ca -selfsign -startdate 20000101000000Z
//! -enddate 20010101000000Z` (`expired`), and by an unknown CA (`issued`, the leaf then the CA).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use sha2::{Digest, Sha256};

/// A TLS server in front of an upstream whose certificate the test changes.
pub struct TlsProxy {
    /// The port it listens on, on `127.0.0.1`.
    pub port: u16,
    config: Arc<Mutex<Arc<rustls::ServerConfig>>>,
    /// Counts the certificates presented; a change ends the connections open until then.
    generation: tokio::sync::watch::Sender<u64>,
    _runtime: tokio::runtime::Runtime,
}

/// A fixture by its file name, found from this crate's own folder.
fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/tls")
        .join(name)
}

/// The certificates (the leaf first) of the fixture `name`.
fn chain(name: &str) -> Vec<CertificateDer<'static>> {
    CertificateDer::pem_file_iter(fixture(&format!("{name}.pem")))
        .unwrap_or_else(|e| panic!("fixture {name}.pem: {e}"))
        .map(|c| c.unwrap_or_else(|e| panic!("fixture {name}.pem: {e}")))
        .collect()
}

fn server_config(name: &str) -> Arc<rustls::ServerConfig> {
    let key = PrivateKeyDer::from_pem_file(fixture(&format!("{name}.key")))
        .unwrap_or_else(|e| panic!("fixture {name}.key: {e}"));
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap_or_else(|e| panic!("TLS versions: {e}"))
    .with_no_client_auth()
    .with_single_cert(chain(name), key)
    .unwrap_or_else(|e| panic!("fixture {name}: {e}"));
    Arc::new(config)
}

/// The SHA-256 fingerprint of a fixture's certificate (its first), 64 lowercase hex digits.
///
/// # Panics
/// When the fixture is missing or unreadable.
#[must_use]
pub fn fingerprint_of(name: &str) -> String {
    let chain = chain(name);
    let cert = chain
        .first()
        .unwrap_or_else(|| panic!("fixture {name}.pem holds no certificate"));
    hex::encode(Sha256::digest(cert))
}

impl TlsProxy {
    /// Starts a TLS server presenting the fixture `cert`, relaying each connection to
    /// `upstream` (`host:port`, or `http://host:port`).
    ///
    /// # Panics
    /// When the runtime, the listener or the fixture cannot be had.
    #[must_use]
    pub fn start(upstream: &str, cert: &str) -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap_or_else(|e| panic!("runtime: {e}"));
        let config = Arc::new(Mutex::new(server_config(cert)));
        let (generation, presented) = tokio::sync::watch::channel(0u64);
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap_or_else(|e| panic!("bind: {e}"));
        let port = listener
            .local_addr()
            .unwrap_or_else(|e| panic!("address: {e}"))
            .port();
        let upstream = upstream.trim_start_matches("http://").to_owned();
        let current = config.clone();
        runtime.spawn(async move {
            loop {
                let Ok((client, _)) = listener.accept().await else {
                    continue;
                };
                let acceptor = tokio_rustls::TlsAcceptor::from(
                    current
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .clone(),
                );
                let upstream = upstream.clone();
                let mut changed = presented.clone();
                changed.mark_unchanged();
                tokio::spawn(async move {
                    // A client that refuses the certificate ends the handshake: nothing to relay.
                    let Ok(mut tls) = acceptor.accept(client).await else {
                        return;
                    };
                    let Ok(mut server) = tokio::net::TcpStream::connect(&upstream).await else {
                        return;
                    };
                    tokio::select! {
                        _ = tokio::io::copy_bidirectional(&mut tls, &mut server) => {}
                        _ = changed.changed() => {}
                    }
                });
            }
        });
        Self {
            port,
            config,
            generation,
            _runtime: runtime,
        }
    }

    /// Presents the certificate `cert` from now on, as a server restarted with it would: the
    /// connections open until now end.
    ///
    /// # Panics
    /// When the fixture cannot be read.
    pub fn present(&self, cert: &str) {
        *self.config.lock().unwrap_or_else(PoisonError::into_inner) = server_config(cert);
        self.generation.send_modify(|n| *n += 1);
    }
}
