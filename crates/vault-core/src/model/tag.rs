// SPDX-License-Identifier: AGPL-3.0-or-later
//! Tags, including nested tags (R-3.1.21).

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::Span;

/// A tag name without the `#`: segments of letters, digits, `_` and `-`, joined by `/`, with at
/// least one letter (`work`, `work/client`, `2026-review`).
///
/// Serialised as the name string (`"work/client"`). Comparison is exact (case-sensitive);
/// whether queries fold case is for the query layer.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Tag(String);

/// Why a string is not a valid tag name.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "`{0}` is not a tag name: segments of letters, digits, `_` and `-` joined by `/`, with at least one letter"
)]
pub struct TagError(pub String);

pub(crate) fn is_tag_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '-'
}

impl Tag {
    /// Validates a tag name; a leading `#` is accepted and dropped.
    ///
    /// # Errors
    /// Returns [`TagError`] if the name breaks R-3.1.21.
    pub fn new(name: &str) -> Result<Self, TagError> {
        let body = name.strip_prefix('#').unwrap_or(name);
        let valid = !body.is_empty()
            && body
                .split('/')
                .all(|seg| !seg.is_empty() && seg.chars().all(is_tag_char))
            && body.chars().any(char::is_alphabetic);
        if valid {
            Ok(Self(body.to_owned()))
        } else {
            Err(TagError(name.to_owned()))
        }
    }

    /// The name, without `#`.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The `/`-separated segments (`work/client` is `["work", "client"]`).
    pub fn segments(&self) -> impl Iterator<Item = &str> {
        self.0.split('/')
    }

    /// Whether this tag is `ancestor` or nested under it (`work/client` is within `work`,
    /// `workshop` is not).
    #[must_use]
    pub fn is_within(&self, ancestor: &Tag) -> bool {
        super::fold::nested_within(&self.0, &ancestor.0)
    }
}

impl fmt::Display for Tag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for Tag {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Tag {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Tag::new(&s).map_err(serde::de::Error::custom)
    }
}

/// A `#tag` written in a note's body, with where it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagOccurrence {
    /// The tag.
    pub tag: Tag,
    /// The bytes of `#name` in the note.
    pub span: Span,
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn r_3_1_21_tag_names() {
        // R-3.1.21
        assert_eq!(Tag::new("#work").unwrap().as_str(), "work");
        assert_eq!(Tag::new("work/client").unwrap().to_string(), "work/client");
        assert!(Tag::new("2026-review").is_ok());
        assert!(Tag::new("für_später").is_ok());
        for bad in ["", "#", "2026", "a//b", "/a", "a/", "a b", "a.b", "#-_"] {
            assert!(Tag::new(bad).is_err(), "{bad}");
        }
        assert_ne!(TagError("x".into()).to_string(), "");
    }

    #[test]
    fn r_3_1_22_nested_tags() {
        // R-3.1.22
        let t = Tag::new("work/client/acme").unwrap();
        assert_eq!(t.segments().collect::<Vec<_>>(), ["work", "client", "acme"]);
        assert!(t.is_within(&Tag::new("work").unwrap()));
        assert!(t.is_within(&Tag::new("work/client").unwrap()));
        assert!(t.is_within(&t));
        assert!(
            !Tag::new("workshop")
                .unwrap()
                .is_within(&Tag::new("work").unwrap())
        );
        assert!(!Tag::new("work").unwrap().is_within(&t));
    }

    #[test]
    fn serde_is_the_name() {
        let t = Tag::new("a/b").unwrap();
        assert_eq!(serde_json::to_string(&t).unwrap(), "\"a/b\"");
        assert_eq!(serde_json::from_str::<Tag>("\"a/b\"").unwrap(), t);
        assert!(serde_json::from_str::<Tag>("\"1\"").is_err());
    }
}
