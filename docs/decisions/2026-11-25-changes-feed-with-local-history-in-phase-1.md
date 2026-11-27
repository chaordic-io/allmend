---
title: Changes feed with local history in phase 1
date: 2026-11-25
kind: product
decided-by: together
people: [product-owner]
area: [ux]
spec: ["3.6", "7"]
tests: []
superseded-by:
---

## Trigger

The product owner, answering docs/proposals/local-core.md §Q: "Product name: let's keep a placeholder. Otherwise, lets take your suggestions." (2026-11-25)

## Decision

Phase 1 includes the local change history (`.vault/local/history.sqlite`): every write records its actor and the before and after versions. It also includes a Changes feed in the desktop app. Undo works while the file still has the after-version. Otherwise the feed shows the diff, and merge-based undo comes with sync (docs/proposals/local-core.md §3.5).

## Alternatives turned down

- **History log only, feed in phase 2:** agents arrive in phase 1 step 6, and seeing and undoing their changes matters from then on
