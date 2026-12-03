// SPDX-License-Identifier: AGPL-3.0-or-later
//! Date and time values of tokens (R-3.1.17), and their reading in a viewer's zone (R-3.1.62).

use std::fmt;
use std::str::FromStr;

use jiff::Timestamp;
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::{Offset, TimeZone};

/// A date or time as written in a token: a date, a floating date-time (a wall-clock time shown
/// as written in any zone), a time in UTC (`Z`, the form the app, CLI and MCP write), or a time
/// with an explicit UTC offset (an instant, like `Z`).
///
/// Serialised as the vault syntax string: `"2026-11-28"`, `"2026-11-28T15:00"`,
/// `"2026-11-28T14:00Z"`, `"2026-11-28T15:00+01:00"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DateValue {
    /// `YYYY-MM-DD`.
    Date(Date),
    /// `YYYY-MM-DDTHH:MM`, floating.
    Floating(DateTime),
    /// `YYYY-MM-DDTHH:MMZ`: the date and time in UTC.
    Utc(DateTime),
    /// `YYYY-MM-DDTHH:MM±HH:MM`.
    Fixed(DateTime, Offset),
}

/// The first and last years a written value can have (four digits).
const YEARS: std::ops::RangeInclusive<i16> = 0..=9999;

impl DateValue {
    /// The calendar date part, as written (a `Z` value's UTC date). For the day a value falls
    /// on for a viewer, see [`DateValue::local_date`].
    #[must_use]
    pub fn date(&self) -> Date {
        match self {
            Self::Date(d) => *d,
            Self::Floating(dt) | Self::Utc(dt) | Self::Fixed(dt, _) => dt.date(),
        }
    }

    /// The time part as written, if the value has one.
    #[must_use]
    pub fn time(&self) -> Option<Time> {
        match self {
            Self::Date(_) => None,
            Self::Floating(dt) | Self::Utc(dt) | Self::Fixed(dt, _) => Some(dt.time()),
        }
    }

    /// The offset, if the value is an instant (`Z` is offset zero).
    #[must_use]
    pub fn offset(&self) -> Option<Offset> {
        match self {
            Self::Fixed(_, o) => Some(*o),
            Self::Utc(_) => Some(Offset::UTC),
            _ => None,
        }
    }

    /// The instant a `Z` or offset value stands for; `None` for a date or a floating time.
    #[must_use]
    pub fn instant(&self) -> Option<Timestamp> {
        let (dt, offset) = match self {
            Self::Utc(dt) => (dt, Offset::UTC),
            Self::Fixed(dt, o) => (dt, *o),
            _ => return None,
        };
        offset.to_timestamp(*dt).ok()
    }

    /// Whether the value has a time but no zone: a floating wall-clock time (R-3.1.62).
    #[must_use]
    pub fn is_floating_time(&self) -> bool {
        matches!(self, Self::Floating(_))
    }

    /// The local date and time in `zone` (R-3.1.62): a date or a floating time as written; an
    /// instant in `zone`, to the minute. An instant `zone` cannot show within the four-digit
    /// years reads as written.
    #[must_use]
    pub fn local(&self, zone: &TimeZone) -> (Date, Option<Time>) {
        match self {
            Self::Date(d) => (*d, None),
            Self::Floating(dt) => (dt.date(), Some(dt.time())),
            Self::Utc(dt) | Self::Fixed(dt, _) => {
                match self.instant().map(|t| t.to_zoned_datetime(zone.clone())) {
                    Some(z) if YEARS.contains(&z.year()) => (z.date(), Some(minute(z.time()))),
                    _ => (dt.date(), Some(dt.time())),
                }
            }
        }
    }

    /// [`DateValue::local`] as a date or floating value, for showing a value in `zone`
    /// (`2026-11-28T13:00`).
    #[must_use]
    pub fn shown_in(&self, zone: &TimeZone) -> Self {
        match self.local(zone) {
            (d, None) => Self::Date(d),
            (d, Some(t)) => Self::Floating(d.to_datetime(t)),
        }
    }

    /// The calendar day the value falls on in `zone` (R-3.2.5): a `Z` task due at 23:30 is
    /// due the next day in Paris.
    #[must_use]
    pub fn local_date(&self, zone: &TimeZone) -> Date {
        self.local(zone).0
    }

    /// The value for `date` and an optional local `time` in `zone`, as the app, CLI and MCP
    /// store it (R-3.1.62): a date stays a date; a time is the instant it names in `zone`
    /// (a time a clock change skips is read as after it, a repeated one as the first), in UTC.
    /// A time whose instant falls outside the four-digit years stays floating.
    #[must_use]
    pub fn from_local(date: Date, time: Option<Time>, zone: &TimeZone) -> Self {
        let Some(time) = time else {
            return Self::Date(date);
        };
        let local = date.to_datetime(minute(time));
        match zone.to_zoned_datetime(local) {
            Ok(z) => Self::from_instant(z.timestamp()).unwrap_or(Self::Floating(local)),
            Err(_) => Self::Floating(local),
        }
    }

    /// The `Z` value of an instant, to the minute; `None` outside the four-digit years.
    #[must_use]
    pub fn from_instant(at: Timestamp) -> Option<Self> {
        let utc = at.to_zoned_datetime(TimeZone::UTC);
        YEARS
            .contains(&utc.year())
            .then(|| Self::Utc(utc.date().to_datetime(minute(utc.time()))))
    }

    /// A value given to the app, CLI or MCP, as it is stored (R-3.1.62): a time without a zone
    /// is a local time in `zone`, written in UTC; a time with an offset is written in UTC; a
    /// date or a `Z` time stays as it is.
    #[must_use]
    pub fn stored(self, zone: &TimeZone) -> Self {
        match self {
            Self::Date(_) | Self::Utc(_) => self,
            Self::Floating(dt) => Self::from_local(dt.date(), Some(dt.time()), zone),
            Self::Fixed(..) => self.instant().and_then(Self::from_instant).unwrap_or(self),
        }
    }

    /// The value on another local `date`, keeping its local time of day in `zone` (R-3.6.14,
    /// R-3.1.47): a date becomes `date`; a floating time keeps its time as written; an
    /// instant keeps its local time in `zone` and is written in UTC for the new date's offset,
    /// so 09:00 in Berlin stays 09:00 across a change to or from summer time.
    #[must_use]
    pub fn on_local_date(self, date: Date, zone: &TimeZone) -> Self {
        match self {
            Self::Date(_) => Self::Date(date),
            Self::Floating(dt) => Self::Floating(date.to_datetime(dt.time())),
            Self::Utc(_) | Self::Fixed(..) => Self::from_local(date, self.local(zone).1, zone),
        }
    }
}

/// `t` without its seconds and fractions: values are to the minute.
fn minute(t: Time) -> Time {
    Time::new(t.hour(), t.minute(), 0, 0).unwrap_or(t)
}

/// Why a string is not a valid date value.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "`{0}` is not a date (YYYY-MM-DD), a time (YYYY-MM-DDTHH:MM), a time in UTC (YYYY-MM-DDTHH:MMZ) or a time with an offset (YYYY-MM-DDTHH:MM+HH:MM)"
)]
pub struct DateParseError(pub String);

fn digits(s: &str) -> Option<i32> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

fn parse_date(text: &str) -> Option<Date> {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year = i16::try_from(digits(&text[0..4])?).ok()?;
    let month = i8::try_from(digits(&text[5..7])?).ok()?;
    let day = i8::try_from(digits(&text[8..10])?).ok()?;
    Date::new(year, month, day).ok()
}

fn parse_hm(s: &str) -> Option<(i8, i8)> {
    let b = s.as_bytes();
    if b.len() != 5 || b[2] != b':' {
        return None;
    }
    let h = i8::try_from(digits(&s[0..2])?).ok()?;
    let m = i8::try_from(digits(&s[3..5])?).ok()?;
    Some((h, m))
}

fn parse(s: &str) -> Option<DateValue> {
    if s.len() == 10 {
        return parse_date(s).map(DateValue::Date);
    }
    let (date, rest) = s.split_at_checked(10)?;
    let date = parse_date(date)?;
    let rest = rest.strip_prefix('T')?;
    let (hm, offset) = rest.split_at_checked(5)?;
    let (h, m) = parse_hm(hm)?;
    let dt = DateTime::from_parts(date, Time::new(h, m, 0, 0).ok()?);
    match offset {
        "" => return Some(DateValue::Floating(dt)),
        "Z" => return Some(DateValue::Utc(dt)),
        _ => {}
    }
    let (sign, off) = offset.split_at_checked(1)?;
    let sign = match sign {
        "+" => 1,
        "-" => -1,
        _ => return None,
    };
    let (oh, om) = parse_hm(off)?;
    if oh > 23 || om > 59 {
        return None;
    }
    let seconds = sign * (i32::from(oh) * 3600 + i32::from(om) * 60);
    Some(DateValue::Fixed(dt, Offset::from_seconds(seconds).ok()?))
}

impl FromStr for DateValue {
    type Err = DateParseError;

    /// Parses exactly the forms of R-3.1.17; anything else (seconds, a lower-case `z`, spaces)
    /// is an error.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        parse(s).ok_or_else(|| DateParseError(s.to_owned()))
    }
}

impl fmt::Display for DateValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let date = self.date();
        write!(
            f,
            "{:04}-{:02}-{:02}",
            date.year(),
            date.month(),
            date.day()
        )?;
        if let Some(t) = self.time() {
            write!(f, "T{:02}:{:02}", t.hour(), t.minute())?;
        }
        match self {
            Self::Utc(_) => f.write_str("Z")?,
            Self::Fixed(_, o) => {
                let total = o.seconds();
                let sign = if total < 0 { '-' } else { '+' };
                let abs = total.unsigned_abs();
                write!(f, "{sign}{:02}:{:02}", abs / 3600, (abs % 3600) / 60)?;
            }
            Self::Date(_) | Self::Floating(_) => {}
        }
        Ok(())
    }
}

serde_as_text!(DateValue);

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests;
