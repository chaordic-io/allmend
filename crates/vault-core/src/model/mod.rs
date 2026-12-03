// SPDX-License-Identifier: AGPL-3.0-or-later
//! Domain types: notes, tasks, tokens, links, tags, dates (`docs/spec/01-vault-format.md`,
//! binding rules in `docs/SPEC.md` section 3.1).
//!
//! These types cross the Tauri, WASM and MCP boundaries, so their JSON shapes are part of the
//! contract and stay stable:
//!
//! - enums are lowercase strings (`"open"`, `"done"`, `"cancelled"`; link kinds `"note"`,
//!   `"heading"`, `"task"`, `"embed"`, `"external"`; syntaxes `"wiki"`, `"markdown"`);
//! - [`Span`] is `{"start": <byte>, "end": <byte>}`: UTF-8 byte offsets into the note's text,
//!   end exclusive (a JavaScript client converts to UTF-16 positions itself);
//! - ids, paths, tags and date values are plain strings in the vault's own syntax
//!   (`"t-8f2k"`, `"projects/Plan.md"`, `"work/client"`, `"2026-11-28T15:00+01:00"`);
//! - line numbers are 1-based;
//! - optional fields are `null` when absent, lists are `[]` when empty; struct fields are
//!   `snake_case`.

mod date;
pub(crate) mod fold;
mod link;
mod note;
pub(crate) mod tag;
mod task;
mod token;

pub use date::{DateParseError, DateValue};
pub use link::{Link, LinkKind, LinkSyntax};
pub use note::{Frontmatter, FrontmatterKey, Note};
pub use tag::{Tag, TagError, TagOccurrence};
pub use task::{DescriptionLine, Location, Task, TaskStatus, defined_status, status_spelling};
pub use token::{Estimate, KnownKey, Priority, Token, TokenValueError};

/// The agent a handle names (`agent:claude` → `claude`, the prefix in any letter case, R-3.10.33),
/// if any. Quick capture and the session both read handles through it.
pub(crate) fn agent_of(handle: &str) -> Option<&str> {
    let prefix = handle.get(..6)?;
    let name = handle.get(6..)?;
    (prefix.eq_ignore_ascii_case("agent:") && !name.is_empty()).then_some(name)
}

use serde::{Deserialize, Serialize};

/// A byte range in a note's text: `start..end`, UTF-8 byte offsets, end exclusive.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub struct Span {
    /// The first byte.
    pub start: usize,
    /// One past the last byte.
    pub end: usize,
}

impl Span {
    /// A span from `start` to `end`.
    #[must_use]
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    /// The length in bytes.
    #[must_use]
    pub const fn len(self) -> usize {
        self.end.saturating_sub(self.start)
    }

    /// Whether the span covers no bytes.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.end <= self.start
    }

    /// Whether `other` lies entirely inside this span.
    #[must_use]
    pub const fn contains(self, other: Span) -> bool {
        self.start <= other.start && other.end <= self.end
    }

    /// The span moved right by `offset` bytes.
    #[must_use]
    pub const fn shift(self, offset: usize) -> Self {
        Self {
            start: self.start + offset,
            end: self.end + offset,
        }
    }

    /// As a standard range, for slicing.
    #[must_use]
    pub const fn range(self) -> std::ops::Range<usize> {
        self.start..self.end
    }
}

impl From<std::ops::Range<usize>> for Span {
    fn from(r: std::ops::Range<usize>) -> Self {
        Self::new(r.start, r.end)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::Span;

    #[test]
    fn span_helpers() {
        let s = Span::new(2, 5);
        assert_eq!(s.len(), 3);
        assert!(!s.is_empty());
        assert!(Span::new(4, 4).is_empty());
        assert!(s.contains(Span::new(3, 5)));
        assert!(!s.contains(Span::new(1, 3)));
        assert_eq!(s.shift(10), Span::new(12, 15));
        assert_eq!(s.range(), 2..5);
        assert_eq!(Span::from(1..2), Span::new(1, 2));
        assert_eq!(serde_json::to_string(&s).unwrap(), r#"{"start":2,"end":5}"#);
    }
}
