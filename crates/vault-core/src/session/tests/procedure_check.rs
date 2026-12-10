// SPDX-License-Identifier: AGPL-3.0-or-later
//! The check of a procedure being written (R-3.10.52, R-3.6.165): docs/proposals/procedure-guidance.md
//! §3.3, step 3. Pure: no vault, nothing written.

use proptest::prelude::*;

use super::*;
use crate::format::ParsedNote;
use crate::format::procedure::tests::ONBOARDING;
use crate::format::procedure::{is_procedure, is_procedure_source};
use crate::lint::{Code, Severity, lint};
use crate::ops::NoteSet;

fn check(text: &str) -> Option<ProcedureCheck> {
    super::super::procedure_check("procedures/P.md", text.to_owned()).unwrap()
}

/// The problems as `(code, line, name)`, for short assertions.
fn found(c: &ProcedureCheck) -> Vec<(&'static str, u32, Option<&str>)> {
    c.problems
        .iter()
        .map(|p| (p.code.as_str(), p.line, p.name.as_deref()))
        .collect()
}

#[test]
fn r_3_10_52_a_note_that_is_no_procedure_has_no_check() {
    // R-3.10.52, R-3.1.77: only `type: procedure` makes a procedure; anything else is null.
    for text in [
        "",
        "# Plain\n- [ ] A → [[#Nowhere]] {{nobody}}\n",
        "---\ntype: note\n---\n# P\n- [ ] A → [[#Nowhere]]\n",
        "---\ntitle: procedure\n---\n# P\n",
        "# P\n\ntype: procedure\n",
        "---\ntype: [procedure\n---\n# P\n",
    ] {
        assert_eq!(check(text), None, "{text:?}");
    }
    // A path that is none is refused, as `parse_note` refuses it.
    assert_eq!(
        super::super::procedure_check("../x.md", ONBOARDING.to_owned())
            .unwrap_err()
            .code,
        "invalid"
    );
}

#[test]
fn r_3_10_52_a_clean_procedure_reads_as_its_parts_with_no_problem() {
    // R-3.10.52: the proposal's example: its inputs in order, its steps (top-level tasks of the
    // main path and the sections), its sections, its decisions; no problem.
    let c = check(ONBOARDING).unwrap();
    assert_eq!(c.inputs, ["client", "plan owner"]);
    assert_eq!(
        c.sections,
        ["Standard setup", "Enterprise setup", "Enterprise go-live"]
    );
    assert_eq!(c.steps, 4 + 1 + 2 + 1);
    assert_eq!(c.decisions, 2);
    assert!(c.problems.is_empty(), "{:?}", c.problems);
    // The shape the app reads (app/src/core/types.ts `ProcedureCheck`).
    assert_eq!(
        json_fields(&c),
        ["decisions", "inputs", "problems", "sections", "steps"]
    );
}

#[test]
fn r_3_10_52_each_per_note_code_is_reported_with_its_line_and_name() {
    // R-3.10.52, R-3.1.80: the three per-note codes, each on its line, naming the section or
    // input (as written, trimmed); `inputs:` names nothing. The run codes are never here.
    let text = "---\ntype: procedure\ninputs: [client, {bad: 1}]\n---\n# P\n\n- [ ] Call {{client}} @assign({{ plan owner }})\n- [ ] Pick\n  - [ ] A → [[#A]]\n  - [ ] Gone → [[#Nowhere]]\n  - [ ] Deep → [[#Deeper]]\n  - [ ] Just noted\n## A\n### Deeper\n- [ ] {{date}} {{ CLIENT }}\n- [ ] Run [[Other]] @procedure(Gone.md)\n";
    let c = check(text).unwrap();
    assert_eq!(
        found(&c),
        [
            ("procedure-invalid-inputs", 1, None),
            ("procedure-unknown-input", 7, Some("plan owner")),
            ("procedure-missing-section", 10, Some("Nowhere")),
            ("procedure-missing-section", 11, Some("Deeper")),
        ]
    );
    let severities: Vec<Severity> = c.problems.iter().map(|p| p.severity).collect();
    assert_eq!(
        severities,
        [
            Severity::Warning,
            Severity::Warning,
            Severity::Error,
            Severity::Error
        ]
    );
    let json = serde_json::to_value(&c.problems[2]).unwrap();
    assert_eq!(
        json,
        serde_json::json!({ "code": "procedure-missing-section", "severity": "error", "line": 10, "name": "Nowhere" })
    );
    assert_eq!(
        serde_json::to_value(&c.problems[0]).unwrap()["name"],
        serde_json::Value::Null
    );
    // Fixing the text clears the problem: the check follows the text, not a saved file.
    let fixed = text.replace("[[#Nowhere]]", "[[#A]]");
    assert!(
        !found(&check(&fixed).unwrap())
            .iter()
            .any(|p| p.2 == Some("Nowhere"))
    );
}

#[test]
fn r_3_10_52_nothing_is_written() {
    // R-3.10.52: pure; the vault's note stays as it was.
    let (s, _) = session(&[("procedures/P.md", ONBOARDING)]);
    let edited = ONBOARDING.replace("[[#Standard setup]]", "[[#Gone]]");
    let c = super::super::procedure_check("procedures/P.md", edited)
        .unwrap()
        .unwrap();
    assert_eq!(c.problems.len(), 1);
    assert_eq!(
        s.read_note(&vp("procedures/P.md")).unwrap().text,
        ONBOARDING
    );
}

const CODES: [Code; 3] = [
    Code::ProcedureMissingSection,
    Code::ProcedureUnknownInput,
    Code::ProcedureInvalidInputs,
];

fn frontmatter() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        Just("---\ntype: note\n---\n".to_owned()),
        Just("---\ntype: procedure\n---\n".to_owned()),
        Just("---\ntype: procedure\ninputs: [client]\n---\n".to_owned()),
        Just("---\ntype: procedure\ninputs: [client, plan owner]\n---\n".to_owned()),
        Just("---\ntype: procedure\ninputs: client\n---\n".to_owned()),
        Just("---\ntype: procedure\ninputs: [client, {bad: 1}]\n---\n".to_owned()),
        Just("---\ninputs:\n  - date\ntype: procedure\n---\n".to_owned()),
        Just("---\ntype: procedure\ninputs: [\n---\n".to_owned()),
        Just("\u{feff}---\ntype: procedure\n---\n".to_owned()),
    ]
}

fn line() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-zA-Z {}]{0,12}".prop_map(|s| s),
        "[a-z]{1,6}".prop_map(|s| format!("- [ ] {s} @due(+2d) {{{{client}}}}")),
        "[a-z]{1,6}".prop_map(|s| format!("- [ ] {s} {{{{{s}}}}} {{{{ plan owner }}}}")),
        "[a-z]{1,6}".prop_map(|s| format!("  - [ ] {s} → [[#{s}]]")),
        "[a-z]{1,6}".prop_map(|s| format!("  - [ ] {s} -> [[#S]]")),
        "[a-z]{1,6}".prop_map(|s| format!("    - [ ] {s} → [[#Gone]] {{{{date}}}}")),
        "[a-z]{1,6}".prop_map(|s| format!("## {s}")),
        Just("## S".to_owned()),
        Just("### Gone".to_owned()),
        Just("# Back".to_owned()),
        Just("```".to_owned()),
        Just(String::new()),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// R-3.10.52: for any text, the check is null exactly when the parse is no procedure (and
    /// the frontmatter-only test agrees with the parse's); otherwise its problems are lint's
    /// per-note diagnostics for the same text, code for code and line for line, each line
    /// within the text, each naming a section or input except `inputs:`'s.
    #[test]
    fn r_3_10_52_the_check_is_lints_per_note_problems(
        head in frontmatter(),
        lines in proptest::collection::vec(line(), 0..14),
        crlf in any::<bool>(),
    ) {
        // R-3.10.52
        let mut text = head;
        text.push_str("# P\n");
        for l in &lines {
            text.push_str(l);
            text.push('\n');
        }
        if crlf {
            text = text.replace('\n', "\r\n");
        }
        let note = ParsedNote::parse(vp("procedures/P.md"), text.clone());
        prop_assert_eq!(is_procedure_source(&text), is_procedure(&note));
        let c = check(&text);
        prop_assert_eq!(c.is_some(), is_procedure(&note));
        let Some(c) = c else { return Ok(()) };
        let notes = [note];
        let set = NoteSet::new(&notes, vp("Inbox.md"));
        let mut want: Vec<(Code, u32)> = lint(&set, &[])
            .into_iter()
            .filter(|d| CODES.contains(&d.code))
            .map(|d| (d.code, d.line.unwrap()))
            .collect();
        let mut got: Vec<(Code, u32)> = c.problems.iter().map(|p| (p.code, p.line)).collect();
        prop_assert!(got.windows(2).all(|w| w[0].1 <= w[1].1), "in line order: {:?}", got);
        want.sort();
        got.sort();
        prop_assert_eq!(got, want);
        let count = u32::try_from(notes[0].lines().len()).unwrap();
        for p in &c.problems {
            prop_assert!(p.line >= 1 && p.line <= count, "{:?} of {}", p, count);
            prop_assert_eq!(p.severity, p.code.severity());
            prop_assert_eq!(p.name.is_none(), p.code == Code::ProcedureInvalidInputs);
        }
    }
}
