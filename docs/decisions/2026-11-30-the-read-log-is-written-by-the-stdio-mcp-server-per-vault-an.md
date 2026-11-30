---
title: The read log is written by the stdio MCP server per vault and day; its suggestions lead the related tier
date: 2026-11-30
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [agents, mcp]          # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.97, R-3.10.36, R-3.6.90, R-3.10.34, R-3.3.95]
tests: [crates/vault-core/src/vault/reads/tests.rs, crates/vault-core/src/session/tests/reads.rs, crates/vault-mcp/tests/reads.rs, app/src/shell/views/AgentsSection.test.tsx]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Context packs steps L1 and L2 (docs/proposals/context-packs.md §3.5, §3.7, §6), after agents step 6;
the read log on by default (product owner, 2026-11-30, decision
2026-11-30-the-owner-confirms-the-recommendations-…).

## Decision

- **Where reads are noted:** a `Resolver::read` hook in `vault-mcp`'s server, called after a read
  tool (`get_task`, `get_task_context`, `read_note`, `get_backlinks`) answered; only the stdio
  resolver (`allmend mcp`) implements it, so `allmend-server`'s remote MCP keeps no log. A failed
  call or a write is never noted. `read_note`'s path is taken from its result (it may be asked by
  note id).
- **Where reads live:** per vault, `.allmend/local/reads/<UTC day>.jsonl`, in `vault::reads` (like
  presence). Read by day name (works on any storage); pruning and Forget list the folder natively
  (`Fs::local_dir`), as presence does: only native processes write reads.
- **The task a read is for:** `Session::held_task(instance)`, the latest standing claim of that
  instance among the tasks history has claim notes of (the set `has_claim_note` already keeps,
  now shared as `claimed_tasks`), so the lookup costs a few claimed tasks, not the vault.
- **The switch:** the file `.allmend/local/reads/off` in each vault; the app's Settings switch
  applies to every open vault and shows on only when all are on.
- **Pruning:** at every vault open beside compaction (cheap: one folder listing); a failed removal
  waits for the next open.
- **Suggestions:** first in the related tier (a stronger signal than keyword search), capped with
  it; a similar task shares the project, a tag or a link (the index's own sets), and only reads for
  tasks that were then completed count.
- **L2:** "context given" is an activity event (`context`, with the added bullets), so the Changes
  feed and the Agents timeline share it; the rules version went to 2, so every cached activity line
  is recomputed. "Read" events for the timeline are `Session::agent_reads`, grouped per actor, task
  and day; the timeline itself is agents step 8.

## Alternatives turned down

- Noting reads in `VaultService` (shared with `allmend-server`): the server would keep a log on
  the server's disk, which the proposal rules out (device-local).
- Tracking the held task in the MCP process from its own claim calls: misses claims made by the
  same instance through the CLI, and claims standing from an earlier run.
- A device-wide read log outside the vault: reads name vault paths and ids, and Forget and the
  switch would then need a vault id mapping; per vault keeps it beside presence.
- A new `read` tier for suggestions: changes the tool's tier contract for a signal that belongs
  with related notes; the proposal placed them in the related tier.
- "A search hit for its words" as a similarity test: dropped for now (search per candidate task is
  costly and rarely adds to project, tag and link); can be added with the recall eval.
