---
title: A context pack is text and links; the agent follows the links
date: 2026-11-30
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [mcp, ux]              # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.72, R-3.3.89, R-3.3.90, R-3.3.91, R-3.10.34, R-3.6.85]
tests:
  - crates/vault-core/src/session/tests/context.rs (r_3_10_34_a_pack_is_the_task_as_text_and_links_with_reasons, r_3_10_34_a_pack_never_copies_a_notes_content, r_3_10_34_a_found_tier_lists_at_most_its_cap, r_3_10_34_a_note_for_the_agent_is_written_as_text_and_given_word_for_word, r_3_10_34_exclude_leaves_out_found_items_only)
  - crates/vault-mcp/tests/mcp.rs (r_3_3_89_a_pack_is_links_and_exclude_leaves_out_found_ones, r_3_3_89_get_task_context_refuses_the_removed_parameters)
  - crates/vault-cli/tests/cli.rs (r_3_3_90_*, r_3_3_91_the_prompts_cli_fallback_leaves_out_what_the_person_removed, r_3_3_90_uncontext_matches_bullets_as_the_app_does)
  - crates/vault-core/src/vault/guide.rs (r_3_3_91_the_prompt_carries_removed_items_to_mcp_and_the_cli)
  - app/src/shell/give/GiveDialog.test.tsx, app/src/shell/give/context.test.ts
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-11-30, looking at step 5 ("Give this to an agent" and context packs) as
built under the earlier assumed design (decision
2026-11-30-context-packs-are-assembled-by-fixed-rules-and-the-chosen-co):

1. "It seems we are limiting the context for no good reason, if I give a link to a whole note, I
   expect the whole note to be relevant, don't you think?"
2. "A link is to a whole note, and an agent should be allowed to follow the link to full content."
3. "The way I see it, we can add text, or links to context. If we summarize, add it straight to
   the context, if not and its a link, up to agent to follow and read."
4. Asked what the pack does with what it finds on its own, the owner chose "Links too, no
   budget": found items are listed as links with a reason, like the person's links; the agent
   opens what it needs. Short facts that are already text (a blocker's Outcome, a task title) go
   in as text. No budget, no cutting, no secret check. One rule everywhere.

## Decision

A context pack (R-3.10.34; MCP `get_task_context`, R-3.3.89; `allmend context`, R-3.3.90; the Give
dialog, R-3.6.85) is text and links, never a note's content:

- **The task itself, as text:** its line, its description (Log and Outcome included), its
  subtasks, its parent's title and its project.
- **The task's `Context:` list, as written** (R-3.1.72): a bullet that is text (a summary, a note
  for the agent) goes in word for word; a bullet with a link goes in as the link (the note, heading,
  task or file, its title, and the words written after the link, its "— why"), never the linked
  note's content. A bullet whose link names nothing goes in as its text. Every bullet is one item,
  in its order. What the task's line and description link to is listed the same way ("linked from
  the task"), never capped.
- **Found items, as links with a reason:** its blockers (each with its Outcome and ticked options
  as text), the notes their answers link to, what links to the task, the project's overview,
  decision notes and done tasks (with their Outcome as text), the parent, siblings and waiting
  tasks (by title), ranked search hits, recent changes (one line each) and the vault's rules
  (`AGENTS.md`, as the link "your rules for agents"). The reasons and the rank order are kept.
  Each found tier lists at most 10 items (`CONTEXT_TIER_CAP`): a count, not a size.
- **The agent opens what it needs** in full (`read_note`, `get_task`, `allmend note show`,
  `allmend show`). The ready prompt, the MCP prompt `work-on-task`, the tool's description and the
  agent guide (version 15) say it plainly: a link is to the whole note or task; open the ones you
  need; the pack is a starting point, not a limit.
- **The person can add text:** the Give dialog's "Add a note for the agent" writes a bullet
  without a link (`set_context`'s `add_text`), which the agent gets word for word. A text bullet is
  taken off by its exact text, as before.
- **Kept:** `exclude` (a person's removal of a found item; the ready prompt and the CLI fallback
  carry it), naming by id or `path:line` (vault-core-session#7), pin and attach (`set_context { add,
  remove }`, decision 2026-11-30-give-and-edit-context-send-what-to-add-and-remove). `exclude`
  leaves out found items only: the task and its list are never left out (a bullet is taken off the
  list instead). `include <tier>` is kept: the detail panel reads only the `attached` tier (no
  search, no history scan), and an agent can ask for the person's list alone.
- **The dialog** shows a count ("2 of yours · 4 found") instead of the character meter.

**Removed** (nothing was published, so removed rather than deprecated): the character budget and
`[context] budget`, outlines and cutting, the `budget`, `used`, `approx_tokens`, `chars`,
`truncated`, `secret` fields and the `omitted` list, the secret check with `allow_secrets`,
`--allow-secret` and "Include anyway", the rules' reserve, `expand` (an agent follows links itself)
and the `expanded` tier, "Didn't fit" and "Add" in the dialog.

**Made moot:** review question vault-core-session#1 (`allow_secrets` by `path:line` drifting
between Give and the agent's call) is gone with `allow_secrets`. `exclude` by `path:line` may still
drift (a line moved between Give and the agent's call): harmless, an unrelated found link is left
out, as R-3.10.34 now says. The earlier decision's review answers vault-core-session#5 and #6 (the
rules' share at every budget) and app-ui-core#3's `--allow-secret` half are moot; app-ui-core#2
(`exclude` in the prompt and the CLI fallback) stands.

## Alternatives turned down

- **One character budget, cutting chosen notes to outlines** (the earlier assumed design, decision
  2026-11-30-context-packs-are-assembled-by-fixed-rules-and-the-chosen-co): limits the context for
  no good reason; a link the person gave means the whole note is relevant (owner, quote 1).
- **Chosen notes inline and whole, a budget for found items only** (proposed the same morning):
  replaced by the owner's simpler model; still copies notes the agent can read itself, and keeps a
  budget and a secret check to explain.
- **Found items inline within a budget:** the same cutting and ranking-by-size problems, for items
  the person never chose.
- **Only the person's list, no gathering:** loses the blockers' answers, the project's decisions
  and related notes the agent would not know to look for; listing them as links costs little.
- **Keeping the secret check for links:** a link carries no secret; the agent reads the note with
  its own tools and permissions, as it could anyway.

## Tried and abandoned

- The budgeted pack with outlines, a rules' reserve and a secret net was built and reviewed (step
  5, review run 1) before this decision; its code and tests were removed in this change.

## Conventions taken during the build

- The cap is 10 per found tier (answers, links to the task, project, neighbours, related, recent;
  the rules are one item). What the task's own line and description link to is not capped, as it
  is the person's.
- A link bullet's "why" is the text after its link with a leading `—`, `–`, `-` or `:` taken off.
- A change keeps its one line as text ("cli changed (Plan.md) at …"); a blocker's text is
  `Outcome: …` and `Chosen: <option>` lines; any other found task's text is its Outcome, if any.
- `allmend edit --context/--uncontext` now matches bullets with vault-core's `set_context` rule
  (`ops::context_change`, review question vault-cli#5); an `--uncontext` that names no bullet is one
  warning, and an edit that writes nothing prints "Nothing changed in <id>".
- The guide's version is 15 (14 was the budgeted pack's text, never released).
- Agents add text as people do (by agent, 2026-11-30, from the owner's "we can add text, or links
  to context"): MCP `update_task` takes `context_add_text` and the CLI `edit --context-text`, the
  same vault-core rule as the app's `set_context` `add_text` (`format::context_text`). The
  whole-list `context` stays links only (a plain text there is a note name), so there is one way
  to add text. Turned down: reading a plain text in `context` as text (it already means a note
  name, and the two cannot be told apart). A text is written word for word, trimmed, with a
  leading list marker dropped (`- Ask Sam` is one bullet, not `- - Ask Sam`); one that would
  read back as something else (starting with a link, a task, a quote) is refused rather than
  written as a link: before, the app's `add_text` "[[Budget]] has the numbers" attached `Budget`.
  The guide's text says so, still version 15. SPEC R-3.1.72, R-3.3.89, R-3.3.90, R-3.10.34.
- "Add a note for the agent" checks a text before listing it (review question app-ui#2, the
  reviewer's recommendation, assumed 2026-11-30, confirmed by the owner 2026-12-08): the app asks vault-core
  (`session::context_text_check`, `CoreApi.contextText`), so it parses no markdown; a text the
  core would refuse or that would write nothing is not listed, and the field says why. Turned
  down: accepting any text and failing Give with the generic "the input isn't valid" (the
  behaviour before); mapping the refusal to a message only on Give (the person learns late, and
  the assignment fails with it). An agent's CLI write of such a text is attributed to it with
  `allmend edit --as agent:<name>` (R-3.3.92). SPEC R-3.6.85, R-3.10.34.
