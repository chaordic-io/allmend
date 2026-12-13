---
title: 'A task''s files and notes are attached in its Context list'
date: 2026-12-13
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.39, R-3.6.167, R-3.6.159, R-3.6.85, R-3.3.49, R-3.3.68] # the docs/SPEC.md section(s)
tests: [app/src/shell/tasks/TaskDescription.test.tsx, app/src/shell/tasks/TaskNotes.test.tsx, crates/vault-core/src/session/attach.rs, crates/vault-mcp/tests/mcp.rs, crates/vault-cli/tests/cli.rs, app/src/test/e2e/taskDescriptions.e2e.ts] # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: docs/proposals/task-description-ux.md # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The product owner, 2026-12-13, before 0.1.2 was tagged: "One question, we should probably unify
the attach with \"link note to todo\". Is it? if not, how do we streamline it into a nice UX?"
It wasn't: "Attach file" (0.1.2) wrote links on the description's lines and showed them under
"Attachments"; "Link a note…" (R-3.6.159) wrote the `Context:` list and showed it in the Context
section, offered from the row's menu and the Context section but not where a task is added. The
agent proposed one Attach menu, one list, one count and one place in the markdown, asking three
questions: files in the `Context:` list with the notes, one paperclip count for both, and in 0.1.2
before the tag. The owner: "yes to all, but should be visible similar to todoist attachments when
clicking in", then: "Also don't forget to make it consistent across cli and mcp for agents".

## Decision

- **One place in the markdown.** A file attached to a task is copied into the vault's attachments
  folder and its link (as the core writes a link from the task's note, `[[attachments/…]]`) goes
  into the task's `Context:` list, as a note's does; never onto the description's lines. The core
  does both in one call (`Session::attach_to_task`), used by the app (`attachToTask`), the CLI
  (`allmend attach <file> --task <id>`) and MCP (`add_attachment` with `task`).
- **What is attached** is what the opened task lists (`TaskDetail`): the files its line and
  subtree link to (`attachments`, R-3.10.12, so a file an agent or a person linked in the text
  counts too) and the notes its `Context:` list links to (`notes`, resolved, each once, hidden ones
  left out). The row's paperclip counts both (`TaskRow.attachments`). MCP's `get_task` gives them
  as `attachments` and `attached_notes`; `allmend show` lists them as `attached:` lines.
- **One Attach menu** with **File…**, **Note…** (the note picker of R-3.6.159) and **New note**
  (R-3.6.160), the same where a task is added (beside "Description"; what is picked shows as
  removable chips and is attached once the task is added) and in the opened task's description
  section. A row's "…" menu also offers **Attach file…** beside "Link a note…" and "New note for
  this task".
- **Shown as Todoist shows attachments:** in the opened task, under the description, an
  **Attached** list of cards: a file with a small picture of itself when it is an image, else its
  type in a badge, its name and size; a note with a note icon, its title and "Note". A card opens
  what it shows (a PDF in the viewer). Its × (on hover and focus) takes an item of the `Context:`
  list off it, with Undo; a file linked only from the text has no × (the text is edited instead).
- **The Context section** (R-3.6.85) keeps what is for an agent and not a card: text bullets,
  tasks and headings of notes, with "Edit context" and "Give this to an agent"; its "Link a note…"
  and "New note for this task" moved into the Attach menu, and it shows no list (and no "Nothing
  attached yet.") when there is nothing else.
- Assumption general#a2 (the toast for files left unlinked after the description write failed)
  no longer arises: the core copies and lists a file in one call, and a refusal is said as any
  attach refusal is ("Couldn't attach <name>. <reason>").

## Alternatives turned down

- **Keep files on the description's lines** (decision 2026-12-12, Q3): two places for one idea;
  the file showed twice in the opened task (in the text and in the list); agents read notes from
  the `Context:` list but files from the text.
- **Separate counts for files and notes on the row**: more to read on every row; the owner chose one.
- **Leave it for 0.1.3**: 0.1.2 would have released the description-lines format, and a later
  change would leave old tasks in it; the owner chose 0.1.2.
- **A new MCP tool for attaching to a task**: `add_attachment` with `task` keeps the surface small
  (as R-3.3.124 asks of MCP); notes are attached through `update_task`'s `context` as before.
