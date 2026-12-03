// SPDX-License-Identifier: AGPL-3.0-or-later
//! The line table of a note (R-3.1.4).

use serde::Serialize;

/// The UTF-8 byte order mark some editors write at the start of a file.
pub(crate) const BOM: &str = "\u{FEFF}";

/// One line of a note: `start..content_end` is its text, `content_end..end` its terminator
/// (`\n`, `\r\n` or `\r`; empty on a last line without one).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Line {
    /// First byte of the line.
    pub start: usize,
    /// One past the last byte of the text, before the terminator.
    pub content_end: usize,
    /// One past the terminator: the next line's start.
    pub end: usize,
}

/// Every line of a text, in order. A text ending in a terminator has no empty last line. A
/// leading UTF-8 byte order mark is not part of the first line (R-3.1.4): the first line starts
/// after it, so its heading or task reads as on any other line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Lines(Vec<Line>);

impl Lines {
    pub(crate) fn new(text: &str) -> Self {
        let b = text.as_bytes();
        let mut lines = Vec::new();
        let mut start = if text.starts_with(BOM) { BOM.len() } else { 0 };
        let mut i = start;
        while i < b.len() {
            match b[i] {
                b'\n' => {
                    lines.push(Line {
                        start,
                        content_end: i,
                        end: i + 1,
                    });
                    i += 1;
                    start = i;
                }
                b'\r' => {
                    let end = if b.get(i + 1) == Some(&b'\n') {
                        i + 2
                    } else {
                        i + 1
                    };
                    lines.push(Line {
                        start,
                        content_end: i,
                        end,
                    });
                    i = end;
                    start = i;
                }
                _ => i += 1,
            }
        }
        if start < b.len() {
            lines.push(Line {
                start,
                content_end: b.len(),
                end: b.len(),
            });
        }
        Self(lines)
    }

    /// The line with 0-based index `n`.
    pub(crate) fn get(&self, n: usize) -> Option<Line> {
        self.0.get(n).copied()
    }

    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }

    pub(crate) fn as_slice(&self) -> &[Line] {
        &self.0
    }

    /// The 0-based index of the line containing byte `offset` (the last line for the end).
    pub(crate) fn index_of(&self, offset: usize) -> usize {
        self.0
            .partition_point(|l| l.end <= offset)
            .min(self.0.len().saturating_sub(1))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn r_3_1_4_accepts_lf_crlf_and_cr() {
        // R-3.1.4
        let l = Lines::new("a\r\nb\nc\rd");
        let got: Vec<_> = l
            .as_slice()
            .iter()
            .map(|l| (l.start, l.content_end, l.end))
            .collect();
        assert_eq!(got, [(0, 1, 3), (3, 4, 5), (5, 6, 7), (7, 8, 8)]);
        assert_eq!(Lines::new("a\n").len(), 1);
        assert_eq!(Lines::new("").len(), 0);
        assert_eq!(Lines::new("\n\n").len(), 2);
        assert_eq!(l.index_of(0), 0);
        assert_eq!(l.index_of(2), 0);
        assert_eq!(l.index_of(3), 1);
        assert_eq!(l.index_of(8), 3);
        assert_eq!(l.index_of(100), 3);
        assert_eq!(Lines::new("").index_of(0), 0);
        assert!(l.get(4).is_none());
    }

    #[test]
    fn r_3_1_4_a_byte_order_mark_is_not_part_of_the_first_line() {
        // R-3.1.4: the first line starts after a leading BOM; a BOM elsewhere is text.
        let l = Lines::new("\u{FEFF}a\nb");
        assert_eq!(
            l.get(0),
            Some(Line {
                start: 3,
                content_end: 4,
                end: 5
            })
        );
        assert_eq!(
            l.get(1),
            Some(Line {
                start: 5,
                content_end: 6,
                end: 6
            })
        );
        assert_eq!(l.index_of(0), 0);
        assert_eq!(Lines::new("\u{FEFF}").len(), 0);
        assert_eq!(
            Lines::new("\u{FEFF}\n").get(0),
            Some(Line {
                start: 3,
                content_end: 3,
                end: 4
            })
        );
        assert_eq!(
            Lines::new("a\u{FEFF}").get(0),
            Some(Line {
                start: 0,
                content_end: 4,
                end: 4
            })
        );
    }
}
