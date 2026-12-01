---
title: 'Scorecards keep a lifecycle table and agent day counts in history''s buckets, with exact medians'
date: 2026-12-01
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [queries, agents]      # one or two of the spec's areas, e.g. invoicing
spec: [R-3.2.42, R-3.2.43, R-3.2.46, R-3.10.48]
tests: [crates/vault-core/src/history/scorecard/tests.rs, crates/vault-core/src/history/tests.rs, crates/vault-core/src/session/tests/scorecards.rs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Step 1 of docs/proposals/agent-scorecards.md (§3.4): "a per-task lifecycle table … in
`.allmend/local/activity/lifecycles`", agent buckets written before compaction, and "a small
mergeable quantile sketch per bucket" for medians over long ranges. Where they live and how
medians are kept were left to the build.

## Decision

- **One file, one pass:** the lifecycle table and each agent's per-day change counts are fields of
  history's daily buckets (`history/scorecard/`, kept in `.allmend/local/insights/buckets.json`,
  `BUCKETS_VERSION` 2), absorbed in the same pass over the records and their activity (R-3.3.95).
  Compaction already brings the buckets up to date before it merges a day (R-3.2.39), so the
  scorecards survive compaction with no second mechanism, and "incremental equals one absorb" is
  one property.
- **The lifecycle table keeps only what agents touched:** tasks an agent changed or claimed (or a
  claim was for), tasks with blocker events, and the blockers they name; per task its deciding
  events (claim, release, complete, reopen, cancel, remove, blockers, Outcome, and the times of
  other changes). A 500,000-task vault pays for the agents' tasks only.
- **Exact medians, no sketch:** durations are computed per task from the table at query time, so
  medians and 80th percentiles are exact over any window; the table is the long-range store the
  sketch was meant to be.
- **Forward-looking change counts are booked on the change's day** (an undo within 14 days, lines
  removed within 7) and read only from settled days, so a rate never moves for a window whose
  changes didn't; counts "so far" are given beside them.
- **Reworked lines** use the same line multiset as overwrite detection (R-3.3.81), hashed with a
  stable FNV-1a so the table can be kept on disk; the agent's added lines wait per note (following
  renames) for 7 days.
- **Lint introduced** lints both versions of an agent's change once, when it is absorbed, with the
  core's own `lint` on a one-note set, counting only the codes a note shows on its own. Each note's
  newest version's lines and codes are kept in memory (not on disk), so the next change, whose
  before-version it is, doesn't read and lint it again (review finding vault-core-vault-history#3:
  linting both versions every time took 119 s for the benchmark's million records).
- **Versions that can't be read this time** stop the absorbing at their record without moving its
  mark, so the next call reads them again; a version whose blob is gone for good counts no lines.
- **Lines past their 7 days** are dropped from every note once per UTC day of the records, not only
  when their own note changes again, so `buckets.json` doesn't keep them for good.
- **Held in memory, shared** (`Arc`), copied only when a caller still holds them while records are
  absorbed, and written to `buckets.json` on the first absorb after reading it, every 200 records
  after that, and before compaction: what is not written yet is absorbed again from the log.
- **Absorbing in parts of 5,000 records**, so a cold rebuild of a long history holds one part's
  version texts at a time.
- Measured (release, this machine, 2026-12-01): 1,000,000 records by 20 agents absorbed in 0.6 s
  (beyond the activity), one agent's takings over 30 days in 32 ms, all over 90 days in 37 ms.
  Measured again with the versions' texts (a 30-line note per 20 tasks, one line changed per
  record; the earlier run read no texts, so it counted no lines and linted nothing): absorbed in
  47 s, one agent's takings in 39 ms, all in 58 ms; one agent's card through the session after one
  new record (`Session::stats` with `actor`, the buckets neither copied nor written) in 31 ms.

## Alternatives turned down

- **A separate `.allmend/local/activity/lifecycles` file:** a second mark to keep in step with the
  buckets and a second catch-up before compaction, for no gain.
- **A quantile sketch per bucket:** approximate, and unneeded while the table keeps every finished
  task's times.
- **Computing on demand from history:** fails the 1,000,000-record budget and loses detail after
  compaction (the proposal's own reason).

## Conventions taken during the build

- A task without an `@id` is kept by its note and title (only when an agent completes it).
- Whether a blocker is a question for a person is read from the index now (assigned to nobody or
  to no agent, any status), as the activity's `asks` reads blockers from the index.
