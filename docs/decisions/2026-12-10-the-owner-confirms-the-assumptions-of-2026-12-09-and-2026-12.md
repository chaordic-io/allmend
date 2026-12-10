---
title: The owner confirms the assumptions of 2026-12-09 and 2026-12-10
date: 2026-12-10
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.149, R-3.6.99, R-3.10.53, R-3.6.87]   # the docs/SPEC.md section(s)
tests: [app/src/shell/VaultMenu.test.tsx, crates/vault-core/src/session/procedure_edit/tests.rs, app/src/shell/editor/procedureSlash.test.tsx]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The open assumptions were put to the product owner with a recommendation each; the owner,
2026-12-10: "Agree with recommendations on the open items."

## Decision

The assumed behaviour stands as built and is now settled in the spec:

- **New vaults (R-3.6.149):** "Add starter templates" starts ticked on every question; an earlier
  answer is not remembered.
- **Where a "/" Decision or Section goes (R-3.10.53):** a blank line, or one holding only a list
  marker, is replaced in place; on a list item the block goes after the item and its subtasks;
  just above a deeper list it takes that list's indentation; a setext heading is never split; a
  blank line is added where the next line would run into the block.
- **A mapping `inputs:` (R-3.10.53):** Input is refused with the reason `inputs`; the frontmatter
  is not rewritten.
- **A refused Decision or Section (R-3.6.99):** the note's live region says so and nothing is
  written.
- **The folder scan (R-3.6.87, decision 2026-12-09-the-folder-scan-runs-at-the-interval-only-…):**
  on Windows, FUSE and 9P mounts, network file systems and wherever the watcher isn't known to
  report every change, the scan runs at the chosen interval.

## Alternatives turned down

The options put with each question: the box unticked or remembered; a Decision always on a new
line after the cursor's; a mapping `inputs:` rewritten as a list; the folder scan once a minute
everywhere. Each was turned down for the reasons in the decisions and proposals that raised it.
