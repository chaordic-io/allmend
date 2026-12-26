---
title: 'Every way in to a vault offers Open from server or Sign in to a server, and Open from server makes a New vault'
date: 2026-12-26
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.10, R-3.6.149, R-3.6.170, R-3.4.34, R-3.12.12]  # the docs/SPEC.md section(s)
tests: [app/src/shell/VaultOpeners.test.tsx, app/src/test/e2e/openVaults.e2e.ts, app/src-tauri/tests/vaults_sync.rs]
superseded-by:               # set later: the file of the decision that replaced it
from: docs/proposals/open-vaults-and-unknown-projects.md # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The product owner, 2026-12-26: "On iOS, only "Keep a vault in this browser" is available, even
signed in." Then: "Oh, I can "upload to server" with a new vault, but it is non-obvious, I should be
able to open a local vault (on desktop/mobile app) OR on server (all platforms, if signed in,
otherwise offer "sign in to server")." And: "I created an account on the server. So logged in, But
I should be able to create a vault from the browser, same as desktop." Asked §Q1 and §Q2 of
docs/proposals/open-vaults-and-unknown-projects.md, the owner answered "Yes to all".

## Decision

- **Ways in** (proposal §3, §Q1): one component, `VaultOpeners` (`app/src/shell/VaultOpeners.tsx`),
  gives the start page's empty state, the vault menu and Settings → Vaults the same choices, in
  this order: **Open folder…** where a folder can be picked; **Open from server…** where the
  platform has accounts and one is signed in to, else **Sign in to a server** in its place (the
  existing sign-in dialog; on the web the server that serves the app, no address asked); on the
  web **Keep a vault in this browser** while no vault is in the browser's storage. A web build no
  server serves has no accounts and shows neither server choice; nor does a browser that keeps no
  files (a private window, R-3.12.7), as the web keeps a server vault in its own storage. The
  first choice is the primary button.
- **New vault** (proposal §3, §Q2): Open from server offers **New vault…**: a name, then an empty
  vault here and on the server, open and syncing, with no new server endpoint (`POST /vaults`
  makes the server vault, as Upload does).
  - Desktop: the user picks a folder, which the shell checks as Open from server checks its
    folder (`sync_check_new_folder`: empty, picked, neither in a vault nor holding one; nothing
    written); the vault is made there as every new vault is (the statuses and starter templates in
    the app's language, no "Make it a vault?" question) and uploaded under the name. An upload
    that fails keeps the vault open here: trying again uploads it without asking for a folder,
    and closing the dialog lists it with the open vaults, to upload later.
  - Web: `AccountsApi.createVault` makes the server vault and opens it as Open from server opens
    one, into a new folder of the browser's own storage (`server-<id>`), which opens again on the
    next visit.

## Alternatives turned down

- A server endpoint that makes an empty vault, then Open from server (proposal §4): two round
  trips and a server change for what Upload of an empty vault already does. On the web the build
  does make the server vault first and then opens it as Open from server does, but through the
  existing `POST /vaults`, so no server change.
- On the web, making the vault in a browser folder first and uploading it, as the desktop does:
  the web core remembers only the browser vault and the server vaults' `server-<id>` folders for
  the next visit, so a vault made in any other browser folder would not open again after a
  reload, and its edits would be out of reach. Doing it would need the web core
  (`app/src/core/wasm.ts`, `webStorage.ts`) to remember such folders.
- Keeping Open from server only in Settings → Vaults (as before): the owner found it non-obvious.

## Conventions taken during the build

- The New vault's name field is the Upload's "Name on the server". On the desktop the vault's own
  name is its folder's, as for every folder made a vault; the name typed names the server vault.
- After Sign in to a server, the choice becomes Open from server; the dialog doesn't open by itself.
  Changed by the owner on 2026-12-26: it opens at once
  (docs/decisions/2026-12-26-a-web-new-vault-is-set-up-as-every-new-vault-and-a-server-va.md).
- On the web, a New vault started with the config a download writes for a server vault that has
  none. Changed by the owner on 2026-12-26: set up as every new vault is (same decision).
