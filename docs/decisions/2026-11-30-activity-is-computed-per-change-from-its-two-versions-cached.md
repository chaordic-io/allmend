---
title: 'Activity is computed per change from its two versions, cached per day, and looked up against the vault only for blockers'
date: 2026-11-30
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [history, agents]      # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.95, R-3.3.96, R-3.10.35, R-3.6.89]
tests: [crates/vault-core/src/history/activity.rs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Agents in the app, step 6 (docs/proposals/agents-in-the-app.md §3.5, accepted by the product owner
2026-11-29): "the activity of a change", the events behind the Agents page's day and week sentence,
timeline and bars (step 8) and the Changes feed's task-aware wording (06 "Changes feed").

## Decision

- **Pure per record.** The events of a history record are a function of the record and its before-
  and after-version only (R-3.3.95). The one parser reads both; tasks are matched by the merge's own
  matcher (R-3.4.3), run two-way (an empty third version), so the Changes feed and a sync merge
  never disagree about which task is which (E2: one implementation). Note-level facts (created,
  edited, renamed, deleted) are the record's `op`, not events.
- **Cache per UTC day** in `.allmend/local/activity/<day>.jsonl` keyed by (id, before, after, rule
  version) (R-3.3.96). A record compaction merged has new before/after, so its old lines simply stop
  matching and are left (a day's file at most about doubles, once; compaction needs no hook). Lines are appended without the write lock: the
  cache is derived, unreadable or stale lines are recomputed, never trusted.
- **Blockers looked up when listed.** Whether a new `@blocked-by` "asks a person", and the blocker's
  title, depend on a task that may live in another note; the session reads them from the vault's
  index when it lists history (R-3.10.35), so the cache stays a pure function of history.
- **Parse each version once** while computing: a cache miss's records are computed per note in
  time order, so one change's parsed after-version is the next one's before-version
  (`merge::NoteVersion`, `match_versions`); a task whose line and description are unchanged is
  skipped before any field is read. Measured on 2026-11-30 (release, 5,000 changes of 40-task
  notes): 580 ms cold before, 307 ms after; warm 1 ms.
- **The cold budget is 400 ms, not the proposal's 200 ms** (confirmed by the product owner, 2026-11-30, decision
  2026-11-30-the-owner-confirms-the-recommendations-…):
  parsing the 5,000 versions once costs about 210 ms alone. Cold happens once per change (then
  cached for good); the Changes feed computes at most 200 at a time (about 12 ms).

## Alternatives turned down
- Keeping 200 ms by computing activity at write time (warming the cache on every write): an extra
  parse and file append on every write of every process, to move a one-time cost.
- Keeping 200 ms by speeding up the parser: the one implementation of the format (CLAUDE.md), not
  to be reworked for a derived view's budget.

- One cache file per change: thousands of small files a week (slow on Windows and over VM mounts,
  docs/spikes/2026-11-30-sandbox-mounts.md); a per-day file is read once and matches compaction's day.
- One growing cache file: every read loads all of it; per day loads only what is shown.
- Caching "asks a person" with the events: it would depend on the vault at the time of computing,
  so the cache would no longer equal a recomputation from history (the property the proposal asks
  for) and could go stale silently.
- A separate two-way task matcher: a second implementation of R-3.4.3 that could drift from the
  merge's.
- Appending under the vault's write lock: a reader would wait on writers for a cache that can be
  rebuilt; the lock guards the source of truth only.

## Conventions taken during the build

- `v` starts at 1 and is raised whenever R-3.3.95's rules change, so every cached line is recomputed.
