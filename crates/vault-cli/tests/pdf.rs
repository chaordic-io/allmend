// SPDX-License-Identifier: AGPL-3.0-or-later
//! PDF text in search through the `allmend` binary (R-3.2.48): the hidden helper
//! `allmend __extract-pdf` as a real process under the parent's limits (a page that takes too
//! long, a page over the memory limit, a file out of its time), and `allmend index
//! update|status|rebuild --pdfs` and `allmend search --kind files`. These run on Linux, macOS and
//! Windows in CI's matrix.

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests fail loudly by design

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;
use test_support::pdf as fixtures;
use vault_core::pdf::cache::{CacheEntry, SkippedPage};
use vault_core::pdf::protocol::{Line, parse};
use vault_core::pdf::runner::{Helper, RunEnd, read};
use vault_core::pdf::{Limits, PdfState, SkipReason};

const BIN: &str = env!("CARGO_BIN_EXE_allmend");

fn helper() -> Helper {
    Helper::allmend(BIN.into())
}

/// The helper's lines for `bytes`, run by hand.
fn extract(bytes: &[u8], args: &[&str]) -> (Vec<Line>, i32) {
    use std::io::Write as _;
    let mut child = Command::new(BIN)
        .envs(test_support::no_user_data())
        .arg("__extract-pdf")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let bytes = bytes.to_vec();
    let writer = std::thread::spawn(move || drop(stdin.write_all(&bytes)));
    let o = child.wait_with_output().unwrap();
    writer.join().unwrap();
    let lines = o
        .stdout
        .split(|b| *b == b'\n')
        .filter(|l| !l.is_empty())
        .map(|l| parse(l).expect("only protocol lines on stdout"))
        .collect();
    (lines, o.status.code().unwrap_or(-1))
}

fn limits(file: u64, page: u64, memory: u64) -> Limits {
    Limits {
        file: Duration::from_millis(file),
        page: Duration::from_millis(page),
        open: Duration::from_secs(30),
        memory,
    }
}

fn run(bytes: Vec<u8>, entry: &mut CacheEntry, limits: &Limits) -> RunEnd {
    let bytes: Arc<[u8]> = bytes.into();
    read(&helper(), &bytes, entry, limits, &|| false, "test")
}

#[test]
fn r_3_2_48_the_helper_writes_one_line_per_page_and_is_hidden() {
    let (lines, code) = extract(&fixtures::corpus("simple.pdf"), &[]);
    assert_eq!(code, 0);
    assert_eq!(
        lines,
        [
            Line::Open { pages: 3 },
            Line::Page {
                page: 1,
                text: "Page one: the quarterly invoice 4711.".into(),
                cut: false,
            },
            Line::Page {
                page: 2,
                text: "Page two: payment terms are thirty days.".into(),
                cut: false,
            },
            Line::Page {
                page: 3,
                text: "Page three: the zebra crossing contract.".into(),
                cut: false,
            },
            Line::Done { pages: 3 },
        ]
    );
    // From a later page.
    let (lines, _) = extract(&fixtures::corpus("simple.pdf"), &["--start", "3"]);
    assert_eq!(lines.len(), 3);
    assert_eq!(
        extract(&fixtures::corpus("encrypted-user.pdf"), &[]).0,
        [Line::Encrypted]
    );
    assert_eq!(extract(b"no pdf", &[]).0, [Line::Unreadable]);
    // Not in the help, not in the agent guide.
    let help = Command::new(BIN)
        .envs(test_support::no_user_data())
        .arg("--help")
        .output()
        .unwrap();
    assert!(!String::from_utf8_lossy(&help.stdout).contains("extract-pdf"));
    let guide = Command::new(BIN)
        .envs(test_support::no_user_data())
        .args(["help", "agents"])
        .output()
        .unwrap();
    assert!(!String::from_utf8_lossy(&guide.stdout).contains("extract-pdf"));
}

#[test]
fn r_3_2_48_a_page_over_the_page_limit_is_skipped_and_the_next_read() {
    // Page 2 is two million text operators: far over 300 ms to read.
    let mut e = CacheEntry::new();
    let t = Instant::now();
    let end = run(
        fixtures::slow_pdf(2_000_000),
        &mut e,
        &limits(60_000, 300, 512 << 20),
    );
    assert!(matches!(end, RunEnd::Finished), "{end:?}");
    assert!(t.elapsed() < Duration::from_secs(30));
    assert_eq!(e.state, PdfState::Done);
    let texts: Vec<&str> = e.read.iter().map(|p| p.text.as_str()).collect();
    assert_eq!(texts, ["before the slow page", "after the slow page"]);
    assert_eq!(
        e.skipped,
        [SkippedPage {
            page: 2,
            reason: SkipReason::Time
        }]
    );
}

#[test]
fn r_3_2_48_the_memory_limit_trips_on_the_allocating_page() {
    // Page 1 inflates to 60 MB (under the extractor's own stream limit); the helper may use
    // 40 MB more than it needs to start.
    let base = 40 << 20;
    let mut e = CacheEntry::new();
    let end = run(
        fixtures::bomb_pdf(60 << 20),
        &mut e,
        &limits(60_000, 20_000, base),
    );
    assert!(matches!(end, RunEnd::Finished), "{end:?}");
    assert_eq!(
        e.skipped,
        [SkippedPage {
            page: 1,
            reason: SkipReason::Memory
        }]
    );
    assert_eq!(e.read.len(), 1);
    assert_eq!(e.read[0].text, "after the bomb page");
}

#[test]
fn r_3_2_48_at_the_file_limit_the_helper_is_killed_and_the_pages_read_kept() {
    let mut e = CacheEntry::new();
    let end = run(
        fixtures::slow_pdf(2_000_000),
        &mut e,
        &limits(400, 60_000, 512 << 20),
    );
    assert!(matches!(end, RunEnd::OutOfTime), "{end:?}");
    assert_eq!(e.state, PdfState::Partial);
    assert_eq!(e.read.len(), 1, "page 1 kept");
    assert_eq!(e.next, 2, "the next pass resumes at page 2");
    assert!(e.skipped.is_empty(), "out of time is not a skip");
}

fn allmend(dir: &Path, args: &[&str]) -> (i32, String, String) {
    let o = Command::new(BIN)
        .envs(test_support::no_user_data())
        .arg("--vault")
        .arg(dir)
        .args(args)
        .env("ALLMEND_LOG", "error")
        .env("LANG", "en_US.UTF-8")
        .env_remove("LC_ALL")
        .env_remove("LC_MESSAGES")
        .env_remove("ALLMEND_MODEL")
        .output()
        .unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8(o.stdout).unwrap(),
        String::from_utf8(o.stderr).unwrap(),
    )
}

fn succeeds(dir: &Path, args: &[&str]) -> String {
    let (code, out, err) = allmend(dir, args);
    assert_eq!(code, 0, "{args:?}: {out}{err}");
    assert!(
        test_support::error_log_lines(&err).is_empty(),
        "{args:?}: {err}"
    );
    out
}

#[test]
fn r_3_2_48_index_update_reads_pdfs_and_search_finds_their_pages() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let (code, _, err) = allmend(dir, &["init", "--name", "Test"]);
    assert_eq!(code, 0, "{err}");
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    std::fs::write(
        dir.join("docs/contract.pdf"),
        fixtures::corpus("simple.pdf"),
    )
    .unwrap();
    std::fs::write(
        dir.join("locked.pdf"),
        fixtures::corpus("encrypted-user.pdf"),
    )
    .unwrap();
    // Before reading, a one-shot search answers at once, without the PDFs.
    let v: Value = serde_json::from_str(&succeeds(dir, &["--json", "search", "zebra"])).unwrap();
    assert_eq!(v["total"], 0);
    let status = succeeds(dir, &["index", "status"]);
    assert!(status.contains("PDFs: 0 of 2 read"), "{status}");
    let (code, out, err) = allmend(dir, &["index", "update"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(err.contains("Reading PDFs: 2 of 2"), "{err}");
    assert!(out.contains("PDFs: 2 of 2 read (1 encrypted)"), "{out}");
    let v: Value = serde_json::from_str(&succeeds(
        dir,
        &["--json", "search", "zebra", "--kind", "files"],
    ))
    .unwrap();
    assert_eq!(v["total"], 1);
    assert_eq!(v["hits"][0]["kind"], "file");
    assert_eq!(v["hits"][0]["path"], "docs/contract.pdf");
    assert_eq!(v["hits"][0]["page"], 3);
    let text = succeeds(dir, &["search", "zebra"]);
    assert!(
        text.contains("file docs/contract.pdf p.3  Page three: the zebra crossing contract."),
        "{text}"
    );
    let (code, _, err) = allmend(dir, &["search", "zebra", "--kind", "pages"]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("notes, tasks, files or all"), "{err}");
    let status: Value =
        serde_json::from_str(&succeeds(dir, &["--json", "index", "status"])).unwrap();
    assert_eq!(status["pdfs"]["total"], 2);
    assert_eq!(status["pdfs"]["done"], 1);
    assert_eq!(status["pdfs"]["not_read"][0]["path"], "locked.pdf");
    assert_eq!(status["pdfs"]["not_read"][0]["state"], "encrypted");
    // `rebuild --pdfs` forgets the text read; `update` reads it again.
    let out = succeeds(dir, &["index", "rebuild", "--pdfs"]);
    assert!(out.contains("PDFs: 0 of 2 read"), "{out}");
    succeeds(dir, &["index", "update"]);
    let v: Value = serde_json::from_str(&succeeds(dir, &["--json", "search", "zebra"])).unwrap();
    assert_eq!(v["total"], 1);
}

#[test]
fn r_3_2_48_index_update_retry_reads_a_pdf_too_large_to_open_again() {
    // R-3.3.76: `--retry` tries the PDFs too large to open again; without it they stay so.
    use vault_core::pdf::cache::{CacheStore, DirStore};
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let (code, _, err) = allmend(dir, &["init", "--name", "Test"]);
    assert_eq!(code, 0, "{err}");
    let bytes = fixtures::corpus("simple.pdf");
    std::fs::write(dir.join("big.pdf"), &bytes).unwrap();
    // An earlier pass found it too large to open.
    let mut e = CacheEntry::new();
    e.state = PdfState::TooLarge;
    let key = vault_core::vault::ContentHash::of(&bytes).to_hex();
    DirStore::new(dir.join(".allmend/local/extract/v1"))
        .put(&key, &e)
        .unwrap();
    let out = succeeds(dir, &["index", "update"]);
    assert!(
        out.contains("PDFs: 1 of 1 read (1 too large to open)"),
        "{out}"
    );
    let out = succeeds(dir, &["index", "update", "--retry"]);
    assert!(out.contains("PDFs: 1 of 1 read\n"), "{out}");
    let v: Value = serde_json::from_str(&succeeds(dir, &["--json", "search", "zebra"])).unwrap();
    assert_eq!(v["hits"][0]["path"], "big.pdf");
}
