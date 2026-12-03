// SPDX-License-Identifier: AGPL-3.0-or-later
//! Identifiers of rows in the account database.
//!
//! Every identifier is 128 random bits written as 32 lowercase hex characters, so identifiers
//! cannot be guessed or enumerated (E4). Each kind has its own type, so a vault id can never be
//! passed where a user id is expected.

use std::fmt;

use rand::Rng as _;
use serde::Serialize;

/// The length of an identifier in hex characters.
pub const ID_LEN: usize = 32;

macro_rules! id_type {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            /// A new random identifier.
            #[must_use]
            pub fn random() -> Self {
                Self(random_hex())
            }

            /// Parses an identifier from a request or a row: 32 lowercase hex characters.
            /// Returns `None` for anything else.
            #[must_use]
            pub fn parse(s: &str) -> Option<Self> {
                is_id(s).then(|| Self(s.to_owned()))
            }

            /// The identifier as stored and sent.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self.0)
            }
        }
    };
}

id_type!(
    /// A user account.
    UserId
);
id_type!(
    /// A vault.
    VaultId
);
id_type!(
    /// A device token (one per signed-in client).
    DeviceTokenId
);
id_type!(
    /// An agent token.
    AgentTokenId
);
id_type!(
    /// An invite to a vault.
    InviteId
);

fn random_hex() -> String {
    let mut bytes = [0_u8; ID_LEN / 2];
    rand::rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

fn is_id(s: &str) -> bool {
    s.len() == ID_LEN && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn random_ids_parse_and_differ() {
        let a = VaultId::random();
        let b = VaultId::random();
        assert_ne!(a, b);
        assert_eq!(VaultId::parse(a.as_str()), Some(a.clone()));
        assert_eq!(a.to_string(), a.as_str());
        assert!(format!("{a:?}").starts_with("VaultId("));
    }

    #[test]
    fn rejects_non_ids() {
        for bad in [
            "",
            "abc",
            &"A".repeat(32),
            &"g".repeat(32),
            &"a".repeat(33),
            "../etc/passwd",
        ] {
            assert_eq!(UserId::parse(bad), None, "{bad}");
        }
    }

    proptest! {
        #[test]
        fn parse_never_panics_and_round_trips(s in ".{0,40}") {
            if let Some(id) = InviteId::parse(&s) {
                prop_assert_eq!(id.as_str(), s.as_str());
            }
        }

        // Strings that are ids: they parse, and give back the same text.
        #[test]
        fn ids_round_trip(s in "[0-9a-f]{32}") {
            let id = InviteId::parse(&s);
            prop_assert!(id.is_some());
            let id = id.unwrap();
            prop_assert_eq!(id.as_str(), s.as_str());
        }
    }
}
