// SPDX-License-Identifier: AGPL-3.0-or-later
//! Procedure notes and runs as text (R-3.1.77, R-3.1.78, R-3.1.79).

use proptest::prelude::*;

use super::*;
use crate::paths::VaultPath;

/// The proposal's example (docs/proposals/procedures.md §3).
pub(crate) const ONBOARDING: &str = "---
type: procedure
inputs: [client, plan owner]
---
# Client onboarding

- [ ] Create the shared folder for {{client}}
- [ ] Send the welcome pack @assign({{plan owner}}) @due(+2d)
- [ ] Decide: which plan is {{client}} on? @assign({{plan owner}})
  - [ ] Standard → [[#Standard setup]]
  - [ ] Enterprise → [[#Enterprise setup]]
- [ ] Kick-off call with {{client}}

## Standard setup
- [ ] Turn on the standard workspace

## Enterprise setup
- [ ] Ask security for the review
- [ ] Decide: did the review pass?
  - [ ] Yes → [[#Enterprise go-live]]
  - [ ] No → [[#Enterprise setup]]

## Enterprise go-live
- [ ] Turn on SSO
";

fn parse(path: &str, text: &str) -> ParsedNote {
    ParsedNote::parse(VaultPath::new(path).unwrap(), text)
}

fn titles(note: &ParsedNote, steps: &[usize]) -> Vec<String> {
    steps.iter().map(|&i| note.tasks[i].title.clone()).collect()
}

#[test]
fn r_3_1_77_the_example_is_read() {
    // R-3.1.77: the main path before the first `##`, each `##` a branch, decisions with their
    // options and sections, the inputs in order.
    let note = parse("procedures/Client onboarding.md", ONBOARDING);
    let p = Procedure::read(&note).unwrap();
    assert_eq!(p.title, "Client onboarding");
    assert_eq!(p.inputs, ["client", "plan owner"]);
    assert!(!p.inputs_invalid);
    assert_eq!(
        titles(&note, &p.main),
        [
            "Create the shared folder for {{client}}",
            "Send the welcome pack",
            "Decide: which plan is {{client}} on?",
            "Kick-off call with {{client}}",
        ]
    );
    let names: Vec<&str> = p.sections.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names,
        ["Standard setup", "Enterprise setup", "Enterprise go-live"]
    );
    assert_eq!(
        titles(&note, &p.section("enterprise SETUP").unwrap().steps),
        [
            "Ask security for the review",
            "Decide: did the review pass?"
        ]
    );
    assert_eq!(p.decisions.len(), 2);
    let first = &p.decisions[0];
    assert_eq!(
        note.tasks[first.task].title,
        "Decide: which plan is {{client}} on?"
    );
    let opts: Vec<(&str, Option<&str>)> = first
        .options
        .iter()
        .map(|o| (o.label.as_str(), o.section.as_deref()))
        .collect();
    assert_eq!(
        opts,
        [
            ("Standard", Some("Standard setup")),
            ("Enterprise", Some("Enterprise setup"))
        ]
    );
    assert_eq!(p.input("Plan  Owner"), Some("plan owner"));
    assert!(p.section("Nowhere").is_none());
}

#[test]
fn r_3_1_77_options_without_an_arrow_and_deeper_headings() {
    // R-3.1.77: an option without an arrow records the choice; `->` is an arrow too; a `###`
    // inside a section belongs to it; a `#` heading returns to the main path; a step that
    // has subtasks but no arrow is no decision.
    let note = parse(
        "p.md",
        "---\ntype: procedure\n---\n# P\n- [ ] One\n  - [ ] Sub\n- [ ] Pick\n  - [ ] A -> [[#Sec]]\n  - [ ] B\n## Sec\n### Deeper\n- [ ] In sec\n# Back\n- [ ] Main again\n",
    );
    let p = Procedure::read(&note).unwrap();
    assert_eq!(titles(&note, &p.main), ["One", "Pick", "Main again"]);
    assert_eq!(titles(&note, &p.section("sec").unwrap().steps), ["In sec"]);
    assert_eq!(p.decisions.len(), 1);
    let o = &p.decisions[0].options;
    assert_eq!(o[0].label, "A");
    assert_eq!(o[0].section.as_deref(), Some("Sec"));
    assert_eq!(o[1].label, "B");
    assert_eq!(o[1].section, None);
}

#[test]
fn r_3_1_77_only_a_note_marked_procedure_is_one() {
    // R-3.1.77 (§Q0 (a)): `type: procedure` exactly; no folder makes a note a procedure.
    for text in [
        "# P\n- [ ] x\n  - [ ] a → [[#S]]\n## S\n",
        "---\ntype: project\n---\n# P\n",
        "---\ntype: Procedure\n---\n# P\n",
        "---\ntype: [procedure]\n---\n# P\n",
        "---\ntype procedure\n---\n# P\n",
        "```\n---\ntype: procedure\n---\n```\n",
    ] {
        let note = parse("procedures/P.md", text);
        assert!(Procedure::read(&note).is_none(), "{text}");
        assert!(!is_procedure(&note), "{text}");
    }
}

#[test]
fn r_3_1_77_inputs_that_are_no_names_are_flagged() {
    // R-3.1.77: `inputs:` is a list of names (or one name); anything else is flagged and the
    // names it does give are read; a name once.
    for (yaml, names, invalid) in [
        ("inputs: client", vec!["client"], false),
        ("inputs: [a, A, 'b c', 3]", vec!["a", "b c", "3"], false),
        ("inputs: [a, {x: 1}]", vec!["a"], true),
        ("inputs: [date, title, 'a:b', '']", vec![], true),
        ("inputs: {a: 1}", vec![], true),
        ("inputs:", vec![], false),
    ] {
        let note = parse("p.md", &format!("---\ntype: procedure\n{yaml}\n---\n# P\n"));
        let p = Procedure::read(&note).unwrap();
        assert_eq!(p.inputs, names, "{yaml}");
        assert_eq!(p.inputs_invalid, invalid, "{yaml}");
    }
}

fn vars<'a>(inputs: &'a [(String, String)], link: Option<&'a str>) -> RunVars<'a> {
    RunVars {
        inputs,
        date: jiff::civil::date(2026, 12, 1),
        time: jiff::civil::time(9, 30, 0, 0),
        title: "Onboarding: Acme",
        link,
    }
}

#[test]
fn r_3_1_78_steps_go_into_a_run_filled_in() {
    // R-3.1.78: inputs filled in (an empty one stays as written), relative dates made dates,
    // ids dropped, same-note heading links pointed at the procedure, subtasks and description
    // kept, dedented.
    let note = parse(
        "p.md",
        "---\ntype: procedure\ninputs: [client, plan owner]\n---\n# P\n- [ ] Call {{ Client }} @due(+2d) @start(-1w) @remind(+1m) @id(t-1a2b)\n  Ask about {{plan owner}} on {{date}}, see [[#Notes]]\n  - [ ] Sub {{unknown}} @due(2026-01-01) @id(t-3c4d)\n- [ ] Pick\n  - [ ] A → [[#Notes]]\n  - [ ] B ![[#Notes]]\n## Notes\n",
    );
    let p = Procedure::read(&note).unwrap();
    let inputs = vec![
        ("client".to_owned(), "Acme".to_owned()),
        ("plan owner".to_owned(), String::new()),
    ];
    let text = run_steps(&note, &p.main, &vars(&inputs, Some("procs/P")));
    assert_eq!(
        text,
        "- [ ] Call Acme @due(2026-12-03) @start(2026-11-24) @remind(2027-01-01)\n  Ask about {{plan owner}} on 2026-12-01, see [[procs/P#Notes]]\n  - [ ] Sub {{unknown}} @due(2026-01-01)\n- [ ] Pick\n  - [ ] A → [[procs/P#Notes]]\n  - [ ] B ![[procs/P#Notes]]\n"
    );
    // Without a link, heading links stay as written; no steps, no text.
    let plain = run_steps(&note, &p.main[1..], &vars(&inputs, None));
    assert_eq!(
        plain,
        "- [ ] Pick\n  - [ ] A → [[#Notes]]\n  - [ ] B ![[#Notes]]\n"
    );
    assert_eq!(run_steps(&note, &[], &vars(&inputs, None)), "");
    // A value is put in as given, never expanded again.
    let tricky = vec![("client".to_owned(), "{{date}}".to_owned())];
    let text = run_steps(&note, &p.main[..1], &vars(&tricky, None));
    assert!(text.starts_with("- [ ] Call {{date}} @due("), "{text}");
}

#[test]
fn r_3_1_78_inputs_are_written_and_read_back() {
    // R-3.1.78: `Inputs:` and one bullet per input with a value, in order.
    let inputs = vec![
        ("client".to_owned(), "Acme: EU".to_owned()),
        ("empty".to_owned(), String::new()),
        ("plan owner".to_owned(), "sam".to_owned()),
    ];
    let lines = inputs_lines(&inputs);
    assert_eq!(lines, "Inputs:\n- client: Acme: EU\n- plan owner: sam\n");
    assert_eq!(inputs_lines(&inputs[1..2]), "");
    let mut text = "- [ ] Run @procedure(p.md)\n".to_owned();
    for l in lines.lines() {
        let _ = writeln!(text, "  {l}");
    }
    text.push_str("  - [ ] Step\n");
    let note = parse("Inbox.md", &text);
    assert_eq!(
        read_inputs(&note.tasks[0]),
        [
            ("client".to_owned(), "Acme: EU".to_owned()),
            ("plan owner".to_owned(), "sam".to_owned())
        ]
    );
    assert_eq!(read_inputs(&note.tasks[1]), []);
    assert_eq!(run_root(&note, 1), Some(0));
    assert_eq!(run_procedure(&note.tasks[0]), Some("p.md"));
    assert_eq!(subtree(&note, 0), [1]);
}

#[test]
fn r_3_1_79_what_a_decided_decision_does_next() {
    // R-3.1.79: only a done decision with exactly one ticked option that points at a section
    // and is not continued yet has a branch pending; several ticked are ambiguous.
    let case = |decision: &str, a: &str, b: &str| {
        let text = format!(
            "- [ ] Run @procedure(p.md)\n  - [{decision}] Pick\n    - [{a}] A → [[p#S]]\n    - [{b}] B → [[p#T]] @continued\n"
        );
        let note = parse("Inbox.md", &text);
        let d = decision_at(&note, 1).unwrap();
        branch_of(&note, &d)
    };
    assert_eq!(case(" ", "x", " "), Branch::None);
    assert_eq!(
        case("x", "x", " "),
        Branch::Pending {
            option: 2,
            section: "S".into()
        }
    );
    assert_eq!(case("x", " ", "x"), Branch::None);
    assert_eq!(case("x", "x", "x"), Branch::Ambiguous);
    assert_eq!(case("x", " ", " "), Branch::None);
}

fn line() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-zA-Z {}]{0,12}".prop_map(|s| s),
        "[a-z]{1,6}".prop_map(|s| format!("- [ ] {s} @due(+2d) {{{{client}}}}")),
        "[a-z]{1,6}".prop_map(|s| format!("  - [ ] {s} → [[#{s}]]")),
        "[a-z]{1,6}".prop_map(|s| format!("    - [x] {s} -> [[#S]] @id(t-1a2b)")),
        "[a-z]{1,6}".prop_map(|s| format!("## {s}")),
        Just("## S".to_owned()),
        Just("# Back".to_owned()),
        Just("```".to_owned()),
        Just(String::new()),
    ]
}

proptest! {
    /// R-3.1.77: reading a procedure writes nothing (parse then write gives the same bytes),
    /// every top-level task is in exactly one area, every option is a direct subtask of its
    /// decision, and a note not marked `type: procedure` is never one.
    #[test]
    fn r_3_1_77_reading_loses_nothing_and_marks_nothing(lines in prop::collection::vec(line(), 0..14), marked in any::<bool>(), crlf in any::<bool>()) {
        // R-3.1.77
        let mut text = if marked { "---\ntype: procedure\ninputs: [client]\n---\n".to_owned() } else { "---\ntype: note\n---\n".to_owned() };
        text.push_str("# P\n");
        for l in &lines {
            text.push_str(l);
            text.push('\n');
        }
        if crlf {
            text = text.replace('\n', "\r\n");
        }
        let note = parse("procedures/P.md", &text);
        prop_assert_eq!(note.apply(&[]).unwrap(), text.clone());
        let read = Procedure::read(&note);
        prop_assert_eq!(read.is_some(), marked);
        if let Some(p) = read {
            let mut areas: Vec<usize> = p.main.clone();
            for s in &p.sections {
                areas.extend(&s.steps);
            }
            areas.sort_unstable();
            let top: Vec<usize> = (0..note.tasks.len()).filter(|&i| note.tasks[i].parent.is_none()).collect();
            prop_assert_eq!(areas, top);
            for d in &p.decisions {
                for o in &d.options {
                    prop_assert_eq!(note.tasks[o.task].parent, Some(d.task));
                }
            }
            // The steps' text keeps every task: as many tasks, no `@id`.
            let steps = run_steps(&note, &p.main, &vars(&[], Some("P")));
            let again = parse("Inbox.md", &steps);
            let want: usize = p.main.iter().map(|&i| 1 + subtree(&note, i).len()).sum();
            prop_assert_eq!(again.tasks.len(), want);
            prop_assert!(again.tasks.iter().all(|t| t.id().is_none()));
        }
    }

    /// R-3.1.78: any inputs written as `Inputs:` lines read back as the same names and values
    /// (trimmed, one line each, a value with a value).
    #[test]
    fn r_3_1_78_inputs_round_trip(pairs in prop::collection::vec(("[a-z][a-z ]{0,8}[a-z]", "[A-Za-z0-9.:,!? ]{0,12}"), 0..5)) {
        // R-3.1.78
        let inputs: Vec<(String, String)> = pairs.into_iter().map(|(n, v)| (n, v.trim().to_owned())).collect();
        let lines = inputs_lines(&inputs);
        let mut text = "- [ ] Run @procedure(p.md)\n".to_owned();
        for l in lines.lines() {
            let _ = writeln!(text, "  {l}");
        }
        let note = parse("Inbox.md", &text);
        let want: Vec<(String, String)> = inputs.into_iter().filter(|(_, v)| !v.is_empty()).collect();
        prop_assert_eq!(read_inputs(&note.tasks[0]), want);
    }

    /// R-3.1.81: a procedure's version is the same whatever its `@id`s, line endings and prose
    /// outside the steps, and changes with any step's text.
    #[test]
    fn r_3_1_81_the_version_follows_the_steps_only(step in "[A-Za-z][A-Za-z ]{0,12}", other in "[A-Za-z][A-Za-z ]{0,12}", prose in "[A-Za-z][A-Za-z .]{0,20}", crlf in any::<bool>()) {
        // R-3.1.81
        let base = ONBOARDING.replace("Turn on SSO", &step);
        let version = |text: &str| {
            let note = parse("procedures/P.md", text);
            fingerprint(&note, &Procedure::read(&note).unwrap())
        };
        let v = version(&base);
        prop_assert_eq!(v.len(), 8);
        let mut same = base.replace("# Client onboarding\n", &format!("# Client onboarding\n\n{prose}\n"));
        same = same.replace("- [ ] Kick-off call", "- [ ] Kick-off call @id(t-abc123) ");
        same = same.replace("@id(t-abc123) ", "@id(t-abc123)");
        if crlf {
            same = same.replace('\n', "\r\n");
        }
        prop_assert_eq!(&version(&same), &v);
        if step.trim() != other.trim() {
            prop_assert_ne!(version(&ONBOARDING.replace("Turn on SSO", &other)), v);
        }
    }
}
