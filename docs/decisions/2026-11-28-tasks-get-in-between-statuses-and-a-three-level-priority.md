---
title: 'Tasks get in-between statuses and a three-level priority'
date: 2026-11-28
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [format, ux]           # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.16, R-3.1.18, R-3.1.46, R-3.1.65, R-3.1.66, R-3.2.7, R-3.2.25, R-3.2.30, R-3.4.6, R-3.6.57, R-3.6.58, R-3.6.59, R-3.7.6, R-3.10.24]
tests: [crates/vault-core/src/session/tests/statuses.rs, crates/vault-core/src/ops/tests.rs, crates/vault-core/src/query/tests.rs, crates/vault-core/src/merge/tests.rs, crates/vault-core/tests/format/props.rs, crates/vault-core/tests/sync/main.rs, crates/vault-mcp/tests/mcp.rs, crates/vault-cli/tests/cli.rs, app/src/shell/tasks/StatusMenu.test.tsx, app/src/shell/tasks/priority.test.ts, "app/src/test/e2e/vault.e2e.ts (status menu, priority keys)"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Accepted with the product owner in chat on 2026-11-27 (as recommended), summarised then as below;
built in the statuses + priority round on 2026-11-28, with project archiving
(docs/proposals/project-archiving.md).

## Decision

- **Statuses: only the in-between states are defined.** Defaults In progress, Blocked and Waiting,
  defined (and renameable) in the vault's `config.toml`; written in the file as `@status(<name>)`.
  The checkbox ends stay as they are: `[ ]` to do, `[x]` done, `[-]` cancelled; ticking a task stays
  one click and clears any `@status`.
- **One status menu** (key `s` on a task) lists the vault's statuses and Cancelled (corrected
  2026-11-28: it listed To do and Done too, against the product owner's words; see
  2026-11-28-the-status-menu-offers-only-the-in-between-statuses-and-canc.md);
  status can be set from the "Add task" row, capture, row hover actions, the task panel, and by
  editing the markdown.
- **Cancelled tasks** show greyed and struck through, with a chip, in the All and Done lists.
- **Queries and lists:** `status:<name>` in the query language and `group: status`; a board view
  comes later.
- **Priority: three levels,** `@p(high)`, `@p(medium)`, `@p(low)`; no token means none. Capture
  keeps `p1`–`p3` and `!1`–`!3` as shortcuts; keys `1`–`3` on a task set it (the same key again
  clears it). `@p(1)`–`@p(4)` is no longer the format: nothing is released, so no migration.

## Alternatives turned down

- Statuses replacing the checkbox: a status field for every task, and ticking would no longer be
  one click.
- Four numbered priority levels (the 1–4 of Todoist): three named ones read better in the file
  for people and agents.

## Confirmed with the build

The points the build had to settle, marked in the spec and confirmed by the product owner
("as recommended", 2026-11-28): `@status` first in the canonical token order; `p:>=medium` is high
and medium; `group: status` orders To do, the vault's statuses, undefined names, Done, Cancelled;
`statuses` is written back to `config.toml` only when the file has the key; a tick typed by hand
keeps its `@status`, which is ignored; status-menu toasts and the capture status button's default
as in R-3.6.57.
