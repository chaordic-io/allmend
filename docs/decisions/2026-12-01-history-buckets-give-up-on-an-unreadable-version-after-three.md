---
title: 'History buckets give up on an unreadable version after three calls, and vault-core logs through tracing'
date: 2026-12-01
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [agents]               # one or two of the spec's areas, e.g. invoicing
spec: ["R-3.2.39", "R-3.2.42", "R-3.2.43"] # the docs/SPEC.md section(s)
tests: ["crates/vault-core/src/history/tests.rs: r_3_2_43_a_version_that_never_reads_is_taken_as_gone_after_a_bound"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review finding delta1#1: absorbing the daily buckets and scorecards stops at a record whose
version's blob could not be read, so the next call tries again (so a one-off read failure no
longer drops a record's events, lines and lint). A blob that stays unreadable (wrong permissions
after a restore, a cloud placeholder that never downloads, a bad sector) then froze `stats
actors`, `stats agents`, the Agents card's track records and the Insights comparison for good,
re-read the rest of the part on every call, and nothing said so (E9).

## Decision

`History::buckets` counts, per version, the calls in a row that could not read it and held
absorbing back (`HeldBuckets::read_failures`, in memory only). After three such calls
(`READ_ATTEMPTS`) the version counts as gone, as a pruned blob does (no text: no lines, lint or
task events from it), and absorbing goes past its record. The call that reaches the bound logs
one warning (a degraded store, not an expected outcome): it names the version's hash and the
number of attempts, neither a file nor any content.

For that warning `vault-core` now depends on `tracing` (already a workspace dependency of the CLI,
the MCP server and `allmend-server`, which install the subscriber). Without a subscriber (a
library user, the web build) the warning goes nowhere.

## Alternatives turned down

- Counting an unreadable version as no text at once (the behaviour before the earlier fix): a
  one-off failure dropped a record's events, lines and lint for good.
- Retrying for good: the stats freeze for as long as the blob stays unreadable.
- Bounding by elapsed time rather than calls: the buckets are absorbed only when asked for, so a
  time bound could give up on the first call after a long pause, while the failure may already
  have cleared.
- Keeping the failure on `History` for every caller to log (as the compaction failure at open
  is, decision 2026-11-27): the buckets are read by the CLI, MCP, the app and the server through
  several paths, each of which would need the plumbing; one warning where it happens is simpler.
