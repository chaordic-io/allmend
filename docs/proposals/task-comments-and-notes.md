---
title: Task comments and notes — comment on a task, link or create its notes from the menu, the detail panel and the add field
status: building             # proposal | accepted | building | built | dropped
date: 2026-12-06
area: [format, ux]
decisions: [2026-12-06-task-comments-are-a-comments-list-under-the-task-written-by-, 2026-12-06-new-note-for-this-task-is-one-core-op-that-creates-the-note-]
---

> Points marked *(convention)* are settled here without asking. The questions in §Q are the user's
> call. The spec and `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

"One more thing that would be nice: when adding a task, and/or in the context menu: an easy way to
attach/create notes that the task links to + adding comments to a task. Having comments among
others, would be a good way to record the outcome for agents, rather than just having it as a
random text field on the task that is difficult to find. What do you think?" (product owner,
2026-12-06). After the reply below (§Q with recommendations): "go" (product owner, 2026-12-06), so
every §Q answer is the recommended one, assumed 2026-12-06, not confirmed.

## Summary

- **Notes on a task.** The `Context:` list (R-3.1.72) already holds a task's linked notes and
  tasks; the app gets easy ways to fill it:
  - "Link a note…" in the task's right-click menu and the detail panel: a note picker that adds
    `- [[Note]]` to the task's `Context:` list.
  - "New note for this task": creates a note named after the task (§Q5 for its folder), links it
    into `Context:` and opens it.
  - Typing `[[` in the add-task field offers notes, as the editor does; the link stays in the
    title as typed.
- **Comments.** A `Comments:` description line followed by one bullet per comment, one level
  deeper, oldest first, like `Context:` (§Q2):

  ```markdown
  - [ ] Draft the venue shortlist @assign(agent:claude) @id(t-4k2m)
    Comments:
      - 2026-12-06 14:02 agent:claude: 5 venues found, 3 fit; see [[Venue shortlist]]
      - 2026-12-06 15:10 wille: Go with Hall B
  ```

  Each bullet: the local date and time, the author (the actor, R-3.3.9's names), a colon, the
  text. Further lines of a comment are indented under its bullet (§Q4). Links in a comment are the
  task's links (backlinks name the task).
- **In the app:** the detail panel shows the comments as a thread with an "Add comment" box; the
  right-click menu gets "Comment…". Your own comments can be edited and deleted (§Q3); the
  version history keeps earlier versions.
- **For agents:** MCP `add_comment` (and `edit_comment`/`delete_comment` for their own), CLI
  `allmend comment <id> "…"`, and `get_task` returns `comments`. The agent guide says: comment as
  you go, give an Outcome when you finish. An existing `Log:` list is read as comments (its
  bullets without a time or author are shown as written), so old tasks keep their trail.
- **Outcome stays:** the one-line answer on completion (R-3.1.71); comments are the trail.

## Assumptions

All five §Q answers are the recommended ones, assumed 2026-12-06, not confirmed.

## Purpose fit

Spec section 0: people and agents working on the same plain files. Comments make an agent's
progress and findings visible where the task is, in the file, readable by any tool; linking notes
without syntax lowers the cost of giving a task its context.

## Current state

- `Context:` list: docs/spec/01-vault-format.md "Structure", SPEC R-3.1.72,
  `crates/vault-core/src/session/context.rs`, `write.rs`.
- Outcome: R-3.1.71, `app/src/shell/tasks/Outcome.tsx`.
- `Log:` convention: SPEC R-3.3.80's guide text (agent guide "Working with people").
- Comments decided as inline, attributed lines in the files: decision
  2026-11-25-inline-task-comments-local-reminders-read-only-calendar-feed.

## §Q Open questions (each answered with the recommendation, assumed 2026-12-06)

1. **When?** (a) before 0.1.0 *(recommended)*; (b) after.
2. **Format?** (a) a `Comments:` list like `Context:` *(recommended)*; (b) one `Comment:` line each.
3. **Editing?** (a) your own comments editable and deletable *(recommended)*; (b) append-only;
   (c) anyone's.
4. **Length?** (a) several lines, indented under the bullet *(recommended)*; (b) one line.
5. **Where does "New note for this task" put the note?** (a) the task's project folder, else the
   folder of the note the task is in *(recommended)*; (b) always the vault's root.

## Build steps

1. Format and core: parse `Comments:` (and `Log:` as comments), write add/edit/delete as minimal
   edits with the actor; spec R-3.1.x, the format doc; property tests (round trip, never drops text).
2. Session API, MCP (`add_comment`, `edit_comment`, `delete_comment`, `get_task.comments`), CLI
   (`allmend comment`), agent guide (comment as you go; Outcome at the end); WASM/Tauri bindings.
3. App, notes: "Link a note…", "New note for this task" (menu and detail panel), `[[` in the add
   field; i18n in all 12 locales; tests.
4. App, comments: the thread in the detail panel, "Comment…" in the menu, edit/delete own; i18n;
   tests and e2e.
5. Review loop, full verification, decision, commit.
