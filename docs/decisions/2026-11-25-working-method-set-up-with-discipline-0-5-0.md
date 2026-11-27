---
title: Working method set up with discipline 0.5.0
date: 2026-11-25
kind: technical
decided-by: together
people: [product-owner]
area: [method]
spec: ["6"]
tests: []
superseded-by:
---

## Trigger

The product owner: "Are we using the discipline way of working btw?" (it was not), then "Can we
initialize it, on the basis of what we have discussed so far?"

## Decision

- **Fresh setup** (`discipline init --survey`: no code, nothing found that the method covers). The draft design written earlier in the session stays in `docs/spec/01–06`, linked from `docs/SPEC.md` section 3. Its README moved into `docs/SPEC.md` (principles, phases), `docs/decisions/` (the decision table) and `.agents/STATUS.md` (open questions).
- **Profile:** kinds web-app, mobile-app, desktop-app, backend-service, cli; 12 locales; interfaces frontend-backend, mobile-backend, public-api; performance normal; data: personal content of several tenants; specRules on (Rust and TS test globs); no AI. The product owner confirmed the profile and added the languages.
- **Lenses on:** security, behaviour, tests, architecture, duplication, simplicity, supply-chain (always), performance (normal), contracts (three interfaces), localisation (12 locales in UI kinds). **Off:** ai (the product calls no models; agents call it).
- **Stack:** docs/decisions/2026-11-25-stack-rust-core-tauri-2-react-axum-sqlite-or-postgres.md.
- **Gate:** `make check`, which today runs `discipline check` pinned to 0.5.0 through uvx. Tools are pinned in `mise.toml` (rust 1.100.0, node 26.13.1, uv 0.13.9). CI is GitHub Actions (`.github/workflows/check.yml`), with actions pinned by commit SHA. The Rust and TypeScript gate steps are added in the phase 1 change that creates the code.
- **Review units:** `dependencies` (supply-chain, security) and `infra` (security, architecture, duplication) for the files that exist. Product units are added as their directories are created; their planned names are in units.json `_comment`.
- **Working answers:** agents don't commit, branch or push. Standing permission for the review loop, for everyone, 8 units per run, no usage stop. The product owner answers product and review questions.

## Alternatives turned down

- **Moving docs/spec/ into one docs/SPEC.md:** six focused files are easier to read and review; SPEC.md stays the entry point and holds section 0, the glossary, roles, architecture and phases.
- **Adding placeholder Rust and TS gate steps now:** they would check nothing and hide whether the real steps exist; they are added with the code.

## Conventions taken during the build

- Placeholder names `vault` and `vaultd` (and `.vault/`) until the product has a name.
- Norwegian as `nb`, and the other locale variants, are recorded as assumptions in SPEC section 5.
