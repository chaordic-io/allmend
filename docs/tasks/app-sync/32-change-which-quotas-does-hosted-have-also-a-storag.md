---
title: 'Change: Which quotas does [hosted] have → Also a storage quota per account, which needs size accounting the store doesn'''
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [crates/allmend-server/src, crates/allmend-server/migrations, crates/allmend-server/tests, deploy, app/src/shell/settings, app/src/i18n/locales, docs/SPEC.md docs/spec docs/decisions docs/DECISIONS.md docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.8.21, R-3.8.20]   # the docs/SPEC.md section(s)
acceptance: [crates/allmend-server/tests/db/cases/storage.rs, crates/allmend-server/tests/db/cases/hosting.rs, crates/allmend-server/src/db/quotas.rs, crates/allmend-server/src/config.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
from: 'docs/assumptions/app-sync.md#a73' # the answered assumption it builds (docs/assumptions/…#aN): the answer approves it
started: '2026-12-25T13:03:10.722Z'
base: 83ae3e084ec7bfdcc80500ee070dbd53ba1ba4c8
built: '2026-12-25T13:36:30.391Z'
built-tree: 569c4df2f9cfbd6cfdd884dc3d7765120e369d2f
units: [vaultd, vaultd-db, vaultd-http, vaultd-mcp]
blocked-by:
---

## Brief

Which quotas does [hosted] have? Answer: Also a storage quota per account, which needs size accounting the store doesn't keep today (product owner, 2026-12-25; docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md; was docs/assumptions/app-sync.md#a73). Where: — built (task app-sync/11 · crates/allmend-server/src/config.rs HostedConfig; docs/SPEC.md R-3.8.21). The spec names "quotas" without saying which ones.

<!-- What to build, precisely enough for an agent that knows nothing else: the proposal's build step,
the spec sections and decisions it rests on, and what done looks like (the acceptance tests). -->

## Tests

- `crates/allmend-server/tests/db/cases/storage.rs` (SQLite and Postgres, real SeaweedFS): uploads
  fill the quota exactly and no further, a refused blob is not stored, a retried upload and a push
  count nothing, each vault counts its own blobs, other accounts are untouched; restores and
  transfers past it are refused; racing uploads never pass it; GC frees what it deletes for good
  (trash still counts, a re-upload after trashing keeps its row); GC counts a vault made before the
  accounting; a purge takes the rows; an import past it is refused and leaves nothing; a grant
  records in its own vault only; an agent's MCP write past it is refused as the quota with no
  error log.
- `hosting.rs`: `GET /info` carries `storage_per_account`.
- `db/quotas.rs`: unit and property tests of the byte check (refused exactly past the limit, no
  overflow) and the saturating total. `config.rs`: the key parses, 0 and negatives are refused.

## Built

- Sizes are kept per blob per vault in the account database (migration 0009), written before the
  blob is stored, under the account's lock; GC and purges take them out; old vaults are counted by
  the next GC pass (docs/decisions/2026-12-25-the-storage-quota-counts-blob-sizes-in-the-account-database.md).
- Assumptions: docs/assumptions/app-sync.md#a178 (a deleted vault's bytes don't count until
  restored), #a179 (a transfer past the storage quota is refused), #a180 (a push is never refused
  for storage; the refusal comes at the upload).
- Not in this task's paths, so not built: the desktop and web sync round reads a 403 on a blob
  upload as read-only (vault-core `TransportError::Forbidden`), not as the storage quota; the
  Server page doesn't show `storage_per_account` (app/src/core/hosting.ts decodes only the
  other limits).
