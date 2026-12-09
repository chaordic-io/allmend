---
title: 'New procedure is one core op, create_procedure, writing the example kept as per-locale data'
date: 2026-12-09
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [format, ux]           # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.90, R-3.10.43, R-3.6.119]  # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/vault/procedure_example/tests.rs, crates/vault-core/src/session/tests/procedures.rs, app/src/shell/notes/procedures.test.tsx]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product decision 2026-12-09-procedures-explain-themselves-an-empty-state-brief-a-worked-
(idea 2: "New procedure" writes a runnable worked example in the app's language) needed a way to
write it. Before, the app sent two ops, `create_note` then `mark_procedure`, and undid the first
when the second failed (app/src/shell/notes/procedures.tsx), so a failure between them could leave
an unmarked note behind and the toast's Undo had to take two changes back.
docs/proposals/procedure-guidance.md §3.2 proposed the shape as a convention.

## Decision

- One op in vault-core, `create_procedure { folder, name, locale }`, writes the note titled `name`
  in `folder`, marked `type: procedure` and holding the example, as one change by the actor (one
  undo). It names, numbers and refuses the note exactly as `create_note` does (R-3.10.15): both
  go through one `Session::create_note_with`, so the two can't drift. It crosses to the desktop
  shell and the web build as every op does (`applyOps`); no shell gained a command, and no MCP
  tool or CLI command was added.
- The example's text is data: `crates/vault-core/src/vault/procedure_example/<locale>.md`, one
  file per launch locale, holding the frontmatter (`type: procedure`, the locale's `inputs:`) and
  the body after the title; the core puts `# <name>` between them. A locale tag picks its file
  with the same function that picks a starter set (`starter::locale_row`, R-3.1.88), so a locale
  is a row, never a branch (E4), and a tag gets the same language for both.
- `mark_procedure` is unchanged and never writes the example.

## Alternatives turned down

- **Keep `create_note` + `mark_procedure` and add a third op to write the example:** three changes,
  a longer undo dance in the app, and a window where a failure leaves a half-made procedure.
- **The app writes the example text** (strings in the catalogues, sent with `write_note`): format
  knowledge in the UI, against "one implementation of the format", and the text couldn't be
  lint-tested in the core where the format's rules are.
- **The example as a starter template** (R-3.1.88): a template is no procedure, and "New procedure"
  would need a template picker step (proposal §4).
- **A `template` field on `create_note` pointing at a built-in example:** mixes a vault note (a
  template) with built-in data, and would still need marking.
- **A separate locale resolver for the example:** the starters' one is shared instead, so the two
  never pick different languages for one tag.

## Conventions taken during the build

- The file holds the whole frontmatter, `type: procedure` included, so each file reads as the note
  it becomes; a test pins that every file starts with `---\ntype: procedure\ninputs: [`.
- A name already taken is numbered (`Hand-over 2`), as `create_note`'s is, not `conflict` as the
  proposal's §5 said: `create_note` numbers, and the op names notes as it does.
