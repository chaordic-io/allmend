# 01 — Vault format

This is the contract between the app, the CLI, MCP and agents that edit files directly.
Parsers must be **forgiving on read** and **canonical on write**: accept reasonable
variations, and write the canonical form when the app itself changes a line.

## Layout

```
my-vault/
  .allmend/
    config.toml        # synced: vault settings
    members.json       # synced, local-only vaults: the collaborators tasks can be assigned to (SPEC R-3.1.82)
    .gitignore         # `/local/`: git leaves this computer's state alone (SPEC R-3.3.117)
    local/             # NOT synced: index.sqlite, sync state, caches, the write lock (SPEC R-3.3.7),
                       # search/ (the search index, R-3.2.29), extract/v1/ (PDF text by content hash, R-3.2.48),
                       # device.json (whose state this is, its machine and computer names, R-3.3.115, R-3.3.116),
                       # sync-notice.json (the sync-tool notice each device dismissed, R-3.6.141)
  .gitattributes       # optional: `*.md merge=allmend` after `allmend init --git` (SPEC R-3.3.120)
  AGENTS.md            # conventions for agents (its marked block is kept current; the rest is yours)
  Inbox.md             # default capture target (configurable)
  daily/2026-11-25.md  # daily notes (path template configurable)
  views/Today.md       # saved views (see 02-queries.md)
  templates/Meeting.md # templates: notes whose tasks are not tasks (configurable; SPEC R-3.1.75)
  Bookmarks.md         # the bookmarks: one link per list item (configurable; SPEC R-3.3.99)
  projects/Website relaunch/index.md   # a project: a folder whose index.md says type: project
  attachments/
```

`config.toml`:

```toml
name = "Personal"
timezone = "Europe/London"        # the zone times are read in when no viewer zone applies (MCP, the server); new vaults get "UTC"
inbox = "Inbox.md"
daily_note = "daily/{yyyy}-{MM}-{dd}.md"   # where a day's note is: {yyyy}, {MM}, {dd} (SPEC R-3.1.74)
week_start = "monday"
attachments = "attachments"        # the folder added files go into
templates = "templates"            # optional: the folder whose notes are templates (default "templates"; SPEC R-3.1.75)
daily_template = "templates/Daily.md"   # optional: the template a new daily note is made from (SPEC R-3.3.98)
bookmarks = "Bookmarks.md"         # optional: the note holding the bookmarks (default "Bookmarks.md"; SPEC R-3.3.99)
statuses = ["In progress", "Blocked", "Waiting"]   # the in-between task statuses, in menu order (this is the default when the key is missing)
claim_status = "In progress"       # optional: the status a claim sets (default: the first of statuses; SPEC R-3.3.79)
claim_stale_minutes = 120          # optional: a claimed task unchanged this long is shown stale (default 120)
overwrite_minutes = 10             # optional: how recent a change must be for an outside write over it to be flagged (default 10; 0: never; SPEC R-3.3.81)
history_days = 90                  # optional: how many days history keeps every change before keeping one version per day (default 30; SPEC R-3.3.12, R-3.3.100)

[agents.claude]                    # optional, per local agent name (agent:claude)
claim = "unassigned"               # which tasks it may claim: "assigned" (the default) or "unassigned" (also tasks nobody is assigned to)
label = "Claude"                   # optional: its display name in the app (default: the name)
color = "teal"                     # optional: its colour in the app, one of twelve names (default: generated from the name)
```

An agent's `label` is one line of 1 to 64 characters, with no spaces around it and no control
characters. Its `color` is one of `red`, `orange`, `amber`, `lime`, `green`, `teal`, `cyan`,
`blue`, `indigo`, `violet`, `purple`, `pink`; without one, the colour is the one at the index the
first four bytes of the SHA-256 of the name (big-endian) give modulo 12, in that order, so every
device shows the same. A `label` or `color` that breaks these rules is ignored (the agent shows
its name and its generated colour) and kept in the file; unlike a bad `claim`, it doesn't make
the config invalid (SPEC R-3.3.88; confirmed 2026-12-08).

`claim_status` must name one of `statuses` (case aside) and `claim_stale_minutes` be a whole
number of 1 or more (SPEC R-3.3.79); `overwrite_minutes` a whole number from 0 to 1440
(SPEC R-3.3.81; the default of 10 confirmed 2026-12-08); `history_days` a whole number
from 30 to 3650 (SPEC R-3.3.100; the range confirmed 2026-12-08).
The claim status is the first of `statuses` unless `claim_status` names another, and with `statuses = []` a claim only assigns (SPEC R-3.3.79; confirmed 2026-12-08). In a shared vault the server reads no mode from this file: an agent
token claims in the default `assigned` mode until tokens carry a mode (SPEC R-3.13.8).

**Portable paths.** Vaults sync between Linux, macOS, Windows and mobile, so paths must
work everywhere:
- no `\ : * ? " < > |` characters;
- no trailing dots or spaces;
- no Windows reserved names (`CON`, `NUL`, …);
- no two paths that differ only in letter case;
- UTF-8, normalised to NFC;
- `/` as the separator in links and on the wire.

The app and `allmend lint` enforce these rules. Sync rejects pushes that break them.
Files are UTF-8 with LF line endings. Parsers accept CRLF and CR, and an edit keeps each line's
own ending, so a note a Windows editor saved with CRLF gets no whole-file diff; lines the app adds
end in the note's dominant ending: CRLF in a note whose lines mostly end in CRLF, else LF (SPEC
R-3.1.4).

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
- **Tables** are GitHub Flavored Markdown pipe tables, nothing of our own (SPEC R-3.1.69): a
  header row, a delimiter row (`---`, `:---` left, `---:` right, `:---:` centre) and body rows;
  outer pipes optional; `\|` puts a pipe in a cell (in a code span too); inline markup, links and
  tags work in cells. The app draws them as grids and changes them only through the core's table
  ops, which rewrite only the lines they change; columns are padded to line up only by an op that
  rewrites every line anyway (a column op, "Tidy columns", a new table), and a cell's `|` is
  written `\|` (SPEC R-3.1.69).

```markdown
| Option | Cost | Notes            |
|:-------|-----:|------------------|
| A      |  3 € | see [[Offsite]]  |
| B      | 5 \| 6 € | `a\|b` in code |
```

- **A table never holds a task:** a row is not a list item, so `| - [ ] x |` is text in a cell.
  A task goes on a list line of its own, above or below the table (a list line right after the
  table ends it).
- **Formulas** are TeX between dollars: `$e^{i\pi} + 1 = 0$` in a line, and `$$ … $$` as display
  math (alone on its lines, the app draws it as a centred block). A `$` opens a formula only when no
  space follows it, closes one only when no space comes before it, and a closing `$` followed by a
  digit is no formula, so prices stay text: `$5 and $10`, `$20–$30`. `\$` is a dollar. Nothing in a
  formula is a link or tag, as in a code span (SPEC R-3.1.73, R-3.1.8).

```markdown
The area is $\pi r^2$; a ticket costs $20–$30.

$$
\int_0^1 x^2\,dx = \frac{1}{3}
$$
```

- **Stats blocks** show numbers about the vault in a note, as `query` blocks show tasks: a fenced
  block whose info string's first word is `stats`, holding `key: value` lines: `show:` (`notes`,
  `tasks`, the default, or `actors`), `days:` (the window, a whole number), `project:` (with
  `tasks`) and `actor:` (with `actors`). Any other line is an error the app shows; nothing is
  guessed. The app draws the block read-only (SPEC R-3.1.85; 02-queries.md "Insights";
  confirmed 2026-12-08).

````markdown
```stats
show: tasks
project: website
days: 28
```
````

## Tasks

A task is a markdown list item with a checkbox. The `@key(value)` token syntax below is a published format that agents and other tools will depend on
(docs/decisions/2026-11-25-task-token-syntax-and-recurrence-completion.md):

```markdown
- [ ] Draft copy for [[Landing page]] #writing @status(In progress) @due(2026-11-28) @p(high) @id(t-8f2k)
```

### Status

| Marker | Status |
|--------|--------|
| `[ ]` | open |
| `[x]` (or `[X]`) | done |
| `[-]` | cancelled |

The checkbox holds the ends. The states in between (by default In progress, Blocked and Waiting,
renameable in `config.toml` `statuses`) are the token `@status(<name>)` on an open task: `- [ ] Book
venue @status(Waiting)`. Ticking a task in the app, the CLI or MCP clears its `@status`; a status
the config does not define is kept as written and shown as written (lint warns `unknown-status`);
one left on a done or cancelled task is kept and ignored (lint: information) (SPEC R-3.1.65,
R-3.1.66; docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md).

### Metadata tokens

Tokens are `@key(value)`, or `@key` on its own for flags. They may appear anywhere on
the line. The canonical position is at the end, in the order below. The task **title**
is the line text with tokens removed. Tags (`#tag`) and links (`[[...]]`) stay in the title.

| Token | Meaning | Example |
|-------|---------|---------|
| `@status(name)` | an in-between status of an open task, one of `config.toml` `statuses` | `@status(Blocked)` |
| `@start(date)` | not actionable before this date (hidden from Today until then); an agent claims, is offered by `next` and completes a task only from its start, else its due (SPEC R-3.3.79) | `@start(2026-12-01)` |
| `@due(date)` | due date, optionally with a time | `@due(2026-11-28)`, `@due(2026-11-28T15:00)` |
| `@remind(datetime)` | reminder, one or more allowed | `@remind(2026-11-28T09:00)` |
| `@every(rule)` | recurrence (see below) | `@every(monday)`, `@every(2w)`, `@every(month on 1)` |
| `@p(high\|medium\|low)` | priority; no token means none | `@p(high)` |
| `@est(duration)` | estimate | `@est(30m)`, `@est(2h)` |
| `@assign(handle)` | assignee, a person or an agent (`agent:<name>`), repeatable; any value the format takes, the vault's people listed in [Members](#members) | `@assign(sam)`, `@assign(agent:claude)` |
| `@blocked-by(id)` | waits on the task with that `@id`, repeatable; while one of them is open the task counts as blocked, which is never written as a status (SPEC R-3.1.70, R-3.2.34) | `@blocked-by(t-8f2k)` |
| `@project(key)` | explicit project membership (see Projects) | `@project(website)` |
| `@done(date)` | when it was completed: the app, CLI and MCP write the instant in UTC; a date alone (by hand, by an agent) reads as that day | `@done(2026-11-25T16:52Z)`, `@done(2026-11-25)` |
| `@cancelled(date)` | when it was cancelled, as `@done` | `@cancelled(2026-11-25T16:52Z)` |
| `@prev(id)` | previous instance of a recurring task | `@prev(t-3m9a)` |
| `@id(id)` | stable task id | `@id(t-8f2k)` |

Unknown `@key(value)` tokens are preserved and indexed as custom fields, so they can be queried.

### Dates and times

- ISO 8601: `YYYY-MM-DD`, `YYYY-MM-DDTHH:MMZ`, `YYYY-MM-DDTHH:MM±HH:MM` or `YYYY-MM-DDTHH:MM`.
- Dates without a time are **floating**: the same calendar day in every zone.
- Times are **stored in UTC** (`2026-11-28T14:00Z`): the app, CLI and MCP take times in the
  caller's zone and write them with `Z`. They are shown, and fall on days, in the viewer's zone
  (the device's in the app, the system's in the CLI, the vault `timezone` for MCP and the server),
  so they follow a change of zone, as in a calendar. A time with an offset
  (`2026-11-28T15:00+01:00`) is the same kind of instant and stays as written.
- A time **without a zone** (`2026-11-28T15:00`, typed by hand or by an agent editing the file) is
  floating wall-clock time, shown as written everywhere; `allmend lint` notes it as information
  (`floating-time`) and nothing rewrites it.
- A recurring task's next instance keeps the local time of day of its times in the completer's
  zone, across changes to and from summer time (SPEC R-3.1.62, `docs/decisions/2026-11-27-task-times-are-stored-in-utc-and-shown-in-the-viewer-s-zone.md`).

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
  task's description. Its **prose** is the description outside the blocks below (the Outcome,
  the `Context:` and `Comments:` lists, an older `Log:` list, a run's `Inputs:`): what the task
  details' description box shows and edits; replacing it keeps those blocks as written (SPEC
  R-3.1.61).
- **Outcome:** a description line that starts with `Outcome:` is the task's answer, written
  when a task others wait on is completed (the decision handoff, SPEC R-3.1.71):

  ```markdown
  - [x] Which CMS should we use? @assign(sam) @done(2026-11-29T10:40Z) @id(t-cms0)
    We need one before the agency starts.
    Outcome: Sanity, the agency knows it; see [[CMS comparison]]
    - [ ] Contentful
    - [x] Sanity
    - [ ] Other: …
  ```

  The marker is always the English word `Outcome:`, case-sensitive, after the task's content
  indentation and at most three more spaces; the first such line outside a code block counts,
  and the Outcome is the rest of that line, trimmed. It is ordinary description text, so any
  editor shows it and every parse writes it back unchanged. Allmend writes it as one line,
  after the description lines above the first subtask (directly under the task line when there
  are none), at the description's indentation, after a blank line when the line above is a
  table row or a quote so that it never joins them, and with a blank line after it when a
  line outside the item follows directly, so that it never takes that line in (SPEC R-3.1.71);
  an existing Outcome line is replaced from its marker on. Links in it (`[[Note]]`) are the task's links, so the note's backlinks name the
  task it answered.
- **Context:** a description line `Context:` followed by bullets one level deeper, each a link
  or a text for whoever works on the task (a summary, a note), lists the notes and tasks attached to the task for whoever works on it (SPEC R-3.1.72):

  ```markdown
  - [ ] Draft the venue shortlist @assign(agent:claude) @id(t-4k2m)
    Find three venues for 80 people near the station.
    Context:
      - [[Venue requirements]]
      - [[Budget 2027#Events]] — the events line
      - [[@t-9a1b]]
    - [ ] Check catering options
  ```

  The marker is always the English word `Context:`; a bullet that starts with a link attaches
  it (an optional ` — ` and a reason after it), any other bullet is text, given word for word
  (decision 2026-11-30-a-context-pack-is-text-and-links-the-agent-follows-the-links); the list never holds a copy of a note. Allmend writes it above `Log:`, `Comments:` and `Outcome:` and
  the first subtask, and replaces it in place, each bullet it keeps written as its line was.
- **Comments:** a description line `Comments:` followed by one bullet per comment, one level
  deeper, oldest first, each `<YYYY-MM-DD HH:MM> <author>: <text>`: the local date and time in the
  vault's zone, the author as the actor is written (`agent:claude`, `app`, `cli`, `user:<id>`), a
  colon and the text; further lines of a comment are indented under its bullet (SPEC R-3.1.89,
  confirmed 2026-12-08):

  ```markdown
  - [ ] Draft the venue shortlist @assign(agent:claude) @id(t-4k2m)
    Comments:
      - 2026-12-06 14:02 agent:claude: 5 venues found, 3 fit; see [[Venue shortlist]]
      - 2026-12-06 15:10 app: Go with Hall B.

        It is nearest to the station.
  ```

  The marker is always the English word `Comments:`. Allmend appends a comment after the last
  one, and writes a new list after the description, the `Context:` and a `Log:` list, above the
  `Outcome:` line and the first subtask, with a blank line around it where another editor would
  otherwise join it to the line above or take the line below into its last bullet. Only a
  comment's author edits or deletes it; deleting the last one removes the `Comments:` line. Links
  in a comment are the task's links. An older work log (a `Log:` line and its bullets, the agent
  guide's convention before version 23) is read as comments too; a bullet without a time and an
  author is shown as written.
- **Location vs. project:** every task is a line in some note (its *location*).
  Which project it belongs to is a separate question, answered by the rules under
  [Projects](#projects).

### Recurrence

`@every` rules: `day`, `weekday`, `<weekday>[,<weekday>…]`, `Nd`/`Nw`/`Nm`/`Ny`,
`month on <day>`, `month on last`, `month on <nth> <weekday>` (`nth` is `first`, `second`,
`third`, `fourth` or `last`: `month on first monday`, `month on last friday`), the same every
N months as `Nm on <day|last|<nth> <weekday>>` (quarterly on the last day is `3m on last`),
and `year on <MM-DD>`. The suffix `!` means "from the completion date" rather than "from the
due date" (`@every(2w!)`). A month rule's day clamps to a shorter month's last day (`month on
31` is 30 April); `last` is each month's own last day (28 or 29 February); the next date of an
`Nm on …` rule is in the month it counts from if still to come there, else N months on
(SPEC R-3.1.32 to R-3.1.34; docs/proposals/recurrence-phrases.md).

On completion:

1. The line is marked done: `- [x] Weekly sync @every(monday) @done(2026-11-24T16:52Z) @id(t-3m9a)`
2. The next instance is inserted **directly above** it, with a new id and a `@prev` link,
   counted from the local day of the completion in the completer's zone:
   `- [ ] Weekly sync @due(2026-11-30) @every(monday) @prev(t-3m9a) @id(t-7xq2)`

**Idempotency rule:** a done task with `@every` and no task anywhere in the vault
pointing at it with `@prev(...)` gets its next instance generated by the indexer. This
covers agents that only change `[ ]` to `[x]`. If two devices both generate an
instance, sync de-duplicates on `@prev` (see 04-sync.md).

## Projects

A vault is a **workspace** and the sharing boundary ("Personal", "Acme client"). It is
not a project. A project is a **folder** (SPEC R-3.1.36) whose `index.md` says `type: project`,
wherever it is; it is named after the folder. Its `index.md` holds its settings and tasks
(docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md):

```yaml
---
id: n-4k2p9x
type: project         # what makes the folder a project; "Mark as project" writes it
key: website          # short, unique within the vault; used by @project(...); else from the folder name
title: Website relaunch  # else the folder's name
status: active        # active | paused | done | archived (done and archived leave the lists)
---
# Website relaunch

## Tasks              ← default location for tasks created "into" this project
- [ ] Pick a CMS @id(t-1a2b)

## Design             ← headings act as sections (like Todoist sections)
- [ ] Moodboard @id(t-3c4d)
```

- **Project folder:** any folder whose `index.md` has `type: project`, wherever it is; no folder
  is special (there is no projects folder or setting). Every note inside the folder (meeting notes,
  specs, …) is part of the project, and so are their tasks. Folders inside it are plain folders.
  "Mark as project" on a folder in the notes tree writes the marker, creating the `index.md` when it
  is missing; "Unmark as project" removes it (SPEC R-3.10.22).
- **Status:** `status:` is `active` (also when missing), `paused` (counts as active), `done` or
  `archived`. A done or archived project, and every sub-project inside it, leaves the app's project
  lists, pickers and notes tree, and its open tasks leave Today, Upcoming and saved views; the
  Projects page's status filter and the Notes menu's "Show done and archived projects" bring it
  back into view (SPEC R-3.6.60); a query naming it (`project:birthday`), its page and search still
  find it. Nothing moves: archiving is that one line (SPEC R-3.1.67, R-3.2.31; docs/decisions/2026-11-28-done-and-archived-projects-leave-the-lists-behind-a-status-f.md).
  `allmend project status <project> done` sets it from the CLI.
- **Sub-projects:** a folder inside a project whose `index.md` has `type: project`. A task
  belongs to the nearest one, and parent projects roll up their children's tasks in their views.
- **Not projects:** a note with `type: project` that is not a folder's `index.md` (`allmend lint`
  reports it; `lint --fix` moves it to `<Name>/index.md` beside it) (docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md,
  docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md).

### Which project a task belongs to

These rules are evaluated in order, and the first match wins:

1. An explicit **`@project(key)`** token on the task.
2. The task's **location**: it is in a note within a project folder (the nearest one).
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
| a project | that project's `index.md`, at its end, or under the heading its frontmatter `tasks_heading` names (added if missing); an `index.md` not there yet is created, titled with the project (SPEC R-3.1.43) |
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
| `[[Note title]]` or `[[path/to/note]]` | a note, matched by path, then filename, then title, ignoring letter case |
| `[[Note#Heading]]` | a heading |
| `[[@t-8f2k]]` | a task, by id |
| `![[image.png]]` | an embed |
| `[[Note title\|shown text]]` | a link that shows `shown text`; the target is before the first `\|` (also `[[Note#Heading\|text]]`, `[[@t-8f2k\|text]]`) |
| `![[image.png\|alt text]]` | an embed with its alt text after `\|`; no size syntax: `![[image.png\|300]]` has the alt text `300` |
| `![[Note title]]`, `![[Note#Heading]]` | an embed of a note, or of the section under that heading |
| `[text](relative/path.md)` | a standard markdown link, also indexed |

Backlinks are computed both ways: a note shows the tasks and notes linking to it, and a
task shows the notes linking to `[[@its-id]]`.

An embed of a note alone on its line shows that note's text inside this one in the app, read-only:
the whole note without its frontmatter and title heading, or a heading's section (from below the
heading to the next heading of the same or a higher level), at most 300 lines; embeds inside it
show too, three deep, and an embed of a note already shown above it shows as a link. Inside a
sentence it is a link. Nothing is written; the file keeps `![[…]]` as typed (SPEC R-3.10.40,
R-3.6.106).

## Attachments

Any file that is not a note (and not under `.allmend/`) is an attachment: an image, a PDF, anything.

A file sync tool's conflict copy (`Plan (Sam's conflicted copy 2026-12-03).md`,
`Plan.sync-conflict-20261203-101500-ABCDEF7.md`) is no note while its original exists beside it,
and a note with git's `<<<<<<<` … `>>>>>>>` markers is read as two versions: SPEC R-3.1.86,
R-3.1.87.
It stays a plain file in the vault, synced whole, and the note links to it:

- `![[attachments/receipt.pdf]]` embeds it (the app shows images inline and PDFs as a preview
  card); `[[attachments/receipt.pdf]]` and `[receipt](attachments/receipt.pdf)` link to it.
- A link names a file only when no note matches it. Files are found by path, or (for a target
  without `/`) by their full file name, extension included, never by the name without its
  extension: `[[receipt]]` is a note, `[[receipt.pdf]]` can be the file.
- A file can sit in any folder beside its notes, as their equal: the notes tree lists it, and
  PDFs and images open in the app like a note (SPEC R-3.1.68).
- Files attached to a note through the app, the CLI or MCP go into the attachments folder
  (`attachments/`, the `attachments` key in `config.toml`), at the note's own folder path inside
  it: `Work/Clients/Acme.md` attaches into `attachments/Work/Clients/`, a note at the root into
  `attachments/`. They keep their own name made portable; a taken name gets ` 2`, ` 3`, … before
  the extension, and a file with exactly the same bytes as one already in that folder is reused.
  The inserted link is always the full path. A note that is moved or renamed leaves its
  attachments where they are; its links keep finding them.
- Files added to a folder from the notes tree ("Add file…", or dropped on a folder) go into that
  folder under their own name made portable; a name already taken there is refused, never
  overwritten.
- Deleting a note never deletes its files. Renaming or moving a file rewrites the links to it, as
  renaming a note does; deleting a file leaves the links to it, which then point nowhere. `allmend lint` lists files in the folder that nothing links to, as information only.
- A task has no attachment syntax of its own: files linked from its line or the lines under it
  are its attachments.

The rules are R-3.1.59 and R-3.1.68 in docs/SPEC.md (docs/decisions/2026-11-27-attachments-in-the-core-one-configurable-folder-the-file-s-o.md,
docs/decisions/2026-11-28-files-are-first-class-in-the-notes-tree-attachments-mirror-t.md).

## Daily notes

A daily note is a normal note at the path `daily_note` in `config.toml` gives for its day:
`{yyyy}` is the year, `{MM}` the month and `{dd}` the day (`daily/{yyyy}-{MM}-{dd}.md` by default,
so `daily/2026-11-30.md`); every other character is kept as written, and any other `{…}` makes the
pattern invalid, which `allmend lint` reports as `daily-note-pattern` (SPEC R-3.1.74). "Today's
note" in the app and `allmend daily` open the day's note, creating it with its date as its title
(`# 2026-11-30`) only when it is missing, so it is never made twice (SPEC R-3.3.98, R-3.6.103).
With `daily_template` set, a new daily note is that template filled in for its day, still titled
with its date (SPEC R-3.3.98; confirmed 2026-12-08); without it, the starter Daily note
template is used when the templates folder has it under its name (`Daily note.md`, `Tagesnotiz.md`, …).

## Templates

A template is a normal note in the templates folder (`templates/` unless `templates` in
`config.toml` says otherwise). Its tasks are not tasks: they are in no list, query or reminder,
and lint leaves them alone; its links count as any note's (SPEC R-3.1.75; confirmed 2026-12-08), but templates are left out of the link graph and its stats (SPEC R-3.2.36; confirmed 2026-12-08). When a note, text or tasks are made from it, `{{title}}`, `{{date}}`, `{{time}}`,
`{{date+3d}}`/`{{date-1w}}`/`{{date+2m}}` and `{{cursor}}` are filled in (ISO dates, 24-hour
times), any other `{{…}}` stays as written, and the template's `id:` and `@id(…)` are left out of
the copy (SPEC R-3.1.76):

```markdown
---
tags: [meeting]
---
# Meeting

Date: {{date}}

## Actions
- [ ] Send the notes @due({{date+1d}})
```

A new vault gets eight starter templates in its creator's language (Meeting notes, Daily note,
Project brief, Agent task brief, Decision record, Weekly review, 1:1 notes, Research note); an
existing one gets them only when asked ("Add starter templates", `allmend templates add-starter`),
and only those it lacks. They are ordinary notes, and a deleted one is not written again (SPEC R-3.1.88).

## Procedures

A procedure is any note marked `type: procedure` (written by "Mark as procedure", `allmend procedure
mark`), wherever it is; in a project's folder it is that project's, elsewhere the vault's (SPEC
R-3.1.77). Its tasks are not tasks until it is run, as a template's. The tasks under no `##` heading
are the main path; each `##` section is a branch; a step whose subtasks end in `→ [[#Section]]` is a
decision with those options; `inputs:` lists the `{{names}}` a run asks for; `@due(+2d)` counts from
the day the steps go into a run:

```markdown
---
type: procedure
inputs: [client, plan owner]
---
# Client onboarding

- [ ] Send the welcome pack to {{client}} @assign({{plan owner}}) @due(+2d)
- [ ] Decide: which plan is {{client}} on?
  - [ ] Standard → [[#Standard setup]]
  - [ ] Enterprise → [[#Enterprise setup]]
- [ ] Kick-off call with {{client}}

## Standard setup
- [ ] Turn on the standard workspace

## Enterprise setup
- [ ] Ask security for the review
```

A run is ordinary tasks (SPEC R-3.1.78, R-3.1.79; the `Inputs:` lines, the ids on every task and
`@continued` confirmed 2026-12-08):

```markdown
- [ ] Client onboarding: Acme [[Client onboarding]] @id(t-4k2p) @procedure-version(8aea93b8) @procedure(procedures/Client onboarding.md)
  Inputs:
  - client: Acme
  - [ ] Send the welcome pack to Acme @due(2026-12-03) @id(t-5m3q)
  - [x] Decide: which plan is Acme on? @done(2026-12-02) @id(t-6n4r)
    - [-] Standard → [[Client onboarding#Standard setup]] @cancelled(2026-12-02) @id(t-7p5s)
    - [x] Enterprise → [[Client onboarding#Enterprise setup]] @done(2026-12-02) @id(t-8q6t) @continued
  - [ ] Ask security for the review @id(t-9r7v)
  - [ ] Kick-off call with Acme @blocked-by(t-9r7v) @id(t-2s8w)
```

`@procedure(<path>)` marks the run's task and names its procedure; a rename rewrites it.
`@procedure-version(<hash>)` records the procedure's version the run started from (its steps and
inputs, SPEC R-3.1.81; confirmed 2026-12-08), so the app can say when the procedure
changed since. `procedure:` in a query finds the runs (SPEC R-3.2.35). Completing a
decision with one option ticked adds that option's section after it in the same change, marks the
option `@continued`, and moves the steps waiting on the decision onto the branch's last step; the
branches not chosen never appear. Completing it with an option (`allmend done --option`, the app's
decision dialog) ticks that option and cancels the others (SPEC R-3.1.79; confirmed 2026-12-08). A run's and a branch's steps are always written open, whatever the procedure says
(SPEC R-3.1.78; confirmed 2026-12-08). `allmend lint` reports a decision ticked without its branch
(`procedure-branch-pending`, which `lint --fix` adds), an option naming no section, a `{{…}}` that is
no input, a `@procedure` naming no procedure, and a section added more than ten times (SPEC R-3.1.80).

## Bookmarks

`Bookmarks.md` (the `bookmarks` key) holds the bookmarks the app shows in the Notes tab: each list
item with a link is one bookmark (its first link); other lines are kept and ignored. The app
appends, removes and moves one line at a time; renames rewrite the links as in any note
(SPEC R-3.3.99; confirmed 2026-12-08):

```markdown
# Bookmarks

- [[Q3 plan]]
- [[Handbook#Onboarding]]
- [[views/Invoices]]
- [[attachments/Floor plan.pdf]]
```

Not built yet: the app adding a `## Completed` section listing tasks finished that day, as links,
opt-in per vault because it writes to files.

## Members

Whom a task can be assigned to (SPEC R-3.1.82, R-3.1.83, R-3.10.45;
docs/proposals/people-and-agents-list.md; decision
2026-12-01-who-a-task-can-be-assigned-to-one-people-list-from-members-j). A local-only vault keeps
its collaborators in `.allmend/members.json`, a vault file only vault-core writes, so it travels
with the vault. A vault on a sync server (one with a remote, `.allmend/local/remote.json`) keeps its
members in the device cache `.allmend/local/sync/members.json` instead, replaced in full from the
server and never synced. Both have one shape:

```json
{
  "version": 1,
  "members": [
    {"handle": "lee-chen", "name": "Lee Chen", "kind": "person"},
    {"handle": "sam", "name": "Sam Meier", "kind": "person"}
  ]
}
```

- `handle`: 1 to 32 of `a-z 0-9 - _`, starting with a letter or digit (the server's member handle
  rule, SPEC R-3.8.9), never a token key (`due`, `p`, …), unique; what `@assign(…)` holds. The
  default comes from the name ("Lee Chen" → `lee-chen`, "Zoë" → `zoe`, then `-2`, `-3` while taken).
- `name`: optional display name, one line of 1 to 64 characters without spaces around it.
- `kind`: `person`. `role` (`owner`, `editor`, `viewer`) only in the cache; the cache may carry
  `as_of`, when it was replaced.

Written canonically: one entry per line, in handle order, two-space indent, a trailing newline, so
two devices' edits merge line by line; unknown keys are kept. Read forgivingly: no file is an empty
list; a file that can't be read is reported (`allmend lint`, Settings) and never saved over until
"Start a new list" moves it aside as `members.json.damaged-<UTC time>`; an entry without a valid
handle is skipped and kept. A collaborator is a label and grants no access. In a vault on a sync
server the file's collaborators are leftovers: never offered, and only removed. Agents are not
listed here: they stay in `config.toml`'s `[agents.<name>]`.

## AGENTS.md

Generated on `allmend init` and kept in the vault root: the single entry for agents, short.
It summarises this spec (what the vault is, notes and links, task syntax, the "don't remove
`@id`" rule, recurrence, projects as folders, where to capture, attachments) and how to work
safely: through the CLI or MCP, or by editing files until `allmend lint` is clean.

Allmend's part sits between two markers, and a newer version refreshes only that part when
it opens the vault (SPEC R-3.3.71, R-3.3.72); everything outside them is the user's and is never
touched:

```markdown
<!-- allmend:start -->
<!-- allmend:guide-version 1 -->
# Working in this vault
…
<!-- allmend:end -->

## Our team's rules        ← the user's own text, kept as it is
```

An `AGENTS.md` without the markers (one the user wrote) is left alone, and `allmend lint`
gives the information `agents-md-unmanaged`. The full guide (every token, the query language,
the commands, the MCP tools) is `allmend help agents` and the MCP resource `allmend://guide`,
from the same source as the block (SPEC R-3.3.73, R-3.3.74). No `CLAUDE.md` is written: Claude
Code reads `AGENTS.md` itself (SPEC R-3.3.75).

## Validation

`allmend lint` reports: malformed tokens, invalid dates, duplicate ids, broken links,
recurring tasks missing their next instance, `@status` names the config does not define,
project `status:` values other than the four, a `daily_note` pattern that names no note, and the procedure problems
(SPEC R-3.1.80); as information, attachments nothing links to,
an `AGENTS.md` without Allmend's markers and a `@status` left on a done or cancelled task. `allmend lint --fix` writes canonical forms
and adds a run's pending branch.
