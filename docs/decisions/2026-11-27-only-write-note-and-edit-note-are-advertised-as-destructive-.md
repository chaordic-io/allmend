---
title: Only write_note and edit_note are advertised as destructive MCP tools
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [mcp]                  # one or two of the spec's areas, e.g. invoicing
spec: ["3.3"]                # the docs/SPEC.md section(s)
tests: ["crates/vault-mcp/tests/mcp.rs: r_3_3_40_only_write_note_and_edit_note_are_destructive"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 20 (vault-mcp): "Should write_note and edit_note be advertised as destructive?"
`tools_for` set `destructiveHint: false` on every tool, so MCP clients could auto-approve a call
that replaces a note's whole content. The product owner answered "Take the recommendation" on
2026-11-27: "Yes, those two only; record in R-3.3.40."

## Decision

`write_note` and `edit_note` carry `destructiveHint: true`; every other tool carries false. The
read tools keep `readOnlyHint: true`. The flag lives on each `ToolSpec` (`destructive`). R-3.3.40;
docs/spec/03-agents-mcp-cli.md "Tools" and "Write rules".

## Alternatives turned down

- Keep false for every tool, relying on history and undo (R-3.3.60): clients would not ask before
  a full-note overwrite.
- Mark every write tool destructive: clients would ask before every task edit, though creating,
  completing or moving a task never deletes text and is undone in one step.
