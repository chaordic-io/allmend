---
title: 'The desktop shell runs one sync link thread per open vault and restarts a server''s vaults on sign-in changes'
date: 2026-12-21
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync, app]            # one or two of the spec's areas, e.g. invoicing
spec: [R-3.4.35]                     # the docs/SPEC.md section(s)
tests: [app/src-tauri/tests/vaults_sync.rs, app/src-tauri/src/sync/status.rs]                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/04            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

App sync step 5: one `SyncRunner` per connected vault (§3.3), status events per vault, and signed out (§Q6) and access lost (§3.4) shown without stopping the vault.

## Decision

Each open vault holds a `Link` in its `OpenVault`: a thread that owns the vault's `SyncRunner` (its rounds `Receiver` is not `Sync`), polls the runner's results and the shell's signals (local change, sync now, stop) every 100 ms, and publishes a `syncStatus` core event with the vault id only when the shown state changed. Without a sign-in the thread shows `offline` with reason `signedOut` and the waiting count, recounted on every local change, and runs no runner. A 401 forgets the sign-in (only when the token is still the one it used) and restarts the vaults of that server; sign-in, sign-up, sign-out, an own device revoked, and a certificate accepted or forgotten restart them too (`reconnect_server`). Focus and wake call `sync_now` on every link; a wake is a 15 s timer tick whose wall clock moved more than 30 s past it. The wire form puts signed out and access lost under `offline` with a `reason`, so the UI's existing states keep working.

## Alternatives turned down

- One shell-wide sync thread for every vault: a slow server would hold up the others, and the runner is per vault already.
- Separate `signedOut` and `accessLost` states on the wire: needs every UI consumer of the five states (the sidebar indicator, the fake core) changed in the same step, outside this task's paths; recorded as an assumption for the UI task.
- Running the runner while signed out: every round would fail with 401 and log; there is nothing it can do until a sign-in.
