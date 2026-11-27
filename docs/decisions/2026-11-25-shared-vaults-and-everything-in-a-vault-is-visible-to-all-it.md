---
title: Shared vaults, and everything in a vault is visible to all its members
date: 2026-11-25
kind: product
decided-by: together
people: [product-owner]
area: [sharing]
spec: ["2", "3.5"]
tests: []
superseded-by:
---

## Trigger

The product owner, asked about users: "should work for both, so shared \"vaults/projects\" is a thing, but I will initially use it myself." Asked whether private tasks on a shared project were needed: "I think this is fine, if we shared a workspace/vault, it is visible to all who have access to the workspace."

## Decision

- Vaults can be shared with other users. A user can mount several vaults (typically a personal one plus shared ones), and the task views aggregate across them.
- The vault is the unit of access. Everything in a vault is visible to everyone who has access to it.
- No per-file or per-task permissions, no private items inside a shared vault, and no references from one vault to another (`@project` resolves within its own vault). Private work belongs in a personal vault.
- The roles within a vault are a separate assumption (see docs/SPEC.md section 2).

## Alternatives turned down

- **Per-file or per-folder permissions:** queries, backlinks, search and link previews would leak restricted content; complexity out of proportion
- **Cross-vault project references (`@project(acme:website)`):** offered as a way to keep private tasks on a shared project; the product owner accepted that a vault is fully visible instead
