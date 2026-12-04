---
title: 'Loads reload only for the changes they read; the same read in flight is shared, lists kept until the next change'
date: 2026-12-04
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.154, R-3.6.125]
tests:
  - app/src/shell/topics.test.tsx (topicsOf, changeOf, useRevision)
  - app/src/core/sharedReads.test.ts (in flight shared, kept until a write or an event, never joined across one)
  - app/src/shell/insights/LocalGraph.test.tsx (asked for once its panel is on screen)
  - app/src/test/e2e/perf.e2e.ts (tick, priority, filters, view switches timed)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Step 12k. Every write bumped one app-wide `revision`; about 25 loads listed it, so a tick reloaded
the history (500 entries), the conflicts, the agents, every project list on screen (up to four of
the same `listProjects`), the notes tree, the people, the views, the bookmarks, the local graph,
the backlinks, the open tab's title (re-reading the whole note) and more, each a core call; in the
web build each one runs on the page's thread. A tick took 190–340 ms until the list showed it.

## Decision

- **Topics.** A change says what it touched: `history` (every change), `notes` (the text of
  notes), `files` (which files there are), `projects` (an `index.md`, or files that came or went),
  `settings` (the vault's own `.allmend/` files). A task op known to edit lines only touches the
  history and the notes (plus the projects for an index note); any other op, a note created, an
  outside change and a change that says nothing touch more, up to every topic. `useRevision(...)`
  gives a load the revision of what it reads, in place of the app-wide one, which stays for every
  load not converted (they still reload on everything: correct, only slower).
- **Shared reads** (`core/sharedReads.ts`): the same read (method and arguments) asked while it is
  being answered gets that answer. A generation counter, raised by every call that is not a known
  read and by every core event, keeps a read from joining one from before a change.
- **Kept lists**: the answers of reads that do not depend on the clock (project, view and people
  lists, "Assigned to" names, templates, procedures, bookmarks, the notes tree) are kept until the
  next generation, so a list or page opened again asks nothing. Task queries and stats are never
  kept: today and overdue change with no change to the vault.
- **The local graph** is asked for once its panel is on screen (it sits below the note's text),
  and again for a change of the notes or files only.
- **The web build's task list** crosses from WASM as one JSON text and one `JSON.parse`
  (`to_js_json`), not an object built field by field across the boundary; also the history.

## Alternatives turned down

- **Finer topics per path (this note's backlinks only for a change of a note linking to it):**
  needs the core to say which notes a change affects; the topics already remove most reloads.
- **A query cache in the core:** the core answers from its index already; the cost was the number
  of calls and, on the web, the conversion of each answer.
- **Keeping task query answers:** wrong after midnight or a time zone change with no write.
- **Splitting the app state's context so its users don't re-render on a revision:** 95 users;
  the rows, the costliest of them, are memoised now (decision
  2026-12-04-task-rows-are-memoised-the-list-hands-them-stable-handlers).
- **The incremental link graph in the core:** it already is incremental (`graph_changed` updates
  only the changed note's links and the links resolving to its names); its cost per write is the
  changed note's own links, which a project's index note has many of. Left as it is.

## Conventions taken during the build

- A vault list read (`listVaults`, the unavailable and recent lists) starts a new generation: a
  vault mounted meanwhile shows in it.
- Undo, and the other writes not converted, bump every topic.
- A call that is not a read raises the generation again when it is done, failed or not: a read
  made while it ran may have been answered from before it (the desktop's core calls wait on one
  lock that sets no order), so it is neither joined nor kept after the write (review finding
  app-ui-core#1).
- A load whose answer counts open tasks (the Projects page's "N open tasks") reads the notes as
  well as the projects; the Mark done and Archive confirmation asks for the project's current
  count when it opens, so the menus reading only the projects never state a stale one (review
  findings app-ui#1, app-ui-tasks#1).
