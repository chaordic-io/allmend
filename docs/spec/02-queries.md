# 02 — Queries and views

One filter language is used by saved views, the search bar, the CLI and MCP.

## Grammar (informal)

- Terms separated by spaces are ANDed. `or` combines terms; `-` negates one; parentheses group.
- Bare words and `"quoted phrases"` match task title and description text.

| Term | Matches |
|------|---------|
| `is:open` / `is:done` / `is:cancelled` | status (default for task views: `is:open`) |
| `due:today` / `due:overdue` / `due:tomorrow` / `due:none` | due date buckets (a time in UTC counts on its day in the viewer's zone, SPEC R-3.2.5) |
| `due:<=2026-12-01`, `due:>=today`, `due:next7d`, `due:this-week` | ranges |
| `start:<=today` | actionable (the default for Today, Upcoming and Inbox) |
| `done:last7d` | completed in the last 7 days |
| `p:high`, `p:>=medium` | priority (`high`, `medium`, `low`; `>=medium` is high and medium) |
| `status:Blocked`, `status:"In progress"`, `status:none` | the in-between status of an open task (SPEC R-3.2.30) |
| `is:blocked` | open tasks with at least one open blocker (`@blocked-by`); not a status, and `-is:blocked` still lists only open tasks (SPEC R-3.2.34) |
| `#writing` | tag, including nested tags (`#work` matches `#work/client`) |
| `in:projects/` | path prefix |
| `note:"Website relaunch"` | tasks in that note |
| `project:website` | tasks in that project (by key or title) per the rules in 01, including sub-projects |
| `project:none` | tasks with no project (this is the Inbox) |
| `links:[[Landing page]]` | tasks that link to a note |
| `assign:me`, `assign:sam`, `assign:agent:claude`, `assign:none` | assignee: a person or an agent alike (SPEC R-3.2.33) |
| `procedure:"Client onboarding"`, `procedure:[[Client onboarding]]` | the runs of a procedure: tasks whose `@procedure` names it by path or file name (SPEC R-3.2.35) |
| `vault:Personal` | limit to one vault when several are mounted |
| `has:due`, `has:remind`, `has:every` | the token is present |
| `field:est>1h` | custom or built-in fields |

Every task list's "Assigned to" choice is one of these terms, ANDed with the list's query (SPEC
R-3.6.68, R-3.10.28), so a saved view can hold the same filter: `assign:agent:claude
-is:blocked` is an agent's tasks that no open task blocks (add `-status:Blocked` to leave out
those set Blocked by hand too). A blocked task stops being blocked once its blockers are done or
cancelled, without any write (SPEC R-3.2.34). A query result names each task's
parent, subtasks, depth and progress (2 of 3 subtasks done), and the app shows subtasks under
their parents (SPEC R-3.2.32, R-3.6.67). A task closes with its tree: an open subtask of a done or
cancelled task counts as done or cancelled with it, so `is:open` leaves it out and `is:done` finds
it, without anything written; a list's To do keeps a ticked subtask under its open parent
(SPEC R-3.2.41).

Sorting and grouping are separate parameters (`sort: due, p`; `group: project | due | done | status | none`).
`sort: p` puts high first, none last; `group: status` groups open tasks with no status, then the vault's
statuses in their `config.toml` order, then done and cancelled ones (SPEC R-3.2.25). A board view over `group: status`
comes later.

The open tasks of a done or archived project are left out of every query (Today, Upcoming, views,
`query` blocks, MCP and the CLI) unless the query names that project (`project:birthday`); done and
cancelled tasks stay, and search finds everything (SPEC R-3.2.31).
`sort: completed` orders by completion (`@done`, else `@cancelled`), newest first: by the viewer's
local day, then by the instant within the day (the app, CLI and MCP stamp completions with it,
`@done(2026-11-27T16:52Z)`), a day's date-only completions after its timed ones; `group: done`
groups by the viewer's local completion day, newest first. The app's "Done" choice on a list uses both (SPEC R-3.2.25,
R-3.10.18).

## Saved views are markdown files

A view is a note containing a `query` block, so views stay markdown-native, sync like
everything else, and agents can create them:

````markdown
# Today

```query
(due:<=today or start:today) is:open
sort: p, due
group: project
```
````

- Any note may contain `query` blocks. They render as live task lists, and checking a
  box in one updates the source line in the task's own file.
- Notes under `views/` (configurable) appear in the sidebar as views.
- Built-in views (Inbox, Today, Upcoming) are defaults that can be overridden by
  creating a file with the same name. Upcoming lists every open task with a due date, overdue
  ones first, grouped by day; `allmend init` also writes a "By project" view of every open task,
  grouped by project (R-3.3.3).

## Insights

The link graph, note health and stats (SPEC R-3.2.36 to R-3.2.40, R-3.10.47;
docs/proposals/insights.md). The core computes them, the app draws them; every answer is bounded
and comes from counters kept as files change, never from re-reading files.

- **The graph.** Each note's links are resolved as for backlinks (SPEC R-3.2.22). A note's
  *backlinks* count links from other notes to it or its tasks; links to itself, external links and
  the bookmarks note's links count for nothing. A link naming nothing (and no attachment) is
  *broken*. Templates (notes in the templates folder) are no part of the graph: no node, no edge
  either way, never broken, in no count or health list (SPEC R-3.2.36; assumed 2026-12-04, not
  confirmed); a template's neighbourhood is the template alone.
- **Neighbourhood** (the local graph): `centre`, `depth` 1–3, `max_nodes` up to 2,000, `tasks`.
  Each depth's notes are admitted most backlinks first until the bound, so a hub's neighbourhood
  shows its best-linked neighbours.
- **Overview** (the global graph): `filter.folder` (any letter case) and `filter.tag`. Up to
  `max_nodes` notes (default 2,000, the decision's clustering threshold) come as notes; more come
  as one cluster per sub-folder, sized by its notes, and the folder's own notes, most linked first.
  Expanding a cluster is the same request with its folder.
- **Note health:** orphans, broken links, hubs, untouched notes (no change in history for
  `months`, default 6); 50 per page by default, at most 500, continued with the page's `next`.
- **Stats:** `notes` (notes, links, broken links, orphans); `tasks` over `days` (default 28):
  open, done, cancelled, overdue now, and done per day by `@done` on the viewer's day, optionally
  for one `project`; `actors` over `days`: per actor and UTC day, changes, created, completed,
  reopened, cancelled, removed, claimed, released, Outcomes and changes undone by someone else,
  from history's daily buckets in `.allmend/local/insights/` (device-local, rebuilt when missing).
- **Agent scorecards** (SPEC R-3.2.42 to R-3.2.46, R-3.10.48; docs/proposals/agent-scorecards.md):
  `agents` over `days`: each agent's track record. The same buckets keep a *lifecycle table* (per
  task: claims, releases, completions, reopens, cancels, removal, blockers, Outcomes and the times
  of its other changes, for the tasks agents worked on and the blockers they name) and each agent's
  change counts per UTC day (changes, undone within 14 days, lines added and reworked within 7,
  lint introduced). From them: taken, finished, handed back, closed with its parent (R-3.2.41, the
  index's rule), still open, went stale; finish rate; claim to done, working time and waiting on
  people (median, 80th percentile); questions and the people's answer time; Outcomes given;
  reopened, undone, reworked, lint introduced, each counted only once its window has passed. Every
  rate carries its count and its 95% Wilson interval and is shown only from 5 cases; there is no
  overall score. `same_work` (default on) compares agents only on projects and tags where each
  took 5 or more tasks; `project` and `tag` narrow the tasks.
- **Stats blocks** (SPEC R-3.1.85): a note's ```` ```stats ```` block names one of the stats above
  (`show: notes | tasks | actors`, `days:`, `project:`, `actor:`); the format reads it and the
  answer is the same as `stats` gives. Agents ask MCP `vault_stats` and `get_graph`, and the CLI
  has `allmend stats` and `allmend graph --json` (SPEC R-3.3.107, R-3.3.108; 03-agents-mcp-cli.md).
