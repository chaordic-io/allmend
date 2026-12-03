// SPDX-License-Identifier: AGPL-3.0-or-later
//! Tests for the query language. Each test names the `docs/SPEC.md` rule it pins.

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests fail loudly by design

use jiff::civil::{Date, Weekday, date};
use proptest::prelude::*;

use super::*;
use crate::model::{Estimate, Priority};

// ---------------------------------------------------------------------------------------------
// A task for tests

#[derive(Debug, Clone)]
struct Task {
    status: TaskStatus,
    due: Option<Date>,
    start: Option<Date>,
    done: Option<Date>,
    priority: Option<Priority>,
    status_name: Option<String>,
    tags: Vec<String>,
    path: String,
    note_title: String,
    projects: Vec<(String, String)>,
    /// The keys of the projects in `projects` that are done or archived (R-3.1.67).
    closed: Vec<String>,
    links: Vec<String>,
    assignees: Vec<String>,
    /// Whether an open blocker blocks it (R-3.2.34), as the index works it out.
    blocked: bool,
    vault: String,
    fields: Vec<(String, String)>,
    title: String,
    description: String,
}

impl Default for Task {
    fn default() -> Self {
        Task {
            status: TaskStatus::Open,
            due: None,
            start: None,
            done: None,
            priority: None,
            status_name: None,
            tags: vec![],
            path: "Inbox.md".into(),
            note_title: "Inbox".into(),
            projects: vec![],
            closed: vec![],
            links: vec![],
            assignees: vec![],
            blocked: false,
            vault: "Personal".into(),
            fields: vec![],
            title: "Draft copy".into(),
            description: String::new(),
        }
    }
}

impl TaskView for Task {
    fn status(&self) -> TaskStatus {
        self.status
    }
    fn due(&self) -> Option<Date> {
        self.due
    }
    fn start(&self) -> Option<Date> {
        self.start
    }
    fn done(&self) -> Option<Date> {
        self.done
    }
    fn priority(&self) -> Option<Priority> {
        self.priority
    }
    fn status_name(&self) -> Option<&str> {
        self.status_name.as_deref()
    }
    fn tags(&self) -> impl Iterator<Item = &str> {
        self.tags.iter().map(String::as_str)
    }
    fn path(&self) -> &str {
        &self.path
    }
    fn note_title(&self) -> &str {
        &self.note_title
    }
    fn projects(&self) -> impl Iterator<Item = ProjectRef<'_>> {
        self.projects.iter().map(|(k, t)| ProjectRef {
            key: k,
            title: t,
            closed: self.closed.contains(k),
        })
    }
    fn links(&self) -> impl Iterator<Item = &str> {
        self.links.iter().map(String::as_str)
    }
    fn assignees(&self) -> impl Iterator<Item = &str> {
        self.assignees.iter().map(String::as_str)
    }
    fn blocked(&self) -> bool {
        self.blocked
    }
    fn vault(&self) -> &str {
        &self.vault
    }
    fn field_values(&self, name: &str) -> impl Iterator<Item = &str> {
        self.fields
            .iter()
            .filter(move |(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    fn title(&self) -> &str {
        &self.title
    }
    fn description(&self) -> &str {
        &self.description
    }
}

/// Wednesday.
const TODAY: Date = date(2026, 11, 25);
const ME: &str = "sam";

fn q(text: &str) -> Query {
    parse(text).unwrap_or_else(|e| panic!("{text:?} should parse: {e}"))
}

fn matches(text: &str, task: &Task) -> bool {
    q(text)
        .resolve_dates(TODAY, Weekday::Monday)
        .matches(task, ME)
}

fn err(text: &str) -> ParseError {
    parse(text).expect_err(text)
}

fn t(f: impl FnOnce(&mut Task)) -> Task {
    let mut task = Task::default();
    f(&mut task);
    task
}

fn term(text: &str) -> Term {
    match q(text).filter {
        Some(Expr::Term(t)) => t,
        other => panic!("{text:?} is not one term: {other:?}"),
    }
}

/// Asserts each (query, task, expected) row.
fn table(rows: &[(&str, &Task, bool)]) {
    for (query, task, expected) in rows {
        assert_eq!(matches(query, task), *expected, "{query:?} on {task:?}");
    }
}

// ---------------------------------------------------------------------------------------------
// R-3.2.1 syntax

#[test]
fn syntax_and_or_not_and_grouping() {
    // R-3.2.1
    let a = Expr::Term(Term::Text("a".into()));
    let b = Expr::Term(Term::Text("b".into()));
    let c = Expr::Term(Term::Text("c".into()));
    assert_eq!(q("a b").filter, Some(Expr::And(vec![a.clone(), b.clone()])));
    assert_eq!(
        q("a  \t b\n").filter,
        Some(Expr::And(vec![a.clone(), b.clone()]))
    );
    // AND binds tighter than or.
    assert_eq!(
        q("a b or c").filter,
        Some(Expr::Or(vec![
            Expr::And(vec![a.clone(), b.clone()]),
            c.clone()
        ]))
    );
    assert_eq!(
        q("a (b or c)").filter,
        Some(Expr::And(vec![
            a.clone(),
            Expr::Or(vec![b.clone(), c.clone()])
        ]))
    );
    assert_eq!(q("-a").filter, Some(Expr::Not(Box::new(a.clone()))));
    assert_eq!(
        q("-(a or b)").filter,
        Some(Expr::Not(Box::new(Expr::Or(vec![a.clone(), b.clone()]))))
    );
    assert_eq!(
        q("--a").filter,
        Some(Expr::Not(Box::new(Expr::Not(Box::new(a.clone())))))
    );
    assert_eq!(q("((a))").filter, Some(a.clone()));
    // A hyphen inside a word is part of the word.
    assert_eq!(term("e-mail"), Term::Text("e-mail".into()));
    // Newlines between filter lines are whitespace.
    assert_eq!(q("a\nb").filter, q("a b").filter);
    assert_eq!(q("(a\nor b)").filter, q("(a or b)").filter);
    // Only lower-case `or` is the operator.
    assert_eq!(
        q("a OR b").filter,
        Some(Expr::And(vec![
            a.clone(),
            Expr::Term(Term::Text("OR".into())),
            b.clone()
        ]))
    );
}

#[test]
fn syntax_empty_query_matches_every_open_task() {
    // R-3.2.1
    assert_eq!(
        q(""),
        Query {
            filter: None,
            sort: vec![],
            group: None
        }
    );
    assert_eq!(q("  \n \r\n").filter, None);
    assert!(matches("", &Task::default()));
    assert!(!matches("", &t(|t| t.status = TaskStatus::Done)));
}

#[test]
fn syntax_errors_carry_span_and_key() {
    // R-3.2.1, R-3.2.18
    let cases: &[(&str, ErrorKind, usize, usize)] = &[
        ("a or", ErrorKind::MissingOperand, 4, 4),
        ("or a", ErrorKind::MissingOperand, 0, 2),
        ("a or or b", ErrorKind::MissingOperand, 5, 7),
        ("a -", ErrorKind::MissingOperand, 2, 3),
        ("- a", ErrorKind::MissingOperand, 0, 1),
        ("-)", ErrorKind::MissingOperand, 0, 1),
        ("(a", ErrorKind::UnclosedParen, 0, 1),
        ("a)", ErrorKind::UnexpectedParen, 1, 2),
        (")", ErrorKind::UnexpectedParen, 0, 1),
        ("x ()", ErrorKind::EmptyGroup, 2, 4),
        ("\"abc", ErrorKind::UnterminatedQuote, 0, 4),
        ("\"abc\ndef\"", ErrorKind::UnterminatedQuote, 0, 4),
        ("links:[[abc", ErrorKind::UnterminatedLink, 6, 11),
        ("\"\"", ErrorKind::EmptyPhrase, 0, 2),
        ("ab\"cd\"", ErrorKind::MixedQuoting, 0, 6),
        ("bogus:1", ErrorKind::UnknownKey, 0, 5),
    ];
    for (text, kind, start, end) in cases {
        let e = err(text);
        assert_eq!((e.kind, e.start, e.end), (*kind, *start, *end), "{text:?}");
        assert!(e.key().starts_with("query."), "{text:?}");
    }
    assert_eq!(err("a or").key(), "query.missing_operand");
    assert_eq!(
        err("a or").to_string(),
        "a term is missing here at bytes 4..4"
    );
}

#[test]
fn syntax_nesting_is_bounded() {
    // R-3.2.1
    let ok = format!("{}a{}", "(".repeat(MAX_DEPTH), ")".repeat(MAX_DEPTH));
    assert!(parse(&ok).is_ok());
    let deep = format!(
        "{}a{}",
        "(".repeat(MAX_DEPTH + 1),
        ")".repeat(MAX_DEPTH + 1)
    );
    assert_eq!(err(&deep).kind, ErrorKind::TooDeep);
    assert_eq!(
        err(&format!("{}a", "-".repeat(MAX_DEPTH + 1))).kind,
        ErrorKind::TooDeep
    );
    // Very deep input fails cleanly instead of overflowing the stack.
    assert_eq!(err(&"(".repeat(100_000)).kind, ErrorKind::TooDeep);
}

// ---------------------------------------------------------------------------------------------
// R-3.2.2 text

#[test]
fn text_matches_title_or_description_case_insensitively() {
    // R-3.2.2
    let task = t(|t| {
        t.title = "Draft copy for [[Landing page]] #writing".into();
        t.description = "Budget is ~£2k, see Offsite.".into();
    });
    table(&[
        ("draft", &task, true),
        ("DRAFT", &task, true),
        ("raf", &task, true),
        ("\"copy for\"", &task, true),
        ("\"for copy\"", &task, false),
        ("budget", &task, true),
        ("£2k", &task, true),
        ("draft budget", &task, true),
        ("missing", &task, false),
        ("\"Landing page\"", &task, true),
        // A phrase does not span the title and the description.
        ("\"#writing Budget\"", &task, false),
    ]);
}

#[test]
fn text_quoting_and_escapes() {
    // R-3.2.2
    assert_eq!(term(r#""say \"hi\"""#), Term::Text("say \"hi\"".into()));
    assert_eq!(term(r#""a\\b""#), Term::Text("a\\b".into()));
    assert_eq!(term(r#""a\b""#), Term::Text("a\\b".into()));
    assert_eq!(term(r#""(or)""#), Term::Text("(or)".into()));
    assert_eq!(term("\"or\""), Term::Text("or".into()));
    assert_eq!(term("\"is:open\""), Term::Text("is:open".into()));
    assert_eq!(term("\"-x\""), Term::Text("-x".into()));
    assert_eq!(term("\"#x\""), Term::Text("#x".into()));
    // Words with a colon that is not after a key name are text.
    assert_eq!(term("10:30"), Term::Text("10:30".into()));
    assert_eq!(
        term("[[Landing page]]"),
        Term::Text("[[Landing page]]".into())
    );
}

#[test]
fn quoted_values_are_literal() {
    // R-3.2.2
    assert_eq!(term("project:none"), Term::Project(ProjectSpec::None));
    assert_eq!(
        term("project:\"none\""),
        Term::Project(ProjectSpec::Named("none".into()))
    );
    assert_eq!(term("assign:me"), Term::Assign(Assignee::Me));
    assert_eq!(
        term("assign:\"me\""),
        Term::Assign(Assignee::Handle("me".into()))
    );
    assert_eq!(
        term("assign:\"none\""),
        Term::Assign(Assignee::Handle("none".into()))
    );
    assert_eq!(
        term("field:est=\"1h\""),
        Term::Field {
            name: "est".into(),
            op: Comparison::Eq,
            value: FieldValue::Text("1h".into())
        }
    );
    assert_eq!(err("due:\"today\"").kind, ErrorKind::InvalidDate);
    assert_eq!(err("p:\"1\"").kind, ErrorKind::InvalidPriority);
}

// ---------------------------------------------------------------------------------------------
// R-3.2.3 keys

#[test]
fn keys_are_known_lowercase_names() {
    // R-3.2.3
    let e = err("a Is:open");
    assert_eq!((e.kind, e.start, e.end), (ErrorKind::UnknownKey, 2, 4));
    assert_eq!(err("http://example.com").kind, ErrorKind::UnknownKey);
    assert_eq!(
        term("\"http://example.com\""),
        Term::Text("http://example.com".into())
    );
    for key in [
        "is",
        "due",
        "start",
        "done",
        "p",
        "in",
        "note",
        "project",
        "links",
        "assign",
        "procedure",
    ] {
        assert_eq!(
            err(&format!("{key}:")).kind,
            ErrorKind::MissingValue,
            "{key}"
        );
    }
    for key in ["vault", "has", "field"] {
        assert!(parse(&format!("{key}:")).is_err(), "{key}");
    }
    assert_eq!(err("note:a\"b\"").kind, ErrorKind::MixedQuoting);
}

// ---------------------------------------------------------------------------------------------
// R-3.2.4 status

#[test]
fn status_terms_and_default_open() {
    // R-3.2.4
    let open = Task::default();
    let done = t(|t| t.status = TaskStatus::Done);
    let cancelled = t(|t| t.status = TaskStatus::Cancelled);
    table(&[
        ("draft", &open, true),
        ("draft", &done, false),
        ("draft", &cancelled, false),
        ("is:open", &open, true),
        ("is:done", &done, true),
        ("is:done", &open, false),
        ("is:cancelled", &cancelled, true),
        // Any is: term anywhere switches the default off.
        ("is:done or draft", &open, true),
        ("is:done or draft", &cancelled, true),
        ("-is:done", &cancelled, true),
        ("-is:done", &open, true),
        ("(draft (is:open or is:done))", &done, true),
    ]);
    assert!(q("a (b or -is:done)").mentions_status());
    assert!(!q("a (b or -c)").mentions_status());
    assert_eq!(err("is:closed").kind, ErrorKind::InvalidStatus);
}

// ---------------------------------------------------------------------------------------------
// R-3.2.5, R-3.2.6 dates

fn due(d: Date) -> Task {
    t(|t| t.due = Some(d))
}

#[test]
fn date_terms_parse() {
    // R-3.2.6
    let cmp = |op, anchor| DateSpec::Compare { op, anchor };
    let cases = [
        (
            "due:today",
            DateField::Due,
            cmp(Comparison::Eq, DateAnchor::Today),
        ),
        (
            "due:=today",
            DateField::Due,
            cmp(Comparison::Eq, DateAnchor::Today),
        ),
        (
            "due:tomorrow",
            DateField::Due,
            cmp(Comparison::Eq, DateAnchor::Tomorrow),
        ),
        (
            "done:yesterday",
            DateField::Done,
            cmp(Comparison::Eq, DateAnchor::Yesterday),
        ),
        ("due:overdue", DateField::Due, DateSpec::Overdue),
        ("due:none", DateField::Due, DateSpec::None),
        ("due:next7d", DateField::Due, DateSpec::Next(7)),
        ("done:last7d", DateField::Done, DateSpec::Last(7)),
        ("due:this-week", DateField::Due, DateSpec::ThisWeek),
        (
            "start:<=today",
            DateField::Start,
            cmp(Comparison::Le, DateAnchor::Today),
        ),
        (
            "due:>=today",
            DateField::Due,
            cmp(Comparison::Ge, DateAnchor::Today),
        ),
        (
            "due:<=2026-12-01",
            DateField::Due,
            cmp(Comparison::Le, DateAnchor::Date(date(2026, 12, 1))),
        ),
        (
            "due:<2026-12-01",
            DateField::Due,
            cmp(Comparison::Lt, DateAnchor::Date(date(2026, 12, 1))),
        ),
        (
            "due:>tomorrow",
            DateField::Due,
            cmp(Comparison::Gt, DateAnchor::Tomorrow),
        ),
        (
            "due:2026-12-01",
            DateField::Due,
            cmp(Comparison::Eq, DateAnchor::Date(date(2026, 12, 1))),
        ),
    ];
    for (text, field, spec) in cases {
        assert_eq!(term(text), Term::Date { field, spec }, "{text}");
    }
    for bad in [
        "due:someday",
        "due:2026-02-30",
        "due:2026-1-5",
        "due:26-01-05",
        "due:2026-12-01T10:00",
        "due:next0d",
        "due:nextd",
        "due:next7w",
        "due:next99999999999d",
        "due:<=",
        "due:<<today",
    ] {
        assert_eq!(err(bad).kind, ErrorKind::InvalidDate, "{bad}");
    }
    assert_eq!(err("start:overdue").kind, ErrorKind::OverdueNotDue);
    assert_eq!(err("done:overdue").kind, ErrorKind::OverdueNotDue);
}

#[test]
fn date_buckets_and_boundaries() {
    // R-3.2.5, R-3.2.6 (today is Wednesday 2026-11-25, weeks start on Monday)
    let none = Task::default();
    let yesterday = due(date(2026, 11, 24));
    let today = due(TODAY);
    let tomorrow = due(date(2026, 11, 26));
    let day7 = due(date(2026, 12, 1));
    let day8 = due(date(2026, 12, 2));
    let monday = due(date(2026, 11, 23));
    let sunday = due(date(2026, 11, 29));
    let prev_sunday = due(date(2026, 11, 22));
    let next_monday = due(date(2026, 11, 30));
    table(&[
        ("due:today", &today, true),
        ("due:today", &tomorrow, false),
        ("due:today", &none, false),
        ("due:tomorrow", &tomorrow, true),
        ("due:overdue", &yesterday, true),
        ("due:overdue", &today, false),
        ("due:overdue", &none, false),
        ("due:none", &none, true),
        ("due:none", &today, false),
        ("-due:today", &none, true),
        ("due:<=today", &today, true),
        ("due:<=today", &yesterday, true),
        ("due:<=today", &tomorrow, false),
        ("due:<today", &today, false),
        ("due:>today", &tomorrow, true),
        ("due:>today", &today, false),
        ("due:>=today", &today, true),
        ("due:>=today", &none, false),
        ("due:<=2026-12-01", &day7, true),
        ("due:<=2026-12-01", &day8, false),
        // next7d: today and the six days after it.
        ("due:next7d", &yesterday, false),
        ("due:next7d", &today, true),
        ("due:next7d", &day7, true),
        ("due:next7d", &day8, false),
        ("due:next1d", &today, true),
        ("due:next1d", &tomorrow, false),
        // this-week: Monday 23 to Sunday 29.
        ("due:this-week", &prev_sunday, false),
        ("due:this-week", &monday, true),
        ("due:this-week", &sunday, true),
        ("due:this-week", &next_monday, false),
    ]);
    let done_on = |d| t(|t| t.done = Some(d));
    table(&[
        (
            "is:done done:last7d",
            &t(|t| {
                t.status = TaskStatus::Done;
                t.done = Some(date(2026, 11, 19));
            }),
            true,
        ),
        ("done:last7d", &done_on(date(2026, 11, 19)), true),
        ("done:last7d", &done_on(date(2026, 11, 18)), false),
        ("done:last7d", &done_on(TODAY), true),
        ("done:last7d", &done_on(date(2026, 11, 26)), false),
        ("start:<=today", &t(|t| t.start = Some(TODAY)), true),
        (
            "start:<=today",
            &t(|t| t.start = Some(date(2026, 11, 26))),
            false,
        ),
        ("start:<=today", &Task::default(), false),
        ("-start:>today", &Task::default(), true),
    ]);
}

#[test]
fn this_week_follows_week_start() {
    // R-3.2.6
    let week = |ws| DateSpec::ThisWeek.resolve(TODAY, ws);
    let range = |a, b| ResolvedDate::Range {
        from: Some(a),
        to: Some(b),
    };
    assert_eq!(
        week(Weekday::Monday),
        range(date(2026, 11, 23), date(2026, 11, 29))
    );
    assert_eq!(
        week(Weekday::Sunday),
        range(date(2026, 11, 22), date(2026, 11, 28))
    );
    assert_eq!(
        week(Weekday::Saturday),
        range(date(2026, 11, 21), date(2026, 11, 27))
    );
    // Today is the week's first day.
    assert_eq!(week(Weekday::Wednesday), range(TODAY, date(2026, 12, 1)));
    // Today is the week's last day.
    assert_eq!(week(Weekday::Thursday), range(date(2026, 11, 19), TODAY));
}

#[test]
fn date_resolution_at_the_calendar_ends() {
    // R-3.2.6
    let at = |spec: DateSpec, today| spec.resolve(today, Weekday::Monday);
    let cmp = |op, d| DateSpec::Compare {
        op,
        anchor: DateAnchor::Date(d),
    };
    assert_eq!(
        at(cmp(Comparison::Lt, Date::MIN), TODAY),
        ResolvedDate::Empty
    );
    assert_eq!(
        at(cmp(Comparison::Gt, Date::MAX), TODAY),
        ResolvedDate::Empty
    );
    assert_eq!(at(DateSpec::Overdue, Date::MIN), ResolvedDate::Empty);
    let tomorrow = DateSpec::Compare {
        op: Comparison::Eq,
        anchor: DateAnchor::Tomorrow,
    };
    assert_eq!(at(tomorrow, Date::MAX), ResolvedDate::Empty);
    assert_eq!(
        at(DateSpec::Next(u32::MAX), TODAY),
        ResolvedDate::Range {
            from: Some(TODAY),
            to: None
        }
    );
    assert_eq!(
        at(DateSpec::Last(u32::MAX), TODAY),
        ResolvedDate::Range {
            from: None,
            to: Some(TODAY)
        }
    );
    let end_week = at(DateSpec::ThisWeek, Date::MAX);
    assert!(end_week.contains(Some(Date::MAX)));
    assert!(at(DateSpec::ThisWeek, Date::MIN).contains(Some(Date::MIN)));
    assert!(!ResolvedDate::Empty.contains(Some(TODAY)));
    assert!(!ResolvedDate::Empty.contains(None));
}

// ---------------------------------------------------------------------------------------------
// R-3.2.7 priority

#[test]
fn priority_terms() {
    // R-3.2.7: three named levels compared by importance
    // (docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md;
    // this table read the numbers 1 to 4, and `p:high` was an error, before it).
    let p = |n| t(|t| t.priority = Some(n));
    let (high, medium, low) = (p(Priority::High), p(Priority::Medium), p(Priority::Low));
    let none = Task::default();
    table(&[
        ("p:high", &high, true),
        ("p:high", &medium, false),
        ("p:=medium", &medium, true),
        ("p:>=medium", &high, true),
        ("p:>=medium", &medium, true),
        ("p:>=medium", &low, false),
        ("p:>medium", &medium, false),
        ("p:<medium", &low, true),
        ("p:<medium", &high, false),
        ("p:<=low", &low, true),
        ("p:>=low", &none, false),
        ("p:<=high", &none, false),
        ("-has:p", &none, true),
    ]);
    for bad in [
        "p:0",
        "p:1",
        "p:4",
        "p:5",
        "p:High",
        "p:<=",
        "p:1.0",
        "p:urgent",
        "p:\"high\"",
    ] {
        assert_eq!(err(bad).kind, ErrorKind::InvalidPriority, "{bad}");
    }
}

// ---------------------------------------------------------------------------------------------
// R-3.2.30 statuses

#[test]
fn r_3_2_30_status_terms() {
    // R-3.2.30: an open task's in-between status, ignoring case; `status:none` is none.
    let s = |n: &str| t(|t| t.status_name = Some(n.to_owned()));
    let blocked = s("Blocked");
    let doing = s("In progress");
    let none = Task::default();
    let done = t(|t| t.status = TaskStatus::Done);
    table(&[
        ("status:Blocked", &blocked, true),
        ("status:blocked", &blocked, true),
        ("status:Blocked", &doing, false),
        ("status:\"in progress\"", &doing, true),
        ("status:none", &none, true),
        ("status:none", &blocked, false),
        ("status:\"none\"", &none, false),
        ("status:none is:done", &done, true),
        ("-status:none", &doing, true),
    ]);
    assert_eq!(err("status:\"\"").kind, ErrorKind::MissingValue);
    // `status:` is no `is:` term: the default `is:open` still applies (R-3.2.4).
    assert!(!q("status:none").mentions_status());
}

#[test]
fn r_3_2_34_is_blocked_is_its_own_state_not_a_status() {
    // R-3.2.34: `is:blocked` is an open task with an open blocker, whatever its `@status`;
    // `status:` terms go by `@status` alone; R-3.2.4: `is:blocked` is no `is:` term, so
    // `-is:blocked` still lists only open tasks.
    let blocked = t(|t| t.blocked = true);
    let free = Task::default();
    let named = t(|t| t.status_name = Some("Blocked".into()));
    let done_blocked = t(|t| {
        t.status = TaskStatus::Done;
        t.blocked = true;
    });
    table(&[
        ("is:blocked", &blocked, true),
        ("is:\"blocked\"", &blocked, true),
        ("is:blocked", &free, false),
        ("is:blocked", &named, false),
        ("status:blocked", &blocked, false),
        ("status:blocked", &named, true),
        ("-is:blocked", &free, true),
        ("-is:blocked", &blocked, false),
        ("-is:blocked", &done_blocked, false),
        ("is:blocked is:done", &done_blocked, false),
        ("is:blocked or status:Blocked", &named, true),
    ]);
    assert!(!q("is:blocked").mentions_status());
    assert!(!q("-is:blocked").mentions_status());
    assert_eq!(q("is:blocked").to_string(), "is:blocked");
    assert_eq!(q("is:\"blocked\"").to_string(), "is:blocked");
    assert_eq!(err("is:blockd").kind, ErrorKind::InvalidStatus);
    // The CLI's and MCP's text names every value `is:` takes, as the app's does.
    assert!(
        err("is:blockd").kind.english().contains("blocked"),
        "{}",
        err("is:blockd").kind.english()
    );
}

#[test]
fn r_3_2_31_open_tasks_of_closed_projects_are_listed_only_when_named() {
    // R-3.2.31: a list leaves out the open tasks of a done or archived project (any of its
    // chain), unless the filter names a project of that chain; matching itself is unchanged.
    let in_closed = t(|t| {
        t.projects = vec![
            ("trip".into(), "Plan a trip".into()),
            ("life".into(), "Life".into()),
        ];
        t.closed = vec!["life".into()];
    });
    let done_in_closed = Task {
        status: TaskStatus::Done,
        ..in_closed.clone()
    };
    let lists = |text: &str, task: &Task| {
        q(text)
            .resolve_dates(TODAY, Weekday::Monday)
            .lists(task, ME)
    };
    assert!(!lists("", &in_closed));
    assert!(!lists("due:none", &in_closed));
    assert!(lists("project:trip", &in_closed));
    assert!(lists("project:\"Life\"", &in_closed));
    assert!(!lists("project:other or due:none", &in_closed));
    assert!(lists("project:trip or due:today", &in_closed));
    assert!(lists("is:done", &done_in_closed));
    assert!(lists("", &Task::default()));
    assert!(matches("", &in_closed));
}

// ---------------------------------------------------------------------------------------------
// R-3.2.8 tags

#[test]
fn tags_match_nested_tags_case_insensitively() {
    // R-3.2.8
    let tagged = |tags: &[&str]| t(|t| t.tags = tags.iter().map(|s| (*s).to_owned()).collect());
    table(&[
        ("#work", &tagged(&["work"]), true),
        ("#work", &tagged(&["work/client"]), true),
        ("#work", &tagged(&["work/client/acme"]), true),
        ("#work", &tagged(&["workshop"]), false),
        ("#work/client", &tagged(&["work"]), false),
        ("#work/client", &tagged(&["work/client"]), true),
        ("#Work", &tagged(&["work"]), true),
        ("#work", &tagged(&["WORK/x"]), true),
        ("#work", &tagged(&[]), false),
        ("-#work", &tagged(&["home"]), true),
    ]);
    assert_eq!(term("#work/client"), Term::Tag("work/client".into()));
    for bad in [
        "#", "#a//b", "#/a", "#a/", "#a\"b\"", "#a#b", "#a[b", "##a", "#2026", "#a.b",
    ] {
        assert_eq!(err(bad).kind, ErrorKind::InvalidTag, "{bad}");
    }
}

// ---------------------------------------------------------------------------------------------
// R-3.2.9 .. R-3.2.15

#[test]
fn in_matches_a_path_prefix_by_whole_segments() {
    // R-3.2.9
    let at = |p: &str| t(|t| t.path = p.into());
    table(&[
        ("in:projects/", &at("projects/Website relaunch.md"), true),
        ("in:projects", &at("projects/Website relaunch.md"), true),
        ("in:projects", &at("projects-old/a.md"), false),
        ("in:proj", &at("projects/a.md"), false),
        ("in:daily/2026-11-25.md", &at("daily/2026-11-25.md"), true),
        ("in:Projects", &at("projects/a.md"), false),
        (
            "in:\"projects/Website relaunch.md\"",
            &at("projects/Website relaunch.md"),
            true,
        ),
    ]);
}

#[test]
fn note_matches_the_containing_note_title() {
    // R-3.2.10
    let task = t(|t| t.note_title = "Website relaunch".into());
    table(&[
        ("note:\"Website relaunch\"", &task, true),
        ("note:\"website RELAUNCH\"", &task, true),
        ("note:Website", &task, false),
        ("note:[[Website relaunch]]", &task, true),
    ]);
}

#[test]
fn project_matches_key_or_title_including_ancestors() {
    // R-3.2.11
    let sub = t(|t| {
        t.projects = vec![
            ("landing".into(), "Landing page".into()),
            ("website".into(), "Website relaunch".into()),
        ];
    });
    let inbox = Task::default();
    let named_none = t(|t| t.projects = vec![("none".into(), "Nothing".into())]);
    table(&[
        ("project:landing", &sub, true),
        ("project:website", &sub, true),
        ("project:\"Website relaunch\"", &sub, true),
        ("project:WEBSITE", &sub, true),
        ("project:web", &sub, false),
        ("project:website", &inbox, false),
        ("project:none", &inbox, true),
        ("project:none", &sub, false),
        ("project:none", &named_none, false),
        ("project:\"none\"", &named_none, true),
    ]);
}

#[test]
fn links_assign_vault_has() {
    // R-3.2.12, R-3.2.13, R-3.2.14, R-3.2.15
    let task = t(|t| {
        t.links = vec!["Landing page".into()];
        t.assignees = vec!["Sam".into(), "alex".into()];
        t.vault = "Acme client".into();
        t.fields = vec![
            ("due".into(), "2026-11-28".into()),
            ("urgent".into(), String::new()),
        ];
    });
    let plain = Task::default();
    table(&[
        // R-3.2.12
        ("links:[[Landing page]]", &task, true),
        ("links:[[landing PAGE]]", &task, true),
        ("links:\"Landing page\"", &task, true),
        ("links:[[Landing]]", &task, false),
        ("links:[[Landing page]]", &plain, false),
        // R-3.2.13
        ("assign:me", &task, true),
        ("assign:alex", &task, true),
        ("assign:ALEX", &task, true),
        ("assign:kim", &task, false),
        ("assign:none", &task, false),
        ("assign:none", &plain, true),
        ("assign:me", &plain, false),
        // R-3.2.14
        ("vault:\"acme client\"", &task, true),
        ("vault:Personal", &task, false),
        ("vault:Personal", &plain, true),
        // R-3.2.15
        ("has:due", &task, true),
        ("has:urgent", &task, true),
        ("has:URGENT", &task, true),
        ("has:remind", &task, false),
        ("has:due", &plain, false),
    ]);
    assert_eq!(
        term("links:[[Landing page]]"),
        Term::Links("Landing page".into())
    );
    assert_eq!(term("links:[[@t-8f2k]]"), Term::Links("@t-8f2k".into()));
    assert_eq!(err("has:a.b").kind, ErrorKind::InvalidFieldName);
    assert_eq!(err("has:\"a b\"").kind, ErrorKind::InvalidFieldName);
}

// ---------------------------------------------------------------------------------------------
// R-3.2.16 fields

#[test]
fn field_values_are_typed_by_syntax() {
    // R-3.2.16
    let f = |text| match term(text) {
        Term::Field { name, op, value } => (name, op, value),
        other => panic!("{other:?}"),
    };
    assert_eq!(
        f("field:est>1h"),
        (
            "est".into(),
            Comparison::Gt,
            FieldValue::Duration(Estimate { minutes: 60 })
        )
    );
    assert_eq!(
        f("field:est<=1h30m"),
        (
            "est".into(),
            Comparison::Le,
            FieldValue::Duration(Estimate { minutes: 90 })
        )
    );
    assert_eq!(
        f("field:est=45m"),
        (
            "est".into(),
            Comparison::Eq,
            FieldValue::Duration(Estimate { minutes: 45 })
        )
    );
    assert_eq!(
        f("field:n>=-3"),
        ("n".into(), Comparison::Ge, FieldValue::Number(-3))
    );
    assert_eq!(
        f("field:remind<2026-12-01"),
        (
            "remind".into(),
            Comparison::Lt,
            FieldValue::Date(date(2026, 12, 1))
        )
    );
    assert_eq!(
        f("field:client=Acme"),
        (
            "client".into(),
            Comparison::Eq,
            FieldValue::Text("Acme".into())
        )
    );
    assert_eq!(
        f("field:client=\"Acme Corp\""),
        (
            "client".into(),
            Comparison::Eq,
            FieldValue::Text("Acme Corp".into())
        )
    );
    assert_eq!(
        f("field:x==a"),
        ("x".into(), Comparison::Eq, FieldValue::Text("=a".into()))
    );
    assert_eq!(err("field:est").kind, ErrorKind::MissingOperator);
    assert_eq!(err("field:=3").kind, ErrorKind::InvalidFieldName);
    assert_eq!(err("field:a.b=3").kind, ErrorKind::InvalidFieldName);
    assert_eq!(err("field:client>Acme").kind, ErrorKind::OrderingOnText);
    assert_eq!(err("field:est>\"1h\"").kind, ErrorKind::OrderingOnText);
    assert_eq!(err("field:est>").kind, ErrorKind::MissingValue);
    assert_eq!(err("field:est>1h30").kind, ErrorKind::OrderingOnText);
}

#[test]
fn field_comparisons() {
    // R-3.2.16
    let with = |pairs: &[(&str, &str)]| {
        t(|t| {
            t.fields = pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect();
        })
    };
    let est2h = with(&[("est", "2h")]);
    table(&[
        ("field:est>1h", &est2h, true),
        ("field:est>=120m", &est2h, true),
        ("field:est>2h", &est2h, false),
        ("field:est=2h", &est2h, true),
        ("field:est<1h", &with(&[("est", "30m")]), true),
        ("field:est>1h", &with(&[("est", "lots")]), false),
        ("field:est>1h", &Task::default(), false),
        (
            "field:est>1h",
            &with(&[("est", "30m"), ("est", "3h")]),
            true,
        ),
        ("field:EST>1h", &est2h, true),
        ("field:n>2", &with(&[("n", "10")]), true),
        ("field:n>2", &with(&[("n", "1")]), false),
        ("field:n>2", &with(&[("n", "1h")]), false),
        (
            "field:due<=2026-11-28",
            &with(&[("due", "2026-11-28T15:00")]),
            true,
        ),
        (
            "field:due<2026-11-28",
            &with(&[("due", "2026-11-28T15:00")]),
            false,
        ),
        (
            "field:due<2026-11-28",
            &with(&[("due", "2026-11-2")]),
            false,
        ),
        ("field:client=acme", &with(&[("client", "Acme")]), true),
        (
            "field:client=acme",
            &with(&[("client", "Acme Corp")]),
            false,
        ),
        (
            "field:client=\"acme corp\"",
            &with(&[("client", "Acme Corp")]),
            true,
        ),
        ("-field:client=acme", &Task::default(), true),
    ]);
}

// ---------------------------------------------------------------------------------------------
// R-3.2.17 view parameters

#[test]
fn sort_and_group_lines() {
    // R-3.2.17
    let view = q("(due:<=today or start:today) is:open\nsort: p, due\ngroup: project\n");
    assert_eq!(view.sort, vec![SortKey::Priority, SortKey::Due]);
    assert_eq!(view.group, Some(Group::Project));
    assert!(view.filter.is_some());
    let only = q("  sort:due,title,path\r\n group: none");
    assert_eq!(only.filter, None);
    assert_eq!(only.sort, vec![SortKey::Due, SortKey::Title, SortKey::Path]);
    assert_eq!(only.group, Some(Group::None));
    let e = err("a\nsort: due, colour");
    assert_eq!((e.kind, e.start, e.end), (ErrorKind::InvalidSort, 13, 19));
    assert_eq!(err("sort:").kind, ErrorKind::InvalidSort);
    assert_eq!(err("sort: due,").kind, ErrorKind::InvalidSort);
    assert_eq!(err("sort: due, due").kind, ErrorKind::InvalidSort);
    assert_eq!(err("group: tag").kind, ErrorKind::InvalidGroup);
    assert_eq!(err("group: project due").kind, ErrorKind::InvalidGroup);
    assert_eq!(
        err("sort: due\nsort: p").kind,
        ErrorKind::DuplicateParameter
    );
    assert_eq!(
        err("group: due\ngroup: due").kind,
        ErrorKind::DuplicateParameter
    );
    let e = err("is:open sort:due");
    assert_eq!(
        (e.kind, e.start, e.end),
        (ErrorKind::ParameterNotOnOwnLine, 8, 16)
    );
    assert_eq!(err("a group:due").kind, ErrorKind::ParameterNotOnOwnLine);
}

// ---------------------------------------------------------------------------------------------
// R-3.2.18 canonical printing

#[test]
fn canonical_printing() {
    // R-3.2.18
    let cases = [
        ("a  b", "a b"),
        ("(a b) or c", "a b or c"),
        ("a (b or c)", "a (b or c)"),
        ("a (b c)", "a (b c)"),
        ("(a or b) or c", "(a or b) or c"),
        ("-(a b)", "-(a b)"),
        ("- -a", ""),
        ("\"plain\"", "plain"),
        ("\"two words\"", "\"two words\""),
        ("\"or\"", "\"or\""),
        ("\"is:open\"", "\"is:open\""),
        ("due:=today", "due:today"),
        ("p:=high", "p:high"),
        ("p:>=medium", "p:>=medium"),
        ("status:\"In progress\"", "status:\"In progress\""),
        ("status:Blocked", "status:Blocked"),
        ("status:\"none\"", "status:\"none\""),
        ("status:none", "status:none"),
        ("field:est>90m", "field:est>1h30m"),
        ("field:est=0h", "field:est=0m"),
        ("field:client=\"Acme\"", "field:client=Acme"),
        ("field:client=\"12\"", "field:client=\"12\""),
        ("note:[[Website relaunch]]", "note:\"Website relaunch\""),
        ("links:\"Landing page\"", "links:[[Landing page]]"),
        ("project:\"none\"", "project:\"none\""),
        ("assign:\"me\"", "assign:\"me\""),
        (
            "\n\nsort:p,due\n  group:project\nis:open",
            "is:open\nsort: p, due\ngroup: project",
        ),
        ("", ""),
    ];
    for (input, expected) in cases {
        if expected.is_empty() && !input.is_empty() {
            assert!(parse(input).is_err(), "{input:?}");
            continue;
        }
        assert_eq!(q(input).to_string(), expected, "{input:?}");
    }
}

#[test]
fn serde_round_trip() {
    // R-3.2.18
    let query =
        q("due:<=2026-12-01 (p:high or #work) -field:remind<2026-11-01\nsort: due\ngroup: due");
    let json = serde_json::to_string(&query).unwrap();
    assert_eq!(serde_json::from_str::<Query>(&json).unwrap(), query);
    assert!(json.contains("\"2026-12-01\""), "{json}");
    let resolved = query.resolve_dates(TODAY, Weekday::Monday);
    let json = serde_json::to_string(&resolved).unwrap();
    assert_eq!(
        serde_json::from_str::<ResolvedQuery>(&json).unwrap(),
        resolved
    );
    let e = err("bogus:1");
    let json = serde_json::to_string(&e).unwrap();
    assert_eq!(json, r#"{"kind":"unknown_key","start":0,"end":5}"#);
}

// ---------------------------------------------------------------------------------------------
// Property tests

pub(crate) fn arb_date() -> impl Strategy<Value = Date> {
    (1i16..=9998, 1i8..=12, 1i8..=28).prop_map(|(y, m, d)| date(y, m, d))
}

pub(crate) fn arb_weekday() -> impl Strategy<Value = Weekday> {
    (0i8..7).prop_map(|n| Weekday::from_monday_zero_offset(n).unwrap())
}

/// Text with every character the lexer treats specially, plus the words with a meaning.
pub(crate) fn arb_text() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-zA-Z0-9 _:#()\"\\\\\\-\\[\\]<>=/é]{1,10}",
        prop::sample::select(vec![
            "or",
            "OR",
            "none",
            "me",
            "-x",
            "#t",
            "is:open",
            "sort:p",
            "a b",
            "[[x]]",
            "x]",
            "]]",
            "12",
            "-3",
            "1h",
            "30m",
            "2026-12-01",
            "=a",
            "<a",
            "\\",
            "\"",
            "today",
            "\t",
        ])
        .prop_map(str::to_owned),
    ]
}

pub(crate) fn arb_op() -> impl Strategy<Value = Comparison> {
    prop_oneof![
        Just(Comparison::Eq),
        Just(Comparison::Lt),
        Just(Comparison::Le),
        Just(Comparison::Gt),
        Just(Comparison::Ge),
    ]
}

pub(crate) fn arb_date_spec() -> impl Strategy<Value = (DateField, DateSpec)> {
    let field = prop_oneof![
        Just(DateField::Due),
        Just(DateField::Start),
        Just(DateField::Done)
    ];
    let anchor = prop_oneof![
        Just(DateAnchor::Today),
        Just(DateAnchor::Tomorrow),
        Just(DateAnchor::Yesterday),
        arb_date().prop_map(DateAnchor::Date),
    ];
    let spec = prop_oneof![
        Just(DateSpec::None),
        Just(DateSpec::ThisWeek),
        (1u32..).prop_map(DateSpec::Next),
        (1u32..).prop_map(DateSpec::Last),
        (arb_op(), anchor).prop_map(|(op, anchor)| DateSpec::Compare { op, anchor }),
    ];
    prop_oneof![
        (field, spec).prop_map(|(f, s)| (f, s)),
        Just((DateField::Due, DateSpec::Overdue)),
    ]
}

pub(crate) fn arb_field_value() -> impl Strategy<Value = (Comparison, FieldValue)> {
    prop_oneof![
        (arb_op(), any::<i64>()).prop_map(|(o, n)| (o, FieldValue::Number(n))),
        (arb_op(), any::<u32>())
            .prop_map(|(o, minutes)| (o, FieldValue::Duration(Estimate { minutes }))),
        (arb_op(), arb_date()).prop_map(|(o, d)| (o, FieldValue::Date(d))),
        arb_text().prop_map(|s| (Comparison::Eq, FieldValue::Text(s))),
    ]
}

pub(crate) fn arb_term() -> impl Strategy<Value = Term> {
    let name = "[a-zA-Z0-9_-]{1,6}";
    prop_oneof![
        arb_text().prop_map(Term::Text),
        prop_oneof![
            Just(TaskStatus::Open),
            Just(TaskStatus::Done),
            Just(TaskStatus::Cancelled)
        ]
        .prop_map(Term::Status),
        Just(Term::Blocked),
        arb_date_spec().prop_map(|(field, spec)| Term::Date { field, spec }),
        (arb_op(), prop::sample::select(Priority::ALL.to_vec()))
            .prop_map(|(op, value)| Term::Priority { op, value }),
        Just(Term::StatusName(StatusSpec::None)),
        "[A-Za-zé]([A-Za-zé0-9 ()-]{0,8}[A-Za-z])?"
            .prop_map(|s| Term::StatusName(StatusSpec::Named(s))),
        "[a-zé][a-zé0-9_-]{0,4}(/[a-z0-9]{0,3}[a-z]){0,2}".prop_map(Term::Tag),
        arb_text().prop_map(Term::In),
        arb_text().prop_map(Term::Note),
        Just(Term::Project(ProjectSpec::None)),
        arb_text().prop_map(|s| Term::Project(ProjectSpec::Named(s))),
        arb_text().prop_map(Term::Links),
        arb_text().prop_map(Term::Procedure),
        Just(Term::Assign(Assignee::Me)),
        Just(Term::Assign(Assignee::None)),
        arb_text().prop_map(|s| Term::Assign(Assignee::Handle(s))),
        arb_text().prop_map(Term::Vault),
        name.prop_map(Term::Has),
        (name, arb_field_value()).prop_map(|(name, (op, value))| Term::Field { name, op, value }),
    ]
}

pub(crate) fn arb_expr() -> impl Strategy<Value = Expr> {
    arb_term()
        .prop_map(Expr::Term)
        .prop_recursive(4, 24, 4, |inner| {
            prop_oneof![
                inner.clone().prop_map(|e| Expr::Not(Box::new(e))),
                prop::collection::vec(inner.clone(), 2..4).prop_map(Expr::And),
                prop::collection::vec(inner, 2..4).prop_map(Expr::Or),
            ]
        })
}

pub(crate) fn arb_query() -> impl Strategy<Value = Query> {
    let sort =
        prop::sample::subsequence(SortKey::ALL.map(|(k, _)| k).to_vec(), 0..=3).prop_shuffle();
    let group = prop::option::of(prop::sample::select(Group::ALL.map(|(g, _)| g).to_vec()));
    (prop::option::of(arb_expr()), sort, group).prop_map(|(filter, sort, group)| Query {
        filter,
        sort,
        group,
    })
}

/// Fragments that make up plausible (and implausible) queries.
fn arb_query_text() -> impl Strategy<Value = String> {
    let fragment = prop::sample::select(vec![
        "a",
        "Draft",
        "or",
        "OR",
        "-",
        "(",
        ")",
        "\"",
        "\"x y\"",
        "#work",
        "#",
        "is:open",
        "is:done",
        "due:today",
        "due:<=today",
        "due:next7d",
        "due:this-week",
        "due:2026-12-01",
        "done:last7d",
        "start:<=today",
        "p:high",
        "p:>=medium",
        "p:1",
        "status:Blocked",
        "status:\"In progress\"",
        "status:none",
        "group: status",
        "in:projects/",
        "note:\"N\"",
        "project:none",
        "project:web",
        "links:[[L p]]",
        "[[",
        "]]",
        "assign:me",
        "vault:V",
        "has:due",
        "field:est>1h",
        "field:c=\"a b\"",
        "field:",
        "sort: p, due",
        "group: due",
        "\n",
        "\r\n",
        " ",
        ":",
        "\\",
        "é",
        "x:y",
        "10:30",
    ]);
    prop::collection::vec(fragment, 0..12).prop_map(|parts| parts.concat())
}

fn arb_task() -> impl Strategy<Value = Task> {
    let maybe_date = || prop::option::of(arb_date());
    let pick = |items: &'static [&'static str]| {
        prop::sample::subsequence(items.to_vec(), 0..=items.len())
            .prop_map(|v| v.into_iter().map(str::to_owned).collect::<Vec<_>>())
    };
    (
        prop_oneof![
            Just(TaskStatus::Open),
            Just(TaskStatus::Done),
            Just(TaskStatus::Cancelled)
        ],
        (maybe_date(), maybe_date(), maybe_date()),
        prop::option::of(prop::sample::select(Priority::ALL.to_vec())),
        pick(&["work", "work/client", "home", "Writing"]),
        prop::sample::select(vec!["Inbox.md", "projects/a.md", "projects-old/b.md"]),
        pick(&["Landing page", "Offsite"]),
        pick(&["sam", "alex"]),
        prop::sample::select(vec!["Draft copy", "Book venue", "a (b or c)"]),
    )
        .prop_map(
            |(status, (due, start, done), priority, tags, path, links, assignees, title)| Task {
                status,
                due,
                start,
                done,
                priority,
                tags,
                path: path.into(),
                links,
                assignees,
                title: title.into(),
                fields: priority
                    .map(|p| ("p".to_owned(), p.to_string()))
                    .into_iter()
                    .collect(),
                ..Task::default()
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    /// R-3.2.18: the parser never panics, on any input.
    #[test]
    fn parser_never_panics(text in "\\PC{0,40}") {
        let _ = parse(&text);
    }

    /// R-3.2.18: the parser never panics on query-like input either.
    #[test]
    fn parser_never_panics_on_query_like_text(text in arb_query_text()) {
        let _ = parse(&text);
    }

    /// R-3.2.18: parse(print(ast)) == ast.
    #[test]
    fn print_then_parse_round_trips(query in arb_query()) {
        let text = query.to_string();
        prop_assert_eq!(parse(&text), Ok(query), "{}", text);
    }

    /// R-3.2.18: print(parse(s)) is a fixed point.
    #[test]
    fn printing_a_parsed_query_is_a_fixed_point(text in arb_query_text()) {
        if let Ok(query) = parse(&text) {
            let printed = query.to_string();
            let again = parse(&printed);
            prop_assert_eq!(again.as_ref(), Ok(&query), "{:?} -> {:?}", text, printed);
            prop_assert_eq!(again.map(|q| q.to_string()), Ok(printed));
        }
    }

    /// R-3.2.1: negation, De Morgan, commutativity and distributivity hold for matching.
    #[test]
    fn boolean_laws(
        a in arb_expr(), b in arb_expr(), c in arb_expr(), task in arb_task(),
        today in arb_date(), ws in arb_weekday(),
    ) {
        let r = |e: Expr| e.map_dates(&|s: &DateSpec| s.resolve(today, ws)).matches(&task, ME);
        let not = |e: Expr| Expr::Not(Box::new(e));
        let and = |x: Expr, y: Expr| Expr::And(vec![x, y]);
        let or = |x: Expr, y: Expr| Expr::Or(vec![x, y]);
        prop_assert_eq!(r(not(not(a.clone()))), r(a.clone()));
        prop_assert_eq!(r(not(a.clone())), !r(a.clone()));
        prop_assert_eq!(r(not(or(a.clone(), b.clone()))), r(and(not(a.clone()), not(b.clone()))));
        prop_assert_eq!(r(not(and(a.clone(), b.clone()))), r(or(not(a.clone()), not(b.clone()))));
        prop_assert_eq!(r(and(a.clone(), b.clone())), r(and(b.clone(), a.clone())));
        prop_assert_eq!(r(or(a.clone(), b.clone())), r(or(b.clone(), a.clone())));
        prop_assert_eq!(
            r(and(a.clone(), or(b.clone(), c.clone()))),
            r(or(and(a.clone(), b.clone()), and(a.clone(), c)))
        );
        prop_assert!(r(or(a.clone(), not(a.clone()))));
        prop_assert!(!r(and(a.clone(), not(a))));
    }

    /// R-3.2.4, R-3.2.18: a printed and re-parsed query matches the same tasks, and the default
    /// status rule applies exactly when no is: term is present.
    #[test]
    fn matching_survives_printing(query in arb_query(), task in arb_task(), today in arb_date()) {
        let resolved = query.resolve_dates(today, Weekday::Monday);
        let again = parse(&query.to_string()).unwrap().resolve_dates(today, Weekday::Monday);
        prop_assert_eq!(resolved.matches(&task, ME), again.matches(&task, ME));
        let filter_only = resolved.filter.as_ref().is_none_or(|e| e.matches(&task, ME));
        let expected = filter_only && (query.mentions_status() || task.status == TaskStatus::Open);
        prop_assert_eq!(resolved.matches(&task, ME), expected);
    }

    /// R-3.2.6: nextNd is today and the N−1 days after; lastNd is today and the N−1 days before.
    #[test]
    fn relative_ranges_include_and_exclude_their_boundaries(
        // n < 300 keeps today ± n inside the calendar for every arb_date.
        today in arb_date(), n in 1u32..300, ws in arb_weekday(),
    ) {
        let day = |k: i64| today.checked_add(jiff::Span::new().days(k)).unwrap();
        let next = DateSpec::Next(n).resolve(today, ws);
        let last = DateSpec::Last(n).resolve(today, ws);
        let n = i64::from(n);
        prop_assert!(next.contains(Some(today)));
        prop_assert!(next.contains(Some(day(n - 1))));
        prop_assert!(!next.contains(Some(day(n))));
        prop_assert!(!next.contains(Some(day(-1))));
        prop_assert!(last.contains(Some(today)));
        prop_assert!(last.contains(Some(day(1 - n))));
        prop_assert!(!last.contains(Some(day(-n))));
        prop_assert!(!last.contains(Some(day(1))));
        prop_assert!(!next.contains(None) && !last.contains(None));
        let overdue = DateSpec::Overdue.resolve(today, ws);
        prop_assert!(overdue.contains(Some(day(-1))) && !overdue.contains(Some(today)));
    }

    /// R-3.2.6: this-week is the seven days from the last week-start day on or before today.
    #[test]
    fn this_week_is_seven_days_from_week_start(today in arb_date(), ws in arb_weekday()) {
        let ResolvedDate::Range { from: Some(from), to: Some(to) } =
            DateSpec::ThisWeek.resolve(today, ws)
        else {
            return Err(TestCaseError::fail("this-week should be a closed range"));
        };
        prop_assert_eq!(from.weekday(), ws);
        prop_assert!(from <= today && today <= to);
        prop_assert_eq!(from.checked_add(jiff::Span::new().days(6)).unwrap(), to);
        let range = DateSpec::ThisWeek.resolve(today, ws);
        prop_assert!(!range.contains(Some(from.yesterday().unwrap())));
        prop_assert!(!range.contains(Some(to.tomorrow().unwrap())));
    }

    /// R-3.2.6: comparisons include the anchor day for <=, >= and =, and exclude it for < and >.
    #[test]
    fn comparisons_respect_their_boundary(today in arb_date(), anchor in arb_date(), op in arb_op()) {
        let spec = DateSpec::Compare { op, anchor: DateAnchor::Date(anchor) }.resolve(today, Weekday::Monday);
        let before = anchor.yesterday().unwrap();
        let after = anchor.tomorrow().unwrap();
        let expect = |d: Date| op.holds(d.cmp(&anchor));
        prop_assert_eq!(spec.contains(Some(anchor)), expect(anchor));
        prop_assert_eq!(spec.contains(Some(before)), expect(before));
        prop_assert_eq!(spec.contains(Some(after)), expect(after));
    }
}

#[test]
fn every_error_kind_has_a_stable_key_and_english_text() {
    // R-3.2.18
    use ErrorKind::*;
    let all = [
        UnterminatedQuote,
        UnterminatedLink,
        UnclosedParen,
        UnexpectedParen,
        EmptyGroup,
        MissingOperand,
        EmptyPhrase,
        MixedQuoting,
        UnknownKey,
        MissingValue,
        InvalidStatus,
        InvalidDate,
        OverdueNotDue,
        InvalidPriority,
        InvalidTag,
        InvalidFieldName,
        MissingOperator,
        OrderingOnText,
        InvalidSort,
        InvalidGroup,
        DuplicateParameter,
        ParameterNotOnOwnLine,
        TooDeep,
    ];
    let mut keys = std::collections::HashSet::new();
    for kind in all {
        let serde_name = serde_json::to_string(&kind).unwrap();
        assert_eq!(
            format!("\"query.{}\"", serde_name.trim_matches('"')),
            format!("\"{}\"", kind.key())
        );
        assert_ne!(kind.english(), "");
        assert!(keys.insert(kind.key()), "{kind:?}");
    }
}

#[test]
fn invalid_group_message_names_every_group() {
    // R-3.2.18: the English text is what the CLI shows, so it names every
    // value `group:` accepts (regression: `done` was left out).
    let text = ErrorKind::InvalidGroup.english();
    for (_, spelling) in Group::ALL {
        assert!(text.contains(spelling), "{spelling} missing from {text:?}");
    }
}

#[test]
fn project_ref_is_named_by_key_or_title() {
    // R-3.2.31: one rule for `project:<name>` and for the closed projects a list shows.
    let p = ProjectRef {
        key: "rome",
        title: "Trip to Rome",
        closed: true,
    };
    assert!(p.is_named("ROME"));
    assert!(p.is_named("trip to rome"));
    assert!(!p.is_named("Trips"));
}

#[test]
fn r_3_2_35_procedure_names_a_procedure_saved_with_an_upper_case_extension() {
    // R-3.2.35: the name is matched by path without `.md` or file name with or without `.md`,
    // letter case aside, so a procedure saved as `.MD` is found by its file name and path too.
    let value = "procedures/Onboarding.MD";
    for name in [
        "Onboarding",
        "onboarding.md",
        "Onboarding.MD",
        "procedures/Onboarding",
        "procedures/onboarding.md",
    ] {
        assert!(eval::names_procedure(value, name), "{name}");
    }
    for name in ["Onboard", "procedures", "other/Onboarding", ""] {
        assert!(!eval::names_procedure(value, name), "{name}");
    }
}
