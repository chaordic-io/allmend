---
title: 'Hosting: the operator''s Server page; vault move between SaaS and self-hosted with history (step 13)'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [crates/allmend-server, app/src, crates/vault-cli/src, deploy, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: [app-sync/11]    # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: []                     # the docs/SPEC.md section(s)
acceptance: [crates/allmend-server/tests/db/cases/vault_move.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-22T15:32:59.048Z'
base: 21b3a48965dde192e9e70ef840d8d987b0020cb3
built: '2026-12-22T16:14:05.292Z'
built-tree: acd967487c525ed4a264b3ee961bea6fd7dd0119
units: [app-ui, app-ui-core, infra, vaultd, vaultd-db, vaultd-http]
blocked-by:
---

## Brief

Build step 13: §3.16's operator "Server" page, and moving a vault between SaaS and self-hosted with
its history (export, then Upload), covered in the smoke run.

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

- crates/allmend-server/tests/db/cases/vault_move.rs (SQLite and Postgres, real SeaweedFS): a move
  to another server keeps files and every change; moving back marks the other people of the
  server as moved and keeps the importer's own; lost versions fold, a lost current file is
  refused and leaves nothing; broken archives (cut, headless, tampered, stale, not JSON, empty)
  leave nothing; access (stranger 404, viewer exports, agent tokens refused, vault quota); the
  operator's accounts list; the binary's `export` and `import`.
- crates/allmend-server/src/moving/tests.rs: plan cases, opening batches, the actor rule, the
  line splitter, safe export paths; property tests: lines don't depend on chunks, and any plan
  ends at the source's files with the tail replayed unchanged.
- isolation.rs: export added to the cross-vault list.
- app: webServer.test.ts, webAccounts.test.ts, ServerPanel.test.tsx (with a fast-check property for
  the file name).

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->

Spec: R-3.8.23 (the operator), R-3.8.24 (the history archive, export and import), R-3.6.175 (the
Server page); docs/spec/05-server.md "Backups", "Moving a vault between servers",
"Administration"; docs/spec/06-ux.md Settings. Decision
2026-12-22-a-vault-moves-between-servers-as-a-json-lines-history-archiv.

- Server: crates/allmend-server/src/moving.rs (archive, line splitter, `plan`, actor rule, export
  stream, import), src/http/moving.rs (`GET /vaults/{id}/export`, `POST /vaults/import`,
  `GET /server/accounts`), `GET /me`'s `operator`, src/db/operator.rs, `allmend-server export` and
  `import` (src/cli.rs), problem codes `invalid_archive` and `archive_incomplete`.
- App: the Server page (app/src/shell/settings/ServerPanel.tsx) under a signed-in server's row in
  Settings → Accounts, through optional `AccountsApi.serverPage?/exportVault?/importVault?` that
  the web platform fills (app/src/core/webServer.ts); 20 strings in the twelve catalogues.
- Smoke: deploy/smoke.sh exports the smoke vault over HTTP, imports it as a new vault and checks
  the history and files byte for byte and `allmend-server verify` on it.
- "(to verify in the build: the history archive's import)" (proposal §3.16): there was none; built
  and tested here (vault_move.rs), so not an assumption.

Assumptions (marked in the spec):
- The operator is the first account (oldest, then id); no stored role.
- The operator only lists accounts: sign-up mode stays in the config file, no account removal or
  disabling, no storage use shown.
- Export is any member's who can read the vault, not owners only.
- An imported change naming another account or device of the importing server is recorded as
  `moved-<id>`; the importer's own ids and unknown ids stay.
- Versions GC removed at the source fold the history before them into opening revisions by the
  importer; an archive without a current content is refused.
- The Server page is in the web app only for now (the desktop's needs shell commands, outside this
  task's paths).
- After an import the vault is opened from "Open from server…", not at once.

Not run here: `make smoke` (needs `make image`, the slow suite the main session runs).

