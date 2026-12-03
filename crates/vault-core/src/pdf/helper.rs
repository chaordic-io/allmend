// SPDX-License-Identifier: AGPL-3.0-or-later
//! The helper process's side (R-3.2.48): `allmend __extract-pdf` runs [`serve`] on the bytes it
//! read from standard input, with [`watch_memory`] ending it over the memory limit while a page
//! is read, and [`over_memory`] checked after each page, so a page that went over is the one
//! skipped. It writes no file and opens no connection: only the parent writes the cache.

use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Duration;

use super::SkipReason;
use super::extract::{OpenError, PageRead, Pdf, open};
use super::protocol::{EXIT_MEMORY, Line};

/// How often the watchdog reads the helper's memory.
const WATCH_EVERY: Duration = Duration::from_millis(20);

fn send(out: &mut dyn Write, line: &Line) -> std::io::Result<()> {
    out.write_all(line.to_json().as_bytes())?;
    out.write_all(b"\n")?;
    out.flush()
}

/// How [`serve`] ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Served {
    /// Its last line was written (done, or the document's state).
    Ended,
    /// A page went over the memory limit: it was sent as skipped for `memory`, and the helper
    /// exits with [`EXIT_MEMORY`] so the next one starts after it with fresh memory.
    OverMemory,
}

/// Reads the PDF in `input` from page `start` (1-based) to its end, one line per page to `out`
/// ([`super::protocol`]): opened, each page's text or its skip (a panic in the extractor is
/// caught per page), then done; or the document's state when it can't be opened. After each
/// page `over` says whether the memory limit was passed: that page is then skipped for
/// `memory` instead of sent, and the loop ends ([`Served::OverMemory`]).
///
/// # Errors
/// Only when `out` can't be written (the parent is gone).
pub fn serve(
    input: &[u8],
    start: u32,
    out: &mut dyn Write,
    over: &dyn Fn() -> bool,
) -> std::io::Result<Served> {
    serve_with(&open, input, start, out, over)
}

/// What [`serve`] reads pages from: an opened PDF, or a stand-in in tests.
pub(crate) trait PageSource {
    /// How many pages it has.
    fn pages(&self) -> u32;
    /// Page `n` (1-based): its text, and whether it was cut short.
    fn page(&self, n: u32) -> PageRead;
}

impl PageSource for Pdf {
    fn pages(&self) -> u32 {
        Pdf::pages(self)
    }

    fn page(&self, n: u32) -> PageRead {
        Pdf::page(self, n)
    }
}

/// [`serve`] with the document opened by `open`.
pub(crate) fn serve_with<P: PageSource>(
    open: &dyn Fn(&[u8]) -> Result<P, OpenError>,
    input: &[u8],
    start: u32,
    out: &mut dyn Write,
    over: &dyn Fn() -> bool,
) -> std::io::Result<Served> {
    let pdf = match catch_unwind(AssertUnwindSafe(|| open(input))) {
        Ok(Ok(pdf)) => pdf,
        Ok(Err(OpenError::Encrypted)) => {
            return send(out, &Line::Encrypted).map(|()| Served::Ended);
        }
        Ok(Err(OpenError::Unreadable)) | Err(_) => {
            return send(out, &Line::Unreadable).map(|()| Served::Ended);
        }
    };
    let pages = pdf.pages();
    send(out, &Line::Open { pages })?;
    for page in start.max(1)..=pages {
        let line = match catch_unwind(AssertUnwindSafe(|| pdf.page(page))) {
            Ok(_) if over() => {
                send(
                    out,
                    &Line::Skipped {
                        page,
                        reason: SkipReason::Memory,
                    },
                )?;
                return Ok(Served::OverMemory);
            }
            Ok(PageRead { text, cut }) => Line::Page { page, text, cut },
            Err(_) => Line::Skipped {
                page,
                reason: SkipReason::Crash,
            },
        };
        send(out, &line)?;
    }
    send(out, &Line::Done { pages }).map(|()| Served::Ended)
}

/// Whether the process's resident memory is over `limit` bytes now; `false` where the platform
/// reports no memory.
#[must_use]
pub fn over_memory(limit: u64) -> bool {
    memory_stats::memory_stats().is_some_and(|s| s.physical_mem as u64 > limit)
}

/// Starts a thread that ends the process with [`EXIT_MEMORY`] once its resident memory goes
/// over `limit` bytes, for a page still being read (the parent then skips the page after the
/// last one sent). Where the platform reports no memory the watchdog does nothing.
pub fn watch_memory(limit: u64) {
    std::thread::spawn(move || {
        loop {
            if over_memory(limit) {
                std::process::exit(EXIT_MEMORY);
            }
            std::thread::sleep(WATCH_EVERY);
        }
    });
}
