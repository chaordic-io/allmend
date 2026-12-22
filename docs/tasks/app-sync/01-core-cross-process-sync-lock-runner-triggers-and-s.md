---
title: 'Core: cross-process sync lock, runner triggers and status per vault (step 1)'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [crates/vault-core/src/sync, crates/vault-core/src/vault/fs, crates/vault-core/tests/syncclient, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.4.21, R-3.4.26]   # the docs/SPEC.md section(s)
acceptance: [crates/vault-core/src/sync/tests.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-21T20:45:39.495Z'
base: 1c44d77d84bc334f2f99bf79147be5865f7fdbd7
built: '2026-12-21T21:19:51.456Z'
built-tree: 9c75befb51d9fb8ee92a080cb0ead9ac3f858306
units: [vault-core-sync, vault-core-vault-history]
blocked-by:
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

- `crates/vault-core/src/sync/tests/lock.rs` (a module of the acceptance file `sync/tests.rs`):
  - `r_3_4_21_a_client_in_another_process_holds_the_folder_s_sync_lock`: the test binary runs
    itself as a second process that holds the folder's sync lock; the in-process client's
    `try_sync` skips with the status unchanged and its `sync` waits until the other process lets
    go (regression: fails with the per-client lock alone);
  - `r_3_4_21_two_clients_on_one_native_folder_never_sync_at_once`: two clients with their own
    `NativeFs` on one folder; inside one's round the other skips and its explicit round waits;
  - `r_3_4_21_a_confirmed_write_waits_for_the_folder_s_sync_lock`,
    `r_3_4_21_the_memory_storage_s_sync_lock_is_one_holder_at_a_time`;
  - `r_3_4_26_a_runner_round_that_finds_the_lock_taken_skips_and_tries_again` (no result, no
    error status, the round runs once the lock is free);
  - `r_3_4_26_the_runner_syncs_at_least_every_interval`,
    `r_3_4_26_no_interval_round_after_a_failure_a_retry_cannot_mend`;
  - `r_3_4_26_signed_out_and_access_lost_are_states_of_their_own` (401, 403/404; offline keeps
    its pending count; edits kept).
- `crates/vault-core/src/sync/http.rs` `r_3_4_26_an_event_stream_silent_for_too_long_ends`: a
  local server that sends one keep-alive and then stays silent on an open connection; the stream
  ends with an offline error after the silence timeout (checked to fail without the timeout: it
  waited 30 s and then saw the stream end, not an error).
- Every earlier test in `sync/tests.rs` unchanged and green; the three that build `RunnerOptions`
  field by field add `..RunnerOptions::default()` for the new `interval`.

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->

- Decision `docs/decisions/2026-12-21-one-client-syncs-a-folder-at-a-time-through-a-sync-lock-file.md`:
  `Fs::sync_lock(wait)` (kernel lock on `.allmend/local/sync/sync.lock` natively, in process for
  memory, granted by default elsewhere); `SyncClient::try_sync`/`try_sync_async`; `SyncStatus::
  SignedOut` and `AccessLost`; `SyncError::Locked`; `RunnerOptions::interval` (5 minutes);
  `sync::EVENT_SILENCE` (30 s) on the HTTP event request.
- Spec: R-3.4.21 (the lock across processes), R-3.4.26 (the new states, the interval round,
  `sync_now` on focus and wake, the skipped round, the stalled stream); docs/spec/04-sync.md
  "Notify".
- Conventions taken: the interval round stands down after a failure a retry cannot mend (signed
  out, access lost), following R-3.4.26's existing rule for such failures; a skipped round sends
  nothing on `rounds()`; the lock file is named `sync.lock`. The guard is a plain
  `Box<dyn Send + Sync>` (alias `SyncLockGuard` in `vault::fs`) because `vault/mod.rs`, where
  the `fs` types are re-exported, is outside this task's paths.
- Nothing the proposal marks "(verify)" concerns this step. The reqwest behaviour the stall
  timeout rests on (a blocking request's timeout bounds each body read) was read in reqwest
  0.13.5's source (`blocking/response.rs`, `Read for Response`) and is pinned by the test above.
