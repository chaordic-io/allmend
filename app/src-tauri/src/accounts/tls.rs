// SPDX-License-Identifier: AGPL-3.0-or-later
//! How the desktop app talks to a sync server (R-3.4.33; docs/proposals/app-sync.md §3.11):
//! `https://` only, plain `http://` only to this device; certificates the OS trusts; and a
//! self-signed certificate for the server's name and in date only after the user accepted its
//! SHA-256 fingerprint, which is then the only certificate that server is trusted with. Anything
//! else is refused with what is wrong; there is no "ignore certificate errors".

use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError};

use reqwest::Url;
use reqwest::blocking::Client;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, DigitallySignedStruct, SignatureScheme};
use serde::Serialize;
use sha2::{Digest, Sha256};
use vault_core::sync::account;

/// What is wrong with a server's certificate, as the app shows it (R-3.4.33). Every
/// fingerprint is the SHA-256 of the certificate, 64 lowercase hex digits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum CertificateProblem {
    /// Self-signed, for the server's name and in date: the user may accept it after comparing
    /// the fingerprint with the server's.
    SelfSigned {
        /// The certificate's fingerprint.
        fingerprint: String,
    },
    /// Not the certificate accepted for this server (a renewal, or someone in between). The new
    /// one could be accepted in its place; nothing reaches the server until it is.
    Changed {
        /// The fingerprint accepted before.
        pinned: String,
        /// The fingerprint the server shows now.
        presented: String,
    },
    /// Expired, or not valid yet: refused.
    Expired {
        /// The certificate's fingerprint.
        fingerprint: String,
    },
    /// For another name than the server's: refused.
    WrongName {
        /// The certificate's fingerprint.
        fingerprint: String,
    },
    /// Issued by an authority the OS does not trust: refused. Install the organisation's CA in
    /// the OS, or use a publicly trusted certificate.
    UnknownIssuer {
        /// The certificate's fingerprint.
        fingerprint: String,
    },
    /// Refused for another reason (revoked, the wrong use, unreadable).
    Other {
        /// The certificate's fingerprint.
        fingerprint: String,
        /// What the check said.
        reason: String,
    },
}

impl CertificateProblem {
    /// The fingerprint the user may accept: a self-signed certificate's, or the new one of a
    /// changed certificate; `None` for a refusal.
    #[must_use]
    pub fn acceptable(&self) -> Option<&str> {
        match self {
            Self::SelfSigned { fingerprint } => Some(fingerprint),
            Self::Changed { presented, .. } => Some(presented),
            _ => None,
        }
    }

    /// In English, for logs and the error's message.
    #[must_use]
    pub fn describe(&self) -> String {
        match self {
            Self::SelfSigned { fingerprint } => {
                format!("the server's certificate is self-signed (SHA-256 {fingerprint})")
            }
            Self::Changed { pinned, presented } => format!(
                "the server's certificate changed: accepted SHA-256 {pinned}, now {presented}"
            ),
            Self::Expired { .. } => "the server's certificate has expired or is not valid yet; \
                 renew it on the server"
                .to_owned(),
            Self::WrongName { .. } => "the server's certificate is for another name; use the \
                 address it was made for, or a certificate for this one"
                .to_owned(),
            Self::UnknownIssuer { .. } => "the server's certificate is from an authority this \
                 computer does not trust; install the organisation's CA in the OS, or use a \
                 publicly trusted certificate"
                .to_owned(),
            Self::Other { reason, .. } => format!("the server's certificate is refused: {reason}"),
        }
    }
}

/// Why an address is not a server the app talks to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddressProblem {
    /// Not an `http(s)://` address with a host.
    NotAServer,
    /// `http://` to another computer.
    PlainHttp,
}

/// The canonical server URL the app may talk to (R-3.4.33): `https://` with a host, or
/// `http://` to this device; no user name, password, query or fragment.
///
/// # Errors
/// [`AddressProblem::PlainHttp`] for `http://` to another computer, else
/// [`AddressProblem::NotAServer`].
pub fn server_address(raw: &str) -> Result<String, AddressProblem> {
    let server = account::server_url(raw).map_err(|_| AddressProblem::NotAServer)?;
    let url = Url::parse(&server).map_err(|_| AddressProblem::NotAServer)?;
    let plain = url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && url.host_str().is_some_and(|h| !h.is_empty());
    match url.scheme() {
        _ if !plain => Err(AddressProblem::NotAServer),
        "https" => Ok(server),
        "http" if url.host_str().is_some_and(account::is_this_device) => Ok(server),
        "http" => Err(AddressProblem::PlainHttp),
        _ => Err(AddressProblem::NotAServer),
    }
}

/// The SHA-256 fingerprint of a certificate, 64 lowercase hex digits.
#[must_use]
pub fn fingerprint(cert: &[u8]) -> String {
    hex::encode(Sha256::digest(cert))
}

/// The crypto the app's TLS uses: aws-lc-rs, as reqwest's own.
fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::aws_lc_rs::default_provider())
}

/// What the last handshake's check found, for the caller to read after a request failed.
pub type Seen = Arc<Mutex<Option<CertificateProblem>>>;

/// The app's certificate check: the OS trust store, or the fingerprint the user accepted for
/// this server (R-3.4.33). A refusal is recorded in `seen` with what is wrong.
#[derive(Debug)]
struct Verifier {
    platform: rustls_platform_verifier::Verifier,
    provider: Arc<CryptoProvider>,
    pinned: Option<String>,
    seen: Seen,
}

impl Verifier {
    fn refuse(&self, problem: CertificateProblem) -> rustls::Error {
        *self.seen.lock().unwrap_or_else(PoisonError::into_inner) = Some(problem);
        rustls::Error::InvalidCertificate(CertificateError::ApplicationVerificationFailure)
    }
}

/// A self-signed certificate's own trouble: for another name, or out of date; `None` when it is
/// for `name` and in date. Checked by webpki with the certificate as its own trust anchor: the
/// validity is checked before anything else of the certificate, so a self-signed certificate
/// that calls itself a CA (as `openssl req -x509` makes them) still gets its dates checked, and
/// its `CaUsedAsEndEntity` is no trouble here.
fn self_signed_trouble(
    cert: &CertificateDer<'_>,
    name: &ServerName<'_>,
    now: UnixTime,
    provider: &CryptoProvider,
) -> Option<CertificateProblem> {
    let fingerprint = fingerprint(cert);
    let Ok(ee) = webpki::EndEntityCert::try_from(cert) else {
        return Some(CertificateProblem::Other {
            fingerprint,
            reason: "unreadable certificate".to_owned(),
        });
    };
    if ee.verify_is_valid_for_subject_name(name).is_err() {
        return Some(CertificateProblem::WrongName { fingerprint });
    }
    let anchors = [webpki::anchor_from_trusted_cert(cert).ok()?];
    let checked = ee.verify_for_usage(
        provider.signature_verification_algorithms.all,
        &anchors,
        &[],
        now,
        webpki::KeyUsage::server_auth(),
        None,
        None,
    );
    match checked {
        Err(
            webpki::Error::CertExpired { .. }
            | webpki::Error::CertNotValidYet { .. }
            | webpki::Error::InvalidCertValidity,
        ) => Some(CertificateProblem::Expired { fingerprint }),
        _ => None,
    }
}

/// Whether `cert` names itself as its issuer, and came alone.
fn is_self_signed(cert: &CertificateDer<'_>, intermediates: &[CertificateDer<'_>]) -> bool {
    intermediates.is_empty()
        && webpki::EndEntityCert::try_from(cert).is_ok_and(|ee| ee.issuer() == ee.subject())
}

/// What the OS's refusal means, for a certificate that is not self-signed.
fn platform_problem(error: &rustls::Error, fingerprint: String) -> CertificateProblem {
    use CertificateError as C;
    match error {
        rustls::Error::InvalidCertificate(
            C::Expired | C::ExpiredContext { .. } | C::NotValidYet | C::NotValidYetContext { .. },
        ) => CertificateProblem::Expired { fingerprint },
        rustls::Error::InvalidCertificate(
            C::NotValidForName | C::NotValidForNameContext { .. },
        ) => CertificateProblem::WrongName { fingerprint },
        rustls::Error::InvalidCertificate(C::UnknownIssuer) => {
            CertificateProblem::UnknownIssuer { fingerprint }
        }
        other => CertificateProblem::Other {
            fingerprint,
            reason: other.to_string(),
        },
    }
}

impl ServerCertVerifier for Verifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let presented = fingerprint(end_entity);
        // The accepted certificate is the only one this server is trusted with; it still has to
        // be for this name and in date.
        if self.pinned.as_deref() == Some(presented.as_str()) {
            return match self_signed_trouble(end_entity, server_name, now, &self.provider) {
                None => Ok(ServerCertVerified::assertion()),
                Some(problem) => Err(self.refuse(problem)),
            };
        }
        let platform = self.platform.verify_server_cert(
            end_entity,
            intermediates,
            server_name,
            ocsp_response,
            now,
        );
        let problem = match (&platform, &self.pinned) {
            (Ok(_), None) => return platform,
            (Ok(_), Some(pinned)) => CertificateProblem::Changed {
                pinned: pinned.clone(),
                presented,
            },
            (Err(error), pinned) => {
                if is_self_signed(end_entity, intermediates) {
                    match self_signed_trouble(end_entity, server_name, now, &self.provider) {
                        Some(trouble) => trouble,
                        None => match pinned {
                            Some(pinned) => CertificateProblem::Changed {
                                pinned: pinned.clone(),
                                presented,
                            },
                            None => CertificateProblem::SelfSigned {
                                fingerprint: presented,
                            },
                        },
                    }
                } else {
                    platform_problem(error, presented)
                }
            }
        };
        Err(self.refuse(problem))
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// An HTTP client for one server (R-3.4.33): its certificate checked by [`Verifier`] with the
/// fingerprint accepted for it (`pinned`), no redirects, and `https` only unless the server is
/// this device. The check's refusal lands in the returned [`Seen`].
///
/// # Errors
/// The TLS setup or the client cannot be built.
pub fn client(
    server: &str,
    pinned: Option<String>,
    timeout: std::time::Duration,
) -> Result<(Client, Seen), String> {
    build(
        pinned,
        server.starts_with("https://"),
        reqwest::redirect::Policy::none(),
        timeout,
        None,
    )
}

/// An HTTP client for a domain's discovery document (R-3.8.22): certificates the OS trusts only
/// (a domain is not a server, and no fingerprint is accepted for one), up to
/// [`account::DISCOVERY_REDIRECTS`] redirects, as a domain may publish its document as one, and `https`
/// only, unless the document is on this device (`https` false). The check's refusal lands in
/// the returned [`Seen`]. `resolve` takes a domain to be at an address of its own rather than
/// where DNS says (`None` in the app; a test's local server for a domain).
///
/// # Errors
/// The TLS setup or the client cannot be built.
pub fn discovery_client(
    https: bool,
    timeout: std::time::Duration,
    resolve: Option<(&str, SocketAddr)>,
) -> Result<(Client, Seen), String> {
    build(
        None,
        https,
        account::discovery_redirect_policy(),
        timeout,
        resolve,
    )
}

fn build(
    pinned: Option<String>,
    https: bool,
    redirect: reqwest::redirect::Policy,
    timeout: std::time::Duration,
    resolve: Option<(&str, SocketAddr)>,
) -> Result<(Client, Seen), String> {
    let provider = provider();
    let seen = Seen::default();
    let verifier = Verifier {
        platform: rustls_platform_verifier::Verifier::new(provider.clone())
            .map_err(|e| e.to_string())?,
        provider: provider.clone(),
        pinned,
        seen: seen.clone(),
    };
    let tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .dangerous() // Not dangerous: the verifier is stricter than the default (R-3.4.33).
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    let mut builder = Client::builder();
    if let Some((domain, at)) = resolve {
        builder = builder.resolve(domain, at);
    }
    let client = builder
        .tls_backend_preconfigured(tls)
        .https_only(https)
        .redirect(redirect)
        // A server out of reach is told within this, not the system's minutes-long default.
        .connect_timeout(std::time::Duration::from_secs(15))
        .timeout(timeout)
        .build()
        .map_err(|e| e.to_string())?;
    Ok((client, seen))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    /// R-3.4.33: `https` anywhere, `http` only to this device; the address is canonical.
    #[test]
    fn r_3_4_33_plain_http_only_to_this_device() {
        for ok in [
            "https://sync.example.org/",
            "https://sync.example.org:8443/allmend",
            "http://localhost:8080",
            "http://LOCALHOST",
            "http://127.0.0.1:3000/",
            "http://[::1]:3000",
        ] {
            let got = server_address(ok).unwrap();
            assert!(!got.ends_with('/'), "{got}");
        }
        for (bad, why) in [
            ("http://sync.example.org", AddressProblem::PlainHttp),
            ("http://127.0.0.2", AddressProblem::PlainHttp),
            ("http://192.168.1.10:3000", AddressProblem::PlainHttp),
            ("http://localhost.example.org", AddressProblem::PlainHttp),
            ("http://[::2]", AddressProblem::PlainHttp),
            ("ftp://sync.example.org", AddressProblem::NotAServer),
            ("sync.example.org", AddressProblem::NotAServer),
            ("https://me:pw@sync.example.org", AddressProblem::NotAServer),
            ("https://sync.example.org/?x=1", AddressProblem::NotAServer),
            ("https://sync.example.org/#x", AddressProblem::NotAServer),
            ("", AddressProblem::NotAServer),
        ] {
            assert_eq!(server_address(bad), Err(why), "{bad}");
        }
    }

    proptest::proptest! {
        /// R-3.4.33: no `http` address to a named host other than `localhost` is ever accepted,
        /// and every `https` one with a plain host is, canonical once.
        #[test]
        fn r_3_4_33_http_to_another_host_is_always_refused(
            host in "[a-z][a-z0-9-]{0,15}(\\.[a-z]{2,6}){0,2}",
            port in proptest::option::of(1u16..),
            path in "(/[a-z0-9]{1,8}){0,2}/?",
        ) {
            // A label that starts `xn--` is an IDNA A-label (RFC 5890), not a plain host: the URL
            // host parser decodes it as punycode and refuses one that is not (`xn--`), so it is
            // no address at all; `an_invalid_punycode_host_is_no_server` pins that.
            proptest::prop_assume!(!host.split('.').any(|label| label.starts_with("xn--")));
            let port = port.map_or_else(String::new, |p| format!(":{p}"));
            let http = server_address(&format!("http://{host}{port}{path}"));
            if host == "localhost" {
                proptest::prop_assert!(http.is_ok());
            } else {
                proptest::prop_assert_eq!(http, Err(AddressProblem::PlainHttp));
            }
            let https = server_address(&format!("https://{host}{port}{path}")).unwrap();
            proptest::prop_assert_eq!(server_address(&https), Ok(https.clone()));
        }
    }

    #[test]
    fn an_invalid_punycode_host_is_no_server() {
        // Found by the property above (host `xn--`): an A-label that is not valid punycode is not
        // a host, so neither scheme makes it a server address.
        for bad in ["http://xn--", "https://xn--", "https://xn--.example.org"] {
            assert_eq!(
                server_address(bad),
                Err(AddressProblem::NotAServer),
                "{bad}"
            );
        }
    }

    #[test]
    fn r_3_4_33_only_a_self_signed_or_changed_certificate_can_be_accepted() {
        let f = || "ab".repeat(32);
        assert_eq!(
            CertificateProblem::SelfSigned { fingerprint: f() }.acceptable(),
            Some(f().as_str())
        );
        assert_eq!(
            CertificateProblem::Changed {
                pinned: "cd".repeat(32),
                presented: f()
            }
            .acceptable(),
            Some(f().as_str())
        );
        for refused in [
            CertificateProblem::Expired { fingerprint: f() },
            CertificateProblem::WrongName { fingerprint: f() },
            CertificateProblem::UnknownIssuer { fingerprint: f() },
            CertificateProblem::Other {
                fingerprint: f(),
                reason: "x".to_owned(),
            },
        ] {
            assert_eq!(refused.acceptable(), None, "{refused:?}");
            assert_ne!(refused.describe(), "");
        }
    }

    /// The JSON the UI reads (step 6 decodes it): a `kind` and camelCase fields.
    #[test]
    fn r_3_4_33_a_certificate_problem_crosses_the_bridge_tagged_by_kind() {
        let json = serde_json::to_value(CertificateProblem::Changed {
            pinned: "a".to_owned(),
            presented: "b".to_owned(),
        })
        .unwrap();
        assert_eq!(
            json,
            serde_json::json!({"kind": "changed", "pinned": "a", "presented": "b"})
        );
        let json = serde_json::to_value(CertificateProblem::WrongName {
            fingerprint: "a".to_owned(),
        })
        .unwrap();
        assert_eq!(
            json,
            serde_json::json!({"kind": "wrongName", "fingerprint": "a"})
        );
    }

    /// A plain `http` server on this computer that answers every request with `reply`: its
    /// address and how many requests it was sent.
    fn answering(reply: String) -> (SocketAddr, Arc<std::sync::atomic::AtomicUsize>) {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = listener.local_addr().unwrap();
        let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = Arc::clone(&asked);
        std::thread::spawn(move || {
            for mut stream in listener.incoming().map_while(Result::ok) {
                count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let mut head = [0; 4096];
                let _ = stream.read(&mut head); // The request is never looked at.
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        (at, asked)
    }

    /// R-3.8.22, R-3.4.33: a domain's discovery document is asked over `https` only: a plain
    /// `http` address is never asked, nor one a domain redirects to; only `https` false (the
    /// document on this device) follows it.
    #[test]
    fn r_3_8_22_a_domain_is_never_followed_to_plain_http() {
        let timeout = std::time::Duration::from_secs(10);
        let document = "{\"server\": \"https://sync.example.org\"}";
        let (plain, asked) = answering(format!(
            "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{document}",
            document.len()
        ));
        let (discovery, _) = discovery_client(true, timeout, None).unwrap();
        assert!(discovery.get(format!("http://{plain}/")).send().is_err());
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 0);

        // A domain over `https` (its test certificate pinned here, as the OS trusts no test
        // certificate) that redirects to plain `http` on another host.
        let (redirect, _) = answering(format!(
            "HTTP/1.1 302 Found\r\nlocation: http://{plain}/.well-known/allmend\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
        ));
        let proxy = super::super::tls_proxy::TlsProxy::start(&redirect.to_string(), "self-signed");
        let domain = format!("https://localhost:{}/.well-known/allmend", proxy.port);
        let pinned = || Some(super::super::tls_proxy::fingerprint_of("self-signed"));
        let (https_only, _) = build(
            pinned(),
            true,
            account::discovery_redirect_policy(),
            timeout,
            None,
        )
        .unwrap();
        assert!(https_only.get(&domain).send().is_err());
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 0);
        // The same redirect is followed when `http` is allowed: the refusal is the `https` rule's.
        let (any, _) = build(
            pinned(),
            false,
            account::discovery_redirect_policy(),
            timeout,
            None,
        )
        .unwrap();
        assert_eq!(any.get(&domain).send().unwrap().text().unwrap(), document);
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
    }
}
