---
title: Overwrite detection compares line multisets of versions history keeps
date: 2026-11-29
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [history, ux]          # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.81, R-3.10.32, R-3.6.72]
tests:
  - crates/vault-core/src/history/overwrite.rs (r_3_3_81_*)
  - crates/vault-core/src/session/overwrites.rs (r_3_10_32_restore_never_loses_either_side)
  - crates/vault-core/src/session/tests/overwrites.rs
  - app/src-tauri/tests/core_bridge.rs (r_3_10_32_an_outside_write_over_a_recent_edit_is_flagged_and_restored)
  - app/src/shell/changes/ChangesView.test.tsx (R-3.6.72)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Step 5 of docs/proposals/agent-collaboration.md ("Direct edits to the markdown files", accepted by
the product owner on 2026-11-27): "When an outside write removes text that a change of the last
few minutes added, the Changes feed flags it ('<writer>'s write replaced a change by <author> from
14:02 — Restore?'); Restore merges, keeping both." The brief for steps 4.4 and 4.5 added: detection
must be cheap (compare with the previous version history keeps; no quadratic diffing on big notes,
a test with a large note), and must never flag the same author overwriting their own text.

## Decision

- **Where it runs:** at feed time, from history alone (R-3.3.9 keeps every version's content by
  hash). Nothing new is written: no history field, no record at write time, so the watcher's and
  the agents' write paths are untouched, and the flag can be worked out again from any copy of
  history. Only outside writes are looked at: `external` (the watcher) and `agent:<name>`, which
  modified or removed a note.
- **Attribution by line multisets:** the lines the write's before-version has more often than its
  after-version (blank lines and trailing whitespace ignored) are its removed lines. Walking back
  over the same path's earlier records inside the window (10 minutes by default, `overwrite_minutes`
  in config.toml), newest first, each removed line is put down to the newest change that added it
  (lines its after-version has more often than its before-version). Each step is one pass over a
  version's lines with a hash map: linear in the versions' sizes. A line the writer itself added
  last is its own; `system` changes and creates are never flagged (creates: no older copy can have
  been written from).
- **Confirmation by the merge:** line attribution alone flags a write that edited, on purpose, a
  line someone had just added (an agent giving a person's new task a priority). So a flagged write
  counts only when merging the replaced changes' edit (from the earliest one's before-version to
  the write's before-version) onto the write's after-version would change it. The task-aware 3-way
  merge (3.4) sees "the same task, one field more" and merges to the write's own text, so no flag;
  a stale copy that dropped a line or undid a tick merges to something else, so the flag stands.
  The merge runs only for writes the line count flagged, which are rare.
- **Restore is that merge onto the current text,** written with `write_merge` as the person, so
  winner-rule losing values go into the record as a sync merge's do and anything the merge cannot
  reconcile is kept both ways in a conflict callout (E13). A removed note is written again.
- **Restored** is worked out too: every replaced line is in the note again, or merging back would
  change nothing. A restore that kept both versions in a callout counts as restored (the lines are
  there), so the feed never offers to restore the same text twice.

## Alternatives turned down

- **A line diff (LCS or Myers) of the write against the earlier versions:** precise about where
  text went, but quadratic in the worst case, which is exactly the case of a stale whole-file write
  of a big note; the brief rules it out.
- **Recording an `overwrote` note in history at write time:** would need every write path (the
  watcher, MCP, the CLI, sync) to compute it under the write lock, and a field compaction must
  keep; feed-time detection reads the same versions without either.
- **Attribution by lines alone, without the merge's confirmation:** flags every agent that edits
  a task a person created a few minutes earlier, which would make the flag noise.
- **Attribution by task identity (a removed task line whose `@id` or title is still there counts
  as edited):** misses the commonest stale write, a copy that undid a person's tick, since the
  task is still there.
- **Restore as "write the replaced version back":** would drop whatever the outside write added;
  the proposal says "keeping both".

## Conventions taken during the build

- The window is anchored at the outside write's time, not now: a flag stays on its entry.
- An agent overwriting another agent is flagged like any other author.
- A version history no longer keeps (compacted after 30 days) flags nothing and cannot be
  restored (`conflict`).

## Changed (2026-11-29, review question vault-core-vault-history#2)

The range above ("from the earliest one's before-version to the write's before-version") also
replayed every unflagged change in between, the writer's own included: a writer that removed its
own text confirmed a flag, and Restore brought that text back. The confirming merge and Restore
now use the replaced changes' own edits only (`history::overwrite::own_edit`): a run of replaced
changes with nothing in between is its first before- to its last after-version, with no merge; a
later run is merged onto it without the changes in between. Where that merge would have to choose
(a conflict callout, a winner rule), the whole range above is used, which keeps the old guarantee
that the replaced text is never lost. A removed note is still written again as the write found it.
Recorded in R-3.3.81 and R-3.10.32, as an assumption until the product owner answers the question.
Turned down: merging each replaced change's edit onto the target one after another (several
merges onto the note, whose callout line numbers would each have to be moved by the next), and
taking the writer's lines out of the write's before-version by line (a writer's in-between edit of
a line would then read as that line deleted, and Restore would delete it).
