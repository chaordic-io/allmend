---
title: Task token syntax and recurrence completion
date: 2026-11-25
kind: product
decided-by: together
people: [product-owner]
area: [format]
spec: ["3.1"]
tests: []
superseded-by:
---

## Trigger

Ten assumptions recorded during the discipline bootstrap were put to the product owner with a recommendation each. They answered "all fine" (2026-11-25).

## Decision

- Task metadata uses TaskPaper-style `@key(value)` tokens (or a bare `@key` for flags), as specified in docs/spec/01-vault-format.md. This is the published format that agents and tools depend on.
- Recurrence: completing a recurring task marks it done and inserts the next instance above it, linked with `@prev`. When a tool only ticks `[x]` (an agent editing the file), the indexer creates the missing next instance itself. Duplicates are removed by `@prev`.

## Alternatives turned down

- **Emoji metadata (Obsidian Tasks):** turned down with Obsidian compatibility
- **Dataview-style `[due:: date]` fields:** noisier to type and read
- **Requiring agents to create the next instance:** agents editing files would silently end recurring series
