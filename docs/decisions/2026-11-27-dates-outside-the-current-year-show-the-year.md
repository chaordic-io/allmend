---
title: Dates outside the current year show the year
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: ["3.6"]                     # the docs/SPEC.md section(s)
tests: ["app/src/shell/format.test.ts: shows the year in chips and day headings only outside the current year (R-3.6.13, R-3.6.30), shows a floating date as the same calendar day in every time zone"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 33 (app-ui-tasks): "Upcoming now has no end date, but day headings and due chips never
show the year." A task due 2027-11-30 was headed "Tuesday, 30 November" and read as this year's; an
overdue chip from November 2025 read "Mon, 24 Nov". The product owner answered "Take the
recommendation" on 2026-11-27: add the year through `Intl` only when the date falls outside the
current year, in both day headings and due chips.

## Decision

`formatPlainDate`, `formatDue` (the due chips) and `formatDayHeading` (the day headings of
R-3.6.30) add `year: "numeric"` to their `Intl` options when the date's year is not the current year
on the device's clock; the locale places it.

## Alternatives turned down

- Never show the year (a date next year reads as this year's).
- Always show the year (noise on nearly every chip).
