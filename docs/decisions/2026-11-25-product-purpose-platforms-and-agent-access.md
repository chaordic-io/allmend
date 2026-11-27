---
title: Product purpose, platforms and agent access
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

The product owner: "I want to create an app that: works on web, mobile (android and iOS) and desktop, works offline and online, is Markdown Native, provides ways for agents to work both with markdown files as is, or via MCP. What I'm thinking of is something like Todoist, to manage my own work, but also Obsidian (for linking notes to todos, and vice-versa)."

## Decision

A task manager and linked notebook over plain markdown files:
- Clients on web, iOS, Android and desktop. Every client works fully offline and syncs when online.
- Markdown-native: the files are the product's data, readable and editable by any tool.
- Agents work with it in two equal ways: by editing the markdown files directly, or through an MCP server (plus a CLI).
- Tasks and notes link both ways.
- First user: the product owner, for their own work. Sharing with others is planned (see the shared-vaults decision).

## Alternatives turned down

- **A Todoist or Obsidian plugin/extension:** neither gives agent access to both tasks and notes as plain files, and the product owner wants their own product
- **Online-only web app:** offline was a stated requirement
