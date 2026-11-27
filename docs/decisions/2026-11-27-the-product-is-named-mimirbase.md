---
title: The product is named Mimirbase
date: 2026-11-27
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [product]              # one or two of the spec's areas, e.g. invoicing
spec: [SPEC 0, SPEC 7]       # the docs/SPEC.md section(s)
tests:
  - "none yet: the rename (binaries, folder, identifier, strings) is pinned by the gate when it is made"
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

## Conventions taken during the build

- None yet.
