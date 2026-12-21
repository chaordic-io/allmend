---
title: 'Core: cross-process sync lock, runner triggers and status per vault (step 1)'
proposal: docs/proposals/app-sync.md
status: ready                # draft | ready | building | built | blocked | dropped
owns: [crates/vault-core/src/sync, crates/vault-core/src/vault/fs, crates/vault-core/tests/syncclient, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.4.21, R-3.4.26]   # the docs/SPEC.md section(s)
acceptance: [crates/vault-core/src/sync/tests.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
---

## Brief

Build step 1 of the proposal: §3.3 "The sync loop in the app" and §3.4's states, in vault-core.
- A lock shared across processes per vault folder, in `.allmend/local/sync/` (through the `Fs`
  trait: native takes a kernel file lock as `vault/fs/native.rs` does for `write.lock`; memory and
  web filesystems grant it in process). Rounds and confirmed writes take it. A runner round that
  finds it taken skips and retries with backoff without changing the status to an error; an
  explicit `sync()` (the CLI) and a confirmed write wait for it. Two `SyncClient`s on one folder in
  two processes (or two test clients on one native folder) never run rounds at once.
- `SyncRunner`: a round at least every 5 minutes (configurable in `RunnerOptions`); an event stream
  that hears neither an event nor a keep-alive for twice the server's keep-alive interval (15 s)
  is reopened (the HTTP transport's event read gets a timeout); `sync_now` stays the hook the shell
  calls on window focus and wake.
- `SyncStatus` gains `SignedOut` (401) and `AccessLost` (403/404), so the shells can show §3.4's
  states; offline keeps its pending count. Keep `SyncReport`'s skipped and too-large files.
- Spec 3.4.1 (R-3.4.21 "one client syncs a vault at a time" now across processes, R-3.4.26).

Read first: docs/proposals/app-sync.md (accepted; every §Q answered in "Q-a. Answers"), its
§5 "Tests and verification" and §3.14 "Spec changes in the build steps", CLAUDE.md, and the
decisions of 2026-12-19 and 2026-12-21 on app sync (`discipline decisions search app sync`).
Already built: step 8 (async `AsyncTransport`/`SyncClient::sync_async`, `block_on`; commit dab4780)
and step 3 (server: session cookie R-3.8.17, `POST /client-errors` R-3.8.18, `[web] dir`
R-3.8.19; commit b7c921b). Update the spec where behaviour changes, record conventions as decisions
or in "Built", and mark anything the proposal says "(verify)" that you could not verify as an
assumption (`discipline assumptions add`).

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->
