---
title: Vault roles: owner, editor, viewer
date: 2026-11-25
kind: product
decided-by: together
people: [product-owner]
area: [sharing]
spec: ["2"]
tests: []
superseded-by:
---

## Trigger

Ten assumptions recorded during the discipline bootstrap were put to the product owner with a recommendation each. They answered "all fine" (2026-11-25).

## Decision

Three vault-level roles with the permissions in the docs/SPEC.md section 2 table:
- **owner:** everything, including members, roles, and renaming, deleting or exporting the vault;
- **editor:** read, write, undo, export, and manage their own agent tokens;
- **viewer:** read only.

An agent token carries a role of viewer or editor. Viewer tokens get the MCP read tools only.

## Alternatives turned down

- **A commenter role:** no comments feature yet (an open question)
- **Per-file roles:** turned down by the shared-vaults decision
