---
title: 'Task lists of several vaults merge as JSON text in the web build; paths already in NFC are kept as they are'
date: 2026-12-09
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.154, R-3.6.31, R-3.1.2]  # the docs/SPEC.md section(s)
tests: [crates/vault-wasm/js/test/wasm.test.ts, crates/vault-core/src/paths/mod.rs, app/src/core/wasm.test.ts]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

`make perf`, five large vaults (owner 2026-12-09: "make sure that it works on large single vaults,
and large multivaults"): switching to Today with every vault in view took p95 241 ms (Chromium) and
256 ms (WebKit), over R-3.6.154's 250 ms. Today lists ~2,500 tasks across the five vaults. A Chromium
CPU profile showed each vault's answer parsed into objects, handed back into WebAssembly for the
merge field by field (serde-wasm-bindgen), every row's path normalised to NFC again (~65 ms), and
the merged list sent out field by field again. The query itself costs ~7 ms per vault.

## Decision

- With several vaults, each vault answers as JSON text (`WebVault.queryTasksText`) and
  `mergeTaskResults(vaults, texts)` reads the texts with serde_json and answers through one
  `JSON.parse`. One vault's answer that succeeded is still used as it is, with no merge.
- `VaultPath::new` keeps a path whose Unicode quick check says it is NFC as it is, and recomposes
  only the others (R-3.1.2 unchanged; a property test pins that both give the same path).
- Measured: Today with five vaults p95 241 → 172 ms (Chromium), 256 → 199 ms (WebKit).

## Alternatives turned down

- **Keep the objects and only drop the NFC pass:** still two field-by-field crossings of ~2,500 rows.
- **Merge in JavaScript:** a second implementation of the merge rule (`vault_core::session::merge`,
  which the desktop shell uses), against "one implementation".
- **Page Today's rows:** a change to what users see (a "more" step), not needed for the budget.

## Conventions taken during the build

- The texts and ids go in as two lists of equal length; a mismatch or a text that is no
  `TaskQueryResult` is refused as `invalid`.
