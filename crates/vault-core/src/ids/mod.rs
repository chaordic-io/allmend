// SPDX-License-Identifier: AGPL-3.0-or-later
//! Task and note ids: format, generation, uniqueness, duplicate repair.
//!
//! An id is a prefix (`t-` for tasks, `n-` for notes) followed by 4 to 8 lowercase base32
//! characters (R-3.1.28). Generation goes through an injected [`IdGen`], so it is
//! deterministic in tests and the core stays free of OS randomness (R-3.1.29). Duplicate
//! repair (R-3.1.30) is in [`repair`].

pub mod repair;

pub use repair::{
    DuplicateId, IdChange, IdOccurrence, IdOwner, IdRepair, find_duplicate_ids, plan_id_repairs,
    taken_ids,
};

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The alphabet generated ids use: Crockford base32, lowercase (no `i`, `l`, `o`, `u`).
pub const GENERATED_ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

/// The length of a newly generated id body (R-3.1.29).
pub const GENERATED_LEN: usize = 6;

/// The shortest valid id body.
pub const MIN_LEN: usize = 4;

/// The longest valid id body.
pub const MAX_LEN: usize = 8;

/// How many candidates [`generate`] tries before giving up.
const MAX_ATTEMPTS: usize = 256;

/// Why a string is not a valid id, or no id could be generated.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IdError {
    /// The string does not start with the expected prefix.
    #[error("`{value}` does not start with `{prefix}`")]
    WrongPrefix {
        /// The string that was checked.
        value: String,
        /// The prefix it should have.
        prefix: &'static str,
    },
    /// The part after the prefix has the wrong length or a character outside `0-9a-z`.
    #[error("`{0}` must be the prefix followed by 4 to 8 lowercase base32 characters")]
    InvalidBody(String),
    /// Every generated candidate was already taken.
    #[error("could not generate an unused id after {MAX_ATTEMPTS} attempts")]
    Exhausted,
}

fn check(value: &str, prefix: &'static str) -> Result<(), IdError> {
    let Some(body) = value.strip_prefix(prefix) else {
        return Err(IdError::WrongPrefix {
            value: value.to_owned(),
            prefix,
        });
    };
    let valid = (MIN_LEN..=MAX_LEN).contains(&body.len())
        && body
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase());
    if valid {
        Ok(())
    } else {
        Err(IdError::InvalidBody(value.to_owned()))
    }
}

macro_rules! id_type {
    ($name:ident, $prefix:literal, $what:literal) => {
        #[doc = concat!("A ", $what, " id: `", $prefix, "` followed by 4 to 8 lowercase base32 characters (R-3.1.28).")]
        ///
        /// Serialised as a plain JSON string; deserialising validates it.
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(String);

        impl $name {
            /// The prefix every id of this kind starts with.
            pub const PREFIX: &'static str = $prefix;

            /// Validates `value` as an id of this kind.
            ///
            /// # Errors
            /// Returns why `value` is not a valid id.
            pub fn parse(value: &str) -> Result<Self, IdError> {
                check(value, $prefix)?;
                Ok(Self(value.to_owned()))
            }

            /// Generates a new id that `is_taken` rejects none of (R-3.1.29).
            ///
            /// # Errors
            /// Returns [`IdError::Exhausted`] if every candidate was taken.
            pub fn generate(
                id_gen: &mut dyn IdGen,
                is_taken: &dyn Fn(&str) -> bool,
            ) -> Result<Self, IdError> {
                generate($prefix, id_gen, is_taken).map(Self)
            }

            /// The id as written (`t-8f2k`).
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

        impl std::str::FromStr for $name {
            type Err = IdError;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Self::parse(s)
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(&self.0)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let s = String::deserialize(deserializer)?;
                Self::parse(&s).map_err(serde::de::Error::custom)
            }
        }
    };
}

id_type!(TaskId, "t-", "task");
id_type!(NoteId, "n-", "note");

/// A source of randomness for ids, injected so tests are deterministic (R-3.1.29).
///
/// The IO layer supplies one seeded from the operating system; the core never reads OS
/// randomness itself, which keeps it pure and portable to WASM.
pub trait IdGen {
    /// The next 64 random bits.
    fn next_u64(&mut self) -> u64;
}

/// A deterministic generator: `SplitMix64` from a seed. Seed it from OS randomness in
/// production and from a constant in tests.
#[derive(Debug, Clone)]
pub struct SeededIdGen {
    state: u64,
}

impl SeededIdGen {
    /// A generator that yields the same sequence for the same seed.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }
}

impl IdGen for SeededIdGen {
    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// Encodes the low `len * 5` bits of `bits` in [`GENERATED_ALPHABET`].
fn encode(bits: u64, len: usize) -> String {
    (0..len)
        .map(|i| {
            // Masked to five bits, so the index is always in range.
            let index = usize::try_from((bits >> (5 * i)) & 0x1f).unwrap_or(0);
            char::from(GENERATED_ALPHABET[index])
        })
        .collect()
}

fn generate(
    prefix: &str,
    id_gen: &mut dyn IdGen,
    is_taken: &dyn Fn(&str) -> bool,
) -> Result<String, IdError> {
    for attempt in 0..MAX_ATTEMPTS {
        // Grow the body after repeated collisions, up to the longest valid length.
        let len = (GENERATED_LEN + attempt / 64).min(MAX_LEN);
        let candidate = format!("{prefix}{}", encode(id_gen.next_u64(), len));
        if !is_taken(&candidate) {
            return Ok(candidate);
        }
    }
    Err(IdError::Exhausted)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    struct Constant(u64);
    impl IdGen for Constant {
        fn next_u64(&mut self) -> u64 {
            self.0
        }
    }

    #[test]
    fn r_3_1_28_accepts_valid_ids() {
        // R-3.1.28
        for id in ["t-8f2k", "t-3m9a", "t-abcdefgh", "t-0000"] {
            assert_eq!(TaskId::parse(id).unwrap().as_str(), id);
        }
        assert_eq!(NoteId::parse("n-4k2p9x").unwrap().to_string(), "n-4k2p9x");
    }

    #[test]
    fn r_3_1_28_rejects_invalid_ids() {
        // R-3.1.28
        assert!(matches!(
            TaskId::parse("n-8f2k"),
            Err(IdError::WrongPrefix { .. })
        ));
        assert!(matches!(
            NoteId::parse("t-8f2k"),
            Err(IdError::WrongPrefix { .. })
        ));
        for bad in [
            "t-abc",
            "t-abcdefghi",
            "t-ABCD",
            "t-ab_d",
            "t-",
            "t-ab d",
            "t-éabc",
        ] {
            assert!(
                matches!(TaskId::parse(bad), Err(IdError::InvalidBody(_))),
                "{bad}"
            );
        }
        assert_ne!(IdError::Exhausted.to_string(), "");
        assert!("t-zz".parse::<TaskId>().is_err());
        assert!("t-zzzz".parse::<TaskId>().is_ok());
    }

    #[test]
    fn r_3_1_29_generation_is_deterministic_and_valid() {
        // R-3.1.29
        let mut first_gen = SeededIdGen::new(7);
        let mut second_gen = SeededIdGen::new(7);
        let none = |_: &str| false;
        let first = TaskId::generate(&mut first_gen, &none).unwrap();
        let second = TaskId::generate(&mut second_gen, &none).unwrap();
        assert_eq!(first, second);
        assert_eq!(first.as_str().len(), 2 + GENERATED_LEN);
        assert!(TaskId::parse(first.as_str()).is_ok());
        assert!(
            first.as_str()[2..]
                .bytes()
                .all(|c| GENERATED_ALPHABET.contains(&c))
        );
        let note_id = NoteId::generate(&mut first_gen, &none).unwrap();
        assert!(note_id.as_str().starts_with("n-"));
    }

    #[test]
    fn r_3_1_29_generation_skips_taken_ids_and_gives_up() {
        // R-3.1.29
        let mut g = Constant(0);
        let taken = |s: &str| s == "t-000000";
        // Constant bits collide at length 6 for 64 attempts, then the body grows to 7.
        let id = TaskId::generate(&mut g, &taken).unwrap();
        assert_eq!(id.as_str(), "t-0000000");
        let all = |_: &str| true;
        assert_eq!(TaskId::generate(&mut g, &all), Err(IdError::Exhausted));
    }

    #[test]
    fn serde_round_trip() {
        let id = TaskId::parse("t-8f2k").unwrap();
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, "\"t-8f2k\"");
        assert_eq!(serde_json::from_str::<TaskId>(&json).unwrap(), id);
        assert!(serde_json::from_str::<TaskId>("\"x\"").is_err());
        let n: NoteId = serde_json::from_str("\"n-4k2p\"").unwrap();
        assert_eq!(serde_json::to_string(&n).unwrap(), "\"n-4k2p\"");
    }
}
