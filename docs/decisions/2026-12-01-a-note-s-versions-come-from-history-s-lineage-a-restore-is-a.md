---
title: 'A note''s versions come from history''s lineage; a restore is a recorded write that names the version'
date: 2026-12-01
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [history, ux]          # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.9, R-3.3.12, R-3.3.100, R-3.10.41, R-3.6.112, R-3.6.113]
tests:
  - crates/vault-core/src/session/tests/versions.rs (r_3_10_41_*, r_3_3_100_history_days_is_set_through_an_op_and_drives_compaction)
  - crates/vault-core/src/history/versions.rs (r_3_10_41_a_sitting_is_one_entry_and_another_author_ends_it, r_3_10_41_entries_cover_every_version_in_order)
  - crates/vault-core/src/vault/config.rs (r_3_3_100_history_days_parses_its_range_and_round_trips, r_3_3_100_history_days_is_a_minimal_one_key_edit)
  - app/src/shell/history/HistoryPanel.test.tsx
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Building steps 1 and 2 of docs/proposals/version-history.md (accepted 2026-11-27, "All
recommended", §Q-a) and the queue's "version history (with retention settings)" (decision
2026-11-29-procedures-move-below-version-history-one-test-build-with-a-). The proposal was written
against the code of 2026-11-27; by 2026-12-01 several of its assumptions no longer held:

- R-3.3.12 called retention "configurable", but no key existed: compaction, `allmend history
  compact` and every open used the 30-day default.
- The session already had `restore` (R-3.10.32: merging back text an outside write overwrote),
  so the new call keeps the proposal's distinct name, `restore_version`.
- The session has no `rev_mismatch`: a stale write is `conflict` (R-3.10.3; MCP alone names it
  `rev_mismatch`), and a stale `write_note` is merged rather than refused.
- History already followed a note across renames for claims (`History::note_lineage`, R-3.3.79).

## Decision

- **Versions are the note's lineage.** `note_versions` lists `History::note_lineage` of the
  note now at the path, newest first, each record one version (for a delete, the text it removed).
  Another note's records are never among them; a path is matched exactly, and only a path history
  doesn't know is looked up among the notes letter case aside, so a deleted `Gone.md` stays its
  own beside a newer `gone.md`.
- **Grouping is in the core** (`history::version_runs`, 15 minutes, `VERSION_WINDOW`):
  consecutive records by one author, an agent's name case-folded; another author ends the run.
  Unlike the feed's `group_feed`, which lets an actor's group span other actors' changes, a note's
  entries never interleave, so each entry's newest version is a state the note was in.
- **A restore is one compare-and-swap write** (`Vault::write_restore`) of the version's whole
  text against the hash the caller read, recorded with a new optional field `restores` (the
  version's change id). The bytes written are the version's, so every unchanged line stays byte
  for byte. A stale hash is `conflict`, nothing written. Undo needs nothing new: the restore is an
  ordinary change. Compaction drops `restores` when it merges a run, as it drops `undoes`.
- **A deleted note's path taken by then** gets `<name> (restored YYYY-MM-DD).md`, from the
  same naming function as conflict copies (`merge::tagged_copy_path`, generalised from
  `conflict_copy_path`).
- **"Compare with current" is computed in the core** (`read_version`'s `compare`), with the
  crate's own Myers diff (`diff::matches`) over the lines, so the app neither diffs nor parses.
- **Retention is `history_days`** in `config.toml` (30 to 3650, 30 by default), set through the
  op `set_history_days` as one minimal `toml_edit` edit (`edit_int_key`, sharing `edit_key`'s
  code), and used by every compaction (`VaultConfig::retention`). `VaultSummary` carries it.
- `deleted_notes` is per vault (not per scope): the step-4 sidebar can ask each vault.
- `WriteOutcome` keeps its record unboxed with a reasoned `allow(clippy::large_enum_variant)`:
  the new field pushed the variant past the lint's threshold, and the enum is matched once per
  write, never stored in bulk.

## Alternatives turned down

- **Restoring by undoing every change since the version:** turned down by the proposal (§4);
  writing the version's text is one change and shows plainly in the diff.
- **Grouping in the app, as the feed does:** the app would group a second time with its own
  rule; one rule in the core serves the CLI's `allmend history` (step 3) too.
- **`restores` as an unknown (`extra`) field:** compaction never merges a record with unknown
  fields, so every restore would pin its day's records forever.
- **Boxing `WriteOutcome::Written`:** 33 call sites changed for an allocation the lint's size
  concern doesn't apply to.
- **A setting below 30 days:** it would make compaction drop versions sooner than every vault
  does today; not offered without the product owner (marked assumed in R-3.3.100).

## Conventions taken during the build

- The History panel opens from the note's "…" menu (the toolbar's overflow), at the top of the
  side panel; its version view is a dialog; Restore's confirmation sits on top of it and Cancel
  goes back to the version (R-3.6.112, assumed 2026-12-01, confirmed by the owner 2026-12-08).
- Settings offers 30, 60, 90, 180 and 365 days, after the agents (R-3.6.113, assumed).
