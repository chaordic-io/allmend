---
title: 'A storage-quota refusal in a web sync round, and in the sidebar''s sync popover, is said as the account''s limit'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [crates/vault-wasm, app/src/shell/SyncDetails.tsx, app/src/shell/SyncDetails.test.tsx, app/src/shell/settings/VaultSync.tsx, app/src/shell/settings/VaultSync.test.tsx, app/src/core/webSync.ts, app/src/core/webSync.test.ts, app/src/i18n/locales, docs/SPEC.md docs/spec docs/decisions docs/DECISIONS.md docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.6.169, R-3.8.21]  # the docs/SPEC.md section(s)
acceptance: []               # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-25T21:08:48.796Z'
base: d8f4a457481cbabbfc8b9992799241e350d5cb52
built: '2026-12-25T21:25:39.010Z'
built-tree: c85a857f8e6a6fb3a2d81182bbe0992c360c84e7
units: [app-ui-core, vault-wasm]
blocked-by:
---

## Brief

Task app-sync/42 made a desktop sync round past the account's storage quota (403 `quota_exceeded`,
R-3.8.21) say the quota (`SyncError::Quota`), as SPEC R-3.6.169 requires. Its builder reported two
places still outside its paths:
- Web sync: `crates/vault-wasm/src/sync.rs` `error_of` still maps every 403 to `Forbidden`, and
  `bindings/web_sync.rs` gives `SyncError::Quota` the generic `failed` code. So the web app still
  says read-only for a round past the quota.
- The sidebar's sync popover: `app/src/shell/SyncDetails.tsx` words an error code it doesn't know as
  `sync.errorOther` ("tries again later"). Settings → Vaults works around it by showing
  `sync.errorQuota` and hiding the error from SyncDetails. Add `code === "quota"` → `sync.errorQuota`
  in SyncDetails' helpKey, and remove the workaround in VaultSync.tsx.

Done when a web sync round past the quota reports the quota code, the web app and both apps' sync
popovers word it as the account's limit, the vault keeps its role, and a regression test for each
fails without its fix (a wasm test for error_of and the binding code, a SyncDetails component test).

<!-- What to build, precisely enough for an agent that knows nothing else: the proposal's build step,
the spec sections and decisions it rests on, and what done looks like (the acceptance tests). -->

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

- Found already done by task app-sync/42's final commit: `error_of` keeps a 403 `quota_exceeded`
  (`TransportError::of_status`), the web status carries `code: "quota"` (`view`), SyncDetails words
  `quota` as `sync.errorQuota`, and VaultSync.tsx had no workaround left to remove.
- Built: the round's failure code is `crate::sync::failure_code` (native-tested), which gives
  `SyncError::Quota` the code `quota`; `bindings/web_sync.rs` uses it. `webSync.ts` `failureOf`
  words `quota` as the accounts UI's quota refusal (`refused`, field `quota`), as the desktop's.
- Tests: `r_3_6_169_a_round_past_the_quota_fails_with_the_quota_code` (vault-wasm), and
  "R-3.6.169: words a link's round past the storage quota as that limit…" (webSync.test.ts).

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->
