---
title: "App sync's last conventions: a device token reaches the whole account, the phone layout is checked on a real phone before a release, and the desktop wake is a jump in the clock"
date: 2026-12-23
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync, ux]             # one or two of the spec's areas, e.g. invoicing
spec: [R-3.8.6, R-3.4.26, R-3.6.171]
tests: [app/src-tauri/src/sync/status.rs]
superseded-by:               # set later: the file of the decision that replaced it
from: docs/proposals/app-sync.md # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

App sync's wrap-up (task app-sync/16, step 11; docs/proposals/app-sync.md §3.14: "one decision per
answered question, plus the technical conventions … that someone could revisit"). Every other
convention the proposal marks is in a decision of 2026-12-21 or 2026-12-22, or in
docs/assumptions/app-sync.md where the build chose differently (the "Uploading N of M" progress,
A15/A38/A43, is not built). Three were in neither.

## Decision

- **A device token reaches every vault of its account** (§3.1 "Token scope", R-3.8.6 as built).
  The app signs in once per server (§Q1, §Q9) and syncs every vault of that account with that one
  token. Narrowing a device token to some vaults is a server feature for later; agent tokens are
  already scoped to 1–50 vaults (R-3.8.7).
- **A release that changes the phone layout gets a short check on a real phone first** (§3.19
  "Tests"). Playwright's WebKit with an iPhone profile is not iOS Safari, so the phone journeys
  (app/src/test/e2e/phone.e2e.ts) don't stand for it. The check: the web app opened from the home
  screen on an iPhone and on an Android phone, the bottom bar, a swipe each way, capture, and one
  sync round. Who runs it is the release's owner; what it found goes in the release notes' checks.
  The iOS points still marked "(verify on a phone)" (docs/assumptions/app-sync.md#a111) are
  settled by the first such check.
- **The desktop app takes a wake of the computer from a jump in the clock** (§2, R-3.4.26):
  a watch ticks every 15 s (`WAKE_TICK`, app/src-tauri/src/sync/mod.rs) and takes a tick that
  finds more than its tick plus 30 s passed, by the monotonic or the wall clock (`WAKE_SLACK`,
  `woke`, app/src-tauri/src/sync/status.rs), for a wake, and runs a round in every synced vault.
  Window focus is Tauri's `WindowEvent::Focused(true)`. Checked against Tauri's own source (tauri 2.12.7 `src/app.rs`, tauri-runtime 2.12.4 `src/window.rs`, as locked in
  Cargo.lock): `WindowEvent::Focused(bool)` exists on every platform, and the only
  suspend and resume events (`WindowEvent::Suspended`/`Resumed`) are `#[cfg(mobile)]`, documented
  "Linux / macOS / Windows: Unsupported"; `RunEvent::Resumed` is the event loop's, not the
  computer's. So the proposal's "(verify)" on both holds (docs/assumptions/app-sync.md#a16).

## Alternatives turned down

- **Device tokens scoped to vaults now:** a second sign-in per vault for one person's own devices,
  for no threat the account boundary doesn't already draw; and a server change outside this round.
- **No real-phone check, Playwright's profiles only:** WebKit on Linux has neither iOS Safari's
  home-screen mode, its storage rules nor its safe areas, so a broken phone layout would reach the
  owner's phone first.
- **The operating system's sleep and wake notifications through a plugin of our own**
  (`NSWorkspace.didWakeNotification`, `WM_POWERBROADCAST`, logind's `PrepareForSleep`): three
  platform paths to keep for what the clock jump catches within 15 s; the 5-minute round (R-3.4.26)
  is the net under both.
