// SPDX-License-Identifier: AGPL-3.0-or-later
//! Bearer tokens: device tokens, agent tokens and invite tokens (R-3.8.5).
//!
//! A token is `vlt_<kind>_` followed by 64 lowercase hex characters (256 random bits). The prefix
//! makes a leaked token recognisable (secret scanners, logs). The server shows a token once, when
//! it is created, and stores only its SHA-256 hash. Lookups go through the hash, and the stored
//! hash is compared with the presented one in constant time.

use std::fmt;

use rand::Rng as _;
use sha2::{Digest as _, Sha256};

/// The number of random bytes in a token.
pub const SECRET_BYTES: usize = 32;

/// What a token is for. The prefix says which kind a token is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    /// Issued at login to one client (`vlt_dev_`).
    Device,
    /// Named, scoped to vaults, with a role (`vlt_agt_`).
    Agent,
    /// Accepts an invite to a vault (`vlt_inv_`).
    Invite,
    /// An OAuth authorization code (`vlt_oac_`), exchanged once for tokens.
    OAuthCode,
    /// An OAuth refresh token (`vlt_ort_`), rotated on every use.
    OAuthRefresh,
    /// The ticket of an OAuth consent page (`vlt_ocs_`): its form's anti-forgery token.
    OAuthConsent,
}

impl TokenKind {
    /// Every kind.
    pub const ALL: [Self; 6] = [
        Self::Device,
        Self::Agent,
        Self::Invite,
        Self::OAuthCode,
        Self::OAuthRefresh,
        Self::OAuthConsent,
    ];

    /// The prefix in front of the random part.
    #[must_use]
    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Device => "vlt_dev_",
            Self::Agent => "vlt_agt_",
            Self::Invite => "vlt_inv_",
            Self::OAuthCode => "vlt_oac_",
            Self::OAuthRefresh => "vlt_ort_",
            Self::OAuthConsent => "vlt_ocs_",
        }
    }
}

/// The plaintext of a newly created token. It is returned to the caller once and never stored.
/// `Debug` is redacted.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    /// The token as the client sends it.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(<redacted>)")
    }
}

/// The SHA-256 hash of a token, as stored.
#[derive(Clone, PartialEq, Eq)]
pub struct TokenHash([u8; 32]);

impl TokenHash {
    /// The hash as stored in the database (64 lowercase hex characters).
    #[must_use]
    pub fn to_hex(&self) -> String {
        hex::encode(self.0)
    }

    /// Compares with a stored hex hash in constant time.
    #[must_use]
    pub fn matches_hex(&self, stored: &str) -> bool {
        let mut decoded = [0_u8; 32];
        hex::decode_to_slice(stored, &mut decoded).is_ok() && constant_time_eq(&self.0, &decoded)
    }
}

impl fmt::Debug for TokenHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TokenHash(..)")
    }
}

/// Why a presented token was refused before any lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TokenError {
    /// Not a `vlt_` token of a known kind with 64 lowercase hex characters.
    #[error("malformed token")]
    Malformed,
}

/// Creates a token of the given kind: its plaintext (to show once) and its hash (to store).
#[must_use]
pub fn generate(kind: TokenKind) -> (Secret, TokenHash) {
    let mut bytes = [0_u8; SECRET_BYTES];
    rand::rng().fill_bytes(&mut bytes);
    let secret = format!("{}{}", kind.prefix(), hex::encode(bytes));
    let hash = hash(&secret);
    (Secret(secret), hash)
}

/// Checks a presented token's shape and returns its kind and hash. Never panics, whatever the
/// input.
///
/// # Errors
/// [`TokenError::Malformed`] for anything that is not a token.
pub fn parse(presented: &str) -> Result<(TokenKind, TokenHash), TokenError> {
    let kind = TokenKind::ALL
        .into_iter()
        .find(|k| presented.starts_with(k.prefix()))
        .ok_or(TokenError::Malformed)?;
    let random = &presented[kind.prefix().len()..];
    if random.len() != SECRET_BYTES * 2
        || !random
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(TokenError::Malformed);
    }
    Ok((kind, hash(presented)))
}

fn hash(token: &str) -> TokenHash {
    TokenHash(Sha256::digest(token.as_bytes()).into())
}

/// Equality of two byte strings in time that depends only on their lengths.
#[must_use]
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let diff = a.iter().zip(b).fold(0_u8, |acc, (x, y)| acc | (x ^ y));
    std::hint::black_box(diff) == 0
}

/// The credential of an `Authorization: Bearer <token>` header, trimmed; `None` without one. The
/// scheme is matched ignoring case (RFC 9110 section 11.1, RFC 6750). Shared by the REST API and
/// `/mcp`, so both accept the same headers.
#[must_use]
pub fn bearer(headers: &axum::http::HeaderMap) -> Option<&str> {
    let value = headers
        .get(axum::http::header::AUTHORIZATION)?
        .to_str()
        .ok()?;
    let (scheme, credential) = value.trim_start().split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("bearer")
        .then(|| credential.trim())
}

/// The web app's session cookie (R-3.8.17): it holds a device token, set by
/// `POST /auth/login` with `{"session": "cookie"}`.
pub const SESSION_COOKIE: &str = "allmend_session";

/// How long the browser keeps the session cookie, in seconds: 400 days, the longest browsers
/// allow (RFC 6265bis). The device token itself lasts until it is revoked (R-3.8.5).
pub const SESSION_COOKIE_MAX_AGE: u64 = 400 * 24 * 60 * 60;

/// The header a web app request sends with the session cookie (R-3.8.17), and its value.
pub const CLIENT_HEADER: &str = "x-allmend-client";

/// The `Set-Cookie` value that stores `token` as the session: kept from scripts (`HttpOnly`),
/// sent only over HTTPS or to localhost (`Secure`), and never with requests from other sites
/// (`SameSite=Strict`).
#[must_use]
pub fn session_cookie_set(token: &str) -> String {
    format!(
        "{SESSION_COOKIE}={token}; Path=/; Max-Age={SESSION_COOKIE_MAX_AGE}; HttpOnly; Secure; SameSite=Strict"
    )
}

/// The `Set-Cookie` value that removes the session cookie.
#[must_use]
pub fn session_cookie_clear() -> String {
    format!("{SESSION_COOKIE}=; Path=/; Max-Age=0; HttpOnly; Secure; SameSite=Strict")
}

/// The session cookie's value from the `Cookie` headers, if any.
#[must_use]
pub fn session_cookie(headers: &axum::http::HeaderMap) -> Option<&str> {
    headers
        .get_all(axum::http::header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == SESSION_COOKIE)
        .map(|(_, value)| value.trim())
        .filter(|value| !value.is_empty())
}

/// Whether the request says it comes from the web app (`X-Allmend-Client: web`).
#[must_use]
pub fn is_web_client(headers: &axum::http::HeaderMap) -> bool {
    headers
        .get(CLIENT_HEADER)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("web"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    fn cookie_of(values: &[&str]) -> Option<String> {
        let mut headers = axum::http::HeaderMap::new();
        for v in values {
            headers.append(
                axum::http::header::COOKIE,
                axum::http::HeaderValue::from_str(v).unwrap(),
            );
        }
        session_cookie(&headers).map(str::to_owned)
    }

    // R-3.8.17: the session cookie is found among others, in any Cookie header.
    #[test]
    fn the_session_cookie_is_read_among_others() {
        assert_eq!(
            cookie_of(&["allmend_session=vlt_x"]).as_deref(),
            Some("vlt_x")
        );
        assert_eq!(
            cookie_of(&["theme=dark; allmend_session=vlt_x; lang=de"]).as_deref(),
            Some("vlt_x")
        );
        assert_eq!(
            cookie_of(&["theme=dark", "allmend_session=vlt_y"]).as_deref(),
            Some("vlt_y")
        );
        assert_eq!(cookie_of(&["allmend_session="]), None);
        assert_eq!(cookie_of(&["xallmend_session=vlt_x"]), None);
        assert_eq!(cookie_of(&[]), None);
    }

    // R-3.8.17: the cookie is HttpOnly, Secure and SameSite=Strict; clearing it keeps them.
    #[test]
    fn the_session_cookie_is_kept_from_scripts_and_other_sites() {
        for set in [session_cookie_set("vlt_x"), session_cookie_clear()] {
            for attr in ["Path=/", "HttpOnly", "Secure", "SameSite=Strict"] {
                assert!(set.split("; ").any(|a| a == attr), "{set} lacks {attr}");
            }
        }
        assert!(session_cookie_set("vlt_x").starts_with("allmend_session=vlt_x;"));
        assert!(session_cookie_clear().contains("Max-Age=0"));
    }

    #[test]
    fn the_web_client_header_is_matched_ignoring_case() {
        let mut headers = axum::http::HeaderMap::new();
        assert!(!is_web_client(&headers));
        headers.insert(CLIENT_HEADER, axum::http::HeaderValue::from_static("Web"));
        assert!(is_web_client(&headers));
        headers.insert(CLIENT_HEADER, axum::http::HeaderValue::from_static("cli"));
        assert!(!is_web_client(&headers));
    }

    proptest! {
        // Any other cookies around it never hide or change the session cookie.
        #[test]
        fn other_cookies_never_change_the_session(
            before in proptest::collection::vec("[a-z]{1,8}=[a-z0-9]{0,8}", 0..4),
            after in proptest::collection::vec("[a-z]{1,8}=[a-z0-9]{0,8}", 0..4),
            token in "vlt_dev_[a-f0-9]{8}",
        ) {
            let mut parts = before;
            parts.push(format!("allmend_session={token}"));
            parts.extend(after);
            let joined = parts.join("; ");
            prop_assert_eq!(cookie_of(&[joined.as_str()]), Some(token));
        }
    }

    use super::*;
    use proptest::prelude::*;

    fn bearer_of(value: &str) -> Option<String> {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            axum::http::header::AUTHORIZATION,
            axum::http::HeaderValue::from_str(value).unwrap(),
        );
        bearer(&headers).map(str::to_owned)
    }

    // RFC 9110 section 11.1: the auth scheme is case-insensitive.
    #[test]
    fn the_bearer_scheme_is_matched_ignoring_case() {
        for value in [
            "Bearer vlt_x",
            "bearer vlt_x",
            "BEARER  vlt_x ",
            " Bearer vlt_x",
        ] {
            assert_eq!(bearer_of(value).as_deref(), Some("vlt_x"), "{value}");
        }
        assert_eq!(bearer_of("Basic dXNlcg=="), None);
        assert_eq!(bearer_of("Bearervlt_x"), None);
        assert_eq!(bearer(&axum::http::HeaderMap::new()), None);
    }

    // R-3.8.5
    #[test]
    fn generated_tokens_are_prefixed_random_and_hashed() {
        for kind in TokenKind::ALL {
            let (secret, hash) = generate(kind);
            assert!(secret.expose().starts_with(kind.prefix()));
            assert_eq!(secret.expose().len(), kind.prefix().len() + 64);
            let (parsed_kind, parsed_hash) = parse(secret.expose()).unwrap();
            assert_eq!(parsed_kind, kind);
            assert_eq!(parsed_hash, hash);
            assert!(hash.matches_hex(&hash.to_hex()));
            // The stored form never contains the plaintext.
            assert!(!hash.to_hex().contains(&secret.expose()[8..]));
            let (other, _) = generate(kind);
            assert_ne!(other, secret);
        }
    }

    #[test]
    fn secrets_and_hashes_are_redacted_in_debug_output() {
        let (secret, hash) = generate(TokenKind::Agent);
        assert!(!format!("{secret:?}").contains(&secret.expose()[8..]));
        assert!(!format!("{hash:?}").contains(&hash.to_hex()));
    }

    #[test]
    fn rejects_malformed_tokens() {
        let good_random = "a".repeat(64);
        for bad in [
            String::new(),
            "vlt_dev_".to_owned(),
            format!("vlt_xxx_{good_random}"),
            format!("vlt_dev_{}", "A".repeat(64)),
            format!("vlt_dev_{}", "a".repeat(63)),
            format!("vlt_dev_{}", "a".repeat(65)),
            format!("Bearer vlt_dev_{good_random}"),
            format!("vlt_dev_{}é", "a".repeat(62)),
        ] {
            assert_eq!(parse(&bad).err(), Some(TokenError::Malformed), "{bad:?}");
        }
    }

    #[test]
    fn hash_comparison_refuses_other_and_malformed_hashes() {
        let (_, hash) = generate(TokenKind::Device);
        let (_, other) = generate(TokenKind::Device);
        assert!(!hash.matches_hex(&other.to_hex()));
        assert!(!hash.matches_hex("zz"));
        assert!(!hash.matches_hex(""));
        assert!(!constant_time_eq(b"ab", b"abc"));
        assert!(constant_time_eq(b"abc", b"abc"));
    }

    proptest! {
        // R-3.8.5: parsing never panics and only accepts well-formed tokens.
        #[test]
        fn parse_never_panics(s in "\\PC{0,90}") {
            if let Ok((kind, _)) = parse(&s) {
                prop_assert!(s.starts_with(kind.prefix()));
                prop_assert_eq!(s.len(), kind.prefix().len() + 64);
            }
        }

        #[test]
        fn well_formed_tokens_round_trip(bytes in proptest::array::uniform32(any::<u8>()), k in 0_usize..6) {
            let kind = TokenKind::ALL[k];
            let token = format!("{}{}", kind.prefix(), hex::encode(bytes));
            let (parsed, hash) = parse(&token).unwrap();
            prop_assert_eq!(parsed, kind);
            prop_assert!(hash.matches_hex(&hex::encode(Sha256::digest(token.as_bytes()))));
        }
    }
}
