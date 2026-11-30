---
title: 'Undo restores the shared backup only while it holds that Connect''s copy'
date: 2026-11-29
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux, agents]           # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.76, R-3.6.77]
tests: [app/src-tauri/src/connect/engine_tests.rs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review finding app-shell#1 (2026-11-29): every Connect and Disconnect of a file writes the one
`<file>.allmend-backup` (R-3.6.76, R-3.6.77), and Undo only checked that the file still had the
hash its Connect left. Connect vault A, connect vault B, disconnect B: the file is back to what A
wrote, the backup holds B's entry, and Undo A wrote that backup back, bringing B's entry (which
the user had just disconnected) into the agent app with no record left.

## Decision

- Each record keeps the SHA-256 of the backup its Connect wrote. Undo is offered, and runs, only
  while the file has the hash Connect left **and** the backup still has that hash (or Connect
  created the file). Otherwise Undo is not offered and does nothing; Disconnect still removes our
  entry exactly.
- A Connect that replaces the record of the same vault on the same row keeps that record, one
  step back only, in the new one. Undo of that Connect brings the entry back, so it brings that
  record back too.
- The backup's name stays `<file>.allmend-backup`, as R-3.6.76 says.

## Alternatives turned down

- A backup per connection (`<file>.allmend-backup-<id>`): Undo would work in more cases, but it
  changes the backup's name the spec gives and leaves one more file per connection beside another
  app's config, which the user then sees and has to clean up.
- Undo only for the newest record that touched the file: a Disconnect writes the backup too, so
  the newest remaining record can still hold a backup that isn't its own.
- Keeping the file's content before Connect in `connections.json`: another app's config may hold
  its own secrets, which the app's records must not copy (R-3.6.76).
