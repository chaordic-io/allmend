// SPDX-License-Identifier: AGPL-3.0-or-later
//! Which server `allmend login` signs in to (R-3.3.61): a server's address as given, else the
//! server an email address's or a domain's `/.well-known/allmend` names (R-3.8.22), through
//! `vault_core`'s lookup as the desktop sign-in uses it (R-3.6.173); then `GET /info` (R-3.8.20)
//! says whether that server signs in with a password before one is sent.

use std::sync::PoisonError;

use vault_core::sync::account::{
    self, ACCOUNT_TIMEOUT, AccountApi, FindError, PasswordRefusal, discovery_url, find_server,
    password_refusal, tls,
};

use crate::commands::{Failure, fail};
use crate::remote::EXIT_SERVER;

/// The server a login goes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginServer {
    /// Its URL, canonical (`http(s)://…` without a trailing `/`).
    pub url: String,
    /// The email address or domain it was looked up from; `None` for an address given.
    pub looked_up_from: Option<String>,
}

/// The server `text` names: text with `://` is a server's address and asks nothing; an email
/// address or a domain is looked up (R-3.8.22).
///
/// # Errors
/// Exit 1 for text that is none of those or a domain that names no server; exit 6 for a domain
/// out of reach.
pub fn login_server(text: &str) -> Result<LoginServer, Failure> {
    if text.contains("://") {
        let url = account::server_url(text).map_err(|e| fail(1, e.to_string()))?;
        return Ok(LoginServer {
            url,
            looked_up_from: None,
        });
    }
    let Some(document) = discovery_url(text) else {
        return Err(find_failure(&FindError::NotAnAddress(
            text.trim().to_owned(),
        )));
    };
    // The lookup's client is the desktop sign-in's (R-3.6.173): its redirects, its timeouts,
    // certificates the OS trusts only.
    let (client, seen) =
        tls::discovery_client(document.starts_with("https://"), ACCOUNT_TIMEOUT, None)
            .map_err(|e| fail(EXIT_SERVER, e))?;
    let url = find_server(&client, text).map_err(|e| {
        let refused = seen.lock().unwrap_or_else(PoisonError::into_inner).take();
        lookup_failure(&e, refused.as_ref())
    })?;
    if let Some(refusal) = password_refusal(&url) {
        let why = match refusal {
            PasswordRefusal::PlainHttp => {
                "over plain http; the password goes there only over https (or to this computer)"
            }
            PasswordRefusal::NotPlain => {
                "with a user name, a query or a fragment, which is no server's address"
            }
            PasswordRefusal::NotAUrl => "at an address that is not a server's URL",
        };
        return Err(fail(
            1,
            format!(
                "{} names the server {url} {why}; give its address yourself to use it anyway",
                text.trim()
            ),
        ));
    }
    Ok(LoginServer {
        url,
        looked_up_from: Some(text.trim().to_owned()),
    })
}

/// Refuses, without asking any server, text that is none of a server's address, an email address
/// or a domain (R-3.3.61).
///
/// # Errors
/// Exit 1 for such text.
pub fn refuse_no_address(text: &str) -> Result<(), Failure> {
    if text.contains("://") {
        account::server_url(text).map_err(|e| fail(1, e.to_string()))?;
    } else if discovery_url(text).is_none() {
        return Err(find_failure(&FindError::NotAnAddress(
            text.trim().to_owned(),
        )));
    }
    Ok(())
}

/// The account's email when none is given: the text the server was looked up from, when it is
/// an email address (`ann@example.com`), not a bare domain or an address.
#[must_use]
pub fn email_of(text: &str) -> Option<String> {
    let text = text.trim();
    let (user, domain) = text.rsplit_once('@')?;
    (!user.is_empty()
        && !domain.is_empty()
        && !text.contains("://")
        && discovery_url(text).is_some())
    .then(|| text.to_owned())
}

/// The server's name from `GET /info` (R-3.8.20), refusing one that says it signs in otherwise
/// than with a password before the password is sent. `None` when the server doesn't say (an
/// older server) or can't be asked: the sign-in then reports what is wrong.
///
/// # Errors
/// Exit 1 for a server that takes no password.
pub fn password_server(api: &AccountApi) -> Result<Option<String>, Failure> {
    let Ok(Some(info)) = api.info() else {
        return Ok(None);
    };
    if info.sign_in.iter().any(|way| way == "password") {
        Ok(Some(info.name))
    } else {
        Err(fail(
            1,
            format!(
                "{} does not sign in with a password (it offers: {})",
                api.server(),
                info.sign_in.join(", ")
            ),
        ))
    }
}

/// A failed lookup as [`find_failure`] says it, or, for a domain out of reach whose certificate
/// the check refused (`refused`), what is wrong with that certificate, as exit 6 (R-3.3.62). A
/// domain's certificate is never accepted, only a server's (R-3.4.33).
fn lookup_failure(e: &FindError, refused: Option<&tls::CertificateProblem>) -> Failure {
    match (e, refused) {
        (FindError::Unreachable { url, .. }, Some(problem)) => fail(
            EXIT_SERVER,
            format!(
                "cannot reach {url}: {}; a domain's certificate is never accepted, only a server's",
                problem.describe()
            ),
        ),
        _ => find_failure(e),
    }
}

/// A failed lookup as an exit code (R-3.3.53): out of reach is 6, the rest 1.
fn find_failure(e: &FindError) -> Failure {
    let exit = match e {
        FindError::Unreachable { .. } => EXIT_SERVER,
        FindError::NotAnAddress(_) | FindError::NoServer { .. } => 1,
    };
    let hint = match e {
        FindError::NotAnAddress(_) => {
            "; give the server's address (`https://…`), an email address or a domain"
        }
        _ => "",
    };
    fail(exit, format!("{e}{hint}"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use proptest::prelude::*;

    use super::*;
    use vault_core::sync::account::password_may_go_to;

    /// R-3.3.62 (review vault-cli#3): a domain out of reach because its certificate was refused
    /// says what is wrong with the certificate, as exit 6, and that it cannot be accepted; any
    /// other failed lookup is said as before.
    #[test]
    fn r_3_3_62_a_domain_whose_certificate_was_refused_says_why() {
        let unreachable = FindError::Unreachable {
            url: "https://example.org/.well-known/allmend".into(),
            why: "error sending request".into(),
        };
        let problem = tls::CertificateProblem::SelfSigned {
            fingerprint: "ab".repeat(32),
        };
        let e = lookup_failure(&unreachable, Some(&problem));
        assert_eq!(e.exit, EXIT_SERVER);
        assert!(e.message.contains(&problem.describe()), "{}", e.message);
        assert!(
            e.message
                .contains("https://example.org/.well-known/allmend"),
            "{}",
            e.message
        );
        assert!(e.message.contains("never accepted"), "{}", e.message);
        let plain = lookup_failure(&unreachable, None);
        assert_eq!(
            (plain.exit, plain.message),
            (EXIT_SERVER, unreachable.to_string())
        );
        let none = FindError::NoServer {
            url: "https://example.org/.well-known/allmend".into(),
            why: "404".into(),
        };
        let e = lookup_failure(&none, Some(&problem));
        assert_eq!((e.exit, e.message), (1, none.to_string()));
    }

    #[test]
    fn r_3_3_61_an_address_is_used_as_given() {
        let found = login_server("https://sync.example.org/").unwrap();
        assert_eq!(
            found,
            LoginServer {
                url: "https://sync.example.org".into(),
                looked_up_from: None
            }
        );
    }

    #[test]
    fn r_3_3_61_text_that_is_no_address_is_exit_1() {
        for text in ["", "two words", "a/b", "@example.com", "ftp:/x"] {
            let e = login_server(text).unwrap_err();
            assert_eq!(e.exit, 1, "{text:?}: {}", e.message);
        }
        assert!(
            login_server("two words")
                .unwrap_err()
                .message
                .contains("is not an email address or a domain")
        );
    }

    #[test]
    fn r_3_8_22_a_server_named_over_plain_http_only_on_this_computer() {
        for url in [
            "https://sync.example.org",
            "http://localhost:8080",
            "http://127.0.0.1:1",
            "http://[::1]:2",
        ] {
            assert!(password_may_go_to(url), "{url}");
        }
        for url in [
            "http://sync.example.org",
            "http://10.0.0.2",
            "ftp://x",
            "nonsense",
        ] {
            assert!(!password_may_go_to(url), "{url}");
        }
    }

    #[test]
    fn r_3_3_61_text_that_is_no_address_is_refused_before_anything_else() {
        for text in ["", "two words", "a/b", "@example.com", "ann@exa mple.com"] {
            let e = refuse_no_address(text).unwrap_err();
            assert_eq!(e.exit, 1, "{text:?}: {}", e.message);
        }
        for text in ["https://sync.example.org", "ann@example.com", "example.com"] {
            assert!(refuse_no_address(text).is_ok(), "{text:?}");
        }
    }

    #[test]
    fn r_3_3_61_lookup_failures_have_their_exit_codes() {
        let unreachable = FindError::Unreachable {
            url: "u".into(),
            why: "w".into(),
        };
        let none = FindError::NoServer {
            url: "u".into(),
            why: "w".into(),
        };
        assert_eq!(find_failure(&unreachable).exit, EXIT_SERVER);
        assert_eq!(find_failure(&none).exit, 1);
        assert_eq!(find_failure(&FindError::NotAnAddress("x".into())).exit, 1);
    }

    #[test]
    fn r_3_3_61_the_email_comes_from_an_email_address_only() {
        assert_eq!(
            email_of(" ann@example.com ").as_deref(),
            Some("ann@example.com")
        );
        assert_eq!(email_of("example.com"), None);
        assert_eq!(email_of("https://ann@example.com"), None);
        assert_eq!(email_of("@example.com"), None);
        assert_eq!(email_of("ann@"), None);
        assert_eq!(email_of("an n@example.com"), None);
    }

    proptest! {
        // An email address taken as the account's is always one the lookup reads (R-3.8.22).
        #[test]
        fn r_3_3_61_an_email_taken_is_one_the_lookup_reads(text in "\\PC{0,40}") {
            if let Some(email) = email_of(&text) {
                prop_assert!(discovery_url(&email).is_some());
                prop_assert!(email.contains('@'));
                prop_assert_eq!(email.as_str(), text.trim());
            }
        }
    }
}
