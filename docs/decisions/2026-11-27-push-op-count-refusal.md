---
title: A push with 0 or more than 1000 ops is refused with 422 validation_failed on ops
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [server]               # one or two of the spec's areas, e.g. invoicing
spec: ["3.9"]                # the docs/SPEC.md section(s)
tests: ["crates/vaultd/tests/db/cases/sync.rs: push_and_pull (empty push), blob_uploads_are_checked (1001 ops)"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 40 (vaultd-http): "R-3.9.3's '1 to 1000 ops' answers two different codes at its two
ends." A push of 1001 ops got 422 `validation_failed` with field `ops`; an empty push got 400
`invalid_body` with no field, so clients branching on `code` handled the two ends of one limit
differently. The product owner answered "Take the recommendation" on 2026-11-27: both answer 422
`validation_failed` on `ops`.

## Decision

`POST /vaults/{id}/changes` checks the op count before anything else in the body: fewer than 1 or
more than 1000 ops is 422 `validation_failed` with `field: "ops"` and `detail: "1 to 1000 ops"`
(R-3.9.3). The sync service's own empty-change check stays as a defence for other callers.

## Alternatives turned down

- Keep 0 ops as 400 `invalid_body` and over 1000 as 422: one documented limit with two codes.
