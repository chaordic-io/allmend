---
title: Success measures and no end-to-end encryption in v1
date: 2026-11-25
kind: product
decided-by: together
people: [product-owner]
area: [product]
spec: ["0"]
tests: []
superseded-by:
---

## Trigger

Ten assumptions recorded during the discipline bootstrap were put to the product owner with a recommendation each. They answered "all fine" (2026-11-25).

## Decision

- Success measures (docs/SPEC.md section 0):
  - the product owner uses it daily as their only task manager and notebook by the end of phase 3;
  - capture takes under 3 seconds, offline included;
  - agent sessions leave the vault `vault lint`-clean;
  - no edit is ever lost.
- No end-to-end encryption in v1. The server reads vault content for its index, remote MCP and server-side agents. Self-hosting covers users who need the operator to see nothing. E2EE vaults may come later as a mode that turns off the server-side features.

## Alternatives turned down

- **E2EE from v1:** it would rule out the server index, remote MCP and server-side agents, which are central to agent access
