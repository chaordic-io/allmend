---
title: 'Core, MCP, CLI: an unknown project is reported in the capture preview, created or dropped on save, refused on field routes'
proposal: docs/proposals/open-vaults-and-unknown-projects.md
status: ready                # draft | ready | building | built | blocked | dropped
owns: [crates/vault-core, crates/vault-mcp, crates/vault-cli, docs/spec/03-mcp-cli.md] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.7.15]             # the docs/SPEC.md section(s)
acceptance: [crates/vault-core/src/session/tests] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
---

## Brief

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
