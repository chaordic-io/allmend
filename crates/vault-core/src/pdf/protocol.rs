// SPDX-License-Identifier: AGPL-3.0-or-later
//! The helper's line protocol (R-3.2.48): `allmend __extract-pdf` reads a PDF's bytes from
//! standard input and writes one JSON object per line to standard output:
//!
//! - `{"open":true,"pages":1000}` once the document is open;
//! - `{"page":12,"text":"…"}` for each page read, in page order, with `"cut":true` when its
//!   text was cut short at the page's cap (the page is then listed as skipped, `too-much-text`);
//! - `{"page":12,"skipped":"crash"}` for a page the extractor panicked on;
//! - `{"done":true,"pages":1000}` at the end;
//! - `{"state":"encrypted"}` or `{"state":"unreadable"}` for a document that can't be opened.
//!
//! The parent reads every line with [`parse`]: anything else (a torn line, noise) is no line.

use serde_json::{Value, json};

use super::SkipReason;
use super::extract::MAX_PAGE_TEXT_BYTES;

/// The longest line the parent reads; a longer one ends the helper as a crash on its page. A
/// page's text is at most [`MAX_PAGE_TEXT_BYTES`] and has no control character but the line
/// break, so JSON escaping at most doubles it; the rest is room for the line's keys.
pub const MAX_LINE_BYTES: usize = 2 * MAX_PAGE_TEXT_BYTES + 1024;

/// The exit code of a helper its memory watchdog ended.
pub const EXIT_MEMORY: i32 = 86;

/// One line of the helper's output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Line {
    /// The document is open and has this many pages.
    Open {
        /// Its pages.
        pages: u32,
    },
    /// A page's text.
    Page {
        /// The page, 1-based.
        page: u32,
        /// Its text.
        text: String,
        /// Whether text past the page's cap was left out.
        cut: bool,
    },
    /// A page that was skipped.
    Skipped {
        /// The page, 1-based.
        page: u32,
        /// Why.
        reason: SkipReason,
    },
    /// Every page from the start was read or skipped.
    Done {
        /// The document's pages.
        pages: u32,
    },
    /// The document is encrypted.
    Encrypted,
    /// The document can't be opened.
    Unreadable,
}

impl Line {
    /// The line as the helper writes it, without the line break.
    #[must_use]
    pub fn to_json(&self) -> String {
        let v = match self {
            Self::Open { pages } => json!({ "open": true, "pages": pages }),
            Self::Page {
                page,
                text,
                cut: false,
            } => json!({ "page": page, "text": text }),
            Self::Page {
                page,
                text,
                cut: true,
            } => json!({ "page": page, "text": text, "cut": true }),
            Self::Skipped { page, reason } => json!({ "page": page, "skipped": reason.name() }),
            Self::Done { pages } => json!({ "done": true, "pages": pages }),
            Self::Encrypted => json!({ "state": "encrypted" }),
            Self::Unreadable => json!({ "state": "unreadable" }),
        };
        v.to_string()
    }
}

fn page_number(v: &Value, key: &str) -> Option<u32> {
    v.get(key)
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
}

/// The line `bytes` holds (without its line break), or `None` for anything that is not one.
#[must_use]
pub fn parse(bytes: &[u8]) -> Option<Line> {
    if bytes.len() > MAX_LINE_BYTES {
        return None;
    }
    let v: Value = serde_json::from_slice(bytes).ok()?;
    if !v.is_object() {
        return None;
    }
    if v.get("open").and_then(Value::as_bool) == Some(true) {
        return Some(Line::Open {
            pages: page_number(&v, "pages")?,
        });
    }
    if v.get("done").and_then(Value::as_bool) == Some(true) {
        return Some(Line::Done {
            pages: page_number(&v, "pages")?,
        });
    }
    match v.get("state").and_then(Value::as_str) {
        Some("encrypted") => return Some(Line::Encrypted),
        Some("unreadable") => return Some(Line::Unreadable),
        Some(_) => return None,
        None => {}
    }
    let page = page_number(&v, "page").filter(|p| *p > 0)?;
    if let Some(text) = v.get("text").and_then(Value::as_str) {
        return Some(Line::Page {
            page,
            text: text.to_owned(),
            cut: v.get("cut").and_then(Value::as_bool) == Some(true),
        });
    }
    let reason = v
        .get("skipped")
        .and_then(Value::as_str)
        .and_then(SkipReason::from_name)?;
    Some(Line::Skipped { page, reason })
}
