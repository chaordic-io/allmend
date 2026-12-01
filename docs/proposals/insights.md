---
title: Insights — a link graph, note health, and stats on tasks, projects, people and agents
status: built                # proposal | accepted | building | built | dropped
date: 2026-11-28
area: [ux, queries]
decisions: [2026-11-28-insights-are-built-for-100-000-note-vaults-local-graph-first, 2026-12-01-graphs-are-drawn-with-d3-force-in-a-worker-svg-locally-and-c, 2026-12-01-insights-keep-their-counters-in-the-index-and-history-s-dail]
---

> Points marked *(convention)* are settled here without asking. The questions in §Q are the user's
> call. Statements about third-party behaviour are marked **(verify)** until checked against the
> source. The spec and `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

"Obsidian has ways of seeing how notes are interlinked visually. I think it would be quite useful to
be able to give similar analytics, plus other visualisations and stats about notes and tasks. Do you
have any thoughts? This is a "later", but perhaps pre-sync thing." Then: "Sure. I think we should
prepare for large vaults." (product owner, 2026-11-28)

## Summary

- **Four parts:** (1) a link graph, local first (the open note and its neighbours) and a filtered
  global one, with tasks and their links as nodes; (2) note health (orphans, broken links, hubs,
  untouched notes); (3) task and project stats (done per week, open and overdue over time, burn-down,
  stale projects, capture-to-done time); (4) people and agents (who completed what, how often an
  agent's changes were undone).
- **Large vaults are the design target:** 100,000 notes and 500,000 tasks stay usable (ten times
  R-3.2.28's 10,000 / 50,000), so nothing walks every file on a click, nothing draws every node at
  once, and no layout runs on the UI thread (§3.1).
- **The core computes, the app draws** (one implementation): numbers come from the index and
  history, incrementally maintained, never from re-reading files. The same numbers through MCP
  (`vault_stats`, `get_graph`) and the CLI (`allmend stats`, `allmend graph --json`).
- **Embeddable:** a ```` ```stats ```` block in a note, like `query` blocks (a project's `index.md` can
  show its burn-down).
- **Everything is derived:** nothing new is stored in the files; it can all be rebuilt from them and
  history (CLAUDE.md "the markdown files are the source of truth").
- **When:** later, before app sync; it needs only the local index. About 3 build days (§6).

## Assumptions

None beyond §Q.

## Purpose fit

Section 0: a notebook and task manager where people and agents work as equals. The graph and health
lists make a growing vault navigable; the stats make the work visible; the people-and-agents part
shows agents' work with its accountability ("every change has an author"), which no other tool can.
No non-goal is touched (no Obsidian compatibility is implied: the graph reads our own index).

## 1. Current state

- The index (crates/vault-core/src/index/) holds notes, links, backlinks, tasks and their fields;
  history (vault/history) holds every change with its actor. R-3.2.28: 10,000 notes, 50,000 tasks,
  index built under 10 s, a query under 50 ms.
- No graph or chart library in app/package.json; no stats API.

## 2. Requirements and sources

- Graph rendering at scale: WebGL renderers (sigma.js on graphology) draw tens of thousands of nodes
  interactively; SVG/DOM force layouts (d3-force drawn as SVG) slow down past a few thousand
  **(verify both with a spike on our hardware)**.
- Force layout cost grows with nodes and edges; Barnes-Hut approximations (ForceAtlas2) bring it to
  O(n log n) per step **(verify)**.

## 3. Design

### 3.1 Prepared for large vaults

- **Scale target:** 100,000 notes, 500,000 tasks, 1,000,000 links, on a mid-range laptop and a
  recent phone *(the number is §Q1)*. Budgets: a stats panel or block answers in under 100 ms from
  the index; the local graph opens in under 200 ms; the global graph shows its first frame in under
  1 s and settles in the background.
- **Incremental, never a full walk:** link counts, orphan and hub lists, and per-day task counters
  are kept by the index as files change (the index already re-parses only changed notes); history
  aggregates (done per week, per actor) are kept as rolling daily buckets in `.allmend/local/`,
  rebuildable from history *(convention)*.
- **Bounded answers:** every list is paged (`limit`, cursor); the graph API returns a neighbourhood
  (`depth` 1–3, at most N nodes, the most linked first) or a filtered subgraph, never the whole vault
  by default.
- **Levels of detail in the global graph:** above a threshold (§Q3) it starts clustered: one node per
  folder or project, sized by its notes, expanding on click or zoom; labels only for hubs and the
  zoomed-in area.
- **Layout off the UI thread:** in a Web Worker (web) or the core (desktop), streamed to the
  renderer; positions cached per vault on the device so reopening is instant *(convention)*.
- **Tested at scale:** a generated 100,000-note vault in a benchmark test that fails over budget,
  as R-3.2.28's does.

### 3.2 The graph

- **Local graph** panel beside the editor: the open note, its links and backlinks to depth 1 (2 on
  request), tasks of the note as small nodes, task links and (once built) `@blocked-by` edges.
- **Global graph** page: filters by folder, project, tag, date, status; colour by project, size by
  backlinks; done and archived projects faded or hidden (docs/proposals/project-archiving.md).
- Click opens; hover highlights neighbours; keyboard: arrows move between nodes, Enter opens
  *(convention)*.

### 3.3 Note health

Orphans, broken links (from lint), hubs, notes untouched for N months; each a paged list, and each
expressible as a saved view where the query language allows *(convention)*.

### 3.4 Task and project stats

Done per week; open and overdue over time; per project progress and burn-down; stale projects (no
change in N days) with "Archive" offered; capture-to-done time; oldest open tasks.

### 3.5 People and agents

Per actor: tasks completed, changes made, changes undone by someone else; filter by agent, by week.
In a shared vault every member sees these for the vault (no finer permissions, a non-goal), §Q4.

### 3.6 Surfaces

An Insights page (sidebar); the local graph panel; ```` ```stats ```` blocks; MCP `vault_stats` and
`get_graph`; CLI `allmend stats`, `allmend graph --json`. Charts drawn with one small charting
dependency or our own SVG for the few chart types *(§Q5)*.

## 4. Options considered

- **Obsidian-style global graph only:** turned down: unreadable past a few hundred notes, and the
  local graph is the one used day to day.
- **Computing stats on demand by scanning:** turned down: fails the large-vault target.
- **A server-side analytics store:** turned down for now: the local index suffices before sync;
  with sync the server's index can answer the same API.
- **d3-force drawn as SVG:** fine for the local graph, too slow for a large global one (spike to
  confirm); a WebGL renderer for the global graph.

## 5. Tests and verification

- Benchmarks on a generated 100,000-note vault with budgets (§3.1), failing over budget.
- Property tests: incremental counters equal a full recount after any sequence of edits; the
  neighbourhood API never exceeds its bounds.
- App: the local graph and a stats block; e2e journeys; screenshots at phone, tablet, desktop.

## 6. Build steps

| # | Step | Estimate |
|---|---|---|
| 0 | Spike: WebGL renderer vs SVG at 1k / 10k / 100k nodes; layout in a worker; a decision | ~0.5 day |
| 1 | Core: incremental link and task counters, history buckets, the graph and stats APIs; scale benchmarks | ~1 day |
| 2 | Local graph panel; note health lists | ~0.5 day |
| 3 | Insights page: global graph with clustering, task/project and people/agent stats; `stats` blocks; MCP and CLI | ~1 day |

## Q. Questions for the user

1. **Scale target?** Options: (a) 100,000 notes / 500,000 tasks *(recommended: ten times R-3.2.28,
   room for years of daily notes and agent logs)*; (b) 10,000 / 50,000, as R-3.2.28.
2. **First thing to build?** Options: (a) the local graph and note health *(recommended: daily use)*;
   (b) the stats page first.
3. **When does the global graph cluster?** Options: (a) above 2,000 notes in the filtered set
   *(recommended; tuned by the spike)*; (b) never, always every node.
4. **People-and-agents stats in shared vaults:** every member sees them for the vault? Options:
   (a) yes, as everything in a vault is visible to its members *(recommended)*; (b) owners only.
5. **Charts:** (a) our own SVG for the few chart types (bars, lines, burn-down) *(recommended: no
   dependency for four shapes)*; (b) a charting library.
6. **Where in the queue?** Options: (a) in "later", before app sync *(recommended, as asked)*;
   (b) sooner.

## Q-a. Answers

Every recommendation (product owner, 2026-11-28: "your recommendations.").

## Built

- **Step 0 (spike), 2026-12-01:** no WebGL renderer. d3-force in our own worker; SVG for the local
  graph, Canvas2D for the global one, clustered above 2,000 notes (decision
  2026-12-01-graphs-are-drawn-with-d3-force-in-a-worker-svg-locally-and-c, with the measurements).
  Canvas2D beat sigma 4 at every size on a machine without a GPU; 100k nodes unclustered is not
  feasible with any renderer (the layout alone takes minutes). sigma's ForceAtlas2 worker is
  refused by the CSP (a Blob URL). No dependency added yet: d3-force comes with step 2.
- **Step 1 (core), 2026-12-01:** R-3.2.36 to R-3.2.40 and R-3.10.47 (decision
  2026-12-01-insights-keep-their-counters-in-the-index-and-history-s-dail). The link graph and its
  counters in the index (`index/graph.rs`), task counters among the derived tables
  (`index/stats.rs`), history's daily buckets per UTC day and actor (`history/buckets.rs`, in
  `.allmend/local/insights/`, brought up to date before compaction), and the session's `graph`,
  `note_health` and `stats` (`session/insights.rs`) through both bridges and the TS core. Benchmarks
  at 100,000 notes in a release build (`make scale`, a new gate target).
- **Differences from §1, found in step 1:** history now has the activity core (R-3.3.95,
  `history/activity/`, per-change task events cached in `.allmend/local/activity/`), which the
  buckets count instead of re-diffing versions; the Agents page already counts each agent's last
  7 local days from it (R-3.10.37), which insights' UTC-day buckets do not replace. Templates and
  procedures (R-3.1.75, R-3.1.77) hold no tasks of the vault, so they count for nothing in the task
  counters and buckets (their links still count). The people list (R-3.10.45) names actors; the
  bookmarks note (R-3.3.99) is no backlink, so it is no edge either. Version history's restores
  are records like any other change. R-3.2.28's scale test runs in the coverage build with a slack
  factor; the 100,000-note one could not, hence `make scale`.
- **Conventions (step 1):** an overview clusters one folder level under its filter; the starter
  notes are notes like any other in health lists; a month in "untouched" is 30 days, default 6
  (assumed 2026-12-01, not confirmed); actor stats use UTC days (assumed 2026-12-01, not
  confirmed).
- **Step 2 (local graph, note health), 2026-12-01:** R-3.6.125, R-3.6.126, R-3.6.128. d3-force
  3.0.1 is a direct, pinned dependency (it and its three packages were already in the lockfile
  through mermaid; decision 2026-12-01-graphs-are-drawn-with-d3-force-…, "The dependency"). The
  layout is pure and seeded (`app/src/shell/insights/layout.ts`), run in our own worker
  (`layout.worker.ts`) or, where none can run, in the page; the local graph
  (`LocalGraph.tsx`, `GraphSvg.tsx`) sits in the note's side panel below "Linked from"; the
  health lists are on the Insights page's Notes tab (`HealthLists.tsx`), which §3.3 left open.
- **Step 3 (Insights page, `stats` blocks, MCP and CLI), 2026-12-01:** R-3.6.127, R-3.6.129 to
  R-3.6.131, R-3.1.85, R-3.3.107, R-3.3.108. The global graph on a Canvas2D (`GraphCanvas.tsx`),
  clustered above 2,000 notes, a cluster expanded by asking for its folder; charts are our own SVG
  bars with their tables (`StatsParts.tsx`, §Q5 (a)); MCP `get_graph` and `vault_stats` (the four
  health lists too) and `allmend stats` / `allmend graph`.
- **Left for the scorecards' lifecycle table** (docs/proposals/agent-scorecards.md §3.4): §3.4's
  open and overdue over time, per-project burn-down, stale projects with "Archive", and
  capture-to-done time all need a per-task history the index's counters don't keep (they count
  the tasks as they are now and done per day); so do the stats block's burn-down (§Summary) and
  the per-week actor filter beyond a window. "Oldest open tasks" is a query (`is:open
  sort:created`), not a stats kind, and is not built here. The scorecards' "Agents" comparison
  joins the People and agents tab (R-3.6.130).
- **Conventions (steps 2 and 3), assumed 2026-12-01, not confirmed** (user-visible): Insights sits
  below Changes under both sidebar tabs; its tabs are Graph, Notes, Tasks, People and agents; the
  local graph is below "Linked from" in the note's side panel, depth 1 with a "Two links away"
  toggle and at most 300 nodes; the stats windows offered are 7, 28, 90 and 365 days; the
  untouched choices 1, 3, 6, 12 and 24 months; a `stats` block's syntax (`show:`, `days:`,
  `project:`, `actor:` lines, R-3.1.85). Positions are kept per drawing while it is open (a changed
  answer starts from them), not on the device across restarts (§3.1's cache): the layouts settle in
  well under the budget, so the cache was not needed.
