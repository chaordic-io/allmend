---
title: 'Accounts live in vault-core''s sync::account, shared by the CLI and the desktop app; the keychain is a trait each binary fills'
date: 2026-12-21
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync, security]       # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.61, R-3.4.32]   # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/sync/account/tests.rs, app/src-tauri/tests/accounts.rs, crates/vault-cli/tests/sync_e2e.rs]
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/03            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Step 4 of the accepted app-sync proposal (docs/proposals/app-sync.md §3.1): the desktop app signs
in to sync servers, and the owner decided on 2026-12-19 that the app and the CLI share one keychain
entry per server, with the owner-only file as the fallback (decision
2026-12-19-app-sync-sign-in-shared-with-the-cli-folders-linked-when-no-, §Q1). The CLI kept all of
it in `crates/vault-cli/src/remote.rs`; the brief: "move shared code into vault-core where both
need it". The app also needs a list of its accounts, which a keychain cannot give.

## Decision

- `vault_core::sync::account` (native only) holds what both need: `Credentials` (its `Debug`
  leaves the token out, R-3.4.28), `server_url`, `config_dir` (`$XDG_CONFIG_HOME/allmend`, else
  `%APPDATA%\allmend` on Windows, else `~/.config/allmend`), `write_owner_only` with the Windows
  access-list code and its tests moved from the CLI unchanged, and `AccountStore`: the keychain
  first, the credentials file without one.
- The keychain is the `Keychain` trait (get, set, delete; best effort). The CLI and the app each
  fill it with `keyring` at service `allmend`, account the server URL: vault-core gains no
  dependency and stays buildable for the web.
- What is not secret goes to `accounts.json` beside the credentials file: per server the
  signed-in account (email, device id, device name) and the accepted certificate's fingerprint
  (R-3.4.33). It is written to a new file renamed over the old; a file that cannot be read is
  never overwritten; fields a newer version wrote are kept. `allmend login` lists its account
  there too, so the app shows a CLI sign-in.
- The account API calls (`AccountApi`: sign-up, login, logout, devices, revoke; `send_json`)
  take a blocking `reqwest` client from the caller (feature `http`), so the app passes one with
  its own certificate check. `sign_in`, `sign_up` and `sign_out` keep the store and the server in
  step.
- Kept in the keychain, a sign-in removes an older copy of that server's entry from the file, so a
  locked keychain never brings a stale token back.

## Alternatives turned down

- `keyring` inside vault-core behind a feature: a new optional dependency of the core for two
  binaries, and its secret-service backend's async runtime in every native client of the core.
- A library target for the CLI that the app depends on: the app would build the CLI's clap,
  rmcp and MCP server for a few functions.
- The app's own config folder (Tauri's `app_config_dir`) for its accounts: two places for one
  computer's sign-ins, and the CLI would not see the app's.
- Listing accounts from the credentials file: it holds tokens only when there is no keychain.

## Conventions taken during the build

- `accounts.json` is plain JSON with default permissions: it holds no secret.
- The CLI's messages and exit codes are unchanged; its `server answered` message now carries the
  server's problem title and detail, which it read from fields the server never sent before.
