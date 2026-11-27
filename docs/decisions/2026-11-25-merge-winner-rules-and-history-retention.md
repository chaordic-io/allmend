---
title: Merge winner rules and history retention
date: 2026-11-25
kind: product
decided-by: together
people: [product-owner]
area: [sync]
spec: ["3.4"]
tests: []
superseded-by:
---

## Trigger

Ten assumptions recorded during the discipline bootstrap were put to the product owner with a recommendation each. They answered "all fine" (2026-11-25).

## Decision

- When both sides changed the same field of a task (docs/spec/04-sync.md):
  - completion wins over reopening, and the later `@done` wins;
  - for dates and priority, the later edit wins, and the losing value stays in history;
  - titles are 3-way merged, falling back to a conflict block.
- A task deleted on one side and edited on the other is kept.
- History retention: every change for 30 days, then daily snapshots. Configurable for self-hosting.

## Alternatives turned down

- **Always produce a conflict block for any field clash:** too noisy for small fields like dates; nothing is lost because history keeps the losing value
- **Unlimited history in the SaaS:** storage cost; daily snapshots keep older states recoverable
