---
title: 'The desktop app confirms claims through its vault''s runner client, and names server actors from an answer kept beside the accounts'
date: 2026-12-22
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync/app]             # one or two of the spec's areas, e.g. invoicing
spec: [R-3.4.30, R-3.6.70, R-3.6.68, R-3.6.23]
tests: [app/src-tauri/tests/vaults_sync.rs, app/src-tauri/src/sync/claims.rs, app/src-tauri/src/sync/people.rs, app/src/shell/syncPeople.test.tsx, app/src/platform/accounts.test.ts, app/src/test/e2e/appSync.e2e.ts]
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/06            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

App-sync step 7 (task app-sync/06; docs/proposals/app-sync.md §3.6, §3.7, §Q7): "Take this" and
"Release claim" in a vault on a server must count only once the server committed them, as the CLI's
and MCP's claims do (R-3.4.30), with the account's member handle as the app's person; and the Changes
feed must name the people and devices whose changes it pulled. The task may change only `app/src`,
`app/src-tauri` and `docs`, not `vault-core`.

## Decision

- **Claims:** `core_apply_ops` hands a lone `claim_task` or `release_claim` in a vault with a remote
  to `sync::claims` (app/src-tauri/src/sync/claims.rs), which runs it through
  `SyncClient::confirmed` on the client of the vault's own sync runner (the `Link` keeps it while
  the runner runs). The local step is the session's public `claim_for_server` / `release`, after
  `refresh`, with the claimant built by `Session::claimant(actor, handle)`; the task is found from its
  address as the session's ops find it. Several ops with a claim among them are refused (`invalid`).
  No runner client (signed out, sync not started) or a transport that can't reach the server or is
  refused with 401: `unavailable` with `field: "server"`; any other unconfirmed outcome
  `unavailable` with `field: "sync"`. The app words both (`error.claimOffline`,
  `error.claimNotConfirmed`) and the `unconfirmable` claim refusal (`error.claimUnconfirmable`).
- **The app's person:** `sync::people` asks `GET /me`, `GET /vaults/{id}/members` and
  `GET /me/devices`; the member whose `user_id` is the account's id gives the handle. The answer
  (`{ me, names }`, no emails) is kept in the app's config folder beside the accounts,
  `people/<server vault id>.json`, written owner-only, with its server so a vault linked elsewhere
  never reads it. A claim uses the kept handle (handles never change) and asks the server only when
  none is kept.
- **Names in the UI:** the `sync_people` command answers the server's names (else the kept ones);
  `SyncPeopleProvider` (app/src/shell/syncPeople.tsx) asks it for each open vault and again when a
  vault's sync becomes synced, and `ActorName`, the feed's overwrite line and Insights' actor names
  read it. "Me" in "Assigned to" is the one handle the list's vaults know, sent to the core as
  `assign:<handle>`.

## Alternatives turned down

- **A new `Refusal::Offline` kind in the core:** the proposal names "a new refusal kind the app
  words"; the refusal enum is `vault-core`'s, outside this task's paths. The `unavailable` code with a
  field says the same to the app without a core change; a later core change can add the kind.
- **Running `Session::apply_ops` inside `confirmed`:** its claim op claims without the server check
  (`claim_for_server` refuses a claim that would change nothing) and without a handle, and returns no
  change record for the push.
- **A fresh `SyncClient` per claim:** two clients of one folder in one process would each keep the
  sync state; the runner's client and its round lock keep claims and rounds one at a time.
- **Keeping the names in `.allmend/local/sync/members.json`:** that is inside the vault, where agents
  read; the proposal keeps them in the app's data folder (§3.7 convention).
- **Making the core's `assign:me` take the app's handle:** a `vault-core` change; the app asks for the
  handle itself, and `assign:me` written in a view's own text stays as before (an assumption in the
  spec, R-3.6.68).

## Conventions taken during the build

- The names are asked for again only when a vault's sync turns synced from another state, not after
  every round.
- A member the server doesn't name, and another person's device, show as recorded (`user:<id>`
  shows the id); the server records a device's push as its user (R-3.9.8), so other people's devices
  appear as those people.
