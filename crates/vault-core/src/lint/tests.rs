//! Lint tests. Each test names the `docs/SPEC.md` 3.1 rules it pins.

use jiff::civil::date;

use super::*;
use crate::format::apply_edits;
use crate::ops::FileChange;

struct Seq(u64);
impl IdGen for Seq {
    fn next_u64(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }
}

fn notes(files: &[(&str, &str)]) -> Vec<ParsedNote> {
    files
        .iter()
        .map(|(p, t)| ParsedNote::parse(VaultPath::new(p).unwrap(), *t))
        .collect()
}

/// `fix` on 25 November 2026 in UTC.
fn fix_on(set: &NoteSet<'_>, seed: u64) -> OpOutcome {
    fix(
        set,
        date(2026, 11, 25),
        &jiff::tz::TimeZone::UTC,
        &mut Seq(seed),
    )
    .unwrap()
}

/// The lint of one note `a.md`, with the note.
fn lint_one(text: &str) -> (Vec<ParsedNote>, Vec<Diagnostic>) {
    let n = notes(&[("a.md", text)]);
    let d = lint(&NoteSet::new(&n, VaultPath::new("Inbox.md").unwrap()), &[]);
    (n, d)
}

fn codes(d: &[Diagnostic]) -> Vec<(&str, Option<u32>, &str)> {
    d.iter()
        .map(|x| (x.path.as_str(), x.line, x.code.as_str()))
        .collect()
}

#[test]
fn r_3_1_54_codes_are_stable_and_have_severities() {
    // R-3.1.54
    let all: Vec<&str> = Code::ALL.iter().map(|c| c.as_str()).collect();
    assert_eq!(
        all,
        [
            "invalid-frontmatter",
            "malformed-token",
            "invalid-date",
            "invalid-token-value",
            "invalid-recurrence",
            "duplicate-id",
            "broken-link",
            "broken-heading-link",
            "broken-task-link",
            "missing-next-instance",
            "unknown-project",
            "duplicate-project-key",
            "invalid-project-key",
            "unportable-path",
            "path-not-nfc",
            "case-collision",
            "conflict-callout",
            "non-canonical-task",
            // Added by R-3.1.59 (attachments; docs/proposals/attachments.md §Q8(a)).
            "unused-attachment",
            // Added by R-3.1.36 (docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md).
            "single-note-project",
            "note-outside-project",
            // Added by R-3.1.62 (docs/decisions/2026-11-27-task-times-are-stored-in-utc-and-shown-in-the-viewer-s-zone.md).
            "floating-time",
        ]
    );
    for c in Code::ALL {
        assert_eq!(serde_json::to_value(c).unwrap(), c.as_str());
    }
    assert_eq!(Code::DuplicateId.severity(), Severity::Error);
    assert_eq!(Code::BrokenLink.severity(), Severity::Warning);
    assert_eq!(Code::NonCanonicalTask.severity(), Severity::Info);
    assert_eq!(Code::UnusedAttachment.severity(), Severity::Info);
    assert_eq!(Code::SingleNoteProject.severity(), Severity::Warning);
    assert_eq!(Code::NoteOutsideProject.severity(), Severity::Info);
    assert_eq!(Code::FloatingTime.severity(), Severity::Info);
}

#[test]
fn r_3_1_59_unused_attachments_are_information_only() {
    // R-3.1.59 (proposal attachments §Q8(a)): files in the attachments folder nothing links to;
    // files elsewhere, linked ones (any form, letter case ignored) and notes are not reported.
    let n = notes(&[
        (
            "a.md",
            "![[attachments/used.png]] [[Named.PDF]] [m](attachments/sub/deep.txt)\n",
        ),
        ("attachments/note.md", "# A note in the folder\n"),
    ]);
    let set = NoteSet::new(&n, VaultPath::new("Inbox.md").unwrap());
    let files: Vec<String> = [
        "a.md",
        "attachments/note.md",
        "attachments/used.png",
        "attachments/named.pdf",
        "attachments/sub/deep.txt",
        "attachments/unused.png",
        "attachments/sub/old.zip",
        "elsewhere/loose.png",
        ".mimirbase/config.toml",
    ]
    .map(str::to_owned)
    .to_vec();
    let folder = VaultPath::new("attachments").unwrap();
    let d = lint_vault(&set, &files, &folder);
    assert_eq!(
        codes(&d),
        [
            ("attachments/sub/old.zip", None, "unused-attachment"),
            ("attachments/unused.png", None, "unused-attachment"),
        ]
    );
    assert!(d.iter().all(|x| x.severity == Severity::Info));
    // `lint` alone does not look for them.
    assert_eq!(codes(&lint(&set, &files)), []);
    // Another folder.
    let d = lint_vault(&set, &files, &VaultPath::new("elsewhere").unwrap());
    assert_eq!(
        codes(&d),
        [("elsewhere/loose.png", None, "unused-attachment")]
    );
}

#[test]
fn r_3_1_55_task_and_token_problems() {
    // R-3.1.55
    let n = notes(&[(
        "a.md",
        "- [ ] A @due(tomorrow) @every(sometimes) @p(9) @project(nope) @id(t-aaaa)\n- [ ] B @due(2026 and @p(1). `@due(x)` @x(y\n- [X] C @id(t-aaaa)\n- [ ] Canonical @due(2026-11-28) @id(t-bbbb)\n",
    )]);
    let set = NoteSet::new(&n, VaultPath::new("Inbox.md").unwrap());
    let d = lint(&set, &[]);
    assert_eq!(
        codes(&d),
        [
            ("a.md", Some(1), "invalid-date"),
            ("a.md", Some(1), "invalid-token-value"),
            ("a.md", Some(1), "invalid-recurrence"),
            ("a.md", Some(1), "unknown-project"),
            ("a.md", Some(2), "malformed-token"),
            ("a.md", Some(2), "malformed-token"),
            ("a.md", Some(3), "duplicate-id"),
            ("a.md", Some(3), "non-canonical-task"),
        ]
    );
    let malformed: Vec<_> = d
        .iter()
        .filter(|x| x.code == Code::MalformedToken)
        .map(|x| x.message.as_str())
        .collect();
    assert_eq!(malformed.len(), 2);
    assert!(malformed[0].contains("@due(2026") && malformed[1].contains("@p(1)."));
    assert_eq!(&n[0].source()[d[0].span.unwrap().range()], "@due(tomorrow)");
    assert!(d.iter().all(|x| x.severity == x.code.severity()));
}

#[test]
fn r_3_1_62_times_without_a_zone_are_information_only() {
    // R-3.1.62: a floating time is reported as information; `Z`, offsets and dates are not,
    // and a vault with floating times stays lint-clean (no errors or warnings).
    let (n, d) = lint_one(
        "- [ ] A @start(2026-11-27T08:00) @due(2026-11-28T15:00) @remind(2026-11-28T14:00) @id(t-aaaa)\n- [ ] B @start(2026-11-27) @due(2026-11-28T14:00Z) @remind(2026-11-28T13:00+01:00) @id(t-bbbb)\n- [x] C @done(2026-11-27) @id(t-cccc)\n",
    );
    assert_eq!(
        codes(&d),
        [
            ("a.md", Some(1), "floating-time"),
            ("a.md", Some(1), "floating-time"),
            ("a.md", Some(1), "floating-time"),
        ]
    );
    assert!(d.iter().all(|x| x.severity == Severity::Info));
    assert_eq!(
        &n[0].source()[d[1].span.unwrap().range()],
        "@due(2026-11-28T15:00)"
    );
    assert!(d[1].message.contains("15:00"), "{}", d[1].message);
}

#[test]
fn r_3_1_55_links_recurrence_projects_and_callouts() {
    // R-3.1.55
    let n = notes(&[
        (
            "a.md",
            "# A\n## Real\n[[b]] [[b#Real]] [[A#Real]] [[b#Missing]] [[nope]] [[@t-0001]] [[@t-9999]] ![[pic.png]] ![[gone.png]] [x](b.md) [y](sub/none.md) [z](img/pic.png) [w](https://x)\n",
        ),
        (
            "b.md",
            "# B\n## Real\n- [x] Rec @every(day) @done(2026-11-20) @id(t-0001)\n- [x] Fed @every(day) @id(t-0002)\n- [ ] Next @prev(t-0002)\n- [x] Bad id @every(day) @id(x)\n> [!conflict] Remote version\n> [!Conflict]\n",
        ),
        ("projects/p1/index.md", "---\nkey: dup\n---\n"),
        ("projects/p2/index.md", "---\nkey: dup\n---\n"),
        ("projects/p3/index.md", "---\nkey: a b\n---\n"),
        ("bad.md", "---\na: [\n---\n"),
    ]);
    let set = NoteSet::new(&n, VaultPath::new("Inbox.md").unwrap());
    let files = ["img/pic.png".to_owned()];
    let d = lint(&set, &files);
    assert_eq!(
        codes(&d),
        [
            ("a.md", Some(3), "broken-link"),
            ("a.md", Some(3), "broken-link"),
            ("a.md", Some(3), "broken-link"),
            ("a.md", Some(3), "broken-heading-link"),
            ("a.md", Some(3), "broken-task-link"),
            ("b.md", Some(3), "missing-next-instance"),
            ("b.md", Some(6), "invalid-token-value"),
            ("b.md", Some(7), "conflict-callout"),
            ("b.md", Some(8), "conflict-callout"),
            ("bad.md", Some(1), "invalid-frontmatter"),
            ("projects/p2/index.md", None, "duplicate-project-key"),
            ("projects/p3/index.md", None, "invalid-project-key"),
        ]
    );
    let broken: Vec<_> = d
        .iter()
        .filter(|x| x.code == Code::BrokenLink)
        .map(|x| x.message.as_str())
        .collect();
    assert_eq!(broken.len(), 3, "{broken:?}");
    // Without a file list, links to attachments are not checked.
    let d = lint(&set, &[]);
    assert!(
        !d.iter()
            .any(|x| x.message.contains("pic.png") || x.message.contains("gone.png"))
    );
    assert!(d.iter().any(|x| x.message.contains("sub/none.md")));
    assert!(
        broken.iter().any(|m| m.contains("`nope`"))
            && broken.iter().any(|m| m.contains("gone.png"))
            && broken.iter().any(|m| m.contains("sub/none.md"))
    );
}

#[test]
fn r_3_1_55_paths() {
    // R-3.1.55
    let n = notes(&[("Plan.md", "x\n")]);
    let set = NoteSet::new(&n, VaultPath::new("Inbox.md").unwrap());
    let files = [
        "Plan.md".to_owned(),
        "plan.md".to_owned(),
        "con.md".to_owned(),
        "cafe\u{0301}.md".to_owned(),
        "a:b.png".to_owned(),
    ];
    let d = lint(&set, &files);
    assert_eq!(
        codes(&d),
        [
            ("a:b.png", None, "unportable-path"),
            ("cafe\u{0301}.md", None, "path-not-nfc"),
            ("con.md", None, "unportable-path"),
            ("plan.md", None, "case-collision"),
        ]
    );
}

#[test]
fn r_3_1_56_fix_writes_canonical_forms() {
    // R-3.1.56
    let n = notes(&[
        (
            "a.md",
            "intro\n- [X] Rec @id(t-aaaa) @every(day) @zz(1)\n- [ ] Second @id(t-aaaa) @p(2)  copy\n- [ ] Fine @id(t-bbbb)\nend\n",
        ),
        ("b.md", "---\nid: n-1111\n---\n"),
        ("c.md", "---\nid: n-1111\n---\n- [ ] Bad @due(nope)\n"),
    ]);
    let set = NoteSet::new(&n, VaultPath::new("Inbox.md").unwrap());
    let out = fix_on(&set, 0);
    let text = |path: &str| {
        let FileChange::Edit { edits, .. } = out
            .changes
            .iter()
            .find(|c| c.path().as_str() == path)
            .unwrap()
        else {
            unreachable!()
        };
        apply_edits(
            n.iter().find(|x| x.path.as_str() == path).unwrap().source(),
            edits,
        )
        .unwrap()
    };
    assert_eq!(
        text("a.md"),
        "intro\n- [ ] Rec @due(2026-11-26) @every(day) @prev(t-aaaa) @id(t-300000) @zz(1)\n- [x] Rec @every(day) @done(2026-11-25) @id(t-aaaa) @zz(1)\n- [ ] Second copy @p(2) @id(t-100000)\n- [ ] Fine @id(t-bbbb)\nend\n"
    );
    assert_eq!(
        text("c.md"),
        "---\nid: n-200000\n---\n- [ ] Bad @due(nope)\n"
    );
    assert!(out.changes.iter().all(|c| c.path().as_str() != "b.md"));
    // After the fix, only problems that need a person remain.
    let fixed = notes(&[
        ("a.md", &text("a.md")),
        ("b.md", n[1].source()),
        ("c.md", &text("c.md")),
    ]);
    let set = NoteSet::new(&fixed, VaultPath::new("Inbox.md").unwrap());
    assert_eq!(codes(&lint(&set, &[])), [("c.md", Some(4), "invalid-date")]);
    assert_eq!(fix_on(&set, 9).changes, []);
}

#[test]
fn helpers() {
    assert_eq!(without_code("a `b` c ``d`e`` f `g"), "a  c  f `g");
    assert!(is_conflict_callout("  >  [!CONFLICT] x"));
    assert!(!is_conflict_callout("[!conflict]"));
}

/// The notes after applying `out`'s edits.
fn fixed_notes(n: &[ParsedNote], out: &OpOutcome) -> Vec<ParsedNote> {
    n.iter()
        .map(|x| {
            let text = out
                .changes
                .iter()
                .find_map(|c| match c {
                    FileChange::Edit { path, edits } if path == &x.path => {
                        Some(apply_edits(x.source(), edits).unwrap())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| x.source().to_owned());
            ParsedNote::parse(x.path.clone(), text)
        })
        .collect()
}

fn fix_line() -> impl proptest::strategy::Strategy<Value = String> {
    use proptest::prelude::*;
    (
        prop::sample::select(vec![' ', 'x', 'X', '-']),
        "[a-zé]{1,5}",
        prop::option::of(prop::sample::select(vec![
            "@id(t-aaaa)",
            "@id(t-bbbb)",
            "@id(bad)",
        ])),
        prop::option::of(prop::sample::select(vec!["@every(day)", "@every(nope)"])),
        prop::option::of(prop::sample::select(vec![
            "@done(2026-11-20)",
            "@p(2)",
            "`a @p(1)`",
            "[[N @p(3)]]",
            "@zz(1)",
        ])),
    )
        .prop_map(|(s, title, id, every, extra)| {
            let mut line = format!("- [{s}]");
            for part in [extra, Some(title.as_str()), id, every]
                .into_iter()
                .flatten()
            {
                line.push(' ');
                line.push_str(part);
            }
            line
        })
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig { cases: 128, ..Default::default() })]

    /// R-3.1.56: fixing again after applying a fix changes nothing; R-3.1.41: every line that
    /// is not a task line is kept, in order, and only instance lines are added.
    #[test]
    fn r_3_1_56_fix_is_idempotent_and_line_local(
        files in proptest::collection::vec(
            (proptest::collection::vec(
                proptest::prop_oneof![fix_line(), proptest::string::string_regex("[a-z ]{0,6}").unwrap()],
                0..6,
            ), proptest::prelude::any::<bool>()),
            1..4,
        ),
    ) {
        use proptest::prop_assert;
        use proptest::prop_assert_eq;
        let texts: Vec<(String, String)> = files
            .iter()
            .enumerate()
            .map(|(i, (lines, crlf))| {
                let nl = if *crlf { "\r\n" } else { "\n" };
                let mut t = lines.join(nl);
                t.push_str(nl);
                (format!("n{i}.md"), t)
            })
            .collect();
        let refs: Vec<(&str, &str)> = texts.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
        let n = notes(&refs);
        let set = NoteSet::new(&n, VaultPath::new("Inbox.md").unwrap());
        let out = fix_on(&set, 0);
        let after = fixed_notes(&n, &out);
        for (before, now) in n.iter().zip(&after) {
            let other = |x: &ParsedNote| -> Vec<String> {
                x.source()
                    .lines()
                    .filter(|l| parse_task_line(l).is_none())
                    .map(str::to_owned)
                    .collect()
            };
            prop_assert_eq!(other(before), other(now));
            prop_assert!(now.tasks.len() >= before.tasks.len());
        }
        let set = NoteSet::new(&after, VaultPath::new("Inbox.md").unwrap());
        let again = fix_on(&set, 1000);
        prop_assert!(again.changes.is_empty(), "{:?}", again.changes);
    }
}

#[test]
fn r_3_2_28_lint_and_rename_scale_to_ten_thousand_notes() {
    // R-3.2.28 (10,000 notes): link resolution is a lookup, so lint and a note rename stay
    // fast; they were quadratic.
    let files: Vec<(String, String)> = (0..10_000)
        .map(|i| {
            (
                format!("n/{i}.md"),
                format!(
                    "# Note {i}\n- [ ] t @id(t-{i:06})\n[[{}]] [[Note {}]] [x]({}.md) [[@t-{:06}]]\n",
                    (i + 1) % 10_000,
                    (i + 7) % 10_000,
                    (i + 3) % 10_000,
                    (i + 5) % 10_000
                ),
            )
        })
        .collect();
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(p, t)| (p.as_str(), t.as_str()))
        .collect();
    let n = notes(&refs);
    let set = NoteSet::new(&n, VaultPath::new("Inbox.md").unwrap());
    let started = std::time::Instant::now();
    let d = lint(&set, &[]);
    assert!(d.iter().all(|x| x.code != Code::BrokenLink), "{d:?}");
    let out = crate::ops::rename_note_links(
        &set,
        &VaultPath::new("n/5.md").unwrap(),
        &VaultPath::new("m/five.md").unwrap(),
    )
    .unwrap();
    assert_ne!(out.changes.len(), 0);
    assert!(
        started.elapsed() < std::time::Duration::from_secs(20),
        "took {:?}",
        started.elapsed()
    );
}

#[test]
fn r_3_1_36_single_note_projects_and_notes_outside_projects_are_reported() {
    // R-3.1.36, R-3.1.55, R-3.1.56 (proposal projects-tasks-notes-ux §Q1(a), §Q4(a)): a note
    // with `type: project` that is not a folder's index.md is reported with where `--fix`
    // moves it; a note directly in `projects/` gets a hint; a taken folder is left alone.
    let n = notes(&[
        (
            "projects/Website.md",
            "---\ntype: project\n---\n# Website relaunch\n",
        ),
        ("projects/Loose.md", "# Loose\n"),
        (
            "index.md",
            "---\ntype: project\nkey: home\n---\n# Home base\n",
        ),
        ("Ops.md", "---\ntype: project\n---\n# Ops\n"),
        ("projects/ops/index.md", "# Ops folder\n"),
        (
            "projects/real/index.md",
            "---\ntype: project\n---\n# Real\n",
        ),
    ]);
    let set = NoteSet::new(&n, VaultPath::new("Inbox.md").unwrap());
    let d = lint(&set, &[]);
    assert_eq!(
        codes(&d),
        [
            ("Ops.md", None, "single-note-project"),
            ("index.md", None, "single-note-project"),
            ("projects/Loose.md", None, "note-outside-project"),
            ("projects/Website.md", None, "single-note-project"),
        ]
    );
    assert!(d[0].message.contains("can't be moved"), "{}", d[0].message);
    assert!(d[3].message.contains("projects/Website/index.md"));
    let moves = project_moves(&set);
    let summary: Vec<_> = moves
        .iter()
        .map(|m| (m.from.as_str(), m.to.as_str(), m.key.as_deref()))
        .collect();
    assert_eq!(
        summary,
        [
            ("index.md", "projects/Home base/index.md", None),
            (
                "projects/Website.md",
                "projects/Website/index.md",
                Some("website-relaunch")
            ),
        ]
    );
}

#[test]
fn r_3_1_56_moved_projects_with_one_title_keep_their_numbered_keys() {
    // R-3.1.56, R-3.1.38: two single-note projects titled alike had `website-relaunch` and
    // `website-relaunch-2` in path order; each move writes its own, never the same one twice.
    let n = notes(&[
        ("a/Site.md", "---\ntype: project\n---\n# Website relaunch\n"),
        (
            "x/Notes.md",
            "---\ntype: project\n---\n# Website relaunch\n",
        ),
    ]);
    let set = NoteSet::new(&n, VaultPath::new("Inbox.md").unwrap());
    let keys: Vec<_> = project_moves(&set)
        .iter()
        .map(|m| (m.to.as_str().to_owned(), m.key.clone()))
        .collect();
    assert_eq!(
        keys,
        [
            (
                "projects/Site/index.md".to_owned(),
                Some("website-relaunch".to_owned())
            ),
            (
                "projects/Notes/index.md".to_owned(),
                Some("website-relaunch-2".to_owned())
            ),
        ]
    );
}

#[test]
fn r_3_1_56_lint_promises_only_the_moves_the_fix_makes() {
    // R-3.1.56: two notes that would move to the same folder; only the first is moved, so only
    // the first is told it will be.
    let n = notes(&[
        ("a/Web.md", "---\ntype: project\n---\n# Web\n"),
        ("b/Web.md", "---\ntype: project\n---\n# Web\n"),
    ]);
    let set = NoteSet::new(&n, VaultPath::new("Inbox.md").unwrap());
    let d = lint(&set, &[]);
    assert_eq!(project_moves(&set).len(), 1);
    assert!(
        d[0].message.contains("projects/Web/index.md"),
        "{}",
        d[0].message
    );
    assert!(d[1].message.contains("can't be moved"), "{}", d[1].message);
}
