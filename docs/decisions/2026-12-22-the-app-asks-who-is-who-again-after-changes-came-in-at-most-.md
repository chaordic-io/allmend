---
title: 'The app asks who is who again after changes came in, at most every 10 s a vault'
date: 2026-12-22
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync/app]             # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.23, R-3.6.68]   # the docs/SPEC.md section(s)
tests: [app/src/shell/syncPeople.test.tsx]
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/18            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Task app-sync/08's journey 1 (2026-12-22): Changes showed a member who joined after the vault was
synced as their account id until the app restarted. `syncPeople.tsx` asked the platform who is who
only when a vault's sync became synced after another state, and a vault that stays synced (rounds go
syncing, synced) never asked again. Task app-sync/18 asked for a reload "when the shown names miss
an actor of the vault, or when a round pulled changes, throttled so a busy vault doesn't ask the
server every round; pick the simplest that is correct".

## Decision

The names provider (`app/src/shell/syncPeople.tsx`, `SyncPeopleProvider`) also asks again after a
`vaultChanged` event with paths for an open vault: changes that came in from outside the app (a
pull, another program, another tab; the app's own writes emit none). It asks at once when the vault
was last asked `ASK_GAP_MS` (10 s) ago or longer, else once at the end of that gap, however many
changes came meanwhile. Every ask counts (the first, and the one after the sync becomes synced
again), so a vault is asked at most once per 10 s for changes; a member whose change comes in is
named within 10 s. A change that names no path (folders made or removed) asks nothing.

## Alternatives turned down

- **Ask when a shown name misses a `user:` actor:** asks only when needed, but every place that
  names an actor (the Changes feed, history, version and conflict cards, insights: eight call
  sites) would have to report what it could not name, from render, which is a side effect there; and
  an actor who left the vault is never named, so it would need the same throttle anyway.
- **Ask after every round:** what the brief rules out: a busy vault would ask the server three
  times (`/me`, the members, the devices) every second or so.
- **Ask only at the gap's end (trailing only), or a longer gap:** the first change after a quiet
  spell would wait the whole gap; journey 1 gives the name 15 s after the change arrives. 10 s keeps
  the asks of a busy vault to six a minute and names a new member well within that.
- **Tell the app which round pulled changes (a new event field):** the web runner knows, the
  desktop's watcher does not tell pulled files from other programs' edits; `vaultChanged` already
  covers both and needs no new event.
