---
title: 'A device vouches for its agents in a push, with no new field in the change'
date: 2026-12-22
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync, server]         # one or two of the spec's areas, e.g. invoicing
spec: [R-3.4.27, R-3.9.8, R-3.9.14]   # the docs/SPEC.md section(s)
tests: [crates/allmend-server/tests/db/cases/agent_attribution.rs, crates/vault-core/src/sync/tests/attribution.rs, crates/vault-core/src/sync/attribution.rs]
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/14            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

App sync step 15 (docs/proposals/app-sync.md §3.17), with the product owner's answer to §Q22
(2026-12-01, "take your recommendations"): (a) the device vouches for its agents. Before it, a
local agent's change reached the server and every other device as the person's (R-3.4.27, R-3.9.8),
so the Changes feed, the Agents page, scorecards and "agents undo only their own changes"
(R-3.10.42) saw it as the person's.

## Decision

- **The push states its actor:** `POST /vaults/{id}/changes` takes an optional `actor`. One rule,
  `vault_core::sync::pushed_actor` (E2), decides what is recorded, used by `allmend-server` and by
  the in-process `MemoryServer` alike: none, the caller's own user or its own device → the caller;
  with a device (a device token or the web session) `agent:<name>` with a valid agent name → that
  agent, recorded with the device; with an agent token, its own name in any letter case → the
  token's name; anything else 422 `validation_failed` on `actor`. Authorization is unchanged
  (R-3.9.8), so stating an actor grants nothing.
- **Who vouched is the change's `device`:** the change keeps its shape (`actor`, `device`); an
  `agent:` change with a device is one that device vouched for, and the server knows the device's
  user (device rows are kept when revoked). No `vouched_by` field.
- **The client decides by history's content chain:** an op is an agent's when history's records
  lead, newest first, from what is pushed back to the op's base (across renames) and every one of
  them is that agent's (case folded). Anything else is the device's own. A round groups its ops by
  actor within renames, deletes and puts, and pushes one actor per change; a confirmed write
  pushes its one file the same way.

## Alternatives turned down

- **A `vouched_by: user:<id>` field in the change (R-3.5.3's log object):** clearer for clients
  that cannot look a device up, but every struct literal of `Change` would change, including
  `vault-store`'s test support outside this step's paths, and the device already names its user on
  the server. Can be added later as an optional field readers ignore.
- **The actor of the newest local write per file:** simpler, but pushes a person's earlier edit
  as the agent's whenever the agent wrote last; the device would vouch for more than the agent did.
- **One push per file:** exact, but a first upload of thousands of files would be thousands of
  changes; grouping by actor keeps one change per actor and class.
- **Refusing `device:<own id>` as a stated actor:** the client never sends it, but accepting the
  caller's own identities as the caller is the least surprising reading of "other than the
  device's own are refused" (§3.17).

## Conventions taken during the build

- An agent's push takes the spelling of the agent's newest write (`agent:Claude` after
  `agent:claude`), as one agent (R-3.3.88).
- A file that existed before the agent changed it and has never synced (no base) is the
  person's: its first version was not the agent's.
