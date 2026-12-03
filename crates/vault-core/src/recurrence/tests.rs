// SPDX-License-Identifier: AGPL-3.0-or-later
//! Recurrence tests. Each test names the `docs/SPEC.md` 3.1 rules it pins.

use jiff::civil::{Date, date};
use proptest::prelude::*;

use super::*;

const UTC: TimeZone = TimeZone::UTC;

fn r(s: &str) -> Rule {
    s.parse().unwrap()
}

fn d(s: &str) -> Date {
    s.parse().unwrap()
}

#[test]
fn r_3_1_32_parses_every_form() {
    // R-3.1.32
    assert_eq!(r("day").repeat, Repeat::Day);
    assert_eq!(r("weekday").repeat, Repeat::Weekday);
    assert_eq!(r("monday").repeat, Repeat::Weekdays(vec![Weekday::Monday]));
    assert_eq!(
        r("Friday, mon,FRI").repeat,
        Repeat::Weekdays(vec![Weekday::Monday, Weekday::Friday])
    );
    assert_eq!(
        r("2w").repeat,
        Repeat::Interval {
            n: 2,
            unit: Unit::Week
        }
    );
    assert_eq!(
        r("3d").repeat,
        Repeat::Interval {
            n: 3,
            unit: Unit::Day
        }
    );
    assert_eq!(
        r("1m").repeat,
        Repeat::Interval {
            n: 1,
            unit: Unit::Month
        }
    );
    assert_eq!(
        r(" 10 y ").repeat,
        Repeat::Interval {
            n: 10,
            unit: Unit::Year
        }
    );
    assert_eq!(r("month on 1").repeat, Repeat::MonthOn(1));
    assert_eq!(r("Month  On 31").repeat, Repeat::MonthOn(31));
    assert_eq!(
        r("year on 02-29").repeat,
        Repeat::YearOn { month: 2, day: 29 }
    );
    let bang = r("2w!");
    assert!(bang.from_completion);
    assert!(r("monday !").from_completion);
    assert!(!r("2w").from_completion);
}

#[test]
fn r_3_1_32_rejects_other_rules() {
    // R-3.1.32
    for bad in [
        "",
        "!",
        "0d",
        "2x",
        "w",
        "-1d",
        "99999d",
        "month on 0",
        "month on 32",
        "month on",
        "year on 2-29",
        "year on 02-30",
        "year on 13-01",
        "year on 0101",
        "mondays",
        "monday,",
        "every monday",
        "2w!!",
        "month 1",
        "year on 04-31",
    ] {
        let e = bad.parse::<Rule>().unwrap_err();
        assert!(e.to_string().contains("recurrence"), "{bad}");
    }
}

#[test]
fn r_3_1_32_canonical_text_round_trips() {
    // R-3.1.32
    for (input, canonical) in [
        ("Monday,FRI", "monday,friday"),
        (" 2W! ", "2w!"),
        ("month on 5", "month on 5"),
        ("year on 03-14", "year on 03-14"),
        ("weekday", "weekday"),
        ("day!", "day!"),
        ("1d", "1d"),
        ("1m", "1m"),
        ("1y", "1y"),
        (
            "sun,sat,thu,wed,tue",
            "tuesday,wednesday,thursday,saturday,sunday",
        ),
    ] {
        let rule = r(input);
        assert_eq!(rule.to_string(), canonical);
        assert_eq!(r(canonical), rule);
    }
    let json = serde_json::to_string(&r("2w!")).unwrap();
    assert_eq!(json, "\"2w!\"");
    assert_eq!(serde_json::from_str::<Rule>(&json).unwrap(), r("2w!"));
    assert!(serde_json::from_str::<Rule>("\"nope\"").is_err());
}

#[test]
fn r_3_1_33_next_due_counts_from_due_or_completion() {
    // R-3.1.33
    let due = Some(DateValue::Date(d("2026-11-23")));
    let done = d("2026-11-25");
    assert_eq!(
        next_due(&r("1w"), due, done, &UTC),
        DateValue::Date(d("2026-11-30"))
    );
    assert_eq!(
        next_due(&r("1w!"), due, done, &UTC),
        DateValue::Date(d("2026-12-02"))
    );
    assert_eq!(
        next_due(&r("1w"), None, done, &UTC),
        DateValue::Date(d("2026-12-02"))
    );
    // 01's example: weekly on Monday, completed Tuesday 24 November, no due date.
    assert_eq!(
        next_due(&r("monday"), None, d("2026-11-24"), &UTC),
        DateValue::Date(d("2026-11-30"))
    );
    // An overdue task keeps its schedule: the next date may still be in the past.
    let old = Some(DateValue::Date(d("2026-01-05")));
    assert_eq!(
        next_due(&r("1w"), old, done, &UTC),
        DateValue::Date(d("2026-01-12"))
    );
    // Time and offset are kept.
    let timed: DateValue = "2026-11-23T09:30".parse().unwrap();
    assert_eq!(
        next_due(&r("day"), Some(timed), done, &UTC).to_string(),
        "2026-11-24T09:30"
    );
    assert_eq!(
        next_due(&r("day!"), Some(timed), done, &UTC).to_string(),
        "2026-11-26T09:30"
    );
    // An offset time is an instant: its next one is written in UTC (R-3.1.62,
    // docs/decisions/2026-11-27-task-times-are-stored-in-utc-and-shown-in-the-viewer-s-zone.md).
    let fixed: DateValue = "2026-11-23T09:30+01:00".parse().unwrap();
    assert_eq!(
        next_due(&r("2d"), Some(fixed), done, &UTC).to_string(),
        "2026-11-25T08:30Z"
    );
}

#[test]
fn r_3_1_62_a_weekly_time_keeps_its_local_time_across_dst() {
    // R-3.1.62, R-3.1.47: a weekly 09:00 task in Berlin, completed across the change to
    // summer time (29 March 2026) and back (25 October 2026), stays at 09:00 local.
    let berlin = TimeZone::get("Europe/Berlin").unwrap();
    let winter: DateValue = "2026-03-23T08:00Z".parse().unwrap(); // Monday 09:00 CET
    let next = next_due(&r("1w"), Some(winter), d("2026-03-23"), &berlin);
    assert_eq!(next.to_string(), "2026-03-30T07:00Z"); // Monday 09:00 CEST
    assert_eq!(next.local(&berlin).1, Some(jiff::civil::time(9, 0, 0, 0)));
    let summer: DateValue = "2026-10-19T07:00Z".parse().unwrap(); // Monday 09:00 CEST
    let next = next_due(&r("monday"), Some(summer), d("2026-10-19"), &berlin);
    assert_eq!(next.to_string(), "2026-10-26T08:00Z"); // Monday 09:00 CET
    // The completer's zone decides the day: 23:30Z on Sunday is Monday 00:30 in Berlin.
    let late: DateValue = "2026-11-22T23:30Z".parse().unwrap();
    assert_eq!(
        next_due(&r("monday"), Some(late), d("2026-11-23"), &berlin).to_string(),
        "2026-11-29T23:30Z"
    );
    assert_eq!(
        next_due(&r("monday"), Some(late), d("2026-11-23"), &UTC).to_string(),
        "2026-11-23T23:30Z"
    );
    // A floating time stays floating, at its written time.
    let floating: DateValue = "2026-03-23T09:00".parse().unwrap();
    assert_eq!(
        next_due(&r("1w"), Some(floating), d("2026-03-23"), &berlin).to_string(),
        "2026-03-30T09:00"
    );
}

#[test]
fn r_3_1_33_weekday_rules() {
    // R-3.1.33
    // 2026-11-27 is a Friday.
    assert_eq!(
        next_after(&r("weekday").repeat, d("2026-11-27")),
        d("2026-11-30")
    );
    assert_eq!(
        next_after(&r("weekday").repeat, d("2026-11-25")),
        d("2026-11-26")
    );
    assert_eq!(
        next_after(&r("day").repeat, d("2026-12-31")),
        d("2027-01-01")
    );
    assert_eq!(
        next_after(&r("mon,thu").repeat, d("2026-11-26")),
        d("2026-11-30")
    );
    assert_eq!(
        next_after(&r("monday").repeat, d("2026-11-30")),
        d("2026-12-07")
    );
    assert_eq!(
        next_after(&Repeat::Weekdays(vec![]), d("2026-11-30")),
        d("2026-12-07")
    );
}

#[test]
fn r_3_1_34_month_end_clamping() {
    // R-3.1.34
    assert_eq!(
        next_after(&r("1m").repeat, d("2026-01-31")),
        d("2026-02-28")
    );
    assert_eq!(
        next_after(&r("1m").repeat, d("2028-01-31")),
        d("2028-02-29")
    );
    assert_eq!(
        next_after(&r("1m").repeat, d("2026-02-28")),
        d("2026-03-28")
    );
    assert_eq!(
        next_after(&r("13m").repeat, d("2026-12-15")),
        d("2028-01-15")
    );
    assert_eq!(
        next_after(&r("1y").repeat, d("2028-02-29")),
        d("2029-02-28")
    );
    assert_eq!(
        next_after(&r("month on 31").repeat, d("2026-01-31")),
        d("2026-02-28")
    );
    assert_eq!(
        next_after(&r("month on 31").repeat, d("2026-02-28")),
        d("2026-03-31")
    );
    assert_eq!(
        next_after(&r("month on 15").repeat, d("2026-11-10")),
        d("2026-11-15")
    );
    assert_eq!(
        next_after(&r("month on 15").repeat, d("2026-12-15")),
        d("2027-01-15")
    );
    assert_eq!(
        next_after(&r("year on 02-29").repeat, d("2026-03-01")),
        d("2027-02-28")
    );
    assert_eq!(
        next_after(&r("year on 02-29").repeat, d("2027-12-01")),
        d("2028-02-29")
    );
    assert_eq!(
        next_after(&r("year on 03-14").repeat, d("2026-03-13")),
        d("2026-03-14")
    );
}

#[test]
fn r_3_1_35_shift_and_days_between() {
    // R-3.1.35
    assert_eq!(days_between(d("2026-11-23"), d("2026-11-30")), 7);
    assert_eq!(days_between(d("2026-11-30"), d("2026-11-23")), -7);
    for s in ["2026-11-23", "2026-11-23T08:00", "2026-11-23T08:00Z"] {
        let v: DateValue = s.parse().unwrap();
        assert_eq!(shift(v, 7, &UTC).date(), d("2026-11-30"));
        assert_eq!(shift(v, 7, &UTC).time(), v.time());
        assert_eq!(shift(v, 7, &UTC).offset(), v.offset());
    }
    // An offset time moves as an instant and is written in UTC (R-3.1.62).
    let v: DateValue = "2026-11-23T08:00-02:00".parse().unwrap();
    assert_eq!(shift(v, 7, &UTC).to_string(), "2026-11-30T10:00Z");
    // The extremes never panic.
    assert_eq!(add_days(Date::MAX, 1), Date::MAX);
    assert_eq!(add_months(Date::MAX, 1), Date::MAX);
    assert_eq!(add_months(Date::MIN, -1), Date::MIN);
}

fn any_date() -> impl Strategy<Value = Date> {
    (1900i16..2200, 1i8..=12, 1i8..=31).prop_map(|(y, m, day)| date(y, m, day.min(days_in(y, m))))
}

fn any_rule() -> impl Strategy<Value = Rule> {
    let weekday = (0i8..7).prop_map(|o| Weekday::from_monday_zero_offset(o).unwrap());
    let repeat = prop_oneof![
        Just(Repeat::Day),
        Just(Repeat::Weekday),
        prop::collection::vec(weekday, 1..4).prop_map(|v| {
            let mut v: Vec<Weekday> = v;
            v.sort_by_key(|d| d.to_monday_zero_offset());
            v.dedup();
            Repeat::Weekdays(v)
        }),
        (
            1u32..40,
            prop::sample::select(vec![Unit::Day, Unit::Week, Unit::Month, Unit::Year])
        )
            .prop_map(|(n, unit)| Repeat::Interval { n, unit }),
        (1u8..=31).prop_map(Repeat::MonthOn),
        (1u8..=12, 1u8..=31)
            .prop_filter("real date", |(m, d)| i8::try_from(*d).unwrap()
                <= days_in(2024, i8::try_from(*m).unwrap()))
            .prop_map(|(month, day)| Repeat::YearOn { month, day }),
    ];
    (repeat, any::<bool>()).prop_map(|(repeat, from_completion)| Rule {
        repeat,
        from_completion,
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 1024, ..ProptestConfig::default() })]

    /// R-3.1.33: the next date is always strictly after its base, and weekday rules land on a
    /// listed day within a week.
    #[test]
    fn r_3_1_33_next_is_after_base_and_on_listed_days(rule in any_rule(), base in any_date()) {
        let next = next_after(&rule.repeat, base);
        prop_assert!(next > base);
        match &rule.repeat {
            Repeat::Weekdays(days) => {
                prop_assert!(days.contains(&next.weekday()));
                prop_assert!(days_between(base, next) <= 7);
            }
            Repeat::Weekday => prop_assert!(next.weekday().to_monday_zero_offset() < 5),
            Repeat::MonthOn(day) => {
                prop_assert_eq!(i32::from(next.day()), i32::from(*day).min(i32::from(next.days_in_month())));
            }
            Repeat::YearOn { month, .. } => prop_assert_eq!(i32::from(next.month()), i32::from(*month)),
            _ => {}
        }
    }

    /// R-3.1.32: every rule prints canonically and parses back to itself.
    #[test]
    fn r_3_1_32_rules_round_trip(rule in any_rule()) {
        prop_assert_eq!(rule.to_string().parse::<Rule>().unwrap(), rule);
    }

    /// R-3.1.32: the rule parser never panics.
    #[test]
    fn r_3_1_32_rule_parser_never_panics(s in "[a-zA-Z0-9 ,!-]{0,30}") {
        let _ = s.parse::<Rule>();
    }

    /// R-3.1.33: `next_due` is after the date it counts from.
    #[test]
    fn r_3_1_33_next_due_is_after_its_base(rule in any_rule(), due in prop::option::of(any_date()), done in any_date()) {
        let next = next_due(&rule, due.map(DateValue::Date), done, &UTC);
        let base = if rule.from_completion { done } else { due.unwrap_or(done) };
        prop_assert!(next.date() > base);
    }
}
