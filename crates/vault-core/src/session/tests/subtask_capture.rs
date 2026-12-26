// SPDX-License-Identifier: AGPL-3.0-or-later
//! "Add subtask" (R-3.6.158): a capture saved under a task, as its last subtask, with the capture's
//! dates, priority, recurrence and assignees read as always, and `>Name` and `#Name` kept as title
//! text, so nothing typed moves it elsewhere or makes a project.

use proptest::prelude::*;

use super::*;

const PLAN: &str =
    "# Plan\n- [ ] Launch @id(t-1aun)\n  - [ ] Book venue\n    venue notes\n- [ ] Tidy up\n";

fn under(
    s: &mut Session,
    text: &str,
    parent: TaskAddress,
    defaults: Option<TaskDefaults>,
) -> Result<CaptureResult, super::super::ApiError> {
    let request = CaptureRequest {
        parent: Some(parent),
        ..super::capture_request(text, defaults)
    };
    s.capture(&request, &APP)
}

fn text(s: &Session, path: &str) -> String {
    s.read_note(&vp(path)).unwrap().text
}

/// The lines of `after` that are not in `before`, when `after` is `before` with lines inserted
/// at one place; `None` when anything else changed.
fn inserted(before: &str, after: &str) -> Option<(usize, Vec<String>)> {
    let b: Vec<&str> = before.split_inclusive('\n').collect();
    let a: Vec<&str> = after.split_inclusive('\n').collect();
    let head = b.iter().zip(&a).take_while(|(x, y)| x == y).count();
    let tail = b[head..]
        .iter()
        .rev()
        .zip(a[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    (head + tail == b.len()).then(|| {
        (
            head,
            a[head..a.len() - tail]
                .iter()
                .map(|l| (*l).to_owned())
                .collect(),
        )
    })
}

#[test]
fn r_3_6_158_a_subtask_goes_last_under_its_parent_and_writes_only_its_line() {
    // R-3.6.158, R-3.1.43: the new line follows the parent's subtree, at its subtasks'
    // indentation; nothing else in the note changes (minimal writes).
    let (mut s, _) = session(&[("Plan.md", PLAN), ("projects/Web/index.md", WEB)]);
    let done = under(
        &mut s,
        "Write copy tomorrow p1 @sam",
        at("Plan.md", 2),
        None,
    )
    .unwrap();
    let after = text(&s, "Plan.md");
    let (line, new) = inserted(PLAN, &after).expect("only lines inserted");
    assert_eq!(
        line, 4,
        "after the parent's last subtask and its description"
    );
    assert_eq!(new.len(), 1, "{new:?}");
    assert!(new[0].starts_with("  - [ ] Write copy @"), "{new:?}");
    assert!(!done.inbox && done.created_project.is_none());
    let detail = s.get_task(&done.task).unwrap();
    assert_eq!(detail.task.priority, Some(Priority::High));
    assert_eq!(detail.task.assignees, ["sam"]);
    assert!(detail.task.due.is_some());
    assert_eq!(
        detail.task.parent.as_ref().map(|p| p.title.as_str()),
        Some("Launch")
    );
    // The next one goes after it: the last subtask again.
    under(&mut s, "Send invites", at("Plan.md", 2), None).unwrap();
    let again = text(&s, "Plan.md");
    let (line, new) = inserted(&after, &again).expect("only lines inserted");
    assert_eq!((line, new.len()), (5, 1));
    assert!(new[0].starts_with("  - [ ] Send invites @id("), "{new:?}");
    // A subtask of a subtask, one step further in.
    under(&mut s, "Ask about catering", at("Plan.md", 3), None).unwrap();
    assert!(text(&s, "Plan.md").contains("    venue notes\n    - [ ] Ask about catering @id("));
}

#[test]
fn r_3_6_158_target_and_project_words_stay_in_the_title() {
    // R-3.6.158: `>web` and `#Website` would put the task in a project, or make one: under a
    // parent they are title text, and no other note is written.
    let (mut s, fs) = session(&[("Plan.md", PLAN), ("projects/Web/index.md", WEB)]);
    let done = under(
        &mut s,
        "Brief agency >web #Website #Brand",
        at("Plan.md", 2),
        None,
    )
    .unwrap();
    assert_eq!(done.task.path, vp("Plan.md"));
    assert!(done.created_project.is_none());
    let detail = s.get_task(&done.task).unwrap();
    assert_eq!(detail.task.title, r"Brief agency >web \#Website \#Brand");
    assert_eq!(text(&s, "projects/Web/index.md"), WEB);
    assert!(fs.read(&vp("Brand/index.md")).unwrap().is_none());
    // The list's project is not used either; its other fields are.
    let done = under(
        &mut s,
        "Check proofs",
        at("Plan.md", 2),
        Some(TaskDefaults {
            project: Some("web".into()),
            priority: Some(Priority::Low),
            ..TaskDefaults::default()
        }),
    )
    .unwrap();
    assert_eq!(done.task.path, vp("Plan.md"));
    assert_eq!(
        s.get_task(&done.task).unwrap().task.priority,
        Some(Priority::Low)
    );
    assert_eq!(text(&s, "projects/Web/index.md"), WEB);
}

#[test]
fn r_3_6_158_the_capture_request_is_the_app_s_shape() {
    // R-3.6.12: the request the app sends (app/src/core/types.ts `CaptureRequest`) has every
    // field the core reads, `parent` (the app's `TaskRef`) among them.
    let request = CaptureRequest {
        vault: "v1".into(),
        text: "x".into(),
        ignored: vec![],
        locale: "en-GB".into(),
        date_order: None,
        defaults: None,
        project_folder: String::new(),
        parent: Some(at("Plan.md", 2)),
        description: Vec::new(),
        unknown_project: None,
        project_name: None,
    };
    assert_eq!(
        json_fields(&request),
        super::app_type_fields("CaptureRequest")
    );
    assert_eq!(
        json_fields(request.parent.as_ref().unwrap()),
        super::app_type_fields("TaskRef")
    );
}

#[test]
fn r_3_6_158_the_parent_is_found_by_its_id_and_a_missing_one_is_refused() {
    // R-3.6.158: the parent's `@id` wins over a stale line; an address that names no task, or
    // another vault, is `notFound` and writes nothing.
    let (mut s, _) = session(&[("Plan.md", PLAN)]);
    let stale = TaskAddress {
        line: 5,
        id: Some(crate::session::TaskId::parse("t-1aun").unwrap()),
        ..at("Plan.md", 5)
    };
    under(&mut s, "By id", stale, None).unwrap();
    assert!(text(&s, "Plan.md").contains("    venue notes\n  - [ ] By id @id("));
    let before = text(&s, "Plan.md");
    assert_eq!(
        under(&mut s, "x", at("Plan.md", 1), None).unwrap_err().code,
        "notFound"
    );
    assert_eq!(
        under(&mut s, "x", at("Gone.md", 2), None).unwrap_err().code,
        "notFound"
    );
    let other = TaskAddress {
        vault: "v2".into(),
        ..at("Plan.md", 2)
    };
    assert_eq!(
        under(&mut s, "x", other, None).unwrap_err().code,
        "notFound"
    );
    assert_eq!(text(&s, "Plan.md"), before);
}

fn words() -> impl Strategy<Value = String> {
    let word = prop::sample::select(vec![
        "Call",
        "Bob",
        "tomorrow",
        "p1",
        "p3",
        "every",
        "monday",
        "@sam",
        ">web",
        ">Plan",
        "#Website",
        "#\"New thing\"",
        "#Brand",
        "@due(2026-12-01)",
        "next",
        "week",
        "à",
        "`code`",
        "\\#x",
    ]);
    prop::collection::vec(word, 1..7).prop_map(|w| w.join(" "))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn r_3_6_158_whatever_is_typed_one_line_goes_under_the_parent(typed in words()) {
        // R-3.6.158, minimal writes: any capture under a parent inserts exactly one line, right
        // after the parent's subtree, in the parent's note; no other note changes.
        let (mut s, _) = session(&[("Plan.md", PLAN), ("projects/Web/index.md", WEB)]);
        let done = under(&mut s, &typed, at("Plan.md", 2), None).unwrap();
        prop_assert_eq!(&done.task.path, &vp("Plan.md"));
        prop_assert!(done.created_project.is_none());
        let after = text(&s, "Plan.md");
        let (line, new) = inserted(PLAN, &after).expect("only lines inserted");
        prop_assert_eq!((line, new.len()), (4, 1));
        prop_assert!(new[0].starts_with("  - [ ] "), "{:?}", new);
        prop_assert_eq!(text(&s, "projects/Web/index.md"), WEB);
        prop_assert_eq!(s.get_task(&done.task).unwrap().task.parent.map(|p| p.title), Some("Launch".to_owned()));
    }
}
