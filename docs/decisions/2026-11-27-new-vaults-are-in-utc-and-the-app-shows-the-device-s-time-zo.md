---
title: New vaults are in UTC and the app shows the device's time zone
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, format]           # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.4, R-3.2.5, R-3.6.32, 01 "config.toml", 06-ux "Desktop specifics"]
tests:
  - app/src-tauri/tests/core_bridge.rs r_3_6_28_opens_a_plain_folder_as_a_vault_and_lists_it (timezone = "UTC")
  - app/src-tauri/src/core.rs r_3_6_32_a_change_of_zone_is_noticed_once
  - app/src/core/wasm.test.ts "has no vault until one is opened…" (init timezone UTC)
  - app/src/core/wasm.test.ts "R-3.6.32: tells the UI when the device's time zone changes…"
  - app/src/shell/views/TaskSection.test.tsx "R-3.6.32: loads the list again when the device's time zone changes"
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question Q5, "A vault the app initialises takes the system timezone; the CLI and R-3.3.4
default to UTC": the same folder got a different vault timezone depending on the tool that created
it. The recommendation was to keep the system zone in the app; the product owner answered in their
own words on 2026-11-27: "Vault in UTC, times should follow system timezone (also when changing) for
display valus."

## Decision

- Every new vault records `timezone = "UTC"` in `.vault/config.toml`, whichever client creates it:
  `vault init` (already), the desktop app and the web build (both wrote the device's zone before).
  The vault's zone stays what server-side work uses for floating dates (R-3.2.5).
- What the app shows and counts for the viewer uses the device's current zone: today, tomorrow and
  overdue (the session's `now` is the device's local time at the time of asking), the day headings,
  and the Changes feed's times (`Intl` in the device's zone). Due times are floating and shown as
  written.
- A change of the device's zone while the app runs is followed without a restart. The desktop shell
  re-reads the OS zone (clearing jiff's five-minute cache) when a window gets focus and every minute;
  the web build compares the browser's zone on every refresh tick and on focus. Either emits a
  `timeZoneChanged` core event, on which the UI loads its lists again.
- The "(assumed 2026-11-25, confirmed by the owner 2026-12-08)" marker on R-3.3.4's `UTC` default is removed.

## Alternatives turned down

- Use the system timezone in the app and record that (the recommendation): the product owner chose
  UTC for the vault so the same folder never gets a zone that depends on the tool that made it.
- Follow the zone only at start: the product owner asked for it to follow changes too.

## Conventions taken during the build

- Conflict-callout labels written into the files during sync (R-3.4.24) are written content, not a
  display value, and keep using the vault's zone.
- The UI's own `new Date()` (headings, chips) follows the webview's idea of the zone; a webview that
  caches the zone until restart would lag behind the core's today. Not seen; to check on each OS in
  the desktop end-to-end runs.
