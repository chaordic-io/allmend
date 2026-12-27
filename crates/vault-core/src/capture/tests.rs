// SPDX-License-Identifier: AGPL-3.0-or-later
//! Tests for quick capture. Each test names the `docs/SPEC.md` 3.7 rules it pins.

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use jiff::civil::{DateTime, Weekday, date};
use proptest::prelude::*;

use super::*;

/// Wednesday 25 November 2026, 10:00.
fn now() -> DateTime {
    date(2026, 11, 25).at(10, 0, 0, 0)
}

fn ctx(grammar: Grammar) -> CaptureContext {
    CaptureContext::new(now(), Weekday::Monday, grammar)
}

fn gb(input: &str) -> Capture {
    parse(input, &ctx(Grammar::en_gb()))
}

fn us(input: &str) -> Capture {
    parse(input, &ctx(Grammar::en_us()))
}

/// The fields of a capture as `key=value` pairs, for compact table expectations.
fn fields(c: &Capture) -> Vec<String> {
    let mut out = Vec::new();
    let mut one = |k: &str, v: &Option<String>| {
        if let Some(v) = v {
            out.push(format!("{k}={v}"));
        }
    };
    one("due", &c.due);
    one("start", &c.start);
    one("every", &c.every);
    one("p", &c.p);
    one("target", &c.target);
    one("project", &c.project.as_ref().map(|p| p.name.clone()));
    out.extend(c.remind.iter().map(|v| format!("remind={v}")));
    out.extend(c.assign.iter().map(|v| format!("assign={v}")));
    out
}

/// Each chip's words in `input`, with the field it set.
fn chip_words<'a>(input: &'a str, c: &Capture) -> Vec<(&'a str, Field)> {
    c.chips
        .iter()
        .map(|chip| (&input[chip.span.clone()], chip.field))
        .collect()
}

/// Runs a table of `(input, title, fields)` against both English grammars.
fn table(rows: &[(&str, &str, &[&str])]) {
    for grammar in [Grammar::en_gb(), Grammar::en_us()] {
        let ctx = ctx(grammar);
        for (input, title, want) in rows {
            let c = parse(input, &ctx);
            assert_eq!(c.title, *title, "title of {input:?}");
            assert_eq!(fields(&c), *want, "fields of {input:?}");
        }
    }
}

// The rows with a repeat and no date expect a first due date from today (2026-11-25, a
// Wednesday, at 10:00): the product owner, 2026-12-04, "Every repeat should get a default first
// due date, unless we give it an explicit due date" (R-3.7.5, R-3.7.8).

// R-3.7.1 R-3.7.3
#[test]
fn relative_days_and_weekdays() {
    table(&[
        ("Call Bob today", "Call Bob", &["due=2026-11-25"]),
        ("Call Bob tonight", "Call Bob", &["due=2026-11-25T19:00"]),
        ("Call Bob tomorrow", "Call Bob", &["due=2026-11-26"]),
        ("Call Bob TOMORROW", "Call Bob", &["due=2026-11-26"]),
        ("Call Bob friday", "Call Bob", &["due=2026-11-27"]),
        ("Call Bob fri", "Call Bob", &["due=2026-11-27"]),
        ("Call Bob monday", "Call Bob", &["due=2026-11-30"]),
        // Today is a Wednesday: the next instance is next week's.
        ("Call Bob wednesday", "Call Bob", &["due=2026-12-02"]),
        ("Call Bob on friday", "Call Bob", &["due=2026-11-27"]),
        ("Pay rent by friday", "Pay rent", &["due=2026-11-27"]),
        ("Report due friday", "Report", &["due=2026-11-27"]),
        ("Call Bob next friday", "Call Bob", &["due=2026-12-04"]),
        ("Call Bob next monday", "Call Bob", &["due=2026-11-30"]),
        ("Call Bob next wednesday", "Call Bob", &["due=2026-12-02"]),
        ("Plan next week", "Plan", &["due=2026-11-30"]),
        ("Call Bob in 3 days", "Call Bob", &["due=2026-11-28"]),
        ("Call Bob in 0 days", "Call Bob", &["due=2026-11-25"]),
        ("Call Bob in 2 weeks", "Call Bob", &["due=2026-12-09"]),
        ("Call Bob in two weeks", "Call Bob", &["due=2026-12-09"]),
        ("Call Bob in a month", "Call Bob", &["due=2026-12-25"]),
        ("Call Bob in 1 year", "Call Bob", &["due=2027-11-25"]),
    ]);
}

// R-3.7.3
#[test]
fn next_week_follows_the_week_start() {
    let c = CaptureContext::new(now(), Weekday::Sunday, Grammar::en_gb());
    let due = |s: &str| parse(s, &c).due;
    assert_eq!(due("next week").as_deref(), Some("2026-11-29"));
    assert_eq!(due("next sunday").as_deref(), Some("2026-11-29"));
    assert_eq!(due("next monday").as_deref(), Some("2026-11-30"));
    assert_eq!(due("next saturday").as_deref(), Some("2026-12-05"));
}

// R-3.7.3
#[test]
fn month_arithmetic_clamps_to_the_end_of_the_month() {
    let c = CaptureContext::new(
        date(2027, 1, 31).at(8, 0, 0, 0),
        Weekday::Monday,
        Grammar::en_gb(),
    );
    assert_eq!(parse("in 1 month", &c).due.as_deref(), Some("2027-02-28"));
}

// R-3.7.4
#[test]
fn absolute_dates() {
    table(&[
        ("Ship 28 nov", "Ship", &["due=2026-11-28"]),
        ("Ship nov 28", "Ship", &["due=2026-11-28"]),
        ("Ship 28th november", "Ship", &["due=2026-11-28"]),
        ("Ship november 28th", "Ship", &["due=2026-11-28"]),
        // "of" may join the day and the month; alone it stays text (R-3.7.4).
        ("Ship 28th of november", "Ship", &["due=2026-11-28"]),
        ("Ship 28 of nov 2027", "Ship", &["due=2027-11-28"]),
        ("Ship 28 of", "Ship 28 of", &[]),
        (
            "Call about email from 21st of November",
            "Call about email",
            &["start=2027-11-21"],
        ),
        ("Ship 28 november 2026", "Ship", &["due=2026-11-28"]),
        ("Ship november 28, 2026", "Ship", &["due=2026-11-28"]),
        ("Ship 2026-11-28", "Ship", &["due=2026-11-28"]),
        ("Ship 2026-11-28T15:00", "Ship", &["due=2026-11-28T15:00"]),
        ("Ship on 28 nov", "Ship", &["due=2026-11-28"]),
        // Without a year: the next occurrence on or after today.
        ("Ship 25 nov", "Ship", &["due=2026-11-25"]),
        ("Ship 24 nov", "Ship", &["due=2027-11-24"]),
        ("Ship 1 jan", "Ship", &["due=2027-01-01"]),
        ("Ship 29 feb", "Ship", &["due=2028-02-29"]),
        // A year that is given is kept, even in the past.
        ("Ship 1 jan 2020", "Ship", &["due=2020-01-01"]),
        // Invalid dates are text.
        ("Ship 31 feb", "Ship 31 feb", &[]),
        ("Ship 2026-02-30", "Ship 2026-02-30", &[]),
        ("Ship 2026-11-28T25:00", "Ship 2026-11-28T25:00", &[]),
        ("Ship 3/4/20266", "Ship 3/4/20266", &[]),
    ]);
}

// R-3.7.4 R-3.7.12
#[test]
fn numeric_dates_follow_the_grammar_order() {
    assert_eq!(gb("Ship 28/11").due.as_deref(), Some("2026-11-28"));
    assert_eq!(us("Ship 11/28").due.as_deref(), Some("2026-11-28"));
    assert_eq!(gb("Ship 11/28").due, None);
    assert_eq!(us("Ship 28/11").due, None);
    assert_eq!(gb("Ship 03/12").due.as_deref(), Some("2026-12-03"));
    assert_eq!(us("Ship 03/12").due.as_deref(), Some("2027-03-12"));
    assert_eq!(gb("Ship 3/4/2027").due.as_deref(), Some("2027-04-03"));
    assert_eq!(us("Ship 3/4/2027").due.as_deref(), Some("2027-03-04"));
    // One-digit parts without a year look like fractions: text.
    assert_eq!(gb("Add 1/2 cup").due, None);
    assert_eq!(us("Add 1/2 cup").title, "Add 1/2 cup");
}

// R-3.7.12
#[test]
fn grammars_differ_only_by_data() {
    let mut us_like = Grammar::en_gb();
    us_like.numeric_date_order = DateOrder::Mdy;
    // R-3.7.7: "fortnightly" is en-GB's own word (docs/proposals/recurrence-phrases.md).
    us_like.adverbs.retain(|a| a.word != "fortnightly");
    assert_eq!(us_like, Grammar::en_us());
    assert_eq!(Grammar::for_locale("en-GB"), Some(Grammar::en_gb()));
    assert_eq!(Grammar::for_locale("en_us"), Some(Grammar::en_us()));
    assert_eq!(Grammar::for_locale("de-DE"), None);
}

// R-3.7.5
#[test]
fn times() {
    table(&[
        ("Call tomorrow 3pm", "Call", &["due=2026-11-26T15:00"]),
        ("Call tomorrow 3 pm", "Call", &["due=2026-11-26T15:00"]),
        ("Call tomorrow at 3:30pm", "Call", &["due=2026-11-26T15:30"]),
        ("Call 3pm tomorrow", "Call", &["due=2026-11-26T15:00"]),
        ("Call at 3 pm on friday", "Call", &["due=2026-11-27T15:00"]),
        ("Call tomorrow 15:00", "Call", &["due=2026-11-26T15:00"]),
        ("Call tomorrow 09:05", "Call", &["due=2026-11-26T09:05"]),
        ("Lunch tomorrow at noon", "Lunch", &["due=2026-11-26T12:00"]),
        ("Lunch friday midday", "Lunch", &["due=2026-11-27T12:00"]),
        ("Call 12am tomorrow", "Call", &["due=2026-11-26T00:00"]),
        ("Call tomorrow 12pm", "Call", &["due=2026-11-26T12:00"]),
        ("Call tonight 9pm", "Call", &["due=2026-11-25T21:00"]),
        // A time alone: today, or tomorrow once it has passed (now is 10:00).
        ("Call at 3pm", "Call", &["due=2026-11-25T15:00"]),
        ("Call 10am", "Call", &["due=2026-11-25T10:00"]),
        ("Call 9am", "Call", &["due=2026-11-26T09:00"]),
        // A time elsewhere joins a due date that has none.
        (
            "Call tomorrow about it 3pm",
            "Call about it",
            &["due=2026-11-26T15:00"],
        ),
        ("Call tomorrow, 3pm", "Call,", &["due=2026-11-26T15:00"]),
        // A due date with a time keeps it; the second time is text.
        (
            "Call tomorrow 3pm or 4pm",
            "Call or 4pm",
            &["due=2026-11-26T15:00"],
        ),
        // With a recurrence and no date, a time joins the repeat's first due date, moved to the
        // rule's next day once it has passed today (R-3.7.5; product owner 2026-12-04).
        (
            "Stand-up every day 9am",
            "Stand-up",
            &["due=2026-11-26T09:00", "every=day"],
        ),
        // Not times: a one-digit hour with minutes, scores, bare numbers, bad values.
        ("Call 9:30", "Call 9:30", &[]),
        ("Won 3:1", "Won 3:1", &[]),
        ("Buy 3 apples", "Buy 3 apples", &[]),
        ("Call 13pm", "Call 13pm", &[]),
        ("Call 24:00", "Call 24:00", &[]),
        ("Call 3:60pm", "Call 3:60pm", &[]),
    ]);
}

// R-3.7.5
#[test]
fn a_time_alone_and_a_time_after_a_date_are_two_chips() {
    let c = gb("Call tomorrow about it 3pm");
    assert_eq!(c.chips.len(), 2);
    assert!(c.chips.iter().all(|chip| chip.field == Field::Due));
    assert!(c.chips[0].span.start < c.chips[1].span.start);
}

// R-3.7.5 R-3.7.8 (docs/decisions: capture keeps a lone time beside a start phrase as text)
#[test]
fn a_lone_time_beside_a_start_phrase_stays_text() {
    table(&[
        // Before the fix "9am" became a due date (today or tomorrow) before the start date.
        (
            "Draft talk starting monday 9am",
            "Draft talk 9am",
            &["start=2026-11-30"],
        ),
        (
            "Draft talk from friday 3pm",
            "Draft talk 3pm",
            &["start=2026-11-27"],
        ),
        // A due date without a time still takes the time.
        (
            "Draft talk from monday friday about it 3pm",
            "Draft talk about it",
            &["due=2026-11-27T15:00", "start=2026-11-30"],
        ),
    ]);
}

// R-3.7.14
#[test]
fn a_typed_token_sets_its_field_so_phrases_for_it_stay_text() {
    table(&[
        (
            "Call @due(2026-12-01) tomorrow",
            "Call @due(2026-12-01) tomorrow",
            &[],
        ),
        ("Fix @p(medium) p1", "Fix @p(medium) p1", &[]),
        (
            "Gym @every(friday) every monday",
            "Gym @every(friday) every monday",
            &["due=2026-11-27"],
        ),
        (
            "Draft @start(2026-12-01) from friday",
            "Draft @start(2026-12-01) from friday",
            &[],
        ),
        // A typed `@start` with a repeat and no due date gets no first due date, so none is made
        // up before the start (R-3.7.8; product owner 2026-12-04).
        (
            "Water plants daily @start(2026-12-10)",
            "Water plants @start(2026-12-10)",
            &["every=day"],
        ),
        (
            "Pay rent monthly on the last day @start(2026-12-10)",
            "Pay rent @start(2026-12-10)",
            &["every=month on last"],
        ),
        // A lone time cannot be placed against a typed due date.
        (
            "Call @due(2026-12-01) 3pm",
            "Call @due(2026-12-01) 3pm",
            &[],
        ),
        // Other fields are still recognised.
        (
            "Call @due(2026-12-01) p1",
            "Call @due(2026-12-01)",
            &["p=high"],
        ),
        // Not a token (R-3.1.14): the phrase still sets the field.
        (
            "Call x@due(2026-12-01) tomorrow",
            "Call x@due(2026-12-01)",
            &["due=2026-11-26"],
        ),
    ]);
}

/// The saved task of `input` with chips `clicked` turned back into text.
fn saved(input: &str, clicked: &[usize]) -> NewTask {
    let ctx = ctx(Grammar::en_gb());
    let mut c = parse(input, &ctx);
    for &i in clicked {
        c = c.without_chip(input, &ctx, i);
    }
    c.to_new_task(input)
}

fn tok(key: &str, value: Option<&str>) -> (String, Option<String>) {
    (key.to_owned(), value.map(str::to_owned))
}

/// The task line `input` saves as, read back: its title and tokens.
fn saved_line(input: &str) -> (String, Vec<(String, Option<String>)>) {
    let task = saved(input, &[]);
    let line = crate::ops::new_task_line("", &task).expect("the capture saves");
    let back = crate::format::parse_task_line(line.trim_end()).expect("a task line");
    assert_eq!(back.title, task.title, "{input:?} saved as {line:?}");
    (
        back.title,
        back.tokens
            .into_iter()
            .map(|t| (t.key, t.value))
            .filter(|(k, _)| k != "id")
            .collect(),
    )
}

// R-3.7.14 R-3.1.27 R-3.10.8
#[test]
fn a_typed_token_the_writer_refuses_is_saved_as_title_text() {
    // Regression (saved proptest case): `@due(next `p1 week)` reads as a token whose value holds
    // a backtick, which the writer refuses (R-3.1.27), so the save failed with
    // `InvalidValue("next `p1 week")`. It is kept as typed, escaped, as title text.
    assert_eq!(
        saved_line("@due(next `p1 week) "),
        ("\\@due(next `p1 week)".to_owned(), vec![])
    );
    // Each value kind R-3.1.27 refuses. A backtick or `]]`: the format reads a token, the writer
    // refuses its value, so it is title text and does not set the field.
    assert_eq!(
        saved_line("Call @due(a ` b) tomorrow"),
        (
            "Call \\@due(a ` b)".to_owned(),
            vec![tok("due", Some("2026-11-26"))]
        )
    );
    assert_eq!(
        saved_line("Read @x(see]] it) p2"),
        (
            "Read \\@x(see]] it)".to_owned(),
            vec![tok("p", Some("medium"))]
        )
    );
    // Unbalanced parentheses: a parsed value is always balanced (R-3.1.13 reads up to the
    // matching `)`), so an unclosed token is no token and stays text as typed (R-3.1.14).
    assert_eq!(
        saved_line("Plan @x(a (b) "),
        ("Plan @x(a (b)".to_owned(), vec![])
    );
    // A line break cannot be typed in capture (the field is one line, and the save of such a
    // title is refused by R-3.1.43), so it has no case here.
    // Writable values are still tokens.
    assert_eq!(
        saved_line("Plan @due(next week)"),
        ("Plan".to_owned(), vec![tok("due", Some("next week"))])
    );
}

// R-3.7.14 R-3.1.14
#[test]
fn escaping_a_refused_token_brings_out_no_token_from_text_typed_as_code() {
    // Regression (review finding vault-core-capture#1): the backtick in a refused token's value
    // is hidden in the input, but once the token is escaped it pairs with the next one, which
    // left `@p(high)`, typed inside a code span, outside it on the saved line, saved as a token.
    let (title, tokens) = saved_line("Call @due(a ` b) then `code @p(high) x`");
    assert_eq!(tokens, vec![]);
    assert_eq!(title, "Call \\@due(a ` b) then `code \\@p(high) x`");
    // A recognised priority is still the only one.
    let (_, tokens) = saved_line("Call @due(a ` b) then `code @p(high) x` p3");
    assert_eq!(tokens, vec![tok("p", Some("low"))]);
}

// R-3.7.14 R-3.1.14
#[test]
fn refused_tokens_each_hiding_the_next_are_all_escaped() {
    // Regression (review finding vault-core-capture, performance): as typed, each lone backtick
    // pairs with the one in the next refused token's value, so only the first is a token; once it
    // is escaped, its own backtick pairs with the lone one and the next token comes out, and so
    // on. Finding the escapes again until nothing changed took one pass per token, quadratic on a
    // long line; one scan now finds them all, and every one is escaped.
    assert_eq!(
        saved_line("Call @due(`) ` @due(`) ` @due(`) ` "),
        (
            "Call \\@due(`) ` \\@due(`) ` \\@due(`) `".to_owned(),
            vec![]
        )
    );
    // Only what the saved line reads as a token is escaped. Once the first is escaped, its
    // backtick pairs with the last one's, so the clicked `@sam` and the last refused token are
    // code on the saved line and are saved as typed: a `\` there would show.
    let t = saved("Call @due(`) @sam @due(`)", &[0]);
    assert_eq!(t.title, "Call \\@due(`) @sam @due(`)");
    assert_eq!(t.tokens, vec![]);
    let line = crate::ops::new_task_line("", &t).expect("the capture saves");
    let back = crate::format::parse_task_line(line.trim_end()).expect("a task line");
    assert_eq!(back.title, t.title);
    assert!(back.tokens.iter().all(|b| b.key == "id"), "{line:?}");
}

// R-3.7.2 R-3.7.6 R-3.7.14
#[test]
fn a_shortcut_inside_a_typed_token_value_is_not_a_shortcut() {
    // The token's value runs to the matching `)` (R-3.1.13), nested parentheses included.
    for input in [
        "Plan @x(a (b) p1) ",
        "Plan @x(a (b) p1 ) ",
        "Plan @x(a (b) tomorrow 3pm ) ",
        "Plan @x((p1)) ",
        "Plan @x(next `p1 week) ",
    ] {
        let c = gb(input);
        assert!(c.chips.is_empty(), "{input:?}: {:?}", c.chips);
        assert_eq!(c.p, None, "{input:?}");
        assert_eq!(c.due, None, "{input:?}");
    }
    assert_eq!(
        saved_line("Plan @x(a (b) p1 ) "),
        ("Plan".to_owned(), vec![tok("x", Some("a (b) p1 "))])
    );
}

// R-3.7.14 R-3.10.8
#[test]
fn typed_tokens_are_saved_as_tokens_and_clicked_text_is_escaped() {
    // Before the fix these saved with the typed text in the title, which `create_task` refused.
    let t = saved("Plan @due(next week) p2", &[]);
    assert_eq!(t.title, "Plan");
    assert_eq!(
        t.tokens,
        [tok("due", Some("next week")), tok("p", Some("medium"))]
    );
    let t = saved("Review PR @due", &[]);
    assert_eq!(
        (t.title.as_str(), t.tokens),
        ("Review PR", vec![tok("due", None)])
    );
    let t = saved("Review PR @sam", &[]);
    assert_eq!(
        (t.title.as_str(), t.tokens),
        ("Review PR", vec![tok("assign", Some("sam"))])
    );
    let t = saved("Review PR @sam", &[0]);
    assert_eq!((t.title.as_str(), t.tokens), ("Review PR \\@sam", vec![]));
    // Clicked text that is not a token is not escaped.
    let t = saved("Call Bob tomorrow p1", &[0]);
    assert_eq!(
        (t.title.as_str(), t.tokens),
        ("Call Bob tomorrow", vec![tok("p", Some("high"))])
    );
    // Typed tokens come first, in their order, then the recognised fields.
    let t = saved("Call @x(1) tomorrow @x(2) @sam", &[]);
    assert_eq!(t.title, "Call");
    assert_eq!(
        t.tokens,
        [
            tok("x", Some("1")),
            tok("x", Some("2")),
            tok("due", Some("2026-11-26")),
            tok("assign", Some("sam")),
        ]
    );
    // A typed due date keeps the phrase in the title.
    let t = saved("Call @due(2026-12-01) tomorrow", &[]);
    assert_eq!(
        (t.title.as_str(), t.tokens),
        ("Call tomorrow", vec![tok("due", Some("2026-12-01"))])
    );
}

// R-3.7.14
#[test]
fn typed_tokens_are_read_from_the_input_as_typed() {
    // Regressions: the saved line used to be re-parsed from the rejoined title. Punctuation left
    // by the `p1` chip glued onto the typed due token, which then was no token and was lost.
    let t = saved("Ship tomorrow @due(2026-12-01) p1.", &[]);
    assert_eq!(
        (t.title.as_str(), t.tokens),
        (
            "Ship tomorrow.",
            vec![tok("due", Some("2026-12-01")), tok("p", Some("high"))]
        )
    );
    // `@due` before a no-break space is no token as typed, so `tomorrow` is the due date; the
    // rejoined `Call @due` must not turn it into a second `@due`.
    let t = saved("Call @due\u{a0}tomorrow", &[]);
    assert_eq!(
        (t.title.as_str(), t.tokens),
        ("Call \\@due", vec![tok("due", Some("2026-11-26"))])
    );
}

// R-3.7.6
#[test]
fn priority() {
    table(&[
        // `p1`–`p3` and `!1`–`!3` are high, medium and low; `p4` is text now
        // (docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md:
        // this row read `p4.` as priority 4 before it).
        ("Fix bug p1", "Fix bug", &["p=high"]),
        ("Fix bug P2", "Fix bug", &["p=medium"]),
        ("Fix bug !3", "Fix bug", &["p=low"]),
        ("Fix bug !1.", "Fix bug.", &["p=high"]),
        ("Fix bug p4.", "Fix bug p4.", &[]),
        ("Fix bug !4", "Fix bug !4", &[]),
        ("Fix bug p5", "Fix bug p5", &[]),
        ("Fix bug p1x", "Fix bug p1x", &[]),
        ("Fix bug !0", "Fix bug !0", &[]),
    ]);
}

// R-3.7.7
#[test]
fn recurrence() {
    table(&[
        (
            "Water plants every day",
            "Water plants",
            &["due=2026-11-25", "every=day"],
        ),
        (
            "Stand-up every weekday",
            "Stand-up",
            &["due=2026-11-25", "every=weekday"],
        ),
        (
            "Sync every monday",
            "Sync",
            &["due=2026-11-30", "every=monday"],
        ),
        (
            "Gym every monday, friday",
            "Gym",
            &["due=2026-11-27", "every=monday,friday"],
        ),
        (
            "Gym every mon and fri",
            "Gym",
            &["due=2026-11-27", "every=monday,friday"],
        ),
        (
            "Gym every monday, wednesday and friday",
            "Gym",
            &["due=2026-11-25", "every=monday,wednesday,friday"],
        ),
        (
            "Gym every monday, monday",
            "Gym",
            &["due=2026-11-30", "every=monday"],
        ),
        // R-3.1.32: the canonical text lists the days in week order, Monday first.
        (
            "Gym every friday and monday",
            "Gym",
            &["due=2026-11-27", "every=monday,friday"],
        ),
        (
            "Review every 2 weeks",
            "Review",
            &["due=2026-11-25", "every=2w"],
        ),
        (
            "Review every two weeks",
            "Review",
            &["due=2026-11-25", "every=2w"],
        ),
        (
            "Review every other week",
            "Review",
            &["due=2026-11-25", "every=2w"],
        ),
        (
            "Review every week",
            "Review",
            &["due=2026-11-25", "every=1w"],
        ),
        (
            "Review every 3 days",
            "Review",
            &["due=2026-11-25", "every=3d"],
        ),
        (
            "Review every month",
            "Review",
            &["due=2026-11-25", "every=1m"],
        ),
        (
            "Review every year",
            "Review",
            &["due=2026-11-25", "every=1y"],
        ),
        ("Review every 3d", "Review", &["due=2026-11-25", "every=3d"]),
    ]);
}

// R-3.7.7
#[test]
fn recurrence_placed_in_its_period() {
    table(&[
        // A rule placed in its period gets its first day from today as the due date (R-3.7.5,
        // R-3.7.8; docs/proposals/recurrence-phrases.md: before it these rows had no due date).
        (
            "Rent every month on 1",
            "Rent",
            &["due=2026-12-01", "every=month on 1"],
        ),
        (
            "Rent every month on the 15th",
            "Rent",
            &["due=2026-12-15", "every=month on 15"],
        ),
        (
            "Gifts every year on 12-24",
            "Gifts",
            &["due=2026-12-24", "every=year on 12-24"],
        ),
        (
            "Gifts every year on 24 dec",
            "Gifts",
            &["due=2026-12-24", "every=year on 12-24"],
        ),
        (
            "Gifts every year on december 24th",
            "Gifts",
            &["due=2026-12-24", "every=year on 12-24"],
        ),
        (
            "Leap every year on 02-29",
            "Leap",
            &["due=2027-02-28", "every=year on 02-29"],
        ),
    ]);
}

// R-3.7.7
#[test]
fn recurrence_from_completion_and_beside_other_fields() {
    table(&[
        // From the completion date.
        (
            "Haircut every 6 weeks!",
            "Haircut",
            &["due=2026-11-25", "every=6w!"],
        ),
        (
            "Sync every monday!",
            "Sync",
            &["due=2026-11-30", "every=monday!"],
        ),
        (
            "Haircut every 6 weeks from completion",
            "Haircut",
            &["due=2026-11-25", "every=6w!"],
        ),
        (
            "Water every day after completion",
            "Water",
            &["due=2026-11-25", "every=day!"],
        ),
        // What does not complete a rule stays text.
        (
            "Rent every month on",
            "Rent on",
            &["due=2026-11-25", "every=1m"],
        ),
        (
            "Gifts every year on 13-40",
            "Gifts on 13-40",
            &["due=2026-11-25", "every=1y"],
        ),
        ("Do it every time", "Do it every time", &[]),
        ("Review every 0 days", "Review every 0 days", &[]),
        // The 06 example: recurrence next to a due date, priority and a project (`#work`
        // names a project in capture now, not a tag: R-3.7.15,
        // docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md).
        (
            "Call Bob tomorrow 3pm #work p1 every friday",
            "Call Bob",
            &[
                "due=2026-11-26T15:00",
                "every=friday",
                "p=high",
                "project=work",
            ],
        ),
    ]);
}

// R-3.7.8
#[test]
fn start_and_remind() {
    table(&[
        (
            "Draft talk from friday",
            "Draft talk",
            &["start=2026-11-27"],
        ),
        (
            "Draft talk starting 1 dec",
            "Draft talk",
            &["start=2026-12-01"],
        ),
        (
            "Draft talk starting on monday",
            "Draft talk",
            &["start=2026-11-30"],
        ),
        ("Email from Bob", "Email from Bob", &[]),
        (
            "Call Bob remind me at 3pm",
            "Call Bob",
            &["remind=2026-11-25T15:00"],
        ),
        (
            "Call Bob remind me at 9am",
            "Call Bob",
            &["remind=2026-11-26T09:00"],
        ),
        (
            "Call Bob remind me tomorrow",
            "Call Bob",
            &["remind=2026-11-26T09:00"],
        ),
        (
            "Call Bob remind me tonight",
            "Call Bob",
            &["remind=2026-11-25T19:00"],
        ),
        (
            "Call Bob remind tomorrow 8am",
            "Call Bob",
            &["remind=2026-11-26T08:00"],
        ),
        (
            "Call Bob remind me at 3pm remind me friday 9am",
            "Call Bob",
            &["remind=2026-11-25T15:00", "remind=2026-11-27T09:00"],
        ),
        (
            "Remind Bob about the invoice",
            "Remind Bob about the invoice",
            &[],
        ),
        (
            "Call Bob friday remind me thursday 5pm",
            "Call Bob",
            &["due=2026-11-27", "remind=2026-11-26T17:00"],
        ),
    ]);
}

// R-3.7.8
#[test]
fn the_default_remind_time_comes_from_the_context() {
    let mut c = ctx(Grammar::en_gb());
    c.default_remind_time = Time::constant(7, 30, 0, 0);
    assert_eq!(
        parse("remind me friday", &c).remind,
        vec!["2026-11-27T07:30".to_owned()]
    );
}

// R-3.7.9: every token key of the format, in any letter case, stays text and is no assignee.
#[test]
fn format_token_keys_are_never_assignees() {
    for key in crate::model::KnownKey::ALL {
        for written in [key.as_str().to_owned(), key.as_str().to_ascii_uppercase()] {
            let input = format!("Review PR @{written}");
            // A typed `@project` flag names no project and stays text (assumed 2026-12-27, not
            // confirmed; review vault-core-capture#2, which replaced the empty-named project
            // this expected before); it is still no assignee.
            table(&[(input.as_str(), input.as_str(), &[])]);
        }
    }
}

// R-3.7.9 regression: `@agent:<name>` assigns the agent; before the fix the `:` kept it in the
// title (docs/proposals/people-and-agents-list.md §1).
#[test]
fn an_agent_handle_assigns() {
    table(&[
        (
            "Draft shortlist @agent:claude @sam",
            "Draft shortlist",
            &["assign=agent:claude", "assign=sam"],
        ),
        (
            "Ask @agent:claude-desktop.",
            "Ask.",
            &["assign=agent:claude-desktop"],
        ),
        ("Ask @agent: now", "Ask @agent: now", &[]),
        ("Ask @agent:x) now", "Ask @agent:x) now", &[]),
        ("Ask @agent:due", "Ask", &["assign=agent:due"]),
        ("Ask @sam:x", "Ask @sam:x", &[]),
        ("Ask @agent::x", "Ask @agent::x", &[]),
        // The prefix counts in any letter case (R-3.10.33).
        ("Ask @Agent:claude", "Ask", &["assign=Agent:claude"]),
        ("Ask @AGENT:claude", "Ask", &["assign=AGENT:claude"]),
    ]);
}

// R-3.7.9
#[test]
fn assignees_and_targets() {
    table(&[
        ("Review PR @sam", "Review PR", &["assign=sam"]),
        (
            "Review PR @sam @alex",
            "Review PR",
            &["assign=sam", "assign=alex"],
        ),
        ("Review PR @sam, @sam", "Review PR,", &["assign=sam"]),
        ("Review PR @due", "Review PR @due", &[]),
        ("Mail bob@example.com", "Mail bob@example.com", &[]),
        ("Pick a CMS >Website", "Pick a CMS", &["target=Website"]),
        (
            "Pick a CMS >\"Website relaunch\"",
            "Pick a CMS",
            &["target=Website relaunch"],
        ),
        (
            "Pick a CMS >\"Website   relaunch\", now",
            "Pick a CMS, now",
            &["target=Website relaunch"],
        ),
        ("Pick a CMS >\"unclosed", "Pick a CMS >\"unclosed", &[]),
        ("Pick a CMS >\"\"", "Pick a CMS >\"\"", &[]),
        ("Check a > b", "Check a > b", &[]),
        ("Check a >= b", "Check a >= b", &[]),
        ("To >A then >B", "To then >B", &["target=A"]),
    ]);
}

// R-3.7.2
#[test]
fn conservative_matching() {
    table(&[
        // A month word is a date only next to a day number.
        ("Call May", "Call May", &[]),
        ("Call May 5", "Call", &["due=2027-05-05"]),
        (
            "Go on a march on Sunday",
            "Go on a march",
            &["due=2026-11-29"],
        ),
        // "wed", "sat" and "sun" are words, not weekdays.
        ("Sat exam in the sun", "Sat exam in the sun", &[]),
        // Links, code spans and literal tokens are never parsed.
        (
            "Read [[Meeting tomorrow]]",
            "Read [[Meeting tomorrow]]",
            &[],
        ),
        (
            "Read [notes from friday](x.md)",
            "Read [notes from friday](x.md)",
            &[],
        ),
        ("Run `deploy p1 tomorrow`", "Run `deploy p1 tomorrow`", &[]),
        (
            "Plan @due(next week) p2",
            "Plan @due(next week)",
            &["p=medium"],
        ),
        (
            "Type [[Unfinished tomorrow",
            "Type [[Unfinished tomorrow",
            &[],
        ),
        // "#tomorrow" is never a date. In capture it names a project, the first one only; a
        // later `#word` stays in the title (R-3.7.15, which replaced "tags stay in the title":
        // docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md).
        ("Plan #tomorrow #work", "Plan #work", &["project=tomorrow"]),
        // A phrase never crosses punctuation.
        ("Call next. Week ahead", "Call next. Week ahead", &[]),
        (
            "Call Bob tomorrow. Then email",
            "Call Bob. Then email",
            &["due=2026-11-26"],
        ),
        // Prefixes stay text when no date follows.
        ("Lunch on", "Lunch on", &[]),
        ("Meet at home", "Meet at home", &[]),
        ("Put it in 2 boxes", "Put it in 2 boxes", &[]),
        ("Call (tomorrow)", "Call (tomorrow)", &[]),
    ]);
}

// R-3.7.10
#[test]
fn the_first_phrase_of_a_field_wins() {
    table(&[
        ("Call tomorrow friday", "Call friday", &["due=2026-11-26"]),
        ("Fix p1 p2", "Fix p2", &["p=high"]),
        (
            "Gym every monday every friday",
            "Gym every friday",
            &["due=2026-11-30", "every=monday"],
        ),
        (
            "Draft from friday from monday",
            "Draft from monday",
            &["start=2026-11-27"],
        ),
    ]);
}

// R-3.7.1 R-3.7.11
#[test]
fn chips_have_spans_and_fields() {
    let input = "Call Bob tomorrow 3pm #work p1 every friday @sam >Home";
    let c = gb(input);
    assert_eq!(
        chip_words(input, &c),
        vec![
            ("tomorrow 3pm", Field::Due),
            // R-3.7.15 (docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md): `#work` is a project chip now.
            ("#work", Field::Project),
            ("p1", Field::Priority),
            ("every friday", Field::Every),
            ("@sam", Field::Assign),
            (">Home", Field::Target),
        ]
    );
    assert_eq!(c.title, "Call Bob");
    let bang = "Sync every monday!";
    let c = gb(bang);
    assert_eq!(&bang[c.chips[0].span.clone()], "every monday!");
}

// R-3.7.11
#[test]
fn a_clicked_chip_returns_to_the_title() {
    let ctx = ctx(Grammar::en_gb());
    let input = "Call Bob tomorrow 3pm p1";
    let c = parse(input, &ctx);
    let back = c.without_chip(input, &ctx, 0);
    assert_eq!(back.title, "Call Bob tomorrow 3pm");
    assert_eq!(back.due, None);
    assert_eq!(back.p.as_deref(), Some("high"));
    assert_eq!(back.ignored, vec![c.chips[0].span.clone()]);
    // Clicking the next chip keeps the first one ignored.
    let both = back.without_chip(input, &ctx, 0);
    assert_eq!(both.title, "Call Bob tomorrow 3pm p1");
    assert_eq!(both.chips, vec![]);
    // An index out of range changes nothing.
    assert_eq!(both.without_chip(input, &ctx, 5), both);
}

// R-3.7.10 R-3.7.11
#[test]
fn clicking_a_chip_lets_a_later_phrase_take_the_field() {
    let ctx = ctx(Grammar::en_gb());
    let input = "Call tomorrow friday";
    let c = parse(input, &ctx).without_chip(input, &ctx, 0);
    assert_eq!(c.title, "Call tomorrow");
    assert_eq!(c.due.as_deref(), Some("2026-11-27"));
}

// R-3.7.11
#[test]
fn an_ignored_span_inside_a_phrase_blocks_the_whole_phrase() {
    let ctx = ctx(Grammar::en_gb());
    let input = "Call tomorrow 3pm";
    // Ignoring only "3pm" leaves "tomorrow" as a phrase of its own.
    let c = parse_with_ignored(input, &ctx, std::slice::from_ref(&(14..17)));
    assert_eq!(c.due.as_deref(), Some("2026-11-26"));
    assert_eq!(c.title, "Call 3pm");
    // A span in the whitespace inside a phrase blocks it too (found by proptest).
    let c = parse_with_ignored("Ship 29 \u{a0}nov", &ctx, std::slice::from_ref(&(7..8)));
    assert_eq!(c.due, None);
    assert_eq!(c.title, "Ship 29 nov");
    // Empty ranges and ranges off character boundaries are harmless.
    let c = parse_with_ignored("Café tomorrow", &ctx, &[4..4, 3..4]);
    assert_eq!(c.due.as_deref(), Some("2026-11-26"));
}

// R-3.7.13
#[test]
fn extreme_dates_are_not_recognised_instead_of_failing() {
    let end = CaptureContext::new(
        date(9999, 12, 31).at(23, 59, 0, 0),
        Weekday::Monday,
        Grammar::en_gb(),
    );
    let c = parse(
        "Call tomorrow 9am in 2 years next week friday every day p1",
        &end,
    );
    // None of the dates past the last day is recognised; the repeat's first due date, today
    // (product owner 2026-12-04), is that last day itself, and the time that has passed today
    // can't move it to a day after (R-3.7.5).
    assert_eq!(c.due.as_deref(), Some("9999-12-31"));
    assert_eq!(c.every.as_deref(), Some("day"));
    assert_eq!(c.p.as_deref(), Some("high"));
}

// R-3.7.15
#[test]
fn hash_names_a_project() {
    table(&[
        (
            "Buy domain #Website today",
            "Buy domain",
            &["due=2026-11-25", "project=Website"],
        ),
        (
            "Plan launch #\"Website   relaunch\" p2",
            "Plan launch",
            &["p=medium", "project=Website relaunch"],
        ),
        // Trailing punctuation is not part of the name.
        (
            "Ship it #Website, then rest",
            "Ship it, then rest",
            &["project=Website"],
        ),
        // Escaped, inside a word, alone, or not starting with a letter or digit: text.
        ("Fix \\#x now", "Fix \\#x now", &[]),
        ("Learn C# basics", "Learn C# basics", &[]),
        ("Item # 3", "Item # 3", &[]),
        ("Odd #-x", "Odd #-x", &[]),
        // An unclosed quote is text.
        ("Plan #\"Website relaunch", "Plan #\"Website relaunch", &[]),
        // Inside links and code: literal.
        ("Read [[Note #Website]]", "Read [[Note #Website]]", &[]),
        ("Run `git #Website`", "Run `git #Website`", &[]),
        // With a target, both are read.
        (
            "Draft >Inbox #Website",
            "Draft",
            &["target=Inbox", "project=Website"],
        ),
    ]);
    let c = gb("Buy domain #Website today");
    assert_eq!(
        c.project,
        Some(CaptureProject {
            name: "Website".into(),
            key: None,
            exists: false,
            token: false,
        })
    );
}

// R-3.7.15 R-3.7.14
#[test]
fn an_escaped_hash_stays_text_on_the_saved_line() {
    let input = "Fix \\#x now #Website";
    let c = gb(input);
    let task = c.to_new_task(input);
    assert_eq!(task.title, "Fix \\#x now");
    let line = format!("- [ ] {}", task.title);
    let parsed = crate::format::ParsedNote::parse(
        crate::paths::VaultPath::new("a.md").unwrap(),
        format!("{line}\n"),
    );
    assert!(parsed.tags.is_empty(), "{:?}", parsed.tags);
}

/// The tags the saved line of `task` has, read back as the format reads a note.
fn saved_tags(task: &NewTask) -> Vec<String> {
    let line = crate::ops::new_task_line("", task).unwrap();
    crate::format::ParsedNote::parse(crate::paths::VaultPath::new("a.md").unwrap(), line)
        .tags
        .iter()
        .map(|t| t.tag.as_str().to_owned())
        .collect()
}

// R-3.7.15 R-3.7.14
#[test]
fn capture_never_saves_a_tag() {
    // Regression: a second `#word`, and a `#Name` chip turned back into text, were saved as
    // typed and became tags the user never chose ("yes on all", product owner, 2026-11-27).
    let t = saved("Plan #tomorrow #work", &[]);
    assert_eq!(t.title, "Plan \\#work");
    assert!(saved_tags(&t).is_empty(), "{t:?}");
    let t = saved("Plan #Website", &[0]);
    assert_eq!(t.title, "Plan \\#Website");
    assert!(saved_tags(&t).is_empty(), "{t:?}");
    // `C#`, a `#` inside a word and a link's heading are no tags, so they stay as typed.
    let t = saved("Learn C# and a#b [[Note#Part]]", &[]);
    assert_eq!(t.title, "Learn C# and a#b [[Note#Part]]");
    assert!(saved_tags(&t).is_empty(), "{t:?}");
}

// ---- properties ----

const VOCAB: &[&str] = &[
    "today",
    "tonight",
    "tomorrow",
    "monday",
    "fri",
    "wednesday",
    "sunday",
    "next",
    "week",
    "in",
    "a",
    "two",
    "3",
    "12",
    "31",
    "0",
    "days",
    "weeks",
    "month",
    "months",
    "year",
    "of",
    "on",
    "by",
    "due",
    "at",
    "3pm",
    "3",
    "pm",
    "12am",
    "3:30pm",
    "15:00",
    "9:30",
    "noon",
    "midday",
    "28",
    "28th",
    "nov",
    "november",
    "may",
    "feb",
    "29",
    "2026",
    "2026-11-28",
    "2026-02-29T10:00",
    "28/11",
    "11/28",
    "1/2",
    // Dotted and dashed numeric dates, with and without the closing dot the tokenizer keeps in
    // a word's core (R-3.7.12, `Grammar::with_date_order`).
    "3.4.",
    "3.4",
    "3.4..",
    "28.11.2026",
    "28.11.2026.",
    "03-04-2027",
    "10-12",
    "every",
    "monthly",
    "quarterly",
    "weekly",
    "daily",
    "fortnightly",
    "first",
    "2nd",
    "last",
    "of",
    "month",
    "quarter",
    "on",
    "day",
    "weekday",
    "other",
    "and",
    "the",
    "1st",
    "12-24",
    "!",
    "from",
    "starting",
    "completion",
    "after",
    "remind",
    "me",
    "p1",
    "!2",
    "P4",
    "p5",
    "@sam",
    "@due",
    "@due(next",
    "week)",
    ">Website",
    ">\"Big",
    "project\"",
    "[[Note",
    "tomorrow]]",
    "[x",
    "]",
    "`p1",
    "`",
    "@due(a ` b)",
    "`code @p(high) x`",
    "#tag",
    "#Website",
    "#\"Big",
    "\\#x",
    "#",
    "C#",
    "Call",
    "Bob",
    "ß",
    "İstanbul",
    "日本",
    "🙂",
    ",",
    ".",
    "monday,",
    "friday!",
    "3pm.",
    "tomorrow,",
    "2w",
    "6w!",
];

fn soup() -> impl Strategy<Value = String> {
    let word = prop::sample::select(VOCAB);
    let sep = prop::sample::select(&[" ", "  ", "\t", ", ", "\n", " \u{a0}"][..]);
    prop::collection::vec((word, sep), 0..14).prop_map(|parts| {
        parts.into_iter().fold(String::new(), |mut out, (w, s)| {
            out.push_str(w);
            out.push_str(s);
            out
        })
    })
}

fn input() -> impl Strategy<Value = String> {
    prop_oneof![soup(), any::<String>(), "[ -~]{0,40}"]
}

/// Words whose escapes depend on one another: refused tokens holding a backtick (each can hide
/// or bring out the next), refused tokens nested in a refused token's value, tags inside token
/// values and code spans, wiki links, and words that are no token or tag on their own.
fn escape_soup() -> impl Strategy<Value = String> {
    let word = prop::sample::select(
        &[
            "@due(`)", "`", "``", "@a(", "@b(", ")", "@x(a", "#b", "#work", "c)", "[[", "]]", "\\",
            "@sam", "x",
        ][..],
    );
    prop::collection::vec(word, 1..12).prop_map(|words| words.join(" "))
}

/// Refused tokens holding a backtick, code spans with tokens in them and tokens: escaping a
/// refused token changes how the saved line's backticks pair (R-3.1.14).
fn backtick_soup() -> impl Strategy<Value = String> {
    let word = prop::sample::select(
        &[
            "@due(a ` b)",
            "@x(`)",
            "`code @p(high) x`",
            "`",
            "`@due(x)",
            "then",
            "@p(high)",
            "@sam",
            "p1",
            "tomorrow",
        ][..],
    );
    prop::collection::vec(word, 1..7).prop_map(|words| words.join(" "))
}

fn any_ctx() -> impl Strategy<Value = CaptureContext> {
    let year = prop_oneof![1990i16..2100, Just(1i16), Just(9999i16)];
    (
        year,
        1i8..=12,
        1i8..=28,
        0i8..24,
        0i8..60,
        0i8..7,
        any::<bool>(),
        prop::option::of(prop::sample::select(&DateOrder::ALL[..])),
    )
        .prop_map(|(y, m, d, h, min, ws, us, order)| {
            let grammar = if us {
                Grammar::en_us()
            } else {
                Grammar::en_gb()
            };
            // The user's date order (R-3.7.12), or the language's own.
            let grammar = match order {
                Some(order) => grammar.with_date_order(order),
                None => grammar,
            };
            let week_start = Weekday::from_monday_zero_offset(ws).unwrap();
            CaptureContext::new(date(y, m, d).at(h, min, 0, 0), week_start, grammar)
        })
}

fn non_ws(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Is `v` a date or floating date-time value, as the vault format's own parser reads it, and
/// written in its canonical form?
fn is_date_value(v: &str) -> bool {
    matches!(
        v.parse::<crate::model::DateValue>(),
        Ok(d @ (crate::model::DateValue::Date(_) | crate::model::DateValue::Floating(_))) if d.to_string() == v
    )
}

/// Is `v` an `@every` rule, as the vault format's own parser reads it, in its canonical form
/// (R-3.1.32)?
fn is_every_rule(v: &str) -> bool {
    v.parse::<crate::recurrence::Rule>()
        .is_ok_and(|rule| rule.to_string() == v)
}

/// Ignores every chip until none is left; returns the final capture.
fn click_all(input: &str, ctx: &CaptureContext) -> Capture {
    let mut c = parse(input, ctx);
    for _ in 0..=input.len() {
        if c.chips.is_empty() {
            break;
        }
        let mut ignored = c.ignored.clone();
        ignored.extend(c.chips.iter().map(|chip| chip.span.clone()));
        c = parse_with_ignored(input, ctx, &ignored);
    }
    c
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    // R-3.7.13 R-3.7.11
    #[test]
    fn chips_are_ordered_disjoint_and_on_char_boundaries(input in input(), ctx in any_ctx()) {
        let c = parse(&input, &ctx);
        let mut last = 0;
        for chip in &c.chips {
            prop_assert!(chip.span.start >= last, "overlap or out of order: {:?}", c.chips);
            prop_assert!(chip.span.start < chip.span.end);
            prop_assert!(chip.span.end <= input.len());
            prop_assert!(input.is_char_boundary(chip.span.start));
            prop_assert!(input.is_char_boundary(chip.span.end));
            last = chip.span.end;
        }
    }

    // R-3.7.15: a project's name is never empty and never holds the `#` that named it.
    #[test]
    fn project_names_are_never_empty_and_hold_no_sign(input in input(), ctx in any_ctx()) {
        let c = parse(&input, &ctx);
        if let Some(p) = &c.project {
            prop_assert!(!p.name.is_empty());
            prop_assert!(!p.name.starts_with('#'), "{:?}", p.name);
            prop_assert!(!p.exists && p.key.is_none());
            let chip = c.chips.iter().find(|ch| ch.field == Field::Project);
            prop_assert!(chip.is_some_and(|ch| input[ch.span.clone()].starts_with('#')));
        }
    }

    // R-3.7.1 R-3.7.11
    #[test]
    fn title_and_chips_keep_all_the_text(input in input(), ctx in any_ctx()) {
        let c = parse(&input, &ctx);
        let mut outside = String::new();
        let mut pos = 0;
        for chip in &c.chips {
            outside.push_str(&input[pos..chip.span.start]);
            pos = chip.span.end;
        }
        outside.push_str(&input[pos..]);
        prop_assert_eq!(non_ws(&c.title), non_ws(&outside));
        prop_assert!(!c.title.starts_with(' ') && !c.title.ends_with(' ') && !c.title.contains("  "));
    }

    // R-3.7.11
    #[test]
    fn clicking_every_chip_gives_back_the_input(input in input(), ctx in any_ctx()) {
        let c = click_all(&input, &ctx);
        prop_assert!(c.chips.is_empty());
        prop_assert_eq!(c.title, input.split_whitespace().collect::<Vec<_>>().join(" "));
        prop_assert_eq!(c.due, None);
    }

    // R-3.7.14 R-3.7.15
    #[test]
    fn the_saved_line_escapes_exactly_the_words_it_must(input in prop_oneof![backtick_soup(), escape_soup(), input()]) {
        prop_assume!(!input.contains(['\n', '\r']));
        let words = title_words(&input, &[]);
        let mut escape = vec![false; words.len()];
        escape_tokens(&words, &mut escape);
        escape_tags(&words, &mut escape);
        // The words the line, with `escape`, reads as starting a token or a tag.
        let found = |escape: &[bool]| -> Vec<usize> {
            let (text, starts) = join_words(&words, escape);
            let line = format!("{LINE_PREFIX}{text}");
            let mut at: Vec<usize> = crate::format::parse_task_line(&line)
                .map_or_else(Vec::new, |l| l.tokens.iter().map(|t| t.span.start).collect());
            let note = crate::format::ParsedNote::parse(
                crate::paths::VaultPath::new("capture.md").unwrap(),
                format!("{line}\n"),
            );
            at.extend(note.tags.iter().map(|t| t.span.start));
            starts
                .iter()
                .enumerate()
                .filter(|(_, s)| at.contains(&(*s + LINE_PREFIX.len())))
                .map(|(k, _)| k)
                .collect()
        };
        // With the escapes, no word is a token or a tag: escaping again would change nothing,
        // so this is what finding them until nothing changed gave.
        prop_assert_eq!(found(&escape), Vec::<usize>::new(), "{:?} with {:?}", input, escape);
        // And each escape is needed: without it, its word is a token or a tag.
        for k in (0..words.len()).filter(|k| escape[*k]) {
            let mut fewer = escape.clone();
            fewer[k] = false;
            prop_assert!(found(&fewer).contains(&k), "{:?}: word {} escaped for nothing", input, k);
        }
    }

    // R-3.7.14 R-3.10.8
    #[test]
    fn a_saved_capture_reads_back_as_saved(input in prop_oneof![input(), backtick_soup()], ctx in any_ctx(), clicks in 0usize..4) {
        prop_assume!(!input.contains(['\n', '\r']));
        let mut c = parse(&input, &ctx);
        for _ in 0..clicks {
            c = c.without_chip(&input, &ctx, 0);
        }
        let task = c.to_new_task(&input);
        let line = crate::ops::new_task_line("", &task);
        prop_assert!(line.is_ok(), "{input:?}: {task:?} gives {line:?}");
        let line = line.unwrap();
        let back = crate::format::parse_task_line(line.trim_end_matches(['\n', '\r']));
        prop_assert!(back.is_some(), "{input:?} saved as {line:?}, which is no task line");
        let back = back.unwrap();
        let values = |key: &str| -> Vec<Option<String>> {
            back.tokens.iter().filter(|t| t.key == key).map(|t| t.value.clone()).collect()
        };
        // One value per single-valued field, and the recognised ones with their values.
        for (key, recognised) in [("start", &c.start), ("due", &c.due), ("every", &c.every), ("p", &c.p)] {
            let typed_twice = crate::format::parse_task_line(&format!("- [ ] {input}"))
                .is_some_and(|l| l.tokens.iter().filter(|t| t.key == key).count() > 1);
            prop_assert!(typed_twice || values(key).len() <= 1, "{input:?}: {key} twice in {line:?}");
            if let Some(v) = recognised {
                prop_assert_eq!(values(key), vec![Some(v.clone())], "{:?} in {:?}", input, line);
            }
        }
        // Every token typed outside the ignored spans and the chips is on the saved line.
        let ignored = super::merge_ranges(c.ignored.clone());
        let chips = super::merge_ranges(c.chips.iter().map(|ch| ch.span.clone()).collect());
        for t in &super::Typed::of(&input, &ignored).0 {
            if super::overlaps(&chips, t.span.start, t.span.end) {
                continue;
            }
            prop_assert!(
                back.tokens.iter().any(|b| b.key == t.key && b.value == t.value),
                "{input:?}: typed @{}({:?}) lost in {line:?}", t.key, t.value
            );
        }
        // Nothing else is a token on the saved line: each is typed outside the chips or a
        // recognised field, so no title text turns into one (review finding vault-core-capture#2).
        let typed: Vec<(String, Option<String>)> = super::Typed::of(&input, &ignored)
            .0
            .iter()
            .filter(|t| !super::overlaps(&chips, t.span.start, t.span.end))
            .map(|t| (t.key.clone(), t.value.clone()))
            .collect();
        let mut fields: Vec<(String, Option<String>)> = [("start", &c.start), ("due", &c.due), ("every", &c.every), ("p", &c.p)]
            .into_iter()
            .filter_map(|(k, v)| v.as_ref().map(|v| (k.to_owned(), Some(v.clone()))))
            .collect();
        fields.extend(c.remind.iter().map(|r| ("remind".to_owned(), Some(r.clone()))));
        fields.extend(c.assign.iter().map(|h| ("assign".to_owned(), Some(h.clone()))));
        for b in back.tokens.iter().filter(|b| b.key != "id") {
            let pair = (b.key.clone(), b.value.clone());
            prop_assert!(
                typed.contains(&pair) || fields.contains(&pair),
                "{input:?}: @{}({:?}) on {line:?} was neither typed nor recognised", b.key, b.value
            );
        }
        prop_assert_eq!(&back.title, &task.title, "{:?} saved as {:?}", input, line);
        // Capture never makes a tag (R-3.7.15).
        let note = crate::format::ParsedNote::parse(crate::paths::VaultPath::new("a.md").unwrap(), line.clone());
        prop_assert!(note.tags.is_empty(), "{:?} saved as {:?} with tags {:?}", input, line, note.tags);
    }

    // R-3.7.11
    #[test]
    fn chips_never_touch_ignored_spans(
        input in input(),
        ctx in any_ctx(),
        spans in prop::collection::vec((0usize..60, 0usize..8), 0..4),
    ) {
        let ignored: Vec<Range<usize>> = spans.iter().map(|(s, l)| *s..s + l).collect();
        let c = parse_with_ignored(&input, &ctx, &ignored);
        for chip in &c.chips {
            for r in ignored.iter().filter(|r| r.start < r.end) {
                prop_assert!(chip.span.end <= r.start || r.end <= chip.span.start);
            }
        }
    }

    // R-3.7.1
    #[test]
    fn values_are_in_the_vault_format(input in input(), ctx in any_ctx()) {
        let c = parse(&input, &ctx);
        for v in c.due.iter().chain(&c.remind) {
            prop_assert!(is_date_value(v), "bad date value {v:?}");
        }
        for v in &c.remind {
            prop_assert!(v.contains('T'), "a reminder has a time: {v:?}");
        }
        if let Some(v) = &c.start {
            prop_assert!(is_date_value(v) && !v.contains('T'), "bad start {v:?}");
        }
        if let Some(v) = &c.every {
            prop_assert!(is_every_rule(v), "bad rule {v:?}");
        }
        if let Some(p) = &c.p {
            prop_assert!(["high", "medium", "low"].contains(&p.as_str()));
        }
        for a in &c.assign {
            prop_assert!(!a.is_empty() && !a.contains(char::is_whitespace));
        }
    }

    // R-3.7.3 R-3.7.5
    #[test]
    fn relative_phrases_are_never_before_today(
        words in prop::collection::vec(prop::sample::select(&[
            "today", "tonight", "tomorrow", "monday", "friday", "sunday", "next", "week",
            "next monday", "next sunday", "in 0 days", "in 3 weeks", "in a month", "in 2 years",
            "at", "3pm", "9am", "noon", "15:00", "from", "starting", "remind me", "remind",
            "28 nov", "feb 29", "28/11", "11/28",
        ][..]), 1..6),
        ctx in any_ctx(),
    ) {
        let input = words.join(" ");
        let c = parse(&input, &ctx);
        let today = fmt_date(ctx.now.date());
        for v in c.due.iter().chain(&c.remind).chain(&c.start) {
            prop_assert!(v[..10] >= *today, "{input:?} gave {v} before {today}");
        }
    }
}

// R-3.7.14
#[test]
fn refused_tokens_each_hiding_the_next_save_in_linear_time() {
    // Review finding vault-core-capture (performance): each escape brought out one more refused
    // token, so finding the escapes again until nothing changed parsed this line once per token.
    let input = format!("Call {}", "@due(`) ` ".repeat(50_000));
    let task = to_new_task_within_5s(&input);
    assert_eq!(task.title.matches("\\@due").count(), 50_000);
    assert_eq!(task.tokens, vec![]);
}

/// Captures `input` as a new task with the en-GB grammar, failing if that takes 5 seconds.
fn to_new_task_within_5s(input: &str) -> NewTask {
    let ctx = ctx(Grammar::en_gb());
    let started = std::time::Instant::now();
    let task = parse(input, &ctx).to_new_task(input);
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "took {:?}",
        started.elapsed()
    );
    task
}

// R-3.7.14
#[test]
fn nested_refused_tokens_save_in_linear_time() {
    // Review finding vault-core-capture (performance): each refused token found was read on
    // through its value, and each nested one scanned on to its own `)`.
    let n = 50_000;
    let input = format!("Call {}{}", "@a(]] ".repeat(n), ") ".repeat(n));
    let task = to_new_task_within_5s(&input);
    assert_eq!(task.title.matches("\\@a(").count(), n);
    assert_eq!(task.tokens, vec![]);
}

#[test]
fn a_large_adversarial_input_parses_in_linear_time() {
    // Many literal regions and many quoted targets: each word is checked against the regions by
    // binary search, and each target finds its last word the same way.
    let ctx = ctx(Grammar::en_gb());
    let input = "`a` x >\"b\" ".repeat(50_000);
    let ignored: Vec<Range<usize>> = (0..20_000).map(|i| i * 40..i * 40 + 1).collect();
    let started = std::time::Instant::now();
    let c = parse_with_ignored(&input, &ctx, &ignored);
    assert_ne!(c.title, "");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "took {:?}",
        started.elapsed()
    );
}

proptest! {
    // The merged ranges answer exactly what the unmerged list would.
    #[test]
    fn overlaps_matches_a_linear_check(
        ranges in prop::collection::vec((0usize..60, 0usize..10), 0..20),
        start in 0usize..70,
        len in 1usize..10,
    ) {
        let ranges: Vec<Range<usize>> = ranges.into_iter().map(|(s, l)| s..s + l).filter(|r| r.start < r.end).collect();
        let end = start + len;
        let linear = ranges.iter().any(|r| r.start < end && start < r.end);
        prop_assert_eq!(super::overlaps(&super::merge_ranges(ranges), start, end), linear);
    }
}

/// `input` parsed with the British words and numeric dates in `order` (R-3.7.12).
fn in_order(order: DateOrder, input: &str) -> Capture {
    parse(input, &ctx(Grammar::en_gb().with_date_order(order)))
}

/// `d` written in `order` with `sep`, the year included or not, zero-padded or not, as a date
/// format setting writes it (a closing `.` after `.` without a year, as `3.4.` is written).
fn written(d: Date, order: DateOrder, sep: char, year: bool, pad: bool) -> String {
    let two = |n: i8| {
        if pad {
            format!("{n:02}")
        } else {
            n.to_string()
        }
    };
    let (day, month) = (two(d.day()), two(d.month()));
    if !year {
        let (a, b) = if order.day_first() {
            (day, month)
        } else {
            (month, day)
        };
        let close = if sep == '.' { "." } else { "" };
        return format!("{a}{sep}{b}{close}");
    }
    let y = d.year().to_string();
    match order {
        DateOrder::Dmy => format!("{day}{sep}{month}{sep}{y}"),
        DateOrder::Mdy => format!("{month}{sep}{day}{sep}{y}"),
        DateOrder::Ymd => format!("{y}{sep}{month}{sep}{day}"),
    }
}

// R-3.7.4, R-3.7.12: numeric dates follow the user's date format (product owner, 2026-11-27).
#[test]
fn numeric_dates_follow_the_date_order() {
    let due = |order, input: &str| in_order(order, input).due;
    for (order, input, expected) in [
        (DateOrder::Dmy, "Pay rent 3/4/2027", "2027-04-03"),
        (DateOrder::Mdy, "Pay rent 3/4/2027", "2027-03-04"),
        (DateOrder::Ymd, "Pay rent 2027/4/3", "2027-04-03"),
        (DateOrder::Dmy, "Pay rent 3.4.", "2027-04-03"),
        (DateOrder::Mdy, "Pay rent 3.4.", "2027-03-04"),
        (DateOrder::Ymd, "Pay rent 3.4.", "2027-03-04"),
        (DateOrder::Dmy, "Pay rent 03/04", "2027-04-03"),
        (DateOrder::Mdy, "Pay rent 03-04-2027", "2027-03-04"),
        (DateOrder::Dmy, "Pay rent 28.11.2026", "2026-11-28"),
        // An ISO date is unambiguous, in every order.
        (DateOrder::Dmy, "Pay rent 2026-04-03", "2026-04-03"),
        (DateOrder::Mdy, "Pay rent 2026-04-03", "2026-04-03"),
    ] {
        assert_eq!(
            due(order, input).as_deref(),
            Some(expected),
            "{order:?} {input}"
        );
    }
    // Fractions, numbers and ranges stay text.
    for input in [
        "Add 1/2 cup",
        "Weigh 3.4 kg",
        "Read pages 10-12",
        "Pay 3/4/27",
    ] {
        for order in DateOrder::ALL {
            let c = in_order(order, input);
            assert_eq!(c.due, None, "{order:?} {input}");
            assert_eq!(c.title, input, "{order:?} {input}");
        }
    }
    // The title loses the date, its closing dot included.
    assert_eq!(in_order(DateOrder::Dmy, "Pay rent 3.4.").title, "Pay rent");
    // Without an order, the locale's grammar reads it as before: `/` only.
    assert_eq!(gb("Pay rent 3.4.").due, None);
    assert_eq!(us("Pay rent 03/04").due.as_deref(), Some("2027-03-04"));
    assert_eq!(
        Grammar::en_us()
            .with_date_order(DateOrder::Dmy)
            .date_order(),
        DateOrder::Dmy
    );
}

// R-3.7.12: the order's wire form.
#[test]
fn date_order_wire_form() {
    for (order, wire) in [
        (DateOrder::Dmy, "dmy"),
        (DateOrder::Mdy, "mdy"),
        (DateOrder::Ymd, "ymd"),
    ] {
        assert_eq!(serde_json::to_value(order).unwrap(), wire);
        assert_eq!(
            serde_json::from_value::<DateOrder>(wire.into()).unwrap(),
            order
        );
    }
    assert!(serde_json::from_value::<DateOrder>("ydm".into()).is_err());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    // R-3.7.4, R-3.7.12: every date written in an order, with any separator, padded or not,
    // reads back as that date in that order; without its year, as its next occurrence.
    #[test]
    fn a_date_written_in_an_order_reads_back(
        days in 0_i64..(366 * 80),
        order in prop::sample::select(DateOrder::ALL.to_vec()),
        sep in prop::sample::select(vec!['/', '.', '-']),
        pad: bool,
    ) {
        let d = date(2000, 1, 1).checked_add(jiff::Span::new().days(days)).unwrap();
        let text = format!("Pay rent {}", written(d, order, sep, true, pad));
        let c = in_order(order, &text);
        prop_assert_eq!(c.due, Some(d.to_string()), "{}", text);
        prop_assert_eq!(c.title, "Pay rent");
        // Without the year (where the form has a yearless spelling): the next such day.
        let yearless = written(d, order, sep, false, pad);
        let next = (0..=8)
            .filter_map(|n| date(2026 + n, d.month(), 1).with().day(d.day()).build().ok())
            .find(|x| *x >= now().date());
        let reads = in_order(order, &format!("Pay rent {yearless}")).due;
        let has_form = match sep {
            '/' => pad || d.day() >= 10 || d.month() >= 10,
            '.' => true,
            _ => false,
        };
        if has_form {
            prop_assert_eq!(reads, next.map(|x| x.to_string()), "{}", yearless);
        } else {
            prop_assert_eq!(reads, None, "{}", yearless);
        }
    }
}

/// A handle quick capture assigns (R-3.7.9): a person's, or an agent's as `agent:<name>`, never a
/// token key of the format.
fn a_handle() -> impl Strategy<Value = String> {
    (
        "[A-Za-z0-9]([A-Za-z0-9_.-]{0,14}[A-Za-z0-9])?",
        // An agent's prefix, in any letter case (R-3.10.33), or none.
        proptest::option::of("[aA][gG][eE][nN][tT]"),
    )
        .prop_filter("a token key is no handle", |(name, agent)| {
            agent.is_some()
                || !crate::model::KnownKey::ALL
                    .iter()
                    .any(|k| k.as_str().eq_ignore_ascii_case(name))
        })
        .prop_map(|(name, agent)| match agent {
            Some(prefix) => format!("{prefix}:{name}"),
            None => name,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    // R-3.7.9: any valid handle, an agent's or a person's, assigns, wherever it stands among
    // plain words, and the title never keeps the `@handle` that assigned.
    #[test]
    fn any_handle_assigns_and_leaves_the_title(
        handle in a_handle(),
        before in prop::collection::vec(prop::sample::select(&["Draft", "the", "shortlist", "x"][..]), 1..4),
        after in prop::collection::vec(prop::sample::select(&["now", "please", "a"][..]), 0..3),
        punct in prop::sample::select(&["", ",", ".", ":", "!"][..]),
        ctx in any_ctx(),
    ) {
        let input = format!("{} @{handle}{punct} {}", before.join(" "), after.join(" "));
        let c = parse(&input, &ctx);
        prop_assert_eq!(&c.assign, &vec![handle.clone()], "{}", input);
        prop_assert!(
            !c.title.split_whitespace().any(|w| w.trim_end_matches([',', '.', ':', '!']) == format!("@{handle}")),
            "{} kept in {:?}", handle, c.title
        );
    }

    // R-3.7.9: whatever the input, no assignee is left in the title as `@<handle>`, outside
    // the text R-3.7.2 keeps literal (an unclosed `[[Note @sam` is link text, never parsed:
    // regression seed `@sam [[Note @sam `).
    #[test]
    fn the_title_never_keeps_an_assign_token(input in input(), ctx in any_ctx()) {
        let c = parse(&input, &ctx);
        let mut parsed = c.title.clone();
        for r in super::literal_regions(&c.title).into_iter().rev() {
            parsed.replace_range(r, " ");
        }
        for a in &c.assign {
            let token = format!("@{a}");
            prop_assert!(
                !parsed.split_whitespace().any(|w| w.trim_end_matches([',', '.', ';', ':', '!', '?']) == token),
                "{:?} kept in {:?} from {:?}", token, c.title, input
            );
        }
    }
}

// R-3.7.7 (docs/proposals/recurrence-phrases.md): repeat words, each the rule of "every …".
#[test]
fn repeat_words() {
    table(&[
        (
            "Water plants daily",
            "Water plants",
            &["due=2026-11-25", "every=day"],
        ),
        (
            "Review backups weekly",
            "Review backups",
            &["due=2026-11-25", "every=1w"],
        ),
        (
            "Pay rent monthly",
            "Pay rent",
            &["due=2026-11-25", "every=1m"],
        ),
        (
            "Pay VAT quarterly",
            "Pay VAT",
            &["due=2026-11-25", "every=3m"],
        ),
        (
            "Renew domain yearly",
            "Renew domain",
            &["due=2026-11-25", "every=1y"],
        ),
        (
            "Renew domain annually",
            "Renew domain",
            &["due=2026-11-25", "every=1y"],
        ),
        (
            "Pay rent Monthly.",
            "Pay rent.",
            &["due=2026-11-25", "every=1m"],
        ),
        (
            "Pay rent monthly!",
            "Pay rent",
            &["due=2026-11-25", "every=1m!"],
        ),
        (
            "Haircut monthly from completion",
            "Haircut",
            &["due=2026-11-25", "every=1m!"],
        ),
        (
            "Pay rent monthly p1",
            "Pay rent",
            &["due=2026-11-25", "every=1m", "p=high"],
        ),
        (
            "Pay rent monthly @sam",
            "Pay rent",
            &["due=2026-11-25", "every=1m", "assign=sam"],
        ),
        (
            "Report weekly @p(high)",
            "Report @p(high)",
            &["due=2026-11-25", "every=1w"],
        ),
        // R-3.7.2: a repeat word before title text is an adjective there, so it stays text.
        ("Write weekly report", "Write weekly report", &[]),
        ("Daily standup", "Daily standup", &[]),
        (
            "Quarterly review tomorrow",
            "Quarterly review",
            &["due=2026-11-26"],
        ),
        // The first rule wins (R-3.7.10).
        (
            "Sync weekly every monday",
            "Sync every monday",
            &["due=2026-11-25", "every=1w"],
        ),
    ]);
    // en-GB's own word.
    assert_eq!(gb("Water plants fortnightly").every.as_deref(), Some("2w"));
    assert_eq!(gb("Water plants fortnightly").title, "Water plants");
    assert_eq!(us("Water plants fortnightly").every, None);
    assert_eq!(
        us("Water plants fortnightly").title,
        "Water plants fortnightly"
    );
}

// R-3.7.7 R-3.7.8 R-3.7.5 (docs/proposals/recurrence-phrases.md): positions in the period, and
// the first due date: today is Wednesday 2026-11-25, 10:00, the week starts on Monday.
#[test]
fn positions_in_the_period() {
    table(&[
        (
            "Pay rent monthly on the last day",
            "Pay rent",
            &["due=2026-11-30", "every=month on last"],
        ),
        (
            "Pay rent monthly last day of the month",
            "Pay rent",
            &["due=2026-11-30", "every=month on last"],
        ),
        (
            "Pay rent every month on the last day",
            "Pay rent",
            &["due=2026-11-30", "every=month on last"],
        ),
        (
            "Pay rent monthly on the first day",
            "Pay rent",
            &["due=2026-12-01", "every=month on 1"],
        ),
        (
            "Pay rent monthly on the 15th",
            "Pay rent",
            &["due=2026-12-15", "every=month on 15"],
        ),
        (
            "Pay rent every 2 months on the 15th",
            "Pay rent",
            &["due=2026-12-15", "every=2m on 15"],
        ),
        (
            "Invoice monthly on the first monday",
            "Invoice",
            &["due=2026-12-07", "every=month on first monday"],
        ),
        (
            "Invoice monthly on the 2nd tuesday of the month",
            "Invoice",
            &["due=2026-12-08", "every=month on second tuesday"],
        ),
        (
            "Team lunch every month on the last friday",
            "Team lunch",
            &["due=2026-11-27", "every=month on last friday"],
        ),
        (
            "Pay VAT quarterly on the last day of the quarter",
            "Pay VAT",
            &["due=2026-11-30", "every=3m on last"],
        ),
        (
            "Backup weekly on the first day",
            "Backup",
            &["due=2026-11-30", "every=monday"],
        ),
        (
            "Backup weekly on the last day of the week",
            "Backup",
            &["due=2026-11-29", "every=sunday"],
        ),
        (
            "Accounts yearly on the last day",
            "Accounts",
            &["due=2026-12-31", "every=year on 12-31"],
        ),
        (
            "Plan annually on the first day of the year",
            "Plan",
            &["due=2027-01-01", "every=year on 01-01"],
        ),
        // A position away from its rule places it, as its own chip.
        (
            "Team lunch on the last friday of the month monthly",
            "Team lunch",
            &["due=2026-11-27", "every=month on last friday"],
        ),
    ]);
}

// R-3.7.2 R-3.7.4 (review finding vault-core-capture#1): "on <day>" followed by a month is a
// date phrase, never a position, so the due date stays read and nothing is left in the title.
#[test]
fn a_date_after_a_rule_is_no_position() {
    table(&[
        (
            "Gym every week on 1 dec",
            "Gym",
            &["due=2026-12-01", "every=1w"],
        ),
        (
            "Gym weekly on 1 dec",
            "Gym",
            &["due=2026-12-01", "every=1w"],
        ),
        (
            "Sync every monday on 28 nov",
            "Sync",
            &["due=2026-11-28", "every=monday"],
        ),
        // As without "on": the date is kept as typed.
        (
            "Sync every monday 28 nov",
            "Sync",
            &["due=2026-11-28", "every=monday"],
        ),
        (
            "Rent monthly on 5 jan",
            "Rent",
            &["due=2027-01-05", "every=1m"],
        ),
        (
            "Rent every month on 5 jan",
            "Rent",
            &["due=2027-01-05", "every=1m"],
        ),
    ]);
}

// R-3.7.7 R-3.7.2 (docs/proposals/recurrence-phrases.md): positions that do not place a rule.
#[test]
fn positions_that_do_not_fit_stay_text() {
    table(&[
        // A position that does not fit the rule or its period stays text.
        (
            "Pay rent monthly on the last day of the week",
            "Pay rent on the last day of the week",
            &["due=2026-11-25", "every=1m"],
        ),
        (
            "Gym weekly on the first monday",
            "Gym on the first monday",
            &["due=2026-11-25", "every=1w"],
        ),
        (
            "Gym every 2 weeks on the first day",
            "Gym on the first day",
            &["due=2026-11-25", "every=2w"],
        ),
        (
            "Gym every monday on the last day",
            "Gym on the last day",
            &["due=2026-11-30", "every=monday"],
        ),
        // No position at all: "monthly" is then before title text, and stays text.
        (
            "Pay rent monthly on the fifth monday",
            "Pay rent monthly on the fifth",
            &["due=2026-11-30"],
        ),
        (
            "Pay rent monthly on the third day",
            "Pay rent monthly on the third day",
            &[],
        ),
        // A repeat word with its position is a repeat before title text too.
        (
            "Monthly on the last day pay rent",
            "pay rent",
            &["due=2026-11-30", "every=month on last"],
        ),
        // Away from its rule a position needs its "on" or its period: "the first day" in a
        // title stays text.
        (
            "Prepare the first day of school weekly",
            "Prepare the first day of school",
            &["due=2026-11-25", "every=1w"],
        ),
        // Without a rule, positions are not read: "monday" is a date, as before.
        (
            "Meet on the first monday",
            "Meet on the first",
            &["due=2026-11-30"],
        ),
        (
            "Plan the last day of the month",
            "Plan the last day of the month",
            &[],
        ),
    ]);
}

// R-3.7.5 (docs/proposals/recurrence-phrases.md): a lone time and a first due date.
#[test]
fn a_lone_time_joins_a_first_due_date() {
    table(&[
        // A lone time joins a first due date; found from today, it moves to the rule's next
        // day once the time has passed (now is 10:00).
        (
            "Pay rent monthly on the last day 9am",
            "Pay rent",
            &["due=2026-11-30T09:00", "every=month on last"],
        ),
        (
            "Report monthly on the 25th 9am",
            "Report",
            &["due=2026-12-25T09:00", "every=month on 25"],
        ),
        (
            "Report every 3 months on the 25th 9am",
            "Report",
            &["due=2026-12-25T09:00", "every=3m on 25"],
        ),
        (
            "Report monthly on the 25th 11am",
            "Report",
            &["due=2026-11-25T11:00", "every=month on 25"],
        ),
        // A rule without a position gets its first due date from today too, and the time joins
        // it (R-3.7.5, R-3.7.8; product owner 2026-12-04).
        (
            "Stand-up daily 9am",
            "Stand-up",
            &["due=2026-11-26T09:00", "every=day"],
        ),
    ]);
}

// R-3.7.8 (docs/proposals/recurrence-phrases.md): with a repeat, "starting <date>" is the first
// due date, the first day the rule falls on from that date; without one it stays the start.
#[test]
fn starting_is_the_first_due_date_of_a_repeat() {
    table(&[
        (
            "Pay rent quarterly on the last day starting 30th of Jan",
            "Pay rent",
            &["due=2027-01-31", "every=3m on last"],
        ),
        (
            "Pay rent monthly starting 30 jan",
            "Pay rent",
            &["due=2027-01-30", "every=1m"],
        ),
        (
            "Pay rent every month from 1 dec",
            "Pay rent",
            &["due=2026-12-01", "every=1m"],
        ),
        (
            "Sync every monday starting 1 dec",
            "Sync",
            &["due=2026-12-07", "every=monday"],
        ),
        (
            "Pay VAT quarterly first day of the month starting 30th of Jan",
            "Pay VAT",
            &["due=2027-02-01", "every=3m on 1"],
        ),
        (
            "Pay VAT quarterly on the last day of the quarter starting 30 jan",
            "Pay VAT",
            &["due=2027-01-31", "every=3m on last"],
        ),
        (
            "Backup weekly on the last day starting 1 dec",
            "Backup",
            &["due=2026-12-06", "every=sunday"],
        ),
        // A time joins the first due date.
        (
            "Pay rent monthly starting 30 jan 9am",
            "Pay rent",
            &["due=2027-01-30T09:00", "every=1m"],
        ),
        // A typed rule counts as the repeat.
        (
            "Rent @every(month on last) starting 30 jan",
            "Rent @every(month on last)",
            &["due=2027-01-31"],
        ),
        // With a due date as well, "starting" stays the start.
        (
            "Rent monthly starting 30 jan due 5 feb",
            "Rent",
            &["due=2027-02-05", "start=2027-01-30", "every=1m"],
        ),
        (
            "Rent @due(2027-02-05) monthly starting 30 jan",
            "Rent @due(2027-02-05)",
            &["start=2027-01-30", "every=1m"],
        ),
        // Without a repeat it is the start date (R-3.7.8 unchanged).
        (
            "Draft talk starting 30 jan",
            "Draft talk",
            &["start=2027-01-30"],
        ),
    ]);
    // The start phrase's chip is a due chip.
    let input = "Pay rent monthly starting 30 jan";
    let c = gb(input);
    assert_eq!(
        chip_words(input, &c),
        vec![("monthly", Field::Every), ("starting 30 jan", Field::Due)]
    );
}

// R-3.7.7: the week's first and last day follow the vault's `week_start`.
#[test]
fn week_positions_follow_the_week_start() {
    let sunday = CaptureContext::new(now(), Weekday::Sunday, Grammar::en_gb());
    let c = parse("Backup weekly on the first day", &sunday);
    assert_eq!(c.every.as_deref(), Some("sunday"));
    assert_eq!(c.due.as_deref(), Some("2026-11-29"));
    let c = parse("Backup weekly on the last day of the week", &sunday);
    assert_eq!(c.every.as_deref(), Some("saturday"));
    assert_eq!(c.due.as_deref(), Some("2026-11-28"));
}

// R-3.7.7 R-3.7.11: a position away from its rule is its own chip; turning it back leaves the
// rule without it.
#[test]
fn a_position_away_from_its_rule_is_a_chip_of_its_own() {
    let ctx = ctx(Grammar::en_gb());
    let input = "Pay rent on the last day monthly";
    let c = parse(input, &ctx);
    assert_eq!(
        chip_words(input, &c),
        vec![("on the last day", Field::Every), ("monthly", Field::Every)]
    );
    let back = c.without_chip(input, &ctx, 0);
    assert_eq!(back.title, "Pay rent on the last day");
    assert_eq!(back.every.as_deref(), Some("1m"));
    // Every repeat gets a first due date from today, placed or not (product owner 2026-12-04).
    assert_eq!(back.due.as_deref(), Some("2026-11-25"));
}

/// The parts of "pay rent monthly on the last day starting 30 jan", for the word-order tests.
const ORDER_PARTS: [&str; 4] = ["pay rent", "monthly", "on the last day", "starting 30 jan"];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    // R-3.7.7 R-3.7.8 (docs/proposals/recurrence-phrases.md): rule, position and "starting" are
    // read in any order, before or after the title. A repeat word right before title text is
    // that text's adjective (R-3.7.2), so those orders use "every month".
    #[test]
    fn phrases_are_read_in_any_order(
        order in Just((0..4).collect::<Vec<usize>>()).prop_shuffle(),
        quarterly in any::<bool>(),
        ctx in any_english_ctx(),
    ) {
        let parts: Vec<&str> = order.iter().map(|i| ORDER_PARTS[*i]).collect();
        // "monthly" right before the title, its position not after it.
        let before_title = parts.windows(2).any(|w| w[0] == "monthly" && w[1] == "pay rent");
        let (word, rule) = match (quarterly, before_title) {
            (false, false) => ("monthly", "month on last"),
            (false, true) => ("every month", "month on last"),
            (true, false) => ("quarterly", "3m on last"),
            (true, true) => ("every 3 months", "3m on last"),
        };
        let input = parts.join(" ").replace("monthly", word);
        let c = parse(&input, &ctx);
        prop_assert_eq!(&c.title, "pay rent", "{}", input);
        prop_assert_eq!(c.every.as_deref(), Some(rule), "{}", input);
        prop_assert_eq!(c.due.as_deref(), Some("2027-01-31"), "{}", input);
        prop_assert_eq!(c.start, None, "{}", input);
    }
}

/// A context on 2026-11-25 in either English grammar, with any week start.
fn any_english_ctx() -> impl Strategy<Value = CaptureContext> {
    (any::<bool>(), 0i8..7).prop_map(|(gb, start)| {
        CaptureContext::new(
            now(),
            Weekday::from_monday_zero_offset(start).unwrap(),
            if gb {
                Grammar::en_gb()
            } else {
                Grammar::en_us()
            },
        )
    })
}

// R-3.7.8: only a repeat's first due date found from today gives way to the list's default.
#[test]
fn a_first_due_date_from_today_is_marked_as_one() {
    for (input, from_today) in [
        ("Sync every monday", true),
        ("Water plants daily", true),
        ("Pay rent monthly on the last day", true),
        // A time joins the date found from today; the list's day still replaces that date.
        ("Stand-up every day 9am", true),
        ("Sync every monday starting friday", false),
        ("Sync every monday tomorrow", false),
        ("Call tomorrow", false),
        ("Water plants daily @start(2026-12-10)", false),
        ("Gym @every(friday)", true),
        ("Gym @every(friday) @due(2026-12-01)", false),
    ] {
        assert_eq!(gb(input).due_from_today, from_today, "{input}");
    }
}

// R-3.7.15 R-3.7.14; docs/proposals/open-vaults-and-unknown-projects.md
#[test]
fn a_typed_project_token_names_the_project_and_keeps_a_hash_name_as_text() {
    // The token's value is the project, looked up by the session as a key; it is no chip.
    let input = "Call Bob @project(acme)";
    let c = gb(input);
    assert_eq!(
        c.project,
        Some(CaptureProject {
            name: "acme".into(),
            key: None,
            exists: false,
            token: true,
        })
    );
    assert!(c.chips.iter().all(|chip| chip.field != Field::Project));
    let task = c.to_new_task(input);
    assert_eq!(task.title, "Call Bob");
    assert_eq!(
        task.tokens,
        [("project".to_owned(), Some("acme".to_owned()))]
    );
    // A `#Name` with a typed token is a phrase for a field the token sets: it stays text, saved
    // escaped, so it is no tag (R-3.7.14), whichever comes first.
    for input in [
        "Call #Website @project(acme)",
        "Call @project(acme) #Website",
    ] {
        let c = gb(input);
        assert_eq!(c.project.as_ref().map(|p| p.token), Some(true), "{input}");
        assert!(c.chips.is_empty(), "{input}");
        assert!(c.to_new_task(input).title.contains("\\#Website"), "{input}");
    }
    // The first typed token is the one read; a flag is a token with no key.
    let c = gb("x @project(a) @project(b)");
    assert_eq!(c.project.map(|p| p.name), Some("a".into()));
    // A token with no value names no project and stays title text, escaped on save (assumed
    // 2026-12-27, not confirmed; review vault-core-capture#2, which replaced the empty-named
    // project this expected before: it could only be dropped).
    for input in ["x @project", "x @project()", "x @project( )"] {
        let c = gb(input);
        assert_eq!(c.project, None, "{input}");
        let saved = c.to_new_task(input);
        assert!(
            !saved.tokens.iter().any(|(k, _)| k == "project"),
            "{input}: {saved:?}"
        );
        assert!(saved.title.contains("\\@project"), "{input}: {saved:?}");
    }
    // A token turned back into text names nothing.
    let c = parse_with_ignored(
        "x @project(a)",
        &ctx(Grammar::en_gb()),
        std::slice::from_ref(&(2..13)),
    );
    assert_eq!(c.project, None);
}

// R-3.7.15; docs/proposals/open-vaults-and-unknown-projects.md (a title edit)
#[test]
fn project_phrases_reads_every_hash_name_of_a_title_and_removes_one_as_a_chip() {
    let title = "Fix #bug in `#code` and [[Spec#part]], then #\"Web  Site\", #Work. C# #";
    let phrases = project_phrases(title);
    let names: Vec<&str> = phrases.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["bug", "Web Site", "Work"]);
    for p in &phrases {
        assert!(title[p.span.clone()].starts_with('#'));
    }
    // Only the phrase goes: the rest keeps its bytes, the quoted phrase's two spaces included
    // (R-3.1.25: bytes outside an edit are copied unchanged; review vault-core-capture#1).
    assert_eq!(
        phrases[2].removed_from(title),
        "Fix #bug in `#code` and [[Spec#part]], then #\"Web  Site\",. C# #"
    );
    let code = "Run `ls  -la` #Ops  now";
    assert_eq!(
        project_phrases(code)[0].removed_from(code),
        "Run `ls  -la` now"
    );
    let first = "#Ops  run   it";
    assert_eq!(project_phrases(first)[0].removed_from(first), "run   it");
    assert_eq!(project_phrases("Plain title"), Vec::new());
    let work = &project_phrases("Call #Work, now")[0];
    assert_eq!(work.removed_from("Call #Work, now"), "Call, now");
}

proptest! {
    // R-3.7.13: reading a title's phrases never panics, and each span is a `#` phrase of it.
    #[test]
    fn project_phrases_never_panics(title in "[ a-z#\"`\\[\\]é,.]{0,40}") {
        for p in project_phrases(&title) {
            prop_assert!(title.is_char_boundary(p.span.start));
            prop_assert!(title.is_char_boundary(p.span.end));
            prop_assert!(title[p.span.clone()].starts_with('#'));
            prop_assert!(!p.name.is_empty());
            // Only the phrase and the whitespace around it go (R-3.1.25).
            let removed = p.removed_from(&title);
            let before = title[..p.span.start].trim_end();
            let after = title[p.span.end..].trim_start();
            prop_assert!(removed.starts_with(before), "{removed:?}");
            prop_assert!(removed.ends_with(after), "{removed:?}");
            prop_assert!(removed.len() <= before.len() + after.len() + 1);
        }
    }
}
