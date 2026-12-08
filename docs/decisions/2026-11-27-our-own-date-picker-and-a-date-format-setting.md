---
title: Our own date picker and a date format setting
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: ["3.6"]                # the docs/SPEC.md section(s)
tests:
  - "app/src/shell/datepicker/DatePicker.test.tsx"
  - "app/src/shell/datepicker/calendar.test.ts"
  - "app/src/i18n/dateFormat.test.ts"
  - "app/src/shell/views/DateFormatSetting.test.tsx"
  - "app/src/shell/format.test.ts: a fixed date format writes the date in its digits"
  - "app/src/shell/tasks/TaskEditing.test.tsx: saves a typed date once, when the field is left"
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Trying the MVP, the product owner saw the browser's date input in US order (`mm/dd/yyyy`) on
WebKitGTK whatever the language. Of the redesigns offered they answered "Accept all three
recommendations." (2026-11-27), among them our own date picker and a "Date format" setting.

## Decision

- Every place the app picks a date (the detail panel's due date, start date and reminder date, the
  yearly rule's date, the `d` dialog) uses the app's own date picker instead of
  `<input type="date">`: a text field showing the date in the chosen format, and a calendar grid
  after the WAI-ARIA date-picker dialog pattern (in the detail panel behind a "Choose date" button
  that opens a dialog; in the `d` dialog shown inline). Grid keys: arrows a day or a week, PageUp and
  PageDown a month (Shift: a year), Home and End the week's first and last day, Enter or Space
  picks, Escape closes; buttons for the previous and next month and year; the month heading is
  announced; each day is named in full; today is marked (`aria-current="date"`), the chosen day
  selected. Month and day names come from `Intl` in the UI's locale. Weeks start on the vault's
  `week_start` (R-3.3.4).
- A typed date is read when the field is left or Enter is pressed, in the chosen format's order,
  with any of `. / -` or a space between, a two-digit year in this century, no year this year, and a
  four-digit year first always read as ISO. An emptied field means no date; text that isn't a date
  says how to write one (today's date as the example) and saves nothing. In the `d` dialog a picked
  day, or Enter in the field, saves at once.
- Settings → "Date format": "Follow language" (the default) or a fixed one, each option showing
  today's date in it: `27.11.2026`, `27/11/2026`, `11/27/2026`, `2026-11-27` (DMY with dots, DMY
  with slashes, MDY, ISO). Per device, like the language; applies at once. It applies to every date
  the app shows in digits: the date fields, and the due, start, reminder and completion chips and
  timestamps (Changes, conflicts, history), whose weekday and time stay the language's; day
  headings keep the language's written form.
- Quick capture reads numeric dates in the chosen order: the app sends it as `date_order` (`dmy`,
  `mdy`, `ymd`, or null to follow the language) on the capture preview and save.

## Alternatives turned down

- Keep the browser's date input: its order follows the webview, not the app's language, and can't
  be fixed from the page.
- A locale-specific date input per platform: the same field everywhere, worded through `Intl`, is
  one implementation and follows the language setting.

## Conventions taken during the build

- With a fixed format, a chip shows the weekday and the full date in digits with its year
  (`Sat, 28.11.2026`), also for a date this year (the year-only-outside-this-year rule of R-3.6.13
  applies to the language's written form) *(assumed 2026-11-27, confirmed by the owner 2026-12-08)*.
- The reminder control is the date picker plus a time field; "Add reminder" needs both.
- `week_start` comes with the vault summary (`VaultSummary.week_start`) once the core sends it;
  until then the grid starts on Monday, the config's default.
