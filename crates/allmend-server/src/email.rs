// SPDX-License-Identifier: AGPL-3.0-or-later
//! Email addresses as account identifiers (R-3.8.1).
//!
//! An address is normalised once, when it enters the server: surrounding whitespace removed,
//! Unicode NFC, lowercase. Two spellings of the same address are then the same account. Addresses
//! are personal data: [`Email`]'s `Debug` output is redacted so it never reaches a log line.

use std::fmt;

use unicode_normalization::UnicodeNormalization as _;

/// The longest address accepted (RFC 5321 path limit).
pub const MAX_LEN: usize = 254;
const MAX_LOCAL_LEN: usize = 64;

/// A normalised email address.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Email(String);

/// Why an address was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EmailError {
    /// Empty, too long, not exactly one `@`, an empty part, whitespace or control characters, or
    /// a malformed domain.
    #[error("not a valid email address")]
    Invalid,
}

impl Email {
    /// Normalises and checks an address.
    ///
    /// # Errors
    /// [`EmailError::Invalid`] when the address is not acceptable.
    pub fn parse(raw: &str) -> Result<Self, EmailError> {
        let normalised: String = raw.trim().nfc().flat_map(char::to_lowercase).collect();
        // Lowercasing can change the composition, so normalise once more.
        let normalised: String = normalised.nfc().collect();
        if normalised.len() > MAX_LEN {
            return Err(EmailError::Invalid);
        }
        let (local, domain) = normalised.split_once('@').ok_or(EmailError::Invalid)?;
        if local.is_empty()
            || local.len() > MAX_LOCAL_LEN
            || domain.contains('@')
            || !valid_domain(domain)
            || normalised
                .chars()
                .any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(EmailError::Invalid);
        }
        Ok(Self(normalised))
    }

    /// The normalised address, as stored.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The part before the `@`.
    #[must_use]
    pub fn local_part(&self) -> &str {
        self.0.split_once('@').map_or("", |(local, _)| local)
    }
}

fn valid_domain(domain: &str) -> bool {
    !domain.is_empty()
        && domain.len() <= 253
        && domain
            .split('.')
            .all(|label| !label.is_empty() && !label.starts_with('-') && !label.ends_with('-'))
}

impl fmt::Debug for Email {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Email(<redacted>)")
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use proptest::prelude::*;

    // R-3.8.1
    #[test]
    fn normalises_case_whitespace_and_unicode() {
        let a = Email::parse("  Sam@Example.COM ").unwrap();
        assert_eq!(a.as_str(), "sam@example.com");
        assert_eq!(a.local_part(), "sam");
        // "é" precomposed and decomposed are the same address.
        let composed = Email::parse("Ren\u{e9}@example.com").unwrap();
        let decomposed = Email::parse("RENE\u{301}@example.com").unwrap();
        assert_eq!(composed, decomposed);
    }

    #[test]
    fn rejects_malformed_addresses() {
        let long_local = format!("{}@example.com", "a".repeat(65));
        let long = format!("a@{}.com", "b".repeat(260));
        for bad in [
            "",
            "sam",
            "@example.com",
            "sam@",
            "sam@@example.com",
            "s am@example.com",
            "sam@exa mple.com",
            "sam@example..com",
            "sam@.example.com",
            "sam@-example.com",
            "sam@example-.com",
            "sam\u{7}@example.com",
            &long_local,
            &long,
        ] {
            assert_eq!(Email::parse(bad), Err(EmailError::Invalid), "{bad:?}");
        }
    }

    #[test]
    fn debug_output_is_redacted() {
        let email = Email::parse("secret@example.com").unwrap();
        assert!(!format!("{email:?}").contains("secret"));
    }

    proptest! {
        // R-3.8.1: normalisation never panics, is idempotent and ignores case.
        #[test]
        fn normalisation_is_idempotent(raw in "\\PC{0,80}") {
            if let Ok(email) = Email::parse(&raw) {
                let again = Email::parse(email.as_str()).unwrap();
                prop_assert_eq!(&again, &email);
                let upper = Email::parse(&raw.to_uppercase());
                if let Ok(upper) = upper {
                    // Uppercasing then lowercasing is not always the identity (e.g. "ß"), but
                    // ASCII addresses always meet again.
                    if raw.is_ascii() {
                        prop_assert_eq!(upper, email);
                    }
                }
            }
        }

        // R-3.8.1 on addresses that parse, non-ASCII and combining marks included (the
        // arbitrary strings above almost never do): normalising again changes nothing, and an
        // ASCII address in other letter case is the same account.
        #[test]
        fn parsed_addresses_are_normalised_once(
            local in "([a-zA-Z0-9._+]|\\p{L}|e\u{301}|A\u{30A}|\u{C5}){1,12}",
            domain in "([a-zA-Z0-9]|\\p{L}){1,12}(\\.[a-z0-9]{1,8}){0,2}",
        ) {
            let raw = format!("{local}@{domain}");
            let parsed = Email::parse(&raw);
            // Lowercasing can lengthen a few letters past the local part's limit: those are
            // skipped, and too many skips fail the test.
            prop_assume!(parsed.is_ok());
            let email = parsed.unwrap();
            prop_assert_eq!(Email::parse(email.as_str()).unwrap(), email.clone());
            let composed: String = email.as_str().nfc().collect();
            prop_assert_eq!(composed.as_str(), email.as_str());
            if raw.is_ascii() {
                prop_assert_eq!(Email::parse(&raw.to_uppercase()).unwrap(), email);
            }
        }

        #[test]
        fn plausible_addresses_are_accepted(
            local in "[a-zA-Z0-9._+]{1,30}",
            domain in "[a-z0-9]{1,20}(\\.[a-z0-9]{1,10}){0,3}",
        ) {
            let raw = format!("{local}@{domain}");
            let email = Email::parse(&raw).unwrap();
            prop_assert_eq!(email.as_str(), raw.to_lowercase());
        }
    }
}
