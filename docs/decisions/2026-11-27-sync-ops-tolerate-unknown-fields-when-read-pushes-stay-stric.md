---
title: Sync ops tolerate unknown fields when read; pushes stay strict
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]
area: [sync, server]
spec: [R-3.4.20]
tests: [crates/vault-core/src/sync/wire.rs r_3_4_20_ops_read_leniently_but_pushes_strictly, crates/vaultd/tests/db/cases/sync.rs blob_uploads_are_checked (the push with an unknown op field)]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 43: "Should clients in the field reject sync ops that carry a field they do not know?" `Op` was `deny_unknown_fields` and the same type parses the changes pages every client pulls, so a newer vaultd adding an op field would have stopped every older client syncing. The product owner answered "Take the recommendation" (2026-11-27, in the review report).

## Decision

`wire::Op` ignores fields it does not know when it is read (clients reading changes and manifests, the store replaying its log). `vaultd`'s push request reads its ops through `wire::strict_ops`, a strict mirror of `Op` (`deny_unknown_fields`), so a push with an unknown op field is refused as 400 `invalid_body`. A new op field that changes meaning still needs a new API version; one older clients may ignore does not.

## Alternatives turned down

- Strict ops everywhere (the old behaviour): any new op field would need a new API version and would stop older clients.
- Versioning the changes endpoint now (a `format` per change): more machinery before any new field exists.
