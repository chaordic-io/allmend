---
title: Templates are no part of the link graph and its note stats
date: 2026-12-04
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [queries]              # one or two of the spec's areas, e.g. invoicing
spec: [R-3.2.36, R-3.2.37, R-3.1.75, R-3.6.128]
tests: [crates/vault-core/src/index/graph_tests.rs, crates/vault-core/src/session/tests/insights.rs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-04: "don't think templates (as in the original templates) should be
part of the insight graphs." The eight starter templates (R-3.1.88) every new vault gets showed up
in the graphs as nodes, as orphans and in the counts, though nobody writes in them.

## Decision

The principle (templates out of the insight graphs) is the owner's; the details below were told
to the owner as the default and are marked "(assumed 2026-12-04, confirmed by the owner 2026-12-08)" in the spec.

- A note in the vault's templates folder (R-3.1.75: the `templates` setting, default `templates`,
  any depth, letter case ignored), starter or not, is no part of the link graph's answers
  (R-3.2.36, R-3.2.37): it is no node of an overview or a neighbourhood; its links are no edges
  and never broken; a link from another note to it is neither an edge nor a broken link; it is not
  counted in the notes stats (notes, links, broken links, orphans) and is in none of the note-health
  lists (orphans, broken links, hubs, untouched).
- A neighbourhood centred on a template answers the template alone, with no edges.
- Backlinks (R-3.2.22), lint and the rewrite on rename still treat a template's links as any
  note's (R-3.1.75 unchanged there). Procedures (R-3.1.77) are unchanged: they stay in the graph.
- The starter notes (`AGENTS.md`, `Inbox.md`, the views) stay notes like any other.
- The graph stays incremental: whether a note is a template follows from its path and the setting
  alone, so a move into or out of the templates folder is a removal and an addition, and a changed
  `templates` setting rebuilds the graph (as it already did for the task tables). The property
  test comparing the kept counters with a recount covers moves and setting changes.

## Alternatives turned down

- Leaving out only the eight starter templates (by name): a template the user writes is just as
  much scaffolding, and names differ per language; the folder is the one rule the index already
  uses for templates (R-3.1.75).
- Keeping templates as nodes but greyed or filtered in the UI: the numbers (orphans, notes) would
  still count them, and every client (CLI, MCP, the app) would need the same filter (one
  implementation in the core, E2).
- Counting a link to a template as broken: it names a note that exists, so calling it broken
  would be false.

## Conventions taken during the build

- `Index::graph_notes()` gives the graph's notes (every indexed note but the templates); the
  untouched list walks it instead of every indexed path.
- The local graph of a template says "Templates aren't part of the link graph." (twelve locales)
  and asks the core for nothing (R-3.6.125); the empty-graph line ("No links to or from this note
  yet.") would not be true of a template that has links (main session, assumed 2026-12-04, confirmed by the owner 2026-12-08).
