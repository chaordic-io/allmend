// SPDX-License-Identifier: AGPL-3.0-or-later
//! Starting procedures and continuing runs (R-3.1.77 to R-3.1.80, R-3.10.43).

use jiff::civil::{Date, Time, date, time};
use proptest::prelude::*;
use std::fmt::Write as _;

use super::*;
use crate::format::procedure::tests::ONBOARDING;
use crate::format::{ParsedNote, apply_edits};
use crate::index::{Index, IndexConfig};

/// Ids 1, 2, 3, … as the ops tests make them.
struct Seq(u64);
impl IdGen for Seq {
    fn next_u64(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }
}

const PROC: &str = "procedures/Client onboarding.md";

fn p(s: &str) -> VaultPath {
    VaultPath::new(s).unwrap()
}

fn day() -> Date {
    date(2026, 12, 1)
}

fn at() -> Time {
    time(9, 0, 0, 0)
}

/// A vault: path → text.
#[derive(Clone)]
struct Vault(Vec<(String, String)>);

impl Vault {
    fn new(files: &[(&str, &str)]) -> Self {
        Self(
            files
                .iter()
                .map(|(p, t)| ((*p).to_owned(), (*t).to_owned()))
                .collect(),
        )
    }

    fn notes(&self) -> Vec<ParsedNote> {
        self.0
            .iter()
            .map(|(path, text)| ParsedNote::parse(p(path), text.clone()))
            .collect()
    }

    fn text(&self, path: &str) -> &str {
        &self.0.iter().find(|(p, _)| p == path).unwrap().1
    }

    /// Runs `op` and applies what it gives, its line endings adopted as the session does.
    fn run(
        &mut self,
        g: &mut Seq,
        op: &dyn Fn(&NoteSet<'_>, &mut dyn IdGen) -> Result<OpOutcome, OpError>,
    ) -> Result<OpOutcome, OpError> {
        let notes = self.notes();
        let set = NoteSet::new(&notes, p("Inbox.md"));
        let out = crate::ops::adopt_line_endings(&set, op(&set, g)?);
        for c in &out.changes {
            match c {
                FileChange::Edit { path, edits } => {
                    let n = notes.iter().find(|n| &n.path == path).unwrap();
                    let text = apply_edits(n.source(), edits).unwrap();
                    self.0
                        .iter_mut()
                        .find(|(q, _)| q == path.as_str())
                        .unwrap()
                        .1 = text;
                }
                FileChange::Create { path, content } => {
                    self.0.push((path.as_str().to_owned(), content.clone()));
                }
            }
        }
        Ok(out)
    }

    fn start(&mut self, g: &mut Seq, inputs: &[(&str, &str)]) -> Result<OpOutcome, OpError> {
        self.start_from(g, PROC, inputs)
    }

    /// Starts the procedure at `procedure` into the Inbox.
    fn start_from(
        &mut self,
        g: &mut Seq,
        procedure: &str,
        inputs: &[(&str, &str)],
    ) -> Result<OpOutcome, OpError> {
        let inputs: Vec<(String, String)> = inputs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        let path = p(procedure);
        self.run(g, &|s, g| {
            start_procedure(
                s,
                &RunStart {
                    procedure: &path,
                    target: None,
                    inputs: &inputs,
                    title: None,
                    date: day(),
                    time: at(),
                },
                g,
            )
        })
    }

    /// Decides the task titled `title` in `path` with `option`.
    fn decide(&mut self, g: &mut Seq, path: &str, title: &str, option: &str) -> OpOutcome {
        let notes = self.notes();
        let index = notes
            .iter()
            .find(|n| n.path.as_str() == path)
            .unwrap()
            .tasks
            .iter()
            .rposition(|t| t.title == title && t.status == TaskStatus::Open)
            .unwrap_or_else(|| panic!("no open `{title}` in {}", self.text(path)));
        self.decide_at(g, path, index, option)
    }

    /// Decides the task at `index` of `path`, whatever its status, with `option`.
    fn decide_at(&mut self, g: &mut Seq, path: &str, index: usize, option: &str) -> OpOutcome {
        let r = TaskRef {
            path: p(path),
            index,
        };
        let when = DateValue::Date(date(2026, 12, 3));
        self.run(g, &|s, g| {
            decide(s, &r, option, &when, &TimeZone::UTC, None, g)
        })
        .unwrap()
    }
}

fn onboarding() -> Vault {
    Vault::new(&[(PROC, ONBOARDING), ("Inbox.md", "# Inbox\n")])
}

#[test]
fn r_3_1_78_the_example_starts_as_a_run() {
    // R-3.1.78: one task for the run in the Inbox (a vault-wide procedure, §Q2 (a)), linked to
    // the procedure and marked `@procedure`, its inputs as `Inputs:` lines, the main path's
    // steps as subtasks filled in, every task with a new id, the step after the decision
    // blocked by it; the procedure is not written. R-3.1.81 added the procedure's version
    // (`@procedure-version`) to the run's line, in the canonical order of unknown keys.
    let mut v = onboarding();
    let out = v
        .start(&mut Seq(0), &[("client", "Acme"), ("Plan Owner", "sam")])
        .unwrap();
    assert_eq!(out.changes.len(), 1);
    assert_eq!(out.changes[0].path(), &p("Inbox.md"));
    assert_eq!(
        v.text("Inbox.md"),
        "# Inbox\n- [ ] Client onboarding: Acme [[Client onboarding]] @id(t-100000) @procedure-version(8aea93b8) @procedure(procedures/Client onboarding.md)\n  Inputs:\n  - client: Acme\n  - plan owner: sam\n  - [ ] Create the shared folder for Acme @id(t-200000)\n  - [ ] Send the welcome pack @assign(sam) @due(2026-12-03) @id(t-300000)\n  - [ ] Decide: which plan is Acme on? @assign(sam) @id(t-400000)\n    - [ ] Standard → [[Client onboarding#Standard setup]] @id(t-500000)\n    - [ ] Enterprise → [[Client onboarding#Enterprise setup]] @id(t-600000)\n  - [ ] Kick-off call with Acme @blocked-by(t-400000) @id(t-700000)\n"
    );
    assert_eq!(out.task_id.unwrap().as_str(), "t-100000");
    assert_eq!(v.text(PROC), ONBOARDING);
}

#[test]
fn r_3_1_79_deciding_adds_only_the_chosen_branch_nested_and_looping() {
    // R-3.1.79: the chosen option's section goes in right after the decision, the option gets
    // `@continued`, the kick-off call now waits on the branch's last step; a nested decision
    // continues the same way, a loop adds its section again, and the branches not chosen never
    // appear. Since R-3.1.79's amendment (assumed 2026-12-01, review question app-ui-tasks#1)
    // the option not chosen is cancelled with the completion; it was left open before.
    let mut v = onboarding();
    let g = &mut Seq(0);
    v.start(g, &[("client", "Acme")]).unwrap();
    v.decide(
        g,
        "Inbox.md",
        "Decide: which plan is Acme on?",
        "enterprise",
    );
    let text = v.text("Inbox.md").to_owned();
    assert!(text.contains("    - [x] Enterprise → [[Client onboarding#Enterprise setup]] @done(2026-12-03) @id(t-600000) @continued\n"), "{text}");
    assert!(text.contains("  - [x] Decide: which plan is Acme on? @assign({{plan owner}}) @done(2026-12-03) @id(t-400000)\n    - [-] Standard → [[Client onboarding#Standard setup]] @cancelled(2026-12-03) @id(t-500000)\n    - [x] Enterprise → [[Client onboarding#Enterprise setup]] @done(2026-12-03) @id(t-600000) @continued\n  - [ ] Ask security for the review @id(t-800000)\n  - [ ] Decide: did the review pass? @id(t-900000)\n    - [ ] Yes → [[Client onboarding#Enterprise go-live]] @id(t-a00000)\n    - [ ] No → [[Client onboarding#Enterprise setup]] @id(t-b00000)\n  - [ ] Kick-off call with Acme @blocked-by(t-900000) @id(t-700000)\n"), "{text}");
    assert!(!text.contains("standard workspace"));
    // The review failed: the section comes again, after the review's decision.
    v.decide(g, "Inbox.md", "Decide: did the review pass?", "No");
    v.decide(g, "Inbox.md", "Decide: did the review pass?", "2");
    v.decide(g, "Inbox.md", "Decide: did the review pass?", "yes");
    let text = v.text("Inbox.md").to_owned();
    assert_eq!(
        text.matches("Ask security for the review").count(),
        3,
        "{text}"
    );
    assert_eq!(text.matches("Turn on SSO").count(), 1);
    assert!(!text.contains("standard workspace"));
    let notes = v.notes();
    let inbox = notes
        .iter()
        .find(|n| n.path.as_str() == "Inbox.md")
        .unwrap();
    let sso = inbox
        .tasks
        .iter()
        .find(|t| t.title == "Turn on SSO")
        .unwrap();
    let kickoff = inbox
        .tasks
        .iter()
        .find(|t| t.title == "Kick-off call with Acme")
        .unwrap();
    assert_eq!(kickoff.blocked_by(), [sso.id().unwrap().as_str()]);
    // The order reads as it happened: each pass after the decision that led to it.
    let order: Vec<&str> = inbox
        .tasks
        .iter()
        .filter(|t| t.parent == Some(0))
        .map(|t| t.title.as_str())
        .collect();
    assert_eq!(
        order,
        [
            "Create the shared folder for Acme",
            "Send the welcome pack",
            "Decide: which plan is Acme on?",
            "Ask security for the review",
            "Decide: did the review pass?",
            "Ask security for the review",
            "Decide: did the review pass?",
            "Ask security for the review",
            "Decide: did the review pass?",
            "Turn on SSO",
            "Kick-off call with Acme",
        ]
    );
    assert_eq!(v.text(PROC), ONBOARDING);
}

#[test]
fn r_3_1_79_deciding_a_decision_ticked_in_an_editor_adds_its_branch() {
    // Regression: a decision ticked `[x]` in an editor with no option ticked, then decided with
    // an option (`done --option`, `complete_task {option}`), ticked the option and added
    // nothing; the branch goes in in the same change.
    let mut v = onboarding();
    let g = &mut Seq(0);
    v.start(g, &[("client", "Acme")]).unwrap();
    let text = v.text("Inbox.md").replace(
        "- [ ] Decide: which plan is Acme on?",
        "- [x] Decide: which plan is Acme on?",
    );
    v.0.iter_mut().find(|(p, _)| p == "Inbox.md").unwrap().1 = text;
    let index = v.notes()[1]
        .tasks
        .iter()
        .position(|t| t.title.starts_with("Decide: which plan"))
        .unwrap();
    let out = v.decide_at(g, "Inbox.md", index, "enterprise");
    assert_eq!(out.changes.len(), 1);
    let text = v.text("Inbox.md").to_owned();
    assert!(text.contains("@id(t-600000) @continued\n"), "{text}");
    assert!(text.contains("Ask security for the review"), "{text}");
    // Deciding it again adds nothing more: the branch is in.
    let out = v.decide_at(g, "Inbox.md", index, "enterprise");
    assert_eq!(out.changes, Vec::new());
}

#[test]
fn r_3_1_79_deciding_reports_the_chosen_option_not_the_first_changed() {
    // Regression: `decide` reported the first option whose status changed, so choosing the
    // second option (`done --option 2`, `complete_task {option}`) named the first, just
    // cancelled; and with nothing to change it named the decision. It names the chosen option.
    let mut v = onboarding();
    let g = &mut Seq(0);
    v.start(g, &[("client", "Acme")]).unwrap();
    let decision = v.notes()[1]
        .tasks
        .iter()
        .position(|t| t.title.starts_with("Decide: which plan"))
        .unwrap();
    let chosen_id = |v: &Vault| {
        v.notes()[1]
            .tasks
            .iter()
            .find(|t| t.title.starts_with("Enterprise"))
            .and_then(crate::model::Task::id)
    };
    let out = v.decide_at(g, "Inbox.md", decision, "2");
    let id = chosen_id(&v);
    assert!(id.is_some(), "{}", v.text("Inbox.md"));
    assert_eq!(out.task_id, id);
    // Decided again by its label, with every option as it should be: still the chosen option.
    let out = v.decide_at(g, "Inbox.md", decision, "enterprise");
    assert_eq!(out.task_id, chosen_id(&v));
}

#[test]
fn r_3_1_78_a_procedure_option_written_continued_still_adds_its_branch() {
    // Regression: `@continued` (a run's own mark that a branch is in, R-3.1.79) was copied from
    // the procedure into the run, so choosing that option never added its branch.
    let procedure = ONBOARDING.replacen(
        "  - [ ] Enterprise → [[#Enterprise setup]]",
        "  - [ ] Enterprise → [[#Enterprise setup]] @continued",
        1,
    );
    assert_ne!(procedure, ONBOARDING);
    let mut v = Vault::new(&[(PROC, procedure.as_str()), ("Inbox.md", "# Inbox\n")]);
    let g = &mut Seq(0);
    v.start(g, &[("client", "Acme")]).unwrap();
    assert!(
        !v.text("Inbox.md").contains("@continued"),
        "{}",
        v.text("Inbox.md")
    );
    let index = v.notes()[1]
        .tasks
        .iter()
        .position(|t| t.title.starts_with("Decide: which plan"))
        .unwrap();
    v.decide_at(g, "Inbox.md", index, "enterprise");
    let text = v.text("Inbox.md").to_owned();
    assert!(text.contains("Ask security for the review"), "{text}");
}

#[test]
fn r_3_1_78_steps_written_ticked_go_in_open_and_never_loop() {
    // Regression (review question vault-core-format#6; R-3.1.78 and R-3.1.79 as amended,
    // assumed 2026-12-01): a procedure's steps written ticked or cancelled went into a run as
    // written, so a section whose decision was written decided, its option pointing back at the
    // section, came back pending every time it went in and was added 1 + LOOP_PASSES times.
    // A run's steps and a branch's are always written open, without `@done` or `@cancelled`.
    const LOOP: &str = "---\ntype: procedure\n---\n# Loop\n\n- [x] Prepared @done(2026-01-01)\n- [-] Skipped @cancelled(2026-01-01)\n- [ ] Again?\n  - [ ] Yes → [[#Retry]]\n\n## Retry\n- [x] Again? @done(2026-01-01)\n  - [x] Yes → [[#Retry]] @done(2026-01-01)\n";
    let mut v = Vault::new(&[("procedures/Loop.md", LOOP), ("Inbox.md", "# Inbox\n")]);
    let g = &mut Seq(0);
    v.start_from(g, "procedures/Loop.md", &[]).unwrap();
    assert!(
        v.text("Inbox.md")
            .contains("  - [ ] Prepared @id(t-200000)\n  - [ ] Skipped @id(t-300000)\n"),
        "{}",
        v.text("Inbox.md")
    );
    let text = v
        .text("Inbox.md")
        .replacen("- [ ] Again?", "- [x] Again?", 1)
        .replacen("- [ ] Yes", "- [x] Yes", 1);
    v.0.iter_mut().find(|(p, _)| p == "Inbox.md").unwrap().1 = text;
    v.run(g, &|s, g| continue_pending(s, None, day(), at(), g))
        .unwrap();
    let text = v.text("Inbox.md").to_owned();
    // The branch went in once, open: nothing in it is pending, so nothing loops.
    assert_eq!(text.matches("Again?").count(), 2, "{text}");
    assert!(
        text.contains(
            "  - [ ] Again? @id(t-600000)\n    - [ ] Yes → [[Loop#Retry]] @id(t-700000)\n"
        ),
        "{text}"
    );
    assert!(!text.contains("@done(2026-01-01)"), "{text}");
    let out = v
        .run(g, &|s, g| continue_pending(s, None, day(), at(), g))
        .unwrap();
    assert_eq!(out.changes, Vec::new());
    let notes = v.notes();
    let inbox = notes
        .iter()
        .find(|n| n.path.as_str() == "Inbox.md")
        .unwrap();
    let set = NoteSet::new(&notes, p("Inbox.md"));
    assert_eq!(
        run_view(&set, inbox, 0).unwrap().pending,
        Vec::<usize>::new()
    );
}

#[test]
fn r_3_1_4_a_run_in_a_crlf_note_keeps_its_line_endings() {
    // R-3.1.4, R-3.1.79: starting and deciding a run in a note in CRLF writes every line, the
    // changed decision's and the branch's included, in CRLF.
    let mut v = Vault::new(&[(PROC, ONBOARDING), ("Inbox.md", "# Inbox\r\n\r\nNotes\r\n")]);
    let g = &mut Seq(0);
    v.start(g, &[("client", "Acme")]).unwrap();
    v.decide(
        g,
        "Inbox.md",
        "Decide: which plan is Acme on?",
        "enterprise",
    );
    let text = v.text("Inbox.md");
    assert!(text.contains("Ask security for the review"), "{text}");
    assert!(
        text.split_inclusive('\n').all(|l| l.ends_with("\r\n")),
        "{text:?}"
    );
}

#[test]
fn r_3_1_79_an_option_without_a_section_or_a_missing_section_adds_nothing() {
    // R-3.1.79: an option without an arrow only records the choice; one naming a section the
    // procedure lacks adds nothing (lint reports it); a decision done in a plain editor is
    // continued by `continue_pending` (`lint --fix`), and several ticked options are left.
    let procedure = "---\ntype: procedure\n---\n# P\n- [ ] Pick\n  - [ ] Plain\n  - [ ] Gone → [[#Nowhere]]\n  - [ ] Here → [[#Here]]\n- [ ] After\n## Here\n- [ ] Here step\n";
    let mut v = Vault::new(&[("P.md", procedure), ("Inbox.md", "")]);
    let g = &mut Seq(0);
    let path = p("P.md");
    let start = |v: &mut Vault, g: &mut Seq| {
        v.run(g, &|s, g| {
            start_procedure(
                s,
                &RunStart {
                    procedure: &path,
                    target: None,
                    inputs: &[],
                    title: Some("Run"),
                    date: day(),
                    time: at(),
                },
                g,
            )
        })
        .unwrap();
    };
    start(&mut v, g);
    let before = v.text("Inbox.md").to_owned();
    v.decide(g, "Inbox.md", "Pick", "plain");
    assert_eq!(v.text("Inbox.md").lines().count(), before.lines().count());
    assert!(!v.text("Inbox.md").contains("@continued"));
    let mut v2 = Vault::new(&[("P.md", procedure), ("Inbox.md", "")]);
    start(&mut v2, g);
    v2.decide(g, "Inbox.md", "Pick", "Gone");
    assert!(!v2.text("Inbox.md").contains("Here step"));
    assert!(!v2.text("Inbox.md").contains("@continued"));
    // Ticked in an editor: the option and the decision, nothing else.
    let mut v3 = Vault::new(&[("P.md", procedure), ("Inbox.md", "")]);
    start(&mut v3, g);
    let edited = v3
        .text("Inbox.md")
        .replace("- [ ] Pick", "- [x] Pick")
        .replace("- [ ] Here →", "- [x] Here →");
    v3.0.iter_mut().find(|(q, _)| q == "Inbox.md").unwrap().1 = edited.clone();
    let out = v3
        .run(g, &|s, g| continue_pending(s, None, day(), at(), g))
        .unwrap();
    assert_eq!(out.changes.len(), 1);
    let text = v3.text("Inbox.md");
    assert!(
        text.contains("- [x] Here → [[P#Here]] @id(") && text.contains("@continued"),
        "{text}"
    );
    assert!(text.contains("  - [ ] Here step @id("), "{text}");
    // Nothing more is pending.
    let again = v3
        .run(g, &|s, g| continue_pending(s, None, day(), at(), g))
        .unwrap();
    assert_eq!(again.changes, Vec::new());
    // Several ticked: nothing is added.
    let mut v4 = Vault::new(&[("P.md", procedure), ("Inbox.md", "")]);
    start(&mut v4, g);
    let edited = v4
        .text("Inbox.md")
        .replace("- [ ] Pick", "- [x] Pick")
        .replace("- [ ] Here →", "- [x] Here →")
        .replace("- [ ] Plain", "- [x] Plain");
    v4.0.iter_mut().find(|(q, _)| q == "Inbox.md").unwrap().1 = edited;
    let out = v4
        .run(g, &|s, g| continue_pending(s, None, day(), at(), g))
        .unwrap();
    assert_eq!(out.changes, Vec::new());
}

#[test]
fn r_3_1_78_values_refused_together_name_no_input() {
    // R-3.1.78: values that change the steps only together are refused naming no input (the
    // message never names an empty one); a value refused alone names its input.
    let joined = "---\ntype: procedure\ninputs: [a, b]\n---\n# Joined\n- [ ] Mail {{a}}{{b}}\n";
    let mut j = Vault::new(&[("Joined.md", joined), ("Inbox.md", "# Inbox\n")]);
    let e = j
        .start_from(&mut Seq(0), "Joined.md", &[("a", "x @"), ("b", "p(high)")])
        .unwrap_err();
    assert!(matches!(e, OpError::InvalidInputs(_)), "{e:?}");
    assert_eq!(
        e.to_string(),
        "the inputs' values cannot be written into the run: together the values would change the steps"
    );
    assert_eq!(
        OpError::InvalidInput("client".into(), "it has a line break").to_string(),
        "the value of the input `client` cannot be written into the run: it has a line break"
    );
}

#[test]
fn r_3_1_78_refusals() {
    // R-3.1.78: not a procedure, an unknown input, a value that would change the steps or has
    // a line break, a target that is a procedure; a project's procedure goes into its note.
    let mut v = onboarding();
    let g = &mut Seq(0);
    assert!(matches!(
        v.start(g, &[("nobody", "x")]),
        Err(OpError::UnknownInput(n)) if n == "nobody"
    ));
    assert!(matches!(
        v.start(g, &[("client", "a\nb")]),
        Err(OpError::InvalidInput(n, _)) if n == "client"
    ));
    assert!(matches!(
        v.start(g, &[("plan owner", "sam) @p(high")]),
        Err(OpError::InvalidInput(n, _)) if n == "plan owner"
    ));
    let r = v.start(g, &[("client", "x @due(2026-01-01)")]);
    assert!(
        matches!(&r, Err(OpError::InvalidInput(n, _)) if n == "client"),
        "{r:?}"
    );
    let plain = p("Inbox.md");
    let refused = v.run(g, &|s, g| {
        start_procedure(
            s,
            &RunStart {
                procedure: &plain,
                target: None,
                inputs: &[],
                title: None,
                date: day(),
                time: at(),
            },
            g,
        )
    });
    assert!(matches!(refused, Err(OpError::NotAProcedure(_))));
    let into = Target::Note {
        path: p("PROCEDURES/client onboarding.md"),
        heading: None,
    };
    let upper = p("Procedures/CLIENT onboarding.md");
    let refused = v.run(g, &|s, g| {
        start_procedure(
            s,
            &RunStart {
                procedure: &upper,
                target: Some(&into),
                inputs: &[],
                title: None,
                date: day(),
                time: at(),
            },
            g,
        )
    });
    assert!(
        matches!(refused, Err(OpError::IntoProcedure(_))),
        "{refused:?}"
    );
    assert_eq!(v.text(PROC), ONBOARDING);
    // In a project's folder: into the project's note; the path in any letter case.
    let mut v = Vault::new(&[
        ("Web/index.md", "---\ntype: project\nkey: web\n---\n# Web\n"),
        (
            "Web/procs/Release.md",
            "---\ntype: procedure\n---\n# Release\n- [ ] Tag it\n",
        ),
    ]);
    let release = p("web/PROCS/release.md");
    let out = v
        .run(g, &|s, g| {
            start_procedure(
                s,
                &RunStart {
                    procedure: &release,
                    target: None,
                    inputs: &[],
                    title: None,
                    date: day(),
                    time: at(),
                },
                g,
            )
        })
        .unwrap();
    assert_eq!(out.changes[0].path(), &p("Web/index.md"));
    let text = v.text("Web/index.md");
    assert!(
        text.contains("- [ ] Release [[Release]] @id(")
            && text.contains(") @procedure(Web/procs/Release.md)\n  - [ ] Tag it @id("),
        "{text}"
    );
}

#[test]
fn r_3_10_43_mark_and_unmark_write_one_line() {
    // R-3.10.43: `type: procedure` added (a frontmatter made when there is none) and removed,
    // nothing else; another `type:` is refused; doing it twice writes nothing.
    let mut v = Vault::new(&[
        ("a.md", "# A\n- [ ] x\n"),
        ("b.md", "---\ntags: [x]\n---\n# B\n"),
        ("c.md", "---\ntype: project\n---\n# C\n"),
    ]);
    let g = &mut Seq(0);
    for (path, marked) in [
        ("A.md", "---\ntype: procedure\n---\n# A\n- [ ] x\n"),
        ("b.md", "---\ntags: [x]\ntype: procedure\n---\n# B\n"),
    ] {
        let at = p(path);
        v.run(g, &|s, _| mark_procedure(s, &at)).unwrap();
        let file = if path == "A.md" { "a.md" } else { path };
        assert_eq!(v.text(file), marked);
        assert_eq!(
            v.run(g, &|s, _| mark_procedure(s, &at)).unwrap().changes,
            Vec::new()
        );
        v.run(g, &|s, _| unmark_procedure(s, &at)).unwrap();
        assert!(!v.text(file).contains("procedure"));
        assert_eq!(
            v.run(g, &|s, _| unmark_procedure(s, &at)).unwrap().changes,
            Vec::new()
        );
    }
    assert_eq!(v.text("a.md"), "# A\n- [ ] x\n");
    assert_eq!(v.text("b.md"), "---\ntags: [x]\n---\n# B\n");
    let c = p("c.md");
    assert!(matches!(
        v.run(g, &|s, _| mark_procedure(s, &c)),
        Err(OpError::OtherType { .. })
    ));
}

#[test]
fn r_3_1_78_a_rename_keeps_runs_pointing_at_their_procedure() {
    // R-3.1.78, R-3.1.49: renaming or moving a procedure rewrites `@procedure` with the links.
    let mut v = onboarding();
    let g = &mut Seq(0);
    v.start(g, &[("client", "Acme")]).unwrap();
    let (old, new) = (p(PROC), p("sops/Onboarding.md"));
    v.run(g, &|s, _| crate::ops::rename_note_links(s, &old, &new))
        .unwrap();
    let text = v.text("Inbox.md");
    assert!(text.contains("@procedure(sops/Onboarding.md)"), "{text}");
    let moves = std::collections::BTreeMap::from([(p(PROC), p("x/Client onboarding.md"))]);
    let mut v = onboarding();
    v.start(g, &[]).unwrap();
    v.run(g, &|s, _| {
        Ok(crate::ops::move_links(
            s,
            &crate::ops::FileTable::new(&[]),
            &moves,
        ))
    })
    .unwrap();
    assert!(
        v.text("Inbox.md")
            .contains("@procedure(x/Client onboarding.md)")
    );
}

fn value() -> impl Strategy<Value = String> {
    "[A-Za-z0-9 .,'!?&-]{0,12}"
}

proptest! {
    /// R-3.1.78: a run never writes into the procedure; every task of it is a real task of the
    /// vault (indexed, in no template or procedure) under the task with `@procedure`; inputs
    /// and relative dates go in exactly; every id is new: no two alike, none the procedure's or
    /// another note's.
    #[test]
    fn r_3_1_78_runs_are_real_tasks_with_fresh_ids(client in value(), owner in value(), days in 0u32..400, seed in 0u64..1_000_000) {
        // R-3.1.78
        let procedure = ONBOARDING
            .replace("@due(+2d)", &format!("@due(+{days}d) @id(t-1a2b)"))
            .replace("Create the shared folder", "Create the shared folder @id(t-3c4d)");
        let mut v = Vault::new(&[(PROC, procedure.as_str()), ("Inbox.md", "- [ ] Other @id(t-5e6f)\n")]);
        let g = &mut Seq(seed);
        let out = v.start(g, &[("client", client.as_str()), ("plan owner", owner.as_str())]).unwrap();
        prop_assert!(out.changes.iter().all(|c| c.path().as_str() == "Inbox.md"));
        prop_assert_eq!(v.text(PROC), procedure.as_str());
        let index = Index::build(IndexConfig::default(), v.0.iter().map(|(p0, t)| (p(p0), t.clone())));
        let notes = v.notes();
        let inbox = notes.iter().find(|n| n.path.as_str() == "Inbox.md").unwrap();
        let root = inbox.tasks.iter().position(|t| t.token(RUN_KEY).is_some()).unwrap();
        let run: Vec<usize> = std::iter::once(root).chain(subtree(inbox, root)).collect();
        prop_assert_eq!(run.len(), 7);
        let indexed: Vec<usize> = index.tasks().filter(|t| t.note_path().as_str() == "Inbox.md").map(|t| t.position()).collect();
        let mut ids = std::collections::BTreeSet::new();
        for &i in &run {
            prop_assert!(indexed.contains(&i));
            prop_assert_eq!(run_root(inbox, i), Some(root));
            let id = inbox.tasks[i].id().unwrap().as_str().to_owned();
            prop_assert!(!["t-1a2b", "t-3c4d", "t-5e6f"].contains(&id.as_str()));
            prop_assert!(ids.insert(id));
        }
        // No step of the procedure is a task of the vault.
        prop_assert!(index.tasks().all(|t| t.note_path().as_str() != PROC));
        let text = v.text("Inbox.md");
        let client_t = client.trim();
        let owner_t = owner.trim();
        let want_folder = if client_t.is_empty() { "{{client}}".to_owned() } else { client_t.to_owned() };
        let folder_line = format!("- [ ] Create the shared folder for {want_folder} @id(");
        prop_assert!(text.contains(&folder_line), "{}", text);
        let due = day().checked_add(jiff::Span::new().days(i64::from(days))).unwrap();
        let due_token = format!("@due({due})");
        prop_assert!(text.contains(&due_token), "{}", text);
        if !owner_t.is_empty() {
            let assign_token = format!("@assign({owner_t})");
            prop_assert!(text.contains(&assign_token));
            prop_assert!(!text.contains("{{plan owner}}"));
        }
    }

    /// R-3.1.79: every option of every decision adds exactly its section's steps, after the
    /// decision, and nothing of the other sections; the run's other text is kept.
    #[test]
    fn r_3_1_79_each_option_adds_exactly_its_section(choice in 0usize..2, sizes in prop::collection::vec(0usize..4, 2)) {
        // R-3.1.79
        let mut procedure = "---\ntype: procedure\n---\n# P\n- [ ] Before\n- [ ] Choose\n  - [ ] A → [[#A]]\n  - [ ] B → [[#B]]\n- [ ] After\n".to_owned();
        for (s, n) in ["A", "B"].iter().zip(&sizes) {
            let _ = writeln!(procedure, "## {s}");
            for k in 0..*n {
                let _ = writeln!(procedure, "- [ ] {s} step {k}");
            }
        }
        let mut v = Vault::new(&[("P.md", procedure.as_str()), ("Inbox.md", "Intro\n")]);
        let g = &mut Seq(7);
        let path = p("P.md");
        v.run(g, &|s, g| start_procedure(s, &RunStart { procedure: &path, target: None, inputs: &[], title: None, date: day(), time: at() }, g)).unwrap();
        let before = v.text("Inbox.md").to_owned();
        let label = ["A", "B"][choice];
        v.decide(g, "Inbox.md", "Choose", label);
        let after = v.text("Inbox.md");
        let other = ["B", "A"][choice];
        prop_assert_eq!(after.matches(&format!("{label} step")).count(), sizes[choice]);
        prop_assert_eq!(after.matches(&format!("{other} step")).count(), 0);
        // Every line of the run before is still there, in order.
        let mut lines = after.lines();
        for l in before.lines() {
            let title = l.trim_start().trim_start_matches("- [ ] ");
            let key = title.split(" @").next().unwrap();
            prop_assert!(lines.any(|x| x.contains(key)), "{} missing in {}", l, after);
        }
        prop_assert!(after.starts_with("Intro\n"));
    }

    /// R-3.1.78, R-3.1.79 (assumed 2026-12-01, review question vault-core-format#6): every task
    /// a run or a branch adds is open and has no `@done` or `@cancelled`, whatever the
    /// procedure's steps say; their titles and other tokens are as written.
    #[test]
    fn r_3_1_78_every_task_a_run_or_a_branch_adds_is_open(
        main in prop::collection::vec((0usize..3, any::<bool>(), 0usize..3), 1..4),
        branch in prop::collection::vec((0usize..3, any::<bool>(), 0usize..3), 1..4),
        decision in 0usize..3,
        option in 0usize..3,
    ) {
        // R-3.1.78
        let step = |out: &mut String, indent: &str, title: &str, status: usize, token: bool| {
            let (mark, tok) = [(' ', ""), ('x', " @done(2026-01-01)"), ('-', " @cancelled(2026-01-02)")][status];
            let tok = if token { if tok.is_empty() { " @done(2026-01-03)" } else { tok } } else { "" };
            let _ = writeln!(out, "{indent}- [{mark}] {title} @p(high){tok}");
        };
        let mut procedure = "---\ntype: procedure\n---\n# P\n".to_owned();
        for (k, (st, tok, sub)) in main.iter().enumerate() {
            step(&mut procedure, "", &format!("Main {k}"), *st, *tok);
            step(&mut procedure, "  ", &format!("Main {k} sub"), *sub, *tok);
        }
        let (mark, _) = [(' ', ""), ('x', ""), ('-', "")][decision];
        let _ = writeln!(procedure, "- [{mark}] Choose");
        step(&mut procedure, "  ", "A → [[#A]]", option, true);
        procedure.push_str("## A\n");
        for (k, (st, tok, sub)) in branch.iter().enumerate() {
            step(&mut procedure, "", &format!("Branch {k}"), *st, *tok);
            step(&mut procedure, "  ", &format!("Branch {k} sub"), *sub, *tok);
        }
        let mut v = Vault::new(&[("P.md", procedure.as_str()), ("Inbox.md", "Intro\n")]);
        let g = &mut Seq(3);
        let path = p("P.md");
        v.run(g, &|s, g| start_procedure(s, &RunStart { procedure: &path, target: None, inputs: &[], title: Some("Run"), date: day(), time: at() }, g)).unwrap();
        let open = |v: &Vault, want: usize| -> Result<(), TestCaseError> {
            let notes = v.notes();
            let inbox = notes.iter().find(|n| n.path.as_str() == "Inbox.md").unwrap();
            let added: Vec<&crate::model::Task> = inbox.tasks.iter()
                .filter(|t| t.title.starts_with("Main") || t.title.starts_with("Branch") || t.title.starts_with("Choose") || t.title.starts_with("A →"))
                .collect();
            prop_assert_eq!(added.len(), want, "{}", inbox.source());
            for t in added {
                prop_assert_eq!(t.status, TaskStatus::Open, "{}", inbox.source());
                prop_assert!(t.token("done").is_none() && t.token("cancelled").is_none(), "{}", inbox.source());
                prop_assert!(t.title == "Choose" || t.token("p").is_some(), "{}", inbox.source());
            }
            Ok(())
        };
        let run_tasks = main.len() * 2 + 2;
        open(&v, run_tasks)?;
        // Nothing of the run is pending: no branch goes in until the decision is decided.
        let out = v.run(g, &|s, g| continue_pending(s, None, day(), at(), g)).unwrap();
        prop_assert_eq!(out.changes, Vec::new());
        v.decide(g, "Inbox.md", "Choose", "A");
        let notes = v.notes();
        let inbox = notes.iter().find(|n| n.path.as_str() == "Inbox.md").unwrap();
        let added: Vec<&crate::model::Task> = inbox.tasks.iter().filter(|t| t.title.starts_with("Branch")).collect();
        prop_assert_eq!(added.len(), branch.len() * 2, "{}", inbox.source());
        for t in added {
            prop_assert_eq!(t.status, TaskStatus::Open, "{}", inbox.source());
            prop_assert!(t.token("done").is_none() && t.token("cancelled").is_none(), "{}", inbox.source());
        }
    }

    /// The composed edits of a completion and its branch rewrite only the lines that change:
    /// applying them gives the text after both, and every edit is a whole-line one.
    #[test]
    fn r_3_1_79_line_edits_give_the_new_text(old in prop::collection::vec("[ab]{0,2}", 0..8), new in prop::collection::vec("[ab]{0,2}", 0..8)) {
        // R-3.1.79
        let old: String = old.iter().flat_map(|l| [l.as_str(), "\n"]).collect();
        let new: String = new.iter().flat_map(|l| [l.as_str(), "\n"]).collect();
        let edits = crate::format::line_edits(&old, &new);
        prop_assert_eq!(apply_edits(&old, &edits).unwrap(), new.clone());
        for e in &edits {
            prop_assert!(e.range.start == 0 || old.as_bytes()[e.range.start - 1] == b'\n');
        }
        prop_assert!(crate::format::line_edits(&old, &old).is_empty());
    }

    /// R-3.1.4, R-3.1.79: in a note whose lines end in a mix of LF and CRLF, edited into a text
    /// whose new lines end in LF (as an op writes them), the edits are whole-line ones and give
    /// the new text's lines, and a stretch that replaces only CRLF lines writes its lines in
    /// CRLF.
    #[test]
    fn r_3_1_79_line_edits_keep_a_notes_line_endings(
        old in prop::collection::vec(("[ab]{0,2}", any::<bool>()), 0..8),
        plan in prop::collection::vec((0u8..4, "[ab]{0,2}"), 0..10),
    ) {
        let old_lines: Vec<String> = old
            .iter()
            .map(|(l, crlf)| format!("{l}{}", if *crlf { "\r\n" } else { "\n" }))
            .collect();
        let old: String = old_lines.concat();
        // `new`: each old line kept as it is, changed (LF), or dropped; LF lines inserted.
        let mut new = String::new();
        let mut next = old_lines.iter();
        for (what, text) in &plan {
            match what {
                0 => new.push_str(next.next().map_or("", String::as_str)),
                1 => {
                    if next.next().is_some() {
                        let _ = writeln!(new, "{text}c");
                    }
                }
                2 => {
                    next.next();
                }
                _ => {
                    let _ = writeln!(new, "{text}i");
                }
            }
        }
        for rest in next {
            new.push_str(rest);
        }
        let edits = crate::format::line_edits(&old, &new);
        let result = apply_edits(&old, &edits).unwrap();
        let bare = |t: &str| t.replace("\r\n", "\n");
        prop_assert_eq!(bare(&result), bare(&new));
        for e in &edits {
            prop_assert!(e.range.start == 0 || old.as_bytes()[e.range.start - 1] == b'\n');
            prop_assert!(e.range.end == e.range.start || old.as_bytes()[e.range.end - 1] == b'\n');
            let reference = &old[e.range.range()];
            let all_crlf = !reference.is_empty()
                && reference.split_inclusive('\n').all(|l| l.ends_with("\r\n"));
            if all_crlf {
                prop_assert!(
                    e.replacement.split_inclusive('\n').all(|l| l.ends_with("\r\n")),
                    "{:?} for {:?}", e.replacement, reference
                );
            }
        }
        if !old.contains('\r') {
            prop_assert_eq!(result, new);
        }
    }
}

#[test]
fn r_3_1_78_a_procedure_saved_as_md_in_upper_case_is_linked_by_its_name() {
    // R-3.1.78, R-3.1.3: the link candidates drop `.md` in any letter case, so a procedure saved
    // as `.MD` whose title and file name another note shares is linked by its path, not left
    // without a link.
    let notes = [
        ParsedNote::parse(
            p("procedures/Release.MD"),
            "---\ntype: procedure\n---\n- [ ] Tag\n",
        ),
        ParsedNote::parse(p("other/Release.md"), "Notes\n"),
    ];
    let set = NoteSet::new(&notes, p("Inbox.md"));
    assert_eq!(
        procedure_link(&set, &p("procedures/Release.MD")).as_deref(),
        Some("procedures/Release")
    );
}
