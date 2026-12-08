---
title: An agent completes only a task it has claimed
date: 2026-12-07
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [agents, mcp]          # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.79, R-3.3.53]   # the docs/SPEC.md section(s)
tests:
  - crates/vault-core/src/ops/agent_completion_tests.rs
  - crates/vault-core/src/session/tests/completion.rs
  - crates/vault-mcp/tests/mcp.rs (r_3_3_79_an_agent_completes_only_a_task_it_has_claimed)
  - crates/vault-cli/tests/claims.rs (r_3_3_79_an_agent_s_done_needs_its_claim)
  - crates/allmend-server/tests/db/cases/mcp_http.rs (mcp_completes_only_a_claimed_task)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-07, after the ready rule
(2026-12-07-agents-claim-take-next-and-complete-a-task-only-from-its-sta.md): "Is it possible to
enforce a task to be claimed, before complete_task? Obviously does not affect humans using the
UI." Offered two options (1: require the claim and refuse otherwise; 2: complete claims
automatically), the owner chose: "We should require claim for agents."

Before this, the agent guide asked agents to claim before starting, but nothing checked it: an
agent could call `complete_task` (or `allmend done --as agent:…`) on any open task, including one
another agent held.

## Decision

An agent (the actor `agent:<name>`) completes an open task only while it holds it, as R-3.3.79
defines the holder: the standing claim's identity, else the task's assignees when it shows the
claim status (a status set by hand). Otherwise the completion is refused and nothing is written:
`claim_refused` with `data` `{reason: "not_claimed", hold}`, `hold` being who holds it
(`{by, instance, since, stale}`, as the `held` refusal gives it; `stale` is not worked out here
and is `false`) or `null` when nobody does. MCP's message adds "claim it first (claim_task), then
complete it" (nobody holds it) or "claim it once it is released (claim_task), or leave it to its
holder"; the CLI exits 7 with "…; claim it first (allmend claim <id> --as agent:<name>)" or
"…; claim it once it is released (allmend claim <id> --as agent:<name>)".

Every agent completion path checks it, on the note's current text inside the write (the standing
claim is read from history just before): MCP `complete_task` (with or without `option`, so a
procedure's decision is claimed before it is decided), which `allmend done --as agent:<name>` and
the server's `/mcp` call; and the session's ops as an agent: `Complete`, `CompleteSubtasks` (each
open subtask must be held) and `SetProjectStatus` with `complete_open` (each open task must be held;
all are checked before the first is written). No client sends those ops as an agent today; they are
covered so the rule has no back door.

The order of the checks (documented in `ops::AgentCompletion` and R-3.3.79):
1. a task already done or cancelled passes: completing a done one again only writes its Outcome
   (R-3.3.80), and nobody holds a closed task;
2. not ready (`not_ready`, the ready rule): claiming would not help before then;
3. not held by this agent (`not_claimed`).

`force` (`complete_task`'s `force`, `allmend done --force`) skips both 2 and 3: the operator's
escape hatch (assumed 2026-12-07, confirmed by the owner 2026-12-08). The guide tells agents not to pass it on their
own. People (a handle, the app's person, the CLI without `--as agent:…`) are never restricted.

Completing a task the agent holds works as before and ends the claim (the task is closed, so
nobody holds it). A repeating task's next occurrence is a new, unclaimed task: the agent claims it
when it is ready. `next --claim` then `done` passes.

- **Any instance counts** (assumed 2026-12-07, confirmed by the owner 2026-12-08): a task claimed by one copy of the
  agent (`--instance`, an MCP session) may be completed by another copy of the same agent. A claim
  keeps copies from taking each other's tasks; completing is the same agent finishing its work.
- **Subtasks** (assumed 2026-12-07, confirmed by the owner 2026-12-08): a subtask is completed only when it is held
  itself; the parent's claim does not cover it. The conservative reading, and one rule for every
  task. And since completing a task closes its open subtasks (R-3.2.41), an agent completing a
  task with an open subtask someone else holds is refused `not_claimed`, naming that holder, so
  completing a parent never ends another's claim (review question vault-core-format#1,
  recommended answer); subtasks nobody holds close with the parent. Turned down there: allowing
  it (the claim ends by derivation) and requiring every open subtask to be held by the agent
  (blocks closing a parent whose leftover steps nobody took).
- **Decision handoff** (R-3.3.80): a question task is answered by a person, who is not restricted.
  An agent giving an Outcome to a task already done needs no claim (check 1).
- **Editing the file** (`- [x]` by hand) is not refused: the files are the source of truth and an
  agent may edit them directly. The guide (version 25) now tells agents to complete through
  `allmend done` or `complete_task` rather than by ticking the line.

## Alternatives turned down

- **Claim automatically on completion** (option 2). Turned down by the owner. It would let an agent
  finish a task it never took, or one another agent holds, without anyone seeing it taken first.
- **Guidance only** (the guide says "claim before you start", nothing refuses). That was the state
  before; an agent that skips the claim is not caught, which is what the owner asked to enforce.
- **A parent's claim covers its subtasks.** Turned down as less conservative: it would let an agent
  complete subtasks assigned to others under a parent it holds.
- **Only the claiming instance may complete.** Would strand a task when an agent's process or MCP
  session restarts with a new instance; claims don't expire (R-3.3.79), so a person would have to
  release it first.

## Conventions taken during the build

- The refusal reuses `claim_refused` with a new reason, as `not_ready` did, so clients handle one
  refusal shape; the app's shapes map it to `conflict` with the refusal `claimRefused`, though the
  app's person never meets it.
- The check order puts `not_ready` before `not_claimed`: an agent told "claim it first" would only
  be refused `not_ready` by the claim.
- `ops::require_ready` is replaced by `ops::AgentCompletion`, which checks both rules on one task
  (and on a subtree for "Complete all subtasks"); the session builds it (`Session::agent_completion`).
- Each surface words its own hint: the core message names who holds it; MCP names `claim_task`, the
  CLI the `allmend claim` command.
