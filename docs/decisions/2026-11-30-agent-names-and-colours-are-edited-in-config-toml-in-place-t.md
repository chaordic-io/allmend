---
title: 'Agent names and colours are edited in config.toml in place, through toml_edit in vault-core'
date: 2026-11-30
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux, agents]
spec: [R-3.3.88, R-3.10.33, R-3.6.82]
tests: [crates/vault-core/src/vault/config.rs, crates/vault-core/src/session/tests/agents.rs, app/src-tauri/tests/core_bridge.rs, app/src/shell/agents/colors.test.ts]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Step 4 of docs/proposals/agents-in-the-app.md (the Agents page, part 1). The product owner's
answers §Q3 (a) and §Q4 (a) ("Agree with everything", 2026-11-29) put an agent's display name and
colour in `config.toml`'s `[agents.<name>]` beside its claim mode, changeable on the card. Until
now no client ever rewrote `config.toml` after `init`, and the vault held the settings read at
open for its whole life.

## Decision

- `vault-core` edits `[agents.<name>]` with `toml_edit` (`edit_agent`): only the keys changed move,
  comments, order and every other key stay as written; a table left empty goes. `toml_edit` was
  already in the build (the Connect engine, app/src-tauri) and becomes one workspace dependency of
  both. Reads stay on `toml`.
- The write goes through the vault's compare-and-swap write path, so it is a change in history by
  the caller (the app: `app`) like any other write, retried on the new text when another program
  wrote the file in between.
- `Vault` holds its settings behind a lock (`config()` gives an `Arc<VaultConfig>`), replaced after
  the edit and whenever `Session::refresh`/`reload` find the file changed and valid, so a running
  `allmend mcp` sees a claim mode set in the app at its next request. An invalid file keeps the
  settings read last.
- A `label` that is no display name and a `color` that names none are ignored (and kept), not an
  invalid config: they are cosmetic, and a vault must not stop opening over a colour (assumed in
  R-3.3.88, not confirmed).
- The colour without a `color` key is generated in the core (SHA-256 of the name, first four bytes
  modulo 12) and sent to clients as `color`, so the UI never re-implements the rule (E2). The
  twelve colours are tokens per theme in the stylesheet; a test checks their contrast.

## Alternatives turned down

- **Rewriting the whole file with `VaultConfig::to_toml`:** drops comments and reorders keys a
  person wrote by hand, against "Minimal writes" (CLAUDE.md).
- **Keeping names and colours on the device:** turned down by §Q4 (a): every device and member
  must see the same.
- **Making a bad `label` or `color` an invalid config, as a bad `claim` is:** a typo in a colour
  would stop the vault opening everywhere.
- **Reopening the session after an edit to pick up the new settings:** re-reads every note and
  loses the search and claim caches for a one-line change.
- **Generating the colour in the UI:** a second implementation of the rule the CLI and server
  would need too.

## Conventions taken during the build

- A display name is one line of 1 to 64 characters with no spaces around it and no control
  characters.
- A card spanning several vaults writes the name and colour to each of them.
