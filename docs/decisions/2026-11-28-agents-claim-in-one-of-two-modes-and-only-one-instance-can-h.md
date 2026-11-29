---
title: 'Agents claim in one of two modes, and only one instance can hold a claim'
date: 2026-11-28
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [mcp, ux]              # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.79, R-3.4.30, R-3.6.70, R-3.10.30, R-3.13.8]
tests: [crates/vault-core/src/session/tests/claims.rs, crates/vault-cli/tests/claims.rs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Product owner, 2026-11-28: "we should be able to claim in two ways: agents allowed to claim any task
not assigned, agents only allowed to claim tasks assigned to them (but still needs claim safety,
because we might have multiple instances)." Offered a design with three questions (where the mode
is set, its default, stale claims); answer: "your recommendations".

## Decision

Extends docs/proposals/agent-collaboration.md §3 (the conditional claim), built in its step 3.

- **Two claim modes per agent:** `unassigned` (any open task nobody has, or one assigned only to
  this agent) and `assigned` (only tasks a person assigned to this agent).
- **Where it is set:** on the agent token in a shared vault, by an owner, beside its role; for a
  local agent, per agent name in `config.toml` (for example `[agents.claude] claim = "unassigned"`).
- **Default:** `assigned`, the conservative one; widened per agent.
- **Instances:** a claim succeeds only if the task is not In progress already, as one compare-and-swap
  through the core (and committed by the server when one is set). Each instance has its own identity
  in history (`agent:<name>` plus an instance id, from `--instance` or one per session); the task
  line keeps `@assign(agent:<name>)`. The same instance claiming again is a no-op; another is refused
  with who holds the task and since when.
- **Stale claims:** no automatic expiry. A claim is released explicitly ("Release claim" in the app,
  `mimirbase release <task>`, MCP); a claimed task unchanged for a set time (2 hours by default) is
  shown as stale, so a person can release or reassign it.

## Alternatives turned down

- Claims that lapse after a time so another instance takes over: a slow but healthy instance would
  lose its task mid-work; explicit release first, revisit with real use.
- `unassigned` as the default: an agent would start on work nobody gave it.
- The instance id in the task line (`@claimed(…)`): clutters the file people read; history already
  records the actor.
- The mode only in `config.toml`: in a shared vault anyone who can edit could widen an agent's reach;
  on the token only owners can.
