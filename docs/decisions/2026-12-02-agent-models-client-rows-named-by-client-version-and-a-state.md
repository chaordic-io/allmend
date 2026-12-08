---
title: 'Agent models: client rows named by client version, and a stated model kept per token without a session'
date: 2026-12-02
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [agents, mcp]          # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.112, R-3.6.134]
tests: [app/src/shell/insights/Scorecards.test.tsx, crates/vault-mcp/tests/models.rs, crates/allmend-server/tests/db/cases/mcp_http.rs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The review loop after "model in agent identity" (decision
2026-12-02-an-agent-s-identity-is-who-client-and-version-and-the-model-) raised two questions for
the product owner, who was away. Their standing rule: take the recommended answer, marked assumed.
Both are therefore `(assumed 2026-12-02, not confirmed)` in the spec.

- app-ui#2: with "Agents, models and client versions", rows that differ only in client version got
  the same name and breakdown heading ("Breakdown: claude (agent), opus"), and tied in the sort.
- vault-mcp#1: rmcp 3.11 serves clients of protocol 2026-07-28 statelessly, and `allmend-server`
  builds one `McpServer` per request for them, so `set_model` answered success and the model was
  gone on the next request.

## Decision

- By client, a row and its breakdown are named "<name>, <model>, <client> <version>" ("model not
  stated" for no model, "client not recorded" for no client) and sorted by that name (R-3.6.134).
- On `allmend-server`, `set_model` in a request without an MCP session keeps the model per agent
  token, in memory, for that token's later requests without a session, until its next such
  `set_model`. Another token never sees it; a session keeps its own model as before (R-3.3.112).
- A request's `_meta` key `app.allmend/model` (a string, cleaned like every agent part) is the model
  of that request only, over `set_model`, the token's kept model and `allmend mcp --model`, on
  every transport (R-3.3.112; proposal agent-models.md §4).

Confirmed by the product owner on 2026-12-08 ("agree to all assumptions"; decision
2026-12-08-the-owner-confirms-every-assumption-made-up-to-2026-12-08).

## Alternatives turned down

- Keep the names as they were (app-ui#2): breakdowns stay indistinguishable for screen readers.
- Keep the model per session only (vault-mcp#1): stateless clients lose it while `set_model` says
  it was taken.
- Refuse `set_model`, or say it was not kept, without a session: the agent loses the model anyway.
- Advertise only the session-ful protocol versions: holds the server on an older protocol.
- Let a session of the token also fall back to the token's kept model: two sessions of one token
  would take each other's models (the existing per-session test).

## Conventions taken during the build

- The kept models live in `StoreResolver` (`crates/allmend-server/src/mcp/mod.rs`), not in the
  database: a restart forgets them and the agent states its model again. A revoked token's entry
  stays until restart, unreachable.
- Whether a request has a session is decided the way rmcp's streamable HTTP service routes it
  (`is_stateless` in `crates/allmend-server/src/mcp/mod.rs`): a request whose `_meta` carries what
  protocol 2026-07-28 requires, or whose protocol version (its `_meta`, else the
  `MCP-Protocol-Version` header) has no `initialize`, has none. Abandoned: the presence of its
  `Mcp-Session-Id` header (review finding vaultd-mcp#1), since rmcp serves such a request without
  a session whatever that header says, and a stray one dropped the stated model silently.
