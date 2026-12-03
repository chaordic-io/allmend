// SPDX-License-Identifier: AGPL-3.0-or-later
//! `@every` rules and next-instance dates (R-3.1.32 to R-3.1.35).
//!
//! [`Rule`] parses every form in `docs/spec/01-vault-format.md` "Recurrence"; [`next_due`]
//! computes the next date from the due date, or from the completion date for rules ending in
//! `!`. Month and year steps clamp to the last day of a shorter month (R-3.1.34).

use std::fmt;
use std::str::FromStr;

use jiff::Span;
use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;

use crate::model::DateValue;

/// The unit of an interval rule (`2w`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Unit {
    /// `d`.
    Day,
    /// `w`.
    Week,
    /// `m`.
    Month,
    /// `y`.
    Year,
}

/// What a rule repeats on.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Repeat {
    /// `day`: every day.
    Day,
    /// `weekday`: Monday to Friday.
    Weekday,
    /// `monday,thursday`: the listed days, in week order, without repeats.
    Weekdays(Vec<Weekday>),
    /// `3d`, `2w`, `1m`, `1y`: every `n` units, `n` at least 1.
    Interval {
        /// How many units.
        n: u32,
        /// The unit.
        unit: Unit,
    },
    /// `month on 15`: that day of every month, clamped to the month's last day.
    MonthOn(u8),
    /// `year on 03-14`: that date every year, `02-29` clamped to `02-28` in common years.
    YearOn {
        /// 1 to 12.
        month: u8,
        /// 1 to the month's longest length.
        day: u8,
    },
}

/// A parsed `@every` rule (R-3.1.32). Serialised as its canonical text.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Rule {
    /// What it repeats on.
    pub repeat: Repeat,
    /// `!`: count from the completion date instead of the due date.
    pub from_completion: bool,
}

/// Why a string is not an `@every` rule.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "`{0}` is not a recurrence rule (day, weekday, monday[,friday…], 2d/2w/2m/2y, month on 15, year on 03-14, optionally ending in !)"
)]
pub struct RuleError(pub String);

const WEEKDAYS: [(Weekday, &str); 7] = [
    (Weekday::Monday, "monday"),
    (Weekday::Tuesday, "tuesday"),
    (Weekday::Wednesday, "wednesday"),
    (Weekday::Thursday, "thursday"),
    (Weekday::Friday, "friday"),
    (Weekday::Saturday, "saturday"),
    (Weekday::Sunday, "sunday"),
];

fn weekday(word: &str) -> Option<Weekday> {
    let w = word.to_ascii_lowercase();
    WEEKDAYS
        .iter()
        .find(|(_, name)| *name == w || (w.len() == 3 && name.starts_with(&w)))
        .map(|(d, _)| *d)
}

fn weekday_name(d: Weekday) -> &'static str {
    WEEKDAYS
        .iter()
        .find(|(x, _)| *x == d)
        .map_or("monday", |(_, n)| n)
}

fn number(s: &str) -> Option<u32> {
    (!s.is_empty() && s.len() <= 4 && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse().ok())
        .flatten()
}

fn days_in(year: i16, month: i8) -> i8 {
    Date::new(year, month, 1).map_or(28, Date::days_in_month)
}

fn parse_repeat(body: &str) -> Option<Repeat> {
    let words: Vec<String> = body
        .split_whitespace()
        .map(str::to_ascii_lowercase)
        .collect();
    match words.as_slice() {
        [w] if w == "day" => return Some(Repeat::Day),
        [w] if w == "weekday" => return Some(Repeat::Weekday),
        [m, on, d] if m == "month" && on == "on" => {
            let d = u8::try_from(number(d)?).ok()?;
            return (1..=31).contains(&d).then_some(Repeat::MonthOn(d));
        }
        [y, on, md] if y == "year" && on == "on" => {
            let (m, d) = md.split_once('-')?;
            if m.len() != 2 || d.len() != 2 {
                return None;
            }
            let month = u8::try_from(number(m)?).ok()?;
            let day = u8::try_from(number(d)?).ok()?;
            let longest = days_in(2024, i8::try_from(month).ok()?);
            let ok = (1..=12).contains(&month)
                && day >= 1
                && i8::try_from(day).is_ok_and(|d| d <= longest);
            return ok.then_some(Repeat::YearOn { month, day });
        }
        _ => {}
    }
    let compact: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    let compact = compact.to_ascii_lowercase();
    if let Some(unit) = compact.chars().last().and_then(|c| match c {
        'd' => Some(Unit::Day),
        'w' => Some(Unit::Week),
        'm' => Some(Unit::Month),
        'y' => Some(Unit::Year),
        _ => None,
    }) && let Some(n) = number(&compact[..compact.len() - 1])
    {
        return (n >= 1).then_some(Repeat::Interval { n, unit });
    }
    let mut days: Vec<Weekday> = Vec::new();
    for part in compact.split(',') {
        let d = weekday(part)?;
        if !days.contains(&d) {
            days.push(d);
        }
    }
    days.sort_by_key(|d| d.to_monday_zero_offset());
    Some(Repeat::Weekdays(days))
}

impl FromStr for Rule {
    type Err = RuleError;

    /// Parses a rule (R-3.1.32): words are case-insensitive, surrounding and repeated spaces are
    /// ignored, weekdays may be abbreviated to three letters.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = || RuleError(s.to_owned());
        let trimmed = s.trim();
        let (body, from_completion) = match trimmed.strip_suffix('!') {
            Some(b) => (b.trim_end(), true),
            None => (trimmed, false),
        };
        let repeat = parse_repeat(body).ok_or_else(err)?;
        Ok(Self {
            repeat,
            from_completion,
        })
    }
}

impl fmt::Display for Rule {
    /// The canonical text: lowercase, full weekday names, one space between words.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.repeat {
            Repeat::Day => f.write_str("day")?,
            Repeat::Weekday => f.write_str("weekday")?,
            Repeat::Weekdays(days) => {
                let names: Vec<&str> = days.iter().map(|d| weekday_name(*d)).collect();
                f.write_str(&names.join(","))?;
            }
            Repeat::Interval { n, unit } => {
                let u = match unit {
                    Unit::Day => 'd',
                    Unit::Week => 'w',
                    Unit::Month => 'm',
                    Unit::Year => 'y',
                };
                write!(f, "{n}{u}")?;
            }
            Repeat::MonthOn(d) => write!(f, "month on {d}")?,
            Repeat::YearOn { month, day } => write!(f, "year on {month:02}-{day:02}")?,
        }
        if self.from_completion {
            f.write_str("!")?;
        }
        Ok(())
    }
}

serde_as_text!(Rule);

fn add_days(d: Date, n: i64) -> Date {
    d.checked_add(Span::new().days(n)).unwrap_or(d)
}

/// `date` moved by `months`, its day clamped to the target month's last day (R-3.1.34).
fn add_months(d: Date, months: i64) -> Date {
    let total = i64::from(d.year()) * 12 + i64::from(d.month() - 1) + months;
    let (Ok(year), Ok(month)) = (
        i16::try_from(total.div_euclid(12)),
        i8::try_from(total.rem_euclid(12) + 1),
    ) else {
        return d;
    };
    let day = d.day().min(days_in(year, month));
    Date::new(year, month, day).unwrap_or(d)
}

/// The date of `day` in `year`/`month`, clamped to the month's last day.
fn clamped(year: i16, month: i8, day: u8) -> Date {
    let day = i8::try_from(day).unwrap_or(31).min(days_in(year, month));
    Date::new(year, month, day).unwrap_or(Date::MAX)
}

/// The next date strictly after `base` for `rule` (R-3.1.33, R-3.1.34). `base` is the due date,
/// or the completion date for a `!` rule or a task without a due date: see [`next_due`].
#[must_use]
pub fn next_after(repeat: &Repeat, base: Date) -> Date {
    match repeat {
        Repeat::Day => add_days(base, 1),
        Repeat::Weekday => next_matching(base, |d| d.to_monday_zero_offset() < 5),
        Repeat::Weekdays(days) => next_matching(base, |d| days.contains(&d)),
        Repeat::Interval { n, unit } => {
            let n = i64::from(*n);
            match unit {
                Unit::Day => add_days(base, n),
                Unit::Week => add_days(base, 7 * n),
                Unit::Month => add_months(base, n),
                Unit::Year => add_months(base, 12 * n),
            }
        }
        Repeat::MonthOn(day) => {
            let this = clamped(base.year(), base.month(), *day);
            if this > base {
                this
            } else {
                let next = add_months(base.first_of_month(), 1);
                clamped(next.year(), next.month(), *day)
            }
        }
        Repeat::YearOn { month, day } => {
            let month = i8::try_from(*month).unwrap_or(1);
            let this = clamped(base.year(), month, *day);
            if this > base {
                this
            } else {
                clamped(base.year().saturating_add(1), month, *day)
            }
        }
    }
}

fn next_matching(base: Date, matches: impl Fn(Weekday) -> bool) -> Date {
    (1..=7)
        .map(|n| add_days(base, n))
        .find(|d| matches(d.weekday()))
        .unwrap_or_else(|| add_days(base, 7))
}

/// The next due date (R-3.1.33): counted from `base_due` for an ordinary rule, from
/// `completed_on` for a `!` rule or when there is no due date. The result is strictly after its
/// base. A due date with a time keeps it; a `!` rule takes the time of the old due date onto
/// the new date. A time in UTC or with an offset is read in `zone` (the zone of whoever
/// completes the task, R-3.1.47): its local date is the base and its local time of day is
/// kept on the new date, written in UTC, so a weekly 09:00 task stays at 09:00 across a change
/// to or from summer time (R-3.1.62).
#[must_use]
pub fn next_due(
    rule: &Rule,
    base_due: Option<DateValue>,
    completed_on: Date,
    zone: &TimeZone,
) -> DateValue {
    let base = match base_due {
        Some(due) if !rule.from_completion => due.local_date(zone),
        _ => completed_on,
    };
    let next = next_after(&rule.repeat, base);
    match base_due {
        None => DateValue::Date(next),
        Some(due) => due.on_local_date(next, zone),
    }
}

/// The number of days from `from` to `to` (negative if `to` is earlier).
#[must_use]
pub fn days_between(from: Date, to: Date) -> i64 {
    from.until(to).map_or(0, |s| i64::from(s.get_days()))
}

/// `value` moved by `days`, keeping its time of day: a floating time as written, a time in
/// UTC or with an offset its local time in `zone`, written in UTC (R-3.1.47, R-3.1.62).
#[must_use]
pub fn shift(value: DateValue, days: i64, zone: &TimeZone) -> DateValue {
    value.on_local_date(add_days(value.local_date(zone), days), zone)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests;
