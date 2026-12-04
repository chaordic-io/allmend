// SPDX-License-Identifier: AGPL-3.0-or-later
//! Per-locale quick-capture grammars: the words a locale uses for dates, times and the other
//! capture phrases, as data (`docs/SPEC.md` 3.7, CLAUDE.md "National or customer-specific rules
//! are never hard-coded"). The parser in the parent module is the same for every locale; a new
//! locale is a new constructor here, never a branch in the parser.

use jiff::civil::Time;

/// The order of day, month and year in a numeric date (`28/11/2026`, `11/28/2026`,
/// `2026-11-28`): a locale's own (R-3.7.4), or the user's date format setting, which a capture
/// request may pass to replace it (R-3.7.12). Serialised `dmy`, `mdy`, `ymd`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DateOrder {
    /// Day, month, year: `28/11` and `28.11.2026` are 28 November (en-GB, de-DE).
    Dmy,
    /// Month, day, year: `11/28` is 28 November (en-US).
    Mdy,
    /// Year, month, day: `2026-11-28`; without a year, month then day (`11/28`).
    Ymd,
}

impl DateOrder {
    /// Every order, for tests and settings.
    pub const ALL: [Self; 3] = [Self::Dmy, Self::Mdy, Self::Ymd];

    /// Where the day, the month and the year stand among a numeric date's three parts.
    #[must_use]
    pub fn positions(self) -> (usize, usize, usize) {
        match self {
            Self::Dmy => (0, 1, 2),
            Self::Mdy => (1, 0, 2),
            Self::Ymd => (2, 1, 0),
        }
    }

    /// Whether, without a year, the day comes before the month (`28/11`).
    #[must_use]
    pub fn day_first(self) -> bool {
        matches!(self, Self::Dmy)
    }
}

/// An ordinal in "on the first monday" or "on the last day": the format's own.
pub(crate) use crate::recurrence::Nth;
/// A calendar unit in "in 3 weeks" or "every 2 months": the format's own recurrence unit.
pub(crate) use crate::recurrence::Unit;

/// The period a position names in "on the last day of the month|quarter|week|year".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Period {
    Week,
    Month,
    /// Three months: the period of a quarterly rule.
    Quarter,
    Year,
}

/// The words of a position in its period: "[on] [the] first|last day", "[on] [the] second
/// tuesday", then "of [the] month" (R-3.7.7). "on" and "the" are the grammar's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PositionWords {
    /// "first" … "fourth", "last".
    pub(crate) ordinals: Vec<(String, Nth)>,
    /// The word for a day ("the last day").
    pub(crate) day: Vec<String>,
    /// The word before a period ("of the month").
    pub(crate) of: Vec<String>,
    /// The periods a position may name.
    pub(crate) periods: Vec<(String, Period)>,
}

/// A repeat named by one word ("monthly"): every `n` `unit`s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Adverb {
    pub(crate) word: String,
    pub(crate) n: u32,
    pub(crate) unit: Unit,
}

/// A word for a day relative to today ("tomorrow"), with the time it implies, if any ("tonight").
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RelativeDay {
    pub(crate) word: String,
    pub(crate) days: i64,
    pub(crate) time: Option<Time>,
}

/// The words of one locale's quick-capture grammar. All matching is on lower-cased words.
///
/// Build one with a locale constructor ([`Grammar::en_us`], [`Grammar::en_gb`]) or look one up
/// by language tag with [`Grammar::for_locale`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grammar {
    pub(crate) relative_days: Vec<RelativeDay>,
    /// Names and abbreviations per weekday, Monday first.
    pub(crate) weekdays: [Vec<String>; 7],
    /// Names and abbreviations per month, January first.
    pub(crate) months: [Vec<String>; 12],
    pub(crate) ordinal_suffixes: Vec<String>,
    /// Words that may stand between a day and its month ("21st of november").
    pub(crate) day_month_joiners: Vec<String>,
    /// Number words ("a", "two"), for "in a week" and "every two weeks".
    pub(crate) numbers: Vec<(String, u32)>,
    pub(crate) numeric_date_order: DateOrder,
    /// The characters that may separate a numeric date's parts (one of them throughout). A
    /// date without a year needs a two-digit part after `/` (`1/2` stays a fraction) or a
    /// closing `.` after `.` (`3.4.`; `3.4` stays a number); after `-` it needs its year
    /// (`10-12` stays a range) (R-3.7.4).
    pub(crate) numeric_date_separators: Vec<char>,
    pub(crate) next: Vec<String>,
    pub(crate) week: Vec<String>,
    pub(crate) in_words: Vec<String>,
    pub(crate) units: Vec<(String, Unit)>,
    /// Words absorbed before a date ("on friday", "by friday", "due friday").
    pub(crate) date_prefixes: Vec<String>,
    /// Words absorbed before a time ("at 3pm").
    pub(crate) time_prefixes: Vec<String>,
    pub(crate) named_times: Vec<(String, Time)>,
    pub(crate) am: Vec<String>,
    pub(crate) pm: Vec<String>,
    pub(crate) start_prefixes: Vec<Vec<String>>,
    pub(crate) remind_prefixes: Vec<Vec<String>>,
    pub(crate) every: Vec<String>,
    pub(crate) every_day: Vec<String>,
    pub(crate) every_weekday: Vec<String>,
    pub(crate) every_other: Vec<String>,
    /// Words that are a repeat on their own ("monthly", "quarterly"): the same rule as "every
    /// <n> <unit>".
    pub(crate) adverbs: Vec<Adverb>,
    /// The words of a position in the period ("on the last day of the month").
    pub(crate) positions: PositionWords,
    pub(crate) list_joiners: Vec<String>,
    /// The word in "every month on 1" and "every year on 12-24".
    pub(crate) on: Vec<String>,
    /// The article in "every month on the 1st".
    pub(crate) the: Vec<String>,
    pub(crate) completion_suffixes: Vec<Vec<String>>,
    pub(crate) priority_prefixes: Vec<String>,
}

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|w| (*w).to_owned()).collect()
}

fn phrases(list: &[&[&str]]) -> Vec<Vec<String>> {
    list.iter().map(|p| words(p)).collect()
}

fn pairs<T: Copy>(list: &[(&str, T)]) -> Vec<(String, T)> {
    list.iter().map(|(w, v)| ((*w).to_owned(), *v)).collect()
}

/// The English words of a position in its period (R-3.7.7).
fn english_positions() -> PositionWords {
    PositionWords {
        ordinals: pairs(&[
            ("first", Nth::First),
            ("second", Nth::Second),
            ("third", Nth::Third),
            ("fourth", Nth::Fourth),
            ("last", Nth::Last),
        ]),
        day: words(&["day"]),
        of: words(&["of"]),
        periods: pairs(&[
            ("week", Period::Week),
            ("month", Period::Month),
            ("quarter", Period::Quarter),
            ("year", Period::Year),
        ]),
    }
}

/// The repeat words every English variant has, then the variant's own (R-3.7.7).
fn english_adverbs(own: &[(&str, u32, Unit)]) -> Vec<Adverb> {
    [
        ("daily", 1, Unit::Day),
        ("weekly", 1, Unit::Week),
        ("monthly", 1, Unit::Month),
        ("quarterly", 3, Unit::Month),
        ("yearly", 1, Unit::Year),
        ("annually", 1, Unit::Year),
    ]
    .iter()
    .chain(own)
    .map(|(word, n, unit)| Adverb {
        word: (*word).to_owned(),
        n: *n,
        unit: *unit,
    })
    .collect()
}

impl Grammar {
    /// The US English grammar: numeric dates are month first (`11/28`).
    #[must_use]
    pub fn en_us() -> Self {
        Self::english(DateOrder::Mdy, &[])
    }

    /// The British English grammar: numeric dates are day first (`28/11`), and "fortnightly" is
    /// every two weeks.
    #[must_use]
    pub fn en_gb() -> Self {
        Self::english(DateOrder::Dmy, &[("fortnightly", 2, Unit::Week)])
    }

    /// The grammar for a BCP 47 language tag (`en-US`, `en-GB`; case-insensitive), or `None` when
    /// the locale has no capture grammar yet. Only English is shipped at launch
    /// (docs/decisions/2026-11-25-locale-variants-register-and-capture-parsing.md).
    #[must_use]
    pub fn for_locale(tag: &str) -> Option<Self> {
        type Constructor = fn() -> Grammar;
        const TABLE: &[(&str, Constructor)] =
            &[("en-us", Grammar::en_us), ("en-gb", Grammar::en_gb)];
        let tag = tag.to_ascii_lowercase().replace('_', "-");
        TABLE
            .iter()
            .find(|(t, _)| *t == tag)
            .map(|(_, make)| make())
    }

    /// This grammar with numeric dates read in `order`, the user's date format (R-3.7.12):
    /// `/`, `.` and `-` then all separate a numeric date's parts, as date formats write them.
    /// The words stay the locale's.
    #[must_use]
    pub fn with_date_order(mut self, order: DateOrder) -> Self {
        self.numeric_date_order = order;
        self.numeric_date_separators = vec!['/', '.', '-'];
        self
    }

    /// The order this grammar reads numeric dates in.
    #[must_use]
    pub fn date_order(&self) -> DateOrder {
        self.numeric_date_order
    }

    /// The English words, shared by every English variant; the variants differ only in the data
    /// passed in: the numeric date order and the variant's own repeat words.
    fn english(numeric_date_order: DateOrder, own_adverbs: &[(&str, u32, Unit)]) -> Self {
        Self {
            relative_days: vec![
                RelativeDay {
                    word: "today".into(),
                    days: 0,
                    time: None,
                },
                RelativeDay {
                    word: "tonight".into(),
                    days: 0,
                    time: Some(Time::constant(19, 0, 0, 0)),
                },
                RelativeDay {
                    word: "tomorrow".into(),
                    days: 1,
                    time: None,
                },
            ],
            // "wed", "sat" and "sun" are left out: they are ordinary English words (R-3.7.2).
            weekdays: [
                words(&["monday", "mon"]),
                words(&["tuesday", "tue", "tues"]),
                words(&["wednesday"]),
                words(&["thursday", "thu", "thur", "thurs"]),
                words(&["friday", "fri"]),
                words(&["saturday"]),
                words(&["sunday"]),
            ],
            months: [
                words(&["january", "jan"]),
                words(&["february", "feb"]),
                words(&["march", "mar"]),
                words(&["april", "apr"]),
                words(&["may"]),
                words(&["june", "jun"]),
                words(&["july", "jul"]),
                words(&["august", "aug"]),
                words(&["september", "sep", "sept"]),
                words(&["october", "oct"]),
                words(&["november", "nov"]),
                words(&["december", "dec"]),
            ],
            ordinal_suffixes: words(&["st", "nd", "rd", "th"]),
            day_month_joiners: words(&["of"]),
            numbers: pairs(&[
                ("a", 1),
                ("an", 1),
                ("one", 1),
                ("two", 2),
                ("three", 3),
                ("four", 4),
                ("five", 5),
                ("six", 6),
                ("seven", 7),
                ("eight", 8),
                ("nine", 9),
                ("ten", 10),
                ("eleven", 11),
                ("twelve", 12),
            ]),
            numeric_date_order,
            numeric_date_separators: vec!['/'],
            next: words(&["next"]),
            week: words(&["week"]),
            in_words: words(&["in"]),
            units: pairs(&[
                ("day", Unit::Day),
                ("days", Unit::Day),
                ("week", Unit::Week),
                ("weeks", Unit::Week),
                ("month", Unit::Month),
                ("months", Unit::Month),
                ("year", Unit::Year),
                ("years", Unit::Year),
            ]),
            date_prefixes: words(&["on", "by", "due"]),
            time_prefixes: words(&["at"]),
            named_times: vec![
                ("noon".into(), Time::constant(12, 0, 0, 0)),
                ("midday".into(), Time::constant(12, 0, 0, 0)),
            ],
            am: words(&["am"]),
            pm: words(&["pm"]),
            start_prefixes: phrases(&[&["from"], &["starting"]]),
            remind_prefixes: phrases(&[&["remind", "me"], &["remind"]]),
            every: words(&["every"]),
            every_day: words(&["day"]),
            every_weekday: words(&["weekday"]),
            every_other: words(&["other"]),
            adverbs: english_adverbs(own_adverbs),
            positions: english_positions(),
            list_joiners: words(&["and"]),
            on: words(&["on"]),
            the: words(&["the"]),
            completion_suffixes: phrases(&[&["from", "completion"], &["after", "completion"]]),
            priority_prefixes: words(&["p", "!"]),
        }
    }
}
