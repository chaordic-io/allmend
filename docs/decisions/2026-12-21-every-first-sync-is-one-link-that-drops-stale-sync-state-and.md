---
title: Every first sync is one link that drops stale sync state and refuses differing files
date: 2026-12-21
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync, app]            # one or two of the spec's areas, e.g. invoicing
spec: [R-3.4.34]                     # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/sync/tests/link.rs, app/src-tauri/tests/vaults_sync.rs]                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/04            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

App sync step 5 (docs/tasks/app-sync/04): Upload, Open from server and Link (§3.2, §3.2a row 7) each need a first sync between a folder and a server vault, and the owner's answer to §Q3 (d) (2026-12-19) is to link only when no file differs on both sides.

## Decision

All three entry points run `SyncClient::link`: under the round lock and the folder's sync lock it lists the server's files and the folder's, refuses with `LinkError::Differ(paths)` (sorted) when a file differs on both sides and writes nothing, then removes any sync state and saved bases the folder still holds, and runs one round. With empty bases the round already makes equal files synced and sends one-sided files across; only the check and the stale state are new. The shell writes `remote.json` once that round reached the server. Disconnect (`sync::disconnect`) removes `remote.json`, the state, the bases and the members cache, under the sync lock, and keeps every file.

## Alternatives turned down

- A separate code path per entry point (Upload pushes, Open clones, Link merges): three ways to get the same first round, and the Upload of a folder that once synced elsewhere would push its old bases as deletes.
- Linking with a merge against an empty base for files that differ: keeps every text but doubles notes (§3.2 entry 3), which the owner turned down (§Q3).
- Keeping the old sync state on a link: the old server's revision and bases mean nothing to the new server, and would turn files missing there into deletes.

## Conventions taken during the build

- Open from server writes the server's `config.toml` (or a new one named as the server vault) before the first sync, as `allmend clone` does, and removes the `.allmend` it made when the first sync fails, only when that is all the folder holds.
