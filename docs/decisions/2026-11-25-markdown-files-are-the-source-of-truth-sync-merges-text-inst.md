---
title: Markdown files are the source of truth; sync merges text instead of using a CRDT
date: 2026-11-25
kind: technical
decided-by: agent
people: []
area: [sync, format]
spec: ["3.4", "4"]
tests: []
superseded-by:
---

## Trigger

The requirement that agents can work "with markdown files as is" as well as through MCP (see the product purpose decision). Any tool can edit the files directly.

## Decision

- The markdown files are the only source of truth. Indexes, caches and the server's index can be rebuilt from them.
- Sync is server-ordered revisions with per-file compare-and-swap. Clients do a 3-way merge (base, local, remote) that matches tasks by `@id` and merges them field by field, and falls back to line diff3. Unresolvable hunks become conflict callouts, so no text is lost.
- Details: docs/spec/04-sync.md. The rules for which side wins a field conflict are a product assumption (docs/SPEC.md section 3.4).

## Alternatives turned down

- **A CRDT (Yjs, Automerge, Loro) as the source of truth:** it only works if every edit goes through it; an agent running `sed` or an editor saving the file bypasses it and the two diverge. A CRDT stays possible as a short-lived live co-editing overlay
- **Git as the sync engine:** awkward on mobile and in the browser, and conflict markers in a task list are a bad experience; kept as a possible export/backup
- **Whole-file last-writer-wins:** loses edits
