# 03 — Agents: MCP and CLI

Agents get two equally supported routes:

1. **Files:** edit the markdown directly, in a local synced folder (`vault clone` /
   `vault watch`) or the desktop app's vault folder. `AGENTS.md` describes the rules.
2. **MCP:** structured tools that read and write the same files through the core.

Both routes end in the same file writes, and both are attributed.

## Attribution

Every change carries an **actor**: `user:<id>`, `device:<id>` or `agent:<token-name>`.

- MCP writes carry the agent token's identity.
- File edits picked up by `vault watch` are attributed to the actor that runs the
  watcher. Run the watcher with an agent token (`vault watch --as agent:claude-laptop`)
  to tag a sandboxed agent's edits.
- The desktop app's own watcher attributes external edits as `external` on that device.

This feeds the agent change feed in the UX (06) and per-change undo (04).

## MCP server

The same tools are available over two transports:

- **stdio:** `vault mcp --vault <path>`, local, against a folder.
- **Streamable HTTP:** served by `vaultd` at `/mcp`, OAuth 2.1 per the MCP
  authorization spec, scoped to the vaults and roles the token has.

### Tools

| Tool | Input (summary) | Notes |
|------|-----------------|-------|
| `list_vaults` | — | mounted or accessible vaults |
| `query_tasks` | `query`, `sort?`, `group?`, `limit?` | 02-queries.md language; returns ids, titles, fields, path, line |
| `get_task` | `id` | includes description, subtasks, backlinks |
| `create_task` | `text` (may contain tokens), `note?` (default inbox), `under?` (parent task id), `fields?` | returns the id |
| `update_task` | `id`, `title?`, `fields?` (set/unset), `expected_rev?` | `expected_rev` gives optimistic concurrency |
| `complete_task` | `id`, `date?` | handles recurrence |
| `move_task` | `id`, `note`, `under?` | moves the line and its subtree |
| `search` | `query`, `kind?: notes\|tasks\|all` | full text plus fields |
| `read_note` | `path` or `id` | returns markdown and the rev |
| `write_note` | `path`, `content`, `expected_rev?` | full replace; rejected on rev mismatch |
| `edit_note` | `path`, `edits: [{find, replace}]`, `expected_rev?` | targeted edits, preferred over `write_note` |
| `append_to_note` | `path`, `content`, `heading?` | append, optionally under a heading |
| `get_backlinks` | `path` or `task id` | |
| `agenda` | `from`, `to` | due, start and reminder items by day |
| `recent_changes` | `since?`, `actor?` | lets agents see what changed |

Resources: `vault://<vault>/<path>` for notes, plus `vault://<vault>/AGENTS.md`.

Prompts (optional): `daily-review`, `weekly-review`, `triage-inbox`.

### Write rules

- Tools never drop unknown tokens or reformat lines they did not change.
- On `expected_rev` mismatch the tool returns the current rev and content, so the agent
  can retry against them.
- A viewer-role token gets the read tools only.

## CLI

```
vault init [path]                     # create a vault and AGENTS.md
vault clone <server>/<vault> [path]   # local folder that syncs
vault sync | vault watch [--as actor] # one-shot or continuous sync, plus the file watcher
vault add "Call Bob tomorrow 3pm #work p1"   # natural-language capture
vault ls [query] [--json]             # query tasks
vault show <id> | vault done <id> | vault edit <id> --due 2026-12-01
vault search <text>
vault lint [--fix]
vault mcp                             # stdio MCP server
vault token create --name claude-laptop --role editor   # agent token (needs server)
```

`--json` on every read command, for scripting and agents.

## Tokens

- Agent tokens are per vault (or per set of vaults), carry a role (viewer or editor),
  have a human name shown in the feed, and are revocable.
- Tokens are stored hashed on the server and never written into the vault.
