---
title: 'Task times are stored in UTC and shown in the viewer''s zone'
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [format, ux]           # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.17, R-3.1.33, R-3.1.35, R-3.1.54, R-3.1.55, R-3.1.62, R-3.2.5, R-3.3.45, R-3.3.57, R-3.6.13, R-3.6.14, R-3.6.17, R-3.6.32, R-3.7.1, 01 "Dates and times", 02, 03, 06-ux "Desktop specifics"]
tests:
  - crates/vault-core/src/model/date/tests.rs (round-trip, local→UTC→local and UTC→local→UTC in six zones, DST, days in the viewer's zone)
  - crates/vault-core/src/recurrence/tests.rs r_3_1_62_a_weekly_time_keeps_its_local_time_across_dst
  - crates/vault-core/src/session/tests/times.rs (capture in Berlin winter and summer, floating as written, due:today in two zones, reschedule across DST, weekly completion across DST, update_task)
  - crates/vault-core/src/lint/tests.rs r_3_1_62_times_without_a_zone_are_information_only
  - crates/vault-mcp/tests/mcp.rs r_3_1_62_mcp_times_are_local_in_the_vaults_zone_and_stored_in_utc
  - crates/vault-cli/tests/cli.rs r_3_1_62_the_cli_reads_and_writes_times_in_the_system_zone
  - app/src/shell/format.test.ts "R-3.1.62: token values as the viewer reads them"
  - app/src/shell/editor/chips.test.ts "R-3.1.62: a time in UTC shows on the device's clock"
  - app/src/shell/views/TaskSection.test.tsx "R-3.1.62: a row's time follows the device's zone"
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-11-27: "Remember our rules: we present, and accept entries in system
timezone, but always store in UTC, so changes can follow any timezone changes just like Google
Calendar et al." Asked four points (dates without a time, the stored form, zone-less times already
in files, recurring times across DST), they answered: "Yes, we should do the UTC work for at-rest
storage now, so we are consistent." Then: "No migrations necessary, we are still developing pre
first commit!"

Until then times were floating wall-clock values shown as written (R-3.6.32 said so), refining
`2026-11-27-new-vaults-are-in-utc-and-the-app-shows-the-device-s-time-zo.md`, which this decision
extends from "today" to every stored time.

## Decision

1. Dates without a time stay floating: `@due(2026-11-28)` is that calendar day in any zone.
2. Times are stored in UTC as `YYYY-MM-DDTHH:MMZ` (the format now accepts `Z`), for `@start`,
   `@due` and `@remind`. `±HH:MM` offsets stay valid and are read as instants; the form the app,
   CLI and MCP write is `Z`.
3. Times written without a zone (by hand, or by an agent editing the file) stay floating
   wall-clock times, shown as written; lint reports them as information (`floating-time`), so a
   vault with them is still lint-clean. Existing files are never rewritten for this, and there is
   no migration.
4. A recurring timed task keeps its local time across DST: the next instance is computed in the
   zone of whoever completes it (the device's zone in the app, the system zone in the CLI, the
   vault's `timezone` for MCP and the server), keeping the local time of day, then stored in UTC.

## Alternatives turned down

- Floating times everywhere, as before: a time would not follow its owner's change of zone
  (a 15:00 call stays "15:00" after flying to New York), unlike every calendar.
- Storing a zone name per task (`@due(2026-11-28T15:00[Europe/Berlin])`): a new token form, longer
  lines, and a zone the reader may not be in; the viewer's zone already says how to show it.
- Reading zone-less times as UTC, or as the vault's `timezone`: silently moves times people typed
  by hand, and gives one file two meanings depending on the vault's config.
- Rewriting existing zone-less times to UTC (a migration): turned down by the product owner (no
  data to migrate yet), and a rewrite would guess a zone for every hand-typed time.

## Conventions taken during the build

- One shape at the API: `TaskRow.due`/`due_time` are the day and `HH:MM` in the viewer's zone
  (floating as written), `TaskRow.due_value` the stored value. The core computes them for the
  zone the session reads (the device's, read on every call, so `timeZoneChanged` plus a reload
  shows the new zone). Raw token values the UI shows itself (editor chips, reminders) go through
  one helper, `localParts` in `app/src/shell/format.ts`, which reads a `Z` or offset value with
  the JavaScript `Date` on the device's clock.
- Values given to the core are converted where they enter: capture's save, `set_due_time`,
  `update_task` and MCP's `create_task` for `@start`, `@due` and `@remind`. A value the task
  already has for that key, given back (the reminders list is sent whole), is kept as written, so
  editing one reminder never rewrites a floating one.
- A reschedule (`set_due`) or a next instance of an offset value (`+01:00`) is rewritten with `Z`
  at its local time in the caller's zone; a floating one keeps its written time.
- A local time a clock change skips is read as the time after the change, a repeated one as the
  first of the two (jiff's "compatible" rule, as calendars do).
- Values are to the minute; an instant whose local date would leave the four-digit years is shown
  as written, and a local time whose UTC instant would leave them stays floating.
- `TaskHit` (MCP's `query_tasks` and `agenda`) carries `due` (the day in the zone), `due_value` and
  `due_local`; `get_task` adds `timezone` and `local`.
- The CLI's commands use the system zone (`jiff::tz::TimeZone::system()`, which reads `TZ`); its
  `vault mcp` uses the vault's `timezone`, as the server does.
- Zones come from jiff 1.0.3 (already in the lockfile): the system tzdb on Linux, macOS, iOS and
  Android, and the tzdb jiff bundles where there is none (its default `tzdb-bundle-platform`
  feature: Windows and wasm32, where `jiff-tzdb` is compiled in). The web build reads the
  browser's zone name from `Intl.DateTimeFormat().resolvedOptions().timeZone` and looks it up in
  that bundled tzdb, falling back to the browser's current offset.
- The index cache version is 3: task records keep the written values, read per query in the
  viewer's zone.
