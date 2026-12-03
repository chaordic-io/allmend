// SPDX-License-Identifier: AGPL-3.0-or-later
//! OAuth 2.1 for remote MCP (MCP authorization spec, revision 2026-07-28; docs/SPEC.md 3.11): the
//! pure rules. The endpoints are in `http::oauth`, the records in `db::oauth`.
//!
//! An access token issued here is an agent token (`vlt_agt_…`) scoped to the vaults and role the
//! user consented to, so every rule for agent tokens (R-2.6, R-3.8.7) applies to it, and an agent
//! token created by hand is accepted the same way. OAuth-issued ones expire after
//! [`ACCESS_TTL`] seconds and come with a refresh token that is rotated on every use.

use sha2::{Digest as _, Sha256};

use crate::authz::AgentRole;

/// Access tokens issued through OAuth live this long, in seconds.
pub const ACCESS_TTL: i64 = 60 * 60;
/// Refresh tokens live this long without use, in seconds.
pub const REFRESH_TTL: i64 = 30 * 24 * 60 * 60;
/// Authorization codes live this long, in seconds.
pub const CODE_TTL: i64 = 5 * 60;
/// A consent page is valid this long, in seconds.
pub const CONSENT_TTL: i64 = 10 * 60;
/// The scope that grants reading.
pub const SCOPE_READ: &str = "vault.read";
/// The scope that grants reading and writing.
pub const SCOPE_WRITE: &str = "vault.write";
/// The most redirect URIs one client registers.
pub const MAX_REDIRECT_URIS: usize = 10;

/// The issuer identifier: the public URL without a trailing slash.
#[must_use]
pub fn issuer(public_url: &str) -> String {
    public_url.trim_end_matches('/').to_owned()
}

/// The canonical URI of this server's MCP endpoint (the `resource` of RFC 8707 and RFC 9728).
#[must_use]
pub fn resource(public_url: &str) -> String {
    format!("{}/mcp", issuer(public_url))
}

/// Whether a `resource` parameter names this server's MCP endpoint (scheme and host compared
/// without case, as the spec asks servers to accept).
#[must_use]
pub fn is_our_resource(public_url: &str, given: &str) -> bool {
    let ours = resource(public_url);
    let given = given.trim_end_matches('/');
    match (split_origin(&ours), split_origin(given)) {
        (Some((a_origin, a_path)), Some((b_origin, b_path))) => {
            a_origin.eq_ignore_ascii_case(b_origin) && a_path == b_path
        }
        _ => false,
    }
}

fn split_origin(url: &str) -> Option<(&str, &str)> {
    let after_scheme = url.find("://")? + 3;
    let path_start = url[after_scheme..]
        .find('/')
        .map_or(url.len(), |i| after_scheme + i);
    Some((&url[..path_start], &url[path_start..]))
}

/// Whether a redirect URI may be registered: `https://`, or `http://` to a loopback host
/// (`localhost`, `127.0.0.1`, `[::1]`); absolute, no fragment, no whitespace, at most 2000 bytes.
#[must_use]
pub fn valid_redirect_uri(uri: &str) -> bool {
    if uri.len() > 2000
        || uri.contains('#')
        || uri.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return false;
    }
    if let Some(rest) = uri.strip_prefix("https://") {
        return host_of(rest).is_some_and(|h| !h.is_empty());
    }
    uri.strip_prefix("http://")
        .and_then(host_of)
        .is_some_and(|h| matches!(h, "localhost" | "127.0.0.1" | "[::1]"))
}

/// The host of `rest` (an URL after its scheme), without port, userinfo refused.
fn host_of(rest: &str) -> Option<&str> {
    let authority = rest.split(['/', '?']).next()?;
    if authority.contains('@') {
        return None;
    }
    if authority.starts_with('[') {
        let end = authority.find(']')?;
        return Some(&authority[..=end]);
    }
    Some(authority.split(':').next().unwrap_or(authority))
}

/// Whether the redirect URI goes to the user's own machine (the consent page warns then).
#[must_use]
pub fn is_loopback(uri: &str) -> bool {
    uri.strip_prefix("http://")
        .or_else(|| uri.strip_prefix("https://"))
        .and_then(host_of)
        .is_some_and(|h| matches!(h, "localhost" | "127.0.0.1" | "[::1]"))
}

/// The host of a redirect URI, shown on the consent page.
#[must_use]
pub fn redirect_host(uri: &str) -> String {
    uri.split_once("://")
        .and_then(|(_, rest)| host_of(rest))
        .unwrap_or(uri)
        .to_owned()
}

/// The highest role a requested scope allows: `vault.write` editor, `vault.read` (or nothing)
/// viewer. `None` for an unknown scope.
#[must_use]
pub fn role_for_scope(scope: &str) -> Option<AgentRole> {
    let mut role = AgentRole::Viewer;
    for s in scope.split(' ').filter(|s| !s.is_empty()) {
        match s {
            SCOPE_READ => {}
            SCOPE_WRITE => role = AgentRole::Editor,
            _ => return None,
        }
    }
    Some(role)
}

/// The scope a role grants.
#[must_use]
pub fn scope_for_role(role: AgentRole) -> &'static str {
    match role {
        AgentRole::Viewer => SCOPE_READ,
        AgentRole::Editor => "vault.read vault.write",
    }
}

/// Whether a PKCE code challenge is a well-formed S256 challenge (43 base64url characters).
#[must_use]
pub fn valid_challenge(challenge: &str) -> bool {
    challenge.len() == 43 && challenge.bytes().all(is_base64url)
}

/// Whether `verifier` (43 to 128 unreserved characters, RFC 7636) hashes to `challenge` with S256,
/// compared in constant time.
#[must_use]
pub fn pkce_matches(verifier: &str, challenge: &str) -> bool {
    let well_formed = (43..=128).contains(&verifier.len())
        && verifier
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b));
    well_formed
        && crate::token::constant_time_eq(
            base64url(&Sha256::digest(verifier.as_bytes())).as_bytes(),
            challenge.as_bytes(),
        )
}

const fn is_base64url(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_'
}

/// Base64url without padding (RFC 4648 §5).
#[must_use]
pub fn base64url(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// The agent token name for a client: its name reduced to `A-Z a-z 0-9 . _ -` (R-3.8.7), at most
/// 48 characters; `mcp-client` when nothing is left.
#[must_use]
pub fn token_name(client_name: &str) -> String {
    let reduced: String = client_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._-".contains(c) {
                c
            } else {
                '-'
            }
        })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let reduced: String = reduced.chars().take(48).collect();
    if reduced.is_empty() {
        "mcp-client".to_owned()
    } else {
        reduced
    }
}

/// Everything but RFC 3986's unreserved characters.
const NOT_UNRESERVED: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// Percent-encodes a query parameter value (everything but RFC 3986 unreserved characters).
#[must_use]
pub fn percent_encode(value: &str) -> String {
    percent_encoding::utf8_percent_encode(value, NOT_UNRESERVED).to_string()
}

/// `uri` with `params` added to its query.
#[must_use]
pub fn with_query(uri: &str, params: &[(&str, &str)]) -> String {
    let mut out = uri.to_owned();
    let mut sep = if uri.contains('?') { '&' } else { '?' };
    for (k, v) in params {
        out.push(sep);
        out.push_str(k);
        out.push('=');
        out.push_str(&percent_encode(v));
        sep = '&';
    }
    out
}

/// Parses an `application/x-www-form-urlencoded` body into its pairs, in order (repeated names
/// kept). Malformed escapes are kept as they are.
#[must_use]
pub fn parse_form(body: &str) -> Vec<(String, String)> {
    form_urlencoded::parse(body.as_bytes())
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

/// The first value of `name` in parsed form pairs.
#[must_use]
pub fn form_value<'a>(pairs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

/// Escapes text for HTML element content and attribute values.
#[must_use]
pub fn html_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use proptest::prelude::*;

    // R-3.11.3: the RFC 7636 appendix B example.
    #[test]
    fn pkce_s256_matches_the_rfc_example() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let challenge = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
        assert!(valid_challenge(challenge));
        assert!(pkce_matches(verifier, challenge));
        assert!(!pkce_matches(
            "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXl",
            challenge
        ));
        assert!(!pkce_matches("short", challenge));
        assert!(!valid_challenge("plain-text-challenge"));
    }

    #[test]
    fn base64url_matches_known_vectors() {
        for (input, want) in [
            ("", ""),
            ("f", "Zg"),
            ("fo", "Zm8"),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg"),
            ("\u{ff}\u{fe}", "w7_Dvg"),
        ] {
            assert_eq!(base64url(input.as_bytes()), want, "{input:?}");
        }
    }

    // R-3.11.2
    #[test]
    fn redirect_uris_are_https_or_loopback() {
        for good in [
            "https://app.example/cb",
            "http://localhost:33418/callback",
            "http://127.0.0.1/cb",
            "http://[::1]:9/x",
            "https://x.example",
        ] {
            assert!(valid_redirect_uri(good), "{good}");
        }
        for bad in [
            "http://evil.example/cb",
            "https://app.example/cb#frag",
            "javascript:alert(1)",
            "https://user@evil.example/",
            "",
            "https:///x",
            "https://a b/",
        ] {
            assert!(!valid_redirect_uri(bad), "{bad}");
        }
        assert!(is_loopback("http://127.0.0.1:5/cb"));
        assert!(!is_loopback("https://app.example/cb"));
        assert_eq!(
            redirect_host("https://app.example:8443/cb?x=1"),
            "app.example"
        );
    }

    #[test]
    fn form_escapes_take_two_hex_digits_only() {
        // A sign is no hex digit: `%+1` is not the byte 0x01.
        assert_eq!(parse_form("a=%+1"), [("a".to_owned(), "% 1".to_owned())]);
        assert_eq!(
            parse_form("a=%41&a=b+c&x"),
            [
                ("a".to_owned(), "A".to_owned()),
                ("a".to_owned(), "b c".to_owned()),
                ("x".to_owned(), String::new())
            ]
        );
        assert_eq!(percent_encode("a b/~*"), "a%20b%2F~%2A");
    }

    // R-3.11.4
    #[test]
    fn scopes_map_to_roles() {
        assert_eq!(role_for_scope(""), Some(AgentRole::Viewer));
        assert_eq!(role_for_scope("vault.read"), Some(AgentRole::Viewer));
        assert_eq!(
            role_for_scope("vault.read vault.write"),
            Some(AgentRole::Editor)
        );
        assert_eq!(role_for_scope("vault.write"), Some(AgentRole::Editor));
        assert_eq!(role_for_scope("vault.read admin"), None);
        assert_eq!(scope_for_role(AgentRole::Editor), "vault.read vault.write");
        assert_eq!(
            role_for_scope(scope_for_role(AgentRole::Viewer)),
            Some(AgentRole::Viewer)
        );
    }

    // R-3.11.5
    #[test]
    fn the_resource_is_the_mcp_endpoint() {
        assert_eq!(
            resource("https://vault.example/"),
            "https://vault.example/mcp"
        );
        assert!(is_our_resource(
            "https://vault.example",
            "https://vault.example/mcp"
        ));
        assert!(is_our_resource(
            "https://vault.example",
            "HTTPS://Vault.Example/mcp/"
        ));
        assert!(!is_our_resource(
            "https://vault.example",
            "https://vault.example/MCP"
        ));
        assert!(!is_our_resource(
            "https://vault.example",
            "https://other.example/mcp"
        ));
        assert!(!is_our_resource(
            "https://vault.example",
            "vault.example/mcp"
        ));
    }

    #[test]
    fn names_queries_and_html() {
        assert_eq!(token_name("Claude Desktop (beta)"), "Claude-Desktop-beta");
        assert_eq!(token_name("ééé"), "mcp-client");
        assert_eq!(token_name(&"x".repeat(100)).len(), 48);
        assert_eq!(
            with_query("https://a/cb", &[("code", "a b"), ("state", "x&y")]),
            "https://a/cb?code=a%20b&state=x%26y"
        );
        assert_eq!(
            with_query("https://a/cb?k=1", &[("code", "c")]),
            "https://a/cb?k=1&code=c"
        );
        assert_eq!(
            html_escape("<a href=\"x\">'&'</a>"),
            "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&#39;&lt;/a&gt;"
        );
    }

    proptest! {
        #[test]
        fn rules_never_panic(s in "\\PC{0,80}") {
            let _ = valid_redirect_uri(&s);
            let _ = is_loopback(&s);
            let _ = redirect_host(&s);
            let _ = role_for_scope(&s);
            let _ = pkce_matches(&s, &s);
            let _ = is_our_resource("https://v.example", &s);
            let name = token_name(&s);
            prop_assert!(crate::http::valid_agent_token_name(&name));
            prop_assert!(!html_escape(&s).contains('<'));
        }

        #[test]
        fn form_encoding_round_trips(pairs in proptest::collection::vec(("\\PC{0,12}", "\\PC{0,20}"), 0..5)) {
            let body: Vec<String> = pairs.iter().map(|(k, v)| format!("{}={}", percent_encode(k), percent_encode(v))).collect();
            let parsed = parse_form(&body.join("&"));
            prop_assert_eq!(parsed, pairs);
        }

        #[test]
        fn form_parsing_never_panics(s in "\\PC{0,60}") {
            let _ = parse_form(&s);
        }

        #[test]
        fn base64url_has_the_right_length(bytes in proptest::collection::vec(any::<u8>(), 0..64)) {
            let encoded = base64url(&bytes);
            prop_assert_eq!(encoded.len(), (bytes.len() * 4).div_ceil(3));
            prop_assert!(encoded.bytes().all(is_base64url));
        }
    }
}
