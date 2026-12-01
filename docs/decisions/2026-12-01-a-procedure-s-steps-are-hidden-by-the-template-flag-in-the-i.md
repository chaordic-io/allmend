---
title: 'A procedure''s steps are hidden by the template flag in the index, and a run''s state lives in its own text'
date: 2026-12-01
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [format]               # one or two of the spec's areas, e.g. invoicing
spec: ["3.1", "3.10"]        # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/format/procedure/tests.rs, crates/vault-core/src/ops/procedure/tests.rs, crates/vault-core/src/session/tests/procedures.rs, crates/vault-core/src/lint/tests.rs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Building procedures steps 1 to 3 (docs/proposals/procedures.md). The task asked that a procedure's
own step list not count as the vault's tasks until a run is started, reusing the template
mechanism ("a flag in the index, don't build a second one"), and that a run be continued from the
files alone (CLAUDE.md: the markdown files are the source of truth).

## Decision

- The index's per-file flag that keeps a template's tasks out of the derived tables (R-3.1.75) is
  generalised to `Index::hides_tasks(entry)`: a note in the templates folder **or** a note whose
  frontmatter `type:` is `procedure` (R-3.1.77). It is computed from the file's own record when it
  is added and removed, so a note that becomes a procedure (its frontmatter changes) leaves the
  lists with the same upsert that parses it. `Index::tasks_hidden(path)` answers it for the
  session's search and listings; lint and `lint --fix` strip the same notes' tasks in one helper
  (`without_template_tasks`), and lint's `{{…}}` link exemption covers both.
- Everything a run needs later is in its own text: `@procedure(<vault path>)` on the run's task
  (rewritten by renames and folder moves with the links), its inputs as `Inputs:` bullets under it,
  every task's `@id`, `@blocked-by` for the waits, and `@continued` on an option whose branch is in
  the run. Nothing is kept in the index, a cache or the session; dropping them and reopening gives
  the same behaviour, and `lint --fix` continues a run decided in a plain editor from the text alone.
- Expansion reuses the template code (`strip_ids`, `expand_variables_with`, `dedented_block`,
  `relative_date`), with the inputs as extra variables (`template::expand_variables_with`).

## Alternatives turned down

- A second index of procedure notes beside the template flag: two mechanisms for one rule.
- Keeping a run's inputs or its expanded branches in the index or a `.allmend/` file: state outside
  the files, lost when the folder syncs elsewhere.
- Reading the inputs back from the run's title or steps: not reliable once a person edits them.
- Copying every branch into the run at start (proposal §Q1 (c)): turned down by the product owner.

## Conventions taken during the build

- `@procedure` and `@continued` are unknown keys to R-3.1.16 (no canonical position, kept as any
  unknown token is); only the procedure code reads them.
