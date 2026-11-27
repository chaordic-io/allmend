---
title: MCP opens only the vault a call uses
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [server, agents]       # one or two of the spec's areas, e.g. invoicing
spec: ["3.3.2", "3.13"]      # the docs/SPEC.md section(s)
tests: ["crates/vaultd/tests/db/cases/mcp.rs: a_call_opens_only_the_vault_it_uses", "crates/vault-mcp/tests/resolver.rs: r_3_3_48_a_call_opens_only_the_vault_it_uses"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 14, "Every MCP tool call refreshes every vault in the token's scope"
(`crates/vaultd/src/mcp/mod.rs`): the remote MCP resolver opened a session, and caught its mirror
up with the store, for every vault in the token's scope on every request, so a call's cost grew
with the scope's size. Lazy sessions need another way to know which vaults are initialised,
because unsynced vaults are left out of the caller's vaults (R-3.13.4), which decides whether an
argument-less call needs `vault`. The product owner answered "Take the recommendation"
(2026-11-27): lazy sessions plus a cheap "is initialised" check per vault, so results stay as they
are and each call opens and refreshes only the vault it uses.

## Decision

- A request's caller holds, for each vault in scope, a session that is opened (and caught up with
  the store, R-3.13.3) only when the request uses that vault, at most once per request
  (`vault_mcp::CallerVault::lazy`). Stdio keeps its one already-open session
  (`CallerVault::open`), re-read before each request as before (R-3.3.48).
- `vaultd` decides whether a vault is initialised (has `.vault/config.toml`) without opening a
  session: one read of the store's head manifest, remembered once the vault is initialised; an
  uninitialised vault is looked up again on the next request (`Sessions::initialised`).
- `list_vaults` lists every initialised vault in scope with the same fields as before; a vault
  whose session the request has not opened has its settings read from the config at the store's
  head (manifest plus one blob, `Sessions::settings`), without opening or refreshing it.
- Results are unchanged: unsynced vaults are still left out, an argument-less call with one
  initialised vault uses it, a caller with only unsynced vaults gets `vault_not_initialised`.
  `resources/list` still opens every vault in scope, since it lists every vault's notes.

## Alternatives turned down

- Keep eager per-call sessions for every vault in scope: correct, but each call's cost grows with
  the number of vaults in the token's scope.
- Lazy sessions where an unsynced vault is listed and an argument-less call with several vaults in
  scope needs `vault`: cheaper still, but changes what callers see (R-3.13.4).

## Conventions taken during the build

- The "initialised" cache keeps only positive answers: a vault never goes back to having no
  config in normal use, and should its config be deleted, the session for it fails to open with
  `vault_not_initialised` when a call uses it.
- A session that fails to open answers that error for every use of the vault in the same request
  (it is not retried within the request).
