---
title: The product is named Mimirbase
date: 2026-11-27
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [product]              # one or two of the spec's areas, e.g. invoicing
spec: [SPEC 0, SPEC 7]       # the docs/SPEC.md section(s)
tests:
  - "crates/vault-cli/tests/cli.rs, crates/vault-cli/tests/sync_e2e.rs (the `mimirbase` binary, `.mimirbase/`, MIMIRBASE_* variables, $XDG_CONFIG_HOME/mimirbase/credentials)"
  - "crates/vault-mcp/tests/mcp.rs (MCP server name `mimirbase`, title `Mimirbase`)"
  - "crates/vault-core/src/vault/tests.rs (AGENTS.md names `mimirbase lint` and `.mimirbase/local`)"
  - "crates/mimirbased/tests/db/cases/process.rs (the `mimirbased` binary)"
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The working name "Vault" (binaries `vault`, `vaultd`, folder `.vault/`) collides with Obsidian vaults and
HashiCorp Vault, and docs/proposals/local-core.md asked for a product name. After a naming discussion
(2026-11-27), the product owner: "bought the 3 domains, mimirbasehq.com, mimirbase.app, mimirbase.dev - can
rename to mimirbase when convenient."

## Decision

- The product is **Mimirbase**, after Mímir's well of wisdom in Norse myth: a base of knowledge that people
  and their agents draw from and add to. Always the full word, never "Mimir" alone (Grafana Mimir and other
  Mimir-named software exist).
- Domains: **mimirbasehq.com** for the product, **mimirbase.dev** for developer and agent documentation,
  **mimirbase.app** held (redirect).
- The rename, made when convenient (after the current build round): the CLI `mimirbase`, the server
  `mimirbased`, the vault folder `.mimirbase/` instead of `.vault/`, the app's product name and identifier,
  the docs and the catalogues. "Vault" stays the word for a workspace inside the product.
- The name and logo are to be kept as a trademark under the open-core model
  (docs/proposals/business-model.md).

## Alternatives turned down

- Cairn: crowded. Senda, Tavla, Kolo, Talo, Vela: offered, not chosen.
- Munin, Hugin, Mimir alone: heavily taken domains; Hugin and Huginn clash (the `hugin` panorama program, and
  Huginn, an open-source agent automation tool); Muninbase already exists.
- Huginbase, Munin Desk, Muninbook, Mimirbook: offered, not chosen.
- Not checked here: trademark registers (EUIPO, USPTO, classes 9 and 42); to do before the first public
  release.

## Reconsidered

- 2026-11-28: the product owner also owns venue.dev and asked whether Venue would be the better name.
  Kept: "mimirbase stays". Venue is a common English word (crowded search, many companies of that
  name, harder to register as a trademark) and `.dev` reads as a developer tool; venue.dev stays
  held, a possible name for something later (for example the gateway product).
- 2026-11-28: Allmend (the commons; the product owner owns allmend.app, and allmendhq.com was
  available) weighed as well: it fits the shared, open-source story, and no software of that name
  turned up in a web search, but the product owner found that Allmend AG and many Allmend-named
  companies exist in Switzerland, a core market (de-CH), and a Swiss word is muddied by places named
  Allmend. Kept Mimirbase. cde.app: held; too ambiguous to brand (CDE is also the Common Desktop
  Environment).

## Conventions taken during the build

- Made on 2026-11-27, with no migration: nothing is released (product owner: "No migrations necessary,
  we are still developing pre first commit!"). An existing `.vault/` folder is not read; re-run
  `mimirbase init` or rename the folder by hand.
- Renamed (agent, technical): the CLI binary `vault` to `mimirbase` (clap name too); the server binary
  `vaultd` to `mimirbased`; the desktop binary `vault-app` to `mimirbase-app`; the app's `productName`
  and window title to `Mimirbase` (so the AppImage is `Mimirbase_<version>_amd64.AppImage`) and its
  identifier `dev.placeholder.vault` to `app.mimirbase`; the folder `.vault/` to `.mimirbase/` and the
  temporary-file marker `.vault-tmp-` to `.mimirbase-tmp-`; the variables `VAULT_LOG`, `VAULT_KEYRING`,
  `VAULT_EMAIL`, `VAULT_PASSWORD` to `MIMIRBASE_*` and every `VAULTD_*` to `MIMIRBASED_*`; the user
  config folder `$XDG_CONFIG_HOME/vault/` to `$XDG_CONFIG_HOME/mimirbase/`; the OS keychain service
  `vault-cli` to `mimirbase` (and the fallback device name); the MCP server name `vault-mcp` to
  `mimirbase` with the title `Mimirbase`; the container image, compose project and service, and
  `deploy/vaultd/`, `deploy/vaultd.toml` to `mimirbased`; the generated AGENTS.md text.
- Crates: `vaultd` is renamed to `mimirbased` (directory `crates/mimirbased/`, `use mimirbased::…`),
  because its name is the program's name and appears as such in every doc and log line; overriding only
  its bin name would have left two names for one thing. The other crates keep their internal names
  (`vault-core`, `vault-cli`, `vault-mcp`, `vault-store`, `vault-wasm`, `vault-app`, npm `vault-app`
  and `vault-wasm-js`) and only their `[[bin]] name` changes (`vault-cli` → `mimirbase`, `vault-app`
  → `mimirbase-app`). Review unit ids (`vaultd-http`, …) keep their names so the ledger still matches;
  only their paths changed.
- Kept: "vault" as the word for a workspace (the glossary, UI strings such as "Open vault", the default
  vault name "Vault", `vault_id`, `/vaults/{id}`, `list_vaults`, the `vault` arguments, `vault://` URIs,
  the OAuth scopes `vault.read` and `vault.write`, the `x-vault` header). The catalogues hold no product
  name, so none changed.
- Amendment: earlier decision files keep their text and file names as written (they say `vault`,
  `vaultd`, `.vault/`); read those names as the ones above.
