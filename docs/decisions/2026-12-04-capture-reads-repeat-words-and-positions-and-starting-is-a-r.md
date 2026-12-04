---
title: 'Capture reads repeat words and positions, and starting is a repeat''s first due date'
date: 2026-12-04
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [capture, format]      # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.32, R-3.1.33, R-3.1.34, R-3.7.5, R-3.7.7, R-3.7.8, R-3.7.12, R-3.10.21, R-3.6.17]
tests:
  - crates/vault-core/src/recurrence/tests.rs (month rules parsed, written and stepped; first_on_or_after; property tests)
  - crates/vault-core/src/capture/tests.rs (repeat_words, positions_in_the_period, starting_is_the_first_due_date_of_a_repeat, week_positions_follow_the_week_start, phrases_are_read_in_any_order)
  - crates/vault-core/src/session/tests/lists.rs (RepeatData month kinds round-trip, set_repeat)
  - app/src/shell/tasks/recurrence.test.ts (the chip's words in en-US, de-DE, fi, it-IT, sv, fr-FR)
  - app/src/shell/tasks/TaskEditing.test.tsx (the repeat picker's month rules)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-04: "when entering tasks with dates, it works quite well, but also need
"quarterly/monthly/weekly first/last day of the month/week starting 30th of Jan" style in any
order. is this possible? Currently, "monthly starting X/X" works, but it sets it as a starting
date, not a due date. Important recurring tasks get a first due date as a starting point." The
recommendations in docs/proposals/recurrence-phrases.md were accepted the same day ("I think this
works."), §Q1 to §Q5 each as recommended.

## Decision

- **Repeat words** (R-3.7.7): "daily", "weekly", "monthly", "quarterly" (`3m`), "yearly",
  "annually", and in en-GB "fortnightly" (`2w`), as per-locale grammar data (E4). A repeat word
  before title text stays text ("Write weekly report"), unless its position or completion suffix
  follows it.
- **Positions** (R-3.7.7): "on the first|last day", "on the first … fourth|last <weekday>",
  "on the 15th", optionally "of the month|quarter|week|year", right after the rule or elsewhere in
  the line (then with its "on" or its period, as its own chip). Weekly positions follow the
  vault's `week_start` (§Q3).
- **Format** (R-3.1.32 to R-3.1.34, §Q2): `@every` gains `month on last`, `month on <nth>
  <weekday>` (`first` … `fourth`, `last`) and `Nm on <day|last|<nth> <weekday>>`; `month on P` is
  `1m on P`. An `Nm on P` rule's next date is in the month counted from if still to come there,
  else N months on. Clients get the rules as `month_on {every, day}`, `month_last {every}` and
  `month_weekday {every, nth, day}` (R-3.10.21), the detail panel's repeat picker sets them, and
  the chip words them in all twelve locales (the catalogue names the weekday in that message, so
  Italian agrees "la prima domenica" and Swedish declines "första måndagen").
- **"starting" with a repeat is the first due date** (R-3.7.8, §Q1): the first day the rule falls
  on from that date; without a repeat it stays `@start`; with a due date as well it stays `@start`.
- **A placed rule without a starting date gets its first day from today** (R-3.7.8), and a lone
  time joins that first due date (R-3.7.5).
- English only (§Q4); before 0.1.0 (§Q5).

## Alternatives turned down

- Only reading what the format already says (`month on 1`, intervals), with no new `@every`
  forms: "quarterly on the last day" could not be written (§Q2, turned down by the owner).
- Calendar quarters (31 March, 30 June …) for "of the quarter": the owner's example starts on 30
  January and expects 31 January; a quarter is three months from the first due date.
- A `fifth` ordinal: not every month has one; "last" covers the month's final weekday.
- Every repeat word as a repeat wherever it stands: "Write quarterly report" and "Daily standup"
  are common titles, and a wrong rule is worse than a missed one (R-3.7.2).
- A first due date from today for every rule (also "every monday", "daily", "every 2 weeks"):
  R-3.7.5 deliberately invents no first occurrence for those; see the assumption below.
- `Nm on P` first due date in the starting date's own month only (so "every 3 months on the 1st
  starting 30 Jan" would be 1 April): the owner asked for "the first due date as a starting
  point", which is the first such day from the start, 1 February.

## Conventions taken during the build

- (Replaced the same day by the owner's answer, decision
  2026-12-04-every-repeat-gets-a-first-due-date-unless-one-is-given: every repeat gets one.) Only a
  rule a position placed in its period ("on the last day", "on the 15th", "on 24 dec", "weekly on
  the first day") got a first due date from today; "every monday", "daily" and plain intervals
  got none, as R-3.7.5 had it. This changed the
  expected values of the existing capture rows "every month on 1", "every month on the 15th" and
  "every year on …", which now carry a due date (capture/tests.rs, citing this decision).
- A repeat word right before title text is text even in the any-order reading ("monthly pay rent"
  is a title); "every month" works in every order (R-3.7.7).
