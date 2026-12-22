---
title: 'Hosting is configuration: quotas counted under the account''s lock, the invite link opens the web app''s Settings, GET /info and a well-known document'
date: 2026-12-22
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [server, sync/app]     # one or two of the spec's areas, e.g. invoicing
spec: [R-3.8.20, R-3.8.21, R-3.8.22, R-3.6.173, R-3.6.174] # the docs/SPEC.md section(s)
tests: [crates/allmend-server/tests/db/cases/hosting.rs, app/src/core/hosting.test.ts, app/src/shell/settings/SignInDoors.test.tsx, app/src/shell/settings/Accounts.test.tsx] # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/11            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Task app-sync/11 (docs/proposals/app-sync.md step 12, §3.16): "`GET /info`; the two doors on
sign-in; invite links with the server URL; `/.well-known/allmend` discovery; `[hosted]` config with
quotas, one code path". The owner took the recommended answers of §Q17 to §Q19 (two doors; the
generic hooks in the open server, the rest in a separate service; invite links and a well-known
document), 2026-12-01. The technical choices below were made by the agent while building it.

## Decision

- **Quotas are configuration on one code path** (R-3.8.21; E4): `[hosted] vaults_per_account`
  and `[hosted] members_per_vault`, each `Option<u32>` passed into the database functions that
  would pass them (`create_vault`, `restore_vault`, `transfer_vault`, `create_invite`,
  `accept_invite`). `None` is no limit, so a server without `[hosted]` runs the same checks.
- **Counted under a lock, in the transaction that writes**: vaults under the account's row lock
  (`UPDATE users SET created_at = created_at WHERE id = $1`, crates/allmend-server/src/db/quotas.rs),
  members under the vault's (`lock_vault`, as the last-owner rule). A test races six creations
  against a quota of two on SQLite and Postgres; without the lock SQLite's case fails. Vault
  creation also checks before it creates the vault in the store, so only a lost race leaves an
  unreferenced `vault.json` behind.
- **Refusal**: 403 `quota_exceeded` with `quota` and `limit` in the problem body. The web app words
  it as a limit of the account (`refused` with field `quota`), never as "access lost", which its
  other 403s mean.
- **`GET /info`** → `{name, url, signup, sign_in, limits}` with `signup` as it is now (`open`,
  `first-user`, `invite`) and no version. **`/.well-known/allmend`** → `{server}`.
- **The invite link** is `<public_url>/#/settings?invite=<token>`: the web app's own hash route
  (Settings with an `invite` parameter, a well-formed token only), the token in the fragment so it
  never reaches a server log or a `Referer`.
- **The hosted door** comes from `CLOUD` in app/src/product.ts (a name and an address, null
  now); the sign-in reads it as a default prop, so a test names one without a second code path.
- **The app's optional capabilities**: `AccountsApi.info?` and `AccountsApi.acceptInvite?`, filled
  by the web platform only. The shell's command and error-code lists (`ACCOUNT_COMMANDS`,
  `ACCOUNTS_ERROR_CODES`, pinned to the shell by app/src-tauri/tests/core_bridge.rs) are unchanged;
  an invite's refusals come back as an `InviteOutcome`, and `AccountsFailure.serverCode` keeps the
  server's code for it.

## Alternatives turned down

- A `hosted` flag that switches code paths, or a SaaS build: two code paths (CLAUDE.md, E4; §Q18 (c)).
- Counting without a lock: racing requests pass a quota together (shown by the race test).
- A separate quota check before each write only: the same race.
- The invite token in a query string (`/join?token=`): the server and any proxy would log it.
- A new hash route `#/invite`: a new page for what Settings → Accounts already hosts.
- New codes in `ACCOUNTS_ERROR_CODES` for invite refusals: the shell never sends them, and the
  list is pinned to the shell's own codes.
- Discovery from the desktop app's page: its CSP lets it reach only the shell, and the shell
  (app/src-tauri) was outside the task; left for a shell command.

## Conventions taken during the build

- `GET /info`'s `name` defaults to the public URL's host (with its port).
- The doors are skipped where the server is known (the web app's own; a signed-out row's Sign in).
- After joining on the web the vault is not opened at once: Open from server opens it.
