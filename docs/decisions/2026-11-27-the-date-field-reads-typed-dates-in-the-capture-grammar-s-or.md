---
title: 'The date field reads typed dates in the capture grammar''s order'
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, capture]          # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.7, R-3.6.14, R-3.7.12]
tests: [app/src/i18n/dateFormat.test.ts, app/src/shell/datepicker/DatePicker.test.tsx, app/src/shell/datepicker/useTypedDateOrder.test.tsx, crates/vault-core/src/session/tests.rs, crates/vault-wasm/js/test/wasm.test.ts, app/src-tauri/tests/core_bridge.rs, app/src/core/tauri.test.ts, app/src/core/wasm.test.ts]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

A review question on `app/src/i18n/dateFormat.ts`: with Date format "Follow language", the date
picker's text field read typed numeric dates in the order `Intl` writes the UI locale's dates
(year-first for sv), while quick capture read them in the capture grammar's order (day-first
en-GB for every launch locale except en-US, R-3.7.12). So in Swedish `03/04` was 4 March in the
due-date field and 3 April in quick capture. The recommendation put to the product owner: with
Follow language, make the date field read in the capture grammar's order (ISO still read as ISO),
so a typed date means the same day everywhere. Answer: "yes on all" (product owner, 2026-11-27).

## Decision

- With "Follow language", the date field reads a typed numeric date in the order the UI locale's
  capture grammar reads numeric dates in (R-3.7.12): day-first for every launch locale except
  en-US, month-first in en-US. A full ISO date (four-digit year first, `2026-04-03`) is read as
  ISO whatever the order. In Swedish `3/4/2027` and `03/04` are 3 April in the field and in quick
  capture.
- Only reading changes: the field still shows the date in `Intl`'s numeric form for the locale
  (`2026-04-03` in sv, `03.04.2026` in de-CH), which reads back as itself in every launch locale.
- A fixed date format still decides both the field and capture, as before.
- The order has one source, the core: `vault_core::session::capture_date_order(locale)` (the
  grammar's own order, what capture uses without a `date_order`), exposed as the desktop command
  `core_capture_date_order` and the web binding `captureDateOrder`, as `CoreApi.captureDateOrder`.
  The UI keeps no table of orders; it asks once per grammar. Until the core has answered (a
  moment after the first field mounts), the field reads only ISO dates.

## Alternatives turned down

- Keep as is (field follows `Intl`'s order, capture the grammar's): the same typed text meant two
  different days in two places of the same app.
- Send the locale's `Intl` order to capture as `date_order` under Follow language, so both read
  year-first in sv: Swedes write short dates day-first (`3/4` is 3 April), and the grammar's order
  would then be a second, unused rule.
- A second table of orders in the UI (or deriving it from `Intl`): two sources that can drift from
  the core's grammar.

## Conventions taken during the build

- Still different, by the existing rules: without a year the field takes this year (R-3.6.14) and
  capture the next such day on or after today (R-3.7.4); capture reads `3/4` without a year and
  without a two-digit part as a fraction (text, R-3.7.4), the field as a date. Not changed here.
