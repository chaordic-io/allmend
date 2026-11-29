---
title: 'Blocked is a state worked out from @blocked-by, never a status'
date: 2026-11-29
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [format, query]        # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.70, R-3.2.4, R-3.2.34, R-3.3.78, R-3.4.7, R-3.6.69, R-3.10.29]
tests: [crates/vault-core/src/index/tests.rs, crates/vault-core/src/session/tests/blockers.rs, crates/vault-core/src/query/tests.rs, crates/vault-core/src/lint/blockers.rs, crates/vault-core/src/merge/tests.rs, crates/vault-mcp/tests/mcp.rs, crates/vault-cli/tests/cli.rs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

docs/proposals/agent-collaboration.md "Summary" 4 and build step 2 (accepted by the product owner
2026-11-27): "`@blocked-by(id)`, its own token … A task with an open blocker counts as Blocked
automatically (chip, `status:blocked`, lists); when every blocker is done it isn't blocked any
more — no file rewrite". Since then statuses became vault config with renameable, translated names
(R-3.1.65: "In progress", "Blocked", "Waiting" by default, de-DE "Blockiert", `[]` allowed), so
"counts as Blocked" can no longer mean "its status equals the string Blocked": a vault may have no
status called Blocked, or call it something else.

## Decision

The technical part, taken as the most conservative reading and marked `(assumed 2026-11-29, not
confirmed)` in the spec where it is user-visible, so the product owner can choose differently at
test build 3:

- **Blocked is a state of its own, never a status.** A task is blocked when it is open and one
  of its `@blocked-by` ids resolves (as `[[@id]]` does: the first task in path order with that
  `@id`, same vault) to an open task. It is never written to a file and never conflated with
  `@status`: `status_name`, `status:` terms, `group: status` and the status menu go by `@status`
  alone (R-3.2.34). The query language has `is:blocked`; it is not an `is:` term for R-3.2.4's
  default (`-is:blocked` still lists only open tasks). The app's chip is the catalogue's text
  ("Blocked by …"), not the vault's status name (R-3.6.69).
- **Worked out when asked, from the index, a lookup per edge.** The index keeps each task's
  `@blocked-by` values (in its records, cache layout 7) and, per id, the tasks naming it (the
  reverse edges, in its derived tables). Blocked, a row's blockers and a task's `blocks` are read
  from those tables at query time; nothing walks the chain, so cycles cannot loop, and nothing
  is precomputed that a change to the blocker's note would have to invalidate.
- **Cycles are found only by lint**, with an iterative Tarjan over the resolved edges (no
  recursion, linear), and reported as `blocker-cycle` warnings; the ops do not refuse writing one.
- **`@blocked-by` is a known, repeatable key** ranked after `@assign` (people-and-agents tokens
  together); it merges as a set (R-3.4.7); its values count as taken ids, so a new `@id` never
  turns some task into a missing blocker's task (R-3.1.42).
- **One write per change, ids on demand.** `add_blocker` gives the blocker an `@id` when it has
  none (its own line only) and adds `@blocked-by` to the task's line; `remove_blocker` and MCP
  `remove_blocked_by` remove one value (`FieldChange::RemoveValue`), leaving the set's other
  values and every other byte.

## Alternatives turned down

- **Derived Blocked as the vault's "Blocked" status** (show the status chip and match
  `status:Blocked` when blocked): breaks when the vault renames or drops that status, mixes a
  written fact with a computed one (a task would show a status its file doesn't have, and
  clearing it in the status menu would do nothing), and `status:` must stay exactly R-3.2.30.
- **Writing `@status(Blocked)` when a blocker is added, removing it when the last one closes**:
  the proposal rules out rewrites ("nothing to merge or undo"), and it would write into other
  tasks' notes on every completion.
- **Precomputing blocked per task in the index**: a blocker's completion would have to update
  every task naming it in other notes, which breaks the index's "a file contributes only its
  own facts" rule (R-3.2.19); the per-edge lookup is cheap enough (10,000 tasks with 30,000
  edges list `is:blocked` in well under R-3.2.28's 50 ms in a release build).
- **Making `is:blocked` an `is:` term for R-3.2.4**: `-is:blocked` would then list done tasks
  too, so `assign:agent:claude -is:blocked` would be an agent's whole history.
- **Refusing a cycle in `add_blocker`**: cycles arrive anyway through sync and hand edits, so the
  reading side must cope regardless; refusing in one writer only hides them. Lint reports them.

## Conventions taken during the build

- A cancelled blocker does not block, as a done one doesn't ("closed" is done or cancelled
  everywhere else, R-3.2.32, R-3.1.67) (assumed, R-3.1.70).
- A missing blocker (invalid id, deleted task, another vault's) does not block; lint warns
  `unknown-blocker`; the app shows it as missing (assumed, R-3.1.70).
- Values are read trimmed (`@blocked-by( t-8f2k )` resolves), each once.
- The MCP `update_task` refuses an `add_blocked_by` id no task has (`not_found`) and the task's
  own id (`invalid_input`); removing takes any value.
