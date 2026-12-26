# 03 — Agents: MCP and CLI

Agents get two equally supported routes:

1. **Files:** edit the markdown directly, in a local synced folder (`allmend clone` /
   `allmend watch`) or the desktop app's vault folder. `AGENTS.md` describes the rules;
   `allmend help agents` prints the full guide.
2. **MCP:** structured tools that read and write the same files through the core.

Both routes end in the same file writes, and both are attributed.

## Attribution

Every change carries an **actor**: `user:<id>`, `device:<id>` or `agent:<token-name>`.

- MCP writes carry the agent token's identity. Over stdio they carry `allmend mcp --as
  agent:<name>`, the name the user gave the agent when connecting it, or else the client's own
  name for itself (SPEC R-3.3.41, R-3.3.82). `allmend mcp` also notes when each agent was last
  seen, in a device-local file that is never synced (R-3.3.83).
- CLI writes carry `--as agent:<name>` on the commands that take it (claims; `add`, `done` and
  `edit`; and the note and file commands an agent without MCP uses, SPEC R-3.3.84, R-3.3.92),
  else the actor `cli`.
- File edits picked up by `allmend watch` are attributed to the actor that runs the
  watcher. Run the watcher with an agent token (`allmend watch --as agent:claude-laptop`)
  to tag a sandboxed agent's edits.
- The desktop app's own watcher attributes external edits as `external` on that device.
- On a synced vault, a local agent's work reaches the server and every other device as the
  agent's: the device vouches for its agents, so a push states `agent:<name>` for the files only
  that agent changed since they last synced, and the server records the agent with the device
  that vouched (SPEC R-3.4.27, R-3.9.14). Every device then shows, undoes and counts it as the
  agent's (SPEC R-3.10.42).

Beside the actor, an agent's write records **its client and model** (SPEC R-3.3.111 to R-3.3.113;
docs/proposals/agent-models.md): the MCP client's `clientInfo` name and version, automatically, and
the model the agent states, since MCP carries none: `set_model` once per MCP session (`allmend mcp
--model` or `ALLMEND_MODEL` until then; on `allmend-server`, a client without a session, protocol
2026-07-28, has it kept per agent token until that token's next `set_model`), or per request in the
request's `_meta` key `app.allmend/model`, which wins for that request; `--model` or
`ALLMEND_MODEL` on the CLI (the flag first).
Edits the watcher records carry neither. Undeclared shows as "model not stated"; nothing checks a
stated model. Scorecards group by agent, by agent and model, or by agent, model and client version
(SPEC R-3.2.47).

This feeds the agent change feed in the UX (06), per-change undo (04) and undoing an actor's
changes since a time (SPEC R-3.10.42).

## MCP server

The same tools are available over two transports:

- **stdio:** `allmend mcp --vault <path>`, local, against a folder.
- **Streamable HTTP:** served by `allmend-server` at `/mcp`, OAuth 2.1 per the MCP
  authorization spec, scoped to the vaults and roles the token has.

### Tools

| Tool | Input (summary) | Notes |
|------|-----------------|-------|
| `list_vaults` | — | mounted or accessible vaults |
| `set_model` | `model` | read-only (writes no file), no `vault`: the model the agent is, for the rest of the MCP session (on `allmend-server` without a session: per agent token, until its next `set_model`), recorded with the client's name and version on its writes; a request's `_meta` `app.allmend/model` wins for that request; answers `{model, client, client_version}` (SPEC R-3.3.111, R-3.3.112; confirmed 2026-12-08) |
| `query_tasks` | `query`, `sort?`, `group?`, `limit?` | 02-queries.md language; returns ids, titles, fields, path, line, `status_name` (an open task's `@status`) and `priority` (`high`, `medium`, `low`); `due_value` as written, `due` and `due_local` in the vault `timezone`; `assignees` (`agent:<name>` for an agent) and the task tree: `parent`, `subtasks`, `depth` and `progress` (SPEC R-3.2.32, R-3.3.77); open tasks of done or archived projects only when the query names the project (SPEC R-3.2.31) |
| `get_task` | `id` | includes description, subtasks, backlinks; `local`: each time in UTC in the vault `timezone`; `blocked`, `blocked_by` (each blocker's id, state `open`/`done`/`cancelled`/`missing`, title and place, and its answer: `outcome`, the `ticked` options and the linked `notes`, with a note's text when it is at most 4 KiB) and `blocks` (SPEC R-3.3.78, R-3.3.80); `outcome`, its own Outcome (SPEC R-3.1.71); `context`, its `Context:` list's entries as written, null without one (SPEC R-3.3.89); `comments`, its comments oldest first, each `{at, author, text, line, last_line}`, a `Log:` entry's `at` and `author` null when it names none (SPEC R-3.1.89, R-3.3.123); `run`, the procedure run it is in (its task, procedure, `progress`, the decision it is `waiting` on, `pending` branches, whether the procedure `changed` since it started), null outside one (SPEC R-3.3.104); `attachments` (file paths) and `attached_notes` (`{path, title}`), what is attached to it as the app's opened task lists it; a note is attached by adding it to `context` through `update_task` (SPEC R-3.3.49, R-3.6.39) |
| `get_task_context` | `id`, `exclude?`, `include?` | read-only: the task's context pack, text and links (decision 2026-11-30-a-context-pack-is-text-and-links-the-agent-follows-the-links): the task as text, its `Context:` list (text bullets word for word, link bullets as links with the words after them), then the found links in rank order, at most 10 per tier, each with `reason`, `text` (a task's Outcome, a change's line; empty for a note) and `name` (what `exclude` takes); never a note's content: the agent opens the links it needs with `read_note` or `get_task`; `include` gives only the tiers named (SPEC R-3.3.89, R-3.10.34) |
| `create_task` | `text` (may contain tokens), `note?` (default inbox), `project?` (key, or title or folder name), `under?` (parent task id), `fields?` | returns the id; times are local in the vault `timezone`, stored in UTC (SPEC R-3.1.62); a project, as `project`, `fields.project` or a `@project(...)` in `text`, must exist (key, or title or folder name, written as its key): one that doesn't is `not_found` naming the field (`field \`project\`: …`, `text: \`@project(x)\` …`) and nothing is written; the agent makes the project first (`write_note` of `<Name>/index.md` with `type: project`) (docs/proposals/open-vaults-and-unknown-projects.md §Q7, SPEC R-3.3.45) |
| `capture` | `text` (natural language), `locale?` (default `en-US`) | as the app's quick capture (SPEC R-3.7, R-3.10.8): `>Name` sends it to a note or project, `#Name` files it in that project (made at the vault's root when there is none, SPEC R-3.3.58), a typed `@project(key)` files it in the project with that key; one naming no project is `not_found` (`text: …`), nothing written (docs/proposals/open-vaults-and-unknown-projects.md §Q5, §Q7) |
| `update_task` | `id`, `title?`, `fields?` (set/unset), `add_blocked_by?`, `remove_blocked_by?` (task ids), `context?` (the `Context:` list, SPEC R-3.3.89), `context_add_text?` (texts appended to it as bullets without a link, word for word, SPEC R-3.1.72, R-3.3.89), `expected_rev?` | `expected_rev` gives optimistic concurrency; blockers are added and removed by id only (an unknown id is `not_found`; `fields` naming `blocked-by` is `invalid_input`, confirmed 2026-12-08; SPEC R-3.3.78); times as for `create_task`; `p` is `high`, `medium` or `low`, `status` one of the vault's statuses and reopens a closed task (SPEC R-3.1.66); `fields.project` must name a project that exists (key, or title or folder name, written as its key), else `not_found` (`field \`project\`: …`), nothing written (docs/proposals/open-vaults-and-unknown-projects.md §Q7) |
| `claim_task` | `id`, `force?` | the conditional claim (SPEC R-3.3.79): sets the vault's claim status and assigns the agent in one compare-and-swap, only if nobody else holds the task, within the agent's claim mode; refused with `claim_refused` (`data`: `reason`, and the `hold` with who and since when); a task not ready yet (before its start, else its due, in the vault `timezone`) is `not_ready` with `ready_at`, `local`, `timezone` and `from`, unless `force` (SPEC R-3.3.79, owner 2026-12-07); the same session again is a no-op (`already`); with a sync server only once the server committed it, offline `offline`, the server's certificate refused `sync_error` saying what is wrong with it, as the CLI does (SPEC R-3.3.62), the agent's own sign-in refused by the server or unreadable here `agent_sign_in` (renewed in the app's Connect; SPEC R-3.4.36), and a claim that would change nothing in the file (no statuses, and the claimant already assigned or a person without a handle) `claim_refused` with reason `unconfirmable` (SPEC R-3.4.30; confirmed 2026-12-08) |
| `release_task` | `id` | releases this session's claim: the claim status removed, the assignee the claim added taken off; another holder's is `claim_refused` |
| `complete_task` | `id`, `date?`, `outcome?`, `option?`, `force?` | handles recurrence; an agent completes only an open task it holds (any instance of it; each subtask held itself), once it is ready: before its start, else its due, it is `claim_refused` with reason `not_ready`, and then, not held by it, `not_claimed` with `hold` (`{by, instance, since, stale}`, or `null` when nobody holds it); `force` overrides both (SPEC R-3.3.79; docs/decisions/2026-12-07-an-agent-completes-only-a-task-it-has-claimed.md; `force` and the not-ready completion confirmed 2026-12-08); a done task takes an `outcome` without a claim; writes the instant in UTC (`@done(…Z)`), or `date` when given; `outcome` (one line) is written under the task as `Outcome: …` in the same change, replacing one it has (SPEC R-3.1.71, R-3.3.80); `option` (a direct subtask's number from 1, or its label or title) is ticked in the same change and the other direct subtasks not cancelled already are cancelled (confirmed 2026-12-08), and in a procedure's run the chosen branch's steps are added after the task (SPEC R-3.1.79, R-3.3.103) |
| `add_comment` | `id`, `text` | a comment by the caller: a bullet of the task's `Comments:` list (made when missing), `- <YYYY-MM-DD HH:MM> agent:<name>: <text>`, the time now in the vault's zone; several lines kept; a blank text or other markdown (a task, heading, table, quote, rule, code block) is `invalid_input` (SPEC R-3.1.89, R-3.3.123) |
| `edit_comment` | `id`, `index`, `text`, `expected?` | changes the caller's own comment `index` (from 0, in `get_task`'s `comments`), its time and author kept; another's is `not_permitted`, one no longer saying `expected` is `conflict`, no such comment `not_found` (SPEC R-3.3.123) |
| `delete_comment` | `id`, `index`, `expected?` | deletes the caller's own comment, checked as `edit_comment` checks it; the `Comments:` line goes with the last comment (SPEC R-3.3.123) |
| `list_procedures` | `project?` | read-only: `{procedures: [{path, title, project, inputs}]}`, every procedure, or a project's own first, then the vault-wide ones (SPEC R-3.3.103) |
| `start_procedure` | `procedure`, `inputs?` (name → value), `note?`, `heading?`, `project?`, `title?` | starts a run: one task linked to the procedure with `@procedure(<path>)`, its inputs as `Inputs:` lines, the main path's steps as subtasks filled in, each with a new id, the steps after a decision `@blocked-by` it; default target the procedure's project's note, else the inbox; returns `task_id` (SPEC R-3.1.78, R-3.3.103) |
| `move_task` | `id`, `note`, `under?` | moves the line and its subtree |
| `search` | `query`, `kind?: notes\|tasks\|files\|all`, `limit?` (20) | ranked full text over notes, tasks and PDF pages (SPEC R-3.2.29, R-3.2.48, R-3.3.76): `{hits, total, words, filter}`, each hit `{kind, vault, path, line, title, snippet, highlights, score, task, page, more_pages}`, best first, one hit per PDF at its best page; PDFs still being read are missing; PDF text only through the local `allmend mcp`, not allmend-server, which reads no PDF yet (confirmed 2026-12-08); query terms in `query` filter; read-only |
| `read_note` | `path` or `id` | returns markdown and the rev |
| `write_note` | `path`, `content`, `expected_rev?` | full replace; rejected on rev mismatch; marked destructive |
| `edit_note` | `path`, `edits: [{find, replace}]`, `expected_rev?` | targeted edits, preferred over `write_note`; marked destructive |
| `append_to_note` | `path`, `content`, `heading?` | append, optionally under a heading |
| `move_path` | `from`, `to`, `expected_rev?` | moves or renames a note, a file that is not a note, or a folder to the full path `to` (a note keeps `.md`); links rewritten, project keys kept, missing folders made (no folder tool); a taken `to` is `conflict`, never overwritten; the views and attachments folders (and a folder holding one) are `invalid_input`, what is in them moves; `expected_rev` for a note; returns `{from, path, changes}`; marked destructive (SPEC R-3.3.124; assumed 2026-12-08) |
| `delete_path` | `path`, `recursive?`, `redirect_to?`, `expected_rev?` | deletes a note, file or folder through history (`undo` brings it back); a folder that holds anything needs `recursive`; `redirect_to` (notes) first points every link to the note at another note, checked, so merging notes breaks no link; the views and attachments folders (and a folder holding one) are `invalid_input`; a failed delete changes nothing (what was written is undone); returns `{path, changes}`; marked destructive (SPEC R-3.3.125; assumed 2026-12-08) |
| `add_attachment` | `note?` or `task?` (one of them, else `invalid_input`), `file_name`, `content_base64`, `heading?` (with `note` only) | copies a file (at most 5 MiB; not a `.md` file, which is a note) into `attachments/` at the note's folder path (`attachments/Work/` for a note in `Work/`; for `task`, the task's note's) and, with `note`, appends its `![[…]]` link to the note; with `task`, puts the link in the task's `Context:` list (made when missing, kept once), as the app's "Attach file" does; a task id that names no task is `not_found`, refused before the file is written; returns `path`, `link` and the changes (SPEC R-3.3.49, R-3.6.39) |
| `list_attachments` | `note?` | files that are not notes: path, size, linking notes; never the bytes |
| `get_backlinks` | `path` or `task id` | |
| `get_graph` | `centre?` (path or note id), `depth?` (1–3), `max_nodes?`, `tasks?`, `folder?`, `tag?` | read-only: the link graph, bounded: a note's neighbourhood, or an overview clustered by sub-folder above `max_nodes` (default 2,000); `{nodes, edges, truncated, clustered, matched}` (SPEC R-3.2.37, R-3.3.107) |
| `vault_stats` | `kind` (`notes`, `tasks`, `actors`, `agents`, `orphans`, `broken`, `hubs`, `untouched`), `days?`, `project?`, `actor?`, `tag?`, `same_work?`, `by?` (`agent`, `model`, `client`), `model?`, `limit?`, `cursor?`, `months?` | read-only: counts from the index and history's daily buckets, or a page of a note-health list continued with its `next`; `agents`: each agent's track record, every rate with `n` and its interval, a row per agent, per agent and model, or per agent, model and client version with `by`, only one model's work with `model` (SPEC R-3.2.47), an agent may read its own and every other agent's (§Q6 (a), confirmed 2026-12-08; SPEC R-3.3.109); out-of-range values are `invalid_input` with `data.field` (SPEC R-3.2.36 to R-3.2.39, R-3.2.42 to R-3.2.45, R-3.3.107, R-3.3.109) |
| `agenda` | `from`, `to` | due, start and reminder items by day |
| `recent_changes` | `since?`, `actor?` | lets agents see what changed |
| `note_history` | `path`, `limit?` (50) | read-only: a note's versions, newest first, as far as history keeps them, across renames, one entry per author's sitting (SPEC R-3.10.41) |
| `read_version` | `path`, `change` | read-only: a version's `text`, `rev` and `compare` (the lines from it to the text now); `unavailable` once history no longer has it |
| `deleted_notes` | `since?` | read-only: the notes deleted within the history retention, with the `change` that restores each |
| `list_people` | | read-only: whom tasks can be assigned to, people and agents: `handle` (use it exactly in `@assign(…)`), `name`, `kind`, `sources`, `role`, `former`, `open_tasks`; no tool writes the list (SPEC R-3.3.106, R-3.10.45) |
| `lint` | | read-only: `allmend lint`'s `diagnostics` and `problems`, the number of errors and warnings (info does not count); the diagnostics include `sync-conflict-copy` (a file sync tool's conflict copy) and `git-conflict-markers`, which an agent leaves for a person to resolve in the app, and `possible-sync-conflict-copy` (a note that may be a OneDrive conflict copy, or an ordinary note), which an agent also leaves alone, never merging or deleting it, and `git-tracks-local-state` (git tracks this computer's state in `.allmend/local`), whose one-time fix an agent tells the person and does not run (SPEC R-3.1.86, R-3.1.87, R-3.3.40, R-3.3.122) |
| `restore_version` | `path`, `change`, `expected_rev?` | writes a version back as a new change (undoable); `expected_rev` needed while the note exists; a deleted note whose path is taken comes back as `<name> (restored YYYY-MM-DD).md`; only over the agent's own changes (`not_permitted`); marked destructive (SPEC R-3.10.42) |
| `undo` | `changes?` or `since?` (with `until?`, `actor?`, `actor_kind?`), `dry_run?` | undoes changes newest first: what is clean is undone, the rest listed in `skipped` with its reason and left, never written with a conflict; `dry_run` reports only; an agent undoes only its own changes (`not_permitted`); marked destructive (SPEC R-3.10.42) |

Resources: `vault://<vault>/<path>` for notes, plus `vault://<vault>/AGENTS.md`, and
`allmend://guide`, the full agent guide. The server's `instructions` are the guide's essentials
and point at that resource.

Prompts (optional): `daily-review`, `weekly-review`, `triage-inbox`, `work-on-task {id}` (SPEC R-3.3.91).
`triage-inbox` proposes existing projects only; a new one is made, once the person agrees, before
the task is given it (docs/proposals/open-vaults-and-unknown-projects.md §Q7).

### Write rules

- Tools never drop unknown tokens or reformat lines they did not change.
- On `expected_rev` mismatch the tool returns the current rev and content, so the agent
  can retry against them.
- A viewer-role token gets the read tools only.
- Only `write_note`, `edit_note`, `restore_version` and `undo` carry `destructiveHint: true` (they
  can replace or delete a note's text), so clients may ask before those calls; the read tools
  carry `readOnlyHint: true`.
- An agent undoes and restores only its own changes (version-history §Q-a 6 (a), SPEC R-3.10.42):
  it reads everyone's history, but `undo` and `restore_version` refuse another actor's change with
  `not_permitted`, nothing written. The same holds for `allmend undo` and `allmend note restore`
  with `--as agent:<name>`.

## CLI

```
allmend init [path] [--locale <tag>]    # create a vault, AGENTS.md and the starter templates (SPEC R-3.3.3)
allmend init [path] --no-templates      # the same without the starter templates: no templates folder (SPEC R-3.3.56)
allmend init [path] --git [--dry-run]   # also (or, on a vault that exists, only) set git's merge to allmend for this clone (SPEC R-3.3.120)
allmend merge-driver %O %A %B %P        # git's merge driver for notes: never stops, keeps clashes in a callout (SPEC R-3.3.119)
allmend clone <server>/<vault> [path]   # local folder that syncs
allmend sync | allmend watch [--as actor] # one-shot or continuous sync, plus the file watcher
allmend add "Call Bob tomorrow 3pm #work p1"   # natural-language capture (#work: the project; a typed @project(key) must name one that exists, else refused, exit 1)
allmend add --gui                       # quick capture in the desktop app, started if not running (a desktop shortcut for Wayland)
allmend project new <name> [--key K] [--in F]   # a project folder <F>/<name>/ (default: the vault's root) with its index.md
allmend project mark <folder>           # makes a folder a project (writes type: project, creates index.md)
allmend project unmark <folder>         # removes the marker; the note stays
allmend project status <project> <active|paused|done|archived> [--complete-open]   # done and archived leave the task lists
allmend ls [query] [--json]             # query tasks (assignees as assign: terms, a parent's subtasks 1/3, a subtask's parent)
allmend show <id> | allmend done <id> [--outcome "…"] | allmend edit <id> --due 2026-12-01 --status Blocked --p high   # show lists each blocker's outcome, ticked options and notes, and the task's comments numbered from 1, and one attached: line per attached file, then per attached note
allmend comment <id> "<text>" [--as agent:claude] | --edit <n> "<text>" | --delete <n> [--expected "<text as read>"]   # a comment under the task; edit or delete only your own (SPEC R-3.3.123)
allmend add|done|edit … --as agent:claude [--instance laptop-1]   # the write recorded as the agent (SPEC R-3.3.92)
allmend claim <id> --as agent:claude [--instance laptop-1] [--force]   # the conditional claim (exit 7: refused, with who holds it, or not ready yet, with when; 6: the server can't confirm it)
allmend release <id> [--as agent:claude --instance laptop-1]           # a person releases any claim, an agent only its own
allmend next --for agent:claude [--claim]   # the next claimable task, by Today's order (priority, then due date); for an agent only a ready one (from its start, else its due)
allmend edit <id> --project <key or name> | --set project=<key or name>   # the project must exist (allmend project new), else refused, exit 1, nothing written
allmend edit <id> --blocked-by <other id> | --unblock <other id>   # @blocked-by; show lists "blocked by" and "blocks"
allmend edit <id> --context <link> | --uncontext <link or text> | --context-text "<summary>"   # the task's Context: list (SPEC R-3.3.90)
allmend search <text> [--kind notes|tasks|files|all] [--limit N] [--json]   # ranked, with snippets; a PDF hit: file <path> p.<page>
allmend index status | allmend index rebuild [--pdfs]   # the device's search index (.allmend/local/search/), PDFs read
allmend index update [--retry]   # read the vault's PDFs now, to the end (SPEC R-3.2.48)
allmend lint [--fix]                    # --fix also moves single-note projects into <Name>/index.md beside them; lists sync tools' conflict copies and git markers
allmend attach <file> --note <note> [--heading <h>]   # copy a file into attachments/<the note's folder>/ and link it from the note
allmend attach <file> --task <id>       # the same, its link in the task's Context: list, as MCP's add_attachment with task (SPEC R-3.3.68)
allmend attachments [--note <note>]     # files that are not notes, with the notes linking to them
allmend note new <title> [--folder F] [--template T]   # a note titled <title> (file name made portable); from template T (SPEC R-3.3.69)
allmend templates [--json]              # the templates: the notes in the templates folder, by title
allmend templates add-starter [--locale <tag>]  # add the starter templates the vault lacks (SPEC R-3.3.121)
allmend procedures [--project P] [--json]   # the procedures (notes marked type: procedure), with project and inputs (SPEC R-3.3.102)
allmend stats [kind] [--days N] [--project KEY] [--actor A] [--tag T] [--all-work] [--by agent|model|client] [--limit N] [--cursor C] [--months N] [--json]   # notes, tasks, actors, agents, or a health list: orphans, broken, hubs, untouched; no kind: notes and tasks (SPEC R-3.3.108, R-3.3.110, R-3.3.114)
allmend … --as agent:claude --model claude-opus-4-5   # the model the agent is, recorded on its writes; or ALLMEND_MODEL; the flag first (SPEC R-3.3.113)
allmend graph [--centre PATH|ID] [--depth N] [--max-nodes N] [--tasks] [--folder F] [--tag T] [--json]       # a note's neighbourhood or a clustered overview; text: nodes, then edges `a -> b (n)`
allmend people [--json]                 # whom tasks can be assigned to: collaborators or members, agents, handles in use (SPEC R-3.3.105)
allmend people add <name> [--handle h] [--as agent:claude]   # a local vault's collaborator in .allmend/members.json; rename <handle> <name>, remove <handle>; exit 2 in a synced vault
allmend run <procedure> [--set name=value]… [--note N] [--heading H] [--project P] [--title T] [--as agent:claude]   # start a run: the steps as tasks, inputs filled in
allmend done <id> --option <n|label>    # decide: tick the option, cancel the others and complete; a run adds the chosen branch (SPEC R-3.1.79)
allmend done <id> --as agent:claude [--force]   # an agent completes only a task it has claimed, once it is ready, from its start, else its due (exit 7: naming when, or who holds it with "claim it first (allmend claim <id> --as agent:claude)"; SPEC R-3.3.79)
allmend procedure mark|unmark <note>    # write or remove type: procedure
allmend note show <note> [--json]       # its text; --json adds the rev for --if-rev (<note>: path, file name or title)
allmend note write <note> --if-rev <rev> [--file F] --as agent:claude   # replace the text (stdin); refused if it changed since
allmend note append <note> [text] [--heading H]   # append (stdin without text); a missing note is created only when <note> is a vault path ending in .md
allmend note edit <note> --replace "<old>" --with "<new>" [--if-rev <rev>]   # edit_note: the old text must occur once
allmend note rename <note> <name> | allmend note move <note> <folder>   # links rewritten, as in the app
allmend note delete <note> [--redirect <note>]  # through history: allmend undo <change> brings it back; --redirect points its links at another note first (SPEC R-3.3.126)
allmend note history <note> [--limit N] # its versions, newest first, one entry per sitting (SPEC R-3.3.101)
allmend note show <note> --at <change>  # a version's text
allmend note restore <note> --to <change> [--if-rev <rev>] [--as agent:claude]   # a version back, as a new change; a deleted note too
allmend note deleted [--since <time>]   # notes deleted within the history retention
allmend history [--actor A] [--since T] [--path P] | allmend history compact   # the change log; retention now
allmend undo <change> [--as agent:claude]   # one change (an agent: its own only)
allmend undo --since <time> [--actor <actor|people|agents|devices|apps>] [--until T] [--dry-run] [--as agent:claude]   # many, newest first; the rest listed, exit 4
allmend file add <file> [--folder F] | file rename <path> <name> | file move <path> <folder> | file delete <path>
allmend folder new <path>               # an empty folder (no file is written)
allmend folder move <folder> <path> | folder delete <folder> [--recursive]   # as move_path and delete_path (SPEC R-3.3.126)
allmend mcp [--as agent:<name>] [--instance <name>] [--read-only] [--model <model>]   # stdio MCP server (one claim instance per run unless named); --model (or ALLMEND_MODEL) until the agent calls set_model
allmend token create --name claude-laptop --role editor # agent token (needs server)
allmend help agents                     # the full guide for agents
allmend check --vault /vault --code K7Q2XM   # in a sandbox: the Connect dialog's "Check connection" (SPEC R-3.3.93)
```

`--json` on every read command, for scripting and agents.

Every `note` and `file` command but `note new`, and `add`, `done`, `edit` and `undo`, take `--as
agent:<name>` (and `--instance`), so a CLI-only or sandboxed agent's writes carry its name as an
MCP agent's do (SPEC R-3.3.92); they run the same code
as MCP's note tools and the app's notes tree (SPEC R-3.3.84 to R-3.3.86). Renaming, moving,
deleting and adding files in folders (the notes tree's file ops, SPEC R-3.10.25, R-3.10.26) have
no MCP tool yet: a follow-up. Agents that edit the files directly can move a file and rewrite its
links themselves; `allmend lint` reports the links that point nowhere.

### Sandboxes

An agent in the user's own sandbox (a container, bubblewrap, a VM) runs the same `allmend` with
only the vault mounted (decision 2026-11-29-sandboxed-agents-mean-bring-your-own-…).
`allmend check --code <code>` answers the Connect dialog's check: same vault, the agent's writes
reaching the app, the write lock shared across the mount, the files owned by the user, each ✗
with its fix (SPEC R-3.3.93; the two sides talk through `.allmend/local/probe/`). `allmend mcp`
and the CLI's agent commands note in their presence how they reach the folder (`mount`: `local`,
`fuse`, `9p`, `unknown`; SPEC R-3.3.83). A vault whose files belong to another user fails every
write with exit 3 and says to run the container as your own user (`--user "$(id -u):$(id -g)"`,
rootless Podman `--userns=keep-id`; SPEC R-3.3.94). What was measured across mounts is in
docs/spikes/2026-11-30-sandbox-mounts.md.

## The agent guide

One source in `vault-core` gives three forms (SPEC 3.3.4):

- **`AGENTS.md`**, short, in every vault: its block between `<!-- allmend:start -->` and
  `<!-- allmend:end -->` is written by `allmend init` and refreshed, as the actor `system`,
  when a newer version opens the vault; the rest of the file is the user's.
- **`allmend help agents`**, the full guide: the block's text, then every token, dates and
  times, recurrence, links, projects, the query language, the CLI commands, the MCP tools,
  and dos and don'ts.
- **MCP**: the full guide as the resource `allmend://guide`; a short version in the server's
  `instructions`.

Its "Working with people" section (version 11) says what people and agents can do together today:
assignees, blockers, claims, the decision handoff (ask with a task, options as subtasks ending
in `Other: …`; read the answer from `show` or `get_task`; give an Outcome when completing a task
others wait on), the state-vs-content rule (claim, status, assign and complete through the CLI or
MCP; title, description and notes directly), re-reading a file before writing it whole (the app
flags a write over someone's recent text, SPEC R-3.3.81), and (version 23) comments: comment on
the task as you go (MCP `add_comment`, `allmend comment`), correct or remove only your own, link a
note for a result worth its own page, and give the Outcome when you finish; an older `Log:` list is
still read as comments (SPEC R-3.3.80, R-3.3.123). Its "Working safely" section (version 18) says how an agent takes its own
changes back (`allmend undo --since <time> --as agent:<name>`, with `--dry-run` first; MCP `undo`)
and restores a version (`allmend note history`, `allmend note restore`), and that it can undo and
restore only its own changes (SPEC R-3.3.101, R-3.10.42).

`init` writes no `CLAUDE.md`: Claude Code reads `AGENTS.md` itself when there is no `CLAUDE.md`.

## Tokens

- Agent tokens are per vault (or per set of vaults), carry a role (viewer or editor),
  have a human name shown in the feed, and are revocable.
- Tokens are stored hashed on the server and never written into the vault.
