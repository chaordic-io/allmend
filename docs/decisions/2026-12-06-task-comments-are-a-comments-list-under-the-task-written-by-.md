---
title: 'Task comments are a Comments: list under the task, written by the core with their author'
date: 2026-12-06
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [format, mcp]          # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.89, R-3.1.71, R-3.1.72, R-3.3.80, R-3.3.123, R-3.10.51]
tests:
  - crates/vault-core/src/format/comments_tests.rs (r_3_1_89_*)
  - crates/vault-core/src/ops/comments.rs (r_3_1_89_*)
  - crates/vault-core/src/format/outcome.rs (r_3_1_71_a_new_outcome_never_joins_a_bullet_above)
  - crates/vault-core/src/session/tests/comments.rs (r_3_10_51_*)
  - crates/vault-mcp/tests/mcp.rs (r_3_3_123_an_agent_comments_as_it_goes_and_edits_only_its_own)
  - crates/vault-cli/tests/cli.rs (r_3_3_123_comment_adds_edits_and_deletes_and_show_prints_them)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-06: "when adding a task, and/or in the context menu: an easy way to
attach/create notes that the task links to + adding comments to a task. Having comments among
others, would be a good way to record the outcome for agents, rather than just having it as a
random text field on the task that is difficult to find." The reply (docs/proposals/task-comments-and-notes.md
§Q) recommended an answer to each question; the product owner said "go", so every §Q answer is
the recommended one, assumed 2026-12-06, confirmed by the owner 2026-12-08. It builds on decision
2026-11-25-inline-task-comments-local-reminders-read-only-calendar-feed (comments live inline in
the markdown, attributed).

## Decision

- A task's comments are a `Comments:` description line followed by one bullet per comment, one
  level deeper, oldest first (§Q2 (a)), like the `Context:` list (R-3.1.72). Each bullet is
  `<YYYY-MM-DD HH:MM> <author>: <text>`: the local date and time in the vault's zone, the author
  as the actor is written (R-3.3.8: `agent:claude`, `app`, `cli`, `user:<id>`), a colon, the text.
  Further lines of a comment are indented under its bullet (§Q4 (a)), blank lines between
  paragraphs kept. The marker is always the English word, as `Outcome:` and `Context:` are.
- Only the core writes them (E12): adding appends a bullet (making the list above the
  `Outcome:` line when missing), editing replaces a comment's text keeping its time and author as
  written, deleting removes its lines (and the `Comments:` line with the last comment, with the
  blank lines an add put around the list). Every write is checked to read back as exactly the
  comments meant with the rest of the note unchanged (Minimal writes), and is attributed.
- A comment is edited and deleted only by its author (§Q3 (a)), conditional on the text the
  caller read (`expected`); the version history keeps earlier versions.
- The agent guide's earlier `Log:` list is read as comments too (its bullets without a time or
  author shown as written), so old tasks keep their trail; the guide now says: comment as you go
  (MCP `add_comment`, `allmend comment`), give an Outcome when you finish. The Outcome stays the
  one-line answer (R-3.1.71); comments are the trail.
- Links in a comment are the task's links (description text, R-3.2.23), so backlinks name the
  task.

## Alternatives turned down

- **One `Comment:` line per comment** (§Q2 (b)): each comment would repeat the marker, a comment
  could not have several lines without a second convention, and the lines would not group into
  a list other editors show as one.
- **Append-only comments** (§Q3 (b)): an agent or person could not fix a mistaken comment; the
  version history already keeps every earlier version, so editing loses nothing.
- **Anyone may edit any comment** (§Q3 (c)): a comment would no longer say what its author said.
- **Comments outside the files** (a database or sidecar file): agents and other tools could not
  see them, and it would break "the markdown files are the source of truth" (decision
  2026-11-25-inline-task-comments-local-reminders-read-only-calendar-feed).
- **Keeping the `Log:` convention as the place for an agent's trail**: a list without authors
  that people could not add to from the app; it is still read, never written.

## Conventions taken during the build

- The list is placed after the description, the `Context:` list and a `Log:` list, above the
  `Outcome:` line and the first subtask; a new `Context:` list now goes above `Comments:` too.
  Blank lines as for the Outcome and `Context:` (R-3.1.71, R-3.1.72): before the list under a
  table, a quote or another list's bullet; after it above an `Outcome:` line or a line its last
  bullet would take in. A new Outcome under a bullet of the description gets a blank line before
  it too, so it is not shown inside the last comment in other editors.
- The app writes as `app` (the desktop shell's actor), the CLI as `cli`, an agent as
  `agent:<name>`: the app does not know the person's handle yet (R-3.10.28), so a person's
  comment from the app reads `app` until it does.
- A comment's text that would read back as other markdown (a task, heading, table, quote, rule or
  code block) is refused, not rewritten; a long result belongs in a note linked from a comment.
- The CLI numbers comments from 1 (`show`, `comment --edit <n>`, `--delete <n>`), as `done
  --option` numbers options; MCP's `index` counts from 0 in `get_task`'s `comments`.
