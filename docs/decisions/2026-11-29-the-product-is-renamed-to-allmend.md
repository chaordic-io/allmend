---
title: The product is renamed to Allmend
date: 2026-11-29
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [brand]
spec: ["5", "3.3"]                # the docs/SPEC.md section(s)
tests:
  - scripts/name-check.test.sh
  - crates/vault-core/tests/vaultio/native.rs
  - crates/vault-wasm/js/test/wasm.test.ts
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

On 2026-11-29 the product owner weighed new names (Alloy, AlloyPad, Mimir, Oxide, a shortlist of
material names; history in 2026-11-27-the-product-is-named-mimirbase.md, "Reconsidered"), then:
"I am leaning allmend, because it is two syllables, less likely to be misspelled or pronounced. The
metaphor is lost on non-German speakers, but that is fine." After their own trademark search: "the
trademark is clean." Then: "So, can we queue up a rename to allmend? It should probably come before
the test build for me to test out. allmend-server instead of allmendd is ok."

## Decision

- The product is **Allmend** (Swiss German: the commons). The CLI is `allmend`, the server binary
  `allmend-server`.
- The rename is built before test build 3, so the product owner tests it there; its own step with
  review loop, gate, both e2e suites, smoke and AppImage. The plan is in
  docs/proposals/rename-to-allmend.md.
- **No migration** (product owner: "no need for migrations, just rename."): nothing is released,
  so `.mimirbase/` becomes `.allmend/` and the per-user folders are renamed with no code that reads
  or moves the old ones. A vault made with an earlier test build keeps its markdown; its settings,
  history and index stay in `.mimirbase/` unless the folder is renamed by hand
  (`mv .mimirbase .allmend`), as the test build's notes say.
- Web: allmend.app is the home (site, downloads, docs, later the SaaS); allmendhq.com (registered)
  redirects; allmend.com (for sale, 5000+) is not bought for now.

## Alternatives turned down

- Keep Mimirbase: three syllables, unsure pronunciation and spelling; Grafana Labs' MIMIR mark
  (US, classes 9/42) sits on its first part.
- Alloy, AlloyPad: Ringier AG's Swiss word mark ALLOY (classes 9, 35, 38, 42).
- Mimir: Grafana Labs' MIMIR (US, 9/42) and the `mimir` binary.
- Oxide: Oxide Computer Company (US, class 9) and other OXIDE marks; the rust/corrosion meaning.
- Material names (Braid, Splice, Twine, Weld, Graft, Kiln, Bronze, Basalt, Ingot, Cermet, Quill,
  Ember, Sinter, …): crowded in notes, sync or agent software, or not easy enough to say.

## Notes

- Reading earlier records: in decisions before this one, `.agents/HISTORY.md`, the review ledger
  and history, read `mimirbase` as `allmend`, `mimirbased` as `allmend-server` (crate
  `crates/allmend-server`), `.mimirbase/` as `.allmend/`, `MIMIRBASE_*` as `ALLMEND_*` and
  `MIMIRBASED_*` as `ALLMEND_SERVER_*`. They keep the names they were written with.
- Built 2026-11-29 as a plain rename (product owner: no old-folder guard, no check for old
  environment variables, no `mimirbase` alias command). One constant names the vault folder
  (`vault_core::vault::VAULT_DIR`, from the `vault_dir!` macro in `crates/vault-core/src/lib.rs`);
  the web adapters' copy is checked against it. `make name-check` (in `make check`) fails on the old
  name outside history (allow-list in `scripts/name-check.sh`). The AGENTS.md block's markers became
  `allmend:` and its version 12, so an `AGENTS.md` with the old markers counts as unmanaged.

- Allmend AG and other Swiss companies named Allmend exist (company-name law, other fields); a
  lawyer's opinion is the product owner's option, not a blocker.
