---
title: The CLI gets note and file commands with --as for agents without MCP
date: 2026-11-29
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner (delegated)] # who decided (names or roles); empty when an agent decided alone
area: [ux, agents]
spec: [R-3.3.84, R-3.3.85, R-3.3.86]
tests: [crates/vault-cli/tests/cli.rs]  # r_3_3_84_*, r_3_3_85_*, r_3_3_86_*
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Agents that run only a shell (CLI-only, or in a sandbox the user brings,
docs/decisions/2026-11-29-sandboxed-agents-mean-bring-your-own-sandbox-no-generated-sa.md) could
write notes only by editing the files, where nothing checks the version they wrote over and
history names them only when `allmend watch --as` runs. The product owner took the
recommendation on 2026-11-29: "your recommendations so attribution stays intact".

## Decision

`allmend note show|write|append|edit|rename|move|delete` and `allmend file
add|rename|move|delete` (SPEC R-3.3.84 to R-3.3.86). The content commands run MCP's own note
tools (`read_note`, `write_note`, `append_to_note`, `edit_note`), so `--if-rev` is MCP's
`expected_rev` with the same compare-and-swap, and `edit --replace/--with` has `edit_note`'s
literal match, uniqueness rule and refusals. Rename, move and delete, and the file commands, are
the session ops the app's notes tree uses, so links are rewritten as the app rewrites them and a
delete is undoable. Every one of them takes `--as agent:<name>` (and `--instance`); without it the
actor is `cli`, as for other CLI writes.

## Alternatives turned down

- Leaving CLI-only agents to edit files under `allmend watch --as`: no compare-and-swap, no link
  rewriting on a rename, and attribution only while the watcher runs.
- A second note-writing implementation in the CLI: CLAUDE.md "one implementation of the format";
  the commands call the MCP tools and session ops instead.
- `write` without `--if-rev` replacing an existing note: MCP refuses that (`expected_rev` is
  required when the note exists), and the CLI follows MCP.

## Conventions taken during the build

- `<note>` is resolved as a wiki link (path, file name, then title); a write to an unknown name
  creates a note only when the name is a vault path ending in `.md`.
- `--as` with an agent also notes the agent's presence (R-3.3.83), with `--instance`, so a
  CLI-only agent shows as seen on this device (assumed 2026-11-29, confirmed by the owner 2026-12-08). `--instance`
  without `--as` is invalid usage.
- `--as` takes only `agent:<name>`, as `allmend mcp --as` does (R-3.3.82).

## Follow-up 2026-11-30: `add`, `done` and `edit` take `--as` too

Trigger: `allmend edit --context-text` (step 5) let a CLI-only agent add its findings to a task's
`Context:` list, but `edit` had no `--as`, so the write was recorded as `cli` and the pack said
"attached by the command line". Decided by an agent, as a technical gap in this decision: `add`,
`done` and `edit`, the task-writing commands that had no `--as` (`claim`, `release` and `next`
had their own, R-3.3.79), take the same `--as agent:<name>` and `--instance`, checked and noting
presence exactly as here (R-3.3.92). `project status --complete-open`, `lint --fix`, `undo`,
`attach`, `folder new`, `project new|mark|unmark` and `init` stay the actor `cli`: they are
upkeep a person runs, not what an agent's work writes.
