---
title: 'Rendering budgets, measured in the release builds on a large vault, and what meets them'
date: 2026-12-04
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.154, R-3.6.49, R-3.6.125, R-3.6.47]
tests:
  - app/src/test/e2e/perf.e2e.ts (`make perf`: every case against its budget, desktop, Chromium, WebKit)
  - app/scripts/perfVault.test.ts (the large vault: deterministic, portable paths, unique ids, links that resolve)
  - app/src/shell/editor/incrementalPreview.test.ts (what the live view keeps is what drawing it all again shows: a property test)
  - app/src/core/spans.test.ts (the offset map's fast paths answer as the reference reading)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Step 12k (product owner 2026-12-03: "a lot of clicks, hover overs etc have a slightly perceptible
lag … do the comprehensive version of it"). Phase 1 built a timing harness and a large vault and
measured every place; phase 2 (this) fixed the causes it found and turned the budgets into a
slow suite.

## Decision

- **Budgets** (R-3.6.154), measured from the input to the frame after the page stopped changing,
  in the release builds (desktop through tauri-driver under Xvfb; Chromium and WebKit), on the
  vault of app/scripts/perfVault.ts: a moved highlight or hover the next frame (33 ms at p95);
  typing on the next frame or the one after (33 ms median, 50 ms p95); clicks, switches, pages,
  dialogs 50 ms median / 100 ms p95; a write the list shows 150 / 250 ms; a 2,000-line note, tab
  or split 250 / 400 ms; drags and scrolls no frame over 50 ms, half within 20 ms. Searching and
  link cards include their deliberate delays (120 ms, 400 ms) until the owner answers on them.
- **`make perf`** runs the journeys and fails on a case over its budget; a slow suite the main
  session runs on an otherwise idle machine (as `make scale`), not part of `make check` (it needs
  the release builds and tauri-driver, and the numbers need a quiet machine).
- **What meets them so far:** memoised task rows with stable handlers, unchanged rows kept across
  reloads, the press hold only where rows move (decision
  2026-12-04-task-rows-are-memoised-the-list-hands-them-stable-handlers); loads by topic, shared
  and kept reads, the local graph on screen, the WASM task list as JSON (decision
  2026-12-04-loads-reload-only-for-the-changes-they-read); in the editor, the live view keeps what
  it drew when an edit or a cursor move changes nothing it depends on (the same active lines and
  the same links and formulas at the cursor: the drawn decorations are kept, or mapped through an
  edit within the active lines; a parse that says what the kept specs say draws nothing again),
  and the byte-to-UTF-16 map of each parse takes a fast path for ASCII and walks code units
  otherwise.

## Alternatives turned down

- **Parsing after a pause in typing instead of on every edit:** it would cut the editor's cost
  most, but R-3.6.49 promises a style the moment its markup is complete (a product decision);
  left for the owner.
- **Decorations only for the visible ranges (a view plugin):** CodeMirror takes block widgets
  (tables, embeds, diagrams) only from a state field, not a view plugin; keeping what was drawn
  reached the budget for typing in Chromium and WebKit without splitting the decorations in two.
- **Budgets in `make check`:** the release builds and a quiet machine are needed for numbers
  that mean anything; the gate runs beside other sessions' gates.

## Open (over budget on 2026-12-04, the next steps)

- A view or filter switch over a list of thousands of rows (Today/Upcoming/Inbox 70–80 ms, the
  By project view 136–155 ms, the status filter 150–180 ms): the core's query and the list's
  first render of the windowed rows; next: profile the query natively and render the first
  window before measuring.
- A write the list shows (tick, priority: about 190–270 ms): the core's write and the reloads
  that remain; the owner's answer on showing the change at once (optimistic) decides the rest.
- The detail panel on the desktop (100 ms; web 13–31 ms): its round trips over IPC.
- Desktop highlights at 29–38 ms on the By project view: the desktop measurements under Xvfb's
  software rendering carry about a frame more than the browsers'.
