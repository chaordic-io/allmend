---
title: File/folder clashes are left out like case twins
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]
area: [sync, server]
spec: [R-3.4.22, R-3.9.5]
tests: [crates/vault-core/src/sync/tests.rs e13_a_file_folder_clash_is_skipped_and_the_rest_still_syncs, crates/vault-core/src/sync/tests.rs e13_a_new_file_where_the_server_has_a_folder_is_left_out_of_the_push, crates/vault-core/src/sync/tests.rs e13_a_path_refused_for_a_change_since_the_pull_is_left_out_after_pulling_again, crates/vault-core/tests/syncclient/e2e.rs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 26: "vaultd now refuses file/folder clashes, which permanently blocks the second device's sync" (A: `proj`, B: `proj/a.md`, made offline; the server answered 422 `invalid_path` and the client kept sending the path). The product owner answered "Take the recommendation" (2026-11-27, in the review report). The accepted answer: treat them like case twins, the client leaves the file out and tells you to rename it.

## Decision

The server keeps refusing a path that would be a file where another file needs a folder, or inside a path that is a file (R-3.9.5). The client checks its new paths against its bases (and the server versions it skipped for a clash) with the same check (`wire::invalid_new_paths`), leaves the clashing new path out of its push and reports it as skipped on every round until it is renamed, as it does for letter-case twins (R-3.1.3, R-3.4.22). A path refused because of a change since the pull is pulled, then left out in the same round. So every device can hold the whole server vault.

## Alternatives turned down

- The server accepts both and each client skips the path its filesystem cannot hold: every file reaches the server, but no single device or browser could hold the whole vault.
- The old behaviour (server refuses, client keeps sending): the second device never synced again.

## Conventions taken during the build

- The client side was built before the answer, by the review fixer; this decision records it. The CLI's text output and the app should name the skipped paths and say to rename them; that wording belongs to the CLI and app (not yet shown in `vault sync`'s text output; reported to the main session).
