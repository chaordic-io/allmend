---
title: 'Settings: Invite… beside a vault''s members (email, role, the link to copy), its open invites with Revoke'
proposal: docs/proposals/open-vaults-and-unknown-projects.md
status: ready                # draft | ready | building | built | blocked | dropped
owns: [app/src/shell/people, app/src/platform/accounts.ts, app/src/platform/tauri.ts, app/src/platform/webAccounts.ts, app/src/core/webServer.ts, app/src-tauri/src/accounts, crates/vault-core/src/sync/account, app/src/i18n/locales, app/src/test/e2e/invites.e2e.ts] # the paths this task changes; nobody else edits them meanwhile
depends-on: [open-vaults-and-unknown-projects/03, open-vaults-and-unknown-projects/05] # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.8.8, R-3.8.22]    # the docs/SPEC.md section(s)
acceptance: [app/src/shell/people, app/src/test/e2e/invites.e2e.ts] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
---

## Brief

<!-- What to build, precisely enough for an agent that knows nothing else: the proposal's build step,
the spec sections and decisions it rests on, and what done looks like (the acceptance tests). -->

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->

Conventions in docs/decisions/2026-12-26-invites-are-made-in-settings-people-beside-a-vault-s-members.md:
the server's default validity (7 days), no choice offered; the link only, not the bare token;
`AccountsApi.vaultInvites`/`invite`/`revokeInvite` take the open vault (the platform knows its
server vault); owner-only from `GET /vaults/{id}`'s role; Settings → People reads a vault's people
file again when it goes onto a server or off it (regression found by the e2e).
