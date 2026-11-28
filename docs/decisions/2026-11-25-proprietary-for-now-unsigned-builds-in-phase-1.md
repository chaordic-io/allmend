---
title: Proprietary for now, unsigned builds in phase 1
date: 2026-11-25
kind: product
decided-by: together
people: [product-owner]
area: [product]
spec: ["7"]
tests: []
superseded-by: docs/decisions/2026-11-28-client-and-sync-server-are-agpl-3-0-open-source-the-gateway-.md  # its licence part; unsigned builds stand
---

## Trigger

The product owner, answering docs/proposals/local-core.md §Q: "Product name: let's keep a placeholder. Otherwise, lets take your suggestions." (2026-11-25)

## Decision

- The code is proprietary (all rights reserved) until the licence is decided, before the first public release.
- Phase 1 builds are unsigned, for the product owner's own use. Signing and notarisation come with the first release.
- Dependencies must stay compatible with any later choice, open or proprietary. The supply-chain lens flags AGPL, SSPL, GPL in linked code, and unlicensed packages.

## Alternatives turned down

- **Open source now (e.g. AGPL server, Apache-2.0 clients):** not decided yet; easy to open later, hard to close
- **Signed releases from phase 1:** certificate cost and setup before anyone but the product owner uses it
