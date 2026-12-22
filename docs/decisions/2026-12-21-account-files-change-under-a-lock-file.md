---
title: Account files change under a lock file
date: 2026-12-21
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync, security]       # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.61, R-3.4.32]   # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/sync/account/tests.rs, app/src-tauri/tests/accounts.rs]
superseded-by:               # set later: the file of the decision that replaced it
from:                        # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Review findings vault-core-sync#3 and #4 (2026-12-21): `accounts.json` was written through one
temporary file name per process (`accounts.json.<pid>.tmp`), and its read-modify-write had no
lock. The desktop app runs each account command on a thread of its own, and the CLI writes the
same files (decision 2026-12-21-accounts-live-in-vault-core-s-sync-account-shared-by-the-cli), so
two changes at once could rename a corrupt file into place (which is then never overwritten) or
lose each other's certificate pin or sign-in. The credentials file, rewritten in place, could be
read half-written by the other process, read as empty and overwritten, dropping every other
server's token.

## Decision

- Every change to the credentials file or `accounts.json` (and every read of the credentials
  file) holds a kernel lock (`File::lock`: `flock`, `LockFileEx`) on `accounts.lock` in the same
  config folder. The file is made when first needed and stays; it holds nothing. Each use opens it
  anew, so threads of one process exclude each other as processes do. `accounts.json` is read
  without it: it is replaced by a rename, so a reader never sees half of it.
- The temporary file of an `accounts.json` write is named by the process and a per-process
  counter, so two writers never share one.
- A credentials file that is there but cannot be read is an error and is never overwritten, as
  `accounts.json` already was; a missing or empty one holds nothing.

## Alternatives turned down

- Locking the credentials file itself: on Windows `LockFileEx` is mandatory, so the owner-only
  writer's own handle could not write it while the lock is held, and keychain users would get an
  empty credentials file.
- A lock folder made and removed per change (`write.lock.d` in the vault): needs stale-lock
  handling after a crash; a kernel lock is released when the process ends.
- A random temporary name only: stops the corruption but not lost updates between the CLI and the
  app.

## Conventions taken during the build

- The config folder therefore holds `accounts.lock` beside `accounts.json` and `credentials` once
  anything was written; the tests that list the folder's files count it.
