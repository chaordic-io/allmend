// SPDX-License-Identifier: AGPL-3.0-or-later
//! The "/" menu's procedure items as text (R-3.10.53; docs/proposals/procedure-guidance.md §3.4,
//! §5 step 5): Decision, Section and Input, golden cases and properties (the result parses, stays
//! a procedure, gains no per-note problem, changes only the lines the op names, keeps `inputs:`
//! in order and adds a name once).

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests fail loudly by design

use proptest::prelude::*;

use super::*;
use crate::session::api::ProcedureOp;

/// The labels the app's en-US catalogue passes.
fn decision_op() -> ProcedureOp {
    ProcedureOp::Decision {
        question: "Question?".to_owned(),
        yes: "Yes".to_owned(),
        no: "No".to_owned(),
        section: "New section".to_owned(),
    }
}

fn input_op(name: &str, column: usize) -> ProcedureOp {
    ProcedureOp::Input {
        name: name.to_owned(),
        column,
    }
}

/// The edited text and the selected text (or the text before a cursor's place, up to its line's
/// start, for a cursor).
fn run(text: &str, line: u32, op: &ProcedureOp) -> (String, String) {
    let e = edit_procedure(text, line, op)
        .unwrap_or_else(|e| panic!("{op:?} on {text:?} line {line}: {e}"));
    let out = apply(text, &e.changes).unwrap();
    let sel = if e.selection.start == e.selection.end {
        let start = out[..e.selection.start].rfind('\n').map_or(0, |i| i + 1);
        out[start..e.selection.start].to_owned()
    } else {
        out[e.selection.range()].to_owned()
    };
    (out, sel)
}

fn refusal(text: &str, line: u32, op: &ProcedureOp) -> Option<Refusal> {
    let e = edit_procedure(text, line, op).unwrap_err();
    assert_eq!(e.code, "invalid", "{e}");
    e.refusal
}

const HEAD: &str = "---\ntype: procedure\n---\n# P\n";

#[test]
fn r_3_10_53_a_decision_on_a_blank_line_goes_in_its_place_and_its_section_at_the_end() {
    // R-3.10.53: the question and its options at the cursor's line, in its place when blank;
    // the section at the note's end after a blank line; the question selected.
    let text = format!("{HEAD}- [ ] A\n\n- [ ] B\n");
    let (out, sel) = run(&text, 6, &decision_op());
    assert_eq!(
        out,
        format!(
            "{HEAD}- [ ] A\n- [ ] Question?\n  - [ ] Yes → [[#New section]]\n  - [ ] No\n- [ ] B\n\n## New section\n- [ ] …\n"
        )
    );
    assert_eq!(sel, "Question?");
    let c = crate::session::procedure_check("P.md", out)
        .unwrap()
        .unwrap();
    assert!(c.problems.is_empty(), "{:?}", c.problems);
    assert_eq!(c.decisions, 1);
    assert_eq!(c.sections, ["New section"]);
}

#[test]
fn r_3_10_53_a_decision_goes_after_the_step_the_cursor_is_in_at_its_indentation() {
    // R-3.10.53: on a step's line it goes after the step and its subtasks (never between a step
    // and its own subtasks), at the step's indentation; a nested step gives a nested decision.
    let text = format!("{HEAD}- [ ] A\n  - [ ] A1\n  - [ ] A2\n    more of A2\n- [ ] B\n");
    let (out, _) = run(&text, 5, &decision_op());
    assert_eq!(
        out,
        format!(
            "{HEAD}- [ ] A\n  - [ ] A1\n  - [ ] A2\n    more of A2\n- [ ] Question?\n  - [ ] Yes → [[#New section]]\n  - [ ] No\n- [ ] B\n\n## New section\n- [ ] …\n"
        )
    );
    let (out, _) = run(&text, 7, &decision_op());
    assert_eq!(
        out,
        format!(
            "{HEAD}- [ ] A\n  - [ ] A1\n  - [ ] A2\n    more of A2\n  - [ ] Question?\n    - [ ] Yes → [[#New section]]\n    - [ ] No\n- [ ] B\n\n## New section\n- [ ] …\n"
        )
    );
}

#[test]
fn r_3_10_53_a_decision_takes_the_place_of_a_bare_list_marker() {
    // R-3.10.53: a line holding only a list marker (as Enter after a step leaves it) is the
    // place, its indentation kept.
    for bare in ["- [ ] ", "- ", "  - [ ] ", "1. "] {
        let text = format!("{HEAD}- [ ] A\n{bare}\n");
        let (out, sel) = run(&text, 6, &decision_op());
        let indent = &bare[..bare.len() - bare.trim_start().len()];
        assert_eq!(
            out,
            format!(
                "{HEAD}- [ ] A\n{indent}- [ ] Question?\n{indent}  - [ ] Yes → [[#New section]]\n{indent}  - [ ] No\n\n## New section\n- [ ] …\n"
            ),
            "{bare:?}"
        );
        assert_eq!(sel, "Question?");
    }
}

#[test]
fn r_3_10_53_a_decision_takes_the_next_free_section_name() {
    // R-3.10.53: a section of that name taken (letter case aside, as links match), the next
    // free one: "New section 2", then 3.
    let text = format!("{HEAD}\n\n## new SECTION\n- [ ] X\n");
    let (out, _) = run(&text, 5, &decision_op());
    assert!(out.contains("→ [[#New section 2]]"), "{out}");
    assert!(
        out.ends_with("- [ ] X\n\n## New section 2\n- [ ] …\n"),
        "{out}"
    );
    let (again, _) = run(&out, 5, &decision_op());
    assert!(
        again.ends_with("## New section 2\n- [ ] …\n\n## New section 3\n- [ ] …\n"),
        "{again}"
    );
}

#[test]
fn r_3_10_53_a_decision_after_prose_keeps_the_prose_apart() {
    // R-3.10.53: after a line of prose, on a line of its own; prose after it is kept apart by a
    // blank line so it does not read on into the last option.
    let text = format!("{HEAD}Some words.\nMore words.\n");
    let (out, _) = run(&text, 5, &decision_op());
    assert_eq!(
        out,
        format!(
            "{HEAD}Some words.\n- [ ] Question?\n  - [ ] Yes → [[#New section]]\n  - [ ] No\n\nMore words.\n\n## New section\n- [ ] …\n"
        )
    );
}

#[test]
fn r_3_10_53_a_block_never_splits_a_heading() {
    // R-3.10.53: on a setext heading's text the block goes after its underline.
    let text = format!("{HEAD}Branch\n------\n");
    let (out, _) = run(&text, 5, &ProcedureOp::Section);
    assert_eq!(out, format!("{HEAD}Branch\n------\n## \n- [ ] \n"));
    let (out, _) = run(&text, 5, &decision_op());
    assert!(
        out.starts_with(&format!("{HEAD}Branch\n------\n- [ ] Question?\n")),
        "{out}"
    );
}

#[test]
fn r_3_10_53_a_decision_at_the_end_is_one_change_with_its_section() {
    // R-3.10.53: on the empty line after the last line break, and after a last line with no
    // line break; CRLF text gets CRLF lines (R-3.1.4).
    let text = format!("{HEAD}- [ ] A\n");
    let e = edit_procedure(&text, 6, &decision_op()).unwrap();
    assert_eq!(e.changes.len(), 1);
    assert_eq!(
        apply(&text, &e.changes).unwrap(),
        format!(
            "{HEAD}- [ ] A\n- [ ] Question?\n  - [ ] Yes → [[#New section]]\n  - [ ] No\n\n## New section\n- [ ] …\n"
        )
    );
    let text = format!("{HEAD}Words");
    let (out, sel) = run(&text, 5, &decision_op());
    assert_eq!(
        out,
        format!(
            "{HEAD}Words\n- [ ] Question?\n  - [ ] Yes → [[#New section]]\n  - [ ] No\n\n## New section\n- [ ] …\n"
        )
    );
    assert_eq!(sel, "Question?");
    let crlf = format!("{HEAD}- [ ] A\n\n").replace('\n', "\r\n");
    let (out, _) = run(&crlf, 6, &decision_op());
    assert_eq!(
        out,
        format!("{HEAD}- [ ] A\n- [ ] Question?\n  - [ ] Yes → [[#New section]]\n  - [ ] No\n\n## New section\n- [ ] …\n")
            .replace('\n', "\r\n")
    );
}

#[test]
fn r_3_10_53_the_labels_are_the_callers() {
    // R-3.10.53: the question, options and section name are the app's catalogue's; trimmed.
    let op = ProcedureOp::Decision {
        question: " Vertrag nötig? ".to_owned(),
        yes: "Ja".to_owned(),
        no: "Nein".to_owned(),
        section: "Neuer Abschnitt".to_owned(),
    };
    let (out, sel) = run(&format!("{HEAD}\n"), 5, &op);
    assert_eq!(
        out,
        format!(
            "{HEAD}- [ ] Vertrag nötig?\n  - [ ] Ja → [[#Neuer Abschnitt]]\n  - [ ] Nein\n\n## Neuer Abschnitt\n- [ ] …\n"
        )
    );
    assert_eq!(sel, "Vertrag nötig?");
}

#[test]
fn r_3_10_53_a_section_goes_on_the_cursors_line_or_after_its_list() {
    // R-3.10.53: `## ` with the cursor after it and an empty step: in a blank line's place
    // outside a list, after the line elsewhere outside one, and after the whole list (its
    // top-level items with blank lines between) when the cursor is in one.
    let text = format!("{HEAD}\n- [ ] A\n");
    let (out, before) = run(&text, 5, &ProcedureOp::Section);
    assert_eq!(out, format!("{HEAD}## \n- [ ] \n- [ ] A\n"));
    assert_eq!(before, "## ");
    let text = format!("{HEAD}- [ ] A\n  - [ ] A1\n\n- [ ] B\n\nWords\n");
    let (out, before) = run(&text, 6, &ProcedureOp::Section);
    assert_eq!(
        out,
        format!("{HEAD}- [ ] A\n  - [ ] A1\n\n- [ ] B\n## \n- [ ] \n\nWords\n")
    );
    // Prose right after the list reads on into its last item (lazy), so it is part of the list.
    let text = format!("{HEAD}- [ ] B\nWords\n");
    let (out, _) = run(&text, 5, &ProcedureOp::Section);
    assert_eq!(out, format!("{HEAD}- [ ] B\nWords\n## \n- [ ] \n"));
    assert_eq!(before, "## ");
    let text = format!("{HEAD}Words\n");
    let (out, _) = run(&text, 5, &ProcedureOp::Section);
    assert_eq!(out, format!("{HEAD}Words\n## \n- [ ] \n"));
}

#[test]
fn r_3_10_53_an_input_is_added_to_inputs_and_put_at_the_cursor() {
    // R-3.10.53: `{{name}}` at the cursor, the cursor after it; `inputs:` made when missing,
    // one name made a list, a flow or block list given one more, the order and the rest kept.
    let body = "# P\n- [ ] Call \n";
    for (head, want) in [
        (
            "---\ntype: procedure\n---\n",
            "---\ntype: procedure\ninputs: [client]\n---\n",
        ),
        (
            "---\ntype: procedure\ninputs: partner\n---\n",
            "---\ntype: procedure\ninputs: [partner, client]\n---\n",
        ),
        (
            "---\ntype: procedure\ninputs: [partner, 'plan owner']\n---\n",
            "---\ntype: procedure\ninputs: [partner, 'plan owner', client]\n---\n",
        ),
        (
            "---\ntype: procedure\ninputs: [ ] # none yet\n---\n",
            "---\ntype: procedure\ninputs: [client] # none yet\n---\n",
        ),
        (
            "---\ninputs:\n  - partner\n  - plan owner\ntype: procedure\n---\n",
            "---\ninputs:\n  - partner\n  - plan owner\n  - client\ntype: procedure\n---\n",
        ),
        (
            "---\ntype: procedure\ninputs:\n---\n",
            "---\ntype: procedure\ninputs: [client]\n---\n",
        ),
        (
            "---\ntype: procedure\ninputs: \"partner, owner\"\n---\n",
            "---\ntype: procedure\ninputs: [\"partner, owner\", client]\n---\n",
        ),
        (
            "---\ntype: procedure\ninputs: [partner, {bad: 1}]\n---\n",
            "---\ntype: procedure\ninputs: [partner, {bad: 1}, client]\n---\n",
        ),
        // A comment on the key's line stays: a block list keeps its shape, a name made a list
        // keeps its comment after the `]` (R-3.1.25).
        (
            "---\ntype: procedure\ninputs: # who takes part\n  - partner\n---\n",
            "---\ntype: procedure\ninputs: # who takes part\n  - partner\n  - client\n---\n",
        ),
        (
            "---\ntype: procedure\ninputs: partner   # the person we call\n---\n",
            "---\ntype: procedure\ninputs: [partner, client]   # the person we call\n---\n",
        ),
        (
            "---\ntype: procedure\ninputs: \"a # b\" # who\n---\n",
            "---\ntype: procedure\ninputs: [\"a # b\", client] # who\n---\n",
        ),
        // Regression: an entry written shorter than it was (blanks after the name) moved the
        // cursor by a negative amount, which overflowed.
        (
            "---\ntype: procedure\ninputs: partner             \n---\n",
            "---\ntype: procedure\ninputs: [partner, client]\n---\n",
        ),
    ] {
        let text = format!("{head}{body}");
        let line = u32::try_from(head.lines().count()).unwrap() + 2;
        let (out, before) = run(&text, line, &input_op(" client ", 11));
        assert_eq!(
            out,
            format!("{want}# P\n- [ ] Call {{{{client}}}}\n"),
            "{head:?}"
        );
        assert_eq!(before, "- [ ] Call {{client}}", "{head:?}");
    }
}

#[test]
fn r_3_10_53_an_input_there_already_is_left_alone() {
    // R-3.10.53: a name `inputs:` has (as R-3.1.76 compares names) changes no frontmatter; the
    // `{{…}}` is written as `inputs:` spells it. Adding it twice changes `inputs:` once.
    let text = "---\ntype: procedure\ninputs: [Plan Owner]\n---\n# P\n\n";
    let e = edit_procedure(text, 6, &input_op("planowner", 0)).unwrap();
    assert_eq!(e.changes.len(), 1);
    assert_eq!(
        apply(text, &e.changes).unwrap(),
        "---\ntype: procedure\ninputs: [Plan Owner]\n---\n# P\n{{Plan Owner}}\n"
    );
    let text = "---\ntype: procedure\n---\n# P\n\n";
    let (once, _) = run(text, 5, &input_op("client", 0));
    let (twice, _) = run(&once, 6, &input_op("client", 0));
    assert_eq!(
        twice,
        "---\ntype: procedure\ninputs: [client]\n---\n# P\n{{client}}{{client}}\n"
    );
}

#[test]
fn r_3_10_53_a_name_that_can_be_no_input_is_refused_with_why() {
    // R-3.10.53, R-3.1.77: empty, `:`, `{`, `}`, a template variable; and a note whose
    // `inputs:` is a mapping. Nothing is edited.
    let text = format!("{HEAD}\n");
    for (name, reason) in [
        ("", InputNameProblem::Empty),
        ("   ", InputNameProblem::Empty),
        ("a:b", InputNameProblem::Character),
        ("a{b", InputNameProblem::Character),
        ("b}", InputNameProblem::Character),
        ("date", InputNameProblem::Variable),
        (" Title ", InputNameProblem::Variable),
        ("cursor", InputNameProblem::Variable),
    ] {
        assert_eq!(
            refusal(&text, 5, &input_op(name, 0)),
            Some(Refusal::InputName { reason }),
            "{name:?}"
        );
    }
    let mapping = "---\ntype: procedure\ninputs: {a: 1}\n---\n# P\n\n";
    assert_eq!(
        refusal(mapping, 6, &input_op("client", 0)),
        Some(Refusal::InputName {
            reason: InputNameProblem::Inputs
        })
    );
    // The field the refusal is about, for the app's field.
    let e = edit_procedure(&text, 5, &input_op("date", 0)).unwrap_err();
    assert_eq!(e.field, Some("name"));
}

#[test]
fn r_3_10_53_a_request_outside_the_text_or_a_procedure_is_invalid() {
    // R-3.10.53: no procedure, a line it does not have, a line of its frontmatter, a column
    // outside the line or inside a character: `invalid`, no refusal.
    for (text, line, op) in [
        ("# P\n\n".to_owned(), 2, decision_op()),
        (format!("{HEAD}\n"), 0, decision_op()),
        (format!("{HEAD}\n"), 7, ProcedureOp::Section),
        (format!("{HEAD}- [ ] A"), 6, ProcedureOp::Section),
        (format!("{HEAD}\n"), 2, decision_op()),
        (format!("{HEAD}ab\n"), 5, input_op("client", 3)),
        (format!("{HEAD}é\n"), 5, input_op("client", 1)),
        // Regression: a column past `usize`'s end wrapped to an earlier line.
        (format!("{HEAD}ab\n"), 5, input_op("client", usize::MAX)),
        (
            format!("{HEAD}ab\n"),
            5,
            input_op("client", usize::MAX - 20),
        ),
    ] {
        assert_eq!(refusal(&text, line, &op), None, "{text:?} {line}");
    }
}

#[test]
fn r_3_10_53_the_shapes_cross_as_the_app_reads_them() {
    // R-3.10.53: the op as `{ kind, ... }` in snake case, the edit as `{ changes: [{ span,
    // insert }], selection }` (app/src/core/types.ts `ProcedureOp`, `ProcedureEdit`).
    let op: ProcedureOp =
        serde_json::from_value(serde_json::json!({ "kind": "input", "name": "x", "column": 2 }))
            .unwrap();
    assert_eq!(op, input_op("x", 2));
    let op: ProcedureOp = serde_json::from_value(serde_json::json!({ "kind": "section" })).unwrap();
    assert_eq!(op, ProcedureOp::Section);
    let e = edit_procedure(&format!("{HEAD}\n"), 5, &ProcedureOp::Section).unwrap();
    assert_eq!(
        serde_json::to_value(&e).unwrap(),
        serde_json::json!({
            "changes": [{ "span": { "start": 28, "end": 28 }, "insert": "## \n- [ ] " }],
            "selection": { "start": 31, "end": 31 },
        })
    );
    let e = edit_procedure(&format!("{HEAD}\n"), 5, &input_op("date", 0)).unwrap_err();
    assert_eq!(
        serde_json::to_value(&e).unwrap()["refusal"],
        serde_json::json!({ "kind": "inputName", "reason": "variable" })
    );
}

// --- Properties -----------------------------------------------------------------------------

fn frontmatter() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("---\ntype: procedure\n---\n".to_owned()),
        Just("---\ntype: procedure\ninputs: [client]\n---\n".to_owned()),
        Just("---\ntype: procedure\ninputs: client\n---\n".to_owned()),
        Just("---\ntype: procedure\ninputs: [client, plan owner] # who\n---\n".to_owned()),
        Just(
            "---\ninputs:\n  - client\n  - plan owner\ntype: procedure\ntitle: x\n---\n".to_owned()
        ),
        Just("---\ninputs: []\ntype: procedure\n---\n".to_owned()),
        Just("---\ntype: procedure\ninputs:\n---\n".to_owned()),
        Just("---\ntype: procedure\ninputs: [client, {bad: 1}]\n---\n".to_owned()),
        Just("---\ntype: procedure\ninputs: [\"a, b\", 'c']\n---\n".to_owned()),
        Just("---\ntype: procedure\ninputs: \"client, partner\"\n---\n".to_owned()),
        Just("---\ntype: procedure\ninputs: [date]\n---\n".to_owned()),
        Just("\u{feff}---\ntype: procedure\n---\n".to_owned()),
        Just("---\ntype: procedure\ninputs: # who\n  - client\n---\n".to_owned()),
        Just("---\ntype: procedure\ninputs: client # who\n---\n".to_owned()),
        Just("---\ntype: procedure\ninputs: client          \n---\n".to_owned()),
    ]
}

/// A piece of a procedure: a step with its subtasks, options and description, a bullet, a
/// heading, prose, a blank line or a bare list marker; `code` adds code blocks, quotes and
/// tables, and indented lines with no item above them.
fn piece(code: bool) -> BoxedStrategy<String> {
    let child = prop_oneof![
        "[a-z]{1,6}".prop_map(|s| format!("  - [ ] {s}")),
        "[a-z]{1,6}".prop_map(|s| format!("  - [ ] {s} → [[#S]]")),
        "[a-z]{1,6}".prop_map(|s| format!("  more {s}")),
    ];
    let mut pieces = vec![
        "[a-zA-Z ]{0,12}".prop_map(|s| s).boxed(),
        ("[a-z]{1,6}", proptest::collection::vec(child, 0..3))
            .prop_map(|(s, kids)| {
                let mut lines = vec![format!("- [ ] {s} @due(+2d) {{{{client}}}}")];
                lines.extend(kids);
                lines.join("\n")
            })
            .boxed(),
        "[a-z]{1,6}".prop_map(|s| format!("- {s}")).boxed(),
        "[a-z]{1,6}".prop_map(|s| format!("## {s}")).boxed(),
        Just("## S".to_owned()).boxed(),
        Just("## New section".to_owned()).boxed(),
        Just("# Back".to_owned()).boxed(),
        Just("- [ ] ".to_owned()).boxed(),
        Just("- ".to_owned()).boxed(),
        Just(String::new()).boxed(),
    ];
    if code {
        pieces.push(Just("```".to_owned()).boxed());
        pieces.push(Just("> quoted".to_owned()).boxed());
        pieces.push(Just("| a | b |".to_owned()).boxed());
        pieces.push(Just("    more".to_owned()).boxed());
        pieces.push(Just("  - [ ] x → [[#Gone]]".to_owned()).boxed());
        pieces.push(Just("  - ".to_owned()).boxed());
    }
    proptest::strategy::Union::new(pieces).boxed()
}

/// A procedure: its frontmatter, title and pieces, LF or CRLF, with or without a last line break.
fn procedure(code: bool) -> impl Strategy<Value = String> {
    (
        frontmatter(),
        proptest::collection::vec(piece(code), 0..10),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(head, lines, crlf, last_break)| {
            let mut text = head;
            text.push_str("# P\n");
            text.push_str(&lines.join("\n"));
            if last_break && !lines.is_empty() {
                text.push('\n');
            }
            if crlf {
                text.replace('\n', "\r\n")
            } else {
                text
            }
        })
}

/// The lines of the body (after the frontmatter) a cursor can be on: 1-based, up to the empty
/// line after a final line break.
fn body_lines(text: &str) -> std::ops::RangeInclusive<u32> {
    let note = ParsedNote::parse(crate::format::template::scratch_path(), text);
    let first = note.frontmatter.as_ref().map_or(1, |f| {
        u32::try_from(
            note.lines()
                .iter()
                .take_while(|l| l.start < f.span.end)
                .count(),
        )
        .unwrap()
            + 1
    });
    let count = u32::try_from(note.lines().len()).unwrap();
    let ends = note.lines().last().is_some_and(|l| l.end > l.content_end);
    first..=count + u32::from(ends)
}

/// How many of `old`'s lines are not kept, in order, in `new`: its line count less the longest
/// common subsequence of the two texts' lines.
fn lost_lines(old: &str, new: &str) -> usize {
    let (old, new): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let mut row = vec![0_usize; new.len() + 1];
    for o in &old {
        let mut diagonal = 0;
        for (j, n) in new.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = if o == n { diagonal + 1 } else { up.max(row[j]) };
            diagonal = up;
        }
    }
    old.len() - row[new.len()]
}

fn problems_of(text: &str) -> Vec<(crate::lint::Code, Option<String>)> {
    let c = crate::session::procedure_check("P.md", text.to_owned())
        .unwrap()
        .unwrap();
    let mut v: Vec<_> = c.problems.into_iter().map(|p| (p.code, p.name)).collect();
    v.sort();
    v
}

/// Whether a block put for a cursor on `line` of `text` would take an indented line of text as
/// its last step's: the first non-blank line after the line the block goes after (the cursor's
/// line, or the last line of the innermost list item or heading holding it) is indented by two
/// or more spaces, and is no list item. An item's own continuation text is inside the item, so
/// the block goes after it and never takes it.
fn takes_indented_text(text: &str, line: u32) -> bool {
    let note = ParsedNote::parse(crate::format::template::scratch_path(), text);
    let after = item_at(&note, line).map_or_else(
        || heading_end(&note, line),
        |k| note.list_items[k].last_line,
    );
    let source = note.source();
    (after + 1..)
        .map_while(|n| note.line(n).map(|l| (n, &source[l.start..l.content_end])))
        .find(|(_, l)| !l.trim().is_empty())
        .is_some_and(|(n, l)| {
            let t = l.trim_start();
            l.len() - t.len() >= 2 && !note.list_items.iter().any(|i| i.line == n)
        })
}

#[test]
fn r_3_10_53_a_block_that_would_take_an_indented_line_is_refused() {
    // Regression (proptest, 2026-12-11): Section after `# P` put `- [ ] ` and a blank line
    // before `  a`, which then read as the step's own text, undoing the setext heading `a`
    // underlined by `- `. Nothing re-indents a line of the note (minimal writes), so the
    // edit is refused, nothing written (R-3.6.99).
    for text in [
        "---\ntype: procedure\n---\n# P\n  a\n- ",
        "---\ntype: procedure\n---\n# P\n  a",
    ] {
        let e = edit_procedure(text, 4, &ProcedureOp::Section).unwrap_err();
        assert_eq!(e.code, "invalid", "{text:?}");
    }
    // Without the indentation the section goes in as always.
    assert!(
        edit_procedure(
            "---\ntype: procedure\n---\n# P\na\n",
            4,
            &ProcedureOp::Section
        )
        .is_ok()
    );
}

#[test]
fn r_3_10_53_an_items_own_indented_text_never_refuses_a_block() {
    // Review (2026-12-11): an item's continuation text is inside the item; a block goes after
    // the whole item, so the line can never join it and Decision and Section go in on every
    // line of the body.
    for text in [
        "---\ntype: procedure\n---\n# P\n- [ ] a @due(+2d) {{client}}\n  more x\n",
        "---\ntype: procedure\n---\n# P\n- [ ] a @due(+2d) {{client}}\n  more x",
        "---\ntype: procedure\n---\n# P\n\n- [ ] a\n  more x\n- [ ] b\n\n## S\n",
    ] {
        for line in body_lines(text) {
            assert!(!takes_indented_text(text, line), "{text:?} line {line}");
            for op in [decision_op(), ProcedureOp::Section] {
                let e = edit_procedure(text, line, &op);
                assert!(e.is_ok(), "{op:?} on {text:?} line {line}: {e:?}");
            }
        }
    }
    // The oracle the property uses still sees the indented line a block would take.
    assert!(takes_indented_text(
        "---\ntype: procedure\n---\n# P\n  a\n- ",
        4
    ));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(160))]

    /// R-3.10.53: on any procedure without code blocks and any line of its body, Decision and
    /// Section succeed; the result parses, writes back unchanged and is still a procedure; a
    /// Decision adds a decision and a section and no per-note problem (lint-clean stays clean);
    /// each loses no line of the note but the blank or bare one it takes the place of, and
    /// every change is an insertion or that one line's text.
    #[test]
    fn r_3_10_53_decision_and_section_insert_lines_and_add_no_problem(
        text in procedure(false),
        pick in any::<prop::sample::Index>(),
        decide in any::<bool>(),
    ) {
        // R-3.10.53
        let lines: Vec<u32> = body_lines(&text).collect();
        let line = lines[pick.index(lines.len())];
        let op = if decide { decision_op() } else { ProcedureOp::Section };
        let e = edit_procedure(&text, line, &op);
        // Refused, writing nothing (R-3.6.99), only where an indented line of text would join
        // the block's last step whatever blank line came between (proptest found
        // `# P\n  a\n- `, a setext heading the step would have taken).
        if let Err(err) = &e {
            prop_assert!(takes_indented_text(&text, line), "{:?} on {:?} line {}: {:?}", op, text, line, e);
            prop_assert_eq!(err.code, "invalid");
            return Ok(());
        }
        let e = e.unwrap();
        let out = apply(&text, &e.changes).unwrap();
        let note = ParsedNote::parse(crate::format::template::scratch_path(), out.as_str());
        prop_assert_eq!(note.apply(&[]).unwrap(), out.clone());
        prop_assert!(Procedure::read(&note).is_some());
        prop_assert!(lost_lines(&text, &out) <= 1, "{:?} -> {:?}", text, out);
        // Every heading kept (none split), and one more.
        let was = ParsedNote::parse(crate::format::template::scratch_path(), text.as_str());
        prop_assert_eq!(note.headings.len(), was.headings.len() + 1, "{:?} -> {:?}", text, out);
        for c in &e.changes {
            let old = &text[c.span.range()];
            prop_assert!(!old.contains(['\n', '\r']) && (old.is_empty() || is_bare(old)), "{:?} replaced {:?}", op, old);
        }
        prop_assert!(e.changes.windows(2).all(|w| w[0].span.end <= w[1].span.start));
        let before = problems_of(&text);
        let mut after = problems_of(&out);
        after.retain(|p| !before.contains(p));
        prop_assert!(after.is_empty(), "new problems {:?} in {:?}", after, out);
        if decide {
            let was = crate::session::procedure_check("P.md", text.clone()).unwrap().unwrap();
            let now = crate::session::procedure_check("P.md", out.clone()).unwrap().unwrap();
            prop_assert_eq!(now.decisions, was.decisions + 1);
            prop_assert_eq!(now.sections.len(), was.sections.len() + 1);
        }
    }

    /// R-3.10.53: on any procedure, code blocks and quotes included, any line and any op never
    /// panic, and an edit it gives reads back as a procedure with no new problem.
    #[test]
    fn r_3_10_53_any_edit_given_is_sound(
        text in procedure(true),
        line in 0_u32..20,
        which in 0_u8..3,
        name in "\\PC{0,10}",
        column in 0_usize..12,
    ) {
        // R-3.10.53
        let op = match which {
            0 => decision_op(),
            1 => ProcedureOp::Section,
            _ => input_op(&name, column),
        };
        if let Ok(e) = edit_procedure(&text, line, &op) {
            let out = apply(&text, &e.changes).unwrap();
            let note = ParsedNote::parse(crate::format::template::scratch_path(), out.as_str());
            prop_assert!(Procedure::read(&note).is_some());
            prop_assert!(e.selection.start <= e.selection.end && e.selection.end <= out.len());
            prop_assert!(out.is_char_boundary(e.selection.start) && out.is_char_boundary(e.selection.end));
            let before = problems_of(&text);
            let mut after = problems_of(&out);
            after.retain(|p| !before.contains(p));
            prop_assert!(after.is_empty(), "new problems {:?} in {:?}", after, out);
        }
    }

    /// R-3.10.53: Input on any frontmatter shape (none, a name, a flow or block list, empty,
    /// with an item that is no name) and any name an input can be: `{{…}}` at the cursor,
    /// `inputs:` the names it had, in order, then the new one; only the `inputs:` lines and the
    /// cursor's line change; a second time changes no frontmatter.
    #[test]
    fn r_3_10_53_an_input_is_added_once_in_order(
        head in frontmatter(),
        name in "[a-zA-Zäöüß][a-zA-Z0-9äöüß ,.'\"#-]{0,10}",
        crlf in any::<bool>(),
    ) {
        // R-3.10.53
        prop_assume!(name_problem(name.trim()).is_none());
        let text = format!("{head}# P\n- [ ] Call \n");
        let text = if crlf { text.replace('\n', "\r\n") } else { text };
        let line = *body_lines(&text).end() - 1;
        let column = "- [ ] Call ".len();
        let before = Procedure::read(&ParsedNote::parse(crate::format::template::scratch_path(), text.as_str())).unwrap();
        let e = edit_procedure(&text, line, &input_op(&name, column));
        prop_assert!(e.is_ok(), "{:?} into {:?}: {:?}", name, text, e);
        let out = apply(&text, &e.unwrap().changes).unwrap();
        let p = Procedure::read(&ParsedNote::parse(crate::format::template::scratch_path(), out.as_str())).unwrap();
        let mut want = before.inputs.clone();
        if before.input(name.trim()).is_none() {
            want.push(name.trim().to_owned());
        }
        prop_assert_eq!(&p.inputs, &want, "{:?}", out);
        prop_assert!(p.inputs_invalid == before.inputs_invalid);
        let entry_lines = ParsedNote::parse(crate::format::template::scratch_path(), text.as_str())
            .frontmatter
            .unwrap()
            .key_entry(INPUTS_KEY)
            .map_or(0, |k| text[k.span.range()].lines().count());
        prop_assert!(lost_lines(&text, &out) <= 1 + entry_lines, "{:?} -> {:?}", text, out);
        // A comment in the frontmatter stays as written.
        for comment in head.lines().filter_map(|l| l.split_once(" # ").map(|(_, c)| c)) {
            prop_assert!(out.contains(&format!(" # {comment}")), "{:?} -> {:?}", text, out);
        }
        let again = edit_procedure(&out, *body_lines(&out).end() - 1, &input_op(&name, column)).unwrap();
        prop_assert_eq!(again.changes.len(), 1);
        prop_assert!(again.changes[0].span.start > out.find("# P").unwrap());
    }
}
