// SPDX-License-Identifier: AGPL-3.0-or-later
//! PDF text (R-3.2.48): the golden corpus, hostile PDFs, the helper's protocol and page loop,
//! the cache, the order, and the parent's limits against real helper processes.
//!
//! The runner tests start this test binary again as a scripted helper (`helper_process`): a
//! real process the runner kills and restarts, whose behaviour per page the test chooses.

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests fail loudly by design

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use proptest::prelude::*;
use test_support::pdf as fixtures;

use super::cache::{CacheEntry, CacheStore, DirStore, MemoryStore, PageText, SkippedPage};
use super::extract::{OpenError, PageRead, open, tidy};
use super::helper::{PageSource, Served, serve, serve_with};
use super::protocol::{EXIT_MEMORY, Line, parse};
use super::runner::{Helper, RunEnd, read};
use super::{Limits, PdfState, SkipReason, scan};
use crate::paths::VaultPath;

/// Every page's text, or the state the document can't be read in.
fn texts(bytes: &[u8]) -> Result<Vec<String>, OpenError> {
    let pdf = open(bytes)?;
    Ok((1..=pdf.pages()).map(|n| pdf.page_text(n)).collect())
}

/// The helper's lines for `bytes` from page `start`.
fn served(bytes: &[u8], start: u32) -> Vec<Line> {
    let mut out = Vec::new();
    serve(bytes, start, &mut out, &|| false).unwrap();
    lines_of(&out)
}

/// Three pages; the extractor panics on page 2.
struct PanicsOnPage2;

impl PageSource for PanicsOnPage2 {
    fn pages(&self) -> u32 {
        3
    }

    fn page(&self, n: u32) -> PageRead {
        assert!(n != 2, "the extractor breaks on page 2");
        PageRead {
            text: format!("p{n}"),
            cut: false,
        }
    }
}

/// Two pages; page 2's text was cut short at the page's cap.
struct CutOnPage2;

impl PageSource for CutOnPage2 {
    fn pages(&self) -> u32 {
        2
    }

    fn page(&self, n: u32) -> PageRead {
        PageRead {
            text: format!("p{n}"),
            cut: n == 2,
        }
    }
}

#[test]
fn r_3_2_48_a_page_cut_short_is_sent_cut_and_listed_as_skipped_for_too_much_text() {
    // Review question delta1#3 (assumed 2026-12-02, not confirmed): a capped page is reported.
    let mut out = Vec::new();
    serve_with(&|_| Ok(CutOnPage2), b"", 1, &mut out, &|| false).unwrap();
    let lines = lines_of(&out);
    assert_eq!(
        lines[2],
        Line::Page {
            page: 2,
            text: "p2".into(),
            cut: true,
        }
    );
    let mut e = CacheEntry::new();
    for line in lines {
        e.apply(line);
    }
    assert_eq!(e.state, PdfState::Done);
    let read: Vec<&str> = e.read.iter().map(|p| p.text.as_str()).collect();
    assert_eq!(
        read,
        ["p1", "p2"],
        "the text kept of the cut page is searched"
    );
    assert_eq!(
        e.skipped,
        [SkippedPage {
            page: 2,
            reason: SkipReason::TooMuchText
        }]
    );
}

#[test]
fn r_3_2_48_a_page_the_extractor_panics_on_is_skipped_as_crash_and_the_rest_are_read() {
    let mut out = Vec::new();
    let served = serve_with(&|_| Ok(PanicsOnPage2), b"", 1, &mut out, &|| false).unwrap();
    assert_eq!(served, Served::Ended);
    assert_eq!(
        lines_of(&out),
        [
            Line::Open { pages: 3 },
            Line::Page {
                page: 1,
                text: "p1".into(),
                cut: false,
            },
            Line::Skipped {
                page: 2,
                reason: SkipReason::Crash
            },
            Line::Page {
                page: 3,
                text: "p3".into(),
                cut: false,
            },
            Line::Done { pages: 3 },
        ]
    );
}

#[test]
fn r_3_2_48_a_panic_while_opening_makes_the_document_unreadable() {
    let mut out = Vec::new();
    let open = |_: &[u8]| -> Result<PanicsOnPage2, OpenError> { panic!("the parser breaks") };
    let served = serve_with(&open, b"", 1, &mut out, &|| false).unwrap();
    assert_eq!(served, Served::Ended);
    assert_eq!(lines_of(&out), [Line::Unreadable]);
}

fn lines_of(out: &[u8]) -> Vec<Line> {
    out.split(|b| *b == b'\n')
        .filter(|l| !l.is_empty())
        .map(|l| parse(l).expect("every line the helper writes parses"))
        .collect()
}

fn entry_of(lines: &[Line]) -> CacheEntry {
    let mut e = CacheEntry::new();
    for l in lines {
        e.apply(l.clone());
    }
    e
}

#[test]
fn r_3_2_48_the_golden_corpus_reads_as_expected() {
    let expected: serde_json::Value =
        serde_json::from_slice(&fixtures::corpus("expected.json")).unwrap();
    let files = expected["files"].as_object().unwrap();
    assert!(files.len() >= 16, "the corpus is all there");
    for (name, want) in files {
        let bytes = fixtures::corpus(name);
        let entry = entry_of(&served(&bytes, 1));
        let state = serde_json::to_value(entry.state).unwrap();
        assert_eq!(state, want["state"], "{name}: state");
        let pages: Vec<&str> = want["pages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p.as_str().unwrap())
            .collect();
        let got: Vec<&str> = entry.read.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(got, pages, "{name}: text");
        let numbers: Vec<u32> = entry.read.iter().map(|p| p.page).collect();
        let want_numbers: Vec<u32> = (1..=u32::try_from(pages.len()).unwrap()).collect();
        assert_eq!(numbers, want_numbers, "{name}: page numbers");
        assert!(entry.skipped.is_empty(), "{name}: nothing skipped");
    }
}

#[test]
fn r_3_2_48_encrypted_files_are_not_read_with_or_without_a_password() {
    for name in ["encrypted-user.pdf", "encrypted-owner.pdf"] {
        assert_eq!(
            texts(&fixtures::corpus(name)).err(),
            Some(OpenError::Encrypted),
            "{name}"
        );
    }
    assert_eq!(
        served(&fixtures::corpus("encrypted-user.pdf"), 1),
        [Line::Encrypted]
    );
}

#[test]
fn r_3_2_48_what_is_not_a_pdf_is_unreadable() {
    for bytes in [
        &b""[..],
        b"hello",
        b"%PDF-1.7\n",
        b"%PDF-1.7\n1 0 obj << >> endobj\n",
    ] {
        assert_eq!(served(bytes, 1), [Line::Unreadable], "{bytes:?}");
    }
}

#[test]
fn r_3_2_48_a_thousand_pages_open_and_read_page_by_page() {
    let bytes = fixtures::long_pdf(1000);
    let t = Instant::now();
    let pdf = open(&bytes).unwrap();
    let opened = t.elapsed();
    assert_eq!(pdf.pages(), 1000);
    assert_eq!(
        pdf.page_text(417),
        "Page 417 of the long manual: marker0417"
    );
    assert_eq!(
        pdf.page_text(1000),
        "Page 1000 of the long manual: marker1000"
    );
    assert_eq!(pdf.page_text(1001), "", "no such page");
    assert_eq!(pdf.page_text(0), "", "pages are 1-based");
    // Measured, not a claim: the spike's 3.4 ms (release) is the reference.
    eprintln!("opened 1,000 pages in {opened:?}");
}

#[test]
fn r_3_2_48_hostile_pages_end_with_their_page_and_the_rest_is_read() {
    // A form that draws itself: followed once, then left.
    assert_eq!(
        texts(&fixtures::corpus("recursive-xobject.pdf")).unwrap(),
        ["before the loop\ninside", "after the loop page"]
    );
    // Arrays nested 200,000 deep: the page's content can't be parsed; the next page reads.
    assert_eq!(
        texts(&fixtures::deep_pdf(200_000)).unwrap(),
        ["", "after the deep page"]
    );
    // A page inflating past the stream limit: no text, the next page reads.
    let bomb = fixtures::bomb_pdf(super::extract::MAX_STREAM_BYTES + 1);
    assert_eq!(texts(&bomb).unwrap(), ["", "after the bomb page"]);
    // Within the limit the same page shows its text: the empty page above is the limit's doing.
    let small = fixtures::bomb_pdf(1000);
    assert_eq!(
        texts(&small).unwrap(),
        ["inside the bomb", "after the bomb page"]
    );
}

#[test]
fn r_3_2_48_a_form_drawn_again_and_again_gives_at_most_the_page_text_limit() {
    use super::extract::MAX_PAGE_TEXT_BYTES;
    // About 100 KB of text drawn 50 times: 5 MB from a few hundred bytes of stream.
    let flood = fixtures::form_flood_pdf(1000, 50);
    assert!(flood.len() < 64 << 10, "small on disk: {}", flood.len());
    let pages = texts(&flood).unwrap();
    assert!(pages[0].len() <= MAX_PAGE_TEXT_BYTES, "{}", pages[0].len());
    assert!(
        pages[0].len() > MAX_PAGE_TEXT_BYTES / 2,
        "read up to the limit"
    );
    assert!(pages[0].starts_with("flood"));
    assert_eq!(pages[1], "after the flood page");
    // Cut short, and said so (review question delta1#3, assumed 2026-12-02, not confirmed).
    let pdf = open(&flood).unwrap();
    assert!(pdf.page(1).cut, "the flooded page is cut short");
    assert!(!pdf.page(2).cut);
    // A few draws stay under the limit and are read whole.
    let few = texts(&fixtures::form_flood_pdf(2, 3)).unwrap();
    assert_eq!(few[0].matches("floodflood").count(), 6 * 10);
    assert!(!open(&fixtures::form_flood_pdf(2, 3)).unwrap().page(1).cut);
    // The page's line fits the parent's reader.
    let line = Line::Page {
        page: 1,
        text: pages[0].clone(),
        cut: false,
    };
    assert!(line.to_json().len() <= super::protocol::MAX_LINE_BYTES);
}

#[test]
fn r_3_2_48_a_page_s_line_with_the_most_text_fits_the_parent_s_reader() {
    use super::extract::MAX_PAGE_TEXT_BYTES;
    // The worst case: every byte one that JSON escapes (a quote, a backslash, a line break).
    let line = Line::Page {
        page: u32::MAX,
        text: "\"\\\n".repeat(MAX_PAGE_TEXT_BYTES / 3),
        cut: false,
    };
    let json = line.to_json();
    assert!(json.len() <= super::protocol::MAX_LINE_BYTES);
    assert_eq!(parse(json.as_bytes()), Some(line));
}

#[test]
fn r_3_2_48_the_text_kept_of_one_file_is_bounded() {
    use super::cache::MAX_FILE_TEXT_BYTES;
    let page = "x".repeat(1 << 20);
    let pages = u32::try_from(MAX_FILE_TEXT_BYTES / page.len()).unwrap() + 3;
    let mut e = CacheEntry::new();
    e.apply(Line::Open { pages });
    for n in 1..=pages {
        e.apply(Line::Page {
            page: n,
            text: page.clone(),
            cut: false,
        });
    }
    assert_eq!(e.state, PdfState::Done);
    assert_eq!(
        e.read.len(),
        usize::try_from(pages).unwrap(),
        "every page read"
    );
    let kept: usize = e.read.iter().map(|p| p.text.len()).sum();
    assert_eq!(kept, MAX_FILE_TEXT_BYTES);
    assert!(
        e.read.last().unwrap().text.is_empty(),
        "past the bound: no text"
    );
    // Each page left out is listed as skipped for its text (delta1#3, assumed 2026-12-02).
    let dropped: Vec<u32> = e
        .read
        .iter()
        .filter(|p| p.text.is_empty())
        .map(|p| p.page)
        .collect();
    let skipped: Vec<u32> = e.skipped.iter().map(|s| s.page).collect();
    assert_eq!(skipped, dropped);
    assert!(
        e.skipped
            .iter()
            .all(|s| s.reason == SkipReason::TooMuchText)
    );
}

#[test]
fn r_3_2_48_a_page_just_under_the_page_cap_is_whole_and_one_just_over_is_cut() {
    use super::extract::MAX_PAGE_TEXT_BYTES;
    // 1,000 lines of 100 letters a draw: 10 draws stay under 1 MiB, 11 go over.
    let under = open(&fixtures::form_flood_pdf(1000, 10)).unwrap().page(1);
    assert!(
        under.text.len() < MAX_PAGE_TEXT_BYTES,
        "{}",
        under.text.len()
    );
    assert!(!under.cut);
    let over = open(&fixtures::form_flood_pdf(1000, 11)).unwrap().page(1);
    assert!(over.cut);
    assert!(over.text.len() <= MAX_PAGE_TEXT_BYTES);
}

#[test]
fn r_3_2_48_the_bound_holds_for_an_entry_resumed_from_the_cache() {
    use super::cache::MAX_FILE_TEXT_BYTES;
    let half = "x".repeat(MAX_FILE_TEXT_BYTES / 2);
    let mut e = CacheEntry::new();
    e.apply(Line::Open { pages: 3 });
    e.apply(Line::Page {
        page: 1,
        text: half.clone(),
        cut: false,
    });
    // Stored and read back: the kept text is counted again from the pages read.
    let mut e = CacheEntry::from_json(e.to_json().unwrap().as_bytes()).unwrap();
    e.apply(Line::Page {
        page: 2,
        text: half.clone(),
        cut: false,
    });
    e.apply(Line::Page {
        page: 3,
        text: "y".into(),
        cut: false,
    });
    let texts: Vec<usize> = e.read.iter().map(|p| p.text.len()).collect();
    assert_eq!(texts, [half.len(), half.len(), 0]);
    assert_eq!(
        e.skipped,
        [SkippedPage {
            page: 3,
            reason: SkipReason::TooMuchText
        }]
    );
}

#[test]
fn r_3_2_48_each_page_costs_the_same_however_many_came_before() {
    // 300,000 pages: counting every kept page for each new one would take minutes.
    let pages = 300_000;
    let mut e = CacheEntry::new();
    e.apply(Line::Open { pages });
    let start = Instant::now();
    for n in 1..=pages {
        e.apply(Line::Page {
            page: n,
            text: "p".into(),
            cut: false,
        });
    }
    assert_eq!(e.state, PdfState::Done);
    assert!(
        start.elapsed() < Duration::from_secs(10),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn r_3_2_48_the_extractor_names_the_lopdf_it_was_built_with() {
    // A new lopdf may read other text: its version is in the extractor's name, so a bump reads
    // every PDF again (R-3.2.48). The workspace pins it exactly; this keeps the name honest.
    let lock =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.lock")).unwrap();
    let at = lock.find("name = \"lopdf\"\nversion = \"").unwrap();
    let version = lock[at..].split('"').nth(3).unwrap();
    assert!(
        super::EXTRACTOR.starts_with(&format!("lopdf {version} ")),
        "{} vs lopdf {version}",
        super::EXTRACTOR
    );
}

#[test]
fn r_3_2_48_a_page_that_went_over_memory_is_skipped_and_the_loop_ends() {
    let bytes = fixtures::long_pdf(4);
    let calls = std::cell::Cell::new(0);
    let over = || {
        calls.set(calls.get() + 1);
        calls.get() == 2
    };
    let mut out = Vec::new();
    assert_eq!(
        serve(&bytes, 1, &mut out, &over).unwrap(),
        Served::OverMemory
    );
    let lines = lines_of(&out);
    assert_eq!(
        lines[2..],
        [Line::Skipped {
            page: 2,
            reason: SkipReason::Memory
        }]
    );
    assert!(matches!(lines[1], Line::Page { page: 1, .. }));
}

#[test]
fn r_3_2_48_a_skip_past_the_end_of_the_document_records_nothing() {
    let mut e = CacheEntry::new();
    e.apply(Line::Open { pages: 3 });
    for page in 1..=3 {
        e.apply(Line::Page {
            page,
            text: String::new(),
            cut: false,
        });
    }
    e.skip(4, SkipReason::Memory);
    assert_eq!(e.skipped, []);
    e.ended(SkipReason::Memory, true);
    assert_eq!(e.skipped, []);
    assert_eq!(e.state, PdfState::Done);
}

#[test]
fn r_3_2_48_an_end_before_opening_is_too_large_or_unreadable() {
    for (reason, state) in [
        (SkipReason::Time, PdfState::TooLarge),
        (SkipReason::Memory, PdfState::TooLarge),
        (SkipReason::Crash, PdfState::Unreadable),
    ] {
        let mut e = CacheEntry::new();
        e.ended(reason, false);
        assert_eq!(e.state, state, "{reason:?}");
        assert!(e.read.is_empty() && e.skipped.is_empty());
    }
}

#[test]
fn tidy_makes_ligatures_letters_and_collapses_space() {
    assert_eq!(
        tidy("ﬁnd  the\u{7}ﬂower \n\n  next\tline "),
        "find the flower\nnext line"
    );
}

proptest! {
    #[test]
    fn r_3_2_48_a_protocol_line_round_trips(page in 1u32..100_000, text in ".{0,40}", reason in 0usize..3, pages in 0u32..100_000) {
        let reason = [SkipReason::Time, SkipReason::Memory, SkipReason::Crash][reason];
        for line in [
            Line::Open { pages },
            Line::Page { page, text: text.clone(), cut: false },
            Line::Skipped { page, reason },
            Line::Done { pages },
            Line::Encrypted,
            Line::Unreadable,
        ] {
            prop_assert_eq!(parse(line.to_json().as_bytes()), Some(line));
        }
    }

    /// The parent's reader of the helper's output (the fuzz target `protocol_line` runs this
    /// over unbounded inputs): any bytes, and no panic.
    #[test]
    fn r_3_2_48_any_bytes_parse_without_a_panic(bytes in proptest::collection::vec(any::<u8>(), 0..200)) {
        let _ = parse(&bytes);
    }

    /// The helper's page loop (the fuzz target `page_loop` runs this over unbounded inputs):
    /// any bytes end with a document state, or with pages, skips and done.
    #[test]
    fn r_3_2_48_any_bytes_end_in_pages_skips_or_a_state(
        cut in 0usize..2000,
        noise in proptest::collection::vec(any::<u8>(), 0..64),
        at in 0usize..2000,
    ) {
        let mut bytes = fixtures::corpus("simple.pdf");
        bytes.truncate(cut.min(bytes.len()));
        let at = at.min(bytes.len());
        bytes.splice(at..at, noise);
        let lines = served(&bytes, 1);
        prop_assert!(!lines.is_empty());
        match lines.last() {
            Some(Line::Done { .. } | Line::Encrypted | Line::Unreadable) => {}
            other => prop_assert!(false, "ended with {:?}", other),
        }
        let entry = entry_of(&lines);
        prop_assert!(entry.state.is_final());
    }

    #[test]
    fn r_3_2_48_the_cache_round_trips(
        pages in 0u32..50,
        read in proptest::collection::vec(".{0,20}", 0..10),
        skipped in proptest::collection::vec(0usize..3, 0..5),
        state in 0usize..5,
    ) {
        let states = [PdfState::Partial, PdfState::Done, PdfState::Encrypted, PdfState::Unreadable, PdfState::TooLarge];
        let mut e = CacheEntry::new();
        e.pages = pages;
        e.state = states[state];
        e.read = read.into_iter().enumerate().map(|(i, text)| PageText { page: u32::try_from(i).unwrap() + 1, text }).collect();
        e.skipped = skipped.into_iter().enumerate().map(|(i, r)| SkippedPage {
            page: u32::try_from(i).unwrap() + 100,
            reason: [SkipReason::Time, SkipReason::Memory, SkipReason::Crash][r],
        }).collect();
        e.next = pages + 1;
        let json = e.to_json().unwrap();
        prop_assert_eq!(CacheEntry::from_json(json.as_bytes()), Some(e.clone()));
        // And through a store on disk: written, read back equal.
        let dir = tempfile::tempdir().unwrap();
        let store = DirStore::new(dir.path().join("v1"));
        let key = "a".repeat(64);
        store.put(&key, &e).unwrap();
        prop_assert_eq!(store.get(&key), Some(e));
        prop_assert_eq!(store.keys(), vec![key]);
    }

    /// Resuming at `next` after any cut gives the same pages as one uninterrupted run.
    #[test]
    fn r_3_2_48_resuming_after_any_cut_reads_the_same_pages(cut in 0usize..12, file in 0usize..4) {
        let bytes = match file {
            0 => fixtures::corpus("simple.pdf"),
            1 => fixtures::corpus("recursive-xobject.pdf"),
            2 => fixtures::long_pdf(9),
            _ => fixtures::corpus("columns.pdf"),
        };
        let whole = entry_of(&served(&bytes, 1));
        let first = served(&bytes, 1);
        let mut cut_entry = entry_of(&first[..cut.min(first.len())]);
        if !cut_entry.state.is_final() {
            for l in served(&bytes, cut_entry.next) {
                cut_entry.apply(l);
            }
        }
        prop_assert_eq!(cut_entry, whole);
    }

    #[test]
    fn r_3_2_48_the_scan_order_is_by_size_then_path(files in proptest::collection::vec((0u64..5, "[a-c]{1,3}"), 0..20)) {
        let mut v: Vec<(u64, VaultPath)> = files
            .into_iter()
            .map(|(n, p)| (n, VaultPath::new(&format!("{p}.pdf")).unwrap()))
            .collect();
        let mut reversed = v.clone();
        reversed.reverse();
        scan::order(&mut v);
        scan::order(&mut reversed);
        prop_assert_eq!(&v, &reversed, "the order is the same whatever came first");
        for w in v.windows(2) {
            prop_assert!((w[0].0, &w[0].1) <= (w[1].0, &w[1].1));
        }
    }

    /// A skipped page never stops the pages after it.
    #[test]
    fn r_3_2_48_a_skipped_page_never_stops_the_pages_after_it(events in proptest::collection::vec(0usize..4, 1..30)) {
        let pages = u32::try_from(events.len()).unwrap();
        let mut e = CacheEntry::new();
        e.apply(Line::Open { pages });
        for (i, ev) in events.iter().enumerate() {
            let page = u32::try_from(i).unwrap() + 1;
            match ev {
                0 => e.skip(page, SkipReason::Time),
                1 => e.apply(Line::Skipped { page, reason: SkipReason::Crash }),
                _ => e.apply(Line::Page { page, text: format!("p{page}"), cut: false }),
            }
        }
        prop_assert_eq!(e.state, PdfState::Done);
        prop_assert_eq!(e.read.len() + e.skipped.len(), events.len());
        let mut all: Vec<u32> = e.read.iter().map(|p| p.page).chain(e.skipped.iter().map(|s| s.page)).collect();
        all.sort_unstable();
        prop_assert_eq!(all, (1..=pages).collect::<Vec<_>>());
    }
}

#[test]
fn a_memory_store_keeps_and_forgets() {
    let store = MemoryStore::default();
    let e = CacheEntry::new();
    store.put("k", &e).unwrap();
    assert_eq!(store.get("k"), Some(e));
    store.remove("k");
    assert_eq!(store.get("k"), None);
    assert_eq!(store.keys(), Vec::<String>::new());
}

#[test]
fn a_dir_store_names_only_content_hashes_and_drops_old_extractors() {
    let dir = tempfile::tempdir().unwrap();
    let store = DirStore::new(dir.path().join("v1"));
    assert!(store.put("../escape", &CacheEntry::new()).is_err());
    let key = "b".repeat(64);
    let mut old = CacheEntry::new();
    old.extractor = "pdf-extract 0.12.1".into();
    store.put(&key, &old).unwrap();
    assert_eq!(
        store.get(&key),
        None,
        "another extractor's text is read again"
    );
    std::fs::write(
        dir.path().join("v1").join(format!("{key}.json")),
        b"{damaged",
    )
    .unwrap();
    assert_eq!(store.get(&key), None, "a damaged entry is read again");
    store.remove(&key);
    assert_eq!(store.keys(), Vec::<String>::new());
    assert!(store.stamps().is_empty());
}

/// The scripted helper: run only as a child of the runner tests (its arguments carry
/// `script=…`); a normal test run passes through it at once.
#[test]
fn helper_process() {
    let args: Vec<String> = std::env::args().collect();
    let Some(script) = args.iter().find_map(|a| a.strip_prefix("script=")) else {
        return;
    };
    let arg = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .and_then(|v| v.parse::<u32>().ok())
    };
    let start = arg("--start").unwrap_or(1);
    let mut input = Vec::new();
    std::io::Read::read_to_end(&mut std::io::stdin(), &mut input).unwrap();
    let mut out = std::io::stdout();
    // The test harness has written "test … ... " without a line break: end that line first.
    std::io::Write::write_all(&mut out, b"\n").unwrap();
    if script == "real" {
        serve(&input, start, &mut out, &|| false).unwrap();
        std::process::exit(0);
    }
    let rule = |name: &str| {
        script.split(',').find_map(|r| {
            r.strip_prefix(name)
                .and_then(|v| v.strip_prefix(':'))
                .and_then(|v| v.parse::<u32>().ok())
        })
    };
    let say = |out: &mut std::io::Stdout, line: Line| {
        std::io::Write::write_all(out, format!("{}\n", line.to_json()).as_bytes()).unwrap();
        std::io::Write::flush(out).unwrap();
    };
    if rule("hangopen").is_some() {
        std::thread::sleep(Duration::from_secs(60));
    }
    // Ended before the document opened: by the memory watchdog, or by a crash.
    if rule("memoryopen").is_some() {
        std::process::exit(EXIT_MEMORY);
    }
    if rule("crashopen").is_some() {
        std::process::abort();
    }
    let pages = rule("pages").unwrap_or(5);
    // `hangfrom:N`: a PDF of at least N bytes hangs on its page 2 (the others are read).
    let hang_big = rule("hangfrom").is_some_and(|n| input.len() >= n as usize);
    say(&mut out, Line::Open { pages });
    for page in start..=pages {
        if rule("hang") == Some(page) || (hang_big && page == 2) {
            std::thread::sleep(Duration::from_secs(60));
        }
        if rule("crash") == Some(page) {
            std::process::abort();
        }
        if rule("memory") == Some(page) {
            std::process::exit(EXIT_MEMORY);
        }
        // As `serve` does for a page that went over the limit and finished: skipped, then exit.
        if rule("overmem") == Some(page) {
            say(
                &mut out,
                Line::Skipped {
                    page,
                    reason: SkipReason::Memory,
                },
            );
            std::process::exit(EXIT_MEMORY);
        }
        if let Some(ms) = rule("slow") {
            std::thread::sleep(Duration::from_millis(u64::from(ms)));
        }
        say(
            &mut out,
            Line::Page {
                page,
                text: format!("scripted page {page}"),
                cut: false,
            },
        );
    }
    say(&mut out, Line::Done { pages });
    std::process::exit(0);
}

/// This test binary as a helper following `script` (`real`: the true page loop).
pub(crate) fn scripted(script: &str) -> Helper {
    Helper {
        program: std::env::current_exe().unwrap(),
        args: [
            "--exact",
            "pdf::tests::helper_process",
            "--nocapture",
            "--test-threads=1",
            "--",
            &format!("script={script}"),
        ]
        .iter()
        .map(Into::into)
        .collect(),
    }
}

fn quick() -> Limits {
    Limits {
        file: Duration::from_secs(20),
        page: Duration::from_secs(2),
        open: Duration::from_secs(5),
        memory: 512 << 20,
    }
}

fn run(helper: &Helper, entry: &mut CacheEntry, limits: &Limits) -> RunEnd {
    let bytes: Arc<[u8]> = b"%PDF".to_vec().into();
    read(helper, &bytes, entry, limits, &|| false, "test")
}

fn pages_read(e: &CacheEntry) -> Vec<u32> {
    e.read.iter().map(|p| p.page).collect()
}

#[test]
fn r_3_2_48_a_helper_reads_every_page_and_ends_done() {
    let mut e = CacheEntry::new();
    assert!(matches!(
        run(&scripted("pages:4"), &mut e, &quick()),
        RunEnd::Finished
    ));
    assert_eq!(e.state, PdfState::Done);
    assert_eq!(pages_read(&e), [1, 2, 3, 4]);
    assert_eq!(e.read[2].text, "scripted page 3");
}

#[test]
fn r_3_2_48_a_crash_mid_file_skips_its_page_and_resumes_at_the_next() {
    let mut e = CacheEntry::new();
    assert!(matches!(
        run(&scripted("pages:5,crash:3"), &mut e, &quick()),
        RunEnd::Finished
    ));
    assert_eq!(e.state, PdfState::Done);
    assert_eq!(pages_read(&e), [1, 2, 4, 5]);
    assert_eq!(
        e.skipped,
        [SkippedPage {
            page: 3,
            reason: SkipReason::Crash
        }]
    );
}

#[test]
fn r_3_2_48_the_memory_watchdog_s_exit_skips_its_page_for_memory() {
    let mut e = CacheEntry::new();
    run(&scripted("pages:4,memory:2"), &mut e, &quick());
    assert_eq!(pages_read(&e), [1, 3, 4]);
    assert_eq!(
        e.skipped,
        [SkippedPage {
            page: 2,
            reason: SkipReason::Memory
        }]
    );
}

#[test]
fn r_3_2_48_a_page_the_helper_reports_over_memory_is_skipped_and_the_next_read() {
    let mut e = CacheEntry::new();
    assert!(matches!(
        run(&scripted("pages:4,overmem:2"), &mut e, &quick()),
        RunEnd::Finished
    ));
    assert_eq!(pages_read(&e), [1, 3, 4], "the page after it is read");
    assert_eq!(
        e.skipped,
        [SkippedPage {
            page: 2,
            reason: SkipReason::Memory
        }]
    );
}

#[test]
fn r_3_2_48_a_helper_that_ends_before_opening_is_too_large_on_memory_else_unreadable() {
    for (script, state) in [
        ("memoryopen:1", PdfState::TooLarge),
        ("crashopen:1", PdfState::Unreadable),
    ] {
        let mut e = CacheEntry::new();
        assert!(matches!(
            run(&scripted(script), &mut e, &quick()),
            RunEnd::Finished
        ));
        assert_eq!(e.state, state, "{script}");
        assert!(e.read.is_empty() && e.skipped.is_empty(), "{script}");
    }
}

#[test]
fn r_3_2_48_a_page_with_no_progress_is_skipped_for_time_and_the_next_read() {
    let mut limits = quick();
    limits.page = Duration::from_millis(800);
    let mut e = CacheEntry::new();
    let t = Instant::now();
    assert!(matches!(
        run(&scripted("pages:4,hang:2"), &mut e, &limits),
        RunEnd::Finished
    ));
    assert!(
        t.elapsed() < Duration::from_secs(15),
        "killed at the page limit, not at the hang's end"
    );
    assert_eq!(pages_read(&e), [1, 3, 4]);
    assert_eq!(
        e.skipped,
        [SkippedPage {
            page: 2,
            reason: SkipReason::Time
        }]
    );
}

#[test]
fn r_3_2_48_at_the_file_limit_the_helper_is_killed_and_the_pages_kept() {
    let mut limits = quick();
    limits.file = Duration::from_millis(1500);
    let mut e = CacheEntry::new();
    let t = Instant::now();
    assert!(matches!(
        run(&scripted("pages:50,slow:200"), &mut e, &limits),
        RunEnd::OutOfTime
    ));
    assert!(t.elapsed() < Duration::from_secs(10));
    assert_eq!(e.state, PdfState::Partial);
    assert!(e.skipped.is_empty(), "running out of time is not a skip");
    let read = pages_read(&e);
    assert!(
        !read.is_empty() && read.len() < 50,
        "some pages kept: {read:?}"
    );
    assert_eq!(e.next, read.last().unwrap() + 1);
    // The next pass resumes at `next`.
    limits.file = Duration::from_secs(60);
    assert!(matches!(
        run(&scripted("pages:50"), &mut e, &limits),
        RunEnd::Finished
    ));
    assert_eq!(pages_read(&e), (1..=50).collect::<Vec<_>>());
}

#[test]
fn r_3_2_48_a_document_that_does_not_open_in_time_is_too_large() {
    let mut limits = quick();
    limits.open = Duration::from_millis(800);
    let mut e = CacheEntry::new();
    assert!(matches!(
        run(&scripted("hangopen:1"), &mut e, &limits),
        RunEnd::Finished
    ));
    assert_eq!(e.state, PdfState::TooLarge);
}

#[test]
fn r_3_2_48_a_missing_helper_is_reported_to_the_caller() {
    let helper = Helper::allmend("/nonexistent/allmend-helper".into());
    let mut e = CacheEntry::new();
    assert!(matches!(
        run(&helper, &mut e, &quick()),
        RunEnd::NoHelper(_)
    ));
    assert_eq!(e, CacheEntry::new(), "nothing recorded");
}

#[test]
fn r_3_2_48_a_stop_ends_the_turn_and_kills_the_helper() {
    let stop = AtomicBool::new(true);
    let mut e = CacheEntry::new();
    let bytes: Arc<[u8]> = b"%PDF".to_vec().into();
    let t = Instant::now();
    let end = read(
        &scripted("pages:5,hang:1"),
        &bytes,
        &mut e,
        &quick(),
        &|| stop.load(Ordering::SeqCst),
        "test",
    );
    assert!(matches!(end, RunEnd::Stopped));
    assert!(
        t.elapsed() < Duration::from_secs(5),
        "killed, not waited for: {:?}",
        t.elapsed()
    );
}

#[test]
fn r_3_2_48_a_stop_mid_read_keeps_the_pages_read_so_far() {
    let stop = Arc::new(AtomicBool::new(false));
    let setter = {
        let stop = Arc::clone(&stop);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1500));
            stop.store(true, Ordering::SeqCst);
        })
    };
    let mut e = CacheEntry::new();
    let bytes: Arc<[u8]> = b"%PDF".to_vec().into();
    let t = Instant::now();
    let end = read(
        &scripted("pages:50,slow:100"),
        &bytes,
        &mut e,
        &quick(),
        &|| stop.load(Ordering::SeqCst),
        "test",
    );
    setter.join().unwrap();
    assert!(matches!(end, RunEnd::Stopped));
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
    let read = pages_read(&e);
    assert!(!read.is_empty() && read.len() < 50, "{read:?}");
    assert_eq!(read, (1..=*read.last().unwrap()).collect::<Vec<_>>());
    assert_eq!(e.next, read.last().unwrap() + 1);
    assert_eq!(e.state, PdfState::Partial);
    assert!(e.skipped.is_empty(), "a stop is no skip");
}

#[test]
fn r_3_2_48_a_real_extraction_through_a_helper_process() {
    let bytes: Arc<[u8]> = fixtures::corpus("simple.pdf").into();
    let mut e = CacheEntry::new();
    let end = read(&scripted("real"), &bytes, &mut e, &quick(), &|| false, "t");
    assert!(matches!(end, RunEnd::Finished));
    assert_eq!(e, entry_of(&served(&bytes, 1)));
}

/// One page a helper sends: its text's length and whether it was cut short.
fn sent_pages() -> impl Strategy<Value = Vec<(usize, bool)>> {
    prop::collection::vec((0usize..40, prop::bool::weighted(0.2)), 0..30)
}

proptest! {
    /// R-3.2.48 with review question delta1#3 (assumed 2026-12-02, not confirmed): whatever the
    /// pages, the text kept of a file stays within its cap, and no page's text is lost
    /// unreported: each page keeps its text, or is listed as skipped for `too-much-text`; a page
    /// cut short is always listed; nothing else is. Holds across a store and read-back too.
    #[test]
    fn r_3_2_48_no_capped_text_is_dropped_unreported(
        sent in sent_pages(),
        cap in 0usize..200,
        store_at in 0usize..30,
    ) {
        let pages = u32::try_from(sent.len()).unwrap();
        let mut e = CacheEntry::new();
        e.apply_within(Line::Open { pages }, cap);
        for (i, (len, cut)) in sent.iter().enumerate() {
            if i == store_at {
                e = CacheEntry::from_json(e.to_json().unwrap().as_bytes()).unwrap();
            }
            let page = u32::try_from(i).unwrap() + 1;
            e.apply_within(Line::Page { page, text: "x".repeat(*len), cut: *cut }, cap);
        }
        let kept: usize = e.read.iter().map(|p| p.text.len()).sum();
        prop_assert!(kept <= cap);
        prop_assert_eq!(e.read.len(), sent.len());
        for (i, (len, cut)) in sent.iter().enumerate() {
            let page = u32::try_from(i).unwrap() + 1;
            let read = &e.read[i];
            prop_assert_eq!(read.page, page);
            let listed = e.skipped.contains(&SkippedPage { page, reason: SkipReason::TooMuchText });
            let dropped = read.text.len() != *len;
            prop_assert!(!dropped || read.text.is_empty(), "dropped whole or kept whole");
            prop_assert_eq!(listed, *cut || dropped, "page {}", page);
        }
        prop_assert!(e.skipped.windows(2).all(|w| w[0].page < w[1].page), "in page order");
        if !sent.is_empty() {
            prop_assert_eq!(e.state, PdfState::Done);
        }
    }

    /// A page line's `cut` survives the protocol (and a line without it is not cut).
    #[test]
    fn r_3_2_48_a_page_line_round_trips_with_its_cut(page in 1u32.., text in ".{0,40}", cut: bool) {
        let line = Line::Page { page, text, cut };
        prop_assert_eq!(parse(line.to_json().as_bytes()), Some(line));
    }
}

/// One page of Helvetica (`WinAnsiEncoding`) whose content shows each of `strings` with `Tj` on one
/// line, no positioning between them: the text is the strings' bytes run together.
fn shown_pdf(strings: &[Vec<u8>]) -> Vec<u8> {
    let mut ops = b"BT /F1 12 Tf 72 760 Td ".to_vec();
    for s in strings {
        ops.push(b'(');
        ops.extend_from_slice(s);
        ops.extend_from_slice(b") Tj ");
    }
    ops.extend_from_slice(b"ET");
    fixtures::pages_of(vec![fixtures::stream(&ops, "")])
}

#[test]
fn r_3_2_48_text_reaching_the_cap_at_a_string_s_end_is_cut_only_when_more_follows() {
    use super::extract::MAX_PAGE_TEXT_BYTES;
    // 1,024 strings of 1,024 letters fill the cap exactly, each string whole.
    let fill = vec![b"x".repeat(1024); MAX_PAGE_TEXT_BYTES / 1024];
    let exact = open(&shown_pdf(&fill)).unwrap().page(1);
    assert_eq!(exact.text.len(), MAX_PAGE_TEXT_BYTES);
    assert!(!exact.cut, "nothing past the cap: the page is whole");
    // One more string after the cap: the walk stops before it, and says the page is cut.
    let mut more = fill;
    more.push(b"after".to_vec());
    let over = open(&shown_pdf(&more)).unwrap().page(1);
    assert_eq!(over.text.len(), MAX_PAGE_TEXT_BYTES);
    assert!(!over.text.contains("after"));
    assert!(over.cut, "text left out at a string boundary is reported");
}

#[test]
fn r_3_2_48_text_nfkc_lengthens_past_the_cap_is_cut() {
    use super::extract::MAX_PAGE_TEXT_BYTES;
    // WinAnsi 0xBD is "½" (2 bytes), which NFKC writes as "1⁄2" (5 bytes): 300,000 of them are
    // 600,000 bytes as shown, under the cap, and 1,500,000 after NFKC, over it.
    let halves = vec![vec![0xBD_u8; 1000]; 300];
    let page = open(&shown_pdf(&halves)).unwrap().page(1);
    assert!(page.cut, "text NFKC pushed past the cap is reported");
    assert!(
        page.text.len() <= MAX_PAGE_TEXT_BYTES,
        "{}",
        page.text.len()
    );
    assert!(page.text.starts_with("1\u{2044}2"));
    // The same characters well under the cap after NFKC are whole.
    let few = open(&shown_pdf(&[vec![0xBD_u8; 1000]])).unwrap().page(1);
    assert!(!few.cut);
    assert_eq!(few.text, "1\u{2044}2".repeat(1000));
}
