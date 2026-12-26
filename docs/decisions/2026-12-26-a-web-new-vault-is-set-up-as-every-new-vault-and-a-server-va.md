---
title: 'A web New vault is set up as every new vault, and a server vault is named as listed'
date: 2026-12-26
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: [R-3.12.12, R-3.6.10, R-3.6.170, R-3.4.34]  # the docs/SPEC.md section(s)
tests: [app/src/shell/VaultOpeners.test.tsx, app/src/shell/settings/VaultSync.test.tsx, app/src/test/e2e/openVaults.e2e.ts, app/src/core/webSync.test.ts, app/src/core/wasm.test.ts, app/src/platform/webAccounts.test.ts, crates/vault-wasm/src/sync.rs, app/src-tauri/tests/vaults_sync.rs]
superseded-by:               # set later: the file of the decision that replaced it
from: open-vaults-and-unknown-projects/05 # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The product owner, 2026-12-26, on task 02's assumptions
(docs/decisions/2026-12-26-every-way-in-to-a-vault-offers-open-from-server-or-sign-in-t.md): the
web New vault "same as desktop" ("I should be able to create a vault from the browser, same as
desktop"); after Sign in to a server on the start page, Open from server opens right away; the
start page's text names opening a vault from the server. And a bug in the committed web build:
"opening a synced vault shows the name, but when it is open, it merely shows as "Vault", then
when I open from server again, it does not recognize that it is already open."

## Decision

- **Web New vault** (R-3.12.12): `POST /vaults` makes the server vault, then the web core sets a
  vault up as every new vault is (named as typed, the statuses in the app's language, AGENTS.md,
  Inbox.md, the views, the starter templates; `openVault(..., {starters: true})` as on the
  desktop) in the `server-<id>` folder of the browser's storage that server vault syncs into. Its
  remote is written first and its first round uploads it, as Upload's does; as every server
  vault's folder it opens again on the next visit (`WebSync.create`, `CoreSide.setUpServerVault`).
- **After Sign in to a server** from any way in (`VaultOpeners`, shared by the start page, the
  vault menu and Settings → Vaults), Open from server opens at once. Settings → Accounts' own
  sign-in is unchanged.
- **Start page text** (R-3.6.10): where the server choice shows, new texts name opening a vault
  from the server (`vault.none.serverBody`, `vault.none.browserServerBody`,
  `vault.none.browserOnlyServerBody`); elsewhere the texts are as before.
- **The bug's root cause:** the name the app shows is the vault's config `name`. A browser vault's
  config is named with the fixed word "Vault" (and a desktop folder's with the folder's name);
  Upload's "Name on the server" names only the server vault, so its config, which the download
  takes from the server, still said "Vault". Open from server also never looked at which open
  vault already syncs with a server vault: the web keyed "open already" by its own `server-<id>`
  folder only (a browser vault uploaded and then opened from the server was a second copy), and
  the desktop not at all.
- **Fix:** a vault opened from the server (web and desktop download alike) has its config's `name`
  set to the server vault's name when they differ: a minimal edit as the app, synced like every
  edit, so the vault uploaded gets the name too; none for a viewer, whose change the server would
  refuse. Open from server's list carries, per server vault, the open vault here whose
  `remote.json` names it on that server (`ServerVault.open`; desktop `sync_server_vaults`, web
  `WebSync.opened`); the dialog says "Already open on this computer / in this browser" and
  **Go to vault** switches to it; the web's `open` of a server vault open already returns that
  vault instead of downloading.

## Alternatives turned down

- Showing the server's name only in the UI (a name kept beside the vault, not in its files): the
  name would live outside the markdown files, differ between a device that knows the server's
  list and one offline, and leave the config saying another name.
- Renaming the config in the downloaded bytes before the first sync: the link refuses a config
  that differs from the server's (`filesDiffer`), so the rename comes after the link.
- Refusing `sync_open` on the desktop for a server vault open already: a second copy in another
  folder is a legitimate choice (the journey test opens one); the dialog now says it is open and
  offers going to it instead.

## Conventions taken during the build

- A viewer's download keeps the config's name (the server refuses a viewer's write).

## The owner's answers (2026-12-26)

- **Upload under a name typed renames the vault at once** ("rename at once"): on the device that
  uploads it, desktop and web, the config's `name` is set to the name typed, a minimal edit of
  that one key as the app, once the server vault exists and before its first round, which takes
  it to the server (`name_vault`: Tauri `sync_upload`; web `syncSetRemote(..., name)` from
  `WebSync.upload`). The UI reads the vault again (`vaultUpdated`), so the vault menu shows the
  name at once, without switching the vault shown. Turned down: leaving the vault's own name
  until some device opens it from the server.
- **A viewer sees the vault's own name**: no rename for a viewer, nor a server name kept beside it.
- **A second copy on the desktop stays allowed**: Open from server into another folder of a server
  vault open already is not refused; the dialog only says it is open and offers Go to vault.
