// SPDX-License-Identifier: AGPL-3.0-or-later
//! The run preview (R-3.10.54, R-3.6.118): docs/proposals/procedure-guidance.md §3.5, step 7.
//! What `start_procedure` would write, read without writing.

use std::fmt::Write as _;

use proptest::prelude::*;

use super::files::{apply, text};
use super::*;
use crate::format::ParsedNote;
use crate::ops::Target;

// The procedures' fixture: Client onboarding, and Release in the project `web`.
use super::procedures::{PROC, vault};

fn request(procedure: &str, inputs: &[(&str, &str)]) -> RunPreviewRequest {
    RunPreviewRequest {
        procedure: vp(procedure),
        inputs: inputs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
        target: None,
        title: None,
    }
}

/// The op `request` previews.
fn start_op(r: &RunPreviewRequest) -> Op {
    Op::StartProcedure {
        procedure: r.procedure.clone(),
        inputs: r.inputs.clone(),
        target: r.target.clone(),
        title: r.title.clone(),
    }
}

/// Every file of the vault with its bytes, and how many changes history holds.
type Snapshot = (Vec<(VaultPath, Option<Vec<u8>>)>, usize);

fn snapshot(s: &Session, fs: &MemoryFs) -> Snapshot {
    let files = fs
        .list()
        .unwrap()
        .files
        .into_iter()
        .map(|p| {
            let bytes = fs.read(&p).unwrap();
            (p, bytes)
        })
        .collect();
    (files, s.history(&HistoryFilter::default()).unwrap().len())
}

/// Steps as `(depth, title)`, for short assertions.
fn titled(steps: &[PreviewStep]) -> Vec<(usize, &str)> {
    steps.iter().map(|s| (s.depth, s.title.as_str())).collect()
}

fn day(s: &str) -> crate::model::DateValue {
    s.parse().unwrap()
}

#[test]
fn r_3_10_54_the_preview_shows_the_run_with_inputs_dates_and_decisions() {
    // R-3.10.54: the title, the default target, the steps filled in (an empty input kept as
    // `{{name}}`, R-3.1.78), relative dates made dates, the decision's options and every section.
    let (s, _) = vault();
    let p = s
        .preview_run(&request(PROC, &[("CLIENT", "Acme")]))
        .unwrap();
    assert_eq!(p.title, "Client onboarding: Acme");
    assert_eq!(p.target, Target::Inbox);
    assert_eq!(
        titled(&p.steps),
        [
            (0, "Create the shared folder for Acme"),
            (0, "Send the welcome pack"),
            (0, "Decide: which plan is Acme on?"),
            (0, "Kick-off call with Acme"),
        ]
    );
    assert_eq!(p.steps[1].due, Some(day("2026-11-27")));
    assert!(p.steps[2].decision && !p.steps[0].decision);
    let options: Vec<(&str, Option<&str>)> = p.steps[2]
        .options
        .iter()
        .map(|o| (o.label.as_str(), o.section.as_deref()))
        .collect();
    assert_eq!(
        options,
        [
            ("Standard", Some("Standard setup")),
            ("Enterprise", Some("Enterprise setup"))
        ]
    );
    let sections: Vec<(&str, Vec<(usize, &str)>)> = p
        .sections
        .iter()
        .map(|x| (x.name.as_str(), titled(&x.steps)))
        .collect();
    assert_eq!(
        sections,
        [
            (
                "Standard setup",
                vec![(0, "Turn on the standard workspace")]
            ),
            (
                "Enterprise setup",
                vec![
                    (0, "Ask security for the review"),
                    (0, "Decide: did the review pass?")
                ]
            ),
            ("Enterprise go-live", vec![(0, "Turn on SSO")]),
        ]
    );
    assert_eq!(
        p.sections[1].steps[1].options[0].section.as_deref(),
        Some("Enterprise go-live")
    );
    // No value: the procedure's title, and `{{client}}` as the run keeps it.
    let bare = s.preview_run(&request(PROC, &[])).unwrap();
    assert_eq!(bare.title, "Client onboarding");
    assert_eq!(
        bare.steps[0].title,
        "Create the shared folder for {{client}}"
    );
    // A project's procedure goes to its project; a title given is the run's; every date kind.
    let mut r = request("web/SOPS/release.md", &[("version", "1.2")]);
    r.title = Some("Ship 1.2".into());
    let p = s.preview_run(&r).unwrap();
    assert_eq!(
        (p.title.as_str(), &p.target),
        (
            "Ship 1.2",
            &Target::Project {
                key: "web".into(),
                section: None
            }
        )
    );
    assert_eq!(p.steps[0].due, Some(day("2026-12-02")));
    // `@start` and the first `@remind` are made dates too.
    let (dated, _) = session(&[(
        "P.md",
        "---\ntype: procedure\n---\n# P\n- [ ] Plan @start(+2d) @remind(+1d) @remind(+3d)\n",
    )]);
    let d = dated.preview_run(&request("P.md", &[])).unwrap();
    assert_eq!(
        (d.steps[0].due, d.steps[0].start, d.steps[0].remind),
        (None, Some(day("2026-11-27")), Some(day("2026-11-26")))
    );
    assert_eq!(p.sections, []);
    // A target given is kept.
    r.target = Some(Target::Inbox);
    assert_eq!(s.preview_run(&r).unwrap().target, Target::Inbox);
}

#[test]
fn r_3_10_54_the_preview_has_the_apps_shape() {
    // R-3.10.54: the JSON the app reads.
    let (s, _) = vault();
    let p = serde_json::to_value(s.preview_run(&request(PROC, &[])).unwrap()).unwrap();
    assert_eq!(json_fields(&p), ["sections", "steps", "target", "title"]);
    assert_eq!(
        json_fields(&p["steps"][2]),
        [
            "decision", "depth", "due", "options", "remind", "start", "title"
        ]
    );
    assert_eq!(
        json_fields(&p["steps"][2]["options"][0]),
        ["label", "section"]
    );
    assert_eq!(json_fields(&p["sections"][0]), ["name", "steps"]);
    assert_eq!(p["target"], serde_json::json!({ "kind": "inbox" }));
    assert_eq!(p["steps"][1]["due"], "2026-11-27");
    // The request as the app sends it.
    let r: RunPreviewRequest = serde_json::from_value(serde_json::json!({
        "procedure": PROC,
        "inputs": { "client": "Acme" },
        "target": null
    }))
    .unwrap();
    assert_eq!(r, request(PROC, &[("client", "Acme")]));
}

#[test]
fn r_3_10_54_refusals_are_start_procedures_and_nothing_is_written() {
    // R-3.10.54: the same refusal `start_procedure` gives (R-3.10.44's `invalidInput`), and a
    // preview, given or refused, writes nothing and records nothing.
    let (mut s, fs) = vault();
    let before = snapshot(&s, &fs);
    for r in [
        request(PROC, &[("client", "Acme @due(+1d)")]),
        request(PROC, &[("budget", "1")]),
        request("Nowhere.md", &[]),
        request("Web/index.md", &[]),
        RunPreviewRequest {
            target: Some(Target::Note {
                path: vp(PROC),
                heading: None,
            }),
            ..request(PROC, &[])
        },
    ] {
        let preview = s.preview_run(&r).unwrap_err();
        assert_eq!(snapshot(&s, &fs), before);
        let start = s.apply_ops(&[start_op(&r)], &APP).unwrap_err();
        assert_eq!(
            (preview.code, preview.field, &preview.refusal),
            (start.code, start.field, &start.refusal),
            "{r:?}"
        );
    }
    let e = s
        .preview_run(&request(PROC, &[("client", "Acme @due(+1d)")]))
        .unwrap_err();
    assert_eq!(
        e.refusal,
        Some(crate::session::Refusal::InvalidInput {
            input: "client".into()
        })
    );
    s.preview_run(&request(PROC, &[("client", "Acme")]))
        .unwrap();
    assert_eq!(snapshot(&s, &fs), before);
}

#[test]
fn r_3_10_54_a_branch_is_what_deciding_its_option_adds() {
    // R-3.10.54, R-3.1.79: the section previewed is the steps deciding its option adds to the
    // run started from the same values on the same day.
    let (mut s, _) = vault();
    let p = s
        .preview_run(&request(PROC, &[("client", "Acme")]))
        .unwrap();
    apply(&mut s, start_op(&request(PROC, &[("client", "Acme")])));
    let inbox = text(&s, "Inbox.md");
    let line = 1 + inbox
        .lines()
        .position(|l| l.contains("Decide: which plan"))
        .unwrap();
    apply(
        &mut s,
        Op::Complete {
            task: at("Inbox.md", u32::try_from(line).unwrap()),
            outcome: None,
            option: Some("Enterprise".into()),
        },
    );
    let after = text(&s, "Inbox.md");
    for step in &p.sections[1].steps {
        assert!(after.contains(&format!("- [ ] {}", step.title)), "{after}");
    }
    assert!(!after.contains("standard workspace"));
}

/// A run as written, read independently of the preview: its title without the link, and each
/// step below it as `(depth by indentation, title, due, start, remind, options)`, a decision's
/// options (subtasks of a task with an option pointing at a section) left out of the steps.
#[allow(clippy::type_complexity)] // a test's tuple, compared whole
fn written(
    text: &str,
) -> (
    String,
    Vec<(
        usize,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Vec<String>,
    )>,
) {
    let note = ParsedNote::parse(vp("Inbox.md"), text);
    let root = note
        .tasks
        .iter()
        .position(|t| t.token("procedure").is_some())
        .unwrap();
    let title = note.tasks[root].title.trim().to_owned();
    let title = title
        .rsplit_once(" [[")
        .map_or(title.clone(), |(t, _)| t.to_owned());
    let indent = |i: usize| {
        let line = text
            .lines()
            .nth(note.tasks[i].location.line as usize - 1)
            .unwrap();
        line.len() - line.trim_start().len()
    };
    let is_decision = |i: usize| {
        note.tasks[i]
            .subtasks
            .iter()
            .any(|&o| note.tasks[o].title.contains("→ [["))
    };
    let base = indent(root);
    let mut steps = Vec::new();
    let mut hidden: Vec<usize> = Vec::new();
    for (i, t) in note.tasks.iter().enumerate().skip(root + 1) {
        if indent(i) <= base {
            break;
        }
        if t.parent
            .is_some_and(|p| hidden.contains(&p) || is_decision(p))
        {
            hidden.push(i);
            continue;
        }
        let value = |key: &str| t.token(key).and_then(|k| k.value.clone());
        let options = if is_decision(i) {
            t.subtasks
                .iter()
                .map(|&o| note.tasks[o].title.trim().to_owned())
                .collect()
        } else {
            Vec::new()
        };
        steps.push((
            (indent(i) - base) / 2 - 1,
            t.title.trim().to_owned(),
            value("due"),
            value("start"),
            value("remind"),
            options,
        ));
    }
    (title, steps)
}

/// A procedure from generated parts: `inputs`, the main path's steps (each a title, a date token
/// or none, whether it uses the first input, whether it has a subtask) with a decision after
/// step `decision_at` when there are sections, and `sections` sections of one or two steps.
fn generated(
    inputs: &[&str],
    steps: &[(String, Option<String>, bool, bool)],
    decision_after: usize,
    sections: usize,
) -> String {
    let mut out = String::from("---\ntype: procedure\n");
    let _ = writeln!(out, "inputs: [{}]", inputs.join(", "));
    out.push_str("---\n# Gen\n\n");
    for (n, (title, date, uses, sub)) in steps.iter().enumerate() {
        let input = match (uses, inputs.first()) {
            (true, Some(i)) => format!(" for {{{{{i}}}}}"),
            _ => String::new(),
        };
        let date = date.as_ref().map_or(String::new(), |d| format!(" {d}"));
        let _ = writeln!(out, "- [ ] {title}{input}{date}");
        if *sub {
            let _ = writeln!(out, "  - [ ] Detail of {title} @due(+1d)");
        }
        if n == decision_after && sections > 0 {
            out.push_str("- [ ] Which way?\n");
            for k in 0..sections {
                let _ = writeln!(out, "  - [ ] Way {k} → [[#Part {k}]]");
                if k == 0 {
                    // An option's own subtask is the option's, never a step.
                    out.push_str("    - [ ] Inside way 0\n");
                }
            }
            out.push_str("  - [ ] Neither\n");
        }
    }
    for k in 0..sections {
        let _ = writeln!(out, "\n## Part {k}\n- [ ] Part {k} step @due(+{k}d)");
        if k % 2 == 1 {
            let _ = writeln!(out, "- [ ] Part {k} second");
        }
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn r_3_10_54_the_preview_is_what_start_procedure_writes(
        inputs in proptest::sample::subsequence(vec!["client", "owner", "plan"], 0..=3),
        steps in proptest::collection::vec(
            (
                "[A-Z][a-z]{2,8}( [a-z]{2,6}){0,2}",
                proptest::option::of(
                    (proptest::sample::select(vec!["due", "start", "remind"]), 0i32..40)
                        .prop_map(|(k, n)| format!("@{k}(+{n}d)")),
                ),
                any::<bool>(),
                any::<bool>(),
            ),
            1..5,
        ),
        decision_after in 0usize..4,
        sections in 0usize..3,
        // Mostly plain values, some with markup a value may not bring in (R-3.1.78).
        values in proptest::collection::vec(
            prop_oneof![4 => "[A-Za-z0-9 ]{0,10}", 1 => "[A-Za-z0-9 #@()+\\[\\]-]{0,10}"],
            3,
        ),
        title in proptest::option::of("[A-Za-z ]{0,10}"),
    ) {
        // R-3.10.54: for any procedure and values the preview is the run start_procedure then
        // writes (its title, every step's depth, title and dates, each decision's options), or
        // the same refusal; and the preview writes nothing.
        let steps: Vec<(String, Option<String>, bool, bool)> = steps;
        let source = generated(&inputs, &steps, decision_after, sections);
        let (mut s, fs) = session(&[("P.md", &source), ("Inbox.md", "# Inbox\n")]);
        let mut r = request("P.md", &[]);
        r.inputs = inputs
            .iter()
            .zip(&values)
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect();
        r.title = title;
        let before = snapshot(&s, &fs);
        let preview = s.preview_run(&r);
        prop_assert_eq!(&snapshot(&s, &fs), &before);
        let started = s.apply_ops(&[start_op(&r)], &APP);
        match (preview, started) {
            (Ok(p), Ok(_)) => {
                let (title, want) = written(&text(&s, "Inbox.md"));
                prop_assert_eq!(&p.title, &title);
                prop_assert_eq!(&p.target, &Target::Inbox);
                let got: Vec<_> = p
                    .steps
                    .iter()
                    .map(|x| {
                        let date = |d: Option<crate::model::DateValue>| d.map(|d| d.to_string());
                        let options = x
                            .options
                            .iter()
                            .map(|o| match &o.section {
                                Some(sec) => format!("{} → [[Gen#{sec}]]", o.label),
                                None => o.label.clone(),
                            })
                            .collect();
                        (x.depth, x.title.clone(), date(x.due), date(x.start), date(x.remind), options)
                    })
                    .collect();
                prop_assert_eq!(got, want, "{}", source);
                prop_assert_eq!(p.sections.len(), sections);
            }
            (Err(p), Err(e)) => {
                prop_assert_eq!((p.code, p.field, p.refusal), (e.code, e.field, e.refusal));
            }
            (p, e) => prop_assert!(false, "preview {:?}, start {:?}", p, e.map(|_| ())),
        }
    }
}

#[test]
fn r_3_10_54_the_preview_leaves_the_vaults_id_generator_alone() {
    // R-3.10.54: the preview takes its ids from a generator of its own; the vault's is not
    // advanced. Two vaults seeded alike: one starts the run, the other previews it first and
    // then starts it. A preview that drew from the vault's generator would shift every `@id`
    // the run writes after it.
    let r = request(PROC, &[("client", "Acme")]);
    let (mut plain, _) = vault();
    apply(&mut plain, start_op(&r));
    let (mut previewed, _) = vault();
    previewed.preview_run(&r).unwrap();
    previewed.preview_run(&r).unwrap();
    apply(&mut previewed, start_op(&r));
    let want = text(&plain, "Inbox.md");
    assert!(want.contains("@id("), "the run writes ids: {want}");
    assert_eq!(text(&previewed, "Inbox.md"), want);
}

#[test]
fn r_3_10_54_a_title_ending_in_its_own_link_keeps_it_when_the_procedure_has_none() {
    // Regression (review finding vault-core-format#1; R-3.10.54: the preview's title is "the
    // run's title without the link to the procedure"): a procedure no link can name (`#` in its
    // title and file name) gets none, yet the title lost its own last link, in the preview and
    // in `{{title}}` as a branch filled it in.
    const RELEASE: &str = "C# release.md";
    let (mut s, _) = super::session(&[
        (
            RELEASE,
            "---\ntype: procedure\n---\n# C# release\n\n- [ ] Note {{title}}\n- [ ] Decide: go?\n  - [ ] Yes → [[#Go]]\n\n## Go\n- [ ] Announce {{title}}\n",
        ),
        ("Acme.md", "# Acme\n"),
    ]);
    let r = RunPreviewRequest {
        title: Some("Ship [[Acme]]".into()),
        ..request(RELEASE, &[])
    };
    let p = s.preview_run(&r).unwrap();
    assert_eq!(p.title, "Ship [[Acme]]");
    assert_eq!(p.steps[0].title, "Note Ship [[Acme]]");
    assert_eq!(p.sections[0].steps[0].title, "Announce Ship [[Acme]]");
    apply(&mut s, start_op(&r));
    let inbox = text(&s, "Inbox.md");
    assert!(
        inbox.contains("- [ ] Ship [[Acme]] @id("),
        "no link to the procedure: {inbox}"
    );
    let decision = super::procedures::line_of(&s, "Inbox.md", "Decide: go?");
    apply(
        &mut s,
        Op::Complete {
            task: at("Inbox.md", decision),
            outcome: None,
            option: Some("Yes".into()),
        },
    );
    let after = text(&s, "Inbox.md");
    assert!(after.contains("- [ ] Announce Ship [[Acme]]"), "{after}");
}
