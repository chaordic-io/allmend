---
title: 'An MCP claim_confirm refused for the server''s certificate says what is wrong with the certificate'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [crates/vault-mcp, crates/vault-cli/src, crates/vault-cli/tests, docs/SPEC.md docs/spec docs/decisions docs/DECISIONS.md docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.3.62, R-3.4.33]   # the docs/SPEC.md section(s)
acceptance: []               # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-25T20:26:41.219Z'
base: a0d01a905b6c7d92c0ed453aab871873d147caa8
built: '2026-12-25T20:48:15.096Z'
built-tree: 364ea60292c07d208e0e7f812f5ea87c7ff76467
units: [vault-cli, vault-mcp]
blocked-by:
---

## Brief

Task app-sync/37 made the CLI trust the certificate the app pinned (R-3.3.62), with
vault_core::sync::account::tls. Its builder reported one gap: when a confirmed claim in the MCP
(`claim_confirm`) fails because the server's certificate is refused, vault-mcp shows its generic
error, not the certificate's problem as the CLI's commands word it. The pin is honoured; only the
message is unspecific. Word it as the CLI does (self-signed, changed, expired, wrong name, untrusted
issuer, with the fingerprint), with a test against a TLS test server, as the CLI's tests do.

<!-- What to build, precisely enough for an agent that knows nothing else: the proposal's build step,
the spec sections and decisions it rests on, and what done looks like (the acceptance tests). -->

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->
