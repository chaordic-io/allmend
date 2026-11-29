---
title: Procedures move below version history; one test build with a hold after version history
date: 2026-11-29
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [roadmap]
spec: []
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Status report on 2026-11-29 (the run was ahead of schedule). The product owner: "I think we do one
[test build] before procedures, and one after version history. I'd also suggest procedures gets
demoted to below version history, what do you think?" Recommended: agree (version history is the
safety net — restore, compare, bulk undo — before a feature that writes whole task trees;
procedures is self-contained and the larger, less certain build); with procedures moved, the two
test builds fall at one point, held for the commit since version history touches the format and
retention. Product owner: "agree to all".

## Decision

After test build 3 (held) and the first release, the order is: LikeC4, version history (with
retention settings), then a test build held for the product owner's commit, then procedures, then
insights, then app sync (docs/proposals/app-sync.md, being written for the product owner's
answers), notifications, calendar (proposal under the product owner's review), mobile, sharing,
approvals and the gateway last.

## Alternatives turned down

- Procedures right after the first release (the previous order): it would run before the safety
  net of version history.
- Two separate test builds (after the release and after version history): the release is itself a
  build the product owner tries; one held test build after version history covers both requests.
