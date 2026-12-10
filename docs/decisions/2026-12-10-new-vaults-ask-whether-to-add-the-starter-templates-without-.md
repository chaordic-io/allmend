---
title: New vaults ask whether to add the starter templates; without them there is no templates folder
date: 2026-12-10
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, format]           # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.3, R-3.3.56, R-3.3.121, R-3.6.146, R-3.6.149]
tests: [crates/vault-core/src/session/tests/starter.rs, crates/vault-cli/tests/cli.rs, app/src-tauri/tests/core_bridge.rs, app/src/shell/VaultMenu.test.tsx, app/src/core/tauri.test.ts, app/src/core/wasm.test.ts, app/src/i18n/newVaultStarters.test.ts, app/src/test/e2e/vaultMenu.e2e.ts]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-09: "new vault: choose whether to add starter templates". The agent
recommended that a vault made without them gets no templates folder at all; the owner, 2026-12-10:
"agree with recommendations". Amends
2026-12-03-new-vaults-get-eight-starter-templates-written-per-market.md, which wrote them into
every new vault.

## Decision

- The question before a picked plain folder becomes a vault ("Make “<folder>” a vault?",
  R-3.6.149) has a checkbox "Add starter templates", with a line under it saying what that adds
  (eight templates in a templates folder) and that Settings → Vaults adds them later.
- Ticked, the vault gets the eight starter templates in the app's language, as before. Unticked,
  it gets everything else `init` writes (config, `.allmend/.gitignore`, AGENTS.md, the inbox, the
  three views) and no starter templates and no templates folder at all: no empty folder either.
- "Add starter templates" in Settings → Vaults (R-3.6.146) works on such a vault and makes the
  folder with all eight; the templates folder's row menu has nothing to show until there is one.
- The CLI gets the same choice: `allmend init --no-templates` (refused beside `--locale`, which
  only picks the starters' language).
- The browser's own storage, made a vault without the question, keeps getting them; so does a
  folder given on the command line to the desktop app (R-3.6.5), which is not asked either.
- One implementation: `Vault::init_choosing_starters` / `Session::init_choosing_starters` in
  vault-core; the desktop shell (`core_open_vault`'s `starters`), the web build
  (`openVault`'s `init.starters`) and the CLI call it.

## Alternatives turned down

- An empty templates folder when unticked, so the folder's row menu could offer the starters
  later: a folder the user said they did not want; Settings → Vaults already offers them.
- A setting remembered per device for the next vault: more surface than asked for; the question
  is answered once per vault.
- A second question or a step of its own in the make-vault flow: the checkbox keeps it one
  dialog.

## Conventions taken during the build

- The checkbox starts ticked, keeping the behaviour of every vault made so far (assumed
  2026-12-10; confirmed by the owner the same day, 2026-12-10-the-owner-confirms-the-assumptions-of-2026-12-09-and-2026-12.md).
- Each question starts ticked again; an earlier answer is not remembered.
- The checkbox's label is the catalogue's existing "Add starter templates" wording in each
  locale; the hint names two of that locale's starters by their own names.
- `allmend init --no-templates` beside `--locale` is a usage error (exit 2) rather than
  `--locale` being ignored silently.
