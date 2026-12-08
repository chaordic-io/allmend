---
title: 'npm licences are checked against deny.toml''s allow list'
date: 2026-11-27
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [product]              # one or two of the spec's areas, e.g. invoicing
spec: []                     # the docs/SPEC.md section(s)
tests: ["app/scripts/licences.test.ts"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review finding dependencies#1 (E6): deny.toml allows only permissive licences in linked code
(docs/decisions/2026-11-25-proprietary-for-now-unsigned-builds-in-phase-1.md), but cargo-deny sees
only Cargo; the npm side ran nothing but `npm audit`. Mermaid brought in elkjs (EPL-2.0 OR
GPL-3.0-or-later), kept out of the bundle only by a Vite alias found by hand (R-3.6.48).

## Decision

- `make app-licences` (part of `make check`) runs `app/scripts/licences.ts` over
  `app/package-lock.json` and `crates/vault-wasm/js/package-lock.json`. Every package the lockfile
  does not mark `dev` (so one a shipped package also needs is checked) must have an SPDX licence
  that deny.toml's `[licenses] allow` list satisfies (`OR`: one side allowed; `AND`: both; `WITH`
  as written). The list is read from deny.toml, so Rust and npm share one policy.
- Anything else fails, unless the script lists it as an exception pinned to its path, version and
  licence, with its reason; a new version is checked afresh. An exception may name a guard, a file
  that must contain the text that keeps the reason true.
- Exceptions now: elkjs 0.12.1 (never ships; guarded by the alias in `app/vite.config.ts`,
  R-3.6.48); khroma 2.1.0 (its package.json names no licence; the licence file it ships is MIT);
  robust-predicates 3.0.3 (Unlicense, a public-domain dedication as CC0-1.0, which deny.toml allows;
  *(assumed 2026-11-27, confirmed by the owner 2026-12-08)*, pending the product owner's licence call, as MPL-2.0 is).

## Alternatives turned down

- **`license-checker` (or a similar package):** another dev dependency, unmaintained or with its
  own allow-list format, for about 100 lines we test (E6).
- **A second allow list for npm:** two lists drift; deny.toml stays the one policy.
- **Checking dev dependencies too:** they never ship; the policy is about linked code.
