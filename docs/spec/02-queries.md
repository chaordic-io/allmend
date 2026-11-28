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
| `#writing` | tag, including nested tags (`#work` matches `#work/client`) |
| `in:projects/` | path prefix |
| `note:"Website relaunch"` | tasks in that note |
| `project:website` | tasks in that project (by key or title) per the rules in 01, including sub-projects |
| `project:none` | tasks with no project (this is the Inbox) |
| `links:[[Landing page]]` | tasks that link to a note |
| `assign:me`, `assign:sam`, `assign:none` | assignee |
| `vault:Personal` | limit to one vault when several are mounted |
| `has:due`, `has:remind`, `has:every` | the token is present |
| `field:est>1h` | custom or built-in fields |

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
  ones first, grouped by day; `mimirbase init` also writes a "By project" view of every open task,
  grouped by project (R-3.3.3).
