---
title: 'Reloads follow the vault that changed, bursts merge within 100 ms, link states are kept per vault'
date: 2026-12-09
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.154]            # the docs/SPEC.md section(s)
tests: [app/src/shell/topics.test.tsx, app/src/shell/coalesce.test.ts, app/src/shell/tasks/TitleChips.test.tsx]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Product owner, 2026-12-09: the app "slows down/gets a bit laggy with really large, multi-vault opened
setup with hundreds and hundreds of files", and "We should make sure that it works on large single
vaults, and large multivaults". Measured with five large vaults (`make perf`, the `scale:` cases):
a change in one vault reloaded every list of every vault (9 core calls with one vault chosen, 13
with All vaults); a switch between Today, Upcoming and Inbox asked `linkStates` once per vault.

## Decision

- A vault change carries its vault; the UI keeps a counter per vault and topic. A load that reads
  one vault reloads only for that vault's changes, or for a change that names no vault (the app's
  own writes that don't name one count for every vault). Task writes from lists and the editor
  name their vault.
- Outside changes are taken in at once for the first, then at most every 100 ms (`coalesce.ts`),
  so a burst of agent writes reloads at most once per window and loses no change.
- Link states in task titles are kept per vault until that vault's next change; a list asks only
  for links it hasn't seen.
- Measured: an outside change in another vault 9 → 4 calls (25 ms core, desktop); a place switch
  with five vaults 6 → 1 call (p95 174 → 127 ms desktop, 248 → 210 ms web).

## Alternatives turned down

- **Keep global topics and only debounce:** still reloads every vault's lists per change; the cost
  grows with the number of vaults.
- **One batched `linkStates` across vaults:** still a call per switch; keeping the answers until
  the vault changes asks nothing at all in the common case.

## Conventions taken during the build

- A change is assumed not to affect another vault's lists (links and task ids are per vault).
- An outside change still counts as files changed for its vault (the event doesn't say whether a
  file came, went or moved); a `files` flag on the event would narrow it further (follow-up).
