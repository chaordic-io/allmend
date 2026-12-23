---
title: 'Co-editing on the desktop: the shell joins presence and live sessions'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [app/src-tauri, app/src/platform, app/src/core/live.ts, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: [app-sync/22]    # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.6.176]            # the docs/SPEC.md section(s)
acceptance: [app/src-tauri/tests/live.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-23T19:58:10.155Z'
base: 89438638256ad30126ac824db2cb1f39f7048bb4
built: '2026-12-23T20:28:10.695Z'
built-tree: 16af09a1ca6882ffc5740baff109a5db1b734aa4
units: [app-shell, app-ui-core]
blocked-by:
---

## Brief

Proposal §3.15: the desktop app does not join presence or live sessions; only the web does (task 15
built it in app/src, without the shell). Add the shell's side, so two people on desktop, or one on
desktop and one on the web, co-edit as two on the web do. Test against a real server.

Read first: docs/proposals/app-sync.md (accepted; every question answered), CLAUDE.md, and the
decisions on app sync (`discipline decisions search app sync`). Mark anything the spec leaves open as
"(assumed <date>, not confirmed)" and report it.

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

- `app/src-tauri/tests/live.rs` (acceptance, real `allmend-server` on a real S3 store): two people's
  desktop apps on one vault find it among their live targets (a local vault has none), open the
  live stream through their shells, see each other's presence on the same note in order, relay a
  session's messages both ways in order (never back to the sender), are refused another person's
  participant, a note not open and a closed stream; nothing reaches the vault; a stream the server
  ends reaches the page as `closed`.
- `app/src-tauri/src/live.rs` unit tests: the server-sent-events reader against the standard, a
  property test that every event sent is read back with keep-alives between, the participant
  check, and closing only a participant's own stream.
- `app/src/platform/live.test.ts`: the hub over the shell's link: stream, presence, relay both
  ways, a `closed` stream ending the session and reopening, targets following `syncStatus`,
  refusals not reported and `internal` reported, the boundary decoders, the platform's one hub.
- `app/src/core/live.test.ts` (unchanged) still passes over the web link after the refactor.

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->

- The shell carries the live stream, presence and relay with the device's sign-in; the page hears
  `shell://live` events (decision 2026-12-23 "Desktop live co-editing goes through the shell").
  `app/src/core/live.ts` now runs over a `LiveLink`, the web's and the desktop's.
- R-3.6.176 and R-3.6.178 now include the desktop app; the earlier "not yet" assumption (A115)
  is answered by this task and can be closed.
- Conventions: a vault with no server is refused as `notConnected`; a stream the page closes is
  closed on the server by its next keep-alive (15 s); the sharing switch is kept per computer on
  the desktop (the web view's storage).
