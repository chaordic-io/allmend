---
title: 'Client and sync server are AGPL-3.0 open source; the gateway and other server parts stay proprietary'
date: 2026-11-28
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [server]               # one or two of the spec's areas, e.g. invoicing
spec: []
tests: []
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Asked whether the sync server and the MCP gateway belong in separate repositories, the product owner
said: "I think client and sync server are open source, gateway possibly a proprietary commercial
product." Offered AGPL-3.0, Apache-2.0, a mix, or source-available; answer: "Would you suggest AGPL
for the open parts, if I read correctly? I think I am ok with this, if it is your recommendation,
and we can keep other server components proprietary." (2026-11-28)

## Decision

- Replaces docs/decisions/2026-11-25-proprietary-for-now-unsigned-builds-in-phase-1.md for its
  licence; its unsigned-builds part stands.
- The desktop and web client, the CLI, `vault-core` and the other crates of this repository, and the
  sync server `mimirbased` are open source under AGPL-3.0.
- The MCP and OpenAPI gateway (docs/proposals/approvals.md §3.5) and other server components the
  product owner chooses are proprietary, in their own repositories, and talk to the open server
  through its network API.
- One repository for client and sync server, with separate build targets and release tags; the
  gateway in its own repository when it is built.
- Contributions need a contributor licence agreement, so the copyright holder can keep relicensing
  (product owner, 2026-11-28: "Your recommendations"). While the product owner is the sole copyright
  holder they can relicense future versions at any time; a version once published under AGPL-3.0
  stays available under it to those who received it.
- Published at the first release (after people + agents), after a publishing
  pass (history scan for secrets and personal data, licence files and headers, the licence checks
  allowing AGPL-compatible dependencies only, trademark notice); a lawyer's review of the CLA and the
  open/proprietary line.

### Licence version (2026-11-29)

**AGPL-3.0-or-later** (SPDX `AGPL-3.0-or-later`), product owner 2026-11-29: "AGPL or later."
Recommended as the more common choice; with the CLA the project can relicense either way. Turned
down: AGPL-3.0-only (keeps the step to a future AGPL version in the owner's hands, but is less
common and the CLA already gives that control).

## Alternatives turned down

- Apache-2.0 for everything: anyone could offer the server as a hosted service without giving back.
- Apache-2.0 client with an AGPL server: possible, but the product owner took the single licence.
- Source-available (FSL/BSL): not open source by the OSI definition.
- Staying proprietary.
- Separate repositories for client and sync server: they share `vault-core` (one implementation of
  the format), and a split would turn every format or protocol change into two releases.
