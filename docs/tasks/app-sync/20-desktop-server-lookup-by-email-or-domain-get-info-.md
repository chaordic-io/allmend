---
title: 'Desktop: server lookup by email or domain, GET /info, accepting an invite, the Server page, quota refusals'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [app/src-tauri, crates/vault-core/src/sync/account, app/src/platform, app/src/shell/settings, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: [app-sync/11, app-sync/12] # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.6.175, R-3.8.24]  # the docs/SPEC.md section(s)
acceptance: [app/src-tauri/tests/hosting.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-22T19:25:10.487Z'
base: 920ac00458e50be4b0c7f38f4cdd702113621b0d
built: '2026-12-22T20:08:17.263Z'
built-tree: a2b054f7d32966e3cc731f3c1e347aa782ca7d23
units: [app-shell, app-ui, app-ui-core, vault-core-sync]
blocked-by:
---

## Brief

The desktop side of steps 12 and 13, which tasks app-sync/11 and 12 built for the server and the web
only (their paths did not include the shell). Read both tasks' reports in their decisions.

- Looking up a server from an email or domain through /.well-known/allmend, and reading GET /info,
  in the shell (vault-core's sync::account if the CLI should share it), so the desktop sign-in has
  the same two doors as the web.
- Accepting an invite link in the desktop app (today it only takes the link's server address).
- The operator's Server page on the desktop: the shell commands PlatformApi.accounts needs
  (serverPage, info, exportVault, importVault), so app/src/shell/settings/ServerPanel.tsx works there.
- A 403 `quota_exceeded` (for example on Upload) is said as the quota it is, not as access lost.

Tests against a real allmend-server (test-support), as the shell's other account tests do.
Read first: docs/proposals/app-sync.md §3.15-§3.16 and the hosting answers, CLAUDE.md.

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

- app/src-tauri/tests/hosting.rs (real `allmend-server` on SeaweedFS): the server found from an
  email address and from a domain, directly, through a redirect and through a copy; refused for a
  domain with nothing, a page, a non-http server, plain http elsewhere, one out of reach; `GET
  /info`; an invited address signing up on a closed server and accepting (wrong account, joined,
  used); the Server page for the operator and a member; export cancelled and saved, import
  cancelled, of a junk file (`invalid_archive`) and of the export; Upload and import past
  `vaults_per_account` refused as `refused`/`quota`/`quota_exceeded`.
- crates/vault-core/src/sync/account/hosting.rs: the discovery address cases, invite refusal codes,
  `/info`'s shape, path segments; proptest: any text gives a well-formed document address or none,
  an email finds what its domain finds whatever its case.
- app/src-tauri/src/accounts: a quota refusal is said as the quota (regression), an export cut
  short leaves no file, an address needs no lookup.
- app: accounts.test.ts (decoders, `serverCode`, the new commands' arguments), Accounts.test.tsx
  (lookup, address not looked up, found server kept in the field, desktop invite join, sign-up
  with a pasted invite, wrong account then sign in again), ServerPanel.test.tsx (desktop export,
  import and quota through the dialogs), VaultSync.test.tsx (Upload quota).

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->

Decision 2026-12-22-the-desktop-finds-a-server-through-its-shell-streams-history. Spec: R-3.6.169
(quota wording), R-3.6.173, R-3.6.174, R-3.6.175, R-3.8.22; docs/spec/06-ux.md Settings.

- vault-core `sync::account::hosting` (discovery, info, invites, Server page, archives), shared with
  the CLI; the shell's commands in app/src-tauri/src/accounts/server.rs.
- Assumptions (marked in the spec): the lookup runs when the sign-in is sent, and the field's hint
  still names only the invite link (the catalogues are outside this task's paths).
- docs/assumptions/app-sync.md A79 and A85 noted as changed by this task.
