---
title: A vault's account owner stays an owner until an explicit transfer
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [server]               # one or two of the spec's areas, e.g. invoicing
spec: ["3.8"]                # the docs/SPEC.md section(s)
tests: ["crates/vaultd/tests/db/cases/members.rs: the_account_owner_stays_until_a_transfer, roles_and_the_last_owner", "crates/vaultd/tests/db/cases/isolation.rs: no_vault_endpoint_reaches_another_vault, ids_from_another_vault_never_match, repository_calls_are_scoped_by_the_grant", "crates/vaultd/src/http/error.rs: codes_are_unique_and_statuses_are_errors, maps_store_and_authz_outcomes"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 38 (vaultd-db): "Which account does a vault belong to after its creator steps down
or is removed?" `vaults.owner_id` (tenancy and quotas, 05 "Deployment") was set to the
creator and never changed, while R-2.8 let the creator be demoted or removed once another owner
existed. The product owner answered "Take the recommendation" on 2026-11-27: refuse to demote or
remove that owner until an explicit transfer.

## Decision

The vault's account owner (`vaults.owner_id`) is always an owner of it. `change_role` (to a lower
role) and `remove_member` on them answer 409 `account_owner`, after R-2.8's `last_owner` check,
whoever asks (another owner or they themselves). `POST /vaults/{id}/transfer` `{user_id}` moves the
account to another owner of the vault under the vault lock and answers `{vault}`; a member who is
not an owner is 422 `validation_failed` on `user_id`; a user who is not a member (or of another
vault) 404; a caller who is not the account owner 403 `forbidden`. Vaults show
`account_owner_id`. R-3.8.15, 05 "Deployment".

## Alternatives turned down

- Keep `owner_id` as the creator forever: the account and its quotas follow a user with no role in, or no
  access to, the vault.
- Move `owner_id` silently to another remaining owner on demotion or removal: the account would move
  to someone who never agreed to it.

## Conventions taken during the build

- Only the current account owner may transfer, because the transfer moves the account (assumed 2026-11-27, confirmed by the owner 2026-12-08; the alternative is any owner of the vault).
- The error code `account_owner`, the route `/vaults/{id}/transfer` and the field
  `account_owner_id`.
- No migration: vaults whose creator was already demoted or removed before this change keep that
  `owner_id`; there is no deployment yet.
