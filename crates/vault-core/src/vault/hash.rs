// SPDX-License-Identifier: AGPL-3.0-or-later
//! Content hashes: the SHA-256 of a file's bytes, written as 64 lowercase hex digits (R-3.3.5).

use std::fmt;
use std::str::FromStr;

use sha2::{Digest, Sha256};

/// The SHA-256 of a file's content. Compare-and-swap writes, history records and blob names
/// use it; it is the same digest sync uses for blobs (`docs/spec/04-sync.md`).
///
/// Serialised as 64 lowercase hex digits; parsing accepts exactly that spelling.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContentHash([u8; 32]);

/// Why a string is not a content hash.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not 64 lowercase hex digits")]
pub struct HashParseError(pub String);

impl ContentHash {
    /// The hash of `content`.
    #[must_use]
    pub fn of(content: &[u8]) -> Self {
        Self(Sha256::digest(content).into())
    }

    /// A hash from its raw digest.
    #[must_use]
    pub const fn from_bytes(digest: [u8; 32]) -> Self {
        Self(digest)
    }

    /// The raw digest.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// The hash as 64 lowercase hex digits.
    #[must_use]
    pub fn to_hex(&self) -> String {
        hex::encode(self.0)
    }
}

impl fmt::Display for ContentHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl fmt::Debug for ContentHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ContentHash({self})")
    }
}

impl FromStr for ContentHash {
    type Err = HashParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let lower_hex = s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        let mut out = [0u8; 32];
        if !lower_hex || hex::decode_to_slice(s, &mut out).is_err() {
            return Err(HashParseError(s.to_owned()));
        }
        Ok(Self(out))
    }
}

serde_as_text!(ContentHash);

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn r_3_3_5_hash_is_sha256_lower_hex() {
        // R-3.3.5
        let h = ContentHash::of(b"abc");
        assert_eq!(
            h.to_string(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(h.to_string().parse::<ContentHash>().unwrap(), h);
        assert_eq!(h.as_bytes().len(), 32);
        assert!(format!("{h:?}").starts_with("ContentHash(ba78"));
        let json = serde_json::to_string(&h).unwrap();
        assert_eq!(serde_json::from_str::<ContentHash>(&json).unwrap(), h);
        for bad in ["", "abc", &h.to_string().to_uppercase(), &"g".repeat(64)] {
            let err = bad.parse::<ContentHash>().unwrap_err();
            assert!(err.to_string().contains("hex"));
        }
        assert!(serde_json::from_str::<ContentHash>("\"xyz\"").is_err());
    }
}
