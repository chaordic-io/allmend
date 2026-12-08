---
title: 'A run records its procedure''s version as a hash of its steps, and the app reads runs and decisions from the task detail'
date: 2026-12-01
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [format, ux]           # one or two of the spec's areas, e.g. invoicing
spec: ["3.1", "3.2", "3.3", "3.6", "3.10"] # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/session/tests/procedures.rs, crates/vault-core/src/format/procedure/tests.rs, crates/vault-mcp/tests/mcp.rs, crates/vault-cli/tests/cli.rs, app/src/shell/tasks/RunSection.test.tsx, app/src/shell/notes/procedures.test.tsx, app/src/test/e2e/procedures.e2e.ts]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

docs/proposals/procedures.md §Q1, answered (a) by the product owner on 2026-11-28 ("Take
recommendations on all."): a run's branches come from the procedure as it is when the branch is
chosen, "with a notice on the run when the procedure changed since it started". Steps 1 to 3 built
the branches but recorded nothing a later read could compare with, and the app (steps 4 and 5)
needed a run's progress, the decision it waits on, a decision's options and the pending branches
of a decision ticked in a plain editor, none of which the UI may work out by parsing markdown.

## Decision

- Starting a run writes `@procedure-version(<8 hex>)` on the run's task: the first 8 hex digits of
  the SHA-256 of the procedure's inputs and its main path's and sections' steps (dedented, `@id`s
  dropped, line endings made `\n`). A run is "changed" when that differs from the procedure's
  version now (R-3.1.81). Prose, the title, ids and line endings never make it differ.
- The task detail carries the run (`run: RunState`, for every task of a run) and a decision's
  `options` (R-3.10.44); MCP `get_task` and `allmend show` give the same `run` (R-3.3.104).
- "Continue the run" is the op `continue_run { task }`, which adds every pending branch of that run
  only, through the same `ops::then` composition `lint --fix` uses
  (decision 2026-12-01-a-decision-s-completion-and-its-branch-are-composed-by-a-lin).
- The offered procedures (§Q4 (a)) cross the bridges as `offeredProcedures(vault, project)`, so
  the app never orders them itself; a refused input value carries the refusal `invalidInput
  { input }`, so the start dialog marks that field.
- `procedure:<name>` matches a run's task by its `@procedure` path, path without `.md` or file
  name (R-3.2.35).

## Alternatives turned down

- Comparing the procedure's last change in version history with the run's start: history is
  pruned after `history_days` while runs last longer, the web keeps history per browser, and the
  notice would depend on the device rather than the files (CLAUDE.md: the files are the source of
  truth).
- Recording the start date on the run and comparing with the file's modification time: sync and
  other programs touch files without changing steps.
- Re-rendering the main path with the run's inputs and comparing it with the run's steps: the run's
  own edits (ticked steps, added branches, relative dates) make every run look changed.
- A hash of the whole note: a typo fixed in the prose around the steps would tell every run its
  procedure changed.
- A separate read for runs (`get_run`) beside the task detail: one more call per panel and per
  bridge for what the panel already loads.
- Matching `procedure:` by the procedure's title: the query evaluator sees one task at a time and
  would need the index's procedure titles; the file name is the title for every procedure the app
  makes.

## Conventions taken during the build

- The token's name `@procedure-version`, its 8 hex digits, and its place before `@procedure` (the
  canonical order of unknown keys). Runs started before this change have none and are never
  "changed" (assumed 2026-12-01, confirmed by the owner 2026-12-08).
- The "Continue the run" notice is on the run's panel, not a vault-wide banner; the decision dialog
  requires an option (assumed 2026-12-01, confirmed by the owner 2026-12-08; SPEC R-3.6.120, R-3.6.121).
