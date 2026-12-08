---
title: 'The vault menu: open recent, open folder, ask before making a vault'
date: 2026-12-03
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: ["3.6"]                # the docs/SPEC.md section(s)
tests:
  - app/src/shell/VaultMenu.test.tsx
  - app/src/core/wasm.test.ts
  - app/src/core/tauri.test.ts
  - app/src/platform/tauri.test.ts
  - app/src-tauri/tests/core_bridge.rs
  - app/src-tauri/tests/bridge.rs
  - app/src-tauri/src/menu.rs
  - app/src/test/e2e/vaultMenu.e2e.ts
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-03: "One more refinement: in the navbar, where we have the vault name,
it would be nice to somehow be able to "open recent", as well as switch to another via a file
dialogue (which can be a folder we make a vault)." The proposal (docs/proposals/vault-menu.md) asks
three questions the owner hasn't answered; the main session asked for the recommended option of
each, built and marked assumed.

## Decision

SPEC R-3.6.149, with Q1–Q3 marked `(assumed 2026-12-03, not confirmed)`.

- The vault's name at the sidebar's top is a menu button (the WAI-ARIA menu button pattern;
  Mod+Shift+O): the open vaults (the one in view checked; choosing one shows its notes tree), "Open
  recent" (desktop), "Open folder…" (and on the web "Keep a vault in this browser" while none is
  there), and "Close “<name>”" for the vault in view.
- Q1 (a): choosing a vault adds it to the open vaults; every list spans it ("All vaults").
- Q2 (a): a picked folder in no vault becomes one only after "Make “<folder>” a vault?" is answered,
  wherever it was picked (the menu, the one field, Settings, the no-vault screen). The shell says
  what opening would do (`core_folder_kind`, writing nothing); the web reads the picked folder's
  `.allmend/config.toml`.
- Q3 (a): before 0.1.0.
- `recent.json` in the app's config folder (beside `mounts.json`, never in a vault), owned by the
  shell: the last 10 closed vaults (path, name, when), newest first. Closing a vault adds it, any
  open removes it, "Clear recent" empties it. A recent vault opens only through
  `core_open_recent_vault`, which accepts only a folder the list holds (R-3.6.34) and only while
  its `.allmend/` can be seen: one that can't be reached is shown dimmed ("Can't be reached:
  <path>") and is never made a vault.
- macOS: File → Open Recent lists the same vaults (one out of reach unavailable) and "Clear Menu";
  the shell builds the menu again whenever the list changes.
- The one field lists "Open recent vault: <name>" for each that can be reached, and "Clear recent
  vaults".

Confirmed by the product owner on 2026-12-08 ("agree to all assumptions"; decision
2026-12-08-the-owner-confirms-every-assumption-made-up-to-2026-12-08).

## Alternatives turned down

- Q1 (b) one vault at a time, switching: changes how the app works (R-3.6.33); (c) ask each time:
  a question on every open.
- Q2 (b) ask only from the menu, (c) never ask: a folder of the user's would change without a word
  from one path and not another.
- The webview keeping the recent list (local storage): R-3.6.34 says the webview opens only paths
  the shell recorded; the shell owns the list, so a recent path is one the user gave.

## Conventions taken during the build

- The button reads the vault's name with one open; with several, the vault the route names
  (`?vault=`), else "All vaults"; Close is offered only for a vault in view.
- Choosing an open vault goes to the Notes place and focuses that vault's tree's first row: the
  routes carry a vault only with a note's path, so "its notes" is the tree.
- Both conventions above were replaced on 2026-12-07 by
  2026-12-07-the-vault-chosen-in-the-vault-menu-applies-to-every-view-and.md: the chosen vault is
  the app's, kept from place to place, and Close is offered for each open vault with "All vaults".
- A debug build's folder dialog answers with `ALLMEND_TEST_PICKED_FOLDER` (empty: cancelled), for
  the end-to-end journeys, which can't drive the system's dialog; release builds have no such
  answer.
- The macOS menu's "Open Recent" and "Clear Menu" are macOS's English words; the other locales'
  labels say the same in the market's words (German "Zuletzt geöffnet" and "Liste leeren", as the
  vault menu's own heading and action say), not every system's exact wording.
- The vault menu's "Open recent" shows each vault's folder under its name, and only on the
  desktop: the web's picker can't open a folder again without asking (R-3.6.29).
