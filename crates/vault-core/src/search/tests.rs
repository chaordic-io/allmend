// SPDX-License-Identifier: AGPL-3.0-or-later
//! Ranked search through a session (R-3.2.29, R-3.3.76): ranking golden cases per language,
//! filters, the index on disk, and the properties. Each test names the rule it pins.

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests fail loudly by design

use std::sync::Arc;

use jiff::Timestamp;
use proptest::prelude::*;

use crate::history::Actor;
use crate::ids::SeededIdGen;
use crate::paths::VaultPath;
use crate::session::Session;
use crate::session::api::{HitKind, Op, SearchRequest, SearchResult, SearchScope, StatusChoice};
use crate::vault::{Fs, ManualClock, MemoryFs, NativeFs, VaultConfig, VaultEnv};

use super::language::Stemmer;
use super::plan::Plan;

const NOW: Timestamp = Timestamp::constant(1_795_600_000, 0); // 2026-11-25

fn vp(s: &str) -> VaultPath {
    VaultPath::new(s).unwrap()
}

fn env() -> VaultEnv {
    VaultEnv {
        clock: Arc::new(ManualClock::new(NOW)),
        id_gen: Box::new(SeededIdGen::new(7)),
    }
}

fn write(s: &mut Session, files: &[(&str, &str)]) {
    let ops: Vec<Op> = files
        .iter()
        .map(|(p, text)| Op::WriteNote {
            vault: "v1".into(),
            path: vp(p),
            expected: s.read_note(&vp(p)).ok().map(|d| d.hash),
            text: (*text).to_owned(),
        })
        .collect();
    s.apply_ops(&ops, &Actor::App).unwrap();
}

fn on<F: Fs + 'static>(fs: Arc<F>, files: &[(&str, &str)]) -> Session {
    let mut s = Session::init(
        "v1",
        fs,
        VaultConfig::new("Personal", "UTC"),
        &Actor::App,
        env(),
    )
    .unwrap();
    // The agent guide `init` writes would match many words; these tests search their own notes.
    s.vault().fs().remove(&vp("AGENTS.md")).unwrap();
    s.file_changed(&[vp("AGENTS.md")]).unwrap();
    write(&mut s, files);
    s
}

fn session(files: &[(&str, &str)]) -> Session {
    on(Arc::new(MemoryFs::new()), files)
}

fn find(s: &Session, text: &str, locale: &str) -> SearchResult {
    s.search(&SearchRequest {
        text: text.to_owned(),
        locale: Some(locale.to_owned()),
        limit: Some(100),
        ..SearchRequest::default()
    })
    .unwrap()
}

/// The hits as `path` for notes and `path#title` for tasks, best first.
fn hits(s: &Session, text: &str, locale: &str) -> Vec<String> {
    find(s, text, locale)
        .hits
        .into_iter()
        .map(|h| match h.kind {
            HitKind::Note => h.path.to_string(),
            HitKind::Task => format!("{}#{}", h.path, h.title),
            HitKind::File => format!("{} p.{}", h.path, h.page.unwrap_or(0)),
        })
        .collect()
}

#[test]
fn r_3_2_29_a_title_match_ranks_above_a_body_match() {
    let s = session(&[
        ("a.md", "# Groceries\n\nWe talk about the budget here.\n"),
        ("b.md", "# Budget\n\nNumbers.\n"),
        ("c.md", "# Other\n\nNothing at all.\n"),
    ]);
    assert_eq!(hits(&s, "budget", "en-US"), ["b.md", "a.md"]);
    // Headings rank above the body too.
    let s = session(&[
        ("a.md", "# A\n\nthe roadmap is long\n"),
        ("b.md", "# B\n\n## Roadmap\n\ntext\n"),
    ]);
    assert_eq!(hits(&s, "roadmap", "en-US"), ["b.md", "a.md"]);
}

#[test]
fn r_3_2_29_ties_are_in_path_order_and_a_note_before_its_tasks() {
    let s = session(&[("b.md", "# Same\n"), ("a.md", "# Same\n")]);
    assert_eq!(hits(&s, "same", "en-US"), ["a.md", "b.md"]);
}

#[test]
fn r_3_2_29_phrases_match_words_in_order() {
    let s = session(&[
        ("a.md", "# A\n\nthe next steps are clear\n"),
        ("b.md", "# B\n\nsteps first, next later\n"),
    ]);
    assert_eq!(hits(&s, "\"next steps\"", "en-US"), ["a.md"]);
    assert_eq!(hits(&s, "next steps", "en-US").len(), 2);
    let r = find(&s, "\"next steps\"", "en-US");
    assert_eq!(r.words, ["\"next steps\""]);
    let h = &r.hits[0];
    assert_eq!(&h.snippet[h.highlights[0].range()], "next steps");
}

#[test]
fn r_3_2_29_the_last_word_matches_as_a_prefix() {
    let s = session(&[("a.md", "# Quarterly planning\n"), ("b.md", "# Plants\n")]);
    // Search as you type: `plann` finds Planning; earlier words are not prefixes.
    assert_eq!(hits(&s, "plann", "en-US"), ["a.md"]);
    assert_eq!(hits(&s, "quart plan", "en-US"), Vec::<String>::new());
    assert_eq!(hits(&s, "quarterly pla", "en-US"), ["a.md"]);
}

#[test]
fn r_3_2_29_invoice_or_receipt_ranks_hits_with_either_word_and_highlights_them() {
    // R-3.2.29 (decision 2026-11-28-or-in-search-is-a-ranked-or-of-words): a ranked OR, with
    // stemming, and both words ranking above one.
    let s = session(&[
        ("a.md", "# Note a\n\nWe are invoicing the client.\n"),
        ("b.md", "# Note b\n\nThe receipts are filed.\n"),
        ("c.md", "# Note c\n\nNothing here.\n"),
        ("d.md", "# Note d\n\nAn invoice and its receipt.\n"),
    ]);
    let r = find(&s, "invoice or receipt", "en-US");
    assert_eq!(r.words, ["invoice", "receipt"]);
    assert_eq!(r.filter, None);
    let got: Vec<&str> = r.hits.iter().map(|h| h.path.as_str()).collect();
    assert_eq!(got[0], "d.md");
    let mut rest = got[1..].to_vec();
    rest.sort_unstable();
    assert_eq!(rest, ["a.md", "b.md"]);
    let marked = |path: &str| -> Vec<String> {
        let h = r.hits.iter().find(|h| h.path.as_str() == path).unwrap();
        h.highlights
            .iter()
            .map(|m| h.snippet[m.range()].to_owned())
            .collect()
    };
    assert_eq!(marked("a.md"), ["invoicing"]);
    assert_eq!(marked("b.md"), ["receipts"]);
    assert_eq!(marked("d.md"), ["invoice", "receipt"]);
}

#[test]
fn r_3_2_29_a_task_hit_is_not_marked_by_a_branch_held_only_through_its_note_s_path() {
    // R-3.2.29 (review finding vault-core-session): a task document is not indexed by the note's
    // path, so `(paid bill) or time` on a task in bill.md matches through `time` only and marks
    // only `time`, not `paid`.
    let s = session(&[(
        "bill.md",
        "# Bills

- [ ] paid on time
",
    )]);
    let r = find(&s, "(paid bill) or time", "en-US");
    let task = r
        .hits
        .iter()
        .find(|h| h.task.is_some())
        .expect("the task is a hit through `time`");
    let marked: Vec<&str> = task
        .highlights
        .iter()
        .map(|m| &task.snippet[m.range()])
        .collect();
    assert_eq!(marked, ["time"]);
}

#[test]
fn r_3_2_29_an_or_branch_held_through_the_title_or_tags_still_marks_its_body_words() {
    // R-3.2.29: the index matches a branch across the note's fields, so a branch whose `bill`
    // is only in the title (from the file name) or the frontmatter tags still marks `paid`.
    let s = session(&[
        ("Bill.md", "First line.\n\npaid on time\n"),
        (
            "t.md",
            "---\ntags: [bill]\n---\nFirst line.\n\npaid on time\n",
        ),
    ]);
    let r = find(&s, "(paid bill) or zebra", "en-US");
    let mut got: Vec<(&str, u32, Vec<&str>)> = r
        .hits
        .iter()
        .map(|h| {
            let marks = h.highlights.iter().map(|m| &h.snippet[m.range()]).collect();
            (h.path.as_str(), h.line, marks)
        })
        .collect();
    got.sort_unstable();
    assert_eq!(
        got,
        [("Bill.md", 3, vec!["paid"]), ("t.md", 6, vec!["paid"])]
    );
}

#[test]
fn r_3_2_29_invoice_or_r_while_typing_does_not_match_everything() {
    // R-3.2.29: the last word under `or` is a prefix of a word, not a substring filter.
    let s = session(&[
        ("a.md", "# Note a\n\ninvoice\n"),
        ("b.md", "# Note b\n\nreceipt\n"),
        ("c.md", "# Note c\n\nother text, nothing matching\n"),
    ]);
    let mut got = hits(&s, "invoice or r", "en-US");
    got.sort_unstable();
    assert_eq!(got, ["a.md", "b.md"]);
}

#[test]
fn r_3_2_29_invoice_or_receipt_in_parentheses_with_a_tag_filters_by_the_tag() {
    let s = session(&[
        ("a.md", "# Note a\n\n#work invoice\n"),
        ("b.md", "# Note b\n\n#home receipt\n"),
        ("c.md", "# Note c\n\n#work receipt\n"),
        ("d.md", "# Note d\n\n#work other\n"),
    ]);
    let r = find(&s, "(invoice or receipt) #work", "en-US");
    assert_eq!(r.filter.as_deref(), Some("#work"));
    let mut got: Vec<&str> = r.hits.iter().map(|h| h.path.as_str()).collect();
    got.sort_unstable();
    assert_eq!(got, ["a.md", "c.md"]);
    // Tags joined by `or` filter as in a view; so does an `or` mixing words with a tag
    // (R-3.2.29, assumed 2026-11-28, not confirmed): text as a view matches it, the tag.
    assert_eq!(
        hits(&s, "#home or #work", "en-US"),
        ["a.md", "b.md", "c.md", "d.md"]
    );
    let r = find(&s, "(invoice or #home)", "en-US");
    assert_eq!(r.filter.as_deref(), Some("invoice or #home"));
    assert_eq!(hits(&s, "(invoice or #home)", "en-US"), ["a.md", "b.md"]);
}

#[test]
fn r_3_2_29_the_web_build_matches_any_word_joined_by_or_as_a_prefix() {
    let s = session(&[
        ("a.md", "# Note a\n\ninvoices\n"),
        ("b.md", "# Note b\n\nreceipt\n"),
        ("c.md", "# Note c\n\nother\n"),
    ]);
    let docs = |text: &str| -> Vec<String> {
        let plan = Plan::new(text, &mut Stemmer::new(None), true);
        s.simple_candidates(&plan, false)
            .into_iter()
            .map(|(_, d)| d.path.to_string())
            .collect()
    };
    assert_eq!(docs("invoice or rec"), ["a.md", "b.md"]);
    assert_eq!(docs("note (invoice or rec)"), ["a.md", "b.md"]);
    assert_eq!(docs("(invoice or rec) zebra"), Vec::<String>::new());
}

#[test]
fn r_3_2_29_the_web_builds_titles_search_matches_or_in_titles_only() {
    // R-3.2.29: with `titles`, each branch of an `or` matches the note's title or path, never
    // its body or its tasks.
    let s = session(&[
        ("a.md", "# Planning\n\nnothing\n"),
        (
            "b.md",
            "# Other\n\nplanning and budget\n\n- [ ] budget review\n",
        ),
        ("c.md", "# Budget notes\n\nplain\n"),
        ("d.md", "# Unrelated\n\ntext\n"),
    ]);
    let docs = |text: &str| -> Vec<(String, Option<usize>)> {
        let plan = Plan::new(text, &mut Stemmer::new(None), true);
        s.simple_candidates(&plan, true)
            .into_iter()
            .map(|(_, d)| (d.path.to_string(), d.task))
            .collect()
    };
    assert_eq!(
        docs("pla or bud"),
        [("a.md".to_owned(), None), ("c.md".to_owned(), None)]
    );
    assert_eq!(docs("note (pla or bud)"), [("c.md".to_owned(), None)]);
    assert_eq!(docs("(pla or bud) zebra"), Vec::new());
}

#[test]
fn r_3_2_29_words_of_five_letters_match_at_one_edit() {
    let s = session(&[("a.md", "# Meeting notes\n"), ("b.md", "# Cats\n")]);
    assert_eq!(hits(&s, "meetnig x", "en-US"), Vec::<String>::new());
    assert_eq!(hits(&s, "metting notes", "en-US"), ["a.md"]);
    // Four letters: exact (or a prefix, last), never fuzzy.
    assert_eq!(hits(&s, "cast notes", "en-US"), Vec::<String>::new());
}

#[test]
fn r_3_2_29_words_are_stemmed_in_the_ui_language() {
    // English.
    let s = session(&[("a.md", "# Gardening\n\nShe walked to the gardens.\n")]);
    assert_eq!(hits(&s, "walks garden", "en-GB"), ["a.md"]);
    // German, also for de-CH.
    let s = session(&[("a.md", "# Häuser\n\nDie Gärten der Häuser.\n")]);
    assert_eq!(hits(&s, "haus x", "de-DE"), Vec::<String>::new());
    assert_eq!(hits(&s, "Gärten Haus", "de-CH"), ["a.md"]);
    // French.
    let s = session(&[("a.md", "# Réunions\n\nLes réunions des projets.\n")]);
    assert_eq!(hits(&s, "réunion projet", "fr-FR"), ["a.md"]);
    // Swedish.
    let s = session(&[("a.md", "# Möten\n\nVi hade många möten med kunderna.\n")]);
    assert_eq!(hits(&s, "kunder möte", "sv"), ["a.md"]);
    // A language without a stemmer matches unstemmed.
    let s = session(&[("a.md", "# Gardens\n")]);
    assert_eq!(hits(&s, "garden x", "ja-JP"), Vec::<String>::new());
    assert_eq!(hits(&s, "gardens", "ja-JP"), ["a.md"]);
}

#[test]
fn r_3_2_29_hits_carry_kind_line_title_snippet_and_score() {
    let s = session(&[(
        "p.md",
        "---\ntags: [work]\n---\n# Plan\n\nIntro.\n\nThe invoice is late.\n\n- [ ] Send invoice @p(high)\n  to the client\n",
    )]);
    let r = find(&s, "invoice", "en-US");
    assert_eq!(r.total, 2);
    let note = r.hits.iter().find(|h| h.kind == HitKind::Note).unwrap();
    assert_eq!((note.title.as_str(), note.line), ("Plan", 8));
    assert_eq!(&note.snippet[note.highlights[0].range()], "invoice");
    assert!(note.score > 0.0 && note.task.is_none());
    let task = r.hits.iter().find(|h| h.kind == HitKind::Task).unwrap();
    assert_eq!((task.title.as_str(), task.line), ("Send invoice", 10));
    assert_eq!(task.snippet, "Send invoice to the client");
    assert_eq!(
        task.task.as_ref().unwrap().priority,
        Some(crate::model::Priority::High)
    );
    // Kinds, and the limit with the total before it.
    let notes = s
        .search(&SearchRequest {
            text: "invoice".into(),
            kind: SearchScope::Tasks,
            limit: Some(0),
            ..SearchRequest::default()
        })
        .unwrap();
    assert_eq!((notes.total, notes.hits.len()), (1, 0));
    // The title's heading is the first line with the word.
    let r = find(&s, "plan", "en-US");
    assert_eq!(r.hits[0].line, 4);
    assert!(r.hits[0].snippet.starts_with("# Plan"));
    // A match in the path only: line 1, the body's start as the snippet.
    let mut s = s;
    write(&mut s, &[("zebras/x.md", "# X\n\nbody\n")]);
    let r = find(&s, "zebras", "en-US");
    assert_eq!((r.hits[0].line, r.hits[0].highlights.len()), (1, 0));
    assert_eq!(r.hits[0].snippet, "# X body");
    // Nothing typed: nothing found.
    assert_eq!(find(&s, "  ", "en-US").hits, vec![]);
}

#[test]
fn r_3_2_29_query_terms_filter_the_hits() {
    let s = session(&[
        (
            "work/a.md",
            "# Invoices\n\n#work\n\n- [ ] Pay invoice @due(2026-11-26) #work\n- [x] Old invoice @done(2026-11-01)\n- [ ] Invoice someone #home\n",
        ),
        ("home/b.md", "# Invoice ideas\n\n#home\n"),
    ]);
    let r = find(&s, "invoice #work", "en-US");
    assert_eq!(r.filter.as_deref(), Some("#work"));
    assert_eq!(r.words, ["invoice"]);
    let got: Vec<String> = r
        .hits
        .iter()
        .map(|h| format!("{}#{}", h.path, h.title))
        .collect();
    assert_eq!(got, ["work/a.md#Invoices", "work/a.md#Pay invoice #work"]);
    // A term only tasks have leaves the notes out.
    assert_eq!(
        hits(&s, "invoice due:tomorrow", "en-US"),
        ["work/a.md#Pay invoice #work"]
    );
    assert_eq!(
        hits(&s, "invoice is:done", "en-US"),
        ["work/a.md#Old invoice"]
    );
    assert_eq!(hits(&s, "invoice -#work in:home", "en-US"), ["home/b.md"]);
    // A filter alone lists what it matches, in path order; a note carries its tasks' tags.
    assert_eq!(
        hits(&s, "#home", "en-US"),
        ["home/b.md", "work/a.md", "work/a.md#Invoice someone #home"]
    );
    // The status choice (To do · Done · All); a status term in the text wins.
    let with = |text: &str, status| {
        s.search(&SearchRequest {
            text: text.into(),
            kind: SearchScope::Tasks,
            status: Some(status),
            ..SearchRequest::default()
        })
        .unwrap()
        .hits
        .len()
    };
    assert_eq!(with("invoice", StatusChoice::Open), 2);
    assert_eq!(with("invoice", StatusChoice::Done), 1);
    assert_eq!(with("invoice", StatusChoice::All), 3);
    assert_eq!(with("invoice is:done", StatusChoice::Open), 1);
    // Folder and project.
    let folder = s
        .search(&SearchRequest {
            text: "invoice".into(),
            folder: Some("home".into()),
            ..SearchRequest::default()
        })
        .unwrap();
    assert_eq!(folder.total, 1);
}

#[test]
fn r_3_2_29_projects_filter_notes_and_tasks() {
    let s = session(&[
        (
            "web/index.md",
            "---\ntype: project\nkey: web\n---\n# Website\n\nlaunch plan\n",
        ),
        (
            "web/sub/index.md",
            "---\ntype: project\nkey: sub\n---\n# Sub\n\n- [ ] launch sub\n",
        ),
        ("other.md", "# Other\n\nlaunch elsewhere\n"),
    ]);
    let r = s
        .search(&SearchRequest {
            text: "launch".into(),
            project: Some("web".into()),
            ..SearchRequest::default()
        })
        .unwrap();
    let mut got: Vec<String> = r.hits.iter().map(|h| h.path.to_string()).collect();
    got.sort();
    got.dedup();
    assert_eq!(got, ["web/index.md", "web/sub/index.md"]);
    assert_eq!(hits(&s, "launch project:none", "en-US"), ["other.md"]);
    assert_eq!(
        hits(&s, "launch links:Website", "en-US"),
        Vec::<String>::new()
    );
}

#[test]
fn r_3_2_29_links_finds_the_notes_that_link_in_their_body_or_a_task() {
    // R-3.2.12 on notes: a note links to a project by its title, path or file stem, in its body
    // or in one of its tasks (every link in the note counts).
    let s = session(&[
        (
            "web/index.md",
            "---\ntype: project\nkey: web\n---\n# Website\n\nthe site\n",
        ),
        ("body.md", "# Body\n\nlaunch notes, see [[Website]]\n"),
        (
            "task.md",
            "# Task\n\nlaunch list\n\n- [ ] ship [[web/index]]\n",
        ),
        ("none.md", "# None\n\nlaunch without a link\n"),
    ]);
    let notes = |text: &str| {
        let mut got: Vec<String> = s
            .search(&SearchRequest {
                text: text.to_owned(),
                kind: SearchScope::Notes,
                locale: Some("en-US".into()),
                ..SearchRequest::default()
            })
            .unwrap()
            .hits
            .into_iter()
            .map(|h| h.path.to_string())
            .collect();
        got.sort();
        got
    };
    for name in ["Website", "web/index", "index.md"] {
        assert_eq!(
            notes(&format!("launch links:{name}")),
            ["body.md", "task.md"],
            "links:{name}"
        );
    }
}

#[test]
fn r_3_6_54_quick_open_searches_titles_and_paths_only() {
    let s = session(&[
        ("projects/alpha.md", "# Roadmap\n\nmentions beta\n"),
        ("beta.md", "# Beta\n\n- [ ] beta task\n"),
    ]);
    let quick = |text: &str| -> Vec<String> {
        s.search(&SearchRequest {
            text: text.into(),
            kind: SearchScope::Notes,
            titles: true,
            ..SearchRequest::default()
        })
        .unwrap()
        .hits
        .into_iter()
        .map(|h| h.path.to_string())
        .collect()
    };
    assert_eq!(quick("beta"), ["beta.md"]);
    assert_eq!(quick("alph"), ["projects/alpha.md"]);
    assert_eq!(quick("road"), ["projects/alpha.md"]);
}

#[test]
fn r_3_2_29_the_index_follows_every_change() {
    let mut s = session(&[("a.md", "# Apples\n")]);
    assert_eq!(hits(&s, "apples", "en-US"), ["a.md"]);
    write(&mut s, &[("a.md", "# Pears\n")]);
    assert_eq!(hits(&s, "apples", "en-US"), Vec::<String>::new());
    assert_eq!(hits(&s, "pears", "en-US"), ["a.md"]);
    // A change outside the session, taken in by the watcher's path.
    s.vault()
        .fs()
        .write_atomic(&vp("b.md"), b"# Pears too\n")
        .unwrap();
    s.file_changed(&[vp("b.md")]).unwrap();
    assert_eq!(hits(&s, "pears", "en-US"), ["a.md", "b.md"]);
    s.vault().fs().remove(&vp("a.md")).unwrap();
    s.file_changed(&[vp("a.md")]).unwrap();
    assert_eq!(hits(&s, "pears", "en-US"), ["b.md"]);
    // A new language builds an index of its own.
    assert_eq!(
        s.search_index_status(Some("de-DE")).unwrap().language,
        "german"
    );
}

#[test]
fn r_3_2_29_notes_under_allmend_are_never_found() {
    let mut s = session(&[]);
    s.vault()
        .fs()
        .write_atomic(
            &vp(".allmend/templates/Meeting.md"),
            b"# Meeting template\n",
        )
        .unwrap();
    s.file_changed(&[vp(".allmend/templates/Meeting.md")])
        .unwrap();
    assert!(s.note(&vp(".allmend/templates/Meeting.md")).is_some());
    assert_eq!(hits(&s, "meeting", "en-US"), Vec::<String>::new());
    assert_eq!(hits(&s, "is:open", "en-US"), Vec::<String>::new());
    let _ = &mut s;
}

#[test]
fn r_3_3_76_index_status_and_rebuild() {
    let dir = tempfile::tempdir().unwrap();
    let fs = Arc::new(NativeFs::new(dir.path()));
    let s = on(fs, &[("a.md", "# A\n\n- [ ] one\n- [ ] two\n")]);
    let status = s.search_index_status(Some("en-US")).unwrap();
    assert_eq!(status.storage, "disk");
    assert_eq!(status.language, "english");
    // `allmend init` writes the Inbox and three views; a.md has two tasks.
    assert_eq!(status.notes, s.notes().count());
    assert_eq!(status.tasks, 2);
    assert!(status.bytes > 0);
    assert!(status.updated.is_some());
    assert!(
        dir.path()
            .join(".allmend/local/search")
            .join(current_english())
            .is_dir()
    );
    let rebuilt = s.rebuild_search_index(Some("en-US")).unwrap();
    assert_eq!((rebuilt.notes, rebuilt.tasks), (status.notes, 2));
    assert_eq!(hits(&s, "two", "en-US"), ["a.md#two", "a.md"]);
}

#[cfg(unix)]
#[test]
fn r_3_2_29_a_linked_search_folder_keeps_the_index_in_memory() {
    // R-3.2.29: the index is written, reset and cleaned up only inside `.allmend/local/`; a
    // symbolic link at `search/` or at the index's own folder is never written or deleted
    // through.
    let (current, old) = (current_english(), old_english());
    for linked in ["search".to_owned(), format!("search/{current}")] {
        let outside = tempfile::tempdir().unwrap();
        // What a reset or the clean-up of old versions would delete, were the link followed.
        std::fs::create_dir_all(outside.path().join(&current).join("keep")).unwrap();
        std::fs::create_dir_all(outside.path().join(&old).join("keep")).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join(".allmend/local").join(&linked);
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(outside.path(), &link).unwrap();
        let s = on(
            Arc::new(NativeFs::new(dir.path())),
            &[("a.md", "# Apples\n")],
        );
        assert_eq!(hits(&s, "apples", "en-US"), ["a.md"], "{linked}");
        let status = s.search_index_status(Some("en-US")).unwrap();
        assert_eq!(status.storage, "memory", "{linked}");
        let mut left: Vec<String> = std::fs::read_dir(outside.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, [old.clone(), current.clone()], "{linked}");
        for v in [&old, &current] {
            let held: Vec<_> = std::fs::read_dir(outside.path().join(v)).unwrap().collect();
            assert_eq!(held.len(), 1, "{linked}: {v}");
        }
    }
}

#[test]
fn r_3_3_76_rebuild_in_a_fresh_session_throws_the_disk_index_away() {
    use super::NoteText;
    use super::engine::Engine;
    use super::language::Lang;
    let dir = tempfile::tempdir().unwrap();
    let (local, hash) = {
        let s = on(
            Arc::new(NativeFs::new(dir.path())),
            &[("a.md", "# Apples\n")],
        );
        assert_eq!(hits(&s, "apples", "en-US"), ["a.md"]);
        let hash = s.read_note(&vp("a.md")).unwrap().hash.to_hex();
        (s.vault().fs().local_dir().unwrap(), hash)
    };
    // A disk index that reads back fine but holds a document no build of today would write
    // for a.md, under a.md's current hash, so catching up keeps it.
    {
        let mut engine = Engine::open(Some(&local), Lang::for_locale("en-US")).unwrap();
        let path = vp("a.md");
        // It holds a.md under this hash, so it is dropped first for the upsert to write.
        engine.remove(&path);
        engine
            .upsert(&NoteText {
                path: &path,
                hash,
                title: "Zebra",
                headings: Vec::new(),
                tags: Vec::new(),
                body: "zebra",
                body_line: 1,
                tasks: Vec::new(),
            })
            .unwrap();
        engine.commit(NOW).unwrap();
    }
    // `allmend index rebuild` opens a fresh session for the command.
    let s = Session::open("v1", Arc::new(NativeFs::new(dir.path())), env()).unwrap();
    assert_eq!(
        hits(&s, "zebra", "en-US"),
        ["a.md"],
        "the stale document is there"
    );
    drop(s);
    let s = Session::open("v1", Arc::new(NativeFs::new(dir.path())), env()).unwrap();
    let rebuilt = s.rebuild_search_index(Some("en-US")).unwrap();
    assert_eq!(rebuilt.storage, "disk");
    assert_eq!(rebuilt.notes, s.notes().count());
    assert_eq!(hits(&s, "zebra", "en-US"), Vec::<String>::new());
    assert_eq!(hits(&s, "apples", "en-US"), ["a.md"]);
    drop(s);
    // And it stays rebuilt on disk.
    let s = Session::open("v1", Arc::new(NativeFs::new(dir.path())), env()).unwrap();
    assert_eq!(hits(&s, "zebra", "en-US"), Vec::<String>::new());
}

#[test]
fn r_3_2_29_a_renamed_or_moved_note_leaves_the_index_under_its_old_path() {
    let mut s = session(&[("a.md", "# Apples\n\n- [ ] peel\n")]);
    let before = s.search_index_status(Some("en-US")).unwrap();
    assert_eq!(hits(&s, "apples", "en-US"), ["a.md"]);
    s.apply_ops(
        &[Op::RenameNote {
            path: vp("a.md"),
            to: vp("b.md"),
        }],
        &Actor::App,
    )
    .unwrap();
    s.apply_ops(
        &[Op::MoveNote {
            path: vp("b.md"),
            folder: "fruit".into(),
        }],
        &Actor::App,
    )
    .unwrap();
    let after = s.search_index_status(Some("en-US")).unwrap();
    assert_eq!((after.notes, after.tasks), (before.notes, before.tasks));
    assert_eq!(after.notes, s.notes().count());
    assert_eq!(hits(&s, "apples", "en-US"), ["fruit/b.md"]);
}

#[test]
fn r_3_2_29_the_disk_index_is_read_back_and_caught_up() {
    let dir = tempfile::tempdir().unwrap();
    {
        let s = on(
            Arc::new(NativeFs::new(dir.path())),
            &[("a.md", "# Apples\n"), ("b.md", "# Bananas\n")],
        );
        assert_eq!(hits(&s, "apples", "en-US"), ["a.md"]);
    }
    // Changed while no session had it open.
    std::fs::write(dir.path().join("a.md"), "# Cherries\n").unwrap();
    std::fs::remove_file(dir.path().join("b.md")).unwrap();
    std::fs::write(dir.path().join("c.md"), "# Apples again\n").unwrap();
    let s = Session::open("v1", Arc::new(NativeFs::new(dir.path())), env()).unwrap();
    assert_eq!(hits(&s, "apples", "en-US"), ["c.md"]);
    assert_eq!(hits(&s, "cherries", "en-US"), ["a.md"]);
    assert_eq!(hits(&s, "bananas", "en-US"), Vec::<String>::new());
    // While this session writes it, a second one keeps its index in memory.
    let other = Session::open("v1", Arc::new(NativeFs::new(dir.path())), env()).unwrap();
    assert_eq!(
        other.search_index_status(Some("en-US")).unwrap().storage,
        "memory"
    );
    assert_eq!(hits(&other, "apples", "en-US"), ["c.md"]);
}

#[test]
fn r_3_3_76_a_current_disk_index_reports_its_last_update_in_a_new_session() {
    // R-3.3.76: `index status` gives the index's last update, also from a process that found
    // it current and changed nothing (each CLI call is one).
    let dir = tempfile::tempdir().unwrap();
    let built = {
        let s = on(
            Arc::new(NativeFs::new(dir.path())),
            &[("a.md", "# Apples\n")],
        );
        s.rebuild_search_index(Some("en-US")).unwrap().updated
    };
    assert_eq!(built.as_deref(), Some(NOW.to_string().as_str()));
    let s = Session::open("v1", Arc::new(NativeFs::new(dir.path())), env()).unwrap();
    let status = s.search_index_status(Some("en-US")).unwrap();
    assert_eq!(status.storage, "disk");
    assert_eq!(status.updated, built);
}

#[test]
fn r_3_2_29_an_unusable_index_is_rebuilt_and_old_versions_removed() {
    let dir = tempfile::tempdir().unwrap();
    let search = dir.path().join(".allmend/local/search");
    std::fs::create_dir_all(search.join(current_english())).unwrap();
    std::fs::write(search.join(current_english()).join("meta.json"), "not json").unwrap();
    std::fs::create_dir_all(search.join(old_english())).unwrap();
    let s = on(
        Arc::new(NativeFs::new(dir.path())),
        &[("a.md", "# Apples\n")],
    );
    assert_eq!(hits(&s, "apples", "en-US"), ["a.md"]);
    assert_eq!(s.search_index_status(None).unwrap().storage, "disk");
    assert!(!search.join(old_english()).exists());
}

/// The English index's folder at the current schema version (raised when the analysis changes,
/// R-3.2.29), and at the one before.
fn current_english() -> String {
    format!("v{}-english", super::engine::SCHEMA_VERSION)
}

fn old_english() -> String {
    format!("v{}-english", super::engine::SCHEMA_VERSION - 1)
}

#[test]
fn r_3_2_29_the_folding_change_raised_the_schema_version() {
    // `fold` (the index's `normalise`) now runs NFC again after lower case, so an index written
    // with the earlier folding holds other terms for `İ` before a combining mark: version 2
    // makes every device rebuild it.
    const { assert!(super::engine::SCHEMA_VERSION >= 2) };
    let dir = tempfile::tempdir().unwrap();
    let search = dir.path().join(".allmend/local/search");
    std::fs::create_dir_all(search.join("v1-english")).unwrap();
    let s = on(
        Arc::new(NativeFs::new(dir.path())),
        &[("a.md", "# Apples\n")],
    );
    assert_eq!(hits(&s, "apples", "en-US"), ["a.md"]);
    assert!(
        !search.join("v1-english").exists(),
        "the v1 index is dropped"
    );
}

#[test]
fn r_3_2_29_the_session_locale_is_the_default() {
    let s = session(&[("a.md", "# Häuser\n")]).with_search_locale("de-CH");
    assert_eq!(s.search_index_status(None).unwrap().language, "german");
    assert_eq!(
        s.search(&SearchRequest {
            text: "haus".into(),
            ..SearchRequest::default()
        })
        .unwrap()
        .total,
        1
    );
    let s = session(&[]);
    assert_eq!(s.search_index_status(None).unwrap().language, "english");
}

#[test]
fn r_3_2_29_the_web_build_matches_as_the_suggestion_search() {
    // The web build's candidates (R-3.2.29, R-3.2.24): every word a prefix, path order.
    let s = session(&[
        ("b.md", "# Planning\n\n- [ ] plan it\n"),
        ("a.md", "# Other\n\nplanned\n"),
        ("c.md", "# Zebra\n"),
    ]);
    let plan = Plan::new("pla", &mut Stemmer::new(None), true);
    let got: Vec<(String, Option<usize>)> = s
        .simple_candidates(&plan, false)
        .into_iter()
        .filter(|(_, d)| d.path.as_str() != "AGENTS.md")
        .map(|(_, d)| (d.path.to_string(), d.task))
        .collect();
    assert_eq!(
        got,
        [
            ("a.md".into(), None),
            ("b.md".into(), None),
            ("b.md".into(), Some(0))
        ]
    );
    let titles = s.simple_candidates(&plan, true);
    assert_eq!(titles.len(), 1);
    let all = s.simple_candidates(&Plan::new("", &mut Stemmer::new(None), true), true);
    assert_eq!(all.len(), s.notes().count());
}

#[test]
fn r_3_2_29_vaults_merge_by_score() {
    let a = session(&[("a.md", "# Budget\n\nbudget budget\n")]);
    let b = session(&[("b.md", "# Other\n\nbudget\n")]);
    let ra = find(&a, "budget", "en-US");
    let rb = find(&b, "budget", "en-US");
    let merged = crate::session::merge::search_results([rb, ra], Some(1));
    assert_eq!(merged.total, 2);
    assert_eq!(merged.hits.len(), 1);
    assert_eq!(merged.hits[0].path.as_str(), "a.md");
    assert_eq!(merged.words, ["budget"]);
}

/// R-3.2.29 with R-3.2.28's sizes: a search answers in under 50 ms in a release build, and a
/// rebuild takes under 30 s. Too slow for a debug build, it runs in the gate's release run
/// (`make scale`). The bound is the code's: each search is timed warm, its first run reported
/// (SPEC R-3.2.29; `test_support::bench`).
#[test]
#[ignore = "release-build benchmark: `make scale`"]
fn scale_r_3_2_29_search_is_fast_at_ten_thousand_notes() {
    use std::fmt::Write as _;
    use std::time::{Duration, Instant};
    let fs = Arc::new(MemoryFs::new());
    let mut s = Session::init(
        "v1",
        fs.clone(),
        VaultConfig::new("Personal", "UTC"),
        &Actor::App,
        env(),
    )
    .unwrap();
    for i in 0..10_000 {
        let mut text = format!(
            "# Note {i}\n\nSome text about topic{} and [[Note {}]], with planning, budgets and meetings.\n\n## Tasks\n",
            i % 100,
            (i * 7) % 10_000
        );
        for k in 0..5 {
            let _ = writeln!(
                text,
                "- [ ] Task {i}-{k} review invoice{k} #tag{k} @due(2026-12-{:02})",
                1 + (i + k) % 28
            );
        }
        fs.write_atomic(
            &vp(&format!("notes/{:02}/n{i}.md", i % 50)),
            text.as_bytes(),
        )
        .unwrap();
    }
    s.reload().unwrap();
    let start = Instant::now();
    let status = s.rebuild_search_index(Some("en-US")).unwrap();
    let rebuild = start.elapsed();
    assert!(
        status.notes >= 10_000 && status.tasks == 50_000,
        "{status:?}"
    );
    test_support::bench::within("search index rebuild", rebuild, Duration::from_secs(30));
    // The bound is on the warm run (`test_support::bench`): a first run can wait on the machine,
    // not the code (the binary's pages read back from disk), and answers the same.
    let t = test_support::bench::first_and_warm(
        "search",
        &[
            "topic42",
            "planning budget",
            "invoice3 #tag3",
            "meetin",
            "\"review invoice1\"",
            // The first keystrokes of search as you type, the broadest prefixes, and a filter only.
            "p",
            "pl",
            "#tag1",
        ],
        |text| {
            let r = find(&s, text, "en-US");
            assert!(r.total > 0, "{text}");
            let first = r.hits.first().map(|h| (h.path.to_string(), h.line));
            (r.total, r.hits.len(), first)
        },
    );
    test_support::bench::within("search (warm)", t.warm, Duration::from_millis(50));
    eprintln!("perf: search index rebuild {rebuild:?}, worst search {t:?}");
}

/// One edit of the property below: write a note (from a small pool of texts) or remove it.
#[derive(Debug, Clone)]
enum Edit {
    Write(usize, usize),
    Remove(usize),
}

const NOTE_PATHS: &[&str] = &["a.md", "b/c.md", "b/d.md", ".allmend/templates/t.md"];
const TEXTS: &[&str] = &[
    "# Apples\n\nplanning the harvest\n",
    "# Pears\n\n- [ ] pick apples #fruit\n- [x] planned\n",
    "---\ntags: [fruit]\n---\n# Basket\n\napple pear plan\n",
    "",
    "# Meeting\n\n## Apples\n\n- [ ] plan meeting\n  with the growers\n",
];

fn edits() -> impl Strategy<Value = Vec<Edit>> {
    prop::collection::vec(
        prop_oneof![
            (0..NOTE_PATHS.len(), 0..TEXTS.len()).prop_map(|(p, t)| Edit::Write(p, t)),
            (0..NOTE_PATHS.len()).prop_map(Edit::Remove),
        ],
        0..12,
    )
}

/// Each query's hits, sorted: deleted documents still count in BM25's statistics until
/// Tantivy merges them away, so scores (not the hits) may differ from a fresh index's.
/// A hit as the property compares it: path, task line, line, snippet.
type Seen = (String, Option<u32>, u32, String);

fn answers(s: &Session) -> Vec<Vec<Seen>> {
    [
        "apple",
        "plan",
        "\"pick apples\"",
        "#fruit",
        "growers",
        "meting x",
    ]
    .iter()
    .map(|q| {
        find(s, q, "en-US")
            .hits
            .into_iter()
            .map(|h| {
                (
                    h.path.to_string(),
                    h.task.map(|t| t.line),
                    h.line,
                    h.snippet,
                )
            })
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect()
    })
    .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// R-3.2.29: after any sequence of edits the index answers as one built fresh from the same
    /// files, and never with a note under `.allmend/`.
    #[test]
    fn the_index_after_any_edits_equals_a_fresh_one(edits in edits()) {
        let mut s = session(&[]);
        // The index exists from the start, so every edit goes through its updates.
        let _ = find(&s, "warm", "en-US");
        for e in &edits {
            match *e {
                Edit::Write(p, t) => {
                    s.vault().fs().write_atomic(&vp(NOTE_PATHS[p]), TEXTS[t].as_bytes()).unwrap();
                    s.file_changed(&[vp(NOTE_PATHS[p])]).unwrap();
                }
                Edit::Remove(p) => {
                    let _ = s.vault().fs().remove(&vp(NOTE_PATHS[p]));
                    s.file_changed(&[vp(NOTE_PATHS[p])]).unwrap();
                }
            }
            for answer in answers(&s) {
                prop_assert!(answer.iter().all(|(p, ..)| !p.starts_with(".allmend/")));
            }
        }
        let incremental = answers(&s);
        let fresh = s.rebuild_search_index(Some("en-US")).unwrap();
        prop_assert_eq!(fresh.storage.as_str(), "memory");
        prop_assert_eq!(answers(&s), incremental);
    }

    /// R-3.2.29: words joined by `or` find the union of what each word finds alone, in the
    /// ranked search and in the web build's.
    #[test]
    fn an_or_of_words_returns_the_union_of_each_words_hits(
        notes in prop::collection::vec(prop::collection::vec(0..OR_WORDS.len(), 0..4), 1..6),
        query in prop::collection::vec(0..OR_WORDS.len(), 1..4),
    ) {
        let files: Vec<(String, String)> = notes
            .iter()
            .enumerate()
            .map(|(i, ws)| {
                let text: Vec<&str> = ws.iter().map(|&w| OR_WORDS[w]).collect();
                (format!("n{i}.md"), format!("# N\n\n{}\n\n- [ ] {}\n", text.join(" "), text.join(" ")))
            })
            .collect();
        let s = session_of(&files);
        let words: Vec<&str> = query.iter().map(|&w| OR_WORDS[w]).collect();
        let set = |text: &str| -> std::collections::BTreeSet<String> {
            hits(&s, text, "en-US").into_iter().collect()
        };
        let simple = |text: &str| -> std::collections::BTreeSet<(String, Option<usize>)> {
            let plan = Plan::new(text, &mut Stemmer::new(None), true);
            s.simple_candidates(&plan, false)
                .into_iter()
                .map(|(_, d)| (d.path.to_string(), d.task))
                .collect()
        };
        let joined = words.join(" or ");
        let union: std::collections::BTreeSet<String> =
            words.iter().flat_map(|w| set(w)).collect();
        prop_assert_eq!(set(&joined), union);
        let union: std::collections::BTreeSet<(String, Option<usize>)> =
            words.iter().flat_map(|w| simple(w)).collect();
        prop_assert_eq!(simple(&joined), union);
    }
}

/// A session over `files` (path, text).
fn session_of(files: &[(String, String)]) -> Session {
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(p, t)| (p.as_str(), t.as_str()))
        .collect();
    session(&refs)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// R-3.2.29: a `#tag` beside a word finds what the word finds alone, in the same order with
    /// the same scores, less the notes and tasks without the tag (the filter runs before the
    /// ranking's sort and looks each note's tasks up once; both must keep this).
    #[test]
    fn a_tag_filter_keeps_the_words_hits_that_have_the_tag_in_rank_order(
        notes in prop::collection::vec(
            prop::collection::vec((0..OR_WORDS.len(), 0..FILTER_TAGS.len(), any::<bool>()), 1..5),
            1..6,
        ),
        word in 0..OR_WORDS.len(),
        tag in 0..FILTER_TAGS.len(),
    ) {
        use std::fmt::Write as _;
        let files: Vec<(String, String)> = notes
            .iter()
            .enumerate()
            .map(|(i, tasks)| {
                let mut text = format!("# N{i}\n\n{}\n\n", OR_WORDS[(i + 1) % OR_WORDS.len()]);
                for &(w, t, done) in tasks {
                    let mark = if done { 'x' } else { ' ' };
                    let _ = writeln!(text, "- [{mark}] {} {}", OR_WORDS[w], FILTER_TAGS[t]);
                }
                (format!("d{}/n{i}.md", i % 2), text)
            })
            .collect();
        let s = session_of(&files);
        let wanted = FILTER_TAGS[tag].trim_start_matches('#');
        let shape = |r: SearchResult| -> Vec<(String, HitKind, u32, u32)> {
            r.hits
                .into_iter()
                .map(|h| (h.path.to_string(), h.kind, h.line, h.score.to_bits()))
                .collect()
        };
        let has = |tags: &[String]| {
            tags.iter().any(|t| crate::query::eval::tag_matches(t.trim_start_matches('#'), wanted))
        };
        let words = find(&s, OR_WORDS[word], "en-US");
        let expected: Vec<_> = shape(SearchResult {
            hits: words
                .hits
                .into_iter()
                .filter(|h| match &h.task {
                    Some(row) => has(&row.tags),
                    None => s.index().note(&h.path).is_some_and(|n| has(&n.tags)),
                })
                .collect(),
            ..SearchResult::default()
        });
        let filtered = find(&s, &format!("{} {}", OR_WORDS[word], FILTER_TAGS[tag]), "en-US");
        prop_assert_eq!(filtered.total, expected.len());
        prop_assert_eq!(shape(filtered), expected);
    }
}

/// Tags for the filter property: nested and not, in two letter cases.
const FILTER_TAGS: [&str; 4] = ["#fruit", "#fruit/red", "#Fruit", "#veg"];

/// Words none of which starts another or is one edit from it, so each matches alone as it
/// matches under `or` (where only the last word is a prefix).
const OR_WORDS: [&str; 5] = ["apple", "berry", "cherry", "lemon", "fig"];

#[test]
fn r_3_1_77_a_procedures_steps_are_no_task_hits_until_it_is_unmarked() {
    // R-3.1.77: a procedure's steps are no tasks in ranked search, the note is still found;
    // unmarking the note brings its steps back as task hits, marking it takes them out again.
    // The marking is in the note's own text, so its content hash covers it.
    let mut s = session(&[(
        "Hand-over.md",
        "---\ntype: procedure\n---\n# Hand-over\n\n- [ ] Book the venue\n",
    )]);
    let hits = |s: &Session| -> (usize, usize) {
        let count = |kind| {
            s.search(&SearchRequest {
                text: "venue".into(),
                kind,
                limit: Some(10),
                ..SearchRequest::default()
            })
            .unwrap()
            .total
        };
        (count(SearchScope::Tasks), count(SearchScope::Notes))
    };
    assert_eq!(
        hits(&s),
        (0, 1),
        "a procedure's step is no task, its note is found"
    );
    let note = vp("Hand-over.md");
    s.apply_ops(&[Op::UnmarkProcedure { note: note.clone() }], &Actor::App)
        .unwrap();
    assert_eq!(hits(&s).0, 1, "unmarked: its step is a task hit");
    s.apply_ops(&[Op::MarkProcedure { note }], &Actor::App)
        .unwrap();
    assert_eq!(hits(&s), (0, 1), "marked again: its step is gone");
}

#[test]
fn r_3_1_75_a_new_templates_folder_reaches_ranked_search() {
    // Regression: a note that stopped being a template when `templates` changed kept its tasks
    // out of ranked search until a rebuild, its text being unchanged.
    let mut s = session(&[("templates/T.md", "# T\n\n- [ ] Book the venue\n")]);
    let tasks = |s: &Session| {
        s.search(&SearchRequest {
            text: "venue".into(),
            kind: SearchScope::Tasks,
            limit: Some(10),
            ..SearchRequest::default()
        })
        .unwrap()
        .total
    };
    assert_eq!(tasks(&s), 0, "a template's task is no task");
    let config = vp(".allmend/config.toml");
    let text = String::from_utf8(s.vault().fs().read(&config).unwrap().unwrap()).unwrap();
    // At the top: a key after a `[table]` header would belong to that table.
    s.vault()
        .fs()
        .write_atomic(
            &config,
            format!("templates = \"Blueprints\"\n{text}").as_bytes(),
        )
        .unwrap();
    s.refresh().unwrap();
    assert_eq!(tasks(&s), 1, "no longer a template: its task is found");
}
