---
title: 'Session request dates are read by the vault format''s date parser'
date: 2026-11-27
kind: technical              # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [session]              # one or two of the spec's areas, e.g. invoicing
spec: ["3.10"]               # the docs/SPEC.md section(s)
tests: ["crates/vault-core/src/session/tests.rs: request_dates_are_read_by_the_format_date_parser"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

A review finding agreed with the product owner on 2026-11-27 (no objection): "session request
dates are parsed with jiff's lenient parser, which accepts some forms the format rejects. Tighten
it to the format's own date parser." `session::api::date_text` read request dates with
`str::parse::<jiff::civil::Date>`, which takes `20261128`, `+002026-11-28`, `2026-11-28T15:00`,
`2026-11-28 15:00` and `2026-11-28[Europe/Paris]` as dates.

## Decision

Request dates (`SetDue.due` and the other `date_text` fields) are read with the vault format's date
parser (`DateValue`, R-3.1.17) and must be a plain `YYYY-MM-DD`; any other form is refused as
invalid JSON for the request. R-3.10.2.

## Alternatives turned down

- Keep jiff's parser: one client could send a form another client, or the format, refuses, and a
  date with a time would silently lose the time.
- The query module's own `iso_date`: the same rule, but the format's parser is the one source of
  truth for vault dates.
