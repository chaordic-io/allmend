---
title: allmend login by email or domain; the sign-in hint names the lookup; loose ends of the build
proposal: docs/proposals/app-sync.md
status: ready                # draft | ready | building | built | blocked | dropped
owns: [crates/vault-cli, app/src/i18n/locales, app/src/test/e2e, app/src/platform/api.ts, app/src/core/live.ts, deploy/README.md, CLAUDE.md, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.6.174]            # the docs/SPEC.md section(s)
acceptance: [crates/vault-cli/tests/login.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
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
