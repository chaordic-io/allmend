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
superseded-by: 2026-11-29-the-product-is-renamed-to-allmend.md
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

### Alloy and AlloyPad (2026-11-29)

The product owner considered "Alloy" (onalloy.com registered) and then "AlloyPad" (alloypad.com
registered; their trademark search for AlloyPad came up empty). Found: Ringier AG holds the Swiss
word mark ALLOY (no. 818929, filed 13.05.2024, registered 20.08.2024, protected to 13.05.2034,
classes 9, 35, 38, 42), used for Ringier Advertising's in-house advertising data platform. Its class
42 list covers SaaS, PaaS, software development and hosting and online ML text generation without an
ad-tech limit (only "not related to alloys"); class 9 ends with "alle vorgenannten Waren im
Zusammenhang mit … Datenverwaltungsplattform", whose reach (all of class 9 or only the items before
it) is a legal question; class 38 covers online forums and user messaging. Advice given (not legal
advice): "Pad" is descriptive for a notes app, so AlloyPad's dominant element is identical to the
mark in the same classes — high risk in Switzerland; options: keep Mimirbase, a name without
"Alloy", or a Swiss trademark lawyer's opinion and a coexistence agreement with Ringier. Undecided
by the product owner on 2026-11-29; Mimirbase stands until they decide; the first release waits for
the decision (suggested).

The product owner also found a registered MIMIR mark (classes 7, 40, 42): embossing machines and
rollers, engraving and embossing work, and class 42 limited to designing embossing tools and
reading or designing embossed and laser security markings. No class 9 and no software services:
low risk for Mimirbase (first read, not legal advice). Still to do before the first release: a
clearance search for "Mimirbase" (and "Mimir") in classes 9 and 42 in CH, EU and US; note
*Grafana Mimir* (a metrics database) as a findability point for "Mimir" alone *(verify)*.

"Mimir" alone (with mimirbase.com) was considered on 2026-11-29 and advised against: Raintank, Inc.
dba Grafana Labs filed MIMIR in the US (serial 97338417, classes 9 and 42, time-series database
software; reported registered May 2026 by aggregators *(verify at USPTO TSDR)*) and lists Mimir™ in
its trademark policy; Grafana Mimir is an AGPL developer tool whose binary is `mimir`, the same
audience as ours. "Mimirbase" (coined, one word; CLI `mimirbase`/`mimirbased`) stays; the clearance
search before the first release covers Grafana's MIMIR explicitly.

"Oxide" (withoxide.com, onoxide.com, tryoxide.com free; the product owner's Swiss search found only
"Vital Oxide", class 5) was considered on 2026-11-29 and advised against: Oxide Computer Company's US
OXIDE registration in class 9 (serial 90471375, reg. 7255541 *(verify)*), well known to developers;
OXIDE Corporation's international registration (serial 79364324, classes 7, 9, 10, 11, Dec 2024;
check WIPO Madrid Monitor for CH/EU designations); a note app "Oxid Note"; OXID eSales (DACH
e-commerce software) *(verify)*; and the rust/corrosion meaning for a product promising never to
lose an edit. Mimirbase remains the strongest candidate.

Outcome on 2026-11-29: the product owner, after Alloy, AlloyPad, Mimir, Oxide and a shortlist of
material names: "mimirbase stays for now." The first release goes ahead as Mimirbase; the clearance
search for "Mimirbase" (classes 9 and 42; CH, EU, US) remains a step of the publishing pass.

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
