---
title: 'Desktop shell: accounts, sign-in, sign-up, sign-out, devices, TLS and the self-signed warning (step 4)'
proposal: docs/proposals/app-sync.md
status: ready                # draft | ready | building | built | blocked | dropped
owns: [app/src-tauri, crates/vault-cli/src, crates/vault-core/src/sync, Cargo.lock, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: [app-sync/01]    # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.4.28]             # the docs/SPEC.md section(s)
acceptance: [app/src-tauri/tests/accounts.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
---

## Brief

Build step 4: §3.1 "Accounts, sign-in and tokens", §3.11 "Security" (TLS rules; the self-signed
certificate warning with its SHA-256 fingerprint, pinned per server in the accounts file, warned
again on change, owner 2026-12-19), §4.1, §4.5, and the decision
2026-12-19-app-sync-sign-in-shared-with-the-cli-folders-linked-when-no-. The desktop shell (Rust,
app/src-tauri) keeps accounts in the OS keychain with the fallback file, shared with the CLI
(crates/vault-cli/src/remote.rs: move shared code into vault-core where both need it); Tauri
commands for sign-in, sign-up, sign-out, the device list and revoking. Test against a real
`allmend-server` (test-support), never a mock (E5): sign-in, sign-out, a revoked token signs out,
the self-signed warning and pin.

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
