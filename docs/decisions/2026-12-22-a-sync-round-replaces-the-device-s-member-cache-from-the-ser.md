---
title: 'A sync round replaces the device''s member cache from the server once it is a minute old'
date: 2026-12-22
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.82, R-3.10.45]  # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/sync/tests/members.rs, crates/vault-core/src/vault/members_tests.rs, crates/vault-core/src/sync/http.rs, crates/vault-wasm/src/sync.rs]
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/18            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Task app-sync/08's journeys (2026-12-22): the members cache `.allmend/local/sync/members.json`
(R-3.1.82) was never written, only removed on a disconnect, so a vault on a sync server listed no
members as assignees, and Settings → People said "The members come from the sync server at the
next sync." after every sync. Task app-sync/18: "Write it from the server's member list where the
client learns it (vault-core, so web and desktop share it)."

## Decision

The sync round in vault-core (`SyncClient::learn_members`, after the pull) replaces the cache from
`GET /vaults/{id}/members` when it is missing, can't be read, or its `as_of` is a minute
(`MEMBERS_REFRESH`) old or more, or lies in the future; only in a vault with a remote (a link's first
round writes its remote after it got through). The transports have a `members()` call (HTTP and the
web's fetch transport ask; `MemoryServer` lists what a test sets; the default can't ask). The cache
holds each member's handle, `kind: "person"` and role, and `as_of` (the device's clock, RFC 3339),
written canonically by `MembersFile::from_server`; never the account ids or emails the answer
carries (`.allmend/local/` is where agents read). A refusal (an agent token) or no answer leaves the
cache as it is and the round goes on; a storage failure writing it fails the round, as any other.
The desktop, the web app and the CLI all sync through this round, so all three keep the cache.

## Alternatives turned down

- **Write it where the apps ask who is who** (`sync_people` on the desktop, `WebSync.people` on the
  web): the server's list is learned there today, but in two shells, through a new WebAssembly call
  each fake of the web vault would have to grow, and the CLI (`allmend sync`) would never write it.
- **Ask in every round:** a vault edited continuously runs a round about every second; a minute
  keeps it to one request a minute at most, and the five-minute safety round refreshes an idle one.
- **Write only when the list changed:** Settings shows "Members as of …", which should say when the
  server last confirmed the list, not when it last changed.
- **Keep account ids in the cache** (to name Changes' `user:` actors from it): an account id is the
  server's, and the cache is readable by agents; the apps keep those names beside the accounts.
