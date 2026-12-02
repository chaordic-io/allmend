---
title: 'An agent''s identity is who, client and version, and the model it states'
date: 2026-12-02
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [agents, history]      # one or two of the spec's areas, e.g. invoicing
spec: [R-3.2.43, R-3.2.47, R-3.3.9, R-3.3.111, R-3.3.112, R-3.3.113, R-3.3.114, R-3.6.134, R-3.10.49]
tests: [crates/vault-core/src/history/tests.rs, crates/vault-core/src/history/scorecard/tests.rs, crates/vault-core/src/session/tests/scorecards.rs, crates/vault-mcp/tests/models.rs, crates/vault-cli/tests/cli.rs, app/src/shell/insights/Scorecards.test.tsx]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

After agent scorecards (TEST BUILD 5) the product owner asked: "is there _any_ way to also capture
what model made the changes, otherwise the scorecards may not be very useful?" (2026-12-01). The
agent proposed recording who (the actor, as today), the client and its version (from MCP
`clientInfo`) and the model as the agent states it (MCP has no model field). The owner: "I agree.
Scorecards are useless without a model. Also, I think the results should go into insights. And
eventually (not now) when we have sync, we should optionally allow sharing of the scorecards
(within a team is a nobrainer), but also publicly, so we can get "real world evals" of how
models/agents do for types of tasks and complexity." With it, the agent recommended that an undo no
longer count as rework as well as undone; the owner: "your recommendation" (2026-12-02).
Proposal: docs/proposals/agent-models.md.

## Decision

- Every agent write in history records the agent's **client and client version** (from MCP
  `clientInfo`, automatic) and its **model**, as the agent states it; the actor stays as it is
  (R-3.3.111).
- The model is stated by the agent: over MCP once per session (`set_model`), with `allmend mcp
  --model` / `ALLMEND_MODEL` as the server's default; over the CLI with `--model` or
  `ALLMEND_MODEL`, the flag first (R-3.3.112, R-3.3.113). AGENTS.md and the MCP guide ask for it.
  Undeclared shows as "model not stated"; nothing verifies a stated model, so the UI says "as stated
  by the agent".
- Scorecards group by agent, by agent and model, or by agent, model and client version; the results
  are in Insights and on the Agents cards (R-3.2.47, R-3.3.114, R-3.6.134, R-3.10.49).
- Lines an undo removes are not counted as reworked; the undo counts as undone (R-3.2.43).
- Later, after sync (not built now): scorecards shared within a team, on by default, and optionally
  published as "real world evals" by task type and complexity; its open questions are in the
  proposal's §7.
- Built on the proposal's recommended answers to §Q1–5 (record shape, `set_model`, a taking's model,
  watcher edits, exact model names), each `(assumed 2026-12-02, not confirmed)` in the spec.

## Alternatives turned down

- The model as part of the actor (`agent:claude@opus`): claims, claim modes, `assign:me`, undo
  permissions and the people list key on the actor; a model change would make a new agent.
- A `model` argument on every write tool: noisy, and easy to forget on one of 20 tools.
- The model only on `claim_task`: agents also write without claiming.
- Detecting the model: MCP carries none (`clientInfo` is name, title, version, description, icons,
  website; sampling's model fields describe what the server asks the client to run).
- Counting an undo's removed lines as rework too (the behaviour until now): one undo counted three
  times (undone, reopened, reworked).

## Conventions taken during the build

- The record field is one optional `agent` object with `client`, `client_version` and `model`, each
  trimmed, control characters made spaces, cut at 128 bytes (assumed, §Q1).
- `set_model` is marked read-only (it writes no file) and is offered to read-only servers too.
- The scorecards' buckets are rebuilt once (`BUCKETS_VERSION` 3), as the rework rule changed.
