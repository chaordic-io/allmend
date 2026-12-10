// SPDX-License-Identifier: AGPL-3.0-or-later
//! Procedures in the session (R-3.1.77 to R-3.1.79, R-3.10.43): docs/proposals/procedures.md
//! steps 1 to 3.

use std::fmt::Write as _;

use super::files::{apply, text, undo_all};
use super::templates::all_tasks;
use super::*;
use crate::format::procedure::tests::ONBOARDING;
use crate::ops::Target;

pub(super) const PROC: &str = "procedures/Client onboarding.md";

pub(super) fn vault() -> (Session, Arc<MemoryFs>) {
    session(&[
        (PROC, ONBOARDING),
        ("Web/index.md", "---\ntype: project\nkey: web\n---\n# Web\n"),
        (
            "Web/sops/Release.md",
            "---\ntype: procedure\ninputs: [version]\n---\n# Release\n- [ ] Tag {{version}} @due(+1w)\n",
        ),
        ("Plan.md", "# Plan\n\n- [ ] Real task\n"),
    ])
}

fn start(inputs: &[(&str, &str)]) -> Op {
    Op::StartProcedure {
        procedure: vp(PROC),
        inputs: inputs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
        target: None,
        title: None,
    }
}

#[test]
fn r_3_10_43_procedures_are_listed_with_their_project_and_inputs() {
    // R-3.10.43, §Q4 (a): every procedure by title; a project offers its own first, then the
    // vault's; elsewhere only the vault-wide ones.
    let (s, _) = vault();
    let all: Vec<(String, Option<String>, Vec<String>)> = s
        .procedures()
        .into_iter()
        .map(|p| (p.path.as_str().to_owned(), p.project, p.inputs))
        .collect();
    assert_eq!(
        all,
        [
            (
                PROC.to_owned(),
                None,
                vec!["client".to_owned(), "plan owner".to_owned()]
            ),
            (
                "Web/sops/Release.md".to_owned(),
                Some("web".to_owned()),
                vec!["version".to_owned()]
            ),
        ]
    );
    let offered = |p: Option<&str>| -> Vec<String> {
        s.offered_procedures(p)
            .into_iter()
            .map(|x| x.title)
            .collect()
    };
    assert_eq!(offered(Some("WEB")), ["Release", "Client onboarding"]);
    assert_eq!(offered(None), ["Client onboarding"]);
    assert_eq!(offered(Some("nope")), ["Client onboarding"]);
    // The shape is the app's.
    let mut fields: Vec<String> = serde_json::to_value(&s.procedures()[0])
        .unwrap()
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    fields.sort();
    assert_eq!(fields, super::app_type_fields("ProcedureSummary"));
}

#[test]
fn r_3_3_103_a_project_is_named_by_key_title_or_folder_name_accents_aside() {
    // R-3.3.103, R-3.7.15: `list_procedures {project}` takes the project's key, title or folder
    // name, ignoring letter case and accents, the way every project name is matched.
    let (s, _) = session(&[
        (
            "clients/acme-corp/index.md",
            "---\ntype: project\nkey: acme\ntitle: Café\n---\n# Café\n",
        ),
        (
            "clients/acme-corp/procedures/Hand-over.md",
            "---\ntype: procedure\n---\n# Hand-over\n- [ ] Step\n",
        ),
        (
            "procedures/Wide.md",
            "---\ntype: procedure\n---\n# Wide\n- [ ] Step\n",
        ),
    ]);
    let offered = |p: Option<&str>| -> Vec<String> {
        s.offered_procedures(p)
            .into_iter()
            .map(|x| x.title)
            .collect()
    };
    for name in [
        "acme",
        "ACME",
        "acme-corp",
        "clients/acme-corp",
        "Café",
        "cafe",
    ] {
        assert_eq!(offered(Some(name)), ["Hand-over", "Wide"], "{name}");
    }
    assert_eq!(offered(None), ["Wide"]);
}

#[test]
fn r_3_2_28_a_task_in_no_run_reads_without_building_the_vault() {
    // R-3.2.28 (10,000 notes), R-3.10.44: reading a task asks whether it is in a run; a task in
    // none answers that from its own note, without the vault-wide note set a write builds.
    let (mut s, fs) = session(&[]);
    for i in 0..10_000 {
        fs.write_atomic(
            &vp(&format!("n/{i}.md")),
            format!(
                "# Note {i}\n\n- [ ] task {i} @id(t-{i:06}) [[Note {}]]\n",
                i + 1
            )
            .as_bytes(),
        )
        .unwrap();
    }
    s.reload().unwrap();
    let note = s.note(&vp("n/5.md")).unwrap();
    let started = std::time::Instant::now();
    for _ in 0..2_000 {
        assert!(s.run_state(note, 0).is_none());
    }
    let took = started.elapsed();
    assert!(took < std::time::Duration::from_secs(1), "took {took:?}");
}

#[test]
fn r_3_1_77_a_procedures_steps_are_no_tasks_until_marked_otherwise() {
    // R-3.1.77, R-3.10.43: a procedure's steps are in no list, query, agenda or lookup; marking a
    // note takes its tasks out, unmarking brings them back, each one undoable change.
    let (mut s, _) = vault();
    assert_eq!(all_tasks(&s), ["Real task"]);
    assert_eq!(s.agenda(date(2000, 1, 1), date(2100, 1, 1)), []);
    let r = apply(
        &mut s,
        Op::MarkProcedure {
            note: vp("PLAN.md"),
        },
    );
    assert_eq!(
        text(&s, "Plan.md"),
        "---\ntype: procedure\n---\n# Plan\n\n- [ ] Real task\n"
    );
    assert_eq!(all_tasks(&s), Vec::<String>::new());
    assert_eq!(s.procedures().len(), 3);
    undo_all(&mut s, &r);
    assert_eq!(all_tasks(&s), ["Real task"]);
    apply(
        &mut s,
        Op::MarkProcedure {
            note: vp("Plan.md"),
        },
    );
    apply(
        &mut s,
        Op::UnmarkProcedure {
            note: vp("Plan.md"),
        },
    );
    assert_eq!(text(&s, "Plan.md"), "# Plan\n\n- [ ] Real task\n");
    let e = s
        .apply_ops(
            &[Op::MarkProcedure {
                note: vp("Web/index.md"),
            }],
            &APP,
        )
        .unwrap_err();
    assert_eq!(e.code, "invalid");
}

#[test]
fn r_3_10_43_a_run_is_started_decided_and_undone() {
    // R-3.10.43, R-3.1.78, R-3.1.79: the run in the Inbox as the actor, one change each; its
    // task in the result; its steps real tasks; deciding with an option continues it in one
    // change, and undoing that takes the decision and the branch back together.
    let (mut s, _) = vault();
    let actor = crate::history::Actor::Agent("claude".into());
    let r = s
        .apply_ops(&[start(&[("CLIENT", "Acme")])], &actor)
        .unwrap();
    assert_eq!(r.changes.len(), 1);
    let row = r.task.as_ref().unwrap();
    let run_line = 1 + text(&s, "Inbox.md")
        .lines()
        .position(|l| l.contains("@procedure("))
        .unwrap();
    assert_eq!(
        (row.path.as_str(), usize::try_from(row.line).unwrap()),
        ("Inbox.md", run_line)
    );
    assert!(row.id.is_some());
    let feed = s.history(&HistoryFilter::default()).unwrap();
    assert_eq!(feed[0].actor, actor);
    let tasks = all_tasks(&s);
    assert!(
        tasks.contains(&"Kick-off call with Acme".to_owned()),
        "{tasks:?}"
    );
    assert!(tasks.contains(&"Send the welcome pack".to_owned()));
    let inbox = text(&s, "Inbox.md");
    assert!(inbox.contains("@due(2026-11-27)"), "{inbox}");
    let line = 1 + inbox
        .lines()
        .position(|l| l.contains("Decide: which plan"))
        .unwrap();
    let decided = s
        .apply_ops(
            &[Op::Complete {
                task: at("Inbox.md", u32::try_from(line).unwrap()),
                outcome: Some("Enterprise, signed".into()),
                option: Some("Enterprise".into()),
            }],
            &APP,
        )
        .unwrap();
    assert_eq!(decided.changes.len(), 1);
    let after = text(&s, "Inbox.md");
    assert!(after.contains("Outcome: Enterprise, signed"), "{after}");
    assert!(after.contains("Ask security for the review"));
    assert!(!after.contains("standard workspace"));
    assert!(all_tasks(&s).contains(&"Ask security for the review".to_owned()));
    undo_all(&mut s, &decided);
    assert_eq!(text(&s, "Inbox.md"), inbox);
    // An option the decision does not have changes nothing.
    let e = s
        .apply_ops(
            &[Op::Complete {
                task: at("Inbox.md", u32::try_from(line).unwrap()),
                outcome: None,
                option: Some("Platinum".into()),
            }],
            &APP,
        )
        .unwrap_err();
    assert_eq!((e.code, e.field), ("invalid", Some("option")));
    assert_eq!(text(&s, "Inbox.md"), inbox);
    undo_all(&mut s, &r);
    assert!(!text(&s, "Inbox.md").contains("Client onboarding"));
}

#[test]
fn r_3_10_43_refusals_and_isolation() {
    // R-3.10.43: a procedure is found in any letter case; a note that is none, an unknown input,
    // a target that is the procedure are `invalid` with their field; a project's procedure
    // goes into the project; another vault's procedure is not found here.
    let (mut s, _) = vault();
    let r = apply(
        &mut s,
        Op::StartProcedure {
            procedure: vp("web/SOPS/release.md"),
            inputs: [("version".to_owned(), "1.2".to_owned())].into(),
            target: None,
            title: Some("Ship 1.2".into()),
        },
    );
    assert_eq!(r.files[0].path, vp("Web/index.md"));
    assert!(text(&s, "Web/index.md").contains("- [ ] Ship 1.2 [[Release]] @id("));
    assert!(text(&s, "Web/index.md").contains("  - [ ] Tag 1.2 @due(2026-12-02) @id("));
    for (op, field) in [
        (
            Op::StartProcedure {
                procedure: vp("Plan.md"),
                inputs: std::collections::BTreeMap::default(),
                target: None,
                title: None,
            },
            "procedure",
        ),
        (start(&[("budget", "1")]), "inputs"),
        (
            Op::StartProcedure {
                procedure: vp(PROC),
                inputs: std::collections::BTreeMap::default(),
                target: Some(Target::Note {
                    path: vp(PROC),
                    heading: None,
                }),
                title: None,
            },
            "target",
        ),
    ] {
        let e = s.apply_ops(&[op], &APP).unwrap_err();
        assert_eq!((e.code, e.field), ("invalid", Some(field)));
    }
    let (mut other, _) = session(&[("Inbox.md", "")]);
    let e = other.apply_ops(&[start(&[])], &APP).unwrap_err();
    assert_eq!(e.code, "notFound");
    // The op's JSON as the app sends it.
    let op: Op = serde_json::from_value(serde_json::json!({
        "kind": "start_procedure",
        "procedure": PROC,
        "inputs": { "client": "Acme" },
        "target": { "kind": "inbox" }
    }))
    .unwrap();
    assert!(matches!(
        op,
        Op::StartProcedure {
            target: Some(Target::Inbox),
            ..
        }
    ));
    let op: Op = serde_json::from_value(serde_json::json!({
        "kind": "complete",
        "task": { "vault": "v1", "path": "Inbox.md", "line": 3, "id": null },
        "option": "2"
    }))
    .unwrap();
    assert!(matches!(
        op,
        Op::Complete {
            option: Some(_),
            ..
        }
    ));
}

/// The note's text replaced as a plain editor would (the app's editor, another program).
fn rewrite(s: &mut Session, path: &str, text: &str) {
    write_text_as(s, path, text, &APP);
}

/// The 1-based line of the first line of `path` holding `needle`.
pub(super) fn line_of(s: &Session, path: &str, needle: &str) -> u32 {
    let at = text(s, path)
        .lines()
        .position(|l| l.contains(needle))
        .unwrap();
    u32::try_from(at + 1).unwrap()
}

#[test]
fn r_3_10_44_a_runs_panel_shows_how_far_it_is_and_the_decisions_options() {
    // R-3.10.44: every task of a run has the run on its panel: its task, its procedure, how
    // many steps are closed, the first open decision; a decision has its options, numbered as
    // `complete`'s `option` takes them. Outside a run there is none, and no options.
    let (mut s, _) = vault();
    apply(&mut s, start(&[("client", "Acme"), ("plan owner", "sam")]));
    let decision = line_of(&s, "Inbox.md", "Decide: which plan");
    let d = s.get_task(&at("Inbox.md", decision)).unwrap();
    let run = d.run.as_ref().unwrap();
    assert_eq!(run.task.line, line_of(&s, "Inbox.md", "@procedure("));
    assert_eq!(run.named, PROC);
    assert_eq!(
        run.procedure.as_ref().map(|p| p.title.as_str()),
        Some("Client onboarding")
    );
    assert_eq!((run.progress.done, run.progress.total), (0, 4));
    assert_eq!(run.waiting.as_ref().map(|w| w.line), Some(decision));
    assert!(run.pending.is_empty() && !run.changed);
    let options: Vec<(u32, &str, Option<&str>, bool)> = d
        .options
        .iter()
        .map(|o| (o.number, o.label.as_str(), o.section.as_deref(), o.ticked))
        .collect();
    assert_eq!(
        options,
        [
            (1, "Standard", Some("Standard setup"), false),
            (2, "Enterprise", Some("Enterprise setup"), false)
        ]
    );
    // A step has the run, no options; the run's own task has it too.
    let step = s
        .get_task(&at("Inbox.md", line_of(&s, "Inbox.md", "shared folder")))
        .unwrap();
    assert_eq!(step.options, []);
    assert_eq!(step.run.as_ref().map(|r| r.task.line), Some(run.task.line));
    let folder = line_of(&s, "Inbox.md", "shared folder");
    apply(
        &mut s,
        Op::Complete {
            task: at("Inbox.md", folder),
            outcome: None,
            option: None,
        },
    );
    apply(
        &mut s,
        Op::Complete {
            task: at("Inbox.md", decision),
            outcome: None,
            option: Some("1".into()),
        },
    );
    let root = s
        .get_task(&at("Inbox.md", line_of(&s, "Inbox.md", "@procedure(")))
        .unwrap();
    let run = root.run.unwrap();
    // The branch's step went in beside the main path's: 2 of 5 closed, nothing waiting.
    assert_eq!((run.progress.done, run.progress.total), (2, 5));
    // R-3.2.32: one count, the run task's row's.
    assert_eq!(root.task.progress, Some(run.progress));
    assert_eq!(run.waiting, None);
    // A task in no run has neither.
    let plain = s.get_task(&at("Plan.md", 3)).unwrap();
    assert!(plain.run.is_none() && plain.options.is_empty());
    // The shapes are the app's.
    let fields = |v: serde_json::Value| -> Vec<String> {
        let mut f: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
        f.sort();
        f
    };
    assert_eq!(
        fields(serde_json::to_value(&d.options[0]).unwrap()),
        super::app_type_fields("DecisionOption")
    );
    assert_eq!(
        fields(serde_json::to_value(d.run.as_ref().unwrap()).unwrap()),
        super::app_type_fields("RunState")
    );
}

#[test]
fn r_3_1_81_a_run_is_told_when_its_procedure_changed_since_it_started() {
    // R-3.1.81, §Q1 (a): a run records the procedure's version as `@procedure-version`; a
    // changed step makes `changed` true on its panel, prose around the steps does not, and a
    // branch still comes from the procedure as it is now.
    let (mut s, _) = vault();
    apply(&mut s, start(&[("client", "Acme")]));
    let inbox = text(&s, "Inbox.md");
    assert!(inbox.contains("@procedure-version("), "{inbox}");
    let changed = |s: &Session| {
        let line = line_of(s, "Inbox.md", "@procedure(");
        s.get_task(&at("Inbox.md", line))
            .unwrap()
            .run
            .unwrap()
            .changed
    };
    assert!(!changed(&s));
    let prose = ONBOARDING.replace(
        "# Client onboarding\n",
        "# Client onboarding\n\nAsk Sam first.\n",
    );
    rewrite(&mut s, PROC, &prose);
    assert!(!changed(&s), "prose is no step");
    let reworded = prose.replace(
        "Turn on the standard workspace",
        "Turn on the basic workspace",
    );
    rewrite(&mut s, PROC, &reworded);
    assert!(changed(&s));
    let decision = line_of(&s, "Inbox.md", "Decide: which plan");
    apply(
        &mut s,
        Op::Complete {
            task: at("Inbox.md", decision),
            outcome: None,
            option: Some("Standard".into()),
        },
    );
    assert!(text(&s, "Inbox.md").contains("Turn on the basic workspace"));
    // Back as it was: no longer changed.
    rewrite(&mut s, PROC, ONBOARDING);
    assert!(!changed(&s));
}

#[test]
fn r_3_10_44_continue_the_run_adds_a_branch_decided_in_a_plain_editor() {
    // R-3.10.44, R-3.1.79: a decision ticked in a plain editor leaves its branch pending, which
    // the panel names; `continue_run` on any task of the run adds it in one undoable change,
    // and only that run's; a task in no run writes nothing.
    let (mut s, _) = vault();
    apply(&mut s, start(&[("client", "Acme")]));
    apply(
        &mut s,
        Op::StartProcedure {
            procedure: vp(PROC),
            inputs: [("client".to_owned(), "Beta".to_owned())].into(),
            target: Some(Target::Note {
                path: vp("Other.md"),
                heading: None,
            }),
            title: None,
        },
    );
    let ticked = |t: &str, who: &str| {
        let mut out = String::new();
        let mut inside = false;
        for l in t.lines() {
            if l.contains("Decide: which plan is") {
                inside = l.contains(who);
            }
            let l = if inside && (l.contains("Decide: which plan") || l.contains("Enterprise →"))
            {
                l.replacen("[ ]", "[x]", 1)
            } else {
                l.to_owned()
            };
            out.push_str(&l);
            out.push('\n');
        }
        out
    };
    let plain = ticked(&text(&s, "Inbox.md"), "Acme");
    rewrite(&mut s, "Inbox.md", &plain);
    let other = ticked(&text(&s, "Other.md"), "Beta");
    rewrite(&mut s, "Other.md", &other);
    let decision = line_of(&s, "Inbox.md", "Decide: which plan");
    let run = s.get_task(&at("Inbox.md", decision)).unwrap().run.unwrap();
    assert_eq!(
        run.pending.iter().map(|p| p.line).collect::<Vec<_>>(),
        [decision]
    );
    let step = line_of(&s, "Inbox.md", "Kick-off");
    let r = apply(
        &mut s,
        Op::ContinueRun {
            task: at("Inbox.md", step),
        },
    );
    assert_eq!(r.changes.len(), 1);
    let after = text(&s, "Inbox.md");
    assert!(after.contains("Ask security for the review"), "{after}");
    assert!(after.contains("@continued"));
    assert_eq!(text(&s, "Other.md"), other, "another run is left as it is");
    let run = s
        .get_task(&at("Inbox.md", line_of(&s, "Inbox.md", "@procedure(")))
        .unwrap()
        .run
        .unwrap();
    assert_eq!(run.pending, []);
    undo_all(&mut s, &r);
    assert_eq!(text(&s, "Inbox.md"), plain);
    let none = apply(
        &mut s,
        Op::ContinueRun {
            task: at("Plan.md", 3),
        },
    );
    assert_eq!(none.changes, []);
    let op: Op = serde_json::from_value(serde_json::json!({
        "kind": "continue_run",
        "task": { "vault": "v1", "path": "Inbox.md", "line": 3, "id": null }
    }))
    .unwrap();
    assert!(matches!(op, Op::ContinueRun { .. }));
}

#[test]
fn r_3_10_44_a_run_in_another_vault_knows_no_procedure_here() {
    // R-3.10.44, isolation: a run whose procedure is another vault's names it but has none here:
    // nothing pending can be added, nothing is "changed", and continuing writes nothing.
    let run = "# Inbox\n- [ ] Onboarding [[Client onboarding]] @id(t-100001) @procedure(procedures/Client onboarding.md) @procedure-version(00000000)\n  - [x] Pick @id(t-100002)\n    - [x] Enterprise → [[Client onboarding#Enterprise setup]]\n";
    let (mut s, _) = session(&[("Inbox.md", run)]);
    let d = s.get_task(&at("Inbox.md", 3)).unwrap();
    let state = d.run.unwrap();
    assert_eq!(state.named, PROC);
    assert!(state.procedure.is_none() && state.pending.is_empty() && !state.changed);
    let r = apply(
        &mut s,
        Op::ContinueRun {
            task: at("Inbox.md", 3),
        },
    );
    assert_eq!(r.changes, []);
    assert_eq!(text(&s, "Inbox.md"), run);
}

#[test]
fn r_3_10_44_a_value_that_cannot_go_in_names_its_input() {
    // R-3.10.44: the refusal names the input, so the start dialog marks that field.
    let (mut s, _) = vault();
    let e = s
        .apply_ops(&[start(&[("client", "Acme @due(+1d)")])], &APP)
        .unwrap_err();
    assert_eq!((e.code, e.field), ("invalid", Some("inputs")));
    assert_eq!(
        e.refusal,
        Some(crate::session::Refusal::InvalidInput {
            input: "client".into()
        })
    );
}

#[test]
fn r_3_2_35_procedure_finds_the_runs_of_a_procedure() {
    // R-3.2.35: `procedure:` matches the run's task by the procedure's path, path without
    // `.md` or file name, letter case aside; not its steps, not another procedure's runs.
    let (mut s, _) = vault();
    apply(&mut s, start(&[("client", "Acme")]));
    apply(
        &mut s,
        Op::StartProcedure {
            procedure: vp("Web/sops/Release.md"),
            inputs: [("version".to_owned(), "2".to_owned())].into(),
            target: None,
            title: None,
        },
    );
    for q in [
        "procedure:\"client onboarding\"",
        "procedure:\"procedures/Client onboarding.md\"",
        "procedure:\"procedures/client onboarding\"",
        "procedure:[[Client onboarding]]",
    ] {
        let rows = s
            .query_tasks(&TaskQuery::Query {
                limit: None,
                text: q.into(),
            })
            .unwrap()
            .tasks
            .unwrap();
        let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(titles.len(), 1, "{q}: {titles:?}");
        assert!(titles[0].starts_with("Client onboarding: Acme"), "{q}");
    }
    let rows = s
        .query_tasks(&TaskQuery::Query {
            limit: None,
            text: "procedure:Release".into(),
        })
        .unwrap()
        .tasks
        .unwrap();
    assert_eq!(rows.len(), 1);
    let none = s
        .query_tasks(&TaskQuery::Query {
            limit: None,
            text: "procedure:sops".into(),
        })
        .unwrap()
        .tasks
        .unwrap();
    assert_eq!(none, []);
}

/// The Inbox's run of the onboarding procedure for Acme, with the plan decision's options
/// written `standard` and `enterprise` (`[ ]`, `[x]` or `[-]`) as a plain editor would.
fn run_with_options(s: &mut Session, standard: char, enterprise: char) -> String {
    apply(s, start(&[("client", "Acme")]));
    let mut edited = String::new();
    for l in text(s, "Inbox.md").lines() {
        let l = if l.contains("Standard →") {
            l.replacen("[ ]", &format!("[{standard}]"), 1)
        } else if l.contains("Enterprise →") {
            l.replacen("[ ]", &format!("[{enterprise}]"), 1)
        } else {
            l.to_owned()
        };
        edited.push_str(&l);
        edited.push('\n');
    }
    rewrite(s, "Inbox.md", &edited);
    edited
}

/// Decides the plan decision of the Inbox's run with `option`.
fn decide_plan(s: &mut Session, option: &str) -> ApplyResult {
    let line = line_of(s, "Inbox.md", "Decide: which plan");
    apply(
        s,
        Op::Complete {
            task: at("Inbox.md", line),
            outcome: None,
            option: Some(option.into()),
        },
    )
}

#[test]
fn r_3_1_79_deciding_cancels_an_option_ticked_already() {
    // Regression (review question app-ui-tasks#1; R-3.1.79 as amended, assumed 2026-12-01):
    // with "Standard" ticked in the file, deciding "Enterprise" left both ticked, so the
    // decision was ambiguous and no branch went in. The other option is cancelled with the
    // completion, the chosen branch goes in, and one undo takes all of it back.
    let (mut s, _) = vault();
    let before = run_with_options(&mut s, 'x', ' ');
    let r = decide_plan(&mut s, "Enterprise");
    assert_eq!(r.changes.len(), 1);
    let after = text(&s, "Inbox.md");
    let standard = after.lines().find(|l| l.contains("Standard →")).unwrap();
    assert!(standard.starts_with("    - [-] Standard →"), "{after}");
    assert!(standard.contains("@cancelled("), "{after}");
    assert!(!standard.contains("@done("), "{after}");
    assert!(after.contains("    - [x] Enterprise → "), "{after}");
    assert!(after.contains("Ask security for the review"), "{after}");
    assert!(!after.contains("standard workspace"), "{after}");
    undo_all(&mut s, &r);
    assert_eq!(text(&s, "Inbox.md"), before);
}

#[test]
fn r_3_1_79_deciding_when_two_options_are_ticked_keeps_the_chosen_one() {
    // Regression (review question app-ui-tasks#1): both options ticked in the file, deciding
    // one of them ticked nothing new and added no branch (several ticked). The chosen one
    // stays ticked, the other is cancelled, and its branch goes in.
    let (mut s, _) = vault();
    let before = run_with_options(&mut s, 'x', 'x');
    let r = decide_plan(&mut s, "1");
    let after = text(&s, "Inbox.md");
    assert!(after.contains("    - [x] Standard → "), "{after}");
    assert!(after.contains("    - [-] Enterprise → "), "{after}");
    assert!(after.contains("standard workspace"), "{after}");
    assert!(!after.contains("Ask security for the review"), "{after}");
    undo_all(&mut s, &r);
    assert_eq!(text(&s, "Inbox.md"), before);
}

#[test]
fn r_3_1_79_a_cancelled_option_stays_as_it_is_and_can_be_chosen() {
    // R-3.1.79: an option cancelled already is left as it is when another is chosen, and
    // choosing a cancelled option ticks it (its `@cancelled` goes).
    let (mut s, _) = vault();
    run_with_options(&mut s, '-', ' ');
    let cancelled = text(&s, "Inbox.md")
        .lines()
        .find(|l| l.contains("Standard →"))
        .unwrap()
        .to_owned();
    decide_plan(&mut s, "Enterprise");
    let after = text(&s, "Inbox.md");
    assert!(after.contains(&format!("{cancelled}\n")), "{after}");
    let (mut s, _) = vault();
    run_with_options(&mut s, ' ', '-');
    decide_plan(&mut s, "Enterprise");
    let after = text(&s, "Inbox.md");
    let enterprise = after.lines().find(|l| l.contains("Enterprise →")).unwrap();
    assert!(enterprise.starts_with("    - [x] Enterprise →"), "{after}");
    assert!(!enterprise.contains("@cancelled"), "{after}");
    assert!(after.contains("    - [-] Standard → "), "{after}");
    assert!(after.contains("Ask security for the review"), "{after}");
}

#[test]
fn r_3_1_79_a_decision_outside_a_run_settles_its_options_too() {
    // R-3.1.79, R-3.3.103: `complete` with an option on a task in no run (an agent's question)
    // ticks the option and cancels the others in the same change; no branch, nothing else.
    let (mut s, _) = session(&[(
        "Plan.md",
        "# Plan\n\n- [ ] Which venue?\n  - [x] Hall\n  - [ ] Garden\n    - [ ] Ask about rain\n  - [ ] Other: …\n- [ ] Book it\n",
    )]);
    let r = apply(
        &mut s,
        Op::Complete {
            task: at("Plan.md", 3),
            outcome: None,
            option: Some("Garden".into()),
        },
    );
    let after = text(&s, "Plan.md");
    let lines: Vec<&str> = after.lines().collect();
    assert!(lines[2].starts_with("- [x] Which venue? @done("), "{after}");
    assert!(lines[3].starts_with("  - [-] Hall @cancelled("), "{after}");
    assert!(lines[4].starts_with("  - [x] Garden @done("), "{after}");
    assert_eq!(lines[5], "    - [ ] Ask about rain");
    assert!(
        lines[6].starts_with("  - [-] Other: … @cancelled("),
        "{after}"
    );
    assert_eq!(lines[7], "- [ ] Book it");
    assert_eq!(lines.len(), 8);
    undo_all(&mut s, &r);
    assert!(text(&s, "Plan.md").contains("  - [x] Hall\n  - [ ] Garden\n"));
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(32))]

    #[test]
    fn r_3_1_79_completing_with_an_option_settles_every_other_option(
        statuses in proptest::collection::vec((proptest::sample::select(vec![' ', 'x', '-']), proptest::bool::ANY), 2..5),
        pick in 0usize..4,
        in_run in proptest::bool::ANY,
    ) {
        // R-3.1.79 (assumed 2026-12-01): after `complete` with any option, that option is
        // ticked and every other option is cancelled, whatever they were; no other line
        // changes but the decision's and the branch's; one undo restores the text exactly.
        let pick = pick % statuses.len();
        let mut procedure = String::from("---\ntype: procedure\n---\n# P\n- [ ] Step\n");
        for i in 0..statuses.len() {
            let _ = writeln!(procedure, "## S{i}\n- [ ] Branch step {i}");
        }
        let mut inbox = String::from("# Inbox\n");
        inbox.push_str(if in_run { "- [ ] Run [[P]] @procedure(P.md)\n" } else { "- [ ] Not a run\n" });
        inbox.push_str("  - [ ] Pick\n");
        for (i, (status, section)) in statuses.iter().enumerate() {
            let arrow = if *section { format!(" → [[P#S{i}]]") } else { String::new() };
            let _ = writeln!(inbox, "    - [{status}] Option {i}{arrow}");
            if i == 0 {
                inbox.push_str("      - [ ] Detail of option 0\n");
            }
        }
        inbox.push_str("  - [ ] After\nProse.\n");
        let (mut s, _) = session(&[("P.md", &procedure), ("Inbox.md", &inbox)]);
        let before = text(&s, "Inbox.md");
        let r = apply(&mut s, Op::Complete {
            task: at("Inbox.md", 3),
            outcome: None,
            option: Some((pick + 1).to_string()),
        });
        let after = text(&s, "Inbox.md");
        let branch = format!("Branch step {pick}");
        let branched = in_run && statuses[pick].1;
        proptest::prop_assert_eq!(after.matches("Branch step").count(), usize::from(branched), "{}", after);
        proptest::prop_assert_eq!(after.matches(&branch).count(), usize::from(branched), "{}", after);
        let kept: Vec<&str> = after.lines().filter(|l| !l.contains("Branch step")).collect();
        let old: Vec<&str> = before.lines().collect();
        proptest::prop_assert_eq!(kept.len(), old.len(), "{}", after);
        for (k, (new, was)) in kept.iter().zip(&old).enumerate() {
            if let Some(i) = (0..statuses.len()).find(|i| was.contains(&format!("] Option {i}"))) {
                let want = if i == pick { "[x]" } else { "[-]" };
                proptest::prop_assert!(new.starts_with(&format!("    - {want} Option {i}")), "{}", after);
                if was.starts_with(&format!("    - {want}")) {
                    // Ticked or cancelled already: left as it is, but for the flag its branch
                    // going in gives the chosen one.
                    let flagged = format!("{was} @continued");
                    let want_line = if i == pick && branched { flagged.as_str() } else { was };
                    proptest::prop_assert_eq!(*new, want_line, "{}", after);
                } else {
                    let token = if i == pick { "@done(" } else { "@cancelled(" };
                    proptest::prop_assert!(new.contains(token), "{}", after);
                }
            } else if k == 2 {
                proptest::prop_assert!(new.starts_with("  - [x] Pick @done("), "{}", after);
            } else {
                proptest::prop_assert_eq!(new, was, "{}", after);
            }
        }
        undo_all(&mut s, &r);
        proptest::prop_assert_eq!(text(&s, "Inbox.md"), before);
    }
}

/// `create_procedure` of `name` in `folder`, in the language `locale` picks.
fn create_procedure(folder: &str, name: &str, locale: &str) -> Op {
    Op::CreateProcedure {
        folder: folder.into(),
        name: name.into(),
        locale: locale.into(),
    }
}

#[test]
fn r_3_1_90_new_procedure_writes_the_example_in_one_change() {
    // R-3.1.90, R-3.10.43, R-3.6.119: the note with the example in the locale's language, marked,
    // named as `create_note` names a note, one change as the actor, undone in one undo; it is
    // listed as a procedure with the example's input.
    use crate::vault::procedure_example::procedure_example;
    let (mut s, fs) = session(&[("Plan.md", "# Plan\n")]);
    let actor = crate::history::Actor::Agent("claude".into());
    let r = s
        .apply_ops(
            &[create_procedure("procedures", "Hand-over", "de-CH")],
            &actor,
        )
        .unwrap();
    assert_eq!(r.created, Some(vp("procedures/Hand-over.md")));
    assert_eq!(r.changes.len(), 1);
    assert_eq!(
        text(&s, "procedures/Hand-over.md"),
        procedure_example("de-CH", "Hand-over")
    );
    assert_eq!(
        s.history(&HistoryFilter::default()).unwrap()[0].actor,
        actor
    );
    let listed: Vec<(String, Vec<String>)> = s
        .procedures()
        .into_iter()
        .map(|p| (p.title, p.inputs))
        .collect();
    assert_eq!(listed, [("Hand-over".to_owned(), vec!["Kunde".to_owned()])]);
    // Its steps are no tasks of the vault (R-3.1.77).
    assert_eq!(all_tasks(&s), Vec::<String>::new());
    // The same name again (any letter case) is numbered, as `create_note`'s is; an empty one is
    // Untitled; a folder that can't be one is `invalid`.
    let again = apply(&mut s, create_procedure("procedures", "hand-OVER", "en-US"));
    assert_eq!(again.created, Some(vp("procedures/hand-OVER 2.md")));
    let untitled = apply(&mut s, create_procedure("", " ", "fi"));
    assert_eq!(untitled.created, Some(vp("Untitled.md")));
    assert!(text(&s, "Untitled.md").contains("# Untitled\n"));
    for (folder, name) in [(".allmend", "x"), ("", "two\nlines")] {
        let e = s
            .apply_ops(&[create_procedure(folder, name, "en-US")], &APP)
            .unwrap_err();
        assert_eq!(e.code, "invalid", "{folder} {name}");
    }
    undo_all(&mut s, &r);
    assert!(fs.read(&vp("procedures/Hand-over.md")).unwrap().is_none());
    // The op's JSON as the app sends it.
    let op: Op = serde_json::from_value(serde_json::json!({
        "kind": "create_procedure",
        "folder": "procedures",
        "name": "Hand-over",
        "locale": "fr-FR"
    }))
    .unwrap();
    assert_eq!(op, create_procedure("procedures", "Hand-over", "fr-FR"));
}

#[test]
fn r_3_1_90_marking_a_note_never_adds_the_example() {
    // R-3.1.90, R-3.10.43 (regression): "Mark as procedure" writes only the `type:` line.
    let (mut s, _) = session(&[("Steps.md", "# Steps\n")]);
    apply(
        &mut s,
        Op::MarkProcedure {
            note: vp("Steps.md"),
        },
    );
    assert_eq!(text(&s, "Steps.md"), "---\ntype: procedure\n---\n# Steps\n");
}

#[test]
fn r_3_1_90_every_locales_example_runs_and_each_option_adds_exactly_its_section() {
    // R-3.1.90, R-3.1.78, R-3.1.79: a run started from the example in any locale has its three
    // main steps filled in and dated; deciding with the option that branches adds the section's
    // step, the other option adds nothing.
    use crate::format::procedure::Procedure;
    use crate::vault::procedure_example::PROCEDURE_EXAMPLES;
    for e in &PROCEDURE_EXAMPLES {
        for branch in [true, false] {
            let (mut s, _) = session(&[("Inbox.md", "# Inbox\n")]);
            let made = apply(
                &mut s,
                create_procedure("procedures", "Onboarding", e.locale),
            )
            .created
            .unwrap();
            let note = s.note(&made).unwrap().clone();
            let p = Procedure::read(&note).unwrap();
            let decision = &p.decisions[0];
            let decision_title = note.tasks[decision.task].title.trim().to_owned();
            let option = decision
                .options
                .iter()
                .position(|o| o.section.is_some() == branch)
                .unwrap();
            let section_step = note.tasks[p.sections[0].steps[0]]
                .title
                .replace(&format!("{{{{{}}}}}", p.inputs[0]), "Acme");
            let section_step = section_step.split(" @").next().unwrap().trim().to_owned();
            let run = apply(
                &mut s,
                Op::StartProcedure {
                    procedure: made.clone(),
                    inputs: [(p.inputs[0].clone(), "Acme".to_owned())].into(),
                    target: None,
                    title: None,
                },
            );
            assert!(run.task.is_some(), "{}", e.locale);
            let inbox = text(&s, "Inbox.md");
            assert!(inbox.contains("Onboarding: Acme"), "{}: {inbox}", e.locale);
            assert!(!inbox.contains("{{"), "{}: {inbox}", e.locale);
            assert!(inbox.contains("@due(2026-"), "{}: {inbox}", e.locale);
            assert!(!inbox.contains(&section_step), "{}: {inbox}", e.locale);
            let line = line_of(&s, "Inbox.md", &decision_title);
            apply(
                &mut s,
                Op::Complete {
                    task: at("Inbox.md", line),
                    outcome: None,
                    option: Some((option + 1).to_string()),
                },
            );
            let after = text(&s, "Inbox.md");
            assert_eq!(
                after.contains(&section_step),
                branch,
                "{} {branch}: {after}",
                e.locale
            );
        }
    }
}
