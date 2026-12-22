// SPDX-License-Identifier: AGPL-3.0-or-later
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
        None,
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
            // `note-outside-project` went with the projects folder
            // (docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md).
            // Added by R-3.1.62 (docs/decisions/2026-11-27-task-times-are-stored-in-utc-and-shown-in-the-viewer-s-zone.md).
            "floating-time",
            // Added by R-3.3.72 (docs/decisions/2026-11-27-agents-md-keeps-a-managed-block-and-the-full-guide-is-genera.md).
            "agents-md-unmanaged",
            // Added by R-3.1.65 and R-3.1.67 (docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md,
            // docs/decisions/2026-11-28-done-and-archived-projects-leave-the-lists-behind-a-status-f.md).
            "unknown-status",
            "status-on-closed-task",
            "invalid-project-status",
            // Added by R-3.1.70 (docs/proposals/agent-collaboration.md step 2).
            "unknown-blocker",
            "blocker-cycle",
            // Added by R-3.1.74 (docs/proposals/notes-round.md step 3).
            "daily-note-pattern",
            // Added by R-3.1.80 (docs/proposals/procedures.md steps 1 to 3).
            "procedure-missing-section",
            "procedure-unknown-input",
            "procedure-invalid-inputs",
            "unknown-procedure",
            "procedure-branch-pending",
            "procedure-loop",
            // Added by R-3.1.84 (docs/proposals/people-and-agents-list.md §3.9).
            "invalid-members-file",
            "invalid-member-entry",
            "members-file-on-server",
            // Added by R-3.1.86 and R-3.1.87 (docs/proposals/bring-your-own-sync.md step 3).
            "sync-conflict-copy",
            "possible-sync-conflict-copy",
            "git-conflict-markers",
            // Added by R-3.3.122 (step 12n).
            "git-tracks-local-state",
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
    assert_eq!(Code::FloatingTime.severity(), Severity::Info);
    assert_eq!(Code::AgentsMdUnmanaged.severity(), Severity::Info);
    assert_eq!(Code::UnknownStatus.severity(), Severity::Warning);
    assert_eq!(Code::StatusOnClosedTask.severity(), Severity::Info);
    assert_eq!(Code::InvalidProjectStatus.severity(), Severity::Warning);
    assert_eq!(Code::UnknownBlocker.severity(), Severity::Warning);
    assert_eq!(Code::BlockerCycle.severity(), Severity::Warning);
    // R-3.1.80: a missing section is an error, the other procedure codes warnings.
    assert_eq!(Code::ProcedureMissingSection.severity(), Severity::Error);
    assert_eq!(Code::ProcedureLoop.severity(), Severity::Warning);
    assert_eq!(Code::ProcedureBranchPending.severity(), Severity::Warning);
    // R-3.1.84: the three collaborators-file codes are all warnings.
    assert_eq!(Code::InvalidMembersFile.severity(), Severity::Warning);
    assert_eq!(Code::InvalidMemberEntry.severity(), Severity::Warning);
    assert_eq!(Code::MembersFileOnServer.severity(), Severity::Warning);
    // R-3.1.86: a conflict copy is a warning; R-3.1.87: so are git's markers.
    assert_eq!(Code::SyncConflictCopy.severity(), Severity::Warning);
    assert_eq!(Code::GitConflictMarkers.severity(), Severity::Warning);
    // A possible OneDrive copy is a note: said, not counted as a problem.
    assert_eq!(Code::PossibleSyncConflictCopy.severity(), Severity::Info);
    // R-3.3.122: git tracking this computer's state is a warning: it needs a person's fix.
    assert_eq!(Code::GitTracksLocalState.severity(), Severity::Warning);
}

#[test]
fn r_3_1_70_blockers_are_linted() {
    // R-3.1.70, R-3.1.55: an id no task has warns `unknown-blocker` (once per value, a set), an
    // invalid one `invalid-token-value`; every task of a cycle, a task blocked by itself
    // included, warns `blocker-cycle`; a chain into a cycle and a done blocker are fine.
    let n = notes(&[
        (
            "a.md",
            "- [ ] A @blocked-by(t-bbbb) @id(t-aaaa)\n\
             - [ ] B @blocked-by(t-aaaa) @id(t-bbbb)\n\
             - [ ] C @blocked-by(t-aaaa) @blocked-by(t-zzzz) @blocked-by(t-zzzz) @id(t-cccc)\n\
             - [ ] D @blocked-by(t-dddd) @id(t-dddd)\n\
             - [ ] E @blocked-by(nope) @blocked-by(t-ffff)\n",
        ),
        ("b.md", "- [x] F @id(t-ffff)\n"),
    ]);
    let d = lint(&NoteSet::new(&n, VaultPath::new("Inbox.md").unwrap()), &[]);
    assert_eq!(
        codes(&d),
        [
            ("a.md", Some(1), "blocker-cycle"),
            ("a.md", Some(2), "blocker-cycle"),
            ("a.md", Some(3), "unknown-blocker"),
            ("a.md", Some(4), "blocker-cycle"),
            ("a.md", Some(5), "invalid-token-value"),
        ]
    );
    let unknown = d.iter().find(|x| x.code == Code::UnknownBlocker).unwrap();
    assert_eq!(
        &n[0].source()[unknown.span.unwrap().range()],
        "@blocked-by(t-zzzz)"
    );
}

#[test]
fn r_3_1_70_closed_tasks_blockers_are_not_linted() {
    // R-3.1.70 (review question vault-core-format, Q6; docs/decisions/2026-12-21-the-owner-
    // answers-the-21-open-review-questions.md): a done or cancelled task's blockers affect
    // nothing (R-3.2.34), so a missing one warns no `unknown-blocker` and its edges make no
    // `blocker-cycle`: a cycle of closed tasks, and one closed only by a closed task's edge,
    // warn nothing. An open task's missing blocker and an all-open cycle still warn.
    let n = notes(&[(
        "a.md",
        "- [x] Ship @blocked-by(t-gone) @id(t-aaaa)\n\
         - [-] Drop @blocked-by(t-gone) @id(t-bbbb)\n\
         - [x] C @blocked-by(t-dddd) @id(t-cccc)\n\
         - [x] D @blocked-by(t-cccc) @id(t-dddd)\n\
         - [ ] E @blocked-by(t-ffff) @id(t-eeee)\n\
         - [x] F @blocked-by(t-eeee) @id(t-ffff)\n\
         - [ ] G @blocked-by(t-gone) @blocked-by(t-hhhh) @id(t-gggg)\n\
         - [ ] H @blocked-by(t-gggg) @id(t-hhhh)\n",
    )]);
    let d = lint(&NoteSet::new(&n, VaultPath::new("Inbox.md").unwrap()), &[]);
    assert_eq!(
        codes(&d),
        [
            ("a.md", Some(7), "unknown-blocker"),
            ("a.md", Some(7), "blocker-cycle"),
            ("a.md", Some(8), "blocker-cycle"),
        ]
    );
}

#[test]
fn r_3_1_65_and_r_3_1_67_statuses_are_linted() {
    // R-3.1.65: an open task's status the vault does not define warns, one on a closed task is
    // information; R-3.1.67: a project status none of the four warns.
    let notes = notes(&[
        (
            "Inbox.md",
            "- [ ] A @status(blocked)\n- [ ] B @status(Someday)\n- [x] C @status(Waiting)\n- [-] D @status(Nope)\n- [ ] E\n",
        ),
        (
            "p/index.md",
            "---\ntype: project\nstatus: shelved\n---\n# P\n",
        ),
        (
            "q/index.md",
            "---\ntype: project\nstatus: Archived\n---\n# Q\n",
        ),
    ]);
    let set = NoteSet::new(&notes, VaultPath::new("Inbox.md").unwrap());
    let d = lint(&set, &[]);
    assert_eq!(
        codes(&d),
        [
            ("Inbox.md", Some(2), "unknown-status"),
            ("Inbox.md", Some(3), "status-on-closed-task"),
            ("Inbox.md", Some(4), "status-on-closed-task"),
            ("p/index.md", Some(3), "invalid-project-status"),
        ]
    );
    // The vault's own statuses decide (R-3.1.65).
    let own = lint_vault(
        &set,
        &[],
        &VaultPath::new("attachments").unwrap(),
        &["Someday".to_owned()],
        None,
    );
    assert_eq!(
        codes(&own)
            .into_iter()
            .filter(|c| c.2 == "unknown-status")
            .collect::<Vec<_>>(),
        [("Inbox.md", Some(1), "unknown-status")]
    );
}

#[test]
fn r_3_1_67_a_project_status_that_is_no_string_warns() {
    // R-3.1.67: any value other than the four counts as active and warns, a list or a number
    // too; missing or empty does not.
    let notes = notes(&[
        (
            "a/index.md",
            "---\ntype: project\nstatus: [done]\n---\n# A\n",
        ),
        ("b/index.md", "---\ntype: project\nstatus: 1\n---\n# B\n"),
        ("c/index.md", "---\ntype: project\nstatus:\n---\n# C\n"),
        ("d/index.md", "---\ntype: project\nstatus: ''\n---\n# D\n"),
    ]);
    let set = NoteSet::new(&notes, VaultPath::new("Inbox.md").unwrap());
    let d = lint(&set, &[]);
    assert_eq!(
        codes(&d),
        [
            ("a/index.md", Some(3), "invalid-project-status"),
            ("b/index.md", Some(3), "invalid-project-status"),
        ]
    );
    assert!(
        d[0].message.contains("`status: [\"done\"]`"),
        "{}",
        d[0].message
    );
    assert!(d[1].message.contains("`status: 1`"), "{}", d[1].message);
}

#[test]
fn r_3_1_65_unknown_status_in_a_vault_without_statuses_says_so() {
    // R-3.1.65: `statuses = []` is allowed; the message names no empty list.
    let notes = notes(&[("Inbox.md", "- [ ] A @status(Blocked)\n")]);
    let set = NoteSet::new(&notes, VaultPath::new("Inbox.md").unwrap());
    let d = lint_vault(
        &set,
        &[],
        &VaultPath::new("attachments").unwrap(),
        &[],
        None,
    );
    let unknown: Vec<&Diagnostic> = d
        .iter()
        .filter(|x| x.code.as_str() == "unknown-status")
        .collect();
    assert_eq!(unknown.len(), 1);
    assert_eq!(
        unknown[0].message,
        "the vault defines no statuses; `Blocked` is shown as written"
    );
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
        ".allmend/config.toml",
    ]
    .map(str::to_owned)
    .to_vec();
    let folder = VaultPath::new("attachments").unwrap();
    let d = lint_vault(
        &set,
        &files,
        &folder,
        &crate::vault::default_statuses(),
        None,
    );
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
    let d = lint_vault(
        &set,
        &files,
        &VaultPath::new("elsewhere").unwrap(),
        &crate::vault::default_statuses(),
        None,
    );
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
        "- [ ] A @due(tomorrow) @every(sometimes) @p(9) @project(nope) @id(t-aaaa)\n- [ ] B @due(2026 and @p(high). `@due(x)` @x(y\n- [X] C @id(t-aaaa)\n- [ ] Canonical @due(2026-11-28) @id(t-bbbb)\n",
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
    assert!(malformed[0].contains("@due(2026") && malformed[1].contains("@p(high)."));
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
        (
            "projects/p1/index.md",
            "---\ntype: project\nkey: dup\n---\n",
        ),
        (
            "projects/p2/index.md",
            "---\ntype: project\nkey: dup\n---\n",
        ),
        (
            "projects/p3/index.md",
            "---\ntype: project\nkey: a b\n---\n",
        ),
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
            "intro\n- [X] Rec @id(t-aaaa) @every(day) @zz(1)\n- [ ] Second @id(t-aaaa) @p(medium)  copy\n- [ ] Fine @id(t-bbbb)\nend\n",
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
        "intro\n- [ ] Rec @due(2026-11-26) @every(day) @prev(t-aaaa) @id(t-300000) @zz(1)\n- [x] Rec @every(day) @done(2026-11-25) @id(t-aaaa) @zz(1)\n- [ ] Second copy @p(medium) @id(t-100000)\n- [ ] Fine @id(t-bbbb)\nend\n"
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
            "@p(medium)",
            "`a @p(high)`",
            "[[N @p(low)]]",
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
fn r_3_1_36_single_note_projects_are_reported_with_their_move_beside_them() {
    // R-3.1.36, R-3.1.55, R-3.1.56: a note with `type: project` that is not a folder's
    // index.md is reported with where `--fix` moves it: `<Name>/index.md` in the folder it is in
    // (docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md;
    // before it, into `projects/`, and a note directly in `projects/` was reported as
    // `note-outside-project`, which is gone). A taken folder is left alone.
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
        ("ops/index.md", "# Ops folder\n"),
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
            ("projects/Website.md", None, "single-note-project"),
        ]
    );
    assert!(d[0].message.contains("can't be moved"), "{}", d[0].message);
    assert!(
        d[1].message.contains("`Home base/index.md`"),
        "{}",
        d[1].message
    );
    assert!(d[2].message.contains("projects/Website/index.md"));
    let moves = project_moves(&set);
    let summary: Vec<_> = moves
        .iter()
        .map(|m| (m.from.as_str(), m.to.as_str(), m.key.as_deref()))
        .collect();
    assert_eq!(
        summary,
        [
            ("index.md", "Home base/index.md", None),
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
                "a/Site/index.md".to_owned(),
                Some("website-relaunch".to_owned())
            ),
            (
                "x/Notes/index.md".to_owned(),
                Some("website-relaunch-2".to_owned())
            ),
        ]
    );
}

#[test]
fn r_3_1_56_lint_promises_only_the_moves_the_fix_makes() {
    // R-3.1.56: two notes that would move to the same folder (letter case ignored); only the
    // first is moved, so only the first is told it will be.
    let n = notes(&[
        ("a/Web.md", "---\ntype: project\n---\n# Web\n"),
        ("a/web.md", "---\ntype: project\n---\n# Web\n"),
    ]);
    let set = NoteSet::new(&n, VaultPath::new("Inbox.md").unwrap());
    let d: Vec<_> = lint(&set, &[])
        .into_iter()
        .filter(|d| d.code == Code::SingleNoteProject)
        .collect();
    assert_eq!(project_moves(&set).len(), 1);
    assert!(d[0].message.contains("a/Web/index.md"), "{}", d[0].message);
    assert!(d[1].message.contains("can't be moved"), "{}", d[1].message);
}

#[test]
fn r_3_3_72_an_agents_md_without_the_managed_block_is_information() {
    // R-3.3.72: only the root AGENTS.md, only without a complete block, information only.
    let n = notes(&[
        ("AGENTS.md", "# Our own rules\n"),
        ("sub/AGENTS.md", "# Elsewhere\n"),
    ]);
    let d = lint(&NoteSet::new(&n, VaultPath::new("Inbox.md").unwrap()), &[]);
    assert_eq!(codes(&d), [("AGENTS.md", None, "agents-md-unmanaged")]);
    assert_eq!(d[0].severity, Severity::Info);
    assert!(d[0].message.contains("allmend help agents"));
    let managed = notes(&[(
        "AGENTS.md",
        &format!("Preface\n{}", crate::vault::AGENTS_MD),
    )]);
    let d = lint(
        &NoteSet::new(&managed, VaultPath::new("Inbox.md").unwrap()),
        &[],
    );
    assert_eq!(codes(&d), Vec::<(&str, Option<u32>, &str)>::new());
}

#[test]
fn r_3_1_74_lint_reports_a_daily_note_pattern_that_names_no_note() {
    // R-3.1.74: a warning on the config file, never on a good pattern (the default, or one
    // without a day).
    assert_eq!(lint_config(&crate::vault::VaultConfig::default()), []);
    let mut config = crate::vault::VaultConfig {
        daily_note: "journal/{yyyy}.md".into(),
        ..Default::default()
    };
    assert_eq!(lint_config(&config), []);
    config.daily_note = "daily/{date}.md".into();
    let d = lint_config(&config);
    assert_eq!(
        codes(&d),
        [(".allmend/config.toml", None, "daily-note-pattern")]
    );
    assert_eq!(d[0].severity, Severity::Warning);
    assert!(d[0].message.contains("`{date}`"), "{}", d[0].message);
}

/// `fix` with `templates` as the templates folder.
fn fix_with_templates(set: &NoteSet<'_>) -> OpOutcome {
    fix(
        set,
        Some(&VaultPath::new("templates").unwrap()),
        date(2026, 11, 25),
        &jiff::tz::TimeZone::UTC,
        &mut Seq(1),
    )
    .unwrap()
}

#[test]
fn r_3_1_75_fix_leaves_template_tasks_alone() {
    // R-3.1.75: a template's tasks are no tasks, so `lint --fix` neither renumbers the real
    // task whose id a template copied, nor rewrites or repeats a template task's line.
    let real = "# Plan\n\n- [ ] Ship @id(t-1a2b)\n";
    let template = "# Plan\n\n- [ ] Ship @id(t-1a2b)\n- [ ] Review   @due({{date+1d}})\n- [x] Weekly @every(week) @due(2026-11-20)\n";
    let n = notes(&[("templates/Plan.md", template), ("work/Plan.md", real)]);
    let set = NoteSet::new(&n, VaultPath::new("Inbox.md").unwrap());
    assert_eq!(fix_with_templates(&set).changes, []);
}

#[test]
fn r_3_1_75_a_run_written_in_a_template_is_no_run() {
    // R-3.1.75, R-3.1.77, R-3.1.80: a template (or a procedure) that shows a finished example
    // run holds no tasks: `lint --fix` never continues it, and lint gives it no run checks.
    let procedure =
        "---\ntype: procedure\n---\n# P\n- [ ] Pick\n  - [ ] A → [[#A]]\n## A\n- [ ] A step\n";
    let example = "# Example\n- [ ] Run [[P]] @procedure(P.md)\n  - [x] Pick\n    - [x] A → [[P#A]]\n- [ ] Lost @procedure(Gone.md)\n";
    let shown = format!(
        "{procedure}## Example\n- [ ] Run @procedure(P.md)\n  - [x] Pick\n    - [x] A → [[#A]]\n"
    );
    let n = notes(&[
        ("P.md", procedure),
        ("Q.md", &shown),
        ("templates/Example.md", example),
    ]);
    let set = NoteSet::new(&n, VaultPath::new("Inbox.md").unwrap());
    assert_eq!(fix_with_templates(&set).changes, [], "nothing continued");
    let templates = VaultPath::new("templates").unwrap();
    let d = lint_vault(
        &set,
        &[],
        &VaultPath::new("attachments").unwrap(),
        &[],
        Some(&templates),
    );
    let runs: Vec<(&str, Option<u32>, &str)> = codes(&d)
        .into_iter()
        .filter(|c| c.2.starts_with("procedure-branch") || c.2 == "unknown-procedure")
        .collect();
    assert_eq!(runs, []);
}

#[test]
fn r_3_1_75_templates_are_not_linted_as_tasks() {
    // R-3.1.75 (notes-round §Q2 (a), assumed 2026-11-30, not confirmed): a template's tasks
    // hold `{{…}}` in tokens and ids a copy drops; lint looks at none of them, and a link with
    // a variable is no broken link. Its other links are checked, and the same note outside the
    // templates folder is linted as usual.
    let template = "# Meeting\n\n- [ ] Send @due({{date+1d}}) @p({{p}}) @id(t-dupe) @blocked-by(t-gone)\n- [ ] [[{{title}} notes]] and [[Missing]]\n";
    let notes = vec![
        ParsedNote::parse(VaultPath::new("templates/Meeting.md").unwrap(), template),
        ParsedNote::parse(
            VaultPath::new("Real.md").unwrap(),
            "# Real\n\n- [ ] Task @id(t-dupe)\n",
        ),
    ];
    let set = NoteSet::new(&notes, VaultPath::new("Inbox.md").unwrap());
    let attachments = VaultPath::new("attachments").unwrap();
    let statuses = crate::vault::default_statuses();
    let templates = VaultPath::new("templates").unwrap();
    let d = lint_vault(&set, &[], &attachments, &statuses, Some(&templates));
    assert_eq!(
        codes(&d),
        [("templates/Meeting.md", Some(4), "broken-link")]
    );
    let as_note = lint_vault(&set, &[], &attachments, &statuses, None);
    let found: Vec<&str> = codes(&as_note).into_iter().map(|c| c.2).collect();
    for code in ["invalid-date", "duplicate-id", "unknown-blocker"] {
        assert!(found.contains(&code), "{code}: {found:?}");
    }
}

#[test]
fn r_3_1_80_a_procedure_is_checked_as_a_procedure() {
    // R-3.1.80, R-3.1.77: no task checks on a procedure's steps (relative dates, `{{…}}` in
    // tokens, ids), a `{{…}}` link is no broken link; an option naming no `##` section, a
    // `{{…}}` that is no input, and an `inputs:` that is no list of names are reported.
    let procedure = "---\ntype: procedure\ninputs: [client, {bad: 1}]\n---\n# P\n\n- [ ] Call {{client}} @due(+2d) @assign({{owner}}) @id(t-dupe) [[{{client}} notes]]\n- [ ] Pick\n  - [ ] A → [[#A]]\n  - [ ] Gone → [[#Nowhere]]\n  - [ ] Deep → [[#Deeper]]\n## A\n### Deeper\n- [ ] {{date}} {{ CLIENT }}\n";
    let n = notes(&[
        ("P.md", procedure),
        ("Real.md", "# Real\n- [ ] Task @id(t-dupe)\n"),
    ]);
    let set = NoteSet::new(&n, VaultPath::new("Inbox.md").unwrap());
    let d = lint_vault(
        &set,
        &[],
        &VaultPath::new("attachments").unwrap(),
        &crate::vault::default_statuses(),
        None,
    );
    assert_eq!(
        codes(&d),
        [
            ("P.md", Some(1), "procedure-invalid-inputs"),
            ("P.md", Some(7), "procedure-unknown-input"),
            ("P.md", Some(10), "broken-heading-link"),
            ("P.md", Some(10), "procedure-missing-section"),
            ("P.md", Some(11), "procedure-missing-section"),
        ]
    );
    assert_eq!(
        d.iter()
            .find(|x| x.code == Code::ProcedureMissingSection)
            .unwrap()
            .severity,
        Severity::Error
    );
    // `lint` (no settings) reads procedures the same way.
    let linted = lint(&set, &[]);
    let plain: Vec<&str> = codes(&linted).into_iter().map(|c| c.2).collect();
    assert!(
        !plain.contains(&"invalid-date") && !plain.contains(&"duplicate-id"),
        "{plain:?}"
    );
}

#[test]
fn r_3_1_80_runs_are_checked_and_fixed() {
    // R-3.1.80, R-3.1.79: a `@procedure` naming no procedure, a decision done with its branch
    // missing (one ticked: `lint --fix` adds it; several: left), a section added more than ten
    // times.
    let procedure = "---\ntype: procedure\n---\n# P\n- [ ] Pick\n  - [ ] A → [[#A]]\n  - [ ] B → [[#B]]\n## A\n- [ ] A step\n## B\n- [ ] B step\n";
    let mut looped = "- [ ] Looping @procedure(P.md) @id(t-100001)\n".to_owned();
    for _ in 0..11 {
        looped.push_str("  - [x] Pick\n    - [x] A → [[P#A]] @continued\n    - [ ] B → [[P#B]]\n");
    }
    let run = "# Inbox\n- [ ] Run [[P]] @procedure(p) @id(t-200001)\n  - [x] Pick @id(t-200002)\n    - [x] A → [[P#A]]\n    - [ ] B → [[P#B]]\n  - [ ]   After  @blocked-by(t-200002) @id(t-200003)\n- [ ] Both @procedure(P.md)\n  - [x] Pick\n    - [x] A → [[P#A]]\n    - [x] B → [[P#B]]\n- [ ] Lost @procedure(Gone.md)\n";
    let n = notes(&[("P.md", procedure), ("Inbox.md", run), ("Loop.md", &looped)]);
    let set = NoteSet::new(&n, VaultPath::new("Inbox.md").unwrap());
    let d = lint(&set, &[]);
    let found: Vec<(&str, Option<u32>, &str)> = codes(&d)
        .into_iter()
        .filter(|c| c.2 != "non-canonical-task")
        .collect();
    assert_eq!(
        found,
        [
            ("Inbox.md", Some(3), "procedure-branch-pending"),
            ("Inbox.md", Some(8), "procedure-branch-pending"),
            ("Inbox.md", Some(11), "unknown-procedure"),
            ("Loop.md", Some(1), "procedure-loop"),
        ]
    );
    // `--fix` adds the branch after the decision and moves the waiting step onto it, in the
    // same outcome as the canonical rewrite of that step's line.
    let out = fix_on(&set, 40);
    let inbox = out
        .changes
        .iter()
        .find(|c| c.path().as_str() == "Inbox.md")
        .unwrap();
    let FileChange::Edit { edits, .. } = inbox else {
        panic!("{inbox:?}")
    };
    let text = apply_edits(run, edits).unwrap();
    assert!(
        text.contains(
            "    - [x] A → [[P#A]] @continued\n    - [ ] B → [[P#B]]\n  - [ ] A step @id(t-"
        ) && text.contains("  - [ ] After @blocked-by(t-")
            && !text.contains("@blocked-by(t-200002)")
            && !text.contains("B step"),
        "{text}"
    );
    let fixed = notes(&[
        ("P.md", procedure),
        ("Inbox.md", &text),
        ("Loop.md", &looped),
    ]);
    let again = lint(
        &NoteSet::new(&fixed, VaultPath::new("Inbox.md").unwrap()),
        &[],
    );
    let pending: Vec<u32> = again
        .iter()
        .filter(|x| x.code == Code::ProcedureBranchPending)
        .filter_map(|x| x.line)
        .collect();
    assert_eq!(
        pending.len(),
        1,
        "only the ambiguous one is left: {again:?}"
    );
}

/// A note with one git conflict block in which both sides edited the same task (so its `@id`
/// is on each side), with lines `lint --fix` would otherwise rewrite.
const MARKED: &str = "# Plan\n\
- [ ] Shared  @id(t-cccc) @p(high)\n\
<<<<<<< HEAD\n\
- [X] Call Bob @id(t-aaaa) @p(medium)  now\n\
=======\n\
- [ ] Call Bob @id(t-aaaa) @due(2026-12-04)\n\
>>>>>>> a1b2c3 (theirs)\n\
- [x] Daily @id(t-dddd) @every(day)\n";

#[test]
fn r_3_1_56_and_r_3_1_87_fix_leaves_a_note_with_git_markers_byte_identical() {
    // Assumed 2026-12-03, not confirmed (review question vault-core-format#2): fix rewrites
    // nothing in a note with whole marker blocks, as it leaves conflict callouts for a person.
    // The same lines in a note without markers are fixed, so the fix had work to do.
    let plain = "- [X] Call Bob @id(t-bbbb) @p(medium)  now\n- [ ] Again @id(t-bbbb)\n";
    let n = notes(&[("a.md", MARKED), ("b.md", plain)]);
    let set = NoteSet::new(&n, VaultPath::new("Inbox.md").unwrap());
    let out = fix_on(&set, 0);
    assert!(
        out.changes.iter().all(|c| c.path().as_str() != "a.md"),
        "{:?}",
        out.changes
    );
    let fixed = fixed_notes(&n, &out);
    assert_eq!(fixed[0].source(), MARKED);
    assert_ne!(fixed[1].source(), plain);
    // Fixing again changes nothing.
    let set = NoteSet::new(&fixed, VaultPath::new("Inbox.md").unwrap());
    assert_eq!(fix_on(&set, 9).changes, []);
}

#[test]
fn r_3_1_87_duplicate_id_is_not_reported_across_the_sides_of_git_markers() {
    // Assumed 2026-12-03, not confirmed (review question vault-core-format#2): each side of a
    // block is a version of the note, so an id once in each side is one task.
    let (_, d) = lint_one(MARKED);
    assert!(d.iter().all(|x| x.code != Code::DuplicateId), "{d:?}");
    assert!(crate::sync_tools::markers::has_markers(MARKED));
    // With a base (diff3) too.
    let diff3 = MARKED.replace(
        "=======\n",
        "||||||| base\n- [ ] Call Bob @id(t-aaaa)\n=======\n",
    );
    let (_, d) = lint_one(&diff3);
    assert!(d.iter().all(|x| x.code != Code::DuplicateId), "{d:?}");
}

#[test]
fn r_3_1_87_duplicate_id_only_in_the_diff3_base_is_not_reported() {
    // Assumed 2026-12-03, not confirmed (R-3.1.87): the base is only the merge's ancestor, no
    // version a person keeps, so an id there and outside the block is no duplicate. Here each
    // device gave the second task its own new id after both had `t-aaaa` twice.
    let text = "# Plan\n\
- [ ] A @id(t-aaaa)\n\
<<<<<<< HEAD\n\
- [ ] B @id(t-bbbb)\n\
||||||| base\n\
- [ ] B @id(t-aaaa)\n\
=======\n\
- [ ] B @id(t-eeee)\n\
>>>>>>> a1b2c3 (theirs)\n";
    assert!(crate::sync_tools::markers::has_markers(text));
    let (_, d) = lint_one(text);
    assert!(d.iter().all(|x| x.code != Code::DuplicateId), "{d:?}");
}

#[test]
fn r_3_1_87_duplicate_id_twice_on_the_second_side_is_reported_there() {
    // Assumed 2026-12-03, not confirmed (R-3.1.87): once in the first version and twice in the
    // second, the second version has the duplicate, reported on its second line.
    let twice = MARKED.replace(
        ">>>>>>> a1b2c3",
        "- [ ] Call Bob again @id(t-aaaa)\n>>>>>>> a1b2c3",
    );
    let (_, d) = lint_one(&twice);
    assert_eq!(
        codes(&d)
            .into_iter()
            .filter(|c| c.2 == "duplicate-id")
            .collect::<Vec<_>>(),
        [("a.md", Some(7), "duplicate-id")],
        "{d:?}"
    );
}

#[test]
fn r_3_1_87_duplicate_id_is_still_reported_within_one_side_of_git_markers() {
    // Twice on one side: a duplicate in that version.
    let twice = MARKED.replace("=======\n", "- [ ] Call Bob again @id(t-aaaa)\n=======\n");
    let (_, d) = lint_one(&twice);
    assert_eq!(
        codes(&d)
            .into_iter()
            .filter(|c| c.2 == "duplicate-id")
            .collect::<Vec<_>>(),
        [("a.md", Some(5), "duplicate-id")],
        "{d:?}"
    );
    // On one side and outside the block (in every version): a duplicate too.
    let outside = format!("{MARKED}- [ ] Elsewhere @id(t-aaaa)\n");
    let (_, d) = lint_one(&outside);
    assert_eq!(
        codes(&d)
            .into_iter()
            .filter(|c| c.2 == "duplicate-id")
            .collect::<Vec<_>>(),
        [("a.md", Some(9), "duplicate-id")],
        "{d:?}"
    );
    // In another note: a duplicate across notes, as ever.
    let n = notes(&[("a.md", MARKED), ("b.md", "- [ ] Other @id(t-aaaa)\n")]);
    let d = lint(&NoteSet::new(&n, VaultPath::new("Inbox.md").unwrap()), &[]);
    assert_eq!(
        codes(&d)
            .into_iter()
            .filter(|c| c.2 == "duplicate-id")
            .collect::<Vec<_>>(),
        [("b.md", Some(1), "duplicate-id")],
        "{d:?}"
    );
}
