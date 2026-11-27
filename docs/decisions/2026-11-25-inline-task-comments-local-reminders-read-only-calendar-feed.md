---
title: Inline task comments, local reminders, read-only calendar feed
date: 2026-11-25
kind: product
decided-by: together
people: [product-owner]
area: [ux]
spec: ["7"]
tests: []
superseded-by:
---

## Trigger

The product owner, answering docs/proposals/local-core.md §Q: "Product name: let's keep a placeholder. Otherwise, lets take your suggestions." (2026-11-25) The three open questions in .agents/STATUS.md had a recommendation each; "take your suggestions" is read as accepting them (to be corrected if not meant).

## Decision

- **Task comments** (when built, phase 5) live inline in the markdown file, as indented, attributed lines under the task, to stay markdown-native.
- **Reminders** (`@remind`) are local notifications computed from each device's index in v1. The SaaS sends no push.
- **Calendar:** a read-only ICS feed of due tasks (later phase). No two-way calendar sync.

## Alternatives turned down

- **Comments stored outside the files:** agents and other tools could not see them (E11)
- **Server push for reminders in v1:** needs push infrastructure per platform before the core works
- **Two-way calendar sync:** large, error-prone integration work per provider
