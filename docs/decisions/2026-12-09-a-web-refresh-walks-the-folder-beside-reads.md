---
title: 'A web refresh walks the folder beside reads'
date: 2026-12-09
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.12.3, R-3.6.154]  # the docs/SPEC.md section(s)
tests: [crates/vault-wasm/js/test/wasm.test.ts, crates/vault-wasm/js/test/client.test.ts]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

`make perf` with five large vaults (the `scale:` case, owner 2026-12-09: "We should make sure that it
works on large single vaults, and large multivaults"): on the web build in WebKit, opening a project
from the Projects page took 118 ms, but 2 of 8 samples took 230 and 290 ms (p95 over its 250 ms
budget), always the 4th and 7th, one every 3 s. The web app refreshes every vault every 3 s
(R-3.12.3); the client runs one call at a time (R-3.12.4), and the refresh's walk of a large vault's
folder held up every read queued behind it, so a click landing during it waited.

## Decision

- The walk is made beside the client's queue (`WebVault.listFolder`), then taken in, in the queue
  (`WebVault.refreshFrom`). Reads and writes asked during the walk don't wait for it.
- A walk is taken in only if nothing changed in the tab's storage since it began: a generation
  counter moves when a flush starts and when it ends, and when a walk is taken in; a walk made at
  another generation, or with changes pending, is not used, and the storage is walked again in the
  queue (the old refresh). So a note this tab wrote during the walk, which the walk missed, is never
  taken for one removed outside the tab, and an older walk never undoes a newer one.

## Alternatives turned down

- **Skip a timer tick shortly after input:** moves the stall rather than removing it; a click right
  after a tick still waits.
- **Refresh less often:** changes made in another tab or by an agent come in later (R-3.12.3).
- **Apply a walk made during a write and re-check the "gone" files:** more cases to get right; the
  fallback to the old walk-in-the-queue is already correct, and is rare (a write during a walk).

## Conventions taken during the build

- `WebVault.refresh` stays (a walk in the queue); the client uses `listFolder` + `refreshFrom`.
- A refresh can now enter the queue after calls asked after it (it waits for its walk first);
  R-3.12.4's one call at a time still holds.
