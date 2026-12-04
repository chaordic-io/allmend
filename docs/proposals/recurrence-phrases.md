---
title: Recurrence phrases — daily…quarterly, first/last days, "starting" as the first due date, any order
status: built                # proposal | accepted | building | built | dropped
date: 2026-12-04
area: [capture, format]
decisions: [docs/decisions/2026-12-04-capture-reads-repeat-words-and-positions-and-starting-is-a-r.md]
---

> Points marked *(convention)* are settled here without asking. The questions in §Q were answered by
> the product owner on 2026-12-04 ("I think this works."), each as recommended.

## Request (verbatim)

"Another one: when entering tasks with dates, it works quite well, but also need
"quarterly/monthly/weekly first/last day of the month/week starting 30th of Jan" style in any order.
is this possible? Currently, "monthly starting X/X" works, but it sets it as a starting date, not a
due date. Important recurring tasks get a first due date as a starting point." (product owner,
2026-12-04)

## Summary

- Quick capture (R-3.7.7) learns the adverbs: daily, weekly, monthly, quarterly, yearly, annually
  (en-GB also fortnightly), each the same rule as "every day/week/month/3 months/year".
- With a repeat in the line, "starting <date>" / "from <date>" sets the **first due date** (`@due`),
  not `@start` (§Q1). Without a repeat it stays `@start` (R-3.7.8 unchanged).
- Positions in the period: "on the first/last day (of the month/quarter/week)", "on the first/second/
  third/fourth/last <weekday> (of the month)". The format's `@every` grammar (R-3.1.32,
  01-vault-format.md "Recurrence") gains `month on last`, `month on <ordinal> <weekday>`
  (`first monday` … `fourth monday`, `last friday`) and `Nm on <day|last|<ordinal> <weekday>>` for
  every N months (quarterly = `3m on …`) (§Q2).
- "First/last day of the week" follows the vault's `week_start` (§Q3): with Monday, weekly on the
  first day is `@every(monday)`, on the last day `@every(sunday)`.
- The phrases are read in any order: rule, position and "starting" may come before or after one
  another and the title ("starting 30 jan pay rent monthly on the last day").
- The first due date is the first day the rule hits on or after the "starting" date: "quarterly on
  the last day starting 30th of Jan" → `@every(3m on last) @due(2027-01-31)`; a repeat with no
  starting date and a position gets its first hit from today.
- English (en-US, en-GB) only, as the capture grammar is today (§Q4); the new words are grammar data,
  never parser branches (E4).
- In 0.1.0, before the release (§Q5). About a day with tests.

## §Q (answered 2026-12-04: "I think this works.")

1. With a repeat, "starting X" sets the first due date, no start date; without a repeat it stays
   `@start`. — **Yes.**
2. Extend `@every` with `month on last`, `month on <ordinal> <weekday>`, and `Nm on …` for
   quarterly — **Yes** (rather than only accepting what the format already says).
3. "First/last day of the week" follows the vault's `week_start`. — **Yes.**
4. English only for now. — **Yes.**
5. Before the 0.1.0 release. — **Yes.**

## Build steps

1. Format: `@every` rules `month on last`, `month on <ordinal> <weekday>`, `Nm on <day|last|<ordinal>
   <weekday>>`; parse/write round-trip (property tests), next-instance computation (month ends, leap
   years, the 5th-weekday-missing case is not allowed: ordinals stop at fourth plus last), lint,
   the chip's wording of each rule (decision 2026-11-27-a-recurring-task-s-chip-words-its-rule), the
   UI's repeat picker if it lists rules, MCP/CLI help and AGENTS.md's rule list.
2. Capture: the adverbs, the positions, "starting" as first due with a repeat, any order; per-locale
   grammar data for en-US and en-GB; tests per phrase, property tests over word order.
3. Spec (R-3.1.32, R-3.7.7, R-3.7.8, 01-vault-format.md), decision, help page on capture phrases.
