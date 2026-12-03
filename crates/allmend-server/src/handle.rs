// SPDX-License-Identifier: AGPL-3.0-or-later
//! Member handles: the vault-local names used by `@assign(handle)` (R-3.8.9).

use std::fmt;

use serde::Serialize;

use crate::email::Email;

/// The longest handle: vault-core's person handle limit (R-3.1.83), one rule (E2).
pub const MAX_LEN: usize = vault_core::vault::members::MAX_HANDLE_LEN;

/// A valid handle by vault-core's person handle rule (R-3.1.83): lowercase ASCII letters,
/// digits, `-` and `_`, starting with a letter or digit, at most [`MAX_LEN`] characters.
#[derive(Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct Handle(String);

impl Handle {
    /// Checks a handle as given by a user. No normalisation: a handle with capitals is refused so
    /// the user sees exactly what `@assign(...)` will contain. The rule is vault-core's person
    /// handle rule (R-3.1.83), one implementation for a member's and a collaborator's handle (E2).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        vault_core::vault::members::PersonHandle::parse(raw).map(|h| Self(h.as_str().to_owned()))
    }

    /// The default handle for a new member: the email's local part, reduced to the allowed
    /// characters; `member` when nothing is left.
    #[must_use]
    pub fn from_email(email: &Email) -> Self {
        let reduced: String = email
            .local_part()
            .chars()
            .filter_map(|c| match c {
                'a'..='z' | '0'..='9' | '-' | '_' => Some(c),
                '.' | '+' => Some('-'),
                _ => None,
            })
            .skip_while(|c| *c == '-' || *c == '_')
            .take(MAX_LEN - 4)
            .collect();
        Self::parse(&reduced).unwrap_or_else(|| Self("member".to_owned()))
    }

    /// This handle with a numeric suffix (`sam-2`), to make a default handle unique. It is
    /// checked by the one rule, so the server never makes a handle the core refuses; `member`
    /// with the suffix when the rule refuses it.
    #[must_use]
    pub fn with_suffix(&self, n: u32) -> Self {
        let suffix = format!("-{n}");
        let keep = MAX_LEN.saturating_sub(suffix.len()).min(self.0.len());
        Self::parse(&format!("{}{suffix}", &self.0[..keep]))
            .unwrap_or_else(|| Self(format!("member{suffix}")))
    }

    /// The handle as stored.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Handle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Handle({})", self.0)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use proptest::prelude::*;

    // R-3.8.9
    #[test]
    fn accepts_and_refuses_handles() {
        for good in ["sam", "s", "sam-2", "a_b", "0x", &"a".repeat(32)] {
            assert!(Handle::parse(good).is_some(), "{good}");
        }
        for bad in [
            "",
            "Sam",
            "-sam",
            "_sam",
            "sam!",
            "sa m",
            "sâm",
            &"a".repeat(33),
        ] {
            assert!(Handle::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn default_handles_come_from_the_email() {
        let h = |e: &str| {
            Handle::from_email(&Email::parse(e).unwrap())
                .as_str()
                .to_owned()
        };
        assert_eq!(h("Sam@example.com"), "sam");
        assert_eq!(h("sam.smith+x@example.com"), "sam-smith-x");
        assert_eq!(h(".sam@example.com"), "sam");
        assert_eq!(h("ééé@example.com"), "member");
        assert_eq!(
            Handle::parse("sam").unwrap().with_suffix(2).as_str(),
            "sam-2"
        );
        assert_eq!(
            Handle::parse(&"a".repeat(32))
                .unwrap()
                .with_suffix(10)
                .as_str()
                .len(),
            32
        );
    }

    /// The case table vault-core's person handles are checked against too (R-3.1.83), so the
    /// two rules can't drift (E2; docs/proposals/people-and-agents-list.md §3.3).
    const SHARED_CASES: &str = include_str!("../../vault-core/src/vault/person_handles.txt");

    // R-3.8.9 R-3.1.83
    #[test]
    fn the_shared_case_table_holds_for_the_server() {
        let mut n = 0;
        for line in SHARED_CASES
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
        {
            let (ok, handle) = (line.starts_with('+'), &line[2..]);
            assert_eq!(Handle::parse(handle).is_some(), ok, "{handle:?}");
            n += 1;
        }
        assert!(n > 15);
    }

    proptest! {
        // R-3.8.9: no normalisation; a handle accepted is exactly the text given, so the user
        // sees what `@assign(...)` will contain.
        #[test]
        fn an_accepted_handle_is_the_text_given(raw in prop_oneof!["[a-z0-9][a-z0-9_-]{0,35}", "[a-z0-9_A-Z.: -]{0,40}", "\\PC{0,8}"]) {
            if let Some(h) = Handle::parse(&raw) {
                prop_assert_eq!(h.as_str(), raw.as_str());
            }
        }
    }

    proptest! {
        #[test]
        fn default_handles_are_always_valid(local in "\\PC{1,60}", n in 2_u32..1000) {
            if let Ok(email) = Email::parse(&format!("{local}@example.com")) {
                let handle = Handle::from_email(&email);
                prop_assert!(Handle::parse(handle.as_str()).is_some());
                prop_assert!(Handle::parse(handle.with_suffix(n).as_str()).is_some());
            }
        }
    }
}
