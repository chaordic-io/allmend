---
title: The web app reports nothing while its page is going away
date: 2026-12-23
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux/platform]          # one or two of the spec's areas, e.g. invoicing
spec: ["R-3.12.8", "R-3.6.35"] # the docs/SPEC.md section(s)
tests: ["app/src/platform/webAccounts.test.ts: reports nothing while the page is going away, and again once it is back (R-3.12.8)"]
superseded-by:               # set later: the file of the decision that replaced it
from:                        # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The web end-to-end journey "after the browser's storage is wiped, signing in again downloads the
vault from the server" (app/src/test/e2e/offlineWeb.e2e.ts) failed now and then on WebKit under
load: the server logged a client error `internal` for `syncRound`. A round was in flight when the
page navigated away (to `/healthz`, before the wipe), and WebKit stopped it as the page left: the
round's Web Lock was refused with `InvalidStateError` "Responsible document is not fully active",
or its promise rejected with "Promise was rejected because the browsing context is going away".
The runner reported what the round threw, and a DOMException carries no core code, so it was
`internal` (R-3.6.35: a bug or a broken invariant), which it is not.

## Decision

The web platform's `reportError` (app/src/platform/web.ts) reports nothing from the page's
`pagehide` until a `pageshow` brings it back (navigated away from, closed, or in the back-forward
cache). What the browser stops as it tears the page down is no bug of the app's; a round that did
not run runs again on its next trigger once the page is back (R-3.12.10), and a page that does not
come back has nothing left to run. Recorded in R-3.12.8.

## Alternatives turned down

- Classifying the Web Lock's `InvalidStateError` as `unavailable` in vault-wasm's `webLocker`:
  built first, and a second form of the same teardown ("the browsing context is going away", from
  a different call) still got reported. Any browser API the round awaits (the lock, OPFS,
  IndexedDB, fetch) can be stopped as the page leaves; one guard where reports leave the page
  covers them all, where one classification per API would not.
- Skipping the report in the sync runner only: the same teardown can fail any other call in
  flight (the refresh timer, a UI call), which reports through the same port.

## Tried and abandoned

- The `webLocker` classification above (see the first alternative).
