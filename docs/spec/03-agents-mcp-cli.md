# 03 — Agents: MCP and CLI

Agents get two equally supported routes:

1. **Files:** edit the markdown directly, in a local synced folder (`mimirbase clone` /
   `mimirbase watch`) or the desktop app's vault folder. `AGENTS.md` describes the rules;
   `mimirbase help agents` prints the full guide.
2. **MCP:** structured tools that read and write the same files through the core.

Both routes end in the same file writes, and both are attributed.

## Attribution

Every change carries an **actor**: `user:<id>`, `device:<id>` or `agent:<token-name>`.

- MCP writes carry the agent token's identity.
- File edits picked up by `mimirbase watch` are attributed to the actor that runs the
  watcher. Run the watcher with an agent token (`mimirbase watch --as agent:claude-laptop`)
  to tag a sandboxed agent's edits.
- The desktop app's own watcher attributes external edits as `external` on that device.

This feeds the agent change feed in the UX (06) and per-change undo (04).

## MCP server

The same tools are available over two transports:

- **stdio:** `mimirbase mcp --vault <path>`, local, against a folder.
- **Streamable HTTP:** served by `mimirbased` at `/mcp`, OAuth 2.1 per the MCP
  authorization spec, scoped to the vaults and roles the token has.

### Tools

| Tool | Input (summary) | Notes |
|------|-----------------|-------|
| `list_vaults` | — | mounted or accessible vaults |
| `query_tasks` | `query`, `sort?`, `group?`, `limit?` | 02-queries.md language; returns ids, titles, fields, path, line, `status_name` (an open task's `@status`) and `priority` (`high`, `medium`, `low`); `due_value` as written, `due` and `due_local` in the vault `timezone`; open tasks of done or archived projects only when the query names the project (SPEC R-3.2.31) |
| `get_task` | `id` | includes description, subtasks, backlinks; `local`: each time in UTC in the vault `timezone` |
| `create_task` | `text` (may contain tokens), `note?` (default inbox), `project?` (key, or title or folder name), `under?` (parent task id), `fields?` | returns the id; times are local in the vault `timezone`, stored in UTC (SPEC R-3.1.62) |
| `update_task` | `id`, `title?`, `fields?` (set/unset), `expected_rev?` | `expected_rev` gives optimistic concurrency; times as for `create_task`; `p` is `high`, `medium` or `low`, `status` one of the vault's statuses and reopens a closed task (SPEC R-3.1.66) |
| `complete_task` | `id`, `date?` | handles recurrence; writes the instant in UTC (`@done(…Z)`), or `date` when given |
| `move_task` | `id`, `note`, `under?` | moves the line and its subtree |
| `search` | `query`, `kind?: notes\|tasks\|all`, `limit?` (20) | ranked full text (SPEC R-3.2.29, R-3.3.76): `{hits, total, words, filter}`, each hit `{kind, vault, path, line, title, snippet, highlights, score, task}`, best first; query terms in `query` filter; read-only |
| `read_note` | `path` or `id` | returns markdown and the rev |
| `write_note` | `path`, `content`, `expected_rev?` | full replace; rejected on rev mismatch; marked destructive |
| `edit_note` | `path`, `edits: [{find, replace}]`, `expected_rev?` | targeted edits, preferred over `write_note`; marked destructive |
| `append_to_note` | `path`, `content`, `heading?` | append, optionally under a heading |
| `add_attachment` | `note`, `file_name`, `content_base64`, `heading?` | copies a file (at most 5 MiB; not a `.md` file, which is a note) into `attachments/` and appends its `![[…]]` link to the note |
| `list_attachments` | `note?` | files that are not notes: path, size, linking notes; never the bytes |
| `get_backlinks` | `path` or `task id` | |
| `agenda` | `from`, `to` | due, start and reminder items by day |
| `recent_changes` | `since?`, `actor?` | lets agents see what changed |

Resources: `vault://<vault>/<path>` for notes, plus `vault://<vault>/AGENTS.md`, and
`mimirbase://guide`, the full agent guide. The server's `instructions` are the guide's essentials
and point at that resource.

Prompts (optional): `daily-review`, `weekly-review`, `triage-inbox`.

### Write rules

- Tools never drop unknown tokens or reformat lines they did not change.
- On `expected_rev` mismatch the tool returns the current rev and content, so the agent
  can retry against them.
- A viewer-role token gets the read tools only.
- Only `write_note` and `edit_note` carry `destructiveHint: true` (they can replace or delete a
  note's text), so clients may ask before those calls; the read tools carry `readOnlyHint: true`.

## CLI

```
mimirbase init [path]                     # create a vault and AGENTS.md
mimirbase clone <server>/<vault> [path]   # local folder that syncs
mimirbase sync | mimirbase watch [--as actor] # one-shot or continuous sync, plus the file watcher
mimirbase add "Call Bob tomorrow 3pm #work p1"   # natural-language capture (#work: the project)
mimirbase project new <name> [--key K] [--in F]   # a project folder <F>/<name>/ (default: the vault's root) with its index.md
mimirbase project mark <folder>           # makes a folder a project (writes type: project, creates index.md)
mimirbase project unmark <folder>         # removes the marker; the note stays
mimirbase project status <project> <active|paused|done|archived> [--complete-open]   # done and archived leave the task lists
mimirbase ls [query] [--json]             # query tasks
mimirbase show <id> | mimirbase done <id> | mimirbase edit <id> --due 2026-12-01 --status Blocked --p high
mimirbase search <text> [--kind notes|tasks|all] [--limit N] [--json]   # ranked, with snippets
mimirbase index status | mimirbase index rebuild   # the device's search index (.mimirbase/local/search/)
mimirbase lint [--fix]                    # --fix also moves single-note projects into <Name>/index.md beside them
mimirbase attach <file> --note <note>     # copy a file into attachments/ and link it from the note
mimirbase attachments [--note <note>]     # files that are not notes, with the notes linking to them
mimirbase note new <title> [--folder F]   # a note titled <title> (file name made portable)
mimirbase folder new <path>               # an empty folder (no file is written)
mimirbase mcp                             # stdio MCP server
mimirbase token create --name claude-laptop --role editor # agent token (needs server)
mimirbase help agents                     # the full guide for agents
```

`--json` on every read command, for scripting and agents.

## The agent guide

One source in `vault-core` gives three forms (SPEC 3.3.4):

- **`AGENTS.md`**, short, in every vault: its block between `<!-- mimirbase:start -->` and
  `<!-- mimirbase:end -->` is written by `mimirbase init` and refreshed, as the actor `system`,
  when a newer version opens the vault; the rest of the file is the user's.
- **`mimirbase help agents`**, the full guide: the block's text, then every token, dates and
  times, recurrence, links, projects, the query language, the CLI commands, the MCP tools,
  and dos and don'ts.
- **MCP**: the full guide as the resource `mimirbase://guide`; a short version in the server's
  `instructions`.

`init` writes no `CLAUDE.md`: Claude Code reads `AGENTS.md` itself when there is no `CLAUDE.md`.

## Tokens

- Agent tokens are per vault (or per set of vaults), carry a role (viewer or editor),
  have a human name shown in the feed, and are revocable.
- Tokens are stored hashed on the server and never written into the vault.
