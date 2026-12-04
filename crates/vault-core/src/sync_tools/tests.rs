// SPDX-License-Identifier: AGPL-3.0-or-later
//! Sync tools: conflict-copy names (R-3.1.86), git's markers (R-3.1.87), the merge without a
//! base (R-3.4.31) and finding the tool a vault is in (R-3.3.118).

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use std::collections::HashSet;

use proptest::prelude::*;

use super::copies::pattern_testing::{Fill, readable, render};
use super::markers::{has_markers, read_markers};
use super::*;
use crate::merge::{MergeContext, SideInfo, merge_without_base};
use crate::paths::VaultPath;

fn p(s: &str) -> VaultPath {
    VaultPath::new(s).unwrap()
}

fn exists_in<'a>(files: &'a [&'a str]) -> impl Fn(&VaultPath) -> bool + 'a {
    move |path: &VaultPath| files.contains(&path.as_str())
}

/// A vault in the folders of `active`, shared by the computers `hosts`.
fn seen<'a>(active: &'a [SyncTool], hosts: &'a [String]) -> CopyContext<'a> {
    CopyContext { active, hosts }
}

#[test]
fn r_3_1_86_every_pattern_and_tool_is_well_formed_data() {
    for pattern in COPY_PATTERNS {
        assert!(readable(pattern.form), "{}", pattern.form);
        assert!(pattern.form.ends_with("{ext}"), "{}", pattern.form);
        // A tool's own patterns are sure only where no ordinary name has the shape.
        assert_eq!(
            pattern.sure,
            matches!(pattern.tool, SyncTool::Dropbox | SyncTool::Syncthing),
            "{}",
            pattern.form
        );
    }
    let tools: HashSet<SyncTool> = TOOLS.iter().map(|s| s.tool).collect();
    assert_eq!(tools.len(), TOOLS.len(), "one entry per tool");
    for t in &tools {
        assert_eq!(signs(*t).tool, *t);
    }
}

#[test]
fn r_3_1_86_each_tools_copies_are_found_next_to_their_original() {
    let files = [
        "Note.md",
        "a.b.md",
        "README",
        "Projects/Plan.md",
        "Chapter.md",
    ];
    let none: &[SyncTool] = &[];
    let cases: &[(&str, &str, SyncTool, &[SyncTool])] = &[
        (
            "Note (Sam's conflicted copy 2026-12-03).md",
            "Note.md",
            SyncTool::Dropbox,
            none,
        ),
        (
            "Note (conflicted copy 2026-12-03 2).md",
            "Note.md",
            SyncTool::Dropbox,
            none,
        ),
        (
            "Note.sync-conflict-20261203-101500-ABCDEF7.md",
            "Note.md",
            SyncTool::Syncthing,
            none,
        ),
        (
            "a.b.sync-conflict-20261203-101500-ABCDEF7.md",
            "a.b.md",
            SyncTool::Syncthing,
            none,
        ),
        (
            "README.sync-conflict-20261203-101500-ABCDEF7",
            "README",
            SyncTool::Syncthing,
            none,
        ),
        (
            "Projects/Plan (Sam's conflicted copy 2026-12-03).md",
            "Projects/Plan.md",
            SyncTool::Dropbox,
            none,
        ),
        (
            "Chapter 2.md",
            "Chapter.md",
            SyncTool::IcloudDrive,
            &[SyncTool::IcloudDrive],
        ),
        (
            "Note-DESKTOP-7Q2X.md",
            "Note.md",
            SyncTool::Onedrive,
            &[SyncTool::Onedrive],
        ),
        // A copy of a copy names the first original.
        (
            "Note (Sam's conflicted copy 2026-12-03) (Ann's conflicted copy 2026-12-04).md",
            "Note.md",
            SyncTool::Dropbox,
            none,
        ),
    ];
    // OneDrive's copy names a computer known to share the vault (any case).
    let hosts = ["desktop-7q2x".to_owned()];
    for (copy, original, tool, active) in cases {
        let mut all: Vec<&str> = files.to_vec();
        all.push(copy);
        if copy.contains("(Ann's") {
            all.push("Note (Sam's conflicted copy 2026-12-03).md");
        }
        let found = copy_of(&p(copy), seen(active, &hosts), &exists_in(&all))
            .unwrap_or_else(|| panic!("{copy}"));
        assert_eq!(found.original, p(original), "{copy}");
        assert_eq!(found.tool, *tool, "{copy}");
        assert!(found.certain, "{copy}");
    }
}

#[test]
fn r_3_1_86_uncertain_names_and_lone_copies_are_no_copies() {
    let files = ["Note.md", "Chapter.md"];
    let exists = exists_in(&files);
    let none: &[SyncTool] = &[];
    // Names only uncertain tools make are copies only in those tools' folders.
    assert_eq!(copy_of(&p("Chapter 2.md"), seen(none, &[]), &exists), None);
    assert_eq!(
        copy_of(&p("Note-DESKTOP-7Q2X.md"), seen(none, &[]), &exists),
        None
    );
    // Nor without the original: the only version of something is never hidden.
    assert_eq!(
        copy_of(
            &p("Gone (Sam's conflicted copy 2026-12-03).md"),
            seen(none, &[]),
            &exists
        ),
        None
    );
    assert_eq!(
        copy_of(
            &p("Chapter 3.md"),
            seen(&[SyncTool::IcloudDrive], &[]),
            &exists_in(&["Chapter 3.md"])
        ),
        None
    );
    // iCloud numbers its copies from 2, so `Chapter 1.md` is a note of its own even in its
    // folder.
    assert_eq!(
        copy_of(
            &p("Chapter 1.md"),
            seen(&[SyncTool::IcloudDrive], &[]),
            &exists
        ),
        None
    );
    assert!(
        copy_of(
            &p("Chapter 2.md"),
            seen(&[SyncTool::IcloudDrive], &[]),
            &exists
        )
        .is_some()
    );
    // The listing helper finds them in path order.
    let listed: Vec<VaultPath> = [
        "Note.md",
        "Note.sync-conflict-20261203-101500-ABCDEF7.md",
        "Note (Sam's conflicted copy 2026-12-03).md",
        "Other.md",
    ]
    .iter()
    .map(|s| p(s))
    .collect();
    let copies = conflict_copies(&listed, seen(&[], &[]));
    assert_eq!(
        copies.iter().map(|(c, _)| c.as_str()).collect::<Vec<_>>(),
        [
            "Note (Sam's conflicted copy 2026-12-03).md",
            "Note.sync-conflict-20261203-101500-ABCDEF7.md"
        ]
    );
}

#[test]
fn r_3_3_118_glob_literal_escapes_every_glob_character_on_each_platform() {
    use super::detect::glob_literal;
    assert_eq!(glob_literal("Plain name", false), "Plain name");
    assert_eq!(
        glob_literal("a*b?c[d]e{f}g\\h", false),
        "a\\*b\\?c\\[d\\]e\\{f\\}g\\\\h"
    );
    assert_eq!(
        glob_literal("a*b?c[d]e{f}g", true),
        "a[*]b[?]c[[]d]e[{]f[}]g"
    );
}

fn fill() -> impl Strategy<Value = Fill> {
    (
        "[A-Za-z' ]{0,12}",
        (1900u32..2200, 1u32..13, 1u32..29),
        (0u32..24, 0u32..60, 0u32..60),
        "[A-Z0-9]{7}",
        2u32..1000,
        "[A-Za-z0-9][A-Za-z0-9-]{0,14}",
    )
        .prop_map(|(any, (y, m, d), (h, mi, s), id7, n, host)| Fill {
            any,
            date: format!("{y:04}-{m:02}-{d:02}"),
            ymd: format!("{y:04}{m:02}{d:02}"),
            hms: format!("{h:02}{mi:02}{s:02}"),
            id7,
            n,
            host,
        })
}

proptest! {
    /// R-3.1.86: every name a pattern makes maps back to its original, in any folder, for any
    /// stem and extension.
    #[test]
    fn r_3_1_86_patterns_round_trip(
        which in 0..COPY_PATTERNS.len(),
        folder in proptest::option::of("[a-z]{1,8}"),
        stem in "[A-Za-z0-9][A-Za-z0-9 ._'-]{0,30}[A-Za-z0-9]",
        ext in prop::sample::select(vec!["", ".md", ".pdf", ".txt"]),
        fill in fill(),
    ) {
        let pattern = &COPY_PATTERNS[which];
        let name = render(pattern.form, &stem, ext, &fill);
        let at = |n: &str| folder.as_ref().map_or_else(|| n.to_owned(), |f| format!("{f}/{n}"));
        let original = at(&format!("{stem}{ext}"));
        let copy = at(&name);
        prop_assume!(VaultPath::new(&copy).is_ok() && VaultPath::new(&original).is_ok());
        let files = [original.as_str(), copy.as_str()];
        let hosts = [fill.host.clone()];
        let found = copy_of(&p(&copy), seen(&[pattern.tool], &hosts), &exists_in(&files));
        prop_assert!(found.as_ref().is_some_and(|c| c.certain), "{}", name);
        prop_assert_eq!(found.map(|c| c.original), Some(p(&original)), "{}", name);
    }

    /// R-3.1.86: ordinary names never match, wherever the vault is, and a name whose would-be
    /// original does not exist is never a copy even in an uncertain tool's folder.
    #[test]
    fn r_3_1_86_ordinary_names_never_match(name in "[A-Za-z0-9][A-Za-z0-9 _.()-]{0,40}") {
        prop_assume!(!name.contains("conflicted copy") && !name.contains(".sync-conflict-"));
        let Ok(path) = VaultPath::new(&name) else { return Ok(()); };
        let anything = |_: &VaultPath| true;
        prop_assert_eq!(copy_of(&path, seen(&[], &[]), &anything), None);
        let only_itself = [name.as_str()];
        let all: Vec<SyncTool> = TOOLS.iter().map(|s| s.tool).collect();
        prop_assert_eq!(copy_of(&path, seen(&all, &[]), &exists_in(&only_itself)), None);
    }
}

#[test]
fn r_3_1_86_a_onedrive_name_of_no_known_computer_is_only_a_possible_copy() {
    // Regression (review question 25): in a OneDrive folder any `-<letters>` suffix beside an
    // existing original was a copy, so real notes were hidden.
    let files = [
        "Project.md",
        "Project-ideas.md",
        "Standup.md",
        "Standup-2026-12-03.md",
    ];
    let exists = exists_in(&files);
    let onedrive = [SyncTool::Onedrive];
    let hosts = ["LAPTOP-7Q2".to_owned()];
    for name in ["Project-ideas.md", "Standup-2026-12-03.md"] {
        let found = copy_of(&p(name), seen(&onedrive, &hosts), &exists).unwrap();
        assert!(!found.certain, "{name}");
        assert_eq!(found.tool, SyncTool::Onedrive);
    }
    // A known computer's name, in any case, makes it certain.
    let all = ["Project.md", "Project-laptop-7q2.md"];
    let found = copy_of(
        &p("Project-laptop-7q2.md"),
        seen(&onedrive, &hosts),
        &exists_in(&all),
    );
    assert!(found.unwrap().certain);
    // A copy of a copy follows only certain steps: a possible copy is a note.
    let all = ["Plan.md", "Plan-ideas.md", "Plan-ideas-LAPTOP-7Q2.md"];
    let found = copy_of(
        &p("Plan-ideas-LAPTOP-7Q2.md"),
        seen(&onedrive, &hosts),
        &exists_in(&all),
    )
    .unwrap();
    assert!(found.certain);
    assert_eq!(found.original, p("Plan-ideas.md"));
    // A name certain under another pattern is a copy, whatever OneDrive's makes of it.
    let all = ["Note.md", "Note 2.md"];
    let both = [SyncTool::IcloudDrive, SyncTool::Onedrive];
    assert!(
        copy_of(&p("Note 2.md"), seen(&both, &[]), &exists_in(&all))
            .unwrap()
            .certain
    );
    // Listing keeps the possible ones, for lint.
    let listed: Vec<VaultPath> = files.iter().map(|s| p(s)).collect();
    let copies = conflict_copies(&listed, seen(&onedrive, &hosts));
    assert_eq!(copies.len(), 2);
    assert!(copies.iter().all(|(_, c)| !c.certain));
}

/// An ordinary suffix of a note's name: kebab-case words, or a date.
fn ordinary_suffix() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-z]{1,10}(-[a-z]{1,10}){0,3}",
        (2000u32..2100, 1u32..13, 1u32..29).prop_map(|(y, m, d)| format!("{y:04}-{m:02}-{d:02}")),
    ]
}

proptest! {
    /// R-3.1.86 (review question 25): beside an existing original, in a OneDrive folder, an
    /// ordinary kebab-case or date-suffixed name is never hidden unless its suffix is a known
    /// computer's name; with that name known, it is.
    #[test]
    fn r_3_1_86_ordinary_suffixes_are_hidden_only_for_known_computers(
        stem in "[A-Za-z][A-Za-z0-9 ]{0,15}[A-Za-z0-9]",
        suffix in ordinary_suffix(),
        // Computer names with a letter and a digit, which no ordinary suffix here has.
        known in proptest::collection::vec("[A-Z]{1,6}[0-9]{1,4}(-[A-Z0-9]{1,4})?", 0..4),
        ext in prop::sample::select(vec![".md", ""]),
    ) {
        let original = format!("{stem}{ext}");
        let name = format!("{stem}-{suffix}{ext}");
        let files = [original.as_str(), name.as_str()];
        let all: Vec<SyncTool> = TOOLS.iter().map(|s| s.tool).collect();
        let found = copy_of(&p(&name), seen(&all, &known), &exists_in(&files));
        prop_assert!(found.as_ref().is_none_or(|c| !c.certain), "{} hidden: {:?}", name, found);
        let mut with = known.clone();
        with.push(suffix.to_uppercase());
        let found = copy_of(&p(&name), seen(&all, &with), &exists_in(&files));
        prop_assert!(found.as_ref().is_some_and(|c| c.certain), "{}", name);
    }
}

// ---- git's markers (R-3.1.87) -----------------------------------------------------------------

#[test]
fn r_3_1_87_git_markers_give_both_versions() {
    let text = "# Plan\n\nIntro\n<<<<<<< HEAD\n- [ ] Ours @due(2026-12-03)\n=======\n- [ ] Theirs\n>>>>>>> a1b2c3d (their change)\nEnd\n";
    let m = read_markers(text).unwrap();
    assert_eq!(
        m.ours,
        "# Plan\n\nIntro\n- [ ] Ours @due(2026-12-03)\nEnd\n"
    );
    assert_eq!(m.theirs, "# Plan\n\nIntro\n- [ ] Theirs\nEnd\n");
    assert_eq!(m.base, None);
    assert_eq!(m.ours_label, "HEAD");
    assert_eq!(m.theirs_label, "a1b2c3d (their change)");
    assert_eq!(m.blocks, 1);
    assert!(has_markers(text));
    // diff3 style carries the base.
    let diff3 = "a\n<<<<<<< ours\nb1\n||||||| base\nb0\n=======\nb2\n>>>>>>> theirs\nc\n";
    let m = read_markers(diff3).unwrap();
    assert_eq!(m.base.as_deref(), Some("a\nb0\nc\n"));
    assert_eq!(
        (m.ours.as_str(), m.theirs.as_str()),
        ("a\nb1\nc\n", "a\nb2\nc\n")
    );
    // Not git's: a heading underline, an unfinished block, eight `<`, a block in a block.
    for text in [
        "Title\n=======\nText\n",
        "<<<<<<< HEAD\nours\n=======\ntheirs\n",
        "<<<<<<<< HEAD\nx\n=======\ny\n>>>>>>> z\n",
        "<<<<<<< a\n<<<<<<< b\nx\n=======\ny\n>>>>>>> z\n",
        "plain\n",
    ] {
        assert_eq!(read_markers(text), None, "{text}");
        assert!(!has_markers(text), "{text}");
    }
}

proptest! {
    /// R-3.1.87: any note with git's blocks written into it reads back as the versions they
    /// were made from.
    #[test]
    fn r_3_1_87_markers_round_trip(
        parts in prop::collection::vec(
            (prop::collection::vec("[a-z #-]{0,10}", 0..3), prop::option::of((
                prop::collection::vec("[a-z]{0,8}", 0..3),
                prop::collection::vec("[a-z]{0,8}", 0..3),
            ))),
            1..5,
        ),
    ) {
        let (mut text, mut ours, mut theirs) = (String::new(), String::new(), String::new());
        let mut blocks = 0;
        for (common, block) in &parts {
            for l in common {
                for s in [&mut text, &mut ours, &mut theirs] {
                    s.push_str(l);
                    s.push('\n');
                }
            }
            if let Some((o, t)) = block {
                blocks += 1;
                text.push_str("<<<<<<< HEAD\n");
                for l in o { text.push_str(l); text.push('\n'); ours.push_str(l); ours.push('\n'); }
                text.push_str("=======\n");
                for l in t { text.push_str(l); text.push('\n'); theirs.push_str(l); theirs.push('\n'); }
                text.push_str(">>>>>>> other\n");
            }
        }
        let read = read_markers(&text);
        if blocks == 0 {
            prop_assert_eq!(read, None);
        } else {
            let m = read.unwrap();
            prop_assert_eq!(m.ours, ours);
            prop_assert_eq!(m.theirs, theirs);
            prop_assert_eq!(m.blocks, blocks);
        }
    }
}

// ---- the merge without a base (R-3.4.31) -----------------------------------------------------

fn ctx() -> MergeContext {
    MergeContext {
        path: p("Note.md"),
        local: SideInfo {
            actor: "this computer".into(),
            at: "2026-12-03T10:00:00Z".parse().unwrap(),
        },
        remote: SideInfo {
            actor: "conflict copy".into(),
            at: "2026-12-03T09:00:00Z".parse().unwrap(),
        },
        time_zone: jiff::tz::TimeZone::UTC,
    }
}

#[test]
fn r_3_4_31_a_copy_merges_line_by_line_with_a_callout_for_clashes() {
    let local = "# Plan\n\nShared intro\nOnly here\nShared end\n";
    let copy = "# Plan\n\nShared intro\nOnly there\nShared end\nAdded there\n";
    let r = merge_without_base(local, copy, &ctx());
    // Lines both have are kept once.
    assert_eq!(r.text.matches("Shared intro").count(), 1);
    assert_eq!(r.text.matches("Shared end").count(), 1);
    // The clash keeps this side in place and the copy's text in a callout.
    assert!(r.text.contains("Only here\n"));
    assert!(r.text.contains("> [!conflict]"), "{}", r.text);
    assert!(r.text.contains("> Only there\n"), "{}", r.text);
    // What only the copy added is kept as text.
    assert!(r.text.contains("Added there\n"));
    assert!(!r.text.contains('\u{1}'));
    assert_eq!(merge_without_base(local, local, &ctx()).text, local);
}

#[test]
fn r_3_4_31_a_task_both_changed_stays_with_the_copys_line_in_a_callout() {
    let local = "- [ ] Call Bob @id(abc123) @due(2026-12-04)\n";
    let copy = "- [x] Call Bob @id(abc123) @done(2026-12-03)\n";
    let r = merge_without_base(local, copy, &ctx());
    assert!(r.text.starts_with(local), "{}", r.text);
    assert!(
        r.text
            .contains("> - [x] Call Bob @id(abc123) @done(2026-12-03)\n"),
        "{}",
        r.text
    );
    assert_eq!(r.conflicts.len(), 1);
}

/// What kind of line a generated note version holds: a keyed atom (a task line or a `key: value`
/// frontmatter entry), whose fields a rule may decide one by one, or a plain line, which the
/// merge keeps whole or quotes whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineKind {
    Keyed,
    Plain,
}

/// One body line a note may have: plain words, or a task with or without an `@id` both
/// versions may share, and fields that may differ.
fn body_line() -> impl Strategy<Value = (LineKind, String)> {
    prop_oneof![
        2 => "[a-e ]{0,6}".prop_map(|l| (LineKind::Plain, l)),
        2 => (
            "[a-e]{1,4}",
            prop::option::of(prop::sample::select(vec!["t-aaaa", "t-bbbb"])),
            prop::option::of(1u8..4),
            any::<bool>(),
        )
            .prop_map(|(title, id, due, done)| {
                let due = due.map_or_default(|d| format!(" @due(2026-12-0{d})"));
                let id = id.map_or_default(|id| format!(" @id({id})"));
                (LineKind::Keyed, format!("- [{}] {title}{due}{id}", if done { 'x' } else { ' ' }))
            }),
    ]
}

/// A version of a note: an optional byte order mark, optional frontmatter of `key: value`
/// entries between `---` fences, body lines, each line ended by LF or CRLF, the last maybe by
/// nothing. Each line comes with its kind.
fn note_version() -> impl Strategy<Value = (String, Vec<(LineKind, String)>)> {
    (
        any::<bool>(),
        prop::option::of(prop::collection::vec("k[1-3]: [a-e]{1,3}", 0..3)),
        prop::collection::vec(body_line(), 0..10),
        prop::collection::vec(any::<bool>(), 16),
        any::<bool>(),
    )
        .prop_map(|(bom, front, body, crlf, open_end)| {
            let mut lines = Vec::new();
            if let Some(front) = front {
                lines.push((LineKind::Plain, "---".to_owned()));
                lines.extend(front.into_iter().map(|l| (LineKind::Keyed, l)));
                lines.push((LineKind::Plain, "---".to_owned()));
            }
            lines.extend(body);
            let mut text = String::from(if bom { "\u{FEFF}" } else { "" });
            for (n, (_, l)) in lines.iter().enumerate() {
                text.push_str(l);
                if n + 1 < lines.len() || !open_end {
                    text.push_str(if crlf[n % crlf.len()] { "\r\n" } else { "\n" });
                }
            }
            (text, lines)
        })
}

/// Whether `line` of a version survives in a merge result: whole, or quoted (`> line`) in a
/// callout. A keyed atom also survives when every word of it is in the result or among the
/// fields a rule decided (`decided`, with the losing values), since a rule splits it into
/// fields; a plain line has no fields, so only the whole check applies to it.
fn kept(kind: LineKind, line: &str, result: &str, decided: &str) -> bool {
    // The byte order mark leads the text, not the first line.
    let result = result.strip_prefix('\u{FEFF}').unwrap_or(result);
    let whole = result
        .lines()
        .any(|t| t.trim_start_matches('>').trim() == line || t.trim() == line);
    whole
        || kind == LineKind::Keyed
            && line
                .split_whitespace()
                .filter(|w| !matches!(*w, "-" | "[" | "]"))
                .filter(|w| !w.starts_with('[') && !w.ends_with(']'))
                .all(|w| result.contains(w) || decided.contains(w.trim_start_matches('@')))
}

#[test]
fn r_3_4_31_a_dropped_plain_line_is_not_kept_by_its_words_elsewhere() {
    // The property below must fail on a merge that drops a plain line, even when its words
    // appear in other lines of the result; a keyed atom may survive as decided fields.
    let result = "b c\n- [ ] d @due(2026-12-01)\n";
    assert!(!kept(LineKind::Plain, "b d", result, ""));
    assert!(kept(LineKind::Plain, "b c", result, ""));
    assert!(kept(LineKind::Plain, "b c", "> b c\n", ""));
    assert!(kept(
        LineKind::Keyed,
        "- [ ] d @due(2026-12-02)",
        result,
        "[\"due(2026-12-02)\"]"
    ));
    assert!(kept(LineKind::Plain, "a", "\u{FEFF}a\n", ""));
    assert!(!kept(LineKind::Keyed, "- [ ] z", result, ""));
}

proptest! {
    /// R-3.4.31, R-3.4.14: the merge without a base never drops a line of either version, with
    /// tasks and frontmatter (the keyed atoms), mixed line endings and an open last line: each
    /// plain line is in the result whole or quoted; each keyed atom is too, or every word of it
    /// is, in the result or among the fields a rule decided (with the losing values).
    #[test]
    fn r_3_4_31_never_drops_a_line((local, a) in note_version(), (other, b) in note_version()) {
        let r = merge_without_base(&local, &other, &ctx());
        let decided = format!("{:?}{:?}", r.resolutions, r.dropped_duplicates);
        for (kind, line) in a.iter().chain(&b) {
            let l = line.trim();
            if l.is_empty() || l == "---" { continue; }
            prop_assert!(
                kept(*kind, l, &r.text, &decided),
                "lost {:?} ({:?})\nlocal:\n{:?}\nother:\n{:?}\nresult:\n{:?}", l, kind, local, other, r.text
            );
        }
        prop_assert!(!r.text.contains(char::from(1u8)), "gap marker left in the result");
    }
}

#[test]
fn r_3_4_31_a_copy_whose_lines_end_otherwise_clashes_only_where_it_differs() {
    // A CRLF note and an LF copy (another system, or git's `autocrlf`) that differ in one line:
    // the shared lines are the base, so only that line is quoted, and they keep the note's CRLF.
    let local = "a\r\nb\r\nX\r\nc\r\n";
    let copy = "a\nb\nY\nc\n";
    let r = merge_without_base(local, copy, &ctx());
    assert_eq!(r.conflicts.len(), 1, "{:?}", r.text);
    assert!(r.text.starts_with("a\r\nb\r\nX\r\n"), "{:?}", r.text);
    assert!(r.text.contains("> Y"), "{:?}", r.text);
    assert!(
        !r.text.contains("> a") && !r.text.contains("> b"),
        "{:?}",
        r.text
    );
    assert!(r.text.ends_with("c\r\n"), "{:?}", r.text);
    // Without a clash, the note keeps its line endings everywhere, the copy's line included.
    let r = merge_without_base("a\r\nb\r\n", "a\nb\nadded\n", &ctx());
    assert_eq!(r.text, "a\r\nb\r\nadded\r\n");
    // Endings alone are no difference.
    assert_eq!(
        merge_without_base(local, &local.replace("\r\n", "\n"), &ctx()).text,
        local
    );
}

// ---- finding the tool (R-3.3.118) -------------------------------------------------------------

#[test]
fn r_3_3_118_tools_are_found_by_markers_paths_and_environment() {
    let dir = tempfile::tempdir().unwrap();
    let sync = dir.path().join("Sync");
    let vault = sync.join("notes").join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    std::fs::create_dir(sync.join(".stfolder")).unwrap();
    std::fs::create_dir(vault.join(".git")).unwrap();
    let none = |_: &str| None;
    let found = detect(&vault, &none);
    assert_eq!(
        found,
        vec![
            Detected {
                tool: SyncTool::Git,
                folder: vault.clone()
            },
            Detected {
                tool: SyncTool::Syncthing,
                folder: sync.clone()
            },
        ]
    );
    assert_eq!(stignore_line(&sync, &vault), "/notes/vault/.allmend/local*");
    assert_eq!(stignore_line(&vault, &vault), "/.allmend/local*");
    // A folder name with Syncthing's glob characters is written literally.
    let odd = sync.join("Work [2026] *{a,b}?");
    let expected = if cfg!(windows) {
        "/Work [[]2026] [*][{]a,b[}][?]/.allmend/local*"
    } else {
        "/Work \\[2026\\] \\*\\{a,b\\}\\?/.allmend/local*"
    };
    assert_eq!(stignore_line(&sync, &odd), expected);

    let icloud =
        std::path::Path::new("/Users/sam/Library/Mobile Documents/com~apple~CloudDocs/Vault");
    let found = detect(icloud, &none);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].tool, SyncTool::IcloudDrive);
    assert_eq!(
        found[0].folder,
        std::path::Path::new("/Users/sam/Library/Mobile Documents/com~apple~CloudDocs")
    );
    let dropbox = std::path::Path::new("/Users/sam/Library/CloudStorage/Dropbox-Personal/Vault");
    assert_eq!(detect(dropbox, &none)[0].tool, SyncTool::Dropbox);
    // OneDrive names its folder in the environment.
    let od = dir.path().join("OneDrive - Contoso");
    let od_var = od.clone().into_os_string();
    let var = move |name: &str| (name == "OneDriveCommercial").then(|| od_var.clone());
    let found = detect(&od.join("Vault"), &var);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].tool, SyncTool::Onedrive);
    assert_eq!(found[0].folder, od);
    // A plain folder is in no tool.
    let plain = tempfile::tempdir().unwrap();
    assert_eq!(detect(plain.path(), &none).len(), 0);
}

#[cfg(any(target_os = "linux", target_vendor = "apple", windows))]
#[test]
fn r_3_3_118_dropbox_is_told_to_leave_the_local_folder_alone() {
    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join("local");
    std::fs::create_dir(&local).unwrap();
    assert!(!dropbox_excluded(&local));
    match exclude_from_dropbox(&local) {
        Ok(()) => assert!(dropbox_excluded(&local)),
        // A file system without user attributes (some container overlays): said, not hidden.
        Err(e) => assert!(
            matches!(
                e.raw_os_error(),
                Some(code) if code == rustix_unsupported()
            ),
            "{e}"
        ),
    }
}

#[cfg(any(target_os = "linux", target_vendor = "apple"))]
fn rustix_unsupported() -> i32 {
    rustix::io::Errno::NOTSUP.raw_os_error()
}

#[cfg(windows)]
fn rustix_unsupported() -> i32 {
    -1
}

/// `path` with its `..` and links resolved, to compare paths reached two ways.
fn real(path: &std::path::Path) -> std::path::PathBuf {
    std::fs::canonicalize(path).unwrap()
}

#[test]
fn r_3_3_120_a_linked_work_tree_s_driver_goes_in_the_common_config() {
    // As `git worktree add` lays it out: the work tree's `.git` file names its own folder under
    // the main `.git/worktrees/`, whose `commondir` leads back to the main `.git`.
    let dir = tempfile::tempdir().unwrap();
    let main_git = dir.path().join("main").join(".git");
    let own = main_git.join("worktrees").join("wt");
    std::fs::create_dir_all(&own).unwrap();
    std::fs::write(main_git.join("config"), "[core]\n").unwrap();
    std::fs::write(own.join("commondir"), "../..\n").unwrap();
    std::fs::write(own.join("config"), "").unwrap();
    let wt = dir.path().join("wt");
    let notes = wt.join("notes");
    std::fs::create_dir_all(&notes).unwrap();
    std::fs::write(wt.join(".git"), format!("gitdir: {}\n", own.display())).unwrap();
    let repo = git::repository(&notes).unwrap();
    assert_eq!(repo.work_tree, wt);
    assert_eq!(real(&repo.config), real(&main_git.join("config")));
}

#[test]
fn r_3_3_120_a_relative_gitdir_without_commondir_is_read_from_the_work_tree() {
    // A submodule's `.git` file: a relative `gitdir:` to the superproject's `.git/modules/`,
    // whose config is its own.
    let dir = tempfile::tempdir().unwrap();
    let module = dir.path().join(".git").join("modules").join("sub");
    std::fs::create_dir_all(&module).unwrap();
    std::fs::write(module.join("config"), "[core]\n").unwrap();
    let sub = dir.path().join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(sub.join(".git"), "gitdir: ../.git/modules/sub\n").unwrap();
    let repo = git::repository(&sub).unwrap();
    assert_eq!(repo.work_tree, sub);
    assert_eq!(real(&repo.config), real(&module.join("config")));
    // A `.git` file that names no folder is no repository.
    std::fs::write(sub.join(".git"), "something else\n").unwrap();
    assert_eq!(git::repository(&sub), None);
}

#[test]
fn r_3_3_120_the_plan_asks_for_only_what_is_missing() {
    // One plan for a vault and for a folder that is no vault yet: `.gitattributes` gets the
    // line only when it lacks it, the config the driver only when it lacks this program's.
    use crate::session::api::GitSetup;
    let dir = tempfile::tempdir().unwrap();
    let git_dir = dir.path().join(".git");
    std::fs::create_dir_all(&git_dir).unwrap();
    std::fs::write(git_dir.join("config"), "[core]\n").unwrap();
    let repo = git::repository(dir.path()).unwrap();
    let cli = std::path::Path::new("/opt/allmend/bin/allmend");
    let plan = |attributes: Option<&str>| GitSetup::plan("v1".to_owned(), &repo, cli, attributes);
    let none = plan(None);
    assert!(none.attributes_needed && none.config_needed && !none.written);
    assert_eq!(none.vault, "v1");
    assert_eq!(none.attributes_line, git::ATTRIBUTES_LINE);
    assert_eq!(none.config_section, git::config_section(cli));
    assert_eq!(none.config_driver, None);
    assert!(plan(Some("*.pdf binary\n")).attributes_needed);
    assert!(!plan(Some("*.pdf binary\n*.md merge=allmend\n")).attributes_needed);
    // A config that has this program's driver needs nothing more.
    assert!(git::write_config(&repo, cli).unwrap());
    assert!(!plan(None).config_needed);
}

#[test]
fn r_3_3_120_write_config_leaves_git_s_own_lock_alone() {
    // git holds `config.lock` while it writes its config: the driver's section is not written
    // then, and git's lock and the config stay as they are.
    let dir = tempfile::tempdir().unwrap();
    let git_dir = dir.path().join(".git");
    std::fs::create_dir_all(&git_dir).unwrap();
    std::fs::write(git_dir.join("config"), "[core]\n").unwrap();
    std::fs::write(git_dir.join("config.lock"), "git's\n").unwrap();
    let repo = git::repository(dir.path()).unwrap();
    let cli = std::path::Path::new("/opt/allmend/bin/allmend");
    let err = git::write_config(&repo, cli).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(
        std::fs::read_to_string(git_dir.join("config.lock")).unwrap(),
        "git's\n"
    );
    assert_eq!(
        std::fs::read_to_string(git_dir.join("config")).unwrap(),
        "[core]\n"
    );
    // Once git is done, the section is appended through the lock, which is gone after.
    std::fs::remove_file(git_dir.join("config.lock")).unwrap();
    assert!(git::write_config(&repo, cli).unwrap());
    let config = std::fs::read_to_string(git_dir.join("config")).unwrap();
    assert!(
        config.starts_with("[core]\n[merge \"allmend\"]\n"),
        "{config}"
    );
    assert!(!git_dir.join("config.lock").exists());
    assert!(!git::write_config(&repo, cli).unwrap());
}

#[test]
fn r_3_3_120_a_driver_of_another_allmend_is_found_and_only_its_line_rewritten() {
    // Regression (review question 26): a `[merge "allmend"]` section whose driver names an
    // allmend that moved counted as set up, so git kept running a program that is gone.
    let cli = std::path::Path::new("/opt/new/allmend");
    let config = "[core]\r\n\tbare = false\r\n[merge \"allmend\"]\r\n\tname = \"Allmend\"\r\n\tdriver = \"'/opt/old/allmend' merge-driver %O %A %B %P\" # moved\r\n[remote \"origin\"]\r\n\turl = x\r\n";
    assert_eq!(
        git::configured_driver(config),
        Some(Some(
            "'/opt/old/allmend' merge-driver %O %A %B %P".to_owned()
        ))
    );
    let new = git::config_with_driver(config, cli).unwrap();
    assert_eq!(
        new,
        "[core]\r\n\tbare = false\r\n[merge \"allmend\"]\r\n\tname = \"Allmend\"\r\n\tdriver = \"'/opt/new/allmend' merge-driver %O %A %B %P\"\r\n[remote \"origin\"]\r\n\turl = x\r\n"
    );
    assert_eq!(
        git::configured_driver(&new),
        Some(Some(git::driver_command(cli)))
    );
    // Written as it is now: nothing to do.
    assert_eq!(git::config_with_driver(&new, cli), None);
    // A section without a driver line gets one after its header; the others stay.
    let bare = "[merge \"allmend\"]\n\tname = x\n";
    assert_eq!(git::configured_driver(bare), Some(None));
    let new = git::config_with_driver(bare, cli).unwrap();
    assert_eq!(
        new,
        format!(
            "[merge \"allmend\"]\n\tdriver = \"{}\"\n\tname = x\n",
            git::driver_command(cli).replace('\\', "\\\\")
        )
    );
    // No section: none is found, and it is appended.
    assert_eq!(git::configured_driver("[core]\n"), None);
    assert_eq!(
        git::config_with_driver("[core]", cli).unwrap(),
        format!("[core]\n{}", git::config_section(cli))
    );
    // A value that went on over lines is replaced whole; a key is matched in any case.
    let continued =
        "[merge \"allmend\"]\n\tDriver = '/old' \\\n merge-driver %O %A %B %P\n\tname = x\n";
    assert_eq!(
        git::config_with_driver(continued, cli).unwrap(),
        format!(
            "[merge \"allmend\"]\n\tdriver = \"{}\"\n\tname = x\n",
            git::driver_command(cli)
        )
    );
}

#[test]
fn r_3_3_120_driver_values_are_read_as_git_reads_them() {
    let cli = std::path::Path::new("/opt/new/allmend");
    // Unquoted, as `git config` writes a value that needs no quotes: the whitespace after it
    // and a `;` or `#` comment are no part of it, so this program's driver needs nothing.
    for tail in ["   ", "   ; note", "\t# note", ""] {
        let config = format!(
            "[merge \"allmend\"]\n\tdriver = {}{tail}\n",
            git::driver_command(cli)
        );
        assert_eq!(
            git::configured_driver(&config),
            Some(Some(git::driver_command(cli))),
            "{config:?}"
        );
        assert_eq!(git::config_with_driver(&config, cli), None, "{config:?}");
        assert_eq!(git::config_plan(&config, cli), (false, None));
    }
    // Whitespace inside quotes stays; the escapes are read.
    let escaped = "[merge \"allmend\"]\n\tdriver = \"a\\tb\\nc\\bd\\\\e\\\"f  \"  ; x\n";
    assert_eq!(
        git::configured_driver(escaped),
        Some(Some("a\tb\nc\u{8}d\\e\"f  ".to_owned()))
    );
    // Of two `driver` lines git uses the last, in this section or a later one of its name.
    let twice = "[merge \"allmend\"]\n\tdriver = first\n\tdriver = second\n[core]\n\tdriver = no\n";
    assert_eq!(
        git::configured_driver(twice),
        Some(Some("second".to_owned()))
    );
    let later = format!("{twice}[merge \"allmend\"]\n\tdriver = third\n");
    assert_eq!(
        git::configured_driver(&later),
        Some(Some("third".to_owned()))
    );
    // The plan: another driver is said, a section without one is said as empty, none as None.
    assert_eq!(
        git::config_plan(twice, cli),
        (true, Some("second".to_owned()))
    );
    assert_eq!(
        git::config_plan("[merge \"allmend\"]\n\tname = x\n", cli),
        (true, Some(String::new()))
    );
    assert_eq!(git::config_plan("[core]\n", cli), (true, None));
}

#[test]
fn r_3_3_120_write_config_rewrites_a_moved_driver_through_the_lock() {
    let dir = tempfile::tempdir().unwrap();
    let git_dir = dir.path().join(".git");
    std::fs::create_dir_all(&git_dir).unwrap();
    let old = std::path::Path::new("/opt/old/allmend");
    let new = std::path::Path::new("/opt/new/allmend");
    std::fs::write(
        git_dir.join("config"),
        format!("[core]\n{}", git::config_section(old)),
    )
    .unwrap();
    let repo = git::repository(dir.path()).unwrap();
    assert!(git::write_config(&repo, new).unwrap());
    let config = std::fs::read_to_string(git_dir.join("config")).unwrap();
    assert_eq!(config, format!("[core]\n{}", git::config_section(new)));
    assert!(!git_dir.join("config.lock").exists());
    assert!(!git::write_config(&repo, new).unwrap());
}

/// A program's path, with the quotes, backslashes and comment signs a config value escapes.
fn path_strategy() -> impl Strategy<Value = String> {
    proptest::string::string_regex(r#"(/|[A-Z]:\\)[a-zA-Z0-9 '"\\#;._-]{1,30}"#).unwrap()
}

proptest! {
    /// The driver line round-trips for any program path, and rewriting a section of another
    /// program changes only its driver line (R-3.3.120).
    #[test]
    fn r_3_3_120_driver_round_trips_and_only_its_line_changes(
        old in path_strategy(),
        new in path_strategy(),
        before in proptest::collection::vec("[a-z]{1,8} = [a-z0-9]{0,8}", 0..4),
        after in proptest::collection::vec("[a-z]{1,8} = [a-z0-9]{0,8}", 0..4),
    ) {
        let old = std::path::Path::new(&old);
        let new = std::path::Path::new(&new);
        let section = git::config_section(old);
        prop_assert_eq!(git::configured_driver(&section), Some(Some(git::driver_command(old))));
        let lines = |ls: &[String]| ls.iter().fold(String::new(), |mut out, l| {
            out.push('\t');
            out.push_str(l);
            out.push('\n');
            out
        });
        let head = lines(&before);
        let tail = lines(&after);
        let config = format!("[core]\n{head}{section}[user]\n{tail}");
        match git::config_with_driver(&config, new) {
            None => prop_assert_eq!(git::driver_command(old), git::driver_command(new)),
            Some(rewritten) => {
                prop_assert_eq!(
                    git::configured_driver(&rewritten),
                    Some(Some(git::driver_command(new)))
                );
                let kept = |t: &str| {
                    t.lines().filter(|l| !l.trim_start().starts_with("driver")).map(str::to_owned).collect::<Vec<_>>()
                };
                prop_assert_eq!(kept(&rewritten), kept(&config));
            }
        }
    }
}

// ---- git tracking `.allmend/local` (R-3.3.122), against real repositories -----------------------

/// `git` in `cwd` with a home of its own, so the person's git config is never read.
pub(crate) fn git_in(home: &std::path::Path, cwd: &std::path::Path, args: &[&str]) {
    let out = test_support::git_command(home, cwd)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A repository at `repo` (made with `init_args`) whose folder `vault` (relative, may be empty)
/// has a note and `.allmend/local/` with two files, all committed as `git add -f` would before
/// `.allmend/.gitignore` existed.
fn repo_with_local(
    home: &std::path::Path,
    repo: &std::path::Path,
    vault: &str,
    init_args: &[&str],
) -> std::path::PathBuf {
    std::fs::create_dir_all(repo).unwrap();
    let mut init = vec!["init", "-q"];
    init.extend_from_slice(init_args);
    git_in(home, repo, &init);
    let root = repo.join(vault);
    let local = root.join(".allmend").join("local");
    std::fs::create_dir_all(local.join("history")).unwrap();
    std::fs::write(root.join("Plan.md"), "# Plan\n").unwrap();
    std::fs::write(local.join("device.json"), "{}\n").unwrap();
    std::fs::write(local.join("history").join("2026-12.log"), "x\n").unwrap();
    std::fs::write(root.join(".allmend").join("localx.md"), "not local\n").unwrap();
    git_in(home, repo, &["add", "-A"]);
    git_in(home, repo, &["commit", "-q", "-m", "first"]);
    root
}

#[test]
fn r_3_3_122_tracked_local_state_is_read_from_the_index_and_gone_after_the_fix() {
    let home = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    for (vault, version) in [("", "2"), ("notes/my vault", "3"), ("notes", "4")] {
        let repo = dir.path().join(format!("v{version}"));
        let root = repo_with_local(home.path(), &repo, vault, &[]);
        git_in(
            home.path(),
            &repo,
            &["update-index", "--index-version", version],
        );
        assert_eq!(git::tracked_local_files(&root), 2, "{vault:?} v{version}");
        // The one-time fix, as the notice gives it: in the vault's folder.
        let fix: Vec<&str> = git::UNTRACK_LOCAL.split(' ').skip(1).collect();
        git_in(home.path(), &root, &fix);
        assert_eq!(
            git::tracked_local_files(&root),
            0,
            "{vault:?} v{version} after the fix"
        );
        // The files stay on disk.
        assert!(root.join(".allmend/local/device.json").exists());
    }
}

#[test]
fn r_3_3_122_sha256_and_linked_work_trees_are_read_and_a_split_index_says_nothing() {
    let home = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let sha = dir.path().join("sha256");
    let root = repo_with_local(home.path(), &sha, "", &["--object-format=sha256"]);
    assert_eq!(git::tracked_local_files(&root), 2);

    // A linked work tree has an index of its own: untracking there leaves the main one's.
    let main = dir.path().join("main");
    let root = repo_with_local(home.path(), &main, "vault", &[]);
    let linked = dir.path().join("linked");
    git_in(
        home.path(),
        &main,
        &["worktree", "add", "-q", linked.to_str().unwrap()],
    );
    let linked_root = linked.join("vault");
    assert_eq!(git::tracked_local_files(&linked_root), 2);
    git_in(
        home.path(),
        &linked_root,
        &["rm", "-r", "-q", "--cached", ".allmend/local"],
    );
    assert_eq!(git::tracked_local_files(&linked_root), 0);
    assert_eq!(git::tracked_local_files(&root), 2);

    // `core.splitIndex`: the entries are in a shared index this file only amends.
    git_in(home.path(), &main, &["update-index", "--split-index"]);
    assert_eq!(git::tracked_local_files(&root), 0);
}

#[test]
fn r_3_3_122_outside_a_repository_or_before_anything_is_added_nothing_is_tracked() {
    let home = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let plain = dir.path().join("plain");
    std::fs::create_dir_all(plain.join(".allmend/local")).unwrap();
    assert_eq!(git::tracked_local_files(&plain), 0);
    let fresh = dir.path().join("fresh");
    std::fs::create_dir_all(fresh.join(".allmend/local")).unwrap();
    git_in(home.path(), &fresh, &["init", "-q"]);
    assert!(!fresh.join(".git/index").exists());
    assert_eq!(git::tracked_local_files(&fresh), 0);
}

#[test]
fn r_3_3_122_the_object_format_comes_from_the_config() {
    assert_eq!(git::object_id_len("[core]\n\tbare = false\n"), 20);
    assert_eq!(
        git::object_id_len("[extensions]\n\tobjectformat = sha256\n"),
        32
    );
    assert_eq!(
        git::object_id_len("[Extensions]\n\tobjectFormat = \"SHA256\" # comment\n"),
        32
    );
    assert_eq!(git::object_id_len("[core]\n\tobjectformat = sha256\n"), 20);
    assert_eq!(
        git::object_id_len("[extensions]\n\tobjectformat = sha1\n"),
        20
    );
}
