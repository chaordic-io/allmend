---
title: 'A merge''s agent credit is noted in the sync state at the merge and follows renames through history'
date: 2026-12-25
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: [R-3.4.21, R-3.4.36, R-3.9.14]                     # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/sync/tests/agent_refused.rs, crates/vault-core/src/vault/tests.rs]                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/46                        # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Task app-sync/38 named a held agent as the co-author of a device's merge on the server and on other
devices, and its builder reported two gaps: this device's own history recorded the merge as the
device's alone, and the credit note, kept by path in `SyncState::merged_agents` and saved only at the
end of a pull, was lost when the merged file was renamed before its push, or when a pull failed after
the merge and the process ended before a later pull saved it. Task app-sync/46 closes them.

## Decision

- `Vault::write_merge_credited` writes a sync merge whose record also carries a `Coauthorship`
  (applied as for `write_credited`: only a person's or a device's write names it, including the
  record with the same before and after). `Vault::write_merge` stays as the uncredited form, so the
  live session's merge (`session/overwrites.rs`) is unchanged. The pull asks for the merged agent
  before it writes the merge and names it there; a binary clash's conflict copy that keeps the local
  (agent's) version names it too.
- The note stays in `SyncState::merged_agents` (the push's source of the credit) and is written to
  `state.json` at the merge, besides being kept in memory for the state the pull saves at its end.
- The note follows renames by history's lineage: when a round's (or a confirmed write's) listing
  shows a noted path gone (a delete or a rename from it) and a put elsewhere whose history chain
  crosses a rename record from that path, the note moves to the put's path and is saved. A round
  saves its change id onto the state as the listing left it (it saved a clone read before the
  listing, which put back a note the listing had moved or forgotten).

## Alternatives turned down

- Derive the push's agent credit from history alone (the merge record's agent co-authors along the
  chain from what is pushed back to the base). It would follow renames and survive a crash for
  free, but after a merge the chain never arrives at the new base (the merge record's `before` is
  the local version), so it runs on into older history and would credit an agent of an earlier
  merge that was already pushed and credited.
- Change `write_merge`'s signature to take the credit: it would touch the live session's code,
  outside this task's paths, for no behaviour change there.
- Follow renames only by the scan's rename ops (same content as the base): a merged file's content
  differs from its base, so its rename is always listed as a delete and a new file.

## Conventions taken during the build

- A rename history did not record (an outside `mv` of the changed file) is not followed; the old
  path's note goes with its delete (marked assumed in R-3.4.21).
