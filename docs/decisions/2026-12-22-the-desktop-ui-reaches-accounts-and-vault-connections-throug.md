---
title: 'The desktop UI reaches accounts and vault connections through PlatformApi.accounts, and words their refusals by code'
date: 2026-12-22
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync/app]             # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.9, R-3.6.169, R-3.6.170, R-3.6.24]                   # the docs/SPEC.md section(s)
tests: [app/src/platform/accounts.test.ts, app/src/shell/settings/Accounts.test.tsx, app/src/shell/settings/VaultSync.test.tsx, app/src/shell/SyncStatusIndicator.test.tsx, app/src/shell/ConflictCard.test.tsx]
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/05            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

App-sync step 6 (task app-sync/05) builds the desktop UI on the shell's account and sync commands
(`accounts_*`, `sync_*`, app/src-tauri/src/accounts and sync, built in steps 4 and 5). The page needed
a way to call them, and a way to show their refusals, which carry codes (`invalidCredentials`,
`signupClosed`, `filesDiffer`, …), a field, a certificate problem or a list of paths that `CoreError`
has no room for.

## Decision

- The commands are an optional `accounts: AccountsApi` on `PlatformApi` (app/src/platform/accounts.ts),
  as `agents` and `updates` are: present in the desktop app, absent on the web, whose sign-in is the
  server's cookie (app-sync §Q2, step 9). The UI shows Accounts and the vaults' connect actions only
  where it is present.
- Every reply is checked at the boundary (decoders). A refusal rejects as `AccountsFailure` with the
  shell's `code`, `field`, `certificate` and `paths`; the UI words it by code (and field, and the
  certificate's kind) from the catalogues (`accounts.error.*`, `accounts.certificate.*`), never with
  the shell's English message (R-3.6.10). Only `internal` and replies the decoder refuses are
  reported (R-3.6.35).
- The per-vault sync state is one hook (`useSyncStates`, app/src/shell/syncStates.ts) read by the
  sidebar's indicator and by Settings → Vaults; the indicator's popover and the Settings rows share one
  `SyncDetails` component.
- A vault the shell opened itself (Open from server) reaches the UI through `AppState.vaultOpened`,
  which reads it from the core's vault list.

## Alternatives turned down

- **Through `CoreApi`:** the core boundary is vault content (R-3.6.12); accounts and connections are
  the desktop shell's alone and have no web counterpart in this step, so they would be stubs there.
- **Converting refusals to `CoreError`:** loses the codes (`CoreError` takes six), the certificate
  to accept and the files that differ, which the UI needs to word and act on.
- **A popover state kept in a shared context:** two subscriptions (the sidebar and Settings) to the
  same core events cost nothing worth a provider.

## Conventions taken during the build

- The sidebar's indicator is a button whenever the vaults are known, so its live region is never
  replaced as states change; the popover then lists every open vault, those on this device too.
- The skipped files' advice follows the file name after " · ".
