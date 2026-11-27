---
title: Open event streams re-check the caller's access every minute and end once it is lost
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [server]               # one or two of the spec's areas, e.g. invoicing
spec: ["3.9"]                # the docs/SPEC.md section(s)
tests: ["crates/vaultd/src/http/sync.rs: r_3_9_7_streams_end_once_the_caller_loses_access", "crates/vaultd/tests/db/cases/sync.rs: event_streams_end_once_access_is_lost", "crates/vaultd/src/config.rs: parses_a_minimal_file_with_conservative_defaults, refuses_bad_files"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 7 (vaultd): "An open event stream keeps announcing revisions after the caller
loses access." `GET /vaults/{id}/events` checked authorisation once, when the stream opened, so a
removed member or a revoked token kept hearing every revision number for as long as the
connection stayed open. The product owner answered "Take the recommendation" on 2026-11-27:
re-check access periodically and end the stream once it is lost.

## Decision

Every `[sync] events_recheck_secs` (default 60, at least 1) an open stream decides again whether
its caller may read the vault: a device token by its hash (still active) and the user's current
role; an agent token by its id (not revoked, not expired; a refresh keeps the id) and its scope
and creator's role (R-2.6). Once the answer is no, the stream ends. When the re-check cannot reach
the database, the stream ends too (one error log); the client reconnects and is checked afresh.
R-3.9.7.

## Alternatives turned down

- Leave open streams running until they reconnect: a caller without access keeps learning the
  vault's revisions and their timing, for days.
- Close the vault's streams at once on every membership change or revocation (an in-process
  signal plus `NOTIFY` across replicas): more moving parts (E1) for a gap of at most a minute.

## Conventions taken during the build

- The interval: one minute by default, configurable for operators and tests; a re-check on each
  event as well was not added, since a timer bounds the gap whether or not the vault is busy.
