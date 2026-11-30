---
title: Give and Edit context send what to add and remove
date: 2026-11-30
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux, format]           # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.72, R-3.10.34, R-3.6.85]
tests:
  - crates/vault-core/src/session/tests/context.rs (r_3_6_85_give_keeps_every_bullet_the_dialog_never_showed, r_3_6_85_give_keeps_every_bullet_not_taken_off (property), r_3_6_85_removing_an_item_takes_off_the_bullet_that_brought_it)
  - crates/vault-core/src/format/context.rs (r_3_1_72_an_unlinked_bullet_given_back_is_kept)
  - app/src/shell/give/GiveDialog.test.tsx (the op the dialog sends; "R-3.6.85 over the real core": Give and Edit context over the WASM core)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

An agent found that "Give this to an agent" and "Edit context" (R-3.6.85) deleted bullets of the
task's `Context:` list: the dialog wrote `set_context { task, links }`, the whole list, built from
the items of the context pack. A bullet the pack never shows (one without a link, a link that
resolves to no note, an attached note the pack ranked in an earlier tier) was not in `links`, so
the write dropped it. That breaks "Never lose an edit" and R-3.1.72 ("a bullet without one ... is
kept as written").

## Decision

`set_context` (R-3.10.34) takes what to change, not the whole list: `set_context { task, add,
remove, assign? }`. The core reads the task's list, keeps every bullet as written except those an
entry of `remove` names (a link with the same key, or one that resolves from the task's note to
the same note or file with the same heading; a heading the note doesn't have names the whole note,
as the pack reads it; a bullet without a link only by its exact text), then appends each entry of
`add` that names none of the bullets left. The app sends the pinned and added items as `add` and
the removed items' links as `remove`; it never sends the bullets it was not asked to change, so it
cannot lose them by construction.

Also: when a list is rewritten, each bullet it keeps is written as its line was (its marker,
indentation and trailing spaces), only new bullets as `- <entry>` at the first bullet's
indentation (format `context_edit`, all callers). Before, every bullet was rewritten as `- `,
which turned a `* ` bullet into `- `.

MCP's `update_task.context` and the CLI's `edit --context/--uncontext` are unchanged: MCP's
`context` is the whole list by spec (R-3.3.89, "`[]` removes it"); the CLI reads the list as
`get_task` gives it (every bullet, unlinked ones verbatim), applies its changes with
`context_entries_with` and writes it with the rev it read, so a bullet it was not told to remove is
given back and kept.

## Alternatives turned down

- The app sends the unshown bullets back verbatim with the whole list: the app would need the
  list's raw entries (a new read) and every caller would still have to remember to send them; the
  loss stays possible, and a change made between the read and the write would still be reverted.
- A new op beside `set_context`: only the app used `set_context`, so a second shape would leave a
  dead whole-list op behind.

## Conventions taken during the build

- `add` and `remove` default to empty; an unknown `links` field is ignored (the app and the core
  ship together).
