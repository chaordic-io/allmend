---
title: Version history per note, and undoing an actor's changes since a time
status: accepted             # proposal | accepted | building | built | dropped
date: 2026-11-27
area: [history, ux]
decisions: []                # the docs/decisions/ files this proposal led to
---

> Points marked *(convention)* are settled here without asking. The
> questions in §Q are the user's call. Statements about laws, standards or third-party behaviour cite a
> source; those marked **(verify)** must be checked against the primary source before the step that
> implements them. The spec and `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

"what about edit history, if only limited, do we support any?" (product owner, 2026-11-27). Told what
exists and that a version timeline per note and "undo all from this actor since…" are not built, and
offered a proposal for them: "Do it." (product owner, 2026-11-27)

## Summary

- **A note's versions:** a History panel on every note lists its versions, newest first, each with
  who, when and what changed. You can open any version read-only, compare it with the current
  text, and restore it. Restoring writes a new change, so the restore itself can be undone.
- **Deleted notes:** a "Recently deleted" list shows the notes deleted within the retention
  period, with Restore.
- **Undo an actor's changes since a time:** from a Changes-feed group or an actor's filter,
  "Undo all from Claude since 10:42" undoes that actor's changes, newest first, through the
  existing merge-based undo (R-3.3.11). Edits made since by others are kept, and anything that
  can't be undone cleanly is reported, never forced.
- **The same in the CLI:** `mimirbase history <note>`, `mimirbase show <note> --at <change>`,
  `vault restore <note> --to <change>`, and `mimirbase undo --actor <actor> --since <time>`.
- **Built on the history we already keep** (R-3.3.9 to R-3.3.12). There's no new store, the
  retention rules are unchanged, and the format is unchanged.
- **Effort:** about 3 to 4 build days in 5 steps (§6). The note timeline comes first, about 1.5
  days.

## Assumptions

None is built on yet. The open points are in §Q, each with a recommendation.

## Purpose fit

Section 0: agents are users and edit the same files, and "No edit is ever lost". Today you can undo
one change at a time. After an agent session that touched twenty notes, you need either a way to
roll the whole session back, or a way to see and restore what a note looked like before it. Both
make letting agents loose in the vault safer, which is the product's main bet. No non-goal is
touched.

## 1. Current state

What exists:
- **History records** (R-3.3.9). Every write keeps a record of actor, time, op, path, and content
  hashes before and after. Each content is stored once, in `.mimirbase/local/history/` on each device.
- **Synced changes** are recorded too, as the remote change's actor (R-3.4.23), and merges as
  this device (R-3.4.24). Once a device syncs, its history covers the other devices' changes from
  that point on.
- **Listing** by time, actor and path, grouped per actor in the Changes feed (R-3.3.10, R-3.6.23,
  `Session::history`, crates/vault-core/src/session/mod.rs:728).
- **Undo per change** (R-3.3.11, `Session::undo`, crates/vault-core/src/session/write.rs:245),
  with merge-based undo when the file has moved on (`undo3`, R-3.4.16).
- **Retention** (R-3.3.12): every change for 30 days, a setting you can change. After that, one
  record per file per UTC day. Compaction runs at vault open, at most once a day. The server keeps
  revisions under `[gc] retention_days` (R-3.9.9), and `GET /vaults/{id}/changes` lists them
  (R-3.9.10).
- **Task history:** the task detail panel shows its note's history (R-3.6.17).

What's missing:
- **Viewing and restoring:** there is no way to see a note as it was at a change, or to restore
  that whole version.
- **Deleted notes:** nothing lists the notes deleted within the retention period.
- **Bulk undo:** "undo all from this actor since…" appears in docs/spec/06-ux.md "Changes feed"
  but isn't built.
- **Review mode** (06-ux: changes from an agent flagged "unreviewed" until acknowledged) isn't
  built either: `ChangeEntry.reviewed` is always `true`. That is outside this proposal, unless §Q7
  brings it in.
- **Agents** have no history or undo tools in MCP (R-3.3.40).

## 2. Requirements and sources

- **Never lose an edit** (CLAUDE.md, E13). A restore or a bulk undo is a new change by the user.
  It never deletes history, and it never overwrites edits it doesn't know about: each write
  compares and swaps, as every write does (R-3.3.5).
- **Minimal writes** (CLAUDE.md). A restore writes the version's text as line edits against the
  current text, so unchanged lines stay byte for byte. *(convention)*
- **Every write has an actor.** A restore or undo made in the app is the actor `app`, from the CLI
  `cli`, and from MCP the agent. Its record names what it restored or undid (`undoes`, as today).

## 3. Design

**Core** (`crates/vault-core/src/session`, `history`)
- `note_versions(path) -> [Version { change, at, actor, op, hash }]`: the records that touched the
  path, following renames backwards (a rename record's `from`), newest first, limited and paged
  like the feed. A version whose content compaction merged away is still listed, as the merged
  day's record.
- `read_version(path, change) -> text`: the after-content of that record. A missing blob is
  `unavailable` (R-3.13.2).
- `restore_version(path, change, actor, expected_rev)`: writes that text as a change that names
  the restored record in a new optional field `restores`. It refuses `rev_mismatch` like any write,
  so the UI re-reads first. Restoring a deleted note creates it again. If its path is taken by
  then, the note is restored as `<name> (restored YYYY-MM-DD).md`. *(convention, mirrors the
  conflict-copy rule R-3.4.15)*
- `deleted_notes(since?) -> [{ path, deletedAt, actor, change }]`: notes whose latest record is a
  delete, within retention.
- `undo_since(actor_filter, since, undoing_actor) -> BulkUndoReport`: the changes matching the
  actor (one actor, or a kind such as `agents`) at or after `since`, newest first.
  - Each change is undone with the existing undo. Where the file moved on, the merge-based undo
    is used.
  - A clean merge is written. A merge that would need a conflict callout is not written and is
    reported, unless §Q4 says otherwise.
  - Every write is a normal change that `undoes` its target, so the whole bulk undo appears as
    one group in the feed, by the undoing actor.
  - The report lists `undone`, `skipped` (with reason: moved on and not clean, already undone,
    content gone) and `conflicts`.

**App**
- A note's toolbar gets "History", which opens a side panel.
  - The panel lists versions with actor, time and a one-line summary from the structured
    description the Changes feed already words.
  - Selecting a version shows it read-only, rendered, with "Compare with current" (the text diff
    the feed already has) and "Restore this version".
  - Restore asks for confirmation (§Q3).
- The sidebar gets "Recently deleted" (§Q5), listing deleted notes with Restore.
- Changes feed:
  - each actor group gets "Undo all from <actor> since <time>", using the group's first change
    as the time;
  - an actor filter gets "Undo all since…", with a time picker;
  - a dialog shows how many changes and files it covers before it runs, and a summary after
    (undone, skipped, with links to the skipped files).
- Every new string goes in all 12 catalogues, written for each market. Times are formatted with
  `Intl` in the device's zone (R-3.6.32).

**CLI**
- `mimirbase history <note>`, `mimirbase show <note> --at <change>`, `vault restore <note> --to
  <change>`, `vault deleted`, and `mimirbase undo --actor <actor> --since <time> [--dry-run]`.

**MCP** (§Q6)
- Read tools `note_history` and `read_version` let an agent see what it and others changed.
- Undo tools follow the answer to §Q6.

**Sync**
- Nothing new on the wire: restores and undos are ordinary changes.
- A new device sees history only from its first sync on (§Q8).

## 4. Options considered

`discipline decisions search history` / `undo` found: the Changes feed with local history in phase
1 (docs/decisions/2026-11-25-changes-feed-with-local-history-in-phase-1.md), the retention and
compaction decisions of 2026-11-27, and the bounded remote-MCP undo history. Nothing turned down
before conflicts with this proposal.

- **Restore by undoing every change since the version, one by one:** turned down. The result is
  the same only when every undo is clean. Writing the version's text directly is simpler, and
  shows plainly in the diff.
- **Bulk undo as one atomic change across files:** offered as §Q4(b). The vault writes files one
  at a time with compare-and-swap, so "all or nothing" across files would need a new transaction
  mechanism. Per-file undo with a report fits what exists.
- **Snapshots (a copy of the whole vault at a time):** turned down. History already holds every
  version per file. A vault-wide "as of" view can be built from it later if wanted.
- **Reading old versions from the server instead of local history:** turned down for v1 (§Q8(a)).
  It needs the server connected, and phase 2 clients don't read server history yet.

## 5. Tests and verification

- **Core unit tests:**
  - versions follow renames;
  - compacted days appear as one version;
  - `read_version` of a missing blob is `unavailable`;
  - restore writes only the lines that differ, and a restore is itself undoable;
  - restoring a deleted note at a taken path gets the `(restored …)` name;
  - `rev_mismatch` on a stale restore.
- **Property tests:**
  - restoring any version and then reading the note gives exactly that version's text;
  - `undo_since` never drops a line written by another actor after `since` (E13), checked with the
    merge test model in crates/vault-core/tests/sync;
  - a bulk undo followed by undoing each of its changes gives back the text before it.
- **Bulk undo:**
  - three files, an agent's edits, and the user's later edit to one of them: the agent's edits are
    undone, the user's edit stays, and an unclean file is reported, not written;
  - already-undone changes are skipped.
- **CLI tests** for each command, including `--dry-run`.
- **MCP tests** for the read tools and any write tool, including read-only tokens.
- **App (Vitest):** the History panel, the read-only view, Compare, the Restore confirmation, the
  Recently deleted list, and the bulk-undo dialog with its summary.
- **End to end** on desktop and web:
  - edit a note three times, open History, restore the first version, then undo the restore;
  - let a scripted agent edit two notes, then use "Undo all from agent since…".

## 6. Build steps

| # | Step | Estimate |
|---|---|---|
| 1 | Core: `note_versions`, `read_version`, `restore_version` (with `restores`), `deleted_notes`; spec and decision | 0.5–1 day |
| 2 | App: History panel, read-only version, Compare, Restore; i18n | 1 day |
| 3 | Core + CLI: `undo_since` with report and `--dry-run`; the other CLI commands | 0.5–1 day |
| 4 | App: bulk undo in the Changes feed, Recently deleted; i18n | 0.5–1 day |
| 5 | MCP tools (per §Q6), e2e journeys, review loop, gate | 0.5 day |

## Q. Questions for the user

1. **How far back do versions go?** Options:
   - (a) as far as history keeps them: every change for 30 days, then one version per day (the
     retention setting applies) *(recommended: nothing new to store)*;
   - (b) keep every version for longer (say how long), at the cost of more disk on each device;
   - (c) only the last N versions per note.
2. **What counts as a version in the list?** Options:
   - (a) every change, but runs by the same actor within the Changes feed's 15-minute window shown
     as one entry that can be expanded *(recommended: the editor saves 800 ms after typing stops,
     so one sitting is dozens of changes)*;
   - (b) every change, as recorded;
   - (c) one per day.
3. **Does Restore ask first?** Options:
   - (a) yes, a short confirmation naming the version's time and author; the restore can be undone
     *(recommended)*;
   - (b) no, restore at once, with an Undo toast as task completion has.
4. **Bulk undo when a file can't be undone cleanly?** Options:
   - (a) undo what's clean, leave the rest, and report it with links *(recommended: never forces,
     never loses)*;
   - (b) all or nothing: if any file isn't clean, undo nothing (needs a check of every file
     first, then the writes; a file changing in between still fails that one write);
   - (c) undo everything, writing conflict callouts where it isn't clean.
5. **Recently deleted notes?** Options:
   - (a) a "Recently deleted" place in the sidebar, within retention *(recommended)*;
   - (b) only in the Changes feed (filter by deletes);
   - (c) not now.
6. **What may agents do over MCP?** Options:
   - (a) read history and versions, and undo or restore only their own changes *(recommended:
     an agent can clean up after itself, never someone else's work)*;
   - (b) read only; undo stays with people;
   - (c) read, and undo or restore anything an editor may write.
7. **Review mode** (06-ux: an agent's changes stay "unreviewed" until you acknowledge them)?
   Options:
   - (a) not in this proposal; a separate one later *(recommended)*;
   - (b) include it now (per-token setting, unreviewed counts, "mark reviewed"; about 1.5 more
     days).
8. **History on a newly synced device?** Options:
   - (a) local history only, starting at the device's first sync; older versions stay on the
     devices that made them *(recommended for now)*;
   - (b) a new device fetches the server's history within its retention when it first syncs
     (protocol work, about 1–2 more days).
9. **When?** Options:
   - (a) after the current round (review loop, gate, e2e, report), before phase 3 *(recommended)*;
   - (b) now, in parallel;
   - (c) in phase 3 or later.

## Q-a. Answers

"All recommended." (product owner, 2026-11-27)

Every question takes its recommended answer: 1(a) versions as far as history keeps them; 2(a) one
entry per actor run within the 15-minute window, expandable; 3(a) Restore asks first and can be
undone; 4(a) bulk undo does what is clean and reports the rest; 5(a) a "Recently deleted" place in
the sidebar; 6(a) agents read history and undo or restore only their own changes; 7(a) review mode
is a separate proposal later; 8(a) local history only, from a device's first sync; 9(a) built after
the current round (review loop, gate, e2e, report), before phase 3.

## Built
