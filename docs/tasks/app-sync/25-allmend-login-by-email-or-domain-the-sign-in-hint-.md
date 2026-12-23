---
title: allmend login by email or domain; the sign-in hint names the lookup; loose ends of the build
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [crates/vault-cli, app/src/i18n/locales, app/src/test/e2e, app/src/platform/api.ts, app/src/core/live.ts, deploy/README.md, CLAUDE.md, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.6.174]            # the docs/SPEC.md section(s)
acceptance: [crates/vault-cli/tests/login.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-23T15:42:20.193Z'
base: d2c8779789bca42ce7c8ef2cf9af3f8d88bb0e26
built: '2026-12-23T16:08:13.416Z'
built-tree: 6d7a296c3dde8ce1d9b2471aa703732782a66b2c
units: [app-ui, app-ui-core, infra, vault-cli]
blocked-by:
---

## Brief

Loose ends the builders reported:
- `allmend login <email or domain>` uses vault-core's server lookup (/.well-known/allmend, GET /info),
  as the desktop sign-in now does (task 20); the address field's hint (accounts.serverHint) names the
  lookup, in all twelve catalogues.
- app/src/test/e2e/vault.e2e.ts: the conflict-card journey is still `needsCoreApi` (fixme) though the
  core API is built; run it on desktop (and on the web if it now lists conflicts).
- app/src/platform/api.ts and app/src/core/live.ts cite R-3.6.176 to R-3.6.179; R-3.6.179 does not
  exist: cite the rules that do.
- deploy/README.md links the new Tailscale guide (docs/guides).
- CLAUDE.md's opening still says only phases 1 and 2 are built: say what app sync added, briefly.

Read first: docs/proposals/app-sync.md (accepted; every question answered), CLAUDE.md, and the
decisions on app sync (`discipline decisions search app sync`). Mark anything the spec leaves open as
"(assumed <date>, not confirmed)" and report it.

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->

- `allmend login` takes an email address or a domain (crates/vault-cli/src/find.rs; R-3.3.61):
  looked up with `find_server`, then `GET /info` refuses a server that takes no password before
  the password is asked for. Assumed (R-3.3.61, marked): an email address given is the account's
  email when `--email` and `ALLMEND_EMAIL` are absent; the server found is named on stderr; a
  server found over plain `http` on another computer is refused (decision
  2026-12-23-allmend-login-looks-up-a-server-through-vault-core-s-find-se).
- accounts.serverHint names the lookup in all twelve catalogues (A98 updated).
- The R-3.6.24 conflict-card journey runs on desktop, web-chromium and web-webkit; the unused
  `needsCoreApi` helper is gone.
- live.ts and api.ts cite R-3.6.176 to R-3.6.178; deploy/README.md links the Tailscale guide;
  CLAUDE.md says what app sync added.
