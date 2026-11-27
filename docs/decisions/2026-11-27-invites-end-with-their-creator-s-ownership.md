---
title: A demoted or removed owner's open invites are revoked in the same step
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [server]               # one or two of the spec's areas, e.g. invoicing
spec: ["3.8", "2"]           # the docs/SPEC.md section(s)
tests: ["crates/vaultd/tests/db/cases/members.rs: a_demoted_or_removed_owners_invites_are_revoked"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 28 (vaultd): "Does an invite stay valid after the owner who made it is demoted or
removed?" `accept_invite` never checked that the invite's creator was still an owner, so an
untrusted owner's invite as editor stayed usable for up to 30 days after they lost the right. The
product owner answered "Take the recommendation" on 2026-11-27: revoke that owner's open invites
in the same step (R-2.6).

## Decision

When `change_role` demotes an owner, or `remove_member` removes one, every open invite they made to
that vault is revoked in the same transaction, under the vault lock. Accepting one then answers
`invite_not_found`, and it leaves the vault's invite list. Invites of other owners stay. R-3.8.8.

## Alternatives turned down

- Keep the invite valid until it expires or is revoked: a delegated right would outlive the
  delegator's role, unlike agent tokens (R-2.6).
- Refuse acceptance when the creator is no longer an owner: the invite would stay listed as open
  while it can never be used, and would come back if the creator were promoted again.
