---
title: Context packs are assembled by fixed rules and the chosen context is written into the task as a Context list
date: 2026-11-30
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [mcp, ux, format]      # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.72, R-3.3.89, R-3.3.90, R-3.3.91, R-3.10.34, R-3.6.85, R-3.6.86]
tests:
  - crates/vault-core/src/format/context.rs (r_3_1_72_*, the round-trip property)
  - crates/vault-core/src/session/tests/context.rs (r_3_10_34_*, q6_*, the budget properties and the large-vault time)
  - crates/vault-mcp/tests/mcp.rs (r_3_3_89_*, r_3_3_91_*, r_3_1_72_*)
  - crates/vault-core/src/vault/guide.rs (r_3_3_91_*, the shell-quote property)
  - app/src/shell/give/context.test.ts, app/src/shell/give/GiveDialog.test.tsx
  - crates/vault-cli/tests/cli.rs (r_3_3_90_*, r_3_3_91_*, r_3_1_72_*), crates/vault-cli/tests/mcp_stdio.rs (r_3_3_89_*)
superseded-by:               # set later: the file of the decision that replaced it
---

> **Superseded in part by** 2026-11-30-a-context-pack-is-text-and-links-the-agent-follows-the-links
> (product owner): a pack is text and links, never a note's content. Gone with it: the character
> budget and `[context] budget` (§Q3), outlines and cutting, the secret check and "Include anyway"
> (§Q6), `expand`, budget fitting, the rules' reserve, and the review answers below for
> vault-core-session#5, #6 and the `--allow-secret`/`allow_secrets` half of app-ui-core#2, #3.
> Still in force: no model of ours, the `Context:` list (§Q1, §Q2), decision notes (§Q4), agents
> attaching (§Q7), the one-op Give and the ready prompt, the terminal line, `path:line` naming
> (vault-core-session#7), the Windows line (app-ui#3, delta1#2) and delta2#1.

## Trigger

docs/proposals/context-packs.md (product owner, 2026-11-29: "I think this makes all the sense in
the world, write up the proposals."; "How can the context packs work, if we don't have our own
LLM?"), built as agents-in-the-app step 5. Its §Q questions were not answered; the product owner's
autonomous rule (2026-11-29: "If decisions are needed that are blocking progress, take your
recommendation, but keep going") applies. Each answer below is **the recommended answer taken
under the autonomous rule, not confirmed by the owner**, and every user-visible rule it creates is
marked `(assumed 2026-11-30, not confirmed)` in the spec.

## Decision

- **No model of ours** (proposal §3.1): the pack is the vault's link graph, ranked search
  (Tantivy, R-3.2.29) for the task's title words, recency and a character budget, in fixed tiers,
  every item with its reason (R-3.10.34). The agent the person brought does the thinking and can
  `expand`.
- **§Q1 (a)** the chosen context is written into the task; **§Q2 (a)** as a `Context:` line and one
  bullet per link, like the guide's `Log:` (R-3.1.72); links only, never copied text.
- **§Q3 (a)** default budget 24,000 characters (about 6,000 tokens), `config.toml` `[context] budget`
  and per call, at most 200,000.
- **§Q4 (a)** a project's decision notes: the notes in its `decisions/` folder and the notes in the
  project its done tasks' Outcomes link to.
- **§Q6 (a)** an item whose text matches well-known secret patterns is left out and listed as
  "looks like a secret", with "Include anyway" (`allow_secrets`).
- **§Q7 (a)** people and agents may both attach, each write attributed.
- Not now: **§Q5** the read log and **§Q8** semantic search are later steps (L1; only if the recall
  eval shows keyword search too weak).
- Budget fitting takes the rank-order prefix (stops at the first item that doesn't fit) rather than
  skipping it and trying smaller ones, so a larger budget always keeps every item of a smaller one
  and the result is easy to explain.
- "Give this to an agent" writes the assignee, the `@id` and the list in one op (`set_context` with
  `assign`), so one undo takes the hand-over back. The ready prompt is one English source
  (`work_on_task_prompt`) shared by the MCP prompt `work-on-task`, translated in the app's
  catalogues; a test pins the tool names in every locale to the server's tool list.
- The terminal line is offered only for Claude Code (`claude "<prompt>"`, checked against
  `claude --help`); Copilot CLI's flags could not be checked here (its docs name only the
  non-interactive `--prompt`), so it gets the prompt alone. A sandboxed agent gets the same prompt
  (decision 2026-11-29-sandboxed-agents-mean-bring-your-own-sandbox-no-generated-sa).

Confirmed by the product owner on 2026-12-08 ("agree to all assumptions"; decision
2026-12-08-the-owner-confirms-every-assumption-made-up-to-2026-12-08).

## Alternatives turned down

- Attach only, assemble only, a snapshot copied into the task, a `@context(...)` token or front
  matter, a token budget, our own model, semantic search in the first version, reads in history:
  as proposal §4 gives the reasons.
- Greedy fitting that skips an item too large and tries the next: uses the budget better, but a
  larger budget could then drop an item a smaller one kept (not monotone).
- One-line `Context: [[A]], [[B]]` (§Q2 (b)): harder to edit item by item.

## Conventions taken during the build

- Related search uses the title's first six words of at least four letters or digits, eight hits
  each, scores summed; `AGENTS.md` is only ever the rules tier; a link to a heading gives that
  heading's section; files are named, never read; at most 12 items for the project's Outcomes, the
  siblings and the related tier, 10 recent changes from the last 7 days.
- "Attached by" is read from the newest of the note's last 30 changes that added the bullet's line.

## Review answers (assumed)

The first review loop over step 5 raised eight questions; the product owner had said blocking
decisions take the recommended answer, so these were built as recommended and are marked
`(assumed 2026-11-30, not confirmed)` in the spec until the owner confirms them.

- vault-core-session#5, #6 (R-3.10.34): the rules' share is held back at every budget, as much of
  the rules as is left after the task (cut and marked `truncated`), so a larger budget keeps every
  item of a smaller one, the rules included. Turned down: reserving only when the rules fit whole
  (a larger budget could drop an item), rules last like any tier (they could be left out), and
  dropping the monotonicity claim. A property test sweeps rules near the 2,000-character reserve.
- vault-core-session#7 (R-3.10.34, R-3.3.89, R-3.3.90): `exclude` and `allow_secrets` name a task
  only by its id, or `path:line` without one; a path names the note (and its changes), never its
  tasks. The app's `contextName` names a task the same way, and Give names such a task by its line
  after the write (the list's lines can move it down). Turned down: a path naming every task in
  its note (removing one task removed many), and hiding Remove for tasks without an id.
- app-ui-core#2, #3 (R-3.3.91, R-3.6.85): the ready prompt carries what was let in with "Include
  anyway" as `allow_secrets`, and its CLI fallback carries `--exclude` and `--allow-secret` for the
  same items, each name in POSIX single quotes; vault-core's `work_on_task_prompt` and the 12
  catalogues alike. Turned down: the choice affecting only the preview, a marker in the vault, and
  dropping "Include anyway".
- app-ui#3, delta1#2 (R-3.6.85): for a Windows vault folder Claude Code gets `Set-Location
  -LiteralPath '<folder>'; claude` (single quotes doubled, typographic ones too) with no prompt on
  the line; the person pastes the prompt. Turned down: the `&&` line (Windows PowerShell 5.1 has
  none; through `claude.cmd` a `&` in a title runs as a command) and the prompt on the PowerShell
  line (the same `claude.cmd` risk). Not checked on a Windows machine yet.
- delta2#1 (R-3.1.72, R-3.3.89): only an exact as-written match keeps a bullet without a link;
  `[[text]]` of its text is a new link, so a note of that name gets attached. The CLI and MCP give
  such bullets back verbatim (`get_task`'s entries); the conversion into entries moved into
  `ops::set_context`/`with_context`, which know the task's list. Turned down: `[[text]]` being the
  bullet (attaching then silently did nothing), and linking only when the name resolves.
