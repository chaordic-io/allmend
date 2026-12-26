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
                // The certificate and the generation it belongs to are taken under one lock, which
                // `present` also holds while it changes both: a connection accepted while the
                // certificate changes either gets the new one or is ended by the change.
                let (acceptor, mut changed) = {
                    let config = current.lock().unwrap_or_else(PoisonError::into_inner);
                    let mut changed = presented.clone();
                    changed.mark_unchanged();
                    (tokio_rustls::TlsAcceptor::from(config.clone()), changed)
                };
                let upstream = upstream.clone();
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
        let config = server_config(cert);
        let mut current = self.config.lock().unwrap_or_else(PoisonError::into_inner);
        *current = config;
        self.generation.send_modify(|n| *n += 1);
        drop(current);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use std::io::{Read as _, Write as _};
    use std::net::{TcpListener, TcpStream};
    use std::sync::{Arc, Mutex, PoisonError};
    use std::time::Duration;

    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::crypto::CryptoProvider;
    use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
    use rustls::{DigitallySignedStruct, SignatureScheme};
    use sha2::{Digest, Sha256};

    use super::{TlsProxy, fingerprint_of};

    /// Trusts any certificate and remembers the fingerprint of the one presented.
    #[derive(Debug)]
    struct Recorder {
        seen: Mutex<Option<String>>,
        provider: Arc<CryptoProvider>,
    }

    impl ServerCertVerifier for Recorder {
        fn verify_server_cert(
            &self,
            end_entity: &CertificateDer<'_>,
            _intermediates: &[CertificateDer<'_>],
            _server_name: &ServerName<'_>,
            _ocsp_response: &[u8],
            _now: UnixTime,
        ) -> Result<ServerCertVerified, rustls::Error> {
            *self.seen.lock().unwrap_or_else(PoisonError::into_inner) =
                Some(hex::encode(Sha256::digest(end_entity)));
            Ok(ServerCertVerified::assertion())
        }

        fn verify_tls12_signature(
            &self,
            _message: &[u8],
            _cert: &CertificateDer<'_>,
            _dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            Ok(HandshakeSignatureValid::assertion())
        }

        fn verify_tls13_signature(
            &self,
            _message: &[u8],
            _cert: &CertificateDer<'_>,
            _dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            Ok(HandshakeSignatureValid::assertion())
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            self.provider
                .signature_verification_algorithms
                .supported_schemes()
        }
    }

    /// An upstream that accepts every connection and keeps it open, saying nothing.
    fn silent_upstream() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        std::thread::spawn(move || {
            let mut held = Vec::new();
            for stream in listener.incoming().flatten() {
                held.push(stream);
            }
        });
        addr
    }

    /// A TLS connection to `port` after its handshake, and the fingerprint of the certificate it
    /// was shown.
    fn handshake(
        port: u16,
    ) -> (
        rustls::StreamOwned<rustls::ClientConnection, TcpStream>,
        String,
    ) {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let recorder = Arc::new(Recorder {
            seen: Mutex::new(None),
            provider: provider.clone(),
        });
        let config = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .dangerous()
            .with_custom_certificate_verifier(recorder.clone())
            .with_no_client_auth();
        let conn = rustls::ClientConnection::new(Arc::new(config), "localhost".try_into().unwrap())
            .unwrap();
        let sock = TcpStream::connect(("127.0.0.1", port)).unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut tls = rustls::StreamOwned::new(conn, sock);
        // Nothing to send; flushing drives the handshake to its end.
        while tls.conn.is_handshaking() {
            tls.conn.complete_io(&mut tls.sock).unwrap();
        }
        tls.flush().unwrap();
        let seen = recorder
            .seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .unwrap();
        (tls, seen)
    }

    /// Whether the proxy ends `tls` (end of stream or an error) within the read timeout, rather
    /// than leaving it open until the timeout.
    fn ended(tls: &mut rustls::StreamOwned<rustls::ClientConnection, TcpStream>) -> bool {
        let mut byte = [0u8; 1];
        match tls.read(&mut byte) {
            Ok(0) => true,
            Ok(_) => false,
            Err(e) => !matches!(
                e.kind(),
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
            ),
        }
    }

    #[test]
    fn a_change_of_certificate_ends_the_connections_shown_the_old_one() {
        let proxy = TlsProxy::start(&silent_upstream(), "self-signed");
        let (mut before, seen) = handshake(proxy.port);
        assert_eq!(seen, fingerprint_of("self-signed"));
        proxy.present("renewed");
        assert!(
            ended(&mut before),
            "the connection shown the old certificate stays open"
        );
        let (_after, seen) = handshake(proxy.port);
        assert_eq!(seen, fingerprint_of("renewed"));
    }

    /// Connections accepted while the certificate changes: each one either is shown the new
    /// certificate or is ended by the change, never kept open with the old one.
    #[test]
    fn a_connection_accepted_during_a_change_never_keeps_the_old_certificate() {
        let proxy = Arc::new(TlsProxy::start(&silent_upstream(), "self-signed"));
        let names = ["self-signed", "renewed"];
        for round in 0..40 {
            let next = names[(round + 1) % 2];
            let connecting = {
                let port = proxy.port;
                std::thread::spawn(move || handshake(port))
            };
            proxy.present(next);
            let (mut tls, seen) = connecting.join().unwrap();
            if seen != fingerprint_of(next) {
                assert!(
                    ended(&mut tls),
                    "round {round}: a connection shown the old certificate outlived the change"
                );
            }
        }
    }
}
