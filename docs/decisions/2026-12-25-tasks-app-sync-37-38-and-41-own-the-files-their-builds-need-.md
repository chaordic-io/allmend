---
title: 'Tasks app-sync/37, 38 and 41 own the files their builds need: the shared TLS verifier, the server''s co-author check, the shell''s command registry'
date: 2026-12-25
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.62, R-3.4.33, R-3.9.14, R-3.4.36, R-3.6.175]
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: docs/assumptions/app-sync.md#a202 # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The build loop wf_0a906464-dd7 held back three tasks, because their builders found that the owner's
answers can't be built inside the paths each task owned. They raised blocking items:
docs/assumptions/app-sync.md#a202 (task 37), #a203 (task 38) and #a204 (task 41). The answers being
built were the owner's (2026-12-25: A10, A145, A81). The questions are only which files each task may
change, a technical and reversible choice that users never see, so the main session decided them.

## Decision

The recommended option of each:
- **app-sync/37 (A202):** move the app's certificate verifier (app/src-tauri/src/accounts/tls.rs)
  into vault-core as `sync::account::tls` under the `http` feature. rustls, rustls-platform-verifier
  and rustls-webpki are already in the lockfile at the same versions. The app and the CLI both build
  their clients from it, and the CLI passes the pin from AccountStore, so there is one implementation
  of the trust rule. The task also owns crates/vault-core/Cargo.toml, crates/vault-cli/Cargo.toml,
  app/src-tauri/Cargo.toml, app/src-tauri/src/accounts and app/src-tauri/tests.
- **app-sync/38 (A203):** the server's push handler checks membership only for `user:` co-authors
  and passes `agent:` co-authors through when the recorded actor is a person or a device. The vault
  move import takes them the same way. vault-core's `Coauthorship` holds `agent:` co-authors without
  a session on a change that isn't an agent's; sessions stay people-only. The task also owns
  crates/allmend-server/src/http/sync.rs, crates/allmend-server/src/moving.rs,
  crates/allmend-server/src/moving, crates/allmend-server/tests and crates/vault-core/src/history.
- **app-sync/41 (A204):** four shell commands (accounts_set_operator, accounts_set_signup,
  accounts_set_account_disabled, accounts_remove_account), registered in the shell's invoke handler
  and counted in core_bridge.rs. The task also owns app/src-tauri/src (lib.rs) and app/src-tauri/tests.

## Alternatives turned down

- A202: a second, smaller verifier in the CLI. Two implementations of the trust rule, and copied
  code the duplication gate refuses. Dropping the task would go against the owner's answer to A10.
- A203: recording the agent only in the local merge's label. That falls short of the owner's answer
  to A145. Holding the agent's text back in a merged file was turned down by the owner for A145.
- A204: bending accounts_server_page to take a change argument, or splitting the task. The first
  distorts that command's interface, and the second only postpones the same widening.

## Conventions taken during the build

- Task 37 also owns Cargo.lock: moving rustls, rustls-platform-verifier and rustls-webpki from the
  app to vault-core rewrites the crates' dependency lists there (no new package, no version change),
  and the gate builds `--locked`. It also owns app/src-tauri/src/lib.rs, whose log subscriber now
  drops the OS trust store's error for a refused certificate, as the CLI's does (E9; test
  `a_refused_certificate_is_no_error_line`).
