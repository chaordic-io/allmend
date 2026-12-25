---
title: A merge names the agent whose unpushed work it took in from a note in the sync state
date: 2026-12-25
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: [R-3.9.14, R-3.4.36, R-3.4.21]
tests: [crates/vault-core/src/sync/tests/agent_refused.rs, crates/vault-core/src/sync/tests/attribution.rs, crates/allmend-server/tests/db/cases/agent_attribution.rs]
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/38            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The product owner's answer to docs/assumptions/app-sync.md#a145 (2026-12-25, decision
2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-): "Record the agent as a
co-author of the merge now that co-authored records exist; the merge stays the device's, naming
the agent." Task app-sync/38 builds it, and had to choose where the client keeps which agent a
merge took in until the merged file is pushed.

## Decision

- When a pull is about to merge another device's version into a file (`SyncClient::merge`), the
  client checks whether the local side, from the file's base to its local content, was one local
  agent's own work alone, by the same history rule that decides whether a file is pushed as that
  agent (R-3.4.27, `agents_of`). If so, it notes the agent for the file that keeps that version
  (the path, or a binary clash's conflict copy), and the pull saves the note into
  `.allmend/local/sync/state.json` as `merged_agents` (path → agents) with the new bases.
- `pushed_by` adds the noted agents to the `coauthors` of the device's put of that path, with or
  without a session. The note is dropped once a push of the file commits (the round and a
  confirmed write alike, `SyncClient::committed`), and when a full listing finds the file has no
  local change left (nor is left out as too large or skipped).
- `history::Coauthorship::with_agents` holds `agent:` co-authors (no session needed, never on an
  agent's change); `Coauthorship::new` stays people-only, so a live session's credit never names
  an agent. `pushed_coauthors` takes whether the caller is on a device: only a device token or
  the web app's session may name an agent, and the server checks membership only for `user:`
  co-authors.

## Alternatives turned down

- Recording the agent in the merge's own history record: the cleanest place (this device's
  Changes feed would name it too), but `Vault::write_merge` takes no credit, and the vault module
  is outside the task's paths. Can be revisited: move the credit into the record and drop the
  state note.
- Working the agent out at push time from history alone: after a merge the walk back from the
  pushed content no longer arrives at the base, and nothing in history marks where the already
  pushed part begins, so it would credit agents whose text went out long ago.
- Naming only agents that are held (their own token refused): the client does not know at pull
  time which agents are held (the refusal lives in the agent-token transport and is learnt only
  on push), and the merge happens before the round's pushes. Every agent whose own unpushed work
  the merge took in is named instead; that is reported as an assumption.
- Keeping the note in memory only: a merge's push may come in a later round or another process
  (a confirmed claim), so it lives in the sync state.
