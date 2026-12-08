---
title: 'Agents claim, take next and complete a task only from its start, else its due'
date: 2026-12-07
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [agents, mcp]          # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.79, R-3.3.53]   # the docs/SPEC.md section(s)
tests:
  - crates/vault-core/src/ops/ready_tests.rs
  - crates/vault-core/src/session/tests/ready.rs
  - crates/vault-mcp/tests/mcp.rs (r_3_3_79_an_agent_claims_and_completes_a_task_only_once_it_is_ready)
  - crates/vault-cli/tests/claims.rs (r_3_3_79_an_agent_claims_and_completes_only_from_the_start_or_due, r_3_3_79_a_next_claim_and_done_loop_on_a_monthly_task_stops_after_one_occurrence)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-07: "One thing, maybe for the MCP, not sure: is there a way of
instructing/guiding Agents to not claim or work on any recurring tasks, until the due date?
Basically, if I have a task marked "1st day of the month, every month", I don't want it to start
an infinite loop of taking each subsequent next instance of the task." Then: "Ok, so the rule
might be: do not claim a task until its start date OR due date is today. If no start date is set,
the due date is the start date. This also applies to any timings. This also covers recurring tasks
nicely I believe?"

Before this, `allmend next --for agent:<name> --claim` offered any open task assigned to the agent,
so an agent looping `next --claim` then `done` on a monthly task completed this month's occurrence,
was offered the next one (inserted by the completion) straight away, and so on without end. The
regression test reproduces it: five rounds, five occurrences.

## Decision

A task is *ready* for an agent from its start, `@start`, else its due, `@due` (owner). A date is
ready from the start of that day in the vault's `timezone` (the first instant of the day where a
clock change skips midnight); a time from that instant ("This also applies to any timings",
owner); a floating time is read in the vault's `timezone`. A task with neither is always ready;
an overdue one is ready. One function in vault-core decides it (`ops::ReadyClock`, `ready_at`,
`ready_instant`), with the vault's zone and the moment injected.

- **Claims** (owner): an agent's claim of a task not ready yet is refused, `claim_refused` with
  `data` `{reason: "not_ready", ready_at, local, timezone, from}`: `ready_at` the instant in UTC
  (RFC 3339), `local` the value it is ready from as shown in the vault's zone (a date stays a date,
  `2027-01-01`; a time is the local date and time, `2027-01-01T09:00`), `timezone` that zone's
  name, `from` `start` or `due`. CLI exit 7, "the task isn't ready until 2027-01-01
  (Europe/Berlin, its due date): …". It comes after the other `force`-able reasons (done,
  cancelled, blocked, another status) and, like them, `force` overrides it; the mode and a holder
  still come first.
- **`next`** (owner): `allmend next --for agent:<name> [--claim]` offers an agent only ready tasks.
  MCP has no `next` tool; `claim_task` refuses as above.
- **Completions** (assumed 2026-12-07, confirmed by the owner 2026-12-08): an agent's completion of an open task not
  ready yet (MCP `complete_task`, `allmend done --as agent:<name>`) is refused the same way, so an
  agent that completes without claiming can't loop through the occurrences either. `complete_task`
  gets `force` and `allmend done` gets `--force`, consistent with `claim_task`; completing a task
  already done or cancelled (which only writes an Outcome, R-3.3.80) is not checked.
- **People** (assumed 2026-12-07, confirmed by the owner 2026-12-08): a person (a handle, the app's person, the CLI
  without `--as agent:…`) is never refused for this.
- **The guide** (version 24): "Don't claim, work on or complete a task before it is ready …; a
  repeating task's next occurrence waits for its day", in the AGENTS.md block, and a "Don't" in the
  full guide's rules; MCP's `claim_task` and `complete_task` descriptions say it too.

No proposal: a small rule change, recorded here.

## Alternatives turned down

- **Only repeating tasks wait.** The owner's rule covers every task with a start or due, which
  covers repeating ones ("This also covers recurring tasks nicely"); a rule for `@every` alone
  would let an agent take next week's one-off task today, and an indexer-generated or hand-copied
  occurrence without `@every` would slip through.
- **A per-agent config switch** (`[agents.<name>] wait_for_start = true`). The owner stated the
  rule for agents in general; a switch adds a setting to explain and a default to get wrong, and
  the loop it prevents is never wanted. `force` covers the deliberate exception per call.
- **Restricting people too.** A person who takes or ticks off a task early does so on purpose; the
  app's Take this and Complete stay as they are (assumed, not confirmed: the owner spoke of agents).
- **Guidance alone** (the guide asks agents to wait, nothing refuses). An agent that misreads or
  ignores the guide would still loop; the refusal is the loop breaker, the guide explains it.

## Conventions taken during the build

- The vault's `timezone` decides (as for MCP's times and comments), not the caller's zone, so every
  device judges a task alike; an unknown `timezone` falls back to the session's zone.
- An overdue occurrence is ready, so an agent catching up on missed occurrences of a repeating task
  (counted from its due date, R-3.1.33) takes each one until the next is in the future; the loop
  stops there.
- The completion refusal uses `claim_refused` (reason `not_ready`) rather than a new error code, so
  clients handle one refusal shape; the app's shapes map it to `conflict` with the refusal
  `claimRefused`, though the app's person never meets it.
