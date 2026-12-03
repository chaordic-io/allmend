// SPDX-License-Identifier: AGPL-3.0-or-later
//! Golden tests: every note in `golden/` is parsed and its JSON compared with the reviewed
//! snapshot in `snapshots/`. The snapshots pin the published format and the JSON shape other
//! clients read (R-3.1.4 to R-3.1.24).

use std::fs;
use std::path::{Path, PathBuf};

use vault_core::format::ParsedNote;
use vault_core::paths::VaultPath;

fn corpus() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/format/golden");
    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "md"))
        .collect();
    files.sort();
    files
}

fn snapshot_name(file: &Path) -> String {
    file.file_stem()
        .unwrap()
        .to_string_lossy()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect()
}

fn parse(file: &Path) -> ParsedNote {
    let text = fs::read_to_string(file).unwrap();
    let name = file.file_name().unwrap().to_string_lossy();
    ParsedNote::parse(VaultPath::new(&name).unwrap(), text)
}

/// R-3.1.4 to R-3.1.24: the parsed structure of each corpus note.
#[test]
fn r_3_1_golden_corpus_parses_to_the_reviewed_snapshots() {
    // R-3.1.4 R-3.1.5 R-3.1.6 R-3.1.7 R-3.1.8 R-3.1.9 R-3.1.10 R-3.1.11 R-3.1.12 R-3.1.13
    // R-3.1.14 R-3.1.15 R-3.1.16 R-3.1.19 R-3.1.20 R-3.1.21 R-3.1.22 R-3.1.23 R-3.1.24
    let files = corpus();
    assert!(files.len() >= 10, "the corpus is missing files: {files:?}");
    for file in files {
        let note = parse(&file);
        let json = serde_json::to_string_pretty(&note).unwrap();
        insta::assert_snapshot!(snapshot_name(&file), json);
    }
}

/// R-3.1.25: parsing and applying no edits gives back every corpus file byte for byte.
#[test]
fn r_3_1_25_golden_corpus_round_trips() {
    // R-3.1.25
    for file in corpus() {
        let original = fs::read(&file).unwrap();
        let note = parse(&file);
        assert_eq!(
            note.apply(&[]).unwrap().as_bytes(),
            original.as_slice(),
            "{}",
            file.display()
        );
    }
}

/// R-3.1.4: the CRLF note really has CRLF line endings (a checkout that converts it would make
/// the golden test meaningless).
#[test]
fn r_3_1_4_crlf_corpus_file_keeps_its_line_endings() {
    // R-3.1.4
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/format/golden/crlf.md");
    let bytes = fs::read(&file).unwrap();
    let lf = String::from_utf8_lossy(&bytes).matches('\n').count();
    let crlf = bytes.windows(2).filter(|w| w == b"\r\n").count();
    assert!(lf > 0 && lf == crlf, "crlf.md must use CRLF throughout");
    let note = parse(&file);
    let first = &note.tasks[0];
    assert!(!note.source()[first.location.line_span.range()].ends_with('\r'));
}

/// R-3.1.27: one token edit on a corpus task changes only that task's line.
#[test]
fn r_3_1_27_golden_token_edit_changes_one_line() {
    // R-3.1.27
    for file in corpus() {
        let note = parse(&file);
        for (i, task) in note.tasks.iter().enumerate() {
            let Ok(edit) = note.set_task_token(i, "due", Some("2030-01-01")) else {
                continue;
            };
            let new = note.apply(&[edit]).unwrap();
            let span = task.location.line_span;
            let src = note.source();
            assert_eq!(&new[..span.start], &src[..span.start]);
            let tail = &src[span.end..];
            assert!(new.ends_with(tail), "{}: task {i}", file.display());
            let reparsed = ParsedNote::parse(note.path.clone(), new);
            assert_eq!(reparsed.tasks.len(), note.tasks.len());
            assert_eq!(reparsed.tasks[i].due().unwrap().to_string(), "2030-01-01");
        }
    }
}

/// R-3.1.25: hostile nesting (deep YAML flow collections, deep lists and block quotes) parses
/// without overflowing the stack.
#[test]
fn r_3_1_25_deep_nesting_does_not_overflow() {
    // R-3.1.25
    let depth = 100_000;
    let yaml = format!(
        "---\na: {}{}\n---\n- [ ] after\n",
        "[".repeat(depth),
        "]".repeat(depth)
    );
    let note = ParsedNote::parse(VaultPath::new("deep.md").unwrap(), yaml);
    assert_eq!(note.tasks.len(), 1);
    let quotes = format!("{} - [ ] q\n", ">".repeat(depth));
    let _ = ParsedNote::parse(VaultPath::new("q.md").unwrap(), quotes);
    let mut lists = String::new();
    for i in 0..2_000 {
        lists.push_str(&"  ".repeat(i));
        lists.push_str("- [ ] t\n");
    }
    let note = ParsedNote::parse(VaultPath::new("l.md").unwrap(), lists);
    assert!(note.tasks.len() > 1);
}

/// R-3.1.54, R-3.1.55: the lint diagnostics of the whole corpus, as one vault.
#[test]
fn r_3_1_55_golden_corpus_lint_output() {
    // R-3.1.54 R-3.1.55. Since docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md
    // the corpus's single-note project is reported (`single-note-project`) and keys no project.
    let notes: Vec<ParsedNote> = corpus().iter().map(|f| parse(f)).collect();
    let set = vault_core::ops::NoteSet::new(&notes, VaultPath::new("Inbox.md").unwrap());
    let report: Vec<String> = vault_core::lint::lint(&set, &[])
        .iter()
        .map(|d| {
            format!(
                "{}:{} {} {}",
                d.path,
                d.line.map_or(String::new(), |l| l.to_string()),
                d.code.as_str(),
                d.message
            )
        })
        .collect();
    insta::assert_snapshot!("lint", report.join("\n"));
}
