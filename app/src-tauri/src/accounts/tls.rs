// SPDX-License-Identifier: AGPL-3.0-or-later
//! How the desktop app talks to a sync server (R-3.4.33; docs/proposals/app-sync.md §3.11):
//! `https://` only, plain `http://` only to this device; certificates the OS trusts; and a
//! self-signed certificate for the server's name and in date only after the user accepted its
//! SHA-256 fingerprint, which is then the only certificate that server is trusted with. The check
//! is vault-core's (`vault_core::sync::account::tls`), the one the CLI uses too (R-3.3.62).

pub use vault_core::sync::account::tls::*;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use std::net::SocketAddr;
    use std::sync::Arc;

    use vault_core::sync::account;

    use super::*;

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
        let (https_only, _) = client_with(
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
        let (any, _) = client_with(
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
