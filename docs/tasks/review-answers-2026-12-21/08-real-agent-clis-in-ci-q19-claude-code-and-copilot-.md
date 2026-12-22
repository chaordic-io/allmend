---
title: 'Real agent CLIs in CI: Q19, Claude Code and Copilot CLI pinned, required in CI'
proposal: docs/proposals/review-answers-2026-12-21.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [.github/workflows, deny.toml, app/src-tauri/tests, .agents/ENVIRONMENT.md, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: []                     # the docs/SPEC.md section(s)
acceptance: [app/src-tauri/tests/connect_cli.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-22T06:26:37.452Z'
base: 0155f29a3a991347acf4c6e137f717a4fad1581d
built: '2026-12-22T06:45:14.768Z'
built-tree: 07ce14782103061587f749dd13b16422b26ddd10
units: [app-shell, dependencies]
blocked-by:
---

## Brief

Build the owner's answers to Q19 in docs/proposals/review-answers-2026-12-21.md (each question,
with its file, example and options, is quoted there, with the answer under it; the unit's history is in
`discipline review show <unit>`). Decision: docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md.
For each: a regression test that fails without the change, the change, and the spec text the
question names (cite the decision there). CLAUDE.md rules hold (minimal writes, never lose an edit,
tests for everything, twelve catalogues written for each market where a string changes).

The CLIs are proprietary: add their licence exceptions where the licence checks read them (deny.toml / `make app-licences`), installed in the CI workflow only, pinned to exact versions, never in package.json. Record the decision on the supply-chain side (versions, where installed, why).

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->

- `app/src-tauri/tests/connect_cli.rs`: `CONNECT_CLIS=required` makes a missing `claude` or
  `copilot` fail its test instead of skipping it. Any other value fails, so a typo can't switch it
  off. Copilot's listing now goes through the same check. New tests:
  `q19_connect_clis_required_fails_for_a_missing_cli_ci_installs`,
  `q19_an_unknown_connect_clis_value_fails_rather_than_skips` and
  `q19_ci_installs_the_agent_clis_pinned_in_the_workflow_only_with_their_licence_noted`. The last
  one checks that the workflow, `deny.toml` and the npm manifests agree.
- `.github/workflows/check.yml`: the gate job installs `@anthropic-ai/claude-code@2.1.353` and
  `@github/copilot@1.0.129` into `$RUNNER_TEMP/agent-clis`, checks the versions and runs
  `make check` with `CONNECT_CLIS: required`.
- `deny.toml`: one `# ci-only:` line per CLI with its licence.
- R-3.6.75 in docs/SPEC.md and .agents/ENVIRONMENT.md describe this. Decision:
  2026-12-22-the-agent-clis-are-installed-pinned-in-ci-only.
- Conventions taken without asking (in that decision): the releases of 2026-12-18 rather than the
  same-day newest, `--before` to freeze Copilot CLI's ranged dependency, and the exception written
  as comment lines in `deny.toml`, since neither licence check reads tools that aren't in a lockfile.
