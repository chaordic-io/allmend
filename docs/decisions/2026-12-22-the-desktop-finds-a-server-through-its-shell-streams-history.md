---
title: 'The desktop finds a server through its shell, streams history archives through file dialogs, and joins pasted invites in the app'
date: 2026-12-22
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync/app, server]     # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.169, R-3.6.173, R-3.6.174, R-3.6.175, R-3.8.22] # the docs/SPEC.md section(s)
tests: [app/src-tauri/tests/hosting.rs, crates/vault-core/src/sync/account/hosting.rs, app/src-tauri/src/accounts/server.rs, app/src-tauri/src/accounts/mod.rs, app/src/platform/accounts.test.ts, app/src/shell/settings/Accounts.test.tsx, app/src/shell/settings/ServerPanel.test.tsx, app/src/shell/settings/VaultSync.test.tsx] # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/20            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Task app-sync/20: "The desktop side of steps 12 and 13, which tasks app-sync/11 and 12 built for
the server and the web only (their paths did not include the shell)": the lookup by email or
domain through `/.well-known/allmend` and `GET /info` in the shell, accepting an invite link in the
desktop app, the shell commands the Server page needs, and a 403 `quota_exceeded` said as the
quota. Decision 2026-12-22-hosting-is-configuration-… had left discovery "for a shell command".

## Decision

- **The requests are vault-core's** (`vault_core::sync::account`, new `hosting.rs`), so the CLI can
  share them: `discovery_url` and `find_server` (R-3.8.22), `AccountApi::info`, `accept_invite`
  (an invite's refusals as `InviteOutcome::Refused`, not errors), `server_page` (`GET /me`,
  `GET /vaults` filtered by `account_owner_id`, `GET /server/accounts` for the operator),
  `export_vault` (returns the answer to stream from), `import_vault` (a `reqwest` body, so a file
  streams) and `sign_up_invited`. `ApiFailure::Refused` gains the problem body's `paths`.
- **The shell's commands** (app/src-tauri/src/accounts/server.rs): `accounts_find_server`,
  `accounts_info`, `accounts_accept_invite`, `accounts_server_page`, `accounts_export_vault`,
  `accounts_import_vault`; `accounts_sign_up` takes `invite`. Each goes through the certificate
  rules of R-3.4.33 as the other account commands do.
- **Discovery** builds its own client (`tls::discovery_client`): the system's trust only (a domain
  is not a server; no fingerprint is ever accepted for one), up to 5 redirects (a domain may publish
  its document as one), `https` only unless the domain is this computer, 64 KiB read at most. The
  server it names then passes the same address check as a typed one (`plainHttp`).
- **Errors** cross with the server's own code (`AccountsError.serverCode`), read by
  `toAccountsFailure`, so the Server page words `invalid_archive` and `archive_incomplete` (with
  its `paths`) on the desktop as on the web. `quota_exceeded` is `refused` with field `quota`
  wherever an account request meets it (Upload's `POST /vaults`, an import, an invite).
- **Archives go through the system's file dialogs**, never through the page: the save dialog with
  the UI's `archiveFileName` suggested, the archive streamed into `<file>.<pid>.part` beside the
  target and renamed over it only when complete; the open dialog's file streamed to
  `POST /vaults/import` as a sized body, the request allowed an hour (`IMPORT_TIMEOUT`), as the
  account client's 30 s covers sending the body and the server's answer together. A failed read
  of the export is `unavailable`, a failed write `vaultIo`.
- **The UI**: `AccountsApi` gains optional `findServer`, `exportVaultFile` and `importVaultFile`
  beside the web's `exportVault`/`importVault`; the panel uses whichever the platform has. The
  sign-in looks up text without `://` when the platform has `findServer`, puts the found address
  in the field, and goes on; an invite link in the field, once signed in, opens the same Join
  dialog the web uses (held in Accounts' state, not the route).
- **Tests' dialog answers**: `ArchiveFiles::answer_with` (Tauri state, as `Accounts::use_store`),
  since the system's dialogs can't be driven from a test.

## Alternatives turned down

- The archive through the webview (the `<input type=file>` blob over IPC, or the export's bytes
  back to the page): the whole archive in memory twice, and the page holding it, which R-3.6.175
  avoids on the web too.
- A path argument from the page to the export or import command: the page could then have the
  shell write or read any file; only a dialog the user answered names one.
- The lookup inside `accounts_sign_in`: the certificate question and the field would then name
  the email, not the server, and the user would never see which server got the password.
- The account client's own redirect-free client for discovery: a domain publishing a redirect,
  which R-3.8.22 allows, would fail.
- Debug-only environment variables for the dialogs' answers (as `TEST_PICKED_FOLDER`): changing
  the environment while the test's threads run is unsound; Tauri state needs no `unsafe`.
- New error codes or messages for "no server found for this domain": the catalogues are outside
  the task; `invalidAddress` ("That isn't a server address. Enter one like https://…") says what to
  do.

## Conventions taken during the build

- An email's domain is what follows its last `@`; international domain names are asked in their
  ASCII form (the URL parser's); a domain's port is kept.
- A domain answering 5xx is out of reach (`unavailable`); 4xx, or a body that isn't a discovery
  document naming an `http(s)` server, names no server (`invalidAddress`); a domain certificate
  the system refuses is `certificate` with no fingerprint to accept.
- Export is asked of the server before the save dialog, so a vault gone or a sign-in ended is said
  before a file is picked; a cancelled dialog says nothing, as a cancelled download.
