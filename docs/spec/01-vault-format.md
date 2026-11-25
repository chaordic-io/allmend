# 01 — Vault format

This is the contract between the app, the CLI, MCP and agents that edit files directly.
Parsers must be **forgiving on read** and **canonical on write**: accept reasonable
variations, and write the canonical form when the app itself changes a line.

## Layout

```
my-vault/
  .vault/
    config.toml        # synced: vault settings
    local/             # NOT synced: index.sqlite, sync state, caches
  AGENTS.md            # conventions for agents that edit files (generated, editable)
  Inbox.md             # default capture target (configurable)
  daily/2026-11-25.md  # daily notes (path template configurable)
  views/Today.md       # saved views (see 02-queries.md)
  projects/Website relaunch.md
  attachments/
```

`config.toml`:

```toml
name = "Personal"
timezone = "Europe/London"        # used for floating dates when no viewer timezone applies
inbox = "Inbox.md"
daily_note = "daily/{yyyy}-{MM}-{dd}.md"
week_start = "monday"
```

**Portable paths.** Vaults sync between Linux, macOS, Windows and mobile, so paths must
work everywhere:
- no `\ : * ? " < > |` characters;
- no trailing dots or spaces;
- no Windows reserved names (`CON`, `NUL`, …);
- no two paths that differ only in letter case;
- UTF-8, normalised to NFC;
- `/` as the separator in links and on the wire.

The app and `vault lint` enforce these rules. Sync rejects pushes that break them.
Files are UTF-8 with LF line endings. Parsers accept CRLF, but the app writes LF, so
Windows editors don't produce whole-file diffs.

**Membership, permissions and tokens are never stored in the vault.** They live on the
server. Otherwise an agent with write access could grant itself, or anyone else, access.

## Notes

- Any `.md` file is a note. Its title is the first `# H1`, or the filename if there is none.
- Optional YAML frontmatter. Reserved keys:

```yaml
---
id: n-4k2p9x          # stable note id, added by the app on first index
type: project         # project | area | person | ... (free-form; "project" is special in the UI)
status: active        # for projects: active | paused | done | archived
tags: [work]
---
```

- The `id` lets us follow renames: if a file moves outside the app (an agent running
  `mv`), the indexer matches it by `id` and rewrites links to it.

## Tasks

A task is a markdown list item with a checkbox:

```markdown
- [ ] Draft copy for [[Landing page]] #writing @due(2026-11-28) @p(1) @id(t-8f2k)
```

### Status

| Marker | Status |
|--------|--------|
| `[ ]` | open |
| `[x]` (or `[X]`) | done |
| `[-]` | cancelled |

### Metadata tokens

Tokens are `@key(value)`, or `@key` on its own for flags. They may appear anywhere on
the line. The canonical position is at the end, in the order below. The task **title**
is the line text with tokens removed. Tags (`#tag`) and links (`[[...]]`) stay in the title.

| Token | Meaning | Example |
|-------|---------|---------|
| `@start(date)` | not actionable before this date (hidden from Today until then) | `@start(2026-12-01)` |
| `@due(date)` | due date, optionally with a time | `@due(2026-11-28)`, `@due(2026-11-28T15:00)` |
| `@remind(datetime)` | reminder, one or more allowed | `@remind(2026-11-28T09:00)` |
| `@every(rule)` | recurrence (see below) | `@every(monday)`, `@every(2w)`, `@every(month on 1)` |
| `@p(1-4)` | priority, 1 highest; no token means none | `@p(1)` |
| `@est(duration)` | estimate | `@est(30m)`, `@est(2h)` |
| `@assign(handle)` | assignee in shared vaults, repeatable | `@assign(sam)` |
| `@project(key)` | explicit project membership (see Projects) | `@project(website)` |
| `@done(date)` | completion date, written on completion | `@done(2026-11-25)` |
| `@cancelled(date)` | cancellation date | |
| `@prev(id)` | previous instance of a recurring task | `@prev(t-3m9a)` |
| `@id(id)` | stable task id | `@id(t-8f2k)` |

Unknown `@key(value)` tokens are preserved and indexed as custom fields, so they can be queried.

### Dates and times

- ISO 8601: `YYYY-MM-DD` or `YYYY-MM-DDTHH:MM`.
- Times are **floating** (no zone): they are read in the viewer's local timezone,
  falling back to the vault timezone for server-side work such as reminders.
  An explicit offset (`2026-11-28T15:00+01:00`) is allowed for fixed-instant events.

### IDs

- Format: `t-` followed by 4–8 lowercase base32 characters, unique within the vault.
- The app adds `@id` lazily: when a task is first touched by the app, MCP or sync, or is
  linked to. Tasks typed by hand or by agents may have none, and that is valid.
- In rendered view the `@id` token is hidden.
- If two tasks share an id (from a copy-paste, say), the indexer keeps it on the first
  in path order and gives the second a new one.

### Structure

```markdown
- [ ] Plan offsite @due(2026-12-10) @id(t-a1b2)
  Budget is ~£2k, see [[Offsite 2026]].      ← description (indented non-list lines)
  - [ ] Book venue @id(t-c3d4)                ← subtask
  - [ ] Send invites
```

- Indented checkbox items are subtasks. Indented plain lines and paragraphs are the
  task's description.
- **Location vs. project:** every task is a line in some note (its *location*).
  Which project it belongs to is a separate question, answered by the rules under
  [Projects](#projects).

### Recurrence

`@every` rules: `day`, `weekday`, `<weekday>[,<weekday>…]`, `Nd`/`Nw`/`Nm`/`Ny`,
`month on <day>`, `year on <MM-DD>`. The suffix `!` means "from the completion date"
rather than "from the due date" (`@every(2w!)`).

On completion:

1. The line is marked done: `- [x] Weekly sync @every(monday) @done(2026-11-24) @id(t-3m9a)`
2. The next instance is inserted **directly above** it, with a new id and a `@prev` link:
   `- [ ] Weekly sync @every(monday) @due(2026-12-01) @id(t-7xq2) @prev(t-3m9a)`

**Idempotency rule:** a done task with `@every` and no task anywhere in the vault
pointing at it with `@prev(...)` gets its next instance generated by the indexer. This
covers agents that only change `[ ]` to `[x]`. If two devices both generate an
instance, sync de-duplicates on `@prev` (see 04-sync.md).

## Projects

A vault is a **workspace** and the sharing boundary ("Personal", "Acme client"). It is
not a project. A project is a note:

```yaml
---
id: n-4k2p9x
type: project
key: website          # short, unique within the vault; used by @project(...)
status: active        # active | paused | done | archived
---
# Website relaunch

## Tasks              ← default location for tasks created "into" this project
- [ ] Pick a CMS @id(t-1a2b)

## Design             ← headings act as sections (like Todoist sections)
- [ ] Moodboard @id(t-3c4d)
```

- **Single-file project:** any note with `type: project`.
- **Folder project:** a folder whose `index.md` has `type: project`. Every note inside
  the folder (meeting notes, specs, …) is part of the project, and so are their tasks.
- **Sub-projects:** a project folder can contain project folders. A task belongs to the
  nearest one, and parent projects roll up their children's tasks in their views.

### Which project a task belongs to

These rules are evaluated in order, and the first match wins:

1. An explicit **`@project(key)`** token on the task.
2. The task's **location**: it is inside a project note, or in any note within a project folder.
3. Otherwise **no project**. The task appears in **Inbox** until it is triaged.

Subtasks inherit their parent task's project.

Linking to a project (`[[Website relaunch]]`) does **not** make a task part of it.
Mentioning something is not the same as belonging to it, so membership is explicit.

### Tasks created on their own

Tasks created from the task UI, quick capture, the CLI or MCP without a note always
get a location chosen by these rules, so the user never has to pick a file:

| Created with | Written to |
|--------------|------------|
| no project | `Inbox.md` (the configured inbox) |
| a project | that project's note, under its `## Tasks` heading (created if missing; the heading name can be changed with frontmatter `tasks_heading`) |
| a project and a section | under that heading in the project note |

### Triage: assigning a project to an existing task

What happens depends on where the task lives:

- **Task in the inbox file** → the line is **moved** into the project note, so the
  inbox file empties as you triage.
- **Task in a content note** (a daily note, meeting notes) → the line **stays where it
  is**, keeping its context, and gets an `@project(key)` token.
- **Changing project** on a task that has a token rewrites the token. On a task whose
  project comes from its location, it adds a token rather than moving the line, unless
  the user picks "move to project".

### Keys and renames

`key` is what agents and people type. If it is missing, the app generates one from the
title. Changing a project's `key` rewrites every `@project(old)` in the vault, the same
way note renames rewrite links. `@project(...)` resolves only within its own vault.

## Links

| Syntax | Target |
|--------|--------|
| `[[Note title]]` or `[[path/to/note]]` | a note, matched by path, then filename, then title |
| `[[Note#Heading]]` | a heading |
| `[[@t-8f2k]]` | a task, by id |
| `![[image.png]]` | an embed |
| `[text](relative/path.md)` | a standard markdown link, also indexed |

Backlinks are computed both ways: a note shows the tasks and notes linking to it, and a
task shows the notes linking to `[[@its-id]]`.

## Daily notes

A daily note is a normal note at the configured path. The app can add a
`## Completed` section listing tasks finished that day, as links. This is opt-in per
vault, because it writes to files.

## AGENTS.md

Generated on `vault init` and kept in the vault root. It is a short, agent-oriented
summary of this spec: task syntax, the "don't remove `@id`" rule, recurrence behaviour,
where to capture, and the `vault lint` command. Users may edit it, and the app never
overwrites it without asking.

## Validation

`vault lint` reports: malformed tokens, invalid dates, duplicate ids, broken links, and
recurring tasks missing their next instance. `vault lint --fix` writes canonical forms.
