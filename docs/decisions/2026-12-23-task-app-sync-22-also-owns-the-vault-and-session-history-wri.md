---
title: 'Task app-sync/22 also owns the vault and session history writers, the live editor and the catalogues'
date: 2026-12-23
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync]                     # one or two of the spec's areas, e.g. invoicing
spec: [R-3.9.14]                     # the docs/SPEC.md section(s)
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: docs/assumptions/app-sync.md#a137 # where it came from
---
## Trigger

Assumption app-sync#a137 (blocking): task app-sync/22 (co-authors on a session's writes, undoing a
session in Changes, proposal §Q16 (a)) can't be built inside the paths it owned. History records are
built in crates/vault-core/src/vault and crates/vault-core/src/session, the feed's ChangeEntry is in
session/api.rs, only the live editor (app/src/shell/editor) knows a session's participants, and the
Changes button needs strings in all twelve catalogues. The builder asked rather than step outside.

## Decision

Option 1 (recommended): the task also owns crates/vault-core/src/vault, crates/vault-core/src/session,
app/src/shell/editor and app/src/i18n/locales, and builds the design in A137: ChangeRecord gains
optional `coauthors` and `session`, the push body and wire Change carry them, the server accepts only
`user:` members of the vault as co-authors (with a cross-vault isolation test), the editor passes the
session's participants and id to its saves, and Changes names and undoes a session as a whole. A scope
correction in the task plan, as for A5; the behaviour is the owner's answer to §Q16 (a).

## Alternatives turned down

- Split into a second task: the same work in two passes, with nothing producing co-authors meanwhile.
- Work out participants in app/src/core/live.ts from presence: repeats the editor's rule for who
  writes (E2) and records wrong co-authors (two panes of one note, the final write after the others
  left, a joining page's first save).
