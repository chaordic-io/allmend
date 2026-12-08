// SPDX-License-Identifier: AGPL-3.0-or-later
//! PDF text in search through a session (R-3.2.48): a pass reads the vault's PDFs with a real
//! helper process (this test binary's scripted helper, running the true page loop), their pages
//! are found by search with the page and a highlighted snippet, one hit per file, filtered as
//! the spec says; the index follows changes, rebuilds from the cache, and "Read PDFs again"
//! works. PDF reading is always on (§Q8 (b), product owner 2026-12-02). Each test names the rule
//! it pins.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use test_support::pdf as fixtures;

use super::{env, vp};
use crate::history::Actor;
use crate::pdf::Limits;
use crate::pdf::runner::Helper;
use crate::pdf::tests::scripted;
use crate::session::api::{HitKind, RankedHit, SearchRequest, SearchScope};
use crate::session::{
    PassEnd, PdfScanner, Reported, Session, WithSession, run_pdf_pass, with_session,
};
use crate::vault::{Fs, NativeFs, VaultConfig};

struct Vault {
    dir: tempfile::TempDir,
    session: Arc<Mutex<Session>>,
}

impl Vault {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let fs = Arc::new(NativeFs::new(dir.path()));
        let mut s = Session::init(
            "v1",
            fs,
            VaultConfig::new("Personal", "UTC"),
            &Actor::App,
            env(),
        )
        .unwrap();
        s.vault().fs().remove(&vp("AGENTS.md")).unwrap();
        s.file_changed(&[vp("AGENTS.md")]).unwrap();
        Self {
            dir,
            session: Arc::new(Mutex::new(s)),
        }
    }

    fn put(&self, path: &str, bytes: &[u8]) {
        let abs = self.dir.path().join(path);
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
        std::fs::write(abs, bytes).unwrap();
        self.s().file_changed(&[vp(path)]).unwrap();
    }

    fn note(&self, path: &str, text: &str) {
        self.put(path, text.as_bytes());
    }

    fn remove(&self, path: &str) {
        std::fs::remove_file(self.dir.path().join(path)).unwrap();
        self.s().file_changed(&[vp(path)]).unwrap();
    }

    fn s(&self) -> std::sync::MutexGuard<'_, Session> {
        self.session.lock().unwrap()
    }

    fn with(&self) -> Arc<WithSession> {
        let m = Arc::clone(&self.session);
        Arc::new(move |f: &mut dyn FnMut(&Session)| f(&m.lock().unwrap()))
    }

    fn pass_with(&self, helper: &Helper) -> PassEnd {
        run_pdf_pass(
            &*self.with(),
            helper,
            &Limits::default(),
            &AtomicBool::new(false),
            false,
            &mut Reported::default(),
        )
        .unwrap()
    }

    /// Passes with the real page loop until nothing is left to read.
    fn scan(&self) {
        for _ in 0..10 {
            if let PassEnd::Idle = self.pass_with(&scripted("real")) {
                return;
            }
        }
        panic!("the scan never ended");
    }

    fn search(&self, text: &str, kind: SearchScope) -> Vec<RankedHit> {
        self.s()
            .search(&SearchRequest {
                text: text.into(),
                kind,
                locale: Some("en-US".into()),
                limit: Some(100),
                ..SearchRequest::default()
            })
            .unwrap()
            .hits
    }

    /// Hits as `path p.N` for files, the path for notes.
    fn found(&self, text: &str, kind: SearchScope) -> Vec<String> {
        self.search(text, kind)
            .into_iter()
            .map(|h| match h.page {
                Some(p) => format!("{} p.{p}", h.path),
                None => h.path.to_string(),
            })
            .collect()
    }

    fn cache_keys(&self) -> usize {
        std::fs::read_dir(self.dir.path().join(".allmend/local/extract/v1")).map_or(0, |d| {
            d.flatten()
                .filter(|e| {
                    crate::pdf::cache::is_key(
                        e.file_name().to_string_lossy().trim_end_matches(".json"),
                    )
                })
                .count()
        })
    }
}

/// What `f` logs on this thread, `debug` and up.
fn logged(f: impl FnOnce()) -> String {
    let logs = test_support::LogBuffer::default();
    let writer = logs.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::DEBUG)
        .with_writer(move || writer.clone())
        .finish();
    tracing::subscriber::with_default(subscriber, f);
    logs.text()
}

#[test]
fn r_3_2_48_a_pdf_page_is_found_with_its_page_and_a_highlighted_snippet() {
    let v = Vault::new();
    v.put("docs/contract.pdf", &fixtures::corpus("simple.pdf"));
    // The same bytes in another folder: read once, found in both.
    v.put("copy/contract.pdf", &fixtures::corpus("simple.pdf"));
    v.scan();
    assert_eq!(v.cache_keys(), 1, "one entry per distinct PDF");
    let hits = v.search("zebra", SearchScope::All);
    let names: Vec<String> = hits
        .iter()
        .map(|h| format!("{} p.{}", h.path, h.page.unwrap()))
        .collect();
    assert_eq!(names, ["copy/contract.pdf p.3", "docs/contract.pdf p.3"]);
    let h = &hits[0];
    assert_eq!(h.kind, HitKind::File);
    assert_eq!(h.title, "contract.pdf");
    assert_eq!(h.line, 0);
    assert_eq!(h.snippet, "Page three: the zebra crossing contract.");
    let marked: Vec<&str> = h
        .highlights
        .iter()
        .map(|s| &h.snippet[s.start..s.end])
        .collect();
    assert_eq!(marked, ["zebra"]);
    assert_eq!(h.more_pages, Vec::<u32>::new());
}

#[test]
fn r_3_2_48_a_note_ranks_above_a_pdf_with_the_same_words() {
    let v = Vault::new();
    v.put("invoice.pdf", &fixtures::corpus("simple.pdf"));
    v.note(
        "a.md",
        "# Payments\n\nThe quarterly invoice 4711 is paid.\n",
    );
    v.scan();
    assert_eq!(
        v.found("quarterly invoice", SearchScope::All),
        ["a.md", "invoice.pdf p.1"]
    );
}

#[test]
fn r_3_2_48_one_hit_per_file_at_its_best_page_with_the_others_listed() {
    let v = Vault::new();
    v.put("manual.pdf", &fixtures::long_pdf(12));
    v.scan();
    let hits = v.search("manual", SearchScope::Files);
    assert_eq!(hits.len(), 1, "one row per file");
    let mut all: Vec<u32> = hits[0].more_pages.clone();
    all.push(hits[0].page.unwrap());
    all.sort_unstable();
    assert_eq!(
        all,
        (1..=12).collect::<Vec<_>>(),
        "every matching page listed once"
    );
    assert_eq!(
        v.found("marker0007", SearchScope::Files),
        ["manual.pdf p.7"]
    );
}

#[test]
fn r_3_2_48_the_kind_and_the_filters_apply_to_files() {
    let v = Vault::new();
    v.put("docs/contract.pdf", &fixtures::corpus("simple.pdf"));
    v.put("other/contract.pdf", &fixtures::corpus("columns.pdf"));
    v.note("n.md", "# Note\n\n- [ ] zebra task\n\nzebra in a note\n");
    v.scan();
    assert_eq!(
        v.found("zebra", SearchScope::Files),
        ["docs/contract.pdf p.3"]
    );
    assert_eq!(v.found("zebra", SearchScope::Notes), ["n.md"]);
    assert!(
        v.found("zebra", SearchScope::Tasks)
            .iter()
            .all(|h| h.starts_with("n.md"))
    );
    // A term only tasks have leaves no file hit (as it leaves no note).
    assert!(
        v.found("zebra is:open", SearchScope::All)
            .iter()
            .all(|h| !h.contains(".pdf"))
    );
    // `in:` matches the PDF's folder.
    assert_eq!(
        v.found("zebra in:docs", SearchScope::All),
        ["docs/contract.pdf p.3"]
    );
    assert_eq!(
        v.found("alpha in:docs", SearchScope::All),
        Vec::<String>::new()
    );
    assert_eq!(
        v.found("alpha in:other", SearchScope::All),
        ["other/contract.pdf p.1"]
    );
    // Quick open (titles) is notes only.
    let quick = v
        .s()
        .search(&SearchRequest {
            text: "contract".into(),
            titles: true,
            ..SearchRequest::default()
        })
        .unwrap();
    assert_eq!(quick.hits.len(), 0);
}

#[test]
fn r_3_2_48_a_changed_pdf_replaces_its_pages_and_a_removed_one_leaves_no_hit() {
    let v = Vault::new();
    v.put("a.pdf", &fixtures::corpus("simple.pdf"));
    v.put("b.pdf", &fixtures::corpus("simple.pdf"));
    v.scan();
    v.put("a.pdf", &fixtures::text_pdf(&["entirely new words"]));
    v.scan();
    assert_eq!(v.found("zebra", SearchScope::Files), ["b.pdf p.3"]);
    assert_eq!(v.found("entirely", SearchScope::Files), ["a.pdf p.1"]);
    v.remove("b.pdf");
    // At once, before any pass: a file that is gone is no hit.
    assert_eq!(v.found("zebra", SearchScope::Files), Vec::<String>::new());
    v.scan();
    assert_eq!(v.found("zebra", SearchScope::Files), Vec::<String>::new());
    // The old versions' entries are cleaned up: one entry, the new a.pdf.
    assert_eq!(v.cache_keys(), 1);
    let status = v.s().search_index_status(Some("en-US")).unwrap();
    assert_eq!(
        (status.pdfs.total, status.pdfs.done, status.pdfs.pages),
        (1, 1, 1)
    );
}

#[test]
fn r_3_2_48_the_status_counts_pdfs_and_lists_those_not_fully_read() {
    let v = Vault::new();
    v.put("a.pdf", &fixtures::corpus("simple.pdf"));
    v.put("locked.pdf", &fixtures::corpus("encrypted-user.pdf"));
    v.put("broken.pdf", b"not a pdf at all");
    let before = v.s().search_index_status(Some("en-US")).unwrap();
    assert_eq!((before.pdfs.total, before.pdfs.pending), (3, 3));
    assert!(!before.scanning);
    v.scan();
    let s = v.s().search_index_status(Some("en-US")).unwrap();
    assert_eq!(
        (s.pdfs.total, s.pdfs.done, s.pdfs.pending, s.pdfs.partial),
        (3, 1, 0, 0)
    );
    assert_eq!(s.pdfs.pages, 3);
    let listed: Vec<(String, crate::pdf::PdfState)> = s
        .pdfs
        .not_read
        .iter()
        .map(|n| (n.path.to_string(), n.state))
        .collect();
    assert_eq!(
        listed,
        [
            ("broken.pdf".to_owned(), crate::pdf::PdfState::Unreadable),
            ("locked.pdf".to_owned(), crate::pdf::PdfState::Encrypted),
        ]
    );
}

#[test]
fn r_3_2_48_a_rebuild_takes_pages_from_the_cache_and_equals_the_incremental_index() {
    let v = Vault::new();
    v.put("docs/contract.pdf", &fixtures::corpus("simple.pdf"));
    v.put("manual.pdf", &fixtures::long_pdf(5));
    v.note("n.md", "# Contract notes\n\nzebra and manual\n");
    // Stamps settle after two seconds; the rebuild trusts only a settled stamp.
    std::thread::sleep(Duration::from_millis(2100));
    v.scan();
    let queries = ["zebra", "manual", "contract", "marker0003"];
    let before: Vec<Vec<String>> = queries
        .iter()
        .map(|q| v.found(q, SearchScope::All))
        .collect();
    v.s().rebuild_search_index(Some("en-US")).unwrap();
    let after: Vec<Vec<String>> = queries
        .iter()
        .map(|q| v.found(q, SearchScope::All))
        .collect();
    assert_eq!(after, before);
    assert!(before[0].contains(&"docs/contract.pdf p.3".to_owned()));
    // No PDF was read again: a pass with no helper at all has nothing to do.
    let missing = Helper::allmend("/nonexistent/allmend".into());
    assert!(matches!(v.pass_with(&missing), PassEnd::Idle));
}

#[test]
fn r_3_2_48_pdf_reading_is_always_on_and_an_old_switch_file_is_ignored() {
    // §Q8 (b), product owner 2026-12-02: "PDF search should be on, just like notes and tasks."
    // A `settings.json` an earlier build wrote with the switch off is left on disk, untouched,
    // and changes nothing.
    let v = Vault::new();
    let old = v.dir.path().join(".allmend/local/extract/settings.json");
    std::fs::create_dir_all(old.parent().unwrap()).unwrap();
    std::fs::write(&old, r#"{"enabled":false}"#).unwrap();
    let fs = Arc::new(NativeFs::new(v.dir.path()));
    let v = Vault {
        session: Arc::new(Mutex::new(Session::open("v1", fs, env()).unwrap())),
        dir: v.dir,
    };
    v.put("a.pdf", &fixtures::corpus("simple.pdf"));
    v.scan();
    assert_eq!(v.found("zebra", SearchScope::All), ["a.pdf p.3"]);
    let s = v.s().search_index_status(Some("en-US")).unwrap();
    assert_eq!((s.pdfs.total, s.pdfs.done, s.pdfs.pages), (1, 1, 3));
    drop(s);
    assert_eq!(
        std::fs::read_to_string(&old).unwrap(),
        r#"{"enabled":false}"#,
        "the user's file is not deleted or rewritten"
    );
}

#[test]
fn r_3_2_48_read_pdfs_again_empties_the_cache_and_reads_them_anew() {
    let v = Vault::new();
    v.put("a.pdf", &fixtures::corpus("simple.pdf"));
    v.put("b.pdf", &fixtures::corpus("columns.pdf"));
    v.scan();
    assert_eq!(v.s().read_pdfs_again().unwrap(), 2);
    assert_eq!(v.cache_keys(), 0);
    assert_eq!(v.found("zebra", SearchScope::All), Vec::<String>::new());
    v.scan();
    assert_eq!(v.found("zebra", SearchScope::All), ["a.pdf p.3"]);
}

#[test]
fn r_3_2_48_a_skipped_page_logs_no_error_and_a_missing_helper_logs_one() {
    let v = Vault::new();
    v.put("a.pdf", &fixtures::corpus("simple.pdf"));
    let logs = logged(|| {
        // A crash on page 2: skipped, the rest read, no error.
        let end = v.pass_with(&scripted("pages:3,crash:2"));
        assert!(matches!(end, PassEnd::Worked));
    });
    assert!(test_support::error_log_lines(&logs).is_empty(), "{logs}");
    assert!(
        logs.contains("pdf page skipped"),
        "the skip is logged at debug"
    );
    assert!(!logs.contains("a.pdf"), "logs name no file");
    let s = v.s().search_index_status(Some("en-US")).unwrap();
    assert_eq!(s.pdfs.skipped_pages, 1);
    assert_eq!(s.pdfs.not_read[0].skipped[0].page, 2);

    let v = Vault::new();
    v.put("a.pdf", &fixtures::corpus("simple.pdf"));
    let logs = logged(|| {
        let missing = Helper::allmend("/nonexistent/allmend".into());
        let mut reported = Reported::default();
        for _ in 0..3 {
            let end = run_pdf_pass(
                &*v.with(),
                &missing,
                &Limits::default(),
                &AtomicBool::new(false),
                false,
                &mut reported,
            )
            .unwrap();
            assert!(matches!(end, PassEnd::NoHelper(_)));
        }
    });
    let errors = test_support::error_log_lines(&logs).len();
    assert_eq!(errors, 1, "one error for three passes: {logs}");
    assert!(logs.contains("the PDF helper could not be started"));
}

#[test]
fn r_3_2_48_search_never_waits_for_the_scan_and_finds_pages_read_so_far() {
    // Regression: this test timed every search against 1 s (debug) and failed under heavy CPU
    // load (1.2–1.5 s): the slow search was its first, which opened the index (the tantivy
    // writer, the notes, a commit), with the session's lock uncontended; it was not waiting for
    // the scan. A bound on wall time proves nothing under load. What R-3.2.48 claims is proved
    // here without timing: while a PDF is being read the scan holds no lock search needs, and
    // search finds the PDFs read so far. (R-3.2.29's 50 ms is the release benchmark's,
    // `scale_r_3_2_48_search_with_a_thousand_pdfs_and_fifty_thousand_pages`.)
    let v = Vault::new();
    let small = fixtures::corpus("columns.pdf");
    let large = fixtures::long_pdf(30);
    assert!(large.len() > small.len());
    v.put("small.pdf", &small);
    v.put("large.pdf", &large);
    // The index is open before the scan, as the app has it once the vault is open.
    assert_eq!(
        v.found("scripted", SearchScope::Files),
        Vec::<String>::new()
    );
    // The smaller PDF is read first; the helper then hangs on page 2 of the larger, within
    // limits that don't end it while the test looks.
    let limits = Limits {
        page: Duration::from_secs(600),
        file: Duration::from_secs(600),
        ..Limits::default()
    };
    let script = format!("pages:5,hangfrom:{}", large.len());
    let scanner = PdfScanner::start(v.with(), scripted(&script), limits);
    let start = Instant::now();
    loop {
        let status = v.s().search_index_status(Some("en-US")).unwrap();
        if status.scanning && status.pdfs.done == 1 {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(120),
            "the smaller PDF was never read while the larger was being read"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    // The larger is being read now, and stays so: the session is free every time, and search
    // answers with the PDF read so far. Were the session held across a file's reading, the
    // loop above would not have ended.
    for _ in 0..20 {
        assert!(
            v.session.try_lock().is_ok(),
            "the scan holds the session while a PDF is read"
        );
        assert_eq!(v.found("scripted", SearchScope::Files), ["small.pdf p.1"]);
        std::thread::sleep(Duration::from_millis(25));
    }
    let status = v.s().search_index_status(Some("en-US")).unwrap();
    assert!(status.scanning, "still reading the larger PDF");
    assert_eq!(status.pdfs.done, 1);
    // Dropped, the scan ends with its helper killed, not waited for.
    drop(scanner);
    assert!(!v.s().search_index_status(Some("en-US")).unwrap().scanning);
}

#[test]
fn r_3_2_48_the_web_build_matches_pdf_pages_by_prefix() {
    let v = Vault::new();
    v.put("docs/contract.pdf", &fixtures::corpus("simple.pdf"));
    v.scan();
    let s = v.s();
    let mut stemmer = crate::search::language::Stemmer::new(None);
    let plan = crate::search::plan::Plan::new("zeb cross", &mut stemmer, true);
    let docs: Vec<(String, Option<u32>)> = s
        .simple_candidates(&plan, false)
        .into_iter()
        .map(|(_, d)| (d.path.to_string(), d.page))
        .collect();
    assert_eq!(docs, [("docs/contract.pdf".to_owned(), Some(3))]);
    // Words of the path count too; the pages with text are counted without copying them.
    let plan = crate::search::plan::Plan::new("docs zeb", &mut stemmer, true);
    assert_eq!(s.simple_candidates(&plan, false).len(), 1);
    assert_eq!(s.pdf_page_count(), 3);
    let plan = crate::search::plan::Plan::new("contract", &mut stemmer, true);
    assert!(
        s.simple_candidates(&plan, true).is_empty(),
        "quick open: notes only"
    );
    drop(s);
    assert_eq!(with_session(&*v.with(), |_| 1), Some(1));
}

/// R-3.2.48 with R-3.2.29's bound: a search answers in under 50 ms with 10,000 notes, 50,000
/// tasks and 1,000 PDFs of 50 pages (50,000 pages) in the index, in a release build. The bound
/// is the code's: each search is timed warm, its first run reported (SPEC R-3.2.48;
/// `test_support::bench`). Regression: a first search waiting 127 ms on the binary's pages read
/// back from disk failed the gate.
#[test]
#[ignore = "release-build benchmark: `make scale`"]
fn scale_r_3_2_48_search_with_a_thousand_pdfs_and_fifty_thousand_pages() {
    use std::fmt::Write as _;

    use crate::pdf::cache::{CacheEntry, PageText};
    use crate::session::Hashed;
    use crate::vault::{Fs, MemoryFs};

    let fs = Arc::new(MemoryFs::new());
    let config = VaultConfig::new("Big", "UTC");
    let mut s = Session::init("v1", fs.clone(), config, &Actor::App, env()).unwrap();
    for i in 0..10_000 {
        let mut text = format!(
            "# Note {i}\n\nSome text about topic{} and planning.\n\n",
            i % 100
        );
        for k in 0..5 {
            let _ = writeln!(text, "- [ ] Task {i}-{k} review invoice{k} #tag{k}");
        }
        fs.write_atomic(
            &vp(&format!("notes/{:02}/n{i}.md", i % 50)),
            text.as_bytes(),
        )
        .unwrap();
    }
    for i in 0..1000 {
        fs.write_atomic(
            &vp(&format!("files/{:02}/f{i}.pdf", i % 20)),
            format!("%PDF {i}").as_bytes(),
        )
        .unwrap();
    }
    s.reload().unwrap();
    s.rebuild_search_index(Some("en-US")).unwrap();
    let hashed: Vec<Hashed> = (0..1000)
        .map(|i| Hashed {
            path: vp(&format!("files/{:02}/f{i}.pdf", i % 20)),
            hash: format!("{i:064x}"),
            stamp: None,
            len: 100,
        })
        .collect();
    s.pdf_record(&hashed, false).unwrap();
    let start = Instant::now();
    for (i, h) in hashed.iter().enumerate() {
        let mut e = CacheEntry::new();
        e.pages = 50;
        e.read = (1..=50)
            .map(|p| PageText {
                page: p,
                text: format!(
                    "Invoice {i}-{p} for the quarterly contract with topic{} and payment terms of thirty days, signed by the parties named above.",
                    (i + usize::try_from(p).unwrap()) % 100
                ),
            })
            .collect();
        e.next = 51;
        e.state = crate::pdf::PdfState::Done;
        s.pdf_take_in(&h.hash, &e).unwrap();
    }
    s.pdf_commit().unwrap();
    eprintln!("perf: 50,000 PDF pages taken in in {:?}", start.elapsed());
    let status = s.search_index_status(Some("en-US")).unwrap();
    assert_eq!(status.pdfs.pages, 50_000);
    // Words in notes, tasks and pages alike, words on every one of the 50,000 pages, and
    // R-3.2.29's filtered search, whose word is one edit from every task's. The bound is on the
    // warm run (`test_support::bench`): a first run can wait on the machine, not the code (the
    // binary's pages read back from disk), and answers the same.
    let t = test_support::bench::first_and_warm(
        "search",
        &[
            "topic42",
            "invoice3",
            "invoice3 #tag3",
            "p",
            "contract",
            "quarterly contract",
            "\"payment terms\"",
        ],
        |text| {
            let r = s
                .search(&SearchRequest {
                    text: text.into(),
                    locale: Some("en-US".into()),
                    ..SearchRequest::default()
                })
                .unwrap();
            assert!(r.total > 0, "{text}");
            let hits: Vec<(String, u32, Option<u32>)> = r
                .hits
                .iter()
                .map(|h| (h.path.to_string(), h.line, h.page))
                .collect();
            (r.total, hits.len(), hits.first().cloned())
        },
    );
    test_support::bench::within("search (warm)", t.warm, Duration::from_millis(50));
}

#[test]
fn r_3_2_48_a_vault_without_pdfs_never_has_its_index_opened_by_the_scan() {
    // Regression: every pass opened the disk index and committed, PDFs or not, so the desktop
    // app's scan wrote `.allmend/local/search/` of every vault at start (and logged an error when
    // a vault's folder went away under it).
    let v = Vault::new();
    v.note("a.md", "# A\n\nno PDFs here\n");
    assert!(matches!(v.pass_with(&scripted("real")), PassEnd::Idle));
    assert!(!v.dir.path().join(".allmend/local/search").exists());
}

#[test]
fn r_3_2_48_a_scanner_dropped_on_its_own_thread_ends_without_joining_itself() {
    // Regression: the app's scan holds its vault weakly; when the last owner lets go on the
    // scan's thread, the scanner is dropped there, and joining itself would deadlock.
    use std::sync::mpsc::channel;
    let slot: Arc<Mutex<Option<PdfScanner>>> = Arc::new(Mutex::new(None));
    let (tx, rx) = channel();
    let with: Arc<WithSession> = {
        let slot = Arc::clone(&slot);
        let tx = Mutex::new(tx);
        Arc::new(move |_f: &mut dyn FnMut(&Session)| {
            let start = Instant::now();
            loop {
                if let Some(scanner) = slot.lock().unwrap().take() {
                    drop(scanner);
                    let _ = tx.lock().unwrap().send(());
                    return;
                }
                if start.elapsed() > Duration::from_secs(5) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        })
    };
    *slot.lock().unwrap() = Some(PdfScanner::start(with, scripted("real"), Limits::default()));
    assert!(
        rx.recv_timeout(Duration::from_secs(10)).is_ok(),
        "dropped on its own thread"
    );
}

#[test]
fn r_3_2_48_project_vault_and_negation_filters_apply_to_files() {
    let v = Vault::new();
    v.note(
        "projects/Web/index.md",
        "---\ntype: project\n---\n# Web\n\nthe web project\n",
    );
    v.put("projects/Web/brief.pdf", &fixtures::corpus("simple.pdf"));
    v.put("docs/contract.pdf", &fixtures::corpus("simple.pdf"));
    v.scan();
    // R-3.2.21: a file is in the project its folder belongs to.
    assert_eq!(
        v.found("zebra project:web", SearchScope::Files),
        ["projects/Web/brief.pdf p.3"]
    );
    assert_eq!(
        v.found("zebra project:none", SearchScope::Files),
        ["docs/contract.pdf p.3"]
    );
    assert_eq!(
        v.found("zebra -in:docs", SearchScope::Files),
        ["projects/Web/brief.pdf p.3"]
    );
    assert_eq!(
        v.found("zebra vault:personal", SearchScope::Files),
        ["docs/contract.pdf p.3", "projects/Web/brief.pdf p.3"]
    );
    assert_eq!(
        v.found("zebra vault:other", SearchScope::Files),
        Vec::<String>::new()
    );
    assert_eq!(
        v.found("zebra (in:docs or project:web)", SearchScope::Files),
        ["docs/contract.pdf p.3", "projects/Web/brief.pdf p.3"]
    );
}

#[test]
fn r_3_2_48_too_large_pdfs_are_read_again_only_with_retry() {
    let v = Vault::new();
    v.put("big.pdf", &fixtures::corpus("simple.pdf"));
    // The helper runs out of memory before the document opens: too large.
    v.pass_with(&scripted("memoryopen:1"));
    let s = v.s().search_index_status(Some("en-US")).unwrap();
    assert_eq!(s.pdfs.not_read[0].state, crate::pdf::PdfState::TooLarge);
    drop(s);
    // A pass without retry leaves it be.
    assert!(matches!(v.pass_with(&scripted("real")), PassEnd::Idle));
    assert_eq!(v.found("zebra", SearchScope::Files), Vec::<String>::new());
    // With retry (`allmend index update --retry`) it is read again.
    let end = run_pdf_pass(
        &*v.with(),
        &scripted("real"),
        &Limits::default(),
        &AtomicBool::new(false),
        true,
        &mut Reported::default(),
    )
    .unwrap();
    assert!(matches!(end, PassEnd::Worked));
    assert_eq!(v.found("zebra", SearchScope::Files), ["big.pdf p.3"]);
}

/// A vault in memory holding `a.pdf` (simple.pdf), and its session.
fn one_pdf_in_memory() -> (Arc<crate::vault::TestFs>, Session) {
    let fs = Arc::new(crate::vault::TestFs::default());
    fs.inner
        .write_atomic(&vp("a.pdf"), &fixtures::corpus("simple.pdf"))
        .unwrap();
    let s = Session::init(
        "v1",
        fs.clone(),
        VaultConfig::new("Personal", "UTC"),
        &Actor::App,
        env(),
    )
    .unwrap();
    (fs, s)
}

/// Asserts `a.pdf` was not read since `before` reads.
fn assert_unread(fs: &crate::vault::TestFs, before: usize) {
    let reads: Vec<String> = fs.read_paths.lock().unwrap()[before..]
        .iter()
        .map(ToString::to_string)
        .collect();
    assert!(!reads.contains(&"a.pdf".to_owned()), "{reads:?}");
}

/// Changes the vault's one cache entry under the index: one page that reads "giraffe", which
/// search finds only if the entry is read again.
fn giraffe_under_the_index(v: &Vault) {
    use crate::pdf::cache::{CacheStore, DirStore, PageText};
    let store = DirStore::new(v.dir.path().join(".allmend/local/extract/v1"));
    let key = store.keys().pop().unwrap();
    let mut e = store.get(&key).unwrap();
    e.read = vec![PageText {
        page: 1,
        text: "giraffe".into(),
    }];
    store.put(&key, &e).unwrap();
}

#[test]
fn r_3_2_48_the_status_reads_no_pdf() {
    // Regression: a PDF no pass had hashed yet was read and hashed by every status call (the
    // app asks every two seconds while PDFs are read).
    let (fs, s) = one_pdf_in_memory();
    let before = fs.read_paths.lock().unwrap().len();
    for _ in 0..3 {
        let status = s.search_index_status(Some("en-US")).unwrap();
        assert_eq!((status.pdfs.total, status.pdfs.pending), (1, 1));
    }
    assert_unread(&fs, before);
}

#[test]
fn r_3_2_48_a_one_shot_status_keeps_the_hashes_it_makes() {
    // Regression: each one-shot status hashed the same unscanned PDFs again.
    let v = Vault::new();
    v.put("a.pdf", &fixtures::corpus("simple.pdf"));
    // Stamps settle after two seconds; only a settled stamp is kept.
    std::thread::sleep(Duration::from_millis(2100));
    v.s().pdf_hash_unknown().unwrap();
    let fs = Arc::new(NativeFs::new(v.dir.path()));
    let other = Session::open("v1", fs, env()).unwrap();
    let status = other.search_index_status(Some("en-US")).unwrap();
    // Known from the kept stamp without reading the file: pending, as nothing was read yet.
    assert_eq!((status.pdfs.total, status.pdfs.pending), (1, 1));
    let stamps =
        std::fs::read_to_string(v.dir.path().join(".allmend/local/extract/v1/paths.json")).unwrap();
    assert!(stamps.contains("a.pdf"), "{stamps}");
}

#[test]
fn r_3_2_48_an_idle_pass_reads_no_cache_entry_the_index_holds() {
    // Regression: every pass read and parsed each PDF's whole cache entry, idle ones too.
    let v = Vault::new();
    v.put("a.pdf", &fixtures::corpus("simple.pdf"));
    v.scan();
    // The cache entry changes under the index: one page that reads "giraffe".
    giraffe_under_the_index(&v);
    assert!(matches!(v.pass_with(&scripted("real")), PassEnd::Idle));
    assert_eq!(v.found("zebra", SearchScope::Files), ["a.pdf p.3"]);
    assert_eq!(v.found("giraffe", SearchScope::Files), Vec::<String>::new());
}

#[test]
fn r_3_2_48_a_reopened_index_still_holds_a_pdf_without_text() {
    // Regression: a PDF with no page of text (a scan) left nothing in a disk index, so every
    // new session read its cache entry again and counted it as not indexed.
    let v = Vault::new();
    v.put("scan.pdf", &fixtures::corpus("scanned.pdf"));
    v.scan();
    let before = v.s().search_index_status(Some("en-US")).unwrap().pdfs;
    let Vault { dir, session } = v;
    drop(session);
    let fs = Arc::new(NativeFs::new(dir.path()));
    let v = Vault {
        session: Arc::new(Mutex::new(Session::open("v1", fs, env()).unwrap())),
        dir,
    };
    // The cache entry changes under the index: read again, it would put "giraffe" in search.
    giraffe_under_the_index(&v);
    assert!(matches!(v.pass_with(&scripted("real")), PassEnd::Idle));
    assert_eq!(v.found("giraffe", SearchScope::Files), Vec::<String>::new());
    let after = v.s().search_index_status(Some("en-US")).unwrap().pdfs;
    assert_eq!(
        serde_json::to_value(&after).unwrap(),
        serde_json::to_value(&before).unwrap()
    );
}

#[test]
fn r_3_2_48_a_pass_whose_session_is_gone_stops_without_an_error() {
    // Regression: a vault closed under a pass was logged as an index failure (E9).
    let gone: Arc<WithSession> = Arc::new(|_f: &mut dyn FnMut(&Session)| {});
    let logs = logged(|| {
        let end = run_pdf_pass(
            &*gone,
            &scripted("real"),
            &Limits::default(),
            &AtomicBool::new(false),
            false,
            &mut Reported::default(),
        );
        assert!(matches!(end, Ok(PassEnd::Stopped)));
    });
    assert!(test_support::error_log_lines(&logs).is_empty(), "{logs}");
}

/// Runs a pass on its own thread with a slow helper, waits until it has read some pages, runs
/// `during`, and returns how long the pass took after it and how it ended.
fn during_a_pass(v: &Vault, during: impl FnOnce(&Session)) -> (Duration, PassEnd) {
    let with = v.with();
    let pass = std::thread::spawn(move || {
        run_pdf_pass(
            &*with,
            &scripted("pages:100,slow:100"),
            &Limits::default(),
            &AtomicBool::new(false),
            false,
            &mut Reported::default(),
        )
        .unwrap()
    });
    let start = Instant::now();
    while !v.s().search_index_status(Some("en-US")).unwrap().scanning {
        assert!(start.elapsed() < Duration::from_secs(20), "no pass began");
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(800));
    during(&v.s());
    let t = Instant::now();
    let end = pass.join().unwrap();
    (t.elapsed(), end)
}

#[test]
fn r_3_2_48_read_pdfs_again_during_a_pass_reads_the_file_being_read_from_page_one() {
    let v = Vault::new();
    v.put("a.pdf", &fixtures::corpus("simple.pdf"));
    let (took, end) = during_a_pass(&v, |s| {
        s.read_pdfs_again().unwrap();
    });
    assert!(
        took < Duration::from_secs(3),
        "the helper was killed: {took:?}"
    );
    assert!(matches!(end, PassEnd::Worked), "{end:?}");
    // What the pass had read was dropped, not written back.
    assert_eq!(v.cache_keys(), 0);
    assert_eq!(
        v.found("scripted", SearchScope::Files),
        Vec::<String>::new()
    );
    v.scan();
    let s = v.s().search_index_status(Some("en-US")).unwrap();
    assert_eq!((s.pdfs.done, s.pdfs.skipped_pages), (1, 0));
    drop(s);
    assert_eq!(v.found("zebra", SearchScope::Files), ["a.pdf p.3"]);
}

/// A pass whose file was written to the cache when `between` runs, before its pages reach the
/// index (delta1#1: they were written after the removal, and stayed).
fn keep_with(v: &Vault, between: fn(&Session)) {
    v.put("a.pdf", &fixtures::corpus("simple.pdf"));
    v.s().set_pdf_keep_hook(Box::new(between));
    v.pass_with(&scripted("real"));
}

#[test]
fn r_3_2_48_read_pdfs_again_between_a_files_cache_and_index_writes_keeps_no_page() {
    let v = Vault::new();
    keep_with(&v, |s| {
        s.read_pdfs_again().unwrap();
    });
    assert_eq!(v.cache_keys(), 0);
    assert_eq!(v.found("zebra", SearchScope::All), Vec::<String>::new());
    let s = v.s().search_index_status(Some("en-US")).unwrap();
    assert_eq!((s.pdfs.pages, s.pdfs.done), (0, 0));
    drop(s);
    v.scan();
    assert_eq!(v.found("zebra", SearchScope::All), ["a.pdf p.3"]);
}

#[test]
fn r_3_2_48_the_stamps_are_kept_whole() {
    use crate::pdf::cache::{DirStore, PathStamp, PathStamps};
    let dir = tempfile::tempdir().unwrap();
    let store = DirStore::new(dir.path().join("extract/v1"));
    assert_eq!(store.stamps(), PathStamps::new(), "never kept");
    let mut stamps = PathStamps::new();
    stamps.insert(
        "a.pdf".into(),
        PathStamp {
            len: 3,
            modified: "1:2:3:4".into(),
            hash: "ab".repeat(32),
        },
    );
    store.put_stamps(&stamps).unwrap();
    assert_eq!(store.stamps(), stamps);
    let left: Vec<String> = std::fs::read_dir(dir.path().join("extract/v1"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left, ["paths.json"], "no temporary file left");
}

#[test]
fn r_3_2_48_a_one_shot_status_hashes_what_it_does_not_know_on_request() {
    let v = Vault::new();
    // The file's modification time is an hour ahead, so its stamp stays unsettled (a stamp
    // settles two seconds after the file's last change, R-3.4.22) however long the steps take.
    // With a time of "now" it settled when the pass took over two seconds on a loaded machine
    // (seen 2026-12-08 at load 41), and the other session knew the file.
    let abs = v.dir.path().join("locked.pdf");
    std::fs::write(&abs, fixtures::corpus("encrypted-user.pdf")).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&abs)
        .unwrap()
        .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(3600))
        .unwrap();
    v.s().file_changed(&[vp("locked.pdf")]).unwrap();
    v.scan();
    // Another session on the same folder (a one-shot command), right after the pass: the stamp
    // was not settled when kept, and the index holds no page of an encrypted PDF.
    let fs = Arc::new(NativeFs::new(v.dir.path()));
    let other = Session::open("v1", fs, env()).unwrap();
    let before = other.search_index_status(Some("en-US")).unwrap();
    assert_eq!(before.pdfs.pending, 1, "unknown: pending, and nothing read");
    other.pdf_hash_unknown().unwrap();
    let after = other.search_index_status(Some("en-US")).unwrap();
    assert_eq!(after.pdfs.pending, 0);
    assert_eq!(
        after.pdfs.not_read[0].state,
        crate::pdf::PdfState::Encrypted
    );
}
